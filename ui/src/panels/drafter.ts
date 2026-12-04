// The pattern drafter: a block chosen, its table of measurements and options filled in, from the
// mannequin or by hand, and drafted; a block drafted before is opened again, changed and drafted in
// place or as a new one.

import type { App } from '../app';
import { button, field, iconButton, select, textField } from '../controls';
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

/** A size the block is graded in, and its cells as typed, by the key of each value. */
interface Size {
  name: string;
  cells: Map<string, string>;
}

const NAMES = ['XXS', 'XS', 'S', 'M', 'L', 'XL', 'XXL', '3XL'];

/** The next name for a size added before or after the others. */
function nextName(g: { base: string; before: Size[]; after: Size[] }, smaller: boolean): string {
  const taken = new Set([g.base, ...g.before.map((s) => s.name), ...g.after.map((s) => s.name)]);
  const edge = smaller ? (g.before[0]?.name ?? g.base) : (g.after[g.after.length - 1]?.name ?? g.base);
  const i = NAMES.indexOf(edge);
  const guess = i >= 0 ? NAMES[i + (smaller ? -1 : 1)] : undefined;
  if (guess && !taken.has(guess)) return guess;
  for (let n = 1; ; n++) if (!taken.has(`${smaller ? '-' : '+'}${n}`)) return `${smaller ? '-' : '+'}${n}`;
}

const LIST_KEY = 'looma-drafter-list-';

/** Which rows of a block's table are listed, as chosen before on this computer. */
function readList(block: string): { preset: 'general' | 'simple' | 'custom'; hidden: Set<string> } {
  try {
    const saved = JSON.parse(localStorage.getItem(LIST_KEY + block) ?? 'null') as { preset?: string; hidden?: string[] } | null;
    const preset = saved?.preset === 'simple' || saved?.preset === 'custom' ? saved.preset : 'general';
    return { preset, hidden: new Set(saved?.hidden ?? []) };
  } catch {
    return { preset: 'general', hidden: new Set() };
  }
}

function keepList(block: string, list: { preset: string; hidden: Set<string> }): void {
  try {
    localStorage.setItem(LIST_KEY + block, JSON.stringify({ preset: list.preset, hidden: [...list.hidden] }));
  } catch {
    // Storage is unavailable: the choice lasts while the window is open.
  }
}

