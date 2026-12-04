// The mannequin in the inspector, beyond its main measurements: its pose, its joints, the finer
// measurements, its skin and its movements.

import type { App } from '../app';
import { button, field, iconButton, numberField, segmented, select, slider, toggle } from '../controls';
import { h } from '../dom';
import { ANGLES, type FigureData, jointsOf, loadFile, type MeasurementData, type PosesData, type Posing, reachFor } from '../mannequin';
import { t } from '../strings';
import { formatLength, lengthField } from './inspector';
import { sizeTable } from './size-table';
import { fileJoints, rolesPart } from './skeleton';
import { tapesPart } from '../tapes3d';

/** Parts a person folded open stay open while the panel is drawn again. */
const open = new Set<string>(['pose', 'convert']);

function part(key: string, title: string, content: () => (Node | null | false)[]): HTMLElement {
  const body = h('div', { class: 'fold-body' }, open.has(key) ? content() : null);
  const fold = h('details', { class: 'fold', open: open.has(key), 'data-part': key }, h('summary', null, title), body);
  fold.addEventListener('toggle', () => {
    if (fold.open === open.has(key)) return;
    if (fold.open) open.add(key);
    else open.delete(key);
    body.replaceChildren(...(fold.open ? content().filter((x): x is Node => Boolean(x)) : []));
  });
  return fold;
}

export function mannequinParts(app: App): HTMLElement {
  const av = app.state.garment.avatar;
  const imported = av.imported;
  const posable = !imported || Boolean(av.rigged);
  return h(
    'section',
    { class: 'section mannequin-parts' },
    h(
      'div',
      { class: 'section-body' },
    posable ? null : part('convert', t('rig.title'), () => convert(app)),
    posable ? part('pose', t('pose.title'), () => pose(app)) : null,
    posable ? part('joints', t('joint.title'), () => joints(app)) : null,
    posable ? part('motion', t('motion.title'), () => motion(app)) : null,
    imported ? null : part('details', t('detail.title'), () => details(app)),
    part('tapes', t('tapes.title'), () => tapesPart(app)),
    part('table', t('table.title'), () => sizeTable(app)),
    part('looks', t('looks.title'), () => looks(app)),
    part('skin', t('skin.title'), () => skin(app)),
    ),
  );
}

/** The built-in body whose skeleton an imported one is given. */
let rigAs: 'female' | 'male' | null = null;

/** Whether an imported body that brought a skeleton is given its own or the built-in one. */
let ownSkeleton = true;

function convert(app: App): (Node | null)[] {
  const body = rigAs ?? app.state.garment.avatar.body;
  const file = fileJoints(app);
  const own = Boolean(file) && ownSkeleton;
  return [
    h('p', { class: 'muted' }, t('pose.noSkeleton')),
    file
      ? field(
          t('skeleton.which'),
          segmented(
            [
              { value: 'own', label: t('skeleton.itsOwn') },
              { value: 'builtin', label: t('skeleton.builtin') },
            ],
            own ? 'own' : 'builtin',
            (v) => {
              ownSkeleton = v === 'own';
              app.setUi({});
            },
          ),
        )
      : null,
    ...(file && own ? rolesPart(app, file) : []),
    field(
      t('rig.as'),
      segmented(
        [
          { value: 'female', label: t('avatar.female') },
          { value: 'male', label: t('avatar.male') },
        ],
        body,
        (b) => {
          rigAs = b;
          app.setUi({});
        },
      ),
    ),
    h('div', { class: 'row' }, button(t('rig.give'), () => app.run('avatar.rig', { body, own }), { icon: 'joints', primary: true, disabled: own && !file?.ready })),
    h('p', { class: 'muted' }, t(own ? 'skeleton.rigHint' : 'rig.hint')),
  ];
}

let handsOnly = false;
let keyframe = false;
let alone = false;
let seconds = 0.5;

