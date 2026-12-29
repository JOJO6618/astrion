package com.cyjai.astrion.astrion_mobile

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/** Only launcher aliases are switched. Notifications continue to target MainActivity. */
internal class AppIcons(private val context: Context) {
    private val manager = context.packageManager
    private val prefix = "${context.packageName}.launcher."
    private val launcher = Intent(Intent.ACTION_MAIN)
        .addCategory(Intent.CATEGORY_LAUNCHER).setPackage(context.packageName)

    fun register(messenger: BinaryMessenger) {
        MethodChannel(messenger, "com.cyjai.astrion.mobile/app-icons").setMethodCallHandler { call, reply ->
            try {
                when (call.method) {
                    "current" -> reply.success(current())
                    "apply" -> {
                        val id = call.arguments as? String
                        if (id == null || !id.matches(Regex("asta_[a-z_]+"))) {
                            reply.error("unknown_icon", null, null)
                        } else {
                            select(ComponentName(context.packageName, prefix + id))
                            reply.success(current())
                        }
                    }
                    else -> reply.notImplemented()
                }
            } catch (_: PackageManager.NameNotFoundException) {
                reply.error("unknown_icon", null, null)
            } catch (_: RuntimeException) {
                reply.error("icon_change", null, null)
            }
        }
    }

    // Query only enabled launchers, avoiding an IPC for every possible icon.
    @Suppress("DEPRECATION")
    private fun active(): List<ComponentName> = manager.queryIntentActivities(launcher, 0)
        .map { it.activityInfo }
        .filter { it.name.startsWith(prefix) && it.targetActivity == MainActivity::class.java.name }
        .map { ComponentName(it.packageName, it.name) }.distinct()

    private fun current(): String = active().single().className.removePrefix(prefix)

    @Suppress("DEPRECATION")
    private fun select(target: ComponentName) {
        val info = manager.getActivityInfo(target, PackageManager.MATCH_DISABLED_COMPONENTS)
        require(info.targetActivity == MainActivity::class.java.name)
        val previous = active()
        if (previous == listOf(target)) return
        val changes = linkedMapOf<ComponentName, Int>()
        if (target !in previous) changes[target] = PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        for (entry in previous) {
            if (entry != target) changes[entry] = PackageManager.COMPONENT_ENABLED_STATE_DISABLED
        }
        val flags = PackageManager.DONT_KILL_APP
        if (Build.VERSION.SDK_INT >= 33) {
            manager.setComponentEnabledSettings(changes.map { (name, state) ->
                PackageManager.ComponentEnabledSetting(name, state, flags)
            })
        } else {
            // Enable first so a failed switch never leaves the app without a launcher.
            val original = changes.keys.associateWith { manager.getComponentEnabledSetting(it) }
            try {
                changes.forEach { (name, state) -> manager.setComponentEnabledSetting(name, state, flags) }
            } catch (error: RuntimeException) {
                for (name in original.keys.reversed()) {
                    manager.setComponentEnabledSetting(name, original.getValue(name), flags)
                }
                throw error
            }
        }
    }
}
