// What the pattern table draws and does for production: the sizes nested round each graded piece and
// the tool that moves their corners, the tapes of the measures and the tool that lays them.

import type { App } from './app';
import type { PatternData } from './engine';
import { dist, type P } from './nodes';
import { gradedChoice, nest, pomTable, production } from './production';
import { t } from './strings';
import type { TableShown } from './desk';
import { pieceColor } from './table-look';
import { fromTable, insidePolygon, nearestOnPolyline, toTable } from './view2d';

/** What these tools need of the table. */
export interface Table {
  scale: number;
  ink: string;
  paper: string;
  toScreen(q: P): P;
  draw(): void;
  look: { shows(what: TableShown): boolean };
}

interface Place {
  pattern: number;
  /** The edge it is on, by its start point, and the share of its length; or nothing and the place itself. */
  point: number;
  at: P;
  where: P;
}

const pairs = (flat: number[]): P[] => Array.from({ length: flat.length / 2 }, (_, i) => [flat[2 * i]!, flat[2 * i + 1]!]);

export class TableTools {
  private drag: { kind: 'grade'; pattern: number; points: number[]; last: P; gesture: string } | { kind: 'place'; pom: number; run: number; index: number; gesture: string } | null = null;
  /** The tape being laid, and where the pointer is. */
  private tape: Place[] = [];
  private pointer: P = [0, 0];
  /** Which way the arrows move points: the axes, along the edge, or square to it. */
  private arrows: 'axes' | 'along' | 'across' = 'axes';

  constructor(
    private app: App,
    private table: Table,
  ) {}

  private pattern(id: number): PatternData | undefined {
    return this.app.state.garment.patterns.find((p) => p.id === id);
  }

  private edges(p: PatternData): { point: number; line: P[] }[] {
    const shape = this.app.state.shapes.find((s) => s.pattern === p.id);
    const outline = (shape?.edges ?? []).map((flat, i) => ({ point: p.points[i]!.id, line: pairs(flat) }));
    const inside = (shape?.inner ?? []).flatMap((l) => {
      const own = p.inner?.find((x) => x.id === l.line);
      return l.edges.map((flat, i) => ({ point: own?.points[i]?.id ?? 0, line: pairs(flat) }));
    });
    return [...outline, ...inside].filter((e) => e.point !== 0 && e.line.length > 1);
  }

  /** The place of a piece under the pointer: on an edge when one is near, unless `edge` says it must be. */
  private place(q: P, edge: boolean): Place | null {
    const reach = 9 / this.table.scale;
    let best: Place | null = null;
    let far = reach;
    const patterns = [...this.app.state.garment.patterns].reverse();
    for (const p of patterns) {
      const local = fromTable(p, q);
      for (const e of this.edges(p)) {
        const n = nearestOnPolyline(local, e.line);
        if (n.distance >= far) continue;
        // Near a corner it is the corner.
        const length = e.line.reduce((sum, v, i) => (i === 0 ? 0 : sum + dist(e.line[i - 1]!, v)), 0);
        const at = n.at * length < reach ? 0 : (1 - n.at) * length < reach ? 1 : n.at;
        far = n.distance;
        best = { pattern: p.id, point: e.point, at: [at, 0], where: toTable(p, at === 0 ? e.line[0]! : at === 1 ? e.line.at(-1)! : n.where) };
      }
    }
    if (best || edge) return best;
    const p = patterns.find((x) => insidePolygon(fromTable(x, q), pairs((this.app.state.shapes.find((s) => s.pattern === x.id)?.edges ?? []).flatMap((e) => e.slice(0, -2)))));
    return p ? { pattern: p.id, point: 0, at: fromTable(p, q), where: q } : null;
  }

  // ---- drawing ------------------------------------------------------------------------------

  draw(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { app, table } = this;
    ctx.save();
    ctx.strokeStyle = table.ink;
    ctx.fillStyle = table.ink;
    ctx.font = '400 11px Inter, system-ui, sans-serif';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    // Each can be hidden from how the table is shown (table-look.ts).
    if (production(app).graded?.length && table.look.shows('sizes')) this.drawSizes(ctx, path);
    if ((app.ui.tool === 'measure' || app.ui.bench === 'measures') && table.look.shows('measures')) this.drawTapes(ctx, path);
    ctx.restore();
  }

