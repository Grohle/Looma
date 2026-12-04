// The list of fabrics as a library, and what the inspector shows of how a fabric looks.

import type { App } from '../app';
import { addPicture, artwork, bringIn, choosePictures, dressFabric, images, type PictureFile, readFiles, setArt, sideLook, sizeOf } from '../artwork';
import { button, field, iconButton, numberField, section, segmented, select, slider, textField, toggle } from '../controls';
import { h } from '../dom';
import { type FabricData, KINDS, type MaterialJson, type Slot, SLOTS } from '../engine';
import { safeFileName } from '../host';
import { t } from '../strings';
import { openEmulator } from './emulator';
import { openLibrary, takesLibrary } from './library';
import { dropPictures } from './maptype';
import { openGenerator } from './generator';
import { openTextureEditor } from './texteditor';
import { lengthField } from './inspector';
import { openUvEditor } from './uv';

type Row = (selected: boolean, onClick: () => void, ...children: (Node | string | null)[]) => HTMLElement;

export function colorField(value: string, label: string, onInput: (color: string) => void): HTMLInputElement {
  const el = h('input', { class: 'color', type: 'color', value, 'aria-label': label, oninput: () => onInput(el.value) });
  return el;
}

/** A swatch that shows a fabric's picture, or its colour. */
export function fabricSwatch(app: App, f: { id: number; color: string } | undefined): HTMLElement {
  const picture = f && app.dress.swatch(f.id);
  return h('span', { class: 'swatch', style: picture ? `background:center/cover url(${picture})` : `background:${f?.color ?? '#ccc'}` });
}

/** Lets files be dropped on an element. */
export function takesFiles(el: HTMLElement, take: (files: PictureFile[]) => void): HTMLElement {
  const over = (e: DragEvent) => {
    if (!e.dataTransfer?.types.includes('Files')) return;
    e.preventDefault();
    e.stopPropagation();
    el.classList.add('is-over');
  };
  el.addEventListener('dragover', over);
  el.addEventListener('dragleave', () => el.classList.remove('is-over'));
  el.addEventListener('drop', (e) => {
    el.classList.remove('is-over');
    if (!e.dataTransfer?.files.length) return;
    e.preventDefault();
    e.stopPropagation();
    void readFiles(e.dataTransfer.files).then(take);
  });
  return el;
}

