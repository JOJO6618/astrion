package com.cyjai.astrion.remote;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.webkit.CookieManager;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import androidx.webkit.WebSettingsCompat;
import androidx.webkit.WebViewFeature;
import java.net.URI;
import java.util.ArrayList;
import java.util.List;

/** A browser surface for the HTTPS origin verified on the connection screen. */
public final class SiteActivity extends Activity {
    static final String ORIGIN = "relay-origin";
    private static final int PICK_FILES = 1;
    private URI origin;
    private WebView web;
    private TextView error;
    private Button retry;
    private DocumentDownloads downloads;
    private ValueCallback<Uri[]> files;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        try {
            origin = Discovery.origin(getIntent().getStringExtra(ORIGIN));
        } catch (Exception invalid) {
            finish();
            return;
        }
        LinearLayout page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        Button servers = new Button(this, null, android.R.attr.borderlessButtonStyle);
        servers.setText("服务器");
        servers.setOnClickListener(view -> finish());
        bar.addView(servers);
        TextView host = new TextView(this);
        host.setText(origin.getRawAuthority());
        host.setSingleLine(true);
        host.setEllipsize(TextUtils.TruncateAt.MIDDLE);
        bar.addView(host, new LinearLayout.LayoutParams(0, -2, 1));
        Button external = new Button(this, null, android.R.attr.borderlessButtonStyle);
        external.setText("用浏览器打开");
        external.setOnClickListener(view -> openExternal(Uri.parse(origin.toASCIIString())));
        bar.addView(external);
        page.addView(bar);
        error = new TextView(this);
        error.setGravity(Gravity.CENTER);
        error.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        error.setVisibility(View.GONE);
        page.addView(error);
        retry = new Button(this);
        retry.setText("返回服务器首页");
        retry.setVisibility(View.GONE);
        retry.setOnClickListener(view -> web.loadUrl(origin.toASCIIString()));
        page.addView(retry);
        web = new WebView(this);
        web.setContentDescription("Astrion 网页");
        page.addView(web, new LinearLayout.LayoutParams(-1, 0, 1));
        setContentView(page);

        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setGeolocationEnabled(false);
        if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_AUTHENTICATION)) {
            WebSettingsCompat.setWebAuthenticationSupport(settings, WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_APP);
        }
        CookieManager.getInstance().setAcceptCookie(true);
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, false);
        downloads = new DocumentDownloads(this);
        downloads.attach(web, origin);
        web.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri url = request.getUrl();
                if (!request.isForMainFrame()) return !"https".equalsIgnoreCase(url.getScheme())
                        && !"about".equals(url.getScheme()) && !"blob".equals(url.getScheme());
                if (Discovery.sameOrigin(origin, url.toString())) return false;
                if (request.hasGesture() && !request.isRedirect() && "https".equalsIgnoreCase(url.getScheme())
                        && url.getHost() != null && url.getUserInfo() == null) openExternal(url);
                return true;
            }
            @Override public void onPageStarted(WebView view, String url, android.graphics.Bitmap icon) {
                error.setVisibility(View.GONE);
                retry.setVisibility(View.GONE);
            }
            @Override public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError issue) {
                if (request.isForMainFrame()) showError("网页加载失败。" + issue.getDescription());
            }
        });
        web.setWebChromeClient(new WebChromeClient() {
            @Override public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                deliverFiles(null);
                files = callback;
                Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE);
                List<String> types = new ArrayList<>();
                for (String type : params.getAcceptTypes()) {
                    if (type != null && type.matches("[a-zA-Z0-9.+*-]+/[a-zA-Z0-9.+*-]+")) types.add(type);
                }
                pick.setType(types.size() == 1 ? types.get(0) : "*/*");
                if (types.size() > 1) pick.putExtra(Intent.EXTRA_MIME_TYPES, types.toArray(new String[0]));
                pick.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, params.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
                try { startActivityForResult(pick, PICK_FILES); }
                catch (ActivityNotFoundException missingPicker) { deliverFiles(null); }
                return true;
            }
        });
        if (saved == null || web.restoreState(saved) == null) web.loadUrl(origin.toASCIIString());
    }

    private void openExternal(Uri url) {
        try { startActivity(new Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE)); }
        catch (ActivityNotFoundException missingBrowser) {
            Toast.makeText(this, "未找到可以打开 HTTPS 的浏览器", Toast.LENGTH_LONG).show();
        }
    }

    private void showError(String message) {
        error.setText(message);
        error.setVisibility(View.VISIBLE);
        retry.setVisibility(View.VISIBLE);
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == DocumentDownloads.SAVE && downloads != null) {
            downloads.finish(result, data);
            return;
        }
        if (request != PICK_FILES) return;
        List<Uri> selected = new ArrayList<>();
        if (result == RESULT_OK && data != null) {
            if (data.getClipData() != null) {
                for (int i = 0; i < data.getClipData().getItemCount(); i++) {
                    Uri uri = data.getClipData().getItemAt(i).getUri();
                    if (uri != null && "content".equals(uri.getScheme())) selected.add(uri);
                }
            } else if (data.getData() != null && "content".equals(data.getData().getScheme())) {
                selected.add(data.getData());
            }
        }
        deliverFiles(selected.isEmpty() ? null : selected.toArray(new Uri[0]));
    }

    private void deliverFiles(Uri[] selected) {
        ValueCallback<Uri[]> callback = files;
        files = null;
        if (callback != null) callback.onReceiveValue(selected);
    }

    @Override public void onBackPressed() {
        if (web != null && web.canGoBack()) web.goBack();
        else super.onBackPressed();
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        if (web != null) web.saveState(state);
    }

    @Override protected void onPause() {
        super.onPause();
        CookieManager.getInstance().flush();
    }

    @Override protected void onDestroy() {
        deliverFiles(null);
        if (web != null) {
            ((LinearLayout) web.getParent()).removeView(web);
            web.destroy();
        }
        super.onDestroy();
    }
}
