// The pattern drafter: a block chosen, its table of measurements and options filled in, from the
// mannequin or by hand, and drafted; a block drafted before is opened again, changed and drafted in
// place or as a new one.

import type { App } from '../app';
import { button, select } from '../controls';
import { designOf } from '../design';
import { h, setChildren } from '../dom';
import { CommandError, type Label } from '../engine';
import { t } from '../strings';
import { modal } from './palette';

interface Row {
  key: string;
  name: Label;
  value: number;
  min: number;
  max: number;
  /** A length, shown in the garment's unit; otherwise a number as it is. */
  length: boolean;
  /** What the mannequin measures, for the rows it can. */
  body?: number;
}

interface Table {
  block: string;
  title: Label;
  asDrafted: boolean;
  values: Row[];
}

export const DRAFTED_BLOCKS = ['bodice', 'sleeve', 'skirt', 'trousers', 'collar', 'waistband'] as const;

const UNIT_MM = { mm: 1, cm: 10, in: 25.4 } as const;

/** Opens the drafter: on a block drafted before when one is given, or to draft a new one. */
export function openDrafter(app: App, drafted?: number): void {
  let mode: { kind: 'choose' } | { kind: 'new'; block: string } | { kind: 'edit'; drafted: number } = drafted !== undefined ? { kind: 'edit', drafted } : designOf(app).blocks.length > 0 ? { kind: 'choose' } : { kind: 'new', block: 'bodice' };
  let table: Table | null = null;
  /** The values typed, by key, in millimetres for lengths. */
  let typed = new Map<string, number>();
  const body = h('div', { class: 'drafter' });
  const error = h('p', { class: 'warn', hidden: true });
  const close = () => box.remove();
  const box = modal('drafter-window', t('drafter.title'), close, h('h2', { class: 'window-title' }, t('drafter.title')), body, error);

  const fail = (e: unknown) => {
    error.hidden = false;
    error.textContent = e instanceof CommandError || e instanceof Error ? e.message : String(e);
  };
  const read = () => {
    error.hidden = true;
    try {
      table = mode.kind === 'edit' ? app.engine.execute<Table>('block.values', { drafted: mode.drafted }) : mode.kind === 'new' ? app.engine.execute<Table>('block.values', { block: mode.block }) : null;
      typed = new Map((table?.values ?? []).map((r) => [r.key, r.value]));
    } catch (e) {
      table = null;
      fail(e);
    }
  };
  const valuesText = () => [...typed].map(([k, v]) => `${k}=${Math.round(v * 100) / 100}`).join(', ');
  const run = (command: string, args: Record<string, unknown>): boolean => {
    try {
      app.engine.execute(command, args);
      app.refresh();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  };

  const nameOf = (id: number) => {
    const d = designOf(app).blocks.find((b) => b.id === id);
    const pieces = (d?.patterns ?? []).map((p) => app.state.garment.patterns.find((x) => x.id === p)?.name ?? '').join(', ');
    return `${t(`drafter.block.${d?.block as (typeof DRAFTED_BLOCKS)[number]}`)}: ${pieces}`;
  };

  const render = () => {
    if (mode.kind === 'choose') {
      setChildren(
        body,
        h('p', { class: 'muted' }, t('drafter.already')),
        h(
          'div',
          { class: 'drafter-list' },
          designOf(app).blocks.map((d) =>
            button(nameOf(d.id), () => {
              mode = { kind: 'edit', drafted: d.id };
              read();
              render();
            }),
          ),
        ),
        h('div', { class: 'row row-end' }, button(t('drafter.newOne'), () => {
          mode = { kind: 'new', block: 'bodice' };
          read();
          render();
        }, { primary: true }), button(t('common.cancel'), close)),
      );
      return;
    }
    const unit = app.state.garment.unit;
    const k = UNIT_MM[unit];
    const rows = (table?.values ?? []).map((r) => {
      const scale = r.length ? k : 1;
      const input = h('input', {
        class: 'text-input num',
        type: 'number',
        step: 'any',
        min: r.min / scale,
        max: r.max / scale,
        value: String(Math.round(((typed.get(r.key) ?? r.value) / scale) * 100) / 100),
        'aria-label': app.label(r.name),
        'data-key': r.key,
        onchange: () => {
          const v = Number(input.value);
          if (Number.isFinite(v)) typed.set(r.key, v * scale);
        },
      });
      return h(
        'div',
        { class: 'drafter-row' },
        h('span', { class: 'drafter-name' }, app.label(r.name)),
        h('span', { class: 'num-wrap' }, input, r.length ? h('span', { class: 'unit' }, unit) : null),
        h('span', { class: 'muted drafter-body', title: t('drafter.ofBody') }, r.body === undefined ? '' : `${Math.round((r.body / scale) * 10) / 10}`),
      );
    });
    const matched = () => {
      for (const r of table?.values ?? []) if (r.body !== undefined) typed.set(r.key, r.body);
      render();
    };
    const head =
      mode.kind === 'new'
        ? h(
            'label',
            { class: 'field field-wide' },
            h('span', { class: 'field-label' }, t('drafter.type')),
            select(
              DRAFTED_BLOCKS.map((value) => ({ value, label: t(`drafter.block.${value}`) })),
              mode.block as (typeof DRAFTED_BLOCKS)[number],
              (block) => {
                mode = { kind: 'new', block };
                read();
                render();
              },
            ),
          )
        : h('p', null, h('strong', null, nameOf(mode.drafted)), table && !table.asDrafted ? h('span', { class: 'warn' }, ` ${t('drafter.changed')}`) : null);
    const actions =
      mode.kind === 'new'
        ? [
            button(
              t('drafter.create'),
              () => {
                if (mode.kind === 'new' && run('block.draft', { block: mode.block, values: valuesText() })) close();
              },
              { primary: true },
            ),
          ]
        : [
            button(
              t('drafter.update'),
              () => {
                if (mode.kind === 'edit' && run('block.redraft', { drafted: mode.drafted, values: valuesText(), force: !(table?.asDrafted ?? true) })) close();
              },
              { primary: true },
            ),
            button(t('drafter.asNew'), () => {
              if (mode.kind === 'edit' && run('block.redraft', { drafted: mode.drafted, values: valuesText(), new: true })) close();
            }),
            button(t('drafter.forget'), () => {
              if (mode.kind === 'edit' && run('block.forget', { drafted: mode.drafted })) close();
            }),
          ];
    setChildren(
      body,
      head,
      h('div', { class: 'drafter-head' }, h('span', null, t('drafter.measure')), h('span', null, t('drafter.value')), h('span', null, t('drafter.ofBody'))),
      h('div', { class: 'drafter-table' }, rows),
      h('div', { class: 'row' }, button(t('drafter.match'), matched, { title: t('drafter.matchHint') })),
      h('div', { class: 'row row-end' }, actions, h('span', { class: 'spacer' }), button(t('common.cancel'), close)),
    );
  };
  read();
  render();
  document.body.appendChild(box);
  (box.querySelector('select, input, button') as HTMLElement | null)?.focus();
}
