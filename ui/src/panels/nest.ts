// Nesting beside the pattern table: the fabrics, what they come to and the pieces, laid or pending; and
// what the inspector shows meanwhile.

import type { App } from '../app';
import { button, field, iconButton, numberField, section, textField, toggle } from '../controls';
import { h, type IconName, icon, setChildren } from '../dom';
import { type Nesting, NEST_TABS } from '../nesting';
import { MARKER, type MarkerRow, production, ROLL_FOLDS } from '../production';
import { keep, type Kept, stock } from '../stock';
import { t } from '../strings';
import { rail, resizer, togglePanel } from './frame';
import { formatLength, lengthField } from './inspector';

const LAYS = ['fabric', '1-way', '2-way', '4-way', 'bias', 'free'] as const;
const LAY_ICONS: Record<(typeof LAYS)[number], IconName> = { fabric: 'fabric', '1-way': 'way1', '2-way': 'way2', '4-way': 'way4', bias: 'wayBias', free: 'wayFree' };
const MOTIFS = ['none', 'along', 'across', 'both'] as const;
const MOTIF_ICONS: Record<(typeof MOTIFS)[number], IconName> = { none: 'close', along: 'motifAlong', across: 'motifAcross', both: 'grid' };

const FOLDS = ['no', 'middle', 'edge'] as const;
const FOLD_ICONS: Record<(typeof FOLDS)[number], IconName> = { no: 'close', middle: 'foldMiddle', edge: 'foldEdge' };

/** One of a few, by their pictures; their names are in the tips. */
function pictures<T extends string>(options: readonly T[], icons: Record<T, IconName>, name: (v: T) => string, value: T, onChange: (v: T) => void, disabled = false): HTMLElement {
  return h('div', { class: 'seg seg-pictures', role: 'group' }, options.map((o) => h('button', { type: 'button', disabled, 'aria-pressed': String(o === value), 'aria-label': name(o), title: name(o), onclick: () => onChange(o) }, icon(icons[o], 18))));
}

/** An outline, small. */
function thumbnail(outline: number[]): SVGSVGElement {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  const xs = outline.filter((_, i) => i % 2 === 0);
  const ys = outline.filter((_, i) => i % 2 === 1);
  const [x0, y1, width, height] = [Math.min(...xs), Math.max(...ys), Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys)];
  const size = Math.max(width, height) * 1.06 || 1;
  svg.setAttribute('viewBox', `${x0 - (size - width) / 2} ${-y1 - (size - height) / 2} ${size} ${size}`);
  svg.setAttribute('class', 'nest-thumb');
  const path = document.createElementNS(ns, 'path');
  path.setAttribute('d', `M${xs.map((x, i) => `${x},${-ys[i]!}`).join('L')}Z`);
  path.setAttribute('vector-effect', 'non-scaling-stroke');
  svg.append(path);
  return svg;
}

