// The fitting room in a real browser, used as a person would: styles, maps, measures, placing,
// preferences, pictures. Build first ("npm run build").
//
//   node tools/seeing-check.mjs
//
// Pictures are left in out/seeing-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'seeing-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9400 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

/** What in the room or an open window is cut, lies over something else or leaves its place. */
const INSPECT = `
  const shown = (e) => e.offsetParent !== null && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const bad = [];
  for (const e of document.querySelectorAll('.view-room button, .view-room .field-label, .view-room .section-head, .legend *, .window button, .window .field-label, .window .section-head')) {
    if (!shown(e)) continue;
    const s = getComputedStyle(e);
    if (e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis' && s.display !== 'inline') bad.push('cut: ' + e.textContent.slice(0, 30));
  }
  const all = [...document.querySelectorAll('.view-room > .ov')].filter(shown);
  all.forEach((a, i) => all.slice(i + 1).forEach((b) => {
    const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
    if (Math.min(p.right, q.right) - Math.max(p.left, q.left) > 1 && Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) > 1) bad.push('overlap: ' + a.className + ' / ' + b.className);
  }));
  const v = document.querySelector('.view-room').getBoundingClientRect();
  for (const e of all) {
    const r = e.getBoundingClientRect();
    if (r.right > v.right + 1 || r.bottom > v.bottom + 1 || r.left < v.left - 1 || r.top < v.top - 1) bad.push('outside the room: ' + e.className);
  }
  for (const e of document.querySelectorAll('.card-body, .prefs-body, .picture-form')) if (shown(e) && e.scrollWidth > e.clientWidth + 1) bad.push('wider than its card: ' + e.className);
  return [...new Set(bad)];
`;

/** How much colour there is in the room: the share of its points whose channels differ. */
const COLOUR = `
  const c = document.querySelector('.view-room canvas');
  const p = document.createElement('canvas');
  [p.width, p.height] = [c.width, c.height];
  const g = p.getContext('2d');
  g.drawImage(c, 0, 0);
  const d = g.getImageData(0, 0, p.width, p.height).data;
  let hue = 0;
  let sum = 0;
  for (let i = 0; i < d.length; i += 4) {
    if (Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2]) > 60) hue++;
    sum = (sum * 31 + d[i] + d[i + 1] * 3 + d[i + 2] * 7) % 1000003;
  }
  return { hue: (hue * 4) / d.length, sum };
`;

