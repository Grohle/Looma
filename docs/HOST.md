# The host contract

The interface is a folder of static files (`ui/dist/`): `index.html`, hashed files under
`assets/`, and the engine at `engine/looma.wasm`. It runs unchanged in three hosts, and
asks each only for what a web page cannot do alone: choosing files and writing them.

The interface finds its host once at start, in this order.

## 1. Desktop shell (`looma`, Linux and Windows)

The shell is a local web server bound to `127.0.0.1` that serves the interface from memory and
opens it in an application window. It passes a random token in the URL fragment
(`http://127.0.0.1:<port>/#token=<hex>`), which never reaches a server log or a referrer.

The page detects the shell by the token and by `GET /api/info` answering. Every `/api/` request
carries the header `X-Looma-Token: <token>`. The shell refuses any request whose `Host`
is not `127.0.0.1:<port>` or `localhost:<port>` (421), any `/api/` request with a foreign
`Origin` (403) and any without the right token (401). It sends no CORS headers.

| Request | Body | Answer |
|---|---|---|
| `GET /api/info` | | `{"app":"looma","version":"0.1.1","platform":"linux"\|"windows","dialogs":true\|false}` |
| `POST /api/dialog/open` | `{"extensions":["looma"]}` | `{"grant":"<id>","name":"shirt.looma"}` or `{"cancelled":true}` |
| `POST /api/dialog/save` | `{"suggested":"shirt.looma","extensions":["looma"]}` | `{"grant":"<id>","name":"shirt.looma"}` or `{"cancelled":true}` |
| `GET /api/file?grant=<id>` | | the file's bytes |
| `PUT /api/file?grant=<id>` | the new bytes | `{"bytes":1234}`; written to a temporary neighbour and renamed over the target |
| `GET /api/startup` | | `{"grant":"<id>","name":"shirt.looma"}` for a project named on the command line, once; otherwise `{}` |
| `POST /api/alive` | | `{}`; the page sends it every 5 seconds |

and the requests about updates, in [their own section](#updates).

Rules the shell keeps:

- A **grant** names one file the person chose in a dialog (or on the command line) during this
  run. The page never sends a path, so it cannot read or write anything the person did not choose.
  A grant from a save dialog may be written and read back; one from an open dialog may be read,
  and written only if its extension is `looma` (saving a project over itself).
- Writable extensions are `looma`, `png`, `obj`, `svg`, `dxf`, `dwg`, `repack`, `csv`,
  `pdf`, `plt`, `glb`, `stl`, `ply`, `zip`, `lview`, `ltape`,
  `lpose`, `lsize`, `lmotion`. Anything else is refused (403).
- A request body is at most 256 MiB. Errors are JSON: `{"error":"<code>","message":"<sentence>"}`.
- `dialogs` is false when the system has no dialog program (on Linux: neither `zenity` nor
  `kdialog`); the interface then falls back to the browser's own file picker and download.
- The shell exits when its window's process ends, or when no `/api/alive` has arrived for 20
  seconds (60 at start).

## 2. Android

A single activity with a full-screen WebView serves the same files from the APK's assets under
`https://appassets.androidplatform.net/`. The page detects it by `window.LoomaAndroid`:

| Call | Does |
|---|---|
| `saveBegin(name, mime)` → id | starts a file in `Downloads/Looma` |
| `saveAppend(id, base64)` | appends a piece (pieces of at most 256 KiB of base64) |
| `saveFinish(id)` → name | closes the file and returns the name it was given |
| `saveAbort(id)` | discards it |
| `version()` → text | the app's version |

Opening a file uses the page's own `<input type="file">`, which the activity answers with the
system's document picker.

## 3. Plain browser

No host at all: opening uses `<input type="file">`, saving uses the File System Access API where
the browser has it and a download otherwise. This is also how the interface runs under `npm run
dev` and in tests.

## Updates

Looma can look for a new version and install it from inside (`ui/src/updates.ts` and
`panels/updates.ts`; `engine/crates/cc-app/src/update/`; `Updater.java`). The code is adapted from
Repackshot's, module by module.

**The host does everything and the page only asks.** The page has no network of its own in any
host. It asks for a check, shows the answer, and sends back the version it was offered; it never
sends an address or a file name. A plain browser has no updates, and its menu no entry for them.

### The feed

`packaging/update-feed.txt` names the repository, and it is the only place that does: the shell
includes the file when it is compiled and `build.gradle` reads it. A check is one anonymous `GET` to
`https://api.github.com/repos/<repository>/releases/latest`. Of the answer only the tag (`vX.Y.Z`,
nothing else), the date, the notes (shown as text, never as markup) and the names and sizes of the
files are used. Files are downloaded only from
`https://github.com/<repository>/releases/download/v<version>/`, under the names
`packaging/package.sh` gives them, over https also after redirects. No token or credential is read,
sent or asked for; `curl` is run with `--disable`, so that a `.curlrc` adds nothing either.

A repository that is private, or has no release, answers 404. That is the ordinary outcome `none`:
the quiet check says nothing, and a check the person asked for says that there are no public
releases to check yet.

The quiet check happens a few seconds after the start, **at most once a day**, and the dialog has the
switch to turn it off. The host keeps both (`<data dir>/updates.json`; the app's preferences on
Android), because the page's own storage belongs to its address and the desktop's port is another
one on every run. **Nothing is downloaded or installed until the person presses Install.**

### Desktop shell

| Request | Body | Answer |
|---|---|---|
| `GET /api/update` | | the status |
| `POST /api/update/check` | `{"quiet":true}` for the one at start | what was found |
| `POST /api/update/install` | `{"version":"0.2.0"}`, the one the last check offered | the status |
| `POST /api/update/cancel` | | the status; stops a download, clears a failure |
| `POST /api/update/settings` | `{"auto":false}` | the status |
| `POST /api/update/restart` | `{"grant":"<id>"}` of the open project, or `{}` | the status; 409 when there is nothing to restart into |

What was found: `{"outcome":"newer","version","date","notes","page","how","file"}`, or only an
`outcome`: `skipped` (quiet, and not due), `none`, `current`, `offline`, `rate-limited`, `no-curl`,
`error`. `how` is `install`; `packaged` (then `file` is the `.deb` to install by hand); `incomplete`
(the release lacks the package for this system, or the sums); or `other`.

The status: `{"state","version","received","total","error","mode","auto","restart"}`. `state` goes
`idle`, `downloading`, `verifying`, `installing`, `ready`, or `failed` with a code in `error`, one of
those in `FAILURES` of `ui/src/updates.ts`.

**Which copies update themselves.** One that was unpacked from the `.tar.gz` or the `.zip`: an x86-64
shell with the package's other files beside it. One that dpkg owns (in `/opt/looma`, or on dpkg's list
of the package) refuses, and says to install the new `.deb`. A build folder refuses too.

