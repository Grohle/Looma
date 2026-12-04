// The formats of other programs in a real browser, used as a person would: the garment written for other
// 3D programs, and patterns read from PDF, Illustrator and AAMA files. Build first ("npm run build").
//
//   node tools/formats-check.mjs
//
// Pictures and files are left in out/formats-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';
import { writeFileSync } from 'node:fs';
import { deflateSync } from 'node:zlib';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'formats-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 8400 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

/** A number for what the table shows, to tell one look from another. */
const TABLE = `
  const c = document.querySelector('.view-table canvas');
  const g = c.getContext('2d');
  const d = g.getImageData(0, 0, c.width, c.height).data;
  let sum = 0;
  let colour = 0;
  for (let i = 0; i < d.length; i += 4) {
    sum = (sum * 31 + d[i] + d[i + 1] * 3 + d[i + 2] * 7) % 1000003;
    if (Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2]) > 40) colour++;
  }
  return { sum, colour: colour / (d.length / 4) };
`;

/** What in an open window is cut, or wider than the window. */
const INSPECT = `
  const shown = (e) => e.offsetParent !== null && e.getClientRects().length > 0;
  const bad = [];
  for (const w of document.querySelectorAll('.window')) {
    if (w.scrollWidth > w.clientWidth + 1) bad.push('wider than the window: ' + w.className);
    for (const e of w.querySelectorAll('.files-body, .scripts')) if (shown(e) && e.scrollWidth > e.clientWidth + 1) bad.push('wider than its window: ' + e.className);
    const r = w.getBoundingClientRect();
    if (r.right > innerWidth + 1 || r.left < -1) bad.push('outside the page: ' + w.className);
  }
  return bad;
`;

