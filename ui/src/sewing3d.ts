// The sewing tool in the fitting room: edges picked on the garment as it hangs, whole or in part, the
// seams there selected and moved, and what is drawn over the room while it is in hand.

import type { App, Stretch } from './app';
import { CommandError, type EdgeRef, type SeamData } from './engine';
import { chosenSeams, type EdgePlace, flipOf, grippedSpan, gripSeam, moveGrip, pickSeam, sewAt, sidesOf, stretchOf } from './sewing';
import type { Hold, Ray, View3d } from './view3d';

type Vec3 = [number, number, number];

interface Picked {
  hit: boolean;
  pattern?: number;
  edge?: EdgeRef & { at: number; off: number; length: number; place: Vec3; seam?: number };
}

const NS = 'http://www.w3.org/2000/svg';
/** Pixels within which an edge, a corner or a notch is meant. */
const REACH = 12;
const rayArgs = (ray: Ray) => ({ ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });

/** What main.ts holds of it. */
export interface SewingLayer {
  node: Element;
  grab(ray: Ray): Hold | null;
  hover(ray: Ray): void;
  draw(): void;
}

type AskLength = (app: App, x: number, y: number, now: number, done: (length: number | null) => void) => void;

export function sewingLayer(app: App, view: View3d, ask: AskLength): SewingLayer {
  const room = new SewingRoom(app, view);
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('room-marks');
  for (const type of ['keydown', 'keyup', 'pointerdown', 'pointermove', 'pointerup'] as const) {
    window.addEventListener(type, (e) => (room.keys = { shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey || e.metaKey }), { capture: true });
  }
  // The right button while a stretch is being drawn asks for its length.
  view.canvas.addEventListener('mousedown', (e) => {
    const length = e.button === 2 ? room.hold() : null;
    if (length === null) return;
    // The press must not take the focus away from the field it opens.
    e.preventDefault();
    ask(app, e.clientX, e.clientY, length, (to) => room.finish(to));
  });
  // While the tool is in hand every edge shows on the garment.
  let edges = false;
  app.subscribe((change) => {
    const on = app.ui.tool === 'sew';
    if (change === 'frame' || on === edges) return;
    edges = on;
    app.engine.execute('view.sewing', { on });
    app.refresh();
  });
  return {
    node: svg,
    grab: (ray) => room.grab(ray),
    hover: (ray) => room.over(ray),
    draw: () => {
      svg.replaceChildren();
      svg.setAttribute('viewBox', `0 0 ${Math.max(view.canvas.clientWidth, 1)} ${Math.max(view.canvas.clientHeight, 1)}`);
      room.draw(svg);
    },
  };
}

class SewingRoom {
  private hover: (EdgePlace & { place: Vec3; seam?: number }) | null = null;
  private drawn: Stretch | null = null;
  keys = { shift: false, alt: false, ctrl: false };
  /** Where the stretch being drawn started and is now. */
  private drawing: { from: EdgePlace; to: EdgePlace } | null = null;
  /** The same, put aside while its length is asked. */
  private held: { from: EdgePlace; to: EdgePlace } | null = null;

  constructor(
    private app: App,
    private view: View3d,
  ) {}

  private ask<T>(command: string, args: Record<string, unknown>): T | null {
    try {
      return this.app.engine.execute<T>(command, args);
    } catch (error) {
      if (!(error instanceof CommandError)) throw error;
      return null;
    }
  }

  private pick(ray: Ray, on?: EdgeRef): Picked | null {
    const held = on ? { pattern: on.pattern, point: on.point } : {};
    return this.ask<Picked>('cloth.pick', { ...rayArgs(ray), reach: REACH * this.view.scaleAt(this.view.camera.target), ...held });
  }

  /** The edge under a ray; or, when one is held, the place on it nearest to the ray. */
  private place(ray: Ray, on?: EdgeRef): (EdgePlace & { place: Vec3; seam?: number }) | null {
    return this.pick(ray, on)?.edge ?? null;
  }

  /** Millimetres on the cloth that a few pixels are. */
  private reach(p: { place: Vec3 }): number {
    return REACH * this.view.scaleAt(p.place);
  }

  grab(ray: Ray): Hold | null {
    const start = this.place(ray);
    if (!start) {
      if (!this.keys.shift) this.app.setUi({ sewFrom: null, sewRow: [], sewFirst: null });
      return null;
    }
    const { app } = this;
    const reach = this.reach(start);
    const grip = app.ui.sewFrom || app.ui.sewFirst || app.ui.sewRow.length > 0 || this.keys.shift ? null : gripSeam(app, start, reach);
    if (grip) {
      const gesture = app.gesture();
      let moved = false;
      return {
        move: (r) => {
          const now = this.place(r, start);
          if (!now) return;
          moved ||= Math.abs(now.at - start.at) * start.length > reach / 3;
          const [from, to] = grippedSpan(app.state.garment, grip, now, reach);
          if (moved && (from !== grip.span[0] || to !== grip.span[1])) moveGrip(app, grip, now, reach, gesture);
        },
        end: () => undefined,
      };
    }
    this.drawing = { from: start, to: start };
    return {
      move: (r) => {
        const now = this.place(r, start);
        if (!now || !this.drawing) return;
        this.drawing.to = now;
        this.drawn = stretchOf(app.state.garment, start, now, reach, false);
        this.view.requestDraw();
      },
      end: () => {
        const drawing = this.drawing;
        this.drawing = null;
        this.drawn = null;
        if (!drawing) return;
        const picked = stretchOf(app.state.garment, drawing.from, drawing.to, reach, this.keys.ctrl);
        if (start.seam !== undefined && picked.way === undefined) pickSeam(app, start.seam, this.keys.shift);
        else sewAt(app, picked, this.keys);
      },
    };
  }

