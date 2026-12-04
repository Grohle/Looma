// What the panels show of graphics and prints: their list, and the inspector of each.

import type { App } from '../app';
import { addPicture, type ArtSelection, artwork, choosePictures, chosenGraphics, copyGraphics, graphicOf, images, setArt, sizeOf, startGraphic, styleOf } from '../artwork';
import { button, field, iconButton, numberField, section, segmented, select, slider, textField, toggle } from '../controls';
import { h } from '../dom';
import type { GraphicData, GraphicStyleData, PrintData } from '../engine';
import { production } from '../production';
import { t } from '../strings';
import { colorField, fabricSwatch, materialFields, replacePicture, takesFiles } from './fabrics';
import { lengthField, patternName } from './inspector';

type Row = (selected: boolean, onClick: () => void, ...children: (Node | string | null)[]) => HTMLElement;

export function graphicsList(app: App, row: Row): (Node | null)[] {
  const a = artwork(app);
  const s = app.ui.selection;
  const place = (style: number) => app.setUi({ tool: 'graphic', art: { ...app.ui.art, adding: { style }, paste: null } });
  const styles = (a.styles ?? []).map((x) => {
    const thumb = app.dress.thumb(app.dress.now().styles.find((y) => y.style === x.id)?.key ?? null, x.color);
    return h(
      'div',
      { class: 'fabric-row' },
      row(s?.kind === 'graphicStyle' && s.id === x.id, () => app.setUi({ selection: { kind: 'graphicStyle', id: x.id } }), h('span', { class: 'swatch map-thumb', style: thumb ? `background-image:url(${thumb})` : '' }), h('span', { class: 'row-name' }, x.name), h('span', { class: 'row-aux' }, String((a.graphics ?? []).filter((g) => g.style === x.id).length))),
      iconButton('plus', t('art.place'), () => place(x.id)),
    );
  });
  const line = (g: GraphicData) => {
    const el = row(
      chosenGraphics(app).includes(g.id),
      () => app.setUi({ selection: { kind: 'graphic', id: g.id }, art: { ...app.ui.art, also: [] } }),
      h('span', { class: 'row-name' }, styleOf(app, g.style)?.name ?? ''),
      h('span', { class: 'row-aux' }, patternName(app, g.pattern)),
    );
    // Dragged onto a group, a graphic on its own joins it; within a group, onto another layer, it goes over it.
    el.draggable = true;
    el.addEventListener('dragstart', (e) => e.dataTransfer?.setData(GRAPHIC_DRAG, String(g.id)));
    if (g.group !== null) {
      el.addEventListener('dragover', (e) => {
        if (e.dataTransfer?.types.includes(GRAPHIC_DRAG)) e.preventDefault();
      });
      el.addEventListener('drop', (e) => {
        const id = Number(e.dataTransfer?.getData(GRAPHIC_DRAG));
        const moved = graphicOf(app, id);
        if (!moved || id === g.id) return;
        e.preventDefault();
        if (moved.group !== g.group) app.say(t('art.otherGroup'), true);
        else app.run('graphic.order', { graphic: id, over: g.id });
      });
    }
    return h(
      'div',
      { class: 'fabric-row' },
      el,
      g.group === null ? iconButton('plus', t('art.addLayers'), () => void addLayers(app, g)) : null,
    );
  };
  // From the one on top, as they are seen.
  const all = [...(a.graphics ?? [])].reverse();
  const groups = (a.groups ?? []).map((x) => {
    const name = h('input', { class: 'text-input folder-name', type: 'text', value: x.name, 'aria-label': t('common.name'), onchange: () => app.run('graphic.update-group', { group: x.id, name: name.value }) });
    const head = h('div', { class: 'list-head folder-head' }, name, h('span', { class: 'tools' }, iconButton('lock', t('art.lockGroup'), () => app.run('graphic.update-group', { group: x.id, locked: !x.locked }), { pressed: x.locked }), iconButton('close', t('art.ungroup'), () => app.run('graphic.ungroup', { group: x.id }))));
    head.addEventListener('dragover', (e) => {
      if (e.dataTransfer?.types.includes(GRAPHIC_DRAG)) e.preventDefault();
    });
    head.addEventListener('drop', (e) => {
      const g = graphicOf(app, Number(e.dataTransfer?.getData(GRAPHIC_DRAG)));
      if (!g) return;
      e.preventDefault();
      if (g.group !== null) app.say(t('art.otherGroup'), true);
      else app.run('graphic.update-group', { group: x.id, graphics: [g.id] });
    });
    return h('div', null, head, all.filter((g) => g.group === x.id).map(line));
  });
  return [
    h('div', { class: 'list-head' }, h('span', null, t('art.styles')), h('span', { class: 'tools' }, iconButton('plus', t('art.addGraphic'), () => void startGraphic(app)))),
    ...styles,
    all.length > 0 ? h('div', { class: 'list-head' }, h('span', null, t('art.onGarment'))) : null,
    ...groups,
    ...all.filter((g) => g.group === null).map(line),
    styles.length === 0 ? h('p', { class: 'muted trim-block' }, t('art.none')) : null,
    ...pictures(app),
  ];
}

