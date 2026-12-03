// The rules of an update (UpdateRules.java), run by packaging/android/test-rules.sh with nothing but
// a JDK. Each line that does not hold is said, and the exit status is 1.

package app.looma;

public final class UpdateRulesTest {
    private static int failures;

    private static void same(Object expected, Object actual, String what) {
        if (expected == null ? actual != null : !expected.equals(actual)) {
            System.err.println(what + ": expected " + expected + ", got " + actual);
            failures++;
        }
    }

    public static void main(String[] arguments) {
        same("0.2.0", UpdateRules.version("v0.2.0"), "a tag");
        same("1.20.3", UpdateRules.version("1.20.3"), "a version");
        for (String bad : new String[] {null, "", "v", "1.2", "1.2.3.4", "01.2.3", "1.2.3-beta", "vv1.2.3", "1.2.3/..", "../1.2.3", " 1.2.3", "1.2.3\n"}) {
            same(null, UpdateRules.version(bad), "not a version: " + bad);
        }

        same(true, UpdateRules.isNewer("0.10.0", "0.9.9"), "numbers, not text");
        same(true, UpdateRules.isNewer("1.0.0", "0.99.99"), "the first number rules");
        same(false, UpdateRules.isNewer("0.2.0", "0.2.0"), "the same version");
        same(false, UpdateRules.isNewer("0.1.9", "0.2.0"), "a downgrade");
        same(false, UpdateRules.isNewer("nightly", "0.2.0"), "no version");
        same(false, UpdateRules.isNewer("0.2.0", ""), "no version of its own");

        String feed = "Grohle/Looma";
        same("https://github.com/Grohle/Looma/releases/download/v0.2.0/Looma-0.2.0-android.apk",
                UpdateRules.download(feed, "0.2.0", UpdateRules.apk("0.2.0")), "the only place a package comes from");
        same("https://api.github.com/repos/Grohle/Looma/releases/latest", UpdateRules.latest(feed), "the feed");

        String a = "a".repeat(64);
        String b = "B".repeat(64);
        String sums = a + "  Looma-0.2.0-android.apk\r\n" + b + " *other.zip\nnot a line\n" + a + "\n";
        same(a, UpdateRules.sumFor(sums, "Looma-0.2.0-android.apk"), "a sum");
        same("b".repeat(64), UpdateRules.sumFor(sums, "other.zip"), "a sum in capitals, in binary mode");
        same(null, UpdateRules.sumFor(sums, "Looma-0.2.0-android"), "the start of a name");
        same(null, UpdateRules.sumFor(sums, "x/Looma-0.2.0-android.apk"), "a longer name");
        same(null, UpdateRules.sumFor("abc  x", "x"), "a short sum");
        same(null, UpdateRules.sumFor(a + "  x\n" + b + "  x\n", "x"), "two sums");
        same(a, UpdateRules.sumFor(a + "  x\n" + a + "  x\n", "x"), "the same sum twice");

        same(null, UpdateRules.outcome(200, ""), "a good answer");
        same("none", UpdateRules.outcome(404, "{\"message\":\"Not Found\"}"), "a private repository");
        same("rate-limited", UpdateRules.outcome(403, "API rate limit exceeded"), "too many questions");
        same("rate-limited", UpdateRules.outcome(429, ""), "too many questions");
        same("error", UpdateRules.outcome(403, "blocked"), "a refusal");
        same("error", UpdateRules.outcome(500, ""), "a server that fails");

        long day = 24L * 60 * 60 * 1000;
        same(true, UpdateRules.isDue(0, day), "the first check");
        same(false, UpdateRules.isDue(day, 2 * day - 1), "the same day");
        same(true, UpdateRules.isDue(day, 2 * day), "the next day");
        same(true, UpdateRules.isDue(5 * day, day), "a clock that was ahead");

        same(true, UpdateRules.isAboutSignature("INSTALL_FAILED_UPDATE_INCOMPATIBLE: signatures do not match"), "another key");
        same(false, UpdateRules.isAboutSignature("INSTALL_FAILED_INSUFFICIENT_STORAGE"), "another failure");
        same(false, UpdateRules.isAboutSignature(null), "no message");
        same("000f10ff", UpdateRules.hex(new byte[] {0, 15, 16, -1}), "hexadecimal");

        if (failures > 0) {
            System.exit(1);
        }
        System.out.println("the rules hold");
    }
}
