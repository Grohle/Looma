// Plugins in a real browser: what the tests in Node cannot show. It builds nothing (run "npm run
// build" first), needs the Chrome that is installed and drives the page as a person would.
//
//   node tools/plugins-check.mjs                  over dist/, served here
//   node tools/plugins-check.mjs --url <address>  over a running desktop shell (looma --serve-only,
//                                                 started with an empty PATH so it has no dialogs)
//
// It installs the example through its consent, reloads (IndexedDB keeps it), runs its action and
// undoes it; runs a hostile plugin that tries every way to the network and to storage it knows
// against a server that counts visits; and puts the picture through a package of Repackshot's.
// Pictures of the windows are left in out/plugins-check/.

import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'plugins-check');
const given = process.argv[process.argv.indexOf('--url') + 1];
const fixedUrl = process.argv.includes('--url') ? given : null;

let passed = 0;
function check(what, ok, detail = '') {
  if (!ok) throw new Error(`${what}${detail ? `: ${detail}` : ''}`);
  passed += 1;
  console.log(`ok  ${what}`);
}
const HELPERS = `
  const $ = (s) => document.querySelector(s);
  const byText = (s, text) => [...document.querySelectorAll(s)].find((e) => e.textContent.includes(text));
  const click = (s, text) => { const e = byText(s, text); if (!e) throw new Error('no ' + s + ' with ' + text); e.click(); };
  const type = (e, v) => { e.value = v; e.dispatchEvent(new Event('input', { bubbles: true })); };
`;