export function nestPanel(app: App, nesting: Nesting): HTMLElement {
  const body = h('div', { class: 'panel-body nest-body' });
  const heading = h('h2', { class: 'panel-title' });
  let filter: 'pending' | 'all' = 'all';
  const root = h(
    'aside',
    { class: 'panel panel-left panel-nest' },
    h('div', { class: 'panel-main' }, h('div', { class: 'panel-head' }, heading, h('div', { class: 'tools' }, iconButton('panelLeft', t('frame.hide'), () => togglePanel(app, 'left'), { kbd: 'Tab' }))), body),
    rail(app, 'left', () => [{ icon: 'nest', label: t('layout.nest'), run: () => undefined }]),
    resizer(app, 'left'),
  );
  const tile = (value: string, label: string, title?: string) => h('div', { class: 'nest-tile', title }, h('strong', null, value), h('span', null, label));
  const meter = (share: number, label: string) => h('div', { class: 'nest-meter', role: 'progressbar', 'aria-label': label, 'aria-valuenow': String(Math.round(share * 100)) }, h('span', { style: `width:${Math.round(Math.min(1, share) * 100)}%` }));
  const render = () => {
    heading.textContent = t('layout.nest');
    root.setAttribute('aria-label', t('layout.nest'));
    if (app.ui.layout !== 'nest') return;
    const active = document.activeElement;
    if (active instanceof HTMLInputElement && active.type !== 'checkbox' && body.contains(active)) return;
    const report = nesting.report();
    const g = app.state.garment;
    const p = production(app);
    const m = p.marker ?? MARKER;
    const f = report.fabrics.find((x) => x.fabric === nesting.fabric);
    const rows = report.rows.filter((r) => r.fabric === nesting.fabric);
    const waiting = rows.reduce((s, r) => s + r.wanted - r.placed, 0);
    const listed = filter === 'pending' ? rows.filter((r) => r.placed < r.wanted) : rows;
    const s = app.ui.selection;
    const sizes = (p.sizeGroups ?? []).flatMap((group) => group.sizes);
    const roll = p.rolls?.find((x) => x.fabric === nesting.fabric);
    const layers = f?.layers ?? 1;
    const m2 = (mm2: number) => `${(mm2 / 1e6).toFixed(2)} m²`;
    const piecesTab = () => [
      h(
        'div',
        { class: 'nest-amounts' },
        sizes.length > 0
          ? sizes.map((x) => h('label', { class: 'nest-size' }, h('span', null, x.name), numberField(m.amounts.find((a) => a[0] === x.id)?.[1] ?? 0, { min: 0, max: 1000 }, (count) => app.run('marker.set-amount', { size: x.id, count: Math.round(count) }))))
          : h('label', { class: 'nest-size' }, h('span', null, t('nest.garments')), numberField(m.garments ?? 1, { min: 1, max: 1000 }, (garments) => app.run('marker.settings', { garments: Math.round(garments) }))),
      ),
      h(
        'div',
        { class: 'seg nest-filter', role: 'group' },
        (['all', 'pending'] as const).map((v) => h('button', { type: 'button', 'aria-pressed': String(v === filter), onclick: () => { filter = v; render(); } }, h('span', null, t(v === 'all' ? 'nest.all' : 'nest.waiting')), h('span', { class: 'count' }, String(v === 'all' ? rows.reduce((n, r) => n + r.wanted, 0) : waiting)))),
      ),
      listed.length === 0 ? h('p', { class: 'nest-none' }, rows.length > 0 ? [icon('check', 14), t('nest.done')] : t('nest.none')) : null,
      listed.map((r) => {
        const done = r.placed >= r.wanted;
        const el = h(
          'div',
          {
            class: `list-row nest-row${s?.kind === 'pattern' && s.id === r.pattern ? ' selected' : ''}${done ? ' is-done' : ''}`,
            role: 'button',
            tabindex: 0,
            draggable: !done,
            onclick: () => {
              nesting.chosen = report.pieces.filter((x) => x.pattern === r.pattern && x.fabric === r.fabric && (r.sizeName === '' || x.size === r.sizeName)).map((x) => x.id);
              app.select({ kind: 'pattern', id: r.pattern });
            },
          },
          thumbnail(r.outline),
          h('span', { class: 'nest-name' }, h('span', { class: 'row-name' }, r.sizeName ? `${r.name} ${r.sizeName}` : r.name), h('span', { class: 'nest-dims' }, icon(LAY_ICONS[r.lay === 'fabric' ? (p.rolls?.find((x) => x.fabric === r.fabric)?.ways ?? m.ways) : r.lay], 14, t(`nest.lay.${r.lay}`)), r.motif === 'none' ? null : icon(MOTIF_ICONS[r.motif], 14, t('nest.motif')), `${formatLength(app, r.width)} × ${formatLength(app, r.height)}`), r.noFold ? h('span', { class: 'nest-dims warn' }, t('nest.noFold')) : r.onFold !== 'no' && ((roll?.fold ?? 'open') !== 'open' || (p.folds ?? []).some((x) => x.fabric === r.fabric)) ? h('span', { class: 'nest-dims' }, icon('foldMiddle', 14), t('nest.fold')) : r.with ? h('span', { class: 'nest-dims' }, t('nest.with', { name: r.with })) : r.pairs ? h('span', { class: 'nest-dims' }, t('nest.pairs')) : r.wasted ? h('span', { class: 'nest-dims' }, t('nest.wasted')) : null),
          h('span', { class: 'nest-count' }, `${r.placed}/${r.wanted}`, meter(r.wanted > 0 ? r.placed / r.wanted : 0, r.name)),
          iconButton('plus', t('nest.layOne'), (e) => {
            e.stopPropagation();
            app.run('marker.nest', { fabric: r.fabric, mode: 'pending', pattern: r.pattern, ...(r.size ? { size: r.size } : {}) });
          }, { disabled: done, size: 16 }),
        );
        el.addEventListener('dragstart', (e) => e.dataTransfer?.setData('text/plain', `${r.pattern} ${r.size}`));
        return el;
      }),
    ];
    const scroll = body.scrollTop;
    setChildren(
      body,
      h(
        'div',
        { class: 'nest-fabrics' },
        g.fabrics
          .filter((x) => x.id === nesting.fabric || report.fabrics.some((y) => y.fabric === x.id && y.wanted > 0))
          .map((x) => {
            const of = report.fabrics.find((y) => y.fabric === x.id);
            return h('button', { class: `list-row${x.id === nesting.fabric ? ' selected' : ''}`, type: 'button', onclick: () => nesting.show(x.id) }, h('span', { class: 'swatch', style: `background:${x.color}` }), h('span', { class: 'row-name' }, x.name), h('span', { class: 'row-aux' }, `${of?.placed ?? 0}/${of?.wanted ?? 0}`));
          }),
      ),
      f
        ? h(
            'div',
            { class: 'nest-result' },
            tile(`${((f.length * layers) / 1000).toFixed(2)} m`, t('nest.fabric'), layers > 1 ? `${formatLength(app, f.length)} × ${layers}` : `${formatLength(app, f.length)} × ${formatLength(app, f.width)}`),
            tile(f.placed > 0 ? `${(f.efficiency * 100).toFixed(1)} %` : '–', t('nest.used'), m2(f.pieces)),
            tile(`${f.placed}/${f.wanted}`, t('nest.placed')),
            tile(f.placed > 0 ? m2(f.remnant) : '–', t('nest.waste')),
            meter(f.placed > 0 ? f.efficiency : 0, t('nest.used')),
            report.overlapping.length > 0 ? h('p', { class: 'warn' }, t('nest.over', { count: report.overlapping.length })) : null,
          )
        : null,
      h(
        'div',
        { class: 'tabs', role: 'tablist' },
        NEST_TABS.map((tab) => h('button', { class: 'tab', type: 'button', role: 'tab', 'aria-selected': String(nesting.tab === tab), onclick: () => { nesting.tab = tab; nesting.hand = 'move'; app.setUi({}); } }, h('span', { class: 'tab-name' }, t(`nest.tab.${tab}`)), h('span', { class: 'count' }, String(tab === 'pieces' ? rows.reduce((n, r) => n + r.wanted, 0) : tab === 'bolts' ? 1 + (p.bolts ?? []).filter((b) => b.fabric === nesting.fabric).length : (p.remnants ?? []).filter((x) => x.fabric === nesting.fabric).length)))),
      ),
      ...(nesting.tab === 'pieces' ? piecesTab() : nesting.tab === 'bolts' ? boltsTab(app, nesting) : remnantsTab(app, nesting)),
    );
    body.scrollTop = scroll;
  };
  body.addEventListener('focusout', () => queueMicrotask(render));
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return root;
}

