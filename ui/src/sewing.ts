// Sewing, the same on the pattern table and in the fitting room: the stretches being picked, which way
// they were drawn, and what a drag does to a seam that is there.

import type { App, Stretch } from './app';
import type { EdgeRef, GarmentData, SeamData } from './engine';

/** A place on an edge: the share of it, and how long the whole of it is. */
export interface EdgePlace extends EdgeRef {
  at: number;
  length: number;
}

const same = (a: EdgeRef, b: EdgeRef) => a.pattern === b.pattern && a.point === b.point;
const meet = (a: [number, number], b: [number, number]) => a[0] < b[1] - 1e-4 && b[0] < a[1] - 1e-4;

/** The two sides of a seam, each with the place the sewing starts from. */
export function sidesOf(s: SeamData): { edge: EdgeRef; span: [number, number]; start: number; end: number }[] {
  const b = s.flip ? s.spanB : ([s.spanB[1], s.spanB[0]] as const);
  return [
    { edge: s.a, span: s.spanA, start: s.spanA[0], end: s.spanA[1] },
    { edge: s.b, span: s.spanB, start: b[0], end: b[1] },
  ];
}

/** The places of the notches of an edge, as shares of it. */
export function notchesOn(g: GarmentData, e: EdgeRef): number[] {
  const all = g.patterns.find((p) => p.id === e.pattern)?.cutting?.notches ?? [];
  return all.filter((n) => n.point === e.point).map((n) => n.at).sort((a, b) => a - b);
}

/** A place drawn to a corner or a notch within `reach` mm of it. */
export function snapAt(g: GarmentData, p: EdgePlace, reach: number): number {
  const near = [0, 1, ...notchesOn(g, p)].map((at) => ({ at, off: Math.abs(at - p.at) * p.length })).sort((a, b) => a.off - b.off)[0]!;
  return near.off <= reach ? near.at : p.at;
}

/** What was picked between a press and its release: all of the edge, the part between two notches, or what was drawn. */
export function stretchOf(g: GarmentData, from: EdgePlace, to: EdgePlace, reach: number, divided: boolean): Stretch {
  const edge = { pattern: from.pattern, point: from.point };
  if (Math.abs(to.at - from.at) * from.length < reach) {
    if (!divided) return { ...edge, span: [0, 1] };
    // With Ctrl the notches divide the edge.
    const cuts = [0, ...notchesOn(g, from), 1];
    const i = Math.max(1, cuts.findIndex((c) => c > from.at));
    return { ...edge, span: [cuts[i - 1]!, cuts[i]!] };
  }
  const [a, b] = [snapAt(g, from, reach), snapAt(g, to, reach)];
  return { ...edge, span: [Math.min(a, b), Math.max(a, b)], way: a < b ? 1 : -1 };
}

/** Whether two stretches are sewn start to start instead of start to end. */
export function flipOf(a: Stretch, b: Stretch, reversed: boolean): boolean {
  // Two stretches that were drawn are joined where each drawing began; others, as edges that face each other.
  const drawn = a.way !== undefined && b.way !== undefined && a.way === b.way;
  return drawn !== reversed;
}

export function seamAt(g: GarmentData, x: Stretch): SeamData | undefined {
  return g.seams.find((s) => (same(s.a, x) && meet(s.spanA, x.span)) || (same(s.b, x) && meet(s.spanB, x.span)));
}

/** Whether a seam is being picked: then an edge that is sewn already is sewn again, as another layer. */
export function sewing(app: App): boolean {
  const { sewFrom, sewRow, sewFirst } = app.ui;
  return sewFrom !== null || sewFirst !== null || sewRow.length > 0;
}

/** The arguments that name a row of stretches as one side of a seam. */
const side = (row: Stretch[], name: 'a' | 'b') => ({ [`patterns_${name}`]: row.map((x) => x.pattern), [`points_${name}`]: row.map((x) => x.point), [`spans_${name}`]: row.map((x) => x.span) });

/** A stretch was picked with the sewing tool. */
export function sewAt(app: App, x: Stretch, keys: { shift: boolean; alt: boolean }): void {
  const { sewFrom, sewRow, sewFirst } = app.ui;
  const sewn = sewing(app) ? undefined : seamAt(app.state.garment, x);
  if (sewn) {
    pickSeam(app, sewn.id, keys.shift);
  } else if (keys.shift || sewFirst) {
    // One edge, then Shift: the edge already picked is a whole side by itself.
    if (sewFrom && !sewFirst) app.setUi({ sewFirst: [sewFrom], sewFrom: null, sewRow: [x] });
    else app.setUi({ sewRow: [...sewRow, x] });
  } else if (!sewFrom) {
    app.setUi({ sewFrom: x });
  } else if (same(sewFrom, x) && meet(sewFrom.span, x.span)) {
    app.setUi({ sewFrom: null });
  } else if (app.ui.sewPleats) {
    // The second edge is the pleated one: it is sewn fold by fold.
    const made = app.run<{ seams: number[] }>('seam.add-pleats', { ...side([sewFrom], 'a'), ...side([x], 'b'), flip: flipOf(sewFrom, x, keys.alt) });
    app.setUi({ sewFrom: null, selection: made?.seams[0] !== undefined ? { kind: 'seam', id: made.seams[0] } : app.ui.selection, also: [] });
  } else {
    const made = app.run<{ seam: number }>('seam.add', {
      pattern_a: sewFrom.pattern,
      point_a: sewFrom.point,
      from_a: sewFrom.span[0],
      to_a: sewFrom.span[1],
      pattern_b: x.pattern,
      point_b: x.point,
      from_b: x.span[0],
      to_b: x.span[1],
      flip: flipOf(sewFrom, x, keys.alt),
    });
    app.setUi({ sewFrom: null, selection: made ? { kind: 'seam', id: made.seam } : app.ui.selection, also: [] });
  }
}

