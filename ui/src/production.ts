// What the engine says of colourways, sizes, measures and the marker, as data, and the questions the
// table and the production panel ask it. Nothing is worked out here.

import type { App } from './app';

export const BENCHES = ['colors', 'sizes', 'measures', 'materials', 'pieces'] as const;
export type Bench = (typeof BENCHES)[number];
export const MEASURE_MODES = ['point', 'along', 'edges', 'add', 'move'] as const;
export type MeasureMode = (typeof MEASURE_MODES)[number];

export interface LookData {
  item: number;
  color: string;
  /** The other colours of a trim. */
  more?: (string | null)[];
}

export interface ColorwayData {
  id: number;
  name: string;
  looks: LookData[];
}

export interface SizeData {
  id: number;
  name: string;
  show: boolean;
}

export interface SizeGroupData {
  id: number;
  name: string;
  show: boolean;
  base: number;
  edited: number;
  sizes: SizeData[];
}

export interface GradedData {
  pattern: number;
  group: number;
  rules: { point: number; moves: [number, [number, number]][] }[];
  notches: { notch: number; mode: 'ratio' | 'fixed' | 'fixed-start'; reverse: boolean; moves: [number, number][] }[];
  stack?: { on: string; axes: 'xy' | 'x' | 'y'; point: number; to: number };
}

export interface PomData {
  id: number;
  name: string;
  folder: number;
  taken: 'straight' | 'along' | 'xy';
  counted: boolean;
  onCloth: boolean;
  plus: number;
  minus: number;
  formula: string;
  listed: boolean;
}

export interface MarkerData {
  ways: '1-way' | '2-way' | '4-way';
  lean: number;
  buffer: [number, number, number, number];
  maxLength: number;
  bundle: boolean;
  bySize: boolean;
  costing: boolean;
  sewingLine: boolean;
  shrink: boolean;
  across: boolean;
  garments: number;
  amounts: [number, number][];
}

/** Absent lists are empty ones: the engine writes only what is set. */
export interface ProductionData {
  colorways?: ColorwayData[];
  colorway?: number;
  linked?: number[];
  sizeGroups?: SizeGroupData[];
  graded?: GradedData[];
  worn?: number[];
  pairs?: { id: number; sizes: [number, number][]; body?: { label: string } }[];
  folders?: { id: number; name: string }[];
  measures?: PomData[];
  pieces?: { pattern: number; number: string; description: string; mirror: 'none' | 'horizontal' | 'vertical'; lay: MarkerRow['lay']; layTurn: number; lean: number | null; motif: MarkerRow['motif']; onFold: MarkerRow['onFold']; foldEdge: number }[];
  versions?: { id: number; name: string; pattern: { id: number } }[];
  rolls?: { fabric: number; width: number; shrinkWeft: number; shrinkWarp: number; description: string; ways: '1-way' | '2-way' | '4-way' | null; selvedge: number; length: number; layers: number; repeat: [number, number]; fold: RollFold; idle: boolean }[];
  /** Other rolls of a fabric, and what was left of them. */
  bolts?: { id: number; fabric: number; name: string; width: number; length: number; shape: [number, number][]; used: boolean }[];
  remnants?: { id: number; fabric: number; bolt: number; name: string; shape: [number, number][] }[];
  /** Lines drawn on open fabric by which it is folded. */
  folds?: FoldData[];
  marker?: MarkerData;
  costs?: { item: number; unit: string; price: number }[];
}

export const MARKER: MarkerData = { ways: '2-way', lean: 0, buffer: [0, 0, 0, 0], maxLength: 0, bundle: false, bySize: false, costing: false, sewingLine: false, shrink: false, across: true, garments: 1, amounts: [] };

export interface NestSize {
  size: number;
  name: string;
  base: boolean;
  shown: boolean;
  outline: number[];
  corners: number[];
  lengths: number[];
  area: number;
}

export interface Nest {
  pieces: { pattern: number; group: number; sizes: NestSize[] }[];
}

export interface PomRow {
  id: number;
  values: (number | null)[];
  wanted: (number | null)[];
  right: (boolean | null)[];
  garment: number | null;
  x?: number;
  y?: number;
  lines: { pattern: number; line: number[] }[];
  places: { run: number; index: number; pattern: number; at: [number, number]; joined: boolean }[];
}

export interface PomTable {
  columns: { size: number; name: string }[];
  rows: PomRow[];
  totals: { folder: number; values: number[] }[];
}

/** A roll of a fabric, or what is left of one, and how much of it is taken. */
/** How a fabric is laid: open, doubled, or with both selvedges to the middle. */
export const ROLL_FOLDS = ['open', 'one', 'both'] as const;
export type RollFold = (typeof ROLL_FOLDS)[number];

