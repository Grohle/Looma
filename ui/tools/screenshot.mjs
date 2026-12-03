// Takes screenshots of the built interface with the Chrome that is installed, and nothing else:
// a tiny static server for `dist/`, then Chrome in headless mode against it.
//
//   node tools/screenshot.mjs [--out out/shot.png] [--size 1600x1000] [--query "block=t-shirt&drape=1"]
//
// The query string sets the scene up through the interface's own URL parameters:
// block=<t-shirt|skirt|dress|trousers>, drape=1, lang=<en|es>, theme=<dark|light>,
// layout=<both|table|room>, view=<front|back|left|right>, select=<pattern|fabric|seam>,
// tool=<select|edit|sew|...>, palette=1, catalog=1.

import { execFile } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, extname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const dist = join(ui, 'dist');

function option(name, fallback) {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
}

const out = resolve(option('out', join(ui, '..', 'out', 'screenshot.png')));
const [width, height] = option('size', '1600x1000').split('x').map(Number);
const query = option('query', 'block=t-shirt&drape=1');
// Time, as the page sees it, to let the cloth come to rest before the picture is taken.
const budget = Number(option('budget', query.includes('drape=1') ? '22000' : '4000'));

const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.png': 'image/png' };

export function serve(root) {
  return new Promise((done) => {
    const server = createServer((request, response) => {
      const path = decodeURIComponent(new URL(request.url ?? '/', 'http://x').pathname);
      const file = normalize(join(root, path === '/' ? 'index.html' : path));
      // Nothing outside the folder being served.
      if (!file.startsWith(root + sep) || !existsSync(file) || !statSync(file).isFile()) {
        response.writeHead(404).end('not found');
        return;
      }
      response.writeHead(200, { 'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream', 'Cache-Control': 'no-store' });
      response.end(readFileSync(file));
    });
    server.listen(0, '127.0.0.1', () => done(server));
  });
}

export function findChrome() {
  const candidates = [process.env.LOOMA_CHROME, '/usr/bin/google-chrome', '/usr/bin/google-chrome-stable', '/usr/bin/chromium', '/usr/bin/chromium-browser', '/usr/bin/microsoft-edge'];
  return candidates.find((c) => c && existsSync(c));
}

async function main() {
  if (!existsSync(join(dist, 'index.html'))) throw new Error('dist/ is missing: run "npm run build" first');
  const chrome = findChrome();
  if (!chrome) throw new Error('no Chrome or Chromium found; set LOOMA_CHROME to its path');
  const server = await serve(dist);
  const url = `http://127.0.0.1:${server.address().port}/?${query}`;
  mkdirSync(dirname(out), { recursive: true });
  const args = [
    '--headless=new',
    '--no-sandbox',
    '--hide-scrollbars',
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
    '--ignore-gpu-blocklist',
    '--force-device-scale-factor=1',
    `--window-size=${width},${height}`,
    `--virtual-time-budget=${budget}`,
    `--screenshot=${out}`,
    `--user-data-dir=${join(ui, '..', 'out', 'chrome-profile')}`,
    url,
  ];
  await new Promise((done, fail) => {
    execFile(chrome, args, { timeout: 180_000 }, (error, _stdout, stderr) => {
      if (error) fail(new Error(`${error.message}\n${stderr}`));
      else done(undefined);
    });
  });
  server.close();
  console.log(`${out}  (${url})`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
}
