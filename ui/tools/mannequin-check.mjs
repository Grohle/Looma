// The mannequin in a real browser, used as a person would: joints picked, dragged and turned in the
// fitting room, poses, measurements, skin and movements. Like ui-check.mjs it builds nothing (run "npm
// run build" first) and needs the Chrome that is installed.
//
//   node tools/mannequin-check.mjs
//
// Pictures are left in out/mannequin-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'mannequin-check');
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
  mkdirSync(join(out, 'files'), { recursive: true });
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
    on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails?.exception?.description ?? 'an error'));
    await send('Page.enable');
    await send('Runtime.enable');
    await send('DOM.enable');
    await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: join(out, 'files') }).catch(() => undefined);
    const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      await run("Object.defineProperty(window, 'showSaveFilePicker', { value: undefined })");
      await sleep(300);
    };
    const mouse = (type, x, y) => send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
    const drag = async (from, to) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: from[0], y: from[1] });
      await mouse('mousePressed', ...from);
      for (let i = 1; i <= 8; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / 8, from[1] + ((to[1] - from[1]) * i) / 8);
      await mouse('mouseReleased', ...to);
      await sleep(150);
    };
    const count = (selector) => run(`return document.querySelectorAll(${JSON.stringify(selector)}).length`);
    const text = (selector) => run(`return document.querySelector(${JSON.stringify(selector)})?.textContent ?? ''`);
    const click = async (selector) => {
      if (!(await run(`const e = document.querySelector(${JSON.stringify(selector)}); e?.click(); return Boolean(e);`))) problems.push(`nothing at ${selector}`);
      await sleep(150);
    };
    const press = async (label, inside = '.mannequin-parts') => {
      const there = await run(`const b = [...document.querySelectorAll('${inside} button')].find((x) => x.textContent.trim() === ${JSON.stringify(label)} || x.getAttribute('aria-label') === ${JSON.stringify(label)}); if (b) b.click(); return Boolean(b);`);
      if (!there) problems.push(`no button "${label}"`);
      await sleep(150);
    };
    const type = async (selector, value) => {
      await run(`const e = document.querySelector(${JSON.stringify(selector)}); e.value = ${JSON.stringify(String(value))}; e.dispatchEvent(new Event('input', { bubbles: true })); e.dispatchEvent(new Event('change', { bubbles: true }));`);
      await sleep(250);
    };
    const unfold = async (part) => {
      await run(`const d = document.querySelector('[data-part="${part}"]'); if (!d.open) d.querySelector('summary').click();`);
      await sleep(250);
    };
    /** Where the mark of a joint is on the window. */
    const joint = (key) => run(`const e = document.querySelector('.joint[data-joint="${key}"]'); if (!e) return null; const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2];`);
    const slider = (name) => run(`const f = [...document.querySelectorAll('[data-part="joints"] .field')].find((x) => x.querySelector('.field-label')?.textContent === ${JSON.stringify(name)}); return f ? Number(f.querySelector('input').value) : null;`);
    const calm = () => until('the mannequin arrives and the garment rests', "return document.querySelector('#app').dataset.settled === '1'", 240_000);

    // Its parts in the panel, in both languages and at several sizes: nothing cut.
    for (const lang of ['es', 'en']) {
      for (const [width, height] of [[1440, 900], [760, 900], [390, 800]]) {
        await size(width, height);
        await open(`block=t-shirt&lang=${lang}&theme=dark&layout=both`);
        if (width < 900) await run("[...document.querySelectorAll('.header button')].at(-1)?.click()");
        for (const part of ['pose', 'joints', 'motion', 'details', 'skin']) await unfold(part);
        const bad = await run(`
          const bad = [];
          for (const e of document.querySelectorAll('.mannequin-parts button, .mannequin-parts label, .mannequin-parts .detail span')) {
            if (!e.offsetParent) continue;
            const s = getComputedStyle(e);
            if (e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis' && s.display !== 'inline') bad.push('cut: ' + e.textContent.slice(0, 30));
          }
          const p = document.querySelector('.mannequin-parts');
          if (p.scrollWidth > p.clientWidth + 1) bad.push('wider than the panel');
          return bad;`);
        check(`${lang} ${width} x ${height}: nothing of the mannequin's parts is cut`, bad.length === 0, bad.join(' | '));
        if (lang === 'es' && width !== 760) {
          // Tall enough to see all of it at once.
          await size(width, 3000);
          await run("document.querySelector('.mannequin-parts').scrollIntoView()");
          await sleep(200);
          await picture(`panel-${width}`);
          await size(width, height);
        }
        for (const part of ['joints', 'motion', 'details', 'skin']) await run(`const d = document.querySelector('[data-part="${part}"]'); if (d.open) d.querySelector('summary').click();`);
      }
    }
    await size(1440, 1000);

    // Joints: shown, named, picked, dragged, turned by their rings.
    await open('lang=en&theme=dark&layout=room&view=front');
    await run("document.querySelector('.view-room .ov-tl [aria-label=\"Show joints\"]').click()");
    await sleep(300);
    check('every joint has its mark', (await count('.joint')) === 31, String(await count('.joint')));
    await unfold('joints');
    await press('Show their names');
    check('and its name when asked', (await count('.joint-name')) === 31);
    await picture('joints');
    await press('Show their names');
    const wrist = await joint('left-wrist');
    await drag(wrist, wrist);
    check('a click picks a joint and shows its rings', (await count('.joint.picked')) === 1 && (await count('.ring')) === 2, `${await count('.ring')} rings`);
    await drag(wrist, [wrist[0] + 20, wrist[1] - 180]);
    const moved = await joint('left-wrist');
    check('dragged, it goes where the pointer goes', Math.hypot(moved[0] - wrist[0] - 20, moved[1] - wrist[1] + 180) < 14, `${wrist} ${moved}`);
    await picture('joint-dragged');
    const elbowAt = await joint('left-elbow');
    await drag(elbowAt, elbowAt);
    await press('Alone (FK)');
    const hand = await joint('left-wrist');
    const shoulder = await joint('left-shoulder');
    await drag(hand, [hand[0] - 60, hand[1] + 40]);
    const elbowNow = await joint('left-elbow');
    check('alone, only the joint it hangs from turns', Math.hypot(elbowNow[0] - elbowAt[0], elbowNow[1] - elbowAt[1]) < 1.5 && shoulder[0] === (await joint('left-shoulder'))[0]);
    await press('Linked (IK)');
    await press('Reset joints');
    const thigh = await joint('left-shoulder');
    await drag(thigh, thigh);
    await press('Both sides');
    // The ring that raises the arm, seen from the front, is a wheel round the shoulder.
    const ring = await run(`const p = document.querySelector('.ring-grip[data-ring="side"]').getAttribute('points').split(' ').map((x) => x.split(',').map(Number)); const b = document.querySelector('.joints').getBoundingClientRect(); const at = p[8]; const o = p[14]; return [[b.left + at[0], b.top + at[1]], [b.left + o[0], b.top + o[1]]];`);
    const before = [await joint('left-wrist'), await joint('right-wrist')];
    const angle = (p) => (Math.atan2(p[1] - thigh[1], p[0] - thigh[0]) * 180) / Math.PI;
    await drag(ring[0], ring[1]);
    const after = [await joint('left-wrist'), await joint('right-wrist')];
    const asked = ((angle(ring[1]) - angle(ring[0]) + 540) % 360) - 180;
    const got = await slider('Side');
    check('a ring turns the joint with the pointer', Math.abs(Math.abs(asked) - Math.abs(got)) < 6 && Math.sign(after[0][1] - before[0][1]) === Math.sign(asked), `pointer ${asked}, joint ${got}`);
    check('and the other side with it when asked', Math.abs(after[0][1] - after[1][1]) < 4 && Math.abs(after[1][1] - before[1][1]) > 20, `${before} ${after}`);
    await press('Both sides');
    await press('Reset joints');
    const keepers = async (key, label) => {
      const p = await joint(key);
      await drag(p, p);
      await press(label);
    };
    await keepers('right-wrist', 'Keep its place');
    check('a joint that is kept is marked', (await text('.joint-kept')) === 'T');
    await press('The body');
    const right = await joint('right-wrist');
    const left = await joint('left-wrist');
    const still = async (what) => {
      const now = await joint('right-wrist');
      check(`${what} and the one that is kept stays`, Math.hypot(now[0] - right[0], now[1] - right[1]) < 8, `${right} ${now}`);
    };
    // Up on the screen is less: above the head, and then down beside the knee, for which it has to lean.
    const up = [left[0] + 50, left[1] - 220];
    await drag(left, up);
    const high = await joint('left-wrist');
    check('a hand reaches up', Math.hypot(high[0] - up[0], high[1] - up[1]) < 20, `${up} ${high}`);
    await still('up:');
    const down = [left[0] + 60, left[1] + 190];
    await drag(high, down);
    const low = await joint('left-wrist');
    check('and down, the body leaning', Math.hypot(low[0] - down[0], low[1] - down[1]) < 40, `${down} ${low}`);
    await still('down:');
    await picture('reaching');
    await press('Reset joints');
    const hips = await joint('hips');
    const foot = await joint('left-ankle');
    await drag(hips, [hips[0], hips[1] + 70]);
    const foot2 = await joint('left-ankle');
    const hips2 = await joint('hips');
    check('the hips go down and the feet stay', hips2[1] - hips[1] > 40 && Math.hypot(foot2[0] - foot[0], foot2[1] - foot[1]) < 14, `${hips} ${hips2} ${foot} ${foot2}`);
    await picture('knees');
    await press('The limb');
    await press('Reset joints');
    await drag(hips, [hips[0] + 120, hips[1]]);
    check('with the limb only, the hips carry the whole mannequin', Math.abs((await joint('left-ankle'))[0] - foot[0] - 120) < 6);
    await press('To the centre');
    check('and it comes back to the centre', Math.abs((await joint('left-ankle'))[0] - foot[0]) < 2);
    await press('See-through mannequin');

    // Poses, seen from several sides.
    await run("document.querySelector('.view-room .ov-tl [aria-label=\"Show joints\"]').click()");
    for (const pose of ['t', 'arms-down', 'arms-up', 'sitting', 'walking', 'hands-on-hips', 'squatting']) {
      await click(`[data-pose="${pose}"]`);
      for (const view of ['1', '2', '3', '5']) {
        await send('Input.dispatchKeyEvent', { type: 'keyDown', key: view, code: `Digit${view}`, text: view });
        await send('Input.dispatchKeyEvent', { type: 'keyUp', key: view, code: `Digit${view}` });
        await sleep(120);
        await picture(`pose-${pose}-${view}`);
      }
    }
    await press('Keep in the garment');
    check('a pose is kept in the garment', (await count('.chip-pair')) === 1);
    await press('Save…');
    await until('the pose is written', `return true`);
    await sleep(800);
    const file = readdirSync(join(out, 'files')).find((f) => f.endsWith('.lpose'));
    check('and in a file', Boolean(file) && JSON.parse(readFileSync(join(out, 'files', file), 'utf8')).format === 'looma-pose');
    await click('[data-pose="standing"]');
    if (file) {
      await run("window.clicked = HTMLInputElement.prototype.click; HTMLInputElement.prototype.click = function () { window.chooser = this; };");
      await run("[...document.querySelectorAll('[data-part=\"pose\"] button')].find((b) => b.textContent.trim() === 'Open…').click()");
      await sleep(200);
      const { result } = await send('Runtime.evaluate', { expression: 'window.chooser' });
      await send('DOM.setFileInputFiles', { files: [join(out, 'files', file)], objectId: result.objectId });
      await run('HTMLInputElement.prototype.click = window.clicked; window.chooser.dispatchEvent(new Event("change", { bubbles: true }));');
      await sleep(400);
    }
    await unfold('joints');
    await press('Show joints', '[data-part="joints"]');
    await run("const s = document.querySelector('[data-part=\"joints\"] select'); s.selectedIndex = [...s.options].findIndex((o) => o.textContent === 'Left knee'); s.dispatchEvent(new Event('change'));");
    await sleep(200);
    check('a pose opened from a file is the one that was saved', (await slider('Bend')) === 76, String(await slider('Bend')));

    // A garment draped in one pose and worn in another.
    await open('block=t-shirt&lang=en&theme=dark&layout=room&view=front&drape=1');
    await calm();
    await picture('worn-standing');
    await click('[data-pose="t"]');
    check('a pose sets the garment going by itself', (await text('.bottom-centre')).length > 0 && (await run("return document.querySelector('#app').dataset.settled === undefined")));
    await sleep(700);
    await picture('worn-halfway');
    await calm();
    await picture('worn-t');
    await click('[data-pose="sitting"]');
    await calm();
    await picture('worn-sitting');
    await unfold('motion');
    await click('[data-motion="walk"]');
    await press('Play', '[data-part="motion"]');
    check('a movement plays', (await text('[data-part="motion"]')).includes('End'));
    await sleep(4000);
    await picture('worn-walking');
    await press('Pause', '[data-part="motion"]');
    check('pauses', (await text('[data-part="motion"]')).includes('Go on'));
    await press('Go on', '[data-part="motion"]');
    await press('End', '[data-part="motion"]');
    await calm();
    check('and ends', !(await text('[data-part="motion"]')).includes('End'));

    // The finer measurements, and the skin.
    await open('lang=en&theme=dark&layout=room&view=front');
    await unfold('details');
    await click('[data-measure="neck"] input[type=checkbox]');
    await type('[data-measure="neck"] .num', 36);
    check('a measurement that is ticked can be typed', Number(await run("return document.querySelector('[data-measure=\"neck\"] .num').value")) === 36);
    await run("const r = [...document.querySelectorAll('[data-part=\"details\"] .field')].find((f) => f.textContent.startsWith('Belly')).querySelector('input'); r.value = 100; r.dispatchEvent(new Event('change'));");
    await sleep(1200);
    await picture('belly');
    await press('Reset size');
    check('and all of it goes back', (await count('[data-measure] .num')) === 0);
    await unfold('skin');
    await type('[data-part="skin"] .color', '#b07050');
    const pixel = await run("const c = document.querySelector('.view-room canvas'); const p = document.createElement('canvas'); p.width = c.width; p.height = c.height; const g = p.getContext('2d'); g.drawImage(c, 0, 0); let n = 0; const d = g.getImageData(0, 0, p.width, p.height).data; for (let i = 0; i < d.length; i += 4) if (d[i] > d[i + 2] + 30) n++; return n;");
    check('the skin takes a colour', pixel > 5000, String(pixel));
    check('no errors', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
  }
  console.log(`\n${passed} passed, ${problems.length} to look at; pictures in ${out}`);
  for (const p of problems) console.log(`  ${p}`);
  process.exitCode = problems.length ? 1 : 0;
}

await main();
