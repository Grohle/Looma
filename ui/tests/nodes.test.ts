// The pen's geometry, and the same gestures through the real engine.
import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { Engine } from '../src/engine';
import { anchorsOf, bend, constrain, dist, dragHandle, edgesOf, insertInner, isSmooth, locate, type P, pathArgs, removeInner, setHandles } from '../src/nodes';

let engine: Engine;
beforeAll(async () => {
  engine = await Engine.fromBytes(readFileSync(new URL('../public/engine/looma.wasm', import.meta.url)));
});

const square: { id: number; p: P }[] = [
  { id: 1, p: [0, 0] },
  { id: 2, p: [100, 0] },
  { id: 3, p: [100, 100] },
  { id: 4, p: [0, 100] },
];

describe('anchors and handles', () => {
  it('reads corners and the curve points inside an edge', () => {
    const edges = edgesOf(square, [[], [120, 20, 130, 40, 130, 50, 130, 60, 120, 80], [], []]);
    const anchors = anchorsOf(edges);
    expect(anchors.map((a) => [a.point, a.k])).toEqual([[1, 0], [2, 0], [2, 1], [3, 0], [4, 0]]);
    expect(anchors[1]).toMatchObject({ in: null, out: [120, 20] });
    expect(anchors[2]).toMatchObject({ p: [130, 50], in: [130, 40], out: [130, 60] });
    expect(anchors[3]).toMatchObject({ in: [120, 80], out: null });
    expect(isSmooth(anchors[2]!)).toBe(true);
  });

  it('keeps a smooth anchor smooth, and breaks it when asked', () => {
    const edges = edgesOf(square, [[30, -30, 80, -20], [120, 20, 120, 80], [], []]);
    const anchor = anchorsOf(edges)[1]!;
    expect(isSmooth(anchor)).toBe(true);
    const [out, into] = dragHandle(edges, anchor, 'out', [100, 40], false);
    expect(out).toMatchObject({ point: 2 });
    expect(out!.controls[0]).toEqual([100, 40]);
    const opposite = into!.controls[1]!;
    expect(opposite[0]).toBeCloseTo(100);
    expect(dist(opposite, anchor.p)).toBeCloseTo(dist([80, -20], anchor.p));
    expect(dragHandle(edges, anchor, 'out', [100, 40], true)).toHaveLength(1);
  });

  it('makes an edge straight when both handles go back to their anchors', () => {
    const edges = edgesOf(square, [[30, -30, 100, 0], [], [], []]);
    expect(setHandles(edges, anchorsOf(edges)[0]!, { out: [0, 0] })).toEqual([{ point: 1, controls: [] }]);
  });

  it('bends an edge so that the place grabbed follows the pointer', () => {
    const edge = edgesOf(square, [[], [], [], []])[0]!;
    const controls = bend(edge, locate(edge, [50, 0]), [0, -30]);
    const now = { ...edge, controls };
    const place = locate(now, [50, -30]);
    expect(place.t).toBeCloseTo(0.5, 1);
    expect(controls[0]![1]).toBeCloseTo(-40);
  });

  it('adds and removes a curve point', () => {
    const edge = { ...edgesOf(square, [[], [], [], []])[0]!, controls: [[20, -40], [80, -40]] as P[] };
    const more = insertInner(edge, locate(edge, [50, -30]));
    expect(more).toHaveLength(5);
    expect(more[2]![1]).toBeCloseTo(-30, 0);
    expect(removeInner({ ...edge, controls: more }, 1)).toHaveLength(2);
  });

  it('holds a line to multiples of 45 degrees', () => {
    const q = constrain([0, 0], [100, 8]);
    expect(q[1]).toBeCloseTo(0);
    const d = constrain([0, 0], [50, 60]);
    expect(d[0]).toBeCloseTo(d[1]);
  });

  it('draws a piece with the pen and edits it through the engine', () => {
    engine.execute('project.new');
    const corner = (p: P) => ({ p, in: p, out: p });
    const args = pathArgs([corner([0, 0]), { p: [200, 0], in: [200, 0], out: [300, 60] }, { p: [200, 200], in: [260, 200], out: [200, 200] }, corner([0, 200])]);
    const { pattern } = engine.execute<{ pattern: number }>('pattern.add-path', args);
    const read = () => {
      const state = engine.state();
      const p = state.garment.patterns[0]!;
      return edgesOf(p.points, state.shapes[0]!.controls);
    };
    expect(read().filter((e) => e.controls.length > 0)).toHaveLength(1);
    const straight = read().find((e) => e.controls.length === 0)!;
    const change = bend(straight, { span: 0, t: 0.5 }, [10, 10]);
    engine.execute('edge.set-handles', { pattern, point: straight.point, handles: change });
    expect(read().filter((e) => e.controls.length > 0)).toHaveLength(2);
    // The shape the engine keeps is the one that was asked for.
    const kept = read().find((e) => e.point === straight.point)!;
    expect(kept.controls[0]![0]).toBeCloseTo(change[0]![0], 2);
  });
});
