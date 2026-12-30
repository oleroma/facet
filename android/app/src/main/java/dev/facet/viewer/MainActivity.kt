package dev.facet.viewer

import android.app.ActivityManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import dev.rune.RuneActivity
import java.io.File
import java.util.concurrent.CompletableFuture
import kotlin.concurrent.thread

/**
 * The window. Rune draws in it and Rust decides what; this finds the files that other apps hand over, and
 * passes their paths on as links, which is how Rune tells an app what to open.
 */
class MainActivity : RuneActivity() {
    private lateinit var storage: Storage

    /** Where the open model came from, to look again once Facet may read the folders. */
    @Volatile private var source: Uri? = null
    @Volatile private var shown: String? = null
    private var picking: CompletableFuture<Uri?>? = null
    private var couldReadAll = false

    override fun nativeLibraryName() = Host.LIBRARY

    override fun onCreate(savedInstanceState: Bundle?) {
        storage = Storage(this)
        couldReadAll = storage.canReadAll()
        Host.attach(this)
        super.onCreate(savedInstanceState)
        savedInstanceState?.let(::comeBack)
        thread { storage.dropOldCopies() }
    }

    /** Android ended Facet to make room and now starts it again: show the same model. */
    private fun comeBack(state: Bundle) {
        val path = state.getString(SHOWN)?.takeIf { File(it).isFile }
        val uri = state.getString(SOURCE)?.let(Uri::parse)
        if (path != null) tell(Uri.fromFile(File(path))) else uri?.let(::open)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(SOURCE, source?.toString())
        outState.putString(SHOWN, shown)
    }

    override fun onDestroy() {
        picking?.complete(null)
        super.onDestroy()
    }

    // ---- Opening ----

    /** Rune would pass on the address that the other app gave, which Rust can't read. */
    override fun dispatchViewIntent(intent: Intent?): Boolean = open(intent, Intent.ACTION_VIEW) { it.data }

    override fun dispatchShareIntent(intent: Intent?): Boolean =
        open(intent, Intent.ACTION_SEND) { it.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) }

    private fun open(intent: Intent?, action: String, model: (Intent) -> Uri?): Boolean {
        if (intent?.action != action || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return false
        open(model(intent) ?: return false)
        return true
    }

    /** Finds the file behind [uri] and shows it. */
    private fun open(uri: Uri) {
        thread {
            val answer = try {
                Uri.fromFile(storage.resolve(uri)).also { source = uri }
            } catch (e: Exception) {
                Uri.Builder().scheme("facet").authority("error").appendPath(e.message ?: "The model could not be read").build()
            }
            tell(answer)
        }
    }

    /** Rust hears of this as a link that was opened. */
    private fun tell(address: Uri) = runOnUiThread { if (!isDestroyed) runeView.handleOpenUrl(address.toString()) }

    /** Lets the person choose a file, and waits for it. */
    fun pickFile(): File? {
        val answer = CompletableFuture<Uri?>()
        runOnUiThread {
            picking?.complete(null)
            picking = answer
            @Suppress("DEPRECATION") // The replacement needs AndroidX.
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), PICK)
        }
        val uri = answer.get() ?: return null
        return storage.resolve(uri).also { source = uri }
    }

    @Deprecated("The replacement needs AndroidX.")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        if (requestCode != PICK) return super.onActivityResult(requestCode, resultCode, data)
        picking?.complete(if (resultCode == RESULT_OK) data?.data else null)
        picking = null
    }

    /** The window now shows the model at [address]. One from GitHub or a zip is no file to come back to. */
    fun show(address: String, onDisk: Boolean) = runOnUiThread {
        shown = address.takeIf { onDisk }
        if (!onDisk) source = null
        val name = address.substringAfterLast('/')
        title = name
        setTaskDescription(ActivityManager.TaskDescription.Builder().setLabel(name).build())
    }

    // ---- All files access ----

    fun askFileAccess() = runOnUiThread {
        val own = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.fromParts("package", packageName, null))
        try {
            startActivity(own)
        } catch (_: ActivityNotFoundException) {
            startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
        }
    }

    override fun onResume() {
        super.onResume()
        if (storage.canReadAll() == couldReadAll) return
        couldReadAll = storage.canReadAll()
        // The model may have been opened as a copy; now its own folder can be read.
        source?.let(::open) ?: tell(Uri.parse("facet://access"))
    }

    private companion object {
        /** Rune's own requests start at 0x5255. */
        const val PICK = 1
        const val SOURCE = "source"
        const val SHOWN = "shown"
    }
}