export interface FoldData {
  id: number;
  fabric: number;
  bolt: number;
  from: [number, number];
  to: [number, number];
}

export interface BoltLaid {
  /** Where the selvedges meet, with both at the middle: nothing lies across it. */
  wall: [number, number] | null;
  bolt: number;
  name: string;
  width: number;
  available: number;
  length: number;
  /** Where across it pieces can lie. */
  from: number;
  to: number;
  placed: number;
  shape: number[];
}

/** A piece in a size: how many the marker is for, how many are laid, and how it may lie. */
export interface MarkerRow {
  pattern: number;
  size: number;
  sizeName: string;
  name: string;
  fabric: number;
  wanted: number;
  placed: number;
  width: number;
  height: number;
  lay: 'fabric' | '1-way' | '2-way' | '4-way' | 'bias' | 'free';
  layTurn: number;
  lean: number | null;
  motif: 'none' | 'along' | 'across' | 'both';
  onFold: 'no' | 'middle' | 'edge';
  /** On doubled fabric: each cut gives two that are wanted, which other hand comes with it, or that the second is not. */
  pairs: boolean;
  with: string | null;
  wasted: boolean;
  /** Folds are drawn, and none of them runs as its grain asks for. */
  noFold: boolean;
  outline: number[];
}

export interface MarkerReport {
  fabrics: { fabric: number; width: number; length: number; layers: number; available: number; fold: RollFold; bolts: BoltLaid[]; pieces: number; remnant: number; efficiency: number; placed: number; wanted: number }[];
  pieces: { id: number; fabric: number; pattern: number; name: string; size: string; copy: number; turn: number; locked: boolean; bolt: number; onFold: boolean; ways: number; middle: [number, number, number, number] | null; outline: number[]; sew: number[] }[];
  rows: MarkerRow[];
  overlapping: number[];
  garments: number;
}

export interface BomReport {
  rows: { section: 'fabric' | 'object' | 'elastic' | 'button' | 'snap' | 'topstitch' | 'zipper' | 'piping' | 'binding'; item: number; name: string; note: string; color: string | null; unit: string; price: number; each: number; total: number; costEach: number; costTotal: number; area: number; nested: boolean }[];
  garments: number;
  costEach: number;
  costTotal: number;
  seams: number;
}

export const production = (app: App): ProductionData => app.state.garment.production ?? {};

/** Answers of the engine that cost something, kept until the garment or its drape changes. */
const kept = new Map<string, { at: string; answer: unknown }>();

function ask<T>(app: App, command: string, args: Record<string, unknown> = {}): T | null {
  const key = `${command} ${JSON.stringify(args)}`;
  const at = `${app.state.revision} ${command === 'pom.table' ? (app.state.cloth.seconds ?? 0) : ''}`;
  const known = kept.get(key);
  if (known?.at === at) return known.answer as T;
  try {
    const answer = app.engine.execute<T>(command, args);
    kept.set(key, { at, answer });
    return answer;
  } catch {
    return null;
  }
}

export const nest = (app: App): Nest => ask<Nest>(app, 'grade.nest') ?? { pieces: [] };
export const pomTable = (app: App): PomTable => ask<PomTable>(app, 'pom.table') ?? { columns: [], rows: [], totals: [] };
export const markerReport = (app: App): MarkerReport => ask<MarkerReport>(app, 'marker.report') ?? { fabrics: [], rows: [], pieces: [], overlapping: [], garments: 1 };
export const bomReport = (app: App, colorway?: number): BomReport | null => ask<BomReport>(app, 'bom.report', colorway ? { colorway } : {});

/** The graded piece and the corners its table is about: the selected one, both ends of an edge, and those added with Shift. */
export function gradedChoice(app: App): { graded: GradedData; group: SizeGroupData; points: number[]; edge: number } | null {
  const s = app.ui.selection;
  const p = production(app);
  const pattern = s?.kind === 'pattern' ? s.id : s && 'pattern' in s ? s.pattern : 0;
  const graded = p.graded?.find((g) => g.pattern === pattern);
  const group = p.sizeGroups?.find((g) => g.id === graded?.group);
  const corners = app.state.garment.patterns.find((x) => x.id === pattern)?.points ?? [];
  if (!graded || !group) return null;
  const own = s?.kind === 'point' || s?.kind === 'edge' ? corners.findIndex((x) => x.id === s.point) : -1;
  const points = own < 0 ? [] : s?.kind === 'edge' ? [corners[own]!.id, corners[(own + 1) % corners.length]!.id] : [corners[own]!.id];
  const more = app.ui.alsoPoints.filter((id) => corners.some((x) => x.id === id) && !points.includes(id));
  return { graded, group, points: [...points, ...more], edge: s?.kind === 'edge' ? own : -1 };
}
