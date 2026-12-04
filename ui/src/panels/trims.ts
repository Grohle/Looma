// The panels of the trims: the list of styles and of what is on the garment, the card of the trims
// tool, and what the inspector shows of each.

import type { App } from '../app';
import { button, field, iconButton, numberField, section, segmented, select, textField, toggle } from '../controls';
import { h, type IconName } from '../dom';
import type { EdgeRef } from '../engine';
import { safeFileName } from '../host';
import { t } from '../strings';
import {
  type Binding,
  type ButtonStyle,
  type Fastener,
  type HoleStyle,
  type PuckerStyle,
  type Piping,
  itemsOf,
  kindOfPart,
  setTrim,
  type SnapStyle,
  type StitchStyle,
  STYLE_KINDS,
  type StyleKind,
  type StyleSelection,
  stylesOf,
  takeTrimTool,
  TRIM_TOOLS,
  type TrimKind,
  type TrimSelection,
  type ZipStyle,
} from '../trims';
import { formatLength, lengthField, patternName } from './inspector';
import { glueInspector } from './glue';
import { lacingInspector } from './lace';
import { puckerInspector, puckerStyleFields } from './pucker';

type Row = (selected: boolean, onClick: () => void, ...children: (Node | string | null)[]) => HTMLElement;

/** Millimetres with the decimals small things need, whatever the garment's unit. */
function mm(value: number, range: { min: number; max: number }, onCommit: (mm: number) => void, step = 0.1): HTMLElement {
  return numberField(value, { ...range, step, digits: step < 0.1 ? 2 : 1, unit: 'mm' }, onCommit);
}

/** The engine's own names for the default styles, in the language of the interface. */
export function styleName(kind: StyleKind, s: { id: number; name: string }): string {
  return s.id === 0 && s.name.startsWith('Default ') ? t(`trims.default.${kind}`) : s.name;
}

function styleSelect(app: App, kind: StyleKind, value: number, onChange: (id: number) => void): HTMLElement {
  return select(stylesOf(app.state.garment.trims, kind).map((s) => ({ value: s.id, label: styleName(kind, s) })), value, onChange);
}

function colorInput(value: string, label: string, onInput: (color: string) => void): HTMLInputElement {
  const el = h('input', { class: 'color', type: 'color', value, 'aria-label': label, oninput: () => onInput(el.value) });
  return el;
}

/** The tools as buttons that stand together: in the list, and in the card over the table. */
function toolChips(app: App): HTMLElement {
  const now = app.ui.tool === 'trim' ? app.ui.trim.tool : null;
  return h('div', { class: 'row trim-tools' }, TRIM_TOOLS.map((tool) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(tool === now), onclick: () => takeTrimTool(app, tool) }, t(`trimTool.${tool}`))));
}

export function trimCard(app: App): (HTMLElement | null)[] {
  const { tool, fasten, zip, paste, lace } = app.ui.trim;
  return [toolChips(app), h('p', null, paste ? t('trims.pasteHint') : fasten.length > 0 ? t('trims.fastenSecond') : zip ? t('trims.zipSecond') : tool === 'lace' && lace.length > 0 ? t('lace.picked', { count: lace.length }) : t(`trimHelp.${tool}`))];
}

// ---- the list ---------------------------------------------------------------------------------