**An install**, in order: `SHA256SUMS.txt`; the package; its SHA-256 against its line in the sums;
the whole package unpacked into `.looma-update/new/` beside the program (names that climb, links and
anything that is not a file are refused); the new shell asked for its `--version`, which must be the
one promised; and only then the swap. Each file of the package takes its place and the one that was
there moves to `.looma-update/old/`, the shell last. A step that fails undoes the ones before it; a
swap that was cut by a power failure is undone by the next start; a finished one leaves `old/`, which
the next start deletes. Files the package does not have are never touched. Only a version later than
the one running is ever installed. A lock keeps two windows of one copy from updating at once.

**The restart is the person's.** The running shell goes on with the interface it has in memory, and
the new version opens the next time Looma is started. *Restart now* saves the garment first if it has
changes, closes the window (the shell does it after six seconds if the page cannot) and starts the new version with the project open (`--after-update` makes
it wait for the port). Closing the window by hand just closes it; in the middle of a download, it
drops the download. With `--serve-only` there is no restart: the dialog says to close Looma.

The checksum proves that the file is the one the release lists. The desktop packages have no signature,
so what stands behind them is the GitHub account that publishes the release.

### Android

The page detects `window.LoomaAndroidUpdates`:

| Call | Does |
|---|---|
| `check(quiet)` | starts a check |
| `checked()` → text | what was found, as above; empty while the check is under way |
| `install(version)` → text | the status |
| `cancel()` → text | the status |
| `setAuto(auto)` → text | the status |
| `status()` → text | the status |

The app downloads the APK, checks its SHA-256 against `SHA256SUMS.txt`, that it is this app's package,
of the version asked for and newer than the one installed, and hands it to Android's `PackageInstaller`.
Android always asks the person (the first time also whether Looma may install apps), refuses a package
signed with another key, closes the app and replaces it. There is no `ready` and no restart.

The app asks for two permissions for this, `INTERNET` and `REQUEST_INSTALL_PACKAGES`;
`packaging/verify.sh` fails on any other. The WebView still has no network: its loads are blocked, any
address that is not the app's own is refused, and the page is sent with `connect-src 'self'`.

## Versions

The application's version is the `version` of `[workspace.package]` in `engine/Cargo.toml`. The
shell, the command line and the WebAssembly module all report it; `ui/package.json` and the
Android `versionName` must match it, and CI checks that they do.
