// Trims on the pattern table: drawn, picked, put down, dragged. The table hands over its gestures
// while the trims tool is in hand.

import type { App } from './app';
import type { PatternData } from './engine';
import type { P } from './nodes';
import {
  type EdgePlace,
  fastenAt,
  fastenBox,
  type Fastener,
  followsEdges,
  pickFastener,
  glueAt,
  holeAt,
  laceAt,
  lacingOf,
  placeAt,
  placedPart,
  type RunArgs,
  runBetween,
  type RunKind,
  setTrim,
  trimAlong,
  type TrimLine,
  wholeEdge,
} from './trims';

/** What of the table this needs. */
export interface Table {
  scale: number;
  ink: string;
  paper: string;
  toScreen(q: P): P;
  draw(): void;
  toTable(p: PatternData, q: P): P;
  fromTable(p: PatternData, q: P): P;
  /** The nearest edge within reach of a place, and where on it. */
  edgeUnder(q: P): (EdgePlace & { where: P }) | null;
  /** The piece a place is on. */
  pieceUnder(q: P): PatternData | null;
  edgeLine(ref: { pattern: number; point: number }): P[] | null;
  part(line: P[], span: [number, number]): P[];
  nearest(q: P, line: P[]): { distance: number; at: number; where: P };
  length(mm: number): string;
}

type Drag =
  | { kind: 'buttons'; last: P; from: P; gesture: string; moved: boolean; id: number }
  | { kind: 'run'; from: EdgePlace; to: EdgePlace }
  | { kind: 'end'; of: RunKind; id: number; start: boolean; gesture: string }
  | { kind: 'shift'; of: 'topstitch' | 'puckering'; id: number; at: number; gesture: string }
  | { kind: 'slider'; id: number; line: P[]; gesture: string }
  | { kind: 'box'; from: P; to: P };

export class TrimTable {
  private drag: Drag | null = null;
  private pointer: P = [0, 0];

  constructor(
    private app: App,
    private view: Table,
  ) {}

  private piece(id: number): PatternData | undefined {
    return this.app.state.garment.patterns.find((p) => p.id === id);
  }

  private place(f: Fastener): P {
    const p = this.piece(f.pattern);
    return p ? this.view.toTable(p, f.at) : [0, 0];
  }

  private lines(x: TrimLine): P[][] {
    const p = this.piece(x.pattern);
    if (!p) return [];
    return x.lines.map((flat) => {
      const out: P[] = [];
      for (let i = 0; i + 1 < flat.length; i += 2) out.push(this.view.toTable(p, [flat[i]!, flat[i + 1]!]));
      return out;
    });
  }

  private reachOf(f: Fastener): number {
    const t = this.app.state.garment.trims;
    const find = <T extends { id: number }>(list: T[]) => list.find((s) => s.id === f.style) ?? list[0]!;
    return f.part === 'button' ? find(t.buttonStyles).width : f.part === 'buttonhole' ? find(t.buttonholeStyles).size : find(t.snapStyles).width;
  }

  private fastenerAt(q: P): Fastener | null {
    let best: { d: number; f: Fastener } | null = null;
    for (const f of this.app.state.garment.trims.fasteners) {
      if (this.piece(f.pattern)?.cutting?.locked) continue;
      const at = this.place(f);
      const d = Math.hypot(at[0] - q[0], at[1] - q[1]);
      if (d <= Math.max(this.reachOf(f) / 2, 9 / this.view.scale) && (!best || d < best.d)) best = { d, f };
    }
    return best?.f ?? null;
  }

  /** The topstitch, piping, binding or zipper under a place. */
  private lineAt(q: P): { of: RunKind | 'zipper' | 'glue'; id: number; line: P[]; at: number } | null {
    for (const x of [...this.app.state.trimLines].reverse()) {
      for (const line of this.lines(x)) {
        const n = this.view.nearest(q, line);
        if (n.distance * this.view.scale <= 7) return { of: x.kind, id: x.id, line, at: n.at };
      }
    }
    return null;
  }