/** What is dragged when a graphic's row is. */
const GRAPHIC_DRAG = 'looma/graphic';

/** More pictures on a graphic, as layers under it: together they become a group, the graphic on top. */
async function addLayers(app: App, g: GraphicData): Promise<void> {
  const files = await choosePictures(app, true);
  if (files.length === 0) return;
  const gesture = app.gesture();
  const made: number[] = [];
  for (const file of files) {
    const added = addPicture(app, file, gesture);
    const layer = added && app.run<{ graphic: number }>('graphic.add', { pattern: g.pattern, image: added.image, x: g.at[0], y: g.at[1], gesture });
    if (layer) made.push(layer.graphic);
  }
  if (made.length === 0) return;
  app.run('graphic.group', { graphics: [g.id, ...made], gesture });
  app.run('graphic.order', { graphic: g.id, to: 'top', gesture });
}

/** The pictures of the project, and what to do with them. */
function pictures(app: App): (Node | null)[] {
  const list = images(app);
  if (list.length === 0) return [];
  const bytes = list.reduce((sum, i) => sum + i.bytes, 0);
  return [
    h('div', { class: 'list-head' }, h('span', null, `${t('art.pictures')} · ${(bytes / 1_048_576).toFixed(1)} MB`), h('span', { class: 'tools' }, iconButton('trash', t('art.clean'), () => app.run('image.clean')))),
    ...list.map((i) => {
      const thumb = app.dress.thumb(app.dress.now().images.find((x) => x.image === i.id)?.key ?? null);
      return takesFiles(
        h(
          'div',
          { class: 'fabric-row' },
          h('div', { class: 'list-row', title: `${i.width} × ${i.height} px · ${i.size[0].toFixed(1)} × ${i.size[1].toFixed(1)} mm` }, h('span', { class: 'swatch map-thumb', style: thumb ? `background-image:url(${thumb})` : '' }), h('span', { class: 'row-name' }, i.name)),
          iconButton('reset', t('maps.replace'), () => void choosePictures(app).then(([x]) => x && replacePicture(app, i.id, x))),
          iconButton('export', t('art.savePicture'), () => void app.saveResult('image.file', { image: i.id })),
          iconButton('trash', t('art.deletePicture'), () => app.run('image.delete', { image: i.id })),
        ),
        (files) => files[0] && replacePicture(app, i.id, files[0]),
      );
    }),
  ];
}

const words = <T extends string>(prefix: string, list: readonly T[]) => list.map((value) => ({ value, label: t(`${prefix}.${value}` as 'face.front') }));

export function artInspector(app: App, s: ArtSelection): [HTMLElement[], string] {
  if (s.kind === 'graphic') {
    const g = graphicOf(app, s.id);
    return g ? [graphic(app, g), styleOf(app, g.style)?.name ?? ''] : [[], ''];
  }
  if (s.kind === 'graphicStyle') {
    const x = styleOf(app, s.id);
    return x ? [style(app, x), x.name] : [[], ''];
  }
  const p = artwork(app).prints?.find((x) => x.id === s.id);
  return p ? [print(app, p), p.name] : [[], ''];
}

