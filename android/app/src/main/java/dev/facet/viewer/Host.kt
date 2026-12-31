package dev.facet.viewer

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import java.io.File
import java.io.IOException
import java.lang.ref.WeakReference
import org.json.JSONArray
import org.json.JSONObject

/**
 * What the app itself, which is written in Rust, asks of Android (crates/app/src/android.rs). It finds the
 * functions by name, and shows the message of what they throw. All may be called from any thread.
 */
object Host {
    @SuppressLint("StaticFieldLeak") // The application's context, which lives as long as the process.
    private lateinit var context: Context
    private lateinit var storage: Storage
    private lateinit var tokens: TokenStore
    private lateinit var git: GitHistory
    @Volatile private var window = WeakReference<MainActivity>(null)

    /** Called by a new window, before Rust starts. */
    fun attach(activity: MainActivity) {
        window = WeakReference(activity)
        if (::context.isInitialized) return
        context = activity.applicationContext
        storage = Storage(context)
        tokens = TokenStore(File(context.filesDir, "github"))
        git = GitHistory(LfsStore(File(context.cacheDir, "lfs"), tokens::get))
        System.loadLibrary(LIBRARY)
        connect()
    }

    /** Gives Rust the way back to this object. */
    @JvmStatic private external fun connect()

    private fun window(): MainActivity = window.get() ?: throw IOException("Facet has no window")

    // ---- Git ----

    @JvmStatic
    fun history(path: String): String {
        val file = File(path)
        val none = { reason: String -> JSONObject().put("none", reason).toString() }
        if (!storage.canReadAll()) return none("no-access")
        if (storage.isCopy(file)) return none("copy")
        return describe(git.history(file) ?: return none("no-repo"))
    }

    @JvmStatic fun historyAt(root: String, commit: String, path: String): String = describe(git.historyAt(root, commit, path))

    private fun describe(history: History): String {
        val repo = history.repo
        return JSONObject()
            .put("root", repo.root).put("rel", repo.rel).put("branch", repo.branch).put("tracked", repo.tracked).put("web", repo.web)
            .put("revisions", JSONArray(history.revisions.map(::revision)))
            .put("dirty", history.dirty).put("truncated", history.truncated).toString()
    }

    private fun revision(r: Revision) = JSONObject()
        .put("hash", r.hash).put("author", r.author).put("date", r.date).put("subject", r.subject).put("body", r.body).put("refs", JSONArray(r.refs))
        .put("blob", r.blob).put("status", r.status).put("path", r.path).put("from", r.from).put("size", r.size)

    @JvmStatic
    fun models(path: String): String? {
        val models = inRepository(path)?.let(git::models) ?: return null
        return JSONObject().put("root", models.root).put("paths", JSONArray(models.paths))
            .put("branch", models.branch).put("commit", models.commit).put("web", models.web).toString()
    }

    @JvmStatic
    fun changes(path: String): String? {
        val changes = inRepository(path)?.let(git::changes) ?: return null
        return JSONObject().put("root", changes.root).put("files", JSONObject(changes.files.mapValues { it.value.id })).toString()
    }

    @JvmStatic
    fun places(root: String): String {
        val places = git.places(root)
        val commit = { c: Commit ->
            JSONObject().put("hash", c.hash).put("author", c.author).put("date", c.date).put("subject", c.subject).put("refs", JSONArray(c.refs))
        }
        return JSONObject()
            .put("branches", JSONArray(places.branches.map { JSONObject().put("name", it.name).put("at", it.at) }))
            .put("commits", JSONArray(places.commits.map(commit))).toString()
    }

    @JvmStatic fun modelsAt(root: String, commit: String): String = JSONArray(git.modelsAt(root, commit)).toString()
    @JvmStatic fun changesSince(root: String, commit: String): String = JSONObject(git.changesSince(root, commit).mapValues { it.value.id }).toString()

    @JvmStatic fun rootOf(path: String): String? = inRepository(path)?.let(git::rootOf)

    /** The file, if Facet can look for a repository around it. */
    private fun inRepository(path: String) = File(path).takeIf { storage.canReadAll() && !storage.isCopy(it) }

    @JvmStatic fun blob(root: String, sha: String, local: Boolean): ByteArray = git.blob(root, sha, local).bytes()
    @JvmStatic fun sibling(root: String, revision: String, model: String, rel: String): ByteArray = git.sibling(root, revision, model, rel).bytes()

    /** The file that a Git LFS pointer in [folder] stands for. */
    @JvmStatic fun smudge(folder: String, pointer: ByteArray): ByteArray = git.smudge(File(folder), pointer).bytes()

    private fun Content.bytes() = open().use { it.readBytes() }

    // ---- The sign-in ----

    @JvmStatic fun token(): String? = tokens.get()
    @JvmStatic fun setToken(token: String) = tokens.set(token.ifEmpty { null })

    // ---- Files, and other apps ----

    /** Lets the person choose a file, and waits for it. */
    @JvmStatic fun pick(): String? = window().pickFile()?.path
    @JvmStatic fun savePicture(name: String, png: ByteArray): String = storage.savePicture(name, png)
    @JvmStatic fun showFolder(path: String) = storage.showFolder(File(path))
    @JvmStatic fun askFileAccess() = window().askFileAccess()
    @JvmStatic fun shown(address: String, onDisk: Boolean) = window().show(address, onDisk)

    /** Android asks which app opens this type, with the choice to always use it. No app may make itself the default. */
    @JvmStatic
    fun chooseDefault(path: String) {
        val file = File(path)
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(ShareProvider.offer(file), modelType(file.name))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(view)
    }

    /** The name of the app's library: "facet_app" in crates/app/Cargo.toml. */
    const val LIBRARY = "facet_app"
}
