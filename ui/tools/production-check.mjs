// The production panel in a real browser, used as a person would. Like ui-check.mjs it builds nothing
// (run "npm run build" first) and needs the Chrome that is installed.
//
//   node tools/production-check.mjs
//
// Pictures are left in out/production-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'production-check');
// Another check may be running in another copy of the project: each has a port of its own.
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
  const profile = join(out, 'profile');
  const chrome = spawn(findChrome(), ['--headless=new', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`, '--no-first-run', 'about:blank'], { stdio: 'ignore' });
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
    const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra });
    const drag = async (from, to, extra) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: from[0], y: from[1], ...extra });
      await mouse('mousePressed', ...from, extra);
      for (let i = 1; i <= 6; i++) await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / 6, from[1] + ((to[1] - from[1]) * i) / 6, extra);
      await mouse('mouseReleased', ...to, extra);
      await sleep(80);
    };
    const click = (at, extra) => drag(at, at, extra);
    const key = async (k, code = k, extra = {}) => {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 ? { text: k } : {}), ...extra });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, ...extra });
      await sleep(80);
    };
    const press = async (text, inside = '.bench') => {
      const there = await run(`const b = [...document.querySelectorAll('${inside} button')].find((x) => x.textContent.trim() === ${JSON.stringify(text)}); if (b) b.click(); return Boolean(b);`);
      if (!there) problems.push(`no button "${text}"`);
      await sleep(120);
    };
    /** Types in a field as a person does: the value, and leaving it. */
    const type = async (selector, value, index = 0) => {
      await run(`const e = [...document.querySelectorAll(${JSON.stringify(selector)})][${index}]; e.value = ${JSON.stringify(String(value))}; e.dispatchEvent(new Event('input', { bubbles: true })); e.dispatchEvent(new Event('change', { bubbles: true }));`);
      await sleep(120);
    };
    const box = (selector) => run(`const r = document.querySelector('${selector}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    const text = (selector) => run(`return [...document.querySelectorAll(${JSON.stringify(selector)})].map((e) => e.textContent).join(' | ')`);
    const count = (selector) => run(`return document.querySelectorAll(${JSON.stringify(selector)}).length`);
    const values = (selector) => run(`return [...document.querySelectorAll(${JSON.stringify(selector)})].map((e) => e.value)`);

    // Every tab, in both languages and at several sizes: no button cut, nothing over the window's edge.
    for (const lang of ['es', 'en']) {
      for (const [width, height] of [[1440, 900], [1180, 800], [760, 900], [390, 800]]) {
        await size(width, height);
        for (const bench of ['colors', 'sizes', 'measures', 'materials', 'pieces']) {
          await open(`block=t-shirt&lang=${lang}&theme=dark&layout=both&bench=${bench}`);
          const bad = await run(`
            const bad = [];
            for (const e of document.querySelectorAll('.bench button, .bench th, .bench .field-label')) {
              if (!e.offsetParent) continue;
              const s = getComputedStyle(e);
              if (e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis') bad.push('cut: ' + e.textContent.slice(0, 30));
            }
            const b = document.querySelector('.bench').getBoundingClientRect();
            const v = document.querySelector('.views').getBoundingClientRect();
            if (b.right > innerWidth + 1 || b.left < 0) bad.push('outside the window');
            if (v.bottom > b.top + 1) bad.push('over the views');
            return bad;`);
          check(`${lang} ${width} x ${height} ${bench}: nothing cut nor covered`, bad.length === 0, bad.join(' | '));
          if (lang === 'es' && (width === 1440 || width === 390)) await picture(`${width}-${bench}`);
        }
      }
    }
    await size(1440, 1000);

    // Colourways.
    await open('block=t-shirt&lang=es&theme=dark&layout=both&bench=colors');
    await press('Color nuevo');
    check('a first colourway makes two: as it was, and the new one', (await count('.way')) === 2, String(await count('.way')));
    await run("document.querySelectorAll('.way')[1].querySelector('.way-item').click()");
    await sleep(100);
    await type('.bench .color', '#aa3355');
    check('its colour is the garment’s now', (await run("return document.querySelector('.panel-right .color')?.value")) === '#aa3355');
    await run("document.querySelectorAll('.way')[0].querySelector('.way-wear').click()");
    await sleep(150);
    check('wearing the other one brings its colour back', (await run("return document.querySelector('.panel-right .color')?.value")) !== '#aa3355');
    const look = await run(`const of = (i) => { const c = document.querySelectorAll('.way-picture')[i]; return [...c.getContext('2d').getImageData(240, 300, 1, 1).data]; }; return [of(0), of(1)];`);
    check('each preview has its own colours', JSON.stringify(look[0]) !== JSON.stringify(look[1]), JSON.stringify(look));
    await press('Mismo color');
    await picture('colors');
    check('the list of fabrics has a chip for each', (await count('.panel-left .way-chip')) === 2);
    await run("document.querySelector('.panel-left .list-ways .icon-btn').click()");
    await sleep(80);
    check('and shows a fabric in all of them when asked', (await count('.panel-left .row-aux .swatch')) >= 2);
    await press('Solo vistas');
    check('only the previews are left', (await count('.way-items')) === 0 && (await count('.way')) === 2);
    await press('Solo vistas');

    // Sizes: a rectangle drawn by hand.
    await open('lang=es&theme=dark&layout=table');
    const draw = async () => {
      const [x, y, w, h] = await box('.view-table');
      await key('m', 'KeyM');
      await drag([x + w * 0.35, y + h * 0.25], [x + w * 0.6, y + h * 0.75]);
      return { left: x + w * 0.35, top: y + h * 0.25, right: x + w * 0.6, bottom: y + h * 0.75 };
    };
    await run("document.querySelector('.bottom-left .icon-btn').click()");
    await press('Tallas');
    const r = await draw();
    await type('.bench-side .text-input', 'S, M, L');
    await press('Grupo nuevo');
    check('a group of three sizes is made', (await count('.bench-side .bench-table tbody tr')) === 3);
    await run("document.querySelectorAll('.bench-side input[type=radio][name^=edited]')[2].click()");
    await key('g', 'KeyG');
    await click([r.right, r.top]);
    await click([r.right, r.bottom], { modifiers: 8 });
    check('two corners are picked with the tool', /2 esquinas/.test(await text('.bench-main .muted')), await text('.bench-main .muted'));
    const cells = () => values('.bench-main .cell');
    await drag([r.right, r.top], [r.right + 18, r.top]);
    const dragged = await cells();
    check('dragging a corner moves it in the size being edited', Number(dragged[8]) > 3 && dragged[0] === '0', dragged.join(' '));
    await type('.bench-main .cell', '10+2', 8);
    check('a cell takes a sum', (await cells())[8] === '12', (await cells()).join(' '));
    const at = await run("const r = document.querySelectorAll('.bench-main .cell')[0].getBoundingClientRect(); const q = document.querySelectorAll('.bench-main .cell')[8].getBoundingClientRect(); return [[r.left + 9, r.top + 9], [q.left + 9, q.top + 9]];");
    await click(at[0], { modifiers: 2 });
    await click(at[1], { modifiers: 2 });
    check('cells are picked with Ctrl', (await count('.cell-on')) === 2, String(await count('.cell-on')));
    await type('.bench-main .cell', '+5', 8);
    check('and changed together, each from its own value', (await cells())[0] === '5' && (await cells())[8] === '17', (await cells()).join(' '));
    await run('document.activeElement?.blur()');
    await key('ArrowRight');
    check('the arrows move them by their step', (await cells())[8] === '18', (await cells()).join(' '));
    await picture('sizes');
    await press('Copiar regla');
    await key('Escape');
    await key('g', 'KeyG');
    await click([r.left, r.top]);
    await press('Pegar reflejada');
    check('the rule is pasted, mirrored, on another corner', (await cells())[8] === '-18', (await cells()).join(' '));
    await run("document.querySelectorAll('.bench-side input[type=radio][name^=worn]')[2].click()");
    await sleep(200);
    check('the garment is worn in another size', await run("return document.querySelectorAll('.bench-side input[type=radio][name^=worn]')[2].checked"));

    // Measures: on the same piece, which has three sizes.
    await press('Medidas');
    await press('De punto a punto');
    await click([r.left, r.top]);
    await click([r.right, r.bottom]);
    await run('document.activeElement?.blur()');
    await key('Enter');
    check('a tape is laid from corner to corner', (await count('.bench-main tbody tr')) === 2, String(await count('.bench-main tbody tr')));
    const row = () => run("return [...document.querySelectorAll('.bench-main tbody tr:last-child td')].map((e) => e.textContent)");
    const read = await row();
    check('and it is longer in the larger size', parseFloat(read[3]) > parseFloat(read[2]), read.join(' | '));
    await press('Mover');
    await drag([r.right, r.bottom], [r.right, (r.top + r.bottom) / 2]);
    check('moving its end shortens it', parseFloat((await row())[2]) < parseFloat(read[2]), (await row()).join(' | '));
    await press('Bordes enteros');
    await click([(r.left + r.right) / 2, r.top]);
    await click([r.left, (r.top + r.bottom) / 2]);
    await run('document.activeElement?.blur()');
    await key('Enter');
    check('two edges are added up', (await count('.bench-main tbody tr')) === 3);
    await run("document.querySelector('.bench-main tbody tr:last-child .tools .icon-btn').click()");
    await sleep(80);
    await press('*');
    await press('2');
    await press('=');
    check('a sum on it comes out', /\d/.test(await text('.bench-side .readout')), await text('.bench-side .readout'));
    await press('Guardar en el bloc');
    check('and is kept in the notepad', (await count('.bench-note')) === 1);
    await press('En la lista');
    check('and put in the list', (await count('.bench-main tbody tr')) === 4);
    await picture('measures');

    // The marker, in its own layout (nest-check.mjs tries it in full): two garments of a size.
    await run("document.querySelectorAll('.layout-switch button')[3].click()");
    await sleep(150);
    await type('.nest-size .num', 2, 1);
    const save = async (format) => {
      await run("document.querySelector('.view-nest .ov-tr .icon-btn').click()");
      await press(format, '.menu');
    };
    await run("document.querySelector('.bottom .drape').click()");
    await until('nesting comes to an end', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')");
    check('two garments of a size are two pieces', /2\/2/.test(await text('.nest-tile')), await text('.nest-tile'));
    for (const format of ['PDF A4', 'SVG', 'DXF', 'PLT (HPGL)']) await save(format);
    await run("document.querySelectorAll('.layout-switch button')[1].click()");
    await sleep(150);
    await press('Materiales');
    await type('.bench-main .num', 10);
    check('the fabric costs what the marker takes', parseFloat(await text('.bench-main tbody td:nth-child(8)')) > 0, await text('.bench-main tbody td'));
    await picture('materials');
    await press('CSV');
    await press('Piezas');
    await run("document.querySelector('.bench-main tbody [aria-label=\"Guardar una versión\"]').click()");
    await sleep(100);
    await type('.bench-main tbody .num', 45);
    check('a version is kept and can be gone back to', (await run("return [...document.querySelectorAll('.bench-main tbody select')].at(-1).options.length")) === 2);
    await run("const s = [...document.querySelectorAll('.bench-main tbody select')].at(-1); s.selectedIndex = 1; s.dispatchEvent(new Event('change'))");
    await sleep(150);
    check('going back brings the grain it had', (await values('.bench-main tbody .num'))[0] === '0', (await values('.bench-main tbody .num')).join(' '));
    await picture('pieces');
    await sleep(800);
    const files = readdirSync(join(out, 'files')).filter((f) => !f.endsWith('.crdownload'));
    check('the marker and the tables are saved as files', ['pdf', 'svg', 'dxf', 'plt', 'csv'].every((e) => files.some((f) => f.endsWith(`.${e}`))), files.join(', '));
    const pdf = files.find((f) => f.endsWith('.pdf'));
    check('the PDF is one', pdf !== undefined && readFileSync(join(out, 'files', pdf)).subarray(0, 5).toString() === '%PDF-');

    // Files that come in, and the form that asks how to read them.
    const chooser = new Promise((done) => on('Page.fileChooserOpened', done));
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    const before = await count('.panel-left .list-row');
    await run("document.querySelector('.brand').click()");
    await press('Importar patrones (DXF, SVG, PLT, PDF, AI)…', '.menu');
    const { backendNodeId } = await chooser;
    await send('DOM.setFileInputFiles', { files: [join(out, 'files', files.find((f) => f.endsWith('.dxf')))], backendNodeId });
    await until('the form opens', "return document.querySelector('.form-window') !== null");
    check('it asks for the unit and what to swap', (await count('.form-window .field')) === 4, String(await count('.form-window .field')));
    await picture('import');
    await run("document.querySelector('.form-window button[type=submit]').click()");
    await until('the form closes', "return document.querySelector('.form-window') === null");
    check('the pieces of the marker come back as pieces', (await count('.panel-left .list-row')) === before + 2, `${before}, then ${await count('.panel-left .list-row')}`);
    check('nothing failed along the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/production-check/.`);
  if (problems.length > 0) {
    for (const p of problems) console.log(`  ${p}`);
    process.exit(1);
  }
}

await main();