  private drawSizes(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void): void {
    const { app, table } = this;
    const choice = gradedChoice(app);
    for (const g of nest(app).pieces) {
      const p = this.pattern(g.pattern);
      const group = production(app).sizeGroups?.find((x) => x.id === g.group);
      if (!p || !group) continue;
      for (const [k, s] of g.sizes.entries()) {
        if (!s.shown || s.base) continue;
        const edited = s.size === group.edited;
        path(pairs(s.outline).map((q) => toTable(p, q)), true);
        ctx.strokeStyle = table.look.shows('size_colors') ? pieceColor(k + 1) : table.ink;
        ctx.globalAlpha = edited ? 1 : 0.6;
        ctx.lineWidth = edited ? 1.75 : 1;
        ctx.setLineDash(edited ? [] : [6, 3]);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.globalAlpha = 1;
      }
      // Each size is named once, where its lines are furthest apart: at the corner that moves most.
      const base = g.sizes.find((s) => s.base);
      if (!base) continue;
      const corners = g.sizes.map((s) => pairs(s.corners));
      const own = pairs(base.corners);
      const spread = own.map((c, i) => Math.max(...corners.map((list) => dist(list[i]!, c))));
      const at = spread.indexOf(Math.max(...spread));
      ctx.strokeStyle = table.ink;
      if (app.ui.tool === 'grade' || app.ui.bench === 'sizes') {
        for (const s of table.look.shows('size_names') ? g.sizes : []) {
          if (!s.shown) continue;
          const [x, y] = table.toScreen(toTable(p, pairs(s.corners)[at]!));
          ctx.fillText(s.name, x, y - 9);
        }
        // Corners with a rule of their own have a ring; those being graded are full.
        p.points.forEach((point, i) => {
          const ruled = production(app).graded?.find((x) => x.pattern === p.id)?.rules.some((r) => r.point === point.id);
          const chosen = choice?.graded.pattern === p.id && choice.points.includes(point.id);
          const [x, y] = table.toScreen(toTable(p, own[i]!));
          ctx.beginPath();
          ctx.arc(x, y, ruled ? 5 : 2.5, 0, Math.PI * 2);
          ctx.lineWidth = 1.5;
          if (chosen) ctx.fill();
          ctx.stroke();
        });
      }
    }
  }

  private drawTapes(ctx: CanvasRenderingContext2D, path: (line: P[]) => void): void {
    const { app, table } = this;
    const list = pomTable(app);
    for (const row of list.rows) {
      const pom = production(app).measures?.find((m) => m.id === row.id);
      const chosen = app.ui.pom === row.id;
      let last: P | null = null;
      for (const l of row.lines) {
        const p = this.pattern(l.pattern);
        if (!p) continue;
        const line = pairs(l.line).map((q) => toTable(p, q));
        // From one piece to another the tape is not measured: it is dotted.
        if (last && dist(last, line[0]!) * table.scale > 3) {
          path([last, line[0]!]);
          ctx.setLineDash([1, 4]);
          ctx.lineWidth = 1;
          ctx.stroke();
        }
        ctx.setLineDash([10, 3]);
        path(line);
        ctx.lineWidth = chosen ? 3 : 1.5;
        ctx.stroke();
        ctx.setLineDash([]);
        last = line.at(-1)!;
      }
      for (const place of row.places) {
        const p = this.pattern(place.pattern);
        if (!p) continue;
        const [x, y] = table.toScreen(toTable(p, place.at));
        ctx.beginPath();
        ctx.moveTo(x - 4, y - 4);
        ctx.lineTo(x + 4, y + 4);
        ctx.moveTo(x - 4, y + 4);
        ctx.lineTo(x + 4, y - 4);
        ctx.lineWidth = 1.5;
        ctx.stroke();
      }
      const first = row.lines[0];
      const p = first && this.pattern(first.pattern);
      if (!p || !first || !pom) continue;
      const line = pairs(first.line);
      const middle = line.length > 2 ? line[Math.floor(line.length / 2)]! : ([(line[0]![0] + line[1]![0]) / 2, (line[0]![1] + line[1]![1]) / 2] as P);
      const [x, y] = table.toScreen(toTable(p, middle));
      const text = `${pom.name}  ${row.x !== undefined ? `${row.x.toFixed(0)} × ${(row.y ?? 0).toFixed(0)}` : (row.values[0] ?? 0).toFixed(0)}`;
      const width = ctx.measureText(text).width;
      ctx.fillStyle = table.paper;
      ctx.globalAlpha = 0.85;
      ctx.fillRect(x - width / 2 - 3, y - 18, width + 6, 14);
      ctx.globalAlpha = 1;
      ctx.fillStyle = table.ink;
      ctx.fillText(text, x, y - 11);
    }
    if (this.tape.length > 0) {
      const mode = app.ui.measureMode;
      if (mode === 'edges') {
        for (const place of this.tape) {
          const p = this.pattern(place.pattern);
          const edge = p && this.edges(p).find((e) => e.point === place.point);
          if (!p || !edge) continue;
          path(edge.line.map((q) => toTable(p, q)));
          ctx.lineWidth = 5;
          ctx.stroke();
        }
        return;
      }
      path([...this.tape.map((x) => x.where), this.pointer]);
      ctx.setLineDash([10, 3]);
      ctx.lineWidth = 1.5;
      ctx.stroke();
      ctx.setLineDash([]);
    }
  }

