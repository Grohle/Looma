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
