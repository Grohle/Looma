// Plugins: the two kinds of package, hostile ones included; the manager; garment actions run by the
// real engine; and Repackshot's image ABI, spoken to a package that Repackshot's own tool packed.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { type CommandSpec, Engine } from '../src/engine';
import { readBundle, writeBundle } from '../src/plugins/bundle';
import { forbidden, LIMITS, type RunLimits } from '../src/plugins/garment';
import { PluginManager } from '../src/plugins/manager';
import { checkArguments, controlsFor, type GarmentManifest, type ImageManifest, parseManifest } from '../src/plugins/manifest';
import { MAX_PACKAGE_BYTES, openPackage, packageExtensions, PluginError } from '../src/plugins/package';
import { decodeContainer, encodeContainer, isRpk, newKey, packRpk, parseKey, readRpk, type RpkFile } from '../src/plugins/rpk';
import type { WorkerLike } from '../src/plugins/sandbox';
import { ImageSession } from '../src/plugins/session';
import { memoryStore } from '../src/plugins/store';
import { running, spawnThread } from './plugin-worker';

const ui = fileURLToPath(new URL('..', import.meta.url));
const examples = join(ui, '../plugins/examples');
const wasm = readFileSync(join(ui, 'public/engine/looma.wasm'));
const text = (s: string) => new TextEncoder().encode(s);
const both = (s: string) => ({ en: s, es: s });

function folder(dir: string): RpkFile[] {
  return readdirSync(dir).sort().map((name) => ({ name, bytes: new Uint8Array(readFileSync(join(dir, name))) }));
}
const bundleOf = (files: RpkFile[]) => text(writeBundle(files));
const rawBundle = (files: unknown, version: unknown = 1) => text(JSON.stringify({ 'looma-plugin': version, files }));

const MANIFEST = {
  app: 'looma',
  abi: 1,
  id: 'test-plugin',
  name: both('Test'),
  version: '1.0.0',
  publisher: 'Tests',
  licence: { label: both('None') },
  summary: both('A test.'),
  entry: 'plugin.js',
  permissions: ['garment.read', 'garment.edit'],
  actions: [{ id: 'go', title: both('Go'), about: both('Goes.'), params: [{ name: 'n', kind: 'integer', required: false, about: both('N.') }] }],
};

/** A garment plugin whose action is `body`: it may use execute(), garment(), args and lang. */
function plugin(body: string, patch: Record<string, unknown> = {}): Uint8Array {
  const example = readFileSync(join(examples, 'pocket/plugin.js'), 'utf8');
  const messages = example.slice(0, example.indexOf('// ---- the plugin itself'));
  return bundleOf([
    { name: 'manifest.json', bytes: text(JSON.stringify({ ...MANIFEST, ...patch })) },
    { name: 'plugin.js', bytes: text(`${messages}\nconst actions = { async go(args, lang) { ${body} } };`) },
  ]);
}

async function fault(work: Promise<unknown>): Promise<string> {
  try {
    await work;
  } catch (error) {
    if (error instanceof PluginError) return error.fault;
    throw error;
  }
  return 'none';
}

const RPK = new Uint8Array(readFileSync(join(ui, 'tests/fixtures/plugins/invert-1.0.0.rpk')));
// The fixture's key is the hash of a sentence, so that nobody takes it for a secret.
const RPK_KEY = createHash('sha256').update('looma test fixture, not a secret').digest('base64');

