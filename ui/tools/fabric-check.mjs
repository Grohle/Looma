// Fabrics, textures and graphics in a real browser, used as a person would: builds nothing (run
// "npm run build" first) and needs the Chrome that is installed.
//
//   node tools/fabric-check.mjs
//
// A shirt is dressed in a tartan chosen from a file, its design moved, scaled and turned on the table and
// in the fitting room, a graphic placed, moved, resized, cropped and copied, materials changed, a fabric
// saved and opened. Pictures are left in out/fabric-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { arrow, lace, png, tartan } from './patterns.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'fabric-check');
const PORT = 9900 + (process.pid % 90);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || detail === '' ? '' : `: ${detail}`}`);
}

async function main() {
  rmSync(out, { recursive: true, force: true });
  mkdirSync(join(out, 'saved'), { recursive: true });
  const files = { 'tartan_COL.png': tartan(), 'tartan_ROUGH.png': png(60, 60, (x, y) => [90 + ((x + y) % 60) * 2, 90 + ((x + y) % 60) * 2, 90 + ((x + y) % 60) * 2, 255]), 'arrow.png': arrow(), 'lace.png': lace(), 'broken.png': tartan().subarray(0, 400) };
  for (const [name, data] of Object.entries(files)) writeFileSync(join(out, name), data);
  const server = await serve(join(ui, 'dist'));
  const base = `http://127.0.0.1:${server.address().port}/`;
  const profile = join(out, 'profile');
  const chrome = spawn(findChrome(), ['--headless=new', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`, '--no-first-run', 'about:blank'], { stdio: 'ignore' });
  try {
    let page;
    for (let i = 0; i < 100 && !page; i++) {
      page = await connect(PORT).catch(() => null);
      if (!page) await sleep(100);
    }
    const { send, run, until, on } = page;
    const errors = [];
    let next = [];
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails.exception?.description ?? e.exceptionDetails.text));
    on('Page.fileChooserOpened', (e) => void send('DOM.setFileInputFiles', { files: next.map((n) => join(out, n)), backendNodeId: e.backendNodeId }).catch((error) => console.log(`the chooser went before its files: ${error.message}`)));
    await send('Page.enable');
    await send('Runtime.enable');
    await send('DOM.enable');
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    // Saving goes to the browser's downloads: what is written is kept here instead.
    await send('Page.addScriptToEvaluateOnNewDocument', { source: 'window.kept = []; delete window.showSaveFilePicker; const make = URL.createObjectURL.bind(URL); URL.createObjectURL = (b) => { window.kept.push(b); return make(b); };' });
    await send('Emulation.setDeviceMetricsOverride', { width: 1600, height: 1000, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      await sleep(300);
    };
    const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra });
    const drag = async (from, to, extra) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: from[0], y: from[1], ...extra });
      await mouse('mousePressed', ...from, extra);
      for (let i = 1; i <= 6; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / 6, from[1] + ((to[1] - from[1]) * i) / 6, extra);
      await mouse('mouseReleased', ...to, extra);
      await sleep(80);
    };
    const click = (p, extra) => drag(p, p, extra);
    const key = async (k, code = k, extra = {}) => {
      await run('document.activeElement?.blur()');
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(80);
    };
    const box = (selector) => run(`const r = document.querySelector('${selector}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const press = async (selector, text) => {
      const done = await run(`const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((x) => (x.textContent.trim() || x.getAttribute('aria-label')) === ${JSON.stringify(text)}); e?.click(); return !!e;`);
      if (!done) throw new Error(`there is no "${text}" in ${selector}: ${await run(`return [...document.querySelectorAll(${JSON.stringify(selector)})].map((e) => e.textContent || e.getAttribute('aria-label')).join(' | ')`)}`);
      await sleep(120);
    };
    const label = (text) => `[...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === ${JSON.stringify(text)})`;
    const value = (text) => run(`const f = ${label(text)}; const s = f?.querySelector('select'); return s ? s.selectedOptions[0]?.textContent : (f?.querySelector('input')?.value ?? f?.querySelector('[aria-checked]')?.getAttribute('aria-checked') ?? f?.textContent);`);
    const type = async (text, v) => {
      await run(`const i = ${label(text)}.querySelector('input'); i.value = ${JSON.stringify(v)}; i.dispatchEvent(new Event(i.type === 'color' ? 'input' : 'change'));`);
      await sleep(120);
    };
    const pick = async (text, option) => {
      await run(`const s = ${label(text)}.querySelector('select'); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === ${JSON.stringify(option)}); s.dispatchEvent(new Event('change'));`);
      await sleep(150);
    };
    const flip = async (text) => {
      await run(`${label(text)}.querySelector('[role=switch]').click()`);
      await sleep(120);
    };
    /** What a canvas shows at a place of the page, as the mean of a small square. */
    const color = async ([x, y]) => {
      const shot = (await send('Page.captureScreenshot', { format: 'png', clip: { x: x - 4, y: y - 4, width: 8, height: 8, scale: 1 } })).data;
      return run(`const i = new Image(); i.src = 'data:image/png;base64,${shot}'; await i.decode(); const c = document.createElement('canvas'); c.width = c.height = 8; const g = c.getContext('2d'); g.drawImage(i, 0, 0); const d = g.getImageData(0, 0, 8, 8).data; const m = [0, 0, 0]; for (let k = 0; k < 64; k++) for (let j = 0; j < 3; j++) m[j] += d[k * 4 + j] / 64; return m.map(Math.round);`);
    };
    const shown = (view) => run(`const c = document.querySelector('.view-${view} canvas'); return c.toDataURL().length + ':' + c.toDataURL().slice(-400);`);
    const inspector = () => run("return document.querySelector('.panel-right .panel-body').innerText");

    await open('block=t-shirt&lang=en&theme=dark&layout=both&settle=1&drape=1');
    await until('it is draped', "return document.querySelector('#app')?.dataset.settled === '1'", 120_000);
    const before = [await shown('table'), await shown('room')];

    // ---- pictures on a fabric
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .list-row .row-name', 'Cotton');
    next = ['broken.png'];
    await run(`${label('Colour')}; [...document.querySelectorAll('.panel-right .map-field .icon-btn')].find((b) => b.title === 'Choose pictures').click()`);
    await sleep(400);
    check('a damaged picture is refused with the reason', /PNG.*(early|damaged)/.test(await run("return document.querySelector('.toast')?.textContent ?? ''")), await run("return document.querySelector('.toast')?.textContent ?? ''"));
    next = ['tartan_COL.png', 'tartan_ROUGH.png'];
    await run("[...document.querySelectorAll('.panel-right .map-field .icon-btn')].find((b) => b.title === 'Choose pictures').click()");
    await sleep(700);
    const after = [await shown('table'), await shown('room')];
    check('two files chosen together find their places by name', /tartan_ROUGH/.test(await value('Roughness')) && /tartan_COL/.test(await run("return [...document.querySelectorAll('.panel-right .map-field select')][0].selectedOptions[0].textContent")));
    check('the table and the fitting room show it', before[0] !== after[0] && before[1] !== after[1]);
    check('it is as large as its file says: 60 mm', Math.abs(Number(await value('Width')) - 6) < 0.05, await value('Width'));
    await picture('tartan');
    await type('Width', '12');
    check('its height follows its width', Math.abs(Number(await value('Height')) - 12) < 0.05, await value('Height'));
    check('and can be given as a share of the file’s', Math.abs(Number(await value('Width of the file’s')) - 200) < 0.5, await value('Width of the file’s'));
    await type('Angle', '30');
    const turned = await shown('room');
    check('turning it is seen in the fitting room', turned !== after[1]);
    await type('Angle', '0');
    await type('Width', '6');

    // ---- by hand on the table
    const [tx, ty, tw, th] = await box('.view-table');
    await key('t', 'KeyT');
    // The front is the first piece from the left.
    const front = await run("const c = document.querySelector('.view-table canvas'); return [c.clientWidth * 0.26, c.clientHeight * 0.5];").then((p) => [tx + p[0], ty + p[1]]);
    await click(front);
    check('a click with the tool selects the piece', /Fabric on the piece/i.test(await inspector()));
    check('the gizmo is out in both views', (await run("return [...document.querySelectorAll('.art-gizmo')].filter((e) => !e.hidden).length")) === 2);
    const whole = await shown('table');
    const x = await value('Across the fabric');
    await drag(front, [front[0] + 12, front[1]]);
    check('dragging slides the design on that piece', x !== (await value('Across the fabric')) && whole !== (await shown('table')), `${x} ${await value('Across the fabric')}`);
    await key('z', 'KeyZ', { modifiers: 2 });
    check('one undo takes the whole drag back', x === (await value('Across the fabric')), `${x} ${await value('Across the fabric')}`);
    const handle = (view, name) => run(`const r = document.querySelector('.view-${view} .gizmo-${name} .gizmo-reach').getBoundingClientRect(); const s = document.querySelector('.view-${view} .art-gizmo svg').getBoundingClientRect(); return ${name === 'turn' || name === 'grain' ? `[s.left + s.width / 2 + 27, s.top + s.height / 2 ${name === 'turn' ? '-' : '+'} 27]` : "[(r.left + r.right) / 2, (r.top + r.bottom) / 2]"};`);
    const read = () => run("return document.querySelector('.view-table .gizmo-read').textContent");
    const first = await read();
    let h = await handle('table', 'both');
    await drag(h, [h[0] + 20, h[1] - 20]);
    check('the diagonal arrow scales it both ways', /^(\d+\.\d) × \1 mm/.test(await read()) && first !== (await read()), `${first} / ${await read()}`);
    h = await handle('table', 'width');
    await drag(h, [h[0] + 20, h[1]]);
    check('the flat arrow only its width', !/^(\d+\.\d) × \1 mm/.test(await read()), await read());
    h = await handle('room', 'turn');
    await drag(h, [h[0] - 25, h[1] - 14], { modifiers: 8 });
    check('the arc turns it, in steps of 45° with Shift', / 45°| 90°/.test(await read()), await read());
    h = await handle('table', 'grain');
    await drag(h, [h[0] - 20, h[1] + 12]);
    check('the lower arc turns the grain of the piece', Math.abs(Number(await value('Grain'))) > 5 || Math.abs(Number(await run(`return ${label('Grain')}?.querySelector('input').value ?? 0`))) > 5, await value('Grain'));
    h = await handle('table', 'turn');
    await mouse('mousePressed', ...h, { button: 'right', buttons: 2 });
    await mouse('mouseReleased', ...h, { button: 'right', buttons: 0 });
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: h[0], y: h[1] });
    await sleep(100);
    await run("const i = document.querySelector('.art-ask input'); i.value = '10'; i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));");
    await sleep(100);
    check('the right button asks for the number', / 10°/.test(await read()), await read());
    await picture('gizmo');
    await press('.panel-right .btn', 'Grain to Y');
    check('the grain is lined up with the table', Math.abs(Number(await run(`return ${label('Grain')}.querySelector('input').value`))) < 0.05);

    // ---- in the fitting room
    await key('1', 'Digit1');
    await sleep(200);
    const [rx, ry, rw, rh] = await box('.view-room');
    const room = (u, v) => [rx + rw * u, ry + rh * v];
    await click(room(0.5, 0.4));
    const piece = await run("return document.querySelector('.panel-right .panel-title').textContent");
    const slid = await value('Across the fabric');
    await drag(room(0.5, 0.4), room(0.54, 0.42));
    check('the design is slid on the garment too', slid !== (await value('Across the fabric')), `${piece}: ${slid} ${await value('Across the fabric')}`);

    // ---- graphics
    await key('j', 'KeyJ');
    next = ['arrow.png'];
    await press('.help-card .chip', 'Add graphic…');
    await sleep(500);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: front[0], y: front[1] });
    await sleep(80);
    await picture('guides');
    await click(front);
    await until('the Add graphic window asks', "return !!document.querySelector('.add-graphic-window')");
    check('on the table the Add graphic window asks its size and its distances to the outline', (await run("return [...document.querySelectorAll('.add-graphic-window .field-label')].map((e) => e.textContent).join('|')")).includes('To the outline on the left'));
    await press('.add-graphic-window .btn', 'OK');
    await sleep(200);
    check('a click puts the graphic on the piece', /PLACE AND SIZE/i.test(await inspector()), (await inspector()).slice(0, 200));
    await type('Width', '14');
    const at = await value('X');
    await drag(front, [front[0] + 14, front[1] - 10]);
    check('it is moved by dragging it', at !== (await value('X')), `${at} ${await value('X')}`);
    const spot = [front[0] + 14, front[1] - 10];
    const corner = await run("const s = window.devicePixelRatio; return s;");
    check('one picture element a pixel', corner === 1);
    // How many pixels a centimetre is: read from the move just made.
    const perCm = 14 / (Number(await value('X')) - Number(at));
    const half = (14 * perCm) / 2;
    const w = Number(await value('Width'));
    await drag([spot[0] + half, spot[1] + half], [spot[0] + half + 8, spot[1] + half + 8]);
    check('its corner resizes it', Number(await value('Width')) > w + 0.5, `${w} ${await value('Width')}`);
    await key('z', 'KeyZ', { modifiers: 2 });
    await drag([spot[0], spot[1] - half - 24], [spot[0] + 40, spot[1] - 20]);
    check('the circle turns it', Math.abs(Number(await value('Angle'))) > 20, await value('Angle'));
    await key('z', 'KeyZ', { modifiers: 2 });
    await press('.help-card .chip', 'Distances');
    check('the distances to the outline are shown', /^\d/.test(await value('Left')));
    await type('Left', '10');
    check('and typed', Math.abs(Number(await value('Left')) - 10) < 0.06, await value('Left'));
    await picture('distances');
    await press('.help-card .chip', 'Crop');
    await type('X', '0');
    await type('Y', '0');
    await sleep(100);
    await flip('Cropped');
    await type('Left', '25');
    const left = await run("return [...document.querySelectorAll('.panel-right .field')].filter((e) => e.querySelector('.field-label').textContent === 'Left').map((e) => e.querySelector('input').value).join(' ')");
    check('the crop is on', (await value('Cropped')) === 'true', left);
    await key('Escape', 'Escape');
    await flip('Over the seams');
    check('it can go over seams', (await value('Over the seams')) === 'true');
    await key('c', 'KeyC', { modifiers: 2 });
    const back = [tx + tw * 0.55, front[1]];
    await click(back);
    check('a copy is put on another piece', /Back/.test(await inspector()), (await inspector()).slice(0, 80));
    // In the fitting room: the size only, and the place where the garment was clicked.
    const graphicsNow = await run("return Number([...document.querySelectorAll('.panel-left .tab')].find((x) => x.querySelector('.tab-name').textContent === 'Graphics').querySelector('.count').textContent)");
    next = ['arrow.png'];
    await press('.help-card .chip', 'Add graphic…');
    await sleep(500);
    await click(room(0.5, 0.42));
    await until('the Add graphic window asks in the fitting room', "return !!document.querySelector('.add-graphic-window')");
    check('in the fitting room it asks the size only', !(await run("return document.querySelector('.add-graphic-window').textContent")).includes('To the outline'));
    await run("const f = [...document.querySelectorAll('.add-graphic-window .field')].find((e) => e.querySelector('.field-label').textContent === 'Width'); const i = f.querySelector('input'); i.value = '3'; i.dispatchEvent(new Event('change'));");
    await sleep(100);
    await press('.add-graphic-window .btn', 'OK');
    await sleep(300);
    check('and the graphic is on the garment, as large as asked', (await run("return Number([...document.querySelectorAll('.panel-left .tab')].find((x) => x.querySelector('.tab-name').textContent === 'Graphics').querySelector('.count').textContent)")) === graphicsNow + 1 && Math.abs(Number(await value('Width')) - 3) < 0.05, await value('Width'));
    await press('.panel-left .tab', 'Graphics3');
    check('the list has the style and both', (await run("return document.querySelectorAll('.panel-left .list-row').length")) >= 3);
    await picture('graphics');
    await click(room(0.5, 0.38));
    await key('Escape', 'Escape');

    // ---- materials
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .list-row .row-name', 'Cotton');
    const looks = new Set();
    for (const kind of ['Silk or satin', 'Velvet', 'Leather', 'Metal', 'Glass', 'Glitter', 'Iridescent', 'Cartoon', 'Cotton (matte)']) {
      await pick('Kind', kind);
      await sleep(150);
      looks.add(await shown('room'));
    }
    check('nine kinds of material, nine different garments', looks.size === 9, looks.size);
    next = ['lace.png'];
    await run("[...document.querySelectorAll('.panel-right .map-field .icon-btn')].find((b) => b.title === 'Choose pictures').click()");
    await sleep(600);
    await picture('lace');
    const skin = await color(room(0.5, 0.4));
    check('through lace the skin is seen', skin.every((v) => v > 60), skin.join(' '));
    await press('.panel-right .seg button', 'Back');
    await flip('Its own look');
    check('the back has a look of its own', (await value('Its own look')) === 'true');
    await press('.panel-right .seg button', 'Front');
    next = ['arrow.png'];
    await press('.panel-right .btn', 'Add print…');
    await sleep(600);
    await pick('Repeats in', 'Half drop');
    await type('Space across', '4');
    check('a print is over the whole fabric', (await value('Repeats in')) === 'Half drop');
    await sleep(200);
    await picture('print');

    // ---- the library
    await press('.panel-left .list-row .row-name', 'Cotton');
    await type('Item number', 'A-12');
    await press('.panel-right .btn', 'Duplicate');
    check('a duplicate is in the list', (await run("return document.querySelectorAll('.panel-left .fabric-row').length")) === 2);
    await run("const i = document.querySelector('.panel-left input[type=search]'); i.value = 'a-12'; i.dispatchEvent(new Event('change'));");
    await sleep(100);
    check('searching looks at what is written about them', (await run("return document.querySelectorAll('.panel-left .fabric-row').length")) === 2);
    await run("const i = document.querySelector('.panel-left input[type=search]'); i.value = ''; i.dispatchEvent(new Event('change'));");
    await press('.panel-left .btn', 'New folder');
    check('folders', (await run("return document.querySelectorAll('.panel-left .folder-head').length")) === 1);
    await press('.panel-right .btn', 'Save as file…');
    await sleep(500);
    const saved = await run('return window.kept.length ? await window.kept.at(-1).text() : ""');
    check('a fabric is saved with its pictures', saved.includes('looma-fabrics') && saved.includes('"file"'), saved.slice(0, 80));
    writeFileSync(join(out, 'saved', 'cotton.looma'), saved);
    next = [join('saved', 'cotton.looma')];
    await press('.panel-left .btn', 'Open fabric…');
    await sleep(700);
    check('and opened', (await run("return document.querySelectorAll('.panel-left .fabric-row').length")) === 3);
    await picture('library');

    // ---- the emulator: a fabric from measurements of three strips
    const fill = async (name, v) => {
      const done = await run(`const i = [...document.querySelectorAll('.emulator input')].find((x) => x.getAttribute('aria-label') === ${JSON.stringify(name)}); if (!i) return false; i.value = ${JSON.stringify(String(v))}; i.dispatchEvent(new Event('input')); return true;`);
      if (!done) throw new Error(`the emulator has no "${name}"`);
    };
    const strips = { 'Weft (across)': [60, 80, [[1, 0.5], [2, 1], [3, 1.5]]], 'Warp (along)': [70, 80, [[1, 1], [2, 2], [3, 3]]], Bias: [50, 75, [[2, 0.1], [4, 0.2], [6, 0.3]]] };
    await press('.panel-left .btn', 'Fabric from measurements…');
    check('the emulator opens on what to cut and weigh', /220 × 30 mm/.test(await run("return document.querySelector('.emulator-help')?.textContent ?? ''")));
    await fill('Weight of the three strips', 2.97);
    await fill('Thickness', 0.3);
    await press('.emulator .btn', 'Next');
    check('next is bending, one strip after another', (await run("return document.querySelectorAll('.emulator .emulator-strip').length")) === 3 && /Contact/.test(await run("return document.querySelector('.emulator-fields').textContent")));
    for (const [way, [contact, length]] of Object.entries(strips)) {
      await fill(`${way} Contact (A)`, contact);
      await fill(`${way} Length (B)`, length);
    }
    await press('.emulator .btn', 'Next');
    for (const [way, [, , pairs]] of Object.entries(strips)) {
      for (const [k, [mm, kgf]] of pairs.entries()) {
        await fill(`${way} Elongation ${k + 1}`, mm);
        await fill(`${way} Force ${k + 1}`, kgf);
      }
    }
    await picture('emulator-stretch');
    await press('.emulator .btn', 'Next');
    await run("const i = document.querySelector('.emulator-fields input[type=text]'); i.value = 'Measured poplin'; i.dispatchEvent(new Event('change'));");
    await press('.emulator .btn', 'Compute');
    const outcome = await run("return document.querySelector('.emulator-result')?.textContent ?? ''");
    check('computing makes the fabric: 2.97 g over three strips is 150 g/m²', /150 g\/m²/.test(outcome) && /kN\/m/.test(outcome), outcome.slice(0, 120));
    check('and it is in the library', await run("return [...document.querySelectorAll('.panel-left .row-name')].some((e) => e.textContent === 'Measured poplin')"));
    await picture('emulator');
    await press('.emulator .btn', 'Close');
    check('closing selects it', (await run("return document.querySelector('.panel-left .list-row.selected .row-name')?.textContent")) === 'Measured poplin');
    await press('.panel-right .btn', 'Measure this fabric…');
    await press('.emulator .btn', 'Enter all values');
    check('all the values can be typed on one page', (await run("return document.querySelectorAll('.emulator-fields input[type=number]').length")) === 2 + 6 + 30);
    check('it gives the result to the fabric it was opened from', (await run("return document.querySelector('.emulator-fields select')?.selectedOptions[0]?.textContent")) === 'Measured poplin');
    await press('.emulator .btn', 'Compute');
    check('what is missing is said', /Missing: Weight/.test(await run("return document.querySelector('.toast')?.textContent ?? ''")));
    await send('Emulation.setDeviceMetricsOverride', { width: 390, height: 800, deviceScaleFactor: 1, mobile: true });
    await sleep(300);
    check('on a phone it fits across', await run("const w = document.querySelector('.window.emulator'); return w.scrollWidth <= w.clientWidth + 1 && w.getBoundingClientRect().right <= innerWidth + 1;"));
    await picture('emulator-phone');
    await send('Emulation.setDeviceMetricsOverride', { width: 1600, height: 1000, deviceScaleFactor: 1, mobile: false });
    await press('.emulator .btn', 'Cancel');

    // ---- the UV editor
    await press('.panel-left .btn', 'UV editor…');
    const uvStatus = () => run("return document.querySelector('.uv-status')?.textContent ?? ''");
    const uvCorner = async () => (await uvStatus()).match(/from u (-?[\d.]+), v (-?[\d.]+)/)?.slice(1).map(Number) ?? null;
    check('the UV editor shows the four pieces', /4 pieces/.test(await uvStatus()), await uvStatus());
    await press('.uv-window .btn', 'Pack');
    await press('.uv-window .btn', 'All pieces');
    check('packing leaves no piece over another, inside the tile', !/overlap/.test(await uvStatus()) && (await uvCorner()).every((x) => x >= 0 && x < 0.1), await uvStatus());
    await press('.uv-window .btn', 'Fit into the tile');
    const fitted = await uvCorner();
    check('fitting keeps the margin', fitted && Math.abs(Math.min(...fitted) - 0.02) < 0.002, String(fitted));
    await run("document.querySelector('.uv-canvas').focus()");
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'ArrowRight', code: 'ArrowRight' });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'ArrowRight', code: 'ArrowRight' });
    await sleep(150);
    const stepped = await uvCorner();
    check('an arrow moves the selection a hundredth of a tile', stepped && Math.abs(stepped[0] - fitted[0] - 0.01) < 1e-3, `${fitted} → ${stepped}`);
    // A point inside a piece: where the canvas shows the fill of a selected piece all round.
    const inner = await run("const c = document.querySelector('.uv-canvas'); const g = c.getContext('2d'); const r = c.width / c.clientWidth; const d = g.getImageData(0, 0, c.width, c.height).data; const at = (x, y) => d.slice((y * c.width + x) * 4, (y * c.width + x) * 4 + 3).join(); for (let y = 20; y < c.height - 20; y += 7) for (let x = 20; x < c.width - 20; x += 7) { const k = at(x, y); if (k !== at(5, 5) && [[-6, 0], [6, 0], [0, -6], [0, 6]].every(([a, b]) => at(x + a, y + b) === k)) { const b = c.getBoundingClientRect(); return [b.left + x / r, b.top + y / r]; } } return null;");
    check('a piece can be found on the sheet', !!inner);
    if (inner) {
      await drag(inner, [inner[0] + 60, inner[1]]);
      const dragged = await uvCorner();
      check('dragging moves the selected pieces to the right', dragged && dragged[0] > stepped[0] + 0.01 && Math.abs(dragged[1] - stepped[1]) < 1e-3, `${stepped} → ${dragged}`);
    }
    await press('.uv-window .btn', 'As on the table');
    const keptBefore = await run('return window.kept.length');
    await press('.uv-window .btn', 'Save the lines…');
    await sleep(400);
    check('the lines are saved as a picture', (await run('return window.kept.length')) === keptBefore + 1 && (await run('return window.kept.at(-1).size')) > 200);
    await press('.uv-window .btn', 'Bake textures…');
    await sleep(800);
    check('and the textures baked', (await run('return window.kept.length')) === keptBefore + 2 && (await run('return window.kept.at(-1).size')) > 1000);
    const plain = await run("return document.querySelector('.uv-canvas').toDataURL().length");
    await run("const s = [...document.querySelectorAll('.uv-window select')][0]; s.selectedIndex = [...s.options].findIndex((o) => o.textContent === 'Colour'); s.dispatchEvent(new Event('change'));");
    await sleep(600);
    check('the colour map can be seen behind the lines', (await run("return document.querySelector('.uv-canvas').toDataURL().length")) !== plain);
    await picture('uv-editor');
    await press('.uv-window .btn', 'Close');

    // ---- the colour window and its palettes
    writeFileSync(join(out, 'autumn.gpl'), 'GIMP Palette\nName: Autumn\n150 60 30 Rust\n200 150 60 Mustard\n');
    await press('.panel-left .list-row .row-name', 'Cotton');
    await sleep(500);
    const chipAt = await run("const r = [...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === 'Colour').querySelector('input[type=color]').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2];");
    await run("document.activeElement?.blur()");
    await click(chipAt);
    await until('the colour window opens', "return !!document.querySelector('.color-window')");
    check('a colour chip opens the colour window', await run("return !!document.querySelector('.color-window')"));
    const code = async (v) => {
      await run(`const i = document.querySelector('.color-numbers input[type=text]'); i.value = ${JSON.stringify(v)}; i.dispatchEvent(new Event('change'));`);
      await sleep(80);
    };
    const swatches = () => run("return [...document.querySelectorAll('.color-palette .color-swatch')].map((e) => e.getAttribute('aria-label'))");
    await code('#1f2a44');
    check('a typed code sets the numbers', (await run("return [...document.querySelectorAll('.color-numbers input')].slice(1, 4).map((i) => i.value).join()")) === '31,42,68');
    await press('.color-window .btn', 'Add');
    check('the colour goes into the custom palette, called by its code', JSON.stringify(await swatches()) === '["#1f2a44"]', JSON.stringify(await swatches()));
    await run("const i = document.querySelector('.color-library input[type=search]'); i.value = 'camel'; i.dispatchEvent(new Event('change'));");
    await sleep(100);
    check('the library is searched by name', (await run("return document.querySelectorAll('.color-library .color-swatch').length")) === 1);
    await run("document.querySelector('.color-library .color-swatch').click()");
    await sleep(80);
    await press('.color-window .btn', 'Add it to the custom palette');
    check('a library colour joins the custom palette', JSON.stringify(await swatches()) === '["#1f2a44","Camel"]', JSON.stringify(await swatches()));
    await run("const i = document.querySelector('.color-library input[type=search]'); i.value = '1f2a'; i.dispatchEvent(new Event('change'));");
    await sleep(100);
    check('and by its code', (await run("return [...document.querySelectorAll('.color-library .color-swatch')].map((e) => e.getAttribute('aria-label')).join()")) === 'Navy');
    await press('.color-palette .btn', 'Swatches');
    check('the display shows the names next', (await run("return document.querySelector('.color-palette .color-name')?.textContent")) === '#1f2a44');
    await run("const s = document.querySelector('.color-size'); s.value = '48'; s.dispatchEvent(new Event('change'));");
    await sleep(80);
    check('and the swatches can be larger', (await run("return document.querySelector('.color-palette .color-chip').getBoundingClientRect().width")) === 48);
    await run("document.querySelector('.color-palette .color-swatch').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))");
    await sleep(80);
    await run("const i = document.querySelector('.color-palette input[type=text]'); i.value = 'Ink'; i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));");
    await sleep(120);
    check('a double click renames a swatch', JSON.stringify(await swatches()) === '["Ink","Camel"]', JSON.stringify(await swatches()));
    await run("const [a, b] = document.querySelectorAll('.color-palette .color-swatch'); const d = new DataTransfer(); a.dispatchEvent(new DragEvent('dragstart', { bubbles: true, dataTransfer: d })); b.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: d })); b.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d }));");
    await sleep(120);
    check('dragging a swatch puts it in another place', JSON.stringify(await swatches()) === '["Camel","Ink"]', JSON.stringify(await swatches()));
    const keptColors = await run('return window.kept.length');
    await press('.color-window .btn', 'Save…');
    await sleep(400);
    const aco = await run('const b = await window.kept.at(-1).arrayBuffer(); return [...new Uint8Array(b)];');
    check('the palette is saved as an .aco file', (await run('return window.kept.length')) === keptColors + 1 && aco[0] === 0 && aco[1] === 1 && aco[3] === 2, aco.slice(0, 4).join());
    writeFileSync(join(out, 'saved', 'palette.aco'), Buffer.from(aco));
    await run("document.querySelectorAll('.color-palette .color-swatch')[1].click()");
    await sleep(80);
    await run("document.querySelector('.color-palette .color-grid').dispatchEvent(new KeyboardEvent('keydown', { key: 'Delete', bubbles: true }))");
    await sleep(120);
    check('Delete removes the chosen swatch', JSON.stringify(await swatches()) === '["Camel"]', JSON.stringify(await swatches()));
    await run("const s = document.querySelector('.color-palette select'); s.value = 'new'; s.dispatchEvent(new Event('change'));");
    next = [join('saved', 'palette.aco')];
    await press('.color-window .btn', 'Open…');
    await sleep(500);
    check('the file opens back in its place, with its names', JSON.stringify(await swatches()) === '["Camel","Ink"]', JSON.stringify(await swatches()));
    next = ['autumn.gpl'];
    await run("document.querySelector('.color-library .icon-btn').click()");
    await sleep(500);
    const libraryNow = await run("return document.querySelector('.color-library select').selectedOptions[0].textContent + ' ' + document.querySelectorAll('.color-library .color-swatch').length");
    check('a palette file becomes a palette of the library', libraryNow === 'autumn 2', libraryNow);
    await press('.color-window .btn', 'Copy the palette');
    check('and is copied into the custom palette', (await swatches()).length === 4);
    await picture('colors');
    // With the browser's own eyedropper, the colour is taken from anywhere on the screen.
    await run("window.EyeDropper = class { open() { return new Promise((done) => setTimeout(() => done({ sRGBHex: '#123456' }), 100)); } }; document.querySelector('.color-browser .icon-btn').click()");
    await sleep(50);
    check('the browser’s eyedropper is used where there is one', await run("return document.querySelector('.color-window').closest('.backdrop').style.display === 'none'"));
    await sleep(300);
    check('and gives its colour to the window', (await run("return document.querySelector('.color-numbers input[type=text]').value")) === '#123456');
    // Without it, the colour of whatever is clicked in the application; here the Drape button.
    await run("delete window.EyeDropper; document.querySelector('.color-browser .icon-btn').click()");
    await sleep(100);
    check('the eyedropper puts the window aside', await run("return document.querySelector('.color-window').closest('.backdrop').style.display === 'none'"));
    const drapeAt = await run("const r = [...document.querySelectorAll('.drape')].find((e) => e.offsetParent).getBoundingClientRect(); return [r.left + 6, r.top + r.height / 2];");
    const drapeColor = await run("const m = getComputedStyle([...document.querySelectorAll('.drape')].find((e) => e.offsetParent)).backgroundColor.match(/\\d+/g).slice(0, 3).map(Number); return '#' + m.map((v) => v.toString(16).padStart(2, '0')).join('');");
    await click(drapeAt);
    await sleep(150);
    check('and takes the colour it was clicked on', (await run("return document.querySelector('.color-numbers input[type=text]').value")) === drapeColor, `${drapeColor} ${await run("return document.querySelector('.color-numbers input[type=text]').value")}`);
    await code('#8a3c1e');
    await press('.color-window .btn', 'OK');
    check('OK gives the chip its colour', (await run("return [...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === 'Colour').querySelector('input[type=color]').value")) === '#8a3c1e');
    await click(chipAt);
    await sleep(200);
    await press('.color-window .btn', 'Empty');
    check('the custom palette is emptied once confirmed', (await swatches()).length === 0);
    await press('.color-window .btn', 'Cancel');
    check('Cancel closes it', (await run("return !!document.querySelector('.color-window')")) === false);

    // ---- a height map raises the cloth in the engine's pictures
    writeFileSync(join(out, 'quilt.png'), png(64, 64, (x, y) => {
      const v = Math.round(255 * Math.max(0, Math.cos(((x - 32) / 64) * Math.PI) * Math.cos(((y - 32) / 64) * Math.PI)));
      return [v, v, v, 255];
    }));
    await open('block=t-shirt&lang=en&theme=dark&layout=both');
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .list-row .row-name', 'Cotton');
    await press('.panel-right .seg button', 'Front');
    next = ['quilt.png'];
    await run("[...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === 'Height map').querySelector('.map-field .icon-btn').click()");
    await sleep(600);
    check('a picture becomes the height map', /quilt/.test(await value('Height map')), await value('Height map'));
    // Lengths are typed in centimetres here.
    await type('Width', '4');
    check('the relief repeats every 40 mm', Math.abs(Number(await value('Width')) - 4) < 0.01, await value('Width'));
    const shoot = async (name) => {
      const n = await run('return window.kept.length');
      await run("document.querySelector('.brand').click()");
      await sleep(150);
      await press('.menu-item', 'Pictures…');
      await sleep(200);
      await run("const s = [...document.querySelectorAll('.picture-form .field')].find((e) => e.querySelector('.field-label').textContent === 'What').querySelector('select'); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === 'Four sides'); s.dispatchEvent(new Event('change'));");
      await sleep(100);
      await press('.form-window .btn', 'Make and save…');
      await until('the picture is made', `return window.kept.length > ${n}`, 120_000);
      const bytes = await run('const b = await window.kept.at(-1).arrayBuffer(); return [...new Uint8Array(b)];');
      writeFileSync(join(out, `${name}.png`), Buffer.from(bytes));
      return bytes.length;
    };
    await type('Height of white', '0.01');
    const flatSize = await shoot('relief-off');
    await type('Height of white', '6');
    const raisedSize = await shoot('relief-on');
    check('the engine’s picture shows the raised cloth', flatSize !== raisedSize, `${flatSize} ${raisedSize}`);

    // ---- a picture dropped on a piece asks what kind of map it is
    const dropPicture = (selector, x, y, name) =>
      run(`const c = new OffscreenCanvas(16, 16); const g = c.getContext('2d'); g.fillStyle = '#8080ff'; g.fillRect(0, 0, 16, 16); g.fillStyle = '#4040c0'; g.fillRect(0, 0, ${name.length % 15 + 1}, 8); const blob = await c.convertToBlob({ type: 'image/png' }); const d = new DataTransfer(); d.items.add(new File([blob], ${JSON.stringify(name)}, { type: 'image/png' })); const el = document.querySelector(${JSON.stringify(selector)}); el.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: d, clientX: ${x}, clientY: ${y} })); el.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d, clientX: ${x}, clientY: ${y} }));`);
    const pictureCount = () => run("return [...document.querySelectorAll('.panel-right .map-field select')][0]?.options.length ?? 0");
    const [tx2, ty2] = await box('.view-table');
    const frontAt = await run("const c = document.querySelector('.view-table canvas'); return [c.clientWidth * 0.26, c.clientHeight * 0.5];").then((p) => [tx2 + p[0], ty2 + p[1]]);
    const picturesBefore = await pictureCount();
    await dropPicture('.view-table canvas', frontAt[0], frontAt[1], 'weave_NRM.png');
    await until('the map type is asked', "return !!document.querySelector('.map-type-window')");
    check('a picture dropped on a piece asks what map it is, guessing by its name', (await run("return document.querySelector('.map-type-window input:checked').value")) === 'normal');
    await picture('map-type');
    await run("document.querySelector('.map-type-window input[value=roughness]').click()");
    await press('.map-type-window .btn', 'OK');
    await sleep(200);
    check('and goes on the fabric of that piece as chosen', /weave_NRM/.test(await value('Roughness')), await value('Roughness'));
    const [rx2, ry2, rw2, rh2] = await box('.view-room');
    for (const k of [0.45, 0.4, 0.5, 0.35]) {
      await dropPicture('.view-room canvas', rx2 + rw2 / 2, ry2 + rh2 * k, 'other.png');
      await sleep(300);
      if (await run("return !!document.querySelector('.map-type-window')")) break;
    }
    check('in the fitting room too', await run("return !!document.querySelector('.map-type-window')"), await run("return document.querySelector('.toast')?.textContent ?? ''"));
    const withOther = await pictureCount();
    await press('.map-type-window .btn', 'Cancel');
    await sleep(200);
    check('cancelled, the picture does not stay', (await pictureCount()) === withOther - 1 && withOther - 1 === picturesBefore + 1, `${picturesBefore} ${withOther} ${await pictureCount()}`);
    await dropPicture('.view-table canvas', tx2 + 30, ty2 + 30, 'nowhere.png');
    await sleep(200);
    check('dropped on no piece, it says where to drop it', (await run("return document.querySelector('.toast')?.textContent ?? ''")).includes('Drop the picture on a piece'));
    await run("const d = new DataTransfer(); document.querySelector('.panel-left .fabric-row')");
    await dropPicture('.panel-left .fabric-row .list-row', 0, 0, 'tile.jpg');
    await sleep(300);
    check('a picture dropped on a fabric of the list asks too', await run("return !!document.querySelector('.map-type-window')"));
    await press('.map-type-window .btn', 'Cancel');

    // ---- the texture generator
    writeFileSync(join(out, 'photo.png'), png(200, 160, (x, y) => {
      const v = Math.round(255 * Math.max(0, Math.min(1, (0.5 + 0.25 * Math.sin((x * 2 * Math.PI) / 37) + 0.2 * Math.cos((y * 2 * Math.PI) / 23)) * (0.55 + (0.45 * x) / 200))));
      return [v, Math.round(v * 0.8), Math.round(v * 0.6), 255];
    }));
    await press('.panel-right .btn', 'Texture generator…');
    check('the texture generator opens and says how to start', /Open a photograph/.test(await run("return document.querySelector('.generator-window').textContent")));
    next = ['photo.png'];
    await press('.generator-window .btn', 'Open…');
    await sleep(500);
    const genInfo = () => run("return document.querySelector('.generator-info').textContent");
    check('the photograph opens with its size and resolution', /200 × 160 px at 150 ppi/.test(await genInfo()), await genInfo());
    // A box from (40, 30) to (80, 56) of the photograph.
    const onPhoto = await run("const c = document.querySelector('.generator-source'); const r = c.getBoundingClientRect(); const k = Math.min(c.clientWidth / 200, c.clientHeight / 160); const ox = (c.clientWidth - 200 * k) / 2, oy = (c.clientHeight - 160 * k) / 2; return [r.left + ox, r.top + oy, k];");
    const onBox = (x, y) => [onPhoto[0] + x * onPhoto[2] + 0.2, onPhoto[1] + y * onPhoto[2] + 0.2];
    await drag(onBox(40, 30), onBox(80, 56));
    await sleep(300);
    check('a box round the repeat finds its true size', /repeat 37 × 23 px/.test(await genInfo()), await genInfo());
    const previewOf = () => run("return document.querySelector('.generator-preview').toDataURL().length");
    const withGrid = await previewOf();
    await run("[...document.querySelectorAll('.generator-window .field')].find((e) => e.querySelector('.field-label').textContent === 'Show the repeat grid').querySelector('[role=switch]').click()");
    await sleep(200);
    check('the repeat grid can be hidden', (await previewOf()) !== withGrid);
    await run("const s = [...document.querySelectorAll('.generator-window .field')].find((e) => e.querySelector('.field-label').textContent === 'Way').querySelector('select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change'));");
    await sleep(300);
    check('by hand the box is taken as it is', /repeat 40 × 26 px/.test(await genInfo()), await genInfo());
    await run("const s = [...document.querySelectorAll('.generator-window .field')].find((e) => e.querySelector('.field-label').textContent === 'Way').querySelector('select'); s.selectedIndex = 0; s.dispatchEvent(new Event('change'));");
    await sleep(300);
    await run("[...document.querySelectorAll('.generator-window .field')].find((e) => e.querySelector('.field-label').textContent === 'Make a normal map too').querySelector('[role=switch]').click()");
    await sleep(300);
    await picture('generator');
    const keptGen = await run('return window.kept.length');
    await press('.generator-window .btn', 'Save…');
    await sleep(500);
    const zipped = await run('const b = await window.kept.at(-1).arrayBuffer(); return [...new Uint8Array(b).slice(0, 2)];');
    check('the texture and its normal map are saved together', (await run('return window.kept.length')) === keptGen + 1 && zipped[0] === 0x50 && zipped[1] === 0x4b);
    await press('.generator-window .btn', 'Apply and close');
    await sleep(400);
    const mapNames = await run("return [...document.querySelectorAll('.panel-right .map-field select')].map((s) => s.selectedOptions[0]?.textContent).join('|')");
    check('applied, the fabric wears the texture and its relief', mapNames.startsWith('photo_COL.png|photo_NRM.png'), mapNames);
    check('as large as the part of the photograph it came from', Math.abs(Number(await value('Width')) - (37 / 150) * 2.54) < 0.05, await value('Width'));
    check('the photograph itself is not kept', !(await run("return [...[...document.querySelectorAll('.panel-right .map-field select')][0].options].some((o) => o.textContent === 'photo.png')")));

    // ---- the fabric library
    const fabricCount = () => run("return Number([...document.querySelectorAll('.panel-left .tab')].find((x) => x.querySelector('.tab-name').textContent === 'Fabrics').querySelector('.count').textContent)");
    const items = () => run("return [...document.querySelectorAll('.library-item .row-name')].map((e) => e.textContent)");
    await press('.panel-left .btn', 'Library…');
    const ready = await items();
    check('the library shows the ready-made fabrics', ready.length >= 5, String(ready.length));
    await run("const i = document.querySelector('.library-window input[type=search]'); i.value = 'denim'; i.dispatchEvent(new Event('change'));");
    await sleep(100);
    const denims = await items();
    check('and finds them by name', denims.length >= 1 && denims.length < ready.length && denims.every((n) => /denim/i.test(n)), denims.join());
    await run("document.querySelector('.library-item').dispatchEvent(new MouseEvent('mouseenter'))");
    await sleep(700);
    check('resting on one shows what it is', await run("const p = document.querySelector('.library-preview'); return !p.hidden && p.textContent.includes('Weight') && p.textContent.includes('g/m²');"));
    const fabricsBefore = await fabricCount();
    await run("document.querySelector('.library-item').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))");
    await sleep(300);
    check('a double click brings it into the garment, and says so', (await fabricCount()) === fabricsBefore + 1 && (await run("return document.querySelector('.toast')?.textContent ?? ''")).includes('is now one of the fabrics') && (await run("return document.querySelector('.panel-left .list-row.selected .row-name')?.textContent")) === denims[0], `${fabricsBefore} ${await fabricCount()}`);
    await run("const i = document.querySelector('.library-window input[type=search]'); i.value = ''; i.dispatchEvent(new Event('change'));");
    await sleep(100);
    await run("const d = new DataTransfer(); document.querySelectorAll('.library-item')[1].dispatchEvent(new DragEvent('dragstart', { bubbles: true, dataTransfer: d })); const to = document.querySelector('.panel-left .list-foot'); to.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: d })); to.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d }));");
    await sleep(300);
    check('so does dragging one onto the list of fabrics', (await fabricCount()) === fabricsBefore + 2);
    await press('.library-window .tab', 'My fabrics');
    check('my fabrics start empty', (await items()).length === 0);
    await press('.library-window .btn', 'Keep the selected fabric here');
    await sleep(300);
    next = [join('saved', 'cotton.looma')];
    await press('.library-window .btn', 'Add fabric files…');
    await sleep(600);
    check('fabrics of the garment and fabric files are kept in it', JSON.stringify(await items()) === JSON.stringify(['Cotton copy', ready[1]].sort((x, y) => x.localeCompare(y))), JSON.stringify(await items()));
    await picture('library-window');
    await open('block=t-shirt&lang=en&theme=dark&layout=both');
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .btn', 'Library…');
    await press('.library-window .tab', 'My fabrics');
    await sleep(300);
    check('and are still there for another garment', (await items()).length === 2);
    await run("document.querySelector('.library-item .row-name').closest('.library-item').dispatchEvent(new MouseEvent('mouseenter'))");
    await sleep(700);
    check('their preview tells their information', await run("return document.querySelector('.library-preview').textContent.includes('Item number')"));
    await run("[...document.querySelectorAll('.library-item')].find((e) => e.textContent.includes('Cotton')).dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))");
    await sleep(400);
    check('one of mine comes into the garment with its pictures', (await fabricCount()) === 2);
    await run("document.querySelector('.library-item .icon-btn').click()");
    await sleep(300);
    check('and one is taken out of the library', (await items()).length === 1);
    await run("document.querySelector('.library-item .icon-btn').click()");
    await sleep(300);
    await press('.library-window .icon-btn', 'Close the library');

    // ---- a colourway's colour from the library
    await open('block=t-shirt&lang=en&theme=dark&layout=both&bench=colors');
    await run("[...document.querySelectorAll('.bench .btn')].find((b) => b.textContent.trim() === 'New colourway').click()");
    await sleep(200);
    await run("document.querySelectorAll('.way')[1].querySelector('.way-item').click()");
    await sleep(150);
    const wayChip = await run("const r = document.querySelector('.bench .color').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2];");
    await click(wayChip);
    await until('the colour window opens on the colourway', "return !!document.querySelector('.color-window')");
    await run("const s = document.querySelector('.color-library select'); s.selectedIndex = 0; s.dispatchEvent(new Event('change'));");
    await sleep(80);
    await run("[...document.querySelectorAll('.color-library .color-swatch')].find((e) => e.getAttribute('aria-label') === 'Red').click()");
    await sleep(80);
    await press('.color-window .btn', 'OK');
    await sleep(200);
    check('a library colour is given to a colourway', (await run("return document.querySelector('.panel-right .color')?.value")) === '#c62828', await run("return document.querySelector('.panel-right .color')?.value"));

    // ---- layers of a group, dragged in and in order; a picture deleted; pieces of the same fabric
    await open('block=t-shirt&lang=en&theme=dark&layout=both');
    const [tx3, ty3] = await box('.view-table');
    const front3 = await run("const c = document.querySelector('.view-table canvas'); return [c.clientWidth * 0.26, c.clientHeight * 0.5];").then((p) => [tx3 + p[0], ty3 + p[1]]);
    const placeGraphic = async (file, at) => {
      await key('j', 'KeyJ');
      next = [file];
      await press('.help-card .chip', 'Add graphic…');
      await sleep(500);
      await click(at);
      await until('the Add graphic window asks', "return !!document.querySelector('.add-graphic-window')");
      await press('.add-graphic-window .btn', 'OK');
      await sleep(200);
    };
    await placeGraphic('arrow.png', front3);
    await press('.panel-left .tab', 'Graphics1');
    const layers = () => run("return [...document.querySelectorAll('.panel-left .folder-head')].map((h) => [...h.parentElement.querySelectorAll('.list-row .row-name')].map((e) => e.textContent).join(','))");
    next = ['lace.png', 'tartan_COL.png'];
    await run("[...document.querySelectorAll('.panel-left .icon-btn')].find((b) => b.getAttribute('aria-label') === 'Add pictures as layers under it').click()");
    await sleep(600);
    const grouped = await layers();
    check('pictures added to a graphic make a group, the graphic on top', grouped.length === 1 && grouped[0].split(',').length === 3 && grouped[0].startsWith('arrow'), JSON.stringify(grouped));
    await run("const rows = [...document.querySelector('.panel-left .folder-head').parentElement.querySelectorAll('.list-row')]; const d = new DataTransfer(); rows[2].dispatchEvent(new DragEvent('dragstart', { bubbles: true, dataTransfer: d })); rows[0].dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: d })); rows[0].dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d }));");
    await sleep(300);
    const reordered = (await layers())[0].split(',');
    check('a layer dragged onto another goes over it', reordered[0] === grouped[0].split(',')[2], `${grouped[0]} → ${reordered}`);
    await placeGraphic('arrow.png', [front3[0], front3[1] + 60]);
    await press('.panel-left .tab', 'Graphics4');
    await run("const head = document.querySelector('.panel-left .folder-head'); const free = [...document.querySelectorAll('.panel-left .list-row')].filter((r) => !head.parentElement.contains(r) && r.querySelector('.row-aux')).at(-1); const d = new DataTransfer(); free.dispatchEvent(new DragEvent('dragstart', { bubbles: true, dataTransfer: d })); head.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: d })); head.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d }));");
    await sleep(300);
    check('a graphic on its own dragged onto a group joins it', (await layers())[0].split(',').length === 4, JSON.stringify(await layers()));
    const pictureRows = () => run("return [...document.querySelectorAll('.panel-left .icon-btn')].filter((b) => b.getAttribute('aria-label') === 'Delete this picture').length");
    const picturesThen = await pictureRows();
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .list-row .row-name', 'Cotton');
    next = ['broken.png'];
    next = ['tartan_ROUGH.png'];
    await run("[...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === 'Metal').querySelector('.map-field .icon-btn').click()");
    await sleep(500);
    await pick('Metal', 'No');
    await press('.panel-left .tab', 'Graphics4');
    check('a picture that nothing shows can be deleted', (await pictureRows()) === picturesThen + 1);
    await run("[...document.querySelectorAll('.panel-left .fabric-row')].find((r) => r.textContent.includes('tartan_ROUGH')).querySelector('[aria-label=\"Delete this picture\"]').click()");
    await sleep(200);
    check('and it is gone', (await pictureRows()) === picturesThen);
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .btn', 'New fabric');
    const trashes = () => run("return [...document.querySelectorAll('.panel-left .fabric-row')].map((r) => (r.querySelector('[aria-label=Delete]') ? 'x' : '-')).join('')");
    check('a new fabric is added to the list, and only one no piece uses can be deleted there', (await trashes()) === '-x', await trashes());
    await run("[...document.querySelectorAll('.panel-left .fabric-row')][1].querySelector('[aria-label=Delete]').click()");
    await sleep(200);
    check('deleted, it leaves the list', (await trashes()) === '-');
    await press('.panel-left .tab', 'Pieces4');
    await press('.panel-left .list-row .row-name', 'Front');
    await press('.panel-right .btn', 'Same fabric');
    const heading = await run("return document.querySelector('.panel-right .panel-title').textContent");
    check('the pieces of the same fabric are chosen at once', /^4 /.test(heading), heading);
    // Each layer of the group takes its own colour in each colourway.
    await run("document.querySelector('.brand').click()");
    await sleep(150);
    await press('.menu-item', 'Colourways');
    await sleep(300);
    await run("[...document.querySelectorAll('.bench .btn')].find((b) => b.textContent.trim() === 'New colourway').click()");
    await sleep(300);
    const wayItems = await run("return [...document.querySelectorAll('.way')[1].querySelectorAll('.way-item .row-name')].map((e) => e.textContent)");
    check('the layers of a group are listed in every colourway by their names', wayItems.includes('lace') && wayItems.includes('arrow'), JSON.stringify(wayItems));
    await run("[...document.querySelectorAll('.way')[1].querySelectorAll('.way-item')].find((b) => b.textContent.includes('lace')).click()");
    await sleep(200);
    await run("const i = document.querySelector('.bench .color'); i.value = '#aa3355'; i.dispatchEvent(new Event('change'));");
    await sleep(300);
    const styleColor = () => run("return [...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === 'Colour' && e.querySelector('input[type=color]'))?.querySelector('input[type=color]')?.value");
    check('picked there, the layer’s style opens with that colourway’s colour', (await styleColor()) === '#aa3355', `${await styleColor()} ${await run("return document.querySelector('.panel-right .panel-title')?.textContent + ' | ' + [...document.querySelectorAll('.panel-right .field-label')].map((e) => e.textContent).slice(0, 12).join(',')")}`);
    await run("document.querySelectorAll('.way')[0].querySelector('.way-wear').click()");
    await sleep(300);
    check('and the other colourway keeps its own', (await styleColor()) !== '#aa3355', await styleColor());

    // ---- the texture editor
    await open('block=t-shirt&lang=en&theme=dark&layout=both');
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .list-row .row-name', 'Cotton');
    await press('.panel-right .btn', 'Texture editor…');
    check('the texture editor opens and says how to start', /Add a picture to start/.test(await run("return document.querySelector('.tex-window').textContent")));
    next = ['arrow.png', 'lace.png'];
    await run("document.querySelector('.tex-window .tex-layers .icon-btn').click()");
    await sleep(700);
    const texLayers = () => run("return [...document.querySelectorAll('.tex-layer .row-name')].map((e) => e.textContent)");
    check('pictures become layers, the last on top', JSON.stringify(await texLayers()) === '["lace","arrow"]', JSON.stringify(await texLayers()));
    const texView = () => run("return document.querySelector('.tex-view').toDataURL()");
    const texTiled = () => run("return document.querySelector('.tex-tiled').toDataURL()");
    const texField = (text) => `[...document.querySelectorAll('.tex-props .field')].find((e) => e.querySelector('.field-label').textContent === ${JSON.stringify(text)})`;
    const texType = async (text, v) => {
      await run(`const i = ${texField(text)}.querySelector('input'); i.value = ${JSON.stringify(String(v))}; i.dispatchEvent(new Event('change'));`);
      await sleep(250);
    };
    const texPick = async (text, option) => {
      await run(`const s = ${texField(text)}.querySelector('select'); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === ${JSON.stringify(option)}); s.dispatchEvent(new Event('change'));`);
      await sleep(250);
    };
    const texFlip = async (text) => {
      await run(`${texField(text)}.querySelector('[role=switch]').click()`);
      await sleep(250);
    };
    const changes = async (what, act) => {
      const before = await texView();
      await act();
      // The picture is made again on the next frame and drawn once it is loaded: wait for it.
      let now = await texView();
      for (let i = 0; i < 30 && now === before; i++) {
        await sleep(100);
        now = await texView();
      }
      check(what, now !== before);
    };
    await changes('a layer is hidden and shown with its eye', () => run("document.querySelector('.tex-layer .icon-btn').click(); return new Promise((r) => setTimeout(r, 250));"));
    await run("document.querySelector('.tex-layer .icon-btn').click()");
    await sleep(250);
    await changes('it is moved on the canvas', () => texType('X', 10));
    await changes('resized', () => texType('Width', 20));
    await changes('turned', () => texType('Angle', 30));
    await changes('flipped', () => press('.tex-props .btn', 'Flip across'));
    await changes('blended', () => texPick('Blend', 'Multiply'));
    await changes('made see-through', () => run(`const r = ${texField('Opacity')}.querySelector('input[type=range]'); r.value = '0.4'; r.dispatchEvent(new Event('input')); return new Promise((done) => setTimeout(done, 250));`));
    await changes('without its own colour', () => texFlip('Take away its own colour'));
    await changes('repeated across the canvas', () => texFlip('Repeat across the canvas'));
    await changes('with room between the copies', () => texType('Space across', 8));
    await changes('wrapped at the edges', () => texFlip('Wrap at the edges'));
    await press('.tex-props .btn', 'Find its colours');
    const swatchCount = await run("return [...document.querySelectorAll('.tex-props input[type=color]')].filter((i) => (i.getAttribute('aria-label') ?? '').startsWith('Becomes')).length");
    check('its colours are found for the colour switch', swatchCount >= 2, String(swatchCount));
    await changes('and one of them changed', () => run("const i = [...document.querySelectorAll('.tex-props input[type=color]')].find((x) => (x.getAttribute('aria-label') ?? '').startsWith('Becomes')); i.value = '#00ff00'; i.dispatchEvent(new Event('change')); return new Promise((r) => setTimeout(r, 300));"));
    await run("document.querySelector('.tex-layer .icon-btn[aria-label=Lock]').click()");
    await sleep(150);
    check('a locked layer cannot be changed or deleted', await run(`return ${texField('X')}.querySelector('input').disabled && [...document.querySelectorAll('.tex-side .btn')].find((b) => b.textContent.trim() === 'Delete').disabled`));
    await run("document.querySelector('.tex-layer .icon-btn[aria-label=Lock]').click()");
    await sleep(150);
    await run("document.querySelector('.tex-layer .row-name').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))");
    await run("const i = document.querySelector('.tex-layer input'); i.value = 'Top'; i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));");
    await sleep(150);
    check('a layer is renamed with a double click', (await texLayers())[0] === 'Top');
    await changes('layers are put in order by dragging', () => run("const [a, b] = document.querySelectorAll('.tex-layer'); const d = new DataTransfer(); b.dispatchEvent(new DragEvent('dragstart', { bubbles: true, dataTransfer: d })); a.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: d })); a.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: d })); return new Promise((r) => setTimeout(r, 300));"));
    check('the dragged layer is on top', JSON.stringify(await texLayers()) === '["arrow","Top"]', JSON.stringify(await texLayers()));
    await press('.tex-side .btn', 'Duplicate');
    check('a layer is duplicated', (await texLayers()).length === 3);
    await press('.tex-side .btn', 'Delete');
    check('and deleted', (await texLayers()).length === 2);
    await texPick('Unit', 'mm');
    const widthMm = Number(await run(`return ${texField('Width')}.querySelector('input').value`));
    await changes('the canvas changes size', () => texType('Width', widthMm * 2));
    await changes('and background', () => run("const i = [...document.querySelectorAll('.tex-props .field')].find((e) => e.querySelector('.field-label').textContent === 'Background').querySelector('input'); i.value = '#203040'; i.dispatchEvent(new Event('change')); return new Promise((r) => setTimeout(r, 300));"));
    await changes('which can be clear', () => texFlip('Clear background'));
    await changes('it is fitted to a layer', () => press('.tex-props .btn', 'Fit the canvas to the layer').then(() => sleep(300)));
    const tiled1 = await texTiled();
    await texPick('Repeats', '3 × 3');
    check('the repeated view shows as many repeats as asked', (await texTiled()) !== tiled1);
    const tiled2 = await texTiled();
    await texFlip('Show where it repeats');
    check('with or without where it repeats', (await texTiled()) !== tiled2);
    await picture('texture-editor');
    const keptTex = await run('return window.kept.length');
    await press('.tex-window .btn', 'Save image…');
    await sleep(500);
    const texPng = await run('const b = await window.kept.at(-1).arrayBuffer(); return [...new Uint8Array(b).slice(1, 4)];');
    check('the texture is saved as a picture', (await run('return window.kept.length')) === keptTex + 1 && String.fromCharCode(...texPng) === 'PNG');
    await press('.tex-window .btn', 'Apply');
    await sleep(400);
    check('applied, the fabric wears it', /_COL\.png/.test(await run("return [...document.querySelectorAll('.panel-right .map-field select')][0].selectedOptions[0].textContent")));

    // ---- buckling, grouped edits and what they do to the drape
    await open('block=t-shirt&lang=en&theme=dark&layout=both');
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left .list-row .row-name', 'Cotton');
    await sleep(500);
    next = ['tartan_COL.png'];
    await run("[...document.querySelectorAll('.panel-right .map-field .icon-btn')].find((b) => b.title === 'Choose pictures').click()");
    await sleep(800);
    await pick('Kind', 'Denim');
    await pick('Washed', 'Bleach');
    const washedNormal = await shown('room');
    await pick('Wash blend', 'Overlay');
    await sleep(300);
    check('a denim wash is laid as its blend says', (await shown('room')) !== washedNormal);
    await pick('Kind', 'Cotton (matte)');
    const slide = async (text, v) => {
      await run(`const r = ${label(text)}.querySelector('input[type=range]'); r.value = ${JSON.stringify(String(v))}; r.dispatchEvent(new Event('input')); r.dispatchEvent(new Event('change'));`);
      await sleep(150);
    };
    const readout = (text) => run(`return ${label(text)}.querySelector('.slider-value').textContent`);
    const drapeNow = async () => {
      await run("[...document.querySelectorAll('.drape')].find((e) => e.offsetParent).click()");
      await until('it is draped', "return document.querySelector('#app')?.dataset.settled === '1'", 240_000);
      await sleep(300);
      return shown('room');
    };
    const unbuckled = await drapeNow();
    await press('.btn', 'Lay flat');
    await sleep(300);
    await slide('Buckling ratio', 100);
    await slide('Buckling stiffness, across', 5);
    await slide('Buckling stiffness, along', 5);
    check('buckling is set in the inspector', (await readout('Buckling ratio')) === '100' && (await readout('Buckling stiffness, along')) === '5');
    const buckled = await drapeNow();
    check('and the cloth drapes otherwise', buckled !== unbuckled);
    await picture('buckled');
    await press('.btn', 'Lay flat');
    await run(`${label('Grouped')}.querySelector('[role=switch]').click()`);
    await sleep(200);
    check('grouped, one slider for each kind of value', (await run("return [...document.querySelectorAll('.panel-right .field-label')].map((e) => e.textContent).filter((x) => ['Stretch and shear', 'Bending', 'Buckling'].includes(x)).length")) === 3);
    const bentBefore = [await run(`return ${label('Bending')}.querySelector('.slider-value').textContent`)];
    await slide('Bending', 70);
    await run(`${label('Grouped')}.querySelector('[role=switch]').click()`);
    await sleep(200);
    const bends = [await readout('Bend across'), await readout('Bend along'), await readout('Bending, on the bias')];
    check('which moves all its values together', bends.every((v) => Number(v) >= 60), `${bentBefore} → ${bends.join(' ')}`);

    // ---- Spanish, light, and a phone
    await open('block=t-shirt&lang=es&theme=light&layout=both');
    await press('.panel-left .tab', 'Tejidos1');
    await press('.panel-left .list-row .row-name', 'Algodón');
    next = ['tartan_COL.png'];
    await run("[...document.querySelectorAll('.panel-right .map-field .icon-btn')].find((b) => b.title === 'Elegir imágenes').click()");
    await sleep(600);
    await picture('spanish');
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/fabric-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
