// Looking at the garment: what the interface works out by itself, and that what it draws is what the
// engine says is to be seen.
import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { expired, isDue } from '../src/autosave';
import { Engine } from '../src/engine';
import { anglesOf, axesOf } from '../src/panels/room';
import { SHOWN } from '../src/seeing';
import { keysOf, showKeys } from '../src/shortcuts';
import { cameraFrame, viewProjection } from '../src/view3d';
import { crc32, zip } from '../src/zip';

const key = (k: string, mods: Partial<KeyboardEvent> = {}) => keysOf({ key: k, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods } as KeyboardEvent);

describe('keys', () => {
  it('are written as the engine writes them', () => {
    expect(key('K', { ctrlKey: true, shiftKey: true })).toBe('ctrl+shift+k');
    expect(key('k', { metaKey: true })).toBe('ctrl+k');
    expect(key(' ')).toBe('space');
    expect(key('?', { shiftKey: true })).toBe('?');
    expect(key('+', { ctrlKey: true, shiftKey: true })).toBe('ctrl++');
    expect(key('Tab', { shiftKey: true })).toBe('shift+tab');
    expect(key('Shift', { shiftKey: true })).toBe('');
    expect(showKeys('ctrl++')).toBe('Ctrl++');
    expect(showKeys('ctrl+shift+k')).toBe('Ctrl+Shift+K');
  });
});

describe('saving by itself', () => {
  const minute = 60_000;
  it('waits for a pause, and not for ever', () => {
    expect(isDue(9 * minute, 10 * minute, 0, 0)).toBe(false);
    expect(isDue(11 * minute, 10 * minute, 0, 11 * minute - 5_000)).toBe(false);
    expect(isDue(11 * minute, 10 * minute, 0, 11 * minute - 40_000)).toBe(true);
    expect(isDue(20 * minute, 10 * minute, 0, 20 * minute)).toBe(true);
    expect(isDue(1e12, 0, 0, 0)).toBe(false);
  });
  it('keeps the newest copies and none too old', () => {
    const day = 86_400_000;
    const copies = [1, 5, 9, 10].map((d) => ({ id: d * day }));
    expect(expired(copies, 10 * day, 3, 100)).toEqual([day]);
    expect(expired(copies, 10 * day, 10, 4)).toEqual([5 * day, day]);
  });
});

describe('a set of pictures in one file', () => {
  it('is a ZIP that can be read', () => {
    expect(crc32(new TextEncoder().encode('123456789'))).toBe(0xcbf43926);
    const files = [
      { name: 'one.png', bytes: new Uint8Array([1, 2, 3]) },
      { name: 'dós.png', bytes: new Uint8Array(1000).fill(7) },
    ];
    const made = Buffer.from(zip(files));
    const end = made.length - 22;
    expect(made.readUInt32LE(end)).toBe(0x06054b50);
    let at = made.readUInt32LE(end + 16);
    for (const file of files) {
      expect(made.readUInt32LE(at)).toBe(0x02014b50);
      const [method, crc, size, name] = [made.readUInt16LE(at + 10), made.readUInt32LE(at + 16), made.readUInt32LE(at + 20), made.readUInt16LE(at + 28)];
      expect(made.subarray(at + 46, at + 46 + name).toString('utf8')).toBe(file.name);
      const local = made.readUInt32LE(at + 42);
      expect(made.readUInt32LE(local)).toBe(0x04034b50);
      const data = made.subarray(local + 30 + made.readUInt16LE(local + 26), local + 30 + made.readUInt16LE(local + 26) + size);
      expect(method).toBe(0);
      expect(Buffer.from(file.bytes).equals(data)).toBe(true);
      expect(crc).toBe(crc32(file.bytes));
      at += 46 + name;
    }
  });
});

describe('the camera and the handle', () => {
  it('turns angles into axes and back', () => {
    for (const [yaw, pitch, roll] of [[30, -20, 70], [0, 0, 0], [-170, 80, 5]] as const) {
      const [p, y, r] = anglesOf(axesOf(yaw, pitch, roll));
      expect(p).toBeCloseTo(pitch, 4);
      expect(y).toBeCloseTo(yaw, 4);
      expect(r).toBeCloseTo(roll, 4);
    }
  });
  it('without perspective keeps sizes, and those at its target', () => {
    const camera = { target: [0, 900, 0] as [number, number, number], yaw: 25, pitch: 90, distance: 3000, fov: 40, parallel: true };
    const at = (c: typeof camera, p: [number, number, number]) => {
      const m = viewProjection(c, 1.3);
      const v = [0, 1, 2, 3].map((r) => m[r]! * p[0] + m[4 + r]! * p[1] + m[8 + r]! * p[2] + m[12 + r]!);
      return v.slice(0, 3).map((x) => x / v[3]!);
    };
    const { right, forward } = cameraFrame(camera);
    const beside = (depth: number) => [0, 1, 2].map((k) => camera.target[k]! + right[k]! * 100 + forward[k]! * depth) as [number, number, number];
    expect(at(camera, beside(0))[0]).toBeCloseTo(at(camera, beside(700))[0]!, 5);
    expect(at(camera, beside(0))[0]).toBeCloseTo(at({ ...camera, parallel: false }, beside(0))[0]!, 5);
    expect(at(camera, beside(700))[2]).toBeGreaterThan(at(camera, beside(0))[2]!);
  });
});

describe('what is to be seen', () => {
  let engine: Engine;
  beforeAll(async () => {
    engine = await Engine.fromBytes(readFileSync(new URL('../public/engine/looma.wasm', import.meta.url)));
    engine.execute('sim.settings', { particle_distance: 40 });
    engine.execute('block.add', { block: 'skirt' });
  });
  it('comes whole from the engine', () => {
    const all = engine.cloth(true)!;
    expect(all.runs).toHaveLength(2);
    expect(all.colors).toHaveLength(0);
    const triangles = all.triangles.length;
    engine.execute('view.hide', { patterns: [all.runs![0]!.pattern] });
    const half = engine.cloth(false)!;
    expect(half.runs).toHaveLength(1);
    expect(half.triangles.length).toBeLessThan(triangles);
    engine.execute('view.reveal');
    engine.execute('view.map', { map: 'strain' });
    const map = engine.cloth(false)!;
    expect(map.colors).toHaveLength(map.positions.length);
    engine.execute('view.map', { map: 'none' });
    engine.execute('view.show', { seams: true, volumes: true });
    const { positions, ranges } = engine.lines();
    expect(ranges.map((r) => r.kind)).toEqual(['seams', 'lines', 'volumes']);
    expect(positions.length / 3).toBe(ranges.reduce((s, r) => s + r.points, 0));
    expect(Object.keys(engine.state().view.show)).toEqual([...SHOWN]);
  });
});