/** The rolls of the fabric: their sizes, whether they are used, and remnants kept from other garments. */
function boltsTab(app: App, nesting: Nesting): HTMLElement[] {
  const p = production(app);
  const fabric = nesting.fabric;
  const own = app.state.garment.fabrics.find((f) => f.id === fabric);
  const f = nesting.report().fabrics.find((x) => x.fabric === fabric);
  const roll = p.rolls?.find((x) => x.fabric === fabric);
  const set = (args: Record<string, unknown>) => app.run('fabric.set-roll', { fabric, ...args });
  const width = roll?.width ?? 1400;
  const length = roll?.length ?? 0;
  const size = (w: number, l: number, onWidth: (v: number) => void, onLength: (v: number) => void) =>
    h('div', { class: 'nest-size-pair' }, lengthField(app, w, { min: 20, max: 10000 }, onWidth), h('span', null, '×'), lengthField(app, l, { min: 0, max: 200000 }, onLength));
  const rect = (w: number, l: number) => [0, 0, w, 0, w, l, 0, l];
  const card = (picture: SVGSVGElement, name: Node, used: boolean, onUsed: (v: boolean) => void, sizes: Node, end: Node | null) =>
    h('div', { class: `nest-card${used ? '' : ' is-off'}` }, picture, h('div', { class: 'nest-name' }, h('div', { class: 'nest-card-head' }, name, end, toggle(used, onUsed, t('nest.use'))), sizes));
  const kept = stock();
  return [
    h(
      'div',
      { class: 'seg nest-filter', role: 'group' },
      ROLL_FOLDS.map((fold) => h('button', { type: 'button', 'aria-pressed': String((roll?.fold ?? 'open') === fold), onclick: () => set({ fold }) }, icon(fold === 'open' ? 'open2' : fold === 'one' ? 'doubled' : 'doubledBoth', 16), h('span', null, t(fold === 'open' ? 'nest.open' : fold === 'one' ? 'nest.doubled' : 'nest.doubledBoth')))),
    ),
    card(
      thumbnail(rect(width, length || width)),
      h('span', { class: 'row-name' }, own?.name ?? ''),
      !(roll?.idle ?? false),
      (used) => set({ idle: !used }),
      size(width, length, (v) => set({ width: v }), (v) => set({ length: v })),
      null,
    ),
    ...(p.bolts ?? [])
      .filter((b) => b.fabric === fabric)
      .map((b) =>
        card(
          thumbnail(b.shape.length > 0 ? b.shape.flat() : rect(b.width, b.length || b.width)),
          textField(b.name, (name) => app.run('bolt.update', { bolt: b.id, name })),
          b.used,
          (used) => app.run('bolt.update', { bolt: b.id, used }),
          b.shape.length > 0 ? h('span', { class: 'nest-dims' }, `${formatLength(app, b.width)} × ${formatLength(app, b.length)}`) : size(b.width, b.length, (v) => app.run('bolt.update', { bolt: b.id, width: v }), (v) => app.run('bolt.update', { bolt: b.id, length: v })),
          iconButton('trash', t('common.delete'), () => app.run('bolt.delete', { bolt: b.id })),
        ),
      ),
    h('div', { class: 'list-foot' }, button(t('nest.addRoll'), () => app.run('bolt.add', { fabric, width, length: f?.available ?? 0 }), { icon: 'plus' })),
    h('h3', { class: 'section-head nest-heading' }, t('nest.stock')),
    ...(kept.length === 0 ? [h('p', { class: 'nest-none' }, t('nest.stockNone'))] : []),
    ...kept.map((k, i) =>
      h(
        'div',
        { class: 'nest-card' },
        thumbnail(k.shape.length > 0 ? k.shape.flat() : rect(k.width, k.length)),
        h('div', { class: 'nest-name' }, h('div', { class: 'nest-card-head' }, h('span', { class: 'row-name' }, k.name)), h('span', { class: 'nest-dims' }, h('span', { class: 'swatch', style: `background:${k.color}` }), `${k.fabric} · ${formatLength(app, k.width)} × ${formatLength(app, k.length)}`)),
        iconButton('plus', t('nest.stockAdd'), () => app.run('bolt.add', { fabric, name: k.name, ...(k.shape.length > 0 ? { shape: k.shape } : { width: k.width, length: k.length }) })),
        iconButton('trash', t('common.delete'), () => {
          keep(kept.filter((_, j) => j !== i));
          app.setUi({});
        }),
      ),
    ),
  ];
}

