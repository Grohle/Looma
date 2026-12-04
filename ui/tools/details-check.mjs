// The finished details in a real browser, used as a person would: edge paint traced along outlines
// on the pattern table and on the hanging cloth, picked, lengthened by an end, merged across sewn
// layers and taken off; its styles made, chosen, saved to a file and opened again; seam tape laid,
// its preset and ends changed; interlining bonded, a piece solidified and drawn double-sided from the
// inspector. Build first ("npm run build").
//
//   node tools/details-check.mjs
//
// Pictures are left in out/details-check/.

import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'details-check');
const downloads = join(out, 'files');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 10400 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || detail === '' ? '' : `: ${detail}`}`);
}

async function main() {
  rmSync(out, { recursive: true, force: true });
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
  const errors = [];
  try {
    let page;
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
    await send('Page.enable');
    await send('Runtime.enable');
    await send('DOM.enable');
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: downloads });
    await send('Emulation.setDeviceMetricsOverride', { width: 1600, height: 1000, deviceScaleFactor: 1, mobile: false });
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
    const drag = async (from, to, extra = {}, steps = 8) => {
      await move(...from, extra);
      await mouse('mousePressed', ...from, extra);
      for (let i = 1; i <= steps; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / steps, from[1] + ((to[1] - from[1]) * i) / steps, extra);
      await mouse('mouseReleased', ...to, extra);
      await sleep(80);
    };
    const click = (p, extra) => drag(p, p, extra);
    const key = async (k, code = k, extra = {}) => {
      await run('document.activeElement?.blur()');
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 && !extra.modifiers ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(80);
    };
    const box = (selector) => run(`const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    /** Clicks what has these words, or this title, inside the part named. */
    const press = async (selector, words) => {
      const done = await run(`const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((x) => (x.textContent.trim() === ${JSON.stringify(words)} || x.title === ${JSON.stringify(words)} || x.getAttribute('aria-label') === ${JSON.stringify(words)}) && !x.disabled); e?.click(); return !!e;`);
      if (!done) check(`there is "${words}" in ${selector}`, false);
      await sleep(120);
      return done;
    };
    const tool = (name) => press('.panel-left .trim-tools .chip', name);
    const count = async () => Number(await run("return [...document.querySelectorAll('.tab')].find((x) => x.querySelector('.tab-name').textContent === 'Details')?.querySelector('.count').textContent ?? -1"));
    const list = () => run("return [...document.querySelectorAll('.panel-left .list-row')].map((e) => e.textContent)");
    const title = () => run("return document.querySelector('.panel-right .panel-title')?.textContent ?? ''");
    const inspector = () => run("return document.querySelector('.panel-right .panel-body')?.innerText ?? ''");
    const fieldIn = (label) => `[...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label')?.textContent === ${JSON.stringify(label)})`;
    const value = (label) => run(`const f = ${fieldIn(label)}; return f?.querySelector('input, select')?.value ?? f?.querySelector('.readout')?.textContent ?? f?.querySelector('[aria-checked]')?.getAttribute('aria-checked') ?? null;`);
    const choice = (label) => run(`const s = ${fieldIn(label)}?.querySelector('select'); return s ? s.options[s.selectedIndex].textContent : null;`);
    const type = async (label, text) => {
      await run(`const i = ${fieldIn(label)}.querySelector('input'); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event('change'));`);
      await sleep(120);
    };
    const pick = async (label, words) => {
      await run(`const s = ${fieldIn(label)}.querySelector('select'); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === ${JSON.stringify(words)}); s.dispatchEvent(new Event('change'));`);
      await sleep(120);
    };
    const flip = async (label) => {
      await run(`${fieldIn(label)}.querySelector('.toggle').click()`);
      await sleep(150);
    };
    const mm = (text) => Number(String(text).replace(',', '.').match(/-?[\d.]+/)?.[0] ?? NaN);
    /** A sum over the pixels of a canvas: it changes when what is drawn changes. */
    const canvasSum = (selector) => run(`const c = document.querySelector(${JSON.stringify(selector)}); const p = document.createElement('canvas'); [p.width, p.height] = [c.width, c.height]; const g = p.getContext('2d'); g.drawImage(c, 0, 0); const d = g.getImageData(0, 0, p.width, p.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) n = (n * 31 + d[i] + 7 * d[i + 1] + 13 * d[i + 2]) % 1000003; return n;`);
    /** How many pixels of a canvas are of a kind of colour (a test on r, g, b). */
    const colored = (selector, test) => run(`const c = document.querySelector(${JSON.stringify(selector)}); const p = document.createElement('canvas'); [p.width, p.height] = [c.width, c.height]; const x = p.getContext('2d'); x.drawImage(c, 0, 0); const d = x.getImageData(0, 0, p.width, p.height).data; const of = (r, g, b) => ${test}; let n = 0; for (let i = 0; i < d.length; i += 4) if (of(d[i], d[i + 1], d[i + 2])) n++; return n;`);
    const RED = 'r > 140 && g < 90 && b < 90';
    /** How warm a canvas is: red over blue, summed over its pixels. */
    const warmth = (selector) => run(`const c = document.querySelector(${JSON.stringify(selector)}); const p = document.createElement('canvas'); [p.width, p.height] = [c.width, c.height]; const x = p.getContext('2d'); x.drawImage(c, 0, 0); const d = x.getImageData(0, 0, p.width, p.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) n += Math.max(0, d[i] - d[i + 2]); return n;`);
    const WARM = 'r - b > 50 && g - b > 20 && r > g';
    const table = '.view-table canvas';

    // ---- the pattern table -----------------------------------------------------------------------
    await open('lang=en&theme=dark&layout=table');
    const [tx, ty, tw, th] = await box('.view-table');
    const at = (u, v) => [tx + tw * u, ty + th * v];
    for (const [a, b] of [[at(0.2, 0.2), at(0.5, 0.7)], [at(0.6, 0.2), at(0.9, 0.7)]]) {
      await key('m', 'KeyM');
      await drag(a, b);
    }
    await key('e', 'KeyE');
    check('E takes the details tool, with its list', (await run("return document.querySelectorAll('.panel-left .trim-tools .chip').length")) === 3 && (await count()) === 0, String(await count()));
    await picture('tool');

    // Edge paint: a click paints the whole edge, a drag a stretch of it.
    await tool('Edge paint');
    const plain = await canvasSum(table);
    await click(at(0.35, 0.7));
    check('a click on an outline paints the whole edge', (await count()) === 1 && (await title()) === 'Edge paint', `${await count()} ${await title()}`);
    const whole = mm(await value('Length'));
    check('it is as long as the edge', whole > 50, String(await value('Length')));
    check('the paint is drawn on the table', (await canvasSum(table)) !== plain);
    await drag(at(0.63, 0.2), at(0.8, 0.2));
    check('a drag along an outline paints a stretch of it', (await count()) === 2 && mm(await value('Length')) < whole * 0.9, `${await count()} ${await value('Length')}`);
    check('new paint takes the style in use', (await choice('Edge paint style')) === 'Default edge paint', String(await choice('Edge paint style')));
    // Its properties.
    await type('Paint thickness', '3');
    await type('Roundness', '20');
    check('its thickness and roundness are set in the inspector', Number(await value('Paint thickness')) === 3 && Number(await value('Roundness')) === 20, `${await value('Paint thickness')} ${await value('Roundness')}`);
    await type('Name', 'Strap edge');
    check('and its name', (await list()).some((n) => n.startsWith('Strap edge')), (await list()).join(' | '));
    await picture('painted');

    // Edit: a click picks a paint, its end is dragged along the outline, Delete takes it off.
    await tool('Select');
    await click(at(0.95, 0.95));
    await click(at(0.35, 0.7));
    check('a click on paint picks it', (await title()) === 'Edge paint' && mm(await value('Length')) === whole, `${await title()} ${await value('Length')}`);
    const end = at(0.2, 0.7);
    await drag(end, at(0.3, 0.7), {}, 10);
    const shorter = mm(await value('Length'));
    check('dragging its end along the outline shortens it', shorter < whole * 0.8 && shorter > whole * 0.5, `${whole} -> ${await value('Length')}`);
    await picture('shortened');
    await key('z', 'KeyZ', { modifiers: 2 });
    check('one undo takes the whole drag back', mm(await value('Length')) === whole, String(await value('Length')));
    await key('Delete', 'Delete');
    check('Delete takes the picked paint off', (await count()) === 1, String(await count()));

    // Styles: one made, given a colour and a material, chosen for new paint, saved and opened again.
    await run("[...document.querySelectorAll('.panel-left .list-head')].find((e) => e.textContent.startsWith('Edge paint styles')).querySelector('[aria-label=\"New style\"], [title=\"New style\"]').click()");
    await sleep(150);
    check('a new style is made', (await title()) === 'Edge paint styles' && (await list()).some((n) => n.startsWith('Edge Paint 1')), (await list()).join(' | '));
    await run(`const i = ${fieldIn('Colour')}?.querySelector('input') ?? ${fieldIn('Color')}.querySelector('input'); i.value = '#c03020'; i.dispatchEvent(new Event('input'));`);
    await sleep(150);
    await pick('Material', 'Gloss');
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Edge Paint 1')).click()");
    await sleep(150);
    check('a style clicked in the list is the one for new paint', (await list()).some((n) => n.startsWith('Edge Paint 1') && n.endsWith('for new paint')), (await list()).join(' | '));
    await tool('Edge paint');
    const red = await colored(table, RED);
    await click(at(0.5, 0.45));
    check('new paint is made in it, and drawn in its colour', (await choice('Edge paint style')) === 'Edge Paint 1' && (await colored(table, RED)) > red + 50, `${await choice('Edge paint style')} ${red} ${await colored(table, RED)}`);
    await picture('style');
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Edge Paint 1')).click()");
    await sleep(150);
    await press('.panel-right button', 'Save…');
    await sleep(600);
    const saved = readdirSync(downloads).find((n) => n.endsWith('.looma'));
    check('a style is saved to a file of its own', !!saved && /looma-paint-style/.test(readFileSync(join(downloads, saved), 'utf8')), readdirSync(downloads).join(' '));
    if (saved) {
      chosen = join(downloads, saved);
      const styles = (await list()).length;
      await run("[...document.querySelectorAll('.panel-left .list-head')].find((e) => e.textContent.startsWith('Edge paint styles')).querySelector('[aria-label=\"Open a style from a file\"], [title=\"Open a style from a file\"]').click()");
      await sleep(600);
      check('and opened again as another style', (await list()).length === styles + 1 && (await run(`return ${fieldIn('Material')}.querySelector('select').value`)) !== null && (await choice('Material')) === 'Gloss', `${(await list()).length} ${await choice('Material')}`);
    }

    // Merge: the paint of two edges that are sewn together reads as one painted edge.
    await key('s', 'KeyS');
    await click(at(0.5, 0.45));
    await click(at(0.6, 0.45));
    await key('e', 'KeyE');
    await tool('Edge paint');
    await click(at(0.6, 0.45));
    await tool('Select');
    await click(at(0.95, 0.95));
    await click(at(0.5, 0.45));
    await click(at(0.6, 0.45), { modifiers: 8 });
    check('Shift picks a second paint', (await title()) === 'Edge paint' && /2 chosen/i.test(await inspector()), (await inspector()).slice(0, 80));
    await press('.panel-right button', 'Merge');
    check('two paints on a sewn edge are merged', (await list()).filter((n) => n.includes('Sewn into one edge')).length === 2, (await list()).join(' | '));
    await picture('merged');
    await press('.panel-right button', 'Unmerge');
    check('and unmerged', !(await list()).some((n) => n.includes('Sewn into one edge')), (await list()).join(' | '));

    // Seam taping: laid by a click, drawn in orange, its preset and its ends changed.
    await tool('Seam tape');
    const orange = await colored(table, WARM);
    await drag(at(0.6, 0.35), at(0.6, 0.55));
    check('a drag along an edge lays a tape on that stretch', (await title()) === 'Seam tape', await title());
    check('the tape is drawn in orange on the table', (await colored(table, WARM)) > orange + 100, `${orange} ${await colored(table, WARM)}`);
    const laid = mm(await value('Length'));
    await pick('Tape preset', 'Heavy');
    check('a preset sets its width', Number(await value('Width')) === 25, String(await value('Width')));
    await press('.panel-right .seg button', 'To outline');
    await sleep(150);
    check('extended to the outline at its start, it is longer', mm(await value('Length')) > laid + 10, `${laid} -> ${await value('Length')}`);
    await picture('tape');

    // Bond, solidify and double-sided, from the inspector of a piece.
    await key('v', 'KeyV');
    await click(at(0.35, 0.45));
    check('a piece is picked', (await run("return [...document.querySelectorAll('.panel-right .section-head')].map((e) => e.textContent)")).includes('Bonded interlining'));
    const unbonded = await warmth(table);
    await flip('Whole piece');
    check('interlining is bonded onto the whole piece, the common fusible first', (await choice('Interlining')) === 'Common fusible' && Number(await value('Weight')) === 47, `${await choice('Interlining')} ${await value('Weight')}`);
    await pick('Interlining', 'Undercollar');
    check('a preset gives its weight and resistances', Number(await value('Weight')) === 180 && Number(await value('Bending resistance')) === 90, `${await value('Weight')} ${await value('Bending resistance')}`);
    await type('Stretch resistance', '30');
    check('a value of its own makes it custom', (await choice('Interlining')) === 'Custom' && Number(await value('Stretch resistance')) === 30, `${await choice('Interlining')}`);
    check('what is bonded is washed over in orange-brown on the table', (await warmth(table)) > unbonded * 1.5, `${unbonded} -> ${await warmth(table)}`);
    check('the bond is in the details list', (await list()).some((n) => n.startsWith('Bonded interlining')), (await list()).join(' | '));
    await picture('bonded');
    await flip('Solidify');
    await type('Strength', '80');
    check('a piece is solidified, with its strength', (await value('Solidify')) === 'true' && Number(await value('Strength')) === 80);
    await flip('Double-sided edge');
    check('and drawn double-sided', (await value('Double-sided edge')) === 'true');
    await picture('piece');

    // ---- the fitting room ---------------------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=both&settle=1');
    await until('it is draped', "return document.querySelector('#app')?.dataset.settled === '1'", 120_000);
    await key('1', 'Digit1');
    await key('e', 'KeyE');
    await tool('Edge paint');
    const [rx, ry, rw, rh] = await box('.view-room');
    const room = (u, v) => [rx + rw * u, ry + rh * v];
    /** A close look at a place of the window, three times as large. */
    const closeUp = async (name, [x, y], size = 160) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png', clip: { x: x - size / 2, y: y - size / 2, width: size, height: size, scale: 3 } })).data, 'base64'));
    const shirt = await canvasSum('.view-room canvas');
    // Down the front of the shirt until a click lands near an edge: its hem.
    let spot = null;
    for (let v = 0.45; v <= 0.65 && (await count()) === 0; v += 0.01) {
      spot = room(0.47, v);
      await click(spot);
    }
    check('a click near an edge of the hanging cloth paints it', (await count()) === 1 && (await title()) === 'Edge paint', `${await count()} ${await title()}`);
    await sleep(300);
    check('the bead is drawn on the cloth in the room', (await canvasSum('.view-room canvas')) !== shirt);
    await picture('room-paint');
    await closeUp('room-paint-close', spot);
    await type('Paint thickness', '8');
    await pick('Edge paint style', 'Default edge paint');
    await sleep(300);
    const thin = await canvasSum('.view-room canvas');
    await closeUp('room-paint-thick', spot);
    check('a thicker bead is drawn thicker', thin !== shirt);
    await type('Roundness', '0');
    await sleep(300);
    check('a square bead is drawn otherwise than a round one', (await canvasSum('.view-room canvas')) !== thin);
    await closeUp('room-paint-square', spot);
    // Picked on the cloth with the edit tool, after something else was.
    await tool('Select');
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Default edge paint')).click()");
    await sleep(150);
    check('the style is picked from the list', (await title()) === 'Edge paint styles', await title());
    await click(spot);
    check('paint is picked on the hanging cloth', (await title()) === 'Edge paint', await title());
    await tool('Seam tape');
    const before = await count();
    await click(spot);
    check('a tape is laid on the hanging cloth too', (await count()) === before + 1 && (await title()) === 'Seam tape', `${await count()} ${await title()}`);
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Default edge paint')).click()");
    await sleep(150);
    await click(spot);
    check('and a click on it with the tape in hand picks it rather than lay another', (await count()) === before + 1 && (await title()) === 'Seam tape', `${await count()} ${await title()}`);
    // Seen with the thickness of its fabric: the double-sided edge.
    await press('.view-room button', 'Display');
    const thick = await run(`const s = [...document.querySelectorAll('.room-card .field')].find((f) => f.querySelector('.field-label')?.textContent === 'Garment')?.querySelector('select'); if (!s) return false; s.selectedIndex = [...s.options].findIndex((o) => o.textContent === 'Fabrics with thickness'); s.dispatchEvent(new Event('change')); return true;`);
    check('the cloth is shown with its thickness', thick);
    await sleep(300);
    await press('.view-room button', 'Display');
    // Close to the hem, where the thickness of the cloth can be seen.
    for (let i = 0; i < 24; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: spot[0], y: spot[1], deltaX: 0, deltaY: -120 });
    await sleep(400);
    await picture('room-close');
    await run("[...document.querySelectorAll('.tab')].find((b) => b.textContent.startsWith('Pieces')).click()");
    await sleep(150);
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((r) => r.textContent.startsWith('Front'))?.click()");
    await sleep(300);
    const single = await canvasSum('.view-room canvas');
    await closeUp('room-single-edge', spot, 80);
    await flip('Double-sided edge');
    await sleep(300);
    check('a double-sided edge changes how the thick cloth is drawn', (await canvasSum('.view-room canvas')) !== single);
    await closeUp('room-double-sided', spot, 80);
    check('nothing went wrong in the page', errors.length === 0, errors.join(' | '));
  } finally {
    ended = true;
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/details-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
