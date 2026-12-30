package dev.facet.viewer

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.DragEvent
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
import android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.TextView
import android.widget.Toast
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import java.io.File
import java.io.IOException
import java.util.concurrent.CompletableFuture
import kotlin.concurrent.thread

/** One window: a web view that shows the same page as the Windows app, and what the phone does around it. */
class MainActivity : Activity() {
    private lateinit var frame: FrameLayout
    private lateinit var storage: Storage
    private var web: WebView? = null
    private var bridge: Bridge? = null
    private var watch: FileWatch? = null

    /** Where the open model came from, to look again once Facet may read the folders. */
    @Volatile private var source: Uri? = null
    @Volatile private var shown: File? = null
    private var picking: CompletableFuture<Uri?>? = null
    private var couldReadAll = false
    private var isFullscreen = false
    private var isDark = true
    private val back = OnBackInvokedCallback { bridge?.send("back") }
    private var handlesBack = false

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        storage = Storage(this)
        couldReadAll = storage.canReadAll()
        frame = FrameLayout(this)
        frame.setOnApplyWindowInsetsListener { view, insets ->
            val edge = if (isFullscreen) insets.getInsets(WindowInsets.Type.ime())
            else insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
            view.setPadding(edge.left, edge.top, edge.right, edge.bottom)
            WindowInsets.CONSUMED
        }
        setContentView(frame)
        colorFrame()
        source = state?.getString(SOURCE)?.let(Uri::parse) ?: modelIn(intent)
        shown = state?.getString(SHOWN)?.let(::File)?.takeIf { it.isFile }
        if (webViewVersion() < OLDEST_WEBVIEW) showOldWebView() else startPage()
        thread { storage.dropOldCopies() }
    }

    private fun webViewVersion() = WebView.getCurrentWebViewPackage()?.versionName?.substringBefore('.')?.toIntOrNull() ?: 0

    private fun showOldWebView() {
        val text = TextView(this)
        text.setText(R.string.old_webview)
        text.gravity = Gravity.CENTER
        frame.addView(text)
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun startPage() {
        val view = WebView(this)
        val calls = Bridge(this, view, storage)
        view.setBackgroundColor(Color.TRANSPARENT)
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            setSupportZoom(false)
            // The page sets its own sizes; a bigger system font would break its controls.
            textZoom = 100
        }
        view.overScrollMode = View.OVER_SCROLL_NEVER
        view.addJavascriptInterface(calls, "facetAndroid")
        view.webViewClient = Client(calls)
        view.setOnDragListener { _, event -> dropped(event) }
        frame.addView(view)
        web = view
        bridge = calls
        view.loadUrl(Bridge.PAGE)
    }

    private inner class Client(private val calls: Bridge) : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse = calls.serve(request)
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true

        /** Big models can take all the memory a page may have. Start again empty, or the same model would do it again. */
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            if (view === web) {
                stopPage()
                source = null
                shown = null
                startPage()
                Toast.makeText(this@MainActivity, R.string.page_died, Toast.LENGTH_LONG).show()
            }
            return true
        }
    }

    private fun stopPage() {
        watch?.close()
        watch = null
        handleBack(false)
        bridge?.close()
        bridge = null
        web?.let {
            frame.removeView(it)
            it.destroy()
        }
        web = null
    }

    override fun onDestroy() {
        stopPage()
        picking?.complete(null)
        super.onDestroy()
    }

    override fun onSaveInstanceState(state: Bundle) {
        super.onSaveInstanceState(state)
        state.putString(SOURCE, source?.toString())
        state.putString(SHOWN, shown?.path)
    }

    // ---- Opening ----

    private fun modelIn(intent: Intent): Uri? = when (intent.action) {
        Intent.ACTION_VIEW -> intent.data
        Intent.ACTION_SEND -> intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        else -> null
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        modelIn(intent)?.let(::open)
    }

    /** Finds the file behind [uri] and shows it. */
    private fun open(uri: Uri) {
        thread {
            try {
                val file = storage.resolve(uri)
                source = uri
                bridge?.send("file", file.path)
            } catch (e: Exception) {
                bridge?.send("error", e.message)
            }
        }
    }

    /** The model this window starts with. Called once, when the page is ready. */
    fun start(calls: Bridge): File? {
        shown?.let { return it }
        val uri = source ?: return null
        return try {
            storage.resolve(uri)
        } catch (e: Exception) {
            calls.send("error", e.message ?: "The model could not be read")
            null
        }
    }

    /** [file] is now the model of this window: watch it, and name the window after it. */
    fun show(file: File) = runOnUiThread {
        if (web == null) return@runOnUiThread
        shown = file
        watch?.close()
        watch = FileWatch(file) { bridge?.send("changed", file.path) }
        nameWindow(file.name)
    }

    /** The window now shows a model from GitHub or a zip, which is no file to watch or to come back to. */
    fun showOther(name: String) = runOnUiThread {
        source = null
        shown = null
        watch?.close()
        watch = null
        nameWindow(name)
    }

    private fun nameWindow(name: String) {
        title = name
        setTaskDescription(android.app.ActivityManager.TaskDescription.Builder().setLabel(name).build())
    }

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
        val file = storage.resolve(uri)
        source = uri
        return file
    }

    @Deprecated("The replacement needs AndroidX.")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        if (request != PICK) return
        picking?.complete(if (result == RESULT_OK) data?.data else null)
        picking = null
    }

    private fun dropped(event: DragEvent): Boolean {
        if (event.action != DragEvent.ACTION_DROP) return true
        val uri = event.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri ?: return false
        requestDragAndDropPermissions(event)
        open(uri)
        return true
    }

    // ---- What the page asks for ----

    fun version(): String = packageManager.getPackageInfo(packageName, 0).versionName.orEmpty()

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
        source?.let(::open) ?: shown?.let { bridge?.send("file", it.path) }
    }

    /** Android asks which app opens this type, with the choice to always use it. No app may make itself the default. */
    fun chooseDefault(file: File) {
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(ShareProvider.offer(file), modelType(file.name))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        runOnUiThread { startActivity(view) }
    }

    fun newWindow() = runOnUiThread {
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_DOCUMENT or Intent.FLAG_ACTIVITY_MULTIPLE_TASK))
    }

    fun openPage(address: String) {
        if (!address.startsWith("https://github.com/")) throw IOException("Not allowed")
        runOnUiThread {
            try {
                startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(address)))
            } catch (_: ActivityNotFoundException) {
                bridge?.send("error", "No browser is installed")
            }
        }
    }

    fun handleBack(wanted: Boolean) = runOnUiThread {
        if (wanted == handlesBack) return@runOnUiThread
        handlesBack = wanted
        if (wanted) onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, back)
        else onBackInvokedDispatcher.unregisterOnBackInvokedCallback(back)
    }

    fun colorBars(dark: Boolean) = runOnUiThread {
        isDark = dark
        colorFrame()
    }

    private fun colorFrame() {
        val light = APPEARANCE_LIGHT_STATUS_BARS or APPEARANCE_LIGHT_NAVIGATION_BARS
        frame.setBackgroundColor(if (isDark) DARK_PANEL else LIGHT_PANEL)
        window.insetsController?.setSystemBarsAppearance(if (isDark) 0 else light, light)
    }

    fun toggleFullscreen() = runOnUiThread {
        isFullscreen = !isFullscreen
        val bars = window.insetsController ?: return@runOnUiThread
        bars.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (isFullscreen) bars.hide(WindowInsets.Type.systemBars()) else bars.show(WindowInsets.Type.systemBars())
        frame.requestApplyInsets()
    }

    private companion object {
        const val PICK = 1
        const val SOURCE = "source"
        const val SHOWN = "shown"
        /** The oldest version that has everything the page uses; see build.target in vite.config.ts. */
        const val OLDEST_WEBVIEW = 140
        /** --panel in src/ui/style.css. */
        const val DARK_PANEL = 0xFF1B1E22.toInt()
        const val LIGHT_PANEL = 0xFFF7F8F9.toInt()
    }
}
