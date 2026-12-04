// The tools of textures and graphics: on the pattern table, in the fitting room, and the gizmo in the corner
// of both views that scales and turns what is in hand.

import type { App } from './app';
import { chosenGraphics, graphicOf, images, putGraphic, setArt, sizeOf, startGraphic, styleOf } from './artwork';
import { h, setChildren } from './dom';
import type { GraphicData, PatternData } from './engine';
import { t } from './strings';
import type { Hold, Ray } from './view3d';
import { fromTable, toTable } from './view2d';

type P = [number, number];
const turn = ([x, y]: P, degrees: number): P => {
  const a = (degrees * Math.PI) / 180;
  return [x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a)];
};
const length = (a: P, b: P) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const snap = (angle: number, step: number) => Math.round(angle / step) * step;

/** What of the table this needs. */
export interface Table {
  scale: number;
  ink: string;
  paper: string;
  toScreen(q: P): P;
  pieceUnder(q: P): PatternData | null;
  length(mm: number): string;
  draw(): void;
}

/** The corners of what is shown of a graphic, on its pattern, round from the lower left. */
export function cornersOf(app: App, g: GraphicData): [P, P, P, P] {
  const size = sizeOf(styleOf(app, g.style)?.material);
  const [l, top, r, b] = g.cropped || app.ui.art.crop ? g.crop : [0, 0, 1, 1];
  const at = (u: number, v: number): P => {
    const q = turn([((g.flip[0] ? 1 - u : u) - 0.5) * size[0], (0.5 - (g.flip[1] ? 1 - v : v)) * size[1]], g.angle);
    return [g.at[0] + q[0], g.at[1] + q[1]];
  };
  return [at(l, b), at(r, b), at(r, top), at(l, top)];
}

type Drag =
  | { kind: 'texture'; pattern: number; last: P; gesture: string }
  | { kind: 'move'; pattern: number; last: P; from: P; gesture: string; moved: boolean }
  | { kind: 'grip'; id: number; grip: P; gesture: string; start: GraphicData; size: P }
  | { kind: 'turn'; id: number; gesture: string; start: number; angle: number }
  | { kind: 'crop'; id: number; grip: P; gesture: string }
  | { kind: 'box'; from: P; to: P };

interface Distances {
  left: number;
  right: number;
  up: number;
  down: number;
}

export class ArtTable {
  private drag: Drag | null = null;
  private pointer: P = [0, 0];

  constructor(
    private app: App,
    private table: Table,
  ) {}

  private pattern(id: number): PatternData | undefined {
    return this.app.state.garment.patterns.find((p) => p.id === id);
  }

  active(): boolean {
    return this.app.ui.tool === 'texture' || this.app.ui.tool === 'graphic';
  }

  private selected(): { g: GraphicData; p: PatternData } | null {
    const s = this.app.ui.selection;
    const g = s?.kind === 'graphic' ? graphicOf(this.app, s.id) : undefined;
    const p = g && this.pattern(g.pattern);
    return g && p ? { g, p } : null;
  }

  /** The squares round the selected graphic, and the circle that turns it, on the table. */
  private grips(): { at: P; grip: P }[] {
    const s = this.selected();
    if (!s || this.app.ui.tool !== 'graphic') return [];
    const c = cornersOf(this.app, s.g).map((q) => toTable(s.p, q)) as [P, P, P, P];
    const mix = (u: number, v: number): P => {
      const [a, b] = [0, 1].map((k) => c[0][k]! + (c[1][k]! - c[0][k]!) * u + (c[3][k]! - c[0][k]!) * v) as P;
      return [a, b];
    };
    const list = ([-1, 0, 1] as const).flatMap((x) => ([-1, 0, 1] as const).filter((y) => x !== 0 || y !== 0).map((y) => ({ grip: [x, y] as P, at: mix((x + 1) / 2, (y + 1) / 2) })));
    const [mid, top] = [mix(0.5, 0.5), mix(0.5, 1)];
    const far = length(mid, top) || 1;
    const k = (far + 24 / this.table.scale) / far;
    list.push({ grip: [0, 0], at: [mid[0] + (top[0] - mid[0]) * k, mid[1] + (top[1] - mid[1]) * k] });
    return list;
  }

