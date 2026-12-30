package dev.facet.viewer

import android.util.Base64
import android.util.Log
import android.webkit.JavascriptInterface
import android.webkit.MimeTypeMap
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/**
 * What the page can ask for: the same calls that electron/main.cjs answers on Windows. The page's half
 * is src/host-android.ts. Answers come back as JSON; bytes are left at an address that the page fetches,
 * and bytes from the page come in pieces of base64, because nothing else passes through a web view.
 */
class Bridge(private val activity: MainActivity, private val web: WebView, private val storage: Storage) {
    private val tokens = TokenStore(File(activity.filesDir, "github"))
    private val github = GitHub(tokens)
    private val lfs = LfsStore(File(activity.cacheDir, "lfs"), tokens::get)
    private val git = GitHistory(lfs)
    private val downloads = Downloads(File(activity.cacheDir, "downloads"), fetch = github::file) { path, got ->
        send("download", JSONObject().put("path", path).put("got", got).toString())
    }
    private val thumbs = File(activity.cacheDir, "thumbs")
    private val workers = Executors.newCachedThreadPool()
    private val ready = ConcurrentHashMap<String, Content>()
    private val uploads = ConcurrentHashMap<String, ByteArrayOutputStream>()
    /** The page may only read models, and companions beside a model it has opened. */
    private val folders: MutableSet<File> = ConcurrentHashMap.newKeySet()

    fun close() {
        workers.shutdownNow()
    }

    fun send(event: String, value: String? = null) {
        val call = "facetEvent(${JSONObject.quote(event)}, ${value?.let(JSONObject::quote)})"
        activity.runOnUiThread { web.evaluateJavascript(call, null) }
    }

    // ---- From the page ----

    @JavascriptInterface
    fun call(id: Int, name: String, args: String) {
        workers.execute {
            val (ok, result) = try {
                true to pack(answer(name, JSONArray(args)))
            } catch (e: Exception) {
                Log.w("Facet", "$name failed", e)
                false to JSONObject.quote(e.message ?: "Something went wrong")
            } catch (e: OutOfMemoryError) {
                Log.w("Facet", "$name failed", e)
                false to JSONObject.quote("This needs more memory than the phone has free")
            }
            activity.runOnUiThread { web.evaluateJavascript("facetReply($id, $ok, $result)", null) }
        }
    }

    /** One piece of what a later call sends, named [key]. */
    @JavascriptInterface
    fun upload(key: String, piece: String) {
        uploads.getOrPut(key) { ByteArrayOutputStream() }.write(Base64.decode(piece, Base64.DEFAULT))
    }

    private fun pack(answer: Any?): String = when (answer) {
        null, Unit -> "null"
        is Content -> {
            val key = UUID.randomUUID().toString()
            ready[key] = answer
            JSONObject().put("\$data", key).toString()
        }
        is String -> JSONObject.quote(answer)
        else -> answer.toString()
    }