  /** Puts the stretch being drawn aside, to be given a length instead of an end. Returns what it has. */
  hold(): number | null {
    const d = this.drawing;
    if (!d) return null;
    [this.held, this.drawing, this.drawn] = [d, null, null];
    return Math.abs(d.to.at - d.from.at) * d.from.length;
  }

  finish(length: number | null): void {
    const d = this.held;
    this.held = null;
    if (!d || length === null) return this.view.requestDraw();
    const way = d.to.at < d.from.at ? -1 : 1;
    const to = Math.max(0, Math.min(1, d.from.at + (way * length) / d.from.length));
    sewAt(this.app, { pattern: d.from.pattern, point: d.from.point, span: [Math.min(d.from.at, to), Math.max(d.from.at, to)], way }, this.keys);
  }

  over(ray: Ray): void {
    if (this.app.ui.tool !== 'sew' || this.app.ui.roomTool !== 'hand' || !this.app.state.cloth.built) return;
    const now = this.place(ray);
    const changed = now?.point !== this.hover?.point || (this.app.ui.sewFrom !== null && now?.at !== this.hover?.at);
    this.hover = now;
    this.view.canvas.style.cursor = now ? 'pointer' : '';
    if (changed) this.view.requestDraw();
  }

  // ---- drawing ------------------------------------------------------------------------------

  private line(x: Stretch): Vec3[] {
    return this.ask<{ line: Vec3[] }>('cloth.edge', { pattern: x.pattern, point: x.point, from: x.span[0], to: x.span[1] })?.line ?? [];
  }

  draw(svg: SVGElement): void {
    const { app, view } = this;
    if (app.ui.tool !== 'sew' || !app.state.cloth.built) return;
    const group = svg.appendChild(document.createElementNS(NS, 'g'));
    group.setAttribute('class', 'room-sewing');
    const path = (line: Vec3[], name: string) => {
      const at = line.map((p) => view.project(p)).filter((p) => p[2] > 0);
      if (at.length < 2) return null;
      const e = group.appendChild(document.createElementNS(NS, 'path'));
      e.setAttribute('class', name);
      e.setAttribute('d', `M${at.map((p) => `${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join('L')}`);
      return e;
    };
    const threads = (a: Stretch, b: Stretch, flip: boolean) => {
      const [p, q] = [this.line(a), this.line(b)];
      if (p.length < 2 || q.length < 2) return;
      if (!flip) q.reverse();
      // Threads that cross say that the seam is twisted.
      path([p[0]!, q[0]!], 'thread');
      path([p.at(-1)!, q.at(-1)!], 'thread');
    };
    const chosen = chosenSeams(app)
      .map((id) => app.state.garment.seams.find((s) => s.id === id))
      .filter((s): s is SeamData => s !== undefined);
    for (const s of chosen) {
      for (const side of sidesOf(s)) {
        const line = this.line({ ...side.edge, span: side.span });
        path(line, 'seam');
        // The end the sewing starts from has a mark, the same on both sides.
        const first = side.start < side.end ? line.slice(0, 2) : line.slice(-2).reverse();
        if (first.length === 2) this.mark(group, first as [Vec3, Vec3]);
      }
      threads({ ...s.a, span: s.spanA }, { ...s.b, span: s.spanB }, s.flip);
    }
    const { sewFrom, sewRow, sewFirst } = app.ui;
    for (const x of [...(sewFrom ? [sewFrom] : []), ...sewRow, ...(sewFirst ?? []), ...(this.drawn ? [this.drawn] : [])]) path(this.line(x), 'seam');
    const h = this.hover;
    if (!h || this.drawn) return;
    const next: Stretch = { pattern: h.pattern, point: h.point, span: [0, 1] };
    // What edge it is, for whoever reads the page.
    const near = path(this.line(next), 'near');
    near?.setAttribute('data-edge', `${h.pattern}:${h.point}${h.seam === undefined ? '' : `:${h.seam}`}`);
    if (sewFrom && h.seam === undefined) threads(sewFrom, next, flipOf(sewFrom, next, this.keys.alt));
  }

  private mark(group: Element, [a, b]: [Vec3, Vec3]): void {
    const [p, q] = [this.view.project(a), this.view.project(b)];
    const long = Math.hypot(q[0] - p[0], q[1] - p[1]) || 1;
    const [x, y] = [(q[0] - p[0]) / long, (q[1] - p[1]) / long];
    const e = group.appendChild(document.createElementNS(NS, 'path'));
    e.setAttribute('class', 'start');
    e.setAttribute('d', `M${p[0]} ${p[1]}L${p[0] + x * 4 - y * 9} ${p[1] + y * 4 + x * 9}L${p[0] + x * 8} ${p[1] + y * 8}Z`);
  }
}
