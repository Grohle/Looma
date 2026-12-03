// The Looma Android app: one activity, one full-screen WebView showing the interface the
// APK carries (docs/HOST.md, section 2). The page is the same one the desktop shell and a plain
// browser show; this class gives it what a WebView does not have by itself:
//
//   - its files, from the APK's assets, under an https origin of its own (AppAssets);
//   - saving, as window.LoomaAndroid (SaveBridge);
//   - the system's document picker for the page's <input type="file">;
//   - Back as the page's Escape key, and leaving the app on a second quick press;
//   - links that lead outside, opened in the system's browser;
//   - updating the app from inside it (Updater), the only thing here that uses the network;
//   - a new page when Android stops the WebView's process, a limited number of times.
//
// The WebView is locked down to that: no file or content URLs, no network (the app has the INTERNET
// permission for Updater alone; the WebView's loads are blocked), no zoom, no navigation away from
// its origin.

package app.looma;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.util.Log;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.webkit.ConsoleMessage;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.TextView;
import android.window.OnBackInvokedDispatcher;

import java.util.ArrayList;
import java.util.List;

public final class MainActivity extends Activity {
    static final String TAG = "Looma";

    private static final int REQUEST_PICK_FILES = 1;
    /** A second Back within this time leaves the app. */
    private static final long LEAVE_WINDOW_MS = 2_000;
    /** The page is started again at most this many times within RESTART_WINDOW_MS. */
    private static final int MAX_RESTARTS = 3;
    private static final long RESTART_WINDOW_MS = 60_000;

    private FrameLayout frame;
    private SaveBridge saves;
    private Updater updater;
    /** The page; null while a message is shown in its place. */
    private WebView web;
    /** The page's file input waiting for the document picker's answer. */
    private ValueCallback<Uri[]> picking;
    private long lastBack = -LEAVE_WINDOW_MS;
    private long restartWindowStart;
    private int restarts;

