// The garment's table of sizes: several sizes of a sizing standard at once, the mannequin kept under a
// label, or a table from a spreadsheet; a click puts the mannequin in a size.

import type { App } from '../app';
import { button, field, iconButton, select } from '../controls';
import { h } from '../dom';
import { loadFile } from '../mannequin';
import { t } from '../strings';
import { formatLength, lengthField } from './inspector';

export interface SizeRow {
  label: string;
  body: 'female' | 'male';
  height: number;
  bust: number;
  waist: number;
  hip: number;
  inseam: number;
}

const COLUMNS = ['height', 'bust', 'waist', 'hip', 'inseam'] as const;

/** The standard last chosen here. */
let standard = '';

export function sizeTable(app: App): (Node | null)[] {
  const av = app.state.garment.avatar;
  const rows: SizeRow[] = av.figure?.table ?? [];
  const wears = (r: SizeRow) => !av.imported && r.body === av.body && COLUMNS.every((k) => r[k] === av[k]);
  const worn = rows.find(wears);
  const standards = app.standards;
  const chosen = standards.find((s) => s.key === standard) ?? standards.find((s) => s.body === av.body) ?? standards[0];
  const number = (mm: number) => formatLength(app, mm).replace(/ .*/, '');
  const table = rows.length
    ? h(
        'div',
        { class: 'size-table-wrap' },
        h(
          'table',
          { class: 'size-table' },
          h('thead', null, h('tr', null, h('th', null, t('table.size')), COLUMNS.map((k) => h('th', null, t(`avatar.${k}`))), h('th', null))),
          h(
            'tbody',
            null,
            rows.map((r) =>
              h(
                'tr',
                { class: wears(r) ? 'worn' : '', 'data-size': r.label },
                h('td', null, h('button', { class: 'chip', type: 'button', 'aria-pressed': String(wears(r)), title: t('table.wear'), onclick: () => app.run('avatar.wear', { size: r.label }) }, r.label)),
                COLUMNS.map((k) => h('td', { class: 'num' }, number(r[k]))),
                h('td', null, iconButton('close', t('table.remove'), () => app.run('avatar.table-remove', { size: r.label }), { size: 12 })),
              ),
            ),
          ),
        ),
      )
    : h('p', { class: 'muted' }, t('table.empty'));
  return [
    table,
    rows.length ? h('p', { class: 'muted' }, t('table.unit', { unit: app.state.garment.unit })) : null,
    ...(worn
      ? [
          h('h4', { class: 'fold-head' }, t('table.editing', { size: worn.label })),
          ...COLUMNS.map((k) =>
            field(
              t(`avatar.${k}`),
              lengthField(app, worn[k], k === 'height' ? { min: 1200, max: 2200 } : k === 'inseam' ? { min: 400, max: 1200 } : { min: 300, max: 2000 }, (v) => app.run('avatar.table-set', { size: worn.label, [k]: v })),
            ),
          ),
        ]
      : []),
    field(
      t('avatar.standard'),
      select(
        standards.map((s) => ({ value: s.key, label: app.label(s.name) })),
        chosen?.key ?? '',
        (key) => {
          standard = key;
          app.setUi({});
        },
      ),
    ),
    h(
      'div',
      { class: 'row' },
      button(t('table.addAll'), () => chosen && app.run('avatar.table-add', { standard: chosen.key }), { icon: 'plus', disabled: !chosen }),
      button(t('table.keep'), () => app.run('avatar.table-add', {}), { icon: 'pin', disabled: av.imported }),
    ),
    h(
      'div',
      { class: 'row' },
      button(t('pose.open'), () => void loadFile(app, 'csv', 'avatar.load-table'), { icon: 'open' }),
      button(t('pose.save'), () => void app.saveResult('avatar.table'), { icon: 'save', disabled: !rows.length }),
      rows.length ? button(t('table.clear'), () => app.run('avatar.table-remove')) : null,
    ),
    h('p', { class: 'muted' }, t('table.hint')),
  ];
}