/** What is left over: found, cut to what is worth keeping, named, and kept. */
function remnantsTab(app: App, nesting: Nesting): HTMLElement[] {
  const list = (production(app).remnants ?? []).filter((r) => r.fabric === nesting.fabric);
  const own = app.state.garment.fabrics.find((f) => f.id === nesting.fabric);
  const laid = (nesting.report().fabrics.find((f) => f.fabric === nesting.fabric)?.placed ?? 0) > 0;
  const ticked = list.filter((r) => nesting.ticked.has(r.id));
  const save = () => {
    const made = app.run<{ bolts: { name: string; width: number; length: number; shape: [number, number][] }[] }>('remnant.keep', { remnants: ticked.map((r) => r.id) });
    if (!made) return;
    const all: Kept[] = [...stock(), ...made.bolts.map((b) => ({ name: b.name, fabric: own?.name ?? '', color: own?.color ?? '#cccccc', width: b.width, length: b.length, shape: b.shape }))];
    app.say(keep(all) ? t('nest.kept', { count: made.bolts.length }) : t('nest.stockFailed'));
  };
  return [
    h('div', { class: 'nest-amounts' }, h('label', { class: 'nest-size' }, h('span', null, t('nest.least')), lengthField(app, nesting.least, { min: 10, max: 5000 }, (v) => { nesting.least = v; })), h('label', { class: 'nest-size' }, h('span', null, t('nest.margin')), lengthField(app, nesting.margin, { min: 0, max: 500 }, (v) => { nesting.margin = v; }))),
    h('div', { class: 'nest-actions' }, button(t('nest.find'), () => nesting.findRemnants(), { icon: 'reset', disabled: !laid })),
    ...(list.length === 0 ? [h('p', { class: 'nest-none' }, t('nest.noRemnants'))] : []),
    ...list.map((r) => {
      const xs = r.shape.map((q) => q[0]);
      const ys = r.shape.map((q) => q[1]);
      const tick = h('input', { type: 'checkbox', checked: nesting.ticked.has(r.id), 'aria-label': r.name, onclick: (e: MouseEvent) => {
        // Before the card hears of it: that draws the list anew, and this box would be gone.
        e.stopPropagation();
        if (tick.checked) nesting.ticked.add(r.id);
        else nesting.ticked.delete(r.id);
        app.setUi({});
      } });
      return h(
        'div',
        { class: `nest-card${nesting.remnant === r.id ? ' selected' : ''}`, onclick: () => { if (nesting.remnant !== r.id) { nesting.remnant = r.id; app.setUi({}); } } },
        tick,
        thumbnail(r.shape.flat()),
        h('div', { class: 'nest-name' }, textField(r.name, (name) => app.run('remnant.rename', { remnant: r.id, name })), h('span', { class: 'nest-dims' }, `${formatLength(app, Math.max(...xs) - Math.min(...xs))} × ${formatLength(app, Math.max(...ys) - Math.min(...ys))}`)),
        iconButton('trash', t('common.delete'), () => app.run('remnant.delete', { remnants: [r.id] })),
      );
    }),
    ...(list.length > 0 ? [h('div', { class: 'nest-actions' }, button(t('nest.keep', { count: ticked.length }), save, { primary: true, disabled: ticked.length === 0 }), button(t('nest.discard'), () => app.run('remnant.delete', { fabric: nesting.fabric })))] : []),
  ];
}

