package dev.octopus;

import android.app.Activity;
import android.content.*;
import android.content.res.Configuration;
import android.net.Uri;
import android.os.Bundle;
import android.view.View;
import android.webkit.*;
import android.widget.Toast;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONObject;

public final class OctopusActivity extends Activity {
    static { System.loadLibrary("octopus_android"); }
    private static native long open();
    private static native void close(long id);
    private static native String document();
    private static native String dispatch(long id, String payload, String locale);
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private long state;
    private WebView page;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().setStatusBarColor(0xffededed);
        getWindow().setNavigationBarColor(0xffededed);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR |
                (android.os.Build.VERSION.SDK_INT >= 26 ? View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR : 0));
        state = open();
        page = new WebView(this);
        page.getSettings().setJavaScriptEnabled(true);
        page.getSettings().setAllowFileAccess(false);
        page.getSettings().setAllowContentAccess(false);
        page.getSettings().setBlockNetworkLoads(true);
        page.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView web, WebResourceRequest request) { return true; }
            @Override public boolean shouldOverrideUrlLoading(WebView web, String url) { return true; }
        });
        page.addJavascriptInterface(new Bridge(), "octopusNative");
        setContentView(page);
        page.loadDataWithBaseURL("https://octopus.invalid/", document(), "text/html", "UTF-8", null);
    }

    private String locale() {
        String preference = getPreferences(MODE_PRIVATE).getString("language", "system");
        return "system".equals(preference) ? getResources().getConfiguration().getLocales().get(0).toLanguageTag() : preference;
    }
    public final class Bridge {
        @JavascriptInterface public void postMessage(String payload) {
            runOnUiThread(() -> handle(payload));
        }
    }
    private void handle(String payload) {
        if (state == 0) return;
        try {
            JSONObject request = new JSONObject(payload);
            String action = request.getString("action");
            String value = request.optString("value");
            if ("external".equals(action)) {
                Uri uri = Uri.parse(value);
                if (("https".equals(uri.getScheme()) || "http".equals(uri.getScheme())) && uri.getHost() != null) {
                    try { startActivity(new Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)); }
                    catch (ActivityNotFoundException unavailable) { Toast.makeText(this, value, Toast.LENGTH_LONG).show(); }
                }
                return;
            }
            if ("clipboard".equals(action)) {
                getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Octopus", value));
                return;
            }
            if ("language".equals(action) && ("system".equals(value) || "zh-CN".equals(value) || "en".equals(value))) {
                getPreferences(MODE_PRIVATE).edit().putString("language", value).apply();
            }
            long id = state;
            String tag = locale();
            worker.execute(() -> {
                String reply = dispatch(id, payload, tag);
                runOnUiThread(() -> {
                    if (state == id && reply != null) page.evaluateJavascript("window.octopusReceive(" + reply + ")", null);
                });
            });
        } catch (org.json.JSONException malformed) { throw new IllegalArgumentException(malformed); }
    }
    @Override public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        page.evaluateJavascript("window.octopusRefreshLanguage?.()", null);
    }
    @Override public void onBackPressed() { page.evaluateJavascript("window.octopusBack()", result -> {
        if ("false".equals(result)) finish();
    }); }
    @Override public void onPause() { page.onPause(); super.onPause(); }
    @Override public void onResume() { super.onResume(); page.onResume(); }
    @Override public void onDestroy() {
        close(state);
        state = 0;
        worker.shutdownNow();
        page.removeJavascriptInterface("octopusNative");
        setContentView(new View(this));
        page.destroy();
        super.onDestroy();
    }
}