async function main() {
  rmSync(out, { recursive: true, force: true });
  const downloads = join(out, 'downloads');
  mkdirSync(downloads, { recursive: true });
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
  const pageErrors = [];
  try {
    for (let i = 0; i < 100 && !page; i++) {
      page = await connect(PORT).catch(() => null);
      if (!page) await sleep(100);
    }
    const { send, run, until, on } = page;
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    const errors = pageErrors;
    on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails.exception?.description ?? e.exceptionDetails.text));
    await send('Runtime.enable');
    await send('Page.enable');
    await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: downloads });
    const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      // The file dialog of the browser cannot be answered here: files go to the downloads.
      await run('window.showSaveFilePicker = undefined');
      await sleep(300);
    };
    const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra });
    const move = (x, y, extra = {}) => send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, ...extra });
    const drag = async (from, to, extra) => {
      await move(...from, extra);
      await mouse('mousePressed', ...from, extra);
      for (let i = 1; i <= 8; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / 8, from[1] + ((to[1] - from[1]) * i) / 8, extra);
      await mouse('mouseReleased', ...to, extra);
      await sleep(120);
    };
    const click = (x, y, extra) => drag([x, y], [x, y], extra);
    const key = async (k, code = k, extra = {}) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 && !extra.modifiers ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(80);
    };
    const box = (selector) => run(`const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const centre = async (selector) => {
      const [x, y, w, hh] = await box(selector);
      return [x + w / 2, y + hh / 2];
    };
    /** Clicks the button with these words, inside the part that is named. */
    const press = async (words, inside = '.view-room') => {
      const done = await run(`const b = [...document.querySelectorAll(${JSON.stringify(`${inside} button`)})].find((b) => (b.textContent.trim() === ${JSON.stringify(words)} || b.title === ${JSON.stringify(words)}) && !b.disabled); b?.click(); return !!b;`);
      if (!done) check(`there is a button "${words}"`, false);
      await sleep(120);
    };
    /** Chooses in the drop-down, or types in the field, beside a label. */
    const set = async (label, value, inside = '.room-card') => {
      const done = await run(`
        const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label').textContent === ${JSON.stringify(label)});
        if (!f) return false;
        const toggle = f.querySelector('.toggle');
        if (toggle) { if (toggle.getAttribute('aria-checked') !== ${JSON.stringify(String(value))}) toggle.click(); return true; }
        const e = f.querySelector('select, input');
        if (e.tagName === 'SELECT') e.selectedIndex = [...e.options].findIndex((o) => o.textContent === ${JSON.stringify(String(value))});
        else e.value = ${JSON.stringify(String(value))};
        e.dispatchEvent(new Event('change', { bubbles: true }));
        return true;`);
      if (!done) check(`there is a field "${label}"`, false);
      await sleep(150);
    };
    const value = (label, inside = '.room-card') => run(`const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label').textContent === ${JSON.stringify(label)}); const e = f?.querySelector('input, select'); return e ? (e.tagName === 'SELECT' ? e.selectedOptions[0]?.textContent : e.value) : f?.querySelector('.readout')?.textContent ?? null;`);
    const inspect = async (what) => {
      const bad = await run(INSPECT);
      check(`${what}: nothing cut, nothing on top of anything`, bad.length === 0, bad.join(' | '));
    };

    // ---- the cards at every width --------------------------------------------------------------
    for (const lang of ['es', 'en']) {
      for (const [width, height] of [[1440, 900], [1060, 760], [760, 900], [390, 800]]) {
        await size(width, height);
        await open(`block=t-shirt&lang=${lang}&theme=dark&layout=room`);
        for (const title of lang === 'es' ? ['Visualización', 'Mapas', 'Cinta métrica', 'Colocación'] : ['Display', 'Maps', 'Tape measure', 'Placing']) {
          await press(title, '.view-room .ov-tl');
          await inspect(`${lang} ${width} x ${height} ${title}`);
          if (lang === 'es') await picture(`${width}-${title}`);
        }
      }
    }

    // ---- styles and maps -----------------------------------------------------------------------
    await size(1440, 900);
    await open('block=t-shirt&lang=en&theme=dark&layout=room&settle=1&view=front');
    await sleep(500);
    const plain = await run(COLOUR);
    await press('Display', '.view-room .ov-tl');
    const seen = new Set([plain.sum]);
    for (const style of ['Fabrics with thickness', 'See-through', 'Grey', 'Mesh', 'A colour per piece']) {
      await set('Garment', style);
      await sleep(200);
      const now = await run(COLOUR);
      check(`the style "${style}" looks like no other`, !seen.has(now.sum));
      seen.add(now.sum);
      await picture(`style-${style.replaceAll(' ', '-')}`);
    }
    check('only a colour per piece brings colours', (await run(COLOUR)).hue > 0.005 && plain.hue === 0);
    await set('Garment', 'Fabrics');
    await set('Mannequin', 'Mesh');
    await sleep(200);
    await picture('mannequin-mesh');
    check('the mannequin is drawn as a mesh', !seen.has((await run(COLOUR)).sum));
    await set('Mannequin', 'Grey');
    await set('Seams', true);
    await sleep(200);
    const seams = (await run(COLOUR)).sum;
    check('seams are shown', seams !== plain.sum);
    await picture('seams');
    await set('Seams', false);
    await set('Cut the view', true);
    await sleep(200);
    const cut = (await run(COLOUR)).sum;
    check('the section hides what is above it', cut !== plain.sum);
    await picture('section');
    const z = Number(await value('Y'));
    const arrow = await run("const p = document.querySelector('[data-move=\"1\"]'); const l = p.getTotalLength(); const m = p.getPointAtLength(l * 0.8); const r = document.querySelector('.room-marks').getBoundingClientRect(); return [r.left + m.x, r.top + m.y];");
    await drag(arrow, [arrow[0], arrow[1] + 60]);
    check('its frame is moved with the handle', Number(await value('Y')) < z - 20, `${z} to ${await value('Y')}`);
    await set('Cut the view', false);
    await press('From the side', '.room-card');
    await sleep(200);
    check('another light', (await run(COLOUR)).sum !== plain.sum);
    await press('Studio', '.room-card');

    await press('Maps', '.view-room .ov-tl');
    for (const map of ['Strain', 'Stress', 'Pressure on the body', 'Distance to the body', 'Fit']) {
      await set('Map', map);
      await sleep(250);
      const now = await run(COLOUR);
      check(`the map "${map}" colours the garment and has its scale`, now.hue > 0.0005 && (await run("return document.querySelectorAll('.legend-step').length")) === (map === 'Fit' ? 4 : 8), JSON.stringify(now));
      await picture(`map-${map.split(' ')[0]}`);
    }
    const worst = () => run("return Number(/unworn|worn ([\\d.]+) %/.exec(document.querySelector('.legend').textContent)?.[1] ?? 100)");
    const roughly = await worst();
    check('the scale says when the cloth is only roughly settled', (await run("return document.querySelector('.legend').textContent")).includes('Rough'));
    await press('Settle finely', '.room-card');
    await until('it settles', "return document.querySelector('.legend') && !document.querySelector('.legend').textContent.includes('Rough')", 60_000);
    await sleep(8_000);
    check('settled finely, a loose T-shirt can be worn', (await worst()) < Math.min(roughly, 5), `${roughly} then ${await worst()}`);
    await picture('map-settled');
    await set('Map', 'Strain');
    await set('Palette', 'Grey');
    await sleep(200);
    check('the grey palette has no colour', (await run(COLOUR)).hue === 0);
    await set('Palette', 'Colour');
    await set('Top of scale', 105);
    check('the scale follows its top', (await run("return document.querySelector('.legend-step').textContent")).includes('105'));
    const [rx, ry, rw, rh] = await box('.view-room');
    const chest = [rx + rw / 2, ry + rh * 0.3];
    await click(...chest);
    check('a click reads the map there', /Stretch: -?\d/.test(await run("return document.querySelector('.legend').textContent")), await run("return document.querySelector('.legend').textContent"));
    await picture('map-point');
    await inspect('a map with its point');
    await set('Map', 'None');

    // ---- measures ------------------------------------------------------------------------------
    await press('Tape measure', '.view-room .ov-tl');
    await press('Between two points', '.room-card');
    await click(chest[0] - 40, chest[1]);
    await move(chest[0] + 30, chest[1] + 20);
    await sleep(80);
    await picture('measure-second');
    await click(chest[0] + 40, chest[1] + 20);
    const rows = () => run("return [...document.querySelectorAll('.room-card .list-row')].map((r) => r.textContent)");
    check('two clicks on the garment measure it', (await rows()).length === 1 && /\d cm/.test((await rows())[0]), JSON.stringify(await rows()));
    await press('Round', '.room-card');
    await click(chest[0], ry + rh * 0.38);
    const round = (await rows())[1] ?? '';
    check('one click measures round it', Number(/([\d.]+) cm/.exec(round)?.[1]) > 70, round);
    await set('On', 'Mannequin');
    await press('Height', '.room-card');
    await click(rx + rw / 2, ry + rh * 0.115);
    const tall = (await rows())[2] ?? '';
    check('the height of a point of the mannequin', Number(/([\d.]+) cm/.exec(tall)?.[1]) > 130, tall);
    await picture('measures');
    await inspect('measures');
    await run("document.querySelector('.room-card .list-row').click()");
    await sleep(100);
    const before = (await rows())[0];
    const grip = await centre('.tape-end[data-end="to_"]');
    await drag(grip, [grip[0] + 20, grip[1] + 40]);
    check('an end is dragged elsewhere', (await rows())[0] !== before, `${before} / ${(await rows())[0]}`);
    await set('Tape', 'Taut');
    await press('Table (CSV)…', '.room-card');
    await sleep(300);
    check('the measures are saved as a table', readdirSync(downloads).some((f) => f.endsWith('.csv')), readdirSync(downloads).join());
    await key('Escape');
    // The cloth moves and the measure with it: pulled by the hand, as anyone would.
    const still = await run("return document.querySelector('.tape').getAttribute('d')");
    await mouse('mousePressed', chest[0], chest[1] + 60);
    for (let i = 1; i <= 10; i++) {
      await mouse('mouseMoved', chest[0] + i * 12, chest[1] + 60);
      await sleep(60);
    }
    await sleep(500);
    check('measures follow the cloth as it is pulled', (await run("return document.querySelector('.tape').getAttribute('d')")) !== still);
    await picture('measures-pulled');
    await mouse('mouseReleased', chest[0] + 120, chest[1] + 60);

    // ---- placing -------------------------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=light&layout=room&view=front');
    await run("document.querySelector('.panel-left .list-row').click()");
    await press('Placing', '.view-room .ov-tl');
    await set('Arrangement points', true);
    await picture('points');
    check('arrangement points stand round the mannequin', (await run("return document.querySelectorAll('.body-point').length")) > 20);
    const stands = () => value('Stands on');
    const was = await stands();
    await click(...(await centre('[data-point="left-leg.thigh.front"]')));
    check('a click on one puts the piece there', (await stands())?.includes('Left leg, thigh, front'), `${was} / ${await stands()}`);
    await picture('on-point');
    await set('Distance', 60);
    check('its distance is changed', Math.abs(Number(await value('Distance')) - 60) < 1, await value('Distance'));
    await set('Arrangement points', false);
    await key('z', 'KeyZ', { modifiers: 2 });
    await key('z', 'KeyZ', { modifiers: 2 });
    check('each is one undo', (await stands()) === was, `${was} / ${await stands()}`);
    const along = async () => Number(await value('Along'));
    const high = await along();
    const up = await run("const p = document.querySelector('[data-move=\"1\"]'); const m = p.getPointAtLength(p.getTotalLength() * 0.8); const r = document.querySelector('.room-marks').getBoundingClientRect(); return [r.left + m.x, r.top + m.y];");
    await drag(up, [up[0], up[1] - 50]);
    const lifted = await along();
    check('the handle lifts the piece', lifted > high + 30, `${high} to ${lifted}`);
    await picture('gizmo');
    await key('z', 'KeyZ', { modifiers: 2 });
    check('a drag of it is one undo', (await along()) === high);
    const ring = await run("const p = document.querySelector('[data-turn=\"2\"]'); const m = p.getPointAtLength(0); const r = document.querySelector('.room-marks').getBoundingClientRect(); return [r.left + m.x, r.top + m.y];");
    await drag(ring, [ring[0] - 40, ring[1] - 50]);
    check('a ring turns it', (await value('Stands on')) !== was, String(await value('Stands on')));
    await key('z', 'KeyZ', { modifiers: 2 });
    await click((await box('.view-room'))[0] + 60, (await box('.view-room'))[1] + (await box('.view-room'))[3] - 70);
    await run("document.querySelector('.panel-left .list-row').click(); document.activeElement.blur()");
    await key('ArrowUp');
    check('an arrow key moves it by its step', Math.abs((await along()) - high - 10) < 1, `${high} to ${await along()}`);
    await key('z', 'KeyZ', { modifiers: 2 });
    await press('Stand on the body', '.room-card');
    const [vx, vy, vw, vh] = await box('.view-room');
    await move(vx + vw / 2, vy + vh * 0.45);
    await sleep(100);
    await click(vx + vw / 2 - 12, vy + vh * 0.41);
    await picture('placed');
    check('a piece is stood on the body where it is clicked', (await along()) !== high, String(await value('Stands on')));
    await press('Lay all flat', '.room-card');
    await picture('flat');
    await press('Arrange by name', '.room-card');
    check('pieces are arranged by name', (await run("return document.querySelector('.toast')?.textContent ?? ''")).startsWith('4 placed'), await run("return document.querySelector('.toast')?.textContent ?? ''"));
    await picture('by-name');

    // ---- the axes, saved views, preferences ----------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room');
    const pixels = async () => (await run(COLOUR)).sum;
    const free = await pixels();
    await click(...(await centre('[data-axis="x"]')));
    await sleep(200);
    const side = await pixels();
    check('a click on an axis looks along it', side !== free);
    await picture('axis');
    await run("document.querySelectorAll('.nav-button')[1].click()");
    await sleep(200);
    check('perspective is switched off', (await pixels()) !== side);
    await run("document.querySelectorAll('.nav-button')[0].click()");
    await press('Display', '.view-room .ov-tl');
    await press('Add this view', '.room-card');
    await run("document.querySelector('[data-axis]') && 0");
    check('the view is in the list', (await run("return document.querySelectorAll('.saved-view').length")) === 1);
    await run("document.activeElement.blur()");
    await key('2', 'Digit2');
    await sleep(200);
    const behind = await pixels();
    await run("document.querySelector('.saved-view button').click()");
    await sleep(200);
    check('and is gone back to', (await pixels()) !== behind);
    await open('block=t-shirt&lang=en&theme=dark&layout=room');
    await press('Display', '.view-room .ov-tl');
    check('saved views are there after starting again', (await run("return document.querySelectorAll('.saved-view').length")) === 1);
    await run("document.querySelector('.brand').click()");
    await run("[...document.querySelectorAll('.menu-item')].find((m) => m.textContent.startsWith('Preferences')).click()");
    await sleep(150);
    await picture('preferences');
    await inspect('the preferences');
    await set('Decimals in cm', 3, '.window');
    await set('Arrow key in the room', 25, '.window');
    await set('Handle', 'One each (Q, W, E)', '.window');
    await run("document.querySelector('[data-function=\"ui.frame\"] .keys-btn').click()");
    await key('g', 'KeyG', { modifiers: 2 });
    check('a function is given other keys', (await run("return document.querySelector('[data-function=\"ui.frame\"] .keys-btn').textContent")) === 'Ctrl+G');
    await run("document.querySelector('[data-function=\"ui.back\"] .keys-btn').click()");
    await key('g', 'KeyG', { modifiers: 2 });
    check('keys that are taken are refused', (await run("return document.querySelector('.toast')?.textContent ?? ''")).includes('already belongs'));
    await picture('keys');
    await set('Theme', 'Light theme', '.window');
    check('the theme changes at once', (await run('return document.documentElement.dataset.theme')) === 'light');
    await press('Close', '.window');
    await open('block=t-shirt&lang=en&layout=room&view=front');
    check('preferences are kept', (await run('return document.documentElement.dataset.theme')) === 'light');
    await run("document.querySelector('.panel-left .list-row').click(); document.activeElement.blur()");
    check('lengths have the decimals chosen', /\.\d{3} cm/.test(await run("return document.querySelector('.panel-right').textContent")));
    const focusRoom = await box('.view-room');
    await click(focusRoom[0] + 80, focusRoom[1] + focusRoom[3] - 90);
    await run("document.querySelector('.panel-left .list-row').click(); document.activeElement.blur()");
    check('the divided handle is put away until it is called', (await run("return document.querySelectorAll('[data-move], [data-turn]').length")) === 0);
    await key('w', 'KeyW');
    check('W brings the arrows alone', (await run("return [document.querySelectorAll('[data-move]').length, document.querySelectorAll('[data-turn]').length].join()")) === '4,0');
    await key('e', 'KeyE');
    check('E the rings alone', (await run("return [document.querySelectorAll('[data-move]').length, document.querySelectorAll('[data-turn]').length].join()")) === '0,3');
    const far = await pixels();
    await key('f', 'KeyF');
    check('the old key no longer does it', (await pixels()) === far);
    await key('g', 'KeyG', { modifiers: 2 });
    await sleep(200);
    check('the new keys do', (await pixels()) !== far);

    // ---- repeating, hiding, and other people's mouse --------------------------------------------
    const menu = async (start) => {
      await run("document.querySelector('.brand').click()");
      await run(`[...document.querySelectorAll('.menu-item')].find((m) => m.textContent.startsWith('${start}')).click()`);
      await sleep(150);
    };
    const pick = (n) => run(`document.querySelectorAll('.panel-left .list-row')[${n}].click(); document.activeElement.blur()`);
    const layerOf = () => run("return [...document.querySelectorAll('.panel-right .field')].find((f) => f.textContent.startsWith('Layer')).querySelector('input').value");
    await pick(0);
    await set('Layer', 2, '.panel-right');
    await pick(1);
    await key('.', 'Period');
    check('the last action is repeated on another piece', (await layerOf()) === '2', await layerOf());
    // Seen from the front, hiding the back would change nothing on the screen.
    await pick(0);
    await press('Display', '.view-room .ov-tl');
    const whole = await pixels();
    await press('Hide selected', '.room-card');
    await sleep(200);
    const without = await pixels();
    check('a piece is hidden', without !== whole && (await run("return document.querySelector('.room-card').textContent")).includes('Hidden: 1'));
    await press('Show all', '.room-card');
    await press('Only the selected', '.room-card');
    await sleep(200);
    const alone = await pixels();
    check('one piece is shown alone', alone !== without && alone !== whole);
    await picture('alone');
    await press('Back to everything', '.room-card');
    await sleep(200);
    check('and everything comes back', (await pixels()) === whole);
    await press('Close', '.room-card');
    await menu('Preferences');
    await set('Mouse in the room', 'Maya', '.window');
    await set('Turn round what is selected', true, '.window');
    await press('Close', '.window');
    const [nx, ny, , nh] = await box('.view-room');
    const corner = [nx + 70, ny + nh - 80];
    const quiet = await pixels();
    await drag(corner, [corner[0] + 60, corner[1]]);
    check('with Maya’s mouse a plain drag turns nothing', (await pixels()) === quiet);
    await drag(corner, [corner[0] + 60, corner[1]], { modifiers: 1 });
    await sleep(150);
    const round2 = await pixels();
    check('and one with Alt turns the view', round2 !== quiet);
    await pick(2);
    await sleep(200);
    check('the view turns round what is selected', (await pixels()) !== round2);
    await press('Display', '.view-room .ov-tl');
    const seenAt = await value('Distance');
    await press('Frame selected', '.room-card');
    check('what is selected is framed', Number(await value('Distance')) < Number(seenAt), `${seenAt} to ${await value('Distance')}`);
    await press('Close', '.room-card');

    // ---- pictures ------------------------------------------------------------------------------
    await run("document.querySelector('.brand').click()");
    await run("[...document.querySelectorAll('.menu-item')].find((m) => m.textContent.startsWith('Pictures')).click()");
    await sleep(150);
    await picture('pictures');
    await inspect('the pictures window');
    await set('What', 'Turntable', '.window');
    await set('Width', 300, '.window');
    await set('How many', 4, '.window');
    await set('Background', 'Transparent', '.window');
    await press('Make and save…', '.window');
    await until('the turn is drawn', "return !document.querySelector('.window')", 60_000);
    await sleep(500);
    const made = readdirSync(downloads).find((f) => f.endsWith('.zip'));
    check('a turn is saved as a set of pictures', !!made && statSync(join(downloads, made)).size > 5_000, readdirSync(downloads).join());

    // ---- saving by itself ----------------------------------------------------------------------
    // A minute lasts a fifth of a second here, so that the ten of them pass while the check waits.
    await open('block=skirt&lang=en&layout=room&minute=200');
    await sleep(5_000);
    await open('lang=en&layout=room');
    await until('the copy is offered', "return document.querySelector('.recover')", 5_000).catch(() => null);
    check('a garment left without saving is offered again', (await run("return !!document.querySelector('.recover')")) === true);
    await picture('recover');
    await press('Open the copy', '.recover');
    check('and opens', (await run("return document.querySelectorAll('.panel-left .list-row').length")) === 2);
    check('no error was thrown', errors.length === 0, errors.join(' | ').slice(0, 600));
  } catch (error) {
    await page?.run('return document.body.innerText.slice(0, 300)').then((text) => console.log(text, pageErrors.join('\n')), () => undefined);
    throw error;
  } finally {
    ended = true;
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/seeing-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
