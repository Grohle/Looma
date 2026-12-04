// Finished details on the pattern table: painted edges and seam tapes drawn, picked, put down and
// their ends dragged. The table hands over its gestures while the details tool is in hand.

import type { App } from './app';
import type { PatternData } from './engine';
import type { P } from './nodes';
import {
  type DetailLine,
  deleteDetails,
  detailAlong,
  detailFollowsEdges,
  type EdgePaint,
  type SeamTape,
  nearestDetailLine,
  pickDetail,
  runBetween,
  wholeEdge,
} from './details';
import type { EdgePlace, RunArgs } from './trims';

/** What of the table this needs. */
export interface Table {
  scale: number;
  ink: string;
  paper: string;
  toScreen(q: P): P;
  draw(): void;
  toTable(p: PatternData, q: P): P;
  fromTable(p: PatternData, q: P): P;
  edgeUnder(q: P): (EdgePlace & { where: P }) | null;
  pieceUnder(q: P): PatternData | null;
  edgeLine(ref: { pattern: number; point: number }): P[] | null;
  part(line: P[], span: [number, number]): P[];
  nearest(q: P, line: P[]): { distance: number; at: number; where: P };
}

type Drag =
  | { kind: 'run'; from: EdgePlace; to: EdgePlace }
  | { kind: 'end'; of: 'paint' | 'tape'; id: number; start: boolean; gesture: string };

/** The order the table lays them down: bonds under tapes, tapes under paint. */
const ORDER = { bond: 0, tape: 1, paint: 2 } as const;

export class DetailTable {
  private drag: Drag | null = null;
  private pointer: P = [0, 0];

  constructor(
    private app: App,
    private view: Table,
  ) {}

  private piece(id: number): PatternData | undefined {
    return this.app.state.garment.patterns.find((p) => p.id === id);
  }

  private lines(x: DetailLine): P[][] {
    const p = this.piece(x.pattern);
    if (!p) return [];
    return x.lines.map((flat) => {
      const out: P[] = [];
      for (let i = 0; i + 1 < flat.length; i += 2) out.push(this.view.toTable(p, [flat[i]!, flat[i + 1]!]));
      return out;
    });
  }

  private paint(id: number): EdgePaint | undefined {
    return this.app.state.garment.details.paints.find((p) => p.id === id);
  }

  private tape(id: number): SeamTape | undefined {
    return this.app.state.garment.details.tapes.find((t) => t.id === id);
  }

  /** The nearest paint or tape within reach of a place, on whichever side of its edge; or else the
   * bond of the piece under it. */
  private lineAt(q: P): DetailLine | null {
    let best: { line: DetailLine; distance: number } | null = null;
    for (const x of this.app.state.detailLines) {
      if (x.kind === 'bond') continue;
      for (const line of this.lines(x)) {
        if (line.length < 2) continue;
        const distance = this.view.nearest(q, line).distance * this.view.scale;
        if (distance <= 8 && (!best || distance < best.distance)) best = { line: x, distance };
      }
    }
    if (best) return best.line;
    const p = this.view.pieceUnder(q);
    const near = p && nearestDetailLine(this.app.state.detailLines.filter((x) => x.kind === 'bond'), p.id, ...this.view.fromTable(p, q));
    return near && near.distance * this.view.scale <= 8 ? near.line : null;
  }

  /** The two ends of the selected paint or tape, where they can be taken. */
  private ends(): { of: 'paint' | 'tape'; id: number; at: [P, P] } | null {
    const s = this.app.ui.selection;
    if (s?.kind !== 'paint' && s?.kind !== 'tape') return null;
    if (s.ids.length !== 1) return null;
    const of = s.kind;
    const run = (of === 'paint' ? this.paint(s.ids[0]!)?.run : this.tape(s.ids[0]!)?.run) ?? null;
    if (!run) return null;
    const [from, to] = [this.view.edgeLine({ pattern: run.pattern, point: run.from }), this.view.edgeLine({ pattern: run.pattern, point: run.to })];
    if (!from || !to) return null;
    const at = (line: P[], v: number): P => (v <= 0 ? line[0]! : v >= 1 ? line.at(-1)! : this.view.part(line, [0, v]).at(-1)!);
    return { of, id: s.ids[0]!, at: [at(from, run.fromAt), at(to, run.toAt)] };
  }

