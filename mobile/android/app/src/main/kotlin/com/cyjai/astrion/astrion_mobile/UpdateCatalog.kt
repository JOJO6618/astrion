package com.cyjai.astrion.astrion_mobile

import android.content.Context
import android.content.pm.PackageManager
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.security.Signature
import java.security.cert.CertificateFactory
import org.json.JSONObject

/** No Relay headers, redirects or server-selected download hosts. */
internal object UpdateCatalog {
    private val base = "https://astrion.cyjai.com/downloads/remote/android/" +
        BuildConfig.UPDATE_FEED.let { if (it.isEmpty()) "" else "$it/" }
    fun connection(name: String) = (URL(base + name).openConnection() as HttpURLConnection).apply {
        instanceFollowRedirects = false
        useCaches = false
        connectTimeout = 9000
        readTimeout = 18000
        setRequestProperty("Accept-Encoding", "identity")
        setRequestProperty("Cache-Control", "no-cache")
    }

    private fun fetch(name: String, max: Int): ByteArray {
        val http = connection(name)
        try {
            require(http.responseCode == 200)
            val out = ByteArrayOutputStream()
            http.inputStream.use { input ->
                val buf = ByteArray(8192)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    require(out.size() + n <= max)
                    out.write(buf, 0, n)
                }
            }
            return out.toByteArray()
        } finally { http.disconnect() }
    }

    @Suppress("DEPRECATION")
    private fun signer(ctx: Context) = ctx.packageManager
        .getPackageInfo(ctx.packageName, PackageManager.GET_SIGNATURES).signatures!!.single()

    fun refresh(ctx: Context): String {
        val raw = fetch("releases.json", 256 * 1024)
        val signature = fetch("releases.json.sig", 2048)
        val cert = CertificateFactory.getInstance("X.509").generateCertificate(
            signer(ctx).toByteArray().inputStream())
        require(Signature.getInstance("SHA256withRSA").run {
            initVerify(cert); update(raw); verify(signature)
        })
        val json = raw.toString(Charsets.UTF_8)
        val root = JSONObject(json)
        require(root.getString("application_id") == ctx.packageName &&
            root.getString("channel") == BuildConfig.UPDATE_FEED && root.getString("abi") == "arm64-v8a")
        val releases = root.getJSONArray("releases")
        require(releases.length() in 1..200)
        var previous = Int.MAX_VALUE
        for (i in 0 until releases.length()) {
            val item = releases.getJSONObject(i)
            val code = item.getInt("code")
            require(code in 1 until previous && item.getString("version").matches(Regex("[0-9]+\\.[0-9]+\\.[0-9]+")))
            previous = code
            item.getString("date")
            item.getString("zh")
            item.getString("en")
        }
        val latest = releases.getJSONObject(0)
        require(latest.getLong("size") in 1..(512L * 1024 * 1024))
        require(latest.getString("sha256").matches(Regex("[0-9a-f]{64}")))
        return json
    }

    fun prefs(ctx: Context) = ctx.getSharedPreferences("remote-updates-${BuildConfig.UPDATE_FEED}", Context.MODE_PRIVATE)
    fun latest(raw: String?) = raw?.let { JSONObject(it).getJSONArray("releases").getJSONObject(0) }
    fun fileName(item: JSONObject) = "Astrion-Remote-${item.getString("version")}-${item.getInt("code")}-arm64.apk"
    fun partial(ctx: Context, item: JSONObject) = File(ctx.filesDir, item.getString("sha256") + ".part.apk")
    fun apk(ctx: Context, item: JSONObject) = File(File(ctx.filesDir, "verified-updates"), fileName(item))

    @Suppress("DEPRECATION")
    fun verify(ctx: Context, file: File, item: JSONObject) {
        require(file.length() == item.getLong("size"))
        val md = MessageDigest.getInstance("SHA-256")
        file.inputStream().buffered().use { stream ->
            val buf = ByteArray(65536)
            while (true) {
                val length = stream.read(buf)
                if (length < 0) break
                md.update(buf, 0, length)
            }
        }
        require(md.digest().joinToString("") { "%02x".format(it) } == item.getString("sha256"))
        val info = requireNotNull(ctx.packageManager.getPackageArchiveInfo(file.path, PackageManager.GET_SIGNATURES))
        require(info.packageName == ctx.packageName && info.versionCode == item.getInt("code") &&
            info.versionCode > BuildConfig.VERSION_CODE && info.versionName == item.getString("version") &&
            info.signatures?.singleOrNull() == signer(ctx))
    }
}
