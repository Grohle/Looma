// Lacing in a real browser, used as a person would: builds nothing (run "npm run build" first) and needs
// the Chrome that is installed.
//
//   node tools/lace-check.mjs
//
// A panel drawn on the table, six holes cut in it with the ellipse tool, and a cord laced through them
// with the lacing tool: picked in order and finished on the last, then arced further, turned round at a
// hole, draped, laced again with Enter and deleted. Pictures are left in out/lace-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'lace-check');
const PORT = 11400 + (process.pid % 500);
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

    const list = () => run("return [...document.querySelectorAll('.panel-left .list-row')].map((e) => e.textContent)");
    const tablePixels = () => run("return [...document.querySelectorAll('canvas')][0].toDataURL()");
    const display = async () => {
      await run(`[...document.querySelectorAll('button')].find((b) => b.title === 'Display' || b.getAttribute('aria-label') === 'Display')?.click()`);
      await sleep(200);
    };

    const pieces = () => run("return [...document.querySelectorAll('.panel-left .tab')].find((e) => e.textContent.startsWith('Pieces'))?.querySelector('.count')?.textContent ?? ''");
    const help = () => run("return document.querySelector('.help-card')?.innerText ?? ''");

    // A panel, frozen so that it stays where it is, with six holes in two columns.
    await open('lang=en&theme=light&layout=both');
    const [tx, ty, tw, th] = await box('.view-table');
    const at = (u, v) => [tx + tw * u, ty + th * v];
    await key('m', 'KeyM');
    await drag(at(0.3, 0.25), at(0.62, 0.75));
    const holes = [
      [0.42, 0.6],
      [0.5, 0.6],
      [0.42, 0.5],
      [0.5, 0.5],
      [0.42, 0.4],
      [0.5, 0.4],
    ];
    // Drawn inside the piece.
    await key('i', 'KeyI');
    for (const [u, v] of holes) {
      await key('l', 'KeyL');
      await drag(at(u - 0.01, v - 0.01), at(u + 0.01, v + 0.01));
      await flip('Hole');
    }
    check('six holes are cut in the panel', (await value('Hole')) === 'true' && (await pieces()) === '1', await pieces());
    await key('i', 'KeyI');
    await click(at(0.33, 0.3));
    await flip('Frozen');
    check('the panel is frozen', (await value('Frozen')) === 'true');
    await picture('holes');

    // The lacing tool: the holes picked in order, numbered on the table, and the last picked again.
    await key('b', 'KeyB');
    await tool('Lacing');
    check('the tool says what it does', /Click the holes the cord goes through/.test(await help()), await help());
    const before = await tablePixels();
    for (const [u, v] of holes) await click(at(u, v));
    check('the holes picked are counted', /6 holes picked/.test(await help()), await help());
    check('and numbered on the table', (await tablePixels()) !== before);
    await picture('picked');
    const room = await roomPixels();
    await click(at(...holes.at(-1)));
    await sleep(600);
    check('picked again, the last one laces the cord', /Lacing/i.test(await inspector()) && /6\. Rectangle 1/.test(await inspector()), (await inspector()).slice(0, 300));
    check('the cord is a piece of the garment', (await pieces()) === '2', await pieces());
    check('it is listed', (await list()).some((r) => r.startsWith('Lacing 1') && r.includes('6 holes')), (await list()).join(' | '));
    check('it is laid through the holes in the fitting room', (await roomPixels()) !== room);
    await picture('laced');

    // Arced further off the cloth, and turned round at the second hole.
    const straight = await roomPixels();
    await type('Curvature', '90');
    check('its curvature is set', (await value('Curvature')) === '90');
    await sleep(400);
    check('and the cord is laid again', (await roomPixels()) !== straight);
    const second = () => run("return [...document.querySelectorAll('.lace-hole')][1]?.innerText ?? ''");
    check('the second hole is gone through down from the face', /Down from the face/.test(await second()), await second());
    await run("[...document.querySelectorAll('.lace-hole')][1].querySelector('button').click()");
    await sleep(300);
    check('reversed, up from the back', /Up from the back/.test(await second()), await second());
    await picture('reversed');

    // The cord of a dark fabric, to be told from the panel: it is a piece like any other.
    await press('.panel-right button', 'Select the cord');
    check('its cord is a piece to edit', /Fabric/.test(await inspector()));
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left button', 'New fabric');
    await run("for (const c of document.querySelectorAll('.panel-right input.color')) { c.value = '#1a1a1a'; c.dispatchEvent(new Event('input')); }");
    await sleep(200);
    await press('.panel-left .tab', 'Pieces2');
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Lacing 1')).click()");
    await sleep(150);
    await run(`const s = ${fieldOf('Fabric')}.querySelector('select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change'));`);
    await sleep(300);
    await picture('dark');

    // Chosen again by a click on its cord on the table, with the lacing tool: it lies beside the panel.
    await key('b', 'KeyB');
    await tool('Lacing');
    let chosen = false;
    for (let v = 0.49; v < 0.51 && !chosen; v += 0.002) {
      await click(at(0.85, v));
      chosen = /6\. Rectangle 1/.test(await inspector());
    }
    check('a click on the cord chooses its lacing', chosen, (await inspector()).slice(0, 200));

    // Draped: the panel stays, the cord hangs from its holes.
    const laid = await roomPixels();
    await key(' ', 'Space');
    await sleep(4000);
    await key(' ', 'Space');
    await sleep(400);
    check('draped, the cord hangs', (await roomPixels()) !== laid);
    await picture('draped');
    // Seen close: the wheel over the holes.
    const [rx, ry, rw, rh] = await box('.view-room');
    for (let i = 0; i < 8; i++) {
      await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: rx + rw * 0.47, y: ry + rh * 0.45, deltaX: 0, deltaY: -240 });
      await sleep(80);
    }
    await sleep(400);
    await picture('close');


    // Laced again with Enter, through two holes, then deleted with its cord.
    await click(at(...holes[0]));
    await click(at(...holes[1]));
    await key('Enter');
    check('Enter laces the holes picked', (await list()).some((r) => r.startsWith('Lacing 2') && r.includes('2 holes')), (await list()).join(' | '));
    check('a second cord', (await pieces()) === '3', await pieces());
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Lacing 2')).click()");
    await sleep(150);
    await press('.panel-right button', 'Delete lacing and cord');
    check('deleted, its cord goes with it', (await pieces()) === '2' && !(await list()).some((r) => r.startsWith('Lacing 2')));
    // In Spanish.
    await open('lang=es&theme=light&layout=both');
    await key('b', 'KeyB');
    check('the tool speaks Spanish', /Cordón/.test(await run("return document.querySelector('.panel-left').innerText")));
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/lace-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