function graphic(app: App, g: GraphicData): HTMLElement[] {
  const all = chosenGraphics(app);
  const set = (args: Record<string, unknown>) => app.run('graphic.update', { graphic: g.id, ...args });
  const size = sizeOf(styleOf(app, g.style)?.material);
  const far = app.engine.execute<Record<'outline' | 'centre', Record<'left' | 'right' | 'up' | 'down', number>>>('graphic.measures', { graphic: g.id });
  const from = app.ui.art.measures ?? 'outline';
  const twin = app.state.garment.twins.some((x) => x.a === g.pattern || x.b === g.pattern);
  const group = artwork(app).groups?.find((x) => x.id === g.group);
  const free = all.map((id) => graphicOf(app, id)).filter((x) => x?.group === null);
  const graded = production(app).graded?.find((x) => x.pattern === g.pattern);
  const sizes = production(app).sizeGroups?.find((x) => x.id === graded?.group)?.sizes ?? [];
  const crop = (key: 'left' | 'top' | 'right' | 'bottom', k: number) => field(t(`art.${key}`), numberField(g.crop[k]! * 100, { min: -500, max: 600, digits: 1, unit: '%' }, (v) => app.run('graphic.crop', { graphic: g.id, [key]: v / 100 })));
  const outside = g.crop[0] < 0 || g.crop[1] < 0 || g.crop[2] > 1 || g.crop[3] > 1;
  return [
    section(
      t('art.graphic'),
      h('p', { class: 'muted' }, t('point.of', { name: patternName(app, g.pattern) })),
      field(t('trims.style'), h('span', { class: 'map-field' }, h('span', { class: 'readout' }, styleOf(app, g.style)?.name ?? ''), iconButton('chevron', t('art.editStyle'), () => app.setUi({ selection: { kind: 'graphicStyle', id: g.style } })))),
      field(t('face.title'), segmented(words('artFace', ['front', 'back', 'both'] as const), g.face, (face) => set({ face }))),
      field(t('art.tile'), select(words('tile', ['none', 'row', 'column', 'all'] as const), g.tile, (tile) => set({ tile }))),
      field(t('art.over'), toggle(g.over, (over_seams) => set({ over_seams }), t('art.over')), t('art.overHint')),
    ),
    section(
      t('art.transform'),
      field(t('texture.width'), lengthField(app, size[0], { min: 0.5, max: 10000 }, (width) => set({ width }))),
      field(t('texture.height'), lengthField(app, size[1], { min: 0.5, max: 10000 }, (height) => set({ height }))),
      field(t('texture.angle'), numberField(g.angle, { min: -360, max: 360, digits: 1, unit: '°' }, (angle) => set({ angle }))),
      field('X', lengthField(app, g.at[0], { min: -10000, max: 10000 }, (x) => set({ x }))),
      field('Y', lengthField(app, g.at[1], { min: -10000, max: 10000 }, (y) => set({ y }))),
      field(t('art.lift'), numberField(g.lift, { min: 0, max: 20, step: 0.1, digits: 1, unit: 'mm' }, (lift) => set({ lift }))),
      field(t('art.lock'), toggle(g.locked, (locked) => set({ locked }), t('art.lock')), t('art.lockHint')),
      h(
        'div',
        { class: 'row' },
        button(t('texture.flipH'), () => set({ flip_horizontal: !g.flip[0] })),
        button(t('texture.flipV'), () => set({ flip_vertical: !g.flip[1] })),
        button(t('art.original'), () => app.run('graphic.update-style', { style: g.style, original_size: true })),
      ),
    ),
    section(
      t('art.distances'),
      segmented(words('measure', ['outline', 'centre'] as const), from, (measures) => setArt(app, { measures })),
      ...(['left', 'right', 'up', 'down'] as const).map((key) => field(t(`art.${key}`), lengthField(app, far[from][key], { min: -10000, max: 10000 }, (v) => app.run('graphic.measure', { graphic: g.id, from, [key]: v })))),
    ),
    section(
      t('art.crop'),
      field(t('art.cropOn'), toggle(g.cropped, (on) => app.run('graphic.crop', { graphic: g.id, on }), t('art.cropOn')), t('art.cropHint')),
      ...(g.cropped ? [crop('left', 0), crop('top', 1), crop('right', 2), crop('bottom', 3)] : []),
      g.cropped && outside ? field(t('art.fill'), select(words('fill', ['clear', 'extend', 'tile', 'color'] as const), g.fill, (fill) => app.run('graphic.crop', { graphic: g.id, fill }))) : null,
      g.cropped && outside && g.fill === 'color' ? field(t('fabric.color'), colorField(g.fillColor, t('fabric.color'), (fill_color) => app.run('graphic.crop', { graphic: g.id, fill_color, gesture: `fill-${g.id}` }, true))) : null,
    ),
    section(
      t('art.group'),
      group
        ? field(t('art.pinned'), toggle(g.pinned, (pinned) => set({ pinned }), t('art.pinned')))
        : h('p', { class: 'muted' }, t('art.groupHint')),
      h('div', { class: 'row' }, free.length > 1 ? button(t('art.makeGroup'), () => app.run('graphic.group', { graphics: free.map((x) => x!.id) })) : null, group ? button(t('art.ungroup'), () => app.run('graphic.ungroup', { group: group.id })) : null),
      group && !group.locked ? field(t('art.alone'), toggle(app.ui.art.alone, (alone) => setArt(app, { alone }), t('art.alone'))) : null,
      !group && (artwork(app).groups?.length ?? 0) > 0
        ? field(t('art.join'), select([{ value: 0, label: t('fabrics.choose') }, ...(artwork(app).groups ?? []).map((x) => ({ value: x.id, label: x.name }))], 0, (id) => id && app.run('graphic.update-group', { group: id, graphics: [g.id] })))
        : null,
    ),
    ...(sizes.length > 0
      ? [
          section(
            t('art.perSize'),
            ...sizes.map((size) =>
              field(
                size.name,
                select([{ value: 0, label: t('art.same') }, ...(artwork(app).styles ?? []).map((x) => ({ value: x.id, label: x.name }))], g.perSize.find((x) => x[0] === size.id)?.[1] ?? 0, (id) => app.run('graphic.set-size-style', { graphic: g.id, size: size.id, ...(id ? { style: id } : {}) })),
              ),
            ),
          ),
        ]
      : []),
    section(
      t('common.actions'),
      h('div', { class: 'row' }, ...(['top', 'up', 'down', 'bottom'] as const).map((to) => button(t(`order.${to}`), () => app.run('graphic.order', { graphic: g.id, to })))),
      h(
        'div',
        { class: 'row' },
        button(t('art.copy'), () => copyGraphics(app), { icon: 'duplicate' }),
        button(t('art.copyMirror'), () => copyGraphics(app, true), { icon: 'flip' }),
        twin ? button(t('art.toTwin'), () => app.run('graphic.to-twin', { graphic: g.id })) : null,
        button(t('art.trace'), () => app.run('graphic.trace', { graphic: g.id })),
        button(t('common.delete'), () => app.run('graphic.delete', { graphics: all }), { icon: 'trash' }),
      ),
    ),
  ];
}