  /** The two ends of the selected topstitch, piping or binding, where they can be taken. */
  private ends(): { of: RunKind; id: number; at: [P, P] } | null {
    const s = this.app.ui.selection;
    if (s?.kind !== 'trim' || s.of === 'fastener' || s.of === 'zipper' || s.of === 'glue' || s.of === 'lacing' || s.ids.length !== 1) return null;
    const t = this.app.state.garment.trims;
    const all = s.of === 'topstitch' ? t.topstitches : s.of === 'piping' ? t.pipings : s.of === 'puckering' ? t.puckering : t.bindings;
    const run = all.find((x) => x.id === s.ids[0])?.run;
    const [from, to] = run ? [this.view.edgeLine({ pattern: run.pattern, point: run.from }), this.view.edgeLine({ pattern: run.pattern, point: run.to })] : [null, null];
    if (!run || !from || !to) return null;
    const at = (line: P[], v: number): P => (v <= 0 ? line[0]! : v >= 1 ? line.at(-1)! : this.view.part(line, [0, v]).at(-1)!);
    return { of: s.of, id: s.ids[0]!, at: [at(from, run.fromAt), at(to, run.toAt)] };
  }

  /** Where a zipper's slider is on each of its halves. */
  private sliders(): { id: number; line: P[]; at: P }[] {
    return this.app.state.trimLines
      .filter((x) => x.kind === 'zipper')
      .flatMap((x) => {
        const slider = this.app.state.garment.trims.zippers.find((z) => z.id === x.id)?.slider ?? 1;
        return this.lines(x).filter((l) => l.length > 1).map((line) => ({ id: x.id, line, at: slider <= 0 ? line[0]! : this.view.part(line, [0, slider]).at(-1)! }));
      });
  }

  // ---- drawing --------------------------------------------------------------------------------

