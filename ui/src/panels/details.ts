// The panels of the finished details: the list of paint styles and of what is on the garment, the
// card of the details tool, and what the inspector shows of each.

import type { App } from '../app';
import { button, field, iconButton, numberField, section, segmented, select, textField, toggle } from '../controls';
import { h } from '../dom';
import type { InnerData, PatternData } from '../engine';
import {
  type BondPreset,
  type Bond,
  DETAIL_TOOLS,
  type DetailSelection,
  type EdgePaint,
  type PaintStyleData,
  type PaintStyleSelection,
  type SeamTape,
  type TapeEnd,
  type TapePreset,
  chosenPaintStyle,
  paintStyleOf,
  pickDetailId,
  setDetail,
  takeDetailTool,
} from '../details';
import { safeFileName } from '../host';
import { t } from '../strings';
import { formatLength, lengthField, patternName } from './inspector';

type Row = (selected: boolean, onClick: () => void, ...children: (Node | string | null)[]) => HTMLElement;

/** Millimetres with the decimals small things need, whatever the garment's unit. */
function mm(value: number, range: { min: number; max: number }, onCommit: (mm: number) => void, step = 0.1): HTMLElement {
  return numberField(value, { ...range, step, digits: step < 0.1 ? 2 : 1, unit: 'mm' }, onCommit);
}

function colorInput(value: string, label: string, onInput: (color: string) => void): HTMLInputElement {
  const el = h('input', { class: 'color', type: 'color', value, 'aria-label': label, oninput: () => onInput(el.value) });
  return el;
}

function toolChips(app: App): HTMLElement {
  const now = app.ui.tool === 'detail' ? app.ui.detail.tool : null;
  return h('div', { class: 'row trim-tools' }, DETAIL_TOOLS.map((tool) => h('button', { class: 'chip', type: 'button', 'aria-pressed': String(tool === now), onclick: () => takeDetailTool(app, tool) }, t(`detailTool.${tool}`))));
}

export function detailCard(app: App): (HTMLElement | null)[] {
  return [toolChips(app), h('p', null, t(`detailHelp.${app.ui.detail.tool}`))];
}

// ---- the list ---------------------------------------------------------------------------------

