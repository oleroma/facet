package dev.facet.viewer

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.concurrent.ConcurrentHashMap
import org.eclipse.jgit.diff.DiffEntry
import org.eclipse.jgit.diff.RenameDetector
import org.eclipse.jgit.dircache.DirCacheIterator
import org.eclipse.jgit.errors.MissingObjectException
import org.eclipse.jgit.lib.Constants
import org.eclipse.jgit.lib.FileMode
import org.eclipse.jgit.lib.ObjectId
import org.eclipse.jgit.lib.ObjectInserter
import org.eclipse.jgit.lib.ObjectReader
import org.eclipse.jgit.lib.Repository
import org.eclipse.jgit.revwalk.RevCommit
import org.eclipse.jgit.revwalk.RevSort
import org.eclipse.jgit.revwalk.RevWalk
import org.eclipse.jgit.storage.file.FileRepositoryBuilder
import org.eclipse.jgit.treewalk.EmptyTreeIterator
import org.eclipse.jgit.treewalk.FileTreeIterator
import org.eclipse.jgit.treewalk.TreeWalk
import org.eclipse.jgit.treewalk.WorkingTreeIterator.MetadataDiff
import org.eclipse.jgit.treewalk.filter.AndTreeFilter
import org.eclipse.jgit.treewalk.filter.PathFilter
import org.eclipse.jgit.treewalk.filter.TreeFilter

/** One version of a file. */
data class Revision(
    val hash: String, val author: String, val date: String, val subject: String, val body: String, val refs: List<String>,
    val blob: String, val status: String, val path: String, val from: String?, val size: Long,
)

data class RepoInfo(val root: String, val rel: String, val branch: String, val tracked: Boolean, val web: String?)

data class History(val repo: RepoInfo, val revisions: List<Revision>, val dirty: Boolean, val truncated: Boolean)

/** The models of a repository, as paths from [root], and what is checked out. [commit] is empty before the first one. */
data class RepoModels(val root: String, val paths: Set<String>, val branch: String, val commit: String, val web: String?)

/** A branch and the commit it is at. */
data class Branch(val name: String, val at: String)

data class Commit(val hash: String, val author: String, val date: String, val subject: String, val refs: List<String>)

/** The branches and commits to choose from, newest first. */
data class Places(val branches: List<Branch>, val commits: List<Commit>)

/** How a model differs from the last commit, or the disk from a chosen one. Rust knows it by [id] (crates/app/src/android.rs). */
enum class Change(val id: String) { NEW("new"), CHANGED("changed"), GONE("gone") }

/** The models that differ from the last commit, by their path from [root]. */
data class RepoChanges(val root: String, val files: Map<String, Change>)

/** Bytes that are read only when they are needed. */
class Content(val size: Long, val open: () -> InputStream)

/**
 * The history of a model in the repository around it. The rules are those of crates/library/src/git.rs, which
 * asks the git program instead; the tests of both use the same cases.
 */
class GitHistory(private val lfs: LfsStore) {
    private val open = ConcurrentHashMap<String, Repository>()

    /** What a file was compared as, so that a big model is read again only after it changes. */
    private data class Compared(val file: File, val modified: Long, val size: Long, val stored: ObjectId)
    private val unchanged = ConcurrentHashMap<Compared, Boolean>()

    /** The ignored folders that a model was opened from, by repository. They stay in the list when another model is opened. */
    private val openedIgnored = ConcurrentHashMap<String, MutableSet<String>>()

    init {
        QuietSystemReader.install()
    }

    /** The history of [file], or null when it isn't in a repository. */
    fun history(file: File, limit: Int = HISTORY_LIMIT): History? {
        val repo = find(file) ?: return null
        val rel = file.canonicalFile.relativeTo(repo.workTree.canonicalFile).invariantSeparatorsPath
        val revisions = repo.newObjectReader().use { reader -> revisions(repo, reader, repo.resolve(Constants.HEAD), rel, limit) }
        val state = state(repo, file, rel)
        return History(
            RepoInfo(repo.workTree.path, rel, branchOf(repo), state != State.UNTRACKED, repo.webAddress()),
            revisions.filter { it.status != "D" }, state == State.CHANGED, revisions.size >= limit,
        )
    }

