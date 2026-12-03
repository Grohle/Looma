// `window.LoomaAndroidUpdates`: updating the app from inside it (docs/HOST.md, "Updates"). Adapted
// from Repackshot (Updater.java, same owner and licence).
//
//   check(quiet)          asks GitHub for the latest release; checked() has the answer when there is one
//   install(version)      downloads that release's APK, checks it and hands it to Android's installer
//   cancel()              stops it, or clears a failure
//   status()              where it is
//   setAuto(auto)         whether the quiet check at start happens
//
// The page names no address and no file: only the version the last check found. Before Android sees
// the APK, its SHA-256 is the one SHA256SUMS.txt of the release gives, it is this app's package, and
// it is newer than the app that runs. Android itself then refuses a package signed with another key,
// asks the person, closes the app and puts the new one in place. This is the only part of the app
// that uses the network.
//
// The WebView calls the bridge on a thread of its own; everything here is guarded by `lock`.

package app.looma;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.os.Build;
import android.util.Log;
import android.webkit.JavascriptInterface;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

public final class Updater {
    /** The name the page finds this object under. */
    static final String NAME = "LoomaAndroidUpdates";

    private static final String TAG = MainActivity.TAG;
    private static final String FEED = BuildConfig.UPDATE_FEED;
    private static final long MAX_ANSWER = 2 * 1024 * 1024;
    private static final long MAX_SUMS = 64 * 1024;
    private static final long MAX_APK = 256L * 1024 * 1024;
    private static final int MAX_NOTES = 20_000;

    /** The updater of the running activity, for the installer's answer. */
    private static volatile Updater current;

    private final Activity activity;
    private final SharedPreferences settings;
    private final Object lock = new Object();

    /** The answer of the last check; empty while one is under way. */
    private String checked = "";
    /** The version the last check offered, and only that one, can be installed. */
    private String offered;
    private String state = "idle";
    private String version;
    private long received;
    private long total;
    private String error;
    /** Counts installs: a thread of one that was cancelled finds another number and stops. */
    private int job;
    private int session = -1;
    private boolean inFront;
    /** Android's question, when it came while the app was not in front. */
    private Intent question;

    /** Why an install stops: a code the page has words for, and the detail for the log. */
    private static final class Failure extends Exception {
        private static final long serialVersionUID = 1L;
        final String code;

        Failure(String code, String message) {
            super(message);
            this.code = code;
        }
    }

    Updater(Activity activity) {
        this.activity = activity;
        settings = activity.getSharedPreferences("updates", Context.MODE_PRIVATE);
        current = this;
        // What an update that did not finish left behind.
        clearFolder();
        try {
            PackageInstaller installer = activity.getPackageManager().getPackageInstaller();
            for (PackageInstaller.SessionInfo old : installer.getMySessions()) {
                abandon(old.getSessionId());
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "update: old sessions could not be listed", e);
        }
    }

    // -----------------------------------------------------------------------------------------
    // What the activity tells

    void resumed() {
        Intent ask;
        synchronized (lock) {
            inFront = true;
            ask = question;
            question = null;
        }
        if (ask != null) {
            show(ask);
        }
    }

    void paused() {
        synchronized (lock) {
            inFront = false;
        }
    }

    /** The activity is gone: a download stops. What Android was already given is Android's. */
    void close() {
        synchronized (lock) {
            if (!state.equals("installing")) {
                job++;
            }
        }
        if (current == this) {
            current = null;
        }
    }

    // -----------------------------------------------------------------------------------------
    // What the page asks

    @JavascriptInterface
    public String status() {
        synchronized (lock) {
            try {
                return new JSONObject()
                        .put("state", state)
                        .put("version", version == null ? JSONObject.NULL : version)
                        .put("received", received)
                        .put("total", Math.max(total, received))
                        .put("error", error == null ? JSONObject.NULL : error)
                        .put("mode", "android")
                        .put("auto", settings.getBoolean("auto", true))
                        .put("restart", false)
                        .toString();
            } catch (JSONException e) {
                return "{\"state\":\"failed\"}";
            }
        }
    }

    @JavascriptInterface
    public String setAuto(boolean auto) {
        settings.edit().putBoolean("auto", auto).apply();
        return status();
    }

    @JavascriptInterface
    public void check(boolean quiet) {
        long now = System.currentTimeMillis();
        if (quiet && !(settings.getBoolean("auto", true) && UpdateRules.isDue(settings.getLong("checked", 0), now))) {
            synchronized (lock) {
                checked = outcome("skipped");
            }
            return;
        }
        settings.edit().putLong("checked", now).apply();
        synchronized (lock) {
            checked = "";
        }
        new Thread(() -> {
            String answer = ask();
            synchronized (lock) {
                checked = answer;
            }
        }, "update-check").start();
    }

