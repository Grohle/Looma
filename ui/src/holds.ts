// What holds the cloth besides seams, in the fitting room and on the table: pins put in one by one or
// by an area drawn as a box or freehand, picked and taken out; tacks between two points or along two
// lines, or to the mannequin, picked, their ends dragged, and pasted.

import type { App, Stretch } from './app';
import { CommandError, type PatternData } from './engine';
import { stretchOf } from './sewing';
import { t } from './strings';
import type { Hold, Ray, View3d } from './view3d';
import { toTable } from './view2d';

type Vec3 = [number, number, number];
type P = [number, number];

const NS = 'http://www.w3.org/2000/svg';
/** Pixels within which a pin, a tack or its end is meant, and that a press must move to be a drag. */
const REACH = 10;
const STILL = 4;

interface Picked {
  hit: boolean;
  pattern?: number;
  u?: number;
  v?: number;
  x?: number;
  y?: number;
  z?: number;
}

interface OnEdge {
  edge?: { pattern: number; point: number; at: number; length: number; place: Vec3 };
}

/** Where a tack is in the room: its first line (or point) and its second. */
interface Placed {
  tack: number;
  from: Vec3[];
  to: Vec3[];
}

export interface TackData {
  id: number;
  pattern: number;
  at: P;
  toPattern?: number;
  toAt?: P;
  to?: Vec3;
  thread: number;
  line: { point: number; span: [number, number]; toPoint?: number; toSpan?: [number, number]; end?: Vec3; reversed: boolean } | null;
}

const rayArgs = (ray: Ray) => ({ ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: Vec3): Vec3 => {
  const l = Math.hypot(...a) || 1;
  return [a[0] / l, a[1] / l, a[2] / l];
};
const far = (a: P, b: P) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** The distance from a point to a segment, in pixels. */
function offSegment(p: P, a: P, b: P): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy || 1)));
  return far(p, [a[0] + dx * t, a[1] + dy * t]);
}

export function tacksOf(app: App): TackData[] {
  return (app.state.garment as unknown as { tacks?: TackData[] }).tacks ?? [];
}

/** What main.ts holds of it. */
export interface HoldsLayer {
  node: Element;
  grab(ray: Ray): Hold | null;
  draw(): void;
}

export function holdsLayer(app: App, view: View3d): HoldsLayer {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('room-marks', 'room-holds');
  const room = new Holds(app, view);
  // Where the pointer is, in the window and on the canvas, and the keys held with it.
  for (const type of ['pointerdown', 'pointermove'] as const) {
    window.addEventListener(type, (e) => room.point(e), { capture: true });
  }
  let tool = app.ui.roomTool;
  app.subscribe(() => {
    if (app.ui.roomTool !== tool) room.cancel();
    tool = app.ui.roomTool;
  });
  return {
    node: svg,
    grab: (ray) => room.grab(ray),
    draw: () => {
      svg.replaceChildren();
      svg.setAttribute('viewBox', `0 0 ${Math.max(view.canvas.clientWidth, 1)} ${Math.max(view.canvas.clientHeight, 1)}`);
      room.draw(svg);
    },
  };
}

class Holds {
  /** The pointer in the window, on the canvas, and with which keys. */
  private client: P = [0, 0];
  private at: P = [0, 0];
  private keys = { shift: false, ctrl: false };
  /** An area being drawn, on the canvas. */
  private area: P[] | null = null;
  private box = false;
  /** The first end of a tack, or the first line of a line tack, waiting for the second. */
  private first: { pattern: number; u: number; v: number; place: Vec3 } | null = null;
  private firstLine: Stretch | null = null;

  constructor(
    private app: App,
    private view: View3d,
  ) {}

  point(e: PointerEvent): void {
    const r = this.view.canvas.getBoundingClientRect();
    this.client = [e.clientX, e.clientY];
    this.at = [e.clientX - r.left, e.clientY - r.top];
    if (e.type === 'pointerdown') this.keys = { shift: e.shiftKey, ctrl: e.ctrlKey || e.metaKey };
  }

  cancel(): void {
    this.first = null;
    this.firstLine = null;
    this.area = null;
    this.view.requestDraw();
  }

  private ask<T>(command: string, args: Record<string, unknown>): T | null {
    try {
      return this.app.engine.execute<T>(command, args);
    } catch (error) {
      if (!(error instanceof CommandError)) throw error;
      return null;
    }
  }

  private flat(p: Vec3): P {
    const q = this.view.project(p);
    return [q[0], q[1]];
  }