  draw(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { view, app } = this;
    const { trims, fabrics } = app.state.garment;
    const s = app.ui.selection;
    const chosen = (of: string, id: number) => s?.kind === 'trim' && s.of === of && s.ids.includes(id);
    const halo = (line: P[]) => {
      path(line);
      ctx.strokeStyle = view.ink;
      ctx.globalAlpha = 0.35;
      ctx.lineWidth = 9;
      ctx.stroke();
      ctx.globalAlpha = 1;
    };
    ctx.lineCap = 'butt';
    for (const x of app.state.trimLines) {
      const lines = this.lines(x);
      if (x.kind === 'topstitch') {
        const on = trims.topstitches.find((t) => t.id === x.id);
        const style = trims.topstitchStyles.find((t) => t.id === on?.style) ?? trims.topstitchStyles[0];
        if (!style) continue;
        for (const line of lines) {
          if (chosen('topstitch', x.id)) halo(line);
          // One only on the back is not seen from here.
          if (trims.hideTopstitches || style.face === 'back') continue;
          ctx.strokeStyle = style.color;
          ctx.lineWidth = Math.max(1, style.thread * view.scale);
          if (style.kind === 'run') {
            path(line);
            ctx.setLineDash([Math.max(2, style.length * view.scale), Math.max(1, Math.max(style.space, 0.2) * view.scale)]);
          } else {
            path(this.zigzag(line, style.length + style.space, style.kind === 'overlock' ? [0, style.width] : [-style.width / 2, style.width / 2]));
          }
          ctx.stroke();
          ctx.setLineDash([]);
        }
      } else if (x.kind === 'piping') {
        const on = trims.pipings.find((t) => t.id === x.id);
        if (!on || !lines[0]) continue;
        if (chosen('piping', x.id)) halo(lines[0]);
        // One that is hidden is still there to be picked.
        ctx.globalAlpha = on.hidden || trims.hidePiping ? 0.3 : 1;
        path(lines[0]);
        ctx.strokeStyle = fabrics.find((f) => f.id === on.fabric)?.color ?? '#cccccc';
        ctx.lineWidth = Math.max(3, on.width * view.scale);
        ctx.stroke();
        ctx.strokeStyle = view.ink;
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.globalAlpha = 1;
      } else if (x.kind === 'binding') {
        const on = trims.bindings.find((t) => t.id === x.id);
        if (!on || !lines[0] || !lines[1]) continue;
        path([...lines[0], ...[...lines[1]].reverse()], true);
        ctx.fillStyle = fabrics.find((f) => f.id === on.fabric)?.color ?? '#cccccc';
        ctx.globalAlpha = 0.85;
        ctx.fill();
        ctx.globalAlpha = 1;
        if (chosen('binding', x.id)) halo(lines[0]);
        path(lines[1]);
        ctx.strokeStyle = view.ink;
        ctx.lineWidth = 1;
        if (on.cover === 'under') ctx.setLineDash([4, 3]);
        ctx.stroke();
        ctx.setLineDash([]);
      } else if (x.kind === 'glue') {
        // The area glued, shaded, its outline dashed.
        if (!lines[0]) continue;
        if (chosen('glue', x.id)) halo(lines[0]);
        path(lines[0], true);
        ctx.fillStyle = view.ink;
        ctx.globalAlpha = 0.12;
        ctx.fill();
        ctx.globalAlpha = 1;
        ctx.strokeStyle = view.ink;
        ctx.lineWidth = 1.5;
        ctx.setLineDash([6, 3]);
        ctx.stroke();
        ctx.setLineDash([]);
      } else if (x.kind === 'puckering') {
        // The line it follows, and its band beside it on each side it is on: a near and a far side each.
        const on = trims.puckering.find((t) => t.id === x.id);
        if (!on || !lines[0]) continue;
        if (chosen('puckering', x.id)) halo(lines[0]);
        const sides = (lines.length - 1) / 2;
        ctx.globalAlpha = trims.hidePuckering ? 0.25 : 1;
        for (let k = 0; k < sides; k++) {
          const [near, far] = [lines[1 + k], lines[1 + sides + k]];
          if (!near || !far) continue;
          path([...near, ...[...far].reverse()], true);
          ctx.fillStyle = view.ink;
          ctx.globalAlpha *= 0.18;
          ctx.fill();
          ctx.globalAlpha = trims.hidePuckering ? 0.25 : 1;
          // Its wrinkles, as short strokes across the band.
          ctx.strokeStyle = view.ink;
          ctx.lineWidth = 1;
          ctx.setLineDash([2, 3]);
          path(near);
          ctx.stroke();
          path(far);
          ctx.stroke();
          ctx.setLineDash([]);
        }
        ctx.globalAlpha = 1;
      } else {
        const on = trims.zippers.find((t) => t.id === x.id);
        const style = trims.zipperStyles.find((t) => t.id === on?.style) ?? trims.zipperStyles[0];
        if (!on || !style || !lines[0]) continue;
        if (chosen('zipper', x.id)) halo(lines[0]);
        ctx.strokeStyle = view.ink;
        ctx.lineWidth = Math.max(4, style.gauge * view.scale);
        ctx.setLineDash([Math.max(1, style.gauge * 0.25 * view.scale), Math.max(1.5, style.gauge * 0.27 * view.scale)]);
        path(lines[0]);
        ctx.globalAlpha = on.active ? 1 : 0.35;
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.globalAlpha = 1;
      }
    }
    // The holes picked for a cord, or those of the lacing chosen, numbered in the order it takes them.
    const lacing = s?.kind === 'trim' && s.of === 'lacing' ? trims.lacings.find((l) => l.id === s.ids[0]) : undefined;
    const picked = app.ui.trim.tool === 'lace' && app.ui.trim.lace.length > 0 ? app.ui.trim.lace : (lacing?.holes.map((h) => h.line) ?? []);
    picked.forEach((line, k) => {
      const ring = this.holeRing(line);
      if (!ring) return;
      path(ring, true);
      ctx.strokeStyle = view.ink;
      ctx.lineWidth = 2.5;
      ctx.stroke();
      const middle = ring.reduce((a, q) => [a[0] + q[0] / ring.length, a[1] + q[1] / ring.length] as P, [0, 0] as P);
      const [x, y] = view.toScreen(middle);
      ctx.font = '600 11px Inter, system-ui, sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillStyle = view.paper;
      ctx.beginPath();
      ctx.arc(x + 12, y - 12, 8, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = view.ink;
      ctx.fillText(String(k + 1), x + 12, y - 12);
    });
    for (const slider of this.sliders()) {
      const [x, y] = view.toScreen(slider.at);
      ctx.beginPath();
      ctx.arc(x, y, 6, 0, Math.PI * 2);
      ctx.fillStyle = view.paper;
      ctx.fill();
      ctx.lineWidth = 2;
      ctx.strokeStyle = view.ink;
      ctx.stroke();
    }
    const tool = app.ui.tool === 'trim' ? app.ui.trim.tool : null;
    if (!trims.hideButtons || tool) {
      for (const f of trims.fasteners) {
        const waiting = app.ui.trim.fasten.includes(f.id);
        this.drawFastener(ctx, f, this.place(f), f.active ? 1 : 0.35);
        if (chosen('fastener', f.id) || waiting) {
          const [x, y] = view.toScreen(this.place(f));
          ctx.beginPath();
          ctx.arc(x, y, Math.max(8, (this.reachOf(f) / 2) * view.scale + 5), 0, Math.PI * 2);
          ctx.strokeStyle = view.ink;
          ctx.lineWidth = 2;
          if (waiting) ctx.setLineDash([3, 3]);
          ctx.stroke();
          ctx.setLineDash([]);
        }
        const to = trims.fasteners.find((x) => x.id === f.fastenedTo);
        if (to && (tool || chosen('fastener', f.id) || chosen('fastener', to.id))) {
          // A thread between the two that are fastened.
          path([this.place(f), this.place(to)]);
          ctx.strokeStyle = view.ink;
          ctx.lineWidth = 1;
          ctx.setLineDash([2, 4]);
          ctx.stroke();
          ctx.setLineDash([]);
        }
      }
    }
    this.drawMeasures(ctx, path);
    const ends = tool === 'move' ? this.ends() : null;
    for (const at of ends?.at ?? []) {
      const [x, y] = view.toScreen(at);
      ctx.fillStyle = view.paper;
      ctx.fillRect(x - 4, y - 4, 8, 8);
      ctx.strokeStyle = view.ink;
      ctx.lineWidth = 1.5;
      ctx.strokeRect(x - 4, y - 4, 8, 8);
    }
    if (tool) this.drawHeld(ctx, path);
  }

  /** What the tool in hand is about to do. */
  private drawHeld(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { view, app } = this;
    const { tool, paste, zip } = app.ui.trim;
    const drag = this.drag;
    ctx.strokeStyle = view.ink;
    const stretch = (run: RunArgs | null) => {
      const p = run && this.piece(run.pattern);
      if (!run || !p) return;
      for (const line of this.stretches(run)) {
        path(line);
        ctx.lineWidth = 5;
        ctx.stroke();
      }
    };
    stretch(zip);
    if (drag?.kind === 'run') stretch(runBetween(app, drag.from, drag.to));
    if (drag?.kind === 'box') {
      const [a, b] = [drag.from, drag.to];
      path([a, [b[0], a[1]], b, [a[0], b[1]]], true);
      ctx.setLineDash([3, 3]);
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.setLineDash([]);
    }
    if (drag) return;
    if (followsEdges(tool)) {
      const e = view.edgeUnder(this.pointer);
      if (!e) return;
      const [x, y] = view.toScreen(e.where);
      ctx.beginPath();
      ctx.arc(x, y, 4, 0, Math.PI * 2);
      ctx.fillStyle = view.ink;
      ctx.fill();
    } else if (paste) {
      const all = app.state.garment.trims.fasteners.filter((f) => paste.ids.includes(f.id));
      const first = all.find((f) => f.id === paste.ids[0]);
      const p = view.pieceUnder(this.pointer);
      for (const f of first && p ? all : []) {
        const at = view.fromTable(p!, this.pointer);
        const away = f.at[0] - first!.at[0];
        this.drawFastener(ctx, { ...f, pattern: p!.id }, view.toTable(p!, [at[0] + (paste.mirror ? -away : away), at[1] + f.at[1] - first!.at[1]]), 0.5);
      }
    } else if (placedPart(tool) && view.pieceUnder(this.pointer)) {
      const [x, y] = view.toScreen(this.pointer);
      ctx.beginPath();
      ctx.arc(x, y, 3, 0, Math.PI * 2);
      ctx.fillStyle = view.ink;
      ctx.fill();
    }
  }

  private stretches(run: RunArgs): P[][] {
    const p = this.piece(run.pattern);
    if (!p) return [];
    const own = [p.points.map((x) => x.id), ...(p.inner ?? []).map((l) => l.points.map((x) => x.id))].find((ids) => ids.includes(run.point)) ?? [];
    const out: P[][] = [];
    const add = (point: number, span: [number, number]) => {
      const line = this.view.edgeLine({ pattern: run.pattern, point });
      if (line && span[1] - span[0] > 1e-4) out.push(this.view.part(line, span));
    };
    const [i, j] = [own.indexOf(run.point), own.indexOf(run.to_point)];
    if (i === j && run.from < run.to) add(run.point, [run.from, run.to]);
    else {
      add(run.point, [run.from, 1]);
      for (let k = (i + 1) % own.length; k !== j; k = (k + 1) % own.length) add(own[k]!, [0, 1]);
      add(run.to_point, [0, run.to]);
    }
    return out;
  }

  private zigzag(line: P[], pitch: number, [low, high]: [number, number]): P[] {
    // Too small to be told apart: the line itself.
    if (pitch * this.view.scale < 2) return line;
    let total = 0;
    for (let i = 1; i < line.length; i++) total += Math.hypot(line[i]![0] - line[i - 1]![0], line[i]![1] - line[i - 1]![1]);
    const out: P[] = [];
    let [seg, walked] = [1, 0];
    for (let k = 0, d = 0; d <= total; k++, d = (k * pitch) / 2) {
      const length = () => Math.hypot(line[seg]![0] - line[seg - 1]![0], line[seg]![1] - line[seg - 1]![1]);
      while (seg + 1 < line.length && walked + length() < d) {
        walked += length();
        seg++;
      }
      const [a, b, l] = [line[seg - 1]!, line[seg]!, length() || 1];
      const [ux, uy] = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
      const side = k % 2 === 0 ? low : high;
      out.push([a[0] + ux * (d - walked) - uy * side, a[1] + uy * (d - walked) + ux * side]);
    }
    return out;
  }

  private drawFastener(ctx: CanvasRenderingContext2D, f: Fastener, at: P, alpha: number): void {
    const { view } = this;
    const t = this.app.state.garment.trims;
    const find = <T extends { id: number }>(list: T[]) => list.find((s) => s.id === f.style) ?? list[0]!;
    const k = view.scale;
    const [x, y] = view.toScreen(at);
    ctx.save();
    ctx.globalAlpha = f.back ? alpha * 0.6 : alpha;
    ctx.translate(x, y);
    ctx.rotate((-(f.angle + (this.piece(f.pattern)?.rotation ?? 0)) * Math.PI) / 180);
    ctx.strokeStyle = view.ink;
    ctx.lineWidth = 1;
    if (f.part === 'buttonhole') {
      const s = find(t.buttonholeStyles);
      const [w, h] = [Math.max(6, s.size * k), Math.max(3, s.band * 2 * k)];
      ctx.beginPath();
      ctx.roundRect(-w / 2 - h / 4, -h / 2, w + h / 2, h, s.shape === 'straight' ? 1 : h / 2);
      ctx.fillStyle = s.color;
      ctx.fill();
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(-w / 2, 0);
      ctx.lineTo(w / 2, 0);
      ctx.strokeStyle = '#000000';
      ctx.stroke();
      if (s.shape === 'keyhole') {
        ctx.beginPath();
        ctx.arc(w / 2, 0, Math.max(1.5, h * 0.35), 0, Math.PI * 2);
        ctx.stroke();
      }
    } else if (f.part === 'button') {
      const s = find(t.buttonStyles);
      const r = Math.max(3.5, (s.width / 2) * k);
      ctx.beginPath();
      if (s.shape === 'square') ctx.roundRect(-r, -r, 2 * r, 2 * r, r * 0.3);
      else if (s.shape === 'toggle') ctx.ellipse(0, 0, r, Math.max(2, Math.min(r, s.thickness * 0.75 * k)), 0, 0, Math.PI * 2);
      else ctx.arc(0, 0, r, 0, Math.PI * 2);
      ctx.fillStyle = s.color;
      ctx.fill();
      ctx.stroke();
      const a = r * 0.25;
      const holes: P[] = s.holes === 0 ? [] : s.holes === 2 || s.shape === 'toggle' ? [[-a, 0], [a, 0]] : [[-a, -a], [a, -a], [a, a], [-a, a]];
      ctx.fillStyle = '#000000';
      for (const [hx, hy] of holes) {
        ctx.beginPath();
        ctx.arc(hx, hy, Math.max(0.7, r * 0.1), 0, Math.PI * 2);
        ctx.fill();
      }
    } else {
      const r = Math.max(3.5, (find(t.snapStyles).width / 2) * k);
      ctx.beginPath();
      ctx.arc(0, 0, r, 0, Math.PI * 2);
      ctx.fillStyle = find(t.snapStyles).color;
      ctx.fill();
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(0, 0, r * 0.4, 0, Math.PI * 2);
      ctx.fillStyle = '#000000';
      // The stud stands out, the socket is a well.
      if (f.part === 'stud') ctx.stroke();
      else ctx.fill();
    }
    ctx.restore();
  }

  /** The distances from the middle of the selected button to the outline, for the sides asked for. */
  private drawMeasures(ctx: CanvasRenderingContext2D, path: (line: P[]) => void): void {
    const { view, app } = this;
    const s = app.ui.selection;
    const show = app.ui.trim.measure;
    if (s?.kind !== 'trim' || s.of !== 'fastener' || s.ids.length !== 1 || !Object.values(show).some(Boolean)) return;
    const f = app.state.garment.trims.fasteners.find((x) => x.id === s.ids[0]);
    const p = f && this.piece(f.pattern);
    if (!f || !p) return;
    const d = app.engine.execute<Record<'left' | 'right' | 'up' | 'down', number | null>>('fastener.measure', { fastener: f.id });
    const ways = { left: [-1, 0], right: [1, 0], up: [0, 1], down: [0, -1] } as const;
    for (const key of ['left', 'right', 'up', 'down'] as const) {
      const far = d[key];
      if (!show[key] || far === null) continue;
      const end: P = [f.at[0] + ways[key][0] * far, f.at[1] + ways[key][1] * far];
      path([view.toTable(p, f.at), view.toTable(p, end)]);
      ctx.strokeStyle = view.ink;
      ctx.lineWidth = 1;
      ctx.stroke();
      const [x, y] = view.toScreen(view.toTable(p, [(f.at[0] + end[0]) / 2, (f.at[1] + end[1]) / 2]));
      const text = view.length(far);
      ctx.font = '500 11px Inter, system-ui, sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      const w = ctx.measureText(text).width + 6;
      ctx.fillStyle = view.paper;
      ctx.fillRect(x - w / 2, y - 8, w, 16);
      ctx.fillStyle = view.ink;
      ctx.fillText(text, x, y);
    }
  }

  /** A hole's outline on the table. */
  private holeRing(line: number): P[] | null {
    const { app, view } = this;
    for (const p of app.state.garment.patterns) {
      const inner = app.state.shapes.find((s) => s.pattern === p.id)?.inner.find((i) => i.line === line);
      if (!inner) continue;
      const out: P[] = [];
      for (const e of inner.edges) for (let i = 0; i + 1 < e.length; i += 2) out.push(view.toTable(p, [e[i]!, e[i + 1]!]));
      return out;
    }
    return null;
  }

  // ---- gestures -------------------------------------------------------------------------------

  /** A press with the trims tool. Returns false when the table should be moved instead. */
  down(q: P, e: PointerEvent): boolean {
    const { app, view } = this;
    this.pointer = q;
    const { tool, paste } = app.ui.trim;
    const near = (at: P) => Math.hypot(at[0] - q[0], at[1] - q[1]) * view.scale <= 9;
    if (paste || placedPart(tool) || tool === 'glue') {
      const p = view.pieceUnder(q);
      if (!p) return false;
      const at = view.fromTable(p, q);
      if (tool === 'glue' && !paste) glueAt(app, p.id, at[0], at[1]);
      else placeAt(app, p.id, at[0], at[1]);
      return true;
    }
    if (tool === 'lace' && !paste) {
      // A hole is picked; a click on a cord chooses its lacing.
      const hole = holeAt(app, q, (p, x) => view.fromTable(p, x));
      if (hole) {
        laceAt(app, hole.line);
        return true;
      }
      const cord = view.pieceUnder(q);
      const lacing = cord ? lacingOf(app, cord.id) : undefined;
      if (lacing) app.setUi({ selection: { kind: 'trim', of: 'lacing', ids: [lacing.id] } });
      return lacing !== undefined;
    }
    if (tool === 'fasten') {
      const f = this.fastenerAt(q);
      if (f) fastenAt(app, f.id);
      else this.drag = { kind: 'box', from: q, to: q };
      return true;
    }
    if (followsEdges(tool)) {
      const edge = view.edgeUnder(q);
      this.drag = edge ? { kind: 'run', from: edge, to: edge } : { kind: 'box', from: q, to: q };
      return true;
    }
    const ends = this.ends();
    const end = ends?.at.findIndex(near) ?? -1;
    if (ends && end >= 0) {
      this.drag = { kind: 'end', of: ends.of, id: ends.id, start: end === 0, gesture: app.gesture() };
      return true;
    }
    const slider = this.sliders().find((s) => near(s.at));
    if (slider) {
      app.setUi({ selection: { kind: 'trim', of: 'zipper', ids: [slider.id] } });
      this.drag = { kind: 'slider', id: slider.id, line: slider.line, gesture: app.gesture() };
      return true;
    }
    const f = this.fastenerAt(q);
    if (f) {
      pickFastener(app, f.id, e.shiftKey);
      if (!e.shiftKey) this.drag = { kind: 'buttons', last: q, from: q, gesture: app.gesture(), moved: false, id: f.id };
      return true;
    }
    const line = this.lineAt(q);
    if (line) {
      const s = app.ui.selection;
      const slides = line.of === 'topstitch' || line.of === 'puckering' ? line.of : null;
      const more = e.shiftKey && slides !== null && s?.kind === 'trim' && s.of === slides;
      app.setUi({ selection: { kind: 'trim', of: line.of, ids: more ? [...new Set([...s.ids, line.id])] : [line.id] } });
      const t = app.state.garment.trims;
      const run = (slides === 'puckering' ? t.puckering : t.topstitches).find((x) => x.id === line.id)?.run;
      const under = view.edgeUnder(q);
      if (slides && !more && run && run.from === run.to && under?.point === run.from) this.drag = { kind: 'shift', of: slides, id: line.id, at: under.at, gesture: app.gesture() };
      return true;
    }
    this.drag = { kind: 'box', from: q, to: q };
    return true;
  }

  move(q: P): void {
    const { app, view } = this;
    this.pointer = q;
    const drag = this.drag;
    if (!drag) {
      view.draw();
      return;
    }
    if (drag.kind === 'box') drag.to = q;
    else if (drag.kind === 'run') drag.to = this.onPath(q, drag.from) ?? drag.to;
    else if (drag.kind === 'buttons') {
      if (!drag.moved && Math.hypot(q[0] - drag.from[0], q[1] - drag.from[1]) * view.scale < 3) return;
      drag.moved = true;
      const s = app.ui.selection;
      if (s?.kind !== 'trim' || s.of !== 'fastener') return;
      const p = this.piece(app.state.garment.trims.fasteners.find((f) => f.id === s.ids[0])?.pattern ?? 0);
      if (!p) return;
      const [a, b] = [view.fromTable(p, drag.last), view.fromTable(p, q)];
      if (app.run('fastener.move', { fasteners: s.ids, dx: b[0] - a[0], dy: b[1] - a[1], gesture: drag.gesture }, true)) drag.last = q;
    } else if (drag.kind === 'slider') {
      app.run('zipper.update', { zipper: drag.id, slider: view.nearest(q, drag.line).at, gesture: drag.gesture }, true);
    } else if (drag.kind === 'end') {
      const t = app.state.garment.trims;
      const run = (drag.of === 'topstitch' ? t.topstitches : drag.of === 'piping' ? t.pipings : drag.of === 'puckering' ? t.puckering : t.bindings).find((x) => x.id === drag.id)?.run;
      const to = run && this.onPath(q, { pattern: run.pattern, point: run.from, at: 0 });
      if (!to) return;
      const ids = drag.of === 'topstitch' ? { topstitches: [drag.id] } : drag.of === 'puckering' ? { puckering: [drag.id] } : { [drag.of]: drag.id };
      app.run(`${drag.of}.update`, { ...ids, ...(drag.start ? { point: to.point, from: to.at } : { to_point: to.point, to: to.at }), gesture: drag.gesture }, true);
    } else {
      const t = app.state.garment.trims;
      const run = (drag.of === 'puckering' ? t.puckering : t.topstitches).find((x) => x.id === drag.id)?.run;
      const line = run && view.edgeLine({ pattern: run.pattern, point: run.from });
      if (!run || !line) return;
      const at = view.nearest(q, line).at;
      const by = Math.max(-run.fromAt, Math.min(1 - run.toAt, at - drag.at));
      const ids = drag.of === 'puckering' ? { puckering: [drag.id] } : { topstitches: [drag.id] };
      if (by !== 0 && app.run(`${drag.of}.update`, { ...ids, from: run.fromAt + by, to: run.toAt + by, gesture: drag.gesture }, true)) drag.at += by;
    }
    view.draw();
  }

  /** The place nearest to the pointer on the path another place is on. */
  private onPath(q: P, start: EdgePlace): EdgePlace | null {
    const p = this.piece(start.pattern);
    const own = p && [p.points, ...(p.inner ?? []).map((l) => l.points)].find((points) => points.some((x) => x.id === start.point));
    let best: (EdgePlace & { distance: number }) | null = null;
    for (const { id } of own ?? []) {
      const line = this.view.edgeLine({ pattern: start.pattern, point: id });
      const n = line && this.view.nearest(q, line);
      if (n && (!best || n.distance < best.distance)) best = { pattern: start.pattern, point: id, at: n.at, distance: n.distance };
    }
    // Near a corner it is the corner.
    const line = best && this.view.edgeLine(best);
    if (best && line) {
      const px = (end: P) => Math.hypot(end[0] - q[0], end[1] - q[1]) * this.view.scale;
      if (px(line[0]!) < 8) best.at = 0;
      else if (px(line.at(-1)!) < 8) best.at = 1;
    }
    return best && { pattern: best.pattern, point: best.point, at: best.at };
  }

  up(): void {
    const { app, view } = this;
    const drag = this.drag;
    this.drag = null;
    if (drag?.kind === 'run') {
      const [a, b] = [this.placeOf(drag.from), this.placeOf(drag.to)];
      const clicked = a && b && Math.hypot(a[0] - b[0], a[1] - b[1]) * view.scale < 6;
      const run = clicked ? wholeEdge(drag.from) : runBetween(app, drag.from, drag.to);
      if (run) trimAlong(app, run);
    } else if (drag?.kind === 'box') this.box(drag.from, drag.to);
    view.draw();
  }

  private placeOf(e: EdgePlace): P | null {
    const line = this.view.edgeLine(e);
    return line && (e.at <= 0 ? line[0]! : e.at >= 1 ? line.at(-1)! : this.view.part(line, [0, e.at]).at(-1)!);
  }

  private box(a: P, b: P): void {
    const { app, view } = this;
    const { tool } = app.ui.trim;
    const small = Math.hypot(b[0] - a[0], b[1] - a[1]) * view.scale < 4;
    const inside = (q: P) => q[0] >= Math.min(a[0], b[0]) && q[0] <= Math.max(a[0], b[0]) && q[1] >= Math.min(a[1], b[1]) && q[1] <= Math.max(a[1], b[1]);
    if (small) {
      if (tool === 'move') app.select(null);
      else if (tool === 'fasten') setTrim(app, { fasten: [] });
      return;
    }
    if (tool === 'topstitch' || tool === 'seam') {
      // Every edge wholly inside the box, as one change.
      const gesture = app.gesture();
      const made: number[] = [];
      for (const p of app.state.garment.patterns) {
        for (const { id } of [...p.points, ...(p.inner ?? []).flatMap((l) => l.points)]) {
          const line = view.edgeLine({ pattern: p.id, point: id });
          if (!line?.every(inside)) continue;
          const sewn = app.state.garment.seams.find((s) => s.a.pattern === p.id && s.a.point === id);
          if (tool === 'seam') {
            if (sewn) made.push(...(app.run<{ topstitches: number[] }>('topstitch.add-seam', { seam: sewn.id, style: app.ui.trim.style.topstitch, gesture }, true)?.topstitches ?? []));
            continue;
          }
          const one = app.run<{ topstitch: number }>('topstitch.add', { ...wholeEdge({ pattern: p.id, point: id }), style: app.ui.trim.style.topstitch, gesture }, true);
          if (one) made.push(one.topstitch);
        }
      }
      if (made.length > 0) app.setUi({ selection: { kind: 'trim', of: 'topstitch', ids: made } });
      return;
    }
    const ids = app.state.garment.trims.fasteners.filter((f) => inside(this.place(f))).map((f) => f.id);
    if (tool === 'fasten') fastenBox(app, ids);
    else if (tool === 'move') app.setUi({ selection: ids.length > 0 ? { kind: 'trim', of: 'fastener', ids } : null });
  }

  cancel(): boolean {
    const busy = this.drag !== null;
    this.drag = null;
    return busy;
  }

  cursor(): string {
    const { tool } = this.app.ui.trim;
    return tool === 'move' ? (this.fastenerAt(this.pointer) || this.lineAt(this.pointer) ? 'pointer' : 'default') : tool === 'fasten' ? 'pointer' : 'crosshair';
  }
}