function style(app: App, x: GraphicStyleData): HTMLElement[] {
  const set = (args: Record<string, unknown>, quiet = false) => app.run('graphic.update-style', { style: x.id, ...args }, quiet);
  const size = sizeOf(x.material);
  const picture = x.material.maps?.color;
  const note = h('textarea', { class: 'text-input', rows: 3, 'aria-label': t('art.note'), onchange: () => set({ note: note.value }) }, x.note);
  const name = h('input', { class: 'text-input', type: 'text', placeholder: t('art.fieldName'), 'aria-label': t('art.fieldName') });
  return [
    section(
      t('info.title'),
      field(t('common.name'), textField(x.name, (v) => set({ name: v }))),
      field(t('info.item'), textField(x.item, (item) => set({ item }))),
      field(t('art.technique'), select(words('technique', ['print', 'embroidery', 'logo', 'wash'] as const), x.technique, (technique) => set({ technique }))),
      field(t('art.note'), note),
      ...x.fields.map(([key, value]) => field(key, h('span', { class: 'map-field' }, textField(value, (v) => set({ field: key, value: v })), iconButton('trash', t('common.delete'), () => set({ field: key, value: '' }))))),
      h('div', { class: 'row' }, name, button(t('art.addField'), () => name.value.trim() && set({ field: name.value.trim(), value: '-' }))),
    ),
    section(
      t('art.artwork'),
      field(t('map.color'), select(images(app).map((i) => ({ value: i.id, label: i.name })), picture ?? 0, (image) => set({ image }))),
      field(t('fabric.color'), colorField(x.color, t('fabric.color'), (color) => set({ color, gesture: `art-${x.id}` }, true)), t('art.colorHint')),
      field(t('art.ink'), select(words('ink', ['plain', 'blend', 'crack', 'distress', 'foil'] as const), x.ink, (ink) => set({ ink }))),
      field(t('texture.width'), lengthField(app, size[0], { min: 0.5, max: 10000 }, (width) => set({ width }))),
      field(t('texture.height'), lengthField(app, size[1], { min: 0.5, max: 10000 }, (height) => set({ height }))),
      field(t('art.lockSize'), toggle(x.locked, (locked) => set({ locked }), t('art.lockSize'))),
      h('div', { class: 'row' }, button(t('art.original'), () => set({ original_size: true })), button(t('art.place'), () => app.setUi({ tool: 'graphic', art: { ...app.ui.art, adding: { style: x.id }, paste: null } }), { icon: 'plus' })),
    ),
    section(t('material.title'), ...materialFields(app, `art-${x.id}`, x.material, x.roughness, set, (roughness, gesture) => set({ roughness, gesture }, true))),
    section(t('common.actions'), h('div', { class: 'row' }, button(t('common.delete'), () => app.run('graphic.delete-style', { style: x.id }), { icon: 'trash' }))),
  ];
}

