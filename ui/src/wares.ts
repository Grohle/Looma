// Objects as hardware: what the engine says of each, the objects picked together, the colours that
// tell how the cloth treats them, and the tool that ties one to the garment in the fitting room.

import type { App } from './app';
import type { PropData, PropRange } from './engine';
import { t } from './strings';
import type { Hold, Ray } from './view3d';

export type Motion = 'active' | 'frozen' | 'off';
export const MOTIONS: Motion[] = ['active', 'frozen', 'off'];

/** The ready-made trims, in the engine's words. */
export const SHAPES = ['ring', 'd-ring', 'square-ring', 'tri-glide', 'buckle', 'hook', 'eyelet', 'cord-lock', 'bead', 'toggle'] as const;

export interface TieData {
  id: number;
  at: [number, number, number];
  pattern: number;
  on: [number, number];
  thread: number;
}

export interface WareData {
  family: number;
  item: string;
  supplier: string;
  weight: number;
  stretch: [number, number, number];
  mirrored: boolean;
  shine: number;
  hidden: boolean;
  motion: Motion;
  solid: boolean;
  gap: number;
  group: number | null;
  parts: string[];
  ties: TieData[];
}

export interface WareUi {
  /** Objects picked besides the selected one. */
  also: number[];
  /** Whether objects are drawn in the colour of their state. */
  tint: boolean;
  /** Tying an object: which one, and the point of it once it has been clicked. */
  tying: { prop: number; at: [number, number, number] | null } | null;
}

export const freshWareUi = (): WareUi => ({ also: [], tint: false, tying: null });

/** Every object picked, the selected one first. */
export function pickedProps(app: App): number[] {
  const s = app.ui.selection;
  if (s?.kind !== 'prop') return [];
  const known = new Set(app.state.garment.props.map((p) => p.id));
  return [s.id, ...app.ui.ware.also.filter((id) => id !== s.id && known.has(id))];
}

/** Picks one object, or adds it to those picked, or takes it out of them. */
export function pickProp(app: App, id: number, add: boolean): void {
  const now = pickedProps(app);
  if (!add || now.length === 0) {
    app.setUi({ selection: { kind: 'prop', id }, also: [], alsoPoints: [], ware: { ...app.ui.ware, also: [], tying: null } });
    return;
  }
  const [first, ...rest] = now.includes(id) ? now.filter((x) => x !== id) : [...now, id];
  if (first === undefined) app.select(null);
  else app.setUi({ selection: { kind: 'prop', id: first }, ware: { ...app.ui.ware, also: rest, tying: null } });
}

export function selectAllProps(app: App): void {
  const [first, ...rest] = app.state.garment.props.map((p) => p.id);
  if (first === undefined) return;
  app.setUi({ tab: 'objects', selection: { kind: 'prop', id: first }, also: [], alsoPoints: [], ware: { ...app.ui.ware, also: rest, tying: null } });
}

/** What the cloth makes of an object, as said in the list. */
export function stateOf(p: PropData): string {
  if (p.ware?.hidden) return t('ware.hidden');
  if (p.attach) return '';
  return p.ware ? t(`motion.${p.ware.motion}`) : '';
}

/** The colour each state is drawn in when asked: these are the objects' own, not the chrome's. */
const STATE_COLORS: Record<Motion, string> = { active: '#3f9e5c', frozen: '#3d7cc9', off: '#8c8c8c' };

export function tintProps(app: App, ranges: PropRange[]): PropRange[] {
  if (!app.ui.ware.tint) return ranges;
  const props = new Map(app.state.garment.props.map((p) => [p.id, p]));
  return ranges.map((r) => {
    const p = props.get(r.prop);
    // One fastened flat on a piece goes with the cloth and has no state of its own.
    return p?.ware && !p.attach ? { ...r, color: STATE_COLORS[p.ware.motion] } : r;
  });
}

interface PropHit {
  hit: boolean;
  prop?: number;
  x?: number;
  y?: number;
  z?: number;
}

interface ClothHit {
  hit: boolean;
  pattern: number;
  u: number;
  v: number;
}

export function startTying(app: App, prop: number): void {
  const on = app.ui.ware.tying?.prop === prop;
  app.setUi({ ware: { ...app.ui.ware, tying: on ? null : { prop, at: null } } });
  if (!on) app.say(t('ware.tieHint1'));
}

/** A click in the fitting room while tying: first the point of the object, then that of the garment. */
export function tieGrab(app: App, rayArgs: (r: Ray) => Record<string, number>, ray: Ray): Hold | null {
  const tying = app.ui.ware.tying;
  if (!tying) return null;
  const still: Hold = { move: () => undefined, end: () => undefined };
  if (!tying.at) {
    const hit = app.engine.execute<PropHit>('prop.pick', rayArgs(ray));
    if (!hit.hit || hit.prop === undefined) return still;
    // Another object clicked is the one tied.
    app.setUi({ selection: { kind: 'prop', id: hit.prop }, ware: { ...app.ui.ware, also: [], tying: { prop: hit.prop, at: [hit.x!, hit.y!, hit.z!] } } });
    app.say(t('ware.tieHint2'));
    return still;
  }
  const on = app.engine.execute<ClothHit>('sim.pick', rayArgs(ray));
  if (!on.hit) return still;
  const [x, y, z] = tying.at;
  app.setUi({ ware: { ...app.ui.ware, tying: null } });
  app.run('prop.tie', { prop: tying.prop, x, y, z, pattern: on.pattern, u: on.u, v: on.v });
  return still;
}

/** The threads objects hang by, as paths over the fitting room; none when nothing hangs. */
export function threadPaths(app: App, line: (from: [number, number, number], to: [number, number, number]) => string | null): string[] {
  if (!app.state.garment.props.some((p) => p.ware.ties.length > 0 && !p.ware.hidden)) return [];
  try {
    const { threads } = app.engine.execute<{ threads: { from: [number, number, number]; to: [number, number, number] }[] }>('prop.threads');
    return threads.map((x) => line(x.from, x.to)).filter((d): d is string => d !== null);
  } catch {
    return [];
  }
}