async function openFabric(app: App, fabric?: number, folder?: number): Promise<void> {
  try {
    const file = await app.host.openBinary(['looma', 'glb', 'gltf']);
    if (file) bringIn(app, [file], fabric, folder);
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

async function saveFabric(app: App, f: FabricData | null): Promise<void> {
  try {
    const file = app.engine.execute<{ text: string; extension: string }>('fabric.file', f ? { fabric: f.id } : {});
    const target = await app.host.save(safeFileName(f?.name ?? t('fabrics.all'), file.extension), file.text);
    if (target) app.say(t('file.saved', { name: target.name }));
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

/** Copies a fabric: its whole text, so that it can be pasted after it changed or went. */
export function copyFabric(app: App, id: number): void {
  setArt(app, { copied: app.engine.execute<{ text: string }>('fabric.file', { fabric: id }).text });
  app.say(t('fabrics.copied'));
}

/** Pastes the copied fabric: on the selected one when there is one, or as another. */
export function pasteFabric(app: App, onto?: number): boolean {
  const text = app.ui.art.copied;
  if (!text) return false;
  const made = app.run<{ fabrics: number[] }>('fabric.load', { text, ...(onto ? { fabric: onto, parts: 'physical,look' } : {}) });
  if (made?.fabrics[0]) app.setUi({ tab: 'fabrics', selection: { kind: 'fabric', id: made.fabrics[0] } });
  return true;
}

const pickedPieces = (app: App): number[] => {
  const s = app.ui.selection;
  return s?.kind === 'pattern' ? [s.id, ...app.ui.also] : [];
};

/** Pieces picked before a fabric was selected can still be given to it: they are remembered. */
let lastPieces: number[] = [];

export function fabricsList(app: App, row: Row, ways: Node | null, aside: (f: FabricData) => Node): (Node | null)[] {
  const g = app.state.garment;
  const s = app.ui.selection;
  const { search, sort, closed } = app.ui.art;
  if (s?.kind === 'pattern') lastPieces = pickedPieces(app);
  else if (s?.kind !== 'fabric') lastPieces = [];
  const pieces = lastPieces.filter((id) => g.patterns.some((p) => p.id === id));
  const used = (f: FabricData) => g.patterns.filter((p) => p.fabric === f.id).length;
  const matches = (f: FabricData) => [f.name, f.item, f.classification, f.supplier, f.owner].join(' ').toLowerCase().includes(search.trim().toLowerCase());
  const order = {
    list: () => 0,
    name: (a: FabricData, b: FabricData) => a.name.localeCompare(b.name),
    weight: (a: FabricData, b: FabricData) => a.weight - b.weight,
    used: (a: FabricData, b: FabricData) => used(b) - used(a),
  }[sort];
  const shown = g.fabrics.filter(matches).sort(order);
  const line = (f: FabricData) => {
    const el = row(s?.kind === 'fabric' && s.id === f.id, () => app.select({ kind: 'fabric', id: f.id }), fabricSwatch(app, f), h('span', { class: 'row-name' }, f.name), aside(f));
    el.title = [f.name, f.item && `${t('trims.item')} ${f.item}`, f.classification, f.supplier, f.owner, `${Math.round(f.weight)} g/m²`, t('fabric.usedBy', { count: used(f) })].filter(Boolean).join('\n');
    el.draggable = true;
    el.addEventListener('dragstart', (e) => e.dataTransfer?.setData('looma/fabric', String(f.id)));
    return takesLibrary(
      app,
      h(
      'div',
      { class: 'fabric-row' },
      takesFiles(el, (files) => (files.some((x) => /\.(looma|glb|gltf)$/i.test(x.name)) ? bringIn(app, files, f.id) : dropPictures(app, f.id, files))),
      pieces.length > 0 ? iconButton('check', t('fabrics.assign'), () => app.run('fabric.assign', { fabric: f.id, patterns: pieces })) : null,
      used(f) === 0 && g.fabrics.length > 1 ? iconButton('trash', t('common.delete'), () => app.run('fabric.delete', { fabric: f.id })) : null,
      ),
    );
  };
  const folders = (artwork(app).folders ?? []).map((x) => {
    const inside = shown.filter((f) => f.folder === x.id);
    const open = !closed.includes(x.id);
    const name = h('input', { class: 'text-input folder-name', type: 'text', value: x.name, 'aria-label': t('common.name'), onchange: () => app.run('fabric.rename-folder', { folder: x.id, name: name.value }) });
    const head = h(
      'div',
      { class: 'list-head folder-head' },
      iconButton(open ? 'caret' : 'chevron', t('fabrics.fold'), () => setArt(app, { closed: open ? [...closed, x.id] : closed.filter((id) => id !== x.id) }), { size: 14 }),
      name,
      h(
        'span',
        { class: 'tools' },
        iconButton('open', t('fabrics.open'), () => void openFabric(app, undefined, x.id)),
        iconButton('plus', t('left.addFabric'), () => {
          const made = app.run<{ fabric: number }>('fabric.add');
          if (made) app.run('fabric.set-folder', { fabric: made.fabric, folder: x.id });
          if (made) app.select({ kind: 'fabric', id: made.fabric });
        }),
        iconButton('trash', t('common.delete'), () => app.run('fabric.delete-folder', { folder: x.id })),
      ),
    );
    // A fabric dragged here goes into the folder.
    head.addEventListener('dragover', (e) => {
      if (e.dataTransfer?.types.includes('looma/fabric')) e.preventDefault();
    });
    head.addEventListener('drop', (e) => {
      const id = Number(e.dataTransfer?.getData('looma/fabric'));
      if (id) {
        e.preventDefault();
        app.run('fabric.set-folder', { fabric: id, folder: x.id });
      }
    });
    return h('div', null, takesLibrary(app, takesFiles(head, (files) => bringIn(app, files, undefined, x.id)), x.id), open ? inside.map(line) : null);
  });
  const find = h('input', { class: 'text-input', type: 'search', value: search, placeholder: t('fabrics.search'), 'aria-label': t('fabrics.search'), onchange: () => setArt(app, { search: find.value }) });
  const add = () => {
    const made = app.run<{ fabric: number }>('fabric.add');
    if (made) app.setUi({ tab: 'fabrics', selection: { kind: 'fabric', id: made.fabric } });
  };
  return [
    ways,
    h('div', { class: 'fabric-find' }, find, select((['list', 'name', 'weight', 'used'] as const).map((value) => ({ value, label: t(`fabrics.sort.${value}`) })), sort, (v) => setArt(app, { sort: v }))),
    ...folders,
    ...shown.filter((f) => f.folder === undefined).map(line),
    shown.length === 0 ? h('div', { class: 'empty' }, h('p', null, t('fabrics.none'))) : null,
    takesLibrary(
      app,
      takesFiles(
      h(
        'div',
        { class: 'list-foot row' },
        button(t('left.addFabric'), add, { icon: 'plus' }),
        pieces.length > 0
          ? button(t('fabrics.assignNew'), () => {
              const made = app.run<{ fabric: number }>('fabric.assign-new', { patterns: pieces });
              if (made) app.select({ kind: 'fabric', id: made.fabric });
            })
          : null,
        button(t('fabrics.open'), () => void openFabric(app), { icon: 'open' }),
        button(t('fabrics.saveAll'), () => void saveFabric(app, null), { icon: 'save' }),
        button(t('fabrics.folder'), () => app.run('fabric.add-folder')),
        button(t('library.open'), () => openLibrary(app), { icon: 'catalog' }),
        button(t('emulator.open'), () => openEmulator(app)),
        button(t('uv.open'), () => openUvEditor(app)),
        app.ui.art.copied ? button(t('fabrics.paste'), () => pasteFabric(app)) : null,
        h('p', { class: 'muted' }, t('fabrics.dropHint')),
      ),
      (files) => bringIn(app, files),
      ),
    ),
  ];
}

// ---- the inspector ------------------------------------------------------------------------------------

/** One map of a material: its picture, choosing another, taking it off. */
function mapField(app: App, slot: Slot, m: MaterialJson, set: (image: number | null) => void, files: (files: PictureFile[]) => void, make: (() => void) | null): HTMLElement {
  const now = m.maps?.[slot];
  const picture = images(app).find((i) => i.id === now);
  const key = app.dress.now().images.find((i) => i.image === now)?.key ?? null;
  const thumb = app.dress.thumb(key);
  const choose = select([{ value: 0, label: t('maps.none') }, ...images(app).map((i) => ({ value: i.id, label: i.name }))], now ?? 0, (id) => set(id || null));
  return takesFiles(
    field(
      t(`map.${slot}`),
      h(
        'span',
        { class: 'map-field' },
        h('span', { class: 'swatch map-thumb', style: thumb ? `background-image:url(${thumb})` : '', title: picture ? `${picture.name}\n${picture.width} × ${picture.height} px` : '' }),
        choose,
        h(
          'span',
          { class: 'tools' },
          iconButton('open', t('maps.open'), () => void choosePictures(app, true).then((list) => list.length > 0 && files(list))),
          make ? iconButton('reset', t('maps.make'), make) : null,
        ),
      ),
      t(`mapHint.${slot}`),
    ),
    files,
  );
}

/** What a kind of material has that the others have not. */
const AMOUNTS: Record<string, { name: string; min: number; max: number; step: number }[]> = {
  iridescent: [{ name: 'hue_shift', min: -180, max: 180, step: 1 }, { name: 'weight', min: 0, max: 1, step: 0.01 }],
  glitter: [{ name: 'number', min: 0, max: 100, step: 1 }, { name: 'variation', min: 0, max: 1, step: 0.01 }],
  toon: [{ name: 'hardness', min: 0, max: 1, step: 0.01 }, { name: 'shift', min: -1, max: 1, step: 0.01 }, { name: 'rim_power', min: 0.5, max: 20, step: 0.1 }, { name: 'rim_lift', min: 0, max: 1, step: 0.01 }],
  denim: [{ name: 'cycle', min: 0, max: 1, step: 0.01 }, { name: 'absorbency', min: 0, max: 1, step: 0.01 }, { name: 'concentration', min: 0, max: 1, step: 0.01 }],
  glass: [{ name: 'absorption', min: 0, max: 1, step: 0.01 }],
};
const COLORS: Record<string, number> = { iridescent: 5, glitter: 1, toon: 2 };
const WASHES = ['unwashed', 'rinse', 'enzyme', 'stone', 'acid', 'bleach', 'ozone', 'custom'] as const;

/** The fields of a material, for fabrics, graphics and prints. `set` runs the command that changes it. */
export function materialFields(app: App, id: string, m: MaterialJson, roughness: number, set: (args: Record<string, unknown>, quiet?: boolean) => void, setRoughness: (v: number, gesture: string) => void): (HTMLElement | null)[] {
  const kind = m.kind ?? 'matte';
  const share = (key: string, value: number, range = { min: 0, max: 1, step: 0.01 }) => field(t(`material.${key}` as 'material.metalness'), slider(app, value, { ...range, digits: range.step < 1 ? 2 : 0 }, (v, gesture) => set({ [key]: v, gesture }, true)));
  const tint = (key: string, value: string, label = t(`material.${key}` as 'material.specular')) => field(label, colorField(value, label, (color) => set({ [key]: color, gesture: `${id}-${key}` }, true)));
  return [
    field(t('material.kind'), select(KINDS.map((value) => ({ value, label: t(`kind.${value}`) })), kind, (value) => set({ kind: value })), t('material.kindHint')),
    kind === 'denim' ? field(t('material.wash'), select(WASHES.map((value) => ({ value, label: t(`wash.${value}`) })), (m.wash ?? 'unwashed') as (typeof WASHES)[number], (wash) => set({ wash })), t('material.washHint')) : null,
    kind === 'denim' ? field(t('material.washBlend'), select((['normal', 'overlay', 'screen', 'soft-light'] as const).map((value) => ({ value, label: t(`washBlend.${value}`) })), m.washBlend ?? 'normal', (wash_blend) => set({ wash_blend })), t('material.washBlendHint')) : null,
    ...(AMOUNTS[kind] ?? []).map((a, k) => share(a.name, m.amounts?.[k] ?? 0, a)),
    ...Array.from({ length: COLORS[kind] ?? 0 }, (_, k) => tint(['color_one', 'color_two', 'color_three', 'color_four', 'color_five'][k] ?? 'color_one', m.colors?.[k] ?? '#ffffff', t(kind === 'toon' ? (k === 0 ? 'material.shade' : 'material.rim') : 'material.colorOf', { n: k + 1 }))),
    field(t('fabric.roughness'), slider(app, roughness, { min: 0, max: 1, step: 0.01, digits: 2 }, setRoughness)),
    share('reflection', m.reflection ?? 0.5),
    share('metalness', m.metalness ?? 0),
    tint('specular', m.specular ?? '#ffffff'),
    share('opacity', m.opacity ?? 1),
    tint('emission', m.emission ?? '#000000'),
  ];
}

/** How a fabric looks: its sides, pictures and material. */
export function fabricLooks(app: App, f: FabricData): HTMLElement[] {
  const side = app.ui.art.side;
  const own = side === 'front' || f[side] !== undefined;
  const look = sideLook(f, side);
  const on = { fabric: f.id, side };
  const set = (args: Record<string, unknown>, quiet = false) => app.run('fabric.set-material', { ...on, ...args }, quiet);
  const lay = (args: Record<string, unknown>, quiet = false) => app.run('fabric.set-texture', { ...on, ...args }, quiet);
  const m = look?.material ?? {};
  const size = sizeOf(m);
  const any = Object.keys(m.maps ?? {}).length > 0;
  const has = (slot: Slot) => m.maps?.[slot] !== undefined;
  const picture = images(app).find((i) => i.id === (m.maps?.color ?? m.maps?.normal));
  const full = picture?.size;
  const flip = m.flip ?? [false, false];
  const sides = section(
    t('sides.title'),
    segmented((['front', 'back', 'edge'] as const).map((value) => ({ value, label: t(`sides.${value}`) })), side, (value) => setArt(app, { side: value })),
    side === 'front'
      ? null
      : field(t('sides.own'), toggle(own, (v) => app.run('fabric.set-side', { ...on, own: v }), t('sides.own')), t('sides.ownHint')),
    side !== 'front' && own
      ? field(t('sides.sameColor'), toggle(f[side]!.sameColor, (same_color) => app.run('fabric.set-side', { ...on, same_color }), t('sides.sameColor')))
      : null,
    side !== 'front' && own && !f[side]!.sameColor ? field(t('fabric.color'), colorField(f[side]!.color, t('fabric.color'), (color) => app.run('fabric.set-side', { ...on, color, gesture: `side-${f.id}` }, true))) : null,
    side === 'back' && own ? h('div', { class: 'row' }, button(t('sides.swap'), () => app.run('fabric.swap-sides', { fabric: f.id }), { icon: 'flip' })) : null,
  );
  if (!look) return [sides];
  const files = (slot: Slot) => (list: PictureFile[]) => dressFabric(app, f.id, list, slot);
  return [
    sides,
    section(
      t('maps.title'),
      ...SLOTS.filter((slot) => slot !== 'wash' || m.kind === 'denim').map((slot) =>
        mapField(
          app,
          slot,
          m,
          (image) => app.run('fabric.set-map', { ...on, slot, ...(image ? { image } : {}) }),
          files(slot),
          has('color') && slot !== 'color' && slot !== 'wash' ? () => app.run('fabric.generate-maps', { ...on, slot }) : null,
        ),
      ),
      h('div', { class: 'row' }, button(t('generator.open'), () => openGenerator(app, f.id)), button(t('texEditor.open'), () => openTextureEditor(app, f.id)), has('color') ? button(t('maps.makeAll'), () => app.run('fabric.generate-maps', on)) : null, picture ? button(t('maps.replace'), () => void choosePictures(app).then(([x]) => x && replacePicture(app, picture.id, x))) : null),
      has('color') || has('normal') ? field(t('material.relief'), slider(app, m.relief ?? 0, { min: 0, max: 4, step: 0.05, digits: 2 }, (relief, gesture) => set({ relief, gesture }, true)), t('material.reliefHint')) : null,
      has('height') ? field(t('material.height'), numberField(m.height ?? 0, { min: 0, max: 50, step: 0.1, digits: 2, unit: 'mm' }, (height) => set({ height })), t('material.heightHint')) : null,
      has('height') ? field(t('material.clip'), slider(app, m.clip ?? 0, { min: 0, max: 1, step: 0.01, digits: 2 }, (clip, gesture) => set({ clip, gesture }, true))) : null,
      has('roughness') ? field(t('material.rough_map'), slider(app, m.roughMap ?? 1, { min: 0, max: 2, step: 0.05, digits: 2 }, (rough_map, gesture) => set({ rough_map, gesture }, true))) : null,
      has('roughness') ? field(t('material.rough_invert'), toggle(m.roughInvert ?? false, (rough_invert) => set({ rough_invert }), t('material.rough_invert'))) : null,
      has('opacity') ? field(t('material.by_alpha'), toggle(m.byAlpha ?? false, (by_alpha) => set({ by_alpha }), t('material.by_alpha'))) : null,
      has('color') ? field(t('material.recolor'), select((['none', 'grey', 'switch'] as const).map((value) => ({ value, label: t(`recolor.${value}`) })), m.recolor ?? 'none', (recolor) => set({ recolor })), t('material.recolorHint')) : null,
      m.recolor === 'grey' ? field(t('material.shadow_intensity'), slider(app, m.shadow?.[0] ?? 1, { min: 0, max: 4, step: 0.05, digits: 2 }, (shadow_intensity, gesture) => set({ shadow_intensity, gesture }, true))) : null,
      m.recolor === 'grey' ? field(t('material.shadow_brightness'), slider(app, m.shadow?.[1] ?? 1, { min: 0, max: 4, step: 0.05, digits: 2 }, (shadow_brightness, gesture) => set({ shadow_brightness, gesture }, true))) : null,
    ),
    any
      ? section(
          t('texture.title'),
          field(t('texture.width'), lengthField(app, size[0], { min: 0.5, max: 10000 }, (width) => lay({ width, keep_ratio: keepRatio }))),
          field(t('texture.height'), lengthField(app, size[1], { min: 0.5, max: 10000 }, (height) => lay({ height, keep_ratio: keepRatio }))),
          full ? field(t('texture.percentWidth'), numberField((size[0] / full[0]) * 100, { min: 0.1, max: 100000, digits: 1, unit: '%' }, (v) => lay({ width: (full[0] * v) / 100, keep_ratio: keepRatio }))) : null,
          full ? field(t('texture.percentHeight'), numberField((size[1] / full[1]) * 100, { min: 0.1, max: 100000, digits: 1, unit: '%' }, (v) => lay({ height: (full[1] * v) / 100, keep_ratio: keepRatio }))) : null,
          field(t('texture.ratio'), toggle(keepRatio, (v) => {
            keepRatio = v;
            app.setUi({});
          }, t('texture.ratio'))),
          field(t('texture.angle'), numberField(m.angle ?? 0, { min: -360, max: 360, digits: 1, unit: '°' }, (angle) => lay({ angle }))),
          field(t('texture.x'), lengthField(app, m.at?.[0] ?? 0, { min: -10000, max: 10000 }, (x) => lay({ x }))),
          field(t('texture.y'), lengthField(app, m.at?.[1] ?? 0, { min: -10000, max: 10000 }, (y) => lay({ y }))),
          h(
            'div',
            { class: 'row' },
            h('button', { class: 'chip', type: 'button', 'aria-pressed': String(flip[0]), onclick: () => lay({ flip_horizontal: !flip[0] }) }, t('texture.flipH')),
            h('button', { class: 'chip', type: 'button', 'aria-pressed': String(flip[1]), onclick: () => lay({ flip_vertical: !flip[1] }) }, t('texture.flipV')),
            h('button', { class: 'chip', type: 'button', 'aria-pressed': String(app.ui.tool === 'texture'), onclick: () => app.setUi({ tool: 'texture' }) }, t('texture.hand')),
          ),
          field(t('texture.mapping'), select((['repeat', 'unified'] as const).map((value) => ({ value, label: t(`mapping.${value}`) })), m.unified ? 'unified' : 'repeat', (mapping) => lay({ mapping })), t('texture.mappingHint')),
          m.unified ? field('U', slider(app, m.unified[0], { min: 0.01, max: 1, step: 0.01, digits: 2 }, (repeat_u, gesture) => lay({ repeat_u, gesture }, true))) : null,
          m.unified ? field('V', slider(app, m.unified[1], { min: 0.01, max: 1, step: 0.01, digits: 2 }, (repeat_v, gesture) => lay({ repeat_v, gesture }, true))) : null,
          side === 'front' ? h('p', { class: 'muted' }, t('texture.rollHint')) : null,
        )
      : (null as unknown as HTMLElement),
    section(
      t('material.title'),
      ...materialFields(app, `fabric-${f.id}-${side}`, m, look.roughness, set, (roughness, gesture) => app.run(side === 'front' ? 'fabric.update' : 'fabric.set-side', { ...(side === 'front' ? { fabric: f.id } : on), roughness, gesture }, true)),
    ),
    prints(app, f),
    section(
      t('info.title'),
      ...(['item', 'classification', 'supplier', 'owner'] as const).map((key) => field(t(`info.${key}`), textField(f[key] ?? '', (v) => app.run('fabric.info', { fabric: f.id, [key]: v })))),
    ),
  ].filter(Boolean);
}

/** Whether one side of a picture follows the other when it is typed. */
let keepRatio = true;

/** Another file in the place of a picture: how one edited elsewhere comes back. */
export function replacePicture(app: App, image: number, file: PictureFile): void {
  let data = '';
  for (let i = 0; i < file.bytes.length; i += 0x8000) data += String.fromCharCode(...file.bytes.subarray(i, i + 0x8000));
  app.run('image.replace', { image, data: btoa(data), name: file.name });
}

function prints(app: App, f: FabricData): HTMLElement {
  const own = (artwork(app).prints ?? []).filter((p) => p.fabric === f.id);
  return section(
    t('prints.title'),
    own.length === 0 ? h('p', { class: 'muted' }, t('prints.hint')) : null,
    ...own.map((p) =>
      h(
        'div',
        { class: 'fabric-row' },
        h('button', { class: 'list-row', type: 'button', onclick: () => app.setUi({ selection: { kind: 'print', id: p.id } }) }, h('span', { class: 'row-name' }, p.name)),
        iconButton('duplicate', t('prints.copy'), () => app.run('print.duplicate', { print: p.id })),
        iconButton('trash', t('common.delete'), () => app.run('print.delete', { print: p.id })),
      ),
    ),
    h(
      'div',
      { class: 'row' },
      button(
        t('prints.add'),
        () =>
          void choosePictures(app).then(([file]) => {
            const added = file && addPicture(app, file);
            const made = added && app.run<{ print: number }>('print.add', { fabric: f.id, image: added.image });
            if (made) app.setUi({ selection: { kind: 'print', id: made.print } });
          }),
        { icon: 'plus' },
      ),
    ),
  );
}

/** The actions of a fabric besides deleting it. */
export function fabricActions(app: App, f: FabricData): HTMLElement[] {
  const others = app.state.garment.fabrics.filter((x) => x.id !== f.id);
  const parts = h('input', { class: 'text-input', type: 'text', value: 'physical', 'aria-label': t('fabrics.parts') });
  return [
    h(
      'div',
      { class: 'row' },
      button(t('fabrics.duplicate'), () => {
        const made = app.run<{ fabric: number }>('fabric.duplicate', { fabric: f.id });
        if (made) app.select({ kind: 'fabric', id: made.fabric });
      }, { icon: 'duplicate' }),
      button(t('fabrics.copy'), () => copyFabric(app, f.id)),
      app.ui.art.copied ? button(t('fabrics.pasteOn'), () => pasteFabric(app, f.id)) : null,
      button(t('fabrics.reset'), () => app.run('fabric.reset', { fabric: f.id }), { icon: 'reset' }),
      button(t('fabrics.select'), () => {
        const ids = app.state.garment.patterns.filter((p) => p.fabric === f.id).map((p) => p.id);
        if (ids.length > 0) app.setUi({ selection: { kind: 'pattern', id: ids[0]! }, also: ids.slice(1) });
      }),
    ),
    others.length > 0
      ? field(
          t('fabrics.replace'),
          select([{ value: 0, label: t('fabrics.choose') }, ...others.map((x) => ({ value: x.id, label: x.name }))], 0, (id) => id && app.run('fabric.replace', { fabric: f.id, with: id })),
          t('fabrics.replaceHint'),
        )
      : h('span'),
    h(
      'div',
      { class: 'row' },
      button(t('fabrics.save'), () => void saveFabric(app, f), { icon: 'save' }),
      button(t('fabrics.saveGlb'), () => void app.saveResult('fabric.export-gltf', { fabric: f.id })),
      button(t('fabrics.load'), () => void openFabric(app, f.id), { icon: 'open' }),
      button(t('emulator.measure'), () => openEmulator(app, f.id)),
    ),
    field(
      t('fabrics.parts'),
      h('span', { class: 'map-field' }, parts, iconButton('open', t('fabrics.loadParts'), () => void app.host.openBinary(['looma']).then((file) => file && app.run('fabric.load', { text: new TextDecoder().decode(file.bytes), fabric: f.id, parts: parts.value })))),
      t('fabrics.partsHint'),
    ),
  ];
}

/** How a fabric lies on one piece, for the inspector of pieces. */
export function onPiece(app: App, pattern: number, grain: number): HTMLElement {
  const own = (artwork(app).pieces ?? []).find((p) => p.pattern === pattern);
  const run = (command: string, args: Record<string, unknown>) => app.run(command, args);
  const pieces = pickedPieces(app).includes(pattern) ? pickedPieces(app) : [pattern];
  return section(
    t('piece.title'),
    field(t('texture.x'), lengthField(app, own?.at[0] ?? 0, { min: -10000, max: 10000 }, (x) => run('texture.move', { pattern, x }))),
    field(t('texture.y'), lengthField(app, own?.at[1] ?? 0, { min: -10000, max: 10000 }, (y) => run('texture.move', { pattern, y }))),
    field(t('cutting.grain'), numberField(grain, { min: -180, max: 180, digits: 1, unit: '°' }, (angle) => run('texture.turn', { pattern, angle })), t('cutting.grainHint')),
    h(
      'div',
      { class: 'row' },
      button(t('piece.alignX'), () => run('texture.align-grain', { patterns: pieces, axis: 'x' })),
      button(t('piece.alignY'), () => run('texture.align-grain', { patterns: pieces, axis: 'y' })),
      button(t('piece.straight'), () => run('texture.reset-angle', { pattern })),
      button(t('piece.resetFabric'), () => run('fabric.reset', { pattern })),
      button(t('fabrics.assignNew'), () => run('fabric.assign-new', { patterns: pieces })),
      button(t('texture.hand'), () => app.setUi({ tool: 'texture', selection: { kind: 'pattern', id: pattern } })),
    ),
    field(t('piece.drawn'), numberField(own?.drawn ?? 0, { min: 0, max: 50, step: 0.1, digits: 1, unit: 'mm' }, (drawn) => run('pattern.set-thickness', { patterns: pieces, drawn })), t('piece.drawnHint')),
    field(t('piece.collision'), numberField(own?.collision ?? 0, { min: 0, max: 50, step: 0.1, digits: 1, unit: 'mm' }, (collision) => run('pattern.set-thickness', { patterns: pieces, collision })), t('piece.collisionHint')),
  );
}
