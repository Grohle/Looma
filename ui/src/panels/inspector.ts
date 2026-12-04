// The inspector: edits whatever is selected, and the garment itself when nothing is.

import { simulationFiles, tableSection } from './files';
import { mannequinParts } from './mannequin';
import { overallSize } from './sizing';
import { type App, points } from '../app';
import { button, field, numberField, section, segmented, select, slider, textField, toggle, iconButton } from '../controls';
import { h, setChildren } from '../dom';
import type { EdgeRef, FabricData, InnerData, PatternData, PropData, SeamData } from '../engine';
import { toSeams } from '../sewing';
import { t } from '../strings';
import { fabricActions, fabricLooks, onPiece } from './fabrics';
import { artInspector } from './graphics';
import { pinInspector, simulationFields, tackInspector } from './holds';
import { pleatsSection } from '../pleats2d';
import { layerButtons, seamActions } from './sewing';
import { edgeTrims, trimInspector } from './trims';
import { windInspector } from '../wind';
import { bondSection, bondShapeSection, detailInspector, solidifySections } from './details';
import { rail, resizer, togglePanel } from './frame';
import { pickedProps } from '../wares';
import { pieceToTrim, severalProps, wareSections } from './wares';

const UNIT_MM = { mm: 1, cm: 10, in: 25.4 } as const;

/** How many decimals the person wants to see. */
const decimals = (app: App, unit: 'mm' | 'cm' | 'in'): number => app.state.preferences.decimals[unit === 'mm' ? 0 : unit === 'cm' ? 1 : 2];

/** A length field in the garment's unit; the value given and returned is millimetres. */
export function lengthField(app: App, mm: number, range: { min: number; max: number }, onCommit: (mm: number) => void): HTMLElement {
  const unit = app.state.garment.unit;
  const k = UNIT_MM[unit];
  const digits = decimals(app, unit);
  return numberField(mm / k, { min: range.min / k, max: range.max / k, step: unit === 'mm' ? 1 : 0.1, digits, unit }, (v) => onCommit(v * k));
}

export function formatLength(app: App, mm: number): string {
  const unit = app.state.garment.unit;
  return `${(mm / UNIT_MM[unit]).toFixed(decimals(app, unit))} ${unit}`;
}

/** The length of an edge, measured along its polyline as the engine gave it. */
export function edgeLength(app: App, ref: EdgeRef): number {
  const pattern = app.state.garment.patterns.find((p) => p.id === ref.pattern);
  const shape = app.state.shapes.find((s) => s.pattern === ref.pattern);
  // The outline's edges, or those of the line inside that has the point.
  const line = pattern?.inner?.find((l) => l.points.some((p) => p.id === ref.point));
  const edges = line ? shape?.inner.find((x) => x.line === line.id)?.edges : shape?.edges;
  const flat = edges?.[(line ?? pattern)?.points.findIndex((p) => p.id === ref.point) ?? -1] ?? [];
  let total = 0;
  for (let i = 2; i + 1 < flat.length; i += 2) total += Math.hypot(flat[i]! - flat[i - 2]!, flat[i + 1]! - flat[i - 1]!);
  return total;
}

/** How long the sewn stretch of each side of a seam is. */
export function seamLengths(app: App, s: SeamData): [number, number] {
  return [edgeLength(app, s.a) * (s.spanA[1] - s.spanA[0]), edgeLength(app, s.b) * (s.spanB[1] - s.spanB[0])];
}

export function patternName(app: App, id: number): string {
  return app.state.garment.patterns.find((p) => p.id === id)?.name ?? '?';
}

export function seamOf(app: App, ref: EdgeRef): SeamData | undefined {
  const same = (e: EdgeRef) => e.pattern === ref.pattern && e.point === ref.point;
  return app.state.garment.seams.find((s) => same(s.a) || same(s.b));
}

interface Issue {
  code: string;
  severity: 'problem' | 'advice';
  message: { en: string; es: string };
  target: { pattern?: number; seam?: number } | null;
  fix?: { command: string; args: Record<string, unknown> };
}

export function doctorIssues(app: App): Issue[] {
  try {
    return app.engine.execute<{ issues: Issue[] }>('doctor').issues;
  } catch {
    return [];
  }
}

function doctorSection(app: App): HTMLElement {
  const issues = doctorIssues(app);
  const rows = issues.map((issue) =>
    h(
      'div',
      { class: `issue issue-${issue.severity}` },
      h('span', { class: `dot${issue.severity === 'problem' ? ' dot-full' : ''}` }),
      h(
        'button',
        {
          class: 'issue-text',
          type: 'button',
          onclick: () => {
            if (issue.target?.pattern) app.select({ kind: 'pattern', id: issue.target.pattern });
            else if (issue.target?.seam) app.select({ kind: 'seam', id: issue.target.seam });
          },
        },
        app.label(issue.message),
      ),
      issue.fix ? button(t('doctor.fix'), () => app.run(issue.fix!.command, issue.fix!.args)) : null,
    ),
  );
  return section(t('doctor.title'), rows.length > 0 ? h('div', { class: 'issues' }, rows) : h('p', { class: 'muted' }, t('doctor.clean')));
}

