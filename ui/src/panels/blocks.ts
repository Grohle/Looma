// Garments put together from blocks (session/modular.rs and library.rs): the structure of boxes and how
// their sides are joined, the pieces in each box and how they are tied to its sides, blocks saved and
// put in, and the library of blocks a person keeps, from which a garment is put together part by part.

import type { App } from '../app';
import { button, field, iconButton, section, select, toggle } from '../controls';
import { type BoxData, KINDS } from '../desk';
import { h, setChildren } from '../dom';
import { toBase64 } from '../host';
import { t } from '../strings';
import { openText, picked, saveText } from './files';
import { modal } from './palette';

const TEMPLATES = ['t-shirt', 'skirt', 'dress', 'trousers'] as const;
const name = (b: BoxData) => `${t(`kind.${b.kind}`)}${b.tag ? ` ${b.tag}` : ''}`;

function window_(app: App, title: string, about: string, body: () => (Node | null)[]): void {
  const content = h('div', { class: 'files-body' });
  let open = true;
  const close = () => {
    open = false;
    win.remove();
  };
  const win = modal('form-window files-window', title, close, h('h2', { class: 'window-title' }, title), h('p', { class: 'muted' }, about), content, h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('files.close'), close)));
  const render = () => {
    if (open) setChildren(content, body());
  };
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  document.body.appendChild(win);
  render();
}

// ---- the structure and its boxes --------------------------------------------------------------------