function pose(app: App): (Node | null)[] {
  const data = app.engine.execute<PosesData>('avatar.poses');
  const place = app.engine.execute<{ at: [number, number, number] }>('avatar.joints').at;
  const garment = !alone;
  const turn = jointsOf(app)[0]?.turn[2] ?? 0;
  const chips = data.poses.map((p) => h('button', { class: 'chip', type: 'button', 'data-pose': p.key, onclick: () => app.run('avatar.pose', { pose: p.key }) }, app.label(p.title)));
  const saved = data.saved.map((name) =>
    h(
      'span',
      { class: 'chip-pair' },
      h('button', { class: 'chip', type: 'button', onclick: () => app.run('avatar.pose', { saved: name }) }, name),
      iconButton('close', t('pose.forget'), () => app.run('avatar.forget-pose', { name }), { size: 12 }),
    ),
  );
  const free = () => {
    let number = data.saved.length + 1;
    while (data.saved.includes(t('pose.keepName', { number }))) number += 1;
    return t('pose.keepName', { number });
  };
  const at = (key: 'x' | 'y' | 'z', i: number) =>
    h('label', { class: 'axis' }, h('span', null, key.toUpperCase()), lengthField(app, place[i]!, { min: key === 'y' ? 0 : -3000, max: 3000 }, (v) => app.run('avatar.move', { [key]: v, garment })));
  return [
    h('div', { class: 'row' }, chips),
    saved.length > 0 ? field(t('pose.saved'), h('div', { class: 'row' }, saved)) : null,
    h('p', { class: 'muted' }, t('pose.hint')),
    h('div', { class: 'row' }, button(t('pose.flip'), () => app.run('avatar.flip-pose'), { icon: 'flip' }), button(t('pose.reset'), () => app.run('avatar.reset-joints'), { icon: 'reset' }), button(t('pose.keep'), () => app.run('avatar.keep-pose', { name: free() }), { icon: 'pin' })),
    app.state.garment.avatar.figure?.registered ? h('div', { class: 'row' }, button(t('skeleton.cameIn'), () => app.run('avatar.registered-pose'), { icon: 'reset' })) : null,
    h(
      'div',
      { class: 'row' },
      button(t('pose.open'), () => void loadFile(app, 'lpose', 'avatar.load-pose', { hands: handsOnly, keyframe }), { icon: 'open' }),
      button(t('pose.save'), () => void app.saveResult('avatar.save-pose', { hands: handsOnly }), { icon: 'save' }),
    ),
    field(
      t('pose.hands'),
      toggle(handsOnly, (v) => {
        handsOnly = v;
        app.setUi({});
      }, t('pose.hands')),
    ),
    field(
      t('pose.keyframe'),
      toggle(keyframe, (v) => {
        keyframe = v;
        app.setUi({});
      }, t('pose.keyframe')),
      t('pose.keyframeHint'),
    ),
    field(t('pose.place'), h('div', { class: 'row axes' }, at('x', 0), at('y', 1), at('z', 2))),
    field(
      t('pose.turn'),
      slider(app, turn, { min: -180, max: 180, unit: '°' }, (v, gesture) => app.run('avatar.move', { turn: v, garment, gesture })),
    ),
    h('div', { class: 'row' }, button(t('pose.center'), () => app.run('avatar.move-to', { place: 'center', garment })), button(t('pose.ground'), () => app.run('avatar.move-to', { place: 'ground', garment }))),
    field(
      t('pose.alone'),
      toggle(alone, (v) => {
        alone = v;
        app.setUi({});
      }, t('pose.alone')),
      t('pose.aloneHint'),
    ),
  ];
}