/** Choosing the mannequin: by the size of a sizing standard, by measurements, or from a file. */
function mannequin(app: App): HTMLElement {
  const av = app.state.garment.avatar;
  const measure = (key: string, label: string, value: number, range: { min: number; max: number }) =>
    field(
      label,
      av.imported
        ? h('span', { class: 'readout' }, formatLength(app, value))
        : lengthField(app, value, range, (v) => app.run('avatar.set', { [key]: v })),
    );
  const standards = app.standards.filter((s) => s.body === av.body);
  let chosen = standards.find((s) => s.key === lastStandard) ?? standards[0];
  const sizes = h('div', { class: 'row sizes' });
  const about = h('p', { class: 'muted' });
  const showSizes = () => {
    const standard = chosen;
    if (!standard) return;
    lastStandard = standard.key;
    setChildren(
      sizes,
      standard.sizes.map((size) => h('button', { class: 'chip', type: 'button', title: t('avatar.sizeHint'), onclick: () => app.run('avatar.size', { standard: standard.key, size }) }, size)),
    );
    about.textContent = `${app.label(standard.basis)} ${t(`avatar.confidence.${standard.confidence}`)}`;
  };
  showSizes();
  return section(
    t('avatar.title'),
    field(
      t('avatar.show'),
      toggle(av.visible, (visible) => app.run('avatar.set', { visible }), t('avatar.show')),
    ),
    av.imported
      ? h('div', { class: 'row' }, h('span', { class: 'readout' }, t('avatar.fromFile')), button(t('avatar.builtin'), () => app.run('avatar.builtin')))
      : field(
          t('avatar.body'),
          segmented(
            [
              { value: 'female', label: t('avatar.female') },
              { value: 'male', label: t('avatar.male') },
            ],
            av.body,
            (body) => app.run('avatar.preset', { body }),
          ),
        ),
    av.imported
      ? null
      : field(
          t('avatar.standard'),
          select(
            standards.map((s) => ({ value: s.key, label: app.label(s.name) })),
            chosen?.key ?? '',
            (key) => {
              chosen = standards.find((s) => s.key === key);
              showSizes();
            },
          ),
          t('avatar.standardHint'),
        ),
    av.imported ? null : sizes,
    av.imported ? null : about,
    ...overallSize(app, measure),
    h('div', { class: 'row' }, button(t('left.importMannequin'), () => void app.importModel('mannequin'), { icon: 'open' })),
    h('p', { class: 'muted' }, t('avatar.importHint')),
  );
}

/** The standard last looked at, so the list does not jump back when the panel is redrawn. */
let lastStandard = '';

function prop(app: App, p: PropData): HTMLElement[] {
  const g = app.state.garment;
  const color = h('input', {
    class: 'color',
    type: 'color',
    value: p.color,
    'aria-label': t('fabric.color'),
    oninput: () => app.run('prop.update', { prop: p.id, color: color.value, gesture: `prop-color-${p.id}` }, true),
  });
  const move = (axis: 'x' | 'y' | 'z') => (v: number) => app.run('prop.update', { prop: p.id, [axis]: v });
  const turn = (axis: 'yaw' | 'pitch' | 'roll') => (v: number) => app.run('prop.update', { prop: p.id, [axis]: v });
  const fastened = p.attach;
  return [
    section(
      t('prop.title'),
      field(
        t('common.name'),
        textField(p.name, (name) => app.run('prop.update', { prop: p.id, name })),
      ),
      field(t('fabric.color'), color),
      field(
        t('prop.scale'),
        numberField(p.scale * 100, { min: 1, max: 10000, unit: '%' }, (v) => app.run('prop.update', { prop: p.id, scale: v / 100 })),
      ),
      field(
        t('prop.turn'),
        numberField(fastened ? p.roll : p.yaw, { min: -360, max: 360, unit: '°' }, turn(fastened ? 'roll' : 'yaw')),
      ),
    ),
    fastened
      ? section(
          t('prop.fastened'),
          h('p', { class: 'muted' }, t('prop.fastenedTo', { name: patternName(app, fastened.pattern) })),
          field(
            'X',
            lengthField(app, fastened.at[0], { min: -10000, max: 10000 }, (x) => app.run('prop.attach', { prop: p.id, pattern: fastened.pattern, x, y: fastened.at[1], lift: fastened.lift })),
          ),
          field(
            'Y',
            lengthField(app, fastened.at[1], { min: -10000, max: 10000 }, (y) => app.run('prop.attach', { prop: p.id, pattern: fastened.pattern, x: fastened.at[0], y, lift: fastened.lift })),
          ),
          h('div', { class: 'row' }, button(t('prop.detach'), () => app.run('prop.detach', { prop: p.id }))),
        )
      : section(
          t('prop.place'),
          field('X', lengthField(app, p.origin[0], { min: -10000, max: 10000 }, move('x'))),
          field(t('pattern.height'), lengthField(app, p.origin[1], { min: -10000, max: 10000 }, move('y'))),
          field('Z', lengthField(app, p.origin[2], { min: -10000, max: 10000 }, move('z'))),
          g.patterns.length > 0
            ? field(
                t('prop.fasten'),
                select([{ value: 0, label: t('prop.choosePiece') }, ...g.patterns.map((x) => ({ value: x.id, label: x.name }))], 0, (pattern) => {
                  if (pattern) app.run('prop.attach', { prop: p.id, pattern, x: 0, y: 0 });
                }),
                t('prop.fastenHint'),
              )
            : h('p', { class: 'muted' }, t('prop.fastenHint')),
        ),
    ...wareSections(app, p),
    section(t('common.actions'), h('div', { class: 'row' }, button(t('common.delete'), () => app.run('prop.delete', { prop: p.id }), { icon: 'trash' }))),
  ];
}

