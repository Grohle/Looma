// The cards over the fitting room: how it is displayed, the maps of the cloth, the measures, and
// placing pieces round the mannequin. One is open at a time.

import { schematic } from './style-lines';
import type { App } from '../app';
import { button, field, iconButton, numberField, section, segmented, select, slider, textField, toggle } from '../controls';
import { h, setChildren } from '../dom';
import type { Label } from '../engine';
import { type LookData, type MeasureData, SHOWN, type Standing } from '../seeing';
import { t } from '../strings';
import type { View3d } from '../view3d';
import { designCard } from './design';
import { formatLength, patternName } from './inspector';

type Options<T extends string> = { value: T; label: string }[];

/** A drop-down whose words are in the table as `prefix.value`. */
function choose<T extends string>(words: Options<T>, value: T, onChange: (v: T) => void): HTMLElement {
  return select(words, value, onChange);
}

function selected(app: App): number[] {
  const s = app.ui.selection;
  return s?.kind === 'pattern' ? [s.id, ...app.ui.also] : s && 'pattern' in s ? [s.pattern] : [];
}

/** Saves what a query gives as text with its own ending. */
export async function saveText(app: App, command: string): Promise<void> {
  try {
    const made = app.engine.execute<{ text: string; extension: string }>(command);
    const target = await app.host.save(`${app.state.garment.name.replace(/[<>:"/\\|?*]+/g, ' ').trim() || 'looma'}.${made.extension}`, made.text);
    if (target) app.say(t('file.saved', { name: target.name }));
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

/** One saved view as a file of its own, named after it. */
async function saveView(app: App, view: number): Promise<void> {
  try {
    const made = app.engine.execute<{ text: string; extension: string; name: string }>('view.export', { view });
    const target = await app.host.save(`${made.name.replace(/[<>:"/\\|?*]+/g, ' ').trim() || 'view'}.${made.extension}`, made.text);
    if (target) app.say(t('file.saved', { name: target.name }));
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

async function openText(app: App, extension: string, command: string): Promise<void> {
  try {
    const file = await app.host.openBinary([extension]);
    if (file) app.run(command, { text: new TextDecoder().decode(file.bytes) });
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

function colorInput(value: string, label: string, onInput: (value: string) => void): HTMLInputElement {
  const el = h('input', { class: 'color', type: 'color', value, 'aria-label': label, title: label, onchange: () => onInput(el.value) });
  return el;
}

/** The three settings of the style lines: thickness, colour and the silhouette. */
function styleLineFields(app: App): HTMLElement[] {
  const line = app.ui.styleLine;
  const set = (patch: Partial<App['ui']['styleLine']>) => app.setUi({ styleLine: { ...app.ui.styleLine, ...patch } });
  const color = h('input', { type: 'color', class: 'color', value: line.color || '#ffffff', 'aria-label': t('style.lineColor'), onchange: () => set({ color: color.value }) });
  return [
    field(t('style.thickness'), slider(app, line.thickness, { min: 0.5, max: 8, step: 0.25, digits: 2, unit: 'px' }, (thickness) => set({ thickness }))),
    field(t('style.lineColor'), h('div', { class: 'row' }, color, button(t('style.inkColor'), () => set({ color: '' }), { disabled: !line.color }))),
    field(t('style.silhouette'), toggle(line.silhouette, (silhouette) => set({ silhouette }), t('style.silhouette')), t('style.silhouetteHint')),
  ];
}

function displayCard(app: App, view: View3d): Node[] {
  const look = app.state.view;
  const run = (command: string, args: Record<string, unknown> = {}) => app.run(command, args);
  const picked = selected(app);
  const prop = app.ui.selection?.kind === 'prop' ? [app.ui.selection.id] : [];
  const scene = app.state.garment.props.filter((p) => !p.attach);
  const some = { ...(picked.length > 0 ? { patterns: picked } : {}), ...(prop.length > 0 ? { objects: prop } : {}) };
  const none = picked.length + prop.length === 0;
  const aspect = view.canvas.clientWidth / Math.max(view.canvas.clientHeight, 1);
  const number = (value: number, range: { min: number; max: number; unit?: string }, onCommit: (v: number) => void) => numberField(value, { ...range, digits: 0 }, onCommit);
  const s = look.section;
  const sectionField = (name: string, key: string, value: number, unit: string, limit: number) => field(name, number(value, { min: -limit, max: limit, unit }, (v) => run('view.section', { [key]: v })));
  const lights: LookData['light'][] = ['studio', 'soft', 'side', 'back', 'even'];
  /** Shown while the pointer is on it, chosen when it is clicked. */
  const light = (preset: LookData['light']) => {
    const el = button(t(`light.${preset}`), () => {
      before = preset;
      run('view.light', { preset });
    });
    el.setAttribute('aria-pressed', String(look.light === preset));
    let before = look.light;
    const peek = (preset: LookData['light']) => {
      app.engine.execute('view.light', { preset });
      view.setLook(app.engine.state().view);
    };
    el.addEventListener('pointerenter', () => peek(preset));
    el.addEventListener('pointerleave', () => peek(before));
    return el;
  };
  const withDisplay = h('input', { type: 'checkbox', 'aria-label': t('view.withDisplay') });
  return [
    section(
      t('card.view'),
      field(t('view.garment'), choose((['textured', 'thick', 'transparent', 'plain', 'mesh', 'pieces'] as const).map((value) => ({ value, label: t(`style.${value}`) })), look.garment, (garment) => run('view.style', { garment }))),
      field(t('view.mannequin'), choose((['plain', 'transparent', 'mesh'] as const).map((value) => ({ value, label: t(`style.${value}`) })), look.mannequin, (mannequin) => run('view.style', { mannequin }))),
      field(t('view.faces'), choose((['both', 'outside', 'inside'] as const).map((value) => ({ value, label: t(`faces.${value}`) })), look.faces, (faces) => run('view.style', { faces }))),
      field(t('style.lines'), toggle(app.ui.styleLines, (styleLines) => app.setUi({ styleLines }), t('style.lines')), t('style.linesHint')),
      field(t('style.schematic'), toggle(app.ui.schematic, (on) => schematic(app, on), t('style.schematic')), t('style.schematicHint')),
      ...(app.ui.styleLines || app.ui.schematic ? styleLineFields(app) : []),
    ),
    section(
      t('view.pieces'),
      h('div', { class: 'row' }, button(t('view.hide'), () => run('view.hide', { patterns: picked }), { disabled: picked.length === 0 }), button(t('view.hideAll'), () => run('view.hide-all')), button(t('view.reveal'), () => run('view.reveal'), { disabled: look.hidden.length === 0 })),
      look.hidden.length > 0 ? h('p', { class: 'muted' }, t('view.hiddenCount', { count: look.hidden.length })) : null,
      h('div', { class: 'row' }, button(t(look.alone ? 'view.unisolate' : 'view.isolate'), () => run('view.isolate', { patterns: picked }))),
    ),
    section(
      t('view.showTitle'),
      ...SHOWN.map((what) => field(t(`show.${what}`), toggle(look.show[what], (on) => run('view.show', { [what]: on }), t(`show.${what}`)))),
      scene.length > 0 ? field(t('scene.show'), toggle(scene.some((p) => !p.ware.hidden), (on) => run('scene-props.show', { on }), t('scene.show'))) : null,
    ),
    section(
      t('view.camera'),
      h('div', { class: 'row' }, button(t('view.frameAll'), () => run('view.frame', { aspect })), button(t('view.frameSelected'), () => run('view.frame', { ...some, aspect }), { disabled: none }), button(t('view.focus'), () => run('view.focus', some), { disabled: none }), button(t('view.default'), () => run('view.reset-camera'))),
      field(t('view.fov'), number(look.camera.fov, { min: 5, max: 100, unit: '°' }, (fov) => run('view.camera', { fov }))),
      field(t('view.distance'), number(look.camera.distance, { min: 50, max: 50000, unit: 'mm' }, (distance) => run('view.camera', { distance }))),
      field(t('view.parallel'), toggle(look.camera.parallel, (parallel) => run('view.camera', { parallel }), t('view.parallel'))),
    ),
    section(
      t('view.saved'),
      look.views.length === 0 ? h('p', { class: 'muted' }, t('view.savedNone')) : null,
      ...look.views.map((v) =>
        h(
          'div',
          { class: 'saved-view' },
          iconButton('eye', v.name, () => run('view.recall', { view: v.id })),
          textField(v.name, (name) => run('view.rename', { view: v.id, name }), t('view.rename')),
          iconButton('save', t('view.overwrite'), () => run('view.overwrite', { view: v.id })),
          iconButton('export', t('view.exportOne'), () => void saveView(app, v.id)),
          iconButton('trash', t('view.delete'), () => run('view.delete', { view: v.id })),
        ),
      ),
      h('div', { class: 'row' }, button(t('view.add'), () => run('view.save', { display: withDisplay.checked }), { icon: 'plus' }), h('label', { class: 'check' }, withDisplay, h('span', null, t('view.withDisplay')))),
      h('div', { class: 'row' }, button(t('view.saveFile'), () => void saveText(app, 'view.settings')), button(t('view.openFile'), () => void openText(app, 'lview', 'view.load-settings')), button(t('view.importOne'), () => void openText(app, 'lview', 'view.import')), button(t('view.deleteAll'), () => run('view.delete-all'), { disabled: look.views.length === 0 })),
    ),
    section(
      t('view.light'),
      h(
        'div',
        { class: 'row' },
        h('span', { class: 'check' }, colorInput(look.background?.top ?? '#808080', t('view.backgroundTop'), (top) => run('view.background', { top, bottom: look.background?.bottom ?? top })), t('view.backgroundTop')),
        h('span', { class: 'check' }, colorInput(look.background?.bottom ?? '#808080', t('view.backgroundBottom'), (bottom) => run('view.background', { top: look.background?.top ?? bottom, bottom })), t('view.backgroundBottom')),
        button(t('view.backgroundOwn'), () => run('view.background'), { disabled: !look.background }),
      ),
      h('div', { class: 'row', role: 'group', 'aria-label': t('view.lighting') }, lights.map(light)),
      field(t('view.strength'), slider(app, look.strength, { min: 0, max: 4, step: 0.05, digits: 2 }, (strength) => {
        app.engine.execute('view.light', { strength });
        view.setLook(app.engine.state().view);
      })),
    ),
    section(
      t('view.section'),
      field(t('view.sectionOn'), toggle(s.on, (on) => run('view.section', { on }), t('view.sectionOn'))),
      field(t('view.sectionFrame'), toggle(s.frame, (frame) => run('view.section', { frame }), t('view.sectionFrame'))),
      h('p', { class: 'muted' }, t('view.sectionHint')),
      ...(['x', 'y', 'z'] as const).map((axis, k) => sectionField(axis.toUpperCase(), axis, s.at[k as 0]!, 'mm', 20000)),
      ...(['x', 'y', 'z'] as const).map((axis, k) => sectionField(t('view.turnOf', { axis: axis.toUpperCase() }), `turn_${axis}`, s.turn[k as 0]!, '°', 3600)),
    ),
  ];
}

/** Settles the cloth a few frames at a time, so that it is seen and the window answers. */
function settle(app: App): void {
  app.setUi({ draping: false });
  let left = 90;
  const step = () => {
    if (left <= 0 || app.ui.draping) return;
    left -= 3;
    if (app.run('map.settle', { frames: 3 })) requestAnimationFrame(step);
  };
  step();
}

function mapCard(app: App): Node[] {
  const look = app.state.view;
  const { map } = look;
  const run = (command: string, args: Record<string, unknown> = {}) => app.run(command, args);
  const top = { none: null, strain: { at: 1, min: 100.5, max: 400, unit: '%', start: 120 }, stress: { at: 2, min: 1, max: 10000, unit: 'kPa', start: 100 }, pressure: { at: 3, min: 0.1, max: 200, unit: 'kPa', start: 4 }, distance: { at: 4, min: 2, max: 25, unit: 'mm', start: 25 }, fit: null }[map.kind];
  const directed = map.kind === 'strain' || map.kind === 'stress';
  return [
    section(
      t('card.map'),
      field(t('map.kind'), choose((['none', 'strain', 'stress', 'pressure', 'distance', 'fit'] as const).map((value) => ({ value, label: t(`map.${value}`) })), map.kind, (kind) => {
        run('view.map', { map: kind });
        app.setUi({ roomTool: kind === 'none' ? 'hand' : 'probe' });
      })),
      h('p', { class: 'muted' }, t(`about.map.${map.kind}`)),
      map.kind === 'none' ? null : h('div', { class: 'row' }, pressed(button(t('map.probe'), () => app.setUi({ roomTool: app.ui.roomTool === 'probe' ? 'hand' : 'probe' })), app.ui.roomTool === 'probe'), button(t('map.settle'), () => settle(app), { title: t('map.settleHint'), disabled: (app.state.cloth.seconds ?? 0) === 0 })),
    ),
    ...(map.kind === 'none'
      ? []
      : [section(
          t('map.scale'),
          map.kind === 'strain' ? field(t('map.scale'), choose((['garment', 'fabric'] as const).map((value) => ({ value, label: t(`scale.${value}`) })), map.scale, (scale) => run('view.map', { scale }))) : null,
          directed ? field(t('map.directionOf'), choose((['all', 'weft', 'warp', 'bias'] as const).filter((d) => d !== 'bias' || map.kind === 'strain').map((value) => ({ value, label: t(`map.${value}`) })), map.direction, (direction) => run('view.map', { direction }))) : null,
          top && !(map.kind === 'strain' && map.scale === 'fabric') ? field(t('map.max'), numberField(map.max[top.at] ?? top.start, { min: top.min, max: top.max, digits: 1, step: 0.1, unit: top.unit }, (max) => run('view.map', { max }))) : null,
          map.kind === 'fit' ? null : field(t('map.graph'), choose((['smooth', 'steps'] as const).map((value) => ({ value, label: t(`graph.${value}`) })), map.graph, (graph) => run('view.map', { graph }))),
          field(t('map.palette'), choose((['color', 'grey'] as const).map((value) => ({ value, label: t(`palette.${value}`) })), map.palette, (palette) => run('view.map', { palette }))),
          map.kind === 'fit'
            ? null
            : h('div', { class: 'map-steps' }, map.colors.map((c, i) => colorInput(c, t('map.steps', { step: i + 1 }), (color) => run('view.map-color', { step: i + 1, color })))),
          map.kind === 'fit' ? null : h('div', { class: 'row' }, button(t('map.stepsReset'), () => run('view.map-color'))),
        )]),
    section(
      t('map.limits'),
      h('p', { class: 'muted' }, t('map.limitsHint')),
      ...app.state.garment.fabrics.map((f) => {
        const limit = look.limits.find((l) => l.fabric === f.id);
        return field(
          f.name,
          h(
            'span',
            { class: 'row' },
            numberField((limit?.stretch ?? 1) * 100, { min: 0.5, max: 400, digits: 1, step: 0.5, unit: '%' }, (stretch) => run('view.stretch-limit', { fabric: f.id, stretch })),
            limit?.chosen ? iconButton('reset', t('map.limitReset'), () => run('view.stretch-limit', { fabric: f.id })) : null,
          ),
        );
      }),
    ),
  ];
}

const pressed = (el: HTMLButtonElement, on: boolean): HTMLButtonElement => {
  el.setAttribute('aria-pressed', String(on));
  return el;
};

function measuresCard(app: App): Node[] {
  const run = (command: string, args: Record<string, unknown> = {}) => app.run(command, args);
  const length = (v: number | null | undefined) => (v === null || v === undefined ? '–' : formatLength(app, v));
  const tool = (name: 'line' | 'ring' | 'height') => pressed(button(t(`tape.${name}`), () => app.setUi({ roomTool: app.ui.roomTool === name ? 'hand' : name })), app.ui.roomTool === name);
  const hows = (kind: MeasureData['kind'] | null) => (['straight', 'surface', 'taut'] as const).filter((x) => !(kind === 'ring' && x === 'straight')).map((value) => ({ value, label: t(`how.${value}`) }));
  const detail = (m: MeasureData) => {
    const set = (args: Record<string, unknown>) => run('measure.update', { measure: m.measure, ...args });
    return h(
      'div',
      { class: 'measure-detail' },
      field(t('tape.name'), textField(m.name, (name) => set({ name }))),
      field(t('tape.on'), h('span', { class: 'readout' }, t(`on.${m.on}`))),
      m.kind === 'height' ? null : field(t('tape.how'), select(hows(m.kind), m.how, (how) => set({ how }))),
      m.kind === 'line' ? field(t('how.straight'), h('span', { class: 'readout' }, length(m.straight))) : null,
      m.kind === 'height' ? null : field(t('how.surface'), h('span', { class: 'readout' }, length(m.surface))),
      m.kind === 'height' ? null : field(t('how.taut'), h('span', { class: 'readout' }, length(m.taut))),
      m.kind === 'ring' ? field(t('tape.diameter'), h('span', { class: 'readout' }, length(m.diameter))) : null,
      m.kind === 'ring' && m.closed === false ? h('p', { class: 'warn' }, t('tape.open')) : null,
      m.kind === 'ring' ? field(t('tape.tilt'), numberField(m.tilt, { min: -90, max: 90, unit: '°' }, (tilt) => set({ tilt }))) : null,
      m.kind === 'ring' ? field(t('tape.turn'), numberField(m.turn, { min: -360, max: 360, unit: '°' }, (turn) => set({ turn }))) : null,
      m.kind === 'ring' ? null : field(t('tape.marker'), numberField(m.marker, { min: 0, max: 60, unit: 'px' }, (marker) => set({ marker }))),
      field(t('tape.shown'), toggle(m.shown, (shown) => set({ shown }), t('tape.shown'))),
      field(t('tape.labelled'), toggle(m.labelled !== false, (label) => set({ label }), t('tape.labelled'))),
      h('div', { class: 'row' }, button(t('tape.mirror'), () => run('measure.mirror', { measure: m.measure })), button(t('tape.delete'), () => run('measure.delete', { measure: m.measure }), { icon: 'trash' })),
    );
  };
  const body = h('details', { class: 'measure-body' }, h('summary', null, t('tape.body')));
  body.addEventListener('toggle', () => {
    if (!body.open || body.children.length > 1) return;
    const { measures } = app.engine.execute<{ measures: { name: Label; value: number; editable: boolean }[] }>('measure.body');
    for (const m of measures) body.append(field(app.label(m.name), h('span', { class: 'readout', title: m.editable ? t('tape.editable') : undefined }, `${length(m.value)}${m.editable ? ' ✎' : ''}`)));
  });
  return [
    section(
      t('card.measures'),
      field(t('tape.on'), select((['garment', 'mannequin'] as const).map((value) => ({ value, label: t(`on.${value}`) })), app.ui.measureOn, (measureOn) => app.setUi({ measureOn }))),
      field(t('tape.how'), select(hows(null), app.ui.measureHow, (measureHow) => app.setUi({ measureHow }))),
      h('div', { class: 'row' }, tool('line'), tool('ring'), tool('height')),
      h('p', { class: 'muted' }, t('tape.hint')),
      app.measures.length === 0 ? h('p', { class: 'muted' }, t('tape.none')) : null,
      ...app.measures.flatMap((m) => [
        h(
          'button',
          { class: `list-row${app.ui.measure === m.measure ? ' selected' : ''}`, type: 'button', onclick: () => app.setUi({ measure: app.ui.measure === m.measure ? null : m.measure }) },
          h('span', { class: 'tag' }, String(m.measure)),
          h('span', { class: 'row-name' }, m.name),
          h('span', { class: 'row-aux' }, m.value === null ? t('tape.lost') : length(m.value)),
        ),
        app.ui.measure === m.measure ? detail(m) : null,
      ]),
      h(
        'div',
        { class: 'row' },
        button(t('tape.table'), () => void saveText(app, 'measure.table'), { disabled: app.measures.length === 0 }),
        button(t('tape.save'), () => void saveText(app, 'measure.save'), { disabled: app.measures.length === 0 }),
        button(t('tape.load'), () => void openText(app, 'ltape', 'measure.load')),
        button(t('tape.clear'), () => run('measure.clear'), { disabled: app.measures.length === 0 }),
      ),
      body,
    ),
    volumesSection(app),
  ];
}

/** What some pieces enclose, in litres: measured from the pieces chosen, and kept as it was measured. */
function volumesSection(app: App): HTMLElement {
  const volumes = app.state.garment.trims.volumes;
  const pieces = selected(app);
  const litres = (v: number) => t('volume.litres', { litres: v.toFixed(2) });
  const measure = () => {
    const made = app.run<{ volume: number }>('volume.measure', { patterns: pieces });
    if (made) app.setUi({ volume: made.volume });
  };
  const detail = (v: (typeof volumes)[number]) => {
    const set = (args: Record<string, unknown>) => app.run('volume.update', { volume: v.id, ...args });
    return h(
      'div',
      { class: 'measure-detail' },
      field(t('tape.name'), textField(v.name, (name) => set({ name }))),
      field(t('volume.result'), h('span', { class: 'readout' }, litres(v.now))),
      v.scale === 1 ? null : field(t('volume.measured'), h('span', { class: 'readout' }, litres(v.litres))),
      field(t('volume.pieces'), h('span', { class: 'readout' }, v.patterns.map((id) => patternName(app, id)).join(', '))),
      field(t('volume.scale'), numberField(v.scale * 100, { min: 50, max: 150, step: 1, unit: '%' }, (s) => set({ scale: s / 100 })), t('volume.scaleHint')),
      field(t('volume.target'), numberField(v.target ?? 0, { min: 0, max: 10000, step: 0.1, digits: 2, unit: 'L' }, (target) => set({ target })), t('volume.targetHint')),
      field(t('volume.tolerance'), numberField(v.tolerance, { min: 0, max: 10000, step: 0.1, digits: 2, unit: v.percent ? '%' : 'L' }, (tolerance) => set({ tolerance }))),
      field(t('volume.unit'), segmented([{ value: 'litres', label: t('volume.unit.litres') }, { value: 'percent', label: t('volume.unit.percent') }], v.percent ? 'percent' : 'litres', (unit) => set({ unit }))),
      v.within === null ? null : h('p', { class: v.within ? 'muted' : 'warn' }, v.within ? t('volume.within') : t('volume.outside')),
      h('div', { class: 'row' }, button(t('volume.reset'), () => app.run('volume.reset', { volume: v.id }), { disabled: v.scale === 1 }), button(t('volume.delete'), () => { if (app.run('volume.delete', { volume: v.id })) app.setUi({ volume: null }); }, { icon: 'trash' })),
    );
  };
  return section(
    t('volume.title'),
    h('p', { class: 'muted' }, t('volume.hint')),
    h('div', { class: 'row' }, button(t('volume.measure'), measure, { disabled: pieces.length === 0 }), h('span', { class: 'muted' }, pieces.length === 0 ? t('volume.choose') : pieces.length === 1 ? patternName(app, pieces[0]!) : t('align.count', { count: pieces.length }))),
    volumes.length === 0 ? h('p', { class: 'muted' }, t('volume.none')) : null,
    ...volumes.flatMap((v) => [
      h(
        'button',
        { class: `list-row${app.ui.volume === v.id ? ' selected' : ''}`, type: 'button', onclick: () => app.setUi({ volume: app.ui.volume === v.id ? null : v.id }) },
        h('span', { class: 'tag' }, String(v.id)),
        h('span', { class: 'row-name' }, v.name),
        h('span', { class: 'row-aux' }, litres(v.now)),
      ),
      app.ui.volume === v.id ? detail(v) : null,
    ]),
  );
}

function arrangeCard(app: App): Node[] {
  const { view: look, cloth, preferences } = app.state;
  const run = (command: string, args: Record<string, unknown> = {}) => app.run(command, args);
  const picked = selected(app);
  const id = picked[0];
  let standing: Standing | null = null;
  try {
    standing = id === undefined ? null : app.engine.execute<Standing>('arrange.where', { pattern: id });
  } catch {
    // The piece is gone: there is nothing to say about it.
  }
  const adjust = (args: Record<string, unknown>) => run('arrange.adjust', { pattern: id, ...args });
  return [
    section(
      t('arrange.points'),
      field(t('show.points'), toggle(look.show.points, (points) => run('view.show', { points }), t('show.points'))),
      field(t('show.volumes'), toggle(look.show.volumes, (volumes) => run('view.show', { volumes }), t('show.volumes'))),
      h('p', { class: 'muted' }, t('arrange.hint')),
      standing && !standing.placed ? field(t('arrange.where'), h('span', { class: 'readout' }, t('arrange.nowhere'))) : null,
      ...(standing?.placed
        ? [
            field(t('arrange.where'), h('span', { class: 'readout' }, (standing.away ?? 0) > 1 ? t('arrange.away', { name: app.label(standing.name!), away: formatLength(app, standing.away!) }) : app.label(standing.name!))),
            field(t('arrange.around'), numberField(standing.around!, { min: -360, max: 360, unit: '°' }, (around) => adjust({ around }))),
            field(t('arrange.along'), numberField(standing.along!, { min: -1500, max: 1500, unit: 'mm' }, (along) => adjust({ along }))),
            field(t('arrange.offset'), numberField(standing.offset!, { min: -100, max: 500, unit: 'mm' }, (offset) => adjust({ offset }))),
            field(t('arrange.orientation'), select((['0', '90', '180', '270'] as const).map((value) => ({ value, label: `${value}°` })), standing.orientation!, (orientation) => adjust({ orientation }))),
            field(t('arrange.flatPiece'), toggle(standing.flat!, (flat) => adjust({ flat }), t('arrange.flatPiece'))),
            h('div', { class: 'row' }, button(t('arrange.over'), () => run('arrange.turn-over', { pattern: id, axis: 'horizontal' })), button(t('arrange.overUp'), () => run('arrange.turn-over', { pattern: id, axis: 'vertical' }))),
          ]
        : []),
      h('div', { class: 'row' }, pressed(button(t('arrange.place'), () => app.setUi({ roomTool: app.ui.roomTool === 'place' ? 'hand' : 'place' }), { disabled: picked.length === 0 && app.ui.selection?.kind !== 'prop' }), app.ui.roomTool === 'place')),
    ),
    section(
      t('arrange.all'),
      h(
        'div',
        { class: 'row' },
        button(t('arrange.auto'), () => {
          const done = run('arrange.auto') as { placed: number; leftOut: number[] } | null;
          if (done) app.say(t('arrange.autoDone', { placed: done.placed, left: done.leftOut.length }));
        }),
        button(t('arrange.flatAll'), () => run('arrange.flat')),
        button(t('arrange.flatSelected'), () => run('arrange.flat', { patterns: picked }), { disabled: picked.length === 0 }),
        button(t('arrange.reset'), () => run('cloth.reset-pieces', { patterns: picked }), { disabled: picked.length === 0 || (cloth.seconds ?? 0) === 0 }),
      ),
    ),
    section(
      t('arrange.handle'),
      field(t('arrange.axes'), select((['room', 'piece', 'screen'] as const).map((value) => ({ value, label: t(`axes.${value}`) })), preferences.axes, (axes) => run('session.preferences', { axes }))),
    ),
  ];
}

/** The card over the fitting room. */
export function roomCard(app: App, view: View3d): HTMLElement {
  const title = h('strong');
  const body = h('div', { class: 'card-body' });
  const root = h('div', { class: 'ov room-card', role: 'region', hidden: true }, h('div', { class: 'help-head' }, title, iconButton('close', t('card.close'), () => app.setUi({ roomCard: null, roomTool: app.ui.roomTool === 'pin' ? 'pin' : 'hand' }), { size: 14 })), body);
  let shown = '';
  const render = () => {
    const card = app.ui.roomCard;
    root.hidden = card === null;
    if (!card) return;
    title.textContent = t(`card.${card}`);
    root.setAttribute('aria-label', t(`card.${card}`));
    const top = body.scrollTop;
    const open = body.querySelector('details')?.open;
    setChildren(body, card === 'view' ? displayCard(app, view) : card === 'map' ? mapCard(app) : card === 'measures' ? measuresCard(app) : card === 'design' ? designCard(app) : arrangeCard(app));
    const details = body.querySelector('details');
    if (open && details) details.open = true;
    body.scrollTop = shown === card ? top : 0;
    shown = card;
  };
  app.subscribe((change) => {
    // A slider that is being dragged must not be replaced under the pointer.
    if (change !== 'frame' && !(document.activeElement instanceof HTMLInputElement && document.activeElement.type === 'range' && root.contains(document.activeElement))) render();
  });
  render();
  return root;
}

