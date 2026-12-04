// The pattern table: the flat pieces, drawn on a 2D canvas, and the tools that work on them.
//
// Shapes come from the engine as polylines; this file draws them, finds what is under the
// pointer, and turns gestures into commands. It never computes a curve or changes a pattern
// itself.

import { DraftTable } from './drafts2d';
import type { App, Stretch, Tool } from './app';
import { ArtTable } from './art-tools';
import { paintPiece } from './dress';
import type { EdgeRef, InnerData, PatternData, SeamData } from './engine';
import { type Anchor, anchorsOf, bend, type Change, constrain, cubicLine, dist, dragHandle, type Drawn, edgesOf, type EdgeNodes, insertInner, locate, moveInner, type P, pathArgs, removeInner, setHandles, type Side } from './nodes';
import { drawHolds } from './holds';
import { drawMesh } from './mesh2d';
import { askLength, type UnevenSeam, unevenSeams } from './panels/sewing';
import { type EdgePlace, flipOf, gripSeam, moveGrip, pickSeam, type SeamGrip, sewAt, sidesOf, stretchOf } from './sewing';
import { t } from './strings';
import { TrimTable } from './trims2d';
import { DetailTable } from './details2d';
import { TableTools } from './table-tools';
import { pieceFill, TableLookLayer } from './table-look';
import { PleatTool } from './pleats2d';

/** Where the pointer is over, on the table. */
export type Hit =
  | { kind: 'point'; pattern: number; point: number }
  | { kind: 'edge'; pattern: number; point: number; at: number; where: P }
  | { kind: 'inner'; pattern: number; point: number; k: number }
  | { kind: 'handle'; pattern: number; point: number; k: number; side: Side }
  | { kind: 'line'; pattern: number; id: number }
  | { kind: 'pattern'; id: number }
  | null;

/** A path of a piece: its outline, or a line inside it. */
interface Path {
  inner: InnerData | null;
  nodes: EdgeNodes[];
  /** Each edge on the table. */
  lines: P[][];
}

// ---- geometry: plain helpers, no garment knowledge ------------------------------------------

export function toTable(p: PatternData, q: P): P {
  const a = (p.rotation * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [q[0] * c - q[1] * s + p.position[0], q[0] * s + q[1] * c + p.position[1]];
}

export function fromTable(p: PatternData, q: P): P {
  const a = (-p.rotation * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  const [x, y] = [q[0] - p.position[0], q[1] - p.position[1]];
  return [x * c - y * s, x * s + y * c];
}

export function insidePolygon(q: P, poly: P[]): boolean {
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [a, b] = [poly[i]!, poly[j]!];
    if (a[1] > q[1] !== b[1] > q[1] && q[0] < a[0] + ((q[1] - a[1]) / (b[1] - a[1])) * (b[0] - a[0])) inside = !inside;
  }
  return inside;
}

/** Distance from `q` to a polyline, the closest point, and how far along it that is (0 to 1). */
export function nearestOnPolyline(q: P, line: P[]): { distance: number; at: number; where: P } {
  let total = 0;
  for (let i = 1; i < line.length; i++) total += Math.hypot(line[i]![0] - line[i - 1]![0], line[i]![1] - line[i - 1]![1]);
  let best = { distance: Infinity, at: 0, where: line[0] ?? ([0, 0] as P) };
  let walked = 0;
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1]!, line[i]!];
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    const len2 = dx * dx + dy * dy;
    const u = len2 > 0 ? Math.max(0, Math.min(1, ((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2)) : 0;
    const where: P = [a[0] + dx * u, a[1] + dy * u];
    const distance = Math.hypot(q[0] - where[0], q[1] - where[1]);
    const len = Math.sqrt(len2);
    if (distance < best.distance) best = { distance, at: total > 0 ? (walked + len * u) / total : 0, where };
    walked += len;
  }
  return best;
}

function pairs(flat: number[]): P[] {
  const out: P[] = [];
  for (let i = 0; i + 1 < flat.length; i += 2) out.push([flat[i]!, flat[i + 1]!]);
  return out;
}

/** The part of a polyline between two shares of its length. */
export function partOf(line: P[], [from, to]: [number, number]): P[] {
  let total = 0;
  for (let i = 1; i < line.length; i++) total += dist(line[i - 1]!, line[i]!);
  const out: P[] = [];
  let walked = 0;
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1]!, line[i]!];
    const length = dist(a, b);
    const at = (share: number): P => {
      const u = length > 0 ? Math.max(0, Math.min(1, (share * total - walked) / length)) : 0;
      return [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
    };
    if (walked + length >= from * total - 1e-6 && walked <= to * total + 1e-6) {
      if (out.length === 0) out.push(at(from));
      out.push(walked + length <= to * total ? b : at(to));
    }
    walked += length;
  }
  return out.length > 1 ? out : line;
}

/** The place at a share of a polyline's length. */
function placeOn(line: P[], share: number): P {
  let left = share * line.slice(1).reduce((sum, p, i) => sum + dist(line[i]!, p), 0);
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1]!, line[i]!];
    const length = dist(a, b);
    if (left <= length && length > 0) return [a[0] + ((b[0] - a[0]) * left) / length, a[1] + ((b[1] - a[1]) * left) / length];
    left -= length;
  }
  return line.at(-1) ?? [0, 0];
}

/** Pixels within which the sewing tool means a corner, a notch or the end of a seam. */
const SEW_REACH = 8;

function midpoint(line: P[]): P {
  return nearestOnPolyline(line[Math.floor(line.length / 2)] ?? [0, 0], line).where;
}

export class View2d {
  /** The tools and the drawing of production. */
  readonly more: TableTools;
  /** How the table is shown: style, grid, rulers, guidelines and the rest (table-look.ts). */
  readonly look: TableLookLayer;
  private pleats: PleatTool;
  /** Pixels per millimetre, and the table point at the canvas centre. */
  scale = 0.5;
  /** Pixels per point beyond the display's own sharpness, as the person prefers. */
  smoothing = 1;
  centre: P = [0, 0];
  private ctx: CanvasRenderingContext2D;
  private hover: Hit = null;
  private pointerTable: P = [0, 0];
  private drag:
    | { kind: 'pan'; x: number; y: number }
    | { kind: 'nodes'; last: P; from: P; gesture: string; moved: boolean }
    | { kind: 'handle'; pattern: number; point: number; k: number; side: Side; gesture: string; alone: boolean }
    | { kind: 'pull'; pattern: number; point: number; k: number; gesture: string; moved: boolean; from: P }
    | { kind: 'bend'; pattern: number; point: number; last: P; place: { span: number; t: number }; gesture: string; moved: boolean; from: P }
    | { kind: 'stretch'; pattern: number; point: number; from: number; to: number }
    | { kind: 'seam'; grip: SeamGrip; pattern: number; point: number; from: P; gesture: string; moved: boolean }
    | { kind: 'marquee'; from: P; to: P; more: boolean }
    | { kind: 'pen'; index: number }
    | { kind: 'scale'; id: number; grip: P; last: P; gesture: string }
    | { kind: 'turn'; id: number; start: number; angle: number; gesture: string }
    | { kind: 'pattern'; id: number; last: P; gesture: string; moved: boolean; free: P; applied: P }
    | { kind: 'line'; pattern: number; id: number; last: P; gesture: string; moved: boolean }
    | { kind: 'note'; pattern: number; id: number; last: P; gesture: string; moved: boolean }
    | { kind: 'notch'; pattern: number; id: number }
    | { kind: 'box'; from: P; to: P }
    | null = null;
  /** The piece being drawn with the pen, in table coordinates; on which piece, when it is a line inside one. */
  private path: Drawn[] = [];
  private pathOn: number | null = null;
  /** Anchors chosen with the direct selection tool, as `pattern:point:k`. */
  private chosen = new Set<string>();
  /** Shift, Alt and Ctrl as the last pointer event had them. */
  private shift = false;
  private alt = false;
  private ctrl = false;
  private pointers = new Map<number, P>();
  private pinch = 0;
  private fitted = false;
  ink = '#ffffff';
  paper = '#161616';
  /** Told when a piece dragged on the table is let go (a garment of blocks puts it in the box it lands in). */
  onDropped: (pattern: number) => void = () => undefined;
  readonly trims: TrimTable;
  /** The finished details on the table: paint, tape and bonds. */
  readonly details: DetailTable;
  /** The tools of textures and graphics. */
  readonly art: ArtTable;
  /** The drafts on the table, and their card. */
  readonly drafts: DraftTable;
  // What the trims are drawn and picked with.
  readonly toTable = toTable;
  readonly fromTable = fromTable;
  readonly part = partOf;
  readonly nearest = nearestOnPolyline;

  constructor(
    public canvas: HTMLCanvasElement,
    private app: App,
  ) {
    this.trims = new TrimTable(app, this);
    this.details = new DetailTable(app, this);
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('the 2D canvas is not available');
    this.ctx = ctx;
    this.more = new TableTools(app, this);
    this.look = new TableLookLayer(app, this);
    this.art = new ArtTable(app, this);
    this.drafts = new DraftTable(app, this);
    this.pleats = new PleatTool(app, (q) => this.hit(q, true), (q) => this.toScreen(q), () => this.draw());
    this.listen();
    new ResizeObserver(() => {
      if (!this.fitted) this.fit();
      this.draw();
    }).observe(canvas);
  }

  // ---- coordinates --------------------------------------------------------------------------

  toScreen(q: P): P {
    return [this.canvas.clientWidth / 2 + (q[0] - this.centre[0]) * this.scale, this.canvas.clientHeight / 2 - (q[1] - this.centre[1]) * this.scale];
  }

  toWorld(x: number, y: number): P {
    return [this.centre[0] + (x - this.canvas.clientWidth / 2) / this.scale, this.centre[1] - (y - this.canvas.clientHeight / 2) / this.scale];
  }

  private pattern(id: number): PatternData | undefined {
    return this.app.state.garment.patterns.find((p) => p.id === id);
  }

  /** Every edge of a pattern as a polyline on the table. */
  private edges(p: PatternData): P[][] {
    const shape = this.app.state.shapes.find((s) => s.pattern === p.id);
    return (shape?.edges ?? []).map((flat) => pairs(flat).map((q) => toTable(p, q)));
  }

  private outline(p: PatternData): P[] {
    return this.edges(p).flatMap((e) => e.slice(0, -1));
  }