describe('the open package', () => {
  it('holds text as text and bytes as base64, and gives back what went in', () => {
    const files = [{ name: 'a/b.txt', bytes: text('olé\n') }, { name: 'c.bin', bytes: new Uint8Array([0, 255, 254, 1]) }];
    const written = writeBundle(files);
    expect(JSON.parse(written).files[0]).toEqual({ name: 'a/b.txt', text: 'olé\n' });
    expect(readBundle(text(written))).toEqual(files);
  });

  it('refuses names that could leave the package, and names given twice', () => {
    for (const name of ['../x', 'a/../b', '/etc/passwd', 'C:/x', 'a\\b', '.hidden', 'a//b', 'a/', '', 'x'.repeat(256), 'a\u0000b', '__proto__/../x']) {
      expect(() => readBundle(rawBundle([{ name, text: '' }])), JSON.stringify(name)).toThrow(/file name/);
      expect(() => encodeContainer([{ name, bytes: text('') }]), JSON.stringify(name)).toThrow();
    }
    expect(() => readBundle(rawBundle([{ name: 'a', text: '' }, { name: 'a', text: '' }]))).toThrow(/twice/);
  });

  it('refuses what is not a package, another version, too many files and contents it cannot read', () => {
    for (const bytes of [text('PK\u0003\u0004'), text('null'), text('[]'), text('{}'), new Uint8Array([0xff, 0xfe]), rawBundle([], 2), rawBundle({}), rawBundle([null]), rawBundle([{ name: 'a' }]), rawBundle([{ name: 'a', text: '', base64: '' }]), rawBundle([{ name: 'a', base64: '%%' }]), rawBundle(Array.from({ length: 257 }, (_, i) => ({ name: `f${i}`, text: '' })))]) {
      expect(() => readBundle(bytes)).toThrow();
    }
  });
});

describe('choosing a package', () => {
  it('asks the desktop shell for nothing its dialogs refuse', () => {
    // cc-app's dialogs take extensions of `[a-z0-9]{1,8}` only; `loomaplugin` has eleven letters.
    for (const e of packageExtensions('desktop')) expect(e).toMatch(/^[a-z0-9]{1,8}$/);
    expect(packageExtensions('browser')).toEqual(['loomaplugin', 'rpk']);
  });
});

describe("Repackshot's package", () => {
  it('as packed by its own tool, opens with its key and only with it', async () => {
    expect(isRpk(RPK)).toBe(true);
    const { manifest, files } = await openPackage(RPK, RPK_KEY);
    expect(manifest.id).toBe('test-invert');
    expect(manifest.app).toBeUndefined();
    for (const f of folder(join(ui, 'tests/fixtures/plugins/invert'))) expect(files.get(f.name), f.name).toEqual(f.bytes);
    expect(await fault(openPackage(RPK, newKey()))).toBe('KEY');
    expect(await fault(openPackage(RPK, 'abc'))).toBe('KEY');
    expect(await fault(openPackage(RPK, null))).toBe('KEY');
  });

  it('altered or cut short, is refused', async () => {
    const flipped = RPK.slice();
    flipped[RPK.length - 40]! ^= 1;
    expect(await fault(openPackage(flipped, RPK_KEY))).toBe('PACKAGE');
    expect(await fault(openPackage(RPK.slice(0, -5), RPK_KEY))).toBe('PACKAGE');
    // A header that says another version, with nothing else touched: the cipher notices.
    const { header } = readRpk(RPK);
    const edited = RPK.slice();
    const at = new TextDecoder('latin1').decode(RPK).indexOf(`"version":"${header.version}"`);
    edited.set(text('"version":"9.0.0"'), at);
    expect(await fault(openPackage(edited, RPK_KEY))).toBe('KEY');
    expect(() => decodeContainer(new Uint8Array(12))).toThrow();
  });

  it('whose header is not its manifest is refused, and one with a garment plugin opens', async () => {
    const key = newKey();
    const files = readBundle(plugin('return null;'));
    const good = await packRpk({ id: 'test-plugin', version: '1.0.0', abi: 1 }, files, parseKey(key));
    expect((await openPackage(good, key)).manifest.app).toBe('looma');
    const bad = await packRpk({ id: 'another', version: '1.0.0', abi: 1 }, files, parseKey(key));
    expect(await fault(openPackage(bad, key))).toBe('MANIFEST');
  });
});