  // ---- gestures -----------------------------------------------------------------------------

  /** Whether the pointer is this class's while the tool in hand is one of its own. */
  private mine(): boolean {
    return this.app.ui.tool === 'grade' || this.app.ui.tool === 'measure';
  }

  down(q: P, e: PointerEvent): boolean {
    if (!this.mine()) return false;
    this.pointer = q;
    if (this.app.ui.tool === 'grade') this.gradeDown(q, e.shiftKey);
    else this.measureDown(q, e.shiftKey);
    this.table.draw();
    return true;
  }

  private gradeDown(q: P, more: boolean): void {
    const { app } = this;
    const reach = 10 / this.table.scale;
    let found: { pattern: number; point: number; d: number } | null = null;
    for (const g of nest(app).pieces) {
      const p = this.pattern(g.pattern);
      const group = production(app).sizeGroups?.find((x) => x.id === g.group);
      if (!p) continue;
      for (const s of g.sizes.filter((x) => x.base || x.size === group?.edited)) {
        pairs(s.corners).forEach((c, i) => {
          const d = dist(toTable(p, c), q);
          if (d < reach && (!found || d < found.d)) found = { pattern: p.id, point: p.points[i]!.id, d };
        });
      }
    }
    const hit = found as { pattern: number; point: number; d: number } | null;
    if (!hit) {
      const place = this.place(q, false);
      if (!place) {
        app.select(null);
        return;
      }
      if (!production(app).graded?.some((g) => g.pattern === place.pattern)) {
        app.select({ kind: 'pattern', id: place.pattern });
        app.say(t('sizes.none'), true);
        return;
      }
      app.select(place.point !== 0 && this.pattern(place.pattern)?.points.some((x) => x.id === place.point) ? { kind: 'edge', pattern: place.pattern, point: place.point } : { kind: 'pattern', id: place.pattern });
      return;
    }
    const before = gradedChoice(app);
    if (more && before?.graded.pattern === hit.pattern) {
      app.setUi({ alsoPoints: app.ui.alsoPoints.includes(hit.point) ? app.ui.alsoPoints.filter((x) => x !== hit.point) : [...app.ui.alsoPoints, hit.point] });
    } else if (!before?.points.includes(hit.point)) {
      app.select({ kind: 'point', pattern: hit.pattern, point: hit.point });
    }
    const points = gradedChoice(app)?.points ?? [];
    this.drag = { kind: 'grade', pattern: hit.pattern, points, last: q, gesture: app.gesture() };
  }

  private measureDown(q: P, more: boolean): void {
    const { app } = this;
    const mode = app.ui.measureMode;
    const reach = 10 / this.table.scale;
    if (mode === 'move' || mode === 'add') {
      let best: { pom: number; run: number; index: number; d: number } | null = null;
      for (const row of pomTable(app).rows) {
        row.places.forEach((place, i) => {
          const p = this.pattern(place.pattern);
          if (!p) return;
          const here = toTable(p, place.at);
          const next = row.places[i + 1];
          const d = mode === 'move' ? dist(here, q) : place.joined && next ? nearestOnPolyline(q, [here, toTable(p, next.at)]).distance : Infinity;
          if (d < reach && (!best || d < best.d)) best = { pom: row.id, run: place.run, index: place.index, d };
        });
      }
      const hit = best as { pom: number; run: number; index: number; d: number } | null;
      if (!hit) return;
      app.setUi({ pom: hit.pom });
      if (mode === 'move') {
        this.drag = { kind: 'place', pom: hit.pom, run: hit.run, index: hit.index, gesture: app.gesture() };
        return;
      }
      const row = pomTable(app).rows.find((r) => r.id === hit.pom);
      const p = this.pattern(row?.places.find((x) => x.run === hit.run && x.index === hit.index)?.pattern ?? 0);
      if (p) app.run('pom.add-point', { pom: hit.pom, run: hit.run, index: hit.index, x: fromTable(p, q)[0], y: fromTable(p, q)[1] });
      return;
    }
    const place = this.place(q, mode !== 'point');
    if (!place) return;
    if (mode === 'edges') {
      const same = this.tape.findIndex((x) => x.pattern === place.pattern && x.point === place.point);
      if (same >= 0) this.tape.splice(same, 1);
      else this.tape.push(place);
      if (!more && this.tape.length === 1) return;
      return;
    }
    const last = this.tape.at(-1);
    if (last && dist(last.where, place.where) * this.table.scale < 4) {
      this.finish();
      return;
    }
    this.tape.push(place);
  }