  // ---- drawing --------------------------------------------------------------------------------

  draw(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { view, app } = this;
    const s = app.ui.selection;
    const chosen = (kind: string, id: number) => s?.kind === kind && 'ids' in s && s.ids.includes(id);
    const halo = (line: P[], close = false) => {
      path(line, close);
      ctx.strokeStyle = view.ink;
      ctx.globalAlpha = 0.35;
      ctx.lineWidth = 9;
      ctx.stroke();
      ctx.globalAlpha = 1;
    };
    const lines = [...app.state.detailLines].sort((a, b) => ORDER[a.kind] - ORDER[b.kind]);
    for (const x of lines) {
      for (const line of this.lines(x)) {
        if (line.length < 2) continue;
        if (x.kind === 'bond') {
          path(line, true);
          ctx.fillStyle = x.color;
          ctx.globalAlpha = 0.16;
          ctx.fill();
          ctx.globalAlpha = 1;
          if (chosen('bond', x.id)) halo(line, true);
        } else if (x.kind === 'tape') {
          const tape = this.tape(x.id);
          if (chosen('tape', x.id)) halo(line);
          path(line);
          ctx.strokeStyle = x.color;
          ctx.globalAlpha = 0.65;
          ctx.lineWidth = Math.max(2, (tape?.width ?? 15) * view.scale);
          ctx.lineCap = 'butt';
          ctx.stroke();
          ctx.globalAlpha = 1;
          if (chosen('tape', x.id)) this.arrow(ctx, line);
        } else {
          const paint = this.paint(x.id);
          if (chosen('paint', x.id)) halo(line);
          // The bead in its colour over a rim of ink, so that dark paint shows on a dark table.
          const width = Math.max(4, (paint?.thickness ?? 1) * view.scale * 2.4);
          path(line);
          ctx.lineCap = 'round';
          ctx.strokeStyle = view.ink;
          ctx.globalAlpha = 0.8;
          ctx.lineWidth = width + 2;
          ctx.stroke();
          ctx.globalAlpha = 1;
          ctx.strokeStyle = x.color;
          ctx.lineWidth = width;
          ctx.stroke();
        }
      }
    }
    const ends = app.ui.tool === 'detail' ? this.ends() : null;
    for (const at of ends?.at ?? []) {
      const [x, y] = view.toScreen(at);
      ctx.fillStyle = view.paper;
      ctx.fillRect(x - 4, y - 4, 8, 8);
      ctx.strokeStyle = view.ink;
      ctx.lineWidth = 1.5;
      ctx.strokeRect(x - 4, y - 4, 8, 8);
    }
    if (app.ui.tool === 'detail') this.drawHeld(ctx, path);
  }

  /** An arrow along a selected tape, from its start to its end, half way along it. */
  private arrow(ctx: CanvasRenderingContext2D, line: P[]): void {
    const screen = line.map((q) => this.view.toScreen(q));
    const lengths = screen.slice(1).map((q, i) => Math.hypot(q[0] - screen[i]![0], q[1] - screen[i]![1]));
    let left = lengths.reduce((a, b) => a + b, 0) / 2;
    for (let i = 0; i < lengths.length; i++) {
      if (left > lengths[i]! || lengths[i]! < 1e-6) {
        left -= lengths[i]!;
        continue;
      }
      const [a, b] = [screen[i]!, screen[i + 1]!];
      const [dx, dy] = [(b[0] - a[0]) / lengths[i]!, (b[1] - a[1]) / lengths[i]!];
      const [x, y] = [a[0] + dx * left, a[1] + dy * left];
      ctx.beginPath();
      ctx.moveTo(x + dx * 7, y + dy * 7);
      ctx.lineTo(x - dx * 5 - dy * 6, y - dy * 5 + dx * 6);
      ctx.lineTo(x - dx * 5 + dy * 6, y - dy * 5 - dx * 6);
      ctx.closePath();
      ctx.fillStyle = this.view.ink;
      ctx.fill();
      return;
    }
  }