    @JavascriptInterface
    public String checked() {
        synchronized (lock) {
            return checked;
        }
    }

    @JavascriptInterface
    public String install(String asked) {
        synchronized (lock) {
            if (isBusy()) {
                return status();
            }
            int mine = ++job;
            received = 0;
            total = 0;
            error = null;
            version = asked;
            if (offered == null || !offered.equals(asked) || !UpdateRules.isNewer(asked, BuildConfig.VERSION_NAME)) {
                fail(mine, new Failure("no-update", "no check offered " + asked));
                return status();
            }
            state = "downloading";
            String release = offered;
            new Thread(() -> run(mine, release), "update").start();
            return status();
        }
    }

    @JavascriptInterface
    public String cancel() {
        int open;
        synchronized (lock) {
            // Also while Android asks: a question that never comes back must not hold the dialog.
            job++;
            open = session;
            reset();
        }
        if (open >= 0) {
            abandon(open);
        }
        return status();
    }

    private boolean isBusy() {
        return state.equals("downloading") || state.equals("verifying") || state.equals("installing");
    }

    private void reset() {
        state = "idle";
        version = null;
        received = 0;
        total = 0;
        error = null;
        session = -1;
        question = null;
    }

    private void fail(int mine, Failure failure) {
        synchronized (lock) {
            if (mine != job) {
                return;
            }
            state = "failed";
            error = failure.code;
        }
        Log.w(TAG, "update failed (" + failure.code + "): " + failure.getMessage());
    }

    private static String outcome(String word) {
        return "{\"outcome\":\"" + word + "\"}";
    }

    // -----------------------------------------------------------------------------------------
    // The check

    private String ask() {
        HttpURLConnection connection = null;
        try {
            connection = open(UpdateRules.latest(FEED), "application/vnd.github+json");
            int status = connection.getResponseCode();
            InputStream body = status < 400 ? connection.getInputStream() : connection.getErrorStream();
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            if (body != null) {
                byte[] buffer = new byte[16 * 1024];
                for (int n; (n = body.read(buffer)) > 0; ) {
                    bytes.write(buffer, 0, n);
                    if (bytes.size() > MAX_ANSWER) {
                        return outcome("error");
                    }
                }
            }
            String text = new String(bytes.toByteArray(), StandardCharsets.UTF_8);
            String bad = UpdateRules.outcome(status, text);
            return bad != null ? outcome(bad) : judge(new JSONObject(text));
        } catch (IOException e) {
            Log.i(TAG, "update check: " + e);
            return outcome("offline");
        } catch (JSONException | RuntimeException e) {
            Log.w(TAG, "update check: an answer that cannot be read", e);
            return outcome("error");
        } finally {
            if (connection != null) {
                connection.disconnect();
            }
        }
    }

    private String judge(JSONObject release) throws JSONException {
        String found = UpdateRules.version(release.getString("tag_name"));
        if (found == null || release.optBoolean("draft") || release.optBoolean("prerelease")) {
            return outcome("error");
        }
        boolean newer = UpdateRules.isNewer(found, BuildConfig.VERSION_NAME);
        boolean hasApk = false;
        boolean hasSums = false;
        JSONArray assets = release.optJSONArray("assets");
        for (int i = 0; newer && assets != null && i < assets.length(); i++) {
            JSONObject asset = assets.optJSONObject(i);
            String name = asset == null ? "" : asset.optString("name");
            hasApk |= name.equals(UpdateRules.apk(found));
            hasSums |= name.equals(UpdateRules.SUMS);
        }
        synchronized (lock) {
            offered = newer && hasApk && hasSums ? found : null;
        }
        if (!newer) {
            return outcome("current");
        }
        String date = release.optString("published_at");
        String notes = release.isNull("body") ? "" : release.optString("body").replace("\r\n", "\n").trim();
        return new JSONObject()
                .put("outcome", "newer")
                .put("version", found)
                .put("date", date.length() >= 10 ? date.substring(0, 10) : "")
                .put("notes", notes.length() > MAX_NOTES ? notes.substring(0, MAX_NOTES) : notes)
                .put("page", UpdateRules.page(FEED))
                .put("how", hasApk && hasSums ? "install" : "incomplete")
                .put("file", "")
                .toString();
    }

    /** A request that says nothing about who asks: no cookies, no credentials. */
    private static HttpURLConnection open(String url, String accept) throws IOException {
        HttpURLConnection connection = (HttpURLConnection) new URL(url).openConnection();
        connection.setConnectTimeout(15_000);
        connection.setReadTimeout(30_000);
        connection.setUseCaches(false);
        connection.setRequestProperty("Accept", accept);
        connection.setRequestProperty("User-Agent", "Looma");
        return connection;
    }