  /** Ends the tape being laid. Returns whether there was one. */
  finish(): boolean {
    const { app } = this;
    if (app.ui.tool !== 'measure' || this.tape.length === 0) return false;
    const list = this.tape;
    this.tape = [];
    const patterns = list.map((x) => x.pattern);
    const points = list.map((x) => x.point);
    const folder = app.ui.pomFolder ? { folder: app.ui.pomFolder } : {};
    const made =
      app.ui.measureMode === 'edges'
        ? app.run<{ pom: number }>('pom.trace', { patterns, points, ...folder })
        : list.length > 1
          ? app.run<{ pom: number }>('pom.add', { patterns, points, at: list.map((x) => x.at), taken: app.ui.measureMode === 'along' ? 'along' : 'straight', ...folder })
          : null;
    if (made) app.setUi({ pom: made.pom });
    this.table.draw();
    return true;
  }

  move(q: P): boolean {
    if (!this.mine()) return false;
    const { app, drag } = this;
    this.pointer = q;
    if (drag?.kind === 'grade') {
      const p = this.pattern(drag.pattern);
      if (!p) return true;
      const [a, b] = [fromTable(p, drag.last), fromTable(p, q)];
      const by = { dx: b[0] - a[0], dy: b[1] - a[1] };
      if (Math.hypot(by.dx, by.dy) * this.table.scale < 2) return true;
      const group = gradedChoice(app)?.group;
      if (group && group.edited === group.base) {
        app.say(t('sizes.pickEdited'), true);
        this.drag = null;
        return true;
      }
      drag.last = q;
      app.run('grade.move', { pattern: drag.pattern, points: drag.points, ...by, keep_steps: app.ui.keepSteps, gesture: drag.gesture }, true);
    } else if (drag?.kind === 'place') {
      const place = this.place(q, production(app).measures?.find((m) => m.id === drag.pom)?.taken === 'along');
      if (place) app.run('pom.set-point', { pom: drag.pom, run: drag.run, index: drag.index, pattern: place.pattern, ...(place.point ? { point: place.point } : {}), x: place.at[0], y: place.at[1], gesture: drag.gesture }, true);
    } else if (this.tape.length > 0) {
      this.table.draw();
    }
    return true;
  }

  up(): void {
    this.drag = null;
  }

  /** Abandons the tape being laid, or takes back its last place. Returns whether there was one. */
  cancel(onlyLast = false): boolean {
    if (this.tape.length === 0) return false;
    if (onlyLast) this.tape.pop();
    else this.tape = [];
    this.table.draw();
    return true;
  }

  /** The arrows move the chosen points of the size being edited; Ctrl changes the way they point. */
  key(e: KeyboardEvent): boolean {
    const { app } = this;
    if (app.ui.tool !== 'grade') return false;
    if (e.key === 'Control') {
      this.arrows = this.arrows === 'axes' ? 'along' : this.arrows === 'along' ? 'across' : 'axes';
      app.say(t(`sizes.arrows.${this.arrows}`));
      return true;
    }
    const ways: Record<string, P> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };
    const way = ways[e.key];
    const choice = gradedChoice(app);
    if (!way || !choice || choice.points.length === 0) return false;
    e.preventDefault();
    const p = this.pattern(choice.graded.pattern);
    const step = app.ui.gradeStep;
    let by: P = [way[0] * step, way[1] * step];
    if (p && this.arrows !== 'axes') {
      // Along the edge that leaves the first chosen corner, or square to it.
      const i = p.points.findIndex((x) => x.id === choice.points[0]);
      const line = this.edges(p)[i]?.line ?? [[0, 0], [1, 0]];
      const d: P = [line[1]![0] - line[0]![0], line[1]![1] - line[0]![1]];
      const length = Math.hypot(d[0], d[1]) || 1;
      const u: P = this.arrows === 'along' ? [d[0] / length, d[1] / length] : [d[1] / length, -d[0] / length];
      const sign = way[0] + way[1];
      by = [u[0] * sign * step, u[1] * sign * step];
    }
    app.run('grade.move', { pattern: choice.graded.pattern, points: choice.points, dx: by[0], dy: by[1], keep_steps: app.ui.keepSteps });
    return true;
  }
}
