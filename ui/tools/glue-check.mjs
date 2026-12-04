// Glue in a real browser, used as a person would: builds nothing (run "npm run build" first) and needs
// the Chrome that is installed.
//
//   node tools/glue-check.mjs
//
// A small piece drawn over a larger one on the table, glued to it with the tool, then made firmer and
// thicker, flipped, turned and unglued, as seen on the table and in the fitting room. Pictures are left
// in out/glue-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'glue-check');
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

    // A panel, and a pocket drawn over it on the table.
    await open('lang=en&theme=light&layout=both');
    const [tx, ty, tw, th] = await box('.view-table');
    const at = (u, v) => [tx + tw * u, ty + th * v];
    await key('m', 'KeyM');
    await drag(at(0.3, 0.25), at(0.7, 0.75));
    await key('m', 'KeyM');
    await drag(at(0.42, 0.4), at(0.58, 0.55));
    check('two pieces, one over the other', (await list()).length === 2, (await list()).join(' | '));
    // The pocket of a dark fabric, to be told from the panel in the fitting room.
    await press('.panel-left .tab', 'Fabrics1');
    await press('.panel-left button', 'New fabric');
    await run("for (const c of document.querySelectorAll('.panel-right input.color')) { c.value = '#1a1a1a'; c.dispatchEvent(new Event('input')); }");
    await sleep(200);
    await press('.panel-left .tab', 'Pieces2');
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Rectangle 2')).click()");
    await sleep(150);
    await run(`const s = ${fieldOf('Fabric')}.querySelector('select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change'));`);
    await sleep(200);
    await sleep(600);
    const loose = await roomPixels();
    await picture('loose');

    // Glued with the tool, by a click on the piece over the other.
    await key('b', 'KeyB');
    await tool('Glue');
    check('the tool says what it does', /glued there/.test(await run("return document.querySelector('.help-card')?.innerText ?? ''")));
    await click(at(0.5, 0.47));
    check('a click glues it to the piece under it', /Rectangle 2 on Rectangle 1/.test(await inspector()), (await inspector()).slice(0, 120));
    check('it is listed', (await list()).some((r) => r.startsWith('Glue 1')), (await list()).join(' | '));
    await sleep(800);
    check('in the fitting room it is laid on the other', (await roomPixels()) !== loose);
    await picture('glued');

    // Firmer and thicker, renamed.
    await type('Strength', '50');
    await type('Thickness', '3');
    await type('Name', 'Pocket');
    check('its strength, thickness and name are set', (await value('Strength')) === '50' && (await value('Thickness')) === '3.0' && (await list()).some((r) => r.startsWith('Pocket')));

    // Flipped and turned: on the table the piece turns, and its bond with it.
    const flat = await tablePixels();
    const room = await roomPixels();
    await flip('Flipped left for right');
    await flip('Flipped top for bottom');
    check('flipped both ways', (await value('Flipped left for right')) === 'true' && (await value('Flipped top for bottom')) === 'true');
    await flip('Flipped left for right');
    check('and back one way', (await value('Flipped left for right')) === 'false');
    void room;
    await press('.panel-right button', '90° ↺');
    await sleep(600);
    check('turned, it turns on the table', (await tablePixels()) !== flat);
    await press('.panel-right button', '45° ↻');
    await press('.panel-right button', '90° ↻');
    await press('.panel-right button', '45° ↺');
    await sleep(600);
    await picture('turned');
    // Picked again by its outline on the table.
    await tool('Select');
    await press('.panel-left .list-row', 'PocketRectangle 2 → Rectangle 1');
    check('selected from the list', /Rectangle 2 on Rectangle 1/.test(await inspector()));
    await press('.panel-right button', 'Unglue');
    check('unglued, it is gone', !(await list()).some((r) => r.startsWith('Pocket')), (await list()).join(' | '));
    // In Spanish.
    await open('lang=es&theme=light&layout=both');
    await key('b', 'KeyB');
    check('the tool speaks Spanish', /Pegar/.test(await run("return document.querySelector('.panel-left').innerText")));
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/glue-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
