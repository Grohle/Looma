// Builds the engine as WebAssembly and puts it where the interface loads it from.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ui = join(dirname(fileURLToPath(import.meta.url)), '..');
const engine = join(ui, '..', 'engine');
execFileSync('cargo', ['build', '--release', '-p', 'cc-wasm', '--target', 'wasm32-unknown-unknown'], {
  cwd: engine,
  stdio: 'inherit',
});
const built = join(engine, 'target', 'wasm32-unknown-unknown', 'release', 'cc_wasm.wasm');
const out = join(ui, 'public', 'engine', 'looma.wasm');
mkdirSync(dirname(out), { recursive: true });
copyFileSync(built, out);
console.log(`engine: ${out} (${Math.round(statSync(out).size / 1024)} KiB)`);
