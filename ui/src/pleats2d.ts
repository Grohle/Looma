// Pleats put into a piece from the table: their depth, number and spacing are set in the inspector,
// then their line is drawn across the piece, from one edge to another.

import type { App } from './app';
import { button, field, numberField, section, segmented } from './controls';
import { h } from './dom';
import type { P } from './nodes';
import { t } from './strings';
import type { Hit } from './view2d';

export interface Pleating {
  depth: number;
  count: number;
  gap: number;
  kind: 'knife' | 'box';
}

/** What was set last, offered again. */
let last: Pleating = { depth: 20, count: 3, gap: 60, kind: 'knife' };

/** The inspector's part: the pleats to put in the piece, and the button that starts drawing their line. */
export function pleatsSection(app: App, pattern: number): HTMLElement {
  const set = (patch: Partial<Pleating>) => {
    last = { ...last, ...patch };
    if (app.ui.pleating) app.setUi({ pleating: { pattern, ...last } });
  };
  const drawing = app.ui.pleating?.pattern === pattern;
  return section(
    t('pleats.title'),
    field(t('pleats.kind'), segmented([{ value: 'knife', label: t('pleats.knife') }, { value: 'box', label: t('pleats.box') }], last.kind, (kind) => set({ kind }))),
    field(t('pleats.depth'), numberField(last.depth, { min: 2, max: 500, unit: 'mm' }, (depth) => set({ depth }))),
    field(t('pleats.count'), numberField(last.count, { min: 1, max: 60 }, (count) => set({ count: Math.round(count) }))),
    field(t('pleats.gap'), numberField(last.gap, { min: 1, max: 2000, unit: 'mm' }, (gap) => set({ gap })), t('pleats.gapHint')),
    h('div', { class: 'row' }, button(t(drawing ? 'pleats.cancel' : 'pleats.draw'), () => app.setUi({ pleating: drawing ? null : { pattern, ...last } }), { primary: !drawing })),
    drawing ? h('p', { class: 'muted' }, t('pleats.drawHint')) : null,
  );
}

/** The table's part: two clicks on two edges of the piece, the line the pleats open along. */
export class PleatTool {
  private start: (Hit & { kind: 'edge' }) | null = null;

  constructor(
    private app: App,
    private hit: (q: P) => Hit,
    private toScreen: (q: P) => P,
    private redraw: () => void,
  ) {}

  down(q: P): boolean {
    const p = this.app.ui.pleating;
    if (!p) return false;
    const at = this.hit(q);
    if (at?.kind !== 'edge' || at.pattern !== p.pattern) {
      this.app.say(t('pleats.drawHint'));
      return true;
    }
    if (!this.start) {
      this.start = at;
      this.redraw();
      return true;
    }
    const from = this.start;
    this.start = null;
    const made = this.app.run('pattern.add-pleats', { pattern: p.pattern, point: from.point, at: from.at, to_point: at.point, to_at: at.at, depth: p.depth, count: p.count, gap: p.gap, kind: p.kind });
    if (made) this.app.setUi({ pleating: null });
    this.redraw();
    return true;
  }

  draw(ctx: CanvasRenderingContext2D, ink: string): void {
    if (!this.start || !this.app.ui.pleating) return;
    const [x, y] = this.toScreen(this.start.where);
    ctx.fillStyle = ink;
    ctx.beginPath();
    ctx.arc(x, y, 5, 0, Math.PI * 2);
    ctx.fill();
  }

  cancel(): boolean {
    if (!this.app.ui.pleating && !this.start) return false;
    this.start = null;
    this.app.setUi({ pleating: null });
    return true;
  }
}