  grab(ray: Ray): Hold | null {
    if (this.app.ui.roomTool === 'pin') return this.grabPin(ray);
    if (this.app.ui.roomTool === 'tack') return this.app.ui.tackMode === 'line' ? this.grabLine() : this.grabTack(ray);
    return null;
  }

  // ---- pins ---------------------------------------------------------------------------------

  private grabPin(ray: Ray): Hold {
    const { app } = this;
    const start = this.at;
    const near = app.state.garment.pins.find((p) => far(this.flat(p.to), start) < REACH);
    const keys = this.keys;
    if (near) {
      // A pin is picked; with Shift, added to those picked or taken away.
      const s = app.ui.selection;
      if (keys.shift && s?.kind === 'pin' && s.id !== near.id) {
        const also = app.ui.also.includes(near.id) ? app.ui.also.filter((x) => x !== near.id) : [...app.ui.also, near.id];
        app.setUi({ also });
      } else app.setUi({ selection: { kind: 'pin', id: near.id }, also: [] });
      return { move: () => undefined, end: () => undefined };
    }
    const corners: P[] = [this.client];
    const path: P[] = [start];
    this.box = !keys.shift;
    return {
      move: () => {
        if (this.area === null && far(this.at, start) < STILL) return;
        corners.push(this.client);
        path.push(this.at);
        this.area = this.box ? [start, [this.at[0], start[1]], this.at, [start[0], this.at[1]]] : [...path];
        this.view.requestDraw();
      },
      end: () => {
        const area = this.area;
        this.area = null;
        this.view.requestDraw();
        if (area === null) {
          // A click: a pin where the cloth is.
          const hit = this.ask<Picked>('sim.pick', rayArgs(ray));
          if (hit?.hit) app.run('pin.add', { pattern: hit.pattern, x: hit.u, y: hit.v });
          return;
        }
        const last = this.client;
        const clientArea: P[] = this.box ? [corners[0]!, [last[0], corners[0]![1]], last, [corners[0]![0], last[1]]] : corners;
        const made = app.run<{ added?: number; removed?: number }>('pin.area', { ...this.seen(clientArea), remove: keys.ctrl });
        if (made) app.say(made.removed !== undefined ? t('pins.removed', { count: made.removed }) : t('pins.added', { count: made.added ?? 0 }));
      },
    };
  }

  /** An area of the window as the engine reads it: how it is seen, and its corners. */
  private seen(area: P[]): Record<string, unknown> {
    const r = this.view.canvas.getBoundingClientRect();
    const [cx, cy] = [r.left + r.width / 2, r.top + r.height / 2];
    const c = this.view.rayAt(cx, cy);
    const [px, py] = [this.view.rayAt(cx + 1, cy), this.view.rayAt(cx, cy - 1)];
    const parallel = Math.hypot(...sub(px.direction, c.direction)) < 1e-9;
    const d = unit(c.direction);
    const upward = parallel ? sub(py.origin, c.origin) : sub(py.direction, c.direction);
    const right = unit(cross(d, upward));
    const up = cross(right, d);
    const corners = area.map(([x, y]) => {
      const ray = this.view.rayAt(x, y);
      if (parallel) {
        const w = sub(ray.origin, c.origin);
        return [dot(w, right), dot(w, up)];
      }
      const ahead = dot(ray.direction, d);
      return [dot(ray.direction, right) / ahead, dot(ray.direction, up) / ahead];
    });
    return { ox: c.origin[0], oy: c.origin[1], oz: c.origin[2], dx: d[0], dy: d[1], dz: d[2], ux: up[0], uy: up[1], uz: up[2], parallel, area: corners };
  }

  // ---- tacks --------------------------------------------------------------------------------

  private placed(): Placed[] {
    if (!this.app.state.cloth.built || tacksOf(this.app).length === 0) return [];
    return this.ask<{ tacks: Placed[] }>('cloth.tacks', {})?.tacks ?? [];
  }

  /** The tack under the pointer, if any. */
  private tackAt(p: P): number | null {
    for (const t of this.placed()) {
      const lines = [t.from, t.to, [t.from[0]!, t.to[0]!], [t.from.at(-1)!, t.to.at(-1)!]].map((l) => l.map((q) => this.flat(q)));
      if (lines.some((l) => (l.length === 1 ? far(l[0]!, p) < REACH : l.some((q, i) => i > 0 && offSegment(p, l[i - 1]!, q) < REACH)))) return t.tack;
    }
    return null;
  }

