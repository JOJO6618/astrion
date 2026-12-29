package com.cyjai.astrion.astrion_mobile

import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** Keys stay in device-encrypted preferences. No history is stored in this channel. */
internal object HistoryCipher {
    private const val CHANNEL = "com.cyjai.astrion.mobile/history"
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128

    fun register(messenger: BinaryMessenger) {
        val channel = MethodChannel(
            messenger, CHANNEL, io.flutter.plugin.common.StandardMethodCodec.INSTANCE,
            messenger.makeBackgroundTaskQueue()
        )
        channel.setMethodCallHandler { call, result ->
            if (call.method != "seal" && call.method != "open") {
                result.notImplemented()
                return@setMethodCallHandler
            }
            try {
                val secret = requireNotNull(call.argument<ByteArray>("key"))
                val input = requireNotNull(call.argument<ByteArray>("data"))
                val scope = requireNotNull(call.argument<String>("scope"))
                require(secret.size == 32 && scope.isNotEmpty())
                val key = SecretKeySpec(secret, "AES")
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                if (call.method == "seal") {
                    cipher.init(Cipher.ENCRYPT_MODE, key)
                    require(cipher.iv.size == IV_BYTES)
                    cipher.updateAAD(scope.toByteArray(Charsets.UTF_8))
                    result.success(cipher.iv + cipher.doFinal(input))
                } else {
                    require(input.size >= IV_BYTES + TAG_BITS / 8)
                    cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, input, 0, IV_BYTES))
                    cipher.updateAAD(scope.toByteArray(Charsets.UTF_8))
                    result.success(cipher.doFinal(input, IV_BYTES, input.size - IV_BYTES))
                }
            } catch (_: Exception) {
                result.error("history_cipher", null, null)
            }
        }
    }
}
