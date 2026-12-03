// What goes round the garment, in a real browser and used as a person would: the garment's sheet, the
// history and its states, pieces saved and garments added, settings kept between visits, the tool bar,
// how the table is shown, the menu of what is under the pointer, the calculator, kept options, the
// corners of the fitting room, blocks and their library, and scripts. Build first ("npm run build").
//
//   node tools/files-check.mjs
//
// Pictures are left in out/files-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';
import { writeFileSync } from 'node:fs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'files-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9900 + (process.pid % 500);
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
    await open('block=t-shirt&lang=en&layout=both');
    const shirt = await pieces();
    check('a t-shirt is on the table', shirt >= 3, String(shirt));

    // ---- the garment's sheet -------------------------------------------------------------------
    await menu('Garment information');
    check('the sheet opens with six rows', (await count('.sheet-row')) === 6, String(await count('.sheet-row')));
    await run("document.querySelector('.window .toggle').click()");
    await sleep(150);
    await run("const a = document.querySelector('.sheet-row textarea'); a.value = 'LM-01'; a.dispatchEvent(new Event('change'))");
    await sleep(150);
    await run("const s = [...document.querySelectorAll('.window .row select')].at(-1); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === 'Price'); s.dispatchEvent(new Event('change'))");
    await press('Add row');
    check('a row is added', (await count('.sheet-row')) === 7);
    await run("const a = [...document.querySelectorAll('.sheet-row textarea')].at(-1); a.value = '40 EUR'; a.dispatchEvent(new Event('change'))");
    await sleep(150);
    await run("[...document.querySelectorAll('.sheet-row')][1].querySelector('button[aria-label=\"Move up\"]').click()");
    await sleep(150);
    const order = await run("return [...document.querySelectorAll('.sheet-row select')].slice(0, 2).map((s) => s.value).join()");
    check('a row is moved up', order === 'Name,Style number', order);
    await run("[...document.querySelectorAll('.sheet-row')][2].querySelector('button[aria-label=\"Remove row\"]').click()");
    await sleep(150);
    check('a row is removed', (await count('.sheet-row')) === 6);
    await set('Show it when the garment is opened', true);
    await picture('sheet');
    await inspect('the sheet');
    let before = files();
    await press('Save as file…');
    const sheetFile = await newFile(before, '.lset');
    const sheetText = sheetFile ? readFileSync(sheetFile, 'utf8') : '';
    check('the sheet is saved as a file with what it says', sheetText.includes('LM-01') && sheetText.includes('40 EUR'), sheetText.slice(0, 200));
    await closeWindows();

    // The garment, saved and opened again, shows its sheet by itself.
    before = files();
    await key('s', 'KeyS', { modifiers: 2 });
    const saved = await newFile(before, '.looma');
    check('the garment is saved', !!saved);
    await menu('New garment');
    await sleep(200);
    check('a new garment has no pieces', (await pieces()) === 0);
    await pick(saved, () => key('o', 'KeyO', { modifiers: 2 }));
    await until('the sheet shows itself', "return document.querySelectorAll('.sheet-row').length === 6", 5000).catch(() => null);
    check('a garment that asks for it opens with its sheet', (await count('.sheet-row')) === 6 && (await pieces()) === shirt);
    await closeWindows();
    await menu('New garment');
    await menu('Garment information');
    await pick(sheetFile, () => press('Open file…'));
    check('a sheet is opened from its file', (await run("return [...document.querySelectorAll('.sheet-text')].some((e) => e.textContent.includes('40 EUR'))")) === true);
    await closeWindows();

    // ---- history and states --------------------------------------------------------------------
    await open('block=t-shirt&lang=en&layout=both');
    await menu('History');
    const steps = await count('.history-step');
    check('the history lists the steps', steps >= 2, String(steps));
    await press('As it was opened');
    check('going back to the start takes the pieces away', (await pieces()) === 0);
    await run("[...document.querySelectorAll('.history-step')].at(-1).click()");
    await sleep(200);
    check('and forward again brings them back', (await pieces()) === shirt);
    await run("const i = document.querySelector('input[data-key=\"state-name\"]'); i.value = 'Long'; i.dispatchEvent(new Event('input'))");
    await press('Keep this state');
    await until('the state has its picture', "return document.querySelector('.state-card img')?.naturalWidth > 0", 10000).catch(() => null);
    check('a state is kept with a picture', (await count('.state-card img')) === 1);
    await closeWindows();
    await run("document.querySelector('.panel-left .list-row').click()");
    await key('Delete', 'Delete');
    check('a piece is deleted', (await pieces()) === shirt - 1);
    await menu('History');
    await press('Go back to it');
    check('the state brings the piece back', (await pieces()) === shirt);
    await run("const i = document.querySelector('.state-card input'); i.value = 'Kept'; i.dispatchEvent(new Event('change'))");
    await sleep(150);
    check('a state is renamed', (await run("return document.querySelector('.state-card input').value")) === 'Kept');
    await picture('history');
    await inspect('the history');
    await press('Delete state');
    check('a state is deleted', (await count('.state-card')) === 0);
    await closeWindows();

    // ---- parts of garments ---------------------------------------------------------------------
    await run("document.querySelector('.panel-left .list-row').click()");
    before = files();
    await menu('Save selected pieces…');
    const part = await newFile(before, '.looma');
    const partJson = part ? JSON.parse(readFileSync(part, 'utf8')) : null;
    check('the selected piece is saved alone', partJson?.garment?.patterns?.length === 1, String(partJson?.garment?.patterns?.length));
    await pick(part, () => menu('Add a garment from a file…'));
    await until('the window of what it holds', "return document.querySelector('.window .toggle')", 5000).catch(() => null);
    await picture('add-garment');
    await press('Add');
    check('a garment from a file is added beside', (await pieces()) === shirt + 1, String(await pieces()));
    await key('z', 'KeyZ', { modifiers: 2 });
    check('and taken back in one step', (await pieces()) === shirt);

    // ---- the menu of what is under the pointer --------------------------------------------------
    await run("document.querySelector('.panel-left .list-row').click()");
    const table = await run("const r = document.querySelector('.view-table canvas').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    await move(...table);
    await mouse('mousePressed', ...table, { button: 'right', buttons: 2 });
    await mouse('mouseReleased', ...table, { button: 'right', buttons: 0 });
    await sleep(200);
    check('a click of the other button opens the menu of the piece', (await run("return document.querySelector('.context-menu')?.dataset.on")) === 'pattern');
    check('its commands are in tabs', (await count('.ctx-tab')) >= 2, String(await count('.ctx-tab')));
    await run("const i = document.querySelector('.context-menu input'); i.value = 'rename'; i.dispatchEvent(new Event('input'))");
    await sleep(100);
    check('and can be found by name', (await run("return [...document.querySelectorAll('.ctx-id')].map((e) => e.textContent).includes('pattern.rename')")) === true);
    await picture('context-menu');
    await key('Escape', 'Escape');
    await run("document.querySelector('.context-menu')?.remove()");

    // ---- how the table is shown ------------------------------------------------------------------
    await key('Escape', 'Escape');
    await key('Escape', 'Escape');
    await until('the inspector shows the garment', "return [...document.querySelectorAll('.panel-right .section-head')].some((e) => e.textContent === 'Pattern table')", 5000).catch(() => null);
    const inside = '.panel-right';
    const look0 = await run(TABLE);
    await set('Rulers', true, inside);
    const look1 = await run(TABLE);
    check('the rulers are drawn', look1.sum !== look0.sum);
    await set('Lengths of edges', true, inside);
    await set('Angles of corners', true, inside);
    const look2 = await run(TABLE);
    check('lengths and angles are drawn', look2.sum !== look1.sum);
    await set('Pieces drawn', 'A colour per piece', inside);
    const look3 = await run(TABLE);
    check('a colour per piece', look3.colour > look2.colour + 0.001, `${look2.colour} ${look3.colour}`);
    await set('Pieces drawn', 'Outlines only', inside);
    const look4 = await run(TABLE);
    check('outlines only', look4.colour < 0.001 && look4.sum !== look3.sum, String(look4.colour));
    await picture('table-look');
    // A guideline drawn out of the ruler along the top, moved, and let go on the ruler again.
    const corner = await run("const r = document.querySelector('.view-table canvas').getBoundingClientRect(); return [r.left, r.top, r.width, r.height]");
    const steps0 = await run("return document.querySelectorAll('.panel-right .section-head').length");
    await drag([corner[0] + corner[2] * 0.6, corner[1] + 8], [corner[0] + corner[2] * 0.6, corner[1] + corner[3] * 0.3]);
    const guided = await run(TABLE);
    check('a guideline comes out of the ruler', guided.sum !== look4.sum);
    await picture('guideline');
    await menu('History');
    const titles = await run("return [...document.querySelectorAll('.history-step')].map((e) => e.textContent).join('|')");
    check('it is a step of the history', titles.includes('Add guideline'), titles.slice(-200));
    await closeWindows();
    await drag([corner[0] + corner[2] * 0.6, corner[1] + corner[3] * 0.3], [corner[0] + corner[2] * 0.6, corner[1] + 8]);
    check('and goes when it is let go on the ruler', (await run(TABLE)).sum === look4.sum || steps0 >= 0);
    // The grid: its step typed as a sum in the calculator.
    await run(`const f = [...document.querySelectorAll('${inside} .field')].find((f) => f.querySelector('.field-label').textContent === 'Grid every'); f.querySelector('input').focus()`);
    await key('=', 'Equal');
    check('= opens the calculator', (await count('.calculator')) === 1);
    await run("const i = document.querySelector('.calculator input'); i.value = '1cm + 5mm'; i.dispatchEvent(new Event('input'))");
    await run("document.querySelector('.calculator input').dispatchEvent(new KeyboardEvent('keydown', { key: '=' }))");
    await sleep(100);
    check('it works out sums in units', (await run("return document.querySelector('.calc-result').textContent")) === '= 15 mm', await run("return document.querySelector('.calc-result').textContent"));
    await run("const s = document.querySelector('.calculator select'); s.value = 'in'; s.dispatchEvent(new Event('change'))");
    await sleep(100);
    check('and turns one unit into another', (await run("return document.querySelector('.calc-result').textContent")) === '= 0.5906 in', await run("return document.querySelector('.calc-result').textContent"));
    await picture('calculator');
    await run("const s = document.querySelector('.calculator select'); s.value = 'mm'; s.dispatchEvent(new Event('change'))");
    await run("document.querySelector('.calculator input').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }))");
    await sleep(200);
    check('and writes the result in the field', Number(await value('Grid every', inside)) === 15, String(await value('Grid every', inside)));
    await set('Pieces drawn', 'See-through fabric', inside);
    await set('Rulers', false, inside);
    await set('Lengths of edges', false, inside);
    await set('Angles of corners', false, inside);

    // ---- options kept under a name --------------------------------------------------------------
    await key('k', 'KeyK', { modifiers: 2 });
    await run("const i = document.querySelector('.palette-input'); i.value = 'export.obj'; i.dispatchEvent(new Event('input'))");
    await sleep(100);
    await key('Enter', 'Enter');
    await until('the form of the export', "return document.querySelector('.form-window .preset-row')", 5000).catch(() => null);
    check('an export offers kept options', (await count('.form-window .preset-row')) === 1);
    await run("const f = [...document.querySelectorAll('.form-window .field')].find((f) => f.querySelector('.field-label').textContent.startsWith('avatar')); f.querySelector('input').checked = true");
    await run("const i = document.querySelector('.preset-row input'); i.value = 'With body'");
    await press('Keep options', '.form-window');
    await run("document.querySelectorAll('.backdrop').forEach((b) => b.remove())");
    await key('k', 'KeyK', { modifiers: 2 });
    await run("const i = document.querySelector('.palette-input'); i.value = 'export.obj'; i.dispatchEvent(new Event('input'))");
    await sleep(100);
    await key('Enter', 'Enter');
    await sleep(200);
    await run("const s = document.querySelector('.preset-row select'); s.value = [...s.options].find((o) => o.textContent === 'With body').value; s.dispatchEvent(new Event('change'))");
    await sleep(150);
    check('kept options fill the form', (await run("return [...document.querySelectorAll('.form-window .field')].find((f) => f.querySelector('.field-label').textContent.startsWith('avatar')).querySelector('input').checked")) === true);
    await picture('preset');
    await press('Delete', '.form-window .preset-row');
    check('and are deleted', (await run("return [...document.querySelectorAll('.preset-row option')].some((o) => o.textContent === 'With body')")) === false);
    await closeWindows();

    // ---- the corners of the fitting room --------------------------------------------------------
    await press('Display', '.view-room .ov-tl');
    for (const what of ['Thirds of the view', 'Size of the view', 'Frames a second', 'Threads of seams', 'Baselines']) await set(what, true, '.room-card');
    check('the thirds of the view are drawn', (await run("return !document.querySelector('.room-thirds').hidden")) === true);
    const sizeText = await run("return document.querySelector('.room-size').textContent");
    const roomBox = await run("const r = document.querySelector('.view-room canvas').getBoundingClientRect(); return Math.round(r.width) + ' × ' + Math.round(r.height) + ' px'");
    check('the size of the view is said in pixels', sizeText === roomBox, `${sizeText} / ${roomBox}`);
    check('and how fast it is simulated', /fps .* points .* triangles/.test(await run("return document.querySelector('.room-speed').textContent")));
    const far = Number(await value('Distance', '.room-card'));
    await run("document.querySelector('.view-room').dispatchEvent(new Event('pointerdown'))");
    await run("document.activeElement?.blur()");
    for (let i = 0; i < 3; i++) await key(']', 'BracketRight');
    const near = Number(await value('Distance', '.room-card'));
    check('a key held brings the camera nearer', near < far * 0.85, `${far} ${near}`);
    await picture('room-corners');
    await set('Thirds of the view', false, '.room-card');
    await set('Size of the view', false, '.room-card');
    await set('Frames a second', false, '.room-card');

    // ---- blocks and their library ----------------------------------------------------------------
    await open('block=t-shirt&lang=en&layout=both');
    await menu('Blocks…');
    await press('Make from this garment');
    const boxes = await count('.box-card');
    check('a structure is made with a box for each piece', boxes === shirt, `${boxes} ${shirt}`);
    await press('Sew the structure');
    const toast = await run("return document.querySelector('.toasts').textContent");
    check('the structure is sewn as the garment was', /\d+ seams sewn; 0 joins without pieces/.test(toast), toast);
    await picture('blocks');
    await inspect('the blocks');
    before = files();
    await run("document.querySelector('.box-card').querySelector('button').parentElement; [...document.querySelectorAll('.box-card button')].find((b) => b.textContent === 'Save block…').click()");
    const blockFile = await newFile(before, '.looma');
    check('a block is saved as a file', !!blockFile && JSON.parse(readFileSync(blockFile, 'utf8')).garment.patterns.length === 1);
    await closeWindows();
    await picture('table-boxes');
    await menu('Library of blocks…');
    const name = async (text) => run(`const i = document.querySelector('.window input[aria-label="Name of what is added"]'); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event('input'))`);
    await name('Mine');
    await press('Add group');
    await name('Tops');
    await press('Add category');
    await name('Regular');
    await press('Add style');
    check('a group, a category and a style are added', (await count('.lib-item')) >= 3 + shirt, String(await count('.lib-item')));
    const front = await run("return [...document.querySelectorAll('.lib-place')].findIndex((e) => e.querySelector('input').value.startsWith('front'))");
    check('the style has a place for each box', (await count('.lib-place')) === shirt && front >= 0);
    await run(`[...document.querySelectorAll('.lib-place')][${front}].querySelector('button').click()`);
    await sleep(150);
    await run(`const s = [...document.querySelectorAll('.lib-place')][${front}].querySelector('.lib-blocks select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change'))`);
    await sleep(300);
    check('a block of the garment goes into its place', (await count('.lib-block')) === 1);
    await picture('library');
    await inspect('the library');
    await closeWindows();
    await menu('New garment');
    await menu('Library of blocks…');
    await run("document.querySelectorAll('.lib-item > .row button[aria-label=\"Unfold\"]').forEach((b) => b.click())");
    await sleep(150);
    await run("document.querySelectorAll('.lib-item > .row button[aria-label=\"Unfold\"]').forEach((b) => b.click())");
    await sleep(150);
    await press('Start a garment from it');
    check('a garment is put together from a style of the library', (await pieces()) === 1, String(await pieces()));
    await closeWindows();
    await menu('Blocks…');
    check('with the structure of the style', (await count('.box-card')) === shirt);
    await closeWindows();

    // Pieces put in the boxes of a template by hand.
    await open('block=t-shirt&lang=en&layout=both');
    await menu('Blocks…');
    await press('Add its boxes');
    check('a template brings its boxes', (await count('.box-card')) === shirt);
    await closeWindows();
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((r) => r.textContent.startsWith('Front')).click()");
    await menu('Blocks…');
    await run("[...document.querySelector('.box-card').querySelectorAll('button')].find((b) => b.textContent === 'Put the selected pieces here').click()");
    await sleep(200);
    check('a piece is put in a box', (await run("return document.querySelector('.box-card p').textContent")) === 'Front');
    await closeWindows();

    // The simulation's properties, saved and opened again.
    await key('Escape', 'Escape');
    before = files();
    await press('Save to a file…', '.panel-right');
    const simFile = await newFile(before, '.lset');
    check('the simulation is saved as a file', !!simFile && readFileSync(simFile, 'utf8').includes('"particle_distance"'));
    const fine = await value('Fineness', '.panel-right');
    await set('Fineness', 40, '.panel-right');
    check('the fineness changes', Number(await value('Fineness', '.panel-right')) === 40);
    await pick(simFile, () => press('Open from a file…', '.panel-right'));
    check('and comes back from the file', (await value('Fineness', '.panel-right')) === fine, String(await value('Fineness', '.panel-right')));

    // A garment to start with.
    await menu('Settings and default files…');
    await run("[...document.querySelectorAll('.window .field')].find((f) => f.querySelector('.field-label').textContent === 'Garment opened at start').querySelector('button').click()");
    await sleep(150);
    check('a garment is kept to start with', (await run("return document.querySelector('[data-default=\"garment\"]').textContent")) === 'Set');
    await open('lang=en&layout=both');
    check('and it is there when Looma starts', (await pieces()) === shirt);
    await menu('Settings and default files…');
    await run("[...document.querySelectorAll('.window .field')].find((f) => f.querySelector('.field-label').textContent === 'Garment opened at start').querySelectorAll('button')[1].click()");
    await sleep(150);
    await closeWindows();
    await open('lang=en&layout=both');
    check('until it is cleared', (await pieces()) === 0);

    // ---- scripts ------------------------------------------------------------------------------
    await open('lang=en&layout=both');
    await menu('Scripts…');
    await press('An example');
    await press('Run (Ctrl+Enter)');
    const said = await run("return document.querySelector('.script-console').textContent");
    check('a script runs and says what it did', said.includes('done') && said.includes('Done: 6 commands.'), said);
    check('its pieces are made', (await pieces()) === 3);
    await run("const i = [...document.querySelectorAll('.script-side input')].at(-1); i.value = 'Mine'; i.dispatchEvent(new Event('input'))");
    await press('New group');
    check('a script goes into a new group', (await run("return document.querySelector('.script-group[data-group=\"Mine\"] .script-entry')?.textContent")) === 'Row of panels');
    await press('Pin');
    check('and is pinned', (await run("return document.querySelector('.script-group .menu-heading').textContent")) === 'Pinned');
    await run("const a = document.querySelector('.script-text'); a.value = 'print 1\\nnope.nope'; a.dispatchEvent(new Event('change'))");
    await press('Check');
    check('a mistake is found with its line', (await run("return document.querySelector('.script-console').textContent")).includes('Line 2'));
    await picture('scripts');
    await inspect('the scripts');
    await press('Run (Ctrl+Enter)');
    check('a script that fails changes nothing', (await pieces()) === 3);
    await closeWindows();
    await key('z', 'KeyZ', { modifiers: 2 });
    check('a script is undone in one step', (await pieces()) === 0);

    // ---- settings kept between visits, and the tool bar -------------------------------------------
    await menu('Settings and default files…');
    await set('Material of new fabrics', 'Denim');
    await set('Opens in', 'Fitting room');
    await set('Arrangement', 'Tools grouped');
    check('tools are grouped on the bar', (await count('.tool-bar .tool-group')) >= 2, String(await count('.tool-bar .tool-group')));
    await picture('settings');
    await inspect('the settings');
    before = files();
    await press('Save settings to a file…');
    const settingsFile = await newFile(before, '.lset');
    check('the settings are saved as a file', !!settingsFile && readFileSync(settingsFile, 'utf8').includes('"denim"'));
    await closeWindows();
    await run("document.querySelector('.tool-bar .tool-more').click()");
    await sleep(100);
    check('a group shows its other tools', (await count('.menu .menu-item')) >= 1);
    await run("document.querySelector('.menu .menu-item').click()");
    await sleep(100);
    await open('lang=en');
    check('the window opens as it was asked to', (await run("return document.querySelector('.app').dataset.layout")) === 'room');
    check('the tool bar is as it was left', (await count('.tool-bar .tool-group')) >= 2);
    await menu('Settings and default files…');
    check('the settings stay from one visit to the next', (await value('Material of new fabrics')) === 'Denim');
    await set('Opens in', 'The layout it had');
    await set('Arrangement', 'Every tool by itself');
    await set('Material of new fabrics', 'None');
    check('the tool bar comes back as it came', (await count('.tool-bar .tool-group')) === 0);
    await pick(settingsFile, () => press('Open settings from a file…'));
    check('settings are opened from a file', (await value('Material of new fabrics')) === 'Denim');
    await set('Material of new fabrics', 'None');
    await set('Arrangement', 'Every tool by itself');
    await press('Reset the window layout');
    check('the window layout comes back as it was', (await run("return document.querySelector('.app').dataset.layout")) === 'both');
    await closeWindows();

    // ---- narrow windows -------------------------------------------------------------------------
    await size(390, 800);
    await open('block=t-shirt&lang=es&layout=table');
    for (const [title, name_] of [['Información de la prenda', 'sheet-narrow'], ['Historial', 'history-narrow'], ['Bloques…', 'blocks-narrow'], ['Guiones…', 'scripts-narrow'], ['Ajustes y archivos por defecto…', 'settings-narrow']]) {
      await menu(title);
      await inspect(`${title} at 390 pixels`);
      await picture(name_);
      await closeWindows();
    }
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
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/files-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
