// Anchors and handles: the outline of a piece as the pen's tools see it.
//
// The engine gives every edge as Bézier controls (two handles, then for each further span a point
// on the curve and two more; none when straight). This file turns them into anchors, and what a
// gesture does to an anchor or a handle back into the controls of the edges it touches. It holds
// no garment rules: the engine checks and applies.

export type P = [number, number];

/** An edge: the point it starts at, where it starts and ends, and its controls. */
export interface EdgeNodes {
  point: number;
  start: P;
  end: P;
  controls: P[];
  last?: boolean;
}

/** A point the outline passes through. `k` is 0 for a corner (an end of edges, what seams join) and counts the
 *  curve points inside the edge that starts at `point`, from 1. */
export interface Anchor {
  point: number;
  k: number;
  p: P;
  /** The handle that arrives and the one that leaves; null on the side of a straight edge. */
  in: P | null;
  out: P | null;
}

export type Side = 'in' | 'out';

/** New controls for some edges, by the point each starts at. */
export type Change = { point: number; controls: P[] }[];

const add = (a: P, b: P): P => [a[0] + b[0], a[1] + b[1]];
const sub = (a: P, b: P): P => [a[0] - b[0], a[1] - b[1]];
const scale = (a: P, f: number): P => [a[0] * f, a[1] * f];
const mix = (a: P, b: P, t: number): P => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
export const dist = (a: P, b: P): number => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** The edges of a path. The last of an open one is not an edge but its end: both ends in one place, `end` true. */
export function edgesOf(points: { id: number; p: P }[], controls: number[][], closed = true): EdgeNodes[] {
  return points.map((point, i) => {
    if (!closed && i === points.length - 1) return { point: point.id, start: point.p, end: point.p, controls: [], last: true };
    const flat = controls[i] ?? [];
    const list: P[] = [];
    for (let j = 0; j + 1 < flat.length; j += 2) list.push([flat[j]!, flat[j + 1]!]);
    return { point: point.id, start: point.p, end: points[(i + 1) % points.length]!.p, controls: list };
  });
}

/** Every anchor of the outline, in order. */
export function anchorsOf(edges: EdgeNodes[]): Anchor[] {
  return edges.flatMap((edge, i) => {
    const before = edges[(i + edges.length - 1) % edges.length]!;
    const corner: Anchor = { point: edge.point, k: 0, p: edge.start, in: before.controls.at(-1) ?? null, out: edge.controls[0] ?? null };
    const inner: Anchor[] = [];
    for (let k = 1; 3 * k < edge.controls.length; k++) inner.push({ point: edge.point, k, p: edge.controls[3 * k - 1]!, in: edge.controls[3 * k - 2]!, out: edge.controls[3 * k]! });
    return [corner, ...inner];
  });
}

/** A straight edge as a curve that still lies on the line: handles a third of the way in. */
function curved(edge: EdgeNodes): P[] {
  return edge.controls.length > 0 ? [...edge.controls] : [mix(edge.start, edge.end, 1 / 3), mix(edge.start, edge.end, 2 / 3)];
}

/** Handles that sit on their own anchors draw nothing: the edge is straight and is stored so. */
function tidy(edge: EdgeNodes, controls: P[]): P[] {
  return controls.length === 2 && dist(controls[0]!, edge.start) < 0.01 && dist(controls[1]!, edge.end) < 0.01 ? [] : controls;
}

/** Whether the two handles of an anchor run in one line through it. */
export function isSmooth(a: Anchor): boolean {
  if (!a.in || !a.out) return false;
  const [u, v] = [sub(a.in, a.p), sub(a.out, a.p)];
  const [m, n] = [Math.hypot(...u), Math.hypot(...v)];
  return m > 0.01 && n > 0.01 && (u[0] * v[0] + u[1] * v[1]) / (m * n) < -0.999;
}

/** Puts the handles of an anchor where they are told; `undefined` leaves one alone. */
export function setHandles(edges: EdgeNodes[], anchor: Anchor, to: { in?: P; out?: P }): Change {
  const i = edges.findIndex((e) => e.point === anchor.point);
  const edge = edges[i];
  if (!edge) return [];
  if (anchor.k > 0) {
    const controls = [...edge.controls];
    if (to.in) controls[3 * anchor.k - 2] = to.in;
    if (to.out) controls[3 * anchor.k] = to.out;
    return [{ point: edge.point, controls }];
  }
  const change: Change = [];
  if (to.out && !edge.last) {
    // A straight edge gets its first handle: the far one starts on its own anchor, out of the way.
    const controls: P[] = edge.controls.length > 0 ? [...edge.controls] : [edge.start, edge.end];
    controls[0] = to.out;
    change.push({ point: edge.point, controls: tidy(edge, controls) });
  }
  const before = edges[(i + edges.length - 1) % edges.length]!;
  if (to.in && !before.last) {
    const controls: P[] = before.controls.length > 0 ? [...before.controls] : [before.start, before.end];
    controls[controls.length - 1] = to.in;
    change.push({ point: before.point, controls: tidy(before, controls) });
  }
  return change;
}

