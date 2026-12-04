// Puckering in a real browser, used as a person would: builds nothing (run "npm run build" first) and
// needs the Chrome that is installed.
//
//   node tools/pucker-check.mjs
//
// On rectangles drawn by hand: puckering put along an edge and a seam, its band seen close in the
// fitting room, its style and its own properties changed, its ends dragged and the whole slid along its
// edge on the table. Pictures are left in out/pucker-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'pucker-check');
const PORT = 10900 + (process.pid % 500);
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

    // A small piece, framed close in the fitting room.
    await open('lang=en&theme=light&layout=both');
    const [tx, ty, tw, th] = await box('.view-table');
    const at = (u, v) => [tx + tw * u, ty + th * v];
    await key('m', 'KeyM');
    await drag(at(0.35, 0.35), at(0.6, 0.55));
    await run("document.querySelector('.panel-left .list-row').click()");
    await sleep(150);
    await display();
    await press('button', 'Frame selected');
    await display();
    await sleep(500);
    const bare = await roomPixels();

    // Puckering along the bottom edge, with the tool.
    await key('b', 'KeyB');
    await tool('Puckering');
    check('the tool says what it does', /pucker all of it/.test(await run("return document.querySelector('.help-card')?.innerText ?? ''")));
    await click(at(0.47, 0.55));
    check('a click on an edge puckers it', /Puckering 1/.test((await list()).join(' | ')) && (await value('Name')) === 'Puckering 1', (await list()).join(' | '));
    await sleep(600);
    check('its band is seen in the fitting room', (await roomPixels()) !== bare);
    await picture('cotton');

    // Its style: denim, then typed over.
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Default puckering')).click()");
    await sleep(150);
    const cotton = await roomPixels();
    await run(`const s = ${fieldOf('Fabric')}.querySelector('select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change'));`);
    await sleep(500);
    check('denim brings its own width', (await value('Width')) === '14.0', await value('Width'));
    check('and the room changes with it', (await roomPixels()) !== cotton);
    await picture('denim');
    await type('Density', '30');
    await type('Height', '2');
    check('density and height are typed', (await value('Density')) === '30.0' && (await value('Height')) === '2.0');
    await press('.panel-right .seg button', 'Outside');
    await sleep(500);
    await picture('dense');
    const dense = await roomPixels();

    // The puckering itself.
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Puckering 1')).click()");
    await sleep(150);
    await type('Away from the line', '8');
    check('moved away from its line', (await value('Away from the line')) === '8.0');
    await flip('Width in the offset');
    await type('Off the cloth', '1');
    check('its offset counts its width and it stands off the cloth', (await value('Width in the offset')) === 'true' && (await value('Off the cloth')) === '1.0');
    await sleep(500);
    check('the room shows it moved', (await roomPixels()) !== dense);
    await type('Name', 'Hem');
    check('it is renamed', /Hem/.test((await list()).join(' | ')));
    await press('.panel-right button', 'Give it a new style');
    check('a new style is made and given', (await list()).some((r) => r.startsWith('Puckering 1')), (await list()).join(' | '));
    await run(`const s = ${fieldOf('Style')}.querySelector('select'); s.selectedIndex = 0; s.dispatchEvent(new Event('change'));`);
    check('its style is chosen from the list', (await run(`return ${fieldOf('Style')}.querySelector('select').selectedIndex`)) === 0);
    await flip('Start to outline');
    await flip('End to outline');
    check('its ends are carried to the outline', (await value('Start to outline')) === 'true' && (await value('End to outline')) === 'true');

    // Styles: one added, copied, renamed, put back, given, saved.
    const styles = () => run("return [...document.querySelectorAll('.panel-left .list-head')].find((e) => e.textContent.startsWith('Puckering styles'))");
    await run("[...document.querySelectorAll('.panel-left .list-head')].find((e) => e.textContent.startsWith('Puckering styles')).querySelector('.tools .icon-btn:last-child').click()");
    await sleep(150);
    check('a style is added', (await list()).some((r) => r.startsWith('Puckering 2')), (await list()).join(' | '));
    await type('Name', 'Tight');
    check('and renamed', (await list()).some((r) => r.startsWith('Tight')));
    await type('Width', '25');
    await press('.panel-right button', 'Reset');
    check('put back as the default makes them', (await value('Width')) === '10.0', await value('Width'));
    const rowsBefore = (await list()).length;
    await press('.panel-right button', 'Copy');
    check('copied', (await list()).length === rowsBefore + 1 && (await list()).some((r) => r.startsWith('Puckering 2')), (await list()).join(' | '));
    await press('.panel-right button', 'Save…');
    check('saved to a file with no error', errors.length === 0, errors.join(' | '));
    void styles;
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Tight')).click()");
    await sleep(150);
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Hem')).click()");
    await sleep(150);
    await run("[...document.querySelectorAll('.panel-left button')].find((b) => b.textContent.startsWith('Give it') && b.textContent.includes('Tight'))?.click()");
    await sleep(150);
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((e) => e.textContent.startsWith('Hem')).click()");
    await sleep(150);
    check('a style is given from the list', (await run(`const s = ${fieldOf('Style')}.querySelector('select'); return s.options[s.selectedIndex].textContent`)) === 'Tight', await run(`const s = ${fieldOf('Style')}.querySelector('select'); return s.options[s.selectedIndex].textContent`));

    // On the table: its end dragged, then the whole slid along its edge.
    await tool('Select');
    await click(at(0.47, 0.55));
    const before = await tablePixels();
    await drag(at(0.6, 0.55), at(0.52, 0.55));
    const after = await tablePixels();
    check('its end is dragged along the edge', after !== before);
    await drag(at(0.42, 0.55), at(0.46, 0.55));
    check('the whole is slid along its edge', (await tablePixels()) !== after);
    await picture('table');
    // Part of an edge, dragged along it with the tool.
    await key('b', 'KeyB');
    await tool('Puckering');
    const many = (await list()).length;
    await drag(at(0.35, 0.4), at(0.35, 0.5));
    check('a drag along an edge puckers a part of it', (await list()).length === many + 1, (await list()).join(' | '));
    await press('.panel-right button', 'Delete');
    check('and it is deleted', (await list()).length === many);

    // A seam: a second piece sewn to the first, puckered on both sides.
    await key('m', 'KeyM');
    await drag(at(0.65, 0.35), at(0.85, 0.55));
    await key('s', 'KeyS');
    await click(at(0.6, 0.45));
    await click(at(0.65, 0.45));
    await key('b', 'KeyB');
    await tool('Pucker a seam');
    await click(at(0.6, 0.45));
    check('both sides of a seam pucker', /2 selected/i.test(await inspector()), (await inspector()).slice(0, 60));
    await press('.panel-right button', 'Select alike');
    check('those like it are selected', /2 selected/i.test(await inspector()));
    // All of it hidden and shown.
    const leftField = "[...document.querySelectorAll('.panel-left .field')].find((e) => e.querySelector('.field-label').textContent === 'Show puckering')";
    const shown = await roomPixels();
    await run(`${leftField}.querySelector('[role=switch]').click()`);
    await sleep(500);
    check('all puckering can be hidden', (await run(`return ${leftField}.querySelector('[role=switch]').getAttribute('aria-checked')`)) === 'false' && (await roomPixels()) !== shown);
    await run(`${leftField}.querySelector('[role=switch]').click()`);
    // In Spanish.
    await open('lang=es&theme=light&layout=both');
    await key('b', 'KeyB');
    check('the tools speak Spanish', /Frunce/.test(await run("return document.querySelector('.panel-left').innerText")));
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/pucker-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
