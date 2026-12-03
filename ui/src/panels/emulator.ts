// The fabric emulator: a guided window that turns measurements of a real fabric into one of the
// garment's fabrics. Three strips of 220 × 30 mm, cut across, along and on the bias, are weighed,
// hung over an edge and pulled; the engine works out the rest (`fabric.from-measures`).

import type { App } from '../app';
import { button, field, select, textField } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName } from '../host';
import { t } from '../strings';
import { modal } from './palette';

const STEPS = ['weight', 'bending', 'stretch', 'compute'] as const;
type Step = (typeof STEPS)[number];
const WAYS = ['weft', 'warp', 'bias'] as const;
type Way = (typeof WAYS)[number];
/** Pairs of elongation and force a strip may have. */
const ROWS = 5;

interface Measures {
  grams: number | null;
  thickness: number | null;
  bend: Record<Way, { contact: number | null; length: number | null }>;
  stretch: Record<Way, { length: number | null; force: number | null }[]>;
}

interface Result {
  fabric: number;
  weight: number;
  stretch: number[];
  shear: number;
  bend: number[];
}

const empty = (): Measures => ({
  grams: null,
  thickness: null,
  bend: { weft: { contact: null, length: null }, warp: { contact: null, length: null }, bias: { contact: null, length: null } },
  stretch: {
    weft: Array.from({ length: ROWS }, () => ({ length: null, force: null })),
    warp: Array.from({ length: ROWS }, () => ({ length: null, force: null })),
    bias: Array.from({ length: ROWS }, () => ({ length: null, force: null })),
  },
});

/** A number that may be left empty: it changes the measures as it is typed, without drawing again. */
function entry(value: number | null, label: string, unit: string, set: (v: number | null) => void, step = 'any'): HTMLElement {
  const input = h('input', {
    class: 'text-input num',
    type: 'number',
    inputmode: 'decimal',
    step,
    min: 0,
    value: value === null ? '' : String(value),
    'aria-label': label,
    oninput: () => {
      const typed = input.value.trim() === '' ? null : Number(input.value);
      set(typed !== null && Number.isFinite(typed) ? typed : null);
    },
  });
  return h('span', { class: 'num-wrap' }, input, h('span', { class: 'unit' }, unit));
}

/** The arguments of `fabric.from-measures`, or the first thing that is missing. */
export function measureArgs(m: Measures): { args: Record<string, unknown> } | { missing: string } {
  if (m.grams === null) return { missing: t('emulator.weight') };
  if (m.thickness === null) return { missing: t('emulator.thickness') };
  const args: Record<string, unknown> = { grams: m.grams, thickness: m.thickness };
  for (const way of WAYS) {
    const b = m.bend[way];
    if (b.contact === null || b.length === null) return { missing: `${t('emulator.bending')}: ${t(`emulator.${way}`)}` };
    args[`${way}_contact`] = b.contact;
    args[`${way}_length`] = b.length;
    const pairs = m.stretch[way].filter((r) => r.length !== null && r.force !== null).map((r) => [r.length, r.force]);
    if (pairs.length < 3) return { missing: `${t('emulator.stretch')}: ${t(`emulator.${way}`)}` };
    args[`${way}_stretch`] = pairs;
  }
  return { args };
}

