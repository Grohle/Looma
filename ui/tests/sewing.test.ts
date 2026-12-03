// What the sewing tool makes of a press and a release, the same on the table and in the room.
import { describe, expect, it } from 'vitest';
import type { GarmentData, SeamData } from '../src/engine';
import { flipOf, grippedSpan, type SeamGrip, sidesOf, snapAt, stretchOf } from '../src/sewing';

/** One piece whose edge from point 2 has notches at 30 % and 60 %. */
const garment = { patterns: [{ id: 1, cutting: { notches: [{ point: 2, at: 0.6 }, { point: 2, at: 0.3 }, { point: 3, at: 0.5 }] } }], seams: [] } as unknown as GarmentData;
const at = (share: number) => ({ pattern: 1, point: 2, at: share, length: 200 });

describe('stretches picked with the sewing tool', () => {
  it('takes a click as the whole edge, or with Ctrl as the part between two notches', () => {
    expect(stretchOf(garment, at(0.45), at(0.46), 4, false).span).toEqual([0, 1]);
    expect(stretchOf(garment, at(0.45), at(0.46), 4, true).span).toEqual([0.3, 0.6]);
    expect(stretchOf(garment, at(0.1), at(0.1), 4, true).span).toEqual([0, 0.3]);
    expect(stretchOf(garment, at(0.8), at(0.8), 4, true).span).toEqual([0.6, 1]);
  });

  it('draws a stretch to the corners and notches near its ends, and knows which way it was drawn', () => {
    // 4 mm on an edge of 200 is 2 %.
    expect(snapAt(garment, at(0.315), 4)).toBe(0.3);
    expect(snapAt(garment, at(0.33), 4)).toBe(0.33);
    const back = stretchOf(garment, at(0.99), at(0.31), 4, false);
    expect(back).toMatchObject({ span: [0.3, 1], way: -1 });
    expect(stretchOf(garment, at(0.2), at(0.5), 4, false)).toMatchObject({ span: [0.2, 0.5], way: 1 });
  });

  it('joins two drawn stretches where each began, and whole edges as edges that face each other', () => {
    const drawn = { pattern: 1, point: 2, span: [0, 0.5] as [number, number], way: 1 as const };
    expect(flipOf(drawn, { ...drawn, point: 3 }, false)).toBe(true);
    expect(flipOf(drawn, { ...drawn, point: 3, way: -1 }, false)).toBe(false);
    expect(flipOf({ pattern: 1, point: 2, span: [0, 1] }, { pattern: 1, point: 3, span: [0, 1] }, false)).toBe(false);
    expect(flipOf({ pattern: 1, point: 2, span: [0, 1] }, { pattern: 1, point: 3, span: [0, 1] }, true)).toBe(true);
  });
});

describe('a seam taken hold of', () => {
  const grip = (end: 0 | 1 | null): SeamGrip => ({ seam: 9, side: 'a', end, from: 0.5, span: [0.4, 0.7] });

  it('moves one end, never past the other', () => {
    expect(grippedSpan(garment, grip(0), at(0.2), 1)).toEqual([0.2, 0.7]);
    expect(grippedSpan(garment, grip(0), at(0.9), 1)).toEqual([0.69, 0.7]);
    expect(grippedSpan(garment, grip(1), at(0.62), 5)).toEqual([0.4, 0.6]);
  });

  it('slides whole, keeping its length and staying on the edge', () => {
    const [a, b] = grippedSpan(garment, grip(null), at(0.55), 0.1);
    expect([a, b - a].map((x) => Number(x.toFixed(3)))).toEqual([0.45, 0.3]);
    const [c, d] = grippedSpan(garment, grip(null), at(1), 0.1);
    expect([c, d].map((x) => Number(x.toFixed(6)))).toEqual([0.7, 1]);
  });

  it('marks where each side of a seam starts: sewn the other way round, the second side starts at its far end', () => {
    const s = { a: { pattern: 1, point: 2 }, b: { pattern: 1, point: 3 }, spanA: [0, 1], spanB: [0.2, 0.8], flip: false } as unknown as SeamData;
    expect(sidesOf(s).map((x) => [x.start, x.end])).toEqual([[0, 1], [0.8, 0.2]]);
    expect(sidesOf({ ...s, flip: true }).map((x) => [x.start, x.end])).toEqual([[0, 1], [0.2, 0.8]]);
  });
});
