// Drafts on the pattern table: lines and shapes that belong to no piece, drawn with the pen, the
// rectangle and the ellipse while drafting is on; picked, moved and changed like the lines of a piece;
// and traced into pieces. Their card says what can be done with the one picked.

import type { App } from './app';
import { button, field, numberField, textField, toggle } from './controls';
import { design, type DraftData, designOf, setDesign } from './design';
import { h, isTyping, setChildren } from './dom';
import { modal } from './panels/palette';
import { t } from './strings';

type P = [number, number];

/** What the table lends the drafts: where things are on the screen, and drawing again. */
export interface DraftView {
  scale: number;
  toScreen(q: P): P;
  draw(): void;
}

const dist = (a: P, b: P) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** The way of an edge of a draft, from a point to the next: straight, through points, or a Bézier. */
function edgeOf(from: DraftData['points'][number], to: P): P[] {
  const c = from.curve ?? [];
  if (from.bezier && c.length === 2) {
    const out: P[] = [];
    for (let k = 0; k <= 24; k++) {
      const t = k / 24;
      const s = 1 - t;
      const at = (i: 0 | 1) => from.p[i] * s * s * s + c[0]![i] * 3 * s * s * t + c[1]![i] * 3 * s * t * t + to[i] * t * t * t;
      out.push([at(0), at(1)]);
    }
    return out;
  }
  return [from.p, ...c, to];
}

/** Every edge of a draft, by the point it starts at. */
function edges(d: DraftData): { point: number; line: P[] }[] {
  const n = d.points.length;
  const count = d.closed ? n : n - 1;
  return Array.from({ length: Math.max(count, 0) }, (_, i) => ({ point: d.points[i]!.id, line: edgeOf(d.points[i]!, d.points[(i + 1) % n]!.p) }));
}

function nearestOn(q: P, line: P[]): { far: number; at: number } {
  let best = { far: Infinity, at: 0 };
  let total = 0;
  const lengths: number[] = [0];
  for (let i = 1; i < line.length; i++) lengths.push((total += dist(line[i - 1]!, line[i]!)));
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1]!, line[i]!];
    const l2 = (b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2 || 1;
    const u = Math.max(0, Math.min(1, ((q[0] - a[0]) * (b[0] - a[0]) + (q[1] - a[1]) * (b[1] - a[1])) / l2));
    const far = Math.hypot(q[0] - a[0] - u * (b[0] - a[0]), q[1] - a[1] - u * (b[1] - a[1]));
    if (far < best.far) best = { far, at: total > 0 ? (lengths[i - 1]! + u * dist(a, b)) / total : 0 };
  }
  return best;
}

/** Puts the pen, the rectangle or the ellipse in hand, drawing drafts. */
export function startDrafting(app: App, tool: 'pen' | 'rectangle' | 'ellipse'): void {
  design.drafting = true;
  app.setUi({ tool, inside: false, layout: app.ui.layout === 'room' ? 'both' : app.ui.layout });
}

/** A point of the drawing in progress: where it is, and its outgoing handle when it was dragged. */
interface Placed {
  p: P;
  out: P;
}

export class DraftTable {
  /** The drafts' card over the table. */
  readonly node: HTMLElement;
  private drawing: Placed[] = [];
  private pointer: P | null = null;
  private drag:
    | { kind: 'pen'; index: number }
    | { kind: 'box'; from: P; to: P }
    | { kind: 'point'; point: number; gesture: string }
    | { kind: 'draft'; draft: number; last: P; gesture: string }
    | null = null;

  constructor(
    private app: App,
    private view: DraftView,
  ) {
    this.node = h('div', { class: 'ov drafts-card', role: 'region', hidden: true });
    app.subscribe((change) => {
      if (change === 'frame') return;
      const drafts = designOf(app).drafts;
      if (design.draft !== null && !drafts.some((d) => d.id === design.draft)) {
        design.draft = null;
        design.draftPoint = null;
      }
      this.render();
    });
    window.addEventListener('keydown', (e) => this.key(e), { capture: true });
  }

