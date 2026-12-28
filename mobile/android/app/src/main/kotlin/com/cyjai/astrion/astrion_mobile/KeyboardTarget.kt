package com.cyjai.astrion.astrion_mobile

import android.app.Activity
import android.os.Build
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel

/** Observe the layout pass that precedes the IME animation. A zero-size sibling
 * leaves FlutterView's own inset listeners and keyboard animation untouched. */
internal class KeyboardTarget(private val activity: Activity, messenger: BinaryMessenger) :
    EventChannel.StreamHandler {
    private val channel = EventChannel(messenger, "com.cyjai.astrion.mobile/keyboard")
    private var probe: View? = null

    init {
        channel.setStreamHandler(this)
    }

    override fun onListen(arguments: Any?, events: EventChannel.EventSink) {
        detach()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            events.endOfStream()
            return
        }
        var last = -1
        val marker = View(activity).apply {
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            setOnApplyWindowInsetsListener { view, insets ->
                val height = insets.getInsets(WindowInsets.Type.ime()).bottom
                if (height != last) {
                    last = height
                    events.success(mapOf("target" to height / view.resources.displayMetrics.density.toDouble()))
                }
                insets
            }
        }
        probe = marker
        activity.addContentView(marker, ViewGroup.LayoutParams(0, 0))
        marker.requestApplyInsets()
    }

    override fun onCancel(arguments: Any?) = detach()

    private fun detach() {
        val view = probe ?: return
        view.setOnApplyWindowInsetsListener(null)
        (view.parent as? ViewGroup)?.removeView(view)
        probe = null
    }

    fun dispose() {
        detach()
        channel.setStreamHandler(null)
    }
}