    private fun branchOf(repo: Repository) =
        repo.fullBranch?.takeIf { it.startsWith(Constants.R_HEADS) }?.let(Repository::shortenRefName) ?: "detached"

    /** The versions of the file at [path] up to a commit. */
    fun historyAt(root: String, commit: String, path: String, limit: Int = HISTORY_LIMIT): History {
        val repo = repository(root)
        val revisions = repo.newObjectReader().use { reader -> revisions(repo, reader, objectId(commit), path, limit) }
        return History(RepoInfo(root, path, "", true, repo.webAddress()), revisions.filter { it.status != "D" }, false, revisions.size >= limit)
    }

    /** The branches and the latest commits of all of them. */
    fun places(root: String): Places {
        val repo = repository(root)
        val names = refNames(repo)
        return RevWalk(repo).use { walk ->
            val branches = listOf(Constants.R_HEADS, Constants.R_REMOTES).flatMap { repo.refDatabase.getRefsByPrefix(it) }
                .filter { !it.isSymbolic && it.objectId != null }
                .map { Repository.shortenRefName(it.name) to walk.parseCommit(it.objectId) }.sortedByDescending { it.second.commitTime }
            walk.sort(RevSort.COMMIT_TIME_DESC)
            (branches.map { it.second } + listOfNotNull(repo.resolve(Constants.HEAD)?.let(walk::parseCommit))).forEach(walk::markStart)
            val commits = walk.asSequence().take(COMMITS_LIMIT).map { commit ->
                val author = commit.authorIdent
                Commit(commit.name, author.name, isoDate(author.whenAsInstant, author.zoneId), commit.shortMessage, names[commit.id].orEmpty())
            }.toList()
            Places(branches.map { Branch(it.first, it.second.name) }, commits)
        }
    }

    /** The paths of the models in a commit, and their content. */
    private fun modelsIn(repo: Repository, commit: String): Map<String, ObjectId> = TreeWalk(repo).use { walk ->
        walk.addTree(RevWalk(repo).use { it.parseCommit(objectId(commit)).tree })
        walk.isRecursive = true
        generateSequence { if (walk.next()) walk else null }
            .filter { it.getFileMode(0).objectType == Constants.OBJ_BLOB && it.getFileMode(0) != FileMode.SYMLINK && isModel(it.nameString) }
            .map { it.pathString to it.getObjectId(0) }.toMap()
    }

    fun modelsAt(root: String, commit: String): Set<String> = modelsIn(repository(root), commit).keys

    /** The models of a commit that the files on disk differ from. */
    fun changesSince(root: String, commit: String): Map<String, Change> {
        val repo = repository(root)
        val index = repo.readDirCache()
        return modelsIn(repo, commit).mapNotNull { (path, stored) ->
            val file = File(repo.workTree, path)
            // The size and time in the index tell for most files, without reading them.
            val entry = index.getEntry(path)?.takeIf { it.length.toLong() == file.length() && it.lastModifiedInstant.toEpochMilli() == file.lastModified() }
            val same = {
                if (entry != null) entry.objectId == stored
                else unchanged.getOrPut(Compared(file, file.lastModified(), file.length(), stored)) { isUnchanged(repo, file, stored) }
            }
            when {
                !file.isFile -> path to Change.GONE
                same() -> null
                else -> path to Change.CHANGED
            }
        }.toMap()
    }

    /**
     * Every model in the repository around [file], or null when there is none. Models that git ignores
     * are left out, except [file] itself, if it is a model, and those in the ignored folders that a model was opened from.
     */
    fun models(file: File): RepoModels? {
        val repo = find(file) ?: return null
        val own = file.canonicalFile.relativeTo(repo.workTree.canonicalFile).invariantSeparatorsPath
        val folders = openedIgnored.getOrPut(repo.workTree.path) { ConcurrentHashMap.newKeySet() }
        ignoredFolder(repo, own)?.let(folders::add)
        val paths = TreeWalk(repo).use { walk ->
            addIndexAndDisk(repo, walk)
            generateSequence { if (walk.next()) walk else null }.mapNotNull { modelAt(it, folders) }.toSet()
        }
        val head = repo.resolve(Constants.HEAD)?.name.orEmpty()
        return RepoModels(repo.workTree.path, if (isModel(own)) paths + own else paths, branchOf(repo), head, repo.webAddress())
    }