    // -----------------------------------------------------------------------------------------
    // The install

    private File folder() {
        return new File(activity.getCacheDir(), "update");
    }

    private void clearFolder() {
        File[] files = folder().listFiles();
        if (files != null) {
            for (File file : files) {
                if (!file.delete()) {
                    Log.w(TAG, "update: cannot delete " + file);
                }
            }
        }
    }

    private void run(int mine, String release) {
        try {
            clearFolder();
            if (!folder().isDirectory() && !folder().mkdirs()) {
                throw new Failure("disk-full", "cannot create " + folder());
            }
            String name = UpdateRules.apk(release);
            File sums = new File(folder(), UpdateRules.SUMS);
            download(mine, UpdateRules.download(FEED, release, UpdateRules.SUMS), sums, MAX_SUMS);
            String expected = UpdateRules.sumFor(readText(sums), name);
            if (expected == null) {
                throw new Failure("sums", UpdateRules.SUMS + " has no sum for " + name);
            }
            File apk = new File(folder(), name);
            String sum = download(mine, UpdateRules.download(FEED, release, name), apk, MAX_APK);
            enter(mine, "verifying");
            if (!sum.equals(expected)) {
                throw new Failure("checksum", name + " has the sum " + sum + ", not " + expected);
            }
            examine(apk, release);
            enter(mine, "installing");
            hand(mine, apk);
        } catch (Failure e) {
            clearFolder();
            fail(mine, e);
        } catch (RuntimeException e) {
            clearFolder();
            Log.e(TAG, "update", e);
            fail(mine, new Failure("android", String.valueOf(e)));
        }
    }

    /** Goes on to the next state, unless the person cancelled. */
    private void enter(int mine, String next) throws Failure {
        synchronized (lock) {
            if (mine != job) {
                throw new Failure("stopped", "cancelled");
            }
            state = next;
        }
    }

