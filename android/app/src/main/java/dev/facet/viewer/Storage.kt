package dev.facet.viewer

import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.system.ErrnoException
import android.system.Os
import java.io.File
import java.io.IOException
import java.util.UUID

/** Files on the phone: finding where a shared model really is, and handing pictures out. */
class Storage(private val context: Context) {
    private val copies = File(context.cacheDir, "opened")

    fun canReadAll() = Environment.isExternalStorageManager()

    /** Was this model handed over as a copy, without the folder it came from? */
    fun isCopy(file: File) = isInside(copies, file)

    /** The model behind [uri] in shared storage, or else a copy of it. */
    fun resolve(uri: Uri): File {
        if (uri.scheme == "file") return File(uri.path ?: throw IOException("Bad address"))
        val descriptor = context.contentResolver.openFileDescriptor(uri, "r") ?: throw IOException("The other app did not hand over the file")
        return descriptor.use { realFile(it) ?: copy(uri, it) }
    }

    /** With All files access, the path of an open file leads to its folder, and so to its history and textures. */
    private fun realFile(descriptor: ParcelFileDescriptor): File? {
        if (!canReadAll()) return null
        val path = try { Os.readlink("/proc/self/fd/${descriptor.fd}") } catch (_: ErrnoException) { return null }
        val file = File(appPath(path))
        return file.takeIf { it.path.startsWith("/storage/") && (isModel(it.name) || isZip(it.name)) && it.canRead() && it.length() == descriptor.statSize }
    }

    private fun copy(uri: Uri, descriptor: ParcelFileDescriptor): File {
        val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: uri.lastPathSegment
        val target = File(copies, "${UUID.randomUUID()}/${modelName(name, context.contentResolver.getType(uri))}")
        if (!isModel(target.name) && !isZip(target.name)) throw IOException("Facet cannot open ${target.name}")
        target.parentFile!!.mkdirs()
        ParcelFileDescriptor.AutoCloseInputStream(descriptor.dup()).use { from -> target.outputStream().use { from.copyTo(it) } }
        return target
    }

    /** Copies from earlier days, which no window shows any more. */
    fun dropOldCopies() {
        val limit = System.currentTimeMillis() - COPY_LIFETIME_MS
        copies.listFiles().orEmpty().filter { it.lastModified() < limit }.forEach { it.deleteRecursively() }
    }

    /** Saves to the Facet album in Pictures and returns where. */
    fun savePicture(name: String, png: ByteArray): String {
        val folder = "${Environment.DIRECTORY_PICTURES}/Facet"
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, name)
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, folder)
            put(MediaStore.Images.Media.IS_PENDING, 1)
        }
        val resolver = context.contentResolver
        val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: throw IOException("The picture could not be saved")
        try {
            (resolver.openOutputStream(uri) ?: throw IOException("The picture could not be saved")).use { it.write(png) }
            resolver.update(uri, ContentValues().apply { put(MediaStore.Images.Media.IS_PENDING, 0) }, null, null)
        } catch (e: IOException) {
            resolver.delete(uri, null, null)
            throw e
        }
        return "$folder/$name"
    }

    /** Opens the phone's file manager in the model's folder. */
    fun showFolder(file: File) {
        val folder = file.parentFile ?: return
        val volume = context.getSystemService(StorageManager::class.java).getStorageVolume(folder)
        val root = volume?.directory ?: throw IOException("Another app handed over this model, so its folder is not known")
        val id = "${if (volume.isPrimary) "primary" else volume.uuid}:${folder.relativeTo(root).path}"
        val uri = DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", id)
        val show = Intent(Intent.ACTION_VIEW).setDataAndType(uri, DocumentsContract.Document.MIME_TYPE_DIR).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        try {
            context.startActivity(show)
        } catch (_: ActivityNotFoundException) {
            throw IOException("No file manager here can show a folder")
        }
    }

    private companion object {
        const val COPY_LIFETIME_MS = 7L * 24 * 60 * 60 * 1000
    }
}