  draw(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { app, table } = this;
    ctx.save();
    ctx.strokeStyle = table.ink;
    ctx.fillStyle = table.ink;
    ctx.lineWidth = 1;
    if (app.ui.tool === 'texture') this.drawGrain(ctx, path);
    if (app.ui.tool === 'graphic') {
      for (const id of chosenGraphics(app)) {
        const g = graphicOf(app, id);
        const p = g && this.pattern(g.pattern);
        if (!g || !p) continue;
        path(cornersOf(app, g).map((q) => toTable(p, q)), true);
        ctx.setLineDash(g.locked ? [1, 3] : [4, 3]);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      for (const { at, grip } of this.grips()) {
        const [x, y] = table.toScreen(at);
        ctx.beginPath();
        if (grip[0] === 0 && grip[1] === 0) ctx.arc(x, y, 5, 0, Math.PI * 2);
        else ctx.rect(x - 3.5, y - 3.5, 7, 7);
        ctx.fillStyle = app.ui.art.crop ? table.ink : table.paper;
        ctx.fill();
        ctx.stroke();
      }
      if (app.ui.art.measures) this.drawMeasures(ctx, path);
      if (app.ui.art.adding || app.ui.art.paste) this.drawGuides(ctx, path);
    }
    if (this.drag?.kind === 'box') {
      const { from: a, to: b } = this.drag;
      path([a, [b[0], a[1]], b, [a[0], b[1]]], true);
      ctx.setLineDash([3, 3]);
      ctx.stroke();
    }
    ctx.restore();
  }

  /** The grain of the selected piece, with its arrow. */
  private drawGrain(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const s = this.app.ui.selection;
    const p = s?.kind === 'pattern' ? this.pattern(s.id) : undefined;
    if (!p) return;
    const reach = 70 / this.table.scale;
    const d = turn([0, reach], p.cutting?.grain ?? 0);
    path([toTable(p, [-d[0], -d[1]]), toTable(p, d)]);
    ctx.lineWidth = 2;
    ctx.stroke();
    for (const side of [155, -155]) {
      const b = turn([d[0] / 6, d[1] / 6], side);
      path([toTable(p, d), toTable(p, [d[0] + b[0], d[1] + b[1]])]);
      ctx.stroke();
    }
  }

  private line(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void, from: P, to: P, value: number): void {
    path([from, to]);
    ctx.setLineDash([2, 3]);
    ctx.stroke();
    ctx.setLineDash([]);
    const [a, b] = [this.table.toScreen(from), this.table.toScreen(to)];
    const text = this.table.length(value);
    ctx.font = '500 11px Inter, system-ui, sans-serif';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const [x, y, w] = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, ctx.measureText(text).width + 8];
    ctx.fillStyle = this.table.paper;
    ctx.fillRect(x - w / 2, y - 8, w, 16);
    ctx.fillStyle = this.table.ink;
    ctx.fillText(text, x, y + 0.5);
  }

