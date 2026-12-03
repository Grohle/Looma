# cc-app: the desktop shell (`looma`)

The Looma application for Linux and Windows. It is a local web server that serves the
interface from memory, a browser window opened on it, and the native file dialogs a web page
cannot show by itself. The contract with the interface is `docs/HOST.md`, section 1.

It uses nothing but `std` and the workspace crates, and no `unsafe`: what the system does for it
(the window, the dialogs) it does through programs that are already installed, each run as a
separate process.

| Part | File | Does |
|---|---|---|
| Embedding | `build.rs`, `src/assets.rs` | every file of `ui/dist` becomes part of the binary |
| HTTP | `src/http.rs` | the request reader and the response writer |
| Server | `src/server.rs` | who may ask (Host, Origin, token) and the requests of the contract |
| Grants | `src/grants.rs` | the files the person chose, and what may be written |
| Dialogs | `src/dialogs.rs` | `zenity` or `kdialog` on Linux, PowerShell and Windows Forms on Windows |
| Window | `src/browser.rs` | a Chromium-family browser in app mode, else the default browser |
| Lifetime | `src/lifetime.rs` | when the shell ends |
| Updates | `src/update/` | checking, downloading with `curl`, swapping the files, restarting |

## Build

    npm --prefix ui run build              # the interface, into ui/dist
    cargo build --release -p cc-app        # in engine/; the binary is target/release/looma

The interface is read from `$LOOMA_UI_DIST` if set, else from `ui/dist`. Without it the
build still succeeds, warns, and embeds a page that says the interface was not built.

For Windows: `cargo build --release -p cc-app --target x86_64-pc-windows-gnu`. The release
binary is a window program without a console; what it would print goes to the log.

## Run

    looma [project.looma] [--port N] [--data-dir DIR] [--serve-only]

`--serve-only` opens no window: it prints the address (with the run's token) and serves until
killed, or until a page that connected stops sending its heartbeat. Tests and smoke checks use it.

`$LOOMA_BROWSER` names the Chromium-family browser to use. The log is
`<data dir>/logs/looma.log`; the data folder is `$XDG_DATA_HOME/looma` or
`~/.local/share/looma` on Linux and `%LOCALAPPDATA%\Looma` on Windows.

## Test

    cargo test -p cc-app

The tests need neither Node nor a display. Those of `src/tests.rs` start the real server on a
free port and talk to it over a socket; dialogs are played by shell scripts standing in for
`zenity` (those tests run on Unix only).
