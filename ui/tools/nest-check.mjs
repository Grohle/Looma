// Nesting in a real browser, used as a person would. Like ui-check.mjs it builds nothing
// (run "npm run build" first) and needs the Chrome that is installed.
//
//   node tools/nest-check.mjs
//
// Pictures are left in out/nest-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'nest-check');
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
    const press = async (text, inside = '.app') => {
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

    const LOOK = `
      const bad = [];
      const shown = (e) => e.offsetParent !== null && e.getClientRects().length > 0;
      for (const e of document.querySelectorAll('.panel-nest button, .panel-nest .nest-tile *, .panel-nest .row-name, .panel-right .field-label, .panel-right button, .bottom button, .header button, .view-nest button')) {
        if (!shown(e)) continue;
        const s = getComputedStyle(e);
        if (e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis' && s.display !== 'inline') bad.push('cut: ' + e.className + ' ' + e.textContent.slice(0, 30));
        const r = e.getBoundingClientRect();
        if (r.right > innerWidth + 1 || r.left < -1) bad.push('outside: ' + e.textContent.slice(0, 30));
      }
      const bars = [...document.querySelectorAll('.view-nest > .ov')].filter(shown).map((e) => e.getBoundingClientRect());
      bars.forEach((p, i) => bars.slice(i + 1).forEach((q) => { if (Math.min(p.right, q.right) - Math.max(p.left, q.left) > 1 && Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) > 1) bad.push('one bar over the other'); }));
      return bad;`;
    for (const lang of ['es', 'en']) {
      for (const [width, height] of [[1920, 1080], [1440, 900], [1180, 800], [760, 900], [390, 800]]) {
        await size(width, height);
        await open(`block=t-shirt&lang=${lang}&theme=dark&layout=nest`);
        const bad = await run(LOOK);
        check(`${lang} ${width} x ${height}: nothing cut nor covered`, bad.length === 0, bad.join(' | '));
        if (lang === 'es') await picture(`${width}`);
      }
    }
    await size(1600, 1000);
    await open('block=t-shirt&lang=es&theme=dark&layout=both');
    await run('document.activeElement?.blur()');
    await key('n', 'KeyN');
    check('N opens nesting, its panel to the left of the pattern table', (await run("return document.querySelector('.view-nest').getBoundingClientRect().right <= document.querySelector('.view-table').getBoundingClientRect().left + 1 && document.querySelector('.panel-nest').offsetParent !== null")) === true);
    const tiles = () => text('.nest-tile strong');
    check('everything is pending', /0\/4/.test(await tiles()), await tiles());
    await picture('pending');
    await type('.nest-size .num', 3);
    check('three garments are twelve pieces', /0\/12/.test(await tiles()), await tiles());
    await run('document.activeElement?.blur()');
    await key(' ', 'Space');
    await sleep(400);
    await picture('improving');
    await until('it stops by itself', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')", 120000);
    check('all are laid', /12\/12/.test(await tiles()), await tiles());
    const used = async () => parseFloat((await tiles()).split(' | ')[1]);
    check('and none lies on another', (await count('.nest-result .warn')) === 0, await text('.nest-result .warn'));
    check('most of the fabric is used', (await used()) > 60, String(await used()));
    await picture('nested');
    check('nothing is cut with all laid', (await run(LOOK)).length === 0, (await run(LOOK)).join(' | '));

    // A piece picked on the fabric: turned, fixed, taken off and laid again.
    const [nx, ny, nw, nh] = await box('.view-nest .view-canvas');
    await key('f', 'KeyF');
    const rowsText = () => text('.nest-count');
    let found = null;
    for (const [u, v] of [[0.5, 0.2], [0.35, 0.3], [0.5, 0.35], [0.65, 0.3], [0.4, 0.5]]) {
      await click([nx + nw * u, ny + nh * v]);
      found = await run("return document.querySelector('.view-nest .nest-bar .icon-btn').disabled ? null : document.querySelector('.panel-right .panel-title').textContent");
      if (found) break;
    }
    check('a click picks a piece, and the inspector is about it', Boolean(found), String(found));
    await picture('picked');
    await key('l', 'KeyL');
    check('L fixes it', (await run("return document.querySelectorAll('.nest-bar .icon-btn')[1].getAttribute('aria-pressed')")) === 'true');
    await key('l', 'KeyL');
    await key('Delete');
    check('Delete takes it off: it is pending again', /11\/12/.test(await tiles()), await tiles());
    await run("document.querySelectorAll('.nest-filter button')[1].click()");
    await sleep(80);
    check('the list shows only what is pending', (await count('.nest-row')) === 1, String(await count('.nest-row')));
    await run("document.querySelector('.nest-row .icon-btn').click()");
    await sleep(300);
    check('one click lays it where it fits', /12\/12/.test(await tiles()), await tiles());
    check('and the list says there is nothing left', /Todo colocado/.test(await text('.nest-none')), await text('.nest-none'));
    await run("document.querySelectorAll('.nest-filter button')[0].click()");

    // Direction and design: of the fabric, and of one piece.
    await key('Escape');
    await run("document.querySelector('.nest-fabrics .list-row').click()");
    await sleep(80);
    await run("[...document.querySelectorAll('.panel-right .seg-pictures button')].find((b) => b.title === 'Un sentido').click()");
    await sleep(80);
    const ofField = (name) => run(`const f = [...document.querySelectorAll('.panel-right .field')].find((x) => x.textContent.startsWith(${JSON.stringify(name)})); const i = f.querySelector('input'); i.focus(); i.value = '8'; i.dispatchEvent(new Event('change', { bubbles: true })); i.blur();`);
    await ofField('Repite a lo largo');
    await sleep(150);
    await run("document.querySelector('.nest-row').click()");
    await sleep(80);
    check('a piece can match the design', (await run("return [...document.querySelectorAll('.panel-right .seg-pictures')][1].querySelector('button').disabled")) === false);
    await run("[...document.querySelectorAll('.panel-right .seg-pictures button')].find((b) => b.title === 'A lo largo').click()");
    await sleep(80);
    await run("[...document.querySelectorAll('.nest-row')][2].click()");
    await sleep(80);
    await run("[...document.querySelectorAll('.panel-right .seg-pictures button')].find((b) => b.title === 'Al bies').click()");
    await sleep(80);
    await run("document.activeElement?.blur()");
    await key(' ', 'Space');
    await until('it stops by itself', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')", 120000);
    check('nor with rules of their own', (await count('.nest-result .warn')) === 0, await text('.nest-result .warn'));
    check('with their rules, all are laid too', /12\/12/.test(await tiles()), await tiles());
    await picture('rules');
    for (let i = 0; i < 1; i++) await key('z', 'KeyZ', { modifiers: 2 });
    await sleep(200);
    check('one undo takes the whole nest back', /12\/12/.test(await tiles()), await tiles());
    for (const format of ['DXF', 'DWG', 'PDF A0', 'PDF, una página']) {
      await run("document.querySelector('.view-nest .ov-tr .icon-btn').click()");
      await press(format, '.menu');
    }
    await sleep(800);
    const files = readdirSync(join(out, 'files'));
    check('the marker is saved', ['.dxf', '.dwg'].every((e) => files.some((f) => f.endsWith(e))) && files.some((f) => f.endsWith('.pdf')), files.join(', '));
    await press('Vaciar');
    check('clearing takes all of them off', /0\/12/.test(await tiles()), await tiles());

    // Rolls: another one, its size typed and dragged, and pieces that go on to it.
    const tab = async (n) => {
      await run(`document.querySelectorAll('.panel-nest .tab')[${n}].click()`);
      await sleep(100);
    };
    const card = (n, selector) => run(`const c = document.querySelectorAll('.nest-card')[${n}]; return c?.querySelector('${selector}')?.value ?? c?.textContent ?? null`);
    await run("document.querySelector('.nest-fabrics .list-row').click()");
    await run("[...document.querySelectorAll('.panel-right .seg-pictures button')].find((b) => b.title === 'Dos sentidos').click()");
    await tab(1);
    check('the roll of the fabric is there', (await count('.nest-card')) === 1, String(await count('.nest-card')));
    await type('.nest-card .num', 100, 1);
    check('its length is what there is', /1\.00|100/.test(await card(0, '.num-wrap + .num-wrap .num') ?? '') || (await values('.nest-card .num'))[1] === '100.0', (await values('.nest-card .num')).join(' '));
    await press('Añadir rollo');
    await type('.nest-card .text-input:not(.num)', 'Segundo rollo');
    check('a second roll has a name and a size of its own', (await count('.nest-card')) === 2 && (await values('.nest-card .text-input:not(.num)'))[0] === 'Segundo rollo', (await values('.nest-card .text-input')).join(' | '));
    await run('document.activeElement?.blur()');
    await key(' ', 'Space');
    await until('it stops by itself', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')", 120000);
    check('pieces are laid on both rolls', parseInt((await tiles()).split(' | ')[2], 10) >= 10, await tiles());
    await key('f', 'KeyF');
    await picture('rolls');
    await tab(1);
    await type('.nest-card .num', 0, 1);
    await run("document.querySelectorAll('.nest-card .icon-btn')[0].click()");
    await sleep(150);
    check('the second roll goes, and its pieces are pending', (await count('.nest-card')) === 1 && !/12\/12/.test(await tiles()), await tiles());

    // The fabric doubled: fronts and backs on the fold, the sleeves out of one cut.
    await run("document.querySelectorAll('.nest-filter button')[1].click()");
    await sleep(150);
    await tab(0);
    for (const n of [0, 1]) {
      await run(`document.querySelectorAll('.nest-row')[${n}].click()`);
      await sleep(80);
      await run("[...document.querySelectorAll('.panel-right .seg-pictures button')].find((b) => b.title === 'Centro').click()");
      await sleep(120);
    }
    await run("document.querySelectorAll('.nest-row')[2].click()");
    await sleep(80);
    await run("[...document.querySelectorAll('.panel-right .seg-pictures button')].find((b) => b.title === 'Como el tejido').click()");
    await sleep(120);
    const rowTexts = await text('.nest-row');
    check('front and back are cut on the fold', (rowTexts.match(/A lomo/g) ?? []).length === 2, rowTexts);
    check('one sleeve comes with the other', /Sale con/.test(rowTexts), rowTexts);
    await run('document.activeElement?.blur()');
    await key(' ', 'Space');
    await until('it stops by itself', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')", 120000);
    const doubled = await tiles();
    check('three garments take nine cuts of doubled fabric', /9\/9/.test(doubled), doubled);
    await key('Escape');
    await key('f', 'KeyF');
    await picture('fold');

    // Both selvedges to the middle: a fold at either side.
    await run("document.querySelector('.nest-fabrics .list-row').click()");
    await tab(1);
    await run("document.querySelectorAll('.nest-filter button')[2].click()");
    await sleep(150);
    await tab(0);
    await run('document.activeElement?.blur()');
    await key(' ', 'Space');
    await until('it stops by itself', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')", 120000);
    const both = await tiles();
    check('with two folds the nine cuts are laid too', /9\/9/.test(both), both);
    await key('Escape');
    await key('f', 'KeyF');
    await picture('fold-both');

    // Open again, with a fold drawn where a click puts it: the halves are cut on it.
    await run("document.querySelector('.nest-fabrics .list-row').click()");
    await tab(1);
    await run("document.querySelectorAll('.nest-filter button')[0].click()");
    await sleep(150);
    await tab(0);
    await run("[...document.querySelectorAll('.nest-bar button')].find((b) => b.title.startsWith('Línea de lomo')).click()");
    await sleep(100);
    check('lines are drawn straight unless asked', (await count('.nest-bar button[aria-pressed="true"][title^="Ortogonal"]')) === 1);
    const [cx, cy, cw, ch] = await box('.view-nest .view-canvas');
    await click([cx + cw / 2, cy + ch / 2]);
    await sleep(150);
    check('the fold drawn is picked, with where it is', /Desde el borde/.test(await text('.panel-right')), await text('.panel-right .section-head'));
    await key('Escape');
    check('Escape lets it go', !/Desde el borde/.test(await text('.panel-right')));
    await click([cx + cw / 2, cy + ch / 2]);
    check('a click on it picks it again', /Desde el borde/.test(await text('.panel-right')), await text('.panel-right .section-head'));
    await key('Escape');
    await run('document.activeElement?.blur()');
    await key(' ', 'Space');
    await until('it stops by itself', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')", 120000);
    const onLine = await tiles();
    check('on open fabric with a fold the twelve pieces are laid', /12\/12/.test(onLine), onLine);
    check('front and back go on the fold drawn', ((await text('.nest-row')).match(/A lomo/g) ?? []).length === 2, await text('.nest-row'));
    await key('f', 'KeyF');
    await picture('fold-line');
    // Cleared, picked on the fabric and taken away.
    await press('Vaciar');
    await click([cx + cw / 2, cy + ch / 2]);
    const picked = /Desde el borde/.test(await text('.panel-right'));
    if (picked) await key('Delete');
    await sleep(100);
    check('a fold is picked on the fabric and goes', picked && !/A lomo/.test(await text('.nest-row')), await text('.panel-right .section-head'));

    // Remnants: found, limited, a part erased, named, some kept.
    await run("document.querySelector('.nest-fabrics .list-row').click()");
    await tab(1);
    await run("document.querySelectorAll('.nest-filter button')[0].click()");
    await sleep(100);
    await type('.nest-card .num', 400, 1);
    await tab(0);
    await type('.nest-size .num', 1);
    await run('document.activeElement?.blur()');
    await key(' ', 'Space');
    await until('it stops by itself', "return document.querySelector('.bottom .drape').textContent.startsWith('Anidar')", 120000);
    await tab(2);
    await press('Generar retales');
    const found0 = await count('.nest-card');
    check('what is left is found and ticked', found0 >= 1 && (await count('.nest-card input:checked')) === found0, String(found0));
    await key('f', 'KeyF');
    await picture('remnants');
    const [vx, vy, vw, vh] = await box('.view-nest .view-canvas');
    await run("document.querySelector('.nest-bar [aria-label^=\"Límite\"]').click()");
    await sleep(80);
    const tall = vh > vw;
    await drag(tall ? [vx + vw * 0.2, vy + vh * 0.72] : [vx + vw * 0.72, vy + vh * 0.2], tall ? [vx + vw * 0.8, vy + vh * 0.72] : [vx + vw * 0.72, vy + vh * 0.8]);
    const split = await count('.nest-card');
    check('a limit drawn across it makes two of one', split === found0 + 1, `${found0}, then ${split}`);
    await run("document.querySelector('.nest-bar [aria-label^=\"Borrar\"]').click()");
    await sleep(80);
    const dims = () => text('.nest-card .nest-dims');
    const before = await run("return localStorage.length + [...document.querySelectorAll('.nest-card path')].map((p) => p.getAttribute('d')).join()");
    await drag(tall ? [vx + vw * 0.75, vy + vh * 0.8] : [vx + vw * 0.8, vy + vh * 0.75], tall ? [vx + vw * 0.95, vy + vh * 0.97] : [vx + vw * 0.97, vy + vh * 0.95]);
    check('a part of it is erased', before !== (await run("return localStorage.length + [...document.querySelectorAll('.nest-card path')].map((p) => p.getAttribute('d')).join()")), await dims());
    await key('Escape');
    await type('.nest-card .text-input', 'Retal azul');
    for (let n = 1; n < split; n++) {
      await run(`const c = document.querySelectorAll('.nest-card input[type=checkbox]')[${n}]; if (c?.checked) c.click();`);
      await sleep(60);
    }
    await picture('remnants-cut');
    await press('Guardar 1');
    check('only the ticked one is kept', (await count('.nest-card')) === split - 1, String(await count('.nest-card')));
    await tab(1);
    check('it is a roll of this fabric now, and among the kept ones', (await values('.nest-card .text-input:not(.num)')).includes('Retal azul') && /Retal azul/.test(await text('.nest-card .row-name')), `${(await values('.nest-card .text-input')).join(' | ')} ; ${await text('.nest-card .row-name')}`);
    await picture('kept');
    await open('block=t-shirt&lang=es&theme=dark&layout=nest');
    await tab(1);
    check('another garment finds it', /Retal azul/.test(await text('.nest-card .row-name')), await text('.nest-card .row-name'));
    await run("[...document.querySelectorAll('.nest-card')].at(-1).querySelector('.icon-btn').click()");
    await sleep(150);
    check('and can use it up', (await values('.nest-card .text-input:not(.num)')).includes('Retal azul'), (await values('.nest-card .text-input')).join(' | '));
    check('nothing is cut in the new tabs', (await run(LOOK)).length === 0, (await run(LOOK)).join(' | '));
    await run("localStorage.removeItem('looma-stock')");
    // The options of before, behind "Más opciones".
    await run("document.querySelector('.nest-more summary').click()");
    await sleep(100);
    const options = await text('.nest-more .field-label');
    check('none of the earlier options is lost', ['Margen izquierdo', 'Margen superior', 'Largo máximo', 'Estimación rápida', 'Notas', 'Talla a talla', 'Línea de costura'].every((o) => options.includes(o)), options);
    check('nothing failed along the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/nest-check/.`);
  if (problems.length > 0) {
    for (const p of problems) console.log(`  ${p}`);
    process.exit(1);
  }
}

await main();