  /** The distances from the graphic to the outline of its piece. */
  private drawMeasures(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const s = this.selected();
    const from = this.app.ui.art.measures;
    if (!s || !from) return;
    const all = this.app.engine.execute<{ outline: Distances; centre: Distances }>('graphic.measures', { graphic: s.g.id });
    const c = cornersOf(this.app, s.g);
    const xs = c.map((q) => q[0]);
    const ys = c.map((q) => q[1]);
    const [lo, hi]: [P, P] = [[Math.min(...xs), Math.min(...ys)], [Math.max(...xs), Math.max(...ys)]];
    const m: P = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2];
    for (const [key, way] of [['left', [-1, 0]], ['right', [1, 0]], ['up', [0, 1]], ['down', [0, -1]]] as const) {
      const value = all[from][key];
      const start: P = from === 'centre' ? m : [way[0] === 0 ? m[0] : way[0] < 0 ? lo[0] : hi[0], way[1] === 0 ? m[1] : way[1] < 0 ? lo[1] : hi[1]];
      this.line(ctx, path, toTable(s.p, start), toTable(s.p, [start[0] + way[0] * value, start[1] + way[1] * value]), value);
    }
  }

  /** While something is about to be put down: how far the pointer is from the outline of the piece. */
  private drawGuides(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const p = this.table.pieceUnder(this.pointer);
    const shape = p && this.app.state.shapes.find((x) => x.pattern === p.id);
    if (!p || !shape) return;
    const at = fromTable(p, this.pointer);
    const outline: P[] = shape.edges.flatMap((e) => Array.from({ length: e.length / 2 - 1 }, (_, i) => [e[2 * i]!, e[2 * i + 1]!] as P));
    for (const way of [[-1, 0], [1, 0], [0, 1], [0, -1]] as P[]) {
      let best = Infinity;
      outline.forEach((a, i) => {
        const b = outline[(i + 1) % outline.length]!;
        const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        const det = way[0] * dy - way[1] * dx;
        if (Math.abs(det) < 1e-9) return;
        const [rx, ry] = [a[0] - at[0], a[1] - at[1]];
        const [far, u] = [(rx * dy - ry * dx) / det, (rx * way[1] - ry * way[0]) / det];
        if (far > 0 && u >= 0 && u <= 1) best = Math.min(best, far);
      });
      if (best < Infinity) this.line(ctx, path, this.pointer, toTable(p, [at[0] + way[0] * best, at[1] + way[1] * best]), best);
    }
  }

  // ---- the pointer ----------------------------------------------------------------------------

  /** Returns whether the tool took the click; otherwise the table is moved. */
  down(q: P, e: PointerEvent): boolean {
    const { app } = this;
    this.pointer = q;
    const p = this.table.pieceUnder(q);
    if (app.ui.tool === 'texture') {
      if (!p) {
        app.select(null);
        return false;
      }
      if (app.ui.selection?.kind !== 'pattern' || app.ui.selection.id !== p.id) app.select({ kind: 'pattern', id: p.id });
      this.drag = { kind: 'texture', pattern: p.id, last: q, gesture: app.gesture() };
      return true;
    }
    if (p && (app.ui.art.adding || app.ui.art.paste)) {
      putGraphic(app, p.id, ...fromTable(p, q));
      return true;
    }
    const grip = this.grips().find((g) => length(g.at, q) * this.table.scale <= 9);
    const s = this.selected();
    if (grip && s) {
      const gesture = app.gesture();
      const [x, y] = grip.grip;
      if (x === 0 && y === 0) {
        const c = toTable(s.p, s.g.at);
        this.drag = { kind: 'turn', id: s.g.id, gesture, start: Math.atan2(q[1] - c[1], q[0] - c[0]), angle: s.g.angle };
      } else if (app.ui.art.crop) this.drag = { kind: 'crop', id: s.g.id, grip: grip.grip, gesture };
      else this.drag = { kind: 'grip', id: s.g.id, grip: grip.grip, gesture, start: s.g, size: sizeOf(styleOf(app, s.g.style)?.material) };
      return true;
    }
    const here = p ? app.engine.execute<{ graphics: number[] }>('graphic.pick', { pattern: p.id, x: fromTable(p, q)[0], y: fromTable(p, q)[1] }).graphics : [];
    if (here.length === 0) {
      this.drag = { kind: 'box', from: q, to: q };
      if (!e.shiftKey) app.setUi({ selection: null, art: { ...app.ui.art, also: [] } });
      return true;
    }
    pickOne(app, here, e.shiftKey, e.clientX, e.clientY);
    const g = graphicOf(app, app.ui.selection?.kind === 'graphic' ? app.ui.selection.id : here[0]!);
    if (g) this.drag = { kind: 'move', pattern: g.pattern, last: q, from: q, gesture: app.gesture(), moved: false };
    return true;
  }

  move(q: P, e: { shiftKey: boolean }): boolean {
    const { app, drag } = this;
    this.pointer = q;
    if (!drag) {
      if (app.ui.tool === 'graphic' && (app.ui.art.adding || app.ui.art.paste)) this.table.draw();
      return false;
    }
    switch (drag.kind) {
      case 'texture': {
        const p = this.pattern(drag.pattern);
        if (!p) return true;
        const [a, b] = [fromTable(p, drag.last), fromTable(p, q)];
        drag.last = q;
        app.run('texture.move', { pattern: p.id, dx: b[0] - a[0], dy: b[1] - a[1], gesture: drag.gesture }, true);
        return true;
      }
      case 'move': {
        const p = this.pattern(drag.pattern);
        if (!p || (!drag.moved && length(drag.from, q) * this.table.scale < 3)) return true;
        drag.moved = true;
        let to = q;
        if (e.shiftKey) {
          const d: P = [q[0] - drag.from[0], q[1] - drag.from[1]];
          const far = Math.hypot(...d);
          const a = (snap((Math.atan2(d[1], d[0]) * 180) / Math.PI, 45) * Math.PI) / 180;
          to = [drag.from[0] + Math.cos(a) * far, drag.from[1] + Math.sin(a) * far];
        }
        const [a, b] = [fromTable(p, drag.last), fromTable(p, to)];
        drag.last = to;
        app.run('graphic.move', { graphics: chosenGraphics(app), dx: b[0] - a[0], dy: b[1] - a[1], alone: app.ui.art.alone, gesture: drag.gesture }, true);
        return true;
      }
      case 'turn': {
        const s = this.selected();
        if (!s) return true;
        const c = toTable(s.p, s.g.at);
        const angle = drag.angle + ((Math.atan2(q[1] - c[1], q[0] - c[0]) - drag.start) * 180) / Math.PI;
        app.run('graphic.update', { graphic: drag.id, angle: e.shiftKey ? snap(angle, 15) : angle, gesture: drag.gesture }, true);
        return true;
      }
      case 'grip':
        this.resize(drag, q, e.shiftKey);
        return true;
      case 'crop': {
        const s = this.selected();
        if (!s) return true;
        const size = sizeOf(styleOf(app, s.g.style)?.material);
        const [x, y] = fromTable(s.p, q);
        const local = turn([x - s.g.at[0], y - s.g.at[1]], -s.g.angle);
        const u = (s.g.flip[0] ? -1 : 1) * (local[0] / size[0]) + 0.5;
        const v = 0.5 - (s.g.flip[1] ? -1 : 1) * (local[1] / size[1]);
        const args: Record<string, number> = {};
        const [l, top, r, b] = s.g.crop;
        if (drag.grip[0] < 0) args.left = Math.min(u, r - 0.02);
        if (drag.grip[0] > 0) args.right = Math.max(u, l + 0.02);
        if (drag.grip[1] > 0) args.top = Math.min(v, b - 0.02);
        if (drag.grip[1] < 0) args.bottom = Math.max(v, top + 0.02);
        if (e.shiftKey && drag.grip[0] !== 0 && drag.grip[1] !== 0) {
          // The frame keeps its shape: the height follows the width.
          const w = (args.right ?? r) - (args.left ?? l);
          const hgt = (w * (b - top)) / (r - l);
          if (drag.grip[1] > 0) args.top = b - hgt;
          else args.bottom = top + hgt;
        }
        for (const k of Object.keys(args)) args[k] = Math.max(-4.9, Math.min(5.9, args[k]!));
        app.run('graphic.crop', { graphic: drag.id, ...args, gesture: drag.gesture }, true);
        return true;
      }
      case 'box':
        drag.to = q;
        this.table.draw();
    }
    return true;
  }

  /** The grip follows the pointer and the opposite side stays. A corner keeps the proportions unless Shift. */
  private resize(drag: Extract<Drag, { kind: 'grip' }>, q: P, free: boolean): void {
    const p = this.pattern(drag.start.pattern);
    if (!p) return;
    const { start, size, grip } = drag;
    const local = turn([fromTable(p, q)[0] - start.at[0], fromTable(p, q)[1] - start.at[1]], -start.angle);
    const reach = [(grip[0] * local[0]) / size[0] + 0.5, (grip[1] * local[1]) / size[1] + 0.5];
    let fx = grip[0] === 0 ? 1 : Math.max(0.02, reach[0]!);
    let fy = grip[1] === 0 ? 1 : Math.max(0.02, reach[1]!);
    if (grip[0] !== 0 && grip[1] !== 0 && !free) fx = fy = Math.max(fx, fy);
    const [w, hgt] = [size[0] * fx, size[1] * fy];
    if (w < 1 || hgt < 1) return;
    const off = turn([(grip[0] * (w - size[0])) / 2, (grip[1] * (hgt - size[1])) / 2], start.angle);
    this.app.run('graphic.update', { graphic: drag.id, width: w, height: hgt, keep_ratio: false, x: start.at[0] + off[0], y: start.at[1] + off[1], gesture: drag.gesture }, true);
  }

  up(): void {
    const { app, drag } = this;
    this.drag = null;
    if (drag?.kind !== 'box') return;
    const [a, b] = [drag.from, drag.to];
    const inside = (q: P) => q[0] >= Math.min(a[0], b[0]) && q[0] <= Math.max(a[0], b[0]) && q[1] >= Math.min(a[1], b[1]) && q[1] <= Math.max(a[1], b[1]);
    const found = (app.state.garment.artwork.graphics ?? []).filter((g) => {
      const p = this.pattern(g.pattern);
      return p && inside(toTable(p, g.at));
    });
    if (found.length > 0) app.setUi({ selection: { kind: 'graphic', id: found[0]!.id }, art: { ...app.ui.art, also: found.slice(1).map((g) => g.id) } });
    this.table.draw();
  }

  cancel(): boolean {
    const { art } = this.app.ui;
    if (!this.active() || !(art.adding || art.paste || art.crop || this.drag)) return false;
    this.drag = null;
    setArt(this.app, { adding: null, paste: null, crop: false });
    return true;
  }
}