/** Drags one handle. The opposite one keeps in line with it while the anchor is smooth, unless `alone`. */
export function dragHandle(edges: EdgeNodes[], anchor: Anchor, side: Side, to: P, alone: boolean): Change {
  const other = side === 'in' ? anchor.out : anchor.in;
  if (alone || !other || !isSmooth(anchor)) return setHandles(edges, anchor, side === 'in' ? { in: to } : { out: to });
  const away = sub(anchor.p, to);
  const length = Math.hypot(...away);
  const mirrored = length < 0.01 ? other : add(anchor.p, scale(away, dist(other, anchor.p) / length));
  return setHandles(edges, anchor, side === 'in' ? { in: to, out: mirrored } : { out: to, in: mirrored });
}

/** Moves a curve point that is inside an edge, with its handles. */
export function moveInner(edges: EdgeNodes[], anchor: Anchor, delta: P): Change {
  const edge = edges.find((e) => e.point === anchor.point);
  if (!edge || anchor.k === 0) return [];
  const controls = [...edge.controls];
  for (const j of [3 * anchor.k - 2, 3 * anchor.k - 1, 3 * anchor.k]) controls[j] = add(controls[j]!, delta);
  return [{ point: edge.point, controls }];
}

function spanOf(edge: EdgeNodes, controls: P[], s: number): [P, P, P, P] {
  const all = [edge.start, ...controls, edge.end];
  return [all[3 * s]!, all[3 * s + 1]!, all[3 * s + 2]!, all[3 * s + 3]!];
}

function at([a, b, c, d]: [P, P, P, P], t: number): P {
  const u = 1 - t;
  const w = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t] as const;
  return [a[0] * w[0] + b[0] * w[1] + c[0] * w[2] + d[0] * w[3], a[1] * w[0] + b[1] * w[1] + c[1] * w[2] + d[1] * w[3]];
}

/** The place on an edge nearest to `q`: which span, and how far along it (0 to 1). */
export function locate(edge: EdgeNodes, q: P): { span: number; t: number } {
  const controls = curved(edge);
  let best = { span: 0, t: 0.5 };
  let far = Infinity;
  for (let s = 0; 3 * s < controls.length; s++) {
    const span = spanOf(edge, controls, s);
    for (let n = 0; n <= 60; n++) {
      const d = dist(at(span, n / 60), q);
      if (d < far) {
        far = d;
        best = { span: s, t: n / 60 };
      }
    }
  }
  return best;
}

/** Pulls the curve itself: the place that was grabbed moves by `delta`, the ends stay. */
export function bend(edge: EdgeNodes, grabbed: { span: number; t: number }, delta: P): P[] {
  const controls = curved(edge);
  // Near an anchor a tiny pull would need enormous handles: hold it as if grabbed a little further in.
  const t = Math.max(0.15, Math.min(0.85, grabbed.t));
  const share = scale(delta, 1 / (3 * t * (1 - t)));
  for (const j of [3 * grabbed.span, 3 * grabbed.span + 1]) controls[j] = add(controls[j]!, share);
  return controls;
}

/** Adds a curve point inside an edge without changing its shape; the edge stays one edge. */
export function insertInner(edge: EdgeNodes, place: { span: number; t: number }): P[] {
  const controls = curved(edge);
  const t = Math.max(0.02, Math.min(0.98, place.t));
  const [a, b, c, d] = spanOf(edge, controls, place.span);
  const [ab, bc, cd] = [mix(a, b, t), mix(b, c, t), mix(c, d, t)];
  const [abc, bcd] = [mix(ab, bc, t), mix(bc, cd, t)];
  controls.splice(3 * place.span, 2, ab, abc, mix(abc, bcd, t), bcd, cd);
  return controls;
}

/** Takes a curve point out of its edge; the curve goes from neighbour to neighbour. */
export function removeInner(edge: EdgeNodes, k: number): P[] {
  const controls = [...edge.controls];
  controls.splice(3 * k - 2, 3);
  return controls;
}

/** `q` turned about `from` to the nearest multiple of 45 degrees. */
export function constrain(from: P, q: P): P {
  const d = sub(q, from);
  const angle = (Math.round(Math.atan2(d[1], d[0]) / (Math.PI / 4)) * Math.PI) / 4;
  const along = d[0] * Math.cos(angle) + d[1] * Math.sin(angle);
  return [from[0] + Math.cos(angle) * along, from[1] + Math.sin(angle) * along];
}

/** An anchor being drawn with the pen. */
export interface Drawn {
  p: P;
  in: P;
  out: P;
}

/** The drawn path as `pattern.add-path` and `line.add` take it: anchors, and two handles per edge. */
export function pathArgs(path: Drawn[], closed = true): { points: P[]; handles: P[] } {
  const edges = closed ? path : path.slice(0, -1);
  return { points: path.map((a) => a.p), handles: edges.flatMap((a, i) => [a.out, path[(i + 1) % path.length]!.in]) };
}

/** A cubic as a short polyline, for drawing. */
export function cubicLine(a: P, b: P, c: P, d: P): P[] {
  return Array.from({ length: 25 }, (_, n) => at([a, b, c, d], n / 24));
}
