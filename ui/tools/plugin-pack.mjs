// Packs a plugin's folder (docs/PLUGINS.md).
//
//   node ui/tools/plugin-pack.mjs <folder> <out.loomaplugin>              the open package
//   node ui/tools/plugin-pack.mjs <folder> <out.rpk> --new-key            Repackshot's encrypted one; prints its key
//   node ui/tools/plugin-pack.mjs <folder> <out.rpk> --key-file <path>    the same, with a key you have
//
// Every file of the folder goes in, hidden ones left out. What is written is opened again the way
// the application would, so a package this makes is one Looma accepts. It uses the application's own
// code, read through Vite (a development dependency): run `npm ci` in ui/ first.

import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runnerImport } from 'vite';

const ui = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const load = async (file) => (await runnerImport(join(ui, 'src/plugins', file), { root: ui, configFile: false, logLevel: 'error' })).module;

function listFiles(dir) {
  const out = [];
  const walk = (d) => {
    for (const name of readdirSync(d)) {
      if (name.startsWith('.')) continue;
      const full = join(d, name);
      if (statSync(full).isDirectory()) walk(full);
      else out.push(relative(dir, full).split(sep).join('/'));
    }
  };
  walk(dir);
  return out.sort();
}

async function main() {
  const [folder, out, flag, keyFile] = process.argv.slice(2);
  const encrypted = out?.endsWith('.rpk');
  const keyed = flag === '--new-key' || (flag === '--key-file' && keyFile);
  if (!folder || !out || !(encrypted ? keyed : out.endsWith('.loomaplugin') && !flag)) {
    console.error('usage: node ui/tools/plugin-pack.mjs <folder> <out.loomaplugin>\n       node ui/tools/plugin-pack.mjs <folder> <out.rpk> (--new-key | --key-file <path>)');
    process.exit(2);
  }
  const [rpk, bundle, pkg] = [await load('rpk.ts'), await load('bundle.ts'), await load('package.ts')];
  const root = resolve(folder);
  const files = listFiles(root).map((name) => ({ name, bytes: new Uint8Array(readFileSync(join(root, name))) }));
  const open = new TextEncoder().encode(bundle.writeBundle(files));
  const { manifest } = await pkg.openPackage(open, null);
  let bytes = open;
  let key = null;
  if (encrypted) {
    key = flag === '--new-key' ? rpk.newKey() : readFileSync(keyFile, 'utf8').trim();
    bytes = await rpk.packRpk({ id: manifest.id, version: manifest.version, abi: manifest.abi }, files, rpk.parseKey(key));
    await pkg.openPackage(bytes, key);
  }
  writeFileSync(out, bytes);
  console.log(`${manifest.id} ${manifest.version}: ${files.length} files, ${bytes.length} bytes -> ${out}`);
  console.log(`sha256 ${await rpk.sha256Hex(bytes)}`);
  if (flag === '--new-key') console.log(`key    ${key}  (written nowhere else: keep it)`);
}

main().catch((error) => {
  console.error(`plugin-pack: ${error instanceof Error ? error.message : String(error)}`);
  process.exit(1);
});