/** Picks one of the graphics under the pointer. Where several lie over each other, a list lets one be chosen. */
function pickOne(app: App, here: number[], more: boolean, x: number, y: number): void {
  const now = chosenGraphics(app);
  if (more) {
    const id = here[0]!;
    if (now.length === 0) app.setUi({ selection: { kind: 'graphic', id }, art: { ...app.ui.art, also: [] } });
    else setArt(app, { also: now.slice(1).includes(id) ? now.slice(1).filter((g) => g !== id) : [...now.slice(1), id] });
    return;
  }
  document.querySelector('.art-pick')?.remove();
  // What is picked already stays picked: the click is the start of a drag.
  if (!here.some((id) => now.includes(id))) app.setUi({ selection: { kind: 'graphic', id: here[0]! }, art: { ...app.ui.art, also: [] } });
  if (here.length < 2) return;
  const list = h(
    'div',
    { class: 'menu floating art-pick', style: `left:${Math.min(x + 12, window.innerWidth - 200)}px;top:${Math.min(y + 12, window.innerHeight - 40 * here.length - 60)}px` },
    h('div', { class: 'menu-heading' }, t('art.pickOne')),
    here.map((id) =>
      h('button', { class: 'menu-item', type: 'button', onclick: () => {
        list.remove();
        app.setUi({ selection: { kind: 'graphic', id }, art: { ...app.ui.art, also: [] } });
      } }, styleOf(app, graphicOf(app, id)?.style ?? 0)?.name ?? '?'),
    ),
  );
  document.body.append(list);
  window.setTimeout(() => {
    const close = (e: Event) => {
      if (list.contains(e.target as Node)) return;
      list.remove();
      window.removeEventListener('pointerdown', close, true);
    };
    window.addEventListener('pointerdown', close, true);
  });
}

