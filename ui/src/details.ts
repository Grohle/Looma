// Finished details as the interface handles them: painted edges, seam tapes and bonded interlining,
// in the same language on the pattern table and in the fitting room.

import type { App } from './app';
import type { GarmentData } from './engine';
import { type RunArgs, runBetween, wholeEdge } from './trims';

export type PaintMaterial = 'matte' | 'leather' | 'gloss';
export type TapePreset = 'narrow' | 'plain' | 'wide' | 'heavy';
export type TapeEnd = 'none' | 'outline' | 'tape';
export type BondPreset = 'common' | 'lapel' | 'nonwoven' | 'nonwoven-small' | 'pocket-bone' | 'undercollar' | 'custom';

export interface PaintStyleData {
  id: number;
  name: string;
  color: string;
  material: PaintMaterial;
}

export interface Run {
  pattern: number;
  from: number;
  fromAt: number;
  to: number;
  toAt: number;
}

export interface EdgePaint {
  id: number;
  name: string;
  run: Run;
  style: number;
  /** How far the bead stands out beyond the edge, in millimetres. */
  thickness: number;
  /** 0 square to 1 round. */
  roundness: number;
  /** The paint this one merges into, when layers were sewn and read as one edge. */
  merged: number | null;
}

export interface SeamTape {
  id: number;
  run: Run;
  width: number;
  preset: TapePreset;
  extend: [TapeEnd, TapeEnd];
}

export interface Bond {
  pattern: number;
  shape: number | null;
  preset: BondPreset;
  weight: number;
  stretch: number;
  bend: number;
}

export interface Solidify {
  pattern: number;
  strength: number;
}

export interface DetailsData {
  paintStyles: PaintStyleData[];
  paints: EdgePaint[];
  tapes: SeamTape[];
  bonds: Bond[];
  solidify: Solidify[];
  doubled: number[];
}

/** The lines the table draws of the finished details, in each pattern's own coordinates. */
export interface DetailLine {
  kind: 'paint' | 'tape' | 'bond';
  id: number;
  pattern: number;
  color: string;
  lines: number[][];
}

export interface PaintSelection {
  kind: 'paint';
  ids: number[];
}

export interface TapeSelection {
  kind: 'tape';
  ids: number[];
}

export interface PaintStyleSelection {
  kind: 'paintStyle';
  id: number;
}

export type DetailSelection = PaintSelection | TapeSelection | PaintStyleSelection;

/** What the details tool does with a click. */
export const DETAIL_TOOLS = ['move', 'paint', 'tape'] as const;
export type DetailTool = (typeof DETAIL_TOOLS)[number];

export interface DetailUi {
  tool: DetailTool;
  /** The tape a new one is laid in. */
  tapePreset: TapePreset;
}

export function freshDetailUi(): DetailUi {
  return { tool: 'paint', tapePreset: 'plain' };
}

export function setDetail(app: App, patch: Partial<DetailUi>): void {
  app.setUi({ detail: { ...app.ui.detail, ...patch } });
}

/** A details tool taken in hand, in the details list. */
export function takeDetailTool(app: App, tool: DetailTool): void {
  app.setUi({ tool: 'detail', tab: 'details', layout: app.ui.layout === 'room' ? 'both' : app.ui.layout, detail: { ...app.ui.detail, tool } });
}

/** The style new paint is made with, as the engine has it. */
export function chosenPaintStyle(app: App): number {
  return app.state.detail?.paintStyle ?? 0;
}

export function paintStyleOf(d: DetailsData, id: number): PaintStyleData {
  return d.paintStyles.find((s) => s.id === id) ?? d.paintStyles[0]!;
}

/** Whether a selected paint, tape or paint style is no longer there. */
export function detailGone(g: GarmentData, s: DetailSelection): boolean {
  const d = g.details;
  if (s.kind === 'paintStyle') return !d.paintStyles.some((x) => x.id === s.id);
  if (s.kind === 'paint') return s.ids.length === 0 || !s.ids.every((id) => d.paints.some((x) => x.id === id));
  return s.ids.length === 0 || !s.ids.every((id) => d.tapes.some((x) => x.id === id));
}

