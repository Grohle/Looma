// Trims as the interface handles them: what the engine says of them, the tools that put them on, and
// what a click or a drag on an edge means, the same on the table and in the fitting room.

import type { App } from './app';
import type { EdgeRef, GarmentData, PatternData } from './engine';

export type StyleKind = 'button' | 'buttonhole' | 'snap' | 'topstitch' | 'zipper' | 'puckering';
/** In the engine's order: a default style's number depends on it. */
export const STYLE_KINDS: StyleKind[] = ['button', 'buttonhole', 'snap', 'topstitch', 'zipper', 'puckering'];
export type Part = 'button' | 'buttonhole' | 'stud' | 'socket';

export interface ButtonStyle {
  id: number;
  name: string;
  item: string;
  shape: 'flat' | 'rimmed' | 'dome' | 'square' | 'toggle';
  width: number;
  thickness: number;
  holes: number;
  thread: 'cross' | 'parallel' | 'square';
  color: string;
  shine: number;
  threadColor: string | null;
  weight: number;
  link: boolean;
}

export interface HoleStyle {
  id: number;
  name: string;
  shape: 'straight' | 'rounded' | 'keyhole';
  size: number;
  band: number;
  color: string;
}

export interface SnapStyle {
  id: number;
  name: string;
  item: string;
  width: number;
  spacing: number;
  color: string;
  weight: number;
}

export interface StitchStyle {
  id: number;
  name: string;
  kind: 'run' | 'zigzag' | 'overlock' | 'bars';
  preset: string | null;
  length: number;
  space: number;
  thread: number;
  width: number;
  rows: number;
  gap: number;
  offset: number;
  color: string;
  face: 'front' | 'back' | 'both';
}

export interface ZipStyle {
  id: number;
  name: string;
  item: string;
  supplier: string;
  teeth: 'plastic' | 'nylon' | 'metal';
  gauge: number;
  tape: number;
  slider: number;
  puller: number;
  stopper: number;
  color: string;
  tapeColor: string;
  pullColor: string;
  /** Grams of the slider, the puller and each stopper. */
  weights: [number, number, number];
  /** Names of the tape, teeth, slider, puller and stoppers. */
  parts: [string, string, string, string, string];
}

export interface Fastener {
  id: number;
  part: Part;
  pattern: number;
  at: [number, number];
  style: number;
  angle: number;
  back: boolean;
  lift: number;
  bind: number;
  active: boolean;
  frozen: boolean;
  fastenedTo: number | null;
  row: { group: number; point: number; share: number; inset: number } | null;
}

export interface Run {
  pattern: number;
  from: number;
  fromAt: number;
  to: number;
  toAt: number;
}

export interface Topstitch {
  id: number;
  run: Run;
  style: number;
  lift: number;
  corner: 'square' | 'curved';
  extend: [boolean, boolean];
  otherSide: boolean;
}

export interface Piping {
  id: number;
  name: string;
  item: string;
  run: Run;
  width: number;
  fabric: number;
  fineness: number;
  capped: boolean;
  hidden: boolean;
  /** A tube of its fabric in the cloth; off, only drawn along its edge. */
  active: boolean;
  frozen: boolean;
}

export interface Binding {
  id: number;
  name: string;
  run: Run;
  cover: 'under' | 'over' | 'both';
  width: number;
  fabric: number;
  fineness: number;
  topstitch: number | null;
  /** A strip of its fabric in the cloth; off, only drawn along its edge. */
  active: boolean;
  frozen: boolean;
  /** As a share of its edge. */
  length: number;
  /** Degrees between its length and the warp. */
  grain: number;
  gap: number;
}

export interface Zipper {
  id: number;
  a: Run;
  b: Run;
  style: number;
  flip: boolean;
  slider: number;
  reverse: boolean;
  otherSide: boolean;
  active: boolean;
  frozen: boolean;
  /** Slider, puller and stoppers not shown. */
  hide: [boolean, boolean, boolean];
}

export interface PuckerStyle {
  id: number;
  name: string;
  look: 'cotton' | 'denim' | 'leather' | 'nylon' | 'polyester';
  width: number;
  density: number;
  intensity: number;
  face: 'front' | 'back' | 'both';
}