  /** The edge within reach of a place, and where on it; corners do not get in its way. */
  edgeUnder(q: P): { pattern: number; point: number; at: number; where: P } | null {
    let best: { pattern: number; point: number; at: number; where: P } | null = null;
    let reach = 10 / this.scale;
    for (const p of this.app.state.garment.patterns) {
      if (p.cutting?.locked) continue;
      for (const x of this.paths(p)) {
        x.lines.forEach((line, i) => {
          const n = nearestOnPolyline(q, line);
          if (n.distance >= reach) return;
          reach = n.distance;
          best = { pattern: p.id, point: x.nodes[i]!.point, at: n.at, where: n.where };
        });
      }
    }
    return best;
  }

  pieceUnder(q: P): PatternData | null {
    return [...this.app.state.garment.patterns].reverse().find((p) => !p.cutting?.locked && insidePolygon(q, this.outline(p))) ?? null;
  }

  edgeLine(ref: EdgeRef): P[] | null {
    const p = this.pattern(ref.pattern);
    if (!p) return null;
    const path = this.pathOf(p, ref.point);
    return path?.lines[path.nodes.findIndex((e) => e.point === ref.point)] ?? null;
  }

  /** The outline of a piece and the lines inside it that can be worked on. */
  private paths(p: PatternData): Path[] {
    const shape = this.app.state.shapes.find((s) => s.pattern === p.id);
    const inner = (p.inner ?? []).map((l) => {
      const own = shape?.inner.find((x) => x.line === l.id);
      return { inner: l, nodes: edgesOf(l.points, own?.controls ?? [], l.closed), lines: (own?.edges ?? []).map((flat) => pairs(flat).map((q) => toTable(p, q))) };
    });
    return [{ inner: null, nodes: edgesOf(p.points, shape?.controls ?? []), lines: this.edges(p) }, ...inner];
  }

  private pathOf(p: PatternData, point: number): Path | undefined {
    return this.paths(p).find((x) => x.nodes.some((e) => e.point === point));
  }

  /** The path's edges, if its points may be moved. */
  private free(p: PatternData): Path[] {
    return this.paths(p).filter((x) => !x.inner?.locked);
  }

  /** The line of a piece, if any, that is under the pointer. */
  private lineAt(q: P): { pattern: number; id: number } | null {
    for (const p of [...this.app.state.garment.patterns].reverse()) {
      for (const x of this.free(p)) if (x.inner && x.lines.some((line) => nearestOnPolyline(q, line).distance * this.scale <= 8)) return { pattern: p.id, id: x.inner.id };
    }
    return null;
  }

  private anchor(pattern: number, point: number, k: number): { p: PatternData; edges: EdgeNodes[]; anchor: Anchor } | null {
    const p = this.pattern(pattern);
    if (!p) return null;
    const edges = this.pathOf(p, point)?.nodes ?? [];
    const anchor = anchorsOf(edges).find((a) => a.point === point && a.k === k);
    return anchor ? { p, edges, anchor } : null;
  }

  private apply(pattern: number, change: Change, gesture?: string): void {
    for (const c of change) this.app.run('edge.set-handles', { pattern, point: c.point, handles: c.controls, ...(gesture ? { gesture } : {}) }, gesture !== undefined);
  }

  /** The pattern whose anchors are being worked on. */
  private active(): number | null {
    const s = this.app.ui.selection;
    return s?.kind === 'pattern' ? s.id : s && 'pattern' in s ? s.pattern : null;
  }

  /** The anchors whose handles are shown: the chosen ones and, with one chosen, its neighbours. */
  private withHandles(): { p: PatternData; edges: EdgeNodes[]; anchor: Anchor }[] {
    const tool = this.app.ui.tool;
    if (tool !== 'direct' && tool !== 'convert' && tool !== 'bend' && tool !== 'pen') return [];
    const out: { p: PatternData; edges: EdgeNodes[]; anchor: Anchor }[] = [];
    for (const { p, nodes: edges } of this.app.state.garment.patterns.flatMap((p) => this.free(p).map((x) => ({ p, nodes: x.nodes })))) {
      const all = anchorsOf(edges);
      all.forEach((anchor, i) => {
        const key = (a: Anchor) => this.chosen.has(`${p.id}:${a.point}:${a.k}`);
        const near = key(anchor) || key(all[(i + 1) % all.length]!) || key(all[(i + all.length - 1) % all.length]!);
        const edge = this.app.ui.selection;
        const ofEdge = edge?.kind === 'edge' && edge.pattern === p.id && (anchor.point === edge.point || all.find((a, j) => a.k === 0 && j > all.findIndex((b) => b.point === edge.point && b.k === 0)) === anchor || (anchor === all[0] && edges.at(-1)?.point === edge.point));
        if (near || ofEdge) out.push({ p, edges, anchor });
      });
    }
    return out;
  }

  /** The grips round the selected piece: where each is (table), and which side of the piece it holds. */
  private grips(): { p: PatternData; box: P[]; turn: P; list: { at: P; grip: P }[] } | null {
    const s = this.app.ui.selection;
    if (this.app.ui.tool !== 'select' || s?.kind !== 'pattern') return null;
    const p = this.pattern(s.id);
    const flat = this.app.state.shapes.find((x) => x.pattern === s.id)?.edges.flatMap(pairs) ?? [];
    if (!p || flat.length === 0) return null;
    const xs = flat.map((q) => q[0]);
    const ys = flat.map((q) => q[1]);
    const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
    const list = ([-1, 0, 1] as const).flatMap((gx) =>
      ([-1, 0, 1] as const).flatMap((gy) => (gx === 0 && gy === 0 ? [] : [{ grip: [gx, gy] as P, at: toTable(p, [(x0 + x1) / 2 + (gx * (x1 - x0)) / 2, (y0 + y1) / 2 + (gy * (y1 - y0)) / 2]) }])),
    );
    const box = ([[x0, y0], [x1, y0], [x1, y1], [x0, y1]] as P[]).map((q) => toTable(p, q));
    return { p, box, list, turn: toTable(p, [(x0 + x1) / 2, y1 + 26 / this.scale]) };
  }

  /** Shows every pattern, with a margin. */
  fit(): void {
    const all = this.app.state.garment.patterns.flatMap((p) => this.outline(p));
    const [w, h] = [this.canvas.clientWidth, this.canvas.clientHeight];
    if (w < 10 || h < 10) return;
    this.fitted = true;
    // The tools lie over the left of the table: the pieces are shown in what they leave.
    const bar = this.canvas.parentElement?.querySelector('.tool-bar');
    const covered = bar ? bar.getBoundingClientRect().right - this.canvas.getBoundingClientRect().left : 0;
    const free = Math.max(w - covered, w / 3);
    if (all.length === 0) {
      this.scale = Math.min(w, h) / 1600;
      this.centre = [0, 0];
    } else {
      const xs = all.map((q) => q[0]);
      const ys = all.map((q) => q[1]);
      const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
      this.scale = Math.max(0.02, Math.min(4, Math.min((free - 48) / (x1 - x0), (h - 96) / (y1 - y0))));
      this.centre = [(x0 + x1) / 2 - (w - free) / 2 / this.scale, (y0 + y1) / 2];
    }
    this.draw();
  }

  // ---- hit testing --------------------------------------------------------------------------

  /** The note under a place on the table, if any. */
  private noteAt(q: P): { pattern: number; id: number } | null {
    const reach = 14 / this.scale;
    for (const p of [...this.app.state.garment.patterns].reverse()) {
      if (p.cutting?.locked) continue;
      for (const n of p.cutting?.notes ?? []) {
        if (dist(toTable(p, n.at), q) <= reach) return { pattern: p.id, id: n.id };
      }
    }
    return null;
  }

  /** The notch under a place on the table, found by the engine in the piece's own coordinates. */
  private notchAt(q: P, p: PatternData): number | null {
    const at = fromTable(p, q);
    const found = this.app.run<{ notch: number } | null>('notch.pick', { pattern: p.id, x: at[0], y: at[1], reach: 8 / this.scale });
    return found?.notch ?? null;
  }

  /** The symbol under a place on the table, found by the engine in the piece's own coordinates. */
  private symbolAt(q: P, p: PatternData): number | null {
    const at = fromTable(p, q);
    const found = this.app.run<{ symbol: number } | null>('symbol.pick', { pattern: p.id, x: at[0], y: at[1], reach: 10 / this.scale });
    return found?.symbol ?? null;
  }

  private hit(q: P, wantParts: boolean): Hit {
    const reach = 9 / this.scale;
    const patterns = this.app.state.garment.patterns.filter((p) => !p.cutting?.locked).reverse();
    if (wantParts) {
      for (const { p, anchor } of this.withHandles()) {
        for (const side of ['in', 'out'] as const) {
          const handle = anchor[side];
          if (!handle || dist(handle, anchor.p) * this.scale < 4) continue;
          if (dist(toTable(p, handle), q) <= reach) return { kind: 'handle', pattern: p.id, point: anchor.point, k: anchor.k, side };
        }
      }
      for (const p of patterns) {
        for (const a of this.free(p).flatMap((x) => anchorsOf(x.nodes))) if (a.k > 0 && dist(toTable(p, a.p), q) <= reach) return { kind: 'inner', pattern: p.id, point: a.point, k: a.k };
      }
      for (const p of patterns) {
        for (const edge of this.free(p).flatMap((x) => x.nodes)) {
          if (dist(toTable(p, edge.start), q) <= reach) return { kind: 'point', pattern: p.id, point: edge.point };
        }
      }
      let best: Hit = null;
      let bestDistance = reach;
      for (const p of patterns) {
        for (const x of this.free(p)) {
          x.lines.forEach((line, i) => {
            const n = nearestOnPolyline(q, line);
            if (n.distance < bestDistance) {
              bestDistance = n.distance;
              best = { kind: 'edge', pattern: p.id, point: x.nodes[i]!.point, at: n.at, where: n.where };
            }
          });
        }
      }
      if (best) return best;
    }
    const line = wantParts ? null : this.lineAt(q);
    if (line) return { kind: 'line', ...line };
    for (const p of patterns) if (insidePolygon(q, this.outline(p))) return { kind: 'pattern', id: p.id };
    return null;
  }

  // ---- drawing ------------------------------------------------------------------------------

