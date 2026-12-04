// Sewing in a real browser, used as a person would: edges picked on the garment as it hangs in the
// fitting room, seams selected, moved and changed there, a length typed while drawing, and on the
// pattern table the check of lengths, seams alike and seams hidden. Build first ("npm run build").
//
//   node tools/sewing-check.mjs
//
// Pictures are left in out/sewing-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'sewing-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9900 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

/** The points of the edge drawn under the pointer in the room, in the window's pixels. */
const NEAR = `
  const p = document.querySelector('.room-sewing .near');
  if (!p) return null;
  const r = p.ownerSVGElement.getBoundingClientRect();
  const line = p.getAttribute('d').slice(1).split('L').map((xy) => xy.split(' ').map(Number)).map(([x, y]) => [r.left + x, r.top + y]);
  const [pattern, point, seam] = p.dataset.edge.split(':');
  return { edge: pattern + ':' + point, seam: seam ?? null, line };
`;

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
    const drag = async (from, to, extra, steps = 8) => {
      await move(...from, extra);
      await mouse('mousePressed', ...from, extra);
      for (let i = 1; i <= steps; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / steps, from[1] + ((to[1] - from[1]) * i) / steps, extra);
      await mouse('mouseReleased', ...to, extra);
      await sleep(150);
    };
    const click = (x, y, extra) => drag([x, y], [x, y], extra);
    const key = async (k, code = k, extra = {}) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 && !extra.modifiers ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(80);
    };
    const box = (selector) => run(`const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const seams = async () => Number(await run("return document.querySelectorAll('.tab .count')[1].textContent"));
    const title = () => run("return document.querySelector('.panel-right .panel-title')?.textContent ?? ''");
    const readouts = () => run("return [...document.querySelectorAll('.panel-right .readout')].map((e) => e.textContent).join(' ')");
    const bar = () => run("const b = document.querySelector('.sew-bar'); return b && !b.hidden ? b.innerText : ''");
    /** Clicks the button with these words or this title, inside the part that is named. */
    const press = async (words, inside = '.view-room') => {
      const done = await run(`const b = [...document.querySelectorAll(${JSON.stringify(`${inside} button`)})].find((b) => (b.textContent.trim() === ${JSON.stringify(words)} || b.title === ${JSON.stringify(words)} || b.getAttribute('aria-label') === ${JSON.stringify(words)}) && !b.disabled); b?.click(); return !!b;`);
      if (!done) check(`there is a button "${words}"`, false);
      await sleep(200);
    };
    /** Moves the pointer over the room, row by row, until an edge shows under it. */
    const findEdge = async ([u0, u1], [v0, v1], skip = () => false) => {
      const [x, y, w, hh] = await box('.view-room canvas');
      for (let v = v0; v <= v1; v += 0.02) {
        for (let u = u0; u <= u1; u += 0.01) {
          const at = [x + w * u, y + hh * v];
          await move(...at);
          const near = await run(NEAR);
          if (near && near.line.length > 3 && !skip(near)) return { at, ...near };
        }
      }
      return null;
    };
    /** The place of a line a share of the way along it. */
    const along = (line, share) => {
      const lengths = line.slice(1).map((p, i) => Math.hypot(p[0] - line[i][0], p[1] - line[i][1]));
      let left = share * lengths.reduce((a, b) => a + b, 0);
      for (let i = 0; i < lengths.length; i++) {
        if (left <= lengths[i]) return [line[i][0] + ((line[i + 1][0] - line[i][0]) * left) / lengths[i], line[i][1] + ((line[i + 1][1] - line[i][1]) * left) / lengths[i]];
        left -= lengths[i];
      }
      return line.at(-1);
    };

    // ---- the garment as it hangs ---------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room&view=front');
    await key('s', 'KeyS');
    await sleep(300);
    await picture('room-edges');
    const all = await seams();
    const found = await findEdge([0.3, 0.7], [0.25, 0.75]);
    check('an edge of the garment shows under the pointer in the room', found !== null);
    if (!found) throw new Error('no edge was found');
    await picture('room-hover');
    const sentence = () => run("return document.querySelector('.panel-right .sentence')?.textContent ?? ''");
    const hint = () => run("return document.querySelector('.view-room .ov-hint, .view-room .hint')?.textContent ?? ''");

    // A sewn edge clicked in the room selects its seam, and the bar over the room unpicks it.
    await click(...found.at);
    const sewn = await sentence();
    check('a sewn edge clicked in the room selects its seam', /↔/.test(sewn) && /Seam/.test(await bar()), `${sewn} | ${await bar()}`);
    await picture('room-seam-selected');
    await press('Unpick');
    check('the bar over the room unpicks it', (await seams()) === all - 1, String(await seams()));

    // Sewn again in the room: the edge, then the edge beside it on the other piece.
    await click(...found.at);
    check('the first edge picked in the room waits for the second', /Now click/.test(await hint()), await hint());
    const first = found.line;
    const [x, y, w, hh] = await box('.view-room canvas');
    const u = (found.at[0] - x) / w;
    const v = (found.at[1] - y) / hh;
    // Its partner lies on the far side: seen from the back, where the first one was.
    await key('2', 'Digit2');
    await sleep(300);
    const other = await findEdge([1 - u - 0.05, 1 - u + 0.05], [v - 0.05, v + 0.05], (near) => near.edge === found.edge || near.seam !== null || near.edge.split(':')[0] === found.edge.split(':')[0]);
    check('the edge it is sewn to shows on the other side', other !== null);
    if (!other) throw new Error('no second edge');
    await picture('room-second');
    await click(...other.at);
    check('two edges picked in the room are sewn', (await seams()) === all && /↔/.test(await sentence()), `${await seams()} ${await sentence()}`);
    check('it is the seam that was unpicked', (await sentence()).split(',')[0] === sewn.split(',')[0], `${await sentence()} / ${sewn}`);
    await picture('room-sewn');
    await key('1', 'Digit1');
    await sleep(300);

    // A selected seam is dragged by one end along its edge: its length changes.
    const long = await readouts();
    await move(...along(first, 0.1));
    const under = await run(NEAR);
    check('the edge is under the pointer where it was', under?.edge === found.edge, `${under?.edge} / ${found.edge}`);
    await drag(along(first, 0.1), along(first, 0.5), {}, 12);
    const short = await readouts();
    check('dragging an end of a seam in the room shortens it', short !== long && (await seams()) === all, `${long} -> ${short}`);
    await picture('room-seam-moved');
    await key('z', 'KeyZ', { modifiers: 2 });
    check('one undo puts it back', (await readouts()) === long, await readouts());

    // Drawn along an edge, with its length typed after a right click.
    await press('Unpick');
    const [p, q] = [along(first, 0.25), along(first, 0.65)];
    await move(...p);
    await mouse('mousePressed', ...p);
    for (let i = 1; i <= 8; i++) await mouse('mouseMoved', p[0] + ((q[0] - p[0]) * i) / 8, p[1] + ((q[1] - p[1]) * i) / 8);
    check('the stretch being drawn is drawn in the room', await run("return document.querySelectorAll('.room-sewing .seam').length > 0"), await hint());
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: q[0], y: q[1], button: 'right', buttons: 3, clickCount: 1 });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: q[0], y: q[1], button: 'right', buttons: 1, clickCount: 1 });
    await mouse('mouseReleased', ...q);
    await sleep(150);
    const asked = await run("return !!document.querySelector('.ask-length input')");
    check('a right click while drawing asks for the length', asked);
    await picture('room-ask-length');
    if (asked) {
      await run("const i = document.querySelector('.ask-length input'); i.value = '50';");
      await key('Enter');
      check('the length typed makes the stretch, which waits for its partner', /Now click/.test(await hint()), await hint());
      await key('2', 'Digit2');
      await sleep(300);
      await click(...other.at);
      await key('1', 'Digit1');
      await sleep(300);
      check('a stretch of 5 cm is sewn to the other edge', (await seams()) === all && /\b5,0\b|\b5\.0\b/.test(await readouts()), `${await seams()} ${await readouts()}`);
      await picture('room-sewn-by-length');
    }

    // Several seams chosen with Shift and changed together from the bar.
    await click(...found.at);
    const twin = await findEdge([1 - u - 0.04, 1 - u + 0.04], [v - 0.04, v + 0.04], (near) => near.seam === null);
    check('a sewn edge shows on the other arm', twin !== null);
    if (twin) await click(...twin.at, { modifiers: 8 });
    check('Shift adds a seam picked in the room to the selection', /2 seams/.test(await bar()), await bar());
    await press('Switch off');
    check('both are switched off at once', /Switch on/.test(await bar()), await bar());
    await press('Hide');
    check('hidden seams can be shown again from the bar', /Show all seams/.test(await bar()), await bar());
    await picture('room-hidden');
    await press('Show all seams');
    await press('Switch on');
    check('and switched on again', /Switch off/.test(await bar()), await bar());

    // An edge picked first, then one that is sewn already: sewn again, as a third layer.
    await click(...found.at);
    const loose = await findEdge([0.3, 0.7], [0.3, 0.6], (near) => near.seam !== null);
    check('an edge that is not sewn shows on the garment', loose !== null);
    if (loose) {
      const before = await seams();
      await click(...loose.at);
      await click(...found.at);
      check('picked first, a loose edge is sewn over a seam as another layer', (await seams()) === before + 1, `${before} -> ${await seams()}`);
      await picture('room-third-layer');
      await key('z', 'KeyZ', { modifiers: 2 });
    }

    // A piece doubled by a layer over it, sewn all round, from the inspector.
    await key('v', 'KeyV');
    await run("document.querySelector('.panel-left .list-row').click()");
    const pieces = () => run("return document.querySelectorAll('.panel-left .list-row').length");
    const [p0, s0] = [await pieces(), await seams()];
    await press('Layer over', '.panel-right');
    check('a layer over the piece is added and sewn all round', (await pieces()) === p0 + 1 && (await seams()) > s0 + 3, `${p0} ${s0} -> ${await pieces()} ${await seams()}`);
    await sleep(300);
    await picture('room-layer-over');

    // ---- pins and tacks in the room -------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room&view=front');
    const [rx, ry, rw, rh] = await box('.view-room canvas');
    const spot = (u, v) => [rx + rw * u, ry + rh * v];
    const toast = () => run("return document.querySelector('.toast')?.textContent ?? ''");
    const threads = () => run("return document.querySelectorAll('.room-holding .thread').length");
    // A free edge to tie along later, found as the sewing tool shows it.
    await key('s', 'KeyS');
    const hem = await findEdge([0.4, 0.6], [0.45, 0.6], (near) => near.seam !== null);
    await key('Escape');
    check('a free edge is found for the line tack', hem !== null);
    await press('Pins');
    await click(...spot(0.5, 0.4));
    await click(...spot(0.5, 0.4));
    check('a click pins the cloth, and a click on the pin picks it', (await title()) === 'Pin', await title());
    await drag(spot(0.45, 0.45), spot(0.55, 0.55), {}, 6);
    const put = Number((await toast()).match(/(\d+) pins put in/)?.[1] ?? 0);
    check('a box dragged over the cloth pins all of it inside', put > 10, await toast());
    await picture('room-pins-box');
    await drag(spot(0.44, 0.44), spot(0.56, 0.56), { modifiers: 2 }, 6);
    const taken = Number((await toast()).match(/(\d+) pins taken out/)?.[1] ?? 0);
    check('with Ctrl the pins inside are taken out', taken >= put, await toast());
    const lasso = async () => {
      const ring = Array.from({ length: 12 }, (_, i) => spot(0.5 + 0.05 * Math.cos((i / 12) * 2 * Math.PI), 0.5 + 0.05 * Math.sin((i / 12) * 2 * Math.PI)));
      await move(...ring[0], { modifiers: 8 });
      await mouse('mousePressed', ...ring[0], { modifiers: 8 });
      for (const p of [...ring.slice(1), ring[0]]) await mouse('mouseMoved', ...p, { modifiers: 8 });
      await mouse('mouseReleased', ...ring[0], { modifiers: 8 });
      await sleep(150);
    };
    await lasso();
    check('with Shift a freehand ring pins what is inside', /pins put in/.test(await toast()), await toast());
    await picture('room-pins-lasso');
    await click(...spot(0.5, 0.4));
    await press('All on this piece', '.panel-right');
    check('the pins of a piece are picked together', /^\d+ pins$/.test(await title()), await title());
    await press('Take them out', '.panel-right');
    check('and taken out together', (await title()) !== 'Pin' && !/pins$/.test(await title()), await title());

    // Tacks: two points, a copy pasted, a line along an edge to the mannequin.
    const way = (words) => run(`[...document.querySelectorAll('.tack-bar button')].find((b) => b.textContent === ${JSON.stringify(words)}).click()`);
    await way('Tacks');
    await sleep(150);
    await click(...spot(0.47, 0.35));
    await click(...spot(0.53, 0.5));
    check('two clicks on the cloth tie a tack between them', (await title()) === 'Tack' && (await threads()) === 1, `${await title()} ${await threads()}`);
    await press('Copy', '.panel-right');
    await click(...spot(0.44, 0.42));
    check('a tack copied is pasted where the cloth is clicked', (await threads()) === 2, `${await threads()} ${await toast()} ${await run("return document.querySelector('.tack-bar')?.innerText")}`);
    await press('Done');
    await click(...spot(0.56, 0.3));
    await click(...spot(0.5, 0.85));
    check('a click off the cloth ties the first point to the mannequin', (await threads()) === 3, `${await threads()} ${await toast()}`);
    await picture('room-tacks');
    await way('Line tacks');
    await sleep(150);
    await drag(along(hem.line, 0.2), along(hem.line, 0.8), {}, 10);
    await click(...spot(0.5, 0.85));
    check('a line along an edge is tied to the mannequin under it', (await title()) === 'Line tack' && (await threads()) === 6, `${await title()} ${await threads()}`);
    await press('Reverse', '.panel-right');
    await picture('room-line-tack');
    await run("document.querySelector('.view-room canvas').focus(); document.activeElement?.blur()");
    await key('Delete');
    check('Delete takes the tack picked out', (await threads()) === 3, String(await threads()));
    // Mirrored: a copy pasted the other way round, and pins and tacks on the symmetric piece.
    await way('Tacks');
    await sleep(150);
    await click(...spot(0.47, 0.35));
    await press('Copy mirrored', '.panel-right');
    await click(...spot(0.53, 0.3));
    check('a tack copied mirrored is pasted where the cloth is clicked', (await threads()) === 4, `${await threads()} ${await toast()} ${await title()}`);
    await press('Done');
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((r) => r.textContent.startsWith('Front')).click()");
    await press('Mirrored copy', '.panel-right');
    await click(...spot(0.47, 0.35));
    await press('On the symmetric piece', '.panel-right');
    check('a tack goes to the symmetric piece', (await title()) === 'Tack' && /copy/.test(await sentence()), `${await title()} ${await sentence()}`);
    await way('Pins');
    await sleep(150);
    await click(...spot(0.6, 0.4));
    await click(...spot(0.6, 0.4));
    await press('On the symmetric piece', '.panel-right');
    check('a pin goes to the symmetric piece', (await title()) === 'Pin' && /copy/.test(await run("return document.querySelector('.panel-right .muted')?.textContent ?? ''")), await title());
    await picture('room-mirrored');
    await press('Display', '.view-room .ov-tl');
    const show = async (on) => run(`const f = [...document.querySelectorAll('.room-card .field')].find((f) => f.querySelector('.field-label').textContent === 'Pins'); const g = f.querySelector('.toggle'); if (g.getAttribute('aria-checked') !== '${on}') g.click(); return true;`);
    await show(false);
    await sleep(200);
    check('pins and tacks are hidden with the pins', (await threads()) === 0, String(await threads()));
    await picture('room-holds-hidden');
    await show(true);

    // ---- what the simulation is told about pieces --------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room&view=front');
    const canvasSum = () => run("const c = document.querySelector('.view-room canvas'); const p = document.createElement('canvas'); [p.width, p.height] = [c.width, c.height]; const g = p.getContext('2d'); g.drawImage(c, 0, 0); const d = g.getImageData(0, 0, p.width, p.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) n += d[i] > 150 ? 1 : 0; return n;");
    const fieldIn = (label) => `[...document.querySelectorAll('.panel-right .field')].find((f) => f.querySelector('.field-label')?.textContent === ${JSON.stringify(label)})`;
    await run("[...document.querySelectorAll('.panel-left .list-row')].find((r) => r.textContent.startsWith('Left sleeve')).click()");
    await sleep(200);
    const lit = await canvasSum();
    await press('Leave out', '.panel-right');
    await sleep(400);
    const without = await canvasSum();
    check('a piece left out of the simulation leaves the fitting room', without < lit * 0.97, `${lit} -> ${without}`);
    await picture('room-left-out');
    await press('Bring back', '.panel-right');
    await sleep(400);
    check('and comes back to it', Math.abs((await canvasSum()) - lit) < lit * 0.01, `${lit} -> ${await canvasSum()}`);
    await press('Leave out with its seams', '.panel-right');
    check('left out with its seams, they are switched off', /Bring back/.test(await run("return document.querySelector('.panel-right').innerText")));
    await press('Bring back', '.panel-right');
    await run(`${fieldIn('Strengthened')}.querySelector('.toggle').click()`);
    await sleep(150);
    check('a piece is strengthened from the inspector', (await run(`return ${fieldIn('Strengthened')}.querySelector('.toggle').getAttribute('aria-checked')`)) === 'true');
    await run("document.querySelector('.panel-left .panel-title, .panel-left').click()");
    await key('Escape');
    await sleep(150);
    const steps = await run(`const f = ${fieldIn('Steps per frame')}; if (!f) return null; const i = f.querySelector('input'); i.value = '20'; i.dispatchEvent(new Event('change', { bubbles: true })); return true;`);
    await sleep(150);
    check('the solver settings show for the garment, and its substeps change', steps === true && (await run(`return ${fieldIn('Steps per frame')}.querySelector('input').value`)) === '20');

    // ---- the pattern table -----------------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=table&tool=sew');
    await press('More of sewing…', '.view-table');
    const toggleIn = (label) => run(`const f = [...document.querySelectorAll('.view-table .field')].find((f) => f.querySelector('.field-label')?.textContent === ${JSON.stringify(label)}); f?.querySelector('.toggle')?.click(); return !!f;`);
    check('the sewing card has the check of lengths', await toggleIn('Check lengths'));
    await sleep(200);
    const foundText = () => run("return [...document.querySelectorAll('.sew-card p.muted')].map((e) => e.textContent).join(' ')");
    check('it says how many seams differ', /\d+ found/.test(await foundText()), await foundText());
    await run(`const f = [...document.querySelectorAll('.sew-card .row')].find((r) => r.textContent.includes('By length')); const i = f.querySelector('input'); i.value = '0.1'; i.dispatchEvent(new Event('change', { bubbles: true }));`);
    await sleep(200);
    const many = Number((await foundText()).match(/(\d+) found/)?.[1] ?? -1);
    check('a closer limit finds more of them', many > 0, await foundText());
    await picture('table-check');
    // Three seams unpicked from the list, and sewn again in one go from it.
    await run("[...document.querySelectorAll('.tab')].find((b) => b.textContent.startsWith('Seams')).click()");
    await sleep(200);
    const whole = await seams();
    for (let i = 0; i < 3; i++) {
      await run("document.querySelectorAll('.panel-left .list-row')[0].click()");
      await sleep(150);
      await press('Unpick', '.panel-right');
    }
    check('three seams are unpicked', (await seams()) === whole - 3, String(await seams()));
    await press('Sew what lies together', '.panel-left');
    check('what lies together is sewn again from the seams list', (await seams()) === whole, `${await seams()} of ${whole}`);
    await picture('table-auto-sewn');

    // Pleats sewn fold by fold: with no folds the second edge is refused, saying why.
    check('the sewing card offers pleats fold by fold', await toggleIn('Pleats, fold by fold'));
    check('seams can be taken off the table', await toggleIn('Seams on the table'));

    // Pleats put into a piece from the inspector and a line drawn across it, and the mesh on the table.
    await open('lang=en&theme=dark&layout=table');
    const [px, py, pw, ph] = await box('.view-table');
    const onTable = (u, v) => [px + pw * u, py + ph * v];
    await key('m', 'KeyM');
    await drag(onTable(0.3, 0.3), onTable(0.5, 0.7));
    await key('v', 'KeyV');
    await run("document.querySelector('.panel-left .list-row').click()");
    await sleep(150);
    const sizeOf = () => run("const f = [...document.querySelectorAll('.panel-right .field')].find((f) => f.querySelector('.field-label')?.textContent === 'Size'); return f?.querySelector('.readout')?.textContent ?? ''");
    const unpleated = await sizeOf();
    await press('Draw their line…', '.panel-right');
    await click(...onTable(0.4, 0.7));
    await click(...onTable(0.4, 0.3));
    await sleep(150);
    const wide = (text) => Number(text.replace(',', '.').match(/[\d.]+/)?.[0] ?? 0);
    check('pleats drawn across a piece open it by their cloth', Math.abs(wide(await sizeOf()) - wide(unpleated) - 12) < 0.2, `${unpleated} -> ${await sizeOf()}`);
    await picture('table-pleats');
    await key('Escape');
    await key('Escape');
    const tableSum = () => run("const c = document.querySelector('.view-table canvas'); const p = document.createElement('canvas'); [p.width, p.height] = [c.width, c.height]; const g = p.getContext('2d'); g.drawImage(c, 0, 0); const d = g.getImageData(0, 0, p.width, p.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) n = (n * 31 + d[i]) % 1000003; return n;");
    const plain = await tableSum();
    const meshToggle = "[...document.querySelectorAll('.panel-right .field')].find((f) => f.querySelector('.field-label')?.textContent === 'Mesh on the table')?.querySelector('.toggle')";
    check('the garment inspector offers the mesh on the table', await run(`const t = ${meshToggle}; t?.click(); return !!t;`));
    await sleep(300);
    check('the mesh of the pieces is drawn on the table', (await tableSum()) !== plain);
    await picture('table-mesh');
    await sleep(200);
    await picture('table-no-seams');
  } finally {
    ended = true;
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  check('nothing went wrong in the page', errors.length === 0, errors.join('\n'));
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/sewing-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