    // -----------------------------------------------------------------------------------------
    // Life of the activity

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        frame = new FrameLayout(this);
        frame.setBackgroundColor(Color.BLACK);
        // From Android 15 an app draws behind the status and navigation bars: the page is kept
        // clear of them, of the display cutout and of the keyboard.
        frame.setOnApplyWindowInsetsListener(MainActivity::keepClearOfBars);
        setContentView(frame);
        saves = new SaveBridge(this);
        updater = new Updater(this);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // Android 13 and later deliver Back here (the manifest opts in); earlier versions
            // call onBackPressed.
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        }
        startPage();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (web != null) {
            web.onResume();
        }
        updater.resumed();
    }

    @Override
    protected void onPause() {
        updater.paused();
        if (web != null) {
            web.onPause();
        }
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        updater.close();
        dropPage();
        super.onDestroy();
    }

    @SuppressWarnings("deprecation")
    private static WindowInsets keepClearOfBars(View view, WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Insets bars = insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout()
                    | WindowInsets.Type.ime());
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        }
        view.setPadding(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
        return insets.consumeSystemWindowInsets();
    }

    // -----------------------------------------------------------------------------------------
    // The page

    /** Creates the WebView and loads the interface in it. */
    private void startPage() {
        WebView view;
        try {
            view = new WebView(this);
        } catch (RuntimeException e) {
            // Android System WebView is missing, disabled or in the middle of an update.
            Log.e(TAG, "no WebView on this device", e);
            showMessage(R.string.no_webview);
            return;
        }
        configure(view);
        frame.removeAllViews();
        frame.addView(view, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        web = view;
        view.loadUrl(AppAssets.START_URL);
        view.requestFocus();
    }

    @SuppressWarnings({"SetJavaScriptEnabled", "deprecation"})
    private void configure(WebView view) {
        view.setBackgroundColor(Color.BLACK);
        view.setOverScrollMode(View.OVER_SCROLL_NEVER);

        WebSettings settings = view.getSettings();
        // What the interface needs: scripts, and its own storage for settings.
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        // What it must not have: the device's files (it gets only what the person picks) ...
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setAllowFileAccessFromFileURLs(false);
        settings.setAllowUniversalAccessFromFileURLs(false);
        // ... the network. The app has the INTERNET permission for its updates, and with it a
        // WebView may load from the network unless it is told not to: this line is what keeps the
        // page offline. shouldInterceptRequest refuses the same loads before they get here, and
        // the policy sent with the page (AppAssets) refuses connections of other kinds ...
        settings.setBlockNetworkLoads(true);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setSafeBrowsingEnabled(false);
        // ... a zoom of the WebView's own (the interface lays itself out) ...
        settings.setSupportZoom(false);
        settings.setBuiltInZoomControls(false);
        settings.setDisplayZoomControls(false);
        // ... other windows, or the device's location.
        settings.setSupportMultipleWindows(false);
        settings.setJavaScriptCanOpenWindowsAutomatically(false);
        settings.setGeolocationEnabled(false);

        // Every frame of the page can call this object; the page is confined to the app's own
        // files (shouldInterceptRequest, shouldOverrideUrlLoading), so only they can.
        view.addJavascriptInterface(saves, SaveBridge.NAME);
        view.addJavascriptInterface(updater, Updater.NAME);
        view.setWebViewClient(new Loader());
        view.setWebChromeClient(new Chrome());
    }

    /** Removes the page: its WebView, the files it was saving, the file input it had open. */
    private void dropPage() {
        if (picking != null) {
            picking.onReceiveValue(null);
            picking = null;
        }
        if (saves != null) {
            saves.abortAll();
        }
        if (web != null) {
            frame.removeView(web);
            web.destroy();
            web = null;
        }
    }

    /** Shows a sentence in place of the page; a tap tries the page again. */
    private void showMessage(int text) {
        TextView message = new TextView(this);
        message.setText(text);
        message.setTextColor(Color.WHITE);
        message.setTextSize(TypedValue.COMPLEX_UNIT_SP, 18);
        message.setGravity(Gravity.CENTER);
        int margin = Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP, 32, getResources().getDisplayMetrics()));
        message.setPadding(margin, margin, margin, margin);
        message.setOnClickListener(view -> {
            restarts = 0;
            startPage();
        });
        frame.removeAllViews();
        frame.addView(message, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    // -----------------------------------------------------------------------------------------
    // Back

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        back();
    }

    /**
     * Back is the page's Escape (it closes a menu, a dialog, a tool in use). A second Back
     * within two seconds leaves the app.
     */
    private void back() {
        long now = SystemClock.uptimeMillis();
        if (web == null || now - lastBack < LEAVE_WINDOW_MS) {
            finish();
            return;
        }
        lastBack = now;
        // A real key press, as from a keyboard: the page receives keydown and keyup of Escape.
        web.requestFocus();
        web.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ESCAPE));
        web.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ESCAPE));
    }

    // -----------------------------------------------------------------------------------------
    // The document picker, for the page's file inputs

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQUEST_PICK_FILES || picking == null) {
            return;
        }
        Uri[] chosen = null;
        if (resultCode == RESULT_OK && data != null) {
            ClipData several = data.getClipData();
            if (several != null && several.getItemCount() > 0) {
                chosen = new Uri[several.getItemCount()];
                for (int i = 0; i < chosen.length; i++) {
                    chosen[i] = several.getItemAt(i).getUri();
                }
            } else if (data.getData() != null) {
                chosen = new Uri[] {data.getData()};
            }
        }
        // Null tells the page that nothing was chosen.
        picking.onReceiveValue(chosen);
        picking = null;
    }

    /**
     * The media types to offer in the picker for a file input's `accept`. Android knows no
     * type for an extension such as ".looma", so as soon as the page asks for one by
     * extension, or asks for nothing, every file is offered.
     */
    static String[] pickerTypes(String[] accept) {
        List<String> types = new ArrayList<>();
        if (accept != null) {
            for (String entry : accept) {
                String type = entry == null ? "" : entry.trim();
                if (type.isEmpty()) {
                    continue;
                }
                if (type.startsWith(".") || !type.contains("/")) {
                    return new String[0];
                }
                types.add(type);
            }
        }
        return types.toArray(new String[0]);
    }

    private final class Chrome extends WebChromeClient {
        @Override
        public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            if (picking != null) {
                picking.onReceiveValue(null);
            }
            picking = callback;
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            pick.addCategory(Intent.CATEGORY_OPENABLE);
            pick.setType("*/*");
            String[] types = pickerTypes(params.getAcceptTypes());
            if (types.length > 0) {
                pick.putExtra(Intent.EXTRA_MIME_TYPES, types);
            }
            pick.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, params.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
            try {
                startActivityForResult(pick, REQUEST_PICK_FILES);
            } catch (ActivityNotFoundException e) {
                Log.e(TAG, "this device has no document picker", e);
                picking = null;
                return false;
            }
            return true;
        }

        @Override
        public boolean onConsoleMessage(ConsoleMessage message) {
            if (message.messageLevel() == ConsoleMessage.MessageLevel.ERROR) {
                Log.e(TAG, message.message() + " (" + message.sourceId() + ":" + message.lineNumber() + ")");
            }
            return true;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Loading: the app's own files, and nothing else

    private final class Loader extends WebViewClient {
        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            Uri url = request.getUrl();
            if (AppAssets.owns(url)) {
                return AppAssets.respond(getAssets(), request);
            }
            String scheme = url.getScheme();
            if ("data".equalsIgnoreCase(scheme) || "blob".equalsIgnoreCase(scheme) || "about".equalsIgnoreCase(scheme)) {
                // Made by the page itself, inside the WebView: nothing is fetched.
                return null;
            }
            // Anything else would be a request to the outside: the page makes none.
            return AppAssets.refusal(403, "Forbidden");
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            Uri url = request.getUrl();
            if (AppAssets.owns(url)) {
                return false;
            }
            // The WebView never leaves the app. A link to the outside goes to the browser.
            openOutside(url);
            return true;
        }

        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            // Android stopped the process that runs the page (memory, usually) or it crashed.
            // The WebView is of no more use; returning true keeps the app itself alive.
            Log.w(TAG, "the page's process is gone (crashed: " + detail.didCrash() + ")");
            if (view != web) {
                return true;
            }
            dropPage();
            long now = SystemClock.uptimeMillis();
            if (restarts == 0 || now - restartWindowStart > RESTART_WINDOW_MS) {
                restartWindowStart = now;
                restarts = 0;
            }
            if (restarts < MAX_RESTARTS) {
                restarts++;
                startPage();
            } else {
                // A page that keeps dying would be started for ever: stop, and say so.
                Log.e(TAG, "the page stopped " + (restarts + 1) + " times within a minute; not starting it again");
                showMessage(R.string.page_stopped);
            }
            return true;
        }
    }

    /** Hands a link to the system: web pages to the browser, mail addresses to the mail app. */
    private void openOutside(Uri url) {
        String scheme = url.getScheme() == null ? "" : url.getScheme().toLowerCase(java.util.Locale.ROOT);
        if (!scheme.equals("https") && !scheme.equals("http") && !scheme.equals("mailto")) {
            Log.w(TAG, "not opening a link with the scheme '" + scheme + "'");
            return;
        }
        Intent open = new Intent(Intent.ACTION_VIEW, url);
        open.addCategory(Intent.CATEGORY_BROWSABLE);
        open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            startActivity(open);
        } catch (ActivityNotFoundException e) {
            Log.w(TAG, "no app opens " + scheme + " links on this device");
        }
    }
}
