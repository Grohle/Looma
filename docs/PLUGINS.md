# Plugins

A plugin is a file somebody else wrote that adds tools to Looma. There are two kinds:

| Kind | Works on | Package |
|---|---|---|
| **Garment plugin** | the garment, through the engine's commands. Looma's own | `.loomaplugin` or `.rpk` |
| **Image plugin** | the picture of the fitting room. Repackshot's plugins (its ABI v1), unchanged | `.rpk` or `.loomaplugin` |

## Using them

Menu ▸ **Plugins…** ▸ *Install from file…*. Before anything is kept, Looma shows the name, the
publisher, the licence, what the plugin may do and the file's SHA-256. An `.rpk` is encrypted and
asks for its activation key first. Looma has no plugin registry and downloads nothing.

- The actions of a garment plugin are in the palette (`Ctrl K`), each with a form. Closing the form
  stops the plugin. One Undo takes back everything a run did; a run that fails changes nothing.
- *Use on a picture…* opens the picture of the fitting room in an image plugin, with its recipes and
  controls, and saves the result as a PNG.

Plugins are kept in the browser's IndexedDB (`looma-plugins`), as they arrived, with the activation
keys beside them. Where the browser keeps nothing (a private window) they last for the session, and
the window says so. **In the desktop window** the storage belongs to the address the shell serves,
port included, so the shell keeps its port from one start to the next (`port.txt` in its data
folder); if another program has it, or a second window is open, that window finds no plugins. On the
command line and in MCP there are
no plugins.

## Writing a garment plugin

`plugins/examples/pocket/` is a whole one. A folder with two files is enough:

**`manifest.json`**

```json
{
  "app": "looma",
  "abi": 1,
  "id": "my-plugin",
  "name": { "en": "My plugin", "es": "Mi plugin" },
  "version": "1.0.0",
  "publisher": "Your name",
  "licence": { "label": { "en": "MIT", "es": "MIT" }, "file": "LICENCE.txt" },
  "summary": { "en": "One sentence.", "es": "Una frase." },
  "entry": "plugin.js",
  "permissions": ["garment.read", "garment.edit"],
  "actions": [{
    "id": "add",
    "title": { "en": "Add it", "es": "Añadirlo" },
    "about": { "en": "One sentence.", "es": "Una frase." },
    "params": [{ "name": "width", "kind": "length", "required": true, "about": { "en": "In mm.", "es": "En mm." } }]
  }]
}
```

Optional: `homepage` (https), `licence.file`, `files` (files of the package the plugin is sent at
start) and `wasm: { "file", "noImports" }`. Every text is in both languages. The kinds of argument
are the engine's: `length` (mm), `angle` (degrees), `number`, `integer`, `bool`, `text`, `id`,
`choice` (with `options`), `points`, `color`. An `id` named `pattern`, `fabric` or `seam` gets a list
to choose from. Looma checks the arguments before the plugin sees them.

**`plugin.js`** is one ES module, with no imports. It runs in a worker, has no page and speaks by
messages:

| Direction | Message | Answer |
|---|---|---|
| Looma → plugin | `init { abi, manifest, files, wasm }` once; buffers transferred | `ready { abi: 1 }` |
| Looma → plugin | `run { id, action, args, lang }` | `done { id, message? }` or `error { id, message }` |
| plugin → Looma | `execute { id, call, command, args }` | `result { id, call, ok: true, result }` or `{ ..., ok: false, error: { code, message } }` |
| plugin → Looma | `garment { id, call }` | `result { id, call, ok: true, result }` |

`id` is the run's; `call` is any number of the plugin's, to tell answers apart. `message` is
`{ en, es }` and is shown when it finishes. The example's first thirty lines turn this into
`await execute(command, args)` and `await garment()`: copy them.

The commands and their arguments are the registry's: `looma-cli commands`, `looma-cli help <command>`.

| Permission | Allows |
|---|---|
| `garment.read` | `garment`, and every command that only reads (`inspect`, `doctor`, `measure`, `export.*`…) |
| `garment.edit` | every command that edits the garment |