function garment(app: App): HTMLElement[] {
  const g = app.state.garment;
  const sim = g.simulation;
  return [
    section(
      t('garment.title'),
      field(
        t('common.name'),
        textField(g.name, (name) => app.run('project.rename', { name })),
      ),
      field(
        t('garment.unit'),
        segmented(
          [
            { value: 'cm', label: 'cm' },
            { value: 'mm', label: 'mm' },
            { value: 'in', label: 'in' },
          ],
          g.unit,
          (unit) => app.run('project.set-unit', { unit }),
        ),
      ),
    ),
    mannequin(app),
    mannequinParts(app),
    section(
      t('sim.title'),
      field(
        t('sim.solver'),
        segmented(
          [
            { value: 'looma', label: 'Looma' },
            { value: 'repackshot', label: 'Repackshot' },
          ],
          sim.solver,
          (solver) => app.run('sim.settings', { solver }),
        ),
        t('sim.solverHint'),
      ),
      field(
        t('sim.selfCollision'),
        toggle(sim.selfCollision, (self_collision) => app.run('sim.settings', { self_collision }), t('sim.selfCollision')),
        t('sim.selfCollisionHint'),
      ),
      field(
        t('sim.fineness'),
        numberField(sim.particleDistance, { min: 4, max: 80, unit: 'mm' }, (particle_distance) => app.run('sim.settings', { particle_distance })),
        t('sim.finenessHint'),
      ),
      field(t('show.table_mesh'), toggle(app.state.view.show.table_mesh, (table_mesh) => app.run('view.show', { table_mesh }), t('show.table_mesh')), t('show.table_meshHint')),
      field(
        t('sim.substeps'),
        numberField(sim.substeps, { min: 1, max: 64 }, (substeps) => app.run('sim.settings', { substeps: Math.round(substeps) })),
        t('sim.substepsHint'),
      ),
      field(
        t('sim.gravity'),
        numberField(sim.gravity, { min: -30, max: 30, step: 0.1, digits: 2, unit: 'm/s²' }, (gravity) => app.run('sim.settings', { gravity })),
      ),
      field(
        t('sim.gap'),
        numberField(sim.collisionGap, { min: 0.5, max: 20, step: 0.5, digits: 1, unit: 'mm' }, (collision_gap) => app.run('sim.settings', { collision_gap })),
        t('sim.gapHint'),
      ),
      field(t('sim.floor'), toggle(sim.ground, (ground) => app.run('sim.settings', { ground }), t('sim.floor')), t('sim.floorHint')),
      sim.ground ? field(t('sim.floorHeight'), lengthField(app, sim.groundHeight, { min: -2000, max: 2000 }, (ground_height) => app.run('sim.settings', { ground_height }))) : null,
      simulationFiles(app),
    ),
    tableSection(app),
    doctorSection(app),
  ];
}

