// Pictures and motion in a real browser, used as a person would: the final render and its lights, the
// timeline, remarks on the cloth and versions side by side. Build first ("npm run build").
//
//   node tools/render-check.mjs
//
// Pictures are left in out/render-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync } from 'node:zlib';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'render-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9900 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

/** What in the views, the inspector or the timeline is cut or lies over something else. */
const INSPECT = `
  const shown = (e) => e.offsetParent !== null && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const bad = [];
  for (const e of document.querySelectorAll('.view-render button, .panel-right .field-label, .panel-right .section-head, .panel-right button, .timeline button, .timeline .track-name, .window button, .window .field-label')) {
    if (!shown(e)) continue;
    const s = getComputedStyle(e);
    if (e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis' && s.display !== 'inline') bad.push('cut: ' + (e.textContent || e.title).slice(0, 30));
  }
  for (const e of document.querySelectorAll('.panel-right .panel-body, .timeline, .review-window')) if (shown(e) && e.scrollWidth > e.clientWidth + 1) bad.push('wider than its place: ' + e.className);
  const all = [...document.querySelectorAll('.view-render > .ov')].filter(shown);
  all.forEach((a, i) => all.slice(i + 1).forEach((b) => {
    const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
    if (Math.min(p.right, q.right) - Math.max(p.left, q.left) > 1 && Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) > 1) bad.push('overlap: ' + a.className + ' / ' + b.className);
  }));
  return [...new Set(bad)];
`;