export interface Pucker {
  id: number;
  name: string;
  run: Run;
  style: number;
  extend: [boolean, boolean];
  offset: number;
  within: boolean;
  lift: number;
  sides: 'one' | 'other' | 'both';
}

export interface Glue {
  id: number;
  name: string;
  piece: number;
  base: number;
  shape: number | null;
  strength: number;
  thickness: number;
  flip: [boolean, boolean];
}

/** What some pieces enclose, measured once into a mesh of its own. */
export interface Volume {
  id: number;
  name: string;
  patterns: number[];
  /** As measured, and now at its scale. */
  litres: number;
  now: number;
  scale: number;
  target: number | null;
  tolerance: number;
  percent: boolean;
  within: boolean | null;
}

/** A cord through holes of the pieces, in order; the cord is a piece of the garment. */
export interface Lacing {
  id: number;
  name: string;
  piece: number;
  holes: { pattern: number; line: number; reversed: boolean; at: number }[];
  curvature: number;
  width: number;
  tail: number;
}

export interface TrimsData {
  buttonStyles: ButtonStyle[];
  buttonholeStyles: HoleStyle[];
  snapStyles: SnapStyle[];
  topstitchStyles: StitchStyle[];
  zipperStyles: ZipStyle[];
  puckeringStyles: PuckerStyle[];
  fasteners: Fastener[];
  topstitches: Topstitch[];
  pipings: Piping[];
  bindings: Binding[];
  zippers: Zipper[];
  puckering: Pucker[];
  glues: Glue[];
  volumes: Volume[];
  lacings: Lacing[];
  hideButtons: boolean;
  hidePiping: boolean;
  hideTopstitches: boolean;
  hidePuckering: boolean;
}

/** The lines the table draws trims along, in each pattern's own coordinates. */
export interface TrimLine {
  kind: RunKind | 'zipper' | 'glue';
  id: number;
  pattern: number;
  lines: number[][];
}

export interface TrimRange {
  kind: string;
  id: number;
  firstTriangle: number;
  triangles: number;
  color: string;
  shine: number;
  /** Whose colour it is in a colourway, and which of its colours. */
  item: number;
  slot: number;
}

export type RunKind = 'topstitch' | 'piping' | 'binding' | 'puckering';
export type TrimKind = 'fastener' | RunKind | 'zipper' | 'glue' | 'lacing';

export interface TrimSelection {
  kind: 'trim';
  of: TrimKind;
  ids: number[];
}

export interface StyleSelection {
  kind: 'trimStyle';
  of: StyleKind;
  id: number;
}

/** What the trims tool does with a click. */
export const TRIM_TOOLS = ['move', 'button', 'buttonhole', 'stud', 'socket', 'fasten', 'topstitch', 'seam', 'piping', 'binding', 'zipper', 'pucker', 'pucker-seam', 'glue', 'lace'] as const;
export type TrimTool = (typeof TRIM_TOOLS)[number];

/** A place on an edge: the edge, and how far along it (0 to 1). */
export interface EdgePlace extends EdgeRef {
  at: number;
}

/** A stretch of edges, from a place to a place the way they run. */
export interface RunArgs extends Record<string, unknown> {
  pattern: number;
  point: number;
  from: number;
  to_point: number;
  to: number;
}

export interface TrimUi {
  tool: TrimTool;
  /** The style of each kind that new trims are given. */
  style: Record<StyleKind, number>;
  /** What is waiting for its other half: buttons to fasten, or the first side of a zipper. */
  fasten: number[];
  zip: RunArgs | null;
  /** The holes picked for a cord, in order, waiting for the last. */
  lace: number[];
  /** Buttons waiting to be put down by a click. */
  paste: { ids: number[]; mirror: boolean } | null;
  /** Which distances to the edges are shown for a selected button. */
  measure: { left: boolean; right: boolean; up: boolean; down: boolean };
}

export function freshTrimUi(): TrimUi {
  return {
    tool: 'button',
    style: { button: 0, buttonhole: 0, snap: 0, topstitch: 0, zipper: 0, puckering: 0 },
    fasten: [],
    zip: null,
    lace: [],
    paste: null,
    measure: { left: false, right: false, up: false, down: false },
  };
}

export function stylesOf(trims: TrimsData, kind: StyleKind): { id: number; name: string }[] {
  return { button: trims.buttonStyles, buttonhole: trims.buttonholeStyles, snap: trims.snapStyles, topstitch: trims.topstitchStyles, zipper: trims.zipperStyles, puckering: trims.puckeringStyles }[kind];
}

