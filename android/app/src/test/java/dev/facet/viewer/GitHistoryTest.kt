package dev.facet.viewer

import java.io.File
import java.io.IOException
import java.time.OffsetDateTime
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** The same cases as test/git.test.ts, against repositories made by the real git. */
class GitHistoryTest {
    private lateinit var top: File
    private lateinit var dir: File
    private val git by lazy { GitHistory(LfsStore(File(top, "cache")) { null }) }

    @Before
    fun setUp() {
        top = File.createTempFile("facet test ", "").also { it.delete(); it.mkdirs() }
        dir = File(top, "repo").also { it.mkdirs() }
        run("init", "-q", "-b", "main")
    }

    @After
    fun tearDown() {
        top.deleteRecursively()
    }

    private fun run(vararg args: String): String {
        val all = listOf("git", "-c", "user.name=Ann", "-c", "user.email=a@example.com", "-c", "protocol.file.allow=always") + args
        val process = ProcessBuilder(all).directory(dir).redirectErrorStream(true).start()
        val out = process.inputStream.readBytes().toString(Charsets.UTF_8)
        assertEquals(out, 0, process.waitFor())
        return out
    }

    private fun put(path: String, text: String) = File(dir, path).also { it.parentFile!!.mkdirs() }.writeText(text)

    private fun commit(message: String) {
        run("add", "-A")
        run("commit", "-qm", message)
    }

    private fun history(path: String) = git.history(File(dir, path))!!
    private fun subjects(path: String) = history(path).revisions.map { it.subject }
    private fun text(content: Content) = content.open().use { it.readBytes().toString(Charsets.UTF_8) }

    @Test
    fun `shows a whole repository at an old commit without checking it out`() {
        put("a.stl", "one"); put("gone.stl", "gone"); put("same.stl", "same"); commit("first")
        val first = run("rev-parse", "HEAD").trim()
        put("a.stl", "two"); File(dir, "gone.stl").delete(); put("later.stl", "later"); commit("second")
        run("branch", "side", first)
        put("a.stl", "three")
        val models = git.models(File(dir, "a.stl"))!!
        val root = models.root
        val places = git.places(root)
        assertEquals(setOf("main", "side"), places.branches.map { it.name }.toSet())
        assertEquals(listOf("second", "first"), places.commits.map { it.subject }.sortedDescending())
        assertEquals(listOf("main", places.branches.first { it.name == "main" }.at), listOf(models.branch, models.commit))
        assertEquals(setOf("a.stl", "gone.stl", "same.stl"), git.modelsAt(root, first))
        assertEquals(mapOf("a.stl" to Change.CHANGED, "gone.stl" to Change.GONE), git.changesSince(root, first))
        assertEquals(listOf("first"), git.historyAt(root, first, "a.stl").revisions.map { it.subject })
        assertEquals("three", File(dir, "a.stl").readText())
        assertThrows(IOException::class.java) { git.modelsAt(root, "HEAD") }
    }

    @Test
    fun `follows a file through a rename, in a folder with spaces and accents`() {
        val body = { n: Int -> "v 0 0 0\n".repeat(50) + "v $n 0 0\n" }
        put("parts é/a.obj", body(1)); put("parts é/a.mtl", "old"); commit("one")
        put("parts é/a.obj", body(2)); put("parts é/a.mtl", "new"); run("commit", "-qam", "two", "-m", "with\n\na longer body")
        put("other.txt", "x"); commit("unrelated")
        run("mv", "parts é/a.obj", "parts é/b.obj"); commit("rename")
        run("tag", "-a", "v1", "-m", "first")

        val h = history("parts é/b.obj")
        assertEquals("main", h.repo.branch)
        assertTrue(h.repo.tracked)
        assertFalse(h.dirty)
        assertEquals(listOf("rename", "two", "one"), h.revisions.map { it.subject })
        val (rename, two, one) = h.revisions
        assertEquals("parts é/a.obj", rename.from)
        assertEquals("parts é/b.obj", rename.path)
        assertEquals("Ann", rename.author)
        assertEquals(setOf("main", "v1"), rename.refs.toSet())
        assertEquals("with\n\na longer body", two.body)
        // Git versions differ in how they write UTC, so compare the moments.
        assertEquals(OffsetDateTime.parse(run("log", "-1", "--format=%aI", one.hash).trim()).toInstant(), OffsetDateTime.parse(one.date).toInstant())
        assertTrue(one.size > 400)

        val root = h.repo.root
        assertTrue(text(git.blob(root, one.blob)).contains("v 1 0 0"))
        assertEquals("old", text(git.sibling(root, one.hash, one.path, "a.mtl")))
        assertEquals("x", text(git.sibling(root, rename.hash, rename.path, "..\\other.txt")))
        assertThrows(IOException::class.java) { git.sibling(root, one.hash, one.path, "../../x") }
        assertThrows(IOException::class.java) { git.blob("/elsewhere", one.blob) }

        put("parts é/b.obj", "changed")
        assertTrue(history("parts é/b.obj").dirty)
        // Written with Windows line ends, the file is still the one git has.
        put("parts é/b.obj", body(2).replace("\n", "\r\n"))
        assertFalse(history("parts é/b.obj").dirty)
    }

