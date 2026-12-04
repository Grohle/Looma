// The trims in a real browser, used as a person would: builds nothing (run "npm run build" first) and
// needs the Chrome that is installed.
//
//   node tools/trims-check.mjs
//
// On two rectangles drawn by hand: buttons and buttonholes put down, moved, copied and fastened, a row
// along an edge, stitches on an edge, a part and a seam, piping, binding and a zipper, on the table and
// in the fitting room. Pictures are left in out/trims-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'trims-check');
const PORT = 9400 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || detail === '' ? '' : `: ${detail}`}`);
}

async function main() {
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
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
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails.exception?.description ?? e.exceptionDetails.text));
    await send('Page.enable');
    await send('Runtime.enable');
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
      await sleep(60);
    };
    const click = (p, extra) => drag(p, p, extra);
    const key = async (k, code = k, extra = {}) => {
      await run('document.activeElement?.blur()');
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(60);
    };
    const box = (selector) => run(`const r = document.querySelector('${selector}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const press = async (selector, text) => {
      const done = await run(`const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((x) => x.textContent.trim() === ${JSON.stringify(text)}); e?.click(); return !!e;`);
      if (!done) throw new Error(`there is no "${text}" in ${selector}: ${await run(`return [...document.querySelectorAll(${JSON.stringify(selector)})].map((e) => e.textContent).join(' | ')`)}`);
      await sleep(80);
    };
    const tool = (name) => press('.panel-left .trim-tools .chip', name);
    const count = async () => Number(await run("return [...document.querySelectorAll('.tab')].find((x) => x.querySelector('.tab-name').textContent === 'Trims').querySelector('.count').textContent"));
    const list = () => run("return [...document.querySelectorAll('.panel-left .list-row')].map((e) => e.textContent)");
    const inspector = () => run("const e = document.querySelector('.panel-right .panel-body'); if (!e) throw new Error(location.href + ' ' + document.readyState + ' ' + document.body.innerText.slice(0, 300)); return e.innerText");
    const value = (label) => run(`const f = [...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === ${JSON.stringify(label)}); return f?.querySelector('input, select')?.value ?? f?.querySelector('[aria-checked]')?.getAttribute('aria-checked');`);
    const type = async (label, text) => {
      await run(`const f = [...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === ${JSON.stringify(label)}); const i = f.querySelector('input'); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event('change'));`);
      await sleep(80);
    };

    // Two pieces side by side on the table.
    await open('lang=en&theme=dark&layout=both');
    const [tx, ty, tw, th] = await box('.view-table');
    const at = (u, v) => [tx + tw * u, ty + th * v];
    for (const [a, b] of [[at(0.2, 0.2), at(0.5, 0.7)], [at(0.6, 0.2), at(0.9, 0.7)]]) {
      await key('m', 'KeyM');
      await drag(a, b);
    }
    await key('b', 'KeyB');
    check('the trims tool opens its list', (await run("return document.querySelectorAll('.panel-left .trim-tools .chip').length")) === 15);
    await picture('tool');

    await tool('Button');
    await click(at(0.45, 0.3));
    await click(at(0.45, 0.6));
    check('a click on a piece puts a button down', (await count()) === 2, await count());
    check('the new button is selected', /^button/i.test(await inspector()));
    await tool('Buttonhole');
    await click(at(0.65, 0.3));
    await click(at(0.65, 0.6));
    check('and a buttonhole', (await count()) === 4, await count());
    await tool('Select');
    await click(at(0.45, 0.3));
    const before = await value('From the bottom');
    await drag(at(0.45, 0.3), at(0.45, 0.35));
    check('a button is moved by dragging it', Math.abs(Number(before) - Number(await value('From the bottom'))) > 1, `${before} ${await value('From the bottom')}`);
    await type('Angle', '45');
    check('it is turned from the inspector', (await value('Angle')) === '45');
    await press('.panel-right .chip', 'Left');
    await press('.panel-right .chip', 'Down');
    await picture('measures');
    await key('z', 'KeyZ', { modifiers: 2 });
    await key('z', 'KeyZ', { modifiers: 2 });
    check('two undos take the turn and the whole drag back', (await value('From the bottom')) === before, `${await value('From the bottom')} / ${before}`);

    await tool('Fasten');
    await click(at(0.45, 0.3));
    await click(at(0.65, 0.3));
    await tool('Select');
    await click(at(0.45, 0.3));
    check('a button is fastened to a buttonhole by two clicks', /Unfasten/.test(await inspector()));
    await tool('Fasten');
    await click(at(0.45, 0.3));
    await tool('Select');
    await click(at(0.45, 0.6));
    await click(at(0.45, 0.3));
    check('a click on a fastened one undoes it', /Not fastened/.test(await inspector()));
    await tool('Fasten');
    await drag(at(0.4, 0.25), at(0.48, 0.65));
    await click(at(0.65, 0.3));
    await picture('fastened');
    await tool('Select');
    await click(at(0.45, 0.6));
    check('a box of buttons is fastened to a row by its first', /Unfasten/.test(await inspector()));
    await tool('Fasten');
    await drag(at(0.4, 0.25), at(0.48, 0.65));
    await tool('Select');
    await click(at(0.45, 0.3));
    check('a box over fastened ones undoes them', /Not fastened/.test(await inspector()));
    await key('c', 'KeyC', { modifiers: 2 });
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at(0.8, 0.4)[0], y: at(0.8, 0.4)[1] });
    await sleep(50);
    await picture('pasting');
    await click(at(0.8, 0.4));
    check('copied and put down on the other piece', (await count()) === 5, await count());
    await key('Delete', 'Delete');
    check('Delete removes it', (await count()) === 4, await count());

    // A row along the left piece's right edge.
    await key('a', 'KeyA');
    await click(at(0.5, 0.45));
    await type('How many', '4');
    await press('.panel-right button', 'Add row');
    check('a row of four along an edge', (await count()) === 8, await count());
    check('the row is selected whole', /4 selected/i.test(await inspector()), (await inspector()).slice(0, 60));
    await picture('row');
    await run("[...document.querySelectorAll('.panel-right button')].find((e) => e.textContent === 'Delete').click()");
    await sleep(80);

    // Stitches.
    await key('b', 'KeyB');
    await tool('Topstitch');
    await click(at(0.35, 0.7));
    check('a click on an edge stitches it', (await count()) === 5, await count());
    await drag(at(0.2, 0.3), at(0.2, 0.5));
    check('a drag stitches a part', (await count()) === 6, await count());
    await drag(at(0.57, 0.15), at(0.93, 0.75));
    check('a box stitches every edge in it', (await count()) === 10, await count());
    await tool('Select');
    await click(at(0.35, 0.695));
    check('a stitch is picked by its line', /Corners/.test(await inspector()), (await inspector()).slice(0, 80));
    const stitched = await run("return [...document.querySelectorAll('canvas')][0].toDataURL().length");
    await drag(at(0.2, 0.7), at(0.3, 0.7));
    check('its end is dragged along the edge', stitched !== (await run("return [...document.querySelectorAll('canvas')][0].toDataURL().length")));
    await picture('stitches');
    await key('s', 'KeyS');
    await click(at(0.5, 0.5));
    await click(at(0.6, 0.5));
    await key('b', 'KeyB');
    await tool('Topstitch a seam');
    await click(at(0.5, 0.45));
    check('both sides of a seam are stitched', (await count()) === 12 && /2 selected/i.test(await inspector()), `${await count()}`);

    // Piping, binding, and a zipper where there is no seam.
    await tool('Piping');
    await click(at(0.35, 0.2));
    check('piping along an edge', /Closed ends/.test(await inspector()));
    await tool('Binding');
    await click(at(0.75, 0.2));
    check('binding along an edge', /Lies/.test(await inspector()));
    await tool('Zipper');
    await click(at(0.2, 0.45));
    check('the first half of a zipper waits for the second', /other edge/.test(await run("return document.querySelector('.help-card').innerText")));
    await click(at(0.9, 0.45));
    check('a zipper between two edges', /Slider at/.test(await inspector()), (await inspector()).slice(0, 80));
    await type('Slider at', '0.5');
    await tool('Select');
    await drag(at(0.2, 0.45), at(0.2, 0.55));
    check('its slider is dragged along it', Math.abs(Number(await value('Slider at')) - 0.5) > 0.1, await value('Slider at'));
    await picture('all');

    // The same slider in the fitting room: seen from the front, the first half is the left side of the
    // pieces, which hang one over the other.
    await key('1', 'Digit1');
    await sleep(300);
    await picture('zip-room');
    const held = Number(await value('Slider at'));
    // The pieces are seen as 123 by 371 pixels; the slider is at one of their two sides, 7 tenths down.
    const [zx, zy, zw] = await box('.view-room');
    const middle = zx + zw / 2;
    for (const x of [middle - 59, middle + 59]) {
      if (Number(await value('Slider at')) !== held) break;
      await drag([x, zy + 194 + 371 * 0.7], [x, zy + 194 + 371 * 0.45]);
      await key('1', 'Digit1');
    }
    check('the slider is dragged in the fitting room too', Math.abs(Number(await value('Slider at')) - 0.45) < 0.05, `${held} ${await value('Slider at')}`);

    // Styles.
    const names = await list();
    check('the list has what is on the garment and the styles', names.some((n) => n.startsWith('Default zipper')) && names.some((n) => n.startsWith('Piping 1')), names.join(', '));
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Default button')).click()");
    await type('Width', '30');
    check('a style is edited once for all its buttons', (await value('Lignes')) === '47.2', await value('Lignes'));
    await picture('style');
    await run("document.querySelector('.panel-left .list-head .tools .icon-btn:last-child').click()");
    await sleep(80);
    check('a new style is made', (await list()).some((n) => n.startsWith('Button 1')));

    // The fitting room: a shirt, draped, with its trims.
    await open('block=t-shirt&lang=en&theme=dark&layout=both&settle=1');
    await until('it is draped', "return document.querySelector('#app')?.dataset.settled === '1'", 120_000);
    await key('1', 'Digit1');
    await key('b', 'KeyB');
    const [rx, ry, rw, rh] = await box('.view-room');
    const room = (u, v) => [rx + rw * u, ry + rh * v];
    await tool('Button');
    for (const v of [0.34, 0.38, 0.42]) await click(room(0.5, v));
    check('buttons are put on the hanging cloth', (await count()) === 3, await count());
    await tool('Select');
    await click(room(0.5, 0.38));
    const y = await value('From the bottom');
    await drag(room(0.5, 0.38), room(0.53, 0.4));
    check('and dragged there', y !== (await value('From the bottom')), `${y}`);
    await tool('Topstitch');
    // The hem, all round both pieces, from the table.
    const [sx, sy, sw, sh] = await box('.view-table');
    await drag([sx + 60, sy + 8], [sx + sw - 8, sy + sh - 8]);
    check('every edge of the shirt is stitched by one box', (await count()) > 10, await count());
    for (let i = 0; i < 9; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: room(0.5, 0.4)[0], y: room(0.5, 0.4)[1], deltaX: 0, deltaY: -120 });
    await sleep(300);
    await picture('room');
    // Draping goes as fast with trims as the simulation lets it.
    await key(' ', 'Space');
    await sleep(2500);
    const fps = await run("return document.querySelector('.status-line').textContent");
    console.log(`    while draping: ${fps}`);
    await key(' ', 'Space');
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/trims-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
