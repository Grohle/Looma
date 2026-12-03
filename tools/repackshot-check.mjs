// Opens a .repack file with Repackshot's own reader and says what is in it.
//
//   node tools/repackshot-check.mjs <checkout of Repackshot> <file.repack>
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const [source, file] = process.argv.slice(2).map((p) => resolve(p));
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const { runnerImport } = await import(pathToFileURL(createRequire(join(root, 'ui/package.json')).resolve('vite')).href);
const { module } = await runnerImport(join(source, 'src/io/project.ts'), { root, configFile: false, logLevel: 'error' });
const { state, warnings } = module.loadProject(readFileSync(file, 'utf8'));
for (const node of Object.values(state.scene.nodes)) {
  const worn = node.material ? state.materials[node.material] : null;
  console.log(`${node.kind.padEnd(6)} ${node.name.padEnd(24)} ${node.mesh ? `${node.mesh.triangles} triangles` : ''} ${worn ? `${worn.name} (${worn.family}${worn.params.weave ? ` ${worn.params.weave}` : ''})` : ''}`);
}
for (const r of state.doctor.results.filter((r) => r.status !== 'OK' && r.level !== 'OK')) console.log('doctor:', r.code ?? r.id, r.level ?? r.status ?? '');
console.log(`warnings: ${JSON.stringify(warnings)}`);
if (warnings.length > 0) process.exit(1);
