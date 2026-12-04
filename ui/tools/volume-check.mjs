// Volume measures in a real browser, used as a person would: builds nothing (run "npm run build" first)
// and needs the Chrome that is installed.
//
//   node tools/volume-check.mjs
//
// The pieces of a T-shirt as it hangs chosen on the table and measured from the tape measure card: its
// litres, the mesh drawn in the fitting room, grown, given a target and a tolerance in litres and in
// percent, reset, renamed and deleted. Pictures are left in out/volume-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'volume-check');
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
    const click = async (p, more = {}) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p[0], y: p[1], ...more });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: p[0], y: p[1], button: 'left', buttons: 1, clickCount: 1, ...more });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: p[0], y: p[1], button: 'left', buttons: 0, clickCount: 1, ...more });
      await sleep(60);
    };
    const key = async (k, code = k, more = {}) => {
      await run('document.activeElement?.blur()');
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...more, ...(k.length === 1 && !more.modifiers ? { text: k } : {}) });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...more });
      await sleep(60);
    };
    const box = (selector) => run(`const r = document.querySelector('${selector}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const press = async (selector, text) => {
      const done = await run(`const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((x) => x.textContent.trim() === ${JSON.stringify(text)}); e?.click(); return !!e;`);
      if (!done) throw new Error(`there is no "${text}" in ${selector}`);
      await sleep(120);
    };
    const roomPixels = () => run("return [...document.querySelectorAll('canvas')].find((c) => c.closest('.view-room'))?.toDataURL() ?? ''");

    const card = () => run("return document.querySelector('.room-card, .card-body, .view-room')?.innerText ?? ''");
    const cardField = (label) => `[...document.querySelectorAll('.measure-detail .field')].find((e) => e.querySelector('.field-label').textContent === ${JSON.stringify(label)})`;
    const cardValue = (label) => run(`const f = ${cardField(label)}; return f?.querySelector('input, select')?.value ?? f?.querySelector('.readout')?.textContent ?? f?.querySelector('[aria-pressed=true], [aria-checked=true]')?.textContent;`);
    const cardType = async (label, text) => {
      await run(`const i = ${cardField(label)}.querySelector('input'); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event('change'));`);
      await sleep(200);
    };
    const litres = async () => Number.parseFloat((await cardValue('Volume')) ?? 'NaN');

    // A T-shirt as it hangs, and the tape measure card open over the room.
    await open('block=t-shirt&lang=en&theme=light&layout=both&settle=1&view=front');
    await sleep(800);
    await run(`[...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Tape measure' || b.title === 'Tape measure')?.click()`);
    await sleep(300);
    check('the card offers to measure a volume', /Measure volume/.test(await card()), (await card()).slice(0, 200));
    check('which waits for pieces to be chosen', await run("return [...document.querySelectorAll('button')].find((b) => b.textContent === 'Measure volume')?.disabled === true"));
    const before = await roomPixels();
    await picture('start');
    // Every piece found on the table by a click (past the tools down its side), then all chosen: the
    // first, and the rest with Shift.
    const [tx, ty, tw, th] = await box('.view-table');
    const pieces = new Map();
    const names = await run("return [...document.querySelectorAll('.panel-left .list-row .row-name')].map((e) => e.textContent)");
    const nameNow = () => run(`return [...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === 'Name')?.querySelector('input')?.value ?? ''`);
    for (let v = 0.15; v < 0.8; v += 0.03) {
      for (let u = 0.13; u < 0.97; u += 0.05) {
        const p = [tx + tw * u, ty + th * v];
        await click(p);
        await sleep(150);
        const name = await nameNow();
        if (names.includes(name) && !pieces.has(name)) pieces.set(name, p);
      }
    }
    const total = (await run("return document.querySelectorAll('.panel-left .tab .count')[0]?.textContent ?? ''"));
    check('every piece is found on the table', pieces.size === Number(total) && pieces.size > 1, `${[...pieces.keys()].join(', ')} of ${total}`);
    const spots = [...pieces.values()];
    await click(spots[0]);
    await sleep(150);
    for (const p of spots.slice(1)) {
      await click(p, { modifiers: 8 });
      await sleep(150);
    }
    await picture('chosen');
    await sleep(300);
    check('all the pieces are chosen', new RegExp(`${pieces.size} pieces`).test(await card()) && await run("return [...document.querySelectorAll('button')].find((b) => b.textContent === 'Measure volume')?.disabled === false"));
    await press('button', 'Measure volume');
    await sleep(600);
    const first = await litres();
    check('it says how many litres the shirt holds', first > 5 && first < 80, String(first));
    console.log(`the T-shirt holds ${first} L`);
    check('it is listed by name', /Volume 1/.test(await card()));
    check('its mesh is drawn in the fitting room', (await roomPixels()) !== before);
    await picture('measured');

    // Grown a tenth: a third more.
    await cardType('Mesh scale', '110');
    const grown = await litres();
    check('grown by a tenth it holds a third more', Math.abs(grown / first - 1.331) < 0.01, `${first} → ${grown}`);
    await picture('grown');
    // A target and a tolerance in litres, then the same as a share.
    await cardType('Target', String(Math.round(grown)));
    await cardType('Tolerance', '1');
    check('within a litre of a target near it', /Within the target/.test(await card()), (await card()).slice(-300));
    await cardType('Target', String(Math.round(grown) + 5));
    check('outside it when the target is five litres more', /Outside the target/.test(await card()));
    await press('.measure-detail button', '%');
    await cardType('Tolerance', '50');
    check('within half the target as a percentage', /Within the target/.test(await card()) && /%/.test(await run(`return ${cardField('Tolerance')}.innerText`)));
    // Back as measured, and renamed.
    await press('.measure-detail button', 'Reset');
    check('reset, it holds what was measured', Math.abs((await litres()) - first) < 0.01, String(await litres()));
    await cardType('Name', 'Body');
    check('renamed', /Body/.test(await card()));
    // Deleted, and brought back by undo as it was.
    const kept = await litres();
    await press('.measure-detail button', 'Delete');
    check('deleted, it is gone', !/Body/.test(await card()) && /No volumes yet/.test(await card()));
    await key('z', 'KeyZ', { modifiers: 2 });
    await sleep(300);
    await press('.list-row', '' + (await run("return [...document.querySelectorAll('.list-row')].find((e) => e.textContent.includes('Body'))?.textContent ?? 'none'")));
    check('undone, it is back as it was', /Body/.test(await card()) && Math.abs((await litres()) - kept) < 0.01);
    // In Spanish.
    await open('block=t-shirt&lang=es&theme=light&layout=both&view=front');
    await run(`[...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Cinta métrica' || b.title === 'Cinta métrica')?.click()`);
    await sleep(300);
    check('the card speaks Spanish', /Medir volumen/.test(await card()));
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/volume-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