export function openBlocks(app: App): void {
  let template: (typeof TEMPLATES)[number] = 't-shirt';
  const joining = { boxA: 0, sideA: 1, boxB: 0, sideB: 1, flip: false };
  window_(app, t('blocks.title'), t('blocks.about'), () => {
    const m = app.state.garment.more?.modular;
    const look = app.state.table;
    if (!m) return [];
    const patterns = app.state.garment.patterns;
    const pieceName = (id: number) => patterns.find((p) => p.id === id)?.name ?? `#${id}`;
    const chosen = picked(app);
    const edge = app.ui.selection?.kind === 'edge' ? app.ui.selection : null;
    const editing = patterns.some((p) => p.frozen);
    const sides = (b: BoxData | undefined) => (b ? b.corners.map((_, k) => ({ value: k + 1, label: String(k + 1) })) : []);
    if (!m.boxes.some((b) => b.id === joining.boxA)) joining.boxA = m.boxes[0]?.id ?? 0;
    if (!m.boxes.some((b) => b.id === joining.boxB)) joining.boxB = m.boxes[1]?.id ?? m.boxes[0]?.id ?? 0;
    return [
      section(
        t('blocks.structure'),
        field(t('blocks.style'), h('input', { class: 'text-input', type: 'text', value: m.style, onchange: (e: Event) => app.run('module.style', { style: (e.target as HTMLInputElement).value }) })),
        h(
          'div',
          { class: 'row' },
          select(TEMPLATES.map((value) => ({ value, label: t(`block.${value}`) })), template, (v) => (template = v)),
          button(t('blocks.template'), () => app.run('module.template', { block: template })),
          button(t('blocks.fromGarment'), () => app.run('module.from-garment', m.style ? {} : { style: app.state.garment.name })),
        ),
        h(
          'div',
          { class: 'row' },
          button(t('blocks.sew'), () => {
            const done = app.run<{ seams: number; open: number; taken: number }>('module.sew');
            if (done) app.say(t('blocks.sewn', done));
          }, { primary: true, disabled: m.joins.length === 0 }),
          button(t('blocks.saveStructure'), () => void saveText(app, 'module.save', {}, m.style || app.state.garment.name), { disabled: m.boxes.length === 0 }),
          button(t('blocks.openStructure'), async () => {
            const text = await openText(app, ['looma']);
            if (text !== null) app.run('module.open-structure', { text });
          }),
          button(t('blocks.putFile'), async () => {
            const text = await openText(app, ['looma']);
            if (text !== null) app.run('module.put', { text });
          }, { disabled: m.boxes.length === 0 }),
        ),
        field(t('look.show.modular'), toggle(look?.show.modular ?? true, (on) => app.run('table.show', { modular: on }), t('look.show.modular'))),
        field(t('look.show.seam_rows'), toggle(look?.show.seam_rows ?? false, (on) => app.run('table.show', { seam_rows: on }), t('look.show.seam_rows'))),
        editing ? h('div', { class: 'row' }, h('span', { class: 'muted' }, t('blocks.editing')), button(t('blocks.editAll'), () => app.run('module.edit'))) : null,
      ),
      section(
        t('blocks.boxes'),
        m.boxes.length === 0 ? h('p', { class: 'muted' }, t('blocks.none')) : null,
        ...m.boxes.map((b) => {
          let side = 1;
          return h(
            'div',
            { class: 'box-card', 'data-box': b.id },
            h(
              'div',
              { class: 'row' },
              select(KINDS.map((value) => ({ value, label: t(`kind.${value}`) })), b.kind, (kind) => app.run('box.update', { box: b.id, kind })),
              h('input', { class: 'text-input box-tag', type: 'text', value: b.tag, placeholder: t('blocks.tag'), onchange: (e: Event) => app.run('box.update', { box: b.id, tag: (e.target as HTMLInputElement).value }) }),
              iconButton('trash', t('blocks.deleteBox'), () => app.run('box.delete', { box: b.id }), { size: 14 }),
            ),
            h('p', { class: 'muted' }, b.patterns.length > 0 ? b.patterns.map(pieceName).join(', ') : t('blocks.empty')),
            h(
              'div',
              { class: 'row' },
              button(t('blocks.place'), () => app.run('module.place', { box: b.id, patterns: chosen }), { disabled: chosen.length === 0 }),
              button(t('blocks.takeOut'), () => app.run('module.take-out', { patterns: b.patterns }), { disabled: b.patterns.length === 0 }),
              button(t('blocks.edit'), () => app.run('module.edit', { box: b.id }), { disabled: b.patterns.length === 0 }),
            ),
            h(
              'div',
              { class: 'row' },
              button(t('blocks.save'), () => void saveText(app, 'module.save', { box: b.id }, name(b)), { disabled: b.patterns.length === 0 }),
              button(t('blocks.open'), async () => {
                const text = await openText(app, ['looma']);
                if (text !== null) app.run('module.put', { text, box: b.id });
              }),
            ),
            h(
              'div',
              { class: 'row' },
              h('span', { class: 'muted' }, t('blocks.side')),
              select(sides(b), side, (v) => (side = v)),
              button(t('blocks.tie'), () => edge && app.run('module.tie', { box: b.id, side, patterns: [edge.pattern], points: [edge.point] }), { disabled: !edge }),
              button(t('blocks.untie'), () => app.run('module.untie', { box: b.id, side })),
            ),
          );
        }),
      ),
      m.boxes.length > 0
        ? section(
            t('blocks.joins'),
            ...m.joins.map((j) => {
              const [a, b] = [m.boxes.find((x) => x.id === j.a[0]), m.boxes.find((x) => x.id === j.b[0])];
              return h(
                'div',
                { class: 'row join-row' },
                h('span', null, `${a ? name(a) : '?'} ${j.a[1] + 1} ↔ ${b ? name(b) : '?'} ${j.b[1] + 1}${j.flip ? ` (${t('blocks.flip')})` : ''}`),
                iconButton('trash', t('blocks.unjoin'), () => app.run('box.unjoin', { box: j.a[0], side: j.a[1] + 1 }), { size: 14 }),
              );
            }),
            h(
              'div',
              { class: 'row' },
              select(m.boxes.map((x) => ({ value: x.id, label: name(x) })), joining.boxA, (v) => ((joining.boxA = v), app.setUi({}))),
              select(sides(m.boxes.find((x) => x.id === joining.boxA)), joining.sideA, (v) => (joining.sideA = v)),
              h('span', null, '↔'),
              select(m.boxes.map((x) => ({ value: x.id, label: name(x) })), joining.boxB, (v) => ((joining.boxB = v), app.setUi({}))),
              select(sides(m.boxes.find((x) => x.id === joining.boxB)), joining.sideB, (v) => (joining.sideB = v)),
              toggle(joining.flip, (on) => ((joining.flip = on), app.setUi({})), t('blocks.flip')),
              button(t('blocks.join'), () => app.run('box.join', { box_a: joining.boxA, side_a: joining.sideA, box_b: joining.boxB, side_b: joining.sideB, flip: joining.flip })),
            ),
          )
        : null,
    ];
  });
}

// ---- the library ----------------------------------------------------------------------------------

interface Item {
  id: number;
  level: 'group' | 'category' | 'line' | 'style' | 'place';
  parent: number | null;
  name: string;
  picture: string;
  kind: (typeof KINDS)[number];
  tag: string;
  blocks: number[];
  hidden: boolean;
  structured?: boolean;
}

interface Block {
  id: number;
  name: string;
  picture: string;
  hidden: boolean;
}