function joints(app: App): (Node | null)[] {
  const p = app.ui.posing;
  const set = (patch: Partial<Posing>) => app.setUi({ posing: { ...p, ...patch } });
  const flag = (key: 'names' | 'xray' | 'symmetric', label: string) => field(label, toggle(p[key], (v) => set({ [key]: v }), label));
  const show = field(
    t('joint.show'),
    toggle(p.on, (on) => set({ on }), t('joint.show')),
  );
  if (!p.on) return [show];
  const list = jointsOf(app);
  const joint = list.find((j) => j.key === p.joint);
  const keep = (key: 'hold' | 'still', label: string) =>
    field(
      label,
      toggle(p[key].includes(p.joint), (v) => set({ [key]: v ? [...p[key], p.joint] : p[key].filter((k) => k !== p.joint) }), label),
    );
  return [
    show,
    flag('names', t('joint.names')),
    flag('xray', t('joint.xray')),
    field(
      t('joint.size'),
      slider(app, p.size, { min: 6, max: 24, unit: 'px' }, (size) => {
        // Drawn at once, without redrawing the panel under the hand.
        p.size = size;
        app.frame();
      }),
    ),
    field(
      t('joint.mode'),
      segmented(
        [
          { value: 'ik', label: t('joint.ik') },
          { value: 'fk', label: t('joint.fk') },
        ],
        p.linked ? 'ik' : 'fk',
        (mode) => set({ linked: mode === 'ik' }),
      ),
      t('joint.modeHint'),
    ),
    p.linked
      ? field(
          t('joint.range'),
          segmented(
            [
              { value: 'part', label: t('joint.part') },
              { value: 'body', label: t('joint.body') },
            ],
            p.range,
            (range) => set({ range }),
          ),
          t('joint.rangeHint'),
        )
      : null,
    flag('symmetric', t('joint.symmetric')),
    h('p', { class: 'muted' }, t('joint.pick')),
    field(
      t('joint.which'),
      select([{ value: '', label: t('pose.choose') }, ...list.map((j) => ({ value: j.key, label: app.label(j.title) }))], p.joint, (key) => set({ joint: key })),
    ),
    ...(joint
      ? [
          ...ANGLES.flatMap((name, k) => {
            const [min, max] = joint.limits[k]!;
            if (min === max) return [];
            return [
              field(
                t(`joint.${name}`),
                slider(app, joint.turn[k]!, { min, max, unit: '°' }, (v, gesture) => app.run('avatar.joint', { joint: joint.key, [name]: v, symmetric: app.ui.posing.symmetric, gesture })),
              ),
            ];
          }),
          field(
            t('joint.at'),
            h(
              'div',
              { class: 'row axes' },
              (['x', 'y', 'z'] as const).map((axis, k) =>
                h('label', { class: 'axis' }, h('span', null, axis.toUpperCase()), lengthField(app, joint.at[k]!, { min: -3000, max: 3000 }, (v) => {
                  const to = [...joint.at] as [number, number, number];
                  to[k] = v;
                  reachFor(app, joint.key, to, list, app.gesture());
                })),
              ),
            ),
            t('joint.atHint'),
          ),
          joint.key === 'hips' && !app.state.garment.avatar.imported
            ? field(t('joint.scale'), numberField(100, { min: 70, max: 130, unit: '%' }, (v) => app.run('avatar.set', { height: (app.state.garment.avatar.height * v) / 100 })), t('joint.scaleHint'))
            : null,
          keep('hold', t('joint.hold')),
          keep('still', t('joint.still')),
          h('div', { class: 'row' }, button(t('joint.resetOne'), () => app.run('avatar.reset-joints', { joint: joint.key, symmetric: p.symmetric }), { icon: 'reset' })),
        ]
      : []),
  ];
}

