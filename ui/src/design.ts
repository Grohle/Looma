// Designing in three dimensions: what the tools of the fitting room keep between clicks, and what the
// engine says about the lines drawn on the mannequin. None of it is part of the garment; the garment
// changes only through commands.

import type { App } from './app';
import { CommandError } from './engine';

export type Vec3 = [number, number, number];

/**
 * What a press on the fitting room does while designing: draw on the hanging garment, as it lies or as
 * the camera sees it; pick and change what was drawn there; draw on the mannequin point by point or
 * freehand, rub sketches out, pick and move its points, choose its areas; fold a piece by hand.
 */
export type DesignTool = 'none' | 'pen-garment' | 'base-pen' | 'styleline' | 'edit-garment' | 'pen-avatar' | 'pencil' | 'eraser' | 'edit-avatar' | 'areas' | 'fold';

export type ActiveTool = Exclude<DesignTool, 'none'>;

export const DESIGN_TOOLS: ActiveTool[] = ['pen-garment', 'base-pen', 'styleline', 'edit-garment', 'pen-avatar', 'pencil', 'eraser', 'edit-avatar', 'areas', 'fold'];

/** What a line drawn on the garment becomes. */
export type Becomes = 'baseline' | 'inner' | 'cut' | 'cut-sew';

export interface DesignState {
  tool: DesignTool;
  /** Lines drawn on the mannequin, and on the garment, are drawn on both sides of the body. */
  symmetric: boolean;
  becomes: Becomes;
  /** A line drawn on the mannequin comes out straight when it is laid flat. */
  straight: boolean;
  /** The line of the mannequin picked, and its point. */
  skinLine: number | null;
  skinPoint: number | null;
  /** Areas chosen to be laid flat, by the numbers skin.areas gives them. */
  areas: number[];
  /** How laying flat goes. */
  ease: number;
  darts: boolean;
  merged: boolean;
  /** Sketches into lines: keep the small turns or only the large ones; keep the sketches. */
  detail: 'detailed' | 'rough';
  keepSketch: boolean;
  /** The conversion of the sketches is shown before it is made. */
  guide: boolean;
  /** Size of the eraser, millimetres. */
  eraser: number;
  /** The next click on a line puts a point on it: a corner, or a curve point. */
  adding: 'point' | 'curve' | null;
  /** The camera is to look at the mannequin from the front or the back, for sketching. */
  look: 'front' | 'back' | null;
  /** Pieces copied in the room, to be pasted where the pointer is. */
  copied: number[];
  /** Where sketching looks from; the camera stays there while the pencil or the eraser is in hand. */
  viewpoint: 'front' | 'back';
  /** The pen, the rectangle and the ellipse of the table draw drafts. */
  drafting: boolean;
  /** The draft picked on the table, and its point. */
  draft: number | null;
  draftPoint: number | null;
  /** The next click on the table joins the end picked to another, extends it to a draft, or makes a piece of the area there. */
  draftAction: 'join' | 'trace' | 'reach' | null;
  /** What the fold tool holds: a line inside a piece, or a piece and its edge. */
  fold: { line?: number; pattern?: number; point?: number } | null;
}

export const design: DesignState = {
  tool: 'none',
  symmetric: false,
  becomes: 'baseline',
  straight: false,
  skinLine: null,
  skinPoint: null,
  areas: [],
  ease: 0,
  darts: true,
  merged: false,
  detail: 'detailed',
  keepSketch: false,
  guide: true,
  eraser: 20,
  adding: null,
  look: null,
  viewpoint: 'front',
  copied: [],
  drafting: false,
  draft: null,
  draftPoint: null,
  draftAction: null,
  fold: null,
};

/** Changes what designing keeps, and lets everything that shows it know. */
export function setDesign(app: App, patch: Partial<DesignState>): void {
  Object.assign(design, patch);
  if (patch.tool !== undefined && patch.tool !== 'none') {
    // One tool at a time in the fitting room.
    app.setUi({ roomTool: 'hand' });
  } else {
    app.setUi({});
  }
}

/** The tools that draw on or pick the mannequin. */
export const onAvatar = (tool: DesignTool): boolean => tool === 'pen-avatar' || tool === 'pencil' || tool === 'eraser' || tool === 'edit-avatar' || tool === 'areas';

export interface SkinPoint {
  point: number;
  at: Vec3;
  curve: boolean;
}

export interface SkinLineData {
  line: number;
  name: string;
  kind: 'pen' | 'sketch' | 'tape';
  closed: boolean;
  straight: boolean;
  /** Whether its length is shown. */
  shown: boolean;
  laid: boolean;
  length: number;
  /** x, y, z, x, y, z… */
  path: number[];
  points: SkinPoint[];
}

export interface AreaData {
  area: number;
  size: number;
  round: boolean;
  rims: number[][];
}

export interface SkinHit {
  hit: boolean;
  x?: number;
  y?: number;
  z?: number;
  point?: { line: number; point: number; off: number };
  line?: { line: number; off: number };
  area?: number;
}

export interface ClothHit {
  hit: boolean;
  pattern?: number;
  x?: number;
  y?: number;
  at?: Vec3;
  edge?: { point: number; at: number; off: number };
  line?: { line: number; point: number; at: number; off: number; near?: { point: number; off: number } };
}

/** A query that may be refused; refused, it is nothing. */
export function ask<T>(app: App, command: string, args: Record<string, unknown> = {}): T | null {
  try {
    return app.engine.execute<T>(command, args);
  } catch (error) {
    if (!(error instanceof CommandError)) throw error;
    return null;
  }
}

/** The lines drawn on the mannequin, read again only when the garment changed. */
let lines: { revision: number; list: SkinLineData[] } = { revision: -1, list: [] };
export function skinLines(app: App): SkinLineData[] {
  if (lines.revision !== app.state.revision) {
    const hasAny = ((app.state.garment as unknown as { design?: { lines?: unknown[] } }).design?.lines?.length ?? 0) > 0;
    lines = { revision: app.state.revision, list: hasAny ? (ask<{ lines: SkinLineData[] }>(app, 'skin.list')?.lines ?? []) : [] };
  }
  return lines.list;
}

let areas: { revision: number; list: AreaData[] | null } = { revision: -1, list: null };
/** The areas the lines on the mannequin enclose; null when they cannot be told. */
export function skinAreas(app: App): AreaData[] | null {
  if (areas.revision !== app.state.revision) {
    const any = skinLines(app).some((l) => l.kind === 'pen');
    areas = { revision: app.state.revision, list: any ? (ask<{ areas: AreaData[] }>(app, 'skin.areas')?.areas ?? null) : [] };
  }
  return areas.list;
}

/** The pieces drafted on the table that belong to no pattern, as the garment keeps them. */
export interface DraftData {
  id: number;
  name: string;
  points: { id: number; p: [number, number]; curve?: [number, number][]; bezier?: boolean }[];
  closed: boolean;
}

export interface DraftedData {
  id: number;
  block: string;
  values: Record<string, number>;
  patterns: number[];
}

export interface DesignData {
  lines: unknown[];
  drafts: DraftData[];
  blocks: DraftedData[];
  bends: { pattern: number; along: number; left: boolean; angle: number }[];
  forms: { pattern: number }[];
}

export function designOf(app: App): DesignData {
  const d = (app.state.garment as unknown as { design?: Partial<DesignData> }).design ?? {};
  return { lines: d.lines ?? [], drafts: d.drafts ?? [], blocks: d.blocks ?? [], bends: d.bends ?? [], forms: d.forms ?? [] };
}