    private fun addIndexAndDisk(repo: Repository, walk: TreeWalk) {
        walk.addTree(DirCacheIterator(repo.readDirCache()))
        // JGit takes ignored folders for empty ones otherwise. [modelAt] decides which to step into.
        walk.addTree(FileTreeIterator(repo).apply { setWalkIgnoredDirectories(true) })
        walk.getTree(DISK, FileTreeIterator::class.java).setDirCacheIterator(walk, INDEX)
    }

    /**
     * The topmost ignored folder around the file at [path], or the file's own folder when git ignores only the
     * file. Null when neither is ignored, and for a file at the root, whose folder is the whole repository.
     */
    private fun ignoredFolder(repo: Repository, path: String): String? = TreeWalk(repo).use { walk ->
        addIndexAndDisk(repo, walk)
        walk.filter = PathFilter.create(path)
        while (walk.next()) {
            val ignored = walk.getTree(DISK, FileTreeIterator::class.java)?.isEntryIgnored ?: return null
            when {
                walk.isSubtree && ignored -> return walk.pathString
                walk.isSubtree -> walk.enterSubtree()
                !ignored || walk.getTree(INDEX, DirCacheIterator::class.java) != null -> return null
                else -> return path.substringBeforeLast('/', "").ifEmpty { null }
            }
        }
        return null
    }

    /** The models in the repository around [file] that were never committed, or have changed since. */
    fun changes(file: File): RepoChanges? {
        val repo = find(file) ?: return null
        val head = repo.resolve("${Constants.HEAD}^{tree}")
        val files = TreeWalk(repo).use { walk ->
            walk.addTree(DirCacheIterator(repo.readDirCache()))
            walk.addTree(FileTreeIterator(repo))
            if (head == null) walk.addTree(EmptyTreeIterator()) else walk.addTree(head)
            walk.getTree(DISK, FileTreeIterator::class.java).setDirCacheIterator(walk, INDEX)
            generateSequence { if (walk.next()) walk else null }
                .mapNotNull { at -> modelAt(at)?.let { path -> changeAt(repo, at, path)?.let { path to it } } }.toMap()
        }
        return RepoChanges(repo.workTree.path, files)
    }

    private fun changeAt(repo: Repository, walk: TreeWalk, path: String): Change? {
        val entry = walk.getTree(INDEX, DirCacheIterator::class.java)?.dirCacheEntry ?: return Change.NEW
        if (walk.getFileMode(HEAD).objectType != Constants.OBJ_BLOB) return Change.NEW
        if (entry.stage != 0 || entry.objectId != walk.getObjectId(HEAD)) return Change.CHANGED
        // The size and time in the index tell for most files, without reading them.
        if (walk.getTree(DISK, FileTreeIterator::class.java).compareMetadata(entry) == MetadataDiff.EQUAL) return null
        val file = File(repo.workTree, path)
        val same = unchanged.getOrPut(Compared(file, file.lastModified(), file.length(), entry.objectId)) { isUnchanged(repo, file, entry.objectId) }
        return if (same) null else Change.CHANGED
    }

    /** The model that [walk] is at, if it is one. Steps into a folder unless git ignores it and it isn't in one of [folders]. */
    private fun modelAt(walk: TreeWalk, folders: Set<String> = emptySet()): String? {
        val onDisk = walk.getTree(DISK, FileTreeIterator::class.java) ?: return null
        val tracked = walk.getTree(INDEX, DirCacheIterator::class.java) != null
        // Names are cheap to check; the ignore rules are not.
        val wanted = walk.isSubtree || (walk.getFileMode(DISK).objectType == Constants.OBJ_BLOB && isModel(walk.nameString))
        if (!wanted) return null
        val opened = folders.any { walk.pathString == it || walk.pathString.startsWith("$it/") }
        if (!tracked && !opened && onDisk.isEntryIgnored) return null
        if (!walk.isSubtree) return walk.pathString
        walk.enterSubtree()
        return null
    }

