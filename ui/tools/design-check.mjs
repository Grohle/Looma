// Designing in 3D in a real browser, used as a person would: lines drawn with the pen on the hanging
// garment and on the mannequin, sketched and rubbed out, picked and moved, areas laid flat as pieces,
// pieces folded by hand. Like ui-check.mjs it builds nothing (run "npm run build" first) and needs the
// Chrome that is installed.
//
//   node tools/design-check.mjs
//
// Pictures are left in out/design-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'design-check');
const PORT = 9400 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(`${what}${detail ? `: ${detail}` : ''}`);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

async function main() {
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const server = await serve(join(ui, 'dist'));
  const base = `http://127.0.0.1:${server.address().port}/`;
  const chrome = spawn(findChrome(), ['--headless=new', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', `--remote-debugging-port=${PORT}`, `--user-data-dir=${join(out, 'profile')}`, '--no-first-run', 'about:blank'], { stdio: 'ignore' });
  try {
    let page;
    for (let i = 0; i < 100 && !page; i++) {
      page = await connect(PORT).catch(() => null);
      if (!page) await sleep(100);
    }
    const { send, run, until, on } = page;
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    const errors = [];
    on('Runtime.exceptionThrown', (e) => {
      errors.push(e.exceptionDetails?.exception?.description ?? 'an error');
      console.log('page error:', errors.at(-1));
    });
    on('Runtime.consoleAPICalled', (e) => console.log('console:', e.args.map((a) => a.value).join(' ').slice(0, 300)));
    await send('Page.enable');
    await send('Runtime.enable');
    const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'", 120_000);
      await sleep(300);
    };
    const mouse = (type, x, y, modifiers = 0) => send('Input.dispatchMouseEvent', { type, x, y, modifiers, button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
    const click = async (at, modifiers = 0) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at[0], y: at[1], modifiers });
      await mouse('mousePressed', at[0], at[1], modifiers);
      await mouse('mouseReleased', at[0], at[1], modifiers);
      await sleep(450);
    };
    const drag = async (from, to, steps = 8) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: from[0], y: from[1] });
      await mouse('mousePressed', ...from);
      for (let i = 1; i <= steps; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / steps, from[1] + ((to[1] - from[1]) * i) / steps);
      await mouse('mouseReleased', ...to);
      await sleep(250);
    };
    const key = async (k) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code: k, windowsVirtualKeyCode: k === 'Enter' ? 13 : k === 'Escape' ? 27 : k === 'Delete' ? 46 : 0 });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code: k });
      await sleep(250);
    };
    const count = (selector) => run(`return document.querySelectorAll(${JSON.stringify(selector)}).length`);
    const press = async (label, inside = '.room-card') => {
      const there = await run(`const b = [...document.querySelectorAll('${inside} button')].find((x) => x.textContent.trim() === ${JSON.stringify(label)} || x.getAttribute('aria-label') === ${JSON.stringify(label)}); if (b) b.click(); return Boolean(b);`);
      if (!there) problems.push(`no button "${label}"`);
      await sleep(300);
    };
    const joint = (key) => run(`const e = document.querySelector('.joint[data-joint="${key}"]'); if (!e) return null; const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2];`);
    const garment = () => run('return JSON.parse(JSON.stringify(window.__looma?.state?.garment ?? null))');

    await size(1440, 1000);
    await open('block=t-shirt&lang=en&theme=dark&layout=room&view=front&settle=1');
    // Where the body is on the screen, from the joints' marks; then they are put away.
    await run("document.querySelector('.view-room .ov-tl [aria-label=\"Show joints\"]').click()");
    await sleep(300);
    const at = {};
    for (const k of ['chest', 'waist', 'hips', 'neck', 'left-thigh', 'left-knee', 'right-thigh', 'right-knee', 'left-shoulder', 'right-shoulder']) at[k] = await joint(k);
    await run("document.querySelector('.view-room .ov-tl [aria-label=\"Show joints\"]').click()");
    await sleep(200);
    const pieces = async () => Number((await run("return [...document.querySelectorAll('.panel-left button')].find((b) => /^Pieces/.test(b.textContent.trim()))?.textContent.replace(/\\D+/g, '') ?? '0'")) || 0);
    const title = () => run("return document.querySelector('.panel-right .panel-title')?.textContent ?? ''");
    const toast = () => run("return document.querySelector('.toast')?.textContent ?? ''");
    const card = () => run("return document.querySelector('.room-card')?.textContent ?? ''");
    const lines = async () => Number(((await card()).match(/Lines on the mannequin \((\d+)\)/) ?? [0, -1])[1]);
    const tool = async (label, nth = 0) => {
      const there = await run(`const b = [...document.querySelectorAll('.room-card button')].filter((x) => x.textContent.trim() === ${JSON.stringify(label)})[${nth}]; if (b) b.click(); return Boolean(b);`);
      if (!there) problems.push(`no tool "${label}"`);
      await sleep(300);
    };
    const toggleField = async (label) => {
      const there = await run(`const f = [...document.querySelectorAll('.room-card .field')].find((x) => x.querySelector('.field-label')?.textContent === ${JSON.stringify(label)}); f?.querySelector('.toggle')?.click(); return Boolean(f);`);
      if (!there) problems.push(`no field "${label}"`);
      await sleep(250);
    };
    const chooseField = async (label, value) => {
      await run(`const f = [...document.querySelectorAll('.room-card .field')].find((x) => x.querySelector('.field-label')?.textContent === ${JSON.stringify(label)}); const s = f.querySelector('select'); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === ${JSON.stringify(value)}); s.dispatchEvent(new Event('change', { bubbles: true }));`);
      await sleep(250);
    };

    // ---- the card --------------------------------------------------------------------------------
    await run("document.querySelector('.view-room .ov-tl [aria-label=\"Draw in 3D\"]').click()");
    await sleep(300);
    check('the card of drawing in 3D opens from the room', /On the mannequin/.test(await card()), await card());
    const c = at.chest;
    const before = await pieces();

    // ---- the pen on the garment ------------------------------------------------------------------
    await tool('Pen');
    check('the pen says how it is used', /Click on the garment/.test(await card()));
    const dotsX = () => run("return [...document.querySelectorAll('.design-marks .design-point')].map((e) => e.getBoundingClientRect().left + 4)");
    const lengthLabel = () => run("return [...document.querySelectorAll('.design-marks .design-length')].map((e) => e.textContent).join(' ')");
    // A short line on one half of the front, copied onto the other half.
    await click([c[0] + 15, c[1] - 30]);
    await click([c[0] + 45, c[1] - 10]);
    await key('Enter');
    await tool('Edit lines');
    await click([c[0] + 30, c[1] - 20]);
    check('a short line is picked with its length', /Line of Front/.test(await card()) && /\d/.test(await lengthLabel()), await lengthLabel());
    const mine = await lengthLabel();
    await press('Copy to the other side');
    const xs = await dotsX();
    check('it is copied onto the other half of the symmetric piece', xs.length === 2 && xs.every((x) => x < c[0] - 5), `${xs} ${await toast()}`);
    // Its end is dragged along the cloth, and a curve point put on it.
    const end = await run("const r = [...document.querySelectorAll('.design-marks .design-point')].map((e) => e.getBoundingClientRect()).sort((a, b) => a.left - b.left)[0]; return [r.left + r.width / 2, r.top + r.height / 2];");
    await drag(end, [end[0] - 25, end[1] + 15]);
    check('an end of the line is dragged along the cloth', (await lengthLabel()) !== mine, `${mine} -> ${await lengthLabel()}`);
    await press('Add a curve point');
    const two = (await dotsX()).length;
    const ends = await run("return [...document.querySelectorAll('.design-marks .design-point')].map((e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })");
    await click([(ends[0][0] + ends[1][0]) / 2, (ends[0][1] + ends[1][1]) / 2]);
    check('a curve point is put on it where it is clicked', (await dotsX()).length === two + 1, `${two} -> ${(await dotsX()).length} ${await toast()}`);
    await picture('copied-and-edited');
    await press('Delete line');
    await tool('Pen');
    await click([c[0] - 70, c[1] + 30]);
    await click([c[0] + 5, c[1] + 25], 2);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: c[0] + 70, y: c[1] + 30 });
    await sleep(500);
    check('what is drawn is seen before it is put down, with its length', (await count('.design-preview')) > 0 && (await count('.design-length')) > 0);
    await picture('pen-garment-preview');
    await click([c[0] + 70, c[1] + 30]);
    await key('Enter');
    check('Enter ends the line: a baseline of each piece under it', /line/i.test(await title()) && /Line of (Front|Back)/.test(await card()) && /A baseline/.test(await card()), `${await title()} | ${(await card()).slice(0, 300)}`);
    check('the line drawn is shown on the cloth', (await count('.design-picked')) > 0);
    await picture('pen-garment-line');
    // The part of it on the front is picked on the cloth.
    await tool('Edit lines');
    await click([c[0], c[1] + 30]);
    check('the line is picked on the cloth', /Line of Front/.test(await card()), (await card()).slice(0, 200));
    await press('Make it an inner line');
    check('a baseline becomes an inner line', /An inner line of the cloth/.test(await card()));
    await press('Cut and sew');
    check('the piece is cut along it and sewn back', (await pieces()) === before + 1, `${before} -> ${await pieces()}`);
    await picture('pen-garment-cut');

    // A shape, drawn as the camera sees it, closed on its first point.
    await tool('Pen as seen');
    await chooseField('Becomes', 'An inner line');
    const s0 = [c[0] - 30, c[1] + 70];
    await click(s0);
    await click([c[0] + 30, c[1] + 70]);
    await click([c[0], c[1] + 95]);
    await click(s0);
    check('back on its first point, a shape is closed', /Line of/.test(await card()) && /An inner line/.test(await card()), (await card()).slice(0, 300));
    await picture('base-pen-shape');

    // ---- editing a line on the garment -----------------------------------------------------------
    await tool('Edit lines');
    await click([c[0], c[1] + 95]);
    const dots = await count('.design-marks .design-point');
    check('a line on the cloth is picked with its points', /Line of/.test(await card()) && dots >= 3, `${dots} points`);
    await press('Add a point');
    await click([c[0] - 15, c[1] + 70]);
    check('a point is put on it where it is clicked', (await count('.design-marks .design-point')) === dots + 1, `${dots} -> ${await count('.design-marks .design-point')} ${await toast()}`);
    await press('Copy to the other side');
    await press('Delete line');
    check('and it is deleted', !/Line of/.test(await card()));

    // ---- pieces by hand --------------------------------------------------------------------------
    await tool('Fold');
    const hem = [c[0] + 20, at.hips[1] + 8];
    const angle = () => run("const f = [...document.querySelectorAll('.room-card .field')].find((x) => x.querySelector('.field-label')?.textContent === 'Fold'); return f ? f.querySelector('.slider-value').textContent : null;");
    await drag(hem, [hem[0], hem[1] - 90], 10);
    check('the fold tool takes the edge clicked and shows it', (await count('.design-picked')) > 0 && (await angle()) !== null, `${await angle()} ${await toast()}`);
    check('dragging up folds the cloth about it', (await angle()) !== null && !/^180/.test(await angle()), String(await angle()));
    await picture('folded');
    await press('Take the folds out');
    check('the folds are taken out', /^180/.test((await angle()) ?? '180'), String(await angle()));
    await run("[...document.querySelectorAll('.panel-left .row-name')].find((x) => x.textContent === 'Left sleeve')?.click()");
    await sleep(300);
    await press('Over its partner');
    const laid = (text) => !/cannot|refused|is not sewn/.test(text);
    check('a sleeve is laid over the piece it is sewn to', laid(await toast()), await toast());
    await press('Under its partner');
    await press('Beside its partner');
    check('and under it, and beside it', laid(await toast()), await toast());
    await press('Swap face and back');
    check('its face and back are swapped', laid(await toast()), await toast());
    await picture('by-hand');
    // Turned over and upside down where it hangs, and put back at its seam.
    const roomView = () => run("await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); return document.querySelector('.view-room canvas').toDataURL('image/jpeg', 0.5)");
    const sleeveWas = await roomView();
    await press('Turn over');
    check('a piece is turned over in the room', (await roomView()) !== sleeveWas && laid(await toast()), await toast());
    await press('Upside down');
    await picture('turned-over');
    await press('Place at its seam');
    check('and placed at its seam again', laid(await toast()), await toast());
    // Copied and pasted where the pointer is, and mirrored with the keyboard.
    const np0 = await pieces();
    await press('Copy');
    await press('Paste');
    check('a copy is pasted', (await pieces()) === np0 + 1 && /follows the pointer/.test(await toast()), `${np0} -> ${await pieces()} ${await toast()}`);
    const spot = [at.chest[0] + 140, at.chest[1] + 160];
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: spot[0], y: spot[1] });
    await sleep(500);
    await picture('pasting');
    const following = await roomView();
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: spot[0] - 120, y: spot[1] - 60 });
    await sleep(500);
    check('the copy follows the pointer', (await roomView()) !== following);
    await click([spot[0] - 120, spot[1] - 60]);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: spot[0], y: spot[1] });
    await sleep(400);
    const put = await roomView();
    await sleep(300);
    check('a click puts it down there', (await roomView()) === put);
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'V', code: 'KeyV', modifiers: 10, windowsVirtualKeyCode: 86 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'V', code: 'KeyV', modifiers: 10 });
    await sleep(400);
    check('Ctrl+Shift+V pastes a mirrored copy', (await pieces()) === np0 + 2, `${np0} -> ${await pieces()}`);
    await key('Escape');
    await picture('pasted');
    // The mannequin grows; the garment that hangs is fitted to it again.
    await run("document.querySelector('.view-room .ov-tl [aria-label=\"Mannequin\"]')?.click()");
    await sleep(300);
    const bust = await run("const f = [...document.querySelectorAll('.panel-right .field')].find((x) => x.querySelector('.field-label')?.textContent === 'Bust'); const i = f?.querySelector('input'); if (!i) return false; i.value = '96'; i.dispatchEvent(new Event('change', { bubbles: true })); return true;");
    await sleep(500);
    await press('Fit to the mannequin again');
    check('the garment is fitted to a larger mannequin again', bust && !/no draped|drape it first/.test(await toast()), `${bust} ${await toast()}`);
    await picture('redraped');

    // ---- a style line across a piece -----------------------------------------------------------
    await tool('Style line');
    const edgeNear = async (x, ys) => {
      for (const y of ys) {
        await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
        await sleep(120);
        if ((await count('.design-marks .design-point.first')) > 0) return [x, y];
      }
      return null;
    };
    const range = (from, to, step) => Array.from({ length: Math.floor((to - from) / step) + 1 }, (_, i) => from + i * step);
    const top = await edgeNear(c[0] + 40, range(c[1] + 18, c[1] + 48, 2));
    check('pointing at the garment shows the outline of the piece and where a line can start', top !== null && (await count('.design-outline')) >= 4, String(top));
    await picture('styleline-outline');
    const bottom = await edgeNear(c[0] + 45, range(at.hips[1] - 20, at.hips[1] + 30, 2));
    const pieces0 = await pieces();
    if (top && bottom) {
      await click(top);
      await click([c[0] + 32, (top[1] + bottom[1]) / 2]);
      // A double click on the edge where it ends.
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: bottom[0], y: bottom[1] });
      for (let k = 0; k < 2; k++) {
        await mouse('mousePressed', ...bottom);
        await mouse('mouseReleased', ...bottom);
        await sleep(60);
      }
      await sleep(600);
    }
    check('a style line cuts the piece along it', (await pieces()) === pieces0 + 1, `${pieces0} -> ${await pieces()} ${await toast()} ${top} ${bottom}`);
    await picture('styleline-cut');

    // ---- the pen on the mannequin ----------------------------------------------------------------
    const th = at['left-thigh'];
    const kn = at['left-knee'];
    await tool('Pen', 1);
    await toggleField('On both sides');
    const q = [
      [th[0] - 10, th[1] + 45],
      [th[0] + 35, th[1] + 45],
      [kn[0] + 15, kn[1] - 40],
      [kn[0] - 20, kn[1] - 40],
    ];
    for (const p of q) await click(p);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: q[0][0] + 1, y: q[0][1] });
    await sleep(400);
    await picture('pen-avatar-preview');
    await click(q[0]);
    check('a shape is drawn on the mannequin, and its image on the other side', (await lines()) === 2, String(await lines()));
    check('its length is shown on it', (await count('.design-length')) > 0);
    await picture('pen-avatar-shape');
    // A line on both sides.
    await click([at.waist[0] + 25, at.waist[1] + 20]);
    await click([at.waist[0] + 55, at.waist[1] + 50]);
    await key('Enter');
    check('drawn on both sides, it is two lines', (await lines()) === 4, `${await lines()} ${await toast()}`);
    check('the middle of the body is shown while drawing on both sides', (await count('.design-centre')) === 1);
    await toggleField('On both sides');

    // ---- areas laid flat -------------------------------------------------------------------------
    await tool('Lay flat');
    const left = [(q[0][0] + q[1][0] + q[3][0]) / 3, (q[0][1] + q[1][1] + q[3][1]) / 3];
    await click(left);
    check('an area is chosen by clicking it', /1 of \d+ areas chosen/.test(await card()) && (await count('.design-area')) > 0, (await card()).slice(0, 400));
    await click([2 * at.hips[0] - left[0], left[1]]);
    check('and its image on the other side', /2 of \d+ areas chosen/.test(await card()));
    await picture('area-chosen');
    const n = await pieces();
    await key('Enter');
    check('Enter lays them flat as pieces', (await pieces()) === n + 2 && /stretch/.test(await toast()), `${n} -> ${await pieces()} ${await toast()}`);
    await picture('laid-flat');

    // ---- cutting both halves of the linked pieces laid flat ---------------------------------------
    await tool('Pen');
    await chooseField('Becomes', 'An inner line');
    const mid = [(q[0][0] + q[1][0] + q[3][0]) / 3, (q[0][1] + q[1][1] + q[3][1]) / 3];
    await click([mid[0] - 12, mid[1]]);
    await click([mid[0] + 30, mid[1] - 2]);
    await key('Enter');
    await tool('Edit lines');
    await click(mid);
    const m = await pieces();
    await press('Cut and sew both sides');
    check('the linked pieces are both cut along the line, and sewn', (await pieces()) === m + 2, `${m} -> ${await pieces()} ${await toast()}`);
    await picture('cut-both');


    // ---- editing lines on the mannequin ----------------------------------------------------------
    await tool('Edit lines', 1);
    const rowText = () => run("return [...document.querySelectorAll('.room-card .design-row')].map((r) => r.innerText).join(' | ')");
    const was = await rowText();
    const corner = await run("const e = document.querySelector('.design-marks .design-point'); if (!e) return null; const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2];");
    await drag(corner, [corner[0] - 25, corner[1] + 20]);
    check('a point of a line on the mannequin is dragged and the line goes with it', (await rowText()) !== was, `${was}`);
    await picture('pen-avatar-moved');
    await press('Add a curve point');
    await click([(q[1][0] + q[2][0]) / 2, (q[1][1] + q[2][1]) / 2]);
    const ptsAfter = await count('.design-marks .design-point');
    await picture('curve-point');
    check('a curve point is put on a line where it is clicked', (await count('.design-marks .design-point.curve')) >= 1, String(ptsAfter));
    await key('Delete');
    check('Delete takes the point out', (await count('.design-marks .design-point.curve')) === 0);
    await toggleField('Straight when laid flat');
    await toggleField('Show its length');

    // ---- the pencil and the eraser ---------------------------------------------------------------
    const view = () => run("await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); return document.querySelector('.view-room canvas').toDataURL('image/jpeg', 0.5).length + ':' + document.querySelector('.view-room canvas').toDataURL('image/jpeg', 0.5).slice(-200)");
    const empty = [at.chest[0] - 330, at.chest[1] - 120];
    await tool('Pencil');
    await run("const b = [...document.querySelectorAll('.room-card .seg button')].find((x) => x.textContent.trim() === 'Back'); b?.click();");
    await sleep(400);
    await picture('pencil-from-back');
    const back = await view();
    await drag(empty, [empty[0] + 120, empty[1] + 40], 8);
    check('sketching from the back, dragging the background does not turn the camera', (await view()) === back);
    await run("const b = [...document.querySelectorAll('.room-card .seg button')].find((x) => x.textContent.trim() === 'Front'); b?.click();");
    await sleep(400);
    check('and it looks from the front again when asked', (await view()) !== back);
    const r = at['right-thigh'];
    await drag([r[0] - 20, r[1] + 40], [r[0] + 20, r[1] + 120], 14);
    check('the pencil sketches on the mannequin', (await lines()) === 5, `${await lines()} ${await toast()}`);
    check('and shows what the sketch would become', (await count('.design-guide')) > 0);
    await picture('pencil');
    await tool('Eraser');
    await drag([r[0] - 30, r[1] + 80], [r[0] + 30, r[1] + 80], 10);
    check('the eraser rubs part of it out', (await lines()) >= 5 && /sketch/.test(await rowText()));
    await tool('Pencil');
    await press('Make into lines');
    check('the sketch is made into clean lines, to be put right at once', !/sketch/.test(await rowText()) && (await lines()) >= 5 && /Drag a point to move it/.test(await card()), await rowText());
    // Sketched on both sides at once, and the sketch deleted.
    await tool('Pencil');
    await toggleField('On both sides');
    const was2 = await lines();
    await drag([r[0] - 10, r[1] + 140], [r[0] + 10, r[1] + 200], 10);
    check('a stroke sketched on both sides is two', (await lines()) === was2 + 2, `${was2} -> ${await lines()}`);
    await toggleField('On both sides');
    await press('Delete the sketch');
    check('the sketch is deleted', (await lines()) === was2);
    // A line's length hidden; a line deleted; all of them deleted.
    await tool('Edit lines', 1);
    await run("document.querySelector('.room-card .design-row').click()");
    await sleep(300);
    const labels = await count('.design-length');
    await toggleField('Show its length');
    check('the length of a line is hidden or shown again', Math.abs((await count('.design-length')) - labels) === 1, `${labels} -> ${await count('.design-length')}`);
    await press('Delete line');
    check('a line of the mannequin is deleted', (await lines()) === was2 - 1);
    await press('Delete all');
    check('all of them are deleted', (await lines()) === 0, String(await lines()));

    // Two areas side by side laid flat as one piece: a shape on the calf and a line across it.
    await tool('Pen', 1);
    const calf = [
      [kn[0] - 2, kn[1] + 45],
      [kn[0] + 22, kn[1] + 45],
      [kn[0] + 27, kn[1] + 110],
      [kn[0] + 5, kn[1] + 110],
    ];
    for (const p of calf) await click(p);
    await click(calf[0]);
    await click(calf[0]);
    await click(calf[2]);
    await key('Enter');
    await picture('calf');
    check('a shape and a line across it are drawn', (await lines()) === 2, String(await lines()));
    await tool('Lay flat');
    const third = (a, b, c) => [(a[0] + b[0] + c[0]) / 3, (a[1] + b[1] + c[1]) / 3];
    await click(third(calf[0], calf[1], calf[2]));
    await click(third(calf[0], calf[2], calf[3]));
    check('the two halves are chosen', /2 of \d+ areas chosen/.test(await card()), (await card()).slice(0, 300));
    await toggleField('As one piece');
    const before2 = await pieces();
    await tool('Lay flat', 1);
    check('the two areas are laid flat as one piece', (await pieces()) === before2 + 1 && /^One piece/.test(await toast()), `${before2} -> ${await pieces()} ${await toast()}`);
    await picture('laid-flat-merged');
    await toggleField('As one piece');

    // ---- the pattern drafter ----------------------------------------------------------------------
    await open('lang=en&theme=dark&layout=both');
    const menuItem = async (label) => {
      await run("document.querySelector('.panel-left [aria-label=\"Add\"]')?.click()");
      await sleep(200);
      const there = await run(`const b = [...document.querySelectorAll('.menu .menu-item')].find((x) => x.textContent.trim() === ${JSON.stringify(label)}); b?.click(); return Boolean(b);`);
      if (!there) problems.push(`no menu item "${label}"`);
      await sleep(300);
    };
    const drafter = () => run("return document.querySelector('.drafter-window')?.textContent ?? ''");
    const field = (key) => run(`return Number(document.querySelector('.drafter-window input[data-key="${key}"]')?.value ?? NaN)`);
    const setField = async (key, value) => {
      await run(`const i = document.querySelector('.drafter-window input[data-key="${key}"]'); i.value = '${value}'; i.dispatchEvent(new Event('change', { bubbles: true }));`);
      await sleep(150);
    };
    await menuItem('Pattern drafter…');
    check('the drafter opens with the table of a block', /Bodice with darts/.test(await drafter()) && (await count('.drafter-row')) > 8, String(await count('.drafter-row')));
    await run("const s = document.querySelector('.drafter-window select'); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === 'Skirt with darts'); s.dispatchEvent(new Event('change', { bubbles: true }));");
    await sleep(300);
    check('another block shows its own measurements', (await count('.drafter-row')) > 4 && !Number.isNaN(await field('hip')));
    await setField('hip', 120);
    await press('Match to the mannequin', '.drafter-window');
    check('matched to the mannequin, the hip is the mannequin\'s', Math.abs((await field('hip')) - 96) < 3, String(await field('hip')));
    await setField('length', 60);
    await picture('drafter');
    const p0 = await pieces();
    await press('Draft', '.drafter-window');
    check('the block is drafted as pieces', (await count('.drafter-window')) === 0 && (await pieces()) > p0, `${p0} -> ${await pieces()}`);
    const p1 = await pieces();
    await menuItem('Pattern drafter…');
    check('opened again, it offers the block drafted', /Skirt with darts/.test(await drafter()));
    await run("[...document.querySelectorAll('.drafter-window .drafter-list button')][0].click()");
    await sleep(300);
    check('the block drafted comes back with its own values', Math.abs((await field('length')) - 60) < 0.01, String(await field('length')));
    await setField('length', 70);
    await press('Draft again', '.drafter-window');
    check('drafted again in place: the same pieces', (await count('.drafter-window')) === 0 && (await pieces()) === p1, `${p1} -> ${await pieces()}`);
    await menuItem('Pattern drafter…');
    await run("[...document.querySelectorAll('.drafter-window .drafter-list button')][0].click()");
    await sleep(300);
    check('with the new length', Math.abs((await field('length')) - 70) < 0.01, String(await field('length')));
    await press('Draft as new pieces', '.drafter-window');
    check('and as new pieces beside them', (await pieces()) === 2 * p1, `${p1} -> ${await pieces()}`);
    // Which measurements are listed, and the block graded in more sizes.
    await menuItem('Pattern drafter…');
    await run("[...document.querySelectorAll('.drafter-window .drafter-list button')][0].click()");
    await sleep(300);
    const all = await count('.drafter-row');
    await run("const f = [...document.querySelectorAll('.drafter-window .field')].find((x) => x.querySelector('.field-label')?.textContent === 'Measurements listed'); const s = f.querySelector('select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true }));");
    await sleep(200);
    const ofBody = await count('.drafter-row');
    check('only the measurements of the body are listed when asked', ofBody > 0 && ofBody < all, `${ofBody} of ${all}`);
    await press('Choose them…', '.drafter-window');
    check('every measurement can be chosen to be listed', (await count('.drafter-row input[type=checkbox]')) === all);
    await run("document.querySelector('.drafter-row input[type=checkbox]').click()");
    await press('Done', '.drafter-window');
    check('a measurement left out is not listed, and the list is one\'s own', (await count('.drafter-row')) === all - 1 && /Those chosen/.test(await run("const f = [...document.querySelectorAll('.drafter-window .field')].find((x) => x.querySelector('.field-label')?.textContent === 'Measurements listed'); const s = f.querySelector('select'); return s.options[s.selectedIndex].textContent")));
    await run("const f = [...document.querySelectorAll('.drafter-window .field')].find((x) => x.querySelector('.field-label')?.textContent === 'Measurements listed'); const s = f.querySelector('select'); s.selectedIndex = 0; s.dispatchEvent(new Event('change', { bubbles: true }));");
    await sleep(200);
    await press('Add a smaller size', '.drafter-window');
    await press('Add a larger size', '.drafter-window');
    await press('Add a larger size', '.drafter-window');
    check('sizes add a column each', (await count('.drafter-cell')) === 3 * all, String(await count('.drafter-cell')));
    await run("document.querySelector('.drafter-window [aria-label=\"Take size XL out\"]').click()");
    await sleep(200);
    check('and a size is taken out again', (await count('.drafter-cell')) === 2 * all, String(await count('.drafter-cell')));
    const cell = async (size, key, value) => {
      await run(`const i = document.querySelector('.drafter-cell[data-size="${size}"][data-key="${key}"]'); i.value = '${value}'; i.dispatchEvent(new Event('input', { bubbles: true }));`);
    };
    await cell('S', 'hip', '-4');
    await cell('S', 'waist', '-4');
    await cell('L', 'hip', '+4');
    await cell('L', 'length', '75');
    await picture('drafter-sizes');
    await press('Grade in these sizes', '.drafter-window');
    check('the block is graded in those sizes', (await count('.drafter-window')) === 0 && !/not|cannot|refused/.test(await toast()), `${await count('.drafter-window')} ${await run("return document.querySelector('.drafter-window .warn:not([hidden])')?.textContent ?? ''")}`);
    await picture('graded');
    await picture('drafted');

    // ---- drafts on the table -----------------------------------------------------------------------
    await open('lang=en&theme=dark&layout=table');
    const drafts = async () => Number((await run("return document.querySelector('.drafts-card:not([hidden]) .help-head .muted')?.textContent ?? '-1'")) || 0);
    const draftCard = () => run("return document.querySelector('.drafts-card')?.textContent ?? ''");
    const box = await run("const r = document.querySelector('.view-table canvas').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];");
    const tx = (fx, fy) => [box[0] + box[2] * fx, box[1] + box[3] * fy];
    await menuItem('Draft rectangle');
    await drag(tx(0.35, 0.3), tx(0.65, 0.55), 6);
    check('a draft rectangle is dragged out on the table', (await drafts()) === 1, String(await drafts()));
    await menuItem('Draft line');
    await click(tx(0.5, 0.2));
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: tx(0.5, 0.66)[0], y: tx(0.5, 0.66)[1] });
    await click(tx(0.5, 0.66));
    await picture('draft-line');
    await key('Enter');
    check('a draft line is drawn point by point and ended with Enter', (await drafts()) === 2, String(await drafts()));
    await click(tx(0.8, 0.8));
    await click(tx(0.85, 0.8));
    await click(tx(0.85, 0.9));
    await click(tx(0.8, 0.8));
    check('a draft shape is closed on its first point', (await drafts()) === 3, String(await drafts()));
    await key('Delete');
    check('Delete takes the draft picked away', (await drafts()) === 2, String(await drafts()));
    const n0 = await pieces();
    await press('Piece of an area…', '.drafts-card');
    await click(tx(0.42, 0.42));
    check('a piece is made of the area clicked between the drafts', (await pieces()) === n0 + 1, `${n0} -> ${await pieces()} ${await toast()}`);
    await press('Piece from the drafts', '.drafts-card');
    check('and one of all they enclose', (await pieces()) === n0 + 2, `${n0} -> ${await pieces()} ${await toast()}`);
    check('the drafts stay as they were', (await drafts()) === 2);
    await picture('drafts-traced');
    // Picked with the selection tool, and changed.
    await run("document.querySelector('.view-table .tool-bar [aria-label=\"Selection\"]')?.click()");
    await sleep(200);
    await click(tx(0.5, 0.66));
    check('a point of a draft is picked on the table', /Cut here/.test(await draftCard()), (await draftCard()).slice(0, 200));
    await press('Extend', '.drafts-card');
    await press('Extend to…', '.drafts-card');
    check('extending to another draft asks for it', /Click the draft it is to reach/.test(await draftCard()));
    await key('Escape');
    await press('Line at a right angle', '.drafts-card');
    check('an end is extended, and a line drawn square from it', (await drafts()) === 3 && !/not|only/.test(await toast()), `${await drafts()} ${await toast()}`);
    await click(tx(0.35, 0.3));
    await press('Cut here', '.drafts-card');
    check('the rectangle is opened at a corner', /Join to/.test(await draftCard()) && (await toast()) === '', await toast());
    await press('Join to…', '.drafts-card');
    await click(tx(0.35, 0.3));
    check('and its two ends joined again', (await drafts()) === 3 && !/not|only/.test(await toast()), `${await drafts()} ${await toast()}`);
    await press('Mirrored copy', '.drafts-card');
    check('a mirrored copy of it is put beside it', (await drafts()) === 4);
    await menuItem('Draft ellipse');
    await click(tx(0.2, 0.8));
    await run("const i = document.querySelector('.draft-size input'); i.value = '150'; i.dispatchEvent(new Event('change', { bubbles: true }));");
    await press('Draw', '.draft-size');
    check('a click without a drag asks the size of the ellipse', (await drafts()) === 5, String(await drafts()));
    await run("[...document.querySelectorAll('.panel-left .row-name')][0]?.click()");
    await sleep(300);
    await press('Piece as draft', '.drafts-card');
    check('a piece is copied as a draft and stays', (await drafts()) === 6 && (await pieces()) === n0 + 2, `${await drafts()} ${await pieces()}`);
    await picture('drafts');

    check('no errors in the page', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/design-check/.`);
  if (problems.length > 0) process.exitCode = 1;
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
