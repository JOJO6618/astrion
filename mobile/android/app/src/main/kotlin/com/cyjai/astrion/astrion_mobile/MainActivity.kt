package com.cyjai.astrion.astrion_mobile

import android.Manifest
import android.content.Intent
import android.os.Build
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private var channel: MethodChannel? = null
    private var current: String? = null
    private var permission: MethodChannel.Result? = null
    private var keyboardTarget: KeyboardTarget? = null
    private var updates: UpdateBridge? = null
    private val alerts by lazy { AlertSettings(applicationContext) }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) updates?.resume()
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        updates = UpdateBridge(this, flutterEngine.dartExecutor.binaryMessenger)
        keyboardTarget = KeyboardTarget(this, flutterEngine.dartExecutor.binaryMessenger)
        AppIcons(applicationContext).register(flutterEngine.dartExecutor.binaryMessenger)
        HistoryCipher.register(flutterEngine.dartExecutor.binaryMessenger)
        VideoCover.register(flutterEngine.dartExecutor.binaryMessenger)
        flutterEngine.platformViewsController.registry.registerViewFactory(
            ReplyReaderFactory.TYPE, ReplyReaderFactory(flutterEngine.dartExecutor.binaryMessenger)
        )
        channel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, ALERT_CHANNEL).apply {
            setMethodCallHandler { call, result ->
                if (call.method == "clear") {
                    current = null
                    alerts.forget()
                    result.success(null)
                    return@setMethodCallHandler
                }
                val scope = call.argument<String>("scope")
                if (scope == null || !DIGEST.matches(scope)) {
                    result.success(false)
                    return@setMethodCallHandler
                }
                when (call.method) {
                    "start" -> {
                        current = scope
                        val enabled = alerts.attach(scope)
                        val route = if (enabled) alerts.consume(intent) else null
                        result.success(mapOf("enabled" to enabled, "route" to route))
                    }
                    "enable" -> {
                        val on = call.argument<Boolean>("enabled") == true
                        if (current != scope || permission != null) {
                            result.success(false)
                        } else if (on && Build.VERSION.SDK_INT >= 33 && !alerts.allowed()) {
                            permission = result
                            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 4160)
                        } else {
                            result.success(alerts.setEnabled(scope, on))
                        }
                    }
                    "baseline" -> {
                        val value = call.argument<String>("value")
                        if (value != null) alerts.save(scope, value)
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            }
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        if (requestCode != 4160) {
            super.onRequestPermissionsResult(requestCode, permissions, grantResults)
            return
        }
        val result = permission ?: return
        permission = null
        result.success(current?.let { alerts.setEnabled(it, true) } ?: false)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (current == alerts.scope && current != null) {
            alerts.consume(intent)?.let { channel?.invokeMethod("tap", it) }
        }
    }

    override fun onStart() {
        super.onStart()
        AlertSettings.visible = true
        alerts.foreground()
    }

    override fun onStop() {
        super.onStop()
        AlertSettings.visible = false
        if (!isChangingConfigurations) alerts.afterExit()
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        updates?.dispose()
        updates = null
        keyboardTarget?.dispose()
        keyboardTarget = null
        permission?.success(false)
        permission = null
        current = null
        channel?.setMethodCallHandler(null)
        channel = null
        super.cleanUpFlutterEngine(flutterEngine)
    }
}