/** Selects a seam; with Shift, adds it to those selected or takes it away. */
export function pickSeam(app: App, id: number, more: boolean): void {
  const s = app.ui.selection;
  const also = app.ui.also;
  if (!more || s?.kind !== 'seam') app.setUi({ selection: { kind: 'seam', id }, also: [], sewFrom: null });
  else if (s.id !== id) app.setUi({ also: also.includes(id) ? also.filter((x) => x !== id) : [...also, id], sewFrom: null });
}

/** The seams that are selected, the one chosen first in front. */
export function chosenSeams(app: App): number[] {
  const s = app.ui.selection;
  return s?.kind === 'seam' ? [s.id, ...app.ui.also] : [];
}

/** Does something to every seam that is selected. */
export function toSeams(app: App, command: string, args: Record<string, unknown> = {}): void {
  const [seam, ...also] = chosenSeams(app);
  if (seam !== undefined) app.run(command, { seam, ...(also.length > 0 ? { also } : {}), ...args });
}

/** Enter with the sewing tool: the side being picked is complete. Returns whether there was one. */
export function finishRow(app: App): boolean {
  const { sewRow, sewFirst } = app.ui;
  if (sewRow.length === 0) return false;
  if (!sewFirst) {
    app.setUi({ sewFirst: sewRow, sewRow: [] });
    return true;
  }
  const made = app.ui.sewPleats
    ? app.run<{ seams: number[] }>('seam.add-pleats', { ...side(sewFirst, 'a'), ...side(sewRow, 'b') })?.seams[0]
    : app.run<{ seam: number }>('seam.add-row', { ...side(sewFirst, 'a'), ...side(sewRow, 'b') })?.seam;
  app.setUi({ sewRow: [], sewFirst: null, selection: made !== undefined ? { kind: 'seam', id: made } : app.ui.selection });
  return true;
}

/** What a press on a seam that is selected takes hold of: one of its ends, or all of it. */
export interface SeamGrip {
  seam: number;
  side: 'a' | 'b';
  /** 0 and 1: the ends of the stretch; null: the stretch itself. */
  end: 0 | 1 | null;
  from: number;
  span: [number, number];
}

export function gripSeam(app: App, p: EdgePlace, reach: number): SeamGrip | null {
  for (const id of chosenSeams(app)) {
    const s = app.state.garment.seams.find((x) => x.id === id);
    if (!s) continue;
    for (const [side, edge, span] of [['a', s.a, s.spanA], ['b', s.b, s.spanB]] as const) {
      if (!same(edge, p) || (p.at - span[1]) * p.length > reach || (span[0] - p.at) * p.length > reach) continue;
      const off = [Math.abs(p.at - span[0]) * p.length, Math.abs(p.at - span[1]) * p.length];
      const end = off[0]! <= reach && off[0]! <= off[1]! ? 0 : off[1]! <= reach ? 1 : null;
      return { seam: id, side, end, from: p.at, span: [...span] };
    }
  }
  return null;
}

/** The stretch a seam has after its grip was taken to another place. */
export function grippedSpan(g: GarmentData, grip: SeamGrip, p: EdgePlace, reach: number): [number, number] {
  const [a, b] = grip.span;
  if (grip.end === null) {
    const by = Math.max(-a, Math.min(1 - b, p.at - grip.from));
    const at = snapAt(g, { ...p, at: a + by }, reach);
    return at + b - a <= 1 ? [at, at + b - a] : [a + by, b + by];
  }
  const at = snapAt(g, p, reach);
  const least = Math.max(0.01, 2 / p.length);
  return grip.end === 0 ? [Math.min(at, b - least), b] : [a, Math.max(at, a + least)];
}

export function moveGrip(app: App, grip: SeamGrip, p: EdgePlace, reach: number, gesture: string): void {
  const [from, to] = grippedSpan(app.state.garment, grip, p, reach);
  app.run('seam.move', { seam: grip.seam, side: grip.side, from, to, gesture }, true);
}