describe('the manifest', () => {
  const open = (patch: Record<string, unknown>) => fault(openPackage(plugin('', patch), null));

  it('is refused for another ABI, another application, unknown permissions or missing files', async () => {
    expect(await open({})).toBe('none');
    expect(await open({ abi: 2 })).toBe('ABI');
    expect(await open({ app: 'other' })).toBe('MANIFEST');
    expect(await open({ permissions: ['network'] })).toBe('MANIFEST');
    expect(await open({ permissions: undefined })).toBe('MANIFEST');
    expect(await open({ entry: '../plugin.js' })).toBe('MANIFEST');
    expect(await open({ entry: 'elsewhere.js' })).toBe('MANIFEST');
    expect(await open({ files: ['nowhere.json'] })).toBe('MANIFEST');
    expect(await open({ name: { en: 'Only English', es: '' } })).toBe('MANIFEST');
    expect(await open({ actions: [] })).toBe('MANIFEST');
    expect(await open({ actions: [{ ...MANIFEST.actions[0], params: [{ name: 'x', kind: 'magic', required: true, about: both('X') }] }] })).toBe('MANIFEST');
    expect(await fault(openPackage(bundleOf([{ name: 'plugin.js', bytes: text('') }]), null))).toBe('MANIFEST');
    expect(await fault(openPackage(bundleOf([{ name: 'manifest.json', bytes: text('{') }]), null))).toBe('MANIFEST');
    const invert = folder(join(ui, 'tests/fixtures/plugins/invert'));
    const image = JSON.parse(new TextDecoder().decode(invert.find((f) => f.name === 'manifest.json')!.bytes)) as Record<string, unknown>;
    expect(parseManifest({ ...image, abi: 2 })).toMatchObject({ ok: false });
    expect(await fault(openPackage(new Uint8Array(MAX_PACKAGE_BYTES + 1), null))).toBe('SIZE');
  });

  it('types the arguments of an action', () => {
    const params = [
      { name: 'w', kind: 'length' as const, required: true, about: both('W') },
      { name: 'c', kind: 'choice' as const, required: false, about: both('C'), options: ['a', 'b'] },
      { name: 'p', kind: 'points' as const, required: false, about: both('P') },
    ];
    const action = { id: 'x', title: both('X'), about: both('X'), params };
    expect(checkArguments(action, { w: 3, c: 'a', p: [[0, 1]] })).toEqual({ w: 3, c: 'a', p: [[0, 1]] });
    for (const args of [{}, { w: '3' }, { w: Number.NaN }, { w: 1, c: 'z' }, { w: 1, p: [[1]] }, { w: 1, other: 2 }]) expect(() => checkArguments(action, args)).toThrow();
  });
});

