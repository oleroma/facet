package dev.facet.viewer

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URI
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** The person's GitHub token, encrypted with a key that never leaves the phone's key store. */
class TokenStore(private val file: File) {
    @Volatile private var known: String? = null

    fun get(): String? = known ?: read().also { known = it }

    fun set(token: String?) {
        known = token
        if (token == null) {
            file.delete()
            return
        }
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key()) }
        file.writeBytes(cipher.iv + cipher.doFinal(token.toByteArray()))
    }

    private fun read(): String? {
        if (!file.exists()) return null
        return try {
            val bytes = file.readBytes()
            val cipher = Cipher.getInstance(CIPHER)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, bytes, 0, IV_SIZE))
            cipher.doFinal(bytes, IV_SIZE, bytes.size - IV_SIZE).toString(Charsets.UTF_8)
        } catch (_: GeneralSecurityException) {
            // The key is gone, for example after a restore on another phone: sign in again.
            null
        }
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(KEY_STORE).apply { load(null) }
        (store.getKey(KEY_NAME, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(KEY_NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEY_STORE).apply { init(spec) }.generateKey()
    }

    private companion object {
        const val KEY_STORE = "AndroidKeyStore"
        const val KEY_NAME = "github"
        const val CIPHER = "AES/GCM/NoPadding"
        const val IV_SIZE = 12
        const val TAG_BITS = 128
    }
}

/** Requests to GitHub's API. The page asks for them by path and never sees the token. */
class GitHub(private val tokens: TokenStore) {

    /** Reads [path], or sends [query] to it when there is one. Only GraphQL queries are sent, so nothing is ever changed. */
    fun request(path: String, accept: String?, query: String?, token: String? = tokens.get()): Content {
        if (!path.startsWith("/")) throw IOException("Bad address")
        if (query != null && path != "/graphql") throw IOException("Not allowed")
        // Public repositories can be read without a sign-in, but GraphQL can't.
        if (query != null && token == null) throw IOException("401 Sign in to GitHub first")
        val connection = connect(path, accept ?: JSON, token)
        if (query != null) {
            connection.requestMethod = "POST"
            connection.doOutput = true
            connection.outputStream.use { it.write(query.toByteArray()) }
        }
        checkAnswer(connection)
        return Content(connection.contentLengthLong) { connection.inputStream }
    }

    /** A file of a release or a build. GitHub sends it from another server, which must not get the token. */
    fun file(path: String): InputStream {
        val connection = connect(path, if ("/releases/" in path) "application/octet-stream" else JSON, tokens.get())
        connection.instanceFollowRedirects = false
        val next = connection.getHeaderField("Location")
        if (connection.responseCode !in REDIRECTS || next == null) {
            checkAnswer(connection)
            return connection.inputStream
        }
        connection.disconnect()
        val address = URI(next)
        if (address.scheme != "https") throw IOException("The download's address is not https")
        val storage = open(address)
        checkAnswer(storage)
        return storage.inputStream
    }

    private fun connect(path: String, accept: String, token: String?): HttpURLConnection {
        if (!path.startsWith("/")) throw IOException("Bad address")
        return open(URI("https://api.github.com$path")).apply {
            if (token != null) setRequestProperty("Authorization", "Bearer $token")
            setRequestProperty("Accept", accept)
            setRequestProperty("X-GitHub-Api-Version", "2022-11-28")
        }
    }

    private fun open(address: URI) = (address.toURL().openConnection() as HttpURLConnection).apply {
        connectTimeout = TIMEOUT_MS
        readTimeout = TIMEOUT_MS
        setRequestProperty("User-Agent", "Facet")
    }

    private fun checkAnswer(connection: HttpURLConnection) {
        val code = connection.responseCode
        if (code == HttpURLConnection.HTTP_OK) return
        val answer = connection.errorStream?.use { it.readBytes().toString(Charsets.UTF_8) }.orEmpty()
        throw IOException("$code $answer")
    }

    private companion object {
        const val JSON = "application/vnd.github+json"
        val REDIRECTS = 301..308
        const val TIMEOUT_MS = 30_000
    }
}