function print(app: App, p: PrintData): HTMLElement[] {
  const set = (args: Record<string, unknown>, quiet = false) => app.run('print.update', { print: p.id, ...args }, quiet);
  const size = sizeOf(p.material);
  const f = app.state.garment.fabrics.find((x) => x.id === p.fabric);
  return [
    section(
      t('prints.one'),
      h('div', { class: 'row' }, h('button', { class: 'list-row', type: 'button', onclick: () => app.select({ kind: 'fabric', id: p.fabric }) }, fabricSwatch(app, f), h('span', { class: 'row-name' }, f?.name ?? ''))),
      field(t('common.name'), textField(p.name, (name) => set({ name }))),
      field(t('map.color'), h('span', { class: 'map-field' }, select(images(app).map((i) => ({ value: i.id, label: i.name })), p.material.maps?.color ?? 0, (image) => set({ image })), iconButton('open', t('maps.open'), () => void choosePictures(app).then(([x]) => {
        const added = x && addPicture(app, x);
        if (added) set({ image: added.image });
      })))),
      field(t('face.title'), segmented(words('artFace', ['front', 'back', 'both'] as const), p.face, (face) => set({ face }))),
      field(t('prints.repeat'), select(words('repeat', ['block', 'half-drop', 'brick', 'diamond', 'stripe'] as const), p.repeat, (repeat) => set({ repeat }))),
      ...(['space_x', 'space_y', 'shift_x', 'shift_y'] as const).map((key, k) => field(t(`prints.${key}`), lengthField(app, (k < 2 ? p.space : p.shift)[k % 2]!, { min: k < 2 ? 0 : -5000, max: 5000 }, (v) => set({ [key]: v })))),
    ),
    section(
      t('art.transform'),
      field(t('texture.width'), lengthField(app, size[0], { min: 0.5, max: 10000 }, (width) => set({ width }))),
      field(t('texture.height'), lengthField(app, size[1], { min: 0.5, max: 10000 }, (height) => set({ height }))),
      field(t('texture.angle'), slider(app, p.material.angle ?? 0, { min: 0, max: 359, unit: '°' }, (angle, gesture) => set({ angle, gesture }, true))),
    ),
    section(
      t('material.title'),
      field(t('fabric.color'), colorField(p.color, t('fabric.color'), (color) => set({ color, gesture: `print-${p.id}` }, true)), t('art.colorHint')),
      field(t('prints.blend'), toggle(p.blend, (blend) => set({ blend }), t('prints.blend')), t('prints.blendHint')),
      ...materialFields(app, `print-${p.id}`, p.material, p.roughness, set, (roughness, gesture) => set({ roughness, gesture }, true)),
    ),
    section(t('common.actions'), h('div', { class: 'row' }, button(t('prints.copy'), () => app.run('print.duplicate', { print: p.id }), { icon: 'duplicate' }), button(t('common.delete'), () => app.run('print.delete', { print: p.id }), { icon: 'trash' }))),
  ];
}
