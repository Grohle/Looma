// What the panels show of objects as hardware: how the cloth treats them, the article they are one of,
// the threads they hang by, copies and groups; the list of objects with the trims ready to add; and the
// piece that becomes a rigid trim.

import type { App } from '../app';
import { button, field, iconButton, numberField, section, segmented, textField, toggle } from '../controls';
import { h } from '../dom';
import type { PropData } from '../engine';
import { safeFileName } from '../host';
import { t } from '../strings';
import { MOTIONS, type Motion, pickedProps, pickProp, selectAllProps, SHAPES, startTying, stateOf } from '../wares';
import { patternName } from './inspector';

/** Whether a size typed along one axis takes the other two along. */
let keepRatio = true;

const behave = (app: App, props: number[], args: Record<string, unknown>) => app.run('prop.behave', { props, ...args });

function clothSection(app: App, props: number[], p: PropData): HTMLElement {
  const w = p.ware;
  return section(
    t('ware.cloth'),
    p.attach
      ? h('p', { class: 'muted' }, t('ware.fastenedNote'))
      : // Its own row: the three words do not fit beside a label in every language.
        h(
          'div',
          { class: 'ware-motion', title: t('ware.motionHint') },
          h('span', { class: 'field-label' }, t('ware.motion')),
          segmented(MOTIONS.map((m) => ({ value: m, label: t(`motion.${m}`) })), w.motion, (motion: Motion) => behave(app, props, { motion })),
        ),
    field(t('ware.solid'), toggle(w.solid, (solid) => behave(app, props, { solid }), t('ware.solid'))),
    field(t('ware.gap'), numberField(w.gap, { min: 0, max: 20, step: 0.1, digits: 1, unit: 'mm' }, (gap) => behave(app, props, { gap }))),
    field(t('ware.hidden'), toggle(w.hidden, (hidden) => behave(app, props, { hidden }), t('ware.hidden'))),
    field(t('ware.colors'), toggle(app.ui.ware.tint, (tint) => app.setUi({ ware: { ...app.ui.ware, tint } }), t('ware.colors'))),
  );
}

function articleSection(app: App, p: PropData): HTMLElement {
  const w = p.ware;
  const article = (args: Record<string, unknown>) => app.run('prop.article', { prop: p.id, ...args });
  const axis = (k: 0 | 1 | 2, label: string) =>
    field(label, numberField(w.stretch[k] * 100, { min: 1, max: 10000, digits: 1, unit: '%' }, (v) => article({ [(['sx', 'sy', 'sz'] as const)[k]]: v / 100, keep: keepRatio })));
  let parts: string[] = [];
  try {
    parts = app.engine.execute<{ parts: string[] }>('prop.parts', { prop: p.id }).parts;
  } catch {
    // An object the engine no longer has is redrawn in a moment.
  }
  const kin = app.state.garment.props.filter((x) => w.family !== 0 && x.ware.family === w.family).length;
  return section(
    t('ware.article'),
    h('p', { class: 'muted' }, kin > 1 ? t('ware.articleShared', { count: kin }) : t('ware.articleHint')),
    field(t('ware.weight'), numberField(w.weight, { min: 0, max: 5000, step: 0.1, digits: 1, unit: 'g' }, (weight) => article({ weight })), t('ware.weightHint')),
    axis(0, t('ware.sizeX')),
    axis(1, t('ware.sizeY')),
    axis(2, t('ware.sizeZ')),
    field(
      t('ware.keep'),
      toggle(keepRatio, (keep) => {
        keepRatio = keep;
        app.setUi({});
      }, t('ware.keep')),
    ),
    field(t('ware.shine'), numberField(w.shine * 100, { min: 0, max: 100, digits: 0, unit: '%' }, (v) => article({ shine: v / 100 }))),
    field(t('ware.item'), textField(w.item, (item) => article({ item }))),
    field(t('ware.supplier'), textField(w.supplier, (supplier) => article({ supplier }))),
    parts.length > 1 ? h('p', { class: 'muted' }, t('ware.parts')) : null,
    ...(parts.length > 1 ? parts.map((name, i) => field(t('ware.part', { n: i + 1 }), textField(name, (value) => app.run('prop.name-part', { prop: p.id, part: i + 1, name: value })))) : []),
  );
}

