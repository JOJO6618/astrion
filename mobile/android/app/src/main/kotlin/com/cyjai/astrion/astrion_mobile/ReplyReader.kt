package com.cyjai.astrion.astrion_mobile

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import android.view.View
import android.view.ViewGroup
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.BaseAdapter
import android.widget.ImageView
import android.widget.ListView
import android.widget.TextView
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.StandardMessageCodec
import io.flutter.plugin.platform.PlatformView
import io.flutter.plugin.platform.PlatformViewFactory
import java.io.ByteArrayInputStream
import java.io.File
import java.util.concurrent.Executors

class ReplyReaderFactory(private val messenger: BinaryMessenger) : PlatformViewFactory(StandardMessageCodec.INSTANCE) {
    companion object { const val TYPE = "com.cyjai.astrion.mobile/reader" }
    override fun create(context: Context, viewId: Int, args: Any?): PlatformView {
        val options = args as? Map<*, *>
        val bytes = options?.get("pdf") as? ByteArray
        val path = options?.get("pdfFile") as? String
        if (path != null || bytes != null) {
            return DocumentReader(context, bytes, path, options?.get("page") as? Int ?: 1)
        }
        return ReplyReader(context, MethodChannel(messenger, "$TYPE/$viewId"))
    }
}

@SuppressLint("SetJavaScriptEnabled")
private class ReplyReader(context: Context, private val channel: MethodChannel) : PlatformView {
    private var ready = false
    private var pending: String? = null
    private val reader = WebView(context).apply {
        setBackgroundColor(Color.TRANSPARENT)
        settings.apply {
            // Only the packaged shell and its opaque, CSP-restricted child run.
            javaScriptEnabled = true
            javaScriptCanOpenWindowsAutomatically = false
            allowFileAccess = false
            allowContentAccess = false
            blockNetworkLoads = true
            domStorageEnabled = false
            setGeolocationEnabled(false)
            setSupportMultipleWindows(false)
            mediaPlaybackRequiresUserGesture = true
        }
        isLongClickable = false
        webViewClient = object : WebViewClient() {
            override fun onPageFinished(view: WebView, url: String?) {
                ready = true
                flush()
            }
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
                request.url.toString() !in setOf("about:blank", "about:srcdoc")
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                if (request.url.scheme in setOf("data", "blob", "about")) return null
                return WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(byteArrayOf()))
            }
        }
        webChromeClient = object : WebChromeClient() {
            override fun onReceivedTitle(view: WebView, title: String?) {
                if (title != null && title.length < 64 && title.startsWith("astrion-")) {
                    channel.invokeMethod("size", title)
                }
            }
        }
    }
    init {
        channel.setMethodCallHandler { call, result ->
            val payload = call.arguments as? String ?: return@setMethodCallHandler result.notImplemented()
            when (call.method) {
                "render" -> {
                    ready = false
                    pending = null
                    reader.loadDataWithBaseURL(null, payload, "text/html", "UTF-8", null)
                }
                "update" -> {
                    pending = payload
                    flush()
                }
                else -> return@setMethodCallHandler result.notImplemented()
            }
            result.success(null)
        }
    }
    private fun flush() {
        if (!ready) return
        val payload = pending ?: return
        pending = null
        val data = android.util.Base64.encodeToString(payload.toByteArray(Charsets.UTF_8), android.util.Base64.NO_WRAP)
        reader.evaluateJavascript("window.astrionUpdate('$data')", null)
    }
    override fun getView(): View = reader
    override fun dispose() {
        channel.setMethodCallHandler(null)
        pending = null
        reader.stopLoading()
        reader.webChromeClient = null
        reader.destroy()
    }
}

/// The preview route owns downloaded files until dismissal. Only the in-memory
/// entry point needs a separate seekable copy for PdfRenderer.
private class DocumentReader(context: Context, bytes: ByteArray?, path: String?, page: Int) : PlatformView {
    private val list = ListView(context)
    private val worker = Executors.newSingleThreadExecutor()
    private var pdf: PdfRenderer? = null
    @Volatile private var closed = false
    init {
        val error = TextView(context).apply { text = "PDF"; gravity = android.view.Gravity.CENTER }
        list.addFooterView(error, null, false)
        worker.execute {
            val document = runCatching {
                val file = if (path != null) {
                    val root = File(context.cacheDir, "astrion-transfers-v1").canonicalFile
                    File(path).canonicalFile.also {
                        require(it.parentFile?.parentFile == root && it.parentFile?.name?.startsWith("file-") == true && it.isFile)
                    }
                } else File.createTempFile("preview", ".pdf", context.cacheDir)
                try {
                    if (path == null) file.writeBytes(requireNotNull(bytes))
                    val fd = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
                    try { PdfRenderer(fd) } catch (failure: Exception) { fd.close(); throw failure }
                } finally { if (path == null) file.delete() }
            }.getOrNull()
            pdf = document
            val pages = document?.pageCount ?: 0
            list.post {
                if (closed) return@post
                if (pages == 0) { error.text = "PDF ⚠"; return@post }
                list.removeFooterView(error)
                list.adapter = object : BaseAdapter() {
                    override fun getCount() = pages
                    override fun getItem(position: Int) = position
                    override fun getItemId(position: Int) = position.toLong()
                    override fun getView(position: Int, recycled: View?, parent: ViewGroup): View {
                        val image = recycled as? ImageView ?: ImageView(context).apply {
                            adjustViewBounds = true
                            scaleType = ImageView.ScaleType.FIT_CENTER
                            setBackgroundColor(Color.WHITE)
                        }
                        image.setImageDrawable(null)
                        image.minimumHeight = (parent.width.coerceAtLeast(400) * 0.6).toInt()
                        val token = Any()
                        image.tag = token
                        val width = parent.width.coerceIn(640, 1600)
                        if (!closed) worker.execute {
                            if (closed || image.tag !== token) return@execute
                            val bitmap = runCatching {
                                document!!.openPage(position).use { sheet ->
                                    val height = (width.toDouble() * sheet.height / sheet.width).toInt().coerceIn(1, 3200)
                                    Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also {
                                        it.eraseColor(Color.WHITE)
                                        sheet.render(it, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                                    }
                                }
                            }.getOrNull()
                            list.post { if (!closed && image.tag === token) image.setImageBitmap(bitmap) }
                        }
                        return image
                    }
                }
                list.setSelection((page - 1).coerceIn(0, pages - 1))
            }
        }
    }
    override fun getView(): View = list
    override fun dispose() {
        closed = true
        list.adapter = null
        worker.execute { pdf?.close() }
        worker.shutdown()
    }
}