/** Whether the less used options are open. */
let more = false;

/** What the inspector edits while nesting: the piece picked, or the fabric. */
export function nestInspector(app: App, nesting: Nesting): [HTMLElement[], string] {
  const report = nesting.report();
  const g = app.state.garment;
  const p = production(app);
  const m = p.marker ?? MARKER;
  const s = app.ui.selection;
  const x = s && 'pattern' in s ? g.patterns.find((q) => q.id === s.pattern) : s?.kind === 'pattern' ? g.patterns.find((q) => q.id === s.id) : undefined;
  const fabric = g.fabrics.find((f) => f.id === (x?.fabric ?? nesting.fabric));
  const roll = p.rolls?.find((r) => r.fabric === fabric?.id) ?? { width: 1400, selvedge: 0, length: 0, layers: 1, repeat: [0, 0] as [number, number], ways: null, fold: 'open', description: '' };
  const fl = !x && nesting.fold ? (p.folds ?? []).find((f) => f.id === nesting.fold) : undefined;
  if (fl) {
    // Where it crosses the start of the fabric, or its edge when it runs across, and how it leans.
    const [dx, dy] = [fl.to[0] - fl.from[0], fl.to[1] - fl.from[1]];
    const length = Math.hypot(dx, dy);
    const d: [number, number] = dy < 0 || (dy === 0 && dx < 0) ? [-dx / length, -dy / length] : [dx / length, dy / length];
    const along = Math.abs(d[1]) >= Math.abs(d[0]);
    const at = along ? fl.from[0] - (fl.from[1] * d[0]) / d[1] : fl.from[1] - (fl.from[0] * d[1]) / d[0];
    const angle = (Math.atan2(d[0], d[1]) * 180) / Math.PI;
    const moveTo = (at: number, angle: number) => {
      const r = (angle * Math.PI) / 180;
      const o: [number, number] = along ? [at, 0] : [0, at];
      app.run('fold.move', { fold: fl.id, from_x: o[0], from_y: o[1], to_x: o[0] + Math.sin(r) * 1000, to_y: o[1] + Math.cos(r) * 1000 });
    };
    return [
      [
        section(
          t('nest.foldLine'),
          field(t('nest.foldAt'), lengthField(app, Math.round(at * 10) / 10, { min: -100000, max: 100000 }, (v) => moveTo(v, angle))),
          field(t('nest.foldAngle'), numberField(Math.round(angle * 10) / 10, { min: -90, max: 90, step: 0.5, digits: 1, unit: '°' }, (a) => moveTo(at, a))),
          h('div', { class: 'list-foot' }, button(t('common.delete'), () => { app.run('fold.delete', { fold: fl.id }); nesting.pickFold(0); }, { icon: 'trash' })),
        ),
      ],
      t('nest.foldLine'),
    ];
  }
  if (x) {
    const info = p.pieces?.find((q) => q.pattern === x.id);
    const set = (args: Record<string, unknown>) => app.run('pattern.set-info', { patterns: [x.id], ...args });
    const repeats = roll.repeat[0] > 0 || roll.repeat[1] > 0;
    return [
      [
        section(
          t('nest.direction'),
          pictures(LAYS, LAY_ICONS, (v) => t(`nest.lay.${v}`), info?.lay ?? 'fabric', (lay) => set({ lay })),
          field(t('nest.angle'), numberField(info?.layTurn ?? 0, { min: -180, max: 180, unit: '°' }, (lay_turn) => set({ lay_turn }))),
          field(t('nest.lean'), numberField(info?.lean ?? m.lean, { min: 0, max: 45, step: 0.5, digits: 1, unit: '°' }, (lean) => set({ lean })), t('marker.leanHint')),
        ),
        section(
          t('nest.fold'),
          pictures(FOLDS, FOLD_ICONS, (v) => t(`nest.fold.${v}`), info?.onFold ?? 'no', (on_fold) => {
            if (on_fold !== 'edge') return void set({ on_fold });
            const picked = s?.kind === 'edge' && s.pattern === x.id ? s.point : info?.foldEdge;
            if (picked) set({ on_fold, fold_edge: picked });
            else app.say(t('nest.foldPick'));
          }),
          h('p', { class: 'muted' }, t('nest.foldHint')),
        ),
        section(
          t('nest.motif'),
          pictures(MOTIFS, MOTIF_ICONS, (v) => t(`nest.motif.${v}`), info?.motif ?? 'none', (motif) => set({ motif }), !repeats),
          repeats ? null : h('p', { class: 'muted' }, t('nest.motifFirst')),
        ),
        section(
          t('nest.rules'),
          field(t('nest.count'), numberField(x.cutting?.count ?? 1, { min: 0, max: 1000 }, (count) => app.run('pattern.set-cutting', { pattern: x.id, count: Math.round(count) }))),
          field(t('nest.pair'), toggle((info?.mirror ?? 'none') !== 'none', (on) => set({ mirror: on ? 'horizontal' : 'none' }), t('nest.pair'))),
          field(t('cutting.grain'), numberField(x.cutting?.grain ?? 0, { min: -180, max: 180, unit: '°' }, (grain) => app.run('pattern.set-cutting', { pattern: x.id, grain }))),
          field(t('cutting.allowance'), lengthField(app, x.cutting?.allowances[0]?.width ?? 0, { min: 0, max: 200 }, (width) => app.run('edge.set-allowance', { pattern: x.id, width }))),
        ),
      ],
      x.name,
    ];
  }
  if (!fabric) return [[], t('layout.nest')];
  const set = (args: Record<string, unknown>) => app.run('fabric.set-roll', { fabric: fabric.id, ...args });
  const rule = (args: Record<string, unknown>) => app.run('marker.settings', args);
  const flag = (key: 'bundle' | 'bySize' | 'sewingLine' | 'shrink', arg: string) => field(t(`marker.${key}`), toggle(m[key], (v) => rule({ [arg]: v }), t(`marker.${key}`)), t(`marker.${key}Hint`));
  const ways = ['1-way', '2-way', '4-way'] as const;
  const free = report.fabrics.length > 0;
  return [
    free
      ? [
          section(
            t('nest.fabric'),
            field(t('nest.width'), lengthField(app, roll.width, { min: 50, max: 10000 }, (width) => set({ width }))),
            h('div', { class: 'sizes' }, [900, 1100, 1400, 1500, 1600].map((width) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(width === roll.width), onclick: () => set({ width }) }, String(width / 10)))),
            field(t('nest.length'), lengthField(app, roll.length, { min: 0, max: 200000 }, (length) => set({ length })), t('nest.lengthHint')),
            field(t('nest.selvedge'), lengthField(app, roll.selvedge, { min: 0, max: 500 }, (selvedge) => set({ selvedge }))),
            field(t('nest.layers'), numberField(roll.layers, { min: 1, max: 1000 }, (layers) => set({ layers: Math.round(layers) }))),
          ),
          section(t('nest.direction'), pictures(ways, LAY_ICONS, (v) => t(`nest.lay.${v}`), roll.ways ?? m.ways, (v) => set({ ways: v }))),
          section(
            t('nest.design'),
            field(t('nest.repeatAcross'), lengthField(app, roll.repeat[0], { min: 0, max: 5000 }, (repeat_across) => set({ repeat_across }))),
            field(t('nest.repeatAlong'), lengthField(app, roll.repeat[1], { min: 0, max: 5000 }, (repeat_along) => set({ repeat_along }))),
          ),
          section(
            t('nest.rules'),
            field(t('nest.gap'), numberField(m.buffer[0]! + m.buffer[1]!, { min: 0, max: 100, step: 0.5, digits: 1, unit: 'mm' }, (gap) => rule({ buffer: gap / 2 }))),
            field(t('marker.lean'), numberField(m.lean, { min: 0, max: 45, step: 0.5, digits: 1, unit: '°' }, (lean) => rule({ lean })), t('marker.leanHint')),
          ),
          h(
            'details',
            { class: 'nest-more', open: more, ontoggle: (e: Event) => { more = (e.currentTarget as HTMLDetailsElement).open; } },
            h('summary', { class: 'section-head' }, icon('chevron', 12), t('nest.more')),
            flag('bundle', 'bundle'),
            flag('bySize', 'by_size'),
            flag('sewingLine', 'sewing_line'),
            flag('shrink', 'shrink'),
            field(t('nest.quick'), toggle(m.costing, (costing) => rule({ costing }), t('nest.quick'))),
            ...(['left', 'right', 'top', 'bottom'] as const).map((side, i) => field(t(`nest.${side}`), numberField(m.buffer[i]!, { min: 0, max: 200, step: 0.5, digits: 1, unit: 'mm' }, (v) => rule({ [`buffer_${side}`]: v })))),
            field(t('nest.longest'), lengthField(app, m.maxLength, { min: 0, max: 200000 }, (max_length) => rule({ max_length })), t('nest.lengthHint')),
            field(t('nest.across'), toggle(m.across, (across) => rule({ across }), t('nest.across'))),
            field(t('nest.notes'), textField(roll.description, (description) => set({ description }))),
          ),
        ]
      : [],
    fabric.name,
  ];
}
