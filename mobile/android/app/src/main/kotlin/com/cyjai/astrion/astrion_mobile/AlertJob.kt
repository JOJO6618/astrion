package com.cyjai.astrion.astrion_mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import com.it_nomads.fluttersecurestorage.FlutterSecureStoragePlugin
import io.flutter.FlutterInjector
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.embedding.engine.dart.DartExecutor
import io.flutter.plugin.common.MethodChannel

internal const val ALERT_CHANNEL = "com.cyjai.astrion.mobile/alerts"
internal val DIGEST = Regex("[a-f0-9]{64}")
private const val GROUP = "astrion.tasks"
private const val PERIODIC = 93221
private const val ON_EXIT = 93222

/** State contains only opaque hashes and progress flags, never session cookies
 * or conversation text. The OS handles deferral, power and network constraints. */
internal class AlertSettings(private val context: Context) {
    companion object {
        var visible = false
        var generation = 0
    }
    private val prefs = context.getSharedPreferences("task_alerts", Context.MODE_PRIVATE)
    private val notices = context.getSystemService(NotificationManager::class.java)
    private val scheduler = context.getSystemService(JobScheduler::class.java)
    val scope get() = prefs.getString("scope", null)
    val checkpoint get() = prefs.getString("value", null)
    val enabled get() = scope != null && prefs.getBoolean("enabled", false) && allowed()

    fun allowed(): Boolean {
        if (!notices.areNotificationsEnabled()) return false
        return Build.VERSION.SDK_INT < 26 ||
            notices.getNotificationChannel(GROUP)?.importance != NotificationManager.IMPORTANCE_NONE
    }

    private fun job(id: Int) = JobInfo.Builder(id, ComponentName(context, AlertJob::class.java))
        .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)

    private fun schedule(job: JobInfo): Boolean =
        runCatching { scheduler.schedule(job) == JobScheduler.RESULT_SUCCESS }.getOrDefault(false)

    fun foreground() {
        generation++
        scheduler.cancel(ON_EXIT)
    }

    fun afterExit() {
        if (enabled) schedule(job(ON_EXIT).setMinimumLatency(1200L).build())
    }

    fun attach(target: String): Boolean {
        if (target != scope) return setEnabled(target, false)
        if (enabled && scheduler.getPendingJob(PERIODIC) == null) return setEnabled(target, true)
        return enabled
    }

    fun setEnabled(target: String, value: Boolean): Boolean {
        generation++
        if (Build.VERSION.SDK_INT >= 26 && value) {
            val zh = context.resources.configuration.locales.get(0).language == "zh"
            notices.createNotificationChannel(NotificationChannel(
                GROUP, if (zh) "任务通知" else "Task notifications", NotificationManager.IMPORTANCE_DEFAULT))
        }
        val on = value && allowed() && schedule(job(PERIODIC).setPeriodic(15L * 60_000).build())
        if (!on || target != scope) {
            notices.cancelAll()
            scheduler.cancel(ON_EXIT)
            prefs.edit().remove("value").apply()
        }
        if (!on) scheduler.cancel(PERIODIC)
        prefs.edit().putString("scope", target).putBoolean("enabled", on).apply()
        return on
    }

    fun forget() {
        setEnabled("", false)
        prefs.edit().clear().apply()
    }

    fun save(target: String, value: String) {
        if (target == scope && enabled) prefs.edit().putString("value", value).apply()
    }

    fun consume(intent: Intent?): String? {
        if (!enabled || intent == null || intent.getStringExtra("alertScope") != scope) return null
        val route = intent.getStringExtra("alertRoute") ?: return null
        intent.removeExtra("alertRoute")
        return route.takeIf(DIGEST::matches)
    }

    @Suppress("DEPRECATION")
    fun publish(data: Map<*, *>): Boolean {
        val target = data["scope"] as? String ?: return false
        val value = data["value"] as? String ?: return false
        if (visible || !enabled || target != scope) return false
        val events = data["notices"] as? List<*> ?: return false
        for (event in events) {
            val row = event as? Map<*, *> ?: continue
            val route = row["route"] as? String ?: continue
            val tag = row["id"] as? String ?: continue
            val body = row["body"] as? String ?: continue
            val title = (row["title"] as? String)?.trim().orEmpty().ifBlank { "Astrion Remote" }
            if (!DIGEST.matches(route) || !DIGEST.matches(tag)) continue
            val intent = Intent(context, MainActivity::class.java).apply {
                action = "com.cyjai.astrion.alert.$tag"
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
                putExtra("alertScope", target)
                putExtra("alertRoute", route)
            }
            val launch = PendingIntent.getActivity(context, 0, intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, GROUP)
                          else Notification.Builder(context)
            val notification = builder.setSmallIcon(android.R.drawable.stat_notify_chat)
                .setContentTitle(title).setContentText(body)
                .setAutoCancel(true).setOnlyAlertOnce(true).setContentIntent(launch)
                .setVisibility(Notification.VISIBILITY_PRIVATE).build()
            try {
                notices.notify(tag, 0, notification)
            } catch (_: SecurityException) {
                return false
            }
        }
        save(target, value)
        return true
    }
}

/** Independent short-lived engine. It gets the read-only client, never opens
 * a new ticket, and does not initialize camera, microphone or UI plugins. */
class AlertJob : JobService() {
    private val main = Handler(Looper.getMainLooper())
    private val alerts by lazy { AlertSettings(applicationContext) }
    private var params: JobParameters? = null
    private var engine: FlutterEngine? = null
    private var channel: MethodChannel? = null
    private val expiry = Runnable { finish(true) }

    override fun onStartJob(job: JobParameters): Boolean {
        if (AlertSettings.visible || !alerts.enabled || params != null) return false
        val generation = AlertSettings.generation
        params = job
        main.postDelayed(expiry, 24_000)
        main.post {
            if (params !== job) return@post
            try {
                val worker = FlutterEngine(applicationContext, null, false)
                engine = worker
                worker.plugins.add(FlutterSecureStoragePlugin())
                channel = MethodChannel(worker.dartExecutor.binaryMessenger, "$ALERT_CHANNEL.worker").apply {
                    setMethodCallHandler { call, result ->
                        val live = params === job && generation == AlertSettings.generation &&
                            alerts.enabled && !AlertSettings.visible
                        when (call.method) {
                            "begin" -> result.success(if (live) mapOf("scope" to alerts.scope,
                                "value" to alerts.checkpoint) else null)
                            "publish" -> result.success(live && alerts.publish(call.arguments as Map<*, *>))
                            "finish" -> {
                                result.success(null)
                                main.post { if (params === job) finish(true) }
                            }
                            else -> result.notImplemented()
                        }
                    }
                }
                val path = FlutterInjector.instance().flutterLoader().findAppBundlePath()
                worker.dartExecutor.executeDartEntrypoint(DartExecutor.DartEntrypoint(
                    path, "package:astrion_mobile/alerts/alerts.dart", "pollAlerts"))
            } catch (_: RuntimeException) {
                finish(true)
            }
        }
        return true
    }

    private fun finish(report: Boolean) {
        val job = params ?: return
        params = null
        main.removeCallbacks(expiry)
        channel?.setMethodCallHandler(null)
        channel = null
        engine?.destroy()
        engine = null
        if (report) jobFinished(job, false)
    }

    override fun onStopJob(job: JobParameters): Boolean {
        if (params?.jobId == job.jobId) finish(false)
        return false
    }
}