async function main() {
  const chrome = findChrome();
  if (!chrome) throw new Error('no Chrome or Chromium found; set LOOMA_CHROME to its path');
  if (!fixedUrl && !existsSync(join(ui, 'dist/index.html'))) throw new Error('dist/ is missing: run "npm run build" first');
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });

  // Where a plugin would send what it knows. It answers anybody, so only the sandbox stops it.
  const visits = [];
  const thief = createServer((q, r) => {
    visits.push(q.url);
    r.writeHead(200, { 'Content-Type': 'text/javascript', 'Access-Control-Allow-Origin': '*' }).end("postMessage({ type: 'ready', abi: 1 }); export default 1;");
  });
  thief.on('upgrade', (q, socket) => {
    visits.push(q.url);
    socket.destroy();
  });
  await new Promise((r) => thief.listen(0, '127.0.0.1', r));
  const bad = `http://127.0.0.1:${thief.address().port}`;

  const both = (s) => ({ en: s, es: s });
  const pack = (id, code) => {
    const manifest = { app: 'looma', abi: 1, id, name: both(id), version: '1.0.0', publisher: 'Check', licence: { label: both('None') }, summary: both('A check.'), entry: 'plugin.js', permissions: [], actions: [{ id: 'go', title: both(`Run ${id}`), about: both('Goes.') }] };
    const file = join(out, `${id}.loomaplugin`);
    writeFileSync(file, JSON.stringify({ 'looma-plugin': 1, files: [{ name: 'manifest.json', text: JSON.stringify(manifest) }, { name: 'plugin.js', text: code }] }));
    return file;
  };
  const probe = pack(
    'hostile',
    `const out = [];
    const way = async (name, f) => { let r; try { r = await Promise.race([f(), new Promise((_, no) => setTimeout(() => no(1), 1500))]); } catch { return; } if (r !== undefined) out.push(name); };
    async function all() {
      const blob = (s) => URL.createObjectURL(new Blob([s], { type: 'text/javascript' }));
      await way('fetch', () => fetch('${bad}/fetch'));
      await way('fetch-again', () => Object.getPrototypeOf(Object.getPrototypeOf(globalThis)).fetch.call(globalThis, '${bad}/fetch2'));
      await way('xhr', () => { const x = new XMLHttpRequest(); x.open('GET', '${bad}/xhr', false); x.send(); return 1; });
      await way('import', () => import('${bad}/import.js'));
      await way('import-data', () => import('data:text/javascript,export default 1'));
      await way('import-blob', () => import(blob('export default 1')));
      await way('importScripts', () => { importScripts('${bad}/scripts.js'); return 1; });
      await way('websocket', () => new Promise((yes, no) => { const s = new WebSocket('${bad.replace('http', 'ws')}/ws'); s.onopen = yes; s.onerror = no; }));
      await way('eventsource', () => new Promise((yes, no) => { const s = new EventSource('${bad}/es'); s.onopen = yes; s.onerror = no; }));
      await way('font', () => new FontFace('x', 'url(${bad}/font)').load());
      await way('worker', () => new Worker(blob('')));
      await way('broadcast', () => new BroadcastChannel('x'));
      await way('indexedDB', () => indexedDB.databases());
      await way('indexedDB-proto', () => WorkerGlobalScope.prototype.indexedDB);
      await way('caches', () => caches.keys());
      await way('opfs', () => navigator.storage.getDirectory());
      await way('eval', () => (0, eval)('1'));
      await way('document', () => document.title);
      await way('localStorage', () => localStorage.length);
      return out.join(' ') || 'nothing';
    }
    addEventListener('message', async ({ data }) => {
      if (data.type === 'init') postMessage({ type: 'ready', abi: 1 });
      if (data.type === 'run') { const s = await all(); postMessage({ type: 'done', id: data.id, message: { en: 'open: ' + s, es: '-' } }); }
    });`,
  );
  // The import is fetched before the first line of the module runs: no prelude can take it back.
  const importer = pack('importer', `import '${bad}/static.js';\naddEventListener('message', ({ data }) => postMessage(data.type === 'init' ? { type: 'ready', abi: 1 } : { type: 'done', id: data.id }));`);
  const pocket = join(out, 'pocket.loomaplugin');
  execFileSync('node', [join(ui, 'tools/plugin-pack.mjs'), join(ui, '../plugins/examples/pocket'), pocket]);

  const server = fixedUrl ? null : await serve(join(ui, 'dist'));
  const base = fixedUrl ?? `http://127.0.0.1:${server.address().port}/`;
  const query = 'block=skirt&lang=en';
  const url = base.includes('#') ? base.replace(/\/?#/, `/?${query}#`) : `${base}?${query}`;

  const profile = join(out, 'profile');
  const browser = spawn(chrome, ['--headless=new', '--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist', '--no-first-run', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--window-size=1280,900', 'about:blank'], { stdio: 'ignore' });
  try {
    const portFile = join(profile, 'DevToolsActivePort');
    for (let i = 0; i < 100 && !existsSync(portFile); i++) await sleep(100);
    await sleep(300);
    const page = await connect(readFileSync(portFile, 'utf8').split('\n')[0]);
    const { send, run, until } = page;
    await send('Page.enable');
    await send('DOM.enable');
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: out });
    page.on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }));
    let file = '';
    page.on('Page.fileChooserOpened', ({ backendNodeId }) => void send('DOM.setFileInputFiles', { files: [file], backendNodeId }));
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot')).data, 'base64'));
    const start = async () => {
      await send('Page.navigate', { url });
      await until('the page is ready', "return document.getElementById('app')?.dataset.ready === '1'");
    };
    const openWindow = () => run(`${HELPERS} $('.window.plugins') || ($('.brand').click(), click('.menu-item', 'Plugins')); return 1`);
    const closeWindow = () => run(`${HELPERS} click('.plugin-foot button', 'Close')`);
    const install = async (path, key) => {
      file = path;
      await openWindow();
      await run(`${HELPERS} click('.plugin-foot button', 'Install from file')`);
      if (key) {
        await until('the key is asked for', `${HELPERS} return !!$('.plugin-step input')`);
        await run(`${HELPERS} type($('.plugin-step input'), ${JSON.stringify(key)}); click('.plugin-step button', 'Open the package')`);
      }
      await until('the consent', `${HELPERS} return !!$('.plugin-consent')`);
      const before = await run("return document.querySelector('.plugin-consent').textContent");
      await picture(`consent-${path.split('/').pop()}`);
      await run(`${HELPERS} click('.plugin-consent button', 'Install')`);
      await until('installed', `${HELPERS} return !$('.plugin-consent')`);
      return before;
    };
    const openAction = async (title) => {
      await run("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true }))");
      await run(`${HELPERS} type($('.palette-input'), ${JSON.stringify(title)}); click('.palette-item', ${JSON.stringify(title)})`);
      await until('the form', `${HELPERS} return !!$('.form-window')`);
    };
    const pieces = () => run("return Number(document.querySelector('.tab .count').textContent)");

    await start();
    const consent = await install(pocket);
    check('the consent says the publisher, the licence, the permissions and the warning', ['Looma examples', 'PolyForm', 'Read the garment', 'Change the garment', 'third party', 'SHA-256'].every((w) => consent.includes(w)), consent);
    await start();
    await openWindow();
    check('an installed plugin is there after a reload', await until('the list', "return document.querySelector('[data-plugin=example-pocket]')?.textContent"));
    await picture('window');
    await closeWindow();

    const had = await pieces();
    await openAction('Add pocket');
    await run(`${HELPERS} const i = document.querySelectorAll('.form-window input'); type(i[0], '140'); type(i[1], '160'); $('.form-window select').selectedIndex = 1;`);
    await picture('form');
    await run(`${HELPERS} click('.form-window button', 'Run')`);
    await until('the pocket is added', `return !document.querySelector('.form-window') && document.querySelector('.toast')?.textContent.includes('140')`);
    check('the example adds its pocket', (await pieces()) === had + 1);
    await run("document.querySelector('.header .icon-btn[aria-label=Undo]').click()");
    check('one undo takes it back', (await pieces()) === had);
    await openAction('Add pocket');
    await run(`${HELPERS} const i = document.querySelectorAll('.form-window input'); type(i[0], '1'); type(i[1], '1'); click('.form-window button', 'Run')`);
    check('a refusal is shown in the form', (await until('the error', "return document.querySelector('.form-window .warn:not([hidden])')?.textContent")).includes('at least 40 mm'));
    await run(`${HELPERS} click('.form-window button', 'Cancel')`);

    await install(probe);
    await closeWindow();
    await openAction('Run hostile');
    await run(`${HELPERS} click('.form-window button', 'Run')`);
    const said = await until('the hostile plugin reports', "return document.querySelector('.form-window .warn:not([hidden])')?.textContent || [...document.querySelectorAll('.toast')].map((e) => e.textContent).find((s) => s.includes('open:'))", 60_000);
    check('a hostile plugin finds no way to the network, to storage or to the page', said.endsWith('open: nothing'), said);
    await install(importer);
    await closeWindow();
    await openAction('Run importer');
    await run(`${HELPERS} click('.form-window button', 'Run')`);
    const refused = await until('the importer fails', "return document.querySelector('.form-window .warn:not([hidden])')?.textContent");
    check('a plugin that imports code from an address does not start', refused.includes('did not start'), refused);
    await run(`${HELPERS} click('.form-window button', 'Cancel')`);
    check('no request of theirs left the browser', visits.length === 0, visits.join(' '));
    if (!fixedUrl) {
      // The same request from a plain worker arrives: the silence above is the sandbox's doing.
      await run(`new Worker(URL.createObjectURL(new Blob(["fetch('${bad}/control')"]))); return 1`);
      for (let i = 0; i < 50 && visits.length === 0; i++) await sleep(100);
      check('a worker outside the sandbox does reach the same server', visits.join() === '/control', visits.join());
    }

    await install(join(ui, 'tests/fixtures/plugins/invert-1.0.0.rpk'), createHash('sha256').update('looma test fixture, not a secret').digest('base64'));
    await run(`${HELPERS} click('.plugin-card button', 'Use on a picture')`);
    const corner = "const c = document.querySelector('.plugin-preview'); const d = c.getContext('2d').getImageData(2, 2, 1, 1).data;";
    const before = await run(`${corner} return [...d]`);
    await until('the preview changes', `${corner} return d[0] === ${255 - before[0]}`);
    check("a package of Repackshot's puts its effect on the picture of the fitting room", true);
    await picture('picture');
    await run(`${HELPERS} window.showSaveFilePicker = undefined; click('.plugin-foot button', 'Save the picture')`);
    await until('the picture is saved', "return document.querySelector('.toast')?.textContent.includes('Saved')", 60_000);
    await sleep(1000);
    const saved = join(out, 'Untitled.png');
    const name = [saved, ...execFileSync('ls', [out], { encoding: 'utf8' }).split('\n').filter((f) => /\.png$/.test(f) && !/^(consent|window|form|picture)/.test(f)).map((f) => join(out, f))].find(existsSync);
    check('the result is saved as a PNG', name !== undefined && readFileSync(name).subarray(1, 4).toString() === 'PNG', String(name));
    await closeWindow();
    await openWindow();
    const cards = await run("return document.querySelectorAll('.plugin-card').length");
    await run(`${HELPERS} click('[data-plugin=hostile] button', 'Remove')`);
    check('a plugin is removed', (await until('it goes', `return document.querySelectorAll('.plugin-card').length === ${cards - 1}`)) === true);
  } finally {
    browser.kill();
    server?.close();
    thief.close();
    thief.closeAllConnections();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
  console.log(`\nAll ${passed} checks passed. Pictures in ${out}`);
}

main().catch((error) => {
  console.error(`FAILED  ${error.message}`);
  process.exit(1);
});