const CHILDREN: Record<Item['level'], Item['level'][]> = { group: ['category'], category: ['line', 'style'], line: ['style'], style: ['place'], place: [] };

/** A PNG chosen by the person, as base64, for a picture of the library. */
async function pictureFile(app: App): Promise<string | null> {
  const file = await app.host.openBinary(['png']);
  return file ? toBase64(file.bytes) : null;
}

export function openLibrary(app: App): void {
  const open = new Set<number>();
  let placeKind: (typeof KINDS)[number] = 'front';
  let placeTag = '';
  let naming = '';
  window_(app, t('library.title'), t('library.about'), () => {
    let lib: { prevent: boolean; protect: boolean; items: Item[]; blocks: Block[] };
    try {
      lib = app.engine.execute('library.list');
    } catch {
      return [];
    }
    const boxes = app.state.garment.more?.modular.boxes ?? [];
    const full = boxes.filter((b) => b.patterns.length > 0);
    const places = lib.items.filter((i) => i.level === 'place');
    const add = (level: Item['level'], parent: number | null) => {
      const args: Record<string, unknown> = { level, ...(parent ? { parent } : {}) };
      if (level === 'place') Object.assign(args, { kind: placeKind, tag: placeTag });
      else if (naming.trim()) args.name = naming;
      else {
        app.say(t('library.needName'), true);
        return;
      }
      const made = app.run<{ item: number }>('library.add', args);
      if (made && parent) open.add(parent);
      if (made) {
        open.add(made.item);
        naming = '';
        app.setUi({});
      }
    };
    const thumb = (picture: string, alt: string) => (picture ? h('img', { class: 'lib-thumb', src: `data:image/png;base64,${picture}`, alt, width: 45, height: 60 }) : h('span', { class: 'lib-thumb lib-blank' }));
    const block = (b: Block, place: Item) =>
      h(
        'div',
        { class: `lib-block${b.hidden ? ' hidden' : ''}`, 'data-block': b.id },
        thumb(b.picture, b.name),
        h('span', null, b.name),
        button(t('library.use'), () => app.run('library.use', { block: b.id }), { primary: true }),
        select([{ value: 0, label: t('library.shareTo') }, ...places.filter((p) => p.id !== place.id && !p.blocks.includes(b.id)).map((p) => ({ value: p.id, label: `${lib.items.find((i) => i.id === p.parent)?.name ?? ''} · ${p.name}` }))], 0, (to) => to && app.run('library.share-block', { block: b.id, place: to })),
        full.length > 0 ? select([{ value: 0, label: t('library.replace') }, ...full.map((x) => ({ value: x.id, label: name(x) }))], 0, (box) => box && app.run('library.add-block', { place: place.id, box, replace: b.id })) : null,
        iconButton('camera', t('library.thumb'), async () => {
          const picture = await pictureFile(app);
          if (picture) app.run('library.update', { item: b.id, picture });
        }, { size: 14 }),
        iconButton(b.hidden ? 'eyeOff' : 'eye', t('library.hide'), () => app.run('library.update', { item: b.id, hidden: !b.hidden }), { size: 14 }),
        iconButton('trash', t('library.deleteBlock'), () => app.run('library.delete-block', { block: b.id, place: place.id }), { size: 14 }),
      );
    const item = (i: Item): HTMLElement => {
      const kids = lib.items.filter((x) => x.parent === i.id);
      const unfolded = open.has(i.id);
      return h(
        'li',
        { class: `lib-item lib-${i.level}${i.hidden ? ' hidden' : ''}`, 'data-item': i.id },
        h(
          'div',
          { class: 'row' },
          iconButton('chevron', t(unfolded ? 'library.fold' : 'library.unfold'), () => {
            if (unfolded) open.delete(i.id);
            else open.add(i.id);
            app.setUi({});
          }, { pressed: unfolded, size: 12 }),
          thumb(i.picture, i.name),
          h('input', { class: 'text-input lib-name', type: 'text', value: i.name, 'aria-label': t(`library.level.${i.level}`), onchange: (e: Event) => app.run('library.update', { item: i.id, name: (e.target as HTMLInputElement).value }) }),
          h('span', { class: 'muted' }, t(`library.level.${i.level}`)),
          i.level === 'style' ? button(t('library.start'), () => app.run('library.start', { style: i.id }), { disabled: !i.structured }) : null,
          i.level === 'line' ? button(t('library.copyLine'), () => app.run('library.copy-line', { item: i.id })) : null,
          ...CHILDREN[i.level].filter((l) => l !== 'place').map((level) => button(t(`library.add.${level}`), () => add(level, i.id))),
          iconButton('camera', t('library.thumb'), async () => {
            const picture = await pictureFile(app);
            if (picture) app.run('library.update', { item: i.id, picture });
          }, { size: 14 }),
          i.level === 'style' ? iconButton('room', t('library.photo'), () => app.run('library.update', { item: i.id, photo: true }), { size: 14 }) : null,
          iconButton(i.hidden ? 'eyeOff' : 'eye', t('library.hide'), () => app.run('library.update', { item: i.id, hidden: !i.hidden }), { size: 14 }),
          iconButton('trash', t('library.delete'), () => window.confirm(t('library.sure', { name: i.name })) && app.run('library.delete', { item: i.id }), { size: 14 }),
        ),
        unfolded && i.level === 'style'
          ? h(
              'div',
              { class: 'row lib-add-place' },
              select(KINDS.map((value) => ({ value, label: t(`kind.${value}`) })), placeKind, (v) => (placeKind = v)),
              h('input', { class: 'text-input box-tag', type: 'text', placeholder: t('blocks.tag'), value: placeTag, oninput: (e: Event) => (placeTag = (e.target as HTMLInputElement).value) }),
              button(t('library.add.place'), () => add('place', i.id)),
            )
          : null,
        unfolded && i.level === 'place'
          ? h(
              'div',
              { class: 'lib-blocks' },
              i.blocks.map((id) => lib.blocks.find((b) => b.id === id)).filter((b): b is Block => !!b).map((b) => block(b, i)),
              h(
                'div',
                { class: 'row' },
                full.length > 0 ? select([{ value: 0, label: t('library.fromBox') }, ...full.map((x) => ({ value: x.id, label: name(x) }))], 0, (box) => box && app.run('library.add-block', { place: i.id, box })) : null,
                button(t('library.fromFile'), async () => {
                  const text = await openText(app, ['looma']);
                  if (text !== null) app.run('library.add-block', { place: i.id, text });
                }),
              ),
            )
          : null,
        unfolded && kids.length > 0 ? h('ul', { class: 'lib-tree' }, kids.map(item)) : null,
      );
    };
    return [
      h(
        'div',
        { class: 'row' },
        field(t('library.prevent'), toggle(lib.prevent, (prevent) => app.run('library.settings', { prevent }), t('library.prevent'))),
        field(t('library.protect'), toggle(lib.protect, (protect) => app.run('library.settings', { protect }), t('library.protect'))),
      ),
      h(
        'div',
        { class: 'row' },
        h('input', { class: 'text-input', type: 'text', placeholder: t('library.newName'), value: naming, 'aria-label': t('library.newName'), oninput: (e: Event) => (naming = (e.target as HTMLInputElement).value) }),
        button(t('library.add.group'), () => add('group', null), { primary: true }),
      ),
      lib.items.length === 0 ? h('p', { class: 'muted' }, t('library.empty')) : null,
      h('ul', { class: 'lib-tree' }, lib.items.filter((i) => i.parent === null).map(item)),
    ];
  });
}