/** Several pieces picked: what is done to all of them. */
function several(app: App, patterns: number[]): HTMLElement[] {
  const side = (to: 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom') => button(t(`align.${to}`), () => app.run('pattern.align', { patterns, to }));
  const turn = (by: 'ccw-90' | 'cw-90' | 'ccw-45' | 'cw-45', label: string) => button(label, () => app.run('pattern.turn', { patterns, by }));
  return [
    section(t('align.title'), h('p', { class: 'muted' }, t('align.hint')), h('div', { class: 'row' }, side('left'), side('center'), side('right')), h('div', { class: 'row' }, side('top'), side('middle'), side('bottom'))),
    section(
      t('align.space'),
      h('div', { class: 'row' }, button(t('align.across'), () => app.run('pattern.distribute', { patterns, axis: 'horizontal' })), button(t('align.down'), () => app.run('pattern.distribute', { patterns, axis: 'vertical' }))),
    ),
    section(t('align.turn'), h('div', { class: 'row' }, turn('ccw-90', '90° ↺'), turn('cw-90', '90° ↻'), turn('ccw-45', '45° ↺'), turn('cw-45', '45° ↻'))),
  ];
}

/** What a piece says to whoever cuts it. */
function cutting(app: App, p: PatternData): HTMLElement {
  const c = p.cutting;
  const set = (args: Record<string, unknown>) => app.run('pattern.set-cutting', { pattern: p.id, ...args });
  const note = h('input', { class: 'text-input', type: 'text', placeholder: t('cutting.notePlaceholder'), maxlength: 200, onchange: () => note.value.trim() && app.run('note.add', { pattern: p.id, text: note.value }) });
  return section(
    t('cutting.title'),
    field(t('cutting.grain'), numberField(c?.grain ?? 0, { min: -180, max: 180, unit: '°' }, (grain) => set({ grain })), t('cutting.grainHint')),
    field(t('cutting.count'), numberField(c?.count ?? 1, { min: 0, max: 1000 }, (count) => set({ count: Math.round(count) }))),
    field(t('cutting.role'), select((['main', 'lining', 'interlining', 'trim', 'template'] as const).map((v) => ({ value: v, label: t(`role.${v}`) })), c?.role ?? 'main', (role) => set({ role }))),
    field(t('cutting.stage'), select((['drafting', 'checked', 'final'] as const).map((v) => ({ value: v, label: t(`stage.${v}`) })), c?.stage ?? 'drafting', (stage) => set({ stage }))),
    field(t('cutting.allowance'), lengthField(app, c?.allowances[0]?.width ?? 0, { min: 0, max: 200 }, (width) => app.run('edge.set-allowance', { pattern: p.id, width })), t('cutting.allowanceHint')),
    field(t('cutting.locked'), toggle(c?.locked ?? false, (locked) => app.run('pattern.lock', { pattern: p.id, locked }), t('cutting.locked')), t('cutting.lockedHint')),
    field(t('cutting.note'), note),
    ...(c?.notes ?? []).map((n) => h('div', { class: 'row' }, h('span', { class: 'readout' }, n.text), iconButton('trash', t('common.delete'), () => app.run('note.delete', { note: n.id })))),
  );
}

/** A note picked on the table: its words, its turn and its place, and a copy or its removal. */
function note(app: App, p: PatternData, id: number): HTMLElement[] {
  const n = p.cutting?.notes.find((x) => x.id === id);
  if (!n) return [];
  const set = (args: Record<string, unknown>) => app.run('note.update', { note: n.id, ...args });
  return [
    section(
      t('note.title'),
      field(t('note.text'), textField(n.text, (text) => text.trim() && set({ text }))),
      field(
        t('note.place'),
        h(
          'span',
          { class: 'row' },
          numberField(n.at[0], { min: -10000, max: 10000, unit: 'mm' }, (x) => set({ x })),
          numberField(n.at[1], { min: -10000, max: 10000, unit: 'mm' }, (y) => set({ y })),
        ),
      ),
      field(t('note.angle'), numberField(n.angle, { min: -360, max: 360, unit: '°' }, (angle) => set({ angle }))),
      h(
        'div',
        { class: 'row' },
        button(t('note.duplicate'), () => app.run('note.duplicate', { note: n.id }), { icon: 'duplicate' }),
        button(t('common.delete'), () => app.run('note.delete', { note: n.id }), { icon: 'trash' }),
      ),
      h('p', { class: 'muted' }, t('note.hint')),
    ),
  ];
}

/** A notch picked on the table: its shape and the details that place it. */
function notch(app: App, p: PatternData, id: number): HTMLElement[] {
  const n = p.cutting?.notches.find((x) => x.id === id);
  if (!n) return [];
  const set = (args: Record<string, unknown>) => app.run('notch.update', { notch: n.id, ...args });
  return [
    section(
      t('notch.title'),
      field(t('common.name'), textField(n.name, (name) => set({ name }))),
      field(
        t('notch.shape'),
        select((['slit', 'wedge', 'tee', 'box'] as const).map((v) => ({ value: v, label: t(`notch.${v}`) })), n.shape, (shape) => set({ shape })),
      ),
      field(t('notch.angle'), numberField(n.angle, { min: -80, max: 80, unit: '°' }, (angle) => set({ angle }))),
      field(t('notch.length'), numberField(n.length, { min: 0.5, max: 100, unit: 'mm' }, (length) => set({ length }))),
      field(t('notch.place'), numberField(n.at * 100, { min: 0, max: 100, digits: 1, unit: '%' }, (v) => set({ at: v / 100 }))),
      field(
        t('notch.direction'),
        select(
          (['center', 'first', 'second'] as const).map((v) => ({ value: v, label: t(`notch.direction.${v}`) })),
          n.direction,
          (direction) => set({ direction }),
        ),
        t('notch.directionHint'),
      ),
      field(
        t('notch.placement'),
        select(
          (['point', 'seamline', 'point-perpendicular', 'allowance-perpendicular'] as const).map((v) => ({ value: v, label: t(`notch.placement.${v}`) })),
          n.placement,
          (placement) => set({ placement }),
        ),
        t('notch.placementHint'),
      ),
      field(t('notch.flip'), toggle(n.flip, (flip) => set({ flip }), t('notch.flip'))),
      h(
        'div',
        { class: 'row' },
        button(t('notch.addPoint'), () => app.run('notch.add-point', { notch: n.id })),
        n.wedge.length > 0 ? button(t('notch.restore'), () => app.run('notch.restore-wedge', { notch: n.id })) : null,
        button(t('common.delete'), () => app.run('notch.delete', { notch: n.id }), { icon: 'trash' }),
      ),
      h('p', { class: 'muted' }, t('notch.hint')),
    ),
  ];
}

/** A production symbol picked on the table. */
function symbol(app: App, p: PatternData, id: number): HTMLElement[] {
  const s = p.cutting?.symbols.find((x) => x.id === id);
  if (!s) return [];
  const set = (args: Record<string, unknown>) => app.run('symbol.update', { symbol: s.id, ...args });
  return [
    section(
      t('symbol.title'),
      field(t('common.name'), textField(s.name, (name) => set({ name }))),
      field(
        t('symbol.line'),
        select(
          (['place-on-fold', 'grain'] as const).map((v) => ({ value: v, label: t(`symbol.line.${v}`) })),
          s.line,
          (line) => set({ line }),
        ),
      ),
      field(t('notch.place'), numberField(s.at * 100, { min: 0, max: 100, digits: 1, unit: '%' }, (v) => set({ at: v / 100 }))),
      field(t('notch.flip'), toggle(s.flip, (flip) => set({ flip }), t('notch.flip'))),
      h('div', { class: 'row' }, button(t('common.delete'), () => app.run('symbol.delete', { symbol: s.id }), { icon: 'trash' })),
      h('p', { class: 'muted' }, t('symbol.hint')),
    ),
  ];
}

function pattern(app: App, p: PatternData): HTMLElement[] {
  const g = app.state.garment;
  const flat = app.state.shapes.find((s) => s.pattern === p.id)?.edges.flat() ?? [];
  const xs = flat.filter((_, i) => i % 2 === 0);
  const ys = flat.filter((_, i) => i % 2 === 1);
  const [w, hgt] = [Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys)];
  const arrange = (side: string) => app.run('pattern.arrange', { pattern: p.id, side });
  const own = p.particleDistance !== undefined;
  const pins = g.pins.filter((pin) => pin.pattern === p.id).length;
  return [
    section(
      t('pattern.title'),
      field(
        t('common.name'),
        textField(p.name, (name) => app.run('pattern.rename', { pattern: p.id, name })),
      ),
      field(
        t('pattern.fabric'),
        select(
          g.fabrics.map((f) => ({ value: f.id, label: f.name })),
          p.fabric,
          (fabric) => app.run('pattern.set-fabric', { pattern: p.id, fabric }),
        ),
      ),
      field(t('pattern.size'), h('span', { class: 'readout' }, `${formatLength(app, w)} × ${formatLength(app, hgt)}`)),
      field(
        t('pattern.rotation'),
        numberField(p.rotation, { min: -360, max: 360, unit: '°' }, (angle) => app.run('pattern.rotate', { pattern: p.id, angle })),
      ),
      field(
        t('pattern.layer'),
        numberField(p.layer ?? 0, { min: -20, max: 20 }, (layer) => app.run('pattern.set-layer', { pattern: p.id, layer: Math.round(layer) })),
        t('pattern.layerHint'),
      ),
      field(
        t('pattern.frozen'),
        toggle(p.frozen ?? false, (frozen) => app.run('pattern.freeze', { pattern: p.id, frozen }), t('pattern.frozen')),
        t('pattern.frozenHint'),
      ),
      ...simulationFields(app, p.id),
      pins > 0 ? field(t('pattern.pins'), h('div', { class: 'row' }, h('span', { class: 'readout' }, String(pins)), button(t('pattern.clearPins'), () => app.run('pin.clear', { pattern: p.id })))) : null,
      field(
        t('pattern.ownFineness'),
        toggle(own, (on) => app.run('pattern.set-particle-distance', on ? { pattern: p.id, distance: g.simulation.particleDistance } : { pattern: p.id }), t('pattern.ownFineness')),
        t('sim.finenessHint'),
      ),
      own
        ? field(
            t('sim.fineness'),
            numberField(p.particleDistance ?? g.simulation.particleDistance, { min: 4, max: 80, unit: 'mm' }, (distance) => app.run('pattern.set-particle-distance', { pattern: p.id, distance })),
          )
        : null,
    ),
    section(
      t('twin.title'),
      h('p', { class: 'muted' }, t('twin.hint')),
      ...g.twins
        .filter((x) => x.a === p.id || x.b === p.id)
        .map((x) => h('div', { class: 'row' }, button(patternName(app, x.a === p.id ? x.b : x.a), () => app.select({ kind: 'pattern', id: x.a === p.id ? x.b : x.a })))),
      h(
        'div',
        { class: 'row' },
        button(t('twin.mirror'), () => app.run('pattern.clone-linked', { pattern: p.id })),
        button(t('twin.mirrorSewn'), () => app.run('pattern.clone-linked', { pattern: p.id, sewing: true })),
        button(t('twin.same'), () => app.run('pattern.clone-linked', { pattern: p.id, mirror: false })),
        ...layerButtons(app, p.id),
        g.twins.some((x) => x.a === p.id || x.b === p.id) ? button(t('twin.unlink'), () => app.run('pattern.unlink', { pattern: p.id })) : null,
      ),
    ),
    pleatsSection(app, p.id),
    section(t('choose.title'), h('div', { class: 'row' }, ...(['sewn', 'fabric', 'layer', 'particle-distance'] as const).map((how) => button(t(`choose.${how}`), () => app.choose(how))))),
    onPiece(app, p.id, p.cutting?.grain ?? 0),
    cutting(app, p),
    bondSection(app, p),
    ...solidifySections(app, p),
    section(
      t('pattern.arrange'),
      h('p', { class: 'muted' }, t('pattern.arrangeHint')),
      h(
        'div',
        { class: 'row' },
        button(t('side.front'), () => arrange('front')),
        button(t('side.back'), () => arrange('back')),
        button(t('side.left'), () => arrange('left')),
        button(t('side.right'), () => arrange('right')),
      ),
      field(
        t('pattern.height'),
        lengthField(app, p.placement.origin[1], { min: 0, max: 2500 }, (y) => app.run('pattern.place', { pattern: p.id, y })),
      ),
    ),
    section(
      t('common.actions'),
      h(
        'div',
        { class: 'row' },
        button(t('pattern.duplicate'), () => app.run('pattern.duplicate', { pattern: p.id }), { icon: 'duplicate' }),
        button(t('pattern.mirror'), () => app.run('pattern.duplicate', { pattern: p.id, mirror: true }), { icon: 'flip' }),
        button(t('pattern.flip'), () => app.run('pattern.flip', { pattern: p.id, axis: 'horizontal' })),
        button(t('common.delete'), () => app.run('pattern.delete', { pattern: p.id }), { icon: 'trash' }),
      ),
      h('div', { class: 'row' }, pieceToTrim(app, p.id)),
    ),
  ];
}