No permission allows the commands that act on the project or the session: `project.*` (except
`project.rename` and `project.set-unit`), `edit.undo`, `edit.redo`, `session.*`, `sim.step`,
`sim.drape` and their like. Asking for one ends the run, as does asking for what the manifest did not
list. A command the engine itself refuses (a wrong argument, a missing piece) is only an answer with
`ok: false`: the plugin may go on.

**Each run works on a copy.** Looma loads the garment into an engine of its own for the run, and
when the plugin says `done` it runs the same edits on the real garment, in one go, as one undo entry.
Two things follow. The copy is not draped, so a plugin sees the pieces as arranged, not how the cloth
hangs. And if the person changes the garment meanwhile, the plugin's edits are left out.

**Limits of a run:** 20 seconds, 500 messages, 32 million characters in one command's arguments. Each
run has a new worker: nothing is remembered between runs.

## Packing

```bash
node ui/tools/plugin-pack.mjs my-plugin/ my-plugin.loomaplugin
node ui/tools/plugin-pack.mjs my-plugin/ my-plugin.rpk --new-key     # encrypted; prints the key
```

(After `npm ci` in `ui/`.) A `.loomaplugin` is a JSON file, so it can also be written by hand and
read by whoever is about to install it:

```json
{ "looma-plugin": 1,
  "files": [ { "name": "manifest.json", "text": "{ ... }" },
             { "name": "plugin.js", "text": "..." },
             { "name": "shape.bin", "base64": "..." } ] }
```

Names are relative paths of plain segments (`[A-Za-z0-9_][A-Za-z0-9._-]*`, separated by `/`), none
twice, at most 256 files. A package of either kind is at most 64 MiB. Nothing of a package is ever
written to the file system.

## Image plugins

The format, the manifest and the messages are Repackshot's: sections 9.1, 9.3 and 9.4 of its
`docs/ARCHITECTURE.md`. Looma sends `rgba8` pixels (never `linear-f32-planes`), keeps the picture's
own transparency and allows a render 120 seconds. It does not use what only Repackshot's render
window has: recipe filters and card pictures (`tags`, `filters`, `base`), render jobs (`jobs`), a
seed that advances with each frame, and the logo.

## What the sandbox guarantees, and what it does not

A plugin's worker is made inside a hidden frame with the Content-Security-Policy
`default-src 'none'; script-src 'wasm-unsafe-eval'; worker-src blob:`, which the worker inherits. So
**the browser itself** refuses it every connection (`fetch`, `XMLHttpRequest`, WebSocket, EventSource,
fonts), every import from an address, and `eval`. Before its first line, Looma's own code checks that
the policy is in force, and does not let the plugin run where it is not; it then removes those
interfaces, and the ones a policy does not cover: IndexedDB, caches, the origin's private files,
BroadcastChannel and new workers. A worker never has the page, its storage (`localStorage`,
`sessionStorage`, where the desktop shell's token is) or the engine.

`node ui/tools/plugins-check.mjs` proves this in the Chrome that is installed, with a hostile plugin
and a server that counts visits. **Not guaranteed:**

- **Other browsers.** It was checked in Chrome 158 on Linux, with the interface served plainly and by
  the desktop shell. It has not been checked in Edge on Windows, Android's WebView, Firefox or Safari.
  A browser without the policy is caught by the check described above, but a plugin whose code has a
  static `import` is fetched before that check can run.
- **Storage is cut off by removal, not by the browser.** The worker belongs to Looma's own origin. If
  a browser has a way to storage that the list in `ui/src/plugins/sandbox.ts` does not name, a plugin
  could read what Looma keeps there: the other plugins and their activation keys. It still could not
  send it anywhere.
- **What you share yourself.** A plugin that reads the garment can write what it read into the
  garment (a piece's name) or into the picture. If you then send the file to somebody, that goes too.
- **Memory and processor.** Time is limited, memory is not: a plugin can make the page slow or make
  the browser close it.
- **One command at a time.** Commands run on the page's own thread. The time limit is looked at
  between commands, so one slow command is not interrupted.
- **Who wrote it.** `publisher` is what the package says of itself: nothing is signed. Compare the
  SHA-256 with the one its author publishes. The encryption of an `.rpk` protects the package from
  those without the key, not you from the package.
- **Faults of the browser.** The sandbox is the browser's; a hole in it is a hole here.
