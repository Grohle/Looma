// Notches, seam allowances, pattern symbols and annotations on the pattern table, used as a person
// would: a rectangle drawn, a notch put on an edge and dragged, an allowance given a square corner,
// a symbol put on an edge, and a note written, picked, moved and copied. Build first
// ("npm run build").
//
//   node tools/pattern-info-check.mjs
//
// Pictures are left in out/pattern-info-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'pattern-info-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9400 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

async function main() {
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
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
    await send('Runtime.enable');
    await send('Page.enable');
    await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      await sleep(400);
    };
    const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra });
    const move = (x, y, extra = {}) => send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, ...extra });
    const drag = async (from, to, steps = 8) => {
      await move(...from);
      await mouse('mousePressed', ...from);
      for (let i = 1; i <= steps; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / steps, from[1] + ((to[1] - from[1]) * i) / steps);
      await mouse('mouseReleased', ...to);
      await sleep(180);
    };
    const click = (x, y) => drag([x, y], [x, y], 1);
    const key = async (k, code = k) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 ? { text: k } : {}) });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code });
      await sleep(120);
    };
    const box = (selector) => run(`const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const title = () => run("return document.querySelector('.panel-right .panel-title')?.textContent ?? ''");
    const fieldIn = (label) => `[...document.querySelectorAll('.panel-right .field')].find((f) => f.querySelector('.field-label')?.textContent === ${JSON.stringify(label)})`;
    const fieldValue = (label) => run(`const f = ${fieldIn(label)}; const i = f?.querySelector('input, select'); return i ? i.value : null;`);
    const setField = (label, value) => run(`const f = ${fieldIn(label)}; const i = f?.querySelector('input, select'); if (!i) return false; i.value = ${JSON.stringify(value)}; i.dispatchEvent(new Event(i.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true })); if (i.tagName === 'INPUT') i.dispatchEvent(new Event('change', { bubbles: true })); return true;`);
    const press = async (words, inside = '.panel-right') => {
      const done = await run(`const b = [...document.querySelectorAll(${JSON.stringify(`${inside} button`)})].find((b) => (b.textContent.trim() === ${JSON.stringify(words)} || b.title === ${JSON.stringify(words)} || b.getAttribute('aria-label') === ${JSON.stringify(words)}) && !b.disabled); b?.click(); return !!b;`);
      if (!done) check(`there is a button "${words}"`, false);
      await sleep(220);
    };
    const tableSum = () => run("const c = document.querySelector('.view-table canvas'); const p = document.createElement('canvas'); [p.width, p.height] = [c.width, c.height]; const g = p.getContext('2d'); g.drawImage(c, 0, 0); const d = g.getImageData(0, 0, p.width, p.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) n = (n * 31 + d[i]) % 1000003; return n;");

    await open('lang=en&theme=dark&layout=table');
    const [x, y, w, h] = await box('.view-table canvas');
    const at = (u, v) => [x + w * u, y + h * v];

    // ---- a piece, a notch, and a notch dragged ------------------------------------------------
    await key('m', 'KeyM');
    await drag(at(0.3, 0.3), at(0.6, 0.6));
    await key('v', 'KeyV');
    await click(...at(0.45, 0.45));
    check('a rectangle drawn on the table is selected', /Rectangle/.test(await title()), await title());
    await key('u', 'KeyU');
    await click(...at(0.3, 0.45));
    check('the notch tool puts a notch on the edge and picks it', (await title()) === 'Notch', await title());
    check('the inspector has the notch shape', (await fieldValue('Shape')) === 'Slit', String(await fieldValue('Shape')));
    check('the inspector has the corner direction', (await fieldValue('Direction at a corner')) === 'Midway', String(await fieldValue('Direction at a corner')));
    check('the inspector has the place in the allowance', (await fieldValue('Place in the allowance')) === 'At the point', String(await fieldValue('Place in the allowance')));
    await picture('notch-picked');
    const place = await fieldValue('Place on the edge');
    await drag(at(0.3, 0.45), at(0.3, 0.38));
    const moved = await fieldValue('Place on the edge');
    check('a notch is dragged along its edge', moved !== place && Number(moved) < Number(place), `${place} -> ${moved}`);
    await picture('notch-moved');
    await run(`const f = ${fieldIn('Other side')}; f?.querySelector('.toggle')?.click(); return true;`);
    await setField('Shape', 'T');
    check('a notch takes its shape from the inspector', (await fieldValue('Shape')) === 'T', String(await fieldValue('Shape')));
    await picture('notch-changed');

    // ---- a seam allowance with a square corner -----------------------------------------------
    await key('v', 'KeyV');
    await click(...at(0.45, 0.45));
    await setField('Seam allowance', '1');
    await sleep(300);
    await key('c', 'KeyC');
    await click(...at(0.3, 0.45));
    check('the allowance tool picks the edge it gave an allowance to', (await title()) === 'Edge', await title());
    check('the inspector has the allowance corner', (await fieldValue('Allowance corner')) === 'Extended', String(await fieldValue('Allowance corner')));
    await picture('allowance-extended');
    const beforeSquare = await tableSum();
    await setField('Allowance corner', 'Square');
    await sleep(300);
    await picture('allowance-square');
    check('a square corner changes what is drawn', (await tableSum()) !== beforeSquare);
    // Picking the piece again and the edge again shows what the engine kept.
    await key('v', 'KeyV');
    await click(...at(0.45, 0.45));
    await key('c', 'KeyC');
    await click(...at(0.3, 0.45));
    const kept = await fieldValue('Allowance corner');
    check('a square corner is kept on the edge', kept === 'Square', String(kept));
    await setField('Allowance corner', 'Extended');
    await sleep(200);


    // ---- a production symbol ----------------------------------------------------------------
    await key('y', 'KeyY');
    await click(...at(0.45, 0.3));
    check('the symbol tool puts a production symbol on an edge', (await title()) === 'Pattern symbol', await title());
    check('a new symbol is a place on fold', (await fieldValue('Symbol')) === 'Place on fold', String(await fieldValue('Symbol')));
    await setField('Symbol', 'Straight grain');
    await sleep(200);
    check('the inspector changes the symbol', (await fieldValue('Symbol')) === 'Straight grain', String(await fieldValue('Symbol')));
    await picture('symbol');

    // ---- an annotation written, picked, moved and copied ------------------------------------
    await key('v', 'KeyV');
    await click(...at(0.45, 0.45));
    const wrote = await run("const i = document.querySelector('.panel-right input[placeholder=\"Written on the piece\"]'); if (!i) return false; i.value = 'Cut two'; i.dispatchEvent(new Event('change', { bubbles: true })); return true;");
    check('a note is written on the piece from the inspector', wrote);
    await sleep(250);
    await key('o', 'KeyO');
    await click(...at(0.45, 0.45));
    check('the annotation tool picks the note', (await title()) === 'Annotation', await title());
    check('the picked note keeps its words', (await fieldValue('Text')) === 'Cut two', String(await fieldValue('Text')));
    const where = await fieldValue('Place');
    await drag(at(0.45, 0.45), at(0.5, 0.52));
    check('the annotation is dragged on the table', (await fieldValue('Text')) === 'Cut two');
    const movedTo = await run(`const f = ${fieldIn('Place')}; return [...f.querySelectorAll('input')].map((i) => i.value).join(',');`);
    check('the note moved to another place', movedTo !== where, `${where} -> ${movedTo}`);
    await picture('note-moved');
    const beforeCopy = await tableSum();
    await press('Make a copy');
    const afterCopy = await tableSum();
    check('a copy of the note is drawn', afterCopy !== beforeCopy, `${beforeCopy} -> ${afterCopy}`);
    await picture('note-copied');
  } finally {
    ended = true;
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  check('nothing went wrong in the page', errors.length === 0, errors.join('\n'));
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/pattern-info-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
