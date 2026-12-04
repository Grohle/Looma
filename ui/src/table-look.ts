// How the pattern table is shown and how it helps (session/table.rs): the style the pieces are filled
// in, the grid, the rulers and the guidelines drawn out of them, the outline a piece had before it was
// changed, the lengths and angles of the edges, and the boxes of a garment put together from blocks.
// The table view asks this file at a few places of its drawing and of the pointer.

import type { App } from './app';
import type { TableLook, TableShown } from './desk';
import type { PatternData } from './engine';
import type { P } from './nodes';

/** What of the table view this file draws on and moves. */
export interface Board {
  canvas: HTMLCanvasElement;
  scale: number;
  centre: P;
  ink: string;
  paper: string;
  toScreen(q: P): P;
  toWorld(x: number, y: number): P;
  draw(): void;
  /** Shows a box of the table, with a margin. */
  frameBox(lo: P, hi: P): void;
}

/** Pixels the rulers take along the top and the left. */
export const RULER = 20;
const PER_UNIT = { mm: 1, cm: 10, in: 25.4 } as const;

const flatPairs = (flat: number[]): P[] => Array.from({ length: flat.length / 2 }, (_, i) => [flat[2 * i]!, flat[2 * i + 1]!] as P);

function onTable(p: PatternData, q: P): P {
  const a = (p.rotation * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [q[0] * c - q[1] * s + p.position[0], q[0] * s + q[1] * c + p.position[1]];
}

/** A colour of its own for each piece, from its number: the same piece has the same one every time. */
export function pieceColor(id: number): string {
  const hue = (id * 137.508) % 360;
  return `hsl(${hue.toFixed(0)} 55% 58%)`;
}

/** The fill of a piece in the style chosen: its colour and how much it covers. */
export function pieceFill(look: TableLook | undefined, p: PatternData, fabric: string | undefined, ink: string): { color: string; alpha: number } | null {
  const style = look?.style ?? 'translucent';
  const locked = p.cutting?.locked ? 0.4 : 1;
  switch (style) {
    case 'empty':
      return null;
    case 'plain':
      return { color: ink, alpha: 0.12 * locked };
    case 'pieces':
      return { color: pieceColor(p.id), alpha: 0.55 * locked };
    case 'fabric':
      return { color: fabric ?? '#cccccc', alpha: 0.9 * locked };
    default:
      return { color: fabric ?? '#cccccc', alpha: 0.5 * locked };
  }
}

type Drag = { kind: 'guide'; id: number; gesture: string; horizontal: boolean; made: boolean } | { kind: 'origin'; from: P } | null;

/** A guide line the smart guide is holding the pointer or a moved piece to, for drawing. */
interface ActiveGuide {
  at: number;
  horizontal: boolean;
}

export class TableLookLayer {
  private drag: Drag = null;
  private asked = -1;
  /** The guides the smart guide is holding to right now, drawn while they last. */
  private guides: ActiveGuide[] = [];

  constructor(
    private app: App,
    private board: Board,
  ) {}

  get look(): TableLook | undefined {
    return this.app.state.table;
  }

  shows(what: TableShown): boolean {
    return this.look?.show[what] ?? true;
  }

  private get unit(): 'mm' | 'cm' | 'in' {
    return this.look?.ruler_unit ?? this.app.state.garment.unit;
  }

  /** The corner points of every piece, where they stand on the table. */
  private corners(except: number[] = []): { pattern: number; at: P }[] {
    const out: { pattern: number; at: P }[] = [];
    for (const p of this.app.state.garment.patterns) {
      if (except.includes(p.id)) continue;
      const shape = this.app.state.shapes.find((s) => s.pattern === p.id);
      if (!shape) continue;
      for (const edge of shape.edges) {
        if (edge.length >= 2) out.push({ pattern: p.id, at: onTable(p, [edge[0]!, edge[1]!]) });
      }
    }
    return out;
  }

  /** The nearest place on the pieces' edges to a point of the table, and how far off it is. */
  private nearestEdge(q: P, except: number[] = []): { at: P; far: number } | null {
    let best: { at: P; far: number } | null = null;
    for (const p of this.app.state.garment.patterns) {
      if (except.includes(p.id)) continue;
      const shape = this.app.state.shapes.find((s) => s.pattern === p.id);
      if (!shape) continue;
      for (const edge of shape.edges) {
        const line = flatPairs(edge).map((c) => onTable(p, c));
        for (let i = 1; i < line.length; i++) {
          const [a, b] = [line[i - 1]!, line[i]!];
          const dx = b[0] - a[0];
          const dy = b[1] - a[1];
          const t = dx === 0 && dy === 0 ? 0 : Math.max(0, Math.min(1, ((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / (dx * dx + dy * dy)));
          const at: P = [a[0] + dx * t, a[1] + dy * t];
          const far = Math.hypot(at[0] - q[0], at[1] - q[1]);
          if (!best || far < best.far) best = { at, far };
        }
      }
    }
    return best;
  }

  /** The pointer's place for drafting and moving: on the grid when it is asked for, drawn to the
   *  points and lines of the pieces, and held to guides through nearby points while it works. */
  snap(q: P, pieces = true): P {
    const look = this.look;
    if (!look) return q;
    let out = q;
    if (look.snap_grid) {
      const step = look.grid;
      out = [Math.round(out[0] / step) * step, Math.round(out[1] / step) * step];
    }
    // While pieces are moved the pointer is not drawn to them: the smart guide lines them up instead.
    if (!pieces || (!look.snap_pattern && !look.smart_guide)) {
      this.guides = [];
      return out;
    }
    // How far the pointer reaches for points and lines, in millimetres of the table.
    const reach = 8 / this.board.scale;
    if (look.snap_pattern) {
      // The nearest point of a piece, then the nearest place on one of its lines.
      let near: P | null = null;
      let far = reach;
      for (const c of this.corners()) {
        const d = Math.hypot(c.at[0] - out[0], c.at[1] - out[1]);
        if (d < far) {
          far = d;
          near = c.at;
        }
      }
      if (near) out = near;
      else {
        const edge = this.nearestEdge(out);
        if (edge && edge.far < reach) out = edge.at;
      }
    }
    if (look.smart_guide) {
      // A guide through a nearby point, level or upright: the pointer is held to it.
      // The nearest line through a point of a piece, across and down, within reach.
      this.guides = [];
      const hold = reach * 1.5;
      const best: [number | null, number | null] = [null, null];
      for (const c of this.corners()) {
        for (const k of [0, 1] as const) {
          const off = Math.abs(out[k] - c.at[k]);
          if (off < hold && (best[k] === null || off < Math.abs(out[k] - best[k]!))) best[k] = c.at[k];
        }
      }
      best.forEach((at, k) => {
        if (at === null) return;
        out = k === 0 ? [at, out[1]] : [out[0], at];
        this.guides.push({ at, horizontal: k === 1 });
      });
    } else {
      this.guides = [];
    }
    return out;
  }

  /** While pieces are moved: where they go when the smart guide lines their corners up with the
   *  points of the other pieces. `dx` and `dy` say where the pointer would take them from where they
   *  are; on each axis the nearest point within reach holds them, once. The guides that do it are
   *  drawn while the move lasts. */
  moveSnap(ids: number[], dx: number, dy: number): [number, number] {
    const look = this.look;
    this.guides = [];
    if (!look?.smart_guide) return [dx, dy];
    const hold = 10 / this.board.scale;
    const others = this.corners(ids);
    // The nearest line through another piece's point, across and down.
    const best: [{ off: number; at: number } | null, { off: number; at: number } | null] = [null, null];
    for (const id of ids) {
      const p = this.app.state.garment.patterns.find((x) => x.id === id);
      const shape = this.app.state.shapes.find((s) => s.pattern === id);
      if (!p || !shape) continue;
      for (const edge of shape.edges) {
        if (edge.length < 2) continue;
        const own = onTable({ ...p, position: [p.position[0] + dx, p.position[1] + dy] }, [edge[0]!, edge[1]!]);
        for (const c of others) {
          for (const k of [0, 1] as const) {
            const off = c.at[k] - own[k];
            if (Math.abs(off) < hold && (!best[k] || Math.abs(off) < Math.abs(best[k]!.off))) best[k] = { off, at: c.at[k] };
          }
        }
      }
    }
    best.forEach((b, k) => b && this.guides.push({ at: b.at, horizontal: k === 1 }));
    return [dx + (best[0]?.off ?? 0), dy + (best[1]?.off ?? 0)];
  }

  /** Brings into the view what `table.frame` asked for, once each time it is asked. */
  follow(): void {
    const frame = this.look?.frame;
    if (!frame) return;
    if (this.asked < 0) this.asked = frame.asked;
    if (frame.asked === this.asked) return;
    this.asked = frame.asked;
    const b = frame.box;
    if (b && b.length === 4) this.board.frameBox([b[0]!, b[1]!], [b[2]!, b[3]!]);
  }

  // ---- the grid ------------------------------------------------------------------------------

  /** Draws the grid as it is set. False when the table view is to draw its own. */
  grid(ctx: CanvasRenderingContext2D, w: number, h: number): boolean {
    const look = this.look;
    if (!look) return false;
    if (!look.show.grid) return true;
    const { board } = this;
    let step = look.grid;
    // Further apart as the table goes away, or as it is set, however crowded.
    if (look.adapt) while (step * board.scale < 8) step *= 10;
    else if (step * board.scale < 2) return true;
    const major = step * 10;
    const [x0, y1] = board.toWorld(0, 0);
    const [x1, y0] = board.toWorld(w, h);
    for (const [s, alpha] of [
      [step, 0.07],
      [major, 0.14],
    ] as const) {
      if (s * board.scale < 2) continue;
      ctx.beginPath();
      for (let x = Math.ceil(x0 / s) * s; x <= x1; x += s) {
        const sx = Math.round(board.toScreen([x, 0])[0]) + 0.5;
        ctx.moveTo(sx, 0);
        ctx.lineTo(sx, h);
      }
      for (let y = Math.ceil(y0 / s) * s; y <= y1; y += s) {
        const sy = Math.round(board.toScreen([0, y])[1]) + 0.5;
        ctx.moveTo(0, sy);
        ctx.lineTo(w, sy);
      }
      ctx.globalAlpha = alpha;
      ctx.strokeStyle = board.ink;
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.globalAlpha = 1;
    }
    return true;
  }

  // ---- what is drawn over the pieces ----------------------------------------------------------

  /** A notch as long as it is, or the same size on the screen at any zoom. */
  notchLength(mm: number): number {
    return this.look?.notches === 'fixed' ? 8 / this.board.scale : mm;
  }

  draw(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const look = this.look;
    if (!look) return;
    const { board } = this;
    const g = this.app.state.garment;
    ctx.strokeStyle = board.ink;
    ctx.fillStyle = board.ink;
    if (look.show.reference) {
      // The outline each changed piece had before, faint, to compare with.
      for (const b of look.before) {
        path(flatPairs(b.outline), true);
        ctx.globalAlpha = 0.45;
        ctx.setLineDash([2, 3]);
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.globalAlpha = 1;
      }
    }
    if (look.show.lengths || look.show.angles) this.drawMeasures(ctx);
    if (look.show.modular) this.drawBoxes(ctx, path);
    if (look.show.seam_rows) this.drawTies(ctx, path);
    if (look.show.guides) {
      const [w, h] = [board.canvas.clientWidth, board.canvas.clientHeight];
      for (const guide of g.more?.guides ?? []) {
        const a = (guide.angle * Math.PI) / 180;
        const reach = (w + h) / board.scale;
        path([
          [guide.at[0] - Math.cos(a) * reach, guide.at[1] - Math.sin(a) * reach],
          [guide.at[0] + Math.cos(a) * reach, guide.at[1] + Math.sin(a) * reach],
        ]);
        ctx.lineWidth = this.drag?.kind === 'guide' && this.drag.id === guide.id ? 2 : 1;
        ctx.globalAlpha = guide.locked ? 0.35 : 0.7;
        ctx.setLineDash([8, 4, 2, 4]);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.globalAlpha = 1;
      }
    }
    if (look.show.rulers) this.drawRulers(ctx);
    if (this.guides.length > 0) {
      // The guides the smart guide is holding to right now: level or upright, across the view.
      const [w, h] = [board.canvas.clientWidth, board.canvas.clientHeight];
      const [x0, y1] = board.toWorld(0, 0);
      const [x1, y0] = board.toWorld(w, h);
      for (const g of this.guides) {
        path(g.horizontal ? [[x0, g.at], [x1, g.at]] : [[g.at, y0], [g.at, y1]]);
        ctx.globalAlpha = 0.5;
        ctx.setLineDash([4, 4]);
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.globalAlpha = 1;
      }
    }
  }

  private label(ctx: CanvasRenderingContext2D, text: string, x: number, y: number): void {
    const { board } = this;
    ctx.font = `500 ${this.look?.font ?? 11}px Inter, system-ui, sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const width = ctx.measureText(text).width + 6;
    const height = (this.look?.font ?? 11) + 4;
    ctx.fillStyle = board.paper;
    ctx.globalAlpha = 0.85;
    ctx.fillRect(x - width / 2, y - height / 2, width, height);
    ctx.globalAlpha = 1;
    ctx.fillStyle = board.ink;
    ctx.fillText(text, x, y + 0.5);
  }

  /** The length of each edge at its middle, and the angle inside each corner. */
  private drawMeasures(ctx: CanvasRenderingContext2D): void {
    const { board, app } = this;
    const look = this.look!;
    const unit = app.state.garment.unit;
    const length = (mm: number) => `${(mm / PER_UNIT[unit]).toFixed(unit === 'mm' ? 0 : 1)}`;
    for (const p of app.state.garment.patterns) {
      const shape = app.state.shapes.find((s) => s.pattern === p.id);
      if (!shape) continue;
      const edges = shape.edges.map((e) => flatPairs(e).map((q) => onTable(p, q)));
      edges.forEach((line, i) => {
        if (line.length < 2) return;
        let total = 0;
        for (let k = 1; k < line.length; k++) total += Math.hypot(line[k]![0] - line[k - 1]![0], line[k]![1] - line[k - 1]![1]);
        if (look.show.lengths && total * board.scale > 40) {
          // At the middle of the edge's length.
          let walked = 0;
          let mid = line[0]!;
          for (let k = 1; k < line.length; k++) {
            const d = Math.hypot(line[k]![0] - line[k - 1]![0], line[k]![1] - line[k - 1]![1]);
            if (walked + d >= total / 2) {
              const t = d > 0 ? (total / 2 - walked) / d : 0;
              mid = [line[k - 1]![0] + (line[k]![0] - line[k - 1]![0]) * t, line[k - 1]![1] + (line[k]![1] - line[k - 1]![1]) * t];
              break;
            }
            walked += d;
          }
          const [x, y] = board.toScreen(mid);
          this.label(ctx, length(total), x, y);
        }
        if (look.show.angles) {
          // Between the end of the edge before and the start of this one.
          const before = edges[(i + edges.length - 1) % edges.length]!;
          const corner = line[0]!;
          const a = before[before.length - 2] ?? before[0]!;
          const b = line[1]!;
          const u = [a[0] - corner[0], a[1] - corner[1]];
          const v = [b[0] - corner[0], b[1] - corner[1]];
          const turn = Math.atan2(u[0]! * v[1]! - u[1]! * v[0]!, u[0]! * v[0]! + u[1]! * v[1]!);
          // Outlines run counter-clockwise, so the inside is on the left of the way they go.
          const inside = ((((-turn * 180) / Math.PI) % 360) + 360) % 360;
          const [x, y] = board.toScreen(corner);
          this.label(ctx, `${inside.toFixed(1)}°`, x, y - 14);
        }
      });
    }
  }

  /** The boxes of a structure, each with its name and the numbers of its sides. */
  private drawBoxes(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { board, app } = this;
    const m = app.state.garment.more?.modular;
    if (!m) return;
    const joined = new Set(m.joins.flatMap((j) => [`${j.a[0]}:${j.a[1]}`, `${j.b[0]}:${j.b[1]}`]));
    for (const b of m.boxes) {
      path(b.corners, true);
      ctx.strokeStyle = board.ink;
      ctx.lineWidth = 1;
      ctx.globalAlpha = 0.6;
      ctx.setLineDash([6, 4]);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.globalAlpha = 1;
      const xs = b.corners.map((q) => q[0]);
      const ys = b.corners.map((q) => q[1]);
      const [x, y] = board.toScreen([(Math.min(...xs) + Math.max(...xs)) / 2, Math.max(...ys)]);
      this.label(ctx, `${b.kind}${b.tag ? ` ${b.tag}` : ''}`, x, y - 12);
      b.corners.forEach((c, k) => {
        const d = b.corners[(k + 1) % b.corners.length]!;
        const [sx, sy] = board.toScreen([(c[0] + d[0]) / 2, (c[1] + d[1]) / 2]);
        if (board.scale * Math.hypot(d[0] - c[0], d[1] - c[1]) < 24) return;
        // A side joined to another is marked full.
        ctx.beginPath();
        ctx.arc(sx, sy, 7, 0, Math.PI * 2);
        ctx.fillStyle = joined.has(`${b.id}:${k}`) ? board.ink : board.paper;
        ctx.fill();
        ctx.strokeStyle = board.ink;
        ctx.stroke();
        ctx.fillStyle = joined.has(`${b.id}:${k}`) ? board.paper : board.ink;
        ctx.font = '600 9px Inter, system-ui, sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(String(k + 1), sx, sy + 0.5);
      });
    }
  }

  /** From each edge tied to a side of its box to that side: how the block is sewn to the structure. */
  private drawTies(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { app } = this;
    const g = app.state.garment;
    const m = g.more?.modular;
    if (!m) return;
    for (const tie of m.ties) {
      const box = m.boxes.find((b) => b.id === tie.side[0]);
      if (!box) continue;
      const c = box.corners[tie.side[1]]!;
      const d = box.corners[(tie.side[1] + 1) % box.corners.length]!;
      const side: P = [(c[0] + d[0]) / 2, (c[1] + d[1]) / 2];
      for (const e of tie.edges) {
        const p = g.patterns.find((x) => x.id === e.pattern);
        const shape = app.state.shapes.find((s) => s.pattern === e.pattern);
        const k = p?.points.findIndex((q) => q.id === e.point) ?? -1;
        const line = p && shape && k >= 0 ? flatPairs(shape.edges[k] ?? []).map((q) => onTable(p, q)) : [];
        if (line.length < 2) continue;
        const mid = line[Math.floor(line.length / 2)]!;
        path(line);
        ctx.lineWidth = 3;
        ctx.stroke();
        path([mid, side]);
        ctx.lineWidth = 1;
        ctx.setLineDash([2, 4]);
        ctx.stroke();
        ctx.setLineDash([]);
      }
    }
  }

  private drawRulers(ctx: CanvasRenderingContext2D): void {
    const { board } = this;
    const look = this.look!;
    const [w, h] = [board.canvas.clientWidth, board.canvas.clientHeight];
    const per = PER_UNIT[this.unit];
    ctx.fillStyle = board.paper;
    ctx.fillRect(0, 0, w, RULER);
    ctx.fillRect(0, 0, RULER, h);
    ctx.strokeStyle = board.ink;
    ctx.fillStyle = board.ink;
    ctx.lineWidth = 1;
    ctx.globalAlpha = 0.8;
    const [step, minor] = this.graduation();
    ctx.font = '400 9px Inter, system-ui, sans-serif';
    const [x0, y1] = board.toWorld(RULER, RULER);
    const [x1, y0] = board.toWorld(w, h);
    const [ox, oy] = look.origin;
    ctx.beginPath();
    for (let v = Math.ceil((x0 - ox) / minor) * minor; v + ox <= x1; v += minor) {
      const sx = Math.round(board.toScreen([v + ox, 0])[0]) + 0.5;
      const big = Math.abs(v / step - Math.round(v / step)) < 1e-6;
      ctx.moveTo(sx, RULER);
      ctx.lineTo(sx, big ? 4 : RULER - 5);
      if (big) {
        ctx.textAlign = 'left';
        ctx.textBaseline = 'top';
        ctx.fillText(`${+(v / per).toFixed(2)}`, sx + 2, 2);
      }
    }
    for (let v = Math.ceil((y0 - oy) / minor) * minor; v + oy <= y1; v += minor) {
      const sy = Math.round(board.toScreen([0, v + oy])[1]) + 0.5;
      const big = Math.abs(v / step - Math.round(v / step)) < 1e-6;
      ctx.moveTo(RULER, sy);
      ctx.lineTo(big ? 4 : RULER - 5, sy);
      if (big) {
        ctx.save();
        ctx.translate(2, sy - 2);
        ctx.rotate(-Math.PI / 2);
        ctx.textAlign = 'left';
        ctx.textBaseline = 'top';
        ctx.fillText(`${+(v / per).toFixed(2)}`, 0, 0);
        ctx.restore();
      }
    }
    ctx.moveTo(0, RULER + 0.5);
    ctx.lineTo(w, RULER + 0.5);
    ctx.moveTo(RULER + 0.5, 0);
    ctx.lineTo(RULER + 0.5, h);
    ctx.stroke();
    ctx.globalAlpha = 1;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(this.unit, RULER / 2, RULER / 2);
  }

  // ---- the pointer ------------------------------------------------------------------------------

  /** The guideline within reach of a place on the screen, if it may be taken. */
  private guideAt(x: number, y: number): { id: number; horizontal: boolean } | null {
    const { board } = this;
    const q = board.toWorld(x, y);
    for (const g of this.app.state.garment.more?.guides ?? []) {
      if (g.locked) continue;
      const a = (g.angle * Math.PI) / 180;
      const off = Math.abs(-(q[0] - g.at[0]) * Math.sin(a) + (q[1] - g.at[1]) * Math.cos(a));
      if (off * board.scale < 5) return { id: g.id, horizontal: Math.abs(Math.sin(a)) < 0.5 };
    }
    return null;
  }

  /** Takes the pointer when it is on the rulers or on a guideline. */
  down(x: number, y: number, e: PointerEvent): boolean {
    const look = this.look;
    if (!look || e.button !== 0) return false;
    const { app, board } = this;
    const rulers = look.show.rulers;
    if (rulers && x < RULER && y < RULER) {
      this.drag = { kind: 'origin', from: look.origin };
      return true;
    }
    if (rulers && (y < RULER || x < RULER)) {
      // Out of the ruler along the top comes a level guideline; out of the one down the side, an upright one.
      const horizontal = y < RULER;
      const q = this.snap(board.toWorld(x, y));
      const made = app.run<{ guide: number }>('guide.add', { x: q[0], y: q[1], angle: horizontal ? 0 : 90 });
      if (!made) return true;
      app.run('table.show', { guides: true }, true);
      this.drag = { kind: 'guide', id: made.guide, gesture: app.gesture(), horizontal, made: true };
      return true;
    }
    if (!look.show.guides || app.ui.tool !== 'select') return false;
    const guide = this.guideAt(x, y);
    if (!guide) return false;
    this.drag = { kind: 'guide', id: guide.id, gesture: app.gesture(), horizontal: guide.horizontal, made: false };
    return true;
  }

  move(x: number, y: number, shift = false): boolean {
    const drag = this.drag;
    const { app, board } = this;
    if (!drag) {
      if (this.look?.show.guides && app.ui.tool === 'select') {
        const guide = this.guideAt(x, y);
        if (guide) {
          board.canvas.style.cursor = guide.horizontal ? 'row-resize' : 'col-resize';
          return true;
        }
      }
      return false;
    }
    const q = this.snap(board.toWorld(x, y));
    if (drag.kind === 'origin') {
      // With Shift the zero goes to the nearest mark of the rulers as they are.
      const mark = this.graduation()[1];
      const from = drag.from;
      const at = shift ? q.map((v, k) => Math.round((v - from[k]!) / mark) * mark + from[k]!) : q;
      app.run('table.settings', { origin_x: at[0], origin_y: at[1] }, true);
    } else {
      const g = app.state.garment.more?.guides.find((x) => x.id === drag.id);
      if (g) app.run('guide.update', { guide: drag.id, ...(drag.horizontal ? { y: q[1] } : { x: q[0] }), gesture: drag.gesture }, true);
    }
    return true;
  }

  /** The rulers' numbered step and their smallest marks, in millimetres: a number where there is
   *  room for one, every 1, 2 or 5 units times a power of ten. */
  private graduation(): [number, number] {
    const per = PER_UNIT[this.unit];
    const steps = [1, 2, 5].flatMap((s) => [0.1, 1, 10, 100, 1000].map((k) => s * k)).sort((a, b) => a - b);
    const step = (steps.find((s) => s * per * this.board.scale >= 60) ?? 10000) * per;
    return [step, step / (String(step / per).startsWith('2') ? 4 : 5)];
  }

  /** A double click where the rulers meet puts their zero back where it was. */
  reset(x: number, y: number): boolean {
    if (!this.look?.show.rulers || x >= RULER || y >= RULER) return false;
    this.app.run('table.settings', { origin_x: 0, origin_y: 0 });
    return true;
  }

  /** A guideline let go over a ruler goes away. */
  up(x: number, y: number): boolean {
    const drag = this.drag;
    if (!drag) return false;
    this.drag = null;
    if (drag.kind === 'guide' && this.look?.show.rulers && (drag.horizontal ? y < RULER : x < RULER)) this.app.run('guide.delete', { guide: drag.id });
    this.board.draw();
    return true;
  }

  /** The smart guide's own lines go too, once the pointer lets go. */
  rest(): void {
    if (this.guides.length === 0) return;
    this.guides = [];
    this.board.draw();
  }

  /** While something is dragged to the edge of the table, the table moves to follow it. */
  pan(x: number, y: number): void {
    if (!this.look?.pan) return;
    const { board } = this;
    const [w, h] = [board.canvas.clientWidth, board.canvas.clientHeight];
    const edge = 28;
    const dx = x < edge ? -1 : x > w - edge ? 1 : 0;
    const dy = y < edge ? 1 : y > h - edge ? -1 : 0;
    if (dx === 0 && dy === 0) return;
    const by = 12 / board.scale;
    board.centre = [board.centre[0] + dx * by, board.centre[1] + dy * by];
  }
}
