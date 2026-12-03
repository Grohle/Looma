// Objects as hardware in a real browser, used as a person would: builds nothing (run "npm run build"
// first) and needs the Chrome that is installed.
//
//   node tools/wares-check.mjs
//
// On a t-shirt: trims from the library, what the cloth makes of them and the colour of each state, the
// article they share, copies plain and mirrored, all of them picked, grouped and sized together, hidden
// and shown, one tied to the shirt in the fitting room, the parts of a buckle named, and a sleeve made a
// rigid trim. Pictures are left in out/wares-check/.

import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect, sleep } from './browser.mjs';
import { findChrome, serve } from './screenshot.mjs';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(ui, '..', 'out', 'wares-check');
const PORT = 9900 + (process.pid % 500);
let passed = 0;
const problems = [];
function check(what, ok, detail = '') {
  if (ok) passed += 1;
  else problems.push(what);
  console.log(`${ok ? 'ok ' : 'NO '} ${what}${ok || detail === '' ? '' : `: ${detail}`}`);
}

async function main() {
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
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
    const errors = [];
    on('Page.javascriptDialogOpening', () => void send('Page.handleJavaScriptDialog', { accept: true }).catch(() => undefined));
    on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails.exception?.description ?? e.exceptionDetails.text));
    await send('Page.enable');
    await send('Runtime.enable');
    await send('Emulation.setDeviceMetricsOverride', { width: 1600, height: 1000, deviceScaleFactor: 1, mobile: false });
    const picture = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    const open = async (query) => {
      await send('Page.navigate', { url: `${base}?${query}` });
      await sleep(200);
      await until('the interface starts', "return document.querySelector('#app')?.dataset.ready === '1'");
      await sleep(300);
    };
    const mouse = (type, x, y) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
    const click = async ([x, y]) => {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      await mouse('mousePressed', x, y);
      await mouse('mouseReleased', x, y);
      await sleep(80);
    };
    /** Clicks the nth row of the list; with `shift` as a person adding to a pick. */
    const pickRow = async (n, shift = false) => {
      await run(`document.querySelectorAll('.panel-left .list-row')[${n}].dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: ${shift} }))`);
      await sleep(120);
    };
    const key = async (k, code = k) => {
      await run('document.activeElement?.blur()');
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, ...(k.length === 1 ? { text: k } : {}) });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code });
      await sleep(60);
    };
    const box = (selector) => run(`const r = document.querySelector('${selector}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height];`);
    /** Clicks the element of `selector` whose text, or label, is `text`; with `shift` as a person adding to a pick. */
    const press = async (selector, text, shift = false) => {
      const done = await run(
        `const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((x) => x.textContent.trim() === ${JSON.stringify(text)} || x.getAttribute('aria-label') === ${JSON.stringify(text)});
         e?.dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: ${shift} })); return !!e;`,
      );
      if (!done) throw new Error(`there is no "${text}" in ${selector}: ${await run(`return [...document.querySelectorAll(${JSON.stringify(selector)})].map((e) => e.textContent || e.getAttribute('aria-label')).join(' | ')`)}`);
      await sleep(120);
    };
    const rows = () => run("return [...document.querySelectorAll('.panel-left .list-row')].map((e) => e.textContent)");
    const heading = () => run("return document.querySelector('.panel-right .panel-title, .panel-right h2')?.textContent ?? ''");
    const inspector = () => run("return document.querySelector('.panel-right .panel-body').innerText");
    const fieldOf = (label) => `[...document.querySelectorAll('.panel-right .field')].find((e) => e.querySelector('.field-label').textContent === ${JSON.stringify(label)})`;
    const value = (label) => run(`const f = ${fieldOf(label)}; return f?.querySelector('input, select')?.value ?? f?.querySelector('[aria-checked]')?.getAttribute('aria-checked') ?? f?.querySelector('[aria-pressed="true"]')?.textContent;`);
    const type = async (label, text) => {
      const ok = await run(`const i = ${fieldOf(label)}?.querySelector('input'); if (!i) return false; i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event('change')); return true;`);
      if (!ok) throw new Error(`no field ${label}`);
      await sleep(120);
    };
    const flip = async (label) => {
      await run(`${fieldOf(label)}.querySelector('[role=switch]').click()`);
      await sleep(120);
    };
    const roomPixels = () => run("return [...document.querySelectorAll('canvas')].find((c) => c.closest('.view-room'))?.toDataURL() ?? ''");

    await open('block=t-shirt&lang=en&theme=dark&layout=both');
    await press('.panel-left .tab', 'Objects0');
    const chips = await run("return [...document.querySelectorAll('.ware-library .chip')].map((e) => e.textContent)");
    check('ten trims are ready to add', chips.length === 10 && chips.includes('Buckle') && chips.includes('D-ring'), chips.join(', '));
    await press('.ware-library .chip', 'Bead');
    check('a click adds one and picks it', (await rows()).length === 1 && (await heading()) === 'Bead', `${(await rows()).join(' | ')} ${await heading()}`);
    check('it comes in active', (await run("return document.querySelector('.ware-motion [aria-pressed=true]')?.textContent")) === 'Active', await run("return document.querySelector('.ware-motion [aria-pressed=true]')?.textContent"));
    await picture('bead');

    // What the cloth makes of it, and the colour that says so.
    await press('.panel-right .seg button', 'Frozen');
    check('frozen, and the list says so', /Frozen/.test((await rows())[0]), (await rows())[0]);
    await type('Gap kept', '3');
    check('the gap kept is set', Number(await value('Gap kept')) === 3, await value('Gap kept'));
    const plain = await roomPixels();
    await flip('Colour of each state');
    await sleep(300);
    check('the colour of each state shows in the room', (await roomPixels()) !== plain);
    await picture('state-colours');
    await flip('Colour of each state');
    await press('.panel-right .seg button', 'Active');

    // Its article: weight and size, in proportion.
    await type('Weight', '5.5');
    check('the weight is set', Number(await value('Weight')) === 5.5, await value('Weight'));
    await type('Width', '200');
    check('a size in proportion takes the others along', Number(await value('Height')) === 200 && Number(await value('Depth')) === 200, `${await value('Height')} ${await value('Depth')}`);
    await type('Item number', 'BD-12');
    await type('Supplier', 'Haberdashery');

    // Copies: one of the same article, one a new article in a mirror.
    await press('.panel-right button', 'Copy');
    check('a copy is the same article', (await rows()).length === 2 && /2 objects are this article/.test(await inspector()) && Number(await value('Weight')) === 5.5, (await inspector()).slice(0, 200));
    await press('.panel-right button', 'Mirrored copy, new article');
    check('a mirrored copy of a new article is its own', (await rows()).length === 3 && !/are this article/.test(await inspector()), (await inspector()).slice(0, 200));

    // All of them at once: picked, grouped, sized, ungrouped.
    await press('.panel-left .icon-btn', 'Select all objects');
    check('select all picks every object', (await heading()) === '3 objects' && (await run("return document.querySelectorAll('.panel-left .list-row.selected').length")) === 3, await heading());
    await press('.panel-right button', 'Group');
    check('they are grouped', /Ungroup/.test(await inspector()));
    await press('.panel-right button', '200 %');
    await pickRow(0);
    check('one of a group says so', /In a group of 3/.test(await inspector()), (await inspector()).slice(-300));
    await press('.panel-right button', 'Ungroup');
    check('and they are ungrouped', !/In a group/.test(await inspector()));
    // Picking with Shift adds one more.
    await pickRow(1, true);
    check('Shift and click picks two', (await heading()) === '2 objects', await heading());

    // Hidden, and shown again.
    await pickRow(0);
    await flip('Hidden');
    check('a hidden object is marked in the list', /Hidden/.test((await rows())[0]), (await rows())[0]);
    await press('.panel-left .icon-btn', 'Show all');
    check('show all brings it back', !/Hidden/.test((await rows()).join(' ')));

    // Tied to the shirt in the fitting room: first a point of the bead, then one of the shirt.
    await pickRow(0);
    await press('.panel-right button', 'Tie to the cloth');
    check('the tie tool asks for a point of the object', /Click a point of the object/.test(await inspector()));
    const [rx, ry, rw, rh] = await box('.view-room');
    // Searched for over the chest, where the library puts what it adds.
    let got = null;
    for (let v = 0.3; v < 0.5 && !got; v += 0.01) {
      for (let u = 0.4; u < 0.56 && !got; u += 0.008) {
        await click([rx + rw * u, ry + rh * v]);
        if (/Now click the point of the garment/.test(await inspector())) got = [u, v];
      }
    }
    check('a click on the object takes its point', !!got);
    let tied = false;
    for (let v = (got?.[1] ?? 0.4) + 0.04; v < 0.6 && !tied; v += 0.02) {
      await click([rx + rw * ((got?.[0] ?? 0.45) + 0.03), ry + rh * v]);
      tied = /Thread to/.test(await inspector());
    }
    check('a click on the shirt ties it there', tied, (await inspector()).slice(-300));
    await sleep(200);
    const drawn = await run("return document.querySelectorAll('path.ware-thread').length");
    check('the thread is drawn in the room', drawn === 1, drawn);
    // Draped, with the colour of each state, nothing picked, seen closer.
    await flip('Colour of each state');
    await key('Escape');
    check('nothing is picked', (await heading()) === 'Garment', await heading());
    for (let i = 0; i < 6; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: rx + rw * got[0], y: ry + rh * got[1], deltaX: 0, deltaY: -120 });
    await key(' ', 'Space');
    await sleep(3000);
    await key(' ', 'Space');
    await sleep(300);
    check('the thread follows as it hangs', (await run("return document.querySelectorAll('path.ware-thread').length")) === 1);
    await picture('tied');
    await pickRow(0);
    await flip('Colour of each state');
    await press('.panel-right button', 'Cut');
    check('the thread is cut', !/Thread to/.test(await inspector()));

    // The parts of a buckle's model, named.
    await press('.ware-library .chip', 'Buckle');
    check('a buckle has three parts to name', /Part 3/.test(await inspector()) && !/Part 4/.test(await inspector()));
    await type('Part 3', 'Tongue');
    check('a part is named', (await value('Part 3')) === 'Tongue', await value('Part 3'));
    await picture('buckle');

    // A sleeve made a rigid trim.
    await press('.panel-left .tab', 'Pieces4');
    await press('.panel-left .list-row', (await rows()).find((r) => /sleeve/i.test(r)));
    await press('.panel-right button', 'Make a rigid trim of it');
    const now = await run("return [...document.querySelectorAll('.tab .count')].map((e) => e.textContent)");
    check('the sleeve leaves the pieces and comes back as an object', now[0] === '3' && /sleeve/i.test(await heading()), `${now} ${await heading()}`);
    await picture('rigid-sleeve');

    // Every trim of the library side by side, seen close.
    await open('lang=en&theme=light&layout=room');
    await press('.panel-left .tab', 'Objects0');
    const names = await run("return [...document.querySelectorAll('.ware-library .chip')].map((e) => e.textContent)");
    for (const [i, name] of names.entries()) {
      await press('.ware-library .chip', name);
      await type('X', String((i % 5) * 5 - 3));
      await type('Height above the floor', String(i < 5 ? 100 : 92));
      await type('Z', '30');
    }
    await key('Escape');
    const [lx, ly, lw, lh] = await box('.view-room');
    for (let i = 0; i < 10; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: lx + lw * 0.5, y: ly + lh * 0.5, deltaX: 0, deltaY: -120 });
    await sleep(400);
    check('every trim of the library is in the room', (await rows()).length === 10, (await rows()).length);
    await picture('library');

    // In Spanish.
    await open('block=t-shirt&lang=es&theme=light&layout=both');
    await run("[...document.querySelectorAll('.panel-left .tab')].find((e) => e.textContent.startsWith('Objetos')).click()");
    await sleep(120);
    check('the library speaks Spanish', /Avíos listos para añadir/.test(await run("return document.querySelector('.panel-left').innerText")));
    await press('.ware-library .chip', 'Hebilla');
    check('and so does what the cloth makes of it', /Para la tela/i.test(await inspector()) && /Congelado/.test(await inspector()));
    const cut = await run("return [...document.querySelectorAll('.ware-motion button')].filter((b) => b.scrollWidth > b.clientWidth + 1).map((b) => b.textContent)");
    check('the three states fit in Spanish', cut.length === 0, cut.join(', '));
    await picture('spanish');
    check('nothing went wrong on the way', errors.length === 0, errors.join(' | '));
  } finally {
    chrome.kill();
    server.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
  console.log(`\n${passed} checks passed, ${problems.length} failed. Pictures in out/wares-check/.`);
  if (problems.length > 0) process.exit(1);
}

await main();