  private grabTack(ray: Ray): Hold | null {
    const { app } = this;
    const hit = this.ask<Picked>('sim.pick', rayArgs(ray));
    const clip = app.ui.tackClip;
    if (clip) {
      if (hit?.hit) {
        const made = app.run<{ tack: number }>('tack.paste', { tack: clip.tack, pattern: hit.pattern, x: hit.u, y: hit.v, mirror: clip.mirror });
        if (made) app.setUi({ selection: { kind: 'tack', id: made.tack } });
      }
      return { move: () => undefined, end: () => undefined };
    }
    // An end of the tack picked is dragged along the cloth.
    const s = app.ui.selection;
    const chosen = s?.kind === 'tack' ? tacksOf(app).find((x) => x.id === s.id) : undefined;
    const where = chosen && !chosen.line ? this.placed().find((x) => x.tack === chosen.id) : undefined;
    if (chosen && where) {
      const end = far(this.flat(where.from[0]!), this.at) < REACH ? 'from' : chosen.toPattern !== undefined && far(this.flat(where.to[0]!), this.at) < REACH ? 'to' : null;
      if (end) {
        const gesture = app.gesture();
        return {
          move: (r) => {
            const now = this.ask<Picked>('sim.pick', rayArgs(r));
            if (!now?.hit) return;
            if (end === 'from' && now.pattern === chosen.pattern) app.run('tack.update', { tack: chosen.id, x: now.u, y: now.v, gesture }, true);
            if (end === 'to') app.run('tack.update', { tack: chosen.id, to_pattern: now.pattern, to_x: now.u, to_y: now.v, gesture }, true);
          },
          end: () => undefined,
        };
      }
    }
    const picked = this.first ? null : this.tackAt(this.at);
    if (picked !== null) {
      app.setUi({ selection: { kind: 'tack', id: picked } });
      return { move: () => undefined, end: () => undefined };
    }
    if (!this.first) {
      if (hit?.hit) this.first = { pattern: hit.pattern!, u: hit.u!, v: hit.v!, place: [hit.x!, hit.y!, hit.z!] };
      this.view.requestDraw();
      return { move: () => undefined, end: () => undefined };
    }
    // The second click: on the cloth, the other end there; off it, the mannequin under the first.
    const a = this.first;
    this.first = null;
    const to = hit?.hit ? { to_pattern: hit.pattern, to_x: hit.u, to_y: hit.v } : {};
    const made = app.run<{ tack: number }>('tack.add', { pattern: a.pattern, x: a.u, y: a.v, ...to });
    if (made) app.setUi({ selection: { kind: 'tack', id: made.tack } });
    return { move: () => undefined, end: () => undefined };
  }

  /** A line tack: a stretch dragged along an edge, then another; or a click off the cloth, to the mannequin. */
  private grabLine(): Hold {
    const { app } = this;
    const reach = (p: Vec3) => REACH * this.view.scaleAt(p);
    const edge = (held?: Stretch) => {
      const r = this.view.rayAt(...this.client);
      const only = held ? { pattern: held.pattern, point: held.point } : {};
      return this.ask<OnEdge>('cloth.pick', { ...rayArgs(r), reach: REACH * this.view.scaleAt(this.view.camera.target), ...only })?.edge ?? null;
    };
    const start = edge();
    if (!start) {
      const first = this.firstLine;
      this.firstLine = null;
      if (first) {
        const made = app.run<{ tack: number }>('tack.add-line', { pattern: first.pattern, point: first.point, from: first.span[0], to: first.span[1] });
        if (made) app.setUi({ selection: { kind: 'tack', id: made.tack } });
      }
      this.view.requestDraw();
      return { move: () => undefined, end: () => undefined };
    }
    let now = start;
    return {
      move: () => {
        now = edge({ pattern: start.pattern, point: start.point, span: [0, 1] }) ?? now;
      },
      end: () => {
        const g = app.state.garment;
        const picked = stretchOf(g, start, now, reach(start.place), this.keys.ctrl);
        const first = this.firstLine;
        if (!first) {
          this.firstLine = picked;
          this.view.requestDraw();
          return;
        }
        this.firstLine = null;
        // Drawn the same way, the two lines run together; otherwise the second is walked from its end.
        const reversed = first.way !== undefined && picked.way !== undefined && first.way !== picked.way;
        const made = app.run<{ tack: number }>('tack.add-line', {
          pattern: first.pattern,
          point: first.point,
          from: first.span[0],
          to: first.span[1],
          to_pattern: picked.pattern,
          to_point: picked.point,
          to_from: picked.span[0],
          to_to: picked.span[1],
          reversed,
        });
        if (made) app.setUi({ selection: { kind: 'tack', id: made.tack } });
      },
    };
  }

