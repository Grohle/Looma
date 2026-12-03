// Where a plugin's code runs: a module Worker whose network is cut off by the browser itself.
//
// A worker started from a blob takes the Content-Security-Policy of the document that made the blob.
// So the blob and the worker are made in a hidden frame whose policy allows nothing but WebAssembly
// and the worker: no connection of any kind, no import from any address, no eval. The frame runs no
// code of its own; this page calls its constructors.
//
// Before the plugin's first line, PRELUDE checks that the policy is in force (and stops if it is
// not), then removes the interfaces that reach storage, other tabs or a fresh worker, which a policy
// cannot forbid. What this does not guarantee is written in docs/PLUGINS.md.

/** What a Worker is to the host: a real one in the page, a stand-in in the tests. */
export interface WorkerLike {
  onmessage: ((e: { data: unknown }) => void) | null;
  onerror: ((e: unknown) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
  terminate(): void;
}

/** The message that says the sandbox is in force and the plugin's own code comes next. */
export const BOOTED = 'looma-sandboxed';

export const REMOVED = [
  'fetch', 'XMLHttpRequest', 'WebSocket', 'WebSocketStream', 'WebTransport', 'EventSource', 'importScripts',
  'RTCPeerConnection', 'RTCDataChannel', 'FontFace', 'fonts', 'Worker', 'SharedWorker', 'BroadcastChannel', 'indexedDB', 'caches',
  'cookieStore', 'Notification', 'webkitRequestFileSystem', 'webkitRequestFileSystemSync',
  'webkitResolveLocalFileSystemURL', 'webkitResolveLocalFileSystemSyncURL',
];
const REMOVED_FROM_NAVIGATOR = ['storage', 'locks', 'serviceWorker', 'serial', 'usb', 'hid', 'permissions', 'sendBeacon'];

// One line, so that the plugin's own line numbers are off by one and no more. A `data:` address
// needs no network, and the policy forbids it like any other: the cheapest proof that it is there.
export const PRELUDE = [
  '{',
  "const open = await fetch('data:,').then(() => true, () => false);",
  "if (open) { postMessage({ type: 'error', id: null, message: 'the sandbox is not in force' }); throw new Error('the sandbox is not in force'); }",
  'const remove = (from, names) => { for (const name of names) {',
  'for (let o = from; o && o !== Object.prototype; o = Object.getPrototypeOf(o)) { try { delete o[name]; } catch {} }',
  'try { Object.defineProperty(from, name, { value: undefined, writable: false, configurable: false }); } catch {}',
  "if (from[name] !== undefined) throw new Error('cannot remove ' + name); } };",
  `remove(globalThis, ${JSON.stringify(REMOVED)});`,
  `if (globalThis.navigator) remove(navigator, ${JSON.stringify(REMOVED_FROM_NAVIGATOR)});`,
  `postMessage({ type: '${BOOTED}' });`,
  '}\n',
].join(' ');

const POLICY = "default-src 'none'; script-src 'wasm-unsafe-eval'; worker-src blob:";

type Realm = Window & { Worker: typeof Worker; Blob: typeof Blob; URL: typeof URL };
let frame: Promise<Realm> | null = null;

function sandboxRealm(): Promise<Realm> {
  frame ??= new Promise((resolve, reject) => {
    const el = document.createElement('iframe');
    el.hidden = true;
    el.setAttribute('aria-hidden', 'true');
    el.srcdoc = `<!doctype html><meta http-equiv="Content-Security-Policy" content="${POLICY}"><title>-</title>`;
    el.addEventListener('load', () => (el.contentWindow ? resolve(el.contentWindow as Realm) : reject(new Error('no frame for the plugin'))), { once: true });
    document.body.appendChild(el);
  });
  return frame;
}

/** Starts a plugin's module in the sandbox. Nothing of the page is in its reach but messages. */
export async function spawnSandboxed(source: Uint8Array): Promise<WorkerLike> {
  const realm = await sandboxRealm();
  const url = realm.URL.createObjectURL(new realm.Blob([PRELUDE, source as BlobPart], { type: 'text/javascript' }));
  const worker = new realm.Worker(url, { type: 'module', name: 'looma-plugin' });
  // The worker has its code once it says anything; until then the address must stay valid.
  const revoke = () => realm.URL.revokeObjectURL(url);
  worker.addEventListener('message', revoke, { once: true });
  worker.addEventListener('error', revoke, { once: true });
  return worker as WorkerLike;
}