    /** The top of the repository around [file], or null when there is none. */
    fun rootOf(file: File): String? = find(file)?.workTree?.path

    /** The file that the Git LFS pointer in [bytes] stands for, which is on disk in [folder]. */
    fun smudge(folder: File, bytes: ByteArray): Content {
        val pointer = LfsPointer.parse(bytes)
        val repo = find(File(folder, "model"))
        if (pointer == null || repo == null) return Content(bytes.size.toLong()) { bytes.inputStream() }
        val real = lfs.get(repo, pointer)
        return Content(real.length()) { real.inputStream() }
    }

    /** The content of a git object. With [local], only if that needs no download. */
    fun blob(root: String, sha: String, local: Boolean = false): Content {
        val repo = repository(root)
        val loader = repo.open(objectId(sha), Constants.OBJ_BLOB)
        val pointer = if (loader.size <= LfsPointer.MAX_SIZE) LfsPointer.parse(loader.bytes) else null
        if (pointer == null) return Content(loader.size) { loader.openStream() }
        val real = if (local) lfs.local(repo, pointer) ?: throw IOException("This version is not on this phone") else lfs.get(repo, pointer)
        return Content(real.length()) { real.inputStream() }
    }

    /** A file next to the model (.mtl, .bin, textures) as it was in the same commit. */
    fun sibling(root: String, revision: String, modelPath: String, rel: String): Content {
        val path = File("/" + File(modelPath).parent.orEmpty(), rel.replace('\\', '/')).normalize().invariantSeparatorsPath
        if (path.startsWith("/..") || rel.startsWith("/")) throw IOException("Outside the repository")
        val repo = repository(root)
        val blob = RevWalk(repo).use { walk -> TreeWalk.forPath(repo, path.removePrefix("/"), walk.parseCommit(objectId(revision)).tree) }
            ?.use { it.getObjectId(0) } ?: throw IOException("Not in this version")
        return blob(root, blob.name)
    }

    private fun objectId(name: String): ObjectId {
        if (!ObjectId.isId(name)) throw IOException("Bad object name")
        return ObjectId.fromString(name)
    }

    /** Only repositories around a model that was opened. */
    private fun repository(root: String) = open[root] ?: throw IOException("Unknown repository")

    private fun find(file: File): Repository? {
        val builder = FileRepositoryBuilder().findGitDir(file.absoluteFile.parentFile)
        if (builder.gitDir == null) return null
        val repo = builder.setMustExist(true).build()
        if (repo.isBare) return null
        return open.putIfAbsent(repo.workTree.path, repo)?.also { repo.close() } ?: repo
    }

    // ---- Commits ----

    /** Every commit up to [start] that changed the file, newest first, following renames. */
    private fun revisions(repo: Repository, reader: ObjectReader, start: ObjectId?, path: String, limit: Int): List<Revision> {
        val names = refNames(repo)
        val found = mutableListOf<Revision>()
        var from: ObjectId = start ?: return found
        var rel = path
        while (found.size < limit) {
            found += commits(repo, reader, from, rel, limit - found.size, names)
            val first = found.lastOrNull() ?: break
            if (first.status != "A") break
            val (before, parent) = renamedFrom(repo, reader, first) ?: break
            found[found.lastIndex] = first.copy(status = "R", from = before)
            from = parent
            rel = before
        }
        return found
    }

    /** Commits reachable from [from] that changed this exact path. Merges are left out, as git log does with --raw. */
    private fun commits(repo: Repository, reader: ObjectReader, from: ObjectId, path: String, limit: Int, names: Map<ObjectId, List<String>>): List<Revision> =
        RevWalk(repo).use { walk ->
            walk.treeFilter = AndTreeFilter.create(PathFilter.create(path), TreeFilter.ANY_DIFF)
            // Keep each commit's real parent, to read the version before from it.
            walk.setRewriteParents(false)
            walk.markStart(walk.parseCommit(from))
            walk.asSequence().filter { it.parentCount <= 1 }.mapNotNull { revision(repo, reader, it, path, names) }.take(limit).toList()
        }

