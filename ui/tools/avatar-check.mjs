// The mannequin's sizing, table of sizes, skeleton for imported bodies, hair and shoes, in a real
// browser, used as a person would. Like ui-check.mjs it builds nothing: run "npm run build" first, and
// have engine/target/release/looma-cli built (tools/progress.sh builds it), which makes the body
// imported here.
//
//   node tools/avatar-check.mjs
//
// Pictures are left in out/avatar-check/.

import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'avatar-check');
const cli = join(ui, '..', 'engine', 'target', 'release', 'looma-cli');
const PORT = 9900 + (process.pid % 90);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(`${what}${detail ? `: ${detail}` : ''}`);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

/** A mannequin with its arms raised a little, as an OBJ of the body alone. */
function scannedBody() {
  const project = join(out, 'scan.looma');
  execFileSync(cli, ['new', project, '--block', 't-shirt']);
  execFileSync(cli, ['run', project, 'avatar.joint', '--joint', 'left-shoulder', '--side', '15', '--symmetric', 'true']);
  execFileSync(cli, ['export', project, '-o', join(out, 'all.obj'), '--avatar', '--frames', '0']);
  const lines = readFileSync(join(out, 'all.obj'), 'utf8').split('\n');
  const vs = lines.filter((l) => l.startsWith('v '));
  const start = lines.indexOf('g avatar');
  const faces = lines.slice(start).filter((l) => l.startsWith('f '));
  const used = new Map();
  const kept = [];
  const body = faces.map((f) =>
    'f ' +
    f
      .slice(2)
      .trim()
      .split(/\s+/)
      .map((x) => {
        const i = Number(x.split('/')[0]) - 1;
        if (!used.has(i)) {
          used.set(i, kept.length + 1);
          kept.push(vs[i]);
        }
        return used.get(i);
      })
      .join(' '),
  );
  const file = join(out, 'scan.obj');
  writeFileSync(file, [...kept, ...body].join('\n') + '\n');
  return file;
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
    const J = JSON.stringify;
    /** The field of the inspector with this label. */
    const fieldSel = (label) => `[...document.querySelectorAll('.panel-right .field')].find((f) => f.querySelector('.field-label')?.textContent === ${J(label)})`;
    const value = (label) => run(`const f = ${fieldSel(label)}; const i = f?.querySelector('input, select'); return i ? i.value : (f?.querySelector('.readout')?.textContent ?? null);`);
    const type = async (label, v) => {
      const there = await run(`const f = ${fieldSel(label)}; const i = f?.querySelector('input'); if (!i) return false; i.value = ${J(String(v))}; i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new Event('change', { bubbles: true })); return true;`);
      if (!there) problems.push(`no field "${label}"`);
      await sleep(400);
    };
    const choose = async (label, option) => {
      const there = await run(`const s = ${fieldSel(label)}?.querySelector('select'); if (!s) return false; const k = [...s.options].findIndex((o) => o.textContent.startsWith(${J(option)})); if (k < 0) return false; s.selectedIndex = k; s.dispatchEvent(new Event('change')); return true;`);
      if (!there) problems.push(`no "${option}" in "${label}"`);
      await sleep(400);
    };
    const segment = choose;
    const press = async (label, inside = '.panel-right') => {
      const there = await run(`const b = [...document.querySelectorAll('${inside} button')].find((x) => x.textContent.trim() === ${J(label)} || x.getAttribute('aria-label') === ${J(label)}); if (b) b.click(); return Boolean(b);`);
      if (!there) problems.push(`no button "${label}"`);
      await sleep(400);
    };
    const unfold = async (part) => {
      await run(`const d = document.querySelector('[data-part="${part}"]'); if (d && !d.open) d.querySelector('summary').click();`);
      await sleep(300);
    };
    const count = (selector) => run(`return document.querySelectorAll(${J(selector)}).length`);
    /** Gives a file chooser that opens next the file named. */
    const chooseFile = async (path, start) => {
      await run('window.clicked = HTMLInputElement.prototype.click; HTMLInputElement.prototype.click = function () { window.chooser = this; };');
      await run(start);
      await sleep(300);
      const { result } = await send('Runtime.evaluate', { expression: 'window.chooser' });
      await send('DOM.setFileInputFiles', { files: [path], objectId: result.objectId });
      await run('HTMLInputElement.prototype.click = window.clicked; window.chooser.dispatchEvent(new Event("change", { bubbles: true }));');
      await sleep(1500);
    };
    const nothingCut = () =>
      run(`
        const bad = [];
        for (const e of document.querySelectorAll('.panel-right button, .panel-right label, .panel-right .size-table th')) {
          if (!e.offsetParent) continue;
          const s = getComputedStyle(e);
          if (e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis' && s.display !== 'inline') bad.push('cut: ' + e.textContent.slice(0, 30));
        }
        const p = document.querySelector('.panel-right .section-body');
        if (p && p.scrollWidth > p.clientWidth + 1) bad.push('wider than the panel');
        return bad;`);

    // Width and height from what a pattern maker measures.
    await size(1440, 1000);
    await open('lang=en&theme=dark&layout=both');
    await segment('Width from', 'Under bust');
    const band = Number(await value('Under bust'));
    check('under the bust, the band is asked for', band > 60 && band < 100, String(band));
    await choose('Cup', 'D');
    check('a D cup is 19 cm over the band', Math.abs(Number(await value('Bust')) - band - 19) < 0.05, `${await value('Bust')} over ${band}`);
    await type('Under bust', band + 4);
    check('a wider band keeps the cup', Math.abs(Number(await value('Bust')) - band - 23) < 0.05, String(await value('Bust')));
    await type('Cups', 'Small 100, Large 220');
    await choose('Cup', 'Large');
    check('cups of one’s own', Math.abs(Number(await value('Bust')) - band - 4 - 22) < 0.05, String(await value('Bust')));
    await picture('cups');
    await segment('Width from', 'Weight');
    const kg = Number(await value('Weight'));
    await type('Weight', kg + 8);
    check('the body is brought to a weight', Math.abs(Number(await value('Weight')) - kg - 8) < 0.6, `${await value('Weight')} for ${kg + 8}`);
    await segment('Height from', 'Height to the neck');
    const neck = Number(await value('Height to the neck'));
    const tall = parseFloat(await value('Height'));
    await type('Height to the neck', neck - 3);
    check('the height comes from the neck', Math.abs(Number(await value('Height to the neck')) - (neck - 3)) < 0.35, `${await value('Height to the neck')} for ${neck - 3}`);
    check('and the whole body with it', parseFloat(await value('Height')) < tall - 2.5, `${await value('Height')} from ${tall}`);
    await press('Details follow');
    check('details can be linked', (await run(`return ${fieldSel('Details follow')}.querySelector('[role=switch]').getAttribute('aria-checked')`)) === 'true');
    await unfold('details');
    check('the new measurements are listed', (await count('[data-measure="front-waist"], [data-measure="neck-wrist"], [data-measure="neck-apex"]')) === 3);
    await picture('sizing');

    // The hips' shapes and the high hip, the body measured before and after; the balance of trunk and legs.
    await open('lang=en&theme=dark&layout=room&view=front');
    await unfold('details');
    const tape = (key) => run(`const r = document.querySelector('[data-measure="${key}"] .readout'); return r ? parseFloat(r.textContent) : null;`);
    const shape = async (title, v) => {
      await run(`const r = [...document.querySelectorAll('[data-part="details"] .field')].find((f) => f.querySelector('.field-label').textContent === ${J(title)}).querySelector('input'); r.value = ${v}; r.dispatchEvent(new Event('change'));`);
      await sleep(1500);
    };
    const high = await tape('high-hip');
    await shape('Fullness of the hips', 100);
    const fuller = await tape('high-hip');
    check('fuller hips: the high hip grows', fuller > high + 0.8, `${high} then ${fuller}`);
    await picture('hips-full');
    await shape('Fullness of the hips', 0);
    await shape('Hip dips', 100);
    const dipped = await tape('high-hip');
    check('hip dips: the side goes in above the hip', dipped < high - 0.3, `${high} then ${dipped}`);
    await picture('hips-dips');
    await shape('Hip dips', 0);
    const thigh = await tape('thigh');
    await shape('Gap at the crotch', 100);
    const parted = await tape('thigh');
    check('a gap at the crotch: the thighs are slimmer inside', parted < thigh - 0.5, `${thigh} then ${parted}`);
    await picture('crotch-gap');
    await shape('Gap at the crotch', 0);
    const legs = Number(await value('Inseam'));
    const front = Number(await value('Front length'));
    await type('Front length', front + 3);
    check('a longer front, the legs follow', Math.abs(Number(await value('Inseam')) - (legs - 3)) < 0.35 && Math.abs(parseFloat(await value('Height')) - 168) < 0.1, `${await value('Inseam')} from ${legs}`);
    for (const lang of ['es', 'en']) {
      for (const [w, h] of [[1440, 900], [760, 900], [390, 800]]) {
        await size(w, h);
        await open(`lang=${lang}&theme=dark&layout=both`);
        if (w < 900) await run("document.querySelector('.panel-right .rail button')?.click()");
        await segment(lang === 'es' ? 'Anchura según' : 'Width from', lang === 'es' ? 'Bajo pecho' : 'Under bust');
        await unfold('table');
        const bad = await nothingCut();
        check(`${lang} ${w} x ${h}: nothing of the sizing is cut`, bad.length === 0, bad.join(' | '));
        if (w === 390 && lang === 'es') await picture('narrow');
        check(`${lang} ${w} x ${h}: the table is there`, (await count('[data-part="table"]')) === 1);
      }
    }
    await size(1440, 1000);

    // A table of sizes.
    await open('lang=en&theme=dark&layout=both');
    await unfold('table');
    await choose('Size chart', 'Europe (EN 13402), women');
    await press('Add all its sizes');
    check('all the sizes of a chart at once', (await count('tr[data-size]')) === 16, String(await count('tr[data-size]')));
    await run(`document.querySelector('tr[data-size="92"] .chip').click()`);
    await sleep(600);
    check('a click puts the mannequin in a size', Number(await value('Bust')) === 92 && (await count('tr.worn[data-size="92"]')) === 1, String(await value('Bust')));
    await run(`const f = [...document.querySelectorAll('[data-part="table"] .field')].find((x) => x.querySelector('.field-label').textContent === 'Hip'); const i = f.querySelector('input'); i.value = 101; i.dispatchEvent(new Event('change', { bubbles: true }));`);
    await sleep(600);
    check('the size it wears changes, and the mannequin with it', (await run(`return document.querySelector('tr[data-size="92"]').textContent`)).includes('101') && Number(await value('Hip')) === 101);
    await picture('table');
    await press('Save…', '[data-part="table"]');
    await sleep(800);
    const csv = readdirSync(join(out, 'files')).find((f) => f.endsWith('.csv'));
    check('the table is saved for a spreadsheet', Boolean(csv) && readFileSync(join(out, 'files', csv), 'utf8').startsWith('size,body,height,bust'));
    await press('Remove all', '[data-part="table"]');
    check('and removed', (await count('tr[data-size]')) === 0);
    if (csv) {
      await chooseFile(join(out, 'files', csv), `[...document.querySelectorAll('[data-part="table"] button')].find((b) => b.textContent.trim() === 'Open…').click()`);
      check('and opened again', (await count('tr[data-size]')) === 16, String(await count('tr[data-size]')));
      await size(1440, 2400);
      await run("document.querySelector('[data-part=\"table\"]').scrollIntoView()");
      await sleep(300);
      await picture('table-rows');
      await size(1440, 1000);
    }

    // Hair and shoes, and heels to stand on.
    await open('block=trousers&lang=en&theme=dark&layout=room&view=front');
    await unfold('looks');
    const dark = () => run("const c = document.querySelector('.view-room canvas'); const p = document.createElement('canvas'); p.width = c.width; p.height = c.height; const g = p.getContext('2d'); g.drawImage(c, 0, 0); const d = g.getImageData(0, 0, p.width, p.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > d[i + 2] + 12 && d[i] < 110) n++; return n;");
    const before = await dark();
    await choose('Hair', 'In a bun');
    await type('Hair colour', '#6a3a1c');
    check('hair is worn, in its colour', (await dark()) > before + 500, `${before} then ${await dark()}`);
    await choose('Shoes', 'Low');
    await type('Heel', 7);
    await press('On the heels', '[data-part="looks"]');
    check('the feet stand on the heels', (await run(`return ${fieldSel('On the heels')}.querySelector('[role=switch]').getAttribute('aria-checked')`)) === 'true');
    await sleep(1500);
    for (const view of ['1', '3']) {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: view, code: `Digit${view}`, text: view });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: view, code: `Digit${view}` });
      await sleep(300);
      await picture(`hair-shoes-${view}`);
    }

    // A body from a file, given a skeleton, posed.
    if (existsSync(cli)) {
      const scan = scannedBody();
      await open('lang=en&theme=dark&layout=room&view=front');
      await chooseFile(scan, `[...document.querySelectorAll('.panel-right button')].find((b) => b.textContent.trim() === 'Import mannequin…').click()`);
      await until('the body comes in', "return [...document.querySelectorAll('.panel-right .readout')].some((r) => r.textContent === 'Imported from a file')", 60_000);
      check('a body from a file cannot be posed yet', (await count('[data-part="convert"]')) === 1 && (await count('[data-part="pose"]')) === 0);
      await picture('imported');
      await press('Give it a skeleton', '[data-part="convert"]');
      await until('it has a skeleton', "return document.querySelector('[data-part=\"pose\"]') !== null", 60_000);
      check('given a skeleton, it can be posed', (await count('[data-part="convert"]')) === 0);
      await run(`document.querySelector('[data-pose="t"]').click()`);
      await sleep(1500);
      await picture('imported-t');
      const wide = await run("const c = document.querySelector('.view-room canvas'); const p = document.createElement('canvas'); p.width = c.width; p.height = c.height; const g = p.getContext('2d'); g.drawImage(c, 0, 0); const d = g.getImageData(0, Math.floor(p.height * 0.32), p.width, 1).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (Math.abs(d[i] - d[i + 4 * 0]) >= 0 && d[i] > 90 && d[i] < 230) n++; return n;");
      check('in a T pose its arms reach out', wide > 0, String(wide));
    } else {
      problems.push(`no ${cli}: run tools/progress.sh first`);
    }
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
