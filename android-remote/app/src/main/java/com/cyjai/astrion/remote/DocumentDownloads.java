package com.cyjai.astrion.remote;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.Intent;
import android.net.Uri;
import android.webkit.WebView;
import android.widget.Toast;
import androidx.webkit.WebMessageCompat;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.Collections;

/** Offers a single document to the system picker. Only the user selects its destination. */
final class DocumentDownloads {
    static final int SAVE = 2;
    private static final int LIMIT = 16 * 1024 * 1024;
    private final Activity activity;
    private byte[] pending;

    DocumentDownloads(Activity activity) { this.activity = activity; }

    void attach(WebView web, URI origin) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)
                || !WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_ARRAY_BUFFER)
                || !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) return;
        var origins = Collections.singleton("https://" + origin.getRawAuthority());
        StringBuilder script = new StringBuilder();
        try (var reader = new BufferedReader(new InputStreamReader(
                activity.getAssets().open("document-download.js"), StandardCharsets.UTF_8))) {
            String line;
            while ((line = reader.readLine()) != null) script.append(line).append('\n');
        } catch (IOException error) { notice("文件保存组件加载失败"); return; }
        WebViewCompat.addWebMessageListener(web, "AstrionDocumentWriter", origins,
                (view, msg, sourceOrigin, mainFrame, reply) -> {
                    if (!mainFrame || !Discovery.sameOrigin(origin, sourceOrigin.toString())
                            || msg.getType() != WebMessageCompat.TYPE_ARRAY_BUFFER) return;
                    offer(msg.getArrayBuffer());
                });
        WebViewCompat.addDocumentStartJavaScript(web, script.toString(), origins);
    }

    private void offer(byte[] packet) {
        if (pending != null || packet == null || packet.length < 3 || packet.length > LIMIT + 514) return;
        int length = (Byte.toUnsignedInt(packet[0]) << 8) | Byte.toUnsignedInt(packet[1]);
        int offset = 2 + length;
        if (length == 0 || length > 512 || offset > packet.length || packet.length - offset > LIMIT) return;
        String name = new String(packet, 2, length, StandardCharsets.UTF_8);
        if (name.equals(".") || name.equals("..") || name.indexOf('/') >= 0 || name.indexOf('\\') >= 0
                || name.chars().anyMatch(Character::isISOControl)) return;
        pending = packet;
        Intent create = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, name);
        try { activity.startActivityForResult(create, SAVE); }
        catch (ActivityNotFoundException e) { pending = null; notice("未找到系统文件选择器"); }
    }

    void finish(int result, Intent data) {
        byte[] packet = pending;
        pending = null;
        Uri uri = data == null ? null : data.getData();
        if (result != Activity.RESULT_OK || uri == null || !ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) return;
        if (packet == null) { notice("请重新选择要保存的文件"); return; }
        int offset = 2 + (Byte.toUnsignedInt(packet[0]) << 8) + Byte.toUnsignedInt(packet[1]);
        new Thread(() -> {
            try (OutputStream output = activity.getContentResolver().openOutputStream(uri, "wt")) {
                if (output == null) throw new IOException("无法打开文件");
                output.write(packet, offset, packet.length - offset);
            } catch (IOException | SecurityException e) { notice("保存文件失败"); }
        }, "astrion-save-document").start();
    }

    private void notice(String text) {
        activity.runOnUiThread(() -> Toast.makeText(activity, text, Toast.LENGTH_SHORT).show());
    }
}