async function openStyle(app: App, kind: StyleKind, style?: number): Promise<void> {
  try {
    const file = await app.host.openBinary(['looma']);
    if (!file) return;
    const made = app.run<{ style: number }>('trim-style.open', { kind, text: new TextDecoder().decode(file.bytes), ...(style === undefined ? {} : { style }) });
    if (made) app.setUi({ selection: { kind: 'trimStyle', of: kind, id: made.style } });
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

async function saveStyle(app: App, kind: StyleKind, s: { id: number; name: string }): Promise<void> {
  try {
    const file = app.engine.execute<{ text: string; extension: string }>('trim-style.save', { kind, style: s.id });
    const target = await app.host.save(safeFileName(styleName(kind, s), file.extension), file.text);
    if (target) app.say(t('file.saved', { name: target.name }));
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

/** What of the selection a style of a kind can be given to. */
function takers(app: App, kind: StyleKind): number[] {
  const s = app.ui.selection;
  const g = app.state.garment.trims;
  if (s?.kind !== 'trim') return [];
  if (s.of === 'topstitch' || s.of === 'zipper' || s.of === 'puckering') return s.of === kind ? s.ids : [];
  if (s.of !== 'fastener') return [];
  return g.fasteners.filter((f) => s.ids.includes(f.id) && kindOfPart(f.part) === kind).map((f) => f.id);
}

function colorOf(s: object): string {
  return 'color' in s && typeof s.color === 'string' ? s.color : '#cccccc';
}

export function trimsList(app: App, row: Row): (Node | null)[] {
  const g = app.state.garment.trims;
  const s = app.ui.selection;
  const styles = STYLE_KINDS.flatMap((kind) => {
    const given = takers(app, kind);
    const add = () => {
      const made = app.run<{ style: number }>('trim-style.add', { kind });
      if (made) app.setUi({ selection: { kind: 'trimStyle', of: kind, id: made.style }, trim: { ...app.ui.trim, style: { ...app.ui.trim.style, [kind]: made.style } } });
    };
    return [
      h('div', { class: 'list-head' }, h('span', null, t(`trims.styles.${kind}`)), h('span', { class: 'tools' }, iconButton('open', t('trims.openStyle'), () => void openStyle(app, kind)), iconButton('plus', t('trims.addStyle'), add))),
      ...stylesOf(g, kind).map((x) =>
        row(
          s?.kind === 'trimStyle' && s.of === kind && s.id === x.id,
          // The style looked at is the one new trims get.
          () => app.setUi({ selection: { kind: 'trimStyle', of: kind, id: x.id }, trim: { ...app.ui.trim, style: { ...app.ui.trim.style, [kind]: x.id } } }),
          h('span', { class: 'swatch', style: `background:${colorOf(x)}` }),
          h('span', { class: 'row-name' }, styleName(kind, x)),
          h('span', { class: 'row-aux' }, app.ui.trim.style[kind] === x.id ? t('trims.inUse') : ''),
        ),
      ),
      given.length > 0
        ? h(
            'div',
            { class: 'row list-foot' },
            button(t('trims.give', { name: styleName(kind, stylesOf(g, kind).find((x) => x.id === app.ui.trim.style[kind])!) }), () => app.run('trim-style.assign', { kind, style: app.ui.trim.style[kind], items: given })),
            button(t('trims.giveNew'), () => app.run('trim-style.assign-new', { kind, items: given })),
          )
        : null,
    ];
  });
  const item = (of: TrimKind, ids: number[], icon: string, name: string, aux: string) =>
    row(s?.kind === 'trim' && s.of === of && ids.every((id) => s.ids.includes(id)), () => app.setUi({ selection: { kind: 'trim', of, ids } }), h('span', { class: 'swatch', style: `background:${icon}` }), h('span', { class: 'row-name' }, name), h('span', { class: 'row-aux' }, aux));
  const styleOf = (kind: StyleKind, id: number) => stylesOf(g, kind).find((x) => x.id === id) ?? stylesOf(g, kind)[0]!;
  const rows = new Set<number>();
  const onGarment = [
    ...g.fasteners.flatMap((f) => {
      if (f.row) {
        if (rows.has(f.row.group)) return [];
        rows.add(f.row.group);
      }
      const ids = f.row ? g.fasteners.filter((x) => x.row?.group === f.row!.group).map((x) => x.id) : [f.id];
      return [item('fastener', ids, colorOf(styleOf(kindOfPart(f.part), f.style)), ids.length > 1 ? t('trims.rowOf', { count: ids.length, name: t(`part.${f.part}`) }) : t(`part.${f.part}`), patternName(app, f.pattern))];
    }),
    ...g.topstitches.map((x) => item('topstitch', [x.id], colorOf(styleOf('topstitch', x.style)), styleName('topstitch', styleOf('topstitch', x.style)), patternName(app, x.run.pattern))),
    ...g.pipings.map((x) => item('piping', [x.id], app.state.garment.fabrics.find((f) => f.id === x.fabric)?.color ?? '#cccccc', x.name, patternName(app, x.run.pattern))),
    ...g.bindings.map((x) => item('binding', [x.id], app.state.garment.fabrics.find((f) => f.id === x.fabric)?.color ?? '#cccccc', x.name, patternName(app, x.run.pattern))),
    ...g.zippers.map((x) => item('zipper', [x.id], colorOf(styleOf('zipper', x.style)), t('trimTool.zipper'), `${Math.round(x.slider * 100)} %`)),
    ...g.glues.map((x) => item('glue', [x.id], '#888888', x.name, `${patternName(app, x.piece)} → ${patternName(app, x.base)}`)),
    ...g.lacings.map((x) => item('lacing', [x.id], app.state.garment.fabrics.find((f) => f.id === app.state.garment.patterns.find((p) => p.id === x.piece)?.fabric)?.color ?? '#cccccc', x.name, t('lace.count', { count: x.holes.length }))),
    ...g.puckering.map((x) => item('puckering', [x.id], app.state.garment.fabrics.find((f) => f.id === app.state.garment.patterns.find((p) => p.id === x.run.pattern)?.fabric)?.color ?? '#cccccc', x.name, patternName(app, x.run.pattern))),
  ];
  const shown = (what: string, hidden: boolean, label: string) => field(label, toggle(!hidden, (visible) => app.run('trims.show', { what, visible }), label));
  return [
    h('div', { class: 'trim-block' }, toolChips(app)),
    onGarment.length > 0 ? h('div', { class: 'list-head' }, h('span', null, t('trims.onGarment'))) : null,
    ...onGarment,
    ...styles,
    h('div', { class: 'trim-block' }, shown('buttons', g.hideButtons, t('trims.showButtons')), shown('piping', g.hidePiping, t('trims.showPiping')), shown('topstitches-2d', g.hideTopstitches, t('trims.showStitches')), shown('puckering', g.hidePuckering, t('pucker.show')), g.pipings.some((p) => p.hidden) ? button(t('trims.showAllPiping'), () => app.run('piping.show-all')) : null, g.pipings.some((p) => p.active) ? button(t('trims.drapeAllPiping'), () => app.run('piping.refresh')) : null),
  ];
}

// ---- styles -----------------------------------------------------------------------------------

function styleFields(app: App, kind: StyleKind, style: object & { id: number; name: string }): (HTMLElement | null)[] {
  const set = (args: Record<string, unknown>, quiet = false) => app.run(`${kind}-style.update`, { style: style.id, ...args }, quiet);
  const colour = (key: string, value: string, label = t('fabric.color')) => field(label, colorInput(value, label, (c) => set({ [key]: c, gesture: `trim-${key}-${style.id}` }, true)));
  const word = <T extends string>(key: string, options: readonly T[], value: T, label: string, name: (v: T) => string) => field(label, select(options.map((v) => ({ value: v, label: name(v) })), value, (v) => set({ [key]: v })));
  const share = (key: string, value: number, label: string) => field(label, numberField(value * 100, { min: 30, max: 300, unit: '%' }, (v) => set({ [key]: v / 100 })));
  if (kind === 'puckering') return puckerStyleFields(app, style as PuckerStyle);
  if (kind === 'button') {
    const s = style as ButtonStyle;
    return [
      word('shape', ['flat', 'rimmed', 'dome', 'square', 'toggle'] as const, s.shape, t('trims.shape'), (v) => t(`buttonShape.${v}`)),
      field(t('trims.width'), mm(s.width, { min: 3, max: 100 }, (width) => set({ width }))),
      field(t('trims.ligne'), numberField(s.width / 0.635, { min: 5, max: 157, step: 1, digits: 1, unit: 'L' }, (ligne) => set({ ligne })), t('trims.ligneHint')),
      field(t('trims.thickness'), mm(s.thickness, { min: 0.5, max: 40 }, (thickness) => set({ thickness }))),
      field(t('trims.holes'), segmented([{ value: '4', label: '4' }, { value: '2', label: '2' }, { value: '0', label: t('trims.shank') }], String(s.holes), (v) => set({ holes: Number(v) }))),
      s.holes === 4 ? word('thread', ['cross', 'parallel', 'square'] as const, s.thread, t('trims.thread'), (v) => t(`thread.${v}`)) : null,
      colour('color', s.color),
      field(t('trims.shine'), numberField(s.shine * 100, { min: 0, max: 100, unit: '%' }, (v) => set({ shine: v / 100 }))),
      field(t('trims.sameThread'), toggle(s.threadColor === null, (same_thread) => set({ same_thread }), t('trims.sameThread'))),
      s.threadColor === null ? null : colour('thread_color', s.threadColor, t('trims.threadColor')),
      field(t('trims.weight'), numberField(s.weight, { min: 0, max: 200, step: 0.1, digits: 1, unit: 'g' }, (weight) => set({ weight })), t('trims.weightHint')),
      field(t('trims.link'), toggle(s.link, (link) => set({ link }), t('trims.link')), t('trims.linkHint')),
      field(t('trims.item'), textField(s.item, (item) => set({ item }))),
    ];
  }
  if (kind === 'buttonhole') {
    const s = style as HoleStyle;
    return [
      word('shape', ['straight', 'rounded', 'keyhole'] as const, s.shape, t('trims.shape'), (v) => t(`holeShape.${v}`)),
      field(t('trims.size'), mm(s.size, { min: 3, max: 100 }, (size) => set({ size }))),
      field(t('trims.band'), mm(s.band, { min: 0.5, max: 10 }, (band) => set({ band }))),
      colour('color', s.color),
    ];
  }
  if (kind === 'snap') {
    const s = style as SnapStyle;
    return [
      field(t('trims.width'), mm(s.width, { min: 4, max: 40 }, (width) => set({ width })), t('trims.snapHint')),
      field(t('trims.spacing'), mm(s.spacing, { min: 0, max: 10 }, (spacing) => set({ spacing }))),
      colour('color', s.color),
      field(t('trims.weight'), numberField(s.weight, { min: 0, max: 200, step: 0.1, digits: 1, unit: 'g' }, (weight) => set({ weight })), t('trims.weightHint')),
      field(t('trims.item'), textField(s.item, (item) => set({ item }))),
    ];
  }
  if (kind === 'topstitch') {
    const s = style as StitchStyle;
    const unit = threadUnit;
    return [
      field(
        t('trims.preset'),
        select([...(s.preset ? [] : [{ value: '', label: t('trims.custom') }]), ...(['single', 'offset-0', 'pick', 'zigzag', 'overlock', 'buttonhole', 'bar-tack'] as const).map((v) => ({ value: v as string, label: t(`stitchPreset.${v}`) }))], s.preset ?? '', (preset) => preset && set({ preset })),
      ),
      word('stitch', ['run', 'zigzag', 'overlock', 'bars'] as const, s.kind, t('trims.stitch'), (v) => t(`stitchKind.${v}`)),
      field(t('trims.stitchLength'), mm(s.length, { min: 0.3, max: 50 }, (length) => set({ length }))),
      field('SPI', numberField(25.4 / (s.length + s.space), { min: 1, max: 80, step: 0.5, digits: 1 }, (spi) => set({ spi })), t('trims.spiHint')),
      field(t('trims.space'), mm(s.space, { min: -20, max: 100 }, (space) => set({ space }))),
      field(
        t('trims.threadThickness'),
        h(
          'div',
          { class: 'row' },
          numberField(fromMm(s.thread, unit), { min: 0.01, max: 10000, step: unit === 'mm' ? 0.05 : 1, digits: unit === 'mm' ? 2 : 0 }, (thread) => set({ thread, thread_unit: unit })),
          select((['mm', 'tex', 'tkt', 'nm', 'den'] as const).map((v) => ({ value: v, label: v === 'mm' ? v : v[0]!.toUpperCase() + v.slice(1) })), unit, (v) => {
            threadUnit = v;
            app.setUi({});
          }),
        ),
      ),
      s.kind === 'run' ? null : field(t('trims.stitchWidth'), mm(s.width, { min: 0.5, max: 30 }, (width) => set({ width }))),
      field(t('trims.rows'), numberField(s.rows, { min: 1, max: 10 }, (rows) => set({ rows: Math.round(rows) }))),
      s.rows > 1 ? field(t('trims.gap'), mm(s.gap, { min: 0.2, max: 100 }, (gap) => set({ gap }))) : null,
      field(t('trims.offset'), mm(s.offset, { min: 0, max: 200 }, (offset) => set({ offset }))),
      word('face', ['front', 'back', 'both'] as const, s.face, t('trims.face'), (v) => t(`face.${v}`)),
      colour('color', s.color),
    ];
  }
  const s = style as ZipStyle;
  return [
    word('teeth', ['plastic', 'nylon', 'metal'] as const, s.teeth, t('trims.teeth'), (v) => t(`teeth.${v}`)),
    field(t('trims.gauge'), segmented(['3', '5', '8', '10'].map((v) => ({ value: v, label: `#${v}` })), String(Math.round(s.gauge)), (v) => set({ gauge: Number(v) }))),
    field(t('trims.tape'), mm(s.tape, { min: 5, max: 50 }, (tape) => set({ tape }))),
    share('slider_size', s.slider, t('trims.slider')),
    share('puller_size', s.puller, t('trims.puller')),
    share('stopper_size', s.stopper, t('trims.stopper')),
    colour('color', s.color),
    colour('tape_color', s.tapeColor, t('trims.tapeColor')),
    colour('pull_color', s.pullColor, t('trims.pullColor')),
    field(t('trims.item'), textField(s.item, (item) => set({ item }))),
    field(t('trims.supplier'), textField(s.supplier, (supplier) => set({ supplier }))),
    // What each part weighs on the cloth, and what it is called.
    ...(['slider', 'puller', 'stopper'] as const).map((part, k) =>
      field(t(`trims.weightOf.${part}`), numberField(s.weights[k]!, { min: 0, max: 200, step: 0.1, digits: 1, unit: 'g' }, (v) => set({ [`${part}_weight`]: v }))),
    ),
    ...(['tape', 'teeth', 'slider', 'puller', 'stopper'] as const).map((part, k) => field(t(`trims.nameOf.${part}`), textField(s.parts[k]!, (v) => set({ [`${part}_name`]: v })))),
  ];
}

/** How much the lengthen buttons add, for this visit. */
let zipStep = 10;

type ThreadUnit = 'mm' | 'tex' | 'tkt' | 'nm' | 'den';
/** The unit threads are shown in, for this visit. */
let threadUnit: ThreadUnit = 'mm';

/** The thread number of a thickness: the engine's `thread_thickness` read backwards. */
function fromMm(thickness: number, unit: ThreadUnit): number {
  const tex = (thickness * thickness * Math.PI * 0.6 * 1.38) / 4e-3;
  return { mm: thickness, tex, tkt: 3000 / tex, nm: 1000 / tex, den: tex * 9 }[unit];
}

function styleInspector(app: App, s: StyleSelection): HTMLElement[] {
  const kind = s.of;
  const style = stylesOf(app.state.garment.trims, kind).find((x) => x.id === s.id);
  if (!style) return [];
  const args = { kind, style: s.id };
  return [
    section(t(`trims.styles.${kind}`), field(t('common.name'), textField(styleName(kind, style), (name) => app.run(`${kind}-style.update`, { style: s.id, name }))), h('p', { class: 'muted' }, t('trims.styleHint'))),
    section(t('trims.look'), ...styleFields(app, kind, style)),
    section(
      t('common.actions'),
      h(
        'div',
        { class: 'row' },
        button(t('trims.copyStyle'), () => {
          const made = app.run<{ style: number }>('trim-style.copy', args);
          if (made) app.setUi({ selection: { kind: 'trimStyle', of: kind, id: made.style } });
        }, { icon: 'duplicate' }),
        button(t('trims.resetStyle'), () => app.run('trim-style.reset', args), { icon: 'reset' }),
        button(t('trims.saveStyle'), () => void saveStyle(app, kind, style), { icon: 'save' }),
        button(t('trims.replaceStyle'), () => void openStyle(app, kind, s.id), { icon: 'open' }),
        button(t('common.delete'), () => app.run('trim-style.delete', args), { icon: 'trash', disabled: s.id === 0 }),
        button(t('trims.deleteUnused'), () => app.run('trim-style.delete', { kind, unused: true })),
      ),
    ),
  ];
}

// ---- what is on the garment -------------------------------------------------------------------

function fasteners(app: App, ids: number[]): HTMLElement[] {
  const g = app.state.garment;
  const all = g.trims.fasteners.filter((f) => ids.includes(f.id));
  const f: Fastener | undefined = all[0];
  if (!f) return [];
  const args = { fasteners: ids };
  const set = (more: Record<string, unknown>) => app.run('fastener.update', { ...args, ...more });
  const piece = g.patterns.find((p) => p.id === f.pattern);
  const shape = g.patterns.length > 0 ? (app.state.shapes.find((x) => x.pattern === f.pattern)?.edges.flat() ?? []) : [];
  const [x0, y0] = [Math.min(...shape.filter((_, i) => i % 2 === 0)), Math.min(...shape.filter((_, i) => i % 2 === 1))];
  const held = all.some((x) => x.fastenedTo !== null || g.trims.fasteners.some((y) => y.fastenedTo === x.id));
  const oneKind = all.every((x) => kindOfPart(x.part) === kindOfPart(f.part));
  const { measure } = app.ui.trim;
  const copy = (opposite: boolean) => {
    const made = app.run<{ fasteners: number[] }>('fastener.duplicate-symmetric', { ...args, opposite });
    if (made) app.setUi({ selection: { kind: 'trim', of: 'fastener', ids: made.fasteners } });
  };
  return [
    section(
      all.length > 1 ? t('trims.chosen', { count: all.length }) : t(`part.${f.part}`),
      h('p', { class: 'muted' }, t('point.of', { name: piece?.name ?? '?' })),
      oneKind ? field(t('trims.style'), styleSelect(app, kindOfPart(f.part), f.style, (style) => set({ style }))) : null,
      f.row ? h('div', { class: 'row' }, h('span', { class: 'muted' }, t('trims.inRow')), button(t('trims.unlink'), () => app.run('fastener.unlink', args))) : null,
      f.row || all.length > 1 ? null : field(t('trims.fromLeft'), lengthField(app, f.at[0] - x0, { min: 0, max: 10000 }, (left) => app.run('fastener.move', { ...args, left }))),
      f.row || all.length > 1 ? null : field(t('trims.fromBottom'), lengthField(app, f.at[1] - y0, { min: 0, max: 10000 }, (down) => app.run('fastener.move', { ...args, down }))),
      field(t('trims.angle'), numberField(f.angle, { min: -360, max: 360, unit: '°' }, (angle) => set({ angle }))),
      field(f.part === 'button' ? t('trims.threadLength') : t('trims.lift'), mm(f.lift, { min: -5, max: 50 }, (lift) => set({ lift }))),
      f.part === 'buttonhole' ? field(t('trims.bind'), numberField(f.bind * 100, { min: 0, max: 100, unit: '%' }, (bind) => set({ bind })), t('trims.bindHint')) : null,
      field(t('trims.back'), toggle(f.back, (back) => set({ back }), t('trims.back'))),
      field(t('trims.active'), toggle(f.active, (active) => set({ active }), t('trims.active')), t('trims.activeHint')),
      field(t('trims.frozen'), toggle(f.frozen, (frozen) => set({ frozen }), t('trims.frozen')), t('trims.frozenHint')),
    ),
    section(
      t('trims.fastening'),
      held
        ? h('div', { class: 'row' }, h('span', { class: 'readout' }, t('trims.fastened')), button(t('trims.unfasten'), () => app.run('fastener.unfasten', args)))
        : h('div', { class: 'row' }, h('span', { class: 'muted' }, t('trims.loose')), button(t('trimTool.fasten'), () => app.setUi({ tool: 'trim', trim: { ...app.ui.trim, tool: 'fasten', fasten: all.filter((x) => x.part === f.part).map((x) => x.id) } }))),
      h('p', { class: 'muted' }, t('trims.layerHint')),
    ),
    all.length > 1
      ? section(
          t('trims.arrange'),
          h('div', { class: 'row' }, (['left', 'center', 'right', 'top', 'middle', 'bottom'] as const).map((to) => button(t(`align.${to}`), () => app.run('fastener.align', { ...args, to })))),
          all.length > 2 ? h('div', { class: 'row' }, button(t('align.across'), () => app.run('fastener.distribute', { ...args, axis: 'horizontal' })), button(t('align.down'), () => app.run('fastener.distribute', { ...args, axis: 'vertical' }))) : null,
        )
      : section(
          t('trims.measures'),
          h('div', { class: 'row' }, (['left', 'right', 'up', 'down'] as const).map((side) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(measure[side]), onclick: () => setTrim(app, { measure: { ...measure, [side]: !measure[side] } }) }, t(`trimSide.${side}`)))),
        ),
    section(
      t('common.actions'),
      h(
        'div',
        { class: 'row' },
        button(t('trims.copy'), () => app.setUi({ tool: 'trim', trim: { ...app.ui.trim, paste: { ids, mirror: false } } }), { icon: 'duplicate' }),
        button(t('trims.copyMirror'), () => app.setUi({ tool: 'trim', trim: { ...app.ui.trim, paste: { ids, mirror: true } } }), { icon: 'flip' }),
        button(t('trims.toMirror'), () => copy(false)),
        button(t('trims.toMirrorOpposite'), () => copy(true)),
        button(t('trims.convert'), () => app.run('fastener.convert', args)),
        button(t('trims.flip'), () => app.run('fastener.flip', args)),
        button(t('common.delete'), () => app.run('fastener.delete', args), { icon: 'trash' }),
      ),
    ),
  ];
}

/** How long the line of a trim is, as the engine drew it. */
function lineLength(app: App, kind: TrimKind, id: number): number {
  const flat = app.state.trimLines.find((x) => x.kind === kind && x.id === id)?.lines[0] ?? [];
  let total = 0;
  for (let i = 2; i + 1 < flat.length; i += 2) total += Math.hypot(flat[i]! - flat[i - 2]!, flat[i + 1]! - flat[i - 1]!);
  return total;
}

function itemInspector(app: App, s: TrimSelection): HTMLElement[] {
  const g = app.state.garment;
  const fabrics = g.fabrics.map((f) => ({ value: f.id, label: f.name }));
  const id = s.ids[0]!;
  if (s.of === 'puckering') return puckerInspector(app, s);
  if (s.of === 'glue') return glueInspector(app, s);
  if (s.of === 'lacing') return lacingInspector(app, s);
  if (s.of === 'topstitch') {
    const x = g.trims.topstitches.find((y) => y.id === id);
    if (!x) return [];
    const args = { topstitches: s.ids };
    const set = (more: Record<string, unknown>) => app.run('topstitch.update', { ...args, ...more });
    const inner = !g.patterns.find((p) => p.id === x.run.pattern)?.points.some((p) => p.id === x.run.from);
    const ends = (side: 0 | 1, key: string, label: string) => field(label, toggle(x.extend[side], (on) => set({ [key]: on }), label), t('trims.extendHint'));
    return [
      section(
        s.ids.length > 1 ? t('trims.chosen', { count: s.ids.length }) : t('trimTool.topstitch'),
        h('p', { class: 'muted' }, t('point.of', { name: patternName(app, x.run.pattern) })),
        field(t('trims.style'), styleSelect(app, 'topstitch', x.style, (style) => set({ style }))),
        field(t('trims.corner'), segmented([{ value: 'square', label: t('corner.square') }, { value: 'curved', label: t('corner.curved') }], x.corner, (corner) => set({ corner }))),
        ends(0, 'extend_start', t('trims.extendStart')),
        ends(1, 'extend_end', t('trims.extendEnd')),
        inner ? field(t('trims.otherSide'), toggle(x.otherSide, (other_side) => set({ other_side }), t('trims.otherSide'))) : null,
        field(t('trims.lift'), mm(x.lift, { min: -5, max: 50 }, (lift) => set({ lift }))),
      ),
      section(
        t('common.actions'),
        h(
          'div',
          { class: 'row' },
          button(t('trims.same'), () => app.setUi({ selection: { kind: 'trim', of: 'topstitch', ids: app.engine.execute<{ topstitches: number[] }>('topstitch.same', { topstitch: id }).topstitches } })),
          button(t('trims.giveNew'), () => app.run('trim-style.assign-new', { kind: 'topstitch', items: s.ids })),
          button(t('common.delete'), () => app.run('topstitch.delete', args), { icon: 'trash' }),
        ),
      ),
    ];
  }
  if (s.of === 'zipper') {
    const z = g.trims.zippers.find((y) => y.id === id);
    if (!z) return [];
    const set = (more: Record<string, unknown>, quiet = false) => app.run('zipper.update', { zipper: id, ...more }, quiet);
    const length = lineLength(app, 'zipper', id);
    const on = (key: string, value: boolean, label: string, hint?: string) => field(label, toggle(value, (v) => set({ [key]: v }), label), hint);
    return [
      section(
        t('trimTool.zipper'),
        h('p', { class: 'sentence' }, `${patternName(app, z.a.pattern)} ↔ ${patternName(app, z.b.pattern)}`),
        field(t('trims.style'), styleSelect(app, 'zipper', z.style, (style) => set({ style }))),
        on('fasten', z.slider === 1, t('trims.closed')),
        field(t('trims.position'), numberField(z.slider, { min: 0, max: 1, step: 0.05, digits: 2 }, (slider) => set({ slider })), t('trims.positionHint')),
        field(t('edge.length'), lengthField(app, length, { min: 1, max: 10000 }, (v) => set({ length: v }))),
        on('reverse', z.reverse, t('trims.reverse')),
        on('other_side', z.otherSide, t('trims.keeper'), t('trims.keeperHint')),
        on('flip', z.flip, t('trims.twisted'), t('trims.twistedHint')),
        on('active', z.active, t('trims.active'), t('trims.zipActiveHint')),
        on('frozen', z.frozen, t('trims.frozen'), t('trims.zipFrozenHint')),
        h('p', { class: 'muted' }, t('trims.zipHint')),
      ),
      section(
        t('trims.hardware'),
        ...([['slider', 'trims.showSlider'], ['puller', 'trims.showPuller'], ['stoppers', 'trims.showStoppers']] as const).map(([part, key], k) => {
          const label = t(key);
          return field(label, toggle(!z.hide[k], (shown) => set({ [`hide_${part}`]: !shown }), label));
        }),
      ),
      section(
        t('trims.lengthen'),
        field(t('trims.lengthenBy'), lengthField(app, zipStep, { min: -1000, max: 1000 }, (v) => {
          zipStep = v;
        })),
        h('div', { class: 'row' }, button(t('trims.atStart'), () => set({ extend: zipStep, at: 'start' })), button(t('trims.atEnd'), () => set({ extend: zipStep, at: 'end' }))),
      ),
      section(
        t('common.actions'),
        h(
          'div',
          { class: 'row' },
          button(t('trims.giveNew'), () => app.run('trim-style.assign-new', { kind: 'zipper', items: [id] })),
          button(t('trims.zipToMirror'), () => {
            const made = app.run<{ zipper: number }>('zipper.copy-symmetric', { zipper: id });
            if (made) app.setUi({ selection: { kind: 'trim', of: 'zipper', ids: [made.zipper] } });
          }),
          button(t('common.delete'), () => app.run('zipper.delete', { zipper: id }), { icon: 'trash' }),
        ),
      ),
    ];
  }
  const piping = s.of === 'piping' ? g.trims.pipings.find((y) => y.id === id) : undefined;
  const binding = s.of === 'binding' ? g.trims.bindings.find((y) => y.id === id) : undefined;
  const x = piping ?? binding;
  if (!x) return [];
  const kind = piping ? 'piping' : 'binding';
  const set = (more: Record<string, unknown>) => app.run(`${kind}.update`, { [kind]: id, ...more });
  return [
    section(
      t(`trimTool.${kind}`),
      field(t('common.name'), textField(x.name, (name) => set({ name }))),
      piping ? field(t('trims.item'), textField(piping.item, (item) => set({ item }))) : null,
      field(t('trims.lineLength'), h('span', { class: 'readout' }, formatLength(app, lineLength(app, kind, id)))),
      binding ? field(t('trims.cover'), segmented((['under', 'over', 'both'] as const).map((v) => ({ value: v, label: t(`cover.${v}`) })), binding.cover, (cover) => set({ cover }))) : null,
      field(t('trims.width'), mm(x.width, piping ? { min: 0.5, max: 30 } : { min: 1, max: 50 }, (width) => set({ width }))),
      field(t('pattern.fabric'), select(fabrics, x.fabric, (fabric) => set({ fabric }))),
      field(t('trims.fineness'), mm(x.fineness, { min: 1, max: 50 }, (fineness) => set({ fineness }))),
      piping ? field(t('trims.capped'), toggle(piping.capped, (capped) => set({ capped }), t('trims.capped'))) : null,
      piping ? field(t('trims.hidden'), toggle(piping.hidden, (hidden) => set({ hidden }), t('trims.hidden'))) : null,
      binding ? field(t('trimTool.topstitch'), toggle(binding.topstitch !== null, (topstitch) => set({ topstitch }), t('trimTool.topstitch'))) : null,
      binding && binding.topstitch !== null ? field(t('trims.style'), styleSelect(app, 'topstitch', binding.topstitch, (style) => set({ style }))) : null,
    ),
    stripSection(app, kind, x, set),
    section(t('common.actions'), h('div', { class: 'row' }, button(t('common.delete'), () => app.run(`${kind}.delete`, { [kind]: id }), { icon: 'trash' }))),
  ];
}

/** What a piping or a binding is to the simulation: a strip of its fabric sewn on, or only drawn. */
function stripSection(app: App, kind: 'piping' | 'binding', x: Piping | Binding, set: (more: Record<string, unknown>) => void): HTMLElement {
  const binding = kind === 'binding' ? (x as Binding) : null;
  const grain = binding ? (binding.grain === 45 ? 'bias' : binding.grain === 0 ? 'warp' : 'custom') : 'bias';
  const again = kind === 'piping' ? () => app.run('piping.refresh', { piping: x.id }) : () => app.run('binding.reset', { binding: x.id });
  return section(
    t('trims.toCloth'),
    field(t('trims.active'), toggle(x.active, (active) => set({ active }), t('trims.active')), t('trims.stripHint')),
    field(t('trims.frozen'), toggle(x.frozen, (frozen) => set({ frozen }), t('trims.frozen')), t('trims.stripFrozenHint')),
    binding ? field(t('trims.stripLength'), numberField(binding.length * 100, { min: 50, max: 200, digits: 0, unit: '%' }, (length) => set({ length })), t('trims.stripLengthHint')) : null,
    binding ? field(t('trims.stripLengthValue'), lengthField(app, binding.length * lineLength(app, 'binding', x.id), { min: 1, max: 10000 }, (v) => set({ length_mm: v }))) : null,
    binding
      ? field(
          t('trims.grain'),
          segmented(
            (['bias', 'warp', 'custom'] as const).map((v) => ({ value: v, label: t(`trims.grain.${v}`) })),
            grain,
            (v) => {
              if (v !== 'custom') set({ grain: v === 'bias' ? 45 : 0 });
            },
          ),
        )
      : null,
    binding ? field(t('trims.grainAngle'), numberField(binding.grain, { min: -90, max: 90, digits: 0, unit: '°' }, (v) => set({ grain: v })), t('trims.grainHint')) : null,
    binding ? field(t('trims.stripGap'), mm(binding.gap, { min: 0, max: 10 }, (gap) => set({ gap })), t('trims.stripGapHint')) : null,
    h('div', { class: 'row' }, button(kind === 'piping' ? t('trims.drapeAgain') : t('trims.putBack'), again, { disabled: !x.active })),
  );
}

export function trimInspector(app: App, s: TrimSelection | StyleSelection): [HTMLElement[], string] {
  if (s.kind === 'trimStyle') return [styleInspector(app, s), t(`trims.styles.${s.of}`)];
  const there = itemsOf(app.state.garment.trims, s.of);
  if (!s.ids.some((id) => there.some((x) => x.id === id))) return [[], t('left.trims')];
  return [s.of === 'fastener' ? fasteners(app, s.ids) : itemInspector(app, s), t('left.trims')];
}

// ---- an edge ----------------------------------------------------------------------------------

/** What a row of buttons along an edge is made with: kept between one edge and the next. */
const ROW = { part: 'button' as Fastener['part'], type: 'distribute' as 'distribute' | 'start', count: 5, start: 15, end: 15, interval: 80, inset: 15, reverse: false };

export function edgeTrims(app: App, ref: EdgeRef): HTMLElement {
  const along = (kind: 'topstitch' | 'piping' | 'binding', around: boolean, icon: IconName | null) =>
    button(around ? t(`trimAround.${kind}`) : t(`trimTool.${kind}`), () => {
      const made = app.run<Record<string, number>>(`${kind}.add`, { ...ref, around, ...(kind === 'topstitch' ? { style: app.ui.trim.style.topstitch } : {}) });
      if (made) app.setUi({ selection: { kind: 'trim', of: kind, ids: [made[kind]!] } });
    }, icon ? { icon } : {});
  const keep = <K extends keyof typeof ROW>(key: K) => (value: (typeof ROW)[K]) => {
    ROW[key] = value;
    app.setUi({});
  };
  const measure = (key: 'start' | 'end' | 'interval' | 'inset', label: string) => field(label, lengthField(app, ROW[key], { min: 0, max: 5000 }, keep(key)));
  const add = () => {
    const { part, type, count, start, end, interval, inset, reverse } = ROW;
    const made = app.run<{ fasteners: number[] }>('fastener.add-row', { ...ref, part, type, count, start, ...(type === 'distribute' ? { end } : { interval }), inset, reverse, style: app.ui.trim.style[kindOfPart(part)] });
    if (made) app.setUi({ selection: { kind: 'trim', of: 'fastener', ids: made.fasteners } });
  };
  return section(
    t('left.trims'),
    h('div', { class: 'row' }, along('topstitch', false, 'sew'), along('piping', false, null), along('binding', false, null)),
    h('div', { class: 'row' }, along('topstitch', true, null), along('piping', true, null), along('binding', true, null)),
    field(t('trims.rowPart'), select((['button', 'buttonhole', 'stud', 'socket'] as const).map((v) => ({ value: v, label: t(`part.${v}`) })), ROW.part, keep('part'))),
    field(t('trims.rowType'), segmented([{ value: 'distribute', label: t('rowType.distribute') }, { value: 'start', label: t('rowType.start') }], ROW.type, keep('type'))),
    field(t('trims.count'), numberField(ROW.count, { min: 1, max: 500 }, (v) => keep('count')(Math.round(v)))),
    measure('start', t('trims.rowStart')),
    ROW.type === 'distribute' ? measure('end', t('trims.rowEnd')) : measure('interval', t('trims.interval')),
    measure('inset', t('trims.inset')),
    field(t('trims.rowReverse'), toggle(ROW.reverse, keep('reverse'), t('trims.rowReverse'))),
    h('div', { class: 'row' }, button(t('trims.addRow'), add, { icon: 'plus' })),
  );
}