function threadsSection(app: App, p: PropData): HTMLElement {
  const tying = app.ui.ware.tying?.prop === p.id;
  const can = !p.attach && p.ware.motion !== 'off';
  const tie = button(tying ? t('common.cancel') : t('ware.tie'), () => startTying(app, p.id), { disabled: !can && !tying });
  tie.setAttribute('aria-pressed', String(tying));
  return section(
    t('ware.threads'),
    ...p.ware.ties.map((x) =>
      h(
        'div',
        { class: 'row ware-tie' },
        h('span', { class: 'row-name' }, t('ware.thread', { name: patternName(app, x.pattern) })),
        button(t('ware.untie'), () => app.run('prop.untie', { prop: p.id, tie: x.id })),
      ),
    ),
    h('div', { class: 'row' }, tie),
    h('p', { class: 'muted' }, tying ? t(app.ui.ware.tying?.at ? 'ware.tieHint2' : 'ware.tieHint1') : can ? t('ware.tieAbout') : t('ware.tieCannot')),
  );
}

/** Copies, as they come out picked. */
function copy(app: App, props: number[], args: Record<string, unknown>, how = 'prop.copy'): void {
  const made = app.run<{ props: number[] }>(how, { props, ...args });
  const [first, ...rest] = made?.props ?? [];
  if (first !== undefined) app.setUi({ selection: { kind: 'prop', id: first }, ware: { ...app.ui.ware, also: rest } });
}

function copySection(app: App, props: number[], fastened: boolean): HTMLElement {
  return section(
    t('ware.copies'),
    h(
      'div',
      { class: 'row' },
      button(t('ware.copy'), () => copy(app, props, {}), { icon: 'duplicate' }),
      button(t('ware.mirrorLinked'), () => copy(app, props, { mirror: true, kin: 'linked' }), { icon: 'flip' }),
      button(t('ware.mirrorNew'), () => copy(app, props, { mirror: true, kin: 'new' })),
      fastened ? button(t('ware.symmetric'), () => copy(app, props, { kin: 'linked' }, 'prop.copy-symmetric')) : null,
    ),
  );
}

