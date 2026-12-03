# Packaging and release

Everything here runs on your own machine. There is no CI server: GitHub only stores the
repository and the files of each release.

| File | For |
|---|---|
| `Looma-<v>-linux-x64.tar.gz` | Linux: the two programs, a menu entry and `install-desktop-entry.sh` |
| `looma_<v>_amd64.deb` | Debian and Ubuntu: the same under `/opt/looma`, commands in `/usr/bin` |
| `Looma-<v>-windows-x64.zip` | Windows: `looma.exe` and `looma-cli.exe` |
| `Looma-<v>-android.apk` | Android 10 and later |
| `SHA256SUMS.txt` | the checksums of the files above |

`<v>` is the version in `engine/Cargo.toml`, the only place that states it.
`tools/check-version.sh` fails when `ui/package.json` says something else.

## The scripts

| Script | Does |
|---|---|
| `tools/ci.sh` | the gate: versions, zero dependencies, `fmt`, `clippy`, tests, the WebAssembly build, the Windows check, then the interface's type check, build and tests. `--quick` for a faster pass |
| `tools/install-hooks.sh` | installs a git `pre-push` hook that runs `tools/ci.sh --quick` (skip once with `git push --no-verify`) |
| `packaging/build.sh` | builds everything from a clean checkout, then calls `package.sh` |
| `packaging/package.sh` | packages what is built into `out/release/` |
| `packaging/verify.sh` | checks the packages: contents, the programs run, the shell serves, the APK's signature |
| `packaging/release.sh` | gate, build, verify; with `--publish`, the tag and the GitHub release |
| `packaging/android/toolchain.sh` | once: installs the JDK, Gradle and the Android SDK for your user |
| `packaging/android/create-signing-key.sh` | once: creates the Android signing key |
| `packaging/android/test-rules.sh` | tests the Android app's update rules; part of the gate, needs only the JDK |

Each has `--help`.

## Setting up, once

Rust 1.94.1 (the pinned version; the scripts select it through `RUSTUP_TOOLCHAIN`) with the
targets `wasm32-unknown-unknown`, `x86_64-unknown-linux-musl` and `x86_64-pc-windows-gnu`, Node 22, the `mingw-w64` package
for the Windows programs, `dpkg-deb` and `zip`. Then:

```bash
packaging/android/toolchain.sh --accept-licences    # about 1.4 GB, in ~/.local/share/looma-toolchain
packaging/android/create-signing-key.sh             # the key, in ~/looma-keys
tools/install-hooks.sh                              # the gate before every push
```

`toolchain.sh` needs no root and writes to one folder: Eclipse Temurin JDK 17.0.21.1+2, Gradle
8.11.1, the Android command-line tools 19.0 and, through their `sdkmanager`, the platform
`android-35` and the build tools 35.0.0. Downloads are checked against SHA-256 sums written in
the script. `--accept-licences` accepts Google's Android SDK licences for you; without it,
`sdkmanager` shows them and asks. The other scripts find the folder by themselves.

The Android project pins the **Android Gradle Plugin 8.9.1**, which asks for Gradle 8.11.1 or
later, JDK 17 and build tools 35.0.0. There is no Gradle wrapper in the repository, because a
wrapper is a binary file.

## The Android signing key: back it up

Android updates an app only with a package signed by the same key. So a release is signed with
the one release key or it is not built: without the key the build fails, and nothing ever
falls back to a debug key.

`create-signing-key.sh` writes two files in `~/looma-keys` (folder 700, files 600,
outside the repository; `.gitignore` refuses `*.p12`, `*.jks` and `*.keystore` anyway):

- `looma-release.p12`: the keystore (PKCS12, made with `openssl` alone), an RSA 4096
  key named `looma`;
- `signing.env`: the four `LOOMA_ANDROID_*` variables, with a random password.
  `package.sh` reads it by itself, for the Android build only.