/** What the engine calls the default style of the first kind where things need a number of their own. */
const DEFAULT_ITEMS = 2 ** 32 - 17;

/** The style a colourway or a price names, if it is one. */
export function styleOfItem(trims: TrimsData, item: number): { kind: StyleKind; id: number; name: string } | null {
  const first = STYLE_KINDS[item - DEFAULT_ITEMS];
  if (first) return { kind: first, ...stylesOf(trims, first)[0]! };
  for (const kind of STYLE_KINDS) {
    const s = stylesOf(trims, kind).find((x) => x.id === item && x.id !== 0);
    if (s) return { kind, ...s };
  }
  return null;
}

export function kindOfPart(part: Part): StyleKind {
  return part === 'stud' || part === 'socket' ? 'snap' : part;
}

/** Everything of a kind that can be selected. */
export function itemsOf(trims: TrimsData, kind: TrimKind): { id: number }[] {
  return { fastener: trims.fasteners, topstitch: trims.topstitches, piping: trims.pipings, binding: trims.bindings, zipper: trims.zippers, puckering: trims.puckering, glue: trims.glues, lacing: trims.lacings }[kind];
}

/** Whether a selection of trims, or of a style of them, is no longer there. */
export function trimGone(g: GarmentData, s: TrimSelection | StyleSelection): boolean {
  if (s.kind === 'trimStyle') return !stylesOf(g.trims, s.of).some((x) => x.id === s.id);
  const there = itemsOf(g.trims, s.of);
  return s.ids.length === 0 || !s.ids.every((id) => there.some((x) => x.id === id));
}

/** Keeps the trims part of the interface's state to what there still is. */
export function tidyTrimUi(g: GarmentData, ui: TrimUi): void {
  for (const kind of STYLE_KINDS) if (!stylesOf(g.trims, kind).some((s) => s.id === ui.style[kind])) ui.style[kind] = 0;
  const there = (id: number) => g.trims.fasteners.some((f) => f.id === id);
  ui.fasten = ui.fasten.filter(there);
  if (ui.paste && !ui.paste.ids.every(there)) ui.paste = null;
}

export function setTrim(app: App, patch: Partial<TrimUi>): void {
  app.setUi({ trim: { ...app.ui.trim, ...patch } });
}

/** A trims tool taken in hand, whatever was half done left. */
export function takeTrimTool(app: App, tool: TrimTool): void {
  app.setUi({ tool: 'trim', tab: 'trims', layout: app.ui.layout, trim: { ...app.ui.trim, tool, fasten: [], zip: null, paste: null } });
}

/** Puts down whatever the trims tool has half done. Returns whether there was something. */
export function cancelTrim(app: App): boolean {
  const { fasten, zip, paste, lace } = app.ui.trim;
  if (fasten.length === 0 && !zip && !paste && lace.length === 0) return false;
  setTrim(app, { fasten: [], zip: null, paste: null, lace: [] });
  return true;
}

/** The hole of a piece at a place on the table, if there is one: a closed line inside that cuts it away. */
export function holeAt(app: App, q: [number, number], fromTable: (p: PatternData, q: [number, number]) => [number, number]): { pattern: number; line: number } | null {
  for (const p of app.state.garment.patterns) {
    const at = fromTable(p, q);
    const shape = app.state.shapes.find((s) => s.pattern === p.id);
    for (const l of p.inner ?? []) {
      if (!l.hole || !l.closed) continue;
      const ring = (shape?.inner.find((i) => i.line === l.id)?.edges ?? []).flatMap((e) => {
        const out: [number, number][] = [];
        for (let i = 0; i + 1 < e.length; i += 2) out.push([e[i]!, e[i + 1]!]);
        return out;
      });
      if (ring.length > 2 && insidePolygon(at, ring)) return { pattern: p.id, line: l.id };
    }
  }
  return null;
}

function insidePolygon(q: [number, number], ring: [number, number][]): boolean {
  let inside = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [a, b] = [ring[i]!, ring[j]!];
    if (a[1] > q[1] !== b[1] > q[1] && q[0] < ((b[0] - a[0]) * (q[1] - a[1])) / (b[1] - a[1]) + a[0]) inside = !inside;
  }
  return inside;
}