function point(app: App, p: PatternData, pointId: number): HTMLElement[] {
  const pt = points(p).find((q) => q.id === pointId);
  if (!pt) return [];
  const own = lineOf(p, pointId);
  const move = (axis: 'x' | 'y') => (v: number) => app.run('point.move', { pattern: p.id, point: pointId, [axis]: v });
  const corner = { pattern: p.id, point: pointId };
  return [
    section(
      t('point.title'),
      own ? null : field(t('point.round'), lengthField(app, 0, { min: 0, max: 2000 }, (length) => length >= 1 && app.run('point.round', { ...corner, length })), t('point.roundHint')),
      own ? null : h('div', { class: 'row' }, button(t('point.square'), () => app.run('point.square', { ...corner }))),
      h('p', { class: 'muted' }, t('point.of', { name: p.name })),
      field('X', lengthField(app, pt.p[0], { min: -10000, max: 10000 }, move('x'))),
      field('Y', lengthField(app, pt.p[1], { min: -10000, max: 10000 }, move('y'))),
      h('div', { class: 'row' }, button(t('common.delete'), () => app.run('point.delete', { pattern: p.id, point: pointId }), { icon: 'trash' })),
    ),
    ...(own ? line(app, own, p) : []),
  ];
}

function seamSentence(app: App, s: SeamData): string {
  return `${patternName(app, s.a.pattern)} ↔ ${patternName(app, s.b.pattern)}`;
}