    private static String readText(File file) throws Failure {
        try (InputStream in = new FileInputStream(file)) {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] buffer = new byte[8 * 1024];
            for (int n; (n = in.read(buffer)) > 0; ) {
                bytes.write(buffer, 0, n);
            }
            return new String(bytes.toByteArray(), StandardCharsets.UTF_8);
        } catch (IOException e) {
            throw new Failure("download", String.valueOf(e));
        }
    }

    /** Downloads into a file and returns the SHA-256 of what came. */
    private String download(int mine, String url, File to, long limit) throws Failure {
        HttpURLConnection connection = null;
        try {
            connection = open(url, "application/octet-stream");
            int status = connection.getResponseCode();
            // Redirects are followed (GitHub hands the file over from another host), but never out
            // of https.
            if (status != 200 || !"https".equals(connection.getURL().getProtocol())) {
                throw new Failure("download", url + " answered " + status);
            }
            long length = connection.getContentLengthLong();
            if (length > limit) {
                throw new Failure("download", "the file is too large: " + length);
            }
            synchronized (lock) {
                if (mine == job) {
                    total = Math.max(0, length);
                }
            }
            MessageDigest sha = MessageDigest.getInstance("SHA-256");
            long done = 0;
            try (InputStream in = connection.getInputStream(); OutputStream out = new FileOutputStream(to)) {
                byte[] buffer = new byte[64 * 1024];
                for (int n; (n = in.read(buffer)) > 0; ) {
                    done += n;
                    if (done > limit) {
                        throw new Failure("download", "the file is too large");
                    }
                    out.write(buffer, 0, n);
                    sha.update(buffer, 0, n);
                    synchronized (lock) {
                        if (mine != job) {
                            throw new Failure("stopped", "cancelled");
                        }
                        received = done;
                    }
                }
            }
            if (length >= 0 && done != length) {
                throw new Failure("offline", "the download was cut at " + done + " of " + length);
            }
            return UpdateRules.hex(sha.digest());
        } catch (IOException e) {
            throw new Failure(isDiskFull(e) ? "disk-full" : "offline", url + ": " + e);
        } catch (NoSuchAlgorithmException e) {
            throw new Failure("android", "this device has no SHA-256");
        } finally {
            if (connection != null) {
                connection.disconnect();
            }
        }
    }

    private static boolean isDiskFull(Exception e) {
        return String.valueOf(e.getMessage()).contains("ENOSPC");
    }

    /** The package is this app, of the version that was asked for, and newer than the one running. */
    private void examine(File apk, String release) throws Failure {
        PackageManager packages = activity.getPackageManager();
        PackageInfo found = packages.getPackageArchiveInfo(apk.getPath(), 0);
        if (found == null) {
            throw new Failure("package", "the download is not an Android package");
        }
        if (!activity.getPackageName().equals(found.packageName) || !release.equals(found.versionName)) {
            throw new Failure("package", "the package is " + found.packageName + " " + found.versionName);
        }
        long mine;
        try {
            mine = packages.getPackageInfo(activity.getPackageName(), 0).getLongVersionCode();
        } catch (PackageManager.NameNotFoundException e) {
            throw new Failure("android", "the app cannot read its own version");
        }
        if (found.getLongVersionCode() <= mine) {
            throw new Failure("older", found.getLongVersionCode() + " is not newer than " + mine);
        }
    }

    /** Gives the package to Android's installer, which answers to Answer. */
    private void hand(int mine, File apk) throws Failure {
        PackageInstaller installer = activity.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params =
                new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(activity.getPackageName());
        params.setSize(apk.length());
        int id = -1;
        try {
            id = installer.createSession(params);
            synchronized (lock) {
                if (mine != job) {
                    throw new Failure("stopped", "cancelled");
                }
                session = id;
            }
            try (PackageInstaller.Session open = installer.openSession(id)) {
                try (InputStream in = new FileInputStream(apk); OutputStream out = open.openWrite("looma.apk", 0, apk.length())) {
                    byte[] buffer = new byte[64 * 1024];
                    for (int n; (n = in.read(buffer)) > 0; ) {
                        out.write(buffer, 0, n);
                    }
                    open.fsync(out);
                }
                Intent answer = new Intent(activity, Answer.class).setAction(Answer.ACTION);
                int flags = PendingIntent.FLAG_UPDATE_CURRENT;
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    // The installer writes its answer into the intent.
                    flags |= PendingIntent.FLAG_MUTABLE;
                }
                open.commit(PendingIntent.getBroadcast(activity, id, answer, flags).getIntentSender());
            }
        } catch (IOException | RuntimeException e) {
            if (id >= 0) {
                abandon(id);
            }
            throw new Failure(isDiskFull(e) ? "disk-full" : "android", String.valueOf(e));
        } catch (Failure e) {
            abandon(id);
            throw e;
        }
    }

    private void abandon(int id) {
        try {
            activity.getPackageManager().getPackageInstaller().abandonSession(id);
        } catch (RuntimeException e) {
            // It is gone already.
        }
    }

    // -----------------------------------------------------------------------------------------
    // The installer's answer

    private void answered(Intent intent) {
        int id = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1);
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        String message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
        int mine;
        synchronized (lock) {
            if (id != session || session < 0) {
                // About a session that was cancelled.
                return;
            }
            mine = job;
        }
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent ask = questionOf(intent);
            if (ask == null) {
                fail(mine, new Failure("android", "Android gave no question to show"));
                return;
            }
            synchronized (lock) {
                // Android does not let an app open a window from behind: it waits until it is back.
                if (!inFront) {
                    question = ask;
                    return;
                }
            }
            show(ask);
            return;
        }
        clearFolder();
        if (status == PackageInstaller.STATUS_SUCCESS || status == PackageInstaller.STATUS_FAILURE_ABORTED) {
            // Installed (normally never seen: Android stops the app to replace it), or the person
            // said no to Android: nothing failed.
            synchronized (lock) {
                reset();
            }
            return;
        }
        synchronized (lock) {
            session = -1;
        }
        String detail = "Android's installer: " + status + " " + message;
        if (UpdateRules.isAboutSignature(message)) {
            fail(mine, new Failure("signature", detail));
        } else if (status == PackageInstaller.STATUS_FAILURE_STORAGE) {
            fail(mine, new Failure("disk-full", detail));
        } else {
            fail(mine, new Failure("android", detail));
        }
    }

    @SuppressWarnings("deprecation")
    private static Intent questionOf(Intent intent) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent.class);
        }
        return intent.getParcelableExtra(Intent.EXTRA_INTENT);
    }

    private void show(Intent ask) {
        try {
            activity.startActivity(ask);
        } catch (RuntimeException e) {
            int mine;
            synchronized (lock) {
                mine = job;
            }
            fail(mine, new Failure("android", "Android's question cannot be shown: " + e));
        }
    }

    /** Receives what the installer says. It is not exported: only Android reaches it. */
    public static final class Answer extends BroadcastReceiver {
        static final String ACTION = "app.looma.UPDATE_ANSWER";

        @Override
        public void onReceive(Context context, Intent intent) {
            Updater updater = current;
            if (updater != null && ACTION.equals(intent.getAction())) {
                // On the main thread, like everything an activity does.
                updater.answered(intent);
            }
        }
    }
}
