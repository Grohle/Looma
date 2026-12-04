// The wind of the fitting room: what the engine keeps of its controllers, the inspector that edits
// one of them, and the direction a planar wind blows. The marks over the room are in
// panels/wind-room.ts.

import { type App, type Selection } from './app';
import { button, field, numberField, section, select, textField, toggle } from './controls';
import type { WindData } from './engine';
import { h } from './dom';
import { lengthField } from './panels/inspector';
import { t } from './strings';

/** The one way a planar wind blows, as a direction in the room. */
export function pointing(wind: Pick<WindData, 'turn' | 'tilt'>): [number, number, number] {
  const [a, b] = [(wind.turn * Math.PI) / 180, (wind.tilt * Math.PI) / 180];
  return [Math.sin(a) * Math.cos(b), Math.sin(b), Math.cos(a) * Math.cos(b)];
}

export function windOf(app: App, id: number): WindData | null {
  return app.state.garment.wind.find((w) => w.id === id) ?? null;
}

/** Choosing a wind controller in the room. */
export const windSelection = (id: number): Selection => ({ kind: 'wind', id });

/** The inspector of one wind controller: its name, its way of blowing, how hard and how far. */
export function windInspector(app: App, id: number): [HTMLElement[], string] | null {
  const wind = windOf(app, id);
  if (!wind) return null;
  const up = (args: Record<string, unknown>) => app.run('wind.update', { wind: id, ...args });
  const angle = (name: 'turn' | 'tilt', label: string, range: { min: number; max: number }) =>
    field(label, numberField(wind[name], { ...range, step: 1, digits: 0, unit: '°' }, (v) => up({ [name]: v })));
  const limited = wind.reach !== null;
  const kinds = (['spherical', 'planar'] as const).map((kind) => ({ value: kind, label: t(`wind.kind.${kind}`) }));
  return [
    [
      section(
        t('wind.title'),
        field(t('common.name'), textField(wind.name, (name) => up({ name }))),
        field(t('wind.on'), toggle(wind.on, (on) => up({ on }), t('wind.on'))),
        field(t('wind.kind'), select(kinds, wind.kind, (kind) => up({ kind }))),
        field(t('wind.strength'), numberField(wind.strength, { min: 0, max: 100, step: 1, digits: 1 }, (strength) => up({ strength }))),
        field(t('wind.decay'), numberField(wind.decay, { min: 0, max: 100, step: 1, digits: 1 }, (decay) => up({ decay }))),
        field(t('wind.frequency'), numberField(wind.frequency, { min: 0, max: 600, step: 0.5, digits: 1, unit: 's' }, (frequency) => up({ frequency }))),
        field(t('wind.turbulence'), numberField(wind.turbulence, { min: 0, max: 100, step: 1, digits: 1 }, (turbulence) => up({ turbulence }))),
        field(t('wind.reach'), select(
          [
            { value: 'unlimited' as const, label: t('wind.unlimited') },
            { value: 'limited' as const, label: t('wind.limited') },
          ],
          limited ? 'limited' : 'unlimited',
          (v) => up({ bound: v }),
        )),
        limited ? field(t('wind.reach'), lengthField(app, wind.reach ?? 2000, { min: 50, max: 100000 }, (reach) => up({ reach })), t('wind.reachHint')) : null,
      ),
      section(
        t('wind.place'),
        field('x', lengthField(app, wind.x, { min: -10000, max: 10000 }, (x) => up({ x }))),
        field('y', lengthField(app, wind.y, { min: -10000, max: 10000 }, (y) => up({ y }))),
        field('z', lengthField(app, wind.z, { min: -10000, max: 10000 }, (z) => up({ z }))),
        wind.kind === 'planar' ? angle('turn', t('wind.turn'), { min: -360, max: 360 }) : null,
        wind.kind === 'planar' ? angle('tilt', t('wind.tilt'), { min: -90, max: 90 }) : null,
        h('div', { class: 'row' },
          button(t('wind.duplicate'), () => {
            const made = app.run<{ wind: number }>('wind.duplicate', { wind: id });
            if (made) app.select(windSelection(made.wind));
          }),
          button(t('wind.delete'), () => app.run('wind.delete', { winds: [id] }), { icon: 'trash' }),
        ),
      ),
    ],
    wind.name,
  ];
}