describe('garment plugins', { timeout: 30_000 }, () => {
  let engine: Engine;
  let manager: PluginManager;
  const quick: RunLimits = { ...LIMITS, timeoutMs: 1200, commands: 40 };

  const make = (limits: RunLimits = LIMITS, spawn = spawnThread()) => new PluginManager({ store: memoryStore(), spawn, copy: () => Engine.fromBytes(wasm), limits, startTimeoutMs: 5000 });
  const add = async (m: PluginManager, bytes: Uint8Array) => m.install(await m.inspect(bytes, null));
  const go = (m: PluginManager, args: Record<string, unknown> = {}, signal?: AbortSignal) => m.run('test-plugin', 'go', args, { engine, lang: 'en', gesture: 'g-test', signal });
  const saved = () => engine.execute<{ text: string }>('project.save').text;

  beforeAll(async () => {
    engine = await Engine.fromBytes(wasm);
  });
  beforeEach(() => {
    engine.execute('project.new');
    engine.execute('block.add', { block: 'skirt' });
    manager = make();
  });

  /** Runs a plugin that must fail, and checks that the garment, its drape and its history are untouched. */
  async function harmless(m: PluginManager, bytes: Uint8Array, signal?: AbortSignal): Promise<string> {
    engine.execute('pattern.add-rectangle', { width: 100, height: 100 });
    engine.execute('edit.undo');
    engine.execute('sim.step', { frames: 1 });
    await add(m, bytes);
    const before = engine.state();
    const garment = saved();
    const result = await fault(go(m, {}, signal));
    expect(saved()).toBe(garment);
    const after = engine.state();
    expect([after.revision, after.undo, after.redo, after.cloth]).toEqual([before.revision, before.undo, before.redo, before.cloth]);
    expect(after.redo, 'what could be redone still can').not.toBeNull();
    expect(running.size, 'no worker is left running').toBe(0);
    return result;
  }

  it('the example adds its pocket on the piece, and one undo takes all of it back', async () => {
    await add(manager, bundleOf(folder(join(examples, 'pocket'))));
    const denim = engine.execute<{ fabric: number }>('fabric.add', { preset: 'denim' }).fabric;
    const pattern = engine.state().garment.patterns[0]!;
    engine.execute('pattern.set-fabric', { pattern: pattern.id, fabric: denim });
    engine.execute('pattern.arrange', { pattern: pattern.id, side: 'left' });
    const before = saved();
    const out = await manager.run('example-pocket', 'add', { width: 140, height: 160, pattern: pattern.id }, { engine, lang: 'es', gesture: 'g1' });
    expect(out).toEqual({ edits: 3, message: { en: 'added a pocket of 140 × 160 mm', es: 'añadido un bolsillo de 140 × 160 mm' } });
    const g = engine.state().garment;
    const pocket = g.patterns.at(-1)!;
    expect([pocket.name, pocket.fabric]).toEqual(['Bolsillo', denim]);
    // Outwards from the body: the mannequin's left is +x.
    expect(pocket.placement.origin[0]).toBeGreaterThan(g.patterns.find((p) => p.id === pattern.id)!.placement.origin[0] + 25);
    engine.execute('edit.undo');
    expect(saved()).toBe(before);
    engine.execute('edit.redo');
    expect(engine.state().garment.patterns).toHaveLength(g.patterns.length);
  });

  it('its arguments are checked before it starts, and its own refusal is said', async () => {
    await add(manager, bundleOf(folder(join(examples, 'pocket'))));
    const run = (args: Record<string, unknown>) => manager.run('example-pocket', 'add', args, { engine, lang: 'en', gesture: 'g1' });
    await expect(run({ width: 'wide', height: 100 })).rejects.toThrow(/'width'/);
    await expect(run({ width: 10, height: 100 })).rejects.toThrow('at least 40 mm');
  });

  it('a long run of many kinds of edits comes out on the garment exactly as on the copy, as one entry', async () => {
    await add(
      manager,
      plugin(`await execute('project.rename', { name: 'By plugin' });
        await execute('avatar.set', { waist: 733.3, hip: 1012.7 });
        await execute('block.add', { block: 't-shirt' });
        const g = await garment();
        for (const p of g.patterns) { await execute('pattern.rotate', { pattern: p.id, by: 7.31 }); await execute('point.move', { pattern: p.id, point: p.points[0].id, dx: 1.7, dy: -0.3 }); }
        await execute('seam.flip', { seam: g.seams[0].id });
        return { en: String((await execute('inspect')).patterns.length), es: '-' };`),
    );
    const before = saved();
    const out = await go(manager);
    expect(Number(out.message!.en)).toBe(engine.state().garment.patterns.length);
    expect(engine.state().garment.name).toBe('By plugin');
    engine.execute('edit.undo');
    expect(saved()).toBe(before);
  });

  it('what it does not name is named in the language of the person, as everywhere', async () => {
    engine.execute('session.language', { language: 'es' });
    try {
      await add(manager, plugin("await execute('pattern.add-rectangle', { width: 90, height: 90 });"));
      await manager.run('test-plugin', 'go', {}, { engine, lang: 'es', gesture: 'g1' });
      expect(engine.state().garment.patterns.at(-1)!.name).toMatch(/^Rectángulo/);
    } finally {
      engine.execute('session.language', { language: 'en' });
    }
  });

  it('one that throws midway leaves nothing of what it did', async () => {
    expect(await harmless(manager, plugin("await execute('pattern.add-rectangle', { width: 90, height: 90 }); await execute('project.rename', { name: 'x' }); throw new Error('halfway');"))).toBe('FAILED');
  });

  it('one that never answers, or loops for ever, is ended', async () => {
    expect(await harmless(make(quick), plugin("await execute('project.rename', { name: 'x' }); await new Promise(() => {});"))).toBe('TIMEOUT');
    expect(await harmless(make(quick), plugin("await execute('project.rename', { name: 'x' }); for (;;);"))).toBe('TIMEOUT');
  });

  it('one that does not even say it is ready is ended', async () => {
    const silent = bundleOf([{ name: 'manifest.json', bytes: text(JSON.stringify(MANIFEST)) }, { name: 'plugin.js', bytes: text('') }]);
    const m = new PluginManager({ store: memoryStore(), spawn: spawnThread(), copy: () => Engine.fromBytes(wasm), startTimeoutMs: 600 });
    expect(await harmless(m, silent)).toBe('TIMEOUT');
    const broken = bundleOf([{ name: 'manifest.json', bytes: text(JSON.stringify(MANIFEST)) }, { name: 'plugin.js', bytes: text('this is not code') }]);
    expect(await harmless(make(), broken)).toBe('START');
    const other = bundleOf([{ name: 'manifest.json', bytes: text(JSON.stringify(MANIFEST)) }, { name: 'plugin.js', bytes: text("addEventListener('message', () => postMessage({ type: 'ready', abi: 7 }));") }]);
    expect(await harmless(make(), other)).toBe('ABI');
  });

  it('one that asks for too much is ended', async () => {
    // It is the counts that must end it, however slow the machine is.
    const counted = { ...quick, timeoutMs: 20_000 };
    expect(await harmless(make(counted), plugin("for (let i = 0; i < 100; i++) await execute('pattern.add-rectangle', { width: 90, height: 90 });"))).toBe('LIMIT');
    expect(await harmless(make(counted), plugin("for (let i = 0; i < 100; i++) postMessage({ type: 'noise' }); await new Promise(() => {});"))).toBe('LIMIT');
    expect(await harmless(make({ ...counted, argumentChars: 100 }), plugin("await execute('project.rename', { name: 'x'.repeat(200) });"))).toBe('LIMIT');
  });

  it('commands that replace, load or save the project, or that move the session, end it', async () => {
    for (const [command, args] of [
      ['project.new', {}],
      ['project.load', { text: '{}' }],
      ['project.save', {}],
      ['project.mark-saved', {}],
      ['edit.undo', {}],
      ['edit.redo', {}],
      ['session.language', { language: 'es' }],
      ['sim.drape', {}],
      ['sim.reset', {}],
    ]) {
      expect(await harmless(make(), plugin(`await execute('project.rename', { name: 'x' }); try { await execute('${command as string}', ${JSON.stringify(args)}); } catch {}`)), String(command)).toBe('FORBIDDEN');
    }
  });

  it('every command of the registry is judged, and a new kind of one is refused', () => {
    const all = ['garment.read', 'garment.edit'] as const;
    const open = engine.commands().filter((c) => forbidden(c, all) === null);
    expect(open.every((c) => c.effect !== 'session')).toBe(true);
    expect(open.filter((c) => c.id.startsWith('project.')).map((c) => c.id)).toEqual(['project.rename', 'project.set-unit']);
    expect(open.length).toBeGreaterThan(30);
    const made = (id: string, effect: string) => ({ id, effect, params: [] }) as unknown as CommandSpec;
    expect(forbidden(made('project.merge', 'edit'), all)).not.toBeNull();
    expect(forbidden(made('cloud.send', 'network'), all)).not.toBeNull();
  });

  it('does only what its permissions say', async () => {
    const readOnly = { permissions: ['garment.read'] };
    expect(await harmless(make(), plugin("await execute('project.rename', { name: 'x' });", readOnly))).toBe('FORBIDDEN');
    expect(await harmless(make(), plugin('await garment();', { permissions: ['garment.edit'] }))).toBe('FORBIDDEN');
    expect(await harmless(make(), plugin("await execute('inspect');", { permissions: [] }))).toBe('FORBIDDEN');
    await add(manager, plugin('return { en: (await garment()).name, es: "-" };', readOnly));
    expect(await go(manager)).toEqual({ edits: 0, message: { en: engine.state().garment.name, es: '-' } });
  });

  it('hears about a command the engine refuses, and may go on', async () => {
    await add(
      manager,
      plugin(`const said = [];
        for (const [c, a] of [['no.such', {}], ['pattern.delete', { pattern: 4040 }], ['project.rename', { name: 'x', gesture: 'mine' }], ['project.rename', 'x'], ['project.rename', {}]])
          await execute(c, a).then(() => said.push('ran'), () => said.push('refused'));
        await execute('project.rename', { name: 'after' });
        return { en: said.join(' '), es: '-' };`),
    );
    expect(await go(manager)).toEqual({ edits: 1, message: { en: 'refused refused refused refused refused', es: '-' } });
    expect(engine.state().garment.name).toBe('after');
  });

  it('is stopped by the person', async () => {
    const stop = new AbortController();
    setTimeout(() => stop.abort(), 400);
    expect(await harmless(make(), plugin("await execute('project.rename', { name: 'x' }); await new Promise(() => {});"), stop.signal)).toBe('STOPPED');
  });

  it('leaves the garment alone when the person changed it meanwhile', async () => {
    await add(manager, plugin("await execute('project.rename', { name: 'plugin' }); await new Promise((r) => setTimeout(r, 300));"));
    const work = fault(go(manager));
    setTimeout(() => engine.execute('project.rename', { name: 'person' }), 50);
    expect(await work).toBe('CHANGED');
    expect(engine.state().garment.name).toBe('person');
  });

  it('does not run at all where the sandbox is not in force', async () => {
    expect(await harmless(make(LIMITS, spawnThread(false)), plugin("await execute('project.rename', { name: 'x' });"))).toBe('START');
  });

  it('finds the ways out of the worker removed', async () => {
    await add(manager, plugin("return { en: ['fetch', 'WebSocket', 'XMLHttpRequest', 'EventSource', 'BroadcastChannel', 'Worker', 'indexedDB', 'caches'].filter((n) => globalThis[n] !== undefined).join(), es: '-' };"));
    expect((await go(manager)).message!.en).toBe('');
  });

  it('switched off or removed, does not run; installed again, is replaced', async () => {
    await add(manager, plugin('return null;'));
    await manager.setEnabled('test-plugin', false);
    expect(manager.installed[0]).toMatchObject({ enabled: false, problem: null });
    expect(await fault(go(manager))).toBe('START');
    await manager.setEnabled('test-plugin', true);
    expect(await fault(go(manager))).toBe('none');
    const newer = await manager.inspect(plugin('return null;', { version: '2.0.0' }), null);
    expect(newer.replaces?.manifest?.version).toBe('1.0.0');
    expect(newer.sha256).toMatch(/^[0-9a-f]{64}$/);
    expect(manager.installed[0]!.manifest!.version, 'looking at a package installs nothing').toBe('1.0.0');
    await manager.install(newer);
    expect(manager.installed.map((p) => p.manifest!.version)).toEqual(['2.0.0']);
    await manager.remove('test-plugin');
    expect(manager.installed).toEqual([]);
    expect(await fault(go(manager))).toBe('START');
  });

  it('kept but no longer readable, is listed with its problem and never run', async () => {
    const store = memoryStore();
    await store.put({ id: 'test-plugin', bytes: new Uint8Array([1, 2, 3]).buffer, sha256: '', enabled: true, installedAt: 0 }, null);
    const m = new PluginManager({ store, spawn: spawnThread(), copy: () => Engine.fromBytes(wasm) });
    await m.refresh();
    expect(m.installed[0]).toMatchObject({ enabled: false, manifest: null, problem: 'PACKAGE' });
    expect(await fault(go(m))).toBe('START');
  });
});