function edge(app: App, p: PatternData, pointId: number): HTMLElement[] {
  const ref = { pattern: p.id, point: pointId };
  const pt = points(p).find((q) => q.id === pointId);
  const own = lineOf(p, pointId);
  const sewn = seamOf(app, ref);
  const curved = (pt?.curve?.length ?? 0) > 0;
  const elastic = app.state.garment.elastics.find((e) => e.pattern === p.id && e.point === pointId);
  return [
    section(
      t('edge.title'),
      h('p', { class: 'muted' }, t('point.of', { name: p.name })),
      own
        ? field(t('edge.length'), h('span', { class: 'readout' }, formatLength(app, edgeLength(app, ref))))
        : field(t('edge.length'), lengthField(app, edgeLength(app, ref), { min: 1, max: 10000 }, (length) => app.run('edge.set-length', { ...ref, length }))),
      field(t('edge.shape'), h('span', { class: 'readout' }, curved ? t('edge.curved') : t('edge.straight'))),
      h(
        'div',
        { class: 'row' },
        button(t('edge.addPoint'), () => app.run('point.add', { pattern: p.id, point: pointId })),
        curved ? button(t('edge.straighten'), () => app.run('edge.set-curve', { pattern: p.id, point: pointId, through: [] })) : null,
      ),
      h('p', { class: 'muted' }, t('edge.hint')),
    ),
    section(
      t('seam.title'),
      sewn
        ? h(
            'div',
            { class: 'row' },
            h('span', { class: 'readout' }, seamSentence(app, sewn)),
            button(t('seam.show'), () => app.select({ kind: 'seam', id: sewn.id })),
            button(t('piece.match'), () => app.run('texture.match', { ...ref })),
          )
        : h(
            'div',
            { class: 'row' },
            h('span', { class: 'muted' }, t('edge.unsewn')),
            button(t('edge.sew'), () => app.setUi({ tool: 'sew', sewFrom: { ...ref, span: [0, 1] } }), { icon: 'sew' }),
          ),
    ),
    ...(own
      ? line(app, own, p)
      : [
    section(
      t('line.title'),
      field(t('line.parallel'), lengthField(app, 0, { min: 0, max: 2000 }, (distance) => distance >= 1 && app.run('line.add-parallel', { ...ref, distance })), t('line.parallelHint')),
      h('div', { class: 'row' }, button(t('line.square'), () => app.run('line.add-square', { ...ref }))),
    ),
    section(
      t('edge.marks'),
      field(t('edge.allowance'), lengthField(app, p.cutting?.allowances.find((x) => x.point === pointId)?.width ?? 0, { min: 0, max: 200 }, (width) => app.run('edge.set-allowance', { ...ref, width }))),
      field(
        t('edge.corner'),
        select(
          (['extension', 'perpendicular'] as const).map((v) => ({ value: v, label: t(`allowanceCorner.${v}`) })),
          p.cutting?.allowances.find((x) => x.point === pointId)?.corner ?? 'extension',
          (corner) => app.run('allowance.set', { ...ref, corner }),
        ),
        t('edge.cornerHint'),
      ),
      h(
        'div',
        { class: 'row' },
        button(t('edge.notch'), () => app.run('notch.add', { ...ref })),
        button(t('edge.notchAtPoint'), () => app.run('notch.add-at-point', { ...ref })),
        button(t('edge.symbol'), () => app.run('symbol.add', { ...ref })),
        button(t('edge.dart'), () => app.run('edge.add-dart', { ...ref, width: 20, depth: 80 })),
        button(t('edge.unfold'), () => app.run('pattern.unfold', { ...ref })),
        button(t('edge.level'), () => app.run('pattern.level', { ...ref, to: 'x' })),
      ),
      ...(p.cutting?.notches ?? [])
        .filter((n) => n.point === pointId)
        .map((n) =>
          h(
            'div',
            { class: 'row' },
            select((['slit', 'wedge', 'tee', 'box'] as const).map((v) => ({ value: v, label: t(`notch.${v}`) })), n.shape, (shape) => app.run('notch.update', { notch: n.id, shape })),
            numberField(n.at * 100, { min: 0, max: 100, digits: 1, unit: '%' }, (v) => app.run('notch.update', { notch: n.id, at: v / 100 })),
            // Its length only matters while notches are drawn at their real length.
            app.state.table.notches === 'actual' ? h('span', { class: 'notch-length', title: t('notch.length') }, lengthField(app, n.length, { min: 0.5, max: 100 }, (length) => app.run('notch.update', { notch: n.id, length }))) : null,
            iconButton('trash', t('common.delete'), () => app.run('notch.delete', { notch: n.id })),
          ),
        ),
    ),
      ]),
    edgeTrims(app, ref),
    section(
      t('elastic.title'),
      field(
        t('elastic.on'),
        toggle(elastic !== undefined, (on) => (on ? app.run('elastic.set', { ...ref }) : app.run('elastic.delete', { elastic: elastic!.id })), t('elastic.on')),
      ),
      elastic
        ? field(
            t('elastic.ratio'),
            numberField(elastic.ratio * 100, { min: 20, max: 100, unit: '%' }, (v) => app.run('elastic.set', { ...ref, ratio: v / 100 })),
          )
        : null,
      elastic ? field(t('elastic.strength'), slider(app, elastic.strength, { min: 0, max: 100 }, (strength, gesture) => app.run('elastic.set', { ...ref, strength, gesture }, true))) : null,
    ),
  ];
}

/** What can be done with a line inside a piece. */
function line(app: App, l: InnerData, p: PatternData): HTMLElement[] {
  const set = (args: Record<string, unknown>, quiet = false) => app.run('line.update', { line: l.id, ...args }, quiet);
  return [
    section(
      t(l.closed ? 'line.shape' : 'line.title'),
      h('p', { class: 'muted' }, t('point.of', { name: p.name })),
      field(t('line.fold'), slider(app, l.fold, { min: 0, max: 360, step: 5 }, (fold, gesture) => set({ fold, gesture }, true)), t('line.foldHint')),
      field(t('elastic.strength'), slider(app, l.foldStrength, { min: 0, max: 100 }, (strength, gesture) => set({ strength, gesture }, true))),
      field(t('line.taper'), select((['uniform', 'start', 'end'] as const).map((v) => ({ value: v, label: t(`line.taper.${v}`) })), l.taper, (taper) => set({ taper }))),
      l.closed ? field(t('line.hole'), toggle(l.hole, (hole) => set({ hole }), t('line.hole'))) : null,
      field(t('line.guide'), toggle(l.guide, (guide) => set({ guide }), t('line.guide')), t('line.guideHint')),
      field(t('cutting.locked'), toggle(l.locked, (locked) => app.run('line.lock', { line: l.id, locked }), t('cutting.locked'))),
    ),
    ...(l.closed ? [bondShapeSection(app, p, l)!] : []),
    section(
      t('common.actions'),
      h(
        'div',
        { class: 'row' },
        button(t('line.cut'), () => app.run('line.cut', { line: l.id })),
        button(t('line.cutSew'), () => app.run('line.cut', { line: l.id, sew: true })),
        l.closed ? null : button(t('line.reach'), () => app.run('line.extend', { line: l.id })),
        button(t('line.piece'), () => app.run('line.clone-as-pattern', { line: l.id })),
        button(t('line.pieceSew'), () => app.run('line.clone-as-pattern', { line: l.id, sew: true })),
        button(t('common.delete'), () => app.run('line.delete', { line: l.id }), { icon: 'trash' }),
      ),
    ),
  ];
}