async function openStyle(app: App, style?: number): Promise<void> {
  try {
    const file = await app.host.openBinary(['looma']);
    if (!file) return;
    const made = app.run<{ style: number }>('paint-style.open', { text: new TextDecoder().decode(file.bytes), ...(style === undefined ? {} : { style }) });
    if (made) app.setUi({ selection: { kind: 'paintStyle', id: made.style } });
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

async function saveStyle(app: App, s: PaintStyleData): Promise<void> {
  try {
    const file = app.engine.execute<{ text: string; extension: string }>('paint-style.save', { style: s.id });
    const target = await app.host.save(safeFileName(s.name, file.extension), file.text);
    if (target) app.say(t('file.saved', { name: target.name }));
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

function styleName(app: App, s: PaintStyleData): string {
  return s.id === 0 && s.name.startsWith('Default ') ? t('details.defaultStyle') : s.name;
}

function styleSelect(app: App, value: number, onChange: (id: number) => void): HTMLElement {
  const styles = app.state.garment.details.paintStyles;
  return select(styles.map((s) => ({ value: s.id, label: styleName(app, s) })), value, onChange);
}

export function detailsList(app: App, row: Row): (Node | null)[] {
  const g = app.state.garment.details;
  const s = app.ui.selection;
  const chosen = chosenPaintStyle(app);
  const paint = (x: EdgePaint) =>
    row(
      s?.kind === 'paint' && s.ids.includes(x.id),
      (e?: MouseEvent) => pickDetailId(app, 'paint', x.id, e?.shiftKey ?? false),
      h('span', { class: 'swatch', style: `background:${paintStyleOf(g, x.style).color}` }),
      h('span', { class: 'row-name' }, x.name),
      h('span', { class: 'row-aux' }, x.merged !== null ? t('details.merged') : patternName(app, x.run.pattern)),
    );
  const tape = (x: SeamTape) =>
    row(
      s?.kind === 'tape' && s.ids.includes(x.id),
      (e?: MouseEvent) => pickDetailId(app, 'tape', x.id, e?.shiftKey ?? false),
      h('span', { class: 'swatch', style: 'background:#d48020' }),
      h('span', { class: 'row-name' }, `${t('details.seamTape')} ${Math.round(x.width)} mm`),
      h('span', { class: 'row-aux' }, patternName(app, x.run.pattern)),
    );
  const bond = (b: Bond) =>
    row(
      false,
      () => app.setUi(b.shape === null ? { selection: { kind: 'pattern', id: b.pattern } } : { selection: { kind: 'line', pattern: b.pattern, id: b.shape } }),
      h('span', { class: 'swatch', style: 'background:#cc7a33' }),
      h('span', { class: 'row-name' }, t('details.bond')),
      h('span', { class: 'row-aux' }, `${patternName(app, b.pattern)} · ${Math.round(b.weight)} g/m²`),
    );
  const onGarment = [...g.paints.map(paint), ...g.tapes.map(tape), ...g.bonds.map(bond)];
  return [
    h('div', { class: 'trim-block' }, toolChips(app)),
    onGarment.length > 0 ? h('div', { class: 'list-head' }, h('span', null, t('details.onGarment'))) : null,
    ...onGarment,
    h('div', { class: 'list-head' }, h('span', null, t('details.styles')), h('span', { class: 'tools' }, iconButton('open', t('details.openStyle'), () => void openStyle(app)), iconButton('plus', t('details.addStyle'), () => {
      const made = app.run<{ style: number }>('paint-style.add');
      if (made) app.setUi({ selection: { kind: 'paintStyle', id: made.style } });
    }))),
    ...g.paintStyles.map((x) =>
      row(
        s?.kind === 'paintStyle' && s.id === x.id,
        () => {
          app.run('paint-style.use', { style: x.id });
          app.setUi({ selection: { kind: 'paintStyle', id: x.id } });
        },
        h('span', { class: 'swatch', style: `background:${x.color}` }),
        h('span', { class: 'row-name' }, styleName(app, x)),
        h('span', { class: 'row-aux' }, x.id === chosen ? t('details.inUse') : ''),
      ),
    ),
  ];
}

// ---- styles -----------------------------------------------------------------------------------

function styleInspector(app: App, s: PaintStyleSelection): HTMLElement[] {
  const d = app.state.garment.details;
  const style = d.paintStyles.find((x) => x.id === s.id);
  if (!style) return [];
  const set = (args: Record<string, unknown>, quiet = false) => app.run('paint-style.update', { style: s.id, ...args }, quiet);
  return [
    section(t('details.styles'), field(t('common.name'), textField(styleName(app, style), (name) => set({ name }))), h('p', { class: 'muted' }, t('details.styleHint'))),
    section(
      t('details.style'),
      field(t('fabric.color'), colorInput(style.color, t('fabric.color'), (color) => set({ color, gesture: `paint-color-${s.id}` }, true))),
      field(
        t('details.material'),
        select(
          (['matte', 'leather', 'gloss'] as const).map((m) => ({ value: m, label: t(`paintMaterial.${m}`) })),
          style.material,
          (material) => set({ material }),
        ),
      ),
      field(t('details.styleInUse'), h('span', { class: 'readout' }, String(d.paints.filter((p) => p.style === s.id).length))),
    ),
    section(
      t('common.actions'),
      h(
        'div',
        { class: 'row' },
        button(t('details.copyStyle'), () => {
          const made = app.run<{ style: number }>('paint-style.copy', { style: s.id });
          if (made) app.setUi({ selection: { kind: 'paintStyle', id: made.style } });
        }, { icon: 'duplicate' }),
        button(t('details.saveStyle'), () => void saveStyle(app, style), { icon: 'save' }),
        button(t('details.replaceStyle'), () => void openStyle(app, s.id), { icon: 'open' }),
        button(t('details.deleteStyle'), () => app.run('paint-style.delete', { style: s.id }), { icon: 'trash', disabled: s.id === 0 }),
      ),
    ),
  ];
}

// ---- what is on the garment -------------------------------------------------------------------

function paintInspector(app: App, s: DetailSelection & { kind: 'paint' }): HTMLElement[] {
  const d = app.state.garment.details;
  const all = d.paints.filter((p) => s.ids.includes(p.id));
  const x = all[0];
  if (!x) return [];
  const args = { paints: s.ids };
  const set = (more: Record<string, unknown>) => app.run('edge-paint.update', { ...args, ...more });
  const merged = all.some((p) => p.merged !== null) || d.paints.some((p) => p.merged !== null && s.ids.includes(p.merged));
  return [
    section(
      all.length > 1 ? t('details.chosen', { count: all.length }) : t('details.edgePaint'),
      h('p', { class: 'muted' }, t('point.of', { name: patternName(app, x.run.pattern) })),
      field(t('details.name'), textField(x.name, (name) => set({ name }))),
      field(t('details.thickness'), mm(x.thickness, { min: 0.2, max: 10 }, (thickness) => set({ thickness }))),
      field(t('details.roundness'), numberField(x.roundness * 100, { min: 0, max: 100, unit: '%' }, (roundness) => set({ roundness: roundness / 100 }))),
      field(t('details.style'), styleSelect(app, x.style, (style) => set({ style }))),
      all.length === 1 && x.merged === null ? field(t('trims.lineLength'), h('span', { class: 'readout' }, formatLength(app, lineLength(app, 'paint', x.id)))) : null,
      h('p', { class: 'muted' }, t('details.paintHint')),
    ),
    section(
      t('common.actions'),
      h(
        'div',
        { class: 'row' },
        all.length > 1 ? button(t('details.merge'), () => app.run('edge-paint.merge', { paints: s.ids, keep: s.ids[0] })) : null,
        merged ? button(t('details.unmerge'), () => app.run('edge-paint.unmerge', args)) : null,
        button(t('common.delete'), () => app.run('edge-paint.delete', args), { icon: 'trash' }),
      ),
      h('p', { class: 'muted' }, t('details.mergeHint')),
    ),
  ];
}

/** How long a paint or a tape is on its piece, from the line the table draws of it. */
function lineLength(app: App, kind: 'paint' | 'tape', id: number): number {
  let total = 0;
  for (const line of app.state.detailLines.filter((l) => l.kind === kind && l.id === id)) {
    for (const flat of line.lines) for (let i = 2; i + 1 < flat.length; i += 2) total += Math.hypot(flat[i]! - flat[i - 2]!, flat[i + 1]! - flat[i - 1]!);
  }
  return total;
}

function tapeInspector(app: App, s: DetailSelection & { kind: 'tape' }): HTMLElement[] {
  const d = app.state.garment.details;
  const all = d.tapes.filter((x) => s.ids.includes(x.id));
  const x = all[0];
  if (!x) return [];
  const args = { tapes: s.ids };
  const set = (more: Record<string, unknown>) => app.run('seam-tape.update', { ...args, ...more });
  const end = (side: 0 | 1, key: string, label: string) => field(label, segmented((['none', 'outline', 'tape'] as const).map((v) => ({ value: v, label: t(`tapeEnd.${v}`) })), x.extend[side], (v) => set({ [key]: v })), t('details.extendHint'));
  const length = lineLength(app, 'tape', x.id);
  return [
    section(
      all.length > 1 ? t('details.chosen', { count: all.length }) : t('details.seamTape'),
      h('p', { class: 'muted' }, t('point.of', { name: patternName(app, x.run.pattern) })),
      field(t('details.width'), mm(x.width, { min: 2, max: 60 }, (width) => set({ width }))),
      field(t('details.preset'), select((['narrow', 'plain', 'wide', 'heavy'] as const).map((v) => ({ value: v, label: t(`tapePreset.${v}`) })), x.preset, (preset) => set({ preset }))),
      field(t('trims.lineLength'), h('span', { class: 'readout' }, formatLength(app, length))),
      h('p', { class: 'muted' }, t('details.tapeHint')),
    ),
    section(
      t('details.extendStart'),
      end(0, 'extend_start', t('details.extendStart')),
      end(1, 'extend_end', t('details.extendEnd')),
    ),
    section(t('common.actions'), h('div', { class: 'row' }, button(t('common.delete'), () => app.run('seam-tape.delete', args), { icon: 'trash' }))),
  ];
}

export function detailInspector(app: App, s: PaintStyleSelection | (DetailSelection & { kind: 'paint' | 'tape' })): [HTMLElement[], string] {
  if (s.kind === 'paintStyle') return [styleInspector(app, s), t('details.styles')];
  if (s.kind === 'paint') {
    if (!app.state.garment.details.paints.some((x) => s.ids.includes(x.id))) return [[], t('left.details')];
    return [paintInspector(app, s), t('details.edgePaint')];
  }
  if (!app.state.garment.details.tapes.some((x) => s.ids.includes(x.id))) return [[], t('left.details')];
  return [tapeInspector(app, s), t('details.seamTape')];
}

// ---- bond, solidify and doubled edges ---------------------------------------------------------

const bondOf = (pattern: PatternData, shape: number | null, bonds: Bond[]) => bonds.find((b) => b.pattern === pattern.id && b.shape === shape);

function bondFields(app: App, p: PatternData, shape: number | null, b: Bond): (HTMLElement | null)[] {
  const line = shape === null ? {} : { line: shape };
  const set = (more: Record<string, unknown>) => app.run('bond.set', { pattern: p.id, ...line, ...more });
  return [
    field(
      t('details.bondPreset'),
      select(
        (['common', 'lapel', 'nonwoven', 'nonwoven-small', 'pocket-bone', 'undercollar', 'custom'] as const).map((v) => ({ value: v, label: t(`bondPreset.${v}`) })),
        b.preset,
        (preset) => preset !== 'custom' && set({ preset }),
      ),
    ),
    field(t('details.bondWeight'), numberField(b.weight, { min: 0, max: 500, step: 1, digits: 0, unit: 'g/m²' }, (weight) => set({ weight }))),
    field(t('details.bondStretch'), numberField(b.stretch, { min: 0, max: 100, unit: '%' }, (stretch) => set({ stretch }))),
    field(t('details.bondBend'), numberField(b.bend, { min: 0, max: 100, unit: '%' }, (bending) => set({ bending }))),
    h('p', { class: 'muted' }, t('details.bondHint')),
  ];
}

/** The bond on a whole piece: fusing it on, its kind, its weight and what it resists. */
export function bondSection(app: App, p: PatternData): HTMLElement {
  const b = bondOf(p, null, app.state.garment.details.bonds);
  const off = () => app.run('bond.set', { pattern: p.id, bond: false });
  return section(
    t('details.bond'),
    field(t('details.bondOnWhole'), toggle(b !== undefined, (on) => (on ? app.run('bond.set', { pattern: p.id, preset: 'common' }) : off()), t('details.bondOnWhole'))),
    ...(b ? bondFields(app, p, null, b) : []),
    b ? h('div', { class: 'row' }, button(t('details.remove'), off)) : null,
  );
}

/** The bond on a closed shape inside a piece. */
export function bondShapeSection(app: App, p: PatternData, l: InnerData): HTMLElement | null {
  if (!l.closed) return null;
  const b = bondOf(p, l.id, app.state.garment.details.bonds);
  const off = () => app.run('bond.set', { pattern: p.id, line: l.id, bond: false });
  return section(
    t('details.bond'),
    field(t('details.bondOnShape'), toggle(b !== undefined, (on) => (on ? app.run('bond.set', { pattern: p.id, line: l.id, preset: 'common' }) : off()), t('details.bondOnShape'))),
    ...(b ? bondFields(app, p, l.id, b) : []),
    b ? h('div', { class: 'row' }, button(t('details.remove'), off)) : null,
  );
}

/** Whether a piece keeps the drape it has, how firmly, and whether its edge is drawn doubled. */
export function solidifySections(app: App, p: PatternData): HTMLElement[] {
  const d = app.state.garment.details;
  const s = d.solidify.find((x) => x.pattern === p.id);
  const doubled = d.doubled.includes(p.id);
  return [
    section(
      t('details.solidify'),
      field(t('details.solidify'), toggle(s !== undefined, (on) => app.run('solidify.set', on ? { pattern: p.id, strength: s?.strength ?? 50 } : { pattern: p.id, solidify: false }), t('details.solidify'))),
      s ? field(t('details.solidifyStrength'), numberField(s.strength, { min: 0, max: 100, unit: '%' }, (strength) => app.run('solidify.set', { pattern: p.id, strength }))) : null,
      h('p', { class: 'muted' }, t('details.solidifyHint')),
    ),
    section(
      t('details.doubleSided'),
      field(t('details.doubleSided'), toggle(doubled, (on) => app.run('double-sided.set', { pattern: p.id, doubled: on }), t('details.doubleSided'))),
      h('p', { class: 'muted' }, t('details.doubleHint')),
    ),
  ];
}

export type { Bond, EdgePaint, SeamTape, TapeEnd, TapePreset, BondPreset };