    @Test
    fun `copes with files outside git and files never committed`() {
        val plain = File(top, "x.stl").also { it.writeText("") }
        assertNull(git.history(plain))
        put("early.stl", "")
        assertEquals(emptyList<String>(), subjects("early.stl"))
        put("a.txt", "a"); run("add", "a.txt"); run("commit", "-qm", "a")
        val h = history("early.stl")
        assertFalse(h.repo.tracked)
        assertFalse(h.dirty)
        assertEquals(emptyList<Revision>(), h.revisions)
    }

    @Test
    fun `lists every model of the repository, without ignored and deleted ones`() {
        put(".gitignore", "/out/\n*.off\n")
        put("top.stl", ""); put("a é/deep/B.STL", ""); put("a é/notes.txt", ""); put("gone.obj", ""); put("docs/x.md", "")
        commit("models")
        File(dir, "gone.obj").delete()
        put("new/fresh.glb", ""); put("out/built.stl", ""); put("own.off", ""); put("other.off", "")
        put("out/kept.stl", ""); run("add", "-f", "out/kept.stl")

        val all = setOf("top.stl", "a é/deep/B.STL", "new/fresh.glb", "out/kept.stl")
        assertEquals(all, git.models(File(dir, "a é/deep/B.STL"))!!.paths)
        // The open file is there even when git ignores it.
        assertEquals(all + "own.off", git.models(File(dir, "own.off"))!!.paths)
        // From an ignored folder, all its models are there, and they stay when another model is opened.
        put("out/v1/deep.OBJ", ""); put("out/readme.md", ""); put("cache/no.stl", ""); put("parts/a.off", ""); put("parts/b.off", "")
        put(".gitignore", "/out/\n/cache/\n*.off\n")
        val opened = all + setOf("out/built.stl", "out/v1/deep.OBJ")
        assertEquals(opened, git.models(File(dir, "out/v1/deep.OBJ"))!!.paths)
        assertEquals(opened, git.models(File(dir, "top.stl"))!!.paths)
        // When git ignores the file and not its folder, that folder's models are there.
        assertEquals(opened + setOf("parts/a.off", "parts/b.off"), git.models(File(dir, "parts/a.off"))!!.paths)
        File(dir, "out/v1").deleteRecursively(); File(dir, "parts").deleteRecursively()
        assertEquals(all + "out/built.stl", git.models(File(dir, "top.stl"))!!.paths)
        assertNull(git.models(File(top, "x.stl")))
    }

    @Test
    fun `tells which models are new and which have changed`() {
        val changes = { git.changes(File(dir, "same.stl"))!!.files }
        put("same.stl", "a")
        assertEquals(mapOf("same.stl" to Change.NEW), changes())
        put("é b/edited.STL", "one"); put("staged.obj", "one"); put("old.stl", "moved"); put("gone.stl", ""); put("notes.txt", "one"); put(".gitignore", "/out/\n")
        commit("models")
        assertEquals(emptyMap<String, Change>(), changes())
        // Written again with the same content.
        put("same.stl", "a"); File(dir, "same.stl").setLastModified(1_000_000_000_000)
        put("é b/edited.STL", "two"); put("staged.obj", "two!"); put("notes.txt", "two"); run("add", "staged.obj")
        put("deep/er/fresh.stl", ""); put("added.stl", ""); run("add", "added.stl"); put("out/built.stl", "")
        run("mv", "old.stl", "moved.stl"); File(dir, "gone.stl").delete()
        assertEquals(
            mapOf(
                "é b/edited.STL" to Change.CHANGED, "staged.obj" to Change.CHANGED,
                "deep/er/fresh.stl" to Change.NEW, "added.stl" to Change.NEW, "moved.stl" to Change.NEW,
            ),
            changes(),
        )
    }