const lineOf = (p: PatternData, point: number) => p.inner?.find((l) => l.points.some((q) => q.id === point));

function seam(app: App, s: SeamData): HTMLElement[] {
  const [la, lb] = seamLengths(app, s);
  const apart = Math.min(la, lb) > 0 ? (Math.max(la, lb) / Math.min(la, lb) - 1) * 100 : 0;
  return [
    section(
      t('seam.title'),
      h('p', { class: 'sentence' }, seamSentence(app, s)),
      field(patternName(app, s.a.pattern), h('span', { class: 'readout' }, formatLength(app, la))),
      field(patternName(app, s.b.pattern), h('span', { class: 'readout' }, formatLength(app, lb))),
      apart > 0.5 ? h('p', { class: apart > 8 ? 'warn' : 'muted' }, t('seam.apart', { percent: apart.toFixed(1) })) : null,
      field(
        t('seam.reversed'),
        toggle(s.flip, () => toSeams(app, 'seam.flip'), t('seam.reversed')),
        t('seam.reversedHint'),
      ),
      field(t('seam.active'), toggle(s.active, (active) => toSeams(app, 'seam.update', { active }), t('seam.active')), t('seam.activeHint')),
      field(t('seam.tension'), numberField(s.tension * 100, { min: 20, max: 200, unit: '%' }, (v) => toSeams(app, 'seam.update', { tension: v / 100 })), t('seam.tensionHint')),
      s.tension === 1 ? null : field(t('elastic.strength'), slider(app, s.tensionStrength, { min: 0, max: 100 }, (strength, gesture) => toSeams(app, 'seam.update', { strength, gesture }))),
      field(t('seam.fold'), slider(app, s.fold, { min: 0, max: 360, step: 5 }, (fold, gesture) => toSeams(app, 'seam.update', { fold, gesture })), t('seam.foldHint')),
      field(t('seam.foldStrength'), slider(app, s.foldStrength, { min: 0, max: 100 }, (fold_strength, gesture) => toSeams(app, 'seam.update', { fold_strength, gesture }))),
      s.group === null ? null : h('div', { class: 'row' }, h('span', { class: 'muted' }, t('seam.group')), button(t('seam.unlink'), () => app.run('seam.unlink', { seam: s.id }))),
      ...seamActions(app),
      h('div', { class: 'row' }, button(t('seam.merge'), () => app.run('pattern.merge', { seam: s.id }))),
      h('div', { class: 'row' }, button(t('seam.unpick'), () => toSeams(app, 'seam.delete'), { icon: 'trash' })),
    ),
  ];
}

const WEAVES = ['smooth', 'plain', 'twill', 'twill31', 'satin', 'canvas', 'knit', 'felt'] as const;

function fabric(app: App, f: FabricData): HTMLElement[] {
  const set = (key: string) => (value: number, gesture: string) => app.run('fabric.update', { fabric: f.id, [key]: value, gesture }, true);
  const resistance = (key: string, label: string, value: number, hint: string) => field(label, slider(app, value, { min: 0, max: 100 }, set(key)), hint);
  const color = h('input', {
    class: 'color',
    type: 'color',
    value: f.color,
    'aria-label': t('fabric.color'),
    oninput: () => app.run('fabric.update', { fabric: f.id, color: color.value, gesture: `color-${f.id}` }, true),
  });
  const weft = h('input', {
    class: 'color',
    type: 'color',
    value: f.weftColor,
    'aria-label': t('fabric.weftColor'),
    oninput: () => app.run('fabric.update', { fabric: f.id, weft_color: weft.value, gesture: `weft-${f.id}` }, true),
  });
  const used = app.state.garment.patterns.filter((p) => p.fabric === f.id).length;
  return [
    section(
      t('fabric.title'),
      field(
        t('common.name'),
        textField(f.name, (name) => app.run('fabric.update', { fabric: f.id, name })),
      ),
      field(t('fabric.color'), color),
      field(
        t('fabric.material'),
        select([{ value: '', label: t('fabric.choosePreset') }, ...app.materials.map((m) => ({ value: m.key, label: m.origin === 'repackshot' ? `${app.label(m.name)} · Repackshot` : app.label(m.name) }))], '', (preset) => {
          if (preset) app.run('fabric.apply-preset', { fabric: f.id, preset, look: true });
        }),
        t('fabric.presetHint'),
      ),
      h('p', { class: 'muted' }, t('fabric.usedBy', { count: used })),
    ),
    section(
      t('fabric.look'),
      field(
        t('fabric.weave'),
        select(
          WEAVES.map((w) => ({ value: w, label: t(`weave.${w}`) })),
          f.weave,
          (weave) => app.run('fabric.update', { fabric: f.id, weave }),
        ),
      ),
      f.weave === 'smooth' ? null : field(t('fabric.weftColor'), weft),
      f.weave === 'smooth' ? null : field(t('fabric.threads'), numberField(f.threads, { min: 1, max: 200 }, (threads) => app.run('fabric.update', { fabric: f.id, threads }))),
      f.weave === 'smooth' ? null : field(t('fabric.depth'), slider(app, f.depth, { min: 0, max: 1, step: 0.01, digits: 2 }, set('depth'))),
      field(t('fabric.fuzz'), slider(app, f.fuzz, { min: 0, max: 1, step: 0.01, digits: 2 }, set('fuzz'))),
    ),
    ...fabricLooks(app, f),
    section(
      t('fabric.behaviour'),
      f.measured ? h('p', { class: 'muted' }, t('fabric.measured')) : null,
      field(
        t('fabric.weight'),
        numberField(f.weight, { min: 10, max: 2000, unit: 'g/m²' }, (weight) => app.run('fabric.update', { fabric: f.id, weight })),
      ),
      resistance('stretch_weft', t('fabric.stretchWeft'), f.stretchWeft, t('fabric.stretchHint')),
      resistance('stretch_warp', t('fabric.stretchWarp'), f.stretchWarp, t('fabric.stretchHint')),
      resistance('shear', t('fabric.shear'), f.shear, t('fabric.shearHint')),
      resistance('bend_weft', t('fabric.bendWeft'), f.bendWeft, t('fabric.bendHint')),
      resistance('bend_warp', t('fabric.bendWarp'), f.bendWarp, t('fabric.bendHint')),
      resistance('bend_bias', t('fabric.bendBias'), f.bendBias ?? (f.bendWeft + f.bendWarp) / 2, t('fabric.bendBiasHint')),
      resistance('damping', t('fabric.damping'), f.damping ?? 0, t('fabric.dampingHint')),
      field(t('fabric.thickness'), numberField(f.thickness, { min: 0.05, max: 20, step: 0.05, digits: 2, unit: 'mm' }, (thickness) => app.run('fabric.update', { fabric: f.id, thickness })), t('piece.drawnHint')),
      field(t('fabric.friction'), slider(app, f.friction, { min: 0, max: 1, step: 0.01, digits: 2 }, set('friction')), t('fabric.frictionHint')),
    ),
    section(
      t('common.actions'),
      ...fabricActions(app, f),
      h(
        'div',
        { class: 'row' },
        button(t('common.delete'), () => app.run('fabric.delete', { fabric: f.id }), { icon: 'trash', disabled: app.state.garment.fabrics.length <= 1 }),
      ),
    ),
  ];
}

