package com.cyjai.astrion.astrion_mobile

import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import android.os.Build
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors

object VideoCover {
    private val worker = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    fun register(messenger: BinaryMessenger) {
        MethodChannel(messenger, "com.cyjai.astrion.mobile/video-cover").setMethodCallHandler { call, reply ->
            val path = call.arguments as? String
            if (call.method != "read" || path == null) reply.notImplemented() else worker.execute {
                val result = runCatching { preview(path) }.getOrNull()
                main.post { reply.success(result) }
            }
        }
    }

    private fun preview(path: String): Map<String, Any>? {
        val reader = MediaMetadataRetriever()
        try {
            reader.setDataSource(path)
            val ms = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: return null
            for (point in listOf(minOf(500L, ms / 10), minOf(3000L, ms * 35 / 100), 0L)) {
                val mode = MediaMetadataRetriever.OPTION_CLOSEST
                val frame = if (Build.VERSION.SDK_INT >= 27) {
                    reader.getScaledFrameAtTime(point * 1000, mode, 512, 512)
                } else {
                    reader.getFrameAtTime(point * 1000, mode)?.let { bitmap ->
                        val scale = minOf(1.0, 512.0 / maxOf(bitmap.width, bitmap.height))
                        val small = Bitmap.createScaledBitmap(bitmap, maxOf(1, (bitmap.width * scale).toInt()), maxOf(1, (bitmap.height * scale).toInt()), true)
                        if (small !== bitmap) bitmap.recycle()
                        small
                    }
                } ?: continue
                try {
                    if (point > 0 && (0..63).all { i ->
                        val pixel = frame.getPixel(i % 8 * frame.width / 8, i / 8 * frame.height / 8)
                        (pixel and 0x00e0e0e0) == 0
                    }) continue
                    val output = ByteArrayOutputStream()
                    if (frame.compress(Bitmap.CompressFormat.JPEG, 84, output)) {
                        return mapOf("jpeg" to output.toByteArray(), "seconds" to ms / 1000.0)
                    }
                } finally { frame.recycle() }
            }
            return null
        } finally { reader.release() }
    }
}
