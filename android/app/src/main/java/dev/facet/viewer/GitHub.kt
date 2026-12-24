package dev.facet.viewer

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.io.IOException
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
        if (token == null) throw IOException("401 Sign in to GitHub first")
        val connection = URI("https://api.github.com$path").toURL().openConnection() as HttpURLConnection
        connection.connectTimeout = TIMEOUT_MS
        connection.readTimeout = TIMEOUT_MS
        connection.setRequestProperty("Authorization", "Bearer $token")
        connection.setRequestProperty("Accept", accept ?: "application/vnd.github+json")
        connection.setRequestProperty("User-Agent", "Facet")
        connection.setRequestProperty("X-GitHub-Api-Version", "2022-11-28")
        if (query != null) {
            connection.requestMethod = "POST"
            connection.doOutput = true
            connection.outputStream.use { it.write(query.toByteArray()) }
        }
        val code = connection.responseCode
        if (code != HttpURLConnection.HTTP_OK) {
            val answer = connection.errorStream?.use { it.readBytes().toString(Charsets.UTF_8) }.orEmpty()
            throw IOException("$code $answer")
        }
        return Content(connection.contentLengthLong) { connection.inputStream }
    }

    private companion object {
        const val TIMEOUT_MS = 30_000
    }
}