/** What a canvas shows: how bright it is on average, how much it varies, and a sum that tells pictures apart. */
const LOOK = (selector) => `
  const c = document.querySelector(${JSON.stringify(selector)});
  if (!c || c.width < 2) return null;
  const p = document.createElement('canvas');
  [p.width, p.height] = [c.width, c.height];
  const g = p.getContext('2d');
  g.drawImage(c, 0, 0);
  const d = g.getImageData(0, 0, p.width, p.height).data;
  let sum = 0, mean = 0, square = 0, hue = 0, clear = 0, centre = 0, middle = 0, inner = 0;
  for (let i = 0; i < d.length; i += 4) {
    const v = (d[i] + d[i + 1] + d[i + 2]) / 3;
    mean += v;
    square += v * v;
    if (Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2]) > 40) hue++;
    if (d[i + 3] < 8) clear++;
    sum = (sum * 31 + d[i] + d[i + 1] * 3 + d[i + 2] * 7) % 1000003;
    const [x, y] = [(i / 4) % p.width, Math.floor(i / 4 / p.width)];
    if (x > p.width / 3 && x < (p.width * 2) / 3 && y > p.height / 3 && y < (p.height * 2) / 3) {
      centre += v;
      if (Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2]) > 40) middle++;
      inner++;
    }
  }
  const n = d.length / 4;
  mean /= n;
  return { width: c.width, height: c.height, mean, spread: Math.sqrt(Math.max(0, square / n - mean * mean)), hue: hue / n, clear: clear / n, sum, centre: centre / Math.max(inner, 1), middle: middle / Math.max(inner, 1) };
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
    /** Clicks the button with these words or this title, inside the part that is named. */
    const press = async (words, inside = '.view-render') => {
      const done = await run(`const b = [...document.querySelectorAll(${JSON.stringify(`${inside} button, ${inside} [role=button]`)})].find((b) => (b.textContent.trim() === ${JSON.stringify(words)} || b.title === ${JSON.stringify(words)} || b.getAttribute('aria-label') === ${JSON.stringify(words)}) && !b.disabled); b?.click(); return !!b;`);
      if (!done) check(`there is a button "${words}"`, false);
      await sleep(150);
      return done;
    };
    /** Chooses an item of the menu that is open. */
    const choose = async (words) => {
      const done = await run(`const m = [...document.querySelectorAll('.menu-item')].find((m) => m.textContent.trim().startsWith(${JSON.stringify(words)})); m?.click(); return !!m;`);
      if (!done) check(`the menu has "${words}"`, false);
      await sleep(150);
    };
    /** Chooses in the drop-down, or types in the field, beside a label. */
    const set = async (label, value, inside = '.panel-right') => {
      const done = await run(`
        const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label')?.textContent === ${JSON.stringify(label)});
        if (!f) return false;
        const toggle = f.querySelector('.toggle');
        if (toggle) { if (toggle.getAttribute('aria-checked') !== ${JSON.stringify(String(value))}) toggle.click(); return true; }
        const e = f.querySelector('select, input');
        if (e.tagName === 'SELECT') {
          const i = [...e.options].findIndex((o) => o.textContent === ${JSON.stringify(String(value))});
          if (i < 0) return false;
          e.selectedIndex = i;
        } else e.value = ${JSON.stringify(String(value))};
        if (e.type === 'range') e.dispatchEvent(new Event('input', { bubbles: true }));
        e.dispatchEvent(new Event('change', { bubbles: true }));
        return true;`);
      if (!done) check(`there is a field "${label}" that takes "${value}"`, false);
      await sleep(150);
    };
    const value = (label, inside = '.panel-right') => run(`const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label')?.textContent === ${JSON.stringify(label)}); const e = f?.querySelector('input, select'); return e ? (e.tagName === 'SELECT' ? e.selectedOptions[0]?.textContent : e.value) : null;`);
    const inspect = async (what) => {
      const bad = await run(INSPECT);
      check(`${what}: nothing cut, nothing on top of anything`, bad.length === 0, bad.join(' | '));
    };
    const status = () => run("return document.querySelector('.render-status')?.textContent ?? ''");
    const rendered = (what, ms = 120_000) => until(what, "const s = document.querySelector('.render-status'); return !!s && !s.hidden && s.textContent.includes('done')", ms);
    const saved = (extension) => readdirSync(downloads).filter((f) => f.endsWith(extension));
    const clean = () => readdirSync(downloads).forEach((f) => rmSync(join(downloads, f), { force: true }));

    // Files the open dialogs are answered with, and what the clipboard is allowed.
    const files = join(out, 'files');
    mkdirSync(files, { recursive: true });
    let nextFile = null;
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    on('Page.fileChooserOpened', ({ backendNodeId }) => void send('DOM.setFileInputFiles', { files: nextFile ? [nextFile] : [], backendNodeId }).catch(() => undefined));
    await send('Browser.grantPermissions', { permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'], origin: base.replace(/\/$/, '') }).catch(() => undefined);
    const give = async (file, act) => {
      nextFile = file;
      await act();
      await sleep(600);
      nextFile = null;
    };
    // A measured lamp as its standard writes one, and surroundings warm above and cool below.
    writeFileSync(join(files, 'lamp.ies'), 'IESNA:LM-63-2002\n[LUMINAIRE] round\nTILT=NONE\n1 1000 2 3 1 1 2 0 0 0\n1 1 10\n0 45 90\n0\n500 250 0\n');
    const rgbe = (r, g, b) => {
      const m = Math.max(r, g, b);
      const e = Math.ceil(Math.log2(m));
      const k = 256 / 2 ** e;
      return [Math.min(255, Math.round(r * k)), Math.min(255, Math.round(g * k)), Math.min(255, Math.round(b * k)), e + 128];
    };
    const sky = [];
    for (let y = 0; y < 8; y++) for (let x = 0; x < 16; x++) sky.push(...(y < 4 ? rgbe(4, 1.2, 0.2) : rgbe(0.1, 0.3, 1.2)));
    const stripes = (() => {
      const [w, hh] = [64, 48];
      const rows = [];
      for (let y = 0; y < hh; y++) {
        const row = [0];
        for (let x = 0; x < w; x++) row.push(...(x < w / 2 ? [200, 30, 30] : [30, 160, 40]));
        rows.push(...row);
      }
      const chunk = (type, data) => {
        const b = Buffer.alloc(12 + data.length);
        b.writeUInt32BE(data.length, 0);
        b.write(type, 4);
        data.copy(b, 8);
        const crc = (buf) => {
          let c = ~0;
          for (const byte of buf) {
            c ^= byte;
            for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
          }
          return ~c >>> 0;
        };
        b.writeUInt32BE(crc(Buffer.concat([Buffer.from(type), data])), 8 + data.length);
        return b;
      };
      const head = Buffer.alloc(13);
      head.writeUInt32BE(w, 0);
      head.writeUInt32BE(hh, 4);
      head.set([8, 2, 0, 0, 0], 8);
      return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.from(rows))), chunk('IEND', Buffer.alloc(0))]);
    })();
    writeFileSync(join(files, 'behind.png'), stripes);
    writeFileSync(join(files, 'sky.hdr'), Buffer.concat([Buffer.from('#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 8 +X 16\n'), Buffer.from(sky)]));

    /** The size and kind of a PNG file. */
    const png = (file) => {
      const d = readFileSync(file);
      return { png: d.subarray(1, 4).toString() === 'PNG', width: d.readUInt32BE(16), height: d.readUInt32BE(20), alpha: d[25] === 6 };
    };
    /** How many pictures a file holds, as the browser decodes it. */
    const frames = (file, type) => run(`const d = await (await fetch('data:${type};base64,${readFileSync(file).toString('base64')}')).arrayBuffer(); const k = new ImageDecoder({ data: d, type: '${type}' }); await k.tracks.ready; return k.tracks.selectedTrack.frameCount;`);
    const pixelOf = (file, x, y) => run(`const i = await createImageBitmap(await (await fetch('data:image/png;base64,${readFileSync(file).toString('base64')}')).blob()); const c = document.createElement('canvas'); [c.width, c.height] = [i.width, i.height]; const g = c.getContext('2d'); g.drawImage(i, 0, 0); return [...g.getImageData(${x}, ${y}, 1, 1).data];`);
    const zipNames = (file) => {
      const d = readFileSync(file);
      const names = [];
      for (let i = 0; i + 30 < d.length; i++) {
        if (d.readUInt32LE(i) !== 0x02014b50) continue;
        const n = d.readUInt16LE(i + 28);
        names.push(d.subarray(i + 46, i + 46 + n).toString());
      }
      return names;
    };
    const tab = async (name) => {
      await run(`[...document.querySelectorAll('.panel-right .tab')].find((t) => t.textContent.trim() === ${JSON.stringify(name)}).click()`);
      await sleep(150);
    };
    const look = () => run(LOOK('.render-canvas'));
    /** Waits for the render that a change starts, and for it to clear up. */
    const again = async (what) => {
      await until(`${what}: the render begins again`, "return !(document.querySelector('.render-status')?.textContent ?? '').includes('done')", 4000).catch(() => undefined);
      await rendered(what);
      return look();
    };
    /** Makes what the output tab says, and waits for the file. */
    const make = async (what, extension) => {
      clean();
      await tab('Output');
      const final = "[...document.querySelectorAll('.panel-right button')].find((b) => b.textContent.trim() === 'Final render')";
      await press('Final render', '.panel-right');
      await until(`${what} begins`, `return ${final}?.disabled`, 5000);
      await until(`${what} is made`, `return ${final} && !${final}.disabled`, 240_000);
      for (let i = 0; i < 50 && saved(extension).length === 0; i++) await sleep(100);
      await sleep(300);
      return saved(extension).map((f) => join(downloads, f));
    };
    const roomClick = async (x, y) => click(x, y);
    const fromMenu = async (words) => {
      await run("document.querySelector('.brand').click()");
      await sleep(150);
      await choose(words);
    };
    const trackKeys = () => run("return [...document.querySelectorAll('.timeline .track-key')].map((k) => Number(k.querySelector('title').textContent))");
    const frameField = (name) => run(`return [...document.querySelectorAll('.timeline .track-field')].find((l) => l.firstChild.textContent === ${JSON.stringify(name)}).querySelector('input').value`);
    const setFrameField = async (name, v) => {
      await run(`const e = [...document.querySelectorAll('.timeline .track-field')].find((l) => l.firstChild.textContent === ${JSON.stringify(name)}).querySelector('input'); e.value = ${JSON.stringify(String(v))}; e.dispatchEvent(new Event('change', { bubbles: true }));`);
      await sleep(200);
    };
    const number = (text) => Number(String(text).replace(',', '.'));

    // ---- the render view -----------------------------------------------------------------------
    await size(1440, 900);
    await open('block=t-shirt&lang=en&theme=dark&layout=render&settle=1&view=front');
    await picture('render-empty');
    await inspect('the render view before a render');
    await tab('Quality');
    await set('Noise is under', 0.08);
    await tab('Output');
    await set('Width', 150);
    check('keeping the proportions makes the height follow', number(await value('Height')) === 200, await value('Height'));
    await run("document.querySelector('.render-prompt').click()");
    await rendered('the live render clears up');
    await picture('render-live');
    const first = await look();
    check('the live render draws the garment on its background', !!first && first.spread > 8 && first.width === 150, JSON.stringify(first));
    await tab('Camera');
    await set('Horizontal angle', 40);
    const turned = await again('a turn of the camera');
    check('the live render follows the camera', turned.sum !== first.sum);
    await set('Horizontal angle', 0);
    await again('the camera back');

    // Interactive size: the picture shown is made smaller.
    await tab('Output');
    await set('Width', 900);
    await until('the larger picture shows', "return document.querySelector('.render-canvas').width > 300", 30_000);
    const whole = (await look()).width;
    await run("const s = document.querySelector('.view-render .ov-tl select'); s.selectedIndex = 0; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await until('the picture is made smaller', `return document.querySelector('.render-canvas').width < ${whole}`, 30_000).catch(() => undefined);
    const half = (await look()).width;
    check('the live render is drawn at half its size when asked', half < whole * 0.6 && half > whole * 0.4, `${whole} then ${half}`);
    await run("const s = document.querySelector('.view-render .ov-tl select'); s.selectedIndex = 2; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(600);
    await press('Stop');
    const stopped = await status();
    await sleep(1500);
    check('stopping keeps the render where it was', (await status()) === stopped && stopped.includes('stopped'), `${stopped} | ${await status()}`);
    await set('Width', 150);
    await press('Live render');
    await rendered('the live render after stopping');

    // The camera of the render held while the room is turned.
    await press('Hold the camera of the render');
    const held = await look();
    await drag([1090, 250], [1050, 250]);
    await sleep(1200);
    check('a held camera is not moved by the room', (await look()).sum === held.sum && (await status()).includes('done'));
    await press('Hold the camera of the render');
    await again('the camera let go');
    check('let go, the render follows the room again', (await look()).sum !== held.sum);

    // Sharp where it is clicked.
    await tab('Camera');
    const sharpBefore = number(await value('Sharp at'));
    await press('Click what is to be sharp');
    const [cx, cy, cw, ch] = await box('.render-canvas');
    await click(cx + cw / 2, cy + ch * 0.4);
    const sharpAfter = number(await value('Sharp at'));
    check('clicking the garment puts the focus on it', Math.abs(sharpAfter - sharpBefore) > 100 && sharpAfter > 1000 && sharpAfter < 20_000, `${sharpBefore} to ${sharpAfter}`);

    // The preview kept and copied.
    clean();
    await press('Save the picture as it is');
    await sleep(800);
    const previews = saved('.png');
    check('the picture is saved as it is shown', previews.length === 1 && png(join(downloads, previews[0])).width === 150, previews.join());
    await press('Copy the picture');
    await sleep(500);
    check('the picture is copied', (await run("return [...document.querySelectorAll('.toast')].map((t) => t.textContent).join()")).includes('Picture copied'));

    // Only a region.
    await press('Render only a region');
    await drag([cx + cw * 0.25, cy + ch * 0.2], [cx + cw * 0.75, cy + ch * 0.6]);
    check('the region is marked over the picture', await run("const m = document.querySelector('.render-region'); return !m.hidden && m.getBoundingClientRect().width > 20"));
    let made = await make('a region', '.png');
    let p = png(made[0]);
    check('only the region is rendered', p.png && Math.abs(p.width - 75) <= 2 && Math.abs(p.height - 80) <= 2, JSON.stringify(p));
    await press('Render only a region');
    check('the region is let go', await run("return document.querySelector('.render-region').hidden"));

    // ---- the camera ------------------------------------------------------------------------------
    await tab('Camera');
    await press('Live render');
    const plain = await again('the whole picture');
    await set('ISO', 400);
    const bright = await again('a more sensitive film');
    check('a higher ISO makes the picture brighter', bright.mean > plain.mean + 3, `${plain.mean} to ${bright.mean}`);
    await set('ISO', 100);
    await set('Shutter 1/s', 15);
    const slow = await again('a slower shutter');
    check('a slower shutter makes it brighter', slow.mean > plain.mean + 3);
    await set('Shutter 1/s', 60);
    await set('f-number', 4);
    const open4 = await again('a wider opening');
    check('a wider opening makes it brighter', open4.mean > plain.mean + 3);
    await set('Blur the rest', true);
    await set('f-number', 0.8);
    await set('Sharp at', 1500);
    const blurred = await again('blur');
    await picture('camera-blur');
    check('with depth of field what is not in focus is blurred', blurred.sum !== open4.sum);
    await set('Blur the rest', false);
    await set('f-number', 8);
    await set('Far', 1000);
    const far = await again('a near far limit');
    check('nothing beyond the far limit is drawn', far.spread < plain.spread * 0.6, `${plain.spread} to ${far.spread}`);
    await set('Far', 100000);
    await set('Width', 1.6);
    const wide = await again('a stretched picture');
    check('stretching widens the picture', wide.sum !== plain.sum);
    await set('Width', 1);
    await set('Lens', 'All round');
    const round = await again('a panorama');
    await picture('camera-panorama');
    check('a panoramic lens sees all round', round.sum !== plain.sum);
    await set('Lens', 'Normal');
    await set('Field of view', 50);
    check('a wider field of view sees more', (await again('a wider lens')).sum !== plain.sum);
    await set('Field of view', 28);
    await set('Distance', 3000);
    check('the distance of the camera brings it nearer', (await again('a nearer camera')).spread > plain.spread);
    await set('Distance', 7708);
    await again('the camera back');
    // Standing, the angles turn the camera where it is: the garment swings away from the middle.
    const yaw0 = number(await value('Horizontal angle'));
    await set('Horizontal angle', yaw0 + 12);
    const orbiting = await again('turned round the garment');
    await set('Horizontal angle', yaw0);
    await again('back');
    await set('The angles turn it', 'Where it stands');
    await set('Horizontal angle', yaw0 + 12);
    const standing = await again('turned where it stands');
    await picture('camera-standing');
    check('the angles can turn the camera where it stands instead of round the garment', standing.sum !== orbiting.sum && number(await value('Horizontal angle')) === yaw0 + 12);
    await set('Horizontal angle', yaw0);
    await set('The angles turn it', 'Round what it looks at');
    await again('back round the garment');
    await inspect('the camera tab');

    // ---- quality -------------------------------------------------------------------------------
    await tab('Quality');
    await set('Exposure', 1.5);
    const lighter = await again('more exposure');
    check('exposure makes the picture lighter', lighter.mean > plain.mean + 3);
    await set('Exposure', 0);
    const flat = await again('exposure back');
    await set('Contrast', 0.8);
    const contrasted = await again('contrast');
    check('contrast changes the picture', contrasted.sum !== flat.sum, `${flat.spread} to ${contrasted.spread}`);
    await set('Contrast', 0);
    await set('Curve', 'Reinhard');
    check('another curve gives other tones', (await again('Reinhard')).sum !== plain.sum);
    await set('Curve', 'Natural');
    await set('Brightest ray', 'Low (5)');
    await set('Light', 'High');
    await set('Materials', 'High');
    check('the quality settings render', (await again('high quality')).spread > 8);
    await set('Brightest ray', 'No limit');
    await set('Light', 'Medium');
    await set('Materials', 'Medium');
    check('the quality tab says how to make a render quicker or cleaner', (await run("return document.querySelector('.panel-right').innerText")).includes('A render stops when its noise'));
    await inspect('the quality tab');
    clean();
    await run("[...document.querySelectorAll('.panel-right button')].filter((b) => b.textContent.trim() === 'Save').pop().click()");
    await sleep(800);
    const settings = saved('.lrender');
    check('the render settings are saved to a file', settings.length === 1, readdirSync(downloads).join());
    await set('Noise is under', 0.1);
    await give(join(downloads, settings[0]), () => run("[...document.querySelectorAll('.panel-right button')].filter((b) => b.textContent.trim() === 'Open').pop().click()"));
    check('and read back', number(await value('Noise is under')) === 0.08, await value('Noise is under'));

    // A section of the view, and whether light comes through it.
    await press('Live render');
    const whole2 = await again('the whole garment');
    await press('Display', '.view-room .ov-tl');
    await set('Cut the view', true, '.room-card');
    await press('Display', '.view-room .ov-tl');
    const cut = await again('a section');
    check('the render is cut where the view is', cut.sum !== whole2.sum && cut.spread < whole2.spread, `${whole2.spread} to ${cut.spread}`);
    await set('Sections let light in', true);
    const through = await again('light through the section');
    await picture('section-light');
    check('a section can let the light in too', through.sum !== cut.sum);
    await set('Sections let light in', false);
    await press('Display', '.view-room .ov-tl');
    await set('Cut the view', false, '.room-card');
    await press('Display', '.view-room .ov-tl');

    // ---- lights --------------------------------------------------------------------------------
    await tab('Lights');
    const lights = () => run("return [...document.querySelectorAll('.light-list .row-name')].map((e) => e.textContent)");
    const lamps = () => run("return document.querySelectorAll('.stage-marks .lamp').length");
    check('the lights the render is made with are listed', (await lights()).length >= 2, (await lights()).join());
    await inspect('the lights tab');
    await set('Preset', 'From behind');
    const back = await again('lit from behind');
    check('a preset lights the garment another way', back.sum !== plain.sum);
    await set('Preset', 'Studio, low contrast');
    await again('the studio');
    for (const kind of ['Rectangle', 'Sphere', 'Spot', 'Directional']) {
      await press('Add light', '.panel-right');
      await choose(kind);
    }
    const four = await lights();
    check('a rectangle, a sphere, a spot and a directional light are added', four.length >= 6, four.join());
    // Lamps are seen once the room is far enough.
    await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 910, y: 400, deltaX: 0, deltaY: 1500 });
    await sleep(500);
    const marked = await lamps();
    check('the lamps are marked in the room', marked >= 4, String(marked));
    await picture('lights-room');
    const spot = four.indexOf('Spot');
    await run(`document.querySelectorAll('.light-list .list-row')[${spot}].click()`);
    await sleep(150);
    check('a spot has its cone, edge and soft shadow', (await value('Cone')) !== null && (await value('Soft edge')) !== null && (await value('Soft shadow')) !== null);
    await set('Name', 'Hair light');
    check('a light is renamed', (await lights()).includes('Hair light'));
    const x0 = number(await value('X'));
    const body = await run("const b = document.querySelector('.stage-marks .lamp.chosen .lamp-body'); const r = b.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    await drag(body, [body[0] + 40, body[1] + 10]);
    check('dragging a lamp moves it', number(await value('X')) !== x0, `${x0} to ${await value('X')}`);
    const turn0 = number(await value('Turn'));
    const tip = await run("const b = document.querySelector('.stage-marks .lamp.chosen .lamp-turn'); if (!b) return null; const r = b.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    if (tip) await drag(tip, [tip[0] - 30, tip[1] + 30]);
    check('dragging the end of its line turns it', !!tip && number(await value('Turn')) !== turn0, `${turn0} to ${await value('Turn')}`);
    // Its menu in the room: hidden, shown again.
    await run("document.querySelector('.stage-marks .lamp.chosen .lamp-body').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Hide');
    check('a lamp is hidden in the room', (await lamps()) === marked - 1);
    await press('Show all', '.panel-right');
    check('and all are shown again', (await lamps()) === marked);
    await fromMenu('Lights');
    check('the marks of the lamps are put away', (await lamps()) === 0);
    await fromMenu('Lights');
    check('and brought back', (await lamps()) === marked);
    // Off, colour, strength: what is seen, with the camera where it was.
    await tab('Camera');
    await set('Distance', 7708);
    await tab('Lights');
    const off = await run("const rows = [...document.querySelectorAll('.light-list .list-row')]; return rows.length");
    for (let i = 2; i < off; i++) await run(`document.querySelectorAll('.light-list .list-row')[${i}].querySelector('.icon-btn').click()`);
    await sleep(200);
    const lit = await again('the added lights off');
    await run("document.querySelectorAll('.light-list .list-row')[1].click()");
    await sleep(150);
    await set('Strength', 30);
    const strong = await again('a stronger key');
    check('a stronger light makes the garment brighter', strong.centre > lit.centre + 5, `${lit.centre} to ${strong.centre}`);
    await run("const c = document.querySelector('.panel-right input.color'); c.value = '#ff2000'; c.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(200);
    const red = await again('a red key');
    check('the colour of a light colours the garment', red.middle > lit.middle + 0.02, `${lit.middle} to ${red.middle}`);
    await picture('light-red');
    await run("document.querySelectorAll('.light-list .list-row')[1].querySelector('.icon-btn').click()");
    await sleep(200);
    check('a light turned off lights no more', (await again('the key off')).centre < strong.centre - 5);
    await run("document.querySelectorAll('.light-list .list-row')[1].querySelector('.icon-btn').click()");
    // The floor's shadow.
    await set('Shadow on the floor', false);
    check('the shadow on the floor can be left out', (await again('no shadow')).sum !== red.sum);
    await set('Shadow on the floor', true);
    // Saved and read back.
    clean();
    await run("[...document.querySelectorAll('.panel-right button')].find((b) => b.textContent.trim() === 'Save').click()");
    await sleep(800);
    const kept = saved('.llights');
    check('the lights are saved to a file', kept.length === 1, readdirSync(downloads).join());
    const before = (await lights()).length;
    await run("const row = [...document.querySelectorAll('.light-list .list-row')].find((r) => r.textContent.includes('Hair light')); row.click()");
    await sleep(150);
    await press('Delete', '.panel-right');
    check('a light is deleted', (await lights()).length === before - 1);
    await give(join(downloads, kept[0]), () => run("[...document.querySelectorAll('.panel-right button')].find((b) => b.textContent.trim() === 'Open').click()"));
    check('the lights come back from their file', (await lights()).length === before && (await lights()).includes('Hair light'), (await lights()).join());
    // Every light chosen at once: one strength for all of them.
    await press('Choose all', '.panel-right');
    check('every light is chosen at once', (await run("return document.querySelectorAll('.light-list .list-row.selected').length")) === (await lights()).length);
    await set('Strength', 3);
    const strengths = [];
    for (const i of [1, 2]) {
      await run(`document.querySelectorAll('.light-list .list-row')[${i}].click()`);
      await sleep(150);
      strengths.push(number(await value('Strength')));
    }
    check('and changed together', strengths.every((v) => v === 3), JSON.stringify(strengths));
    await run("document.querySelectorAll('.light-list .list-row')[1].dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }))");
    await run("document.querySelectorAll('.light-list .list-row')[3].dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }))");
    await sleep(150);
    check('Ctrl adds lights to those chosen', (await run("return document.querySelector('.panel-right').textContent")).includes('3 lights'));
    await run("document.querySelectorAll('.light-list .list-row')[1].click()");
    // A measured lamp and surroundings from a picture.
    await press('Add light', '.panel-right');
    await give(join(files, 'lamp.ies'), () => choose('Measured (IES)'));
    check('a measured lamp comes from its IES file', (await value('Lumens')) === 'As its file says', await value('Lumens'));
    await set('Lumens', 'Custom');
    check('its lumens can be one’s own', (await value('Lumens')) !== null && (await run("return [...document.querySelectorAll('.panel-right .field-label')].filter((l) => l.textContent === 'Lumens').length")) === 2);
    await run("const row = [...document.querySelectorAll('.light-list .list-row')].find((r) => r.textContent.includes('Dome')); row.click()");
    await sleep(150);
    await set('Angle', 90);
    await give(join(files, 'sky.hdr'), () => press('Open HDR picture', '.panel-right'));
    check('the dome takes its surroundings from a picture', (await value('Surroundings')) === 'From a file', await value('Surroundings'));
    const skyLit = await again('the surroundings of a picture');
    await picture('light-sky');
    check('and they colour the light', skyLit.hue > lit.hue, `${lit.hue} to ${skyLit.hue}`);
    await set('At a distance', true);
    check('a dome can be finite, with its radius, height and blend', (await value('Radius')) !== null && (await value('Seen from a height of')) !== null);
    await set('Radius', 2500);
    await set('Seen from a height of', 6000);
    const finite = await again('a finite dome');
    check('a finite dome lights the garment otherwise', finite.sum !== skyLit.sum);

    // ---- what comes out ----------------------------------------------------------------------------
    await set('Preset', 'Studio, low contrast');
    await press('Stop');
    await tab('Output');
    await inspect('the output tab');
    made = await make('a picture', '.png');
    p = png(made[0]);
    check('the final render is saved as a PNG of its size', p.png && p.width === 150 && p.height === 200 && !p.alpha, JSON.stringify(p));
    await set('Kind', 'JPG');
    made = await make('a JPG', '.jpg');
    check('or as a JPG', made.length === 1 && readFileSync(made[0])[0] === 0xff && readFileSync(made[0])[1] === 0xd8);
    await set('See-through', true);
    check('a see-through background takes PNG only', (await value('Kind')) === 'PNG');
    made = await make('a see-through picture', '.png');
    p = png(made[0]);
    check('a see-through picture keeps its alpha', p.alpha, JSON.stringify(p));
    await set('See-through', false);
    await run("const c = [...document.querySelectorAll('.panel-right .field')].find((f) => f.querySelector('.field-label').textContent === 'At the top').querySelector('input'); c.value = '#203040'; c.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(200);
    await set('Named after', 'A name of your own');
    await set('Name', 'Shirt study');
    made = await make('a named picture', '.png');
    check('the picture takes the name given', made.length === 1 && made[0].endsWith('Shirt study.png'), made.join());
    await set('Size', 'A5, 300 ppi');
    check('a size is chosen from the list', (await value('Width')) === '1748' && (await value('Pixels per inch')) === '300');
    await set('Orientation', 'Landscape');
    check('and turned on its side', (await value('Width')) === '2480');
    await set('Orientation', 'Portrait');
    await set('Width', 150);
    await set('Height', 200);
    // From saved views, and side by side.
    await press('Display', '.view-room .ov-tl');
    await press('Add this view', '.room-card');
    await drag([1000, 600], [1100, 600]);
    await press('Add this view', '.room-card');
    await press('Display', '.view-room .ov-tl');
    await set('Viewpoint', 'Saved views');
    await set('Views side by side', true);
    made = await make('the saved views', '.zip');
    const views = made.length === 1 ? zipNames(made[0]) : [];
    check('a picture is made from each saved view, and one of them side by side', views.length === 3, views.join());
    await set('Viewpoint', 'Present view');
    await set('Views side by side', false);
    // Every colourway, and all of them side by side.
    await fromMenu('Colourways');
    await press('New colourway', '.bench');
    await run("document.querySelectorAll('.way')[1].querySelector('.way-item').click()");
    await sleep(150);
    await run("const c = document.querySelector('.bench .color'); c.value = '#aa3355'; c.dispatchEvent(new Event('input', { bubbles: true })); c.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(300);
    await set('Colourways', 'All of them');
    await set('Colourways side by side', true);
    made = await make('every colourway', '.zip');
    const ways = made.length === 1 ? zipNames(made[0]) : [];
    check('a picture is made in each colourway, and one of them side by side', ways.length === 3, ways.join());
    await set('Colourways side by side', false);
    await set('Colourways', 'The ones ticked');
    const wayNames = await run("return [...document.querySelectorAll('.render-picks label')].map((l) => l.textContent.trim())");
    await run("document.querySelectorAll('.render-picks input')[1].click()");
    made = await make('one colourway ticked', '.png');
    // The second colourway is the one whose fabric was made red: only it is rendered.
    const worn = made.length === 1 ? await pixelOf(made[0], Math.floor(png(made[0]).width / 2), Math.floor(png(made[0]).height * 0.42)) : [0, 0, 0];
    check('only the colourways ticked are rendered', wayNames.length === 2 && made.length === 1 && worn[0] > worn[1] + 25, `${wayNames} ${made} ${worn}`);
    await set('Colourways', 'The one worn');
    // A picture behind the garment, fitted to the frame.
    await give(join(files, 'behind.png'), () => press('Open picture…', '.panel-right'));
    check('a picture is put behind the garment', (await run("return document.querySelector('.render-frame').style.background")).includes('blob:'));
    made = await make('a picture with another behind it', '.png');
    const [westPx, eastPx] = [await pixelOf(made[0], 2, 2), await pixelOf(made[0], png(made[0]).width - 3, 2)];
    check('the render is laid over the picture, fitted to the frame', westPx[0] > 150 && westPx[1] < 80 && eastPx[1] > 120 && eastPx[0] < 80, JSON.stringify([westPx, eastPx]));
    await press('No picture behind', '.panel-right');
    // A turn.
    await set('Make', 'Pictures of a turn');
    await set('How many', 4);
    made = await make('a turn', '.zip');
    check('a turn is a set of pictures', made.length === 1 && zipNames(made[0]).length === 4, made.join());
    await set('Make', 'Video of a turn');
    await set('As', 'Animated PNG');
    made = await make('a video of a turn', '.png');
    check('a turn is made into a film', made.length === 1 && (await frames(made[0], 'image/png')) === 4, made.join());
    await set('As', 'AVI video');
    made = await make('an AVI', '.avi');
    const avi = made.length === 1 ? readFileSync(made[0]) : Buffer.alloc(0);
    check('and into an AVI of four pictures', avi.subarray(8, 12).toString() === 'AVI ' && avi.toString('latin1').split('00dc').length - 1 >= 4, `${made.join()} ${readdirSync(downloads).join()}`);
    await set('Named after', 'The garment');

    // ---- the timeline ----------------------------------------------------------------------------
    await fromMenu('Timeline');
    check('the timeline opens under the views', await run("return !document.querySelector('.timeline').hidden"));
    await inspect('the timeline');
    await picture('timeline');
    await press('Key for the camera', '.timeline');
    await setFrameField('Frame', 30);
    await drag([1000, 400], [1080, 400]);
    await sleep(400);
    await press('Key for the camera', '.timeline');
    check('the camera is keyed at two frames', JSON.stringify([...new Set(await trackKeys())]) === '[0,30]', JSON.stringify(await trackKeys()));
    const angle = () => run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Angles')); return r.querySelector('input').value");
    const a30 = number(await angle());
    await setFrameField('Frame', 15);
    const a15 = number(await angle());
    await setFrameField('Frame', 0);
    const a0 = number(await angle());
    check('between keys the camera goes from one to the other', a15 !== a0 && a15 !== a30 && Math.min(a0, a30) < a15 && a15 < Math.max(a0, a30), `${a0} ${a15} ${a30}`);
    // Held keys.
    const keyAt = async (frame, button = 'left') => {
      const k = await run(`const k = [...document.querySelectorAll('.timeline .track-key')].find((k) => Number(k.querySelector('title').textContent) === ${frame}); const r = k.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2];`);
      return k;
    };
    let k = await keyAt(0);
    await run(`const k = [...document.querySelectorAll('.timeline .track-key')].find((k) => Number(k.querySelector('title').textContent) === 0); k.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${k[0]}, clientY: ${k[1]} }))`);
    await sleep(150);
    await choose('Held');
    await setFrameField('Frame', 15);
    check('a held key keeps its value until the next', number(await angle()) === a0, `${await angle()} against ${a0}`);
    // Playing.
    await press('To the start', '.timeline');
    check('to the start goes to the first frame played', number(await frameField('Frame')) === 0);
    await press('To the end', '.timeline');
    check('to the end goes to the last', number(await frameField('Frame')) === number(await frameField('End')));
    await setFrameField('End', 40);
    await press('To the start', '.timeline');
    await press('Play', '.timeline');
    await sleep(700);
    const playing = number(await frameField('Frame'));
    check('playing goes on through the frames', playing > 3 && playing <= 40, String(playing));
    await press('Pause', '.timeline');
    const paused = number(await frameField('Frame'));
    await sleep(500);
    check('pausing holds the frame', number(await frameField('Frame')) === paused);
    await press('Repeat', '.timeline');
    await run("const s = [...document.querySelectorAll('.timeline select')][0]; s.selectedIndex = 5; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await press('Play', '.timeline');
    await sleep(1200);
    check('repeating starts again from the beginning', await run("return [...document.querySelectorAll('.timeline button')].some((b) => b.title === 'Pause')"));
    await press('Pause', '.timeline');
    await press('Repeat', '.timeline');
    await run("const s = [...document.querySelectorAll('.timeline select')][0]; s.selectedIndex = 2; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await run("const s = [...document.querySelectorAll('.timeline select')][1]; s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await press('To the start', '.timeline');
    await press('Play', '.timeline');
    await sleep(400);
    await press('Pause', '.timeline');
    check('frame by frame lands on whole frames', Number.isInteger(number(await frameField('Frame'))));
    await run("const s = [...document.querySelectorAll('.timeline select')][1]; s.selectedIndex = 0; s.dispatchEvent(new Event('change', { bubbles: true }))");
    // Moving, copying, scaling keys.
    k = await keyAt(30);
    await drag(k, [k[0] + 60, k[1]]);
    const moved = [...new Set(await trackKeys())];
    check('a key is dragged to another frame', moved.length === 2 && moved[1] > 30, JSON.stringify(moved));
    await key('z', 'KeyZ', { modifiers: 2 });
    await sleep(200);
    check('and the drag is undone as one step', JSON.stringify([...new Set(await trackKeys())]) === '[0,30]', JSON.stringify(await trackKeys()));
    k = await keyAt(30);
    await click(...k);
    await key('c', 'KeyC', { modifiers: 2 });
    await setFrameField('Frame', 60);
    await run("document.querySelector('.timeline .track').focus()");
    await key('v', 'KeyV', { modifiers: 2 });
    check('a key is copied to the frame looked at', JSON.stringify([...new Set(await trackKeys())]) === '[0,30,60]', JSON.stringify(await trackKeys()));
    await run("document.querySelector('.timeline .track').focus()");
    await key('a', 'KeyA', { modifiers: 2 });
    const grip = await run("const g = [...document.querySelectorAll('.timeline .track-scale')].pop(); const r = g.getBoundingClientRect(); return [r.left + 1, r.top + 40]");
    const left = await run("return document.querySelector('.timeline .track').getBoundingClientRect().left");
    await drag(grip, [grip[0] - (grip[0] - left) / 2, grip[1]]);
    const squeezed = [...new Set(await trackKeys())];
    check('the keys picked are squeezed in time by their grip', squeezed.length === 3 && squeezed[2] < 60 && squeezed[2] > 20, JSON.stringify(squeezed));
    await key('z', 'KeyZ', { modifiers: 2 });
    // A frame drawn over keys picks them; Delete removes them.
    await press('To the start', '.timeline');
    const distanceRow = await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Distance')).getBoundingClientRect(); return r.top + r.height / 2");
    const k60 = await keyAt(60);
    await drag([k60[0] - 20, distanceRow - 8], [k60[0] + 20, distanceRow + 8]);
    check('a frame drawn over keys picks them', (await run("return document.querySelectorAll('.timeline .track-key.chosen').length")) >= 1);
    await key('Delete');
    check('and Delete removes them', (await trackKeys()).filter((f) => f === 60).length < 5, JSON.stringify(await trackKeys()));
    await key('z', 'KeyZ', { modifiers: 2 });
    // The bar of an object moves all its keys; a right click deletes one; the rows chosen are keyed.
    // Between its keys, where no key mark lies over it.
    const bar = await run("const r = document.querySelector('.timeline .track-bar').getBoundingClientRect(); return [r.left + r.width / 4, r.top + r.height / 2]");
    await drag(bar, [bar[0] + 40, bar[1]]);
    const shifted = [...new Set(await trackKeys())];
    check('dragging the bar of an object moves all its keys', shifted[0] > 0 && shifted.length === 3, JSON.stringify(shifted));
    await key('z', 'KeyZ', { modifiers: 2 });
    k = await keyAt(60);
    await run(`const k = [...document.querySelectorAll('.timeline .track-key')].find((k) => Number(k.querySelector('title').textContent) === 60); k.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))`);
    await sleep(150);
    await choose('Delete keys');
    check('a right click deletes a camera key', !(await trackKeys()).includes(60), JSON.stringify(await trackKeys()));
    await key('z', 'KeyZ', { modifiers: 2 });
    await setFrameField('Frame', 75);
    await run("[...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Field of view')).click()");
    await sleep(100);
    await press('Key on the chosen', '.timeline');
    check('the rows chosen are keyed', (await trackKeys()).filter((f) => f === 75).length === 2, JSON.stringify(await trackKeys()));
    await key('z', 'KeyZ', { modifiers: 2 });
    const before75 = await run("return [...document.querySelectorAll('.timeline .track-number')].map((t) => t.textContent).join()");
    const r0 = await run("const r = document.querySelector('.timeline .track').getBoundingClientRect(); return [r.left + 200, r.top + 50]");
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: r0[0], y: r0[1], button: 'middle', buttons: 4, clickCount: 1 });
    for (let i = 1; i <= 6; i++) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: r0[0] - i * 20, y: r0[1], button: 'middle', buttons: 4 });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: r0[0] - 120, y: r0[1], button: 'middle', buttons: 0, clickCount: 1 });
    await sleep(150);
    check('the middle button pans the frames seen', (await run("return [...document.querySelectorAll('.timeline .track-number')].map((t) => t.textContent).join()")) !== before75);
    // Frames per second and the time scale.
    await setFrameField('fps', 15);
    check('fewer frames a second keep the keys at their time', JSON.stringify([...new Set(await trackKeys())]) === '[0,15,30]', JSON.stringify(await trackKeys()));
    await setFrameField('fps', 30);
    await setFrameField('Time scale', 0.5);
    check('half the speed stretches every key to twice its time', JSON.stringify([...new Set(await trackKeys())]) === '[0,60,120]', JSON.stringify(await trackKeys()));
    await key('z', 'KeyZ', { modifiers: 2 });
    // Marks.
    const ruler = await run("const r = document.querySelector('.timeline .track').getBoundingClientRect(); return [r.left, r.top, r.width]");
    await run(`document.querySelector('.timeline .track').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${ruler[0] + ruler[2] / 4}, clientY: ${ruler[1] + 50} }))`);
    await sleep(150);
    await choose('Add a mark');
    await run("const f = document.querySelector('.mark-form'); f.querySelector('input').value = 'Turn'; f.querySelector('input').dispatchEvent(new Event('change', { bubbles: true })); [...f.querySelectorAll('button')].find((b) => b.textContent.trim() === 'OK').click()");
    await sleep(200);
    const marks = () => run("return [...document.querySelectorAll('.timeline .track-mark title')].map((t) => t.textContent)");
    check('a mark is added with its name', (await marks()).some((m) => m.startsWith('Turn (')), JSON.stringify(await marks()));
    const markAt = async () => Number((await marks())[0].match(/\((\d+)\)/)[1]);
    const placed = await markAt();
    const m0 = await run("const r = document.querySelector('.timeline .track-mark path').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    await drag(m0, [m0[0] + 50, m0[1]]);
    const markFrame = await markAt();
    check('a mark is dragged along', markFrame > placed, `${placed} to ${markFrame}`);
    await run("document.querySelector('.timeline .track-mark').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Copy here');
    check('a mark is copied to the frame looked at', (await marks()).length === 2, JSON.stringify(await marks()));
    await run("document.querySelector('.timeline .track-mark').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))");
    await sleep(150);
    await run("const f = document.querySelector('.mark-form'); const i = f.querySelector('input'); i.value = 'Spin'; i.dispatchEvent(new Event('change', { bubbles: true })); [...f.querySelectorAll('button')].find((b) => b.textContent.trim() === 'OK').click()");
    await sleep(200);
    check('a mark is renamed', (await marks()).some((m) => m.startsWith('Spin')) && markFrame > 0, JSON.stringify(await marks()));
    await run("document.querySelector('.timeline .track-mark').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Delete marks');
    check('a mark is deleted', (await marks()).length === 1, JSON.stringify(await marks()));
    // The range played, and what is seen.
    const menuAt = async (words) => {
      await run(`document.querySelector('.timeline .track').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${ruler[0] + 100}, clientY: ${ruler[1] + 50} }))`);
      await sleep(150);
      await choose(words);
    };
    await setFrameField('Frame', 10);
    await menuAt('Start here');
    check('the range starts at the frame looked at', number(await frameField('Start')) === 10);
    await menuAt('Play from the first key to the last');
    check('the range is fitted to the keys', number(await frameField('Start')) === 0 && number(await frameField('End')) === 60, `${await frameField('Start')} ${await frameField('End')}`);
    await run("[...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Field of view')).click()");
    await sleep(100);
    await menuAt('Play from the first key to the last of the rows chosen');
    check('the range is fitted to the keys of the rows chosen', number(await frameField('Start')) === 0 && number(await frameField('End')) === 60, `${await frameField('Start')} ${await frameField('End')}`);
    await run("[...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Field of view')).click()");
    const numbers = () => run("return [...document.querySelectorAll('.timeline .track-number')].map((t) => Number(t.textContent)).filter((n) => !Number.isNaN(n))");
    await menuAt('See all of it');
    const all = await numbers();
    await menuAt('See the keys');
    const keysSeen = await numbers();
    check('the frames seen are fitted to the whole and to the keys', Math.max(...all) > Math.max(...keysSeen), `${Math.max(...all)} ${Math.max(...keysSeen)}`);
    await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: ruler[0] + 100, y: ruler[1] + 50, deltaX: 0, deltaY: 400, modifiers: 2 });
    await sleep(200);
    check('Ctrl and the wheel zoom the frames seen', JSON.stringify(await numbers()) !== JSON.stringify(keysSeen));
    // Layers of other things.
    await press('Animate something', '.timeline');
    await choose('Simulation');
    check('the simulation is added with its gravity and air', await run("return [...document.querySelectorAll('.timeline .track-name')].some((e) => e.textContent.includes('Gravity'))"));
    await setFrameField('Frame', 0);
    await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Gravity')); const i = r.querySelector('input'); i.value = '5'; i.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(200);
    await setFrameField('Frame', 20);
    await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Gravity')); r.querySelector('button[title=\"Insert a key\"]').click()");
    await sleep(200);
    const gravityKeys = () => run("const all = [...document.querySelectorAll('.timeline .track-name')]; const i = all.findIndex((e) => e.textContent.includes('Gravity')); const rows = document.querySelectorAll('.timeline .track-row'); return [...document.querySelectorAll('.timeline .track-key')].filter((k) => { const y = k.getBBox().y; return y > 34 + i * 22 && y < 34 + (i + 1) * 22; }).length");
    check('typing a value writes a key, and the insert button another', (await gravityKeys()) === 2, String(await gravityKeys()));
    await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Gravity')); r.querySelector('button[title=\"Key before\"]').click()");
    await sleep(150);
    check('the key before is gone to', number(await frameField('Frame')) === 0);
    await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Gravity')); r.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('A key on every frame');
    check('baking puts a key on every frame', (await gravityKeys()) === 21, String(await gravityKeys()));
    await key('z', 'KeyZ', { modifiers: 2 });
    await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Gravity')); r.querySelector('button[title=\"Keys on or off\"]').click()");
    await sleep(150);
    check('a layer is switched off', await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Gravity')); return r.querySelector('button[title=\"Keys on or off\"]').getAttribute('aria-pressed') === 'false'"));
    await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Gravity')); r.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Remove');
    check('a layer is removed', !(await run("return [...document.querySelectorAll('.timeline .track-name')].some((e) => e.textContent.includes('Gravity'))")));
    await run("const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.trim().startsWith('Simulation')); r.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Add: Gravity');
    check('and added back under its object', await run("return [...document.querySelectorAll('.timeline .track-name')].some((e) => e.textContent.includes('Gravity'))"));
    // A measured lamp and a finite dome to animate too (the preset of the output replaced the lights).
    await tab('Lights');
    await press('Add light', '.panel-right');
    await give(join(files, 'lamp.ies'), () => choose('Measured (IES)'));
    await run("[...document.querySelectorAll('.light-list .list-row')].find((r) => r.textContent.includes('Dome')).click()");
    await sleep(150);
    await set('At a distance', true);
    await press('Animate something', '.timeline');
    await choose('Everything');
    check('everything can be animated at once', await run("return [...document.querySelectorAll('.timeline .track-name:not(.is-layer)')].length >= 4"));
    await run("for (const r of document.querySelectorAll('.timeline .track-name:not(.is-layer)')) if (/Measured|Dome/.test(r.textContent) && r.querySelector('[title=\"Open or close\"]')?.getAttribute('aria-pressed') !== 'true') r.querySelector('[title=\"Open or close\"]').click()");
    await sleep(200);
    const layerNames = await run("return [...document.querySelectorAll('.timeline .track-name.is-layer')].map((e) => e.querySelector('.row-name').textContent)");
    check('a measured light keys its lumens, and a finite dome its radius', layerNames.includes('Lumens') && layerNames.includes('Radius'), layerNames.join());
    await setFrameField('Frame', 45);
    await press('Key on every layer', '.timeline');
    check('a key on every layer', (await trackKeys()).filter((f) => f === 45).length >= 4, JSON.stringify(await trackKeys()));
    // Automatic keys: the camera moved writes one.
    await setFrameField('Frame', 50);
    await press('Auto keys', '.timeline');
    await drag([1000, 380], [1040, 380]);
    await sleep(500);
    check('with automatic keys a moved camera is keyed', (await trackKeys()).includes(50), JSON.stringify(await trackKeys()));
    await press('Auto keys', '.timeline');
    // The camera's path, and its movement as a file.
    check('the path of the camera is drawn in the room', (await run("return document.querySelectorAll('.stage-marks > path.lamp-line').length")) >= 1);
    await press('More', '.timeline');
    await choose('Show the path of the camera');
    check('and put away', (await run("return document.querySelectorAll('.stage-marks > path.lamp-line').length")) === 0);
    clean();
    await press('More', '.timeline');
    await choose('Save the camera movement');
    await sleep(800);
    const motion = saved('.lcamera');
    check('the camera movement is saved to a file', motion.length === 1, readdirSync(downloads).join());
    await press('More', '.timeline');
    await give(join(downloads, motion[0]), () => choose('Open a camera movement'));
    check('and read back', (await trackKeys()).includes(30));
    clean();
    await press('More', '.timeline');
    await choose('Export the camera movement (glTF)');
    await sleep(800);
    const gltfFile = saved('.gltf');
    const gltf = gltfFile.length === 1 ? JSON.parse(readFileSync(join(downloads, gltfFile[0]), 'utf8')) : null;
    check('the camera movement goes out as glTF, a camera node moved and turned', gltf?.asset?.version === '2.0' && gltf.nodes[0].camera === 0 && gltf.animations[0].channels.length === 2, gltfFile.join());
    const keyedBefore = (await trackKeys()).length;
    await press('More', '.timeline');
    await give(join(downloads, gltfFile[0]), () => choose('Import a camera movement (glTF, GLB)'));
    check('and comes back as keys on every frame it holds', (await trackKeys()).length > keyedBefore, `${keyedBefore} to ${(await trackKeys()).length}`);
    // Recording, and filming the room.
    await press('Record', '.timeline');
    // Long enough to be cut, however busy the machine is.
    await until('a few frames are recorded', "return Number((document.querySelector('.timeline .track-note')?.textContent ?? '').match(/^(\\d+) frames/)?.[1] ?? 0) >= 8", 90_000).catch(() => undefined);
    await press('Stop recording', '.timeline');
    const recorded = await run("return document.querySelector('.track-head').textContent");
    check('recording keeps the frames of the cloth', /^[1-9]\d* frames/.test(recorded), recorded);
    await setFrameField('Start', 0);
    await setFrameField('End', 12);
    clean();
    await press('Film the room', '.timeline');
    await until('the room is filmed', "return [...document.querySelectorAll('.timeline button')].some((b) => b.textContent.trim() === 'Film the room')", 120_000);
    await sleep(800);
    const film = saved('.avi');
    check('the room is filmed as it plays', film.length === 1 && (readFileSync(join(downloads, film[0])).toString('latin1').split('00dc').length - 1) / 2 === 13, film.join());
    // The timeline as rendered pictures.
    await tab('Output');
    await set('Make', 'Timeline');
    await set('Pictures a second', 10);
    await set('As', 'GIF');
    made = await make('the timeline as a GIF', '.gif');
    check('the timeline is rendered picture by picture', made.length === 1 && (await frames(made[0], 'image/gif')) === 5, made.join());
    await set('Make', 'Picture');
    const keptFrames = async () => Number((await run("return document.querySelector('.track-head').textContent")).match(/^(\d+) frames/)?.[1] ?? 0);
    const whole3 = await keptFrames();
    await setFrameField('Start', 1);
    await setFrameField('End', 3);
    await press('More', '.timeline');
    await choose('Keep only what is played');
    const cutTo = await keptFrames();
    check('the recording is cut to what is played', cutTo > 0 && cutTo < whole3, `${whole3} to ${cutTo}`);
    await press('More', '.timeline');
    await choose('Delete the recording');
    check('the recording is deleted', (await run("return document.querySelector('.track-head').textContent")).includes('Nothing recorded'));
    await press('Hide the panel', '.timeline');
    check('the timeline is put away', await run("return document.querySelector('.timeline').hidden"));

    // ---- remarks on the cloth --------------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room&settle=1&view=front');
    await fromMenu('Note on the cloth');
    check('the room says how to write a note', (await run("return document.querySelector('.view-room .hint').textContent")).startsWith('Click the cloth'));
    await roomClick(700, 300);
    check('clicking the cloth asks for the note', await run("return !document.querySelector('.remark-box').hidden"));
    await run("const b = document.querySelector('.remark-box'); b.querySelector('textarea').value = 'Take in the waist'; [...b.querySelectorAll('button')].find((x) => x.textContent.trim() === 'OK').click()");
    await sleep(200);
    const remarks = () => run("return [...document.querySelectorAll('.remark')].map((r) => r.textContent)");
    check('the note stays on the cloth', JSON.stringify(await remarks()) === '["1Take in the waist"]', JSON.stringify(await remarks()));
    await drag([900, 500], [960, 500]);
    await sleep(300);
    const pinAt = await run("const r = document.querySelector('.remark-pin').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    check('and goes round with the garment', pinAt[0] < 690 || pinAt[0] > 710);
    const pinNow = await run("const r = document.querySelector('.remark-pin').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    await drag(pinNow, [pinNow[0] + 30, pinNow[1] + 20]);
    await sleep(300);
    const pinMoved = await run("const r = document.querySelector('.remark-pin').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    check('a remark is dragged to another place on the cloth', Math.hypot(pinMoved[0] - pinNow[0] - 30, pinMoved[1] - pinNow[1] - 20) < 8 && (await run("return document.querySelectorAll('.remark').length")) === 1, JSON.stringify([pinNow, pinMoved]));
    await run("document.querySelector('.remark-pin').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))");
    await run("window.dispatchEvent(new PointerEvent('pointerup', { bubbles: true }))");
    await sleep(150);
    await run("const b = document.querySelector('.remark-box'); b.querySelector('textarea').value = 'Take in the waist by 2 cm'; [...b.querySelectorAll('button')].find((x) => x.textContent.trim() === 'OK').click()");
    await sleep(200);
    check('a note is written again', (await remarks())[0]?.includes('2 cm'));
    await key('Escape');
    check('Esc puts the tool down', (await run("return document.querySelector('.view-room .hint').textContent")).startsWith('Drag the garment'));
    await open('block=t-shirt&lang=en&theme=dark&layout=room&settle=1&view=front');
    await fromMenu('Draw on the cloth');
    for (const [x, y] of [[660, 300], [760, 300], [760, 380], [660, 380], [661, 301]]) await roomClick(x, y);
    await sleep(200);
    check('a shape drawn on the cloth is closed on its first point', await run("const l = document.querySelector('.remark .remark-line'); return !!l && l.getAttribute('d').endsWith('Z')"));
    await picture('remark-shape');
    for (const [x, y] of [[640, 420], [700, 430], [760, 420]]) await roomClick(x, y);
    await key('Enter');
    check('a line drawn on the cloth ends with Enter', (await run("return document.querySelectorAll('.remark').length")) === 2);
    await fromMenu('Show remarks');
    check('remarks can be hidden', (await run("return document.querySelectorAll('.remark').length")) === 0);
    await fromMenu('Show remarks');
    await run("document.querySelector('.remark-pin').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))");
    await run("window.dispatchEvent(new PointerEvent('pointerup', { bubbles: true }))");
    await sleep(150);
    await run("[...document.querySelectorAll('.remark-box button')].find((x) => x.textContent.trim() === 'Delete').click()");
    await sleep(200);
    check('a remark is deleted', (await run("return document.querySelectorAll('.remark').length")) === 1);

    // ---- display: the axes, views in files, the mannequin's own menu ---------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room&settle=1&view=front');
    await press('Display', '.view-room .ov-tl');
    await set('Axes', false, '.room-card');
    check('the axes and their two buttons are put away', await run("return document.querySelector('.navigator').hidden"));
    await set('Axes', true, '.room-card');
    check('and shown again', await run("return !document.querySelector('.navigator').hidden"));
    const viewRows = () => run("return document.querySelectorAll('.room-card .saved-view').length");
    const viewsBefore = await viewRows();
    await press('Add this view', '.room-card');
    await drag([900, 600], [960, 600]);
    await press('Add this view', '.room-card');
    clean();
    await press('Save to file…', '.room-card');
    await sleep(600);
    const viewsFile = saved('.lview');
    await press('Delete all', '.room-card');
    const emptied = await viewRows();
    await give(join(downloads, viewsFile[0] ?? 'none'), () => press('Open…', '.room-card'));
    check('the saved views go to a file and come back', viewsFile.length === 1 && emptied === 0 && (await viewRows()) === viewsBefore + 2, `${viewsFile} ${emptied} ${await viewRows()}`);
    clean();
    await run("document.querySelector('.room-card .saved-view button[title=\"Save this view to a file\"]').click()");
    await sleep(600);
    const oneView = saved('.lview');
    await give(join(downloads, oneView[0] ?? 'none'), () => press('Add views from a file…', '.room-card'));
    check('one view is saved to a file and added from it', oneView.length === 1 && (await viewRows()) === viewsBefore + 3, `${oneView} ${await viewRows()}`);
    await press('Display', '.view-room .ov-tl');
    const withBody = (await run(LOOK('.view-room canvas'))).sum;
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 700, y: 150 });
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 700, y: 150, button: 'right', buttons: 2, clickCount: 1 });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 700, y: 150, button: 'right', buttons: 0, clickCount: 1 });
    await sleep(200);
    await choose('Hide the mannequin');
    await sleep(300);
    check('a right click on the mannequin hides it', (await run(LOOK('.view-room canvas'))).sum !== withBody);

    // ---- display: style lines over the garment, and the schematic drawing ------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room&settle=1&view=front');
    await press('Display', '.view-room .ov-tl');
    const lineD = () => run("const s = document.querySelector('.view-room .style-lines'); return s && s.style.display !== 'none' ? s.querySelector('.style-line').getAttribute('d').length : 0");
    check('no style lines at first', (await lineD()) === 0);
    await set('Style lines', true, '.room-card');
    await sleep(300);
    const linesFront = await lineD();
    const frontD = await run("return document.querySelector('.view-room .style-lines .style-line').getAttribute('d')");
    check('style lines are drawn over the garment', linesFront > 500, String(linesFront));
    const linesBox = await run("const r = document.querySelector('.view-room .style-lines .style-line').getBBox(); return [r.width, r.height]");
    check('they span the garment', linesBox[0] > 150 && linesBox[1] > 150, JSON.stringify(linesBox));
    await drag([420, 600], [520, 600]);
    await sleep(300);
    const linesTurned = await run("return document.querySelector('.view-room .style-lines .style-line').getAttribute('d')");
    check('turning the camera draws them anew', linesTurned.length > 500 && linesTurned !== frontD, `${frontD.slice(0, 40)} ${linesTurned.slice(0, 40)}`);
    await set('Line thickness', 5, '.room-card');
    check('the lines are made thicker', (await run("return getComputedStyle(document.querySelector('.view-room .style-lines .style-line')).strokeWidth")) === '5px');
    await set('Line colour', '#808080', '.room-card');
    check('and given a colour of their own', (await run("return getComputedStyle(document.querySelector('.view-room .style-lines .style-line')).stroke")) === 'rgb(128, 128, 128)');
    await picture('style-lines');
    await press('As the interface', '.room-card');
    await set('Silhouette', false, '.room-card');
    const noSilhouette = await lineD();
    check('without the silhouette, only the outlines are drawn', noSilhouette > 0 && noSilhouette < linesTurned.length, `${noSilhouette} ${linesTurned.length}`);
    await set('Silhouette', true, '.room-card');
    await set('Style lines', false, '.room-card');
    check('and they are put away', (await lineD()) === 0);
    const garmentBefore = await value('Garment', '.room-card');
    const shaded = (await run(LOOK('.view-room canvas'))).sum;
    await set('Schematic drawing', true, '.room-card');
    await sleep(400);
    check('the schematic drawing makes the garment plain', (await value('Garment', '.room-card')) === 'Grey', String(await value('Garment', '.room-card')));
    check('with its style lines and the mannequin put away', (await lineD()) > 500 && (await run(LOOK('.view-room canvas'))).sum !== shaded);
    await picture('schematic');
    await set('Schematic drawing', false, '.room-card');
    await sleep(400);
    check('turned off, the room is as it was', (await value('Garment', '.room-card')) === garmentBefore && (await lineD()) === 0, String(await value('Garment', '.room-card')));

    // ---- versions side by side -------------------------------------------------------------------
    await fromMenu('Versions side by side');
    await sleep(1500);
    await press('Keep this version', '.review-window');
    await until('the version is shown', "return document.querySelectorAll('.review-pane').length === 2", 30_000);
    await run("document.querySelector('.review-window .icon-btn[title=\"Cancel\"]')?.click()");
    await run("document.querySelector('.review-window')?.remove()");
    await run("[...document.querySelectorAll('.panel-left .tab, .panel-left button')].find((b) => b.textContent.trim().startsWith('Fabrics')).click()");
    await sleep(200);
    await run("document.querySelector('.panel-left .list-row').click()");
    await sleep(200);
    const cotton = await run("return document.querySelector('.panel-right input.color').value");
    await run("const c = document.querySelector('.panel-right input.color'); c.value = '#335577'; c.dispatchEvent(new Event('input', { bubbles: true })); c.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(300);
    await fromMenu('Versions side by side');
    await until('the versions are shown', "return document.querySelectorAll('.review-pane').length === 2", 30_000);
    await sleep(800);
    await picture('versions');
    await inspect('the versions window');
    check('what differs from a version is listed', !(await run("return document.querySelector('.review-side').innerText")).includes('Nothing differs'), await run("return document.querySelector('.review-side').innerText.slice(0, 200)"));
    await run("const s = document.querySelector('.review-window select'); s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(400);
    await picture('versions-table');
    clean();
    await press('Save as a picture', '.review-window');
    await sleep(1000);
    check('the versions are saved as one picture', saved('.png').length === 1);
    await press('Go back to it', '.review-window');
    await sleep(300);
    await run("document.querySelector('.panel-left .list-row').click()");
    await sleep(200);
    check('going back to a version restores it', (await run("return document.querySelector('.panel-right input.color').value")) === cotton);

    // ---- the graph of the keys -----------------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=room&settle=1&view=front');
    await fromMenu('Timeline');
    for (const [f, fov] of [[0, 28], [40, 50], [80, 20]]) {
      await setFrameField('Frame', f);
      await press('Key for the camera', '.timeline');
      await run(`const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Field of view')); const i = r.querySelector('input'); i.value = '${fov}'; i.dispatchEvent(new Event('change', { bubbles: true }))`);
      await sleep(150);
    }
    await run("const s = [...document.querySelectorAll('.timeline select')][2]; s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(300);
    check('the keys are drawn as curves of their values', (await run("return document.querySelectorAll('.graph-curve').length")) >= 7);
    await run("[...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Field of view')).click()");
    await sleep(300);
    const gkeys = () => run("return [...document.querySelectorAll('.graph-key')].map((k) => k.querySelector('title').textContent)");
    check('the rows chosen are the curves drawn', JSON.stringify(await gkeys()) === '["0: 28","40: 50","80: 20"]', JSON.stringify(await gkeys()));
    await picture('graph');
    const gat = async (i) => run(`const r = document.querySelectorAll('.graph-key')[${i}].getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]`);
    // A key dragged moves in frames and value at once; Esc puts it back.
    let g1 = await gat(1);
    await move(...g1);
    await mouse('mousePressed', ...g1);
    await mouse('mouseMoved', g1[0] + 30, g1[1] - 30);
    await key('Escape');
    await mouse('mouseReleased', g1[0] + 30, g1[1] - 30);
    await sleep(200);
    check('Esc cancels a drag on the graph', JSON.stringify(await gkeys()) === '["0: 28","40: 50","80: 20"]', JSON.stringify(await gkeys()));
    g1 = await gat(1);
    await drag(g1, [g1[0] + 20, g1[1] - 25]);
    const movedKeys = await gkeys();
    const [mf, mv] = movedKeys[1].split(': ').map(Number);
    check('a key is dragged in frames and value at once', mf > 40 && mv > 50, JSON.stringify(movedKeys));
    // Its handles shape the curve; broken they move apart; given back, they are worked out.
    const curveD = () => run("return [...document.querySelectorAll('.graph-curve')].map((c) => c.getAttribute('d')).join()");
    const shapeBefore = await curveD();
    const handle = await run("const h = [...document.querySelectorAll('.graph-handle')].pop(); const r = h.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]");
    await drag(handle, [handle[0], handle[1] - 40]);
    check('a handle dragged changes the curve', (await curveD()) !== shapeBefore);
    const keyMenu2 = async (i, words) => {
      const at = await gat(i);
      await run(`document.querySelectorAll('.graph-key')[${i}].dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${at[0]}, clientY: ${at[1]} }))`);
      await sleep(150);
      await choose(words);
    };
    await keyMenu2(1, 'Break the handles');
    check('the handles are broken apart', (await run("return document.querySelectorAll('.graph-handle.broken').length")) === 2);
    await keyMenu2(1, 'Join the handles');
    check('and joined again', (await run("return document.querySelectorAll('.graph-handle.broken').length")) === 0);
    await keyMenu2(1, 'Handles worked out');
    check('handles given back are worked out', (await curveD()) !== '' && (await run("return document.querySelectorAll('.graph-handle').length")) === 2);
    await keyMenu2(0, 'Held');
    const held2 = await curveD();
    check('a held key keeps its value until the next, on the graph too', /L[\d.]+ [\d.]+L[\d.]+ ([\d.]+)/.test(held2) && held2 !== shapeBefore);
    // Shown handles, picking, zoom and pan.
    await run("document.querySelector('.timeline .track').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 900, clientY: 700 }))");
    await sleep(150);
    await choose('On every smooth key');
    check('handles can be shown on every smooth key', (await run("return document.querySelectorAll('.graph-handle').length")) === 4);
    await run("document.querySelector('.timeline .track').focus()");
    await key('a', 'KeyA', { modifiers: 2 });
    check('the keys in sight are picked', (await run("return document.querySelectorAll('.graph-key.chosen').length")) === 3);
    check('and their timing has grips to stretch it', (await run("return document.querySelectorAll('.timeline .track-scale').length")) === 2);
    await key('Escape');
    check('Esc picks none', (await run("return document.querySelectorAll('.graph-key.chosen').length")) === 0);
    await run("const c = [...document.querySelectorAll('.graph-curve')][0]; c.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))");
    await sleep(150);
    check('a double click picks the keys of its curve', (await run("return document.querySelectorAll('.graph-key.chosen').length")) === 3);
    await key('Escape');
    const [k0, k2] = [await gat(0), await gat(2)];
    await drag([k0[0] - 10, Math.min(k0[1], k2[1]) - 10], [k0[0] + 10, Math.max(k0[1], k2[1]) + 10]);
    check('a frame drawn on the graph picks the keys in it', (await run("return document.querySelectorAll('.graph-key.chosen').length")) === 1);
    await key('c', 'KeyC', { modifiers: 2 });
    await setFrameField('Frame', 100);
    await run("document.querySelector('.timeline .track').focus()");
    await key('v', 'KeyV', { modifiers: 2 });
    check('a key copied on the graph is pasted at the frame looked at', (await gkeys()).length === 4, JSON.stringify(await gkeys()));
    await run("[...document.querySelectorAll('.graph-key')].pop().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0 }))");
    await run("window.dispatchEvent(new PointerEvent('pointerup'))");
    await run("document.querySelector('.timeline .track').focus()");
    await key('Delete');
    check('and deleted', (await gkeys()).length === 3, JSON.stringify(await gkeys()));
    const levels = () => run("return [...document.querySelectorAll('.timeline .track-number')].map((t) => t.textContent).join()");
    const box3 = await box('.timeline .track');
    const zoomed0 = await levels();
    await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: box3[0] + 200, y: box3[1] + 150, deltaX: 0, deltaY: -300 });
    await sleep(200);
    const zoomed = await levels();
    check('the wheel zooms the graph', zoomed !== zoomed0);
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: box3[0] + 200, y: box3[1] + 150, button: 'middle', buttons: 4, clickCount: 1 });
    for (let i = 1; i <= 5; i++) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: box3[0] + 200 - i * 15, y: box3[1] + 150 + i * 6, button: 'middle', buttons: 4 });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: box3[0] + 125, y: box3[1] + 180, button: 'middle', buttons: 0, clickCount: 1 });
    await sleep(150);
    check('the middle button pans the graph', (await levels()) !== zoomed);
    await run("document.querySelector('.timeline .track').focus()");
    await key('f', 'KeyF');
    const fitted = await run("const t = document.querySelector('.timeline .track').getBoundingClientRect(); return [...document.querySelectorAll('.graph-key')].every((k) => { const r = k.getBoundingClientRect(); return r.left >= t.left && r.right <= t.right && r.top >= t.top && r.bottom <= t.bottom; })");
    check('F frames every key', fitted);
    await picture('graph-fitted');

    // ---- the camera's viewfinder ---------------------------------------------------------------------
    await run("const s = [...document.querySelectorAll('.timeline select')][2]; s.selectedIndex = 0; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await setFrameField('Frame', 40);
    const rowValues = (name) => run(`return [...[...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes(${JSON.stringify(name)})).querySelectorAll('input')].map((i) => Number(i.value.replace(',', '.')))`);
    await press('Viewfinder', '.timeline');
    await until('the camera’s picture is made', "return document.querySelector('.finder-picture').src.startsWith('data:image/png')", 15_000);
    check('the viewfinder shows what the camera sees', await run("const i = document.querySelector('.finder-picture'); return !document.querySelector('.finder').hidden && i.naturalWidth > 50"));
    const angles0 = await rowValues('Angles');
    for (let i = 0; i < 4; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 600, y: 250, deltaX: 0, deltaY: 300 });
    await sleep(300);
    await drag([500, 350], [380, 320]);
    await sleep(300);
    check('the room is turned without moving the camera', JSON.stringify(await rowValues('Angles')) === JSON.stringify(angles0));
    check('the camera is drawn in the room with where it looks', (await run("return document.querySelectorAll('.finder-grip').length")) === 2 && (await run("return document.querySelectorAll('.finder-body').length")) >= 1);
    await picture('viewfinder');
    const gripAt = (i) => run(`const r = document.querySelectorAll('.finder-grip')[${i}].getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]`);
    await click(...(await gripAt(0)));
    check('clicking the camera shows a gizmo with three arrows', (await run("return document.querySelectorAll('.finder-axis').length")) === 3);
    const arrow = (name) => run(`const g = [...document.querySelectorAll('.finder-axis')].find((g) => g.textContent === ${JSON.stringify(name)}); const c = g.querySelector('circle').getBoundingClientRect(); const p = g.querySelector('path').getAttribute('d').match(/M([\\d.-]+) ([\\d.-]+)L([\\d.-]+) ([\\d.-]+)/).slice(1).map(Number); return [c.left + c.width / 2, c.top + c.height / 2, p[2] - p[0], p[3] - p[1]]`);
    const [aim0, distance0, src0] = [await rowValues('Looks at'), await rowValues('Distance'), await run("return document.querySelector('.finder-picture').src")];
    let arrowTip = await arrow('X');
    await drag([arrowTip[0], arrowTip[1]], [arrowTip[0] + arrowTip[2] * 0.8, arrowTip[1] + arrowTip[3] * 0.8]);
    await sleep(400);
    check('dragging an arrow moves the camera and keys it where it is looked at', JSON.stringify(await rowValues('Looks at')) === JSON.stringify(aim0) && JSON.stringify(await rowValues('Distance')) !== JSON.stringify(distance0), `${await rowValues('Distance')} ${distance0}`);
    await until('the camera’s picture follows', `return document.querySelector('.finder-picture').src !== ${JSON.stringify(src0)}`, 10_000).catch(() => undefined);
    check('and its picture follows', (await run("return document.querySelector('.finder-picture').src")) !== src0);
    await press('Move the camera and where it looks together', '.finder');
    const distance1 = await rowValues('Distance');
    arrowTip = await arrow('Y');
    await drag([arrowTip[0], arrowTip[1]], [arrowTip[0] + arrowTip[2] * 0.8, arrowTip[1] + arrowTip[3] * 0.8]);
    await sleep(300);
    const aim1 = await rowValues('Looks at');
    check('together, where it looks moves with it and the distance stays', aim1[1] !== aim0[1] && Math.abs((await rowValues('Distance'))[0] - distance1[0]) < 1, `${aim1} ${await rowValues('Distance')} ${distance1}`);
    const wide0 = await run("return document.querySelector('.finder-picture').naturalHeight");
    await run("const f = document.querySelector('.finder'); f.style.width = '320px'; f.style.height = '440px'");
    await until('a larger picture', `return document.querySelector('.finder-picture').naturalHeight > ${wide0}`, 10_000).catch(() => undefined);
    check('the viewfinder is made larger by its corner, with a larger picture', (await run("return document.querySelector('.finder-picture').naturalHeight")) > wide0);
    await press('Viewfinder', '.timeline');
    check('closed, the room is looked at from the camera again', await run("return document.querySelector('.finder').hidden && document.querySelectorAll('.finder-grip').length === 0"));

    // ---- the animation workspace and clips -----------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=animation&settle=1&view=front');
    await until('the timeline is there', "return document.querySelector('.timeline .track-field')", 10_000);
    check('the animation workspace is the fitting room with the timeline under it', await run("return !document.querySelector('.timeline').hidden && getComputedStyle(document.querySelector('.view-table')).display === 'none' && getComputedStyle(document.querySelector('.view-room')).display !== 'none'"));
    for (const [f, fov] of [[0, 28], [20, 40], [40, 30]]) {
      await setFrameField('Frame', f);
      await press('Key for the camera', '.timeline');
      await run(`const r = [...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.includes('Field of view')); const i = r.querySelector('input'); i.value = '${fov}'; i.dispatchEvent(new Event('change', { bubbles: true }))`);
      await sleep(120);
    }
    const clipRects = () => run("return [...document.querySelectorAll('.timeline .track-clip')].map((g) => { const r = g.querySelector('rect').getBoundingClientRect(); return [g.querySelector('title').textContent, r.left, r.right, r.top + r.height / 2]; })");
    const clipField = (name) => run(`return [...document.querySelectorAll('.clip-form .track-field')].find((l) => l.firstChild.textContent === ${JSON.stringify(name)})?.querySelector('input')?.value ?? null`);
    const clipMenuAt = async (i, words) => {
      const c = (await clipRects())[i];
      await run(`[...document.querySelectorAll('.timeline .track-clip')][${i}].dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${c[1] + 5}, clientY: ${c[3]} }))`);
      await sleep(150);
      await choose(words);
    };
    await run("document.querySelector('.timeline .track').focus()");
    await key('a', 'KeyA', { modifiers: 2 });
    await run("const k = document.querySelector('.timeline .track-key'); k.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Make a clip of the keys chosen');
    check('the keys chosen are made a clip', (await clipRects()).length === 1 && number(await clipField('Start')) === 0 && number(await clipField('End')) === 41, JSON.stringify(await clipRects()));
    check('whose keys are taken with it', await run("return [...document.querySelectorAll('.timeline .track-key')].every((k) => k.classList.contains('in-clip'))"));
    await run("const i = document.querySelector('.clip-form input'); i.value = 'Walk in'; i.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(150);
    check('a clip is renamed in its properties', (await clipRects())[0][0].startsWith('Walk in'));
    let cr = (await clipRects())[0];
    await drag([(cr[1] + cr[2]) / 2, cr[3]], [(cr[1] + cr[2]) / 2 + 40, cr[3]]);
    const movedStart = number(await clipField('Start'));
    check('dragging its body moves it with its keys', movedStart > 0 && Math.min(...(await trackKeys())) === movedStart, `${movedStart} ${JSON.stringify(await trackKeys())}`);
    cr = (await clipRects())[0];
    await drag([cr[2] - 2, cr[3]], [cr[2] + 60, cr[3]]);
    check('dragging its end makes it longer, its keys stretched', number(await clipField('End')) - number(await clipField('Start')) > 41 && Math.max(...(await trackKeys())) > movedStart + 40);
    const mid = Math.round((number(await clipField('Start')) + number(await clipField('End'))) / 2);
    await setFrameField('Frame', mid);
    await clipMenuAt(0, 'Split here');
    check('a clip is split at the frame looked at', (await clipRects()).length === 2);
    cr = (await clipRects())[0];
    await click(cr[1] + 5, cr[3]);
    const second = (await clipRects())[1];
    await click(second[1] + 5, second[3], { modifiers: 2 });
    await clipMenuAt(0, 'Merge');
    check('two clips are merged into one', (await clipRects()).length === 1);
    await clipMenuAt(0, 'Copy');
    await setFrameField('Frame', 200);
    const ruler2 = await run("const r = document.querySelector('.timeline .track').getBoundingClientRect(); return [r.left, r.top]");
    await run(`document.querySelector('.timeline .track').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${ruler2[0] + 300}, clientY: ${ruler2[1] + 50} }))`);
    await sleep(150);
    await choose('Paste the clip here');
    check('a clip copied is pasted at the frame looked at', (await clipRects()).length === 2 && (await trackKeys()).includes(200));
    await run(`document.querySelector('.timeline .track').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${ruler2[0] + 300}, clientY: ${ruler2[1] + 50} }))`);
    await sleep(150);
    await choose('Paste the clip here');
    check('not where the frame is taken', (await clipRects()).length === 2 && (await run("return [...document.querySelectorAll('.toast')].map((t) => t.textContent).join()")).includes('already occupied'));
    await clipMenuAt(1, 'Cut');
    check('a clip cut goes with its keys', (await clipRects()).length === 1 && !(await trackKeys()).includes(200));
    await setFrameField('Frame', 240);
    await run(`document.querySelector('.timeline .track').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: ${ruler2[0] + 300}, clientY: ${ruler2[1] + 50} }))`);
    await sleep(150);
    await choose('Paste the clip here');
    check('and comes back where it is pasted', (await clipRects()).length === 2 && (await trackKeys()).includes(240));
    await clipMenuAt(1, 'Delete');
    check('a clip is deleted with its keys', (await clipRects()).length === 1 && !(await trackKeys()).includes(240));
    // Opened, its keys are its own to edit, and one put beyond it makes it grow.
    await clipMenuAt(0, 'Edit the clip');
    check('an open clip shows its keys to be edited', await run("return [...document.querySelectorAll('.timeline .track-key')].some((k) => !k.classList.contains('in-clip'))"));
    const endBefore = number(await clipField('End'));
    await setFrameField('Frame', endBefore + 10);
    await press('Key for the camera', '.timeline');
    check('a key put while it is open makes it grow to hold it', number(await clipField('End')) === endBefore + 11, `${endBefore} ${await clipField('End')}`);
    await press('Back to the clip', '.timeline');
    check('back to the clip, its keys are its again', await run("return [...document.querySelectorAll('.timeline .track-key')].every((k) => k.classList.contains('in-clip'))"));
    // A camera movement loaded as a clip is named after its file.
    clean();
    await press('More', '.timeline');
    await choose('Save the camera movement');
    await sleep(600);
    const moveFile = saved('.lcamera');
    await press('More', '.timeline');
    await give(join(downloads, moveFile[0] ?? 'none'), () => choose('Open a camera movement'));
    check('a movement is loaded as a clip named after its file', (await clipRects()).length === 1 && (await clipRects())[0][0].startsWith(moveFile[0]?.replace(/\.lcamera$/, '') ?? '?'), JSON.stringify(await clipRects()));
    await picture('clips');
    // The arrows move the row chosen.
    await run("[...document.querySelectorAll('.timeline .track-name')].find((e) => e.textContent.trim().startsWith('Camera')).click()");
    await run("document.querySelector('.timeline .track-names').focus()");
    await key('ArrowDown');
    check('the arrows move the row chosen', (await run("return document.querySelector('.timeline .track-name.chosen')?.textContent ?? ''")).includes('Looks at'));
    await press('Hide the panel', '.timeline');
    check('closing the timeline leaves the animation workspace', await run("return document.querySelector('.app').dataset.layout === 'room'"));

    // ---- graded sizes ------------------------------------------------------------------------------
    await open('block=t-shirt&lang=en&theme=dark&layout=render&settle=1&view=front&bench=sizes');
    await run("let s = document.querySelectorAll('.bench select')[0]; s.selectedIndex = [...s.options].findIndex((o) => o.textContent.includes('S-M-L')); s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(200);
    await run("const s = document.querySelectorAll('.bench select')[1]; s.selectedIndex = [...s.options].findIndex((o) => o.textContent === 'M'); s.dispatchEvent(new Event('change', { bubbles: true }))");
    await press('Grade', '.bench');
    await tab('Quality');
    await set('Noise is under', 0.08);
    await tab('Output');
    await set('Width', 150);
    await set('Sizes', 'The ones ticked');
    await run("for (const l of document.querySelectorAll('.render-picks label')) if (['S', 'L'].includes(l.textContent.trim())) l.querySelector('input').click()");
    made = await make('two sizes', '.zip');
    const inSizes = made.length === 1 ? zipNames(made[0]) : [];
    check('the sizes ticked are rendered, each draped in its size', inSizes.length === 2 && inSizes.some((n) => n.includes(' S.')) && inSizes.some((n) => n.includes(' L.')), inSizes.join());
    await set('Sizes', 'All of them');
    made = await make('every size', '.zip');
    check('or every size', made.length === 1 && zipNames(made[0]).length === 5, made.join());
    await set('Sizes', 'The one worn');
    // The review: every size draped side by side.
    await fromMenu('Sizes side by side');
    await until('every size is draped', "return document.querySelectorAll('.sizes-pane:not([data-waiting=\"1\"])').length === 5", 180_000);
    await sleep(800);
    await picture('sizes-room');
    await inspect('the sizes window');
    const paneLook = (i, kind = 'sizes-room') => run(LOOK(`.sizes-pane:nth-child(${i + 1}) .${kind}`));
    const [small, large] = [await paneLook(0), await paneLook(4)];
    check('each size is draped on its own mannequin', !!small && !!large && small.sum !== large.sum, JSON.stringify([small?.sum, large?.sum]));
    const layoutSelect = async (i) => {
      await run(`const s = document.querySelectorAll('.sizes-bar select')[1]; s.selectedIndex = ${i}; s.dispatchEvent(new Event('change', { bubbles: true }))`);
      await sleep(400);
    };
    const tops = () => run("return [...document.querySelectorAll('.sizes-pane')].map((p) => Math.round(p.getBoundingClientRect().top))");
    const lefts = () => run("return [...document.querySelectorAll('.sizes-pane')].map((p) => Math.round(p.getBoundingClientRect().left))");
    await layoutSelect(1);
    check('in a row, every size at one height', new Set(await tops()).size === 1, JSON.stringify(await tops()));
    await layoutSelect(2);
    check('in a column, one under another', new Set(await lefts()).size === 1 && new Set(await tops()).size === 5, JSON.stringify(await lefts()));
    await layoutSelect(0);
    await run("const i = [...document.querySelectorAll('.sizes-bar .track-field')].find((l) => l.textContent.startsWith('Width')).querySelector('input'); i.value = '200'; i.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(300);
    check('the width typed is every window’s', (await run("return [...document.querySelectorAll('.sizes-pane')].map((p) => Math.round(p.getBoundingClientRect().width))")).every((w) => w === 200));
    await press('Reset layout', '.sizes-bar');
    check('resetting the layout gives the windows their size back', (await run("return Math.round(document.querySelector('.sizes-pane').getBoundingClientRect().width)")) === 280);
    await run("document.querySelectorAll('.sizes-pane')[1].dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Hide this size');
    check('a size is hidden', (await run("return document.querySelectorAll('.sizes-pane').length")) === 4);
    await run("document.querySelector('.sizes-pane').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }))");
    await sleep(150);
    await choose('Show all sizes');
    check('and every size shown again', (await run("return document.querySelectorAll('.sizes-pane').length")) === 5);
    // Turning one turns all, unless each is on its own.
    const pane0 = await box('.sizes-pane:nth-child(1) .sizes-room');
    const before3 = (await paneLook(2)).sum;
    await move(pane0[0] + 100, pane0[1] + 100);
    await drag([pane0[0] + 100, pane0[1] + 100], [pane0[0] + 160, pane0[1] + 100]);
    await sleep(300);
    check('turning one size turns them all', (await paneLook(2)).sum !== before3);
    await press('Each on its own', '.sizes-bar');
    const before4 = (await paneLook(2)).sum;
    await move(pane0[0] + 100, pane0[1] + 100);
    await drag([pane0[0] + 100, pane0[1] + 100], [pane0[0] + 160, pane0[1] + 100]);
    await sleep(300);
    check('each on its own, the others stay', (await paneLook(2)).sum === before4);
    await press('Each on its own', '.sizes-bar');
    await press('Pressure', '.sizes-bar');
    await sleep(600);
    await picture('sizes-pressure');
    check('the pressure map is shown in every size', (await paneLook(0)).hue > small.hue + 0.01, `${small.hue} to ${(await paneLook(0)).hue}`);
    await press('Pressure', '.sizes-bar');
    await layoutSelect(3);
    await sleep(600);
    await picture('sizes-panoramic');
    check('all the sizes in one room', (await run("return document.querySelectorAll('.sizes-pane').length")) === 1 && (await run(LOOK('.sizes-wide canvas'))).spread > 5);
    await layoutSelect(0);
    // On the table.
    await run("const s = document.querySelectorAll('.sizes-bar select')[0]; s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(500);
    await picture('sizes-table');
    const flatS = await paneLook(0, 'sizes-table');
    check('the pieces of each size are drawn on the table', flatS.spread > 5 && flatS.sum !== (await paneLook(4, 'sizes-table')).sum);
    await press('Lengths', '.sizes-bar');
    check('the lengths of the edges are written', (await paneLook(0, 'sizes-table')).sum !== flatS.sum);
    await press('Lengths', '.sizes-bar');
    await run("const s = document.querySelectorAll('.sizes-bar select')[2]; s.selectedIndex = 2; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(300);
    check('a colour per piece', (await paneLook(0, 'sizes-table')).hue > 0.01);
    const t0 = await box('.sizes-pane:nth-child(1) .sizes-table');
    const other = (await paneLook(3, 'sizes-table')).sum;
    await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: t0[0] + t0[2] / 2, y: t0[1] + t0[3] / 2, deltaX: 0, deltaY: -400 });
    await sleep(300);
    check('zooming one table zooms them all', (await paneLook(3, 'sizes-table')).sum !== other);
    // Saved as the window shows it, or each size apart.
    clean();
    await press('Save picture', '.sizes-bar');
    await run("[...document.querySelectorAll('.sizes-save button')].find((b) => b.textContent.trim() === 'Save').click()");
    await sleep(1500);
    const sheetFile = saved('.png');
    check('the review is saved as one picture', sheetFile.length === 1 && png(join(downloads, sheetFile[0])).width > 600, `${sheetFile.join()} ${sheetFile.length ? JSON.stringify(png(join(downloads, sheetFile[0]))) : ''}`);
    clean();
    await press('Save picture', '.sizes-bar');
    await run("const f = document.querySelector('.sizes-save'); f.querySelectorAll('input[type=checkbox]')[0].click(); f.querySelectorAll('input[type=checkbox]')[1].click(); [...f.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Save').click()");
    await sleep(1500);
    const apartFiles = saved('.zip');
    check('or each size in a file of its own, with nothing behind', apartFiles.length === 1 && zipNames(join(downloads, apartFiles[0])).length === 5, readdirSync(downloads).join());
    await press('Full screen', '.sizes-bar');
    await sleep(300);
    check('the review goes full screen', await run('return !!document.fullscreenElement'));
    await run('await document.exitFullscreen().catch(() => undefined)');
    await sleep(300);

    // Kept drapes: shown as they were kept, known when the garment changed, draped again.
    const paneButton = (i, title) => run(`const b = document.querySelectorAll('.sizes-pane')[${i}]?.querySelector('button[title=${JSON.stringify(title)}]'); b?.click(); return !!b`);
    const chipOf = (i) => run(`return document.querySelectorAll('.sizes-pane')[${i}]?.querySelector('.sizes-chip')?.textContent ?? ''`);
    await run("const s = document.querySelectorAll('.sizes-bar select')[0]; s.selectedIndex = 0; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(300);
    check('a size’s drape is kept', (await paneButton(0, 'Keep this drape')) && (await chipOf(0)) === 'Kept', await chipOf(0));
    const reopen = async () => {
      await press('Cancel', '.sizes-window');
      await fromMenu('Sizes side by side');
      await sleep(300);
    };
    await reopen();
    await until('the kept drape is shown', "return document.querySelectorAll('.sizes-pane')[0]?.querySelector('.sizes-chip')?.textContent === 'Kept'", 15_000).catch(() => undefined);
    check('opened again, the kept drape is shown at once', (await chipOf(0)) === 'Kept' && (await run("return document.querySelectorAll('.sizes-pane')[0].dataset.waiting")) !== '1');
    await until('the other sizes are draped', "return document.querySelectorAll('.sizes-pane[data-waiting=\"1\"]').length === 0", 180_000);
    await press('Cancel', '.sizes-window');
    // The garment changes: a note on a piece, and its name.
    await run("[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Both').click()");
    await sleep(400);
    await run("document.querySelector('.panel-left .list-row').click()");
    await sleep(200);
    await run("const i = document.querySelector('.panel-right input[placeholder=\"Written on the piece\"]'); i.value = 'Fold here'; i.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(200);
    // A graphic on the lowest piece, and a tape along its hem, found where the table shows them.
    await run("document.querySelector('.bench .bench-head > .icon-btn')?.click()");
    await sleep(300);
    const hem = () => run(`const c = document.querySelector('.view-table canvas'); const g = c.getContext('2d'); const d = g.getImageData(0, 0, c.width, c.height).data; const k = c.width / c.getBoundingClientRect().width; const r = c.getBoundingClientRect();
      const tools = [...document.querySelectorAll('.view-table .ov-tl')].reduce((m, e) => Math.max(m, e.getBoundingClientRect().right), r.left);
      const from = Math.ceil((tools - r.left) * k) + 4;
      for (let y = c.height - 1; y >= 0; y--) {
        let best = null, lo = -1, last = -9;
        for (let x = from; x <= c.width; x++) {
          const i = (y * c.width + x) * 4;
          const light = x < c.width && d[i] > 150 && d[i + 1] > 150 && d[i + 2] > 150;
          if (light) { if (x - last > 3) lo = x; last = x; }
          else if (lo >= 0 && x - last > 3) { if (!best || last - lo > best[1] - best[0]) best = [lo, last]; lo = -1; }
        }
        if (best && best[1] - best[0] > 30) return [r.left + best[0] / k, r.left + best[1] / k, r.top + y / k];
      }
      return null;`);
    const [hx0, hx1, hy] = await hem();
    await run("[...document.querySelectorAll('.panel-left .tab')].find((t) => t.textContent.trim().startsWith('Graphics')).click()");
    await sleep(200);
    await give(join(files, 'behind.png'), () => press('Add graphic…', '.panel-left'));
    await click((hx0 + hx1) / 2, hy - 40);
    // The window that asks the graphic's size: as it is.
    await until('the Add graphic window asks', "return !!document.querySelector('.add-graphic-window')");
    await run("[...document.querySelectorAll('.add-graphic-window .btn')].find((b) => b.textContent.trim() === 'OK').click()");
    await sleep(300);
    await picture('graphic-placed');
    check('a graphic is put on a piece', (await run("return document.querySelectorAll('.panel-left .list-row').length")) >= 2);
    await fromMenu('Measures');
    await press('Point to point', '.bench');
    await sleep(300);
    const [mx0, mx1, my] = await hem();
    // Two places inside the piece on the right of the run found: a tape between them.
    await click(mx0 + (mx1 - mx0) * 0.62, my - 25);
    await click(mx0 + (mx1 - mx0) * 0.9, my - 25);
    await run('document.activeElement?.blur()');
    await key('Enter');
    await sleep(200);
    check('a tape is laid along the hem', (await run("return document.querySelectorAll('.bench-main tbody tr').length")) >= 1);
    await run("[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Render').click()");
    await sleep(300);
    await fromMenu('Sizes side by side');
    await until('the kept drape is shown', "return document.querySelectorAll('.sizes-pane')[0]?.querySelector('.sizes-chip')", 15_000).catch(() => undefined);
    check('changed, the kept drape is out of date', (await chipOf(0)) === 'Out of date', await chipOf(0));
    await paneButton(0, 'Drape it again');
    await until('the size is draped again', "return document.querySelectorAll('.sizes-pane')[0].querySelector('button[title=\"Keep this drape\"]')", 120_000);
    check('draped again, it can be kept again', (await chipOf(0)) === '');
    await until('every size is there', "return document.querySelectorAll('.sizes-pane[data-waiting=\"1\"]').length === 0", 180_000);
    // On the table: the note, the graphic's size and the tape's reading in each size.
    await run("const s = document.querySelectorAll('.sizes-bar select')[0]; s.selectedIndex = 1; s.dispatchEvent(new Event('change', { bubbles: true }))");
    await sleep(400);
    for (const [words, what] of [['Notes', 'notes written on the pieces'], ['Graphic sizes', 'the graphics with their size'], ['Measures', 'the measures with what they read in each size']]) {
      const before2 = (await paneLook(0, 'sizes-table')).sum;
      await press(words, '.sizes-bar');
      await sleep(200);
      check(`the review on the table shows ${what}`, (await paneLook(0, 'sizes-table')).sum !== before2);
    }
    await picture('sizes-table-marks');
    check('a measure reads otherwise in another size', (await paneLook(0, 'sizes-table')).sum !== (await paneLook(4, 'sizes-table')).sum);

    // ---- in Spanish, and narrower ------------------------------------------------------------------
    for (const [width, height] of [[1060, 760], [760, 900], [390, 800]]) {
      await size(width, height);
      await open('block=t-shirt&lang=es&theme=dark&layout=render');
      for (const name of ['Luces', 'Cámara', 'Calidad', 'Salida']) {
        await tab(name).catch(() => undefined);
        await inspect(`es ${width} x ${height} ${name}`);
      }
      await picture(`es-${width}`);
      await fromMenu('Línea de tiempo');
      await inspect(`es ${width} x ${height} the timeline`);
      await picture(`es-${width}-timeline`);
    }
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
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/render-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