/** The hole of a piece whose rim a place on it is near, within a third of the hole's size again. */
export function holeNear(app: App, pattern: number, x: number, y: number): number | null {
  const p = app.state.garment.patterns.find((q) => q.id === pattern);
  const shape = app.state.shapes.find((s) => s.pattern === pattern);
  let best: { line: number; d: number } | null = null;
  for (const l of p?.inner ?? []) {
    if (!l.hole || !l.closed) continue;
    const flat = (shape?.inner.find((i) => i.line === l.id)?.edges ?? []).flat();
    const xs = flat.filter((_, i) => i % 2 === 0);
    const ys = flat.filter((_, i) => i % 2 === 1);
    if (xs.length < 3) continue;
    const [cx, cy] = [xs.reduce((a, v) => a + v, 0) / xs.length, ys.reduce((a, v) => a + v, 0) / ys.length];
    const r = Math.max(...xs.map((v, i) => Math.hypot(v - cx, ys[i]! - cy)));
    const d = Math.hypot(x - cx, y - cy);
    if (d < r * 1.35 + 4 && (!best || d < best.d)) best = { line: l.id, d };
  }
  return best?.line ?? null;
}

/** A click with the lacing tool on a hole: picked next; on the last one picked again, the cord is made. */
export function laceAt(app: App, line: number): void {
  const { lace } = app.ui.trim;
  if (lace.at(-1) === line) {
    finishLace(app);
    return;
  }
  if (lace.includes(line)) return;
  setTrim(app, { lace: [...lace, line] });
}

/** Enter with the lacing tool: the cord goes through the holes picked, in order. */
export function finishLace(app: App): boolean {
  const { lace } = app.ui.trim;
  if (app.ui.tool !== 'trim' || app.ui.trim.tool !== 'lace' || lace.length === 0) return false;
  const made = lace.length > 1 ? app.run<{ lacing: number }>('lacing.add', { holes: lace }) : null;
  setTrim(app, { lace: [] });
  if (made) app.setUi({ selection: { kind: 'trim', of: 'lacing', ids: [made.lacing] } });
  return true;
}

/** The lacing a piece is the cord of. */
export function lacingOf(app: App, pattern: number): Lacing | undefined {
  return app.state.garment.trims.lacings.find((l) => l.piece === pattern);
}

// ---- edges ------------------------------------------------------------------------------------

/** The edges of the path (the outline or a line inside) that one is on, in order, with their lengths. */
function pathOf(app: App, pattern: PatternData, point: number): { ids: number[]; lengths: number[]; closed: boolean } | null {
  const shape = app.state.shapes.find((s) => s.pattern === pattern.id);
  const length = (flat: number[]) => {
    let total = 0;
    for (let i = 2; i + 1 < flat.length; i += 2) total += Math.hypot(flat[i]! - flat[i - 2]!, flat[i + 1]! - flat[i - 1]!);
    return total;
  };
  if (!shape) return null;
  if (pattern.points.some((p) => p.id === point)) return { ids: pattern.points.map((p) => p.id), lengths: shape.edges.map(length), closed: true };
  for (const line of pattern.inner ?? []) {
    const edges = shape.inner.find((x) => x.line === line.id)?.edges ?? [];
    const ids = line.points.slice(0, edges.length).map((p) => p.id);
    if (ids.includes(point)) return { ids, lengths: edges.map(length), closed: line.closed };
  }
  return null;
}

/** The stretch between two places of one path, the shorter way round; null when they are on two. */
export function runBetween(app: App, a: EdgePlace, b: EdgePlace): RunArgs | null {
  const pattern = app.state.garment.patterns.find((p) => p.id === a.pattern);
  const path = pattern && a.pattern === b.pattern ? pathOf(app, pattern, a.point) : null;
  if (!path || !path.ids.includes(b.point)) return null;
  const along = (x: EdgePlace) => {
    const i = path.ids.indexOf(x.point);
    return path.lengths.slice(0, i).reduce((s, l) => s + l, 0) + path.lengths[i]! * x.at;
  };
  const total = path.lengths.reduce((s, l) => s + l, 0);
  const ahead = along(b) - along(a);
  const forward = path.closed ? (((ahead % total) + total) % total) * 2 <= total : ahead >= 0;
  const [from, to] = forward ? [a, b] : [b, a];
  return { pattern: a.pattern, point: from.point, from: from.at, to_point: to.point, to: to.at };
}