export function inspectorPanel(app: App, nest?: () => [HTMLElement[], string], rendering?: () => [HTMLElement[], string]): HTMLElement {
  const body = h('div', { class: 'panel-body' });
  const title = h('h2', { class: 'panel-title' });
  const root = h(
    'aside',
    { class: 'panel panel-right' },
    resizer(app, 'right'),
    rail(app, 'right', () => [{ icon: 'body', label: t('avatar.title'), run: () => app.select(null) }]),
    h('div', { class: 'panel-main' }, h('div', { class: 'panel-head' }, title, h('div', { class: 'tools' }, iconButton('panelRight', t('frame.hide'), () => togglePanel(app, 'right'), { kbd: 'Tab' }))), body),
  );
  let stale = false;

  const render = () => {
    // Rebuilding under a field being typed in or a slider being dragged would take it away from
    // the person's hand: wait until they let go.
    const active = document.activeElement;
    if (active instanceof HTMLInputElement && body.contains(active) && active.type !== 'color') {
      stale = true;
      return;
    }
    stale = false;
    const g = app.state.garment;
    const s = app.ui.selection;
    const p = s && 'pattern' in s ? g.patterns.find((x) => x.id === s.pattern) : s?.kind === 'pattern' ? g.patterns.find((x) => x.id === s.id) : undefined;
    let content: HTMLElement[] = [];
    let heading = t('garment.title');
    if (app.ui.layout === 'nest' && nest) [content, heading] = nest();
    else if (app.ui.layout === 'render' && rendering) [content, heading] = rendering();
    else if (s?.kind === 'pattern' && app.ui.also.length > 0) [content, heading] = [several(app, [...app.ui.also, s.id]), t('align.count', { count: app.ui.also.length + 1 })];
    else if (s?.kind === 'pattern' && p) [content, heading] = [pattern(app, p), p.name];
    else if (s?.kind === 'point' && p) [content, heading] = [point(app, p, s.point), t('point.title')];
    else if (s?.kind === 'edge' && p) [content, heading] = [edge(app, p, s.point), t('edge.title')];
    else if (s?.kind === 'note' && p) [content, heading] = [note(app, p, s.id), t('note.title')];
    else if (s?.kind === 'notch' && p) [content, heading] = [notch(app, p, s.id), t('notch.title')];
    else if (s?.kind === 'symbol' && p) [content, heading] = [symbol(app, p, s.id), t('symbol.title')];
    else if (s?.kind === 'line' && p) {
      const found = p.inner?.find((x) => x.id === s.id);
      if (found) [content, heading] = [line(app, found, p), t(found.closed ? 'line.shape' : 'line.title')];
    } else if (s?.kind === 'seam') {
      const found = g.seams.find((x) => x.id === s.id);
      if (found) [content, heading] = [seam(app, found), t('seam.title')];
    } else if (s?.kind === 'prop' && pickedProps(app).length > 1) {
      [content, heading] = severalProps(app, pickedProps(app));
    } else if (s?.kind === 'prop') {
      const found = g.props.find((x) => x.id === s.id);
      if (found) [content, heading] = [prop(app, found), found.name];
    } else if (s?.kind === 'fabric') {
      const found = g.fabrics.find((x) => x.id === s.id);
      if (found) [content, heading] = [fabric(app, found), found.name];
    }
    if (s?.kind === 'graphic' || s?.kind === 'graphicStyle' || s?.kind === 'print') [content, heading] = artInspector(app, s);
    if (s?.kind === 'trim' || s?.kind === 'trimStyle') [content, heading] = trimInspector(app, s);
    if (s?.kind === 'paint' || s?.kind === 'tape' || s?.kind === 'paintStyle') [content, heading] = detailInspector(app, s);
    if (s?.kind === 'pin' || s?.kind === 'tack') [content, heading] = (s.kind === 'pin' ? pinInspector(app, s.id) : tackInspector(app, s.id)) ?? [content, heading];
    if (s?.kind === 'wind') [content, heading] = windInspector(app, s.id) ?? [content, heading];
    if (content.length === 0) content = garment(app);
    title.textContent = heading;
    title.title = heading;
    root.setAttribute('aria-label', t('inspector.title'));
    const scroll = body.scrollTop;
    setChildren(body, content);
    body.scrollTop = scroll;
  };
  body.addEventListener('focusout', () => {
    if (stale) queueMicrotask(render);
  });
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return root;
}