async function main() {
  rmSync(out, { recursive: true, force: true });
  const downloads = join(out, 'downloads');
  mkdirSync(downloads, { recursive: true });
  const server = await serve(join(ui, 'dist'));
  const base = `http://127.0.0.1:${server.address().port}/`;
  const profile = join(out, 'profile');
  const chrome = spawn(findChrome(), ['--headless=new', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`, '--no-first-run', 'about:blank'], { stdio: 'ignore' });
  let ended = false;
  chrome.on('exit', () => {
    if (ended) return;
    console.log('NO  Chrome was closed while the check ran');
    process.exit(1);
  });
  let page;
  const errors = [];
  try {
    for (let i = 0; i < 100 && !page; i++) {
      page = await connect(PORT).catch(() => null);
      if (!page) await sleep(100);
    }
    const { send, run, until, on } = page;
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails.exception?.description ?? e.exceptionDetails.text));
    let chosen = null;
    on('Page.fileChooserOpened', ({ backendNodeId }) => {
      if (chosen) void send('DOM.setFileInputFiles', { files: [chosen], backendNodeId });
    });
    await send('Runtime.enable');
    await send('Page.enable');
    await send('DOM.enable');
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: downloads });
    const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      // The file dialog of the browser cannot be answered here: files go to the downloads.
      await run('window.showSaveFilePicker = undefined');
      await sleep(300);
    };
    const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra });
    const move = (x, y, extra = {}) => send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, ...extra });
    const drag = async (from, to, extra = {}) => {
      await move(...from, extra);
      await mouse('mousePressed', ...from, extra);
      for (let i = 1; i <= 8; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / 8, from[1] + ((to[1] - from[1]) * i) / 8, extra);
      await mouse('mouseReleased', ...to, extra);
      await sleep(150);
    };
    const key = async (k, code = k, extra = {}) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 && !extra.modifiers ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(100);
    };
    const count = (selector) => run(`return document.querySelectorAll(${JSON.stringify(selector)}).length`);
    /** Clicks the button with these words or this title, inside the part that is named. */
    const press = async (words, inside = '.window') => {
      const done = await run(`const b = [...document.querySelectorAll(${JSON.stringify(`${inside} button`)})].find((b) => (b.textContent.trim() === ${JSON.stringify(words)} || b.title === ${JSON.stringify(words)} || b.getAttribute('aria-label') === ${JSON.stringify(words)}) && !b.disabled); b?.click(); return !!b;`);
      if (!done) check(`there is a button "${words}" in ${inside}`, false);
      await sleep(150);
    };
    const menu = async (words) => {
      await run("document.querySelector('.brand').click()");
      await sleep(100);
      await press(words, '.menu');
    };
    /** Chooses in the drop-down, switches, or types in the field beside a label. */
    const set = async (label, value, inside = '.window') => {
      const done = await run(`
        const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label').textContent.trim() === ${JSON.stringify(label)});
        if (!f) return false;
        const toggle = f.querySelector('.toggle');
        if (toggle) { if (toggle.getAttribute('aria-checked') !== ${JSON.stringify(String(value))}) toggle.click(); return true; }
        const e = f.querySelector('select, input');
        if (e.tagName === 'SELECT') e.selectedIndex = [...e.options].findIndex((o) => o.textContent === ${JSON.stringify(String(value))});
        else e.value = ${JSON.stringify(String(value))};
        e.dispatchEvent(new Event('change', { bubbles: true }));
        return true;`);
      if (!done) check(`there is a field "${label}" in ${inside}`, false);
      await sleep(150);
    };
    const value = (label, inside = '.window') => run(`const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label').textContent.trim() === ${JSON.stringify(label)}); const e = f?.querySelector('input, select'); const t = f?.querySelector('.toggle'); return t ? t.getAttribute('aria-checked') : e ? (e.tagName === 'SELECT' ? e.selectedOptions[0]?.textContent : e.value) : null;`);
    // A file of the same name is written over: what is new is what changed since `before`.
    const files = () => Date.now();
    const newFile = async (before, ending) => {
      for (let i = 0; i < 50; i++) {
        const now = readdirSync(downloads).filter((f) => f.endsWith(ending) && statSync(join(downloads, f)).mtimeMs >= before - 5);
        if (now.length > 0) return join(downloads, now[0]);
        await sleep(100);
      }
      return null;
    };
    const pick = async (file, start) => {
      chosen = file;
      await start();
      await sleep(400);
    };
    const pieces = () => count('.panel-left .list-row');
    const closeWindows = () => run("document.querySelectorAll('.backdrop').forEach((b) => b.remove())");
    const inspect = async (what) => {
      const bad = await run(INSPECT);
      check(`${what}: nothing wider than its window`, bad.length === 0, bad.join(' | '));
    };

    await size(1440, 900);
    const work = join(out, 'files');
    mkdirSync(work, { recursive: true });
    const pt = (mm) => (mm * 72) / 25.4;
    /** A PDF of one page with a 200 x 300 mm rectangle, a line inside it and a 40 mm square inside that; compressed when asked. */
    const pdf = (compress) => {
      const content = Buffer.from(`1 w 0 0 0 RG\n${pt(20)} ${pt(20)} ${pt(200)} ${pt(300)} re S\n${pt(70)} ${pt(150)} m ${pt(170)} ${pt(150)} l S\n${pt(50)} ${pt(50)} ${pt(40)} ${pt(40)} re S\n`);
      const body = compress ? deflateSync(content) : content;
      const parts = [
        '%PDF-1.5\n',
        '1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n',
        `2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 ${pt(240)} ${pt(340)}] >> endobj\n`,
        '3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj\n',
        `4 0 obj << /Length ${body.length}${compress ? ' /Filter /FlateDecode' : ''} >>\nstream\n`,
      ];
      return Buffer.concat([Buffer.from(parts.join('')), body, Buffer.from('\nendstream\nendobj\ntrailer << /Root 1 0 R >>\n%%EOF\n')]);
    };
    writeFileSync(join(work, 'panel.pdf'), pdf(false));
    writeFileSync(join(work, 'panel.ai'), pdf(true));

    await open('block=t-shirt&lang=en&layout=both');
    const shirt = await pieces();

    // ---- the garment for other 3D programs -----------------------------------------------------
    let before = files();
    await menu('Draped garment with its materials and pictures (OBJ, ZIP)');
    const zipped = await newFile(before, '.zip');
    const names = zipped ? [...readFileSync(zipped).toString('latin1').matchAll(/garment\.(obj|mtl)/g)].map((m) => m[0]) : [];
    check('the garment goes out as OBJ with its materials, in one ZIP', names.includes('garment.obj') && names.includes('garment.mtl'), names.join());
    const obj = zipped ? readFileSync(zipped).toString('latin1') : '';
    check('the OBJ names its material file and has faces', obj.includes('mtllib garment.mtl') && /\nf \d+\/\d+\/\d+/.test(obj));
    await run("document.querySelector('.panel-left .list-row').click()");
    before = files();
    await menu('Selected pieces with their materials and pictures (OBJ, ZIP)');
    const alone = await newFile(before, '.zip');
    const groups = alone ? (readFileSync(alone).toString('latin1').match(/\no part/g) ?? []).length : 0;
    check('the selected piece goes out alone', groups === 1, String(groups));
    before = files();
    await menu('Draped garment, all in one text file (glTF)');
    const gltf = await newFile(before, '.gltf');
    const json = gltf ? JSON.parse(readFileSync(gltf, 'utf8')) : null;
    check('the garment goes out as glTF text with everything inside it', json?.asset?.version === '2.0' && String(json?.buffers?.[0]?.uri).startsWith('data:application/octet-stream;base64,') && json.meshes.length >= shirt, String(json?.meshes?.length));

    /** The first file of a ZIP the program wrote: stored as it is, after its local header. */
    const first = (bytes) => {
      if (bytes.readUInt32LE(0) !== 0x04034b50) return bytes;
      const size = bytes.readUInt32LE(18);
      const at = 30 + bytes.readUInt16LE(26) + bytes.readUInt16LE(28);
      return bytes.subarray(at, at + size);
    };
    const saved = async (label, endings) => {
      const t0 = files();
      await menu(label);
      for (const ending of endings) {
        const found = await newFile(t0, ending);
        if (found) return first(readFileSync(found));
      }
      return Buffer.alloc(0);
    };
    const fbx = await saved('Draped garment for animation programs (FBX)', ['.fbx', '.zip']);
    check('the garment goes out as binary FBX', fbx.subarray(0, 18).toString('latin1') === 'Kaydara FBX Binary', fbx.subarray(0, 20).toString('latin1'));
    writeFileSync(join(work, 'garment.fbx'), fbx);
    const fbxText = await saved('Draped garment as readable FBX text', ['.fbx', '.zip']);
    check('and as readable FBX text', fbxText.toString('utf8').startsWith('; FBX 7.4.0') && fbxText.toString('utf8').includes('Vertices: *'));
    const usd = await saved('Draped garment as USD text (USDA, ZIP)', ['.usda', '.zip']);
    check('and as USD text, with a mesh for each piece', usd.toString('utf8').startsWith('#usda 1.0') && usd.toString('utf8').split('def Mesh').length - 1 === shirt, String(usd.toString('utf8').split('def Mesh').length - 1));
    const objects = await run("return document.querySelector('.panel-left').innerText");
    await pick(join(work, 'garment.fbx'), async () => {
      await run("document.querySelector('.panel-left button[aria-label=\"Add\"], .panel-left button[title=\"Add\"]')?.click()");
      await sleep(100);
      await press('Import object…', '.menu');
    });
    await sleep(500);
    const after = await run("return document.querySelector('.panel-left').innerText");
    check('an FBX file comes in as an object', /Objects\s*1/.test(after) && objects !== after, after.slice(0, 200));
    await picture('fbx-object');
    await run("[...document.querySelectorAll('.panel-left button')].find((b) => b.textContent.startsWith('Pieces'))?.click()");
    await sleep(150);
    await menu('Recorded movement as a point cache (OBJ and PC2, ZIP)');
    check('the movement asks to be recorded first', (await run("return document.querySelector('.toasts').textContent")).includes('no recording'));

    // ---- patterns read from PDF, Illustrator and AAMA files -----------------------------------------
    for (const [file, what] of [['panel.pdf', 'PDF'], ['panel.ai', 'Illustrator, compressed']]) {
      const had = await pieces();
      await pick(join(work, file), () => menu('Import patterns (DXF, SVG, PLT, PDF, AI)…'));
      await until('the form opens', "return document.querySelector('.form-window') !== null", 5000);
      await run("document.querySelector('.form-window button[type=submit]').click()");
      await until('the form closes', "return document.querySelector('.form-window') === null", 5000);
      check(`a piece comes in from ${what}`, (await pieces()) === had + 1, `${had} ${await pieces()}`);
    }
    // The piece is 200 by 300 mm, with a line and a square inside.
    await run("[...document.querySelectorAll('.panel-left .list-row')].at(-1).click()");
    await sleep(200);
    await picture('pdf-piece');
    const inner = await run("return document.querySelector('.panel-right').innerText");
    check('at its size, 20 by 30 cm', /20[.,]0 cm × 30[.,]0 cm/.test(inner), inner.slice(0, 300));
    before = files();
    await menu('Patterns in blocks, every size (DXF)');
    const dxf = await newFile(before, '.dxf');
    if (dxf) writeFileSync(join(work, 'pieces.aam'), readFileSync(dxf));
    const had = await pieces();
    await pick(join(work, 'pieces.aam'), () => menu('Import patterns (DXF, SVG, PLT, PDF, AI)…'));
    await until('the form opens', "return document.querySelector('.form-window') !== null", 5000);
    await run("document.querySelector('.form-window button[type=submit]').click()");
    await until('the form closes', "return document.querySelector('.form-window') === null", 5000);
    check('an AAMA file named .aam is read as the DXF it is', (await pieces()) === had * 2, `${had} ${await pieces()}`);
    await picture('imported');
    // ---- a turn all round, with a web page to look at it ---------------------------------------------
    await open('block=t-shirt&lang=en&layout=room');
    await menu('Pictures…');
    await set('What', 'Turntable');
    await set('Width', 300);
    await set('How many', 4);
    await set('With a web page to look at them', true);
    before = files();
    await press('Make and save…');
    await until('the turn is drawn', "return !document.querySelector('.window')", 60_000);
    const turn = await newFile(before, '.zip');
    const zipped2 = turn ? readFileSync(turn).toString('latin1') : '';
    const shots = (zipped2.match(/\.png/g) ?? []).length;
    check('a turn is saved with a page to look at it', zipped2.includes('index.html') && zipped2.includes('<input id="turn" type="range" min="0" max="3"'), String(shots));

    // ---- the tool bar, rearranged by dragging, and a key that goes round a group --------------------
    await open('lang=en&layout=table');
    await run("document.querySelector('.tool-bar button[aria-label=\"Rearrange the tools by dragging them\"]').click()");
    await sleep(150);
    check('the tool bar can be rearranged', (await count('.tool-bar .tool-group-edit')) >= 4, String(await count('.tool-bar .tool-group-edit')));
    const order = () => run("return [...document.querySelectorAll('.tool-bar [data-tool]')].map((b) => b.dataset.tool).join()");
    const was = await order();
    await run(`
      const from = document.querySelector('.tool-bar [data-tool="ellipse"]');
      const to = document.querySelector('.tool-bar [data-tool="select"]');
      const data = new DataTransfer();
      from.dispatchEvent(new DragEvent('dragstart', { dataTransfer: data, bubbles: true }));
      to.dispatchEvent(new DragEvent('dragover', { dataTransfer: data, bubbles: true, cancelable: true }));
      to.dispatchEvent(new DragEvent('drop', { dataTransfer: data, bubbles: true, cancelable: true }));`);
    await sleep(200);
    const now = await order();
    check('a tool dragged onto another goes before it', now.startsWith('ellipse,select'), `${was} -> ${now}`);
    await picture('toolbar-rearranged');
    await run("document.querySelector('.tool-bar button[aria-label=\"Done rearranging\"]').click()");
    await menu('Settings and default files…');
    await set('Arrangement', 'Tools grouped');
    await closeWindows();
    await run("document.querySelector('.view-table canvas').focus()");
    await key('v', 'KeyV');
    await key('`', 'Backquote');
    check('a key goes to the next tool of the group', (await run("return document.querySelector('.app').dataset.tool")) === 'direct', await run("return document.querySelector('.app').dataset.tool"));
    await menu('Settings and default files…');
    await set('Arrangement', 'Every tool by itself');
    await closeWindows();

    // ---- options kept under a name, to a file and back ----------------------------------------------
    await key('k', 'KeyK', { modifiers: 2 });
    await run("const i = document.querySelector('.palette-input'); i.value = 'export.obj'; i.dispatchEvent(new Event('input'))");
    await sleep(100);
    await key('Enter', 'Enter');
    await until('the form of the export', "return document.querySelector('.form-window .preset-row')", 5000);
    await run("const i = document.querySelector('.preset-row input'); i.value = 'With body'");
    await press('Keep options', '.form-window');
    before = files();
    await press('Save kept options…', '.form-window');
    const options = await newFile(before, '.lset');
    check('kept options are saved to a file', !!options && readFileSync(options, 'utf8').includes('With body'));
    await run("const s = document.querySelector('.preset-row select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change'))");
    await press('Delete', '.form-window .preset-row');
    await pick(options, () => press('Open kept options…', '.form-window'));
    check('and come back from it', (await run("return [...document.querySelectorAll('.preset-row option')].some((o) => o.textContent === 'With body')")) === true);
    await picture('options');
    await closeWindows();
    check('no error was thrown', errors.length === 0, errors.join(' | ').slice(0, 800));
  } catch (error) {
    await page?.run('return document.body.innerText.slice(0, 300)').then((text) => console.log(text, errors.join('\n')), () => undefined);
    throw error;
  } finally {
    ended = true;
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/formats-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
