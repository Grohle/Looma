// The preferences in a real browser, used as a person would: each one changed in the preferences
// window or the inspector, and then what the application does is seen to change. The language and
// the theme, units and decimals, the sharpness of the views, the money of the bill of materials,
// the arrow keys' steps, the handles of the room and their axes, the ways of moving the view, the
// ready-made views, arrangement points, snapping to the pieces and smart guides on the table,
// saving by itself and the recovery after it, the floor, and the wind of the room. Build first
// ("npm run build").
//
//   node tools/prefs-check.mjs [part ...]      parts: general moving view table look autosave wind ground
//
// Pictures are left in out/prefs-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'prefs-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9300 + (process.pid % 500);
const only = process.argv.slice(2);
const doing = (part) => only.length === 0 || only.includes(part);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}
const near = (a, b, within) => Number.isFinite(a) && Number.isFinite(b) && Math.abs(a - b) <= within;

// ---- what is read off the page ------------------------------------------------------------------

/** The field of a part of the page with this label: its control, as the page has it. */
const FIELD = (scope, label) =>
  `[...document.querySelectorAll(${JSON.stringify(`${scope} .field`)})].find((f) => f.querySelector('.field-label')?.textContent.trim() === ${JSON.stringify(label)})`;
/** The camera of the room, as the interface keeps it for the next visit. */
const CAMERA = "const c = JSON.parse(localStorage.getItem('looma-view') ?? '{}').camera; return c ? { ...c, target: [c.x, c.y, c.z] } : null;";
/** The pixels of a canvas that are a piece's fill on the table: where they start and end, across. */
const PIECE_SPAN = `
  const c = document.querySelector('.view-table canvas');
  const g = c.getContext('2d');
  const d = g.getImageData(0, 0, c.width, c.height).data;
  const row = Math.round(c.height * ROW);
  let first = -1, last = -1;
  for (let x = 0; x < c.width; x++) {
    const i = (row * c.width + x) * 4;
    const v = (d[i] + d[i + 1] + d[i + 2]) / 3;
    if (v > 95 && v < 200 && Math.abs(d[i] - d[i + 2]) < 12) { if (first < 0) first = x; last = x; }
  }
  return { first: first / (c.width / c.clientWidth), last: last / (c.width / c.clientWidth) };
`;
/** How different two runs of pixels are: the share of them that changed. */
const SHOT = `
  const c = document.querySelector(SELECTOR);
  const p = document.createElement('canvas');
  [p.width, p.height] = [c.width, c.height];
  const g = p.getContext('2d');
  g.drawImage(c, 0, 0);
  const d = g.getImageData(0, 0, p.width, p.height).data;
  const step = 7;
  const out = [];
  for (let i = 0; i < d.length; i += 4 * step) out.push(d[i] + d[i + 1] + d[i + 2]);
  return out;
`;
const changed = (a, b) => {
  if (!a || !b || a.length !== b.length) return 1;
  let n = 0;
  for (let i = 0; i < a.length; i++) if (Math.abs(a[i] - b[i]) > 24) n += 1;
  return n / a.length;
};

