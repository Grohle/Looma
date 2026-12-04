// Snapshots of the pattern table and of the fitting room, plotter output and a film of a turn, in a
// real browser and used as a person would. Build first ("npm run build").
//
//   node tools/capture-check.mjs
//
// Pictures and files are left in out/capture-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';
import { writeFileSync } from 'node:fs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'capture-check');
// Another check may be running in another copy of the project: each has a port of its own.
const PORT = 9900 + ((process.pid + 17) % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || !detail ? '' : `: ${detail}`}`);
}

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
  const errors = [];
  try {
    for (let i = 0; i < 100 && !page; i++) {
      page = await connect(PORT).catch(() => null);
      if (!page) await sleep(100);
    }
    const { send, run, until, on } = page;
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails.exception?.description ?? e.exceptionDetails.text));
    let chosen = null;
    on('Page.fileChooserOpened', ({ backendNodeId }) => {
      if (chosen) void send('DOM.setFileInputFiles', { files: [chosen], backendNodeId });
    });
    await send('Runtime.enable');
    await send('Page.enable');
    await send('DOM.enable');
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: downloads });
    const size = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      await run('window.showSaveFilePicker = undefined');
      await sleep(300);
    };
    const press = async (words, inside = '.window') => {
      const done = await run(`const b = [...document.querySelectorAll(${JSON.stringify(`${inside} button`)})].find((b) => (b.textContent.trim() === ${JSON.stringify(words)} || b.title === ${JSON.stringify(words)}) && !b.disabled); b?.click(); return !!b;`);
      if (!done) check(`there is a button "${words}" in ${inside}`, false);
      await sleep(150);
    };
    const menu = async (words) => {
      await run("document.querySelector('.brand').click()");
      await sleep(100);
      await press(words, '.menu');
    };
    const set = async (label, value, inside = '.window', at = 0) => {
      const done = await run(`
        const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label').textContent.trim() === ${JSON.stringify(label)});
        if (!f) return false;
        const toggle = f.querySelector('.toggle');
        if (toggle) { if (toggle.getAttribute('aria-checked') !== ${JSON.stringify(String(value))}) toggle.click(); return true; }
        const e = f.querySelectorAll('select, input')[${at}];
        if (!e) return false;
        if (e.tagName === 'SELECT') e.selectedIndex = [...e.options].findIndex((o) => o.textContent === ${JSON.stringify(String(value))});
        else e.value = ${JSON.stringify(String(value))};
        e.dispatchEvent(new Event('change', { bubbles: true }));
        return true;`);
      if (!done) check(`there is a field "${label}" in ${inside}`, false);
      await sleep(150);
    };
    const value = (label, inside = '.window') => run(`const f = [...document.querySelectorAll(${JSON.stringify(`${inside} .field`)})].find((f) => f.querySelector('.field-label').textContent.trim() === ${JSON.stringify(label)}); const e = f?.querySelector('input, select'); const t = f?.querySelector('.toggle'); return t ? t.getAttribute('aria-checked') : e ? (e.tagName === 'SELECT' ? e.selectedOptions[0]?.textContent : e.value) : null;`);
    const pick = async (file, start) => {
      chosen = file;
      await start();
      await sleep(400);
    };
    const newFile = async (before, ending) => {
      for (let i = 0; i < 80; i++) {
        const now = readdirSync(downloads).filter((f) => f.endsWith(ending) && statSync(join(downloads, f)).mtimeMs >= before - 5);
        if (now.length > 0) return join(downloads, now[0]);
        await sleep(100);
      }
      return null;
    };
    const closeWindows = () => run("document.querySelectorAll('.backdrop').forEach((b) => b.remove())");
    let before = 0;
    /** Width and height of the PNG pictures inside a stored zip, in order. */
    const pngsIn = (bytes) => {
      const found = [];
      for (let at = bytes.indexOf('IHDR'); at >= 0; at = bytes.indexOf('IHDR', at + 4)) found.push([bytes.readUInt32BE(at + 4), bytes.readUInt32BE(at + 8)]);
      return found;
    };
    const unfold = async (part) => {
      await run(`const d = document.querySelector('[data-part="${part}"]'); if (!d.open) d.querySelector('summary').click();`);
      await sleep(250);
    };

    await size(1440, 900);
    await open('block=t-shirt&lang=en&layout=both');
    check('a t-shirt is on the table', Number(await run("return document.querySelectorAll('.panel-left .list-row').length")) >= 3);

    // ---- the 2D snapshot at true size -----------------------------------------------------------
    await menu('Snapshot the patterns (1:1)…');
    check('the 2D snapshot window opens', (await run("return document.querySelectorAll('.form-window .field').length")) >= 4);
    await set('Resolution', 100);
    before = Date.now();
    await press('Save the settings…');
    const pss = await newFile(before, '.pss');
    const pssText = pss ? readFileSync(pss, 'utf8') : '';
    check('the 2D settings are saved as a .pss file', pssText.includes('looma-snapshot-2d') && pssText.includes('"dpi": 100'), pssText.slice(0, 60));
    await set('File', 'PDF');
    await pick(pss, () => press('Open settings…'));
    check('the .pss settings come back', (await value('File')) === 'PNG' && Number(await value('Resolution')) === 100, `${await value('File')} ${await value('Resolution')}`);
    await picture('snapshot-window');
    before = Date.now();
    await press('Save…');
    const png = await newFile(before, '.png');
    const pngBytes = png ? readFileSync(png) : Buffer.alloc(0);
    const pngWidth = pngBytes.length > 24 ? pngBytes.readUInt32BE(16) : 0;
    check('the patterns are saved as a true-size PNG', pngBytes.subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])) && pngWidth === Math.round((420 * 100) / 25.4), `${pngWidth}`);
    check('and it is said that the page is smaller than the pieces', (await run('return document.body.innerText')).includes('The page is smaller than the pieces'));
    await closeWindows();
    await menu('Snapshot the patterns (1:1)…');
    await set('File', 'PDF');
    await set('Paper', 'A3');
    before = Date.now();
    await press('Save…');
    const pdf = await newFile(before, '.pdf');
    const pdfBytes = pdf ? readFileSync(pdf) : Buffer.alloc(0);
    check('and as a PDF on paper', pdfBytes.subarray(0, 4).toString() === '%PDF');
    await closeWindows();

    // ---- the plotter ---------------------------------------------------------------------------
    await menu('Plot the patterns…');
    await set('Roll width', 250);
    await press('Save…');
    await sleep(300);
    check('a piece wider than the roll is refused, and named', (await run('return document.body.innerText')).includes('does not fit on a roll of 250 mm'));
    await set('Roll width', 1200);
    before = Date.now();
    await press('Save…');
    const plt = await newFile(before, '.plt');
    const pltText = plt ? readFileSync(plt, 'utf8') : '';
    const xs = [...pltText.matchAll(/P[UD]([\d,]+)/g)].flatMap((m) => m[1].split(',').filter((_, i) => i % 2 === 0).map(Number));
    check('the plotter file is HPGL within a 1200 mm roll', pltText.startsWith('IN;') && xs.length > 10 && Math.max(...xs) <= 1200 * 40, `${Math.max(...xs) / 40} mm`);
    await picture('plotter');
    await closeWindows();

    // ---- a film of a turn ----------------------------------------------------------------------
    await menu('Film the garment turning…');
    await set('Pictures a second', 2);
    await set('Seconds', 0.2);
    await set('Width and height', 64, '.window', 0);
    await set('Width and height', 80, '.window', 1);
    await press('Record');
    await until('the film is made', "return document.querySelector('.window .row-end .muted')?.textContent.includes('pictures')", 20000).catch(() => null);
    const said = await run("return document.querySelector('.window .row-end .muted')?.textContent ?? ''");
    check('the turn is recorded', /\d+ pictures at 2 a second/.test(said), said);
    before = Date.now();
    await press('Save the film…');
    const film = await newFile(before, '.avi');
    const filmBytes = film ? readFileSync(film) : Buffer.alloc(0);
    check('the film is saved as an AVI', filmBytes.subarray(0, 4).toString() === 'RIFF' && filmBytes.includes(Buffer.from('AVI ')));
    await picture('film');
    await closeWindows();

    // ---- the 2D pieces as a pattern file --------------------------------------------------------
    await open('block=t-shirt&lang=en&layout=both');
    const shirtPieces = Number(await run("return document.querySelectorAll('.panel-left .list-row').length"));
    before = Date.now();
    await menu('Save as a pattern file…');
    const pacx = await newFile(before, '.pacx');
    const pacxText = pacx ? readFileSync(pacx, 'utf8') : '';
    check('the pieces are saved as a native pattern file', pacxText.includes('looma-pattern') && pacxText.includes('"patterns"'), pacxText.slice(0, 60));
    await open('lang=en&layout=both');
    await pick(pacx, () => menu('Open a pattern file…'));
    const openedPieces = await until('the pattern file opens', "const n = document.querySelectorAll('.panel-left .list-row').length; return n > 0 ? n : 0", 5000).catch(() => 0);
    check('a pattern file opens its pieces', openedPieces === shirtPieces, `${openedPieces} of ${shirtPieces}`);
    await picture('pattern-open');

    // ---- the objects of the room as a scene file -----------------------------------------------
    await open('block=t-shirt&lang=en&layout=both');
    await run("[...document.querySelectorAll('.panel-left .tab')].find((e) => e.textContent.startsWith('Objects')).click()");
    await sleep(150);
    await press('Ring', '.ware-library');
    before = Date.now();
    await menu('Save the scene and props…');
    await set('Thumbnail', 'No picture');
    await press('Save');
    const zse = await newFile(before, '.zse');
    const zseText = zse ? readFileSync(zse, 'utf8') : '';
    check('the room is saved as a scene file', zseText.includes('looma-scene') && zseText.includes('Ring'), zseText.slice(0, 60));
    await open('lang=en&layout=both');
    await pick(zse, () => menu('Open a scene and props file…'));
    await press('OK');
    const objects = await until('the scene opens', "return [...document.querySelectorAll('.panel-left .tab')].find((e) => e.textContent.startsWith('Objects'))?.querySelector('.count')?.textContent", 5000).catch(() => null);
    check('the scene brings its object back', objects === '1', String(objects));
    await picture('scene-open');

    // ---- the 3D snapshot: several views on one sheet, and Reset ---------------------------------
    await open('block=t-shirt&lang=en&layout=both');
    await run("document.querySelector('.brand').click()");
    await run("[...document.querySelectorAll('.menu-item')].find((m) => m.textContent.startsWith('Pictures')).click()");
    await sleep(150);
    await set('What', 'Four sides');
    await set('Keep proportions', false);
    await set('Width', 120);
    await set('Height', 160);
    await set('One more with all of them on one sheet', true);
    await set('Sheet layout', 'In a box');
    await picture('multiview-window');
    before = Date.now();
    await press('Make and save…');
    const sheet = await newFile(before, '.zip');
    const sheetBytes = sheet ? readFileSync(sheet) : Buffer.alloc(0);
    const sizes = pngsIn(sheetBytes);
    check('four sides and a sheet are saved', sizes.length === 5 && sheetBytes.includes(Buffer.from('all.png')), JSON.stringify(sizes));
    check('the sheet is a box of two by two views', JSON.stringify(sizes.at(-1)) === JSON.stringify([240, 320]), JSON.stringify(sizes.at(-1)));
    await run("document.querySelector('.brand').click()");
    await run("[...document.querySelectorAll('.menu-item')].find((m) => m.textContent.startsWith('Pictures')).click()");
    await sleep(150);
    await set('Width', 300);
    await set('What', 'Four sides');
    await press('Reset');
    check('Reset brings the snapshot window back to how it starts', Number(await value('Width')) === 1200 && (await value('What')) === 'This view', `${await value('Width')} ${await value('What')}`);
    await closeWindows();

    // ---- the mannequin as a file of its own ----------------------------------------------------
    await open('block=t-shirt&lang=en&layout=both');
    const fieldOf = (label) => `[...document.querySelectorAll('.panel-right .field')].find((f) => f.querySelector('.field-label')?.textContent === ${JSON.stringify(label)})`;
    const tall = async () => parseFloat(await run(`return ${fieldOf('Height')}?.querySelector('input')?.value ?? 'NaN'`));
    const was = await tall();
    await run(`const i = ${fieldOf('Height')}.querySelector('input'); i.value = String(${was} + 8); i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new Event('change', { bubbles: true }));`);
    await sleep(400);
    const taller = await tall();
    check('the mannequin is made taller', Math.abs(taller - was - 8) < 0.2, `${was} to ${taller}`);
    await unfold('looks');
    before = Date.now();
    await press('Save the mannequin…', '.panel-right');
    const avatar = await newFile(before, '.looma');
    check('the mannequin is saved to a file', !!avatar && readFileSync(avatar, 'utf8').includes('"avatar"'));
    await open('block=t-shirt&lang=en&layout=both');
    await unfold('looks');
    const pieces = Number(await run("return document.querySelectorAll('.panel-left .list-row').length"));
    await pick(avatar, () => press('Open a mannequin…', '.panel-right'));
    check('a mannequin opens from its file', Math.abs((await tall()) - taller) < 0.2, `${await tall()} for ${taller}`);
    check('and the garment stays', Number(await run("return document.querySelectorAll('.panel-left .list-row').length")) === pieces);
    await picture('avatar-open');

    // ---- a loaded pose kept as a key of the movement -------------------------------------------
    await open('block=t-shirt&lang=en&layout=both');
    await unfold('pose');
    await unfold('motion');
    check('without a movement at first', !(await run("return document.querySelector('[data-part=\"motion\"] .readout')?.textContent ?? ''")));
    before = Date.now();
    await press('Save…', '[data-part="pose"]');
    const poseFile = await newFile(before, '.lpose');
    await set('Keep as an animation key', true, '[data-part="pose"]');
    await pick(poseFile, () => press('Open…', '[data-part="pose"]'));
    const own = await run("return document.querySelector('[data-part=\"motion\"] .readout')?.textContent ?? ''");
    check('the opened pose becomes the key of a new movement', /: 1 poses/.test(own), own);
    await picture('pose-key');

    // ---- the same window in Spanish ------------------------------------------------------------
    await open('block=t-shirt&lang=es&layout=both');
    await menu('Capturar los patrones (1:1)…');
    check('the snapshot window is in Spanish', (await run("return [...document.querySelectorAll('.window .field-label')].some((e) => e.textContent === 'Resolución')")) === true);
    await closeWindows();
    check('no error was thrown', errors.length === 0, errors.join(' | ').slice(0, 600));
  } catch (error) {
    await page?.run('return document.body.innerText.slice(0, 300)').then((text) => console.log(text, errors.join('\n')), () => undefined);
    throw error;
  } finally {
    ended = true;
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Files in out/capture-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
