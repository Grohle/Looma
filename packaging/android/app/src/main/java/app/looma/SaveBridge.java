// `window.LoomaAndroid`: the contract of docs/HOST.md, section 2.
//
//   saveBegin(name, mime) -> id   starts a file in Downloads/Looma
//   saveAppend(id, base64)        appends a piece (at most 256 KiB of base64)
//   saveFinish(id) -> name        closes the file and returns the name it was given
//   saveAbort(id)                 discards it
//   version() -> text             the app's version
//
// The page sends a file in pieces because one call cannot carry a large one. Files are written
// through MediaStore, which from Android 10 needs no storage permission for files the app
// itself creates. A call that fails throws; the page sees a JavaScript exception, and the
// reason is in the device log. Ids are short decimal texts, valid until finish or abort.
//
// The WebView calls these methods on a thread of its own, not on the main thread.

package app.looma;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Base64;
import android.util.Log;
import android.webkit.JavascriptInterface;
import android.webkit.MimeTypeMap;

import java.io.IOException;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

public final class SaveBridge {
    /** The name the page finds this object under. */
    static final String NAME = "LoomaAndroid";

    private static final String TAG = MainActivity.TAG;
    /** Where the files go, below the device's Downloads. */
    private static final String FOLDER = "Looma";
    /** The contract's limit for one piece, in characters of base64. */
    private static final int MAX_PIECE = 256 * 1024;
    /** The largest file, the same as the desktop shell's limit for one request. */
    private static final long MAX_FILE = 256L * 1024 * 1024;
    /** Files being written at once: the page writes one at a time. */
    private static final int MAX_OPEN = 4;

    /** A file being written: its row in MediaStore, hidden from other apps until finished. */
    private static final class Pending {
        final Uri row;
        final OutputStream out;
        final String name;
        long written;

        Pending(Uri row, OutputStream out, String name) {
            this.row = row;
            this.out = out;
            this.name = name;
        }
    }

    private final ContentResolver resolver;
    private final String version;
    private final Map<String, Pending> open = new HashMap<>();
    private int counter;

    SaveBridge(Context context) {
        resolver = context.getContentResolver();
        String name = "";
        try {
            name = context.getPackageManager().getPackageInfo(context.getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException e) {
            Log.w(TAG, "the app cannot read its own version", e);
        }
        version = name == null ? "" : name;
    }

    @JavascriptInterface
    public String version() {
        return version;
    }

    @JavascriptInterface
    public String saveBegin(String name, String mime) {
        String display = cleanName(name);
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, display);
        values.put(MediaStore.MediaColumns.MIME_TYPE, storedType(display, mime));
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/" + FOLDER);
        values.put(MediaStore.MediaColumns.IS_PENDING, 1);

        synchronized (open) {
            if (open.size() >= MAX_OPEN) {
                throw failure("too many files are being saved at once", null);
            }
        }
        Uri row = null;
        try {
            row = resolver.insert(MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values);
            if (row == null) {
                throw new IOException("MediaStore gave no row");
            }
            OutputStream out = resolver.openOutputStream(row);
            if (out == null) {
                throw new IOException("MediaStore gave no stream");
            }
            synchronized (open) {
                String id = Integer.toString(++counter);
                open.put(id, new Pending(row, out, display));
                return id;
            }
        } catch (IOException | RuntimeException e) {
            discard(row);
            throw failure("cannot start " + display, e);
        }
    }

    @JavascriptInterface
    public void saveAppend(String id, String base64) {
        Pending file = find(id);
        if (base64 == null || base64.length() > MAX_PIECE) {
            throw failure("a piece of " + file.name + " is missing or over 256 KiB of base64", null);
        }
        try {
            byte[] bytes = Base64.decode(base64, Base64.DEFAULT);
            if (file.written + bytes.length > MAX_FILE) {
                throw new IOException("the file is over 256 MiB");
            }
            file.out.write(bytes);
            file.written += bytes.length;
        } catch (IOException | RuntimeException e) {
            // Base64.decode throws IllegalArgumentException for text that is not base64.
            throw failure("cannot write " + file.name, e);
        }
    }