    private fun revision(repo: Repository, reader: ObjectReader, commit: RevCommit, path: String, names: Map<ObjectId, List<String>>): Revision? {
        val now = blobAt(repo, reader, commit, path)
        val before = if (commit.parentCount == 0) null else blobAt(repo, reader, commit.getParent(0), path)
        if (now == before) return null
        val status = when {
            now == null -> "D"
            before == null -> "A"
            else -> "M"
        }
        val author = commit.authorIdent
        val message = commit.fullMessage.trim('\n').split(Regex("\n\\s*\n"), limit = 2)
        return Revision(
            hash = commit.name, author = author.name, date = isoDate(author.whenAsInstant, author.zoneId),
            subject = message[0].replace('\n', ' ').trim(), body = message.getOrElse(1) { "" }.trim(),
            refs = names[commit.id].orEmpty(), blob = (now ?: ObjectId.zeroId()).name, status = status, path = path, from = null,
            size = now?.let { sizeOf(reader, it) } ?: 0,
        )
    }

    private fun isoDate(at: Instant, zone: ZoneId) = DateTimeFormatter.ISO_OFFSET_DATE_TIME.format(at.atZone(zone).withNano(0))

    /** 0 when a partial clone doesn't have it. */
    private fun sizeOf(reader: ObjectReader, blob: ObjectId) =
        try { reader.getObjectSize(blob, Constants.OBJ_BLOB) } catch (_: MissingObjectException) { 0L }

    private fun blobAt(repo: Repository, reader: ObjectReader, commit: RevCommit, path: String): ObjectId? {
        val tree = RevWalk(repo).use { it.parseCommit(commit).tree }
        return TreeWalk.forPath(reader, path, tree)?.use { walk -> walk.getObjectId(0).takeIf { walk.getFileMode(0).objectType == Constants.OBJ_BLOB } }
    }

    /**
     * The path a file had before the commit that added it and that commit's parent, or null if it was new there.
     * The old file must be gone after the commit, and a file that changed its name as well as its content
     * must be mostly the same; otherwise a model that resembles another one would inherit its history.
     */
    private fun renamedFrom(repo: Repository, reader: ObjectReader, added: Revision): Pair<String, ObjectId>? = RevWalk(repo).use { walk ->
        val commit = walk.parseCommit(ObjectId.fromString(added.hash))
        if (commit.parentCount == 0) return null
        val parent = walk.parseCommit(commit.getParent(0))
        val entries = TreeWalk(repo, reader).use { tree ->
            tree.addTree(parent.tree)
            tree.addTree(commit.tree)
            tree.isRecursive = true
            tree.filter = TreeFilter.ANY_DIFF
            DiffEntry.scan(tree)
        }
        val renames = RenameDetector(repo).apply {
            renameScore = LOOSEST_RENAME
            addAll(entries)
        }.compute(reader, null)
        val rename = renames.firstOrNull { it.changeType == DiffEntry.ChangeType.RENAME && it.newPath == added.path } ?: return null
        if (isSameModel(rename) { !isPointer(reader, ObjectId.fromString(added.blob)) }) rename.oldPath to parent.id else null
    }

    private fun isSameModel(rename: DiffEntry, similarityCounts: () -> Boolean): Boolean {
        val old = File(rename.oldPath)
        val new = File(rename.newPath)
        return when {
            rename.score == IDENTICAL -> true
            !old.extension.equals(new.extension, ignoreCase = true) -> false
            old.name == new.name || areRelated(old.nameWithoutExtension, new.nameWithoutExtension) -> true
            // All LFS pointers look alike, whatever they point to.
            else -> rename.score >= MOSTLY_THE_SAME && similarityCounts()
        }
    }

    private fun isPointer(reader: ObjectReader, blob: ObjectId): Boolean {
        val loader = reader.open(blob, Constants.OBJ_BLOB)
        return loader.size <= LfsPointer.MAX_SIZE && LfsPointer.parse(loader.bytes) != null
    }