async function main() {
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const server = await serve(join(ui, 'dist'));
  const base = `http://127.0.0.1:${server.address().port}/`;
  const profile = join(out, 'profile');
  // The room's canvas keeps what it drew, so that its pixels can be compared.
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
    await send('Runtime.enable');
    await send('Page.enable');
    await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    /** A fresh start: nothing kept from before, unless asked. */
    const open = async (query, keep = false) => {
      if (!keep) {
        await send('Page.navigate', { url: `${base}?lang=en` });
        await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
        await run("localStorage.clear(); await new Promise((r) => { const q = indexedDB.deleteDatabase('looma-autosave'); q.onsuccess = q.onerror = q.onblocked = r; }); return true;");
      }
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      await sleep(400);
    };
    const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : extra.button === 'right' ? 2 : extra.button === 'middle' ? 4 : 1, clickCount: 1, ...extra });
    const move = (x, y, extra = {}) => send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, ...extra });
    const drag = async (from, to, extra = {}, steps = 8) => {
      await move(...from, { modifiers: extra.modifiers ?? 0 });
      await mouse('mousePressed', ...from, extra);
      for (let i = 1; i <= steps; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / steps, from[1] + ((to[1] - from[1]) * i) / steps, extra);
      await mouse('mouseReleased', ...to, extra);
      await sleep(200);
    };
    const click = (x, y, extra) => drag([x, y], [x, y], extra);
    const MODS = { alt: 1, ctrl: 2, meta: 4, shift: 8 };
    const key = async (k, code = k, extra = {}) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 && !extra.modifiers ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(100);
    };
    const box = (selector) => run(`const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    /** Clicks the button with these words or this title, inside the part that is named. */
    const press = async (words, inside = 'body') => {
      const done = await run(`const b = [...document.querySelectorAll(${JSON.stringify(`${inside} button`)})].find((b) => (b.textContent.trim() === ${JSON.stringify(words)} || b.title === ${JSON.stringify(words)} || b.getAttribute('aria-label') === ${JSON.stringify(words)}) && !b.disabled); b?.click(); return !!b;`);
      if (!done) check(`there is a button "${words}"`, false);
      await sleep(250);
      return done;
    };
    /** Chooses a word in a field's list, as a person picks it. */
    const choose = async (scope, label, option) => {
      const done = await run(`const f = ${FIELD(scope, label)}; const s = f?.querySelector('select'); if (!s) return false; const i = [...s.options].findIndex((o) => o.textContent === ${JSON.stringify(option)}); if (i < 0) return false; s.selectedIndex = i; s.dispatchEvent(new Event('change')); return true;`);
      if (!done) check(`"${label}" offers "${option}"`, false);
      await sleep(250);
    };
    /** Types a number into a field and leaves it with Enter. */
    const type = async (scope, label, value, nth = 0) => {
      const done = await run(`const f = [...document.querySelectorAll(${JSON.stringify(`${scope} .field`)})].filter((f) => f.querySelector('.field-label')?.textContent.trim() === ${JSON.stringify(label)})[${nth}]; const i = f?.querySelector('input'); if (!i) return false; i.focus(); i.select(); return true;`);
      if (!done) {
        check(`there is a field "${label}"`, false);
        return;
      }
      await send('Input.insertText', { text: String(value) });
      await key('Enter');
      await sleep(250);
    };
    /** Flips a switch. */
    const flip = async (scope, label) => {
      const done = await run(`const t = ${FIELD(scope, label)}?.querySelector('.toggle'); t?.click(); return !!t;`);
      if (!done) check(`there is a switch "${label}"`, false);
      await sleep(250);
    };
    const switched = (scope, label) => run(`return ${FIELD(scope, label)}?.querySelector('.toggle')?.getAttribute('aria-checked') === 'true';`);
    const readout = (scope, label) => run(`const f = ${FIELD(scope, label)}; return f?.querySelector('.readout')?.textContent ?? f?.querySelector('input, select')?.value ?? null;`);
    const prefs = async () => {
      if (!(await run("return !!document.querySelector('.prefs')"))) await key(',', 'Comma', { modifiers: MODS.ctrl });
      await until('the preferences open', "return !!document.querySelector('.prefs')");
    };
    const closePrefs = async () => {
      await press('Close', '.prefs');
      await sleep(200);
    };
    const camera = () => run(CAMERA);
    const shot = (selector) => run(SHOT.replace('SELECTOR', JSON.stringify(selector)));
    const pane = async (name) => {
      const [x, y, w, hh] = await box(`.view-${name}`);
      return (u, v) => [x + w * u, y + hh * v];
    };

    // ---- general: language, theme, unit, decimals, sharpness, money ----------------------------
    if (doing('general')) {
      await open('block=t-shirt&lang=en&theme=dark&layout=both');
      await prefs();
      await picture('preferences');
      const tableTab = () => run("return [...document.querySelectorAll('header button')].map((b) => b.textContent.trim()).join('|')");
      check('the interface starts in English', /Pattern table/.test(await tableTab()));
      await choose('.prefs', 'Language', 'Español');
      await sleep(400);
      check('choosing Spanish writes the interface in Spanish', /Mesa de patrones/.test(await tableTab()), await tableTab());
      await picture('language-spanish');
      // And it is the language of the next visit.
      await open('block=t-shirt&theme=dark&layout=both', true);
      check('the language chosen is kept for the next visit', /Mesa de patrones/.test(await tableTab()), await tableTab());
      await prefs();
      await choose('.prefs', 'Idioma', 'English');
      await sleep(400);
      check('and English can be chosen again', /Pattern table/.test(await tableTab()), await tableTab());

      // The theme: light paints the interface light.
      const ground = () => run('const c = getComputedStyle(document.body).backgroundColor.match(/\\d+/g).map(Number); return (c[0] + c[1] + c[2]) / 3;');
      const dark = await ground();
      await choose('.prefs', 'Theme', 'Light theme');
      check('the light theme makes the interface light', (await ground()) > dark + 100, `${dark} -> ${await ground()}`);
      await picture('theme-light');
      await choose('.prefs', 'Theme', 'Dark theme');
      check('and the dark one dark again', near(await ground(), dark, 2));

      // The unit and its decimals: what the inspector says of a piece.
      await closePrefs();
      await run("document.querySelector('.panel-left .list-row').click()");
      await sleep(200);
      const size = () => readout('.panel-right', 'Size');
      const before = await size();
      await prefs();
      await choose('.prefs', 'Unit of new garments', 'mm');
      check('lengths are shown in millimetres once that is the unit', / mm × .* mm$/.test(await size()), await size());
      await type('.prefs', 'Decimals in mm', 2);
      check('two decimals for millimetres show two decimals', /^\d+\.\d\d mm × \d+\.\d\d mm$/.test(await size()), await size());
      await type('.prefs', 'Decimals in mm', 0);
      check('none shows none', /^\d+ mm × \d+ mm$/.test(await size()), await size());
      await choose('.prefs', 'Unit of new garments', 'cm');
      await type('.prefs', 'Decimals in cm', 3);
      check('and centimetres have their own decimals', /^\d+\.\d{3} cm × \d+\.\d{3} cm$/.test(await size()), `${before} -> ${await size()}`);
      await type('.prefs', 'Decimals in cm', 1);
      await picture('units');

      // Sharpness: the views are drawn with more pixels for each point.
      const ratio = (name) => run(`const c = document.querySelector('.view-${name} canvas'); return c.width / c.clientWidth;`);
      check('the views are drawn one pixel a point at first', near(await ratio('room'), 1, 0.02) && near(await ratio('table'), 1, 0.02));
      await choose('.prefs', 'Sharpness of the views', '2');
      await sleep(300);
      check('sharpness 2 draws both views with two pixels a point', near(await ratio('room'), 2, 0.02) && near(await ratio('table'), 2, 0.02), `${await ratio('room')} ${await ratio('table')}`);
      await choose('.prefs', 'Sharpness of the views', '1');
      // Folding in the room writes the angle on the line unless the person prefers otherwise; what
      // the fold then does is tried by the engine's tests.
      const kept = () => run("return JSON.parse(localStorage.getItem('looma-preferences') ?? '{}').sync_fold");
      const syncedBefore = await kept();
      await flip('.prefs', 'Folding in the room writes the angle on the line');
      check('the fold angle can be left out of step with folding in the room', syncedBefore === true && (await kept()) === false, `${syncedBefore} -> ${await kept()}`);
      await flip('.prefs', 'Folding in the room writes the angle on the line');
      await closePrefs();

      // The money of the bill of materials.
      await open('block=t-shirt&lang=en&theme=dark&layout=both&bench=materials', true);
      const bill = () => run("return document.querySelector('.bench')?.innerText ?? document.body.innerText");
      check('the bill of materials counts with no sign at first', !/[€$£]/.test(await bill()));
      await prefs();
      await choose('.prefs', 'Money of the bill of materials', 'EUR');
      await closePrefs();
      check('in euros it writes €', /€\d/.test(await bill()), (await bill()).slice(0, 300));
      await picture('currency-eur');
    }

    // ---- moving: arrow steps, handles, axes ------------------------------------------------------
    if (doing('moving')) {
      await open('lang=en&theme=dark&layout=table');
      const at = await pane('table');
      // One piece alone on the table, drawn with the rectangle tool.
      await key('m', 'KeyM');
      await drag(at(0.35, 0.3), at(0.5, 0.6));
      await key('v', 'KeyV');
      await click(...at(0.42, 0.45));
      const span = () => run(PIECE_SPAN.replace('ROW', '0.45'));
      const s0 = await span();
      const width = Number((await readout('.panel-right', 'Size')).match(/[\d.]+/)[0]) * 10;
      // The rectangle is as wide as it was drawn: that gives the pixels of a millimetre.
      const perMm = (at(0.5, 0)[0] - at(0.35, 0)[0]) / width;
      await prefs();
      await type('.prefs', 'Arrow key on the table', 50);
      await closePrefs();
      await click(...at(0.42, 0.45));
      await key('ArrowRight');
      await sleep(200);
      const s1 = await span();
check('an arrow key moves a piece on the table by the step chosen (50 mm)', near((s1.first - s0.first) / perMm, 50, 3), `${((s1.first - s0.first) / perMm).toFixed(1)} mm`);
      await prefs();
      await type('.prefs', 'Arrow key on the table', 10);
      await closePrefs();
      await click(...at(0.45, 0.45));
      await key('ArrowLeft');
      await sleep(200);
      const s2 = await span();
      check('and by 10 mm when that is the step', near((s1.first - s2.first) / perMm, 10, 2), `${((s1.first - s2.first) / perMm).toFixed(1)} mm`);
      await picture('arrow-table');

      // In the room: the arrow moves the piece where it starts, by the room's own step.
      await open('block=t-shirt&lang=en&theme=dark&layout=both', true);
      await prefs();
      await type('.prefs', 'Arrow key in the room', 40);
      await choose('.prefs', 'Unit of new garments', 'mm');
      await closePrefs();
      const room = await pane('room');
      await click(...room(0.97, 0.97));
      await run("document.querySelector('.panel-left .list-row').click()");
      await sleep(200);
      const height = async () => Number((await readout('.panel-right', 'Height above the floor')) ?? NaN);
      const h0 = await height();
      await key('ArrowUp');
      await sleep(300);
      check('an arrow key moves a piece in the room by its own step (40 mm)', near((await height()) - h0, 40, 0.6), `${h0} -> ${await height()}`);

      // The handle: one for moving and turning, or one at a time with Q, W and E.
      const handles = () => run("const g = document.querySelector('.view-room .gizmo'); return g ? { arrows: g.querySelectorAll('.gizmo-arrow').length, rings: g.querySelectorAll('.gizmo-ring').length } : { arrows: 0, rings: 0 };");
      let h = await handles();
      check('one handle moves and turns the piece', h.arrows === 3 && h.rings === 3, JSON.stringify(h));
      await prefs();
      await choose('.prefs', 'Handle', 'One each (Q, W, E)');
      await closePrefs();
      await click(...room(0.97, 0.97));
      await run("document.querySelector('.panel-left .list-row').click()");
      await key('w', 'KeyW');
      h = await handles();
      check('divided, W gives only the arrows that move', h.arrows === 3 && h.rings === 0, JSON.stringify(h));
      await picture('gizmo-move');
      await key('e', 'KeyE');
      h = await handles();
      check('E only the rings that turn', h.arrows === 0 && h.rings === 3, JSON.stringify(h));
      await picture('gizmo-rotate');
      await key('q', 'KeyQ');
      h = await handles();
      check('and Q none: the piece is only chosen', h.arrows === 0 && h.rings === 0, JSON.stringify(h));
      await prefs();
      await choose('.prefs', 'Handle', 'One for both');
      await closePrefs();

      // Axes: the room's, or the screen's whatever the view.
      const arrow = (k) => run(`const p = document.querySelectorAll('.view-room .gizmo .gizmo-arrow')[${k}]; if (!p) return null; const n = p.getAttribute('d').slice(1).split('L').map((s) => s.split(' ').map(Number)); return [n[1][0] - n[0][0], n[1][1] - n[0][1]];`);
      const names = () => run("return [...document.querySelectorAll('.view-room .gizmo .gizmo-name')].map((n) => n.textContent).join('')");
      await key('5', 'Digit5');
      await sleep(300);
      await run("document.querySelector('.panel-left .list-row').click()");
      await sleep(200);
      const roomX = await arrow(0);
      await prefs();
      await choose('.prefs', 'Axes', 'Screen');
      await closePrefs();
      await run("document.querySelector('.panel-left .list-row').click()");
      await sleep(200);
      const screenX = await arrow(0);
      const screenY = await arrow(1);
      check('the room\'s X leans with a view from three quarters', roomX && Math.abs(roomX[1]) > 3, JSON.stringify(roomX));
      check('the screen\'s x lies level and its y upright, whatever the view', screenX && screenY && Math.abs(screenX[1]) < 0.5 && Math.abs(screenY[0]) < 0.5 && (await names()) === 'xyz', `${JSON.stringify(screenX)} ${JSON.stringify(screenY)} ${await names()}`);
      await picture('axes-screen');
      // The piece's own: a sleeve stands turned, and its axes turn with it.
      const sleeve = "[...document.querySelectorAll('.panel-left .list-row')][2].click()";
      await prefs();
      await choose('.prefs', 'Axes', 'Room');
      await closePrefs();
      await run(sleeve);
      await sleep(200);
      const roomAxis = await arrow(1);
      await prefs();
      await choose('.prefs', 'Axes', 'Piece');
      await closePrefs();
      await run(sleeve);
      await sleep(200);
      const pieceAxis = await arrow(1);
      const angle = (v) => (Math.atan2(v[1], v[0]) * 180) / Math.PI;
      check('the piece\'s axes turn with the piece', roomAxis && pieceAxis && Math.abs(angle(roomAxis) - angle(pieceAxis)) > 5 && (await names()) === 'xyz', `${JSON.stringify(roomAxis)} ${JSON.stringify(pieceAxis)}`);
      await picture('axes-piece');
      await prefs();
      await choose('.prefs', 'Axes', 'Room');
      await closePrefs();
    }

    // ---- the view: navigation, combinations, focus, ready-made views, arrangement points ---------
    if (doing('view')) {
      await open('block=t-shirt&lang=en&theme=dark&layout=room');
      const room = await pane('room');
      // A drag on the room's background, away from the garment.
      const from = room(0.12, 0.85);
      const to = room(0.3, 0.75);
      const moved = async (extra) => {
        // From the front with all of it in view, so that the drag begins on the background.
        await key('f', 'KeyF');
        await key('1', 'Digit1');
        await sleep(300);
        const a = await camera();
        await drag(from, to, extra);
        await sleep(300);
        const b = await camera();
        return {
          turned: Math.abs(a.yaw - b.yaw) > 1 || Math.abs(a.pitch - b.pitch) > 1,
          panned: Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z) > 5,
          zoomed: Math.abs(a.distance - b.distance) > 5,
        };
      };
      await key('1', 'Digit1');
      await sleep(300);
      let m = await moved({});
      check('Looma\'s own way: the left button turns the room', m.turned && !m.panned, JSON.stringify(m));
      m = await moved({ button: 'right' });
      check('and the right button moves it sideways', m.panned && !m.turned, JSON.stringify(m));
      await prefs();
      await choose('.prefs', 'Mouse in the room', 'Maya');
      await closePrefs();
      m = await moved({});
      check('as in Maya, the left button alone does not turn the room', !m.turned, JSON.stringify(m));
      m = await moved({ modifiers: MODS.alt });
      check('Alt and the left button do', m.turned, JSON.stringify(m));
      m = await moved({ modifiers: MODS.alt, button: 'right' });
      check('Alt and the right button zoom', m.zoomed && !m.turned, JSON.stringify(m));
      await prefs();
      await choose('.prefs', 'Mouse in the room', '3ds Max');
      await closePrefs();
      m = await moved({ modifiers: MODS.alt, button: 'middle' });
      check('as in 3ds Max, Alt and the middle button turn it', m.turned, JSON.stringify(m));
      m = await moved({ button: 'middle' });
      check('and the middle button alone moves it sideways', m.panned && !m.turned, JSON.stringify(m));
      await prefs();
      await choose('.prefs', 'Mouse in the room', 'Looma');
      // A combination of one's own.
      await choose('.prefs', 'Zoom', 'right button');
      await choose('.prefs', 'Move the view sideways', 'Ctrl + left button');
      await choose('.prefs', 'Turn the room', 'middle button');
      await closePrefs();
      m = await moved({ button: 'right' });
      check('zoom given to the right button: it zooms', m.zoomed && !m.panned && !m.turned, JSON.stringify(m));
      m = await moved({ modifiers: MODS.ctrl });
      check('moving sideways given to Ctrl and the left button: it moves sideways', m.panned && !m.turned, JSON.stringify(m));
      m = await moved({ button: 'middle' });
      check('turning given to the middle button: it turns', m.turned && !m.panned, JSON.stringify(m));
      m = await moved({});
      check('the left button still turns as the preset does', m.turned, JSON.stringify(m));
      // A button alone leaves its combinations with keys to the preset.
      await prefs();
      await choose('.prefs', 'Zoom', 'left button');
      await closePrefs();
      m = await moved({});
      check('zoom given to the left button alone: it zooms', m.zoomed && !m.turned, JSON.stringify(m));
      m = await moved({ modifiers: MODS.shift });
      check('and Shift with the left button still moves sideways, as the preset does', m.panned && !m.zoomed, JSON.stringify(m));
      await prefs();
      for (const name of ['Zoom', 'Move the view sideways', 'Turn the room']) await choose('.prefs', name, 'as the preset');
      await closePrefs();
      m = await moved({ button: 'right' });
      check('back to the preset, the right button moves sideways again', m.panned && !m.zoomed, JSON.stringify(m));

      // Ready-made views stand where the preference says.
      await prefs();
      await choose('.prefs', 'Unit of new garments', 'mm');
      await type('.prefs', 'Ready-made views stand at (0: no change)', 2600);
      await closePrefs();
      await click(...room(0.97, 0.5));
      await key('2', 'Digit2');
      await sleep(300);
      let c = await camera();
      check('a ready-made view stands at the distance chosen (2600 mm)', near(c.distance, 2600, 1) && near(c.yaw, 180, 1), JSON.stringify(c));
      await prefs();
      await type('.prefs', 'Ready-made views stand at (0: no change)', 4000);
      await closePrefs();
      await key('1', 'Digit1');
      await sleep(300);
      c = await camera();
      check('and at 4000 mm when that is chosen', near(c.distance, 4000, 1), JSON.stringify(c));
      await picture('view-distance');

      // Turning round what is chosen.
      await prefs();
      await flip('.prefs', 'Turn round what is selected');
      await flip('.prefs', 'And round everything when nothing is');
      await closePrefs();
      const t0 = (await camera()).target;
      await run("[...document.querySelectorAll('.panel-left .list-row')].at(-1).click()");
      await sleep(400);
      const t1 = (await camera()).target;
      check('choosing a sleeve turns the view round it', Math.hypot(t1[0] - t0[0], t1[1] - t0[1], t1[2] - t0[2]) > 50, `${t0} -> ${t1}`);
      await key('Escape');
      await sleep(400);
      const t2 = (await camera()).target;
      check('and round everything again when nothing is chosen', Math.hypot(t2[0] - t1[0], t2[1] - t1[1], t2[2] - t1[2]) > 50, `${t1} -> ${t2}`);

      // Arrangement points, drawn at the size chosen.
      await run(`${FIELD('body', 'Arrangement points')}?.querySelector('.toggle')?.click(); return true;`);
      await sleep(200);
      if (!(await run("return document.querySelectorAll('.body-point').length"))) {
        await press('Display');
        await flip('body', 'Arrangement points');
      }
      const radius = () => run("const p = document.querySelector('.view-room .body-point'); return p ? Number(p.getAttribute('r')) : null;");
      check('arrangement points are drawn 12 pixels across at first', (await radius()) === 6, String(await radius()));
      await prefs();
      await type('.prefs', 'Size of arrangement points', 30);
      await closePrefs();
      check('and 30 across when that is chosen', (await radius()) === 15, String(await radius()));
      await picture('arrangement-points');

      // A piece put on an arrangement point wraps round the body, or stays flat when that is preferred.
      const placeOnPoint = async (name) => {
        await run("document.querySelector('.panel-left .list-row').click()");
        await sleep(200);
        const p = await run("const c = [...document.querySelectorAll('.view-room .body-point')].sort((a, b) => Number(a.getAttribute('cy')) - Number(b.getAttribute('cy')))[6]; const r = c.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2, c.dataset.point];");
        await click(p[0], p[1]);
        await sleep(500);
        await key('Escape');
        await sleep(300);
        await picture(name);
        return { pixels: await shot('.view-room canvas'), point: p[2] };
      };
      await key('1', 'Digit1');
      const curved = await placeOnPoint('on-point-curved');
      await key('z', 'KeyZ', { modifiers: MODS.ctrl });
      await prefs();
      await flip('.prefs', 'Pieces stay flat on points');
      await closePrefs();
      const flat = await placeOnPoint('on-point-flat');
      check('a piece put on an arrangement point lies otherwise when pieces stay flat', curved.point === flat.point && changed(curved.pixels, flat.pixels) > 0.002, `${curved.point} ${flat.point} ${changed(curved.pixels, flat.pixels)}`);
    }

    // ---- the table: snapping to the pieces and smart guides -------------------------------------
    if (doing('table')) {
      await open('lang=en&theme=dark&layout=table');
      const at = await pane('table');
      await prefs();
      await choose('.prefs', 'Unit of new garments', 'mm');
      await type('.prefs', 'Decimals in mm', 2);
      await closePrefs();
      // The first piece, and where its corners are on the screen.
      await key('m', 'KeyM');
      const [a, b] = [at(0.3, 0.25), at(0.45, 0.45)];
      await drag(a, b);
      await key('v', 'KeyV');
      const sizeOf = () => run(`const r = ${FIELD('.panel-right', 'Size')}?.querySelector('.readout')?.textContent ?? ''; return r.match(/[\\d.]+/g)?.map(Number) ?? [];`);
      await click(...at(0.37, 0.35));
      const first = await sizeOf();
      const pick = (n) => run(`[...document.querySelectorAll('.panel-left .list-row')].at(${n}).click(); return true;`);
      /** Draws a rectangle, and says how large it came out. */
      const rect = async (p, q) => {
        await key('Escape');
        await key('m', 'KeyM');
        await drag(p, q);
        await key('v', 'KeyV');
        await sleep(100);
        await pick(-1);
        await sleep(150);
        return sizeOf();
      };
      const off = (p, dx, dy) => [p[0] + dx, p[1] + dy];
      // With nothing to draw it, a rectangle from 4 pixels off the corners is 8 pixels smaller.
      await prefs();
      await flip('.prefs', 'Draw the pointer to pieces');
      await flip('.prefs', 'Guides through nearby points');
      const offBoth = !(await switched('.prefs', 'Draw the pointer to pieces')) && !(await switched('.prefs', 'Guides through nearby points'));
      await closePrefs();
      const loose = await rect(off(a, 4, 4), off(b, -4, -4));
      check('with both off, a rectangle drawn near the corners of a piece is as drawn', offBoth && Math.abs(loose[0] - first[0]) > 5, `${first} / ${loose}`);
      await key('Delete');
      await prefs();
      await flip('.prefs', 'Draw the pointer to pieces');
      await closePrefs();
      const snapped = await rect(off(a, 4, 4), off(b, -4, -4));
      check('drawn to the pieces, it starts and ends on the corners of the other', near(snapped[0], first[0], 0.02) && near(snapped[1], first[1], 0.02), `${first} / ${snapped}`);
      await picture('snap-to-pattern');
      await key('Delete');
      await prefs();
      await flip('.prefs', 'Draw the pointer to pieces');
      await flip('.prefs', 'Guides through nearby points');
      await closePrefs();
      // Far below the piece, but 4 pixels off the line of its sides: the guides hold it to them.
      const guided = await rect(off(a, 4, 260), off([b[0], a[1]], -4, 330));
      check('with smart guides, a rectangle below a piece lines up with its sides', near(guided[0], first[0], 0.02), `${first} / ${guided}`);
      await key('Delete');
      // And a piece moved near the line of another's side is held to it, with a guide drawn while it lasts.
      await prefs();
      await flip('.prefs', 'Guides through nearby points');
      await closePrefs();
      const second = await rect(off(a, 60, 280), off(b, 60, 280));
      await key('Escape');
      const spanAt = (row) => run(PIECE_SPAN.replace('ROW', String(row)));
      const tableRow = (y) => (y - at(0, 0)[1]) / (at(0, 1)[1] - at(0, 0)[1]);
      const left = async (y) => (await spanAt(tableRow(y))).first;
      const upper = await left(a[1] + 30);
      const lower0 = await left(a[1] + 320);
      check('the second piece starts away from the line of the first', Math.abs(lower0 - upper) > 40, `${upper} ${lower0}`);
      await prefs();
      await flip('.prefs', 'Guides through nearby points');
      await closePrefs();
      const grab = [a[0] + 60 + 30, a[1] + 320];
      await move(...grab);
      await mouse('mousePressed', ...grab);
      const steps = 10;
      const dxTotal = upper - lower0 + 5;
      for (let i = 1; i <= steps; i++) await mouse('mouseMoved', grab[0] + (dxTotal * i) / steps, grab[1]);
      await sleep(150);
      const guideDrawn = await shot('.view-table canvas');
      await picture('smart-guide-moving');
      await mouse('mouseReleased', grab[0] + dxTotal, grab[1]);
      await sleep(250);
      const after = await shot('.view-table canvas');
      const moved2 = await sizeOf();
      await key('Escape');
      await sleep(150);
      const lower1 = await left(a[1] + 320);
      check('moved near the line of the first, the second piece is held to it', near(lower1, upper, 1.01), `${upper} ${lower1}`);
      check('and the guide is drawn while the piece is held, then goes', changed(guideDrawn, after) > 0.0005, String(changed(guideDrawn, after)));
      check('the piece moved keeps its size', near(moved2[0], second[0], 0.02), `${second} / ${moved2}`);
    }

    // ---- the table's own settings: grid, rulers, notches, labels, following the pointer ---------
    if (doing('look')) {
      await open('lang=en&theme=dark&layout=table');
      const at = await pane('table');
      const [tx, ty] = await box('.view-table');
      const table = () => shot('.view-table canvas');
      await prefs();
      await choose('.prefs', 'Unit of new garments', 'mm');
      await type('.prefs', 'Decimals in mm', 2);
      await closePrefs();
      await key('Escape');
      const inspector = '.panel-right';
      // The grid: its step, drawn and snapped to.
      const g0 = await table();
      await type(inspector, 'Grid every', 50);
      const g1 = await table();
      check('the grid is drawn again at the distance typed', changed(g0, g1) > 0.002, String(changed(g0, g1)));
      await picture('grid-50');
      await flip(inspector, 'Snap to the grid');
      const sizeOf = () => run(`const r = ${FIELD('.panel-right', 'Size')}?.querySelector('.readout')?.textContent ?? ''; return r.match(/[\\d.]+/g)?.map(Number) ?? [];`);
      await key('m', 'KeyM');
      await drag(at(0.3, 0.3), at(0.437, 0.517));
      await key('v', 'KeyV');
      await click(...at(0.35, 0.4));
      const onGrid = await sizeOf();
      check('snapped to the grid, a rectangle is a whole number of its squares', onGrid.length === 2 && onGrid.every((v) => v > 0 && Math.abs(v / 50 - Math.round(v / 50)) < 1e-6), String(onGrid));
      await key('Delete');
      await key('Escape');
      await flip(inspector, 'Snap to the grid');
      await key('m', 'KeyM');
      await drag(at(0.3, 0.3), at(0.437, 0.517));
      await key('v', 'KeyV');
      await click(...at(0.35, 0.4));
      const free = await sizeOf();
      check('and as drawn without it', free.length === 2 && free.some((v) => Math.abs(v / 50 - Math.round(v / 50)) > 0.01), String(free));
      await key('Escape');
      await type(inspector, 'Grid every', 10);
      // Following the zoom: far out, a grid that follows it thins out; one that does not stays as dense.
      for (let i = 0; i < 12; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: at(0.6, 0.6)[0], y: at(0.6, 0.6)[1], deltaX: 0, deltaY: 120 });
      await sleep(300);
      const adapting = await table();
      await flip(inspector, 'Grid follows the zoom');
      const fixed = await table();
      check('far out, a grid that does not follow the zoom is drawn otherwise', changed(adapting, fixed) > 0.002, String(changed(adapting, fixed)));
      await picture('grid-not-following');
      await flip(inspector, 'Grid follows the zoom');
      // It is offered only while the grid is drawn.
      await flip(inspector, 'Grid');
      check('whether the grid follows the zoom is not asked while there is no grid', !(await run(`return !!${FIELD(inspector, 'Grid follows the zoom')}`)));
      await flip(inspector, 'Grid');
      for (let i = 0; i < 12; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: at(0.6, 0.6)[0], y: at(0.6, 0.6)[1], deltaX: 0, deltaY: -120 });
      await sleep(300);
      // The rulers: their unit, and their zero dragged out of the corner, snapped with Shift and put
      // back with a double click.
      await run(`${FIELD(inspector, 'Rulers')}?.querySelector('.toggle')?.getAttribute('aria-checked') === 'true' || ${FIELD(inspector, 'Rulers')}?.querySelector('.toggle')?.click(); return true;`);
      await sleep(200);
      const r0 = await table();
      await choose(inspector, 'Unit of the rulers', 'in');
      const r1 = await table();
      check('the rulers count in inches once that is their unit', changed(r0, r1) > 0.0005, String(changed(r0, r1)));
      await picture('rulers-inches');
      await choose(inspector, 'Unit of the rulers', 'mm');
      const r2 = await table();
      const corner = [tx + 8, ty + 8];
      await drag(corner, [tx + 200, ty + 160]);
      const r3 = await table();
      check('the zero of the rulers is dragged out of their corner', changed(r2, r3) > 0.0005, String(changed(r2, r3)));
      await picture('rulers-origin');
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: corner[0], y: corner[1], button: 'left', buttons: 1, clickCount: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: corner[0], y: corner[1], button: 'left', buttons: 0, clickCount: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: corner[0], y: corner[1], button: 'left', buttons: 1, clickCount: 2 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: corner[0], y: corner[1], button: 'left', buttons: 0, clickCount: 2 });
      await sleep(300);
      check('and a double click in the corner puts it back', changed(r2, await table()) < 0.0002, String(changed(r2, await table())));
      // With Shift the zero goes to the nearest mark of the rulers: let go two pixels apart, it lands
      // on the same mark; without Shift, two pixels apart.
      const zeroAt = async (dx, shift) => {
        await drag(corner, [tx + 200 + dx, ty + 160 + dx], shift ? { modifiers: MODS.shift } : {});
        const there = await table();
        await press('Rulers from zero', inspector);
        return there;
      };
      check('with Shift, the zero keeps to the marks of the rulers', changed(await zeroAt(0, true), await zeroAt(2, true)) < 0.0002);
      check('without it, it goes where it is let go', changed(await zeroAt(0, false), await zeroAt(2, false)) > 0.0002);
      // The labels of lengths, at the size chosen.
      await run(`const t = ${FIELD(inspector, 'Lengths of edges')}?.querySelector('.toggle'); if (t?.getAttribute('aria-checked') !== 'true') t?.click(); return true;`);
      await sleep(200);
      const f0 = await table();
      await type(inspector, 'Size of lengths and angles', 22);
      const f1 = await table();
      check('the lengths of the edges are written larger', changed(f0, f1) > 0.0005, String(changed(f0, f1)));
      await picture('lengths-large');
      await type(inspector, 'Size of lengths and angles', 11);
      // Off again: they would hide the notch in the middle of the edge.
      await flip(inspector, 'Lengths of edges');
      // Notches: a notch is put on an edge, drawn at its length or at one size whatever the zoom.
      await key('a', 'KeyA');
      const e = at(0.3685, 0.3);
      await click(...e);
      await sleep(200);
      await press('Notch', inspector);
      const lengthField = () => run("return !!document.querySelector('.panel-right .notch-length')");
      check('a notch drawn at its real length shows its length to be typed', await lengthField());
      await key('Escape');
      await key('v', 'KeyV');
      await key('Escape');
      for (let i = 0; i < 14; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: e[0], y: e[1], deltaX: 0, deltaY: -120 });
      await sleep(300);
      const n0 = await table();
      await picture('notch-actual');
      await choose(inspector, 'Notches', 'Same size at any zoom');
      const n1 = await table();
      check('close up, a notch the same size at any zoom is drawn otherwise than at its length', changed(n0, n1) > 0.0002, String(changed(n0, n1)));
      await picture('notch-fixed');
      await key('a', 'KeyA');
      await click(...e);
      await sleep(200);
      check('and its length is not offered then', !(await lengthField()));
      await key('Escape');
      await key('v', 'KeyV');
      await key('Escape');
      for (let i = 0; i < 14; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: e[0], y: e[1], deltaX: 0, deltaY: 120 });
      await sleep(300);
      // Following the pointer to the edge: a piece taken there moves the table, unless that is off.
      // The ruler along the top says whether the table moved.
      const ruler = () => run("const c = document.querySelector('.view-table canvas'); const k = c.width / c.clientWidth; const d = c.getContext('2d').getImageData(0, 0, c.width, Math.round(18 * k)).data; const out = []; for (let i = 0; i < d.length; i += 12) out.push(d[i] + d[i + 1] + d[i + 2]); return out;");
      const held = async () => {
        const before = await ruler();
        const from = at(0.37, 0.42);
        await move(...from);
        await mouse('mousePressed', ...from);
        const edge = [tx + (await box('.view-table'))[2] - 10, from[1]];
        for (let i = 1; i <= 6; i++) await mouse('mouseMoved', from[0] + ((edge[0] - from[0]) * i) / 6, from[1]);
        for (let i = 0; i < 12; i++) await mouse('mouseMoved', edge[0] + (i % 2), edge[1]);
        await mouse('mouseReleased', ...edge);
        await sleep(200);
        const after = await ruler();
        await key('z', 'KeyZ', { modifiers: MODS.ctrl });
        await sleep(300);
        return changed(before, after);
      };
      await key('Escape');
      await flip(inspector, 'Follow the pointer to the edge');
      const still = await held();
      check('a piece taken to the edge leaves the table where it is when following is off', still < 0.0005, String(still));
      await key('Escape');
      await flip(inspector, 'Follow the pointer to the edge');
      const following = await held();
      check('and moves the table with it when it is on', following > 0.002, String(following));
      await picture('followed-to-the-edge');
      // And while a path is drawn with the pen, point by point.
      await key('Escape');
      await key('p', 'KeyP');
      const r4 = await ruler();
      await click(...at(0.6, 0.5));
      const right = [tx + (await box('.view-table'))[2] - 10, at(0.6, 0.5)[1]];
      for (let i = 0; i < 12; i++) await move(right[0] + (i % 2), right[1]);
      await sleep(200);
      check('the table follows the pen to its edge while a path is drawn', changed(r4, await ruler()) > 0.002, String(changed(r4, await ruler())));
      await key('Escape');
      await key('v', 'KeyV');
    }

    // ---- saving by itself, and the recovery ----------------------------------------------------
    if (doing('autosave')) {
      // A minute lasts a tenth of a second here, so that minutes can be waited for.
      await open('block=t-shirt&lang=en&theme=dark&layout=table&minute=100');
      const copies = async () => {
        await prefs();
        await sleep(300);
        const n = await run("return document.querySelectorAll('.prefs .copy-row').length");
        await closePrefs();
        return n;
      };
      const edit = async () => {
        await run("document.querySelector('.panel-left .list-row').click()");
        await key('ArrowRight');
        await sleep(1200);
      };
      await prefs();
      await type('.prefs', 'Every (minutes, 0: never)', 0);
      await type('.prefs', 'Copies kept', 10);
      await closePrefs();
      // Whatever was copied while the window opened is left as it is.
      const n0 = await copies();
      await edit();
      check('with saving by itself off, no copy is made', (await copies()) === n0, `${n0} -> ${await copies()}`);
      await prefs();
      await type('.prefs', 'Every (minutes, 0: never)', 2);
      await closePrefs();
      await sleep(1200);
      check('once saving by itself is on, the change not yet copied is copied', (await copies()) === n0 + 1, `${n0} -> ${await copies()}`);
      await sleep(1200);
      check('and only once, while nothing changes', (await copies()) === n0 + 1, `${n0} -> ${await copies()}`);
      await edit();
      check('every two minutes, a change is copied', (await copies()) === n0 + 2, `${n0} -> ${await copies()}`);
      await prefs();
      await type('.prefs', 'Copies kept', 2);
      await closePrefs();
      await edit();
      await edit();
      await edit();
      check('only as many copies are kept as chosen (2)', (await copies()) === 2, String(await copies()));
      await prefs();
      await picture('autosave-copies');
      await closePrefs();
      // A copy left five days ago by an earlier run: kept for a week, gone once three days is the most.
      await run("const db = await new Promise((r) => { const q = indexedDB.open('looma-autosave', 1); q.onsuccess = () => r(q.result); }); await new Promise((r) => { const t = db.transaction('copies', 'readwrite'); t.objectStore('copies').put({ id: Date.now() - 5 * 86400000, name: 'Five days old', text: '{}', run: 1, unsaved: false }); t.oncomplete = r; }); db.close(); return true;");
      const old = async () => {
        await prefs();
        await sleep(300);
        const there = await run("return [...document.querySelectorAll('.prefs .copy-row')].some((r) => r.textContent.includes('Five days old'))");
        return there;
      };
      await prefs();
      await type('.prefs', 'Copies kept', 10);
      await type('.prefs', 'For (days)', 7);
      await closePrefs();
      await edit();
      check('a copy five days old is kept for seven days', await old());
      await type('.prefs', 'For (days)', 3);
      await closePrefs();
      await edit();
      check('and goes once copies are kept for three', !(await old()));
      await closePrefs();
      // The application is left without saving: the next visit offers what was copied.
      await open('lang=en&theme=dark&layout=table', true);
      const offered = await until('the copy is offered', "return !!document.querySelector('.recover')", 5000).catch(() => false);
      check('the next visit offers the garment left without saving', offered);
      await picture('recover');
      if (offered) {
        await press('Open the copy', '.recover');
        await sleep(400);
        check('and opens it', (await run("return document.querySelectorAll('.panel-left .list-row').length")) === 4);
      }
    }

    // ---- the floor -------------------------------------------------------------------------------
    if (doing('ground')) {
      await open('block=t-shirt&lang=en&theme=dark&layout=room');
      await key('Escape');
      const floor0 = await shot('.view-room canvas');
      await type('.panel-right', 'Floor height', 40);
      await sleep(300);
      const floor1 = await shot('.view-room canvas');
      check('the floor is drawn where its height puts it', changed(floor0, floor1) > 0.01, String(changed(floor0, floor1)));
      await picture('floor-raised');
      await flip('.panel-right', 'The floor stops the cloth');
      await sleep(300);
      const floor2 = await shot('.view-room canvas');
      check('and is not drawn once it no longer stops the cloth', changed(floor1, floor2) > 0.01, String(changed(floor1, floor2)));
      await picture('floor-gone');
    }

    // ---- the wind ------------------------------------------------------------------------------
    if (doing('wind')) {
      await open('block=t-shirt&lang=en&theme=dark&layout=room');
      const room = await pane('room');
      const markers = () => run("return [...document.querySelectorAll('.view-room .wind')].map((g) => { const c = g.querySelector('.wind-body'); return { x: Number(c.getAttribute('cx')), y: Number(c.getAttribute('cy')), off: g.classList.contains('off'), ring: g.querySelector('.wind-ring') ? Number(g.querySelector('.wind-ring').getAttribute('r')) : null, name: g.querySelector('.wind-name')?.textContent }; })");
      check('there is no wind at first', (await markers()).length === 0);
      await key('k', 'KeyK', { modifiers: MODS.ctrl });
      await until('the palette opens', "return !!document.querySelector('.palette-input')");
      await send('Input.insertText', { text: 'Add wind' });
      await sleep(200);
      await key('Enter');
      await sleep(400);
      let w = await markers();
      check('"Add wind" in the palette puts a controller in the room', w.length === 1, JSON.stringify(w));
      check('and shows it in the inspector', (await run("return document.querySelector('.panel-right .panel-title')?.textContent")) === 'Wind');
      await picture('wind-added');
      // Its marker is taken to move it.
      const x0 = Number(await readout('.panel-right', 'x'));
      await drag([w[0].x + (await box('.view-room'))[0], w[0].y + (await box('.view-room'))[1]], [w[0].x + (await box('.view-room'))[0] - 80, w[0].y + (await box('.view-room'))[1]]);
      const x1 = Number(await readout('.panel-right', 'x'));
      check('the marker dragged moves the controller', Number.isFinite(x1) && Math.abs(x1 - x0) > 5, `${x0} -> ${x1}`);
      // The region it reaches, sized by its rim.
      await choose('.panel-right', 'Reaches', 'Only so far');
      // Half a metre, typed in its field, for the rim to be seen whole.
      await type('.panel-right', 'Reaches', 50, 1);
      w = await markers();
      check('bounded, the region it reaches is drawn round it', w[0]?.ring > 0, JSON.stringify(w));
      const grip = await run("const g = document.querySelector('.view-room .wind-grip'); return g ? [Number(g.getAttribute('cx')), Number(g.getAttribute('cy'))] : null;");
      const [rx, ry] = await box('.view-room');
      if (grip) await drag([rx + grip[0], ry + grip[1]], [rx + grip[0] + 60, ry + grip[1] - 60]);
      const w2 = await markers();
      check('and its rim dragged makes it reach further', w2[0]?.ring > w[0].ring + 20, `${w[0]?.ring} -> ${w2[0]?.ring}`);
      await picture('wind-reach');
      await choose('.panel-right', 'Reaches', 'The whole room');
      check('the whole room has no rim', (await markers())[0]?.ring === null);
      // Duplicated, with all it has.
      await type('.panel-right', 'Strength', 64);
      await press('Duplicate', '.panel-right');
      w = await markers();
      check('duplicated, there are two, the copy chosen', w.length === 2 && (await run("return document.querySelector('.panel-right .panel-title')?.textContent")) === 'Wind 2');
      check('the copy blows as hard', Number(await readout('.panel-right', 'Strength')) === 64, await readout('.panel-right', 'Strength'));
      await press('Delete wind', '.panel-right');
      check('and a wind is deleted', (await markers()).length === 1);

      // What the wind does to the cloth: the same garment draped still and in a wind.
      const drape = async (name) => {
        await press('Lay flat').catch(() => false);
        await key('1', 'Digit1');
        await key(' ', 'Space');
        await sleep(6000);
        await key(' ', 'Space');
        await sleep(400);
        await picture(name);
        return shot('.view-room canvas');
      };
      await run("document.querySelector('.view-room .wind-body').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0 })); window.dispatchEvent(new PointerEvent('pointerup')); return true;");
      await sleep(200);
      await flip('.panel-right', 'Blowing');
      check('a wind switched off is drawn as such', (await markers())[0]?.off === true);
      const still = await drape('drape-still');
      // Two drapes without wind are not alike to the pixel either: how unlike, to measure against.
      const noise = changed(still, await drape('drape-still-again'));
      const beyond = Math.max(3 * noise, 0.003);
      await run(`return true;`);
      await run("document.querySelector('.view-room .wind-body').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0 })); window.dispatchEvent(new PointerEvent('pointerup')); return true;");
      await sleep(200);
      await flip('.panel-right', 'Blowing');
      await choose('.panel-right', 'Way of blowing', 'One way');
      await type('.panel-right', 'Direction', 90);
      await type('.panel-right', 'Up or down', 0);
      await type('.panel-right', 'Strength', 100);
      await type('.panel-right', 'Fading', 0);
      const windy = await drape('drape-windy');
      check('a strong wind blowing one way moves the draped cloth', changed(still, windy) > beyond, `${changed(still, windy)} against ${noise}`);
      await run("document.querySelector('.view-room .wind-body').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0 })); window.dispatchEvent(new PointerEvent('pointerup')); return true;");
      await sleep(200);
      await type('.panel-right', 'Direction', 270);
      const other = await drape('drape-windy-other-way');
      check('and blowing the other way moves it otherwise', changed(windy, other) > beyond, `${changed(windy, other)} against ${noise}`);
      // Straight up, harder than gravity pulls: the garment is lifted off the shoulders.
      await run("document.querySelector('.view-room .wind-body').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0 })); window.dispatchEvent(new PointerEvent('pointerup')); return true;");
      await sleep(200);
      await type('.panel-right', 'Up or down', 90);
      const up = await drape('drape-wind-up');
      check('a wind blowing up lifts the garment', changed(still, up) > beyond, `${changed(still, up)} against ${noise}`);
    }
  } finally {
    ended = true;
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  check('nothing went wrong in the page', errors.length === 0, errors.join('\n'));
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/prefs-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
