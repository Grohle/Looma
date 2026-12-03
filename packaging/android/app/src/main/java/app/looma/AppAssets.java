// The interface's files, answered from the APK's assets under the app's own https origin.
//
// The APK carries ui/dist as assets/web/. The WebView asks for
// https://appassets.androidplatform.net/<path> and MainActivity hands the request here; no
// network is involved. The host is one Google keeps unresolvable for exactly this use, so the
// page has a real https origin (module scripts, WebAssembly streaming, storage) with no server.

package app.looma;

import android.content.res.AssetManager;
import android.net.Uri;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

final class AppAssets {
    static final String HOST = "appassets.androidplatform.net";
    static final String ORIGIN = "https://" + HOST;
    /** The page, as the desktop shell serves it: at the root. */
    static final String START_URL = ORIGIN + "/";
    /** The folder of the interface inside the APK's assets. */
    private static final String FOLDER = "web";
    /**
     * The page talks to its own origin and to nobody else, WebSockets included, which
     * shouldInterceptRequest never sees. (The desktop shell's policy says more; this one leaves
     * scripts alone, because older WebViews have no way to allow WebAssembly and nothing else.)
     */
    private static final String POLICY = "connect-src 'self'; object-src 'none'; frame-src 'none'; base-uri 'self'; form-action 'self'";

    private AppAssets() {
    }

    /** Whether a URL is one of the app's own: https, this host, the default port. */
    static boolean owns(Uri url) {
        return url != null
                && "https".equalsIgnoreCase(url.getScheme())
                && HOST.equalsIgnoreCase(url.getHost())
                && (url.getPort() == -1 || url.getPort() == 443);
    }

    /** The answer to a request for one of the app's own URLs: the asset, or a refusal. */
    static WebResourceResponse respond(AssetManager assets, WebResourceRequest request) {
        String method = request.getMethod();
        if (!"GET".equalsIgnoreCase(method) && !"HEAD".equalsIgnoreCase(method)) {
            return refusal(405, "Method Not Allowed");
        }
        // Uri.getPath() gives the path with its %XX escapes undone, without query or fragment.
        String path = request.getUrl().getPath();
        if (path == null || path.isEmpty() || path.equals("/")) {
            path = "/index.html";
        }
        if (!isPlain(path)) {
            return refusal(404, "Not Found");
        }
        try {
            InputStream data = assets.open(FOLDER + path, AssetManager.ACCESS_STREAMING);
            String type = mediaType(path);
            Map<String, String> headers = new HashMap<>();
            // The files change only with the app; the WebView asks again each time it starts.
            headers.put("Cache-Control", "no-cache");
            headers.put("X-Content-Type-Options", "nosniff");
            headers.put("Content-Security-Policy", POLICY);
            return new WebResourceResponse(type, isText(type) ? "utf-8" : null, 200, "OK", headers, data);
        } catch (IOException e) {
            // Not in the APK (or a folder): the same answer as any unknown path.
            return refusal(404, "Not Found");
        }
    }

    /** An empty answer with an error status. Also what any URL outside the app gets. */
    static WebResourceResponse refusal(int status, String reason) {
        return new WebResourceResponse("text/plain", "utf-8", status, reason,
                new HashMap<String, String>(), new ByteArrayInputStream(new byte[0]));
    }

    /**
     * A path that names a file below the interface's folder and nothing else: it starts with
     * one slash, has no ".." anywhere, no empty segment, no backslash, no control character,
     * and does not end in a slash.
     */
    static boolean isPlain(String path) {
        if (!path.startsWith("/") || path.endsWith("/")) {
            return false;
        }
        if (path.contains("..") || path.contains("//") || path.indexOf('\\') >= 0) {
            return false;
        }
        for (int i = 0; i < path.length(); i++) {
            if (path.charAt(i) < 0x20 || path.charAt(i) == 0x7f) {
                return false;
            }
        }
        return true;
    }

    /**
     * The media type of a file of the interface, by its extension: the same table as the
     * desktop shell's (engine/crates/cc-app/src/content_type.rs).
     */
    static String mediaType(String path) {
        int dot = path.lastIndexOf('.');
        int slash = path.lastIndexOf('/');
        String extension = dot > slash ? path.substring(dot + 1).toLowerCase(Locale.ROOT) : "";
        switch (extension) {
            case "html":
            case "htm":
                return "text/html";
            case "js":
            case "mjs":
                return "text/javascript";
            case "css":
                return "text/css";
            case "wasm":
                // WebAssembly.instantiateStreaming refuses any other type.
                return "application/wasm";
            case "json":
            case "map":
                return "application/json";
            case "webmanifest":
                return "application/manifest+json";
            case "svg":
                return "image/svg+xml";
            case "png":
                return "image/png";
            case "jpg":
            case "jpeg":
                return "image/jpeg";
            case "webp":
                return "image/webp";
            case "gif":
                return "image/gif";
            case "avif":
                return "image/avif";
            case "ico":
                return "image/x-icon";
            case "txt":
                return "text/plain";
            case "xml":
                return "application/xml";
            case "woff2":
                return "font/woff2";
            case "woff":
                return "font/woff";
            case "ttf":
                return "font/ttf";
            case "otf":
                return "font/otf";
            default:
                return "application/octet-stream";
        }
    }

    private static boolean isText(String type) {
        return type.startsWith("text/")
                || type.equals("application/json")
                || type.equals("application/manifest+json")
                || type.equals("application/xml")
                || type.equals("image/svg+xml");
    }
}