    private fun answer(name: String, args: JSONArray): Any? = when (name) {
        "ready" -> JSONObject().put("file", activity.start(this)?.path ?: JSONObject.NULL).put("version", activity.version())
        "open" -> activity.pickFile()?.path
        "read" -> read(File(args.getString(0)), main = args.getBoolean(1))
        "readSibling" -> content(sibling(File(args.getString(0)), args.getString(1)))
        "history" -> history(File(args.getString(0)))
        "models" -> models(File(args.getString(0)))
        "changes" -> changes(File(args.getString(0)))
        "blob" -> git.blob(args.getString(0), args.getString(1), local = args.optBoolean(2))
        "blobSibling" -> git.sibling(args.getString(0), args.getString(1), args.getString(2), args.getString(3))
        "folder" -> JSONArray(storage.modelsBeside(File(args.getString(0))).map { it.path })
        "cacheGet" -> cached(args.getString(0)).takeIf { it.isFile }?.let(::content)
        "cachePut" -> keep(cached(args.getString(0)), uploaded(args.getString(1)))
        "cacheHas" -> args.getJSONArray(0).let { keys -> JSONArray((0 until keys.length()).map { cached(keys.getString(it)).isFile }) }
        "saveImage" -> storage.savePicture(args.getString(0), uploaded(args.getString(1)))
        "copyImage" -> storage.copyPicture(uploaded(args.getString(0)))
        "reveal" -> storage.showFolder(File(args.getString(0)))
        "makeDefault" -> activity.chooseDefault(File(args.getString(0)))
        "newWindow" -> activity.newWindow()
        "titleBar" -> activity.colorBars(dark = args.getBoolean(0))
        "fullscreen" -> activity.toggleFullscreen()
        "askFileAccess" -> activity.askFileAccess()
        "handlesBack" -> activity.handleBack(args.getBoolean(0))
        "openUrl" -> activity.openPage(args.getString(0))
        "github" -> github.request(args.getString(0), args.textOrNull(1), args.textOrNull(2))
        "githubSignedIn" -> signedIn(tokens.get())
        "githubSignIn" -> signIn(args.textOrNull(0))
        "githubSignOut" -> tokens.set(null)
        "githubLfs" -> githubLfs(args.getString(0), LfsPointer(args.getString(1), args.getLong(2)))
        "download" -> downloads.get(args.getString(0))
        "stopDownload" -> downloads.stop(args.getString(0))
        "part" -> part(downloads.file(args.getString(0)), args.getLong(1), args.getInt(2))
        "showing" -> activity.showOther(args.getString(0))
        else -> throw IOException("Unknown call $name")
    }

    private fun JSONArray.textOrNull(i: Int): String? = if (isNull(i)) null else getString(i)

    private fun uploaded(key: String) = uploads.remove(key)?.toByteArray() ?: throw IOException("Nothing was sent")

    private fun content(file: File): Content {
        if (!file.isFile) throw FileNotFoundException("${file.name} is not there any more")
        return Content(file.length()) { file.inputStream() }
    }

    private fun read(file: File, main: Boolean): JSONObject {
        if (!isModel(file.name)) throw IOException("Not a model file")
        if (main) activity.show(file)
        file.absoluteFile.parentFile?.let(folders::add)
        return JSONObject().put("data", JSONObject(pack(content(file)))).put("mtime", file.lastModified()).put("size", file.length())
    }

    private fun part(file: File, start: Long, length: Int): JSONObject {
        val bytes = readPart(file, start, length)
        return JSONObject().put("data", JSONObject(pack(Content(bytes.size.toLong()) { ByteArrayInputStream(bytes) }))).put("size", file.length())
    }

    private fun sibling(model: File, rel: String): File {
        val file = File(model.parentFile, rel)
        if (folders.none { isInside(it, file) }) throw IOException("Not allowed: $rel")
        return file
    }

    private fun history(file: File): JSONObject {
        val none = { reason: String -> JSONObject().put("repo", JSONObject().put("ok", false).put("reason", reason)).put("revisions", JSONArray()).put("dirty", false) }
        if (!storage.canReadAll()) return none("no-access")
        if (storage.isCopy(file)) return none("copy")
        val history = git.history(file) ?: return none("no-repo")
        val repo = history.repo
        return JSONObject()
            .put("repo", JSONObject().put("ok", true).put("root", repo.root).put("rel", repo.rel).put("branch", repo.branch).put("tracked", repo.tracked).put("web", repo.web ?: JSONObject.NULL))
            .put("revisions", JSONArray(history.revisions.map(::revision)))
            .put("dirty", history.dirty).put("truncated", history.truncated)
    }

    private fun models(file: File): JSONObject? {
        if (!storage.canReadAll() || storage.isCopy(file)) return null
        val models = git.models(file) ?: return null
        return JSONObject().put("root", models.root).put("paths", JSONArray(models.paths))
    }

    private fun changes(file: File): JSONObject? {
        if (!storage.canReadAll() || storage.isCopy(file)) return null
        val changes = git.changes(file) ?: return null
        return JSONObject().put("root", changes.root).put("files", JSONObject(changes.files.mapValues { it.value.id }))
    }