/** Keeps the details part of the interface's state to what there still is. */
export function tidyDetailUi(_g: GarmentData, _ui: DetailUi): void {
  // The chosen paint style lives in the session; the engine falls back to the default when its
  // style is deleted, so there is nothing here to put right.
}

// ---- edges ------------------------------------------------------------------------------------

/** A stretch of edge was pointed at with the details tool in hand: paint or a tape goes there. */
export function detailAlong(app: App, run: RunArgs): void {
  const { tool, tapePreset } = app.ui.detail;
  if (tool === 'paint') {
    const made = app.run<{ paint: number }>('edge-paint.add', { ...run, style: chosenPaintStyle(app) });
    if (made) app.setUi({ selection: { kind: 'paint', ids: [made.paint] } });
  } else if (tool === 'tape') {
    const made = app.run<{ tape: number }>('seam-tape.add', { ...run, preset: tapePreset });
    if (made) app.setUi({ selection: { kind: 'tape', ids: [made.tape] } });
  }
}

/** Tools that work along edges. */
export function detailFollowsEdges(tool: DetailTool): boolean {
  return tool === 'paint' || tool === 'tape';
}

/** The tool's click on an edge that is not a drag: the whole edge. */
export function wholeDetail(app: App, run: RunArgs): void {
  detailAlong(app, run);
}

export { runBetween, wholeEdge };

/** The place of a detail line nearest to a point of a piece, with how far it is. */
export function nearestDetailLine(lines: DetailLine[], pattern: number, x: number, y: number): { line: DetailLine; distance: number } | null {
  let best: { line: DetailLine; distance: number } | null = null;
  for (const line of lines) {
    if (line.pattern !== pattern) continue;
    for (const flat of line.lines) {
      for (let i = 0; i + 3 < flat.length; i += 2) {
        const [ax, ay, bx, by] = [flat[i]!, flat[i + 1]!, flat[i + 2]!, flat[i + 3]!];
        const l2 = (bx - ax) ** 2 + (by - ay) ** 2 || 1;
        const u = Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / l2));
        const d = Math.hypot(x - ax - u * (bx - ax), y - ay - u * (by - ay));
        if (!best || d < best.distance) best = { line, distance: d };
      }
    }
  }
  return best;
}

/** A click on a paint or a tape line selects it, or with Shift adds it to (or takes it from) what
 * is selected of its kind; a bond selects what it is fused onto. */
export function pickDetail(app: App, line: DetailLine, more = false): void {
  if (line.kind === 'paint' || line.kind === 'tape') pickDetailId(app, line.kind, line.id, more);
  else if (line.kind === 'bond') {
    const bond = app.state.garment.details.bonds.find((b) => b.pattern === line.pattern && (b.shape ?? b.pattern) === line.id);
    if (bond?.shape != null) app.setUi({ selection: { kind: 'line', pattern: line.pattern, id: bond.shape } });
    else app.setUi({ selection: { kind: 'pattern', id: line.pattern } });
  }
}

/** Selects a paint or a tape; with `more`, adds it to or takes it from what is selected of its kind. */
export function pickDetailId(app: App, kind: 'paint' | 'tape', id: number, more = false): void {
  const s = app.ui.selection;
  const had = more && s?.kind === kind ? s.ids : [];
  const ids = had.includes(id) ? had.filter((x) => x !== id) : [...had, id];
  app.setUi({ selection: ids.length > 0 ? { kind, ids } : null });
}

/** Delete: what is selected goes. */
export function deleteDetails(app: App, s: PaintSelection | TapeSelection): void {
  if (s.kind === 'paint') app.run('edge-paint.delete', { paints: s.ids });
  else app.run('seam-tape.delete', { tapes: s.ids });
}