    @Test
    fun `never mixes in the history of a similar model`() {
        val body = { n: Int, own: Int -> (0 until 200).joinToString("") { "v $it ${if (it < own) n else 0} 0\n" } }
        put("cup.obj", body(1, 0)); commit("cup")
        put("cup.obj", body(2, 5)); commit("cup edit")
        // A copy that stays beside the original, then an edit to it.
        put("mug.obj", body(2, 10)); commit("mug")
        put("mug.obj", body(3, 12)); commit("mug edit")
        assertEquals(listOf("mug edit", "mug"), subjects("mug.obj"))
        assertEquals(listOf("cup edit", "cup"), subjects("cup.obj"))
        // One model removed and a loosely similar one added in the same commit.
        File(dir, "cup.obj").delete(); put("jug.obj", body(9, 110)); commit("jug for cup")
        assertEquals(listOf("jug for cup"), subjects("jug.obj"))
        // Moved to another folder with an edit: still the same model.
        File(dir, "mug.obj").delete(); put("moved/mug.obj", body(4, 90)); commit("move mug")
        assertEquals(listOf("move mug", "mug edit", "mug"), subjects("moved/mug.obj"))
    }

    @Test
    fun `leaves out merges and finds edits from both branches`() {
        val body = { a: Int, b: Int -> "v $a 0 0\n" + "v 0 0 0\n".repeat(20) + "v $b 0 0\n" }
        put("a.obj", body(0, 0)); commit("base")
        run("checkout", "-qb", "side"); put("a.obj", body(1, 0)); commit("side")
        run("checkout", "-q", "main"); put("a.obj", body(0, 1)); commit("main")
        run("merge", "-q", "side", "-m", "merge")
        assertEquals(setOf("base", "side", "main"), subjects("a.obj").toSet())
    }

    @Test
    fun `reads packed repositories, submodules and worktrees`() {
        (1..5).forEach { put("a.obj", "v $it 0 0\n".repeat(300)); commit("$it") }
        run("gc", "-q")
        assertEquals(listOf("5", "4", "3", "2", "1"), subjects("a.obj"))
        run("worktree", "add", "-q", "../tree", "-b", "work")
        val tree = git.history(File(top, "tree/a.obj"))!!
        assertEquals("work", tree.repo.branch)
        assertEquals(5, tree.revisions.size)
        assertFalse(tree.dirty)
        run("submodule", "add", "-q", dir.path, "sub")
        assertEquals(5, history("sub/a.obj").revisions.size)
    }

    @Test
    fun `writes nothing into a repository`() {
        put("a.obj", "v 1 0 0\n"); commit("a")
        val before = dir.walk().map { it.path to it.lastModified() }.toSet()
        val h = history("a.obj")
        text(git.blob(h.repo.root, h.revisions[0].blob))
        Thread.sleep(300)
        assertEquals(before, dir.walk().map { it.path to it.lastModified() }.toSet())
    }

    @Test
    fun `does not run the filters that a repository names`() {
        put("a.obj", "v 1 0 0\n"); put(".gitattributes", "*.obj filter=evil\n"); commit("a")
        run("config", "filter.evil.clean", "touch ${dir.path}/ran; cat")
        run("config", "filter.evil.smudge", "touch ${dir.path}/ran; cat")
        File(dir, "a.obj").setLastModified(1_000_000_000_000)
        val h = history("a.obj")
        text(git.blob(h.repo.root, h.revisions[0].blob))
        assertFalse(h.dirty)
        assertFalse(File(dir, "ran").exists())
    }

    @Test
    fun `reads files stored in Git LFS`() {
        val real = "real content"
        val oid = sha256(real.byteInputStream())
        val pointer = { id: String, size: Int -> "version https://git-lfs.github.com/spec/v1\noid sha256:$id\nsize $size\n" }
        put("big.ply", pointer(oid, real.length)); commit("lfs")
        put(".git/lfs/objects/${oid.take(2)}/${oid.substring(2, 4)}/$oid", real)
        put("big.ply", real)
        val h = history("big.ply")
        assertFalse(h.dirty)
        assertEquals(real, text(git.blob(h.repo.root, h.revisions[0].blob)))
        // One LFS model is not taken for another.
        put("p1.3mf", pointer("a".repeat(64), 1234567)); commit("p1")
        File(dir, "p1.3mf").delete(); put("p2.3mf", pointer("b".repeat(64), 1234567)); commit("p2")
        assertEquals(listOf("p2"), subjects("p2.3mf"))
        val gone = assertThrows(IOException::class.java) { git.blob(h.repo.root, history("p2.3mf").revisions[0].blob) }
        assertTrue(gone.message!!, gone.message!!.contains("Git LFS"))
    }

    @Test
    fun `knows which repositories are on GitHub`() {
        listOf("https://github.com/ann/cups.git", "git@github.com:ann/cups.git", "ssh://git@github.com/ann/cups", "https://token@github.com/ann/cups/").forEach {
            assertEquals(it, "ann/cups", githubName(it))
        }
        listOf("https://github.com.evil.com/ann/cups", "https://example.com/github.com/ann/cups", null).forEach { assertNull(githubName(it)) }
    }
}