/** Where a piece let go on the table lands: in the box under its middle, if any. */
export function dropInBox(app: App, pattern: number): void {
  const m = app.state.garment.more?.modular;
  const p = app.state.garment.patterns.find((x) => x.id === pattern);
  const shape = app.state.shapes.find((s) => s.pattern === pattern);
  if (!m || !p || !shape || !app.state.table?.show.modular) return;
  const flat = shape.edges.flat();
  const xs = flat.filter((_, i) => i % 2 === 0);
  const ys = flat.filter((_, i) => i % 2 === 1);
  const local: [number, number] = [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
  const a = (p.rotation * Math.PI) / 180;
  const q: [number, number] = [local[0] * Math.cos(a) - local[1] * Math.sin(a) + p.position[0], local[0] * Math.sin(a) + local[1] * Math.cos(a) + p.position[1]];
  const inside = (poly: [number, number][]) => {
    let c = false;
    for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
      const [pi, pj] = [poly[i]!, poly[j]!];
      if (pi[1] > q[1] !== pj[1] > q[1] && q[0] < ((pj[0] - pi[0]) * (q[1] - pi[1])) / (pj[1] - pi[1]) + pi[0]) c = !c;
    }
    return c;
  };
  const box = m.boxes.find((b) => inside(b.corners));
  if (box && !box.patterns.includes(pattern)) {
    if (app.run('module.place', { box: box.id, patterns: [pattern] })) app.say(t('blocks.placed', { box: name(box) }));
  }
}
