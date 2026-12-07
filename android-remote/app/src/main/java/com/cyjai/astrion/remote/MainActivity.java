package com.cyjai.astrion.remote;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.net.URI;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class MainActivity extends Activity {
    private final ExecutorService network = Executors.newSingleThreadExecutor();
    private EditText address;
    private Button connect;
    private Button browser;
    private TextView status;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        int gap = Math.round(getResources().getDisplayMetrics().density * 20);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.setPadding(gap, gap * 2, gap, gap);
        TextView heading = new TextView(this);
        heading.setText("Astrion Remote");
        heading.setTextSize(27);
        layout.addView(heading);
        address = new EditText(this);
        address.setSingleLine(true);
        address.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        address.setHint("服务器域名，如 remote.example.com");
        address.setContentDescription("Astrion 服务器地址");
        address.setImeOptions(EditorInfo.IME_ACTION_GO);
        address.setText(saved == null ? getPreferences(MODE_PRIVATE).getString("origin", "") : saved.getString("address"));
        layout.addView(address);
        connect = new Button(this);
        connect.setText("连接");
        connect.setOnClickListener(view -> connect(false));
        layout.addView(connect);
        browser = new Button(this);
        browser.setText("用浏览器打开");
        browser.setOnClickListener(view -> connect(true));
        layout.addView(browser);
        address.setOnEditorActionListener((view, action, event) -> {
            if (action != EditorInfo.IME_ACTION_GO) return false;
            connect(false);
            return true;
        });
        status = new TextView(this);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        layout.addView(status);
        setContentView(layout);
    }

    private void connect(boolean external) {
        if (!connect.isEnabled()) return;
        final String entered = address.getText().toString();
        setBusy(true);
        status.setText("正在验证服务器…");
        network.execute(() -> {
            try {
                URI origin = Discovery.origin(entered);
                Discovery.verify(origin);
                runOnUiThread(() -> open(origin, external));
            } catch (Exception error) {
                runOnUiThread(() -> ready("连接失败。" + (error.getLocalizedMessage() == null ? "请检查地址与网络" : error.getLocalizedMessage())));
            }
        });
    }

    private void open(URI origin, boolean external) {
        if (isDestroyed() || isFinishing()) return;
        String url = origin.toASCIIString();
        Intent intent = external
                ? new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE)
                : new Intent(this, SiteActivity.class).putExtra(SiteActivity.ORIGIN, url);
        try {
            startActivity(intent);
            getPreferences(MODE_PRIVATE).edit().putString("origin", url).apply();
            ready("");
        } catch (ActivityNotFoundException missingBrowser) {
            ready("请安装支持 HTTPS 的浏览器后重试。");
        }
    }

    private void setBusy(boolean busy) {
        address.setEnabled(!busy);
        connect.setEnabled(!busy);
        browser.setEnabled(!busy);
    }

    private void ready(String message) {
        if (isDestroyed() || isFinishing()) return;
        setBusy(false);
        status.setText(message);
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putString("address", address.getText().toString());
    }

    @Override protected void onDestroy() {
        network.shutdownNow();
        super.onDestroy();
    }
}
