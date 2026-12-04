// The mannequin's overall size: what gives its height and its width, the cup of its bust, its weight,
// and whether its detailed measurements follow. Everything is worked out by the engine.

import type { App } from '../app';
import { field, numberField, select, textField, toggle } from '../controls';
import { h } from '../dom';
import type { MeasurementData } from '../mannequin';
import { t } from '../strings';
import { formatLength, lengthField } from './inspector';

export interface SizingData {
  width: 'bust' | 'under-bust' | 'weight';
  stature: 'total' | 'neck' | 'inseam';
  linked: boolean;
  /** Kilograms, from the body's volume. */
  weight: number;
  cups: { name: string; ease: number }[];
  /** The cup nearest to what the bust is over the band. */
  cup?: { name: string; off: number; ease: number };
}

type Measure = (key: string, label: string, value: number, range: { min: number; max: number }) => HTMLElement;

/** The fields of the overall size, in place of the five plain ones. */
export function overallSize(app: App, measure: Measure): (Node | null)[] {
  const av = app.state.garment.avatar;
  const girth = { min: 300, max: 2000 };
  if (av.imported) {
    return [
      measure('height', t('avatar.height'), av.height, { min: 1200, max: 2200 }),
      measure('bust', t('avatar.bust'), av.bust, girth),
      measure('waist', t('avatar.waist'), av.waist, girth),
      measure('hip', t('avatar.hip'), av.hip, girth),
      measure('inseam', t('avatar.inseam'), av.inseam, { min: 400, max: 1200 }),
    ];
  }
  const data = app.engine.execute<{ list: MeasurementData[]; sizing: SizingData }>('avatar.measurements');
  const z = data.sizing;
  const reads = (key: string) => data.list.find((m) => m.key === key)?.reads ?? 0;
  const stature = (value: number, range: { min: number; max: number }) => lengthField(app, value, range, (v) => app.run('avatar.stature', { value: v }));
  const readout = (label: string, mm: number) => field(label, h('span', { class: 'readout' }, formatLength(app, mm)));
  const height =
    z.stature === 'total'
      ? [measure('height', t('avatar.height'), av.height, { min: 1200, max: 2200 })]
      : z.stature === 'neck'
        ? [field(t('sizing.neck'), stature(reads('neck-height'), { min: 1000, max: 1950 })), readout(t('avatar.height'), av.height)]
        : [field(t('avatar.inseam'), stature(av.inseam, { min: 400, max: 1200 })), readout(t('avatar.height'), av.height)];
  const band = data.list.find((m) => m.key === 'under-bust');
  const width =
    z.width === 'under-bust'
      ? [
          field(
            t('sizing.underBust'),
            lengthField(app, band?.asked ?? band?.reads ?? 0, { min: 400, max: 1700 }, (value) => app.run('avatar.detail', { measure: 'under-bust', value })),
          ),
          field(
            t('sizing.cup'),
            select(
              [{ value: '', label: z.cup && Math.abs(z.cup.off) >= 5 ? t('sizing.between', { cup: z.cup.name, mm: Math.round(z.cup.ease) }) : t('pose.choose') }, ...z.cups.map((c) => ({ value: c.name, label: `${c.name} (${Math.round(c.ease)} mm)` }))],
              z.cup && Math.abs(z.cup.off) < 5 ? z.cup.name : '',
              (cup) => {
                if (cup) app.run('avatar.cup', { cup });
              },
            ),
            t('sizing.cupHint'),
          ),
          measure('bust', t('avatar.bust'), av.bust, girth),
          cupsSetup(app, z),
        ]
      : z.width === 'weight'
        ? [
            field(t('sizing.weight'), numberField(z.weight, { min: 25, max: 250, step: 0.5, digits: 1, unit: 'kg' }, (kg) => app.run('avatar.weight', { kg })), t('sizing.weightHint')),
            measure('bust', t('avatar.bust'), av.bust, girth),
          ]
        : [measure('bust', t('avatar.bust'), av.bust, girth)];
  return [
    field(
      t('sizing.heightFrom'),
      select(
        [
          { value: 'total', label: t('sizing.total') },
          { value: 'neck', label: t('sizing.toNeck') },
          { value: 'inseam', label: t('avatar.inseam') },
        ],
        z.stature,
        (height) => app.run('avatar.basis', { height }),
      ),
      t('sizing.heightHint'),
    ),
    ...height,
    field(
      t('sizing.widthFrom'),
      select(
        [
          { value: 'bust', label: t('avatar.bust') },
          { value: 'under-bust', label: t('sizing.underBust') },
          { value: 'weight', label: t('sizing.weight') },
        ],
        z.width,
        (width) => app.run('avatar.basis', { width }),
      ),
    ),
    ...width,
    measure('waist', t('avatar.waist'), av.waist, girth),
    measure('hip', t('avatar.hip'), av.hip, girth),
    z.stature === 'inseam'
      ? null
      : field(t('avatar.inseam'), lengthField(app, av.inseam, { min: 400, max: 1200 }, (inseam) => app.run('avatar.proportion', { inseam })), t('sizing.inseamHint')),
    field(
      t('sizing.front'),
      lengthField(app, reads('front-waist'), { min: 200, max: 620 }, (front_waist) => app.run('avatar.proportion', { front_waist })),
      t('sizing.frontHint'),
    ),
    z.width === 'weight' ? null : h('p', { class: 'muted', 'data-weight': z.weight.toFixed(1) }, t('sizing.weighs', { kg: z.weight.toFixed(1) })),
    field(t('sizing.linked'), toggle(z.linked, (linked) => app.run('avatar.basis', { linked }), t('sizing.linked')), t('sizing.linkedHint')),
  ];
}

/** The cups to choose from, written as a line: a name and how much larger the bust is, each. */
function cupsSetup(app: App, z: SizingData): HTMLElement {
  const line = z.cups.map((c) => `${c.name} ${Math.round(c.ease)}`).join(', ');
  return field(t('sizing.cups'), textField(line, (cups) => app.run('avatar.cups', { cups }), 'AA 110, A 130'), t('sizing.cupsHint'));
}