describe("Repackshot's image plugins", { timeout: 30_000 }, () => {
  const ONE_IMPORT = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 2, 7, 1, 1, 109, 1, 102, 0, 0]);
  const image = () => new PluginManager({ store: memoryStore(), spawn: spawnThread(), copy: () => Engine.fromBytes(wasm) });
  const invertWith = (patch: Record<string, unknown>, files: RpkFile[] = []) =>
    bundleOf([
      ...folder(join(ui, 'tests/fixtures/plugins/invert'))
        .filter((f) => !files.some((x) => x.name === f.name))
        .map((f) => (f.name === 'manifest.json' ? { name: f.name, bytes: text(JSON.stringify({ ...(JSON.parse(new TextDecoder().decode(f.bytes)) as object), ...patch })) } : f)),
      ...files,
    ]);

  it('speak ABI v1 to Looma: recipes, controls, pixels in and out', async () => {
    const m = image();
    await m.install(await m.inspect(RPK, RPK_KEY));
    const session = await m.image('test-invert');
    const manifest = session.manifest as ImageManifest;
    expect((await session.presets()).presets.map((p) => p.id)).toEqual(['full', 'half']);
    expect(controlsFor(manifest, { amount: 0.555, channel: 'nope', mono: 1 })).toMatchObject({ amount: 0.56, channel: 'all', mono: false });
    const out = await session.render(new Uint8ClampedArray([0, 10, 200, 255, 255, 128, 0, 77]), 2, 1, 'full', controlsFor(manifest));
    expect([...out.rgba8]).toEqual([255, 245, 55, 255, 0, 127, 255, 77]);
    expect(out.info.find((i) => i.key === 'amount')).toMatchObject({ value: 100, unit: '%' });
    const stop = new AbortController();
    const dropped = fault(session.render(new Uint8ClampedArray(4 * 64), 8, 8, null, {}, stop.signal));
    stop.abort();
    expect(await dropped).toBe('STOPPED');
    expect((await session.render(new Uint8ClampedArray(4), 1, 1, null, controlsFor(manifest))).rgba8[0]).toBe(255);
    await m.remove('test-invert');
    expect(session.alive).toBe(false);
    expect(running.size).toBe(0);
  });

  it('open from an open package too, and a module that imports what it should not is refused', async () => {
    const m = image();
    await m.install(await m.inspect(invertWith({}), null));
    (await m.image('test-invert')).close();
    await m.install(await m.inspect(invertWith({ wasm: { file: 'm.wasm', noImports: true } }, [{ name: 'm.wasm', bytes: ONE_IMPORT }]), null));
    expect(await fault(m.image('test-invert'))).toBe('IMPORTS');
    expect(await fault(m.run('test-invert', 'go', {}, { engine: await Engine.fromBytes(wasm), lang: 'en', gesture: 'g' }))).toBe('START');
  });

  it('answer with arrays of another realm, as the worker of the sandbox frame does', async () => {
    // Found in Chrome: the frame's worker delivers the frame's own Uint8ClampedArray, not the page's.
    const worker: WorkerLike = { onmessage: null, onerror: null, terminate: () => undefined, postMessage: () => undefined };
    worker.postMessage = (msg) => {
      const rgba8: unknown = runInNewContext('new Uint8ClampedArray([1, 2, 3, 4])');
      expect(rgba8).not.toBeInstanceOf(Uint8ClampedArray);
      worker.onmessage?.({ data: { type: 'render', id: (msg as { id: number }).id, width: 1, height: 1, rgba8 } });
    };
    const { manifest } = await openPackage(RPK, RPK_KEY);
    const out = await new ImageSession(manifest as ImageManifest, worker).render(new Uint8ClampedArray([9, 9, 9, 255]), 1, 1, null, {});
    expect([...out.rgba8]).toEqual([1, 2, 3, 255]);
  });

  it('that answer the wrong picture, or none, are errors', async () => {
    const reply = (code: string) => ({ name: 'plugin.js', bytes: text(`addEventListener('message', ({ data }) => { if (data.type === 'init') postMessage({ type: 'ready', abi: 1 }); else { ${code} } });`) });
    const m = image();
    await m.install(await m.inspect(invertWith({}, [reply("postMessage({ type: 'render', id: data.id, width: 2, height: 1, rgba8: new Uint8ClampedArray(8) })")]), null));
    expect(await fault((await m.image('test-invert')).render(new Uint8ClampedArray(4), 1, 1, null, {}))).toBe('FAILED');
    await m.install(await m.inspect(invertWith({}, [reply('for (;;);')]), null));
    const session = await m.image('test-invert');
    expect(await fault(session.render(new Uint8ClampedArray(4), 1, 1, null, {}, undefined, 500))).toBe('TIMEOUT');
    expect(session.alive).toBe(false);
    expect(running.size).toBe(0);
  });
});

describe('tools/plugin-pack.mjs', { timeout: 60_000 }, () => {
  it('packs the example both ways, and refuses a folder that is not a plugin', async () => {
    const dir = mkdtempSync(join(ui, 'node_modules/.plugin-pack-'));
    try {
      const tool = (...args: string[]) => execFileSync('node', [join(ui, 'tools/plugin-pack.mjs'), ...args], { encoding: 'utf8', stdio: 'pipe' });
      tool(join(examples, 'pocket'), join(dir, 'pocket.loomaplugin'));
      const open = await openPackage(new Uint8Array(readFileSync(join(dir, 'pocket.loomaplugin'))), null);
      expect((open.manifest as GarmentManifest).actions[0]!.id).toBe('add');
      const key = /^key\s+(\S+)/m.exec(tool(join(examples, 'pocket'), join(dir, 'pocket.rpk'), '--new-key'))![1]!;
      expect((await openPackage(new Uint8Array(readFileSync(join(dir, 'pocket.rpk'))), key)).manifest.id).toBe('example-pocket');
      expect(() => tool(join(ui, 'tests'), join(dir, 'no.loomaplugin'))).toThrow();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