interface Touched {
  hit: boolean;
  pattern: number;
  x: number;
  y: number;
}

/** The same tools on the cloth of the fitting room. Null lets the drag turn the camera. */
export function artGrab(app: App, rayArgs: (ray: Ray) => Record<string, unknown>, ray: Ray): Hold | null {
  const pick = (r: Ray) => app.engine.execute<Touched>('trims.pick', rayArgs(r));
  const hit = pick(ray);
  if (!hit.hit) return null;
  const nothing: Hold = { move: () => undefined, end: () => undefined };
  const gesture = app.gesture();
  let last: P = [hit.x, hit.y];
  if (app.ui.tool === 'texture') {
    app.select({ kind: 'pattern', id: hit.pattern });
    return {
      move: (r) => {
        const now = pick(r);
        if (!now.hit || now.pattern !== hit.pattern) return;
        app.run('texture.move', { pattern: hit.pattern, dx: now.x - last[0], dy: now.y - last[1], gesture }, true);
        last = [now.x, now.y];
      },
      end: () => undefined,
    };
  }
  if (putGraphic(app, hit.pattern, hit.x, hit.y, false)) return nothing;
  const here = app.engine.execute<{ graphics: number[] }>('graphic.pick', { pattern: hit.pattern, x: hit.x, y: hit.y }).graphics;
  const id = here[0];
  if (id === undefined) return null;
  if (!chosenGraphics(app).includes(id)) app.setUi({ selection: { kind: 'graphic', id }, art: { ...app.ui.art, also: [] } });
  return {
    move: (r) => {
      const now = pick(r);
      if (!now.hit || now.pattern !== hit.pattern) return;
      app.run('graphic.move', { graphics: chosenGraphics(app), dx: now.x - last[0], dy: now.y - last[1], alone: app.ui.art.alone, gesture }, true);
      last = [now.x, now.y];
    },
    end: () => undefined,
  };
}