  // ---- drawing ------------------------------------------------------------------------------

  draw(svg: SVGElement): void {
    const { app } = this;
    const group = svg.appendChild(document.createElementNS(NS, 'g'));
    group.setAttribute('class', 'room-holding');
    const path = (points: P[], name: string, closed = false) => {
      if (points.length < 2) return;
      const e = group.appendChild(document.createElementNS(NS, 'path'));
      e.setAttribute('class', name);
      e.setAttribute('d', `M${points.map((p) => `${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join('L')}${closed ? 'Z' : ''}`);
    };
    const dot = (p: P, name: string, r = 4) => {
      const e = group.appendChild(document.createElementNS(NS, 'circle'));
      e.setAttribute('class', name);
      e.setAttribute('cx', p[0].toFixed(1));
      e.setAttribute('cy', p[1].toFixed(1));
      e.setAttribute('r', String(r));
    };
    const show = app.state.view.show.pins;
    const s = app.ui.selection;
    if (show) {
      for (const t of this.placed()) {
        const name = s?.kind === 'tack' && s.id === t.tack ? 'tack chosen' : 'tack';
        const [from, to] = [t.from.map((p) => this.flat(p)), t.to.map((p) => this.flat(p))];
        path(from, name);
        path(to, name);
        // The threads: at the ends of a line tack and halfway, or the one of a point tack.
        for (const k of new Set([0, Math.floor((from.length - 1) / 2), from.length - 1])) {
          const [a, b] = [from[k]!, to[Math.min(k, to.length - 1)]!];
          path([a, b], `${name} thread`);
          dot(a, name, 3);
          dot(b, name, 3);
        }
      }
      if (s?.kind === 'pin') {
        for (const id of [s.id, ...app.ui.also]) {
          const pin = app.state.garment.pins.find((p) => p.id === id);
          if (pin) dot(this.flat(pin.to), 'pin-chosen', 8);
        }
      }
    }
    if (this.first) dot(this.flat(this.first.place), 'tack chosen', 5);
    if (this.firstLine) {
      const l = this.ask<{ line: Vec3[] }>('cloth.edge', { pattern: this.firstLine.pattern, point: this.firstLine.point, from: this.firstLine.span[0], to: this.firstLine.span[1] })?.line ?? [];
      path(
        l.map((p) => this.flat(p)),
        'tack chosen wide',
      );
    }
    if (this.area) path(this.area, 'area', true);
  }
}

/** Pins and tacks on the pattern table, while pins are shown. */
export function drawHolds(app: App, ctx: CanvasRenderingContext2D, toScreen: (q: P) => P, ink: string): void {
  if (!app.state.view.show.pins) return;
  const g = app.state.garment;
  const place = (pattern: number, q: P): P | null => {
    const p = g.patterns.find((x) => x.id === pattern) as PatternData | undefined;
    return p ? toScreen(toTable(p, q)) : null;
  };
  const s = app.ui.selection;
  ctx.save();
  ctx.strokeStyle = ink;
  ctx.fillStyle = ink;
  for (const pin of g.pins) {
    const at = place(pin.pattern, pin.at);
    if (!at) continue;
    const big = s?.kind === 'pin' && (s.id === pin.id || app.ui.also.includes(pin.id)) ? 6 : 4;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(at[0] - big, at[1] - big);
    ctx.lineTo(at[0] + big, at[1] + big);
    ctx.moveTo(at[0] + big, at[1] - big);
    ctx.lineTo(at[0] - big, at[1] + big);
    ctx.stroke();
  }
  for (const tack of tacksOf(app)) {
    const a = place(tack.pattern, tack.at);
    const b = tack.toPattern !== undefined && tack.toAt ? place(tack.toPattern, tack.toAt) : null;
    if (!a) continue;
    ctx.lineWidth = s?.kind === 'tack' && s.id === tack.id ? 2.5 : 1.2;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.arc(a[0], a[1], 3, 0, Math.PI * 2);
    ctx.fill();
    if (b) {
      ctx.moveTo(a[0], a[1]);
      ctx.lineTo(b[0], b[1]);
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(b[0], b[1], 3, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.setLineDash([]);
  }
  ctx.restore();
}
