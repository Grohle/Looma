// What the inspector shows of a glue: a piece bonded to another where it lies over it on the table.

import type { App } from '../app';
import { button, field, numberField, section, textField, toggle } from '../controls';
import { h } from '../dom';
import { t } from '../strings';
import type { TrimSelection } from '../trims';
import { patternName } from './inspector';

export function glueInspector(app: App, s: TrimSelection): HTMLElement[] {
  const g = app.state.garment.trims.glues.find((x) => x.id === s.ids[0]);
  if (!g) return [];
  const set = (more: Record<string, unknown>) => app.run('glue.update', { glue: g.id, ...more });
  const flip = (axis: 'horizontal' | 'vertical', k: 0 | 1) => {
    const label = t(`glue.flip.${axis}`);
    return field(label, toggle(g.flip[k], () => app.run('glue.flip', { glue: g.id, axis }), label));
  };
  const turn = (by: 'ccw-90' | 'cw-90' | 'ccw-45' | 'cw-45', label: string) => button(label, () => app.run('glue.turn', { glue: g.id, by }));
  return [
    section(
      t('trimTool.glue'),
      h('p', { class: 'muted' }, t('glue.of', { piece: patternName(app, g.piece), base: patternName(app, g.base) })),
      h('p', { class: 'muted' }, g.shape === null ? t('glue.whole') : t('glue.shape')),
      field(t('common.name'), textField(g.name, (name) => set({ name }))),
      field(t('glue.strength'), numberField(g.strength, { min: 0, max: 100, digits: 0, unit: '%' }, (strength) => set({ strength })), t('glue.strengthHint')),
      field(t('glue.thickness'), numberField(g.thickness, { min: 0, max: 10, step: 0.1, digits: 1, unit: 'mm' }, (thickness) => set({ thickness })), t('glue.thicknessHint')),
    ),
    section(
      t('glue.area'),
      h('p', { class: 'muted' }, t('glue.areaHint')),
      flip('horizontal', 0),
      flip('vertical', 1),
      h('div', { class: 'row' }, turn('ccw-90', '90° ↺'), turn('cw-90', '90° ↻'), turn('ccw-45', '45° ↺'), turn('cw-45', '45° ↻')),
    ),
    section(t('common.actions'), h('div', { class: 'row' }, button(t('glue.delete'), () => app.run('glue.delete', { glue: g.id }), { icon: 'trash' }))),
  ];
}