export function openEmulator(app: App, fabric?: number): void {
  const measures = empty();
  const form = { step: 'weight' as Step, all: false, target: fabric ?? 0, name: '' };
  let result: Result | null = null;
  const help = h('div', { class: 'emulator-help' });
  const body = h('div', { class: 'emulator-fields' });
  const steps = h('ol', { class: 'emulator-steps' });
  const foot = h('div', { class: 'row row-end window-foot' });
  const close = () => box.remove();
  const box = modal(
    'form-window emulator',
    t('emulator.title'),
    close,
    h('h2', { class: 'window-title' }, t('emulator.title')),
    h('p', { class: 'muted' }, t('emulator.about')),
    steps,
    h('div', { class: 'emulator-body' }, help, body),
    foot,
  );
  const go = (step: Step, all = false) => {
    Object.assign(form, { step, all });
    render();
  };

  const weight = () => [
    field(t('emulator.weight'), entry(measures.grams, t('emulator.weight'), 'g', (v) => (measures.grams = v)), t('emulator.weightHint')),
    field(t('emulator.thickness'), entry(measures.thickness, t('emulator.thickness'), 'mm', (v) => (measures.thickness = v)), t('emulator.thicknessHint')),
  ];
  const bending = () =>
    WAYS.map((way) =>
      h(
        'fieldset',
        { class: 'emulator-strip' },
        h('legend', null, t(`emulator.${way}`)),
        field(t('emulator.contact'), entry(measures.bend[way].contact, `${t(`emulator.${way}`)} ${t('emulator.contact')}`, 'mm', (v) => (measures.bend[way].contact = v))),
        field(t('emulator.length'), entry(measures.bend[way].length, `${t(`emulator.${way}`)} ${t('emulator.length')}`, 'mm', (v) => (measures.bend[way].length = v))),
      ),
    );
  const stretch = () =>
    WAYS.map((way) =>
      h(
        'fieldset',
        { class: 'emulator-strip' },
        h('legend', null, t(`emulator.${way}`)),
        h('div', { class: 'emulator-pairs' }, h('span', { class: 'field-label' }, t('emulator.elongation')), h('span', { class: 'field-label' }, t('emulator.force'))),
        ...measures.stretch[way].map((row, k) =>
          h(
            'div',
            { class: 'emulator-pairs' },
            entry(row.length, `${t(`emulator.${way}`)} ${t('emulator.elongation')} ${k + 1}`, 'mm', (v) => (row.length = v)),
            entry(row.force, `${t(`emulator.${way}`)} ${t('emulator.force')} ${k + 1}`, 'kgf', (v) => (row.force = v)),
          ),
        ),
      ),
    );
  const target = () => {
    const fabrics = app.state.garment.fabrics;
    return [
      field(t('emulator.target'), select([{ value: 0, label: t('emulator.newFabric') }, ...fabrics.map((f) => ({ value: f.id, label: f.name }))], form.target, (v) => {
        form.target = v;
        render();
      })),
      form.target === 0 ? field(t('common.name'), textField(form.name, (v) => (form.name = v), t('emulator.newFabric'))) : null,
    ];
  };
  const outcome = (r: Result) => {
    const kilo = (v: number) => `${(v / 1000).toFixed(2)} kN/m`;
    const micro = (v: number) => `${v.toFixed(1)} µN·m`;
    return h(
      'div',
      { class: 'emulator-result', role: 'status' },
      h('h3', { class: 'section-head' }, t('emulator.done')),
      h('dl', null, [
        h('dt', null, t('emulator.weightArea')),
        h('dd', null, `${Math.round(r.weight)} g/m²`),
        ...WAYS.flatMap((way, k) => [h('dt', null, `${t('emulator.stiffness')} · ${t(`emulator.${way}`)}`), h('dd', null, kilo(r.stretch[k] ?? 0))]),
        h('dt', null, t('emulator.shear')),
        h('dd', null, kilo(r.shear)),
        ...WAYS.flatMap((way, k) => [h('dt', null, `${t('emulator.bendingStiffness')} · ${t(`emulator.${way}`)}`), h('dd', null, micro(r.bend[k] ?? 0))]),
      ]),
      h('p', { class: 'muted' }, t('emulator.next')),
    );
  };

  const compute = () => {
    const made = measureArgs(measures);
    if ('missing' in made) {
      app.say(t('emulator.missing', { what: made.missing }), true);
      return;
    }
    const args = { ...made.args, ...(form.target ? { fabric: form.target } : form.name.trim() ? { name: form.name.trim() } : {}) };
    const r = app.run<Result>('fabric.from-measures', args);
    if (!r) return;
    result = r;
    form.target = r.fabric;
    render();
  };
  const saveFile = async () => {
    if (!result) return;
    try {
      const f = app.state.garment.fabrics.find((x) => x.id === result?.fabric);
      const file = app.engine.execute<{ text: string; extension: string }>('fabric.file', { fabric: result.fabric });
      const saved = await app.host.save(safeFileName(f?.name ?? t('fabrics.all'), file.extension), file.text);
      if (saved) app.say(t('file.saved', { name: saved.name }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };

  const render = () => {
    const at = STEPS.indexOf(form.step);
    setChildren(
      steps,
      STEPS.map((s, k) => h('li', { class: k === at ? 'is-current' : k < at ? 'is-done' : '', 'aria-current': k === at ? 'step' : undefined }, t(`emulator.step.${s}`))),
    );
    setChildren(help, h('h3', { class: 'section-head' }, t(`emulator.step.${form.step}`)), ...t(`emulator.help.${form.step}`).split('\n').map((line) => h('p', null, line)));
    const page =
      form.step === 'weight'
        ? weight()
        : form.step === 'bending'
          ? bending()
          : form.step === 'stretch'
            ? stretch()
            : [
                ...(form.all ? [...weight(), h('h4', { class: 'emulator-sub' }, t('emulator.bending')), ...bending(), h('h4', { class: 'emulator-sub' }, t('emulator.stretch')), ...stretch()] : []),
                ...target(),
                result ? outcome(result) : null,
              ];
    setChildren(body, ...page);
    const last = form.step === 'compute';
    setChildren(
      foot,
      at > 0 ? button(t('emulator.back'), () => go(STEPS[at - 1]!)) : null,
      last && form.all ? null : button(t('emulator.all'), () => go('compute', true)),
      h('span', { class: 'spacer' }),
      button(result ? t('emulator.close') : t('common.cancel'), () => {
        if (result) app.select({ kind: 'fabric', id: result.fabric });
        close();
      }),
      result ? button(t('emulator.save'), () => void saveFile(), { icon: 'save' }) : null,
      last ? button(t('emulator.compute'), compute, { primary: true }) : button(t('emulator.nextStep'), () => go(STEPS[at + 1]!), { primary: true }),
    );
  };
  render();
  document.body.appendChild(box);
  box.querySelector<HTMLInputElement>('input')?.focus();
}