export function wholeEdge(e: EdgeRef): RunArgs {
  return { pattern: e.pattern, point: e.point, from: 0, to_point: e.point, to: 1 };
}

/** A stretch of edge was pointed at with the tool in hand: the trim it asks for is put there. */
export function trimAlong(app: App, run: RunArgs): void {
  const { tool, style, zip } = app.ui.trim;
  const chosen = (of: TrimKind, id: number | undefined) => id !== undefined && app.setUi({ selection: { kind: 'trim', of, ids: [id] } });
  if (tool === 'topstitch') chosen('topstitch', app.run<{ topstitch: number }>('topstitch.add', { ...run, style: style.topstitch })?.topstitch);
  else if (tool === 'piping') chosen('piping', app.run<{ piping: number }>('piping.add', run)?.piping);
  else if (tool === 'binding') chosen('binding', app.run<{ binding: number }>('binding.add', run)?.binding);
  else if (tool === 'seam') topstitchSeam(app, run);
  else if (tool === 'pucker') chosen('puckering', app.run<{ puckering: number }>('puckering.add', { ...run, style: style.puckering })?.puckering);
  else if (tool === 'pucker-seam') topstitchSeam(app, run, 'puckering');
  else if (tool === 'zipper' && !zip) setTrim(app, { zip: run });
  else if (tool === 'zipper' && zip) {
    const half = (r: RunArgs, side: 'a' | 'b') => ({ [`pattern_${side}`]: r.pattern, [`point_${side}`]: r.point, [`from_${side}`]: r.from, [`to_${side}`]: r.to });
    const made = app.run<{ zipper: number }>('zipper.add', { ...half(zip, 'a'), ...half(run, 'b'), style: style.zipper });
    setTrim(app, { zip: null });
    chosen('zipper', made?.zipper);
  }
}

/** Along the seam a stretch of edge is sewn with, on both its sides: topstitches, or puckering. */
function topstitchSeam(app: App, run: RunArgs, of: 'topstitch' | 'puckering' = 'topstitch'): void {
  const on = (e: EdgeRef) => e.pattern === run.pattern && e.point === run.point;
  const middle = run.to_point === run.point ? (run.from + run.to) / 2 : run.from;
  const inside = (span: [number, number]) => middle >= span[0] - 1e-3 && middle <= span[1] + 1e-3;
  const seam = app.state.garment.seams.find((s) => (on(s.a) && inside(s.spanA)) || (on(s.b) && inside(s.spanB)));
  if (!seam) return;
  const first = on(seam.a) && inside(seam.spanA);
  const span = first ? seam.spanA : seam.spanB;
  const share = (v: number) => {
    const u = Math.max(0, Math.min(1, (v - span[0]) / (span[1] - span[0])));
    return first || seam.flip ? u : 1 - u;
  };
  const args = { seam: seam.id, from: share(run.from), to: share(run.to_point === run.point ? run.to : 1), style: app.ui.trim.style[of] };
  const made = of === 'topstitch' ? app.run<{ topstitches: number[] }>('topstitch.add-seam', args)?.topstitches : app.run<{ puckering: number[] }>('puckering.add-seam', args)?.puckering;
  if (made) app.setUi({ selection: { kind: 'trim', of, ids: made } });
}

/** Tools that work along edges. */
export function followsEdges(tool: TrimTool): boolean {
  return tool === 'topstitch' || tool === 'seam' || tool === 'piping' || tool === 'binding' || tool === 'zipper' || tool === 'pucker' || tool === 'pucker-seam';
}

/** Tools that put something at a point. */
export function placedPart(tool: TrimTool): Part | null {
  return tool === 'button' || tool === 'buttonhole' || tool === 'stud' || tool === 'socket' ? tool : null;
}

// ---- buttons ----------------------------------------------------------------------------------

