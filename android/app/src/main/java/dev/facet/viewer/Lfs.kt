package dev.facet.viewer

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URI
import java.security.MessageDigest
import org.eclipse.jgit.lib.Config
import org.eclipse.jgit.lib.Repository
import org.json.JSONArray
import org.json.JSONObject

/** What git stores in place of a file that Git LFS keeps elsewhere. */
data class LfsPointer(val oid: String, val size: Long) {
    companion object {
        const val MAX_SIZE = 1024
        private const val HEADER = "version https://git-lfs.github.com/spec/"
        private val OID = Regex("^oid sha256:([0-9a-f]{64})$", RegexOption.MULTILINE)
        private val SIZE = Regex("^size (\\d+)$", RegexOption.MULTILINE)

        fun parse(bytes: ByteArray): LfsPointer? {
            val text = bytes.toString(Charsets.UTF_8)
            if (!text.startsWith(HEADER)) return null
            val oid = OID.find(text)?.groupValues?.get(1) ?: return null
            return LfsPointer(oid, SIZE.find(text)?.groupValues?.get(1)?.toLongOrNull() ?: return null)
        }
    }
}

fun sha256(input: InputStream): String {
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(1 shl 16)
    while (true) {
        val n = input.read(buffer)
        if (n < 0) break
        digest.update(buffer, 0, n)
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
}

/** Files kept in Git LFS: from the repository's own store, or downloaded once into [cache]. */
class LfsStore(private val cache: File, private val github: () -> String?) {

    fun get(repo: Repository, pointer: LfsPointer): File {
        local(repo, pointer)?.let { return it }
        val server = server(repo) ?: throw IOException("$NOT_AVAILABLE The repository has no server to get it from.")
        return download(server, pointer)
    }

    /** The file if it is already here. */
    fun local(repo: Repository, pointer: LfsPointer): File? {
        val name = "${pointer.oid.substring(0, 2)}/${pointer.oid.substring(2, 4)}/${pointer.oid}"
        return listOf(File(repo.commonDirectory, "lfs/objects/$name"), File(cache, pointer.oid)).find { it.length() == pointer.size }
    }

    /** [server] is an address that ends in info/lfs. */
    fun download(server: String, pointer: LfsPointer): File {
        val file = File(cache, pointer.oid)
        if (file.length() == pointer.size) return file
        try {
            val (address, headers) = locate(server, pointer)
            fetch(address, headers, pointer, file)
        } catch (e: IOException) {
            throw IOException("$NOT_AVAILABLE ${e.message}", e)
        }
        return file
    }

    private fun server(repo: Repository): String? {
        val own = File(repo.workTree, ".lfsconfig").takeIf { it.isFile }?.let { file -> Config().apply { fromText(file.readText()) } }
        val url = repo.config.getString("lfs", null, "url") ?: own?.getString("lfs", null, "url")
        if (url != null) return url.trimEnd('/')
        val remote = repo.remoteUrl() ?: return null
        githubName(remote)?.let { return githubServer(it) }
        return remote.takeIf { it.startsWith("https://") }?.let { "${it.trimEnd('/').removeSuffix(".git")}.git/info/lfs" }
    }

    /** Asks the server where the file is, and which headers the download needs. */
    private fun locate(server: String, pointer: LfsPointer): Pair<String, Map<String, String>> {
        val wanted = JSONObject().put("oid", pointer.oid).put("size", pointer.size)
        val body = JSONObject().put("operation", "download").put("transfers", JSONArray().put("basic")).put("objects", JSONArray().put(wanted))
        val connection = connect("$server/objects/batch")
        connection.requestMethod = "POST"
        connection.setRequestProperty("Accept", LFS_TYPE)
        connection.setRequestProperty("Content-Type", LFS_TYPE)
        signIn(connection)
        connection.doOutput = true
        connection.outputStream.use { it.write(body.toString().toByteArray()) }
        if (connection.responseCode != HttpURLConnection.HTTP_OK) throw IOException("The server answered ${connection.responseCode}.")
        val answer = JSONObject(connection.inputStream.use { it.readBytes().toString(Charsets.UTF_8) }).getJSONArray("objects").getJSONObject(0)
        val download = answer.optJSONObject("actions")?.optJSONObject("download")
            ?: throw IOException(answer.optJSONObject("error")?.optString("message") ?: "The server does not have it.")
        val headers = download.optJSONObject("header") ?: JSONObject()
        return download.getString("href") to headers.keys().asSequence().associateWith { headers.getString(it) }
    }

    private fun fetch(address: String, headers: Map<String, String>, pointer: LfsPointer, file: File) {
        val connection = connect(address)
        headers.forEach(connection::setRequestProperty)
        if (connection.responseCode != HttpURLConnection.HTTP_OK) throw IOException("The download answered ${connection.responseCode}.")
        cache.mkdirs()
        val part = File.createTempFile("part", null, cache)
        try {
            connection.inputStream.use { from -> part.outputStream().use { from.copyTo(it) } }
            if (part.inputStream().use(::sha256) != pointer.oid) throw IOException("The download is damaged.")
            if (!part.renameTo(file)) throw IOException("The download could not be kept.")
        } finally {
            part.delete()
        }
    }

    private fun connect(address: String): HttpURLConnection {
        val uri = URI(address)
        if (uri.scheme != "https") throw IOException("The server's address is not https.")
        return (uri.toURL().openConnection() as HttpURLConnection).apply {
            connectTimeout = TIMEOUT_MS
            readTimeout = TIMEOUT_MS
        }
    }

    /** The GitHub sign-in goes to github.com only, whatever address a repository names. */
    private fun signIn(connection: HttpURLConnection) {
        val token = github() ?: return
        if (connection.url.host != "github.com") return
        connection.setRequestProperty("Authorization", basicAuth(token))
    }

    companion object {
        private const val NOT_AVAILABLE = "This version is stored in Git LFS and could not be downloaded."
        private const val LFS_TYPE = "application/vnd.git-lfs+json"
        private const val TIMEOUT_MS = 30_000

        fun githubServer(name: String) = "https://github.com/$name.git/info/lfs"

        private fun basicAuth(token: String) =
            "Basic " + java.util.Base64.getEncoder().encodeToString("x-access-token:$token".toByteArray())
    }
}