    private fun revision(r: Revision) = JSONObject()
        .put("hash", r.hash).put("author", r.author).put("date", r.date).put("subject", r.subject).put("body", r.body).put("refs", JSONArray(r.refs))
        .put("blob", r.blob).put("status", r.status).put("path", r.path).put("from", r.from ?: JSONObject.NULL).put("size", r.size)

    private fun cached(key: String): File {
        if (!CACHE_KEY.matches(key)) throw IOException("Bad cache key")
        return File(thumbs, "${key.take(2)}/$key")
    }

    private fun keep(file: File, bytes: ByteArray) {
        file.parentFile!!.mkdirs()
        // Written aside first, so that half a file is never left when Android ends the app.
        val aside = File(file.path + "." + UUID.randomUUID())
        aside.writeBytes(bytes)
        if (!aside.renameTo(file)) throw IOException("Could not keep ${file.name}")
    }

    /** A token of the newer kind is made for chosen repositories; any other sign-in reaches all of them. */
    private fun signedIn(token: String?): Any = when {
        token == null -> false
        token.startsWith("github_pat_") -> "chosen"
        else -> "all"
    }

    /** Keeps the token only if GitHub accepts it. */
    private fun signIn(token: String?) {
        val typed = token?.trim().orEmpty()
        if (typed.isEmpty()) throw IOException("Paste a token first")
        if (!TOKEN.matches(typed)) throw IOException("That does not look like a GitHub token")
        github.request("/user", null, null, typed).open().close()
        tokens.set(typed)
    }

    private fun githubLfs(name: String, pointer: LfsPointer): Content {
        if (!REPOSITORY.matches(name) || !LFS_ID.matches(pointer.oid)) throw IOException("Bad address")
        return content(lfs.download(LfsStore.githubServer(name), pointer))
    }

    // ---- To the page ----

    /** Answers every request of the page: its own files, and the bytes that calls have left ready. Nothing goes to the network. */
    fun serve(request: WebResourceRequest): WebResourceResponse {
        val path = request.url.path.orEmpty()
        return when {
            request.url.host != HOST -> missing()
            path.startsWith(DATA) -> ready.remove(path.removePrefix(DATA))?.let { respond("application/octet-stream", it) } ?: missing()
            else -> asset(path.removePrefix("/"))
        }
    }

    private fun asset(path: String): WebResourceResponse = try {
        val bytes = activity.assets.open(path).use { it.readBytes() }
        val ending = path.substringAfterLast('.')
        respond(ASSET_TYPES[ending] ?: MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending) ?: "application/octet-stream", Content(bytes.size.toLong()) { ByteArrayInputStream(bytes) })
    } catch (_: IOException) {
        missing()
    }

    private fun respond(type: String, content: Content): WebResourceResponse {
        val stream = try { content.open() } catch (_: IOException) { return missing() }
        val headers = if (content.size >= 0) mapOf("Content-Length" to content.size.toString()) else emptyMap()
        return WebResourceResponse(type, if (type.startsWith("text/")) "utf-8" else null, 200, "OK", headers + ("Cache-Control" to "no-store"), stream)
    }

    private fun missing() = WebResourceResponse("text/plain", "utf-8", 404, "Not Found", emptyMap(), ByteArrayInputStream(ByteArray(0)))

    companion object {
        /** Reserved by Android for files inside an app, so it is never a real website. */
        const val HOST = "appassets.androidplatform.net"
        const val PAGE = "https://$HOST/index.html"
        private const val DATA = "/data/"
        private val CACHE_KEY = Regex("^[\\w.-]{8,200}$")
        private val TOKEN = Regex("^\\w{20,300}$")
        private val REPOSITORY = Regex("^[\\w.-]+/[\\w.-]+$")
        private val LFS_ID = Regex("^[0-9a-f]{64}$")
        private val ASSET_TYPES = mapOf("html" to "text/html", "js" to "text/javascript", "css" to "text/css", "wasm" to "application/wasm", "woff2" to "font/woff2", "json" to "application/json")
    }
}
