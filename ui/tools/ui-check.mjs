// The window in a real browser, used as a person would: it builds nothing (run "npm run build"
// first) and needs the Chrome that is installed.
//
//   node tools/ui-check.mjs
//
// At a row of widths, in both languages, no text may be cut without an ellipsis and no two parts of
// the frame may overlap. Then the panels are resized, folded and brought back, and a piece is drawn
// with the pen and edited. Pictures are left in out/ui-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'ui-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9400 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(`${what}${detail ? `: ${detail}` : ''}`);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

/** What is wrong with the layout as it stands, in words. */
const INSPECT = `
  const shown = (e) => e.offsetParent !== null && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const bad = [];
  for (const e of document.querySelectorAll('button, .view-title, .panel-title, .field-label, .help-card p, .status-line, .section-head, kbd')) {
    if (!shown(e)) continue;
    const s = getComputedStyle(e);
    const cut = e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis' && s.display !== 'inline';
    if (cut) bad.push('cut: ' + (e.className || e.tagName) + ' "' + e.textContent.slice(0, 30) + '"');
  }
  const groups = ['.header > *', '.header-side > *, .header-mid', '.bottom > *, .bottom-centre > *', '.view-table > .ov', '.view-room > .ov', '.tabs > *', '.panel-left .panel-head > *', '.panel-right .panel-head > *', '.panel, .views', '.tool-bar > .icon-btn'];
  for (const g of groups) {
    const all = [...document.querySelectorAll(g)].filter(shown);
    all.forEach((a, i) => all.slice(i + 1).forEach((b) => {
      if (a.contains(b) || b.contains(a)) return;
      const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
      const x = Math.min(p.right, q.right) - Math.max(p.left, q.left);
      const y = Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top);
      if (x > 1 && y > 1) bad.push('overlap: ' + a.className + ' / ' + b.className);
    }));
  }
  for (const e of document.querySelectorAll('.view .ov, .view .ov button')) {
    if (!shown(e)) continue;
    const [r, v] = [e.getBoundingClientRect(), e.closest('.view').getBoundingClientRect()];
    if (r.right > v.right + 1 || r.bottom > v.bottom + 1 || r.left < v.left - 1 || r.top < v.top - 1) bad.push('outside its view: ' + e.className + ' ' + (e.title || ''));
  }
  for (const e of document.querySelectorAll('.header *, .bottom *, .ov')) {
    if (!shown(e)) continue;
    const r = e.getBoundingClientRect();
    if (r.right > innerWidth + 1 || r.left < -1) bad.push('outside: ' + (e.className.baseVal ?? e.className));
  }
  return [...new Set(bad)];
`;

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
    // A changed garment asks before it is left: here it is always left.
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    await send('Page.enable');
    const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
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
    const click = (x, y, extra) => drag([x, y], [x, y], extra);
    const key = async (k, code = k, extra = {}) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(60);
    };
    const box = (selector) => run(`const r = document.querySelector('${selector}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);

    for (const lang of ['es', 'en']) {
      for (const [width, height] of [[1920, 1080], [1440, 900], [1180, 800], [1060, 760], [900, 700], [760, 900], [600, 900], [390, 800]]) {
        await size(width, height);
        for (const layout of ['both', 'table']) {
          await open(`block=t-shirt&lang=${lang}&layout=${layout}&theme=dark&tool=direct`);
          const bad = await run(INSPECT);
          check(`${lang} ${width} x ${height} ${layout}: nothing cut, nothing on top of anything`, bad.length === 0, bad.join(' | '));
          if (lang === 'es') await picture(`${width}-${layout}`);
        }
      }
    }

    await size(1440, 900);
    await open('block=t-shirt&lang=es&theme=dark&layout=both');
    let [x, , w] = await box('.panel-left');
    await drag([x + w, 400], [x + w + 90, 400]);
    check('the left panel is resized by its edge', Math.abs((await box('.panel-left'))[2] - w - 90) < 3);
    [x, , w] = await box('.panel-right');
    await drag([x, 400], [x - 60, 400]);
    check('the right panel too', Math.abs((await box('.panel-right'))[2] - w - 60) < 3);
    const table = (await box('.view-table'))[2];
    const [sx, sy, sw] = await box('.view-splitter');
    await drag([sx + sw / 2, sy + 200], [sx + sw / 2 - 100, sy + 200]);
    check('the line between the views moves', Math.abs((await box('.view-table'))[2] - table + 100) < 4);
    check('with the panels resized, nothing is cut', (await run(INSPECT)).length === 0, (await run(INSPECT)).join(' | '));
    await run('document.activeElement?.blur()');
    await key('Tab');
    check('Tab folds both panels into rails', (await box('.panel-left'))[2] < 50 && (await box('.panel-right'))[2] < 50);
    await picture('folded');
    await key('Tab');
    check('and brings them back as they were', (await box('.panel-left'))[2] > 300);
    await open('block=t-shirt&lang=es&theme=dark&layout=both');
    check('the widths are remembered', (await box('.panel-left'))[2] > 300);
    await run("document.querySelector('.brand').click()");
    check('the options open from the mark', (await run("return document.querySelectorAll('.menu .menu-item').length")) > 15);
    await picture('menu');
    await key('Escape');

    // Drawing on an empty table.
    await open('lang=es&theme=dark&layout=table');
    const rows = () => run("return document.querySelectorAll('.panel-left .list-row').length");
    const [tx, ty, tw, th] = await box('.view-table');
    const at = (u, v) => [tx + tw * u, ty + th * v];
    await key('p', 'KeyP');
    await click(...at(0.35, 0.3));
    await click(...at(0.65, 0.3));
    await drag(at(0.7, 0.6), at(0.62, 0.78));
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at(0.4, 0.75)[0], y: at(0.4, 0.75)[1] });
    await picture('pen');
    await click(...at(0.35, 0.7));
    await click(...at(0.35, 0.3));
    check('the pen draws a piece and closes it on its first point', (await rows()) === 1);
    await picture('drawn');
    const size3 = () => run("return [...document.querySelectorAll('.panel-right .readout')].map((e) => e.textContent).join(' ')");
    await key('a', 'KeyA');
    await click(...at(0.5, 0.5));
    const before = await size3();
    await drag(at(0.35, 0.7), at(0.25, 0.8));
    await run("document.querySelector('.panel-left .list-row').click()");
    check('direct selection moves a point', (await size3()) !== before, before);
    const moved = await size3();
    await key('k', 'KeyK');
    await drag(at(0.5, 0.3), at(0.5, 0.18));
    await run("document.querySelector('.panel-left .list-row').click()");
    check('a straight edge is curved by dragging it', (await size3()) !== moved, moved);
    await picture('edited');
    await key('z', 'KeyZ', { modifiers: 2 });
    await run("document.querySelector('.panel-left .list-row').click()");
    check('one undo takes the whole drag back', (await size3()) === moved, `${await size3()} / ${moved}`);

    // Sewing part of an edge, and one edge to two.
    await open('lang=es&theme=dark&layout=table');
    const rect = async (a, b) => {
      await key('m', 'KeyM');
      await drag(a, b);
    };
    await rect(at(0.25, 0.2), at(0.4, 0.8));
    await rect(at(0.5, 0.2), at(0.6, 0.45));
    await rect(at(0.5, 0.55), at(0.6, 0.8));
    check('three pieces are drawn', (await rows()) === 3, String(await rows()));
    const seams = async () => Number(await run("return document.querySelectorAll('.tab .count')[1].textContent"));
    await key('s', 'KeyS');
    await drag(at(0.4, 0.3), at(0.4, 0.42));
    await click(...at(0.5, 0.3));
    check('part of an edge is sewn by dragging along it', (await seams()) === 1);
    check('the seam says how long its stretch is', /\d/.test(await run("return document.querySelector('.panel-right .readout').textContent")));
    await picture('seam-part');
    await key('z', 'KeyZ', { modifiers: 2 });
    await click(...at(0.4, 0.5));
    await click(...at(0.5, 0.68), { modifiers: 8 });
    await click(...at(0.5, 0.3), { modifiers: 8 });
    await picture('seam-row-picking');
    await run('document.activeElement?.blur()');
    await key('Enter');
    check('one edge is sewn to two', (await seams()) === 2, String(await seams()));
    await key('v', 'KeyV');
    await click(...at(0.3, 0.6));
    await click(...at(0.55, 0.33), { modifiers: 8 });
    check('two pieces picked are arranged together', /2 piezas/.test(await run("return document.querySelector('.panel-right .panel-title').textContent")));
    await picture('several');

    // Inside a piece: a line with the pen, a hole, a fold, and the piece cut along the line.
    await open('lang=es&theme=dark&layout=both');
    const [ix, iy, iw, ih] = await box('.view-table');
    const spot = (u, v) => [ix + iw * u, iy + ih * v];
    await rect(spot(0.3, 0.2), spot(0.85, 0.8));
    await key('i', 'KeyI');
    await key('p', 'KeyP');
    await click(...spot(0.3, 0.45));
    check('drawing inside starts on a piece', (await run("return document.querySelector('.toast')?.textContent ?? ''")) === '');
    await drag(spot(0.55, 0.5), spot(0.65, 0.45));
    await click(...spot(0.85, 0.45));
    await run('document.activeElement?.blur()');
    await key('Enter');
    const titled = () => run("return document.querySelector('.panel-right .panel-title').textContent");
    check('Enter ends a line inside the piece', (await titled()) === 'Línea interna', await titled());
    await key('l', 'KeyL');
    await drag(spot(0.4, 0.58), spot(0.6, 0.72));
    check('an ellipse is drawn inside', (await titled()) === 'Figura interna' && (await rows()) === 1, await titled());
    await run("[...document.querySelectorAll('.panel-right .field')].find((f) => f.textContent.startsWith('Agujero')).querySelector('button, input').click()");
    await picture('inside');
    check('with lines inside, nothing is cut', (await run(INSPECT)).length === 0, (await run(INSPECT)).join(' | '));
    await key('v', 'KeyV');
    await click(...spot(0.8, 0.456));
    check('a line is picked with the selection tool', (await titled()) === 'Línea interna', await titled());
    await run("[...document.querySelectorAll('.panel-right .btn, .panel-right button')].find((b) => b.textContent === 'Cortar y coser').click()");
    check('the piece is cut along it and sewn back', (await rows()) === 2 && (await seams()) >= 1, `${await rows()} ${await seams()}`);
    await picture('cut');
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/ui-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
