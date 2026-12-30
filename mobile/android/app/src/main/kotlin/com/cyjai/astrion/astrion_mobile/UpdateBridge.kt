package com.cyjai.astrion.astrion_mobile

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import kotlin.concurrent.thread
import org.json.JSONObject

internal class UpdateBridge(private val activity: Activity, messenger: BinaryMessenger) {
    private val channel = MethodChannel(messenger, "astrion/remote_updates")
    private val prefs = UpdateCatalog.prefs(activity)
    private val latest get() = UpdateCatalog.latest(prefs.getString("json", null))
    private var closed = false
    private var installing = false
    private var pending: JSONObject? = null
    private var error = false

    init {
        channel.setMethodCallHandler { call, result ->
            try {
                when (call.method) {
                    "check" -> {
                        thread(name = "remote-update-check") {
                            val raw = runCatching { UpdateCatalog.refresh(activity) }.getOrNull()
                            activity.runOnUiThread {
                                if (closed) return@runOnUiThread
                                if (raw == null) result.error("fetch", null, null)
                                else {
                                    val next = UpdateCatalog.latest(raw)!!
                                    val old = latest
                                    if (!UpdateDownload.running.get() && !installing && pending == null &&
                                        (old == null || next.getInt("code") >= old.getInt("code"))) {
                                        if (old != null && old.getString("sha256") != next.getString("sha256")) {
                                            UpdateCatalog.partial(activity, old).delete()
                                            UpdateCatalog.apk(activity, old).delete()
                                            UpdateDownload.phase = ""
                                        }
                                        prefs.edit().putString("json", raw).apply()
                                    }
                                    result.success(snapshot())
                                }
                            }
                        }
                        return@setMethodCallHandler
                    }
                    "ignore" -> prefs.edit().putInt("ignored", call.argument<Int>("code")!!).apply()
                    "start", "install", "pause", "cancel" -> {
                        val item = requireNotNull(latest)
                        require(item.getInt("code") == call.argument<Int>("code") && item.getInt("code") > BuildConfig.VERSION_CODE)
                        when (call.method) {
                            "start" -> if (!UpdateCatalog.apk(activity, item).exists()) UpdateDownload.start(activity)
                            "pause" -> UpdateDownload.paused = true
                            "cancel" -> if (!UpdateDownload.running.get() && !installing && pending == null) {
                                UpdateCatalog.partial(activity, item).delete()
                                UpdateCatalog.apk(activity, item).delete()
                                UpdateDownload.phase = ""
                            }
                            "install" -> if (!installing && pending == null) {
                                if (canInstall()) install(item) else {
                                    val intent = if (Build.VERSION.SDK_INT >= 26) Intent(
                                        Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
                                    else Intent(Settings.ACTION_SECURITY_SETTINGS)
                                    activity.startActivity(intent)
                                    pending = item
                                }
                            }
                        }
                    }
                    "state" -> Unit
                    else -> { result.notImplemented(); return@setMethodCallHandler }
                }
                result.success(snapshot())
            } catch (_: Exception) { result.error("operation", null, null) }
        }
    }

    private fun snapshot(): Map<String, Any?> {
        val item = latest
        val available = item != null && item.getInt("code") > BuildConfig.VERSION_CODE
        val file = item?.let { UpdateCatalog.apk(activity, it) }
        val bytes = item?.let { UpdateCatalog.partial(activity, it).length() } ?: 0L
        if (!available && file?.exists() == true) file.delete()
        val phase = when {
            !available -> "idle"
            installing || pending != null -> "installing"
            file?.isFile == true -> "ready"
            UpdateDownload.running.get() -> UpdateDownload.phase
            UpdateDownload.phase == "failed" -> "failed"
            bytes > 0 -> "paused"
            else -> "available"
        }
        val failed = error
        error = false
        return mapOf("version" to BuildConfig.VERSION_NAME, "code" to BuildConfig.VERSION_CODE,
            "json" to prefs.getString("json", null), "ignored" to prefs.getInt("ignored", -1),
            "bytes" to bytes, "phase" to phase, "installError" to failed)
    }

    @Suppress("DEPRECATION")
    private fun canInstall() = if (Build.VERSION.SDK_INT >= 26) activity.packageManager.canRequestPackageInstalls()
        else Settings.Secure.getInt(activity.contentResolver, Settings.Secure.INSTALL_NON_MARKET_APPS, 0) == 1

    fun resume() {
        val item = pending ?: return
        pending = null
        if (canInstall()) install(item) else error = true
    }

    // Never launch an installer while the user is interacting with another app.
    private fun install(item: JSONObject) {
        installing = true
        thread(name = "remote-apk-verify") {
            val apk = UpdateCatalog.apk(activity, item)
            val valid = runCatching { UpdateCatalog.verify(activity, apk, item) }.isSuccess
            activity.runOnUiThread {
                installing = false
                if (closed) return@runOnUiThread
                if (!valid) {
                    apk.delete()
                    UpdateDownload.phase = "failed"
                    error = true
                } else if (!activity.isFinishing && activity.hasWindowFocus()) {
                    try {
                        val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.updates", apk)
                        activity.startActivity(Intent(Intent.ACTION_VIEW).apply {
                            setDataAndType(uri, "application/vnd.android.package-archive")
                            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        })
                    } catch (_: Exception) { error = true }
                }
            }
        }
    }
    fun dispose() { closed = true; channel.setMethodCallHandler(null) }
}
