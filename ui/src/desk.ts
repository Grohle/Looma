// What a person keeps from one garment to the next: how the table is shown, the tool bar, how the
// window starts, options of exports kept under a name, what new garments start with, scripts and the
// library of blocks. The engine holds and checks all of it; here its text is kept on this device
// and handed back at the next start.

import type { App, Layout } from './app';
import type { Tool } from './app';
import { CommandError } from './engine';

export const TABLE_SHOWN = ['names', 'grain', 'allowances', 'notes', 'sewing', 'lines', 'baselines', 'lengths', 'angles', 'sizes', 'size_names', 'size_colors', 'measures', 'guides', 'rulers', 'grid', 'linked', 'reference', 'modular', 'seam_rows'] as const;
export type TableShown = (typeof TABLE_SHOWN)[number];
export const TABLE_STYLES = ['translucent', 'fabric', 'plain', 'pieces', 'empty'] as const;

/** How the pattern table is shown and helps, as the engine keeps it. */
export interface TableLook {
  style: (typeof TABLE_STYLES)[number];
  show: Record<TableShown, boolean>;
  /** Millimetres between the lines of the grid. */
  grid: number;
  adapt: boolean;
  snap_grid: boolean;
  /** The pointer is drawn to the points and lines of the pieces. */
  snap_pattern: boolean;
  /** Temporary guides through nearby points while drawing and moving. */
  smart_guide: boolean;
  pan: boolean;
  ruler_unit: 'mm' | 'cm' | 'in' | null;
  origin: [number, number];
  notches: 'actual' | 'fixed';
  font: number;
  /** The outline each changed piece had before, as x, y pairs on the table. */
  before: { pattern: number; outline: number[] }[];
  frame: { asked: number; box: number[] | null };
}

export interface Preset {
  id: number;
  name: string;
  command: string;
  args: Record<string, unknown>;
}

export interface DeskData {
  kept: number;
  views: Layout;
  start: 'last' | Layout;
  reset: number;
  bar: { groups: Tool[][]; preset: string | null; kept: { name: string; groups: Tool[][] }[] };
  presets: Preset[];
  defaults: { garment: boolean; simulation: boolean; sheet: boolean; fabric: string | null };
  scripts: { id: number; name: string }[];
  library: { blocks: number; prevent: boolean; protect: boolean };
}

export const CATEGORIES = ['style-number', 'name', 'description', 'fabric', 'colorway', 'size', 'category', 'memo', 'size-memo', 'price', 'size-chart'] as const;
export type Category = (typeof CATEGORIES)[number];
export const KINDS = ['front', 'back', 'sleeve', 'collar', 'cuff', 'hood', 'pocket', 'yoke', 'waistband', 'front-skirt', 'back-skirt', 'front-leg', 'back-leg', 'placket', 'lining', 'other'] as const;
export type Kind = (typeof KINDS)[number];

export interface BoxData {
  id: number;
  kind: Kind;
  tag: string;
  corners: [number, number][];
  patterns: number[];
}

/** What a project carries besides the garment itself. */
export interface MoreData {
  rows: { category: Category; text: string }[];
  showSheet: boolean;
  states: { id: number; name: string }[];
  guides: { id: number; at: [number, number]; angle: number; locked: boolean }[];
  modular: {
    style: string;
    boxes: BoxData[];
    joins: { a: [number, number]; b: [number, number]; flip: boolean }[];
    ties: { side: [number, number]; edges: { pattern: number; point: number; span: [number, number] }[]; turned: boolean }[];
    seams: number[];
  };
}

/** The parts of the settings that are kept on this device; the preferences keep themselves. */
const PARTS = ['table', 'window', 'presets', 'defaults', 'scripts', 'library'] as const;
const STORE = 'looma-desk';

function database(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open(STORE, 1);
    open.onupgradeneeded = () => open.result.createObjectStore('desk');
    open.onsuccess = () => resolve(open.result);
    open.onerror = () => reject(open.error ?? new Error('IndexedDB is not available'));
  });
}

async function readKept(): Promise<string | null> {
  try {
    const db = await database();
    return await new Promise((resolve) => {
      const r = db.transaction('desk').objectStore('desk').get('settings');
      r.onsuccess = () => resolve(typeof r.result === 'string' ? r.result : null);
      r.onerror = () => resolve(null);
    });
  } catch {
    return null;
  }
}

async function writeKept(text: string): Promise<void> {
  try {
    const db = await database();
    db.transaction('desk', 'readwrite').objectStore('desk').put(text, 'settings');
  } catch {
    // Storage is unavailable (private mode): the settings last for this visit only.
  }
}

/** Opens a settings text part by part, so that what is damaged in one leaves the others. */
export function loadSettings(app: App, text: string, parts: readonly string[] = PARTS): string[] {
  const done: string[] = [];
  for (const part of parts) {
    try {
      app.engine.execute('desk.load', { text, part });
      done.push(part);
    } catch (error) {
      if (!(error instanceof CommandError)) throw error;
    }
  }
  return done;
}

/**
 * Gives the engine what was kept at the last visit, and keeps what changes from now on. Returns how
 * the window is to start: the layout chosen for it, or null for the one it had.
 */
export async function restoreDesk(app: App): Promise<Layout | null> {
  const text = await readKept();
  if (text) loadSettings(app, text);
  let kept = app.engine.state().desk?.kept ?? 0;
  app.subscribe((change) => {
    if (change !== 'state' || !app.state.desk || app.state.desk.kept === kept) return;
    kept = app.state.desk.kept;
    void writeKept(app.engine.execute<{ text: string }>('desk.save').text);
  });
  const start = app.engine.state().desk?.start;
  return start && start !== 'last' ? start : null;
}

/** The garment a person chose to start with, if any. */
export function startingGarment(app: App): string | null {
  try {
    return app.engine.execute<{ text: string | null }>('project.starting').text;
  } catch {
    return null;
  }
}