**Copy both files somewhere safe that is not this computer, now. If the key is lost, nobody
can update: every user has to uninstall Looma and install it again.** The script never
replaces a key that exists. To use a key kept elsewhere, set the four variables yourself:
`LOOMA_ANDROID_KEYSTORE` (the file), `_KEYSTORE_PASSWORD`, `_KEY_ALIAS`, `_KEY_PASSWORD`.

## Building

```bash
packaging/build.sh                         # everything
packaging/build.sh --only linux            # the tarball and the .deb
packaging/build.sh --only linux,windows
packaging/build.sh --only android
packaging/verify.sh                        # check what is in out/release/
```

`build.sh` builds the engine as WebAssembly, the interface (`ui/dist/`, after a clean `npm
ci`), the programs for Linux and for Windows, then calls `package.sh`. `package.sh` alone
packages again what is already built. Without `--only`, an Android app that cannot be built
(no toolchain, no key) is skipped with a message; named in `--only`, it is an error.

The archives are reproducible: sorted entries, owner 0, and one time for every file,
`SOURCE_DATE_EPOCH`, which defaults to the time of the last commit. Two builds of the same
commit on the same machine give the same bytes.

The Linux programs are static (`x86_64-unknown-linux-musl`): they carry their own C library and
run on any x86-64 Linux, whatever its distribution or age. The `.deb` depends on nothing.

The logo is drawn once, in `docs/media/logo.svg`. After changing it, run `tools/make-icons.sh`
and bring the two redrawn copies along by hand: the Android launcher icon
(`packaging/android/app/src/main/res/drawable/ic_launcher_foreground.xml`) and the interface's
small mark (`logo` in `ui/src/dom.ts`).

A debug build of the Android app needs none of your keys (Gradle makes a throwaway one in
`~/.android/debug.keystore` the first time) and is a different app
(`app.looma.debug`), so it can be installed next to the released one: `gradle -p
packaging/android assembleDebug`, after copying `ui/dist` to
`packaging/android/build-assets/web`.

## Updates from inside the application

An installed Looma looks for releases by itself and installs them when the person asks
(`docs/HOST.md`, "Updates"). That makes a few things of a release a promise to the copies that are
already out there:

- **The repository** is named in `packaging/update-feed.txt` and nowhere else in the code. A copy
  follows the one it was built with.
- **The tag** is `v<version>`, and the release is neither a draft nor a pre-release: those are not
  offered to anyone.
- **The names** of the packages and of `SHA256SUMS.txt`, the folder `Looma-<version>/` inside the
  archives, and `LICENSE`, `README.txt` and `looma-cli` beside the shell (a copy is known to come from
  a package by them) are what `package.sh` writes today. Tests compare them with the script. A
  release that lacks the package for a system is shown there, but cannot be installed.
- **The archives** are a plain ustar `.tar.gz` and a `.zip` of files, with names of ASCII letters,
  digits and `._-+`. Links are refused.
- **The Android key** has to be the same one, for ever (above).

While the repository is private, its releases answer 404 to everyone and the application says that
there are no public releases to check yet. Nothing has to change in the code when it is made public.
To give updates from another public repository, change `update-feed.txt` before a release is built.

The APK asks for exactly two permissions, `INTERNET` and `REQUEST_INSTALL_PACKAGES`; `verify.sh`
fails on any difference. The `.deb` recommends `curl`, which the check uses, and is updated by the
package manager only.

## Releasing

Set the version in `engine/Cargo.toml` and `ui/package.json`, let the two lock files follow
(`cargo metadata` in `engine/`, `npm install --package-lock-only` in `ui/`), write
`docs/release-notes/v<version>.md` if you want notes of your own, and commit. Then:

```bash
packaging/release.sh             # gate, build, verify; says what it would upload
packaging/release.sh --publish   # the same, then the tag and the GitHub release
```

`--publish` is refused, before anything is built, when there are uncommitted changes, when the
tag `v<version>` exists already here or on GitHub, or when `gh` is not signed in. Only after
the gate, the build and the verification have all passed does it create the tag, push it, and
run `gh release create` with the five files. The repository is private, and so are its
releases.
