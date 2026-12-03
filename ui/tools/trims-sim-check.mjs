// What trims are to the simulation, in a real browser, used as a person would: builds nothing (run
// "npm run build" first) and needs the Chrome that is installed.
//
//   node tools/trims-sim-check.mjs
//
// On two rectangles drawn by hand: a button and a zipper frozen, the zipper's hardware shown and hidden
// in the fitting room. Pictures are left in out/trims-sim-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'trims-sim-check');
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
    const mouse = (type, x, y) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
    const drag = async (from, to) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: from[0], y: from[1] });
      await mouse('mousePressed', ...from);
      for (let i = 1; i <= 6; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / 6, from[1] + ((to[1] - from[1]) * i) / 6);
      await mouse('mouseReleased', ...to);
      await sleep(60);
    };
    const click = (p) => drag(p, p);
    const key = async (k, code = k) => {
      await run('document.activeElement?.blur()');
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 ? { text: k } : {}) });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code });
      await sleep(60);
    };
    const box = (selector) => run(`const r = document.querySelector('${selector}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const press = async (selector, text) => {
      const done = await run(`const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((x) => x.textContent.trim() === ${JSON.stringify(text)}); e?.click(); return !!e;`);
      if (!done) throw new Error(`there is no "${text}" in ${selector}`);
      await sleep(120);
    };
    const tool = (name) => press('.panel-left .trim-tools .chip', name);
    const inspector = () => run("return document.querySelector('.panel-right .panel-body').innerText");
    const fieldOf = (label) => `[...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === ${JSON.stringify(label)})`;
    const value = (label) => run(`const f = ${fieldOf(label)}; return f?.querySelector('input, select')?.value ?? f?.querySelector('[aria-checked]')?.getAttribute('aria-checked');`);
    const type = async (label, text) => {
      await run(`const i = ${fieldOf(label)}.querySelector('input'); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event('change'));`);
      await sleep(120);
    };
    const flip = async (label) => {
      await run(`${fieldOf(label)}.querySelector('[role=switch]').click()`);
      await sleep(150);
    };
    const roomPixels = () => run("return [...document.querySelectorAll('canvas')].find((c) => c.closest('.view-room'))?.toDataURL() ?? ''");

    // Two pieces side by side on the table, a button on the first and a zipper between them.
    await open('lang=en&theme=dark&layout=both');
    const [tx, ty, tw, th] = await box('.view-table');
    const at = (u, v) => [tx + tw * u, ty + th * v];
    for (const [a, b] of [[at(0.2, 0.2), at(0.5, 0.7)], [at(0.6, 0.2), at(0.9, 0.7)]]) {
      await key('m', 'KeyM');
      await drag(a, b);
    }
    await key('b', 'KeyB');
    await tool('Button');
    await click(at(0.35, 0.3));
    await tool('Select');
    await click(at(0.35, 0.3));
    check('a button has a frozen switch, off', (await value('Frozen')) === 'false', await value('Frozen'));
    await flip('Frozen');
    check('and it freezes', (await value('Frozen')) === 'true', await value('Frozen'));
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'z', code: 'KeyZ', modifiers: 2 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'z', code: 'KeyZ', modifiers: 2 });
    await sleep(150);
    await click(at(0.35, 0.3));
    check('undone, it is not frozen', (await value('Frozen')) === 'false', await value('Frozen'));
    await flip('Frozen');

    await tool('Zipper');
    await click(at(0.2, 0.45));
    await click(at(0.9, 0.45));
    check('a zipper is made', /Slider at/.test(await inspector()), (await inspector()).slice(0, 80));
    await type('Slider at', '0.5');
    await flip('Frozen');
    check('a zipper freezes', (await value('Frozen')) === 'true');
    await tool('Select');

    // Its hardware in the fitting room, seen from the front and close.
    await key('1', 'Digit1');
    await sleep(300);
    const [rx, ry, rw, rh] = await box('.view-room');
    for (let i = 0; i < 4; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: rx + rw * 0.5, y: ry + rh * 0.45, deltaX: 0, deltaY: -120 });
    await sleep(300);
    await picture('zipper-hardware');
    let before = await roomPixels();
    for (const part of ['Slider', 'Puller', 'Stoppers']) {
      check(`its ${part.toLowerCase()} is shown`, (await value(part)) === 'true', await value(part));
      await flip(part);
      await sleep(300);
      const now = await roomPixels();
      check(`hidden, the ${part.toLowerCase()} leaves the room`, (await value(part)) === 'false' && now !== before);
      before = now;
    }
    await picture('zipper-bare');
    await flip('Slider');
    await flip('Puller');
    await flip('Stoppers');

    // Draped, the frozen one stays as it was and the rest falls.
    await key(' ', 'Space');
    await sleep(2500);
    await key(' ', 'Space');
    await sleep(300);
    await picture('frozen-draped');
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/trims-sim-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