  /** What the tool in hand is about to do. */
  private drawHeld(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { view, app } = this;
    const drag = this.drag;
    ctx.strokeStyle = view.ink;
    if (drag?.kind === 'run') {
      const run = runBetween(app, drag.from, drag.to);
      if (run) {
        for (const line of this.stretches(run)) {
          path(line);
          ctx.lineWidth = 5;
          ctx.stroke();
        }
      }
      return;
    }
    if (drag) return;
    if (detailFollowsEdges(app.ui.detail.tool)) {
      const e = view.edgeUnder(this.pointer);
      if (!e) return;
      const [x, y] = view.toScreen(e.where);
      ctx.beginPath();
      ctx.arc(x, y, 4, 0, Math.PI * 2);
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

  // ---- gestures -------------------------------------------------------------------------------

  /** A press with the details tool. Returns false when the table should be moved instead. */
  down(q: P, e: PointerEvent): boolean {
    const { app, view } = this;
    this.pointer = q;
    const { tool } = app.ui.detail;
    const near = (at: P) => Math.hypot(at[0] - q[0], at[1] - q[1]) * view.scale <= 9;
    const ends = this.ends();
    const end = ends?.at.findIndex(near) ?? -1;
    if (ends && end >= 0 && !e.shiftKey) {
      this.drag = { kind: 'end', of: ends.of, id: ends.id, start: end === 0, gesture: app.gesture() };
      return true;
    }
    if (detailFollowsEdges(tool)) {
      const edge = view.edgeUnder(q);
      this.drag = { kind: 'run', from: edge ?? { pattern: 0, point: 0, at: 0 }, to: edge ?? { pattern: 0, point: 0, at: 0 } };
      if (edge) this.drag = { kind: 'run', from: edge, to: edge };
      return true;
    }
    const line = this.lineAt(q);
    if (line) {
      pickDetail(app, line, e.shiftKey);
      return true;
    }
    app.setUi({ selection: null });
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
    if (drag.kind === 'run') drag.to = this.onPath(q, drag.from) ?? drag.to;
    else {
      const t = app.state.garment.details;
      const run = (drag.of === 'paint' ? t.paints.find((x) => x.id === drag.id)?.run : t.tapes.find((x) => x.id === drag.id)?.run) ?? null;
      const to = run && this.onPath(q, { pattern: run.pattern, point: drag.start ? run.from : run.to, at: 0 });
      if (!run || !to) return;
      const args = drag.of === 'paint' ? { paints: [drag.id] } : { tapes: [drag.id] };
      app.run(`${drag.of === 'paint' ? 'edge-paint' : 'seam-tape'}.update`, { ...args, ...(drag.start ? { point: to.point, from: to.at } : { to_point: to.point, to: to.at }), gesture: drag.gesture }, true);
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
    if (drag?.kind === 'run' && drag.from.pattern !== 0) {
      const [a, b] = [this.placeOf(drag.from), this.placeOf(drag.to)];
      const clicked = a && b && Math.hypot(a[0] - b[0], a[1] - b[1]) * view.scale < 6;
      // A click on a tape with the tape in hand picks it, to show its ends, rather than lay another.
      const taped = clicked && app.ui.detail.tool === 'tape' ? this.lineAt(this.pointer) : null;
      if (taped?.kind === 'tape') {
        pickDetail(app, taped);
        view.draw();
        return;
      }
      const run = clicked ? wholeEdge(drag.from) : runBetween(app, drag.from, drag.to);
      if (run) detailAlong(app, run);
    }
    view.draw();
  }

  private placeOf(e: EdgePlace): P | null {
    const line = this.view.edgeLine(e);
    return line && (e.at <= 0 ? line[0]! : e.at >= 1 ? line.at(-1)! : this.view.part(line, [0, e.at]).at(-1)!);
  }

  cancel(): boolean {
    const busy = this.drag !== null;
    this.drag = null;
    return busy;
  }

  cursor(): string {
    return this.app.ui.detail.tool === 'move' ? (this.lineAt(this.pointer) ? 'pointer' : 'default') : 'crosshair';
  }

  /** Delete takes the selected paint or tape off. */
  remove(): boolean {
    const s = this.app.ui.selection;
    if (s?.kind !== 'paint' && s?.kind !== 'tape') return false;
    deleteDetails(this.app, s);
    this.app.setUi({ selection: null });
    return true;
  }
}