    @JavascriptInterface
    public String saveFinish(String id) {
        Pending file = take(id);
        if (file == null) {
            throw failure("there is no file " + id, null);
        }
        try {
            file.out.close();
            ContentValues done = new ContentValues();
            done.put(MediaStore.MediaColumns.IS_PENDING, 0);
            resolver.update(file.row, done, null, null);
        } catch (IOException | RuntimeException e) {
            discard(file.row);
            throw failure("cannot finish " + file.name, e);
        }
        // Android numbers a name that is taken ("shirt (1).looma"): the page is told the real one.
        String saved = file.name;
        try (Cursor cursor = resolver.query(file.row, new String[] {MediaStore.MediaColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) {
                saved = cursor.getString(0);
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "the saved file's name could not be read back", e);
        }
        return saved;
    }

    /** Discards a file. An id that is unknown (finished, aborted, never begun) is not an error. */
    @JavascriptInterface
    public void saveAbort(String id) {
        Pending file = take(id);
        if (file != null) {
            close(file);
            discard(file.row);
        }
    }

    /** Discards every file still being written: the page that was writing them is gone. */
    void abortAll() {
        List<Pending> files;
        synchronized (open) {
            files = new ArrayList<>(open.values());
            open.clear();
        }
        for (Pending file : files) {
            close(file);
            discard(file.row);
        }
    }

    private Pending find(String id) {
        Pending file;
        synchronized (open) {
            file = open.get(id);
        }
        if (file == null) {
            throw failure("there is no file " + id, null);
        }
        return file;
    }

    private Pending take(String id) {
        synchronized (open) {
            return open.remove(id);
        }
    }

    private static void close(Pending file) {
        try {
            file.out.close();
        } catch (IOException e) {
            // The row is deleted next, whatever was written.
        }
    }

    private void discard(Uri row) {
        if (row == null) {
            return;
        }
        try {
            resolver.delete(row, null, null);
        } catch (RuntimeException e) {
            Log.w(TAG, "an unfinished file could not be removed", e);
        }
    }

    /** Logs why a call failed and gives the exception that tells the page it did. */
    private static IllegalStateException failure(String message, Throwable cause) {
        Log.e(TAG, "save: " + message, cause);
        return new IllegalStateException(message, cause);
    }

    /** A file name Android accepts: no path, no control character, not hidden, not empty. */
    static String cleanName(String name) {
        String clean = name == null ? "" : name.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_").trim();
        while (clean.startsWith(".")) {
            clean = clean.substring(1);
        }
        if (clean.length() > 120) {
            // Keep the extension when the name is cut.
            int dot = clean.lastIndexOf('.');
            String extension = dot > 0 && clean.length() - dot <= 12 ? clean.substring(dot) : "";
            clean = clean.substring(0, 120 - extension.length()) + extension;
        }
        return clean.isEmpty() ? "garment" : clean;
    }

    /**
     * The media type to store a file under, chosen so that the file keeps its name. MediaStore
     * adds the type's usual extension to a name whose own extension belongs to another type
     * ("pattern.obj" stored as text/plain becomes "pattern.obj.txt"). So: the type Android
     * itself gives the name's extension, when it knows the extension; else the type the page
     * asked for, when Android ties no extension to it (application/x-looma); else plain
     * bytes, which never renames.
     */
    static String storedType(String name, String asked) {
        MimeTypeMap types = MimeTypeMap.getSingleton();
        int dot = name.lastIndexOf('.');
        String extension = dot < 0 ? "" : name.substring(dot + 1).toLowerCase(Locale.ROOT);
        String known = extension.isEmpty() ? null : types.getMimeTypeFromExtension(extension);
        if (known != null) {
            return known;
        }
        if (asked != null
                && asked.matches("[a-z0-9][a-z0-9.+-]*/[a-z0-9][a-z0-9.+-]*")
                && types.getExtensionFromMimeType(asked) == null) {
            return asked;
        }
        return "application/octet-stream";
    }
}