/** Opens the drafter: on a block drafted before when one is given, or to draft a new one. */
export function openDrafter(app: App, drafted?: number): void {
  let mode: { kind: 'choose' } | { kind: 'new'; block: string } | { kind: 'edit'; drafted: number } = drafted !== undefined ? { kind: 'edit', drafted } : designOf(app).blocks.length > 0 ? { kind: 'choose' } : { kind: 'new', block: 'bodice' };
  let table: Table | null = null;
  /** The values typed, by key, in millimetres for lengths. */
  let typed = new Map<string, number>();
  /** Which rows are listed: all, the body's measurements, or those chosen; and whether they are being chosen. */
  let list: { preset: 'general' | 'simple' | 'custom'; hidden: Set<string>; choosing: boolean } = { preset: 'general', hidden: new Set(), choosing: false };
  /** Sizes to grade the block in: the one drafted, and others before and after it with their cells as typed. */
  let grading: { base: string; before: Size[]; after: Size[] } | null = null;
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
      list = { ...readList(table?.block ?? ''), choosing: false };
      grading = null;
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
    const listed = (table?.values ?? []).filter((r) => list.choosing || (list.preset === 'simple' ? r.body !== undefined : list.preset === 'custom' ? !list.hidden.has(r.key) : true));
    const sizes = grading ? [...grading.before, ...grading.after] : [];
    const columns = `minmax(0, 1fr) ${list.choosing ? '28px ' : ''}128px 64px${sizes.length ? ` repeat(${sizes.length}, 72px)` : ''}`;
    const rows = listed.map((r) => {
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
      const shown = !list.hidden.has(r.key);
      const pick = list.choosing
        ? h('input', {
            type: 'checkbox',
            checked: shown,
            'aria-label': app.label(r.name),
            onchange: () => {
              if (shown) list.hidden.add(r.key);
              else list.hidden.delete(r.key);
              // Once the list is one's own, it is the custom one.
              list.preset = 'custom';
              keepList(table?.block ?? '', list);
            },
          })
        : null;
      // A cell per size: the value in full, or with a sign by how much it differs from the block as drafted.
      const cells = sizes.map((size) =>
        h('input', {
          class: 'text-input num drafter-cell',
          type: 'text',
          value: size.cells.get(r.key) ?? '',
          placeholder: r.length ? '±' : '',
          'aria-label': `${size.name} ${app.label(r.name)}`,
          'data-size': size.name,
          'data-key': r.key,
          oninput: (e: Event) => size.cells.set(r.key, (e.target as HTMLInputElement).value.trim()),
        }),
      );
      return h(
        'div',
        { class: 'drafter-row', style: `grid-template-columns: ${columns}` },
        h('span', { class: 'drafter-name' }, app.label(r.name)),
        pick,
        h('span', { class: 'num-wrap' }, input, r.length ? h('span', { class: 'unit' }, unit) : null),
        h('span', { class: 'muted drafter-body', title: t('drafter.ofBody') }, r.body === undefined ? '' : `${Math.round((r.body / scale) * 10) / 10}`),
        cells,
      );
    });
    /** The size table as block.grade reads it, in millimetres. */
    const sizesText = (): string => {
      if (!grading || !table) return '';
      const row = (size: Size) => {
        const values: string[] = [];
        for (const r of table!.values) {
          const cell = size.cells.get(r.key);
          if (!cell) continue;
          const scale = r.length ? k : 1;
          const by = /^[+-]/.test(cell);
          const v = Number(cell.replace(',', '.'));
          if (!Number.isFinite(v)) throw new Error(t('drafter.badCell', { size: size.name, value: cell }));
          values.push(`${r.key}=${by && v >= 0 ? '+' : ''}${Math.round(v * scale * 100) / 100}`);
        }
        return `${size.name}: ${values.join(', ')}`;
      };
      return [...grading.before.map(row), grading.base, ...grading.after.map(row)].join('; ');
    };
    const sizeHeads = grading
      ? h(
          'div',
          { class: 'drafter-sizes' },
          field(t('drafter.baseSize'), textField(grading.base, (v) => grading && (grading.base = v.trim() || grading.base))),
          sizes.map((size) =>
            h(
              'span',
              { class: 'drafter-size' },
              field(t('drafter.sizeName'), textField(size.name, (v) => (size.name = v.trim() || size.name))),
              iconButton('close', t('drafter.removeSize', { size: size.name }), () => {
                if (!grading) return;
                grading.before = grading.before.filter((x) => x !== size);
                grading.after = grading.after.filter((x) => x !== size);
                if (grading.before.length + grading.after.length === 0) grading = null;
                render();
              }),
            ),
          ),
        )
      : null;
    const sizeButtons =
      mode.kind === 'edit'
        ? h(
            'div',
            { class: 'row' },
            button(t('drafter.addSmaller'), () => {
              grading ??= { base: 'M', before: [], after: [] };
              grading.before.unshift({ name: nextName(grading, true), cells: new Map() });
              render();
            }),
            button(t('drafter.addLarger'), () => {
              grading ??= { base: 'M', before: [], after: [] };
              grading.after.push({ name: nextName(grading, false), cells: new Map() });
              render();
            }),
            grading
              ? button(
                  t('drafter.grade'),
                  () => {
                    try {
                      if (mode.kind === 'edit' && run('block.grade', { drafted: mode.drafted, sizes: sizesText(), force: !(table?.asDrafted ?? true) })) close();
                    } catch (e) {
                      fail(e);
                    }
                  },
                  { primary: true },
                )
              : null,
          )
        : null;
    const presets = h(
      'div',
      { class: 'row' },
      field(
        t('drafter.listed'),
        select(
          (['general', 'simple', 'custom'] as const).map((value) => ({ value, label: t(`drafter.list.${value}`) })),
          list.preset,
          (preset) => {
            list.preset = preset;
            keepList(table?.block ?? '', list);
            render();
          },
        ),
      ),
      button(t(list.choosing ? 'drafter.chosen' : 'drafter.choose'), () => {
        list.choosing = !list.choosing;
        render();
      }),
    );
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
      presets,
      sizeHeads,
      h(
        'div',
        { class: 'drafter-head', style: `grid-template-columns: ${columns}` },
        h('span', null, t('drafter.measure')),
        list.choosing ? h('span', null, '') : null,
        h('span', null, grading ? grading.base : t('drafter.value')),
        h('span', null, t('drafter.ofBody')),
        sizes.map((size) => h('span', null, size.name)),
      ),
      h('div', { class: 'drafter-table' }, rows),
      h('div', { class: 'row' }, button(t('drafter.match'), matched, { title: t('drafter.matchHint') })),
      sizeButtons,
      h('div', { class: 'row row-end' }, actions, h('span', { class: 'spacer' }), button(t('common.cancel'), close)),
    );
  };
  read();
  render();
  document.body.appendChild(box);
  (box.querySelector('select, input, button') as HTMLElement | null)?.focus();
}