/** A click on a piece with one of the tools that put things down. */
export function placeAt(app: App, pattern: number, x: number, y: number): void {
  const { tool, style, paste } = app.ui.trim;
  if (paste) {
    const made = app.run<{ fasteners: number[] }>('fastener.paste', { fasteners: paste.ids, pattern, x, y, mirror: paste.mirror });
    if (made) app.setUi({ selection: { kind: 'trim', of: 'fastener', ids: made.fasteners }, trim: { ...app.ui.trim, paste: null } });
    return;
  }
  const part = placedPart(tool);
  if (!part) return;
  const command = part === 'stud' || part === 'socket' ? 'snap.add' : `${part}.add`;
  const made = app.run<{ fastener: number }>(command, { pattern, x, y, style: style[kindOfPart(part)], ...(command === 'snap.add' ? { part } : {}) });
  if (made) app.setUi({ selection: { kind: 'trim', of: 'fastener', ids: [made.fastener] } });
}

/** A click with the glue tool on a piece: it is glued where it lies over another on the table. */
export function glueAt(app: App, pattern: number, x: number, y: number): void {
  const made = app.run<{ glue: number }>('glue.add', { pattern, x, y });
  if (made) app.setUi({ selection: { kind: 'trim', of: 'glue', ids: [made.glue] } });
}

/** Those made in one row with a fastener, or it alone. */
export function groupOf(trims: TrimsData, id: number): number[] {
  const group = trims.fasteners.find((f) => f.id === id)?.row?.group;
  return group === undefined ? [id] : trims.fasteners.filter((f) => f.row?.group === group).map((f) => f.id);
}

/** A click on a fastener to select it: a row is selected whole, and a second click narrows it to one. */
export function pickFastener(app: App, id: number, more: boolean): void {
  const s = app.ui.selection;
  const now = s?.kind === 'trim' && s.of === 'fastener' ? s.ids : [];
  const group = groupOf(app.state.garment.trims, id);
  if (more) {
    const ids = group.every((x) => now.includes(x)) ? now.filter((x) => !group.includes(x)) : [...new Set([...now, ...group])];
    app.setUi({ selection: ids.length > 0 ? { kind: 'trim', of: 'fastener', ids } : null });
    return;
  }
  const whole = now.length === group.length && group.every((x) => now.includes(x));
  if (now.includes(id) && !(whole && group.length > 1)) return;
  app.setUi({ selection: { kind: 'trim', of: 'fastener', ids: whole && group.length > 1 ? [id] : group } });
}

/** A click on a fastener with the fastening tool: undoes a pair, or takes one half and then its other. */
export function fastenAt(app: App, id: number): void {
  const { fasteners } = app.state.garment.trims;
  const f = fasteners.find((x) => x.id === id);
  if (!f) return;
  const waiting = app.ui.trim.fasten;
  const first = fasteners.find((x) => x.id === waiting[0]);
  const held = f.fastenedTo !== null || fasteners.some((x) => x.fastenedTo === id);
  if (waiting.length === 0 && held) app.run('fastener.unfasten', { fasteners: [id] });
  else if (!first || first.part === f.part) setTrim(app, { fasten: [id] });
  else if (app.run('fastener.fasten', { fasteners: waiting, to: [id] })) setTrim(app, { fasten: [] });
}

/** A box drawn with the fastening tool: what is in it comes undone if all of it is fastened, or waits. */
export function fastenBox(app: App, ids: number[]): void {
  const { fasteners } = app.state.garment.trims;
  const inside = fasteners.filter((f) => ids.includes(f.id));
  const held = inside.filter((f) => f.fastenedTo !== null || fasteners.some((x) => x.fastenedTo === f.id));
  if (inside.length === 0) return;
  if (held.length === inside.length) app.run('fastener.unfasten', { fasteners: ids });
  else setTrim(app, { fasten: inside.filter((f) => f.part === inside[0]!.part).map((f) => f.id) });
}

/** Delete: what is selected goes. */
export function deleteTrims(app: App, s: TrimSelection): void {
  if (s.of === 'fastener') app.run('fastener.delete', { fasteners: s.ids });
  else if (s.of === 'topstitch') app.run('topstitch.delete', { topstitches: s.ids });
  else if (s.of === 'puckering') app.run('puckering.delete', { puckering: s.ids });
  else if (s.of === 'glue') for (const glue of s.ids) app.run('glue.delete', { glue });
  else if (s.of === 'lacing') for (const lacing of s.ids) app.run('lacing.delete', { lacing });
  else for (const id of s.ids) app.run(`${s.of}.delete`, { [s.of]: id });
}
