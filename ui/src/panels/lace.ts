// What the inspector shows of a lacing: the cord, a piece of its own, and the holes it goes through.

import type { App } from '../app';
import { button, field, numberField, section, textField } from '../controls';
import { h } from '../dom';
import { t } from '../strings';
import type { TrimSelection } from '../trims';
import { formatLength, patternName } from './inspector';

export function lacingInspector(app: App, s: TrimSelection): HTMLElement[] {
  const l = app.state.garment.trims.lacings.find((x) => x.id === s.ids[0]);
  if (!l) return [];
  const set = (more: Record<string, unknown>) => app.run('lacing.update', { lacing: l.id, ...more });
  // Up from the back through the first, then in turn; a hole reversed the other way.
  const up = (k: number) => (k % 2 === 0) !== l.holes[k]!.reversed;
  return [
    section(
      t('lace.title'),
      field(t('common.name'), textField(l.name, (name) => set({ name }))),
      field(t('lace.cord'), h('span', { class: 'readout' }, patternName(app, l.piece))),
      h('p', { class: 'muted' }, t('lace.cordHint')),
      h('div', { class: 'row' }, button(t('lace.openCord'), () => app.select({ kind: 'pattern', id: l.piece }))),
      field(t('lace.width'), h('span', { class: 'readout' }, formatLength(app, l.width))),
      field(t('lace.curvature'), numberField(l.curvature, { min: 0, max: 100, step: 5, digits: 0 }, (curvature) => set({ curvature })), t('lace.curvatureHint')),
      field(t('lace.tail'), numberField(l.tail, { min: 0, max: 1000, step: 10, digits: 0, unit: 'mm' }, (tail) => set({ tail })), t('lace.tailHint')),
    ),
    section(
      t('lace.holes'),
      h('p', { class: 'muted' }, t('lace.holesHint')),
      ...l.holes.map((hole, k) =>
        h(
          'div',
          { class: 'row lace-hole' },
          h('span', { class: 'row-name' }, t('lace.hole', { n: k + 1, piece: patternName(app, hole.pattern) })),
          h('span', { class: 'row-aux' }, up(k) ? t('lace.up') : t('lace.down')),
          button(t('lace.reverse'), () => app.run('lacing.reverse', { lacing: l.id, hole: hole.line })),
        ),
      ),
    ),
    section(t('common.actions'), h('div', { class: 'row' }, button(t('lace.delete'), () => app.run('lacing.delete', { lacing: l.id }), { icon: 'trash' }))),
  ];
}
