package com.cyjai.astrion.remote;

import org.json.JSONObject;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import javax.net.ssl.HttpsURLConnection;

final class Discovery {
    private Discovery() {}

    static URI origin(String input) throws Exception {
        String value = input.trim();
        if (value.isEmpty()) throw new IOException("请输入服务器地址");
        URI uri = new URI(value.contains("://") ? value : "https://" + value);
        if (!"https".equalsIgnoreCase(uri.getScheme()) || uri.getHost() == null
                || uri.getRawUserInfo() != null || uri.getRawFragment() != null || uri.getRawQuery() != null
                || !(uri.getRawPath().isEmpty() || uri.getRawPath().equals("/"))
                || uri.getRawAuthority().endsWith(":") || uri.getPort() == 0 || uri.getPort() > 65535) {
            throw new IOException("请输入 HTTPS 服务器地址，可包含端口");
        }
        return new URI("https", null, uri.getHost().toLowerCase(java.util.Locale.ROOT),
                uri.getPort() == 443 ? -1 : uri.getPort(), "/", null, null);
    }

    static boolean sameOrigin(URI origin, String address) {
        try {
            URI target = new URI(address);
            int port = target.getPort() == 443 ? -1 : target.getPort();
            return "https".equalsIgnoreCase(target.getScheme()) && target.getRawUserInfo() == null
                    && origin.getHost().equalsIgnoreCase(target.getHost())
                    && !target.getRawAuthority().endsWith(":") && port == origin.getPort();
        } catch (java.net.URISyntaxException e) {
            return false;
        }
    }

    static void verify(URI origin) throws Exception {
        HttpsURLConnection connection = (HttpsURLConnection) origin.resolve("/.well-known/astrion-remote").toURL().openConnection();
        try {
            connection.setInstanceFollowRedirects(false);
            connection.setUseCaches(false);
            connection.setConnectTimeout(8000);
            connection.setReadTimeout(8000);
            connection.setRequestProperty("Accept", "application/json");
            if (connection.getResponseCode() != 200) throw new IOException("服务器未提供 Astrion Remote 服务");
            ByteArrayOutputStream data = new ByteArrayOutputStream();
            try (InputStream stream = connection.getInputStream()) {
                byte[] chunk = new byte[512];
                int length;
                while ((length = stream.read(chunk)) != -1) {
                    if (data.size() + length > 8192) throw new IOException("服务器响应过大");
                    data.write(chunk, 0, length);
                }
            }
            JSONObject document = new JSONObject(data.toString(StandardCharsets.UTF_8.name()));
            String role = document.optString("role");
            if (!"astrion".equals(document.optString("product")) || document.optInt("protocol") != 1
                    || !(role.equals("relay") || role.equals("host"))) {
                throw new IOException("服务器与当前客户端不兼容");
            }
        } finally {
            connection.disconnect();
        }
    }
}
