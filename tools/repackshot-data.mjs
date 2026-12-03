// Writes what Looma keeps of Repackshot as data, by running Repackshot's own code from a checkout:
//
//   engine/crates/cc-engine/data/repackshot-materials.json   the soft materials of its catalogue
//       (textiles, leather, rubber, silicone...), each with the fabric it moves like. Colours are
//       linear RGB, as there.
//   engine/crates/cc-engine/data/repackshot-project.json     an empty project with the studio built
//       for something the size of a person, and a material of each family Looma writes: what
//       export.repackshot fills in.
//
//   node tools/repackshot-data.mjs <checkout of Repackshot>
//
// Run it after tools/sync-repackshot.py. It loads TypeScript with the Vite of ui/node_modules.
import { writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const source = resolve(process.argv[2] ?? '');
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const { runnerImport } = await import(pathToFileURL(createRequire(join(root, 'ui/package.json')).resolve('vite')).href);
const load = async (file) => (await runnerImport(join(source, 'src', file), { root, configFile: false, logLevel: 'error' })).module;
const data = (name, value) => {
  writeFileSync(join(root, 'engine/crates/cc-engine/data', name), `${JSON.stringify(value, null, 1)}\n`);
};

const { MATERIAL_PRESETS } = await load('data/materials.ts');
const { FABRIC_PRESETS, SOFT_MATERIALS, DEFAULT_FABRIC } = await load('data/fabrics.ts');
const materials = [];
for (const m of MATERIAL_PRESETS) {
  const soft = SOFT_MATERIALS[m.key] ?? (m.category === 'FABRIC' ? { fabric: DEFAULT_FABRIC } : null);
  if (!soft) continue;
  const p = m.params;
  const color = p.threadColor1 ?? p.baseColor;
  materials.push({
    key: m.key,
    family: m.family,
    category: m.category,
    label: m.label,
    fabric: soft.fabric,
    weightGsm: soft.weightGsm ?? null,
    stiffness: soft.stiffness ?? 1,
    color: color.slice(0, 3),
    weftColor: (p.threadColor2 ?? color).slice(0, 3),
    weave: m.family === 'FABRIC' ? p.weave : 'SMOOTH',
    threadCount: p.threadCount ?? 1,
    weaveDepth: p.weaveDepth ?? 0,
    fuzz: p.fuzz ?? 0,
    roughness: p.roughness ?? 0.5,
  });
}
if (materials.length < 10) throw new Error(`only ${materials.length} soft materials found: the catalogue changed`);
data('repackshot-materials.json', { fabrics: FABRIC_PRESETS, materials });

// The state after a model 1.7 m tall came in and the studio was built round it.
const TALL = 1700;
const { createInitialState, reduce } = await load('core/store.ts');
const { instanceFromPreset, plainInstance } = await load('core/materials.ts');
const still = { position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1] };
const node = (extra) => ({ name: 'x', children: [], transform: still, visible: true, locked: false, ...extra });
const bounds = { min: [-450, -200, 0], max: [450, 200, TALL] };
const payload = {
  nodes: {
    a: node({ id: 'a', kind: 'MODEL', parent: null, children: ['b'] }),
    b: node({ id: 'b', kind: 'PART', parent: 'a', mesh: { id: 'x', vertices: 3, triangles: 1, bounds }, material: null, smooth: true }),
  },
  roots: ['a'],
  materials: {},
};
let state = reduce(createInitialState(), { type: 'scene/addModel', payload, replace: true });
const { buildStudio } = await load('core/lighting.ts');
state = buildStudio(state);
state = { ...state, scene: { ...state.scene, nodes: {}, roots: [] }, materials: {}, doctor: { results: [], stamp: 0 }, selection: { level: 'PART', ids: [] } };
const fabric = { ...instanceFromPreset('m', 'COTTON', TALL), name: 'x', preset: null, origin: null };
const plain = { ...plainInstance('m', 'x', {}), bevelRadiusMm: 0 };
data('repackshot-project.json', { state, fabric: { ...fabric, bevelRadiusMm: 0 }, plain });
console.log(`${materials.length} soft materials, ${FABRIC_PRESETS.length} fabrics, a project of Repackshot ${state.meta.version}`);