function motion(app: App): (Node | null)[] {
  const data = app.engine.execute<PosesData>('avatar.poses');
  const m = data.motion;
  const { plays } = app.state.mannequin;
  return [
    m ? h('p', { class: 'readout' }, t('motion.own', { name: m.name, beats: m.beats, seconds: Math.round(m.seconds * 10) / 10 })) : null,
    h(
      'div',
      { class: 'row' },
      data.motions.map((x) => h('button', { class: 'chip', type: 'button', 'data-motion': x.key, onclick: () => app.run('avatar.motion', { motion: x.key }) }, app.label(x.title))),
      m ? h('button', { class: 'chip', type: 'button', onclick: () => app.run('avatar.motion') }, t('motion.none')) : null,
    ),
    h(
      'div',
      { class: 'row' },
      plays
        ? button(t(app.ui.draping ? 'motion.pause' : 'motion.goOn'), () => app.drape(), { icon: app.ui.draping ? 'pause' : 'play', primary: true })
        : button(t('motion.play'), () => app.run('avatar.play'), { icon: 'play', primary: true, disabled: !m }),
      plays ? button(t('motion.end'), () => app.run('avatar.play', { on: false })) : null,
    ),
    h('p', { class: 'muted' }, t('motion.hint')),
    field(
      t('motion.seconds'),
      numberField(seconds, { min: 0.05, max: 60, step: 0.1, digits: 2, unit: 's' }, (v) => {
        seconds = v;
      }),
    ),
    h('div', { class: 'row' }, button(t('motion.add'), () => app.run('avatar.add-beat', { seconds }), { icon: 'plus' }), button(t('motion.remove'), () => app.run('avatar.remove-beat'), { disabled: !m })),
    h(
      'div',
      { class: 'row' },
      button(t('pose.open'), () => void loadFile(app, 'lmotion', 'avatar.load-motion'), { icon: 'open' }),
      button(t('pose.save'), () => void app.saveResult('avatar.save-motion'), { icon: 'save', disabled: !m }),
    ),
  ];
}

function details(app: App): (Node | null)[] {
  const { list } = app.engine.execute<{ list: MeasurementData[] }>('avatar.measurements');
  const set = (measure: string, value?: number, gesture?: string) => app.run('avatar.detail', { measure, ...(value === undefined ? {} : { value }), ...(gesture ? { gesture } : {}) });
  const lengths = list
    .filter((m) => m.length && !m.main)
    .map((m) => {
      const fixed = m.asked !== null;
      const reads = m.reads ?? 0;
      const tick = h('input', { type: 'checkbox', checked: fixed, 'aria-label': app.label(m.title), onchange: () => set(m.key, fixed ? undefined : Math.round(reads)) });
      // What the body could not be brought to is said beside what was asked.
      const off = fixed && Math.abs(reads - m.asked!) >= 1;
      return h(
        'div',
        { class: 'detail', 'data-measure': m.key },
        h('label', null, tick, h('span', null, app.label(m.title))),
        fixed ? lengthField(app, m.asked!, { min: m.least, max: m.most }, (v) => set(m.key, v)) : h('span', { class: 'readout' }, formatLength(app, reads)),
        off ? h('p', { class: 'muted' }, t('detail.reads', { length: formatLength(app, reads) })) : null,
      );
    });
  const shapes = list.filter((m) => !m.length).map((m) => field(app.label(m.title), commitSlider(m.asked ?? 0, (v) => set(m.key, v === 0 ? undefined : v))));
  return [
    h('p', { class: 'muted' }, t('detail.hint')),
    ...lengths,
    h('h4', { class: 'fold-head' }, t('detail.shapes')),
    ...shapes,
    h(
      'div',
      { class: 'row' },
      button(t('pose.open'), () => void loadFile(app, 'lsize', 'avatar.load-size'), { icon: 'open' }),
      button(t('pose.save'), () => void app.saveResult('avatar.save-size'), { icon: 'save' }),
      button(t('detail.reset'), () => app.run('avatar.reset-size'), { icon: 'reset' }),
    ),
  ];
}

/** A slider that says its value when it is let go: shaping the body takes too long for every step. */
function commitSlider(value: number, onCommit: (value: number) => void): HTMLElement {
  const readout = h('span', { class: 'slider-value' }, String(value));
  const range = h('input', { type: 'range', min: -100, max: 100, step: 5, value, oninput: () => (readout.textContent = range.value), onchange: () => onCommit(Number(range.value)) });
  return h('div', { class: 'slider' }, range, readout);
}