    /** The branches and tags at each commit. */
    private fun refNames(repo: Repository): Map<ObjectId, List<String>> {
        val refs = repo.refDatabase
        return listOf(Constants.R_HEADS, Constants.R_TAGS, Constants.R_REMOTES).flatMap { refs.getRefsByPrefix(it) }
            .filter { !it.isSymbolic }
            .mapNotNull { ref -> (refs.peel(ref).peeledObjectId ?: ref.objectId)?.let { it to Repository.shortenRefName(ref.name) } }
            .groupBy({ it.first }, { it.second })
    }

    // ---- The file on disk ----

    private enum class State { UNTRACKED, CLEAN, CHANGED }

    private fun state(repo: Repository, file: File, rel: String): State {
        val entry = repo.readDirCache().getEntry(rel) ?: return State.UNTRACKED
        val head = repo.resolve("${Constants.HEAD}^{tree}")
        val committed = head?.let { tree -> TreeWalk.forPath(repo, rel, tree)?.use { it.getObjectId(0) } }
        return if (committed == entry.objectId && isUnchanged(repo, file, entry.objectId)) State.CLEAN else State.CHANGED
    }

    /**
     * Does the file still hold what git stored? JGit's own check would run the filter programs that the
     * repository's config names, and opening a model must never do that.
     */
    private fun isUnchanged(repo: Repository, file: File, stored: ObjectId): Boolean {
        val pointer = repo.open(stored).takeIf { it.size <= LfsPointer.MAX_SIZE }?.let { LfsPointer.parse(it.bytes) }
        if (pointer != null && file.length() == pointer.size && file.inputStream().use(::sha256) == pointer.oid) return true
        val plain = file.inputStream().use { ObjectInserter.Formatter().idFor(Constants.OBJ_BLOB, file.length(), it) }
        if (plain == stored) return true
        // Copied from a PC that writes Windows line ends in text files.
        if (file.length() > MAX_TEXT_SIZE) return false
        val bytes = file.readBytes()
        return bytes.none { it == 0.toByte() } && ObjectInserter.Formatter().idFor(Constants.OBJ_BLOB, withoutCarriageReturns(bytes)) == stored
    }

    private fun withoutCarriageReturns(bytes: ByteArray): ByteArray {
        val out = ByteArray(bytes.size)
        var n = 0
        for (i in bytes.indices) {
            if (bytes[i] == '\r'.code.toByte() && bytes.getOrNull(i + 1) == '\n'.code.toByte()) continue
            out[n++] = bytes[i]
        }
        return out.copyOf(n)
    }

    companion object {
        /** The trees that [models] and [changes] walk side by side. */
        private const val INDEX = 0
        private const val DISK = 1
        private const val HEAD = 2
        private const val HISTORY_LIMIT = 300
        private const val COMMITS_LIMIT = 2000
        private const val LOOSEST_RENAME = 30
        private const val MOSTLY_THE_SAME = 60
        private const val IDENTICAL = 100
        private const val MAX_TEXT_SIZE = 64L * 1024 * 1024

        /** bracket.stl and bracket-v2.stl are versions of one model; part-1.stl and part-2.stl need not be. */
        fun areRelated(a: String, b: String): Boolean {
            val (short, long) = listOf(a.lowercase(), b.lowercase()).sortedBy { it.length }
            return short.length > 2 && long.startsWith(short) && Regex("""^(?:[\s._(-]|v?\d)""").containsMatchIn(long.substring(short.length))
        }
    }
}

private val GITHUB_REMOTE = Regex("""^(?:https://(?:[^@/]+@)?github\.com/|(?:ssh://)?git@github\.com[:/])([\w.-]+)/([\w.-]+?)(?:\.git)?/?$""")

/** "owner/name" for a GitHub remote, else null. */
fun githubName(remote: String?): String? = remote?.let { GITHUB_REMOTE.find(it) }?.let { "${it.groupValues[1]}/${it.groupValues[2]}" }

fun Repository.remoteUrl(): String? =
    config.getString("remote", "origin", "url") ?: remoteNames.firstNotNullOfOrNull { config.getString("remote", it, "url") }

/** The repository's page on GitHub, if that is where it comes from. */
private fun Repository.webAddress() = githubName(remoteUrl())?.let { "https://github.com/$it" }
