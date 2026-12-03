// The interface's wrapper against the real engine module, loaded in Node exactly as a browser
// would: bytes in, no imports.
import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { CommandError, Engine } from '../src/engine';

let engine: Engine;
beforeAll(async () => {
  engine = await Engine.fromBytes(readFileSync(new URL('../public/engine/looma.wasm', import.meta.url)));
});

describe('the engine module', () => {
  it('needs nothing from its host', () => {
    const module = new WebAssembly.Module(readFileSync(new URL('../public/engine/looma.wasm', import.meta.url)));
    expect(WebAssembly.Module.imports(module)).toEqual([]);
  });

  it('runs commands and reports refusals as errors with a code', () => {
    engine.execute('project.new', { name: 'Test' });
    const made = engine.execute<{ pattern: number }>('pattern.add-rectangle', { width: 300, height: 400 });
    expect(made.pattern).toBeGreaterThan(0);
    const state = engine.state();
    expect(state.garment.name).toBe('Test');
    expect(state.garment.patterns).toHaveLength(1);
    expect(state.shapes[0]?.edges).toHaveLength(4);
    expect(state.undo?.es).toBe('Añadir rectángulo');
    let error: unknown;
    try {
      engine.execute('pattern.delete', { pattern: 4040 });
    } catch (e) {
      error = e;
    }
    expect(error).toBeInstanceOf(CommandError);
    expect((error as CommandError).code).toBe('not-found');
    expect(engine.state().garment.patterns).toHaveLength(1);
  });

  it('describes every command in both languages', () => {
    const commands = engine.commands();
    expect(commands.length).toBeGreaterThan(40);
    for (const c of commands) {
      expect(c.title.en, c.id).not.toBe('');
      expect(c.title.es, c.id).not.toBe('');
      for (const p of c.params) expect(p.about.es, `${c.id} ${p.name}`).not.toBe('');
    }
  });

  it('drapes a skirt and hands its mesh over in place', () => {
    engine.execute('project.new');
    engine.execute('sim.settings', { particle_distance: 30 });
    engine.execute('block.add', { block: 'skirt' });
    const flat = engine.cloth(true);
    expect(flat).not.toBeNull();
    const version = flat!.version;
    const before = Array.from(flat!.positions.subarray(0, 30));
    const result = engine.execute<{ settled: boolean; seamGapMax: number }>('sim.drape', { max_frames: 400 });
    expect(result.seamGapMax).toBeLessThan(5);
    const draped = engine.cloth(false)!;
    expect(draped.version).toBe(version);
    expect(Array.from(draped.positions.subarray(0, 30))).not.toEqual(before);
    expect(draped.normals.length).toBe(draped.positions.length);
    const points = draped.positions.length / 3;
    expect(Math.max(...draped.triangles)).toBeLessThan(points);
    const state = engine.state();
    expect(state.pieces).toHaveLength(2);
    expect(state.pieces.reduce((n, p) => n + p.triangles, 0) * 3).toBe(draped.triangles.length);
    // The mannequin is there too, and unchanged while its measurements are.
    const body = engine.body();
    expect(body.triangles.length).toBeGreaterThan(10_000);
    expect(engine.body().version).toBe(body.version);
  });

  it('saves and loads a project through commands', () => {
    const text = engine.execute<{ text: string }>('project.save').text;
    expect(engine.state().dirty).toBe(true);
    engine.execute('project.mark-saved');
    expect(engine.state().dirty).toBe(false);
    engine.execute('project.new');
    engine.execute('project.load', { text });
    expect(engine.state().garment.patterns).toHaveLength(2);
    expect(() => engine.execute('project.load', { text: '{}' })).toThrow(CommandError);
    expect(engine.state().garment.patterns).toHaveLength(2);
  });

  it('brings an object in from a file and hands its mesh over', () => {
    engine.execute('project.new');
    expect(engine.props().mesh).toBeNull();
    const obj = 'v 0 0 0\nv 20 0 0\nv 0 20 0\nv 0 0 20\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n';
    engine.execute('prop.add', { data: btoa(obj), name: 'button.obj', unit: 'mm' });
    const { mesh, ranges } = engine.props();
    expect(ranges).toHaveLength(1);
    expect(ranges[0]?.triangles).toBe(4);
    expect(mesh?.triangles).toHaveLength(12);
    expect(engine.state().garment.props).toHaveLength(1);
    expect(() => engine.execute('prop.add', { data: btoa('not a model'), name: 'x.obj' })).toThrow(CommandError);
    expect(engine.state().garment.props).toHaveLength(1);
  });

  it('shapes the mannequin to a size of a published standard', () => {
    engine.execute('project.new');
    const list = engine.execute<{ standards: { id: string; sizes: unknown[] }[] }>('avatar.standards').standards;
    expect(list.length).toBeGreaterThan(10);
    const before = engine.state().garment.avatar.bust;
    engine.execute('avatar.size', { standard: 'en-13402-women', size: '96' });
    expect(engine.state().garment.avatar.bust).toBe(960);
    expect(before).not.toBe(960);
  });
});