/** Hair and shoes of simple shapes, and heels to stand on. */
function looks(app: App): (Node | null)[] {
  const figure: FigureData = app.state.garment.avatar.figure ?? {};
  const { hair, shoes } = figure;
  const colour = (value: string, label: string, command: string) => {
    const picker = h('input', { class: 'color', type: 'color', value, 'aria-label': label, onchange: () => app.run(command, { color: picker.value }) });
    return field(label, picker);
  };
  const posable = !app.state.garment.avatar.imported || Boolean(app.state.garment.avatar.rigged);
  return [
    field(
      t('looks.hair'),
      select(
        [
          { value: 'none', label: t('looks.none') },
          { value: 'short', label: t('looks.short') },
          { value: 'bob', label: t('looks.bob') },
          { value: 'bun', label: t('looks.bun') },
        ],
        hair?.style ?? 'none',
        (style) => app.run('avatar.hair', { style }),
      ),
    ),
    hair ? colour(hair.color, t('looks.hairColor'), 'avatar.hair') : null,
    field(
      t('looks.shoes'),
      select(
        [
          { value: 'none', label: t('looks.barefoot') },
          { value: 'low', label: t('looks.low') },
          { value: 'boots', label: t('looks.boots') },
        ],
        shoes?.style ?? 'none',
        (style) => app.run('avatar.shoes', { style }),
      ),
    ),
    shoes ? field(t('looks.heel'), lengthField(app, shoes.heel, { min: 0, max: 150 }, (heel) => app.run('avatar.shoes', { heel }))) : null,
    shoes ? colour(shoes.color, t('looks.shoesColor'), 'avatar.shoes') : null,
    shoes && posable ? field(t('looks.raised'), toggle(shoes.raised, (raised) => app.run('avatar.heels', { raised }), t('looks.raised')), t('looks.raisedHint')) : null,
    h(
      'div',
      { class: 'row' },
      button(t('avatar.fileOpen'), () => void loadFile(app, 'looma', 'avatar.open-file'), { icon: 'open' }),
      button(t('avatar.fileSave'), () => void app.saveResult('avatar.save-file'), { icon: 'save' }),
    ),
  ];
}

function skin(app: App): (Node | null)[] {
  const g = app.state.garment;
  const figure: FigureData = g.avatar.figure ?? {};
  const set = (args: Record<string, unknown>) => app.run('avatar.surface', args);
  const grip = (label: string, name: string, value: number) => field(label, numberField(value, { min: 0, max: 10, step: 0.1, digits: 1 }, (v) => set({ [name]: v })), t('skin.gripHint'));
  const color = figure.skin?.color;
  const picker = h('input', { class: 'color', type: 'color', value: color ?? '#9e9e9e', 'aria-label': t('skin.color'), onchange: () => set({ color: picker.value }) });
  return [
    field(t('skin.offset'), numberField(g.simulation.collisionGap, { min: 0.5, max: 20, step: 0.5, digits: 1, unit: 'mm' }, (offset) => set({ offset }))),
    grip(t('skin.rest'), 'friction_rest', figure.skin?.hold ?? 1),
    grip(t('skin.sliding'), 'friction_sliding', figure.skin?.slide ?? 1),
    field(t('skin.solid'), toggle(figure.solid ?? true, (solid) => set({ solid }), t('skin.solid'))),
    field(
      t('skin.divide'),
      segmented(
        [
          { value: '0', label: t('skin.divide0') },
          { value: '1', label: '×4' },
          { value: '2', label: '×16' },
        ],
        String(figure.divide ?? 0) as '0' | '1' | '2',
        (v) => set({ divide: Number(v) }),
      ),
      t('skin.divideHint'),
    ),
    field(t('skin.color'), h('div', { class: 'row' }, picker, color ? button(t('skin.plain'), () => set({ color: '' })) : null)),
  ];
}