  private drafting(): boolean {
    const tool = this.app.ui.tool;
    return design.drafting && (tool === 'pen' || tool === 'rectangle' || tool === 'ellipse');
  }

  private reach(): number {
    return 8 / this.view.scale;
  }

  // ---- drawing --------------------------------------------------------------------------------

  draw(ctx: CanvasRenderingContext2D, path: (line: P[], close?: boolean) => void, ink: string): void {
    const drafts = designOf(this.app).drafts;
    ctx.strokeStyle = ink;
    ctx.fillStyle = ink;
    for (const d of drafts) {
      const picked = d.id === design.draft;
      ctx.lineWidth = picked ? 2.5 : 1.25;
      for (const e of edges(d)) {
        path(e.line);
        ctx.stroke();
      }
      // Its points: all of them on the one picked, the ends of the others.
      d.points.forEach((pt, i) => {
        if (!picked && (d.closed || (i > 0 && i < d.points.length - 1))) return;
        const [x, y] = this.view.toScreen(pt.p);
        const r = pt.id === design.draftPoint ? 4.5 : 3;
        ctx.fillRect(x - r, y - r, 2 * r, 2 * r);
      });
    }
    if (this.drag?.kind === 'box') {
      const [a, b] = [this.drag.from, this.drag.to];
      ctx.setLineDash([5, 4]);
      ctx.lineWidth = 1.5;
      if (this.app.ui.tool === 'ellipse') {
        const [sx, sy] = this.view.toScreen([(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]);
        ctx.beginPath();
        ctx.ellipse(sx, sy, (Math.abs(b[0] - a[0]) / 2) * this.view.scale, (Math.abs(b[1] - a[1]) / 2) * this.view.scale, 0, 0, Math.PI * 2);
      } else path([a, [b[0], a[1]], b, [a[0], b[1]]], true);
      ctx.stroke();
      ctx.setLineDash([]);
    }
    if (this.drawing.length > 0) {
      ctx.lineWidth = 1.5;
      const line = this.drawingLine();
      if (this.pointer) line.push(this.pointer);
      path(line);
      ctx.stroke();
      for (const q of this.drawing) {
        const [x, y] = this.view.toScreen(q.p);
        ctx.fillRect(x - 3, y - 3, 6, 6);
      }
      const last = this.drawing[this.drawing.length - 1]!.p;
      if (this.pointer && dist(this.pointer, last) > 0) {
        // The length of the stretch being drawn.
        const [x, y] = this.view.toScreen(this.pointer);
        ctx.textAlign = 'left';
        ctx.fillText(this.length(dist(this.pointer, last)), x + 10, y - 10);
      }
    }
  }

  private length(mm: number): string {
    const unit = this.app.state.garment.unit;
    const k = unit === 'cm' ? 10 : unit === 'in' ? 25.4 : 1;
    return `${(mm / k).toFixed(unit === 'mm' ? 0 : 1)} ${unit}`;
  }

  private drawingLine(): P[] {
    const out: P[] = [];
    this.drawing.forEach((q, i) => {
      const next = this.drawing[i + 1];
      if (!next) {
        out.push(q.p);
        return;
      }
      const curved = dist(q.out, q.p) > 0.5;
      if (!curved) out.push(q.p);
      else out.push(...edgeOf({ id: 0, p: q.p, curve: [q.out, next.p], bezier: true }, next.p).slice(0, -1));
    });
    return out;
  }

  /** Puts the drawing down as a draft. */
  private finish(closed: boolean): void {
    const placed = this.drawing;
    this.drawing = [];
    this.pointer = null;
    if (placed.length < 2) {
      this.view.draw();
      return;
    }
    const n = placed.length;
    const edgesCount = closed ? n : n - 1;
    const curved = placed.some((q, i) => i < edgesCount && dist(q.out, q.p) > 0.5);
    const handles: P[] = [];
    if (curved) {
      for (let i = 0; i < edgesCount; i++) {
        const [a, b] = [placed[i]!, placed[(i + 1) % n]!];
        handles.push(a.out, dist(a.out, a.p) > 0.5 ? b.p : b.p);
      }
    }
    const made = this.app.run<{ draft: number }>('draft.add', { points: placed.map((q) => q.p), ...(curved ? { handles } : {}), closed });
    if (made) setDesign(this.app, { draft: made.draft, draftPoint: null });
    this.view.draw();
  }

  // ---- picking --------------------------------------------------------------------------------

  private pointAt(q: P, ends = false, but: number | null = null): { draft: number; point: number } | null {
    let best: { far: number; draft: number; point: number } | null = null;
    for (const d of designOf(this.app).drafts) {
      d.points.forEach((pt, i) => {
        if (pt.id === but || (ends && (d.closed || (i > 0 && i < d.points.length - 1)))) return;
        const far = dist(pt.p, q);
        if (far <= this.reach() && (!best || far < best.far)) best = { far, draft: d.id, point: pt.id };
      });
    }
    return best;
  }

  private edgeAt(q: P): { draft: number; point: number; at: number } | null {
    let best: { far: number; draft: number; point: number; at: number } | null = null;
    for (const d of designOf(this.app).drafts) {
      for (const e of edges(d)) {
        const n = nearestOn(q, e.line);
        if (n.far <= this.reach() && (!best || n.far < best.far)) best = { far: n.far, draft: d.id, point: e.point, at: n.at };
      }
    }
    return best;
  }

  /** A press on the table: whether drafting took it. */
  down(q: P, e: PointerEvent): boolean {
    const app = this.app;
    const tool = app.ui.tool;
    if (design.draftAction === 'trace') {
      setDesign(app, { draftAction: null });
      app.run('draft.to-pattern', { x: q[0], y: q[1] });
      return true;
    }
    if (design.draftAction === 'reach') {
      const from = design.draftPoint;
      const edge = this.edgeAt(q);
      setDesign(app, { draftAction: null });
      if (edge && from !== null) app.run('draft.extend', { point: from, to: edge.draft });
      return true;
    }
    if (design.draftAction === 'join') {
      const from = design.draftPoint;
      const end = this.pointAt(q, true, from);
      setDesign(app, { draftAction: null });
      if (end && from !== null && end.point !== from) app.run('draft.join', { point: from, to: end.point });
      return true;
    }
    if (this.drafting() && tool === 'pen') {
      const placed = this.drawing;
      if (placed.length >= 3 && dist(placed[0]!.p, q) <= this.reach()) {
        this.finish(true);
        return true;
      }
      if (placed.length >= 2 && dist(placed[placed.length - 1]!.p, q) <= this.reach()) {
        this.finish(false);
        return true;
      }
      let p = q;
      const last = placed[placed.length - 1];
      if (last && e.shiftKey) {
        // At the reference angle: a step of 45 degrees.
        const angle = Math.round(Math.atan2(q[1] - last.p[1], q[0] - last.p[0]) / (Math.PI / 4)) * (Math.PI / 4);
        const long = dist(q, last.p);
        p = [last.p[0] + Math.cos(angle) * long, last.p[1] + Math.sin(angle) * long];
      }
      placed.push({ p, out: p });
      this.drag = { kind: 'pen', index: placed.length - 1 };
      this.view.draw();
      return true;
    }
    if (this.drafting()) {
      this.drag = { kind: 'box', from: q, to: q };
      return true;
    }
    if (tool !== 'select' && tool !== 'direct') return false;
    const point = this.pointAt(q);
    if (point) {
      setDesign(app, { draft: point.draft, draftPoint: point.point });
      app.select(null);
      this.drag = { kind: 'point', point: point.point, gesture: app.gesture() };
      return true;
    }
    const edge = this.edgeAt(q);
    if (edge) {
      setDesign(app, { draft: edge.draft, draftPoint: null });
      app.select(null);
      this.drag = { kind: 'draft', draft: edge.draft, last: q, gesture: app.gesture() };
      return true;
    }
    if (design.draft !== null) setDesign(app, { draft: null, draftPoint: null });
    return false;
  }

  /** The pointer moves: whether drafting took it. */
  move(q: P): boolean {
    const drag = this.drag;
    if (!drag) {
      if (this.drawing.length > 0) {
        this.pointer = q;
        this.view.draw();
      }
      return false;
    }
    if (drag.kind === 'pen') {
      const placed = this.drawing[drag.index];
      if (placed && dist(q, placed.p) > 2 / this.view.scale) placed.out = q;
    } else if (drag.kind === 'box') drag.to = q;
    else if (drag.kind === 'point') this.app.run('draft.move-point', { point: drag.point, x: q[0], y: q[1], gesture: drag.gesture }, true);
    else {
      const [dx, dy] = [q[0] - drag.last[0], q[1] - drag.last[1]];
      if (Math.hypot(dx, dy) > 0) this.app.run('draft.move', { draft: drag.draft, dx, dy, gesture: drag.gesture }, true);
      drag.last = q;
    }
    this.view.draw();
    return true;
  }

  /** The press ends: whether it was drafting's. */
  up(): boolean {
    const drag = this.drag;
    this.drag = null;
    if (!drag) return false;
    if (drag.kind === 'box') {
      const [a, b] = [drag.from, drag.to];
      const [w, hh] = [Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1])];
      const command = this.app.ui.tool === 'ellipse' ? 'draft.add-ellipse' : 'draft.add-rectangle';
      if (w >= 2 && hh >= 2) {
        const made = this.app.run<{ draft: number }>(command, { width: w, height: hh, x: (a[0] + b[0]) / 2, y: (a[1] + b[1]) / 2 });
        if (made) setDesign(this.app, { draft: made.draft, draftPoint: null });
      } else this.askSize(command, a);
    }
    this.view.draw();
    return true;
  }

  /** A click without a drag: the size is typed. */
  private askSize(command: string, at: P): void {
    let [w, hh] = [200, 100];
    const close = () => box.remove();
    const ok = () => {
      const made = this.app.run<{ draft: number }>(command, { width: w, height: hh, x: at[0] + w / 2, y: at[1] - hh / 2 });
      if (made) setDesign(this.app, { draft: made.draft, draftPoint: null });
      close();
    };
    const box = modal(
      'draft-size',
      t('drafts.size'),
      close,
      h('h2', { class: 'window-title' }, t('drafts.size')),
      h(
        'form',
        {
          class: 'form',
          onsubmit: (e: Event) => {
            e.preventDefault();
            ok();
          },
        },
        field(t('drafts.width'), numberField(w, { min: 1, max: 5000, unit: 'mm' }, (v) => (w = v))),
        field(t('drafts.height'), numberField(hh, { min: 1, max: 5000, unit: 'mm' }, (v) => (hh = v))),
        h('div', { class: 'row row-end' }, h('span', { class: 'spacer' }), button(t('common.cancel'), close), h('button', { class: 'btn btn-primary', type: 'submit' }, t('drafts.make'))),
      ),
    );
    document.body.appendChild(box);
    (box.querySelector('input') as HTMLInputElement | null)?.focus();
  }

  /** Keys while drafting: Enter ends the line, Escape lets it go, Delete takes the last point back. */
  private key(e: KeyboardEvent): void {
    if (isTyping(e)) return;
    let used = true;
    if (this.drawing.length > 0 && e.key === 'Enter') this.finish(false);
    else if (this.drawing.length > 0 && e.key === 'Escape') {
      this.drawing = [];
      this.pointer = null;
    } else if (this.drawing.length > 0 && (e.key === 'Backspace' || e.key === 'Delete')) this.drawing.pop();
    else if (design.draftAction !== null && e.key === 'Escape') setDesign(this.app, { draftAction: null });
    else if (design.draft !== null && this.app.ui.selection === null && (e.key === 'Backspace' || e.key === 'Delete')) {
      if (design.draftPoint !== null) this.app.run('draft.delete-point', { point: design.draftPoint });
      else this.app.run('draft.delete', { drafts: [design.draft] });
      setDesign(this.app, { draftPoint: null });
    } else used = false;
    if (used) {
      e.preventDefault();
      e.stopImmediatePropagation();
      this.view.draw();
    }
  }

  // ---- the card -------------------------------------------------------------------------------

  private render(): void {
    const app = this.app;
    const drafts = designOf(app).drafts;
    const picked = drafts.find((d) => d.id === design.draft);
    const s = app.ui.selection;
    const shown = design.drafting || picked !== undefined;
    this.node.hidden = !shown;
    if (!shown) return;
    const point = picked?.points.find((p) => p.id === design.draftPoint);
    const index = picked && point ? picked.points.indexOf(point) : -1;
    const end = picked !== undefined && !picked.closed && (index === 0 || index === picked.points.length - 1);
    let extend = 50;
    let square = 100;
    setChildren(
      this.node,
      h('div', { class: 'help-head' }, h('strong', null, t('drafts.title')), h('span', { class: 'muted' }, String(drafts.length))),
      field(t('drafts.mode'), toggle(design.drafting, (v) => setDesign(app, { drafting: v }), t('drafts.mode'))),
      design.drafting ? h('p', { class: 'muted' }, t('drafts.hint')) : null,
      design.draftAction ? h('p', null, t(`drafts.${design.draftAction}Hint`)) : null,
      s?.kind === 'pattern' ? h('div', { class: 'row' }, button(t('drafts.fromPattern'), () => app.run('draft.from-pattern', { pattern: s.id, lines: true }))) : null,
      picked
        ? h(
            'div',
            { class: 'drafts-picked' },
            field(t('drafts.name'), textField(picked.name, (name) => app.run('draft.rename', { draft: picked.id, name }))),
            h('div', { class: 'row' }, button(t('drafts.mirror'), () => app.run('draft.mirror', { draft: picked.id })), button(t('drafts.delete'), () => app.run('draft.delete', { drafts: [picked.id] }), { icon: 'trash' })),
            point
              ? h(
                  'div',
                  null,
                  h('div', { class: 'row' }, button(t('drafts.cut'), () => app.run('draft.cut', { point: point.id })), button(t('drafts.join'), () => setDesign(app, { draftAction: 'join' }), { disabled: !end }), button(t('drafts.deletePoint'), () => app.run('draft.delete-point', { point: point.id }))),
                  end
                    ? h(
                        'div',
                        { class: 'row' },
                        numberField(extend, { min: -5000, max: 5000, unit: 'mm' }, (v) => (extend = v)),
                        button(t('drafts.extend'), () => app.run('draft.extend', { point: point.id, length: extend })),
                        button(t('drafts.extendTo'), () => setDesign(app, { draftAction: 'reach' })),
                      )
                    : null,
                  h(
                    'div',
                    { class: 'row' },
                    numberField(square, { min: -5000, max: 5000, unit: 'mm' }, (v) => (square = v)),
                    button(t('drafts.square'), () => {
                      // From the edge the point starts; at the end of an open line, from the end of the edge before it.
                      const last = !picked.closed && index === picked.points.length - 1;
                      const from = last ? picked.points[index - 1]! : point;
                      app.run('draft.square', { point: from.id, at: last ? 1 : 0, length: square });
                    }),
                  ),
                )
              : h('p', { class: 'muted' }, t('drafts.pickPoint')),
          )
        : null,
      drafts.length > 0
        ? h('div', { class: 'row' }, button(t('drafts.trace'), () => app.run('draft.to-pattern', {}), { primary: true }), button(t('drafts.traceArea'), () => setDesign(app, { draftAction: 'trace' })))
        : null,
    );
  }
}
