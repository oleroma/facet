package dev.facet.viewer

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** Lends other apps the open model and the copied picture. They can read only the files offered here. */
class ShareProvider : ContentProvider() {
    override fun onCreate() = true

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw FileNotFoundException("Read only")
        return ParcelFileDescriptor.open(fileOf(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri): String {
        val name = uri.lastPathSegment.orEmpty()
        return if (name.endsWith(".png")) "image/png" else modelType(name)
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, order: String?): Cursor {
        val file = fileOf(uri)
        val values = mapOf(OpenableColumns.DISPLAY_NAME to file.name, OpenableColumns.SIZE to file.length())
        val columns = (projection?.toList() ?: values.keys).filter { it in values }
        return MatrixCursor(columns.toTypedArray()).apply { addRow(columns.map { values[it] }) }
    }

    private fun fileOf(uri: Uri): File {
        val key = uri.pathSegments.firstOrNull() ?: throw FileNotFoundException()
        val file = if (key == PICTURE) pictureFile(context!!) else offered[key]
        return file?.takeIf { it.isFile } ?: throw FileNotFoundException("No longer offered")
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0

    companion object {
        private const val PICTURE = "picture"
        private val offered = ConcurrentHashMap<String, File>()

        private fun address(key: String, name: String): Uri =
            Uri.Builder().scheme("content").authority("dev.facet.viewer.share").appendPath(key).appendPath(name).build()

        fun offer(file: File): Uri = address(UUID.randomUUID().toString().also { offered[it] = file }, file.name)

        /** The last copied picture. It is kept, so the clipboard still works after Facet has closed. */
        fun pictureFile(context: Context) = File(context.filesDir, "copied.png")
        fun picture(): Uri = address(PICTURE, "Facet.png")
    }
}