// ---- the gizmo --------------------------------------------------------------------------------------------

type Handle = 'both' | 'width' | 'height' | 'turn' | 'grain';

/**
 * In the corner of a view while one of the tools is in hand: arrows that scale the picture and an arc that
 * turns it, for the selected piece's fabric or the selected graphic; for a fabric, also an arc for the grain.
 * The right button on one of them asks for the number.
 */
export function artGizmo(app: App): HTMLElement {
  const root = h('div', { class: 'ov art-gizmo', hidden: true });
  const now = () => {
    const s = app.ui.selection;
    if (app.ui.tool === 'texture' && s?.kind === 'pattern') {
      const p = app.state.garment.patterns.find((x) => x.id === s.id);
      const f = p && app.state.garment.fabrics.find((x) => x.id === p.fabric);
      return p && f ? { fabric: f, p, size: sizeOf(f.material), angle: f.material?.angle ?? 0, has: Object.keys(f.material?.maps ?? {}).length > 0 } : null;
    }
    const g = app.ui.tool === 'graphic' && s?.kind === 'graphic' ? graphicOf(app, s.id) : undefined;
    return g ? { g, size: sizeOf(styleOf(app, g.style)?.material), angle: g.angle, has: true } : null;
  };
  type Now = NonNullable<ReturnType<typeof now>>;
  const apply = (x: Now, handle: Handle, value: { factor?: number; angle?: number; to?: number }, gesture?: string) => {
    const more = gesture ? { gesture } : {};
    if (handle === 'grain') {
      if (x.p) app.run('texture.turn', { pattern: x.p.id, angle: value.to ?? (x.p.cutting?.grain ?? 0) + (value.angle ?? 0), ...more }, true);
      return;
    }
    const command = x.fabric ? 'fabric.set-texture' : 'graphic.update';
    const on = x.fabric ? { fabric: x.fabric.id } : { graphic: x.g!.id };
    if (handle === 'turn') {
      app.run(command, { ...on, angle: value.to ?? x.angle + (value.angle ?? 0), ...more }, true);
      return;
    }
    const size = (k: 0 | 1) => Math.max(0.5, value.to ?? x.size[k] * (value.factor ?? 1));
    if (handle === 'both') {
      const width = size(0);
      app.run(command, { ...on, width, height: (x.size[1] * width) / x.size[0], keep_ratio: false, ...more }, true);
    } else app.run(command, { ...on, [handle]: size(handle === 'width' ? 0 : 1), keep_ratio: false, ...more }, true);
  };
  const start = (handle: Handle) => (e: PointerEvent) => {
    const x = now();
    if (!x || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const el = e.currentTarget as Element;
    el.setPointerCapture(e.pointerId);
    const gesture = app.gesture();
    const box = root.querySelector('svg')!.getBoundingClientRect();
    const [cx, cy] = [box.left + box.width / 2, box.top + box.height / 2];
    const angleOf = (ev: PointerEvent) => (Math.atan2(cy - ev.clientY, ev.clientX - cx) * 180) / Math.PI;
    const from = { x: e.clientX, y: e.clientY, angle: angleOf(e) };
    const move = (ev: Event) => {
      const p = ev as PointerEvent;
      if (handle === 'turn' || handle === 'grain') {
        const first = handle === 'turn' ? x.angle : (x.p?.cutting?.grain ?? 0);
        const to = first + angleOf(p) - from.angle;
        apply(x, handle, { to: p.shiftKey ? snap(to, 45) : to }, gesture);
        return;
      }
      const far = handle === 'width' ? p.clientX - from.x : handle === 'height' ? from.y - p.clientY : (p.clientX - from.x + from.y - p.clientY) / 2;
      apply(x, handle, { factor: Math.exp(far * 0.01) }, gesture);
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
  };
  /** The number itself, typed. */
  const ask = (handle: Handle) => (e: Event) => {
    e.preventDefault();
    e.stopPropagation();
    const x = now();
    if (!x) return;
    const value = handle === 'turn' ? x.angle : handle === 'grain' ? (x.p?.cutting?.grain ?? 0) : x.size[handle === 'height' ? 1 : 0];
    root.querySelector('.art-ask')?.remove();
    const input = h('input', { class: 'text-input num', type: 'number', step: 'any', value: Number(value.toFixed(2)), 'aria-label': t(`gizmo.${handle}`) });
    const done = () => {
      const typed = Number(input.value);
      form.remove();
      if (Number.isFinite(typed)) apply(x, handle, { to: typed });
    };
    const form = h('div', { class: 'art-ask' }, h('span', { class: 'field-label' }, t(`gizmo.${handle}`)), input, h('span', { class: 'unit' }, handle === 'turn' || handle === 'grain' ? '°' : 'mm'));
    input.addEventListener('keydown', (ev) => {
      ev.stopPropagation();
      if (ev.key === 'Enter') done();
      if (ev.key === 'Escape') form.remove();
    });
    root.append(form);
    input.select();
  };
  const svg = (): SVGSVGElement => {
    const el = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    el.setAttribute('viewBox', '-50 -50 100 100');
    el.setAttribute('width', '100');
    el.setAttribute('height', '100');
    const add = (handle: Handle, d: string, dashed = false) => {
      const g = document.createElementNS('http://www.w3.org/2000/svg', 'g');
      g.setAttribute('class', `gizmo-handle gizmo-${handle}`);
      g.setAttribute('data-handle', handle);
      const title = document.createElementNS('http://www.w3.org/2000/svg', 'title');
      title.textContent = t(`gizmo.${handle}`);
      g.append(title);
      for (const wide of [true, false]) {
        const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
        path.setAttribute('d', d);
        path.setAttribute('class', wide ? 'gizmo-reach' : 'gizmo-line');
        if (dashed && !wide) path.setAttribute('stroke-dasharray', '3 3');
        g.append(path);
      }
      g.addEventListener('pointerdown', start(handle) as EventListener);
      g.addEventListener('contextmenu', ask(handle));
      el.append(g);
    };
    add('width', 'M-6 0H28M22 -5L28 0L22 5');
    add('height', 'M0 6V-28M-5 -22L0 -28L5 -22');
    add('both', 'M4 -4L20 -20M12 -20H20V-12');
    add('turn', 'M-38 0A38 38 0 0 1 0 -38A38 38 0 0 1 38 0', true);
    if (app.ui.tool === 'texture') add('grain', 'M-32 18A37 37 0 0 0 32 18M0 18V32M-4 27L0 32L4 27');
    return el;
  };
  const render = () => {
    const x = now();
    const asked = root.querySelector('.art-ask');
    root.hidden = !x;
    if (!x || (asked && asked.contains(document.activeElement))) return;
    // While a handle is being dragged it has to stay where it is.
    if (!root.querySelector('svg') || root.dataset.tool !== app.ui.tool || root.dataset.lang !== app.ui.lang) {
      root.dataset.tool = app.ui.tool;
      root.dataset.lang = app.ui.lang;
      setChildren(root, svg(), h('div', { class: 'gizmo-read muted' }));
    }
    const read = root.querySelector('.gizmo-read') as HTMLElement;
    read.textContent = x.has ? `${x.size[0].toFixed(1)} × ${x.size[1].toFixed(1)} mm · ${x.angle.toFixed(0)}°` : t('gizmo.noPicture');
  };
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return root;
}

/** What the card beside the tools says of the graphic tool, with its buttons. */
export function graphicCard(app: App): (HTMLElement | null)[] {
  const { adding, paste, crop } = app.ui.art;
  const chip = (label: string, on: boolean, run: () => void) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(on), onclick: run }, label);
  const last = images(app).length > 0;
  return [
    h('div', { class: 'row trim-tools' }, chip(t('art.addGraphic'), !!adding, () => void startGraphic(app)), chip(t('art.crop'), crop, () => setArt(app, { crop: !crop })), chip(t('art.distances'), app.ui.art.measures !== null, () => setArt(app, { measures: app.ui.art.measures ? null : 'outline' })), chip(t('art.alone'), app.ui.art.alone, () => setArt(app, { alone: !app.ui.art.alone }))),
    h('p', null, t(paste ? 'art.pasteHint' : adding ? 'art.addHint' : crop ? 'art.cropHint' : last ? 'help.graphic1' : 'art.startHint')),
  ];
}
