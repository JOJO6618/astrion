package com.cyjai.astrion.astrion_mobile

import android.app.*
import android.content.Context
import android.content.Intent
import android.os.Build
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/** A single user-initiated transfer. The partial file is keyed by the signed digest. */
class UpdateDownload : Service() {
    companion object {
        private const val CHANNEL = "remote_apk"
        private const val ID = 61984
        val running = AtomicBoolean(false)
        @Volatile var paused = false
        @Volatile var phase = ""
        fun start(ctx: Context) {
            if (!running.compareAndSet(false, true)) return
            paused = false
            phase = "downloading"
            try {
                val intent = Intent(ctx, UpdateDownload::class.java)
                if (Build.VERSION.SDK_INT >= 26) ctx.startForegroundService(intent) else ctx.startService(intent)
            } catch (e: Exception) {
                phase = "failed"
                running.set(false)
                throw e
            }
        }
    }

    private val manager by lazy { getSystemService(NotificationManager::class.java) }
    private val zh get() = resources.configuration.locales[0].language == "zh"
    @Suppress("DEPRECATION")
    private fun notice(percent: Int, ready: Boolean = false): Notification {
        val n = if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(NotificationChannel(CHANNEL, "Astrion Remote", NotificationManager.IMPORTANCE_LOW))
            Notification.Builder(this, CHANNEL)
        } else Notification.Builder(this)
        val launch = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
        n.setSmallIcon(if (ready) android.R.drawable.stat_sys_download_done else android.R.drawable.stat_sys_download)
            .setContentTitle("Astrion Remote").setOnlyAlertOnce(true).setAutoCancel(ready)
            .setContentIntent(PendingIntent.getActivity(this, ID, launch, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        if (ready) n.setContentText(if (zh) "更新已就绪" else "Update ready")
        else n.setContentText("$percent%").setProgress(100, percent, false)
        return n.build()
    }

    override fun onBind(intent: Intent?) = null
    override fun onTimeout(startId: Int, fgsType: Int) { paused = true; stopSelf() }
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        startForeground(ID, notice(0))
        thread(name = "remote-apk-download") {
            try {
                val prefs = UpdateCatalog.prefs(this)
                val item = requireNotNull(UpdateCatalog.latest(prefs.getString("json", null)))
                require(item.getInt("code") > BuildConfig.VERSION_CODE)
                val part = UpdateCatalog.partial(this, item)
                val size = item.getLong("size")
                if (part.length() > size) part.delete()
                if (part.length() < size) transfer(item, part, size)
                if (paused) phase = "paused" else {
                    phase = "checking"
                    try { UpdateCatalog.verify(this, part, item) }
                    catch (e: Exception) { part.delete(); throw e }
                    val target = UpdateCatalog.apk(this, item)
                    target.parentFile!!.mkdirs()
                    check(part.renameTo(target))
                    phase = "ready"
                }
            } catch (_: Exception) {
                phase = if (paused) "paused" else "failed"
            } finally {
                stopForeground(STOP_FOREGROUND_REMOVE)
                if (phase == "ready" && !AlertSettings.visible) {
                    runCatching { manager.notify(ID + 1, notice(100, true)) }
                }
                stopSelf(startId)
                running.set(false)
            }
        }
        return START_NOT_STICKY
    }

    private fun transfer(item: JSONObject, part: File, size: Long) {
        val offset = part.length()
        val http = UpdateCatalog.connection(UpdateCatalog.fileName(item))
        try {
            if (offset > 0) http.setRequestProperty("Range", "bytes=$offset-")
            val append = when (http.responseCode) {
                206 -> {
                    require(http.getHeaderField("Content-Range") == "bytes $offset-${size - 1}/$size")
                    true
                }
                200 -> false
                else -> error("Download unavailable")
            }
            var count = if (append) offset else 0L
            val length = http.contentLengthLong
            require(length == -1L || length == size - count)
            var lastNotice = 0L
            http.inputStream.use { input ->
                FileOutputStream(part, append).use { output ->
                    val buffer = ByteArray(65536)
                    while (!paused) {
                        val n = input.read(buffer)
                        if (n < 0) break
                        count += n
                        require(count <= size)
                        output.write(buffer, 0, n)
                        val now = android.os.SystemClock.elapsedRealtime()
                        if (now - lastNotice > 900) {
                            lastNotice = now
                            manager.notify(ID, notice((count * 100 / size).toInt()))
                        }
                    }
                }
            }
            check(paused || count == size)
        } finally { http.disconnect() }
    }
}