async function saveTrim(app: App, p: PropData): Promise<void> {
  try {
    const file = app.engine.execute<{ file: string; text: string }>('prop.save', { prop: p.id });
    const target = await app.host.save(safeFileName(p.name, 'looma-trim'), file.text);
    if (target) app.say(t('file.saved', { name: target.name }));
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

async function openTrim(app: App): Promise<void> {
  try {
    const file = await app.host.openBinary(['looma-trim']);
    if (!file) return;
    const made = app.run<{ prop: number }>('prop.open', { text: new TextDecoder().decode(file.bytes) });
    if (made) pickProp(app, made.prop, false);
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

function groupRow(app: App, props: number[], p: PropData): HTMLElement {
  const grouped = props.some((id) => app.state.garment.props.find((x) => x.id === id)?.ware.group != null);
  return h(
    'div',
    { class: 'row' },
    props.length > 1 ? button(t('ware.group'), () => app.run('prop.group', { props }), { disabled: props.some((id) => !!app.state.garment.props.find((x) => x.id === id)?.attach) }) : null,
    grouped ? button(t('ware.ungroup'), () => app.run('prop.ungroup', { props })) : null,
    p.ware.group != null && props.length === 1 ? h('span', { class: 'muted' }, t('ware.inGroup', { count: app.state.garment.props.filter((x) => x.ware.group === p.ware.group).length })) : null,
  );
}

/** What the inspector shows of one object besides its place. */
export function wareSections(app: App, p: PropData): HTMLElement[] {
  const props = [p.id];
  return [
    clothSection(app, props, p),
    articleSection(app, p),
    p.attach ? section(t('ware.threads'), h('p', { class: 'muted' }, t('ware.tieCannot'))) : threadsSection(app, p),
    copySection(app, props, !!p.attach),
    section(
      t('ware.more'),
      groupRow(app, props, p),
      h('div', { class: 'row' }, button(t('ware.save'), () => void saveTrim(app, p), { icon: 'save' }), button(t('ware.selectAll'), () => selectAllProps(app))),
    ),
  ];
}

/** What the inspector shows of several objects picked together. */
export function severalProps(app: App, props: number[]): [HTMLElement[], string] {
  const all = props.map((id) => app.state.garment.props.find((x) => x.id === id)).filter((x): x is PropData => !!x);
  const first = all[0];
  if (!first) return [[], t('ware.several', { count: 0 })];
  return [
    [
      clothSection(app, props, first),
      section(
        t('ware.sizeAll'),
        h('p', { class: 'muted' }, t('ware.sizeAllHint')),
        h(
          'div',
          { class: 'row' },
          [50, 90, 110, 200].map((by) => button(`${by} %`, () => app.run('prop.size', { props, by: by / 100 }))),
        ),
      ),
      copySection(app, props, all.every((x) => !!x.attach)),
      section(
        t('ware.more'),
        groupRow(app, props, first),
        h('div', { class: 'row' }, button(t('common.delete'), () => props.forEach((prop) => app.run('prop.delete', { prop })), { icon: 'trash' })),
      ),
    ],
    t('ware.several', { count: all.length }),
  ];
}

/** The objects of the garment, and the trims ready to add. */
export function objectsList(app: App): (Node | null)[] {
  const g = app.state.garment;
  const picked = pickedProps(app);
  const add = (shape: string) => {
    const made = app.run<{ prop: number }>('prop.make', { shape });
    if (made) pickProp(app, made.prop, false);
  };
  return [
    g.props.length > 0
      ? h(
          'div',
          { class: 'list-head' },
          h('span', null, t('ware.objects')),
          h(
            'span',
            { class: 'tools' },
            iconButton('eye', t('ware.showAll'), () => app.run('prop.show-all'), { disabled: !g.props.some((p) => p.ware.hidden) }),
            iconButton('select', t('ware.selectAll'), () => selectAllProps(app)),
          ),
        )
      : h('div', { class: 'empty' }, h('p', null, t('left.noObjects'))),
    ...g.props.map((p) =>
      h(
        'button',
        {
          class: `list-row${picked.includes(p.id) ? ' selected' : ''}${p.ware.hidden ? ' muted' : ''}`,
          type: 'button',
          title: t('ware.pickHint'),
          onclick: (e: MouseEvent) => pickProp(app, p.id, e.shiftKey || e.ctrlKey || e.metaKey),
        },
        h('span', { class: 'swatch', style: `background:${p.color}` }),
        h('span', { class: 'row-name' }, p.name),
        h('span', { class: 'row-aux' }, p.attach ? patternName(app, p.attach.pattern) : stateOf(p)),
      ),
    ),
    h(
      'div',
      { class: 'list-foot' },
      button(t('left.importObject'), () => void app.importModel('object'), { icon: 'plus' }),
      button(t('ware.open'), () => void openTrim(app), { icon: 'open' }),
    ),
    h('div', { class: 'list-head' }, h('span', null, t('ware.library'))),
    h('p', { class: 'muted ware-hint' }, t('ware.libraryHint')),
    h('div', { class: 'row ware-library' }, SHAPES.map((shape) => h('button', { class: 'chip', type: 'button', onclick: () => add(shape) }, t(`shape.${shape}`)))),
  ];
}

/** The piece's own button to become a rigid trim. */
export function pieceToTrim(app: App, pattern: number): HTMLElement {
  return button(t('piece.toObject'), () => {
    const made = app.run<{ prop: number }>('prop.from-pieces', { patterns: [pattern] });
    if (made) {
      app.setUi({ tab: 'objects' });
      pickProp(app, made.prop, false);
    }
  });
}