  draw(): void {
    const { ctx, canvas } = this;
    const ratio = Math.min((window.devicePixelRatio || 1) * this.smoothing, 4);
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    if (canvas.width !== Math.round(w * ratio) || canvas.height !== Math.round(h * ratio)) {
      canvas.width = Math.round(w * ratio);
      canvas.height = Math.round(h * ratio);
    }
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.fillStyle = this.paper;
    ctx.fillRect(0, 0, w, h);
    this.look.follow();
    if (!this.look.grid(ctx, w, h)) this.drawGrid(w, h);
    const shows = (what: Parameters<TableLookLayer['shows']>[0]) => this.look.shows(what);

    const { garment } = this.app.state;
    const ui = this.app.ui;
    const sel = ui.selection;
    const path = (line: P[], close = false) => {
      ctx.beginPath();
      line.forEach((q, i) => {
        const [x, y] = this.toScreen(q);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      });
      if (close) ctx.closePath();
    };

    for (const p of garment.patterns) {
      const selected = ui.also.includes(p.id) || (sel?.kind === 'pattern' && sel.id === p.id) || (sel !== null && 'pattern' in sel && sel.pattern === p.id);
      const fabric = garment.fabrics.find((f) => f.id === p.fabric);
      path(this.outline(p), true);
      const fill = pieceFill(this.app.state.table, p, fabric?.color, this.ink);
      if (fill) {
        // A piece left out of the simulation is only just there.
        ctx.globalAlpha = garment.simulation.heldOut.includes(p.id) ? Math.min(fill.alpha, 0.2) : fill.alpha;
        ctx.fillStyle = fill.color;
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      this.drawWorn(p, path);
      ctx.strokeStyle = this.ink;
      ctx.lineWidth = selected ? 2 : 1;
      // The twin of the selected piece, which follows it, is outlined too.
      if (!selected && shows('linked') && garment.twins.some((x) => [x.a, x.b].includes(p.id) && [x.a, x.b].includes(this.active() ?? -1))) {
        ctx.lineWidth = 2;
        ctx.setLineDash([6, 3]);
      }
      ctx.stroke();
      ctx.setLineDash([]);
      this.drawInner(p, path);
      this.drawMarks(p, path);
      ctx.fillStyle = this.ink;
      ctx.font = `${selected ? 600 : 400} 12px Inter, system-ui, sans-serif`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      // Shortened to what fits in the piece, and left out when that is nothing to read.
      const shape = this.outline(p).map((q) => this.toScreen(q));
      const span = (i: 0 | 1) => [Math.min(...shape.map((q) => q[i])), Math.max(...shape.map((q) => q[i]))] as const;
      const [[x0, x1], [y0, y1]] = [span(0), span(1)];
      const [cx, cy, room] = [(x0 + x1) / 2, (y0 + y1) / 2, x1 - x0 - 16];
      let name = p.name;
      while (name.length > 3 && ctx.measureText(name).width > room) name = `${name.replace(/…$/, '').slice(0, -1).trimEnd()}…`;
      if (shows('names') && ctx.measureText(name).width <= room) {
        if (this.app.dress.piece(p.id)?.sides[0].color) {
          // Over a picture, letters need something of their own behind them.
          ctx.strokeStyle = this.paper;
          ctx.lineWidth = 4;
          ctx.lineJoin = 'round';
          ctx.strokeText(name, cx, cy);
        }
        ctx.fillText(name, cx, cy);
      }
    }

    // Seams: both edges drawn heavier, each carrying the seam's number, so a pair is found by eye.
    // Their numbers would crowd a small piece, so they show only while seams are what is being
    // looked at: the sewing tool in hand, the seams list open, or a seam selected.
    const numbered = ui.tool === 'sew' || ui.tab === 'seams' || sel?.kind === 'seam';
    const look = this.app.state.view;
    const uneven = new Map(unevenSeams(this.app).map((x) => [x.seam, x]));
    // Sewn to the boxes of a modular garment, ties are drawn instead (table-look.ts).
    const rows = shows('seam_rows');
    garment.seams.forEach((seam, index) => {
      // With the sewing tool in hand every seam is there to be picked, except those hidden one by one.
      const there = ((shows('sewing') && look.show.table_seams) || ui.tool === 'sew') && !look.hiddenSeams.includes(seam.id);
      const chosen = sel?.kind === 'seam' && (sel.id === seam.id || ui.also.includes(seam.id));
      if (!rows && (there || chosen)) this.drawSeam(seam, index + 1, chosen, numbered, uneven.get(seam.id), path);
    });

    this.trims.draw(ctx, path);
    this.details.draw(ctx, path);
    drawHolds(this.app, ctx, (q) => this.toScreen(q), this.ink);
    drawMesh(this.app, ctx, (q) => this.toScreen(q), this.ink);
    const drawing = ui.tool === 'direct' || ui.tool === 'pen' || ui.tool === 'add' || ui.tool === 'remove' || ui.tool === 'convert' || ui.tool === 'bend';
    const line = (from: P, to: P) => {
      path([from, to]);
      ctx.lineWidth = 1;
      ctx.stroke();
    };
    ctx.strokeStyle = this.ink;
    for (const { p, anchor } of this.withHandles()) {
      const centre = toTable(p, anchor.p);
      for (const handle of [anchor.in, anchor.out]) {
        if (!handle || dist(handle, anchor.p) * this.scale < 4) continue;
        const end = toTable(p, handle);
        line(centre, end);
        const [x, y] = this.toScreen(end);
        ctx.beginPath();
        ctx.arc(x, y, 3.5, 0, Math.PI * 2);
        ctx.fillStyle = this.ink;
        ctx.fill();
      }
    }
    for (const p of garment.patterns) {
      if (!drawing) continue;
      for (const a of this.free(p).flatMap((x) => anchorsOf(x.nodes))) {
        const [x, y] = this.toScreen(toTable(p, a.p));
        // Corners, which end the edges seams join, are squares; curve points inside an edge are round.
        ctx.beginPath();
        if (a.k === 0) ctx.rect(x - 3.5, y - 3.5, 7, 7);
        else ctx.arc(x, y, 3.5, 0, Math.PI * 2);
        ctx.fillStyle = this.chosen.has(`${p.id}:${a.point}:${a.k}`) ? this.ink : this.paper;
        ctx.fill();
        ctx.lineWidth = 1.5;
        ctx.stroke();
      }
    }
    const grips = this.grips();
    if (grips) {
      path(grips.box, true);
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.stroke();
      ctx.setLineDash([]);
      for (const g of grips.list) {
        const [x, y] = this.toScreen(g.at);
        ctx.fillStyle = this.paper;
        ctx.fillRect(x - 3.5, y - 3.5, 7, 7);
        ctx.strokeRect(x - 3.5, y - 3.5, 7, 7);
      }
      const [tx, ty] = this.toScreen(grips.turn);
      ctx.beginPath();
      ctx.arc(tx, ty, 5, 0, Math.PI * 2);
      ctx.fillStyle = this.paper;
      ctx.fill();
      ctx.lineWidth = 1.5;
      ctx.stroke();
    }

    const emphasise = (ref: EdgeRef | null, width: number, dash: number[] = []) => {
      const line = ref && this.edgeLine(ref);
      if (!line) return;
      path(line);
      ctx.lineWidth = width;
      ctx.setLineDash(dash);
      ctx.strokeStyle = this.ink;
      ctx.stroke();
      ctx.setLineDash([]);
    };
    if (sel?.kind === 'edge') emphasise({ pattern: sel.pattern, point: sel.point }, 3.5);
    const stretches: Stretch[] = [...(ui.sewFrom ? [ui.sewFrom] : []), ...ui.sewRow, ...(ui.sewFirst ?? [])];
    if (this.drag?.kind === 'stretch') stretches.push({ pattern: this.drag.pattern, point: this.drag.point, span: [Math.min(this.drag.from, this.drag.to), Math.max(this.drag.from, this.drag.to)] });
    for (const x of stretches) {
      const whole = this.edgeLine(x);
      if (!whole) continue;
      path(partOf(whole, x.span));
      ctx.lineWidth = 5;
      ctx.strokeStyle = this.ink;
      ctx.stroke();
    }
    if (this.hover?.kind === 'edge' && (ui.tool === 'sew' || drawing)) emphasise({ pattern: this.hover.pattern, point: this.hover.point }, 3, [5, 4]);
    if (ui.tool === 'sew' && ui.sewFrom && this.hover?.kind === 'edge') {
      // Threads from the ends of the edge already picked to those of the one under the pointer: crossed, the seam is twisted.
      const [from, to] = [this.edgeLine(ui.sewFrom), this.edgeLine(this.hover)];
      const other: Stretch = { pattern: this.hover.pattern, point: this.hover.point, span: [0, 1] };
      if (from && to) {
        const [p, q] = [partOf(from, ui.sewFrom.span), flipOf(ui.sewFrom, other, this.alt) ? to : [...to].reverse()];
        ctx.setLineDash([2, 4]);
        ctx.lineWidth = 1;
        for (const ends of [[p[0]!, q[0]!], [p.at(-1)!, q.at(-1)!]]) {
          path(ends);
          ctx.stroke();
        }
        ctx.setLineDash([]);
      }
    }

    if (this.drag?.kind === 'box') {
      const [a, b] = [this.drag.from, this.drag.to];
      const box: P[] = [a, [b[0], a[1]], b, [a[0], b[1]]];
      if (ui.tool === 'ellipse') {
        const [sx, sy] = this.toScreen([(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]);
        ctx.beginPath();
        ctx.ellipse(sx, sy, (Math.abs(b[0] - a[0]) / 2) * this.scale, (Math.abs(b[1] - a[1]) / 2) * this.scale, 0, 0, Math.PI * 2);
      } else {
        path(box, true);
      }
      ctx.setLineDash([5, 4]);
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = this.ink;
      ctx.stroke();
      ctx.setLineDash([]);
      const [tx, ty] = this.toScreen([Math.max(a[0], b[0]), Math.min(a[1], b[1])]);
      ctx.textAlign = 'right';
      ctx.fillStyle = this.ink;
      ctx.fillText(`${this.length(Math.abs(b[0] - a[0]))} × ${this.length(Math.abs(b[1] - a[1]))}`, tx, ty + 14);
    }
    if (this.drag?.kind === 'marquee') {
      const [a, b] = [this.drag.from, this.drag.to];
      path([a, [b[0], a[1]], b, [a[0], b[1]]], true);
      ctx.setLineDash([3, 3]);
      ctx.lineWidth = 1;
      ctx.strokeStyle = this.ink;
      ctx.stroke();
      ctx.setLineDash([]);
    }
    this.drafts.draw(ctx, path, this.ink);
    this.more.draw(ctx, path);
    this.art.draw(ctx, path);
    this.pleats.draw(ctx, this.ink);
    if (this.path.length > 0) this.drawPath(path);
    this.look.draw(ctx, path);
  }

  /** Shows a box of the table in the middle of the view, with a margin. */
  frameBox(lo: P, hi: P): void {
    const [w, h] = [this.canvas.clientWidth, this.canvas.clientHeight];
    if (w < 10 || h < 10) return;
    this.fitted = true;
    this.scale = Math.max(0.02, Math.min(4, Math.min((w - 96) / Math.max(hi[0] - lo[0], 1), (h - 96) / Math.max(hi[1] - lo[1], 1))));
    this.centre = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2];
    this.draw();
  }

  /** The piece being drawn: what is there, and the next stretch following the pointer. */
  private drawPath(path: (line: P[], close?: boolean) => void): void {
    const { ctx } = this;
    ctx.strokeStyle = this.ink;
    ctx.lineWidth = 2;
    for (let i = 1; i < this.path.length; i++) {
      const [a, b] = [this.path[i - 1]!, this.path[i]!];
      path(cubicLine(a.p, a.out, b.in, b.p));
      ctx.stroke();
    }
    const last = this.path.at(-1)!;
    const first = this.path[0]!;
    if (this.drag?.kind !== 'pen') {
      const closing = this.closes(this.pointerTable);
      const to = closing ? first.p : this.shift ? constrain(last.p, this.pointerTable) : this.pointerTable;
      path(cubicLine(last.p, last.out, closing ? first.in : to, to));
      ctx.setLineDash([5, 4]);
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.setLineDash([]);
    }
    for (const a of this.path) {
      for (const handle of [a.in, a.out]) {
        if (dist(handle, a.p) * this.scale < 2) continue;
        path([a.p, handle]);
        ctx.lineWidth = 1;
        ctx.stroke();
        const [x, y] = this.toScreen(handle);
        ctx.beginPath();
        ctx.arc(x, y, 3.5, 0, Math.PI * 2);
        ctx.fillStyle = this.ink;
        ctx.fill();
      }
      const [x, y] = this.toScreen(a.p);
      const big = a === first && this.path.length >= 3 && this.closes(this.pointerTable) ? 6 : 3.5;
      ctx.fillStyle = a === last ? this.ink : this.paper;
      ctx.fillRect(x - big, y - big, 2 * big, 2 * big);
      ctx.lineWidth = 1.5;
      ctx.strokeRect(x - big, y - big, 2 * big, 2 * big);
    }
  }

  private closes(q: P): boolean {
    return this.path.length >= 3 && dist(this.path[0]!.p, q) < 10 / this.scale;
  }

  /** From a piece's own coordinates to the screen, for what is painted on it. */
  ontoScreen(p: PatternData): [number, number, number, number, number, number] {
    const a = (p.rotation * Math.PI) / 180;
    const [c, s, k] = [Math.cos(a), Math.sin(a), this.scale];
    const [x, y] = this.toScreen(p.position);
    return [c * k, -s * k, x, -s * k, -c * k, y];
  }

  /** The picture of the piece's fabric, its prints and the graphics on it. */
  private drawWorn(p: PatternData, path: (line: P[], close?: boolean) => void): void {
    const worn = this.app.dress.piece(p.id);
    if (!worn) return;
    const back = this.app.state.view.draw.faces === 'inside';
    if (!worn.sides[back ? 1 : 0].color && worn.decals.length === 0) return;
    const line = this.outline(p);
    this.ctx.globalAlpha = p.cutting?.locked ? 0.4 : 1;
    paintPiece(this.ctx, this.app.dress, worn, () => path(line, true), this.ontoScreen(p), back);
    this.ctx.globalAlpha = 1;
    // The outline is stroked next.
    path(line, true);
  }

  /** The lines inside a piece: a hole is empty, a guide is dotted, a fold says which way. */
  private drawInner(p: PatternData, path: (line: P[], close?: boolean) => void): void {
    const { ctx } = this;
    const sel = this.app.ui.selection;
    for (const { inner: l, lines } of this.paths(p)) {
      if (!l || lines.length === 0 || !this.look.shows(l.guide ? 'baselines' : 'lines')) continue;
      const line = [...lines.flatMap((e) => e.slice(0, -1)), lines.at(-1)!.at(-1)!];
      path(line, l.closed);
      if (l.hole) {
        ctx.fillStyle = this.paper;
        ctx.fill();
      }
      ctx.globalAlpha = l.locked ? 0.4 : 1;
      ctx.strokeStyle = this.ink;
      ctx.lineWidth = sel?.kind === 'line' && sel.id === l.id ? 3 : 1;
      // Folded under, long dashes; folded over, dash and dot, as on paper patterns.
      ctx.setLineDash(l.guide ? [1, 4] : l.fold < 180 ? [10, 4] : l.fold > 180 ? [10, 3, 2, 3] : []);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.globalAlpha = 1;
    }
  }

  /** What is marked on a piece for cutting: its allowance, grain, notches, notes and symbols. */
  private drawMarks(p: PatternData, path: (line: P[], close?: boolean) => void): void {
    const { ctx } = this;
    const cutting = p.cutting;
    if (!cutting) return;
    const sel = this.app.ui.selection;
    const chosen = (kind: 'note' | 'notch' | 'symbol', id: number) => sel?.kind === kind && sel.pattern === p.id && sel.id === id;
    ctx.strokeStyle = this.ink;
    ctx.fillStyle = this.ink;
    ctx.lineWidth = 1;
    const cut = pairs(this.app.state.shapes.find((x) => x.pattern === p.id)?.cut ?? []);
    const showsAllowance = this.look.shows('allowances') || this.app.ui.tool === 'allowance';
    if (cut.length > 0 && showsAllowance) {
      path(cut.map((q) => toTable(p, q)), true);
      ctx.globalAlpha = 0.5;
      ctx.stroke();
      ctx.globalAlpha = 1;
    }
    if (cutting.grain !== 0 && this.look.shows('grain')) {
      const a = (cutting.grain * Math.PI) / 180;
      const d: P = [-Math.sin(a) * 50, Math.cos(a) * 50];
      path([toTable(p, [-d[0], -d[1]]), toTable(p, d)]);
      ctx.stroke();
      const [x, y] = this.toScreen(toTable(p, d));
      ctx.beginPath();
      ctx.arc(x, y, 3, 0, Math.PI * 2);
      ctx.fill();
    }
    for (const n of cutting.notches) {
      const line = this.edgeLine({ pattern: p.id, point: n.point });
      if (!line) continue;
      const here = partOf(line, [0, Math.max(n.at, 0.001)]).at(-1)!;
      const near = partOf(line, [Math.max(0, Math.min(n.at, 0.99)), 1]);
      let along = Math.atan2(near[1]![1] - near[0]![1], near[1]![0] - near[0]![0]) - Math.PI / 2 + (n.angle * Math.PI) / 180;
      // At a corner the notch may lean to one of the two edges; elsewhere it is square to its own.
      const i = p.points.findIndex((q) => q.id === n.point);
      if (i >= 0 && (n.at <= 0.001 || n.at >= 0.999)) {
        const before = this.edgeLine({ pattern: p.id, point: p.points[(i + p.points.length - 1) % p.points.length]!.id });
        const after = this.edgeLine({ pattern: p.id, point: n.point });
        const end = (x: P[] | null): number | null => (x && x.length > 1 ? Math.atan2(x.at(-1)![1] - x.at(-2)![1], x.at(-1)![0] - x.at(-2)![0]) : null);
        const start = (x: P[] | null): number | null => (x && x.length > 1 ? Math.atan2(x[1]![1] - x[0]![1], x[1]![0] - x[0]![0]) : null);
        const a = end(before);
        const b = start(after);
        if (n.direction === 'first' && a !== null) along = a - Math.PI / 2 + (n.angle * Math.PI) / 180;
        else if (n.direction === 'second' && b !== null) along = b - Math.PI / 2 + (n.angle * Math.PI) / 180;
        else if (a !== null && b !== null) {
          // Midway between the two outward directions.
          const u = [Math.cos(a - Math.PI / 2), Math.sin(a - Math.PI / 2)];
          const v = [Math.cos(b - Math.PI / 2), Math.sin(b - Math.PI / 2)];
          along = Math.atan2(u[1]! + v[1]!, u[0]! + v[0]!) + (n.angle * Math.PI) / 180;
        }
      }
      // `flip` draws the mark on the other side of the line.
      if (n.flip) along += Math.PI;
      const long = this.look.notchLength(n.length);
      const half = long / 2;
      const at = (out: number, side: number, base: P = here): P => [base[0] + Math.cos(along) * out - Math.sin(along) * side, base[1] + Math.sin(along) * out + Math.cos(along) * side];
      const marks: Record<typeof n.shape, (base: P) => P[][]> = {
        slit: (b) => [[at(0, 0, b), at(-long, 0, b)]],
        wedge: (b) => [[at(0, -half, b), at(-long, 0, b), at(0, half, b)]],
        tee: (b) => [[at(0, 0, b), at(-long, 0, b)], [at(-long, -half, b), at(-long, half, b)]],
        box: (b) => [[at(0, -half, b), at(-long, -half, b), at(-long, half, b), at(0, half, b)]],
      };
      const mark = (base: P) => {
        for (const line of marks[n.shape](base)) {
          path(line);
          ctx.stroke();
        }
      };
      const allowance = cutting.allowances.find((x) => x.point === n.point)?.width ?? 0;
      const outward = n.flip ? -1 : 1;
      const onAllowance: P = [here[0] + Math.cos(along) * allowance * outward, here[1] + Math.sin(along) * allowance * outward];
      ctx.lineWidth = chosen('notch', n.id) ? 2.5 : 1.5;
      if (n.placement === 'allowance-perpendicular' && allowance > 0) {
        mark(onAllowance);
      } else {
        mark(here);
        if (allowance > 0) {
          // A notch is repeated on the outer edge of the seam allowance, and a seamline notch joins
          // the two with the direction of the outline.
          if (n.placement === 'seamline') path([here, onAllowance]);
          mark(onAllowance);
        }
      }
    }
    for (const s of this.look.shows('notes') ? cutting.notes : []) {
      const [x, y] = this.toScreen(toTable(p, s.at));
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate((-(s.angle + p.rotation) * Math.PI) / 180);
      ctx.font = '400 11px Inter, system-ui, sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      const lines = s.text.split('\n');
      const wide = Math.max(...lines.map((text) => ctx.measureText(text).width));
      if (chosen('note', s.id)) {
        ctx.lineWidth = 1.5;
        ctx.strokeRect(-wide / 2 - 4, 10, wide + 8, lines.length * 14 + 4);
      }
      lines.forEach((text, i) => ctx.fillText(text, 0, 16 + i * 14));
      ctx.restore();
    }
    for (const s of this.look.shows('notes') ? cutting.symbols : []) {
      const line = this.edgeLine({ pattern: p.id, point: s.point });
      if (!line || line.length < 2) continue;
      const here = partOf(line, [0, Math.max(s.at, 0.001)]).at(-1)!;
      const near = partOf(line, [Math.max(0, Math.min(s.at, 0.99)), 1]);
      const tangent = Math.atan2(near[1]![1] - near[0]![1], near[1]![0] - near[0]![0]);
      const normal = tangent - Math.PI / 2 + (s.flip ? Math.PI : 0);
      const long = this.look.notchLength(14);
      const head: P = [here[0] + Math.cos(normal) * long, here[1] + Math.sin(normal) * long];
      const along = (d: number): P => [here[0] + Math.cos(tangent) * d, here[1] + Math.sin(tangent) * d];
      ctx.lineWidth = chosen('symbol', s.id) ? 2.5 : 1.5;
      path([here, head]);
      ctx.stroke();
      if (s.line === 'place-on-fold') {
        // A fold mark: the edge, and an arrow across it.
        path([along(-long * 0.7), along(long * 0.7)]);
        ctx.stroke();
        path([head, [head[0] + Math.cos(normal + 2.5) * long * 0.4, head[1] + Math.sin(normal + 2.5) * long * 0.4]]);
        path([head, [head[0] + Math.cos(normal - 2.5) * long * 0.4, head[1] + Math.sin(normal - 2.5) * long * 0.4]]);
        ctx.stroke();
      } else {
        // Straight grain: an arrow with a head at each end.
        const back: P = [here[0] - Math.cos(normal) * long * 0.15, here[1] - Math.sin(normal) * long * 0.15];
        path([back, [back[0] + Math.cos(normal + 2.5) * long * 0.4, back[1] + Math.sin(normal + 2.5) * long * 0.4]]);
        path([head, [head[0] + Math.cos(normal + 2.5) * long * 0.4, head[1] + Math.sin(normal + 2.5) * long * 0.4]]);
        ctx.stroke();
      }
    }
  }

  private drawSeam(seam: SeamData, number: number, selected: boolean, numbered: boolean, uneven: UnevenSeam | undefined, path: (line: P[]) => void): void {
    const { ctx } = this;
    const sides: [EdgeRef, [number, number]][] = [
      [seam.a, seam.spanA],
      [seam.b, seam.spanB],
    ];
    const lines = sides.map(([edge, span]) => {
      const whole = this.edgeLine(edge);
      return whole && partOf(whole, span);
    });
    for (const line of lines) {
      if (!line) continue;
      path(line);
      ctx.strokeStyle = this.ink;
      ctx.lineWidth = uneven ? 7 : selected ? 4 : 2.5;
      // A seam that is switched off is there, but only just.
      if (!seam.active) ctx.setLineDash([4, 6]);
      ctx.stroke();
      ctx.setLineDash([]);
      const [x, y] = this.toScreen(midpoint(line));
      if (numbered && this.scale > 0.1) {
        ctx.beginPath();
        ctx.arc(x, y, 8, 0, Math.PI * 2);
        ctx.fillStyle = selected ? this.ink : this.paper;
        ctx.fill();
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.fillStyle = selected ? this.paper : this.ink;
        ctx.font = '600 10px Inter, system-ui, sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(String(number), x, y + 0.5);
      }
    }
    if (selected || numbered) for (const side of sidesOf(seam)) this.drawStart(side.edge, side.start, side.end);
    if (uneven && lines[0]) {
      // How much longer one side is than the other, on a label of its own beside the first side.
      const [x, y] = this.toScreen(midpoint(lines[0]));
      const text = `± ${this.length(Math.abs(uneven.lengthA - uneven.lengthB))}`;
      ctx.save();
      ctx.font = '600 11px Inter, system-ui, sans-serif';
      ctx.textAlign = 'left';
      ctx.textBaseline = 'middle';
      const w = ctx.measureText(text).width;
      ctx.fillStyle = this.paper;
      ctx.fillRect(x + 10, y - 8, w + 8, 16);
      ctx.strokeStyle = this.ink;
      ctx.lineWidth = 1;
      ctx.strokeRect(x + 10.5, y - 7.5, w + 7, 15);
      ctx.fillStyle = this.ink;
      ctx.fillText(text, x + 14, y + 0.5);
      ctx.restore();
    }
    if (selected && lines[0] && lines[1]) {
      path([midpoint(lines[0]), midpoint(lines[1])]);
      ctx.setLineDash([2, 4]);
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.setLineDash([]);
    }
  }

  /** The mark at the end a seam is sewn from: the same on both its sides, pointing the way it goes. */
  private drawStart(edge: EdgeRef, start: number, end: number): void {
    const whole = this.edgeLine(edge);
    if (!whole) return;
    const { ctx } = this;
    const long = this.onEdge(edge, 0).length * this.scale || 1;
    const step = Math.min(8 / long, Math.abs(end - start)) * Math.sign(end - start);
    const [a, b] = [this.toScreen(placeOn(whole, start)), this.toScreen(placeOn(whole, start + step))];
    const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    const [x, y] = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    // Into the piece: edges run counter-clockwise, and the screen's y goes down.
    const side = end > start ? 1 : -1;
    ctx.beginPath();
    ctx.moveTo(a[0], a[1]);
    ctx.lineTo(a[0] + y * 9 * side, a[1] - x * 9 * side);
    ctx.lineTo(a[0] + x * 9, a[1] + y * 9);
    ctx.closePath();
    ctx.fillStyle = this.ink;
    ctx.fill();
  }

  private drawGrid(w: number, h: number): void {
    const { ctx } = this;
    // A line every 10 cm, and every centimetre once they are far enough apart to read.
    for (const [step, alpha] of [
      [10, this.scale > 0.9 ? 0.07 : 0],
      [100, 0.13],
    ] as const) {
      if (alpha === 0 || step * this.scale < 6) continue;
      const [x0, y1] = this.toWorld(0, 0);
      const [x1, y0] = this.toWorld(w, h);
      ctx.beginPath();
      for (let x = Math.ceil(x0 / step) * step; x <= x1; x += step) {
        const sx = Math.round(this.toScreen([x, 0])[0]) + 0.5;
        ctx.moveTo(sx, 0);
        ctx.lineTo(sx, h);
      }
      for (let y = Math.ceil(y0 / step) * step; y <= y1; y += step) {
        const sy = Math.round(this.toScreen([0, y])[1]) + 0.5;
        ctx.moveTo(0, sy);
        ctx.lineTo(w, sy);
      }
      ctx.globalAlpha = alpha;
      ctx.strokeStyle = this.ink;
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.globalAlpha = 1;
    }
  }

  /** A length in the garment's unit, for labels on the table. */
  length(mm: number): string {
    const unit = this.app.state.garment.unit;
    const value = unit === 'mm' ? mm : unit === 'cm' ? mm / 10 : mm / 25.4;
    return `${value.toFixed(unit === 'mm' ? 0 : 1)} ${unit}`;
  }

  // ---- gestures -----------------------------------------------------------------------------

  /** Abandons whatever is half done: a piece being drawn, an edge waiting for its partner. */
  cancel(): boolean {
    if (this.pleats.cancel() || this.more.cancel() || this.art.cancel()) return true;
    const busy = this.app.ui.sewRow.length > 0 || this.app.ui.sewFirst !== null || this.path.length > 0 || this.app.ui.sewFrom !== null || this.drag !== null || this.chosen.size > 0;
    const trims = this.trims.cancel();
    const details = this.details.cancel();
    this.path = [];
    this.drag = null;
    this.chosen.clear();
    if (this.app.ui.sewFrom || this.app.ui.sewRow.length > 0 || this.app.ui.sewFirst) this.app.setUi({ sewFrom: null, sewRow: [], sewFirst: null });
    this.draw();
    return busy || trims || details;
  }

  /** Closes the piece being drawn with the pen. */
  finishPath(closed = false): void {
    const on = this.pathOn === null ? undefined : this.pattern(this.pathOn);
    if (on && this.path.length >= 2) {
      const flat = this.path.map((a) => ({ p: fromTable(on, a.p), in: fromTable(on, a.in), out: fromTable(on, a.out) }));
      const made = this.app.run<{ line: number }>('line.add', { pattern: on.id, closed, ...pathArgs(flat, closed) });
      if (made) this.app.setUi({ selection: { kind: 'line', pattern: on.id, id: made.line }, tool: 'direct' });
    } else if (this.path.length >= 3) {
      const made = this.app.run<{ pattern: number }>('pattern.add-path', pathArgs(this.path));
      if (made) this.app.setUi({ selection: { kind: 'pattern', id: made.pattern }, tool: 'direct' });
    } else if (this.path.length > 0) {
      this.app.say(t('table.morePoints'));
      return;
    }
    this.path = [];
    this.draw();
  }

  /** Delete, on the table: takes back the pen's last point, or removes the chosen ones. Returns whether it did anything. */
  removeChosen(): boolean {
    if (this.more.cancel(true)) return true;
    if (this.path.length > 0) {
      this.path.pop();
      this.draw();
      return true;
    }
    if (this.chosen.size === 0) return false;
    const gesture = this.app.gesture();
    // Curve points from the last to the first, so that the numbers of the others stay true.
    const all = [...this.chosen].map((key) => key.split(':').map(Number) as [number, number, number]).sort((a, b) => b[2] - a[2]);
    this.chosen.clear();
    for (const [pattern, point, k] of all) this.removeAnchor(pattern, point, k, gesture);
    return true;
  }

  /** Where a tool that draws starts: the piece it is to draw inside, or null for a new one. */
  private drawOn(q: P): number | null | undefined {
    if (!this.app.ui.inside) return null;
    const under = [...this.app.state.garment.patterns].reverse().find((p) => insidePolygon(q, this.outline(p)));
    if (!under) this.app.say(t('table.startInside'));
    return under?.id;
  }

  private removeAnchor(pattern: number, point: number, k: number, gesture?: string): void {
    const found = this.anchor(pattern, point, k);
    if (!found) return;
    const edge = found.edges.find((e) => e.point === point)!;
    if (k > 0) this.apply(pattern, [{ point, controls: removeInner(edge, k) }], gesture);
    else this.app.run('point.delete', { pattern, point, ...(gesture ? { gesture } : {}) });
  }

  private listen(): void {
    const canvas = this.canvas;
    const at = (e: PointerEvent | WheelEvent | MouseEvent): P => {
      const r = canvas.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    };
    canvas.addEventListener('contextmenu', (e) => e.preventDefault());
    // The right button while a stretch is being drawn asks for its length.
    canvas.addEventListener('mousedown', (e) => {
      const d = this.drag;
      if (e.button !== 2 || d?.kind !== 'stretch') return;
      // The press must not take the focus away from the field it opens.
      e.preventDefault();
      const from = this.onEdge(d, d.from);
      const way = d.to < d.from ? -1 : 1;
      const keys = { shift: this.shift, alt: this.alt };
      this.drag = null;
      askLength(this.app, e.clientX, e.clientY, Math.abs(d.to - d.from) * from.length, (length) => {
        const to = length === null ? d.from : Math.max(0, Math.min(1, d.from + (way * length) / from.length));
        if (length !== null) sewAt(this.app, { pattern: d.pattern, point: d.point, span: [Math.min(d.from, to), Math.max(d.from, to)], way }, keys);
        this.draw();
      });
    });
    canvas.addEventListener(
      'wheel',
      (e) => {
        e.preventDefault();
        const [x, y] = at(e);
        const before = this.toWorld(x, y);
        this.scale = Math.max(0.02, Math.min(8, this.scale * Math.exp(-e.deltaY * 0.0015)));
        const after = this.toWorld(x, y);
        this.centre = [this.centre[0] + before[0] - after[0], this.centre[1] + before[1] - after[1]];
        this.draw();
      },
      { passive: false },
    );
    canvas.addEventListener('pointerdown', (e) => {
      canvas.setPointerCapture(e.pointerId);
      const [x, y] = at(e);
      this.pointers.set(e.pointerId, [x, y]);
      this.pinch = 0;
      if (this.pointers.size >= 2) {
        // A second finger turns whatever the first began into moving the table.
        this.drag = { kind: 'pan', x, y };
        return;
      }
      if (e.button === 1 || e.button === 2) {
        this.drag = { kind: 'pan', x, y };
        return;
      }
      if (this.look.down(x, y, e)) return;
      const drafting = ['pen', 'rectangle', 'ellipse'].includes(this.app.ui.tool);
      this.down(drafting ? this.look.snap(this.toWorld(x, y)) : this.toWorld(x, y), e);
    });
    canvas.addEventListener('pointermove', (e) => {
      const [x, y] = at(e);
      const previous = this.pointers.get(e.pointerId);
      if (previous) this.pointers.set(e.pointerId, [x, y]);
      // Drafting and moving go to the grid when that is asked for; finding what is under the pointer does not.
      const placing = this.drag ? ['pattern', 'nodes', 'box', 'pen', 'line'].includes(this.drag.kind) : this.path.length > 0;
      this.pointerTable = placing ? this.look.snap(this.toWorld(x, y), this.drag?.kind !== 'pattern') : this.toWorld(x, y);
      this.shift = e.shiftKey;
      this.alt = e.altKey;
      if (this.pointers.size >= 2 && previous) {
        const [a, b] = [...this.pointers.values()];
        if (a && b) {
          const spread = Math.hypot(a[0] - b[0], a[1] - b[1]);
          if (this.pinch > 0 && spread > 0) this.scale = Math.max(0.02, Math.min(8, (this.scale * spread) / this.pinch));
          this.pinch = spread;
        }
        this.centre = [this.centre[0] - (x - previous[0]) / 2 / this.scale, this.centre[1] + (y - previous[1]) / 2 / this.scale];
        this.draw();
        return;
      }
      if (!this.drag && this.look.move(x, y, e.shiftKey)) return;
      // The table follows the pointer to its edge while something is dragged or a path is drawn.
      if ((this.drag && this.drag.kind !== 'pan') || this.path.length > 0) this.look.pan(x, y);
      this.move(this.pointerTable, x, y);
    });
    const up = (e: PointerEvent) => {
      this.pointers.delete(e.pointerId);
      this.pinch = 0;
      const [x, y] = at(e);
      if (this.pointers.size === 0) {
        if (!this.look.up(x, y)) this.up();
        // The smart guide's lines last only as long as the pointer is held.
        this.look.rest();
      }
    };
    canvas.addEventListener('pointerup', up);
    canvas.addEventListener('pointercancel', up);
    canvas.addEventListener('dblclick', (e) => {
      // With the selection tool, a double click goes into the piece, as in any drawing program.
      const [x, y] = at(e);
      if (this.look.reset(x, y)) return;
      const hit = this.hit(this.toWorld(x, y), false);
      if (this.app.ui.tool === 'select' && hit?.kind === 'pattern') this.app.setUi({ tool: 'direct', selection: { kind: 'pattern', id: hit.id } });
    });
    canvas.addEventListener('pointerleave', () => {
      if (this.hover) {
        this.hover = null;
        this.draw();
      }
    });
  }

  private down(q: P, e: PointerEvent): void {
    if (this.pleats.down(q) || this.more.down(q, e)) return;
    if (this.drafts.down(q, e)) return;
    const app = this.app;
    const tool: Tool = app.ui.tool;
    this.shift = e.shiftKey;
    this.alt = e.altKey;
    const pan = () => {
      this.drag = { kind: 'pan', x: this.toScreen(q)[0], y: this.toScreen(q)[1] };
    };
    if (tool === 'hand') return pan();
    if (tool === 'trim') {
      if (!this.trims.down(q, e)) pan();
      return;
    }
    if (tool === 'detail') {
      this.details.down(q, e);
      return;
    }
    if (this.art.active()) {
      if (!this.art.down(q, e)) pan();
      return;
    }
    if (tool === 'rectangle' || tool === 'ellipse') {
      const on = this.drawOn(q);
      if (on === undefined) return;
      this.pathOn = on;
      this.drag = { kind: 'box', from: q, to: q };
      return;
    }
    if (tool === 'select') {
      const grips = this.grips();
      const reach = 9 / this.scale;
      if (grips && dist(grips.turn, q) <= reach) {
        const { position, rotation } = grips.p;
        this.drag = { kind: 'turn', id: grips.p.id, start: Math.atan2(q[1] - position[1], q[0] - position[0]), angle: rotation, gesture: app.gesture() };
        return;
      }
      const grip = grips?.list.find((g) => dist(g.at, q) <= reach);
      if (grips && grip) {
        this.drag = { kind: 'scale', id: grips.p.id, grip: grip.grip, last: q, gesture: app.gesture() };
        return;
      }
      const hit = this.hit(q, false);
      const chosen = app.ui.selection;
      if (hit?.kind === 'pattern' && e.shiftKey && chosen?.kind === 'pattern' && chosen.id !== hit.id) {
        const also = app.ui.also;
        app.setUi({ also: also.includes(hit.id) ? also.filter((id) => id !== hit.id) : [...also, hit.id] });
        return;
      }
      if (hit?.kind === 'line') {
        app.select({ kind: 'line', pattern: hit.pattern, id: hit.id });
        this.drag = { kind: 'line', pattern: hit.pattern, id: hit.id, last: q, gesture: app.gesture(), moved: false };
      } else if (hit?.kind === 'pattern') {
        if (chosen?.kind !== 'pattern' || (chosen.id !== hit.id && !app.ui.also.includes(hit.id))) app.select({ kind: 'pattern', id: hit.id });
        this.drag = { kind: 'pattern', id: hit.id, last: q, gesture: app.gesture(), moved: false, free: [0, 0], applied: [0, 0] };
      } else {
        app.select(null);
        pan();
      }
      return;
    }
    if (tool === 'note') {
      const found = this.noteAt(q);
      if (found) {
        this.app.select({ kind: 'note', pattern: found.pattern, id: found.id });
        this.drag = { kind: 'note', pattern: found.pattern, id: found.id, last: q, gesture: app.gesture(), moved: false };
      } else {
        this.app.select(null);
      }
      return;
    }
    if (tool === 'notch' || tool === 'symbol') {
      const hit = this.hit(q, true);
      if (hit?.kind !== 'edge') {
        this.app.select(null);
        return;
      }
      const p = this.pattern(hit.pattern);
      if (!p) return;
      if (tool === 'notch') {
        const found = this.notchAt(q, p);
        if (found) {
          this.app.select({ kind: 'notch', pattern: p.id, id: found });
          this.drag = { kind: 'notch', pattern: p.id, id: found };
        } else {
          const made = this.app.run<{ notch: number }>('notch.add', { pattern: p.id, point: hit.point, at: hit.at });
          if (made) {
            this.app.select({ kind: 'notch', pattern: p.id, id: made.notch });
            this.drag = { kind: 'notch', pattern: p.id, id: made.notch };
          }
        }
      } else {
        const found = this.symbolAt(q, p);
        if (found) this.app.select({ kind: 'symbol', pattern: p.id, id: found });
        else {
          const made = this.app.run<{ symbol: number }>('symbol.add', { pattern: p.id, point: hit.point, at: hit.at });
          if (made) this.app.select({ kind: 'symbol', pattern: p.id, id: made.symbol });
        }
      }
      return;
    }
    if (tool === 'allowance') {
      const hit = this.hit(q, true);
      if (hit?.kind !== 'edge') {
        this.app.select(null);
        return;
      }
      const p = this.pattern(hit.pattern);
      if (!p) return;
      if (!p.cutting?.allowances.some((a) => a.point === hit.point)) {
        this.app.run('edge.set-allowance', { pattern: p.id, point: hit.point, width: 10 });
      }
      this.app.select({ kind: 'edge', pattern: p.id, point: hit.point });
      return;
    }
    if (tool === 'pen' && this.path.length > 0) {
      if (this.closes(q)) {
        this.finishPath(true);
        return;
      }
      const p = this.shift ? constrain(this.path.at(-1)!.p, q) : q;
      this.path.push({ p, in: p, out: p });
      this.drag = { kind: 'pen', index: this.path.length - 1 };
      this.draw();
      return;
    }
    const hit = this.hit(q, true);
    if (tool === 'sew') {
      if (hit?.kind !== 'edge') {
        if (!e.shiftKey) app.setUi({ sewFrom: null, sewRow: [], sewFirst: null });
        return;
      }
      const { sewFrom, sewRow, sewFirst } = app.ui;
      const grip = sewFrom || sewFirst || sewRow.length > 0 || e.shiftKey ? null : gripSeam(app, this.onEdge(hit, hit.at), SEW_REACH / this.scale);
      this.ctrl = e.ctrlKey || e.metaKey;
      if (grip) this.drag = { kind: 'seam', grip, pattern: hit.pattern, point: hit.point, from: q, gesture: app.gesture(), moved: false };
      else this.drag = { kind: 'stretch', pattern: hit.pattern, point: hit.point, from: hit.at, to: hit.at };
      return;
    }
    if (tool === 'pen') {
      // Over the outline of the selected piece the pen adds and removes anchors; elsewhere it draws.
      const own = !app.ui.inside && hit && 'pattern' in hit && hit.pattern === this.active();
      if (own && hit.kind === 'edge') return this.addAnchor(hit);
      if (own && hit.kind === 'inner') return this.removeAnchor(hit.pattern, hit.point, hit.k);
      if (own && hit.kind === 'point') return this.removeAnchor(hit.pattern, hit.point, 0);
      const on = this.drawOn(q);
      if (on === undefined) return;
      this.pathOn = on;
      this.chosen.clear();
      app.select(null);
      this.path = [{ p: q, in: q, out: q }];
      this.drag = { kind: 'pen', index: 0 };
      this.draw();
      return;
    }
    if (tool === 'add') {
      if (hit?.kind === 'edge') this.addAnchor(hit);
      return;
    }
    if (tool === 'remove') {
      if (hit?.kind === 'point') this.removeAnchor(hit.pattern, hit.point, 0);
      else if (hit?.kind === 'inner') this.removeAnchor(hit.pattern, hit.point, hit.k);
      return;
    }
    if (hit?.kind === 'handle') {
      this.drag = { kind: 'handle', pattern: hit.pattern, point: hit.point, k: hit.k, side: hit.side, gesture: app.gesture(), alone: tool === 'convert' };
      return;
    }
    if (hit?.kind === 'point' || hit?.kind === 'inner') {
      const k = hit.kind === 'inner' ? hit.k : 0;
      const key = `${hit.pattern}:${hit.point}:${k}`;
      if (tool === 'convert') {
        this.chosen = new Set([key]);
        this.drag = { kind: 'pull', pattern: hit.pattern, point: hit.point, k, gesture: app.gesture(), moved: false, from: q };
        this.draw();
        return;
      }
      if (e.shiftKey) {
        if (this.chosen.has(key)) this.chosen.delete(key);
        else this.chosen.add(key);
      } else if (!this.chosen.has(key)) this.chosen = new Set([key]);
      app.select(k === 0 ? { kind: 'point', pattern: hit.pattern, point: hit.point } : { kind: 'edge', pattern: hit.pattern, point: hit.point });
      this.drag = { kind: 'nodes', last: q, from: q, gesture: app.gesture(), moved: false };
      return;
    }
    if (hit?.kind === 'edge') {
      app.select({ kind: 'edge', pattern: hit.pattern, point: hit.point });
      const p = this.pattern(hit.pattern)!;
      const nodes = this.pathOf(p, hit.point)!.nodes;
      const i = nodes.findIndex((x) => x.point === hit.point);
      const edge = nodes[i]!;
      if (tool === 'direct' && edge.controls.length === 0) {
        // A straight stretch moves whole, between its two ends; a curve is reshaped.
        this.chosen = new Set([`${p.id}:${hit.point}:0`, `${p.id}:${nodes[(i + 1) % nodes.length]!.point}:0`]);
        this.drag = { kind: 'nodes', last: q, from: q, gesture: app.gesture(), moved: false };
      } else {
        this.chosen.clear();
        this.drag = { kind: 'bend', pattern: p.id, point: hit.point, last: q, from: q, place: locate(edge, fromTable(p, q)), gesture: app.gesture(), moved: false };
      }
      this.draw();
      return;
    }
    if (tool === 'direct') {
      if (!e.shiftKey) this.chosen.clear();
      if (hit?.kind === 'pattern') app.select({ kind: 'pattern', id: hit.id });
      else if (!e.shiftKey) app.select(null);
      this.drag = { kind: 'marquee', from: q, to: q, more: e.shiftKey };
      return;
    }
    if (hit?.kind === 'pattern') app.select({ kind: 'pattern', id: hit.id });
    else pan();
  }

  /** An anchor on an edge: a corner, or a curve point when the edge is sewn (or with Alt), so the seam stays whole. */
  private addAnchor(hit: { pattern: number; point: number; at: number; where: P }): void {
    const p = this.pattern(hit.pattern);
    const edge = p && this.pathOf(p, hit.point)?.nodes.find((x) => x.point === hit.point);
    if (!p || !edge) return;
    const joins = (r: EdgeRef) => r.pattern === hit.pattern && r.point === hit.point;
    const sewn = this.app.state.garment.seams.some((s) => joins(s.a) || joins(s.b));
    if (sewn || this.alt) {
      const place = locate(edge, fromTable(p, hit.where));
      this.apply(p.id, [{ point: hit.point, controls: insertInner(edge, place) }]);
      this.chosen = new Set([`${p.id}:${hit.point}:${place.span + 1}`]);
      this.draw();
      return;
    }
    const made = this.app.run<{ point: number }>('point.add', { pattern: hit.pattern, point: hit.point, at: Math.max(0.02, Math.min(0.98, hit.at)) });
    if (!made) return;
    this.chosen = new Set([`${hit.pattern}:${made.point}:0`]);
    this.app.select({ kind: 'point', pattern: hit.pattern, point: made.point });
  }

  private onEdge(e: EdgeRef, at: number): EdgePlace {
    const line = this.edgeLine(e) ?? [];
    let length = 0;
    for (let i = 1; i < line.length; i++) length += dist(line[i - 1]!, line[i]!);
    return { pattern: e.pattern, point: e.point, at, length };
  }

  private cursor(hover: Hit): string {
    const tool = this.app.ui.tool;
    if (tool === 'hand') return 'grab';
    if (tool === 'select') {
      const grips = this.grips();
      const reach = 9 / this.scale;
      if (grips && dist(grips.turn, this.pointerTable) <= reach) return 'grab';
      if (grips?.list.some((g) => dist(g.at, this.pointerTable) <= reach)) return 'nwse-resize';
      return hover ? 'move' : '';
    }
    if (tool === 'pen') {
      const own = !this.app.ui.inside && hover && 'pattern' in hover && hover.pattern === this.active();
      if (this.path.length === 0 && own && hover.kind === 'edge') return 'copy';
      if (this.path.length === 0 && own && (hover.kind === 'point' || hover.kind === 'inner')) return 'not-allowed';
      return 'crosshair';
    }
    if (tool === 'add') return hover?.kind === 'edge' ? 'copy' : 'default';
    if (tool === 'note' || tool === 'notch' || tool === 'symbol' || tool === 'allowance') return 'crosshair';
    if (hover?.kind === 'point' || hover?.kind === 'inner' || hover?.kind === 'handle' || hover?.kind === 'edge') return 'pointer';
    return tool === 'direct' || tool === 'remove' || tool === 'convert' || tool === 'bend' ? 'default' : 'crosshair';
  }

  private move(q: P, x: number, y: number): void {
    if (!this.drag && this.drafts.move(q)) return;
    if (!this.drag && this.more.move(q)) return;
    if (!this.drag && this.art.active()) {
      this.canvas.style.cursor = this.art.move(q, { shiftKey: this.shift }) ? 'grabbing' : this.app.ui.tool === 'texture' ? 'grab' : 'default';
      return;
    }
    const app = this.app;
    const drag = this.drag;
    if (!drag && app.ui.tool === 'trim') {
      this.trims.move(q);
      this.canvas.style.cursor = this.trims.cursor();
      return;
    }
    if (!drag && app.ui.tool === 'detail') {
      this.details.move(q);
      this.canvas.style.cursor = this.details.cursor();
      return;
    }
    if (!drag) {
      const tool = app.ui.tool;
      const hover = tool === 'rectangle' || tool === 'ellipse' || tool === 'hand' ? null : this.hit(q, tool !== 'select');
      const changed = JSON.stringify(hover) !== JSON.stringify(this.hover);
      this.hover = hover;
      this.canvas.style.cursor = this.cursor(hover);
      if (changed || this.path.length > 0 || app.ui.sewFrom) this.draw();
      return;
    }
    const far = (from: P) => dist(from, q) * this.scale;
    switch (drag.kind) {
      case 'pan':
        this.centre = [this.centre[0] - (x - drag.x) / this.scale, this.centre[1] + (y - drag.y) / this.scale];
        drag.x = x;
        drag.y = y;
        this.draw();
        return;
      case 'box':
        drag.to = this.shift ? [drag.from[0] + Math.sign(q[0] - drag.from[0] || 1) * Math.max(Math.abs(q[0] - drag.from[0]), Math.abs(q[1] - drag.from[1])), drag.from[1] + Math.sign(q[1] - drag.from[1] || 1) * Math.max(Math.abs(q[0] - drag.from[0]), Math.abs(q[1] - drag.from[1]))] : q;
        this.draw();
        return;
      case 'stretch': {
        const line = this.edgeLine(drag);
        if (line) drag.to = nearestOnPolyline(q, line).at;
        this.draw();
        return;
      }
      case 'seam': {
        const line = this.edgeLine(drag);
        if (!line || (!drag.moved && far(drag.from) < 4)) return;
        drag.moved = true;
        moveGrip(app, drag.grip, this.onEdge(drag, nearestOnPolyline(q, line).at), SEW_REACH / this.scale, drag.gesture);
        return;
      }
      case 'marquee':
        drag.to = q;
        this.draw();
        return;
      case 'pen': {
        // Dragging from a new anchor pulls its two handles, equal and opposite.
        const a = this.path[drag.index]!;
        const to = this.shift ? constrain(a.p, q) : q;
        if (far(a.p) < 3) return;
        a.out = to;
        if (!this.alt) a.in = [2 * a.p[0] - to[0], 2 * a.p[1] - to[1]];
        this.draw();
        return;
      }
      case 'pattern': {
        const [dx, dy] = [q[0] - drag.last[0], q[1] - drag.last[1]];
        if (!drag.moved && Math.hypot(dx, dy) * this.scale < 3) return;
        drag.moved = true;
        drag.last = q;
        {
          const chosen = app.ui.selection;
          const all = chosen?.kind === 'pattern' && (chosen.id === drag.id || app.ui.also.includes(drag.id)) ? [chosen.id, ...app.ui.also] : [drag.id];
          // The smart guide lines the corners of what is moved up with the points of the others,
          // from where the pointer alone would have taken them.
          drag.free = [drag.free[0] + dx, drag.free[1] + dy];
          const [sx, sy] = this.look.moveSnap(all, drag.free[0] - drag.applied[0], drag.free[1] - drag.applied[1]);
          drag.applied = [drag.applied[0] + sx, drag.applied[1] + sy];
          if (sx !== 0 || sy !== 0) for (const pattern of all) app.run('pattern.move', { pattern, dx: sx, dy: sy, gesture: drag.gesture }, true);
        }
        return;
      }
      case 'line': {
        const p = this.pattern(drag.pattern);
        if (!p || (!drag.moved && far(drag.last) < 3)) return;
        drag.moved = true;
        const [a, b] = [fromTable(p, drag.last), fromTable(p, q)];
        app.run('line.move', { line: drag.id, dx: b[0] - a[0], dy: b[1] - a[1], gesture: drag.gesture }, true);
        drag.last = q;
        return;
      }
      case 'note': {
        const p = this.pattern(drag.pattern);
        if (!p || (!drag.moved && far(drag.last) < 2)) return;
        drag.moved = true;
        const [a, b] = [fromTable(p, drag.last), fromTable(p, q)];
        app.run('note.move', { note: drag.id, dx: b[0] - a[0], dy: b[1] - a[1], gesture: drag.gesture }, true);
        drag.last = q;
        return;
      }
      case 'notch': {
        const p = this.pattern(drag.pattern);
        const n = p?.cutting?.notches.find((x) => x.id === drag.id);
        const line = n && this.edgeLine({ pattern: drag.pattern, point: n.point });
        if (!line) return;
        const near = nearestOnPolyline(q, line);
        app.run('notch.update', { notch: drag.id, at: near.at }, true);
        return;
      }
      case 'turn': {
        const p = this.pattern(drag.id);
        if (!p) return;
        const now = Math.atan2(q[1] - p.position[1], q[0] - p.position[0]);
        const angle = drag.angle + ((now - drag.start) * 180) / Math.PI;
        app.run('pattern.rotate', { pattern: drag.id, angle: this.shift ? Math.round(angle / 15) * 15 : angle, gesture: drag.gesture }, true);
        return;
      }
      case 'scale':
        this.scaleTo(drag, q);
        return;
      case 'nodes':
        if (!drag.moved && far(drag.from) < 3) return;
        this.moveChosen(drag, this.shift ? constrain(drag.from, q) : q);
        return;
      case 'handle': {
        const found = this.anchor(drag.pattern, drag.point, drag.k);
        if (!found) return;
        const local = fromTable(found.p, q);
        this.apply(drag.pattern, dragHandle(found.edges, found.anchor, drag.side, this.shift ? constrain(found.anchor.p, local) : local, drag.alone || this.alt), drag.gesture);
        return;
      }
      case 'pull': {
        if (!drag.moved && far(drag.from) < 3) return;
        drag.moved = true;
        const found = this.anchor(drag.pattern, drag.point, drag.k);
        if (!found) return;
        const { p } = found.anchor;
        const local = fromTable(found.p, q);
        const out = this.shift ? constrain(p, local) : local;
        this.apply(drag.pattern, setHandles(found.edges, found.anchor, { out, in: [2 * p[0] - out[0], 2 * p[1] - out[1]] }), drag.gesture);
        return;
      }
      case 'bend': {
        if (!drag.moved && far(drag.from) < 3) return;
        drag.moved = true;
        const p = this.pattern(drag.pattern);
        const edge = p && this.pathOf(p, drag.point)?.nodes.find((e) => e.point === drag.point);
        if (!p || !edge) return;
        const [a, b] = [fromTable(p, drag.last), fromTable(p, q)];
        drag.last = q;
        this.apply(drag.pattern, [{ point: drag.point, controls: bend(edge, drag.place, [b[0] - a[0], b[1] - a[1]]) }], drag.gesture);
      }
    }
  }

  private moveChosen(drag: { last: P; gesture: string; moved: boolean }, q: P): void {
    drag.moved = true;
    const byPattern = new Map<number, { points: number[]; inner: [number, number][] }>();
    for (const key of this.chosen) {
      const [pattern, point, k] = key.split(':').map(Number) as [number, number, number];
      const entry = byPattern.get(pattern) ?? { points: [], inner: [] };
      if (k === 0) entry.points.push(point);
      else entry.inner.push([point, k]);
      byPattern.set(pattern, entry);
    }
    for (const [id, { points, inner }] of byPattern) {
      const p = this.pattern(id);
      if (!p) continue;
      const [a, b] = [fromTable(p, drag.last), fromTable(p, q)];
      const d: P = [b[0] - a[0], b[1] - a[1]];
      if (points.length > 0) this.app.run('points.move', { pattern: id, points, dx: d[0], dy: d[1], gesture: drag.gesture }, true);
      for (const [point, k] of inner) {
        // An edge whose two ends are moving has already taken its curve points along.
        const nodes = this.pathOf(p, point)?.nodes ?? [];
        const i = nodes.findIndex((x) => x.point === point);
        if (points.includes(point) && points.includes(nodes[(i + 1) % nodes.length]?.point ?? -1)) continue;
        const found = this.anchor(id, point, k);
        if (found) this.apply(id, moveInner(found.edges, found.anchor, d), drag.gesture);
      }
    }
    drag.last = q;
  }

  /** Scales the piece so that the grip follows the pointer and the opposite side stays. */
  private scaleTo(drag: { id: number; grip: P; last: P; gesture: string }, q: P): void {
    const p = this.pattern(drag.id);
    const flat = this.app.state.shapes.find((x) => x.pattern === drag.id)?.edges.flatMap(pairs) ?? [];
    if (!p || flat.length === 0) return;
    const range = (i: 0 | 1) => [Math.min(...flat.map((v) => v[i])), Math.max(...flat.map((v) => v[i]))] as const;
    const [[x0, x1], [y0, y1]] = [range(0), range(1)];
    const fixed: P = [drag.grip[0] > 0 ? x0 : x1, drag.grip[1] > 0 ? y0 : y1];
    const [from, to] = [fromTable(p, drag.last), fromTable(p, q)];
    const factor = (i: 0 | 1, size: number) => (drag.grip[i] === 0 ? 1 : Math.max(0.2, Math.min(5, (size + (to[i] - from[i]) * drag.grip[i]) / size)));
    let [fx, fy] = [factor(0, x1 - x0), factor(1, y1 - y0)];
    if (this.shift && drag.grip[0] !== 0 && drag.grip[1] !== 0) fx = fy = Math.abs(fx - 1) > Math.abs(fy - 1) ? fx : fy;
    if ((x1 - x0) * fx < 10 || (y1 - y0) * fy < 10) return;
    const before = toTable(p, fixed);
    const after = toTable(p, [fixed[0] * fx, fixed[1] * fy]);
    this.app.run('pattern.scale', { pattern: drag.id, fx, fy, gesture: drag.gesture }, true);
    this.app.run('pattern.move', { pattern: drag.id, dx: before[0] - after[0], dy: before[1] - after[1], gesture: drag.gesture }, true);
    drag.last = q;
  }

  private up(): void {
    this.more.up();
    this.art.up();
    if (this.drafts.up()) return;
    const drag = this.drag;
    this.drag = null;
    if (!drag && this.app.ui.tool === 'trim') return this.trims.up();
    if (!drag && this.app.ui.tool === 'detail') return this.details.up();
    if (drag?.kind === 'pattern' && drag.moved) this.onDropped(drag.id);
    if (drag?.kind === 'box') {
      const [w, h] = [Math.abs(drag.to[0] - drag.from[0]), Math.abs(drag.to[1] - drag.from[1])];
      const on = this.pathOn === null ? undefined : this.pattern(this.pathOn);
      if (on && w >= 2 && h >= 2) {
        const [x, y] = fromTable(on, [(drag.from[0] + drag.to[0]) / 2, (drag.from[1] + drag.to[1]) / 2]);
        const made = this.app.run<{ line: number }>(this.app.ui.tool === 'ellipse' ? 'line.add-ellipse' : 'line.add-rectangle', { pattern: on.id, width: w, height: h, x, y, angle: -(((on.rotation + 180) % 360) - 180) });
        if (made) this.app.setUi({ selection: { kind: 'line', pattern: on.id, id: made.line }, tool: 'select' });
      } else if (w >= 10 && h >= 10) {
        const command = this.app.ui.tool === 'ellipse' ? 'pattern.add-ellipse' : 'pattern.add-rectangle';
        const made = this.app.run<{ pattern: number }>(command, { width: w, height: h, x: (drag.from[0] + drag.to[0]) / 2, y: (drag.from[1] + drag.to[1]) / 2 });
        if (made) this.app.setUi({ selection: { kind: 'pattern', id: made.pattern }, tool: 'select' });
      } else if (w + h > 0) {
        this.app.say(t('table.tooSmall'));
      }
    } else if (drag?.kind === 'stretch') {
      const picked = stretchOf(this.app.state.garment, this.onEdge(drag, drag.from), this.onEdge(drag, drag.to), SEW_REACH / this.scale, this.ctrl);
      sewAt(this.app, picked, { shift: this.shift, alt: this.alt });
    } else if (drag?.kind === 'seam' && !drag.moved) {
      pickSeam(this.app, drag.grip.seam, this.shift);
    } else if (drag?.kind === 'marquee') {
      const [x0, x1] = [Math.min(drag.from[0], drag.to[0]), Math.max(drag.from[0], drag.to[0])];
      const [y0, y1] = [Math.min(drag.from[1], drag.to[1]), Math.max(drag.from[1], drag.to[1])];
      for (const p of this.app.state.garment.patterns) {
        for (const a of this.free(p).flatMap((x) => anchorsOf(x.nodes))) {
          const at = toTable(p, a.p);
          if (at[0] >= x0 && at[0] <= x1 && at[1] >= y0 && at[1] <= y1) this.chosen.add(`${p.id}:${a.point}:${a.k}`);
        }
      }
    } else if (drag?.kind === 'pull' && !drag.moved) {
      // A click on a smooth anchor takes its handles away and leaves a corner.
      const found = this.anchor(drag.pattern, drag.point, drag.k);
      if (found) {
        const { p, in: into, out } = found.anchor;
        this.apply(drag.pattern, setHandles(found.edges, found.anchor, { ...(into ? { in: p } : {}), ...(out ? { out: p } : {}) }));
      }
    }
    this.draw();
  }
}
