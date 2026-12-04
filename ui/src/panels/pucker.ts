// What the inspector shows of puckering, and of a puckering style.

import type { App } from '../app';
import { button, field, numberField, section, segmented, select, textField, toggle } from '../controls';
import { h } from '../dom';
import { t } from '../strings';
import type { PuckerStyle, TrimSelection } from '../trims';
import { stylesOf } from '../trims';
import { patternName } from './inspector';

/** Millimetres with a decimal, whatever the garment's unit. */
function mm(value: number, range: { min: number; max: number }, onCommit: (mm: number) => void): HTMLElement {
  return numberField(value, { ...range, step: 0.1, digits: 1, unit: 'mm' }, onCommit);
}

const LOOKS = ['cotton', 'denim', 'leather', 'nylon', 'polyester'] as const;

export function puckerInspector(app: App, s: TrimSelection): HTMLElement[] {
  const g = app.state.garment;
  const x = g.trims.puckering.find((y) => y.id === s.ids[0]);
  if (!x) return [];
  const args = { puckering: s.ids };
  const set = (more: Record<string, unknown>) => app.run('puckering.update', { ...args, ...more });
  const inner = !g.patterns.find((p) => p.id === x.run.pattern)?.points.some((p) => p.id === x.run.from);
  const styles = stylesOf(g.trims, 'puckering').map((st) => ({ value: st.id, label: st.id === 0 && st.name.startsWith('Default ') ? t('trims.default.puckering') : st.name }));
  const ends = (side: 0 | 1, key: string, label: string) => field(label, toggle(x.extend[side], (on) => set({ [key]: on }), label), t('pucker.extendHint'));
  return [
    section(
      s.ids.length > 1 ? t('trims.chosen', { count: s.ids.length }) : t('trimTool.pucker'),
      h('p', { class: 'muted' }, t('point.of', { name: patternName(app, x.run.pattern) })),
      s.ids.length > 1 ? null : field(t('common.name'), textField(x.name, (name) => set({ name }))),
      field(t('trims.style'), select(styles, x.style, (style) => set({ style }))),
      inner
        ? field(
            t('pucker.sides'),
            segmented((['one', 'other', 'both'] as const).map((v) => ({ value: v, label: t(`pucker.sides.${v}`) })), x.sides, (sides) => set({ sides })),
          )
        : null,
      field(t('pucker.offset'), mm(x.offset, { min: 0, max: 200 }, (offset) => set({ offset }))),
      field(t('pucker.within'), toggle(x.within, (within) => set({ within }), t('pucker.within')), t('pucker.withinHint')),
      field(t('pucker.lift'), mm(x.lift, { min: -5, max: 50 }, (lift) => set({ lift })), t('pucker.liftHint')),
      ends(0, 'extend_start', t('trims.extendStart')),
      ends(1, 'extend_end', t('trims.extendEnd')),
    ),
    section(
      t('common.actions'),
      h(
        'div',
        { class: 'row' },
        button(t('trims.same'), () => app.setUi({ selection: { kind: 'trim', of: 'puckering', ids: app.engine.execute<{ puckering: number[] }>('puckering.same', { puckering: x.id }).puckering } })),
        button(t('trims.giveNew'), () => app.run('trim-style.assign-new', { kind: 'puckering', items: s.ids })),
        button(t('common.delete'), () => app.run('puckering.delete', args), { icon: 'trash' }),
      ),
    ),
  ];
}

export function puckerStyleFields(app: App, s: PuckerStyle): HTMLElement[] {
  const set = (more: Record<string, unknown>) => app.run('puckering-style.update', { style: s.id, ...more });
  return [
    field(t('pucker.look'), select(LOOKS.map((v) => ({ value: v, label: t(`pucker.look.${v}`) })), s.look, (look) => set({ look })), t('pucker.lookHint')),
    field(t('pucker.width'), mm(s.width, { min: 2, max: 60 }, (width) => set({ width }))),
    field(t('pucker.density'), numberField(s.density, { min: 2, max: 60, step: 0.5, digits: 1 }, (density) => set({ density })), t('pucker.densityHint')),
    field(t('pucker.intensity'), mm(s.intensity, { min: 0.05, max: 5 }, (intensity) => set({ intensity })), t('pucker.intensityHint')),
    field(t('trims.face'), segmented((['front', 'back', 'both'] as const).map((v) => ({ value: v, label: t(`face.${v}`) })), s.face, (face) => set({ face }))),
  ];
}
