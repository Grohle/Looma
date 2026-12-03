// What an update may be: the rules of Updater without anything of Android in them, so that
// packaging/android/test-rules.sh can run them on any computer with a JDK. The desktop shell keeps
// the same rules (engine/crates/cc-app/src/update/feed.rs). Adapted from Repackshot (Updater.java,
// same owner and licence).
//
// No address ever comes from outside: the addresses are built from the repository the app was
// built with, the version, and the names packaging/package.sh gives the files.

package app.looma;

import java.util.Locale;

final class UpdateRules {
    static final String SUMS = "SHA256SUMS.txt";

    private UpdateRules() {
    }

    /** `0.2.0` out of `v0.2.0` or `0.2.0`; null for anything else. */
    static String version(String tag) {
        if (tag == null) {
            return null;
        }
        String version = tag.startsWith("v") ? tag.substring(1) : tag;
        return version.matches("(0|[1-9][0-9]{0,8})\\.(0|[1-9][0-9]{0,8})\\.(0|[1-9][0-9]{0,8})") ? version : null;
    }

    /** Whether a version is later than another. False when either is not a version. */
    static boolean isNewer(String version, String current) {
        if (version(version) == null || version(current) == null) {
            return false;
        }
        String[] a = version(version).split("\\.");
        String[] b = version(current).split("\\.");
        for (int i = 0; i < 3; i++) {
            int order = Integer.compare(Integer.parseInt(a[i]), Integer.parseInt(b[i]));
            if (order != 0) {
                return order > 0;
            }
        }
        return false;
    }

    static String apk(String version) {
        return "Looma-" + version + "-android.apk";
    }

    static String latest(String feed) {
        return "https://api.github.com/repos/" + feed + "/releases/latest";
    }

    static String page(String feed) {
        return "https://github.com/" + feed + "/releases";
    }

    static String download(String feed, String version, String file) {
        return "https://github.com/" + feed + "/releases/download/v" + version + "/" + file;
    }

    /**
     * The SHA-256 a sums file gives for a name, in lower case, or null. The lines are
     * `<64 hex>  <name>`, as sha256sum writes them; a name with two different sums is not trusted.
     */
    static String sumFor(String sums, String name) {
        String found = null;
        for (String line : sums.split("\r?\n")) {
            if (!line.matches("[0-9a-fA-F]{64} [ *].+") || !line.substring(66).equals(name)) {
                continue;
            }
            String sum = line.substring(0, 64).toLowerCase(Locale.ROOT);
            if (found != null && !found.equals(sum)) {
                return null;
            }
            found = sum;
        }
        return found;
    }

    /** What a failed answer of the feed means to the page; null for a good one. */
    static String outcome(int status, String body) {
        if (status == 200) {
            return null;
        }
        // A private repository answers as one that has no release: nothing to check yet.
        if (status == 404) {
            return "none";
        }
        return status == 429 || (status == 403 && body.contains("rate limit")) ? "rate-limited" : "error";
    }

    /** A day has passed since the last check, or the clock was wrong then. Milliseconds. */
    static boolean isDue(long last, long now) {
        return last > now || now - last >= 24L * 60 * 60 * 1000;
    }

    /** Whether an installer's refusal is about the key the package is signed with. */
    static boolean isAboutSignature(String message) {
        String text = message == null ? "" : message.toLowerCase(Locale.ROOT);
        return text.contains("signature") || text.contains("update_incompatible")
                || text.contains("inconsistent_certificates");
    }

    static String hex(byte[] bytes) {
        StringBuilder text = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) {
            text.append(Character.forDigit((b >> 4) & 15, 16)).append(Character.forDigit(b & 15, 16));
        }
        return text.toString();
    }
}
