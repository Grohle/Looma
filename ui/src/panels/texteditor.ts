// The texture editor: pictures stacked as layers on a canvas to build a fabric's texture. Each layer is
// placed, turned, flipped, repeated, recoloured and blended; the engine (`texture.compose`) makes the picture,
// which is seen as it is and repeated, saved as a PNG or given to the fabric.

import type { App } from '../app';
import { addPicture, choosePictures, images } from '../artwork';
import { button, field, iconButton, numberField, select, slider, textField, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName } from '../host';
import { t } from '../strings';
import { modal } from './palette';

const BLENDS = ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten'] as const;
type Blend = (typeof BLENDS)[number];
const UNITS = { px: 0, mm: 1, in: 25.4 } as const;
type Unit = keyof typeof UNITS;

interface Layer {
  key: number;
  name: string;
  image: number;
  at: [number, number];
  size: [number, number];
  angle: number;
  flipX: boolean;
  flipY: boolean;
  blend: Blend;
  color: string;
  opacity: number;
  grey: boolean;
  repeat: boolean;
  space: [number, number];
  offset: [number, number];
  wrap: boolean;
  /** The colours found in its picture, and what each becomes. */
  found: string[];
  swaps: Record<string, string>;
  visible: boolean;
  locked: boolean;
}

/** How the engine wants a layer, at a scale of the canvas. */
function wire(l: Layer, k: number): Record<string, unknown> {
  return {
    image: l.image,
    at: [l.at[0] * k, l.at[1] * k],
    size: [Math.max(1, l.size[0] * k), Math.max(1, l.size[1] * k)],
    angle: l.angle,
    flip_x: l.flipX,
    flip_y: l.flipY,
    blend: l.blend,
    color: l.color,
    opacity: l.opacity,
    grey: l.grey,
    repeat: l.repeat,
    space: [l.space[0] * k, l.space[1] * k],
    offset: [l.offset[0] * k, l.offset[1] * k],
    wrap: l.wrap,
    swaps: Object.entries(l.swaps)
      .filter(([from, to]) => from !== to)
      .map(([from, to]) => ({ from, to })),
  };
}

export function openTextureEditor(app: App, fabric: number): void {
  const canvas = { width: 1024, height: 1024, unit: 'px' as Unit, ppi: 150, background: '#ffffff', clear: false };
  const preview = { tiles: 2, edges: true };
  let layers: Layer[] = [];
  let chosen: number | null = null;
  let next = 1;
  const fresh = new Set<number>();
  const list = h('div', { class: 'tex-layers', role: 'listbox', 'aria-label': t('texEditor.layers') });
  const view = h('canvas', { class: 'tex-view', 'aria-label': t('texEditor.canvasView') });
  const tiled = h('canvas', { class: 'tex-tiled', 'aria-label': t('texEditor.preview') });
  const props = h('div', { class: 'tex-props' });
  let picture: HTMLImageElement | null = null;
  const close = () => {
    observer.disconnect();
    box.remove();
    // Pictures brought in only for the editor and given to nothing do not stay.
    for (const id of fresh) app.run('image.delete', { image: id }, true);
  };
  const box = modal(
    'form-window tex-window',
    t('texEditor.title'),
    close,
    h('h2', { class: 'window-title' }, t('texEditor.title')),
    h('div', { class: 'tex-body' }, h('div', { class: 'tex-side' }, list), h('div', { class: 'tex-views' }, view, tiled), props),
    h('div', { class: 'row row-end window-foot' }, button(t('texEditor.save'), () => void save(), { icon: 'save' }), h('span', { class: 'spacer' }), button(t('common.cancel'), close), button(t('texEditor.apply'), () => apply(), { primary: true })),
  );
  const mm = (px: number) => (px / canvas.ppi) * 25.4;
  const pxOf = (v: number) => (canvas.unit === 'px' ? v : (v * UNITS[canvas.unit] * canvas.ppi) / 25.4);
  const inUnit = (px: number) => (canvas.unit === 'px' ? px : mm(px) / UNITS[canvas.unit]);
  const layer = () => layers.find((l) => l.key === chosen) ?? null;

  // ---- the picture
  const compose = (scale: number) =>
    app.engine.execute<{ data: string; width: number; height: number }>('texture.compose', {
      width: Math.max(1, Math.round(canvas.width * scale)),
      height: Math.max(1, Math.round(canvas.height * scale)),
      ...(canvas.clear ? {} : { background: canvas.background }),
      // From the lowest; the list shows the top first.
      layers: JSON.stringify([...layers].reverse().filter((l) => l.visible).map((l) => wire(l, scale))),
    });
  let queued = false;
  const refresh = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      try {
        const made = compose(Math.min(1, 640 / Math.max(canvas.width, canvas.height)));
        const img = new Image();
        img.onload = () => {
          picture = img;
          draw();
        };
        img.src = `data:image/png;base64,${made.data}`;
      } catch (error) {
        app.say(error instanceof Error ? error.message : String(error), true);
      }
    });
  };
  const sized = (c: HTMLCanvasElement) => {
    const ratio = window.devicePixelRatio || 1;
    [c.width, c.height] = [Math.round(c.clientWidth * ratio), Math.round(c.clientHeight * ratio)];
    const g = c.getContext('2d');
    g?.setTransform(ratio, 0, 0, ratio, 0, 0);
    return g;
  };
  const ink = () => getComputedStyle(document.documentElement).getPropertyValue('--ink-0').trim() || '#ffffff';
  const draw = () => {
    const g = sized(view);
    const p = sized(tiled);
    if (!g || !p || !picture) return;
    const fit = (c: HTMLCanvasElement, n: number) => {
      const k = Math.min(c.clientWidth / (n * canvas.width), c.clientHeight / (n * canvas.height));
      return { k, x: (c.clientWidth - n * canvas.width * k) / 2, y: (c.clientHeight - n * canvas.height * k) / 2 };
    };
    const a = fit(view, 1);
    g.drawImage(picture, a.x, a.y, canvas.width * a.k, canvas.height * a.k);
    g.strokeStyle = ink();
    g.strokeRect(a.x, a.y, canvas.width * a.k, canvas.height * a.k);
    const n = preview.tiles;
    const b = fit(tiled, n);
    for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) p.drawImage(picture, b.x + i * canvas.width * b.k, b.y + j * canvas.height * b.k, canvas.width * b.k, canvas.height * b.k);
    if (preview.edges) {
      p.strokeStyle = ink();
      p.setLineDash([4, 4]);
      for (let i = 0; i <= n; i++) {
        p.beginPath();
        p.moveTo(b.x + i * canvas.width * b.k, b.y);
        p.lineTo(b.x + i * canvas.width * b.k, b.y + n * canvas.height * b.k);
        p.moveTo(b.x, b.y + i * canvas.height * b.k);
        p.lineTo(b.x + n * canvas.width * b.k, b.y + i * canvas.height * b.k);
        p.stroke();
      }
      p.setLineDash([]);
    }
  };

  // ---- layers
  const change = (patch: Partial<Layer>, l = layer()) => {
    if (!l || l.locked) return;
    Object.assign(l, patch);
    render();
    refresh();
  };
  const addLayers = async () => {
    const files = await choosePictures(app, true);
    const known = new Set(images(app).map((i) => i.id));
    for (const file of files) {
      const added = addPicture(app, file);
      if (!added) continue;
      if (!known.has(added.image)) fresh.add(added.image);
      const first = layers.length === 0;
      if (first) [canvas.width, canvas.height] = [added.width, added.height];
      const k = Math.min(1, canvas.width / added.width, canvas.height / added.height);
      const l: Layer = { key: next++, name: file.name.replace(/\.[^.]+$/, ''), image: added.image, at: [canvas.width / 2, canvas.height / 2], size: [added.width * k, added.height * k], angle: 0, flipX: false, flipY: false, blend: 'normal', color: '#ffffff', opacity: 1, grey: false, repeat: false, space: [0, 0], offset: [0, 0], wrap: false, found: [], swaps: {}, visible: true, locked: false };
      layers.unshift(l);
      chosen = l.key;
    }
    render();
    refresh();
  };
  const renderList = () => {
    setChildren(
      list,
      h('div', { class: 'list-head' }, h('span', null, t('texEditor.layers')), h('span', { class: 'tools' }, iconButton('plus', t('texEditor.addLayer'), () => void addLayers()))),
      layers.length === 0 ? h('p', { class: 'muted' }, t('texEditor.start')) : null,
      ...layers.map((l) => {
        const name = h('span', { class: 'row-name' }, l.name);
        const row = h(
          'div',
          { class: `tex-layer${l.key === chosen ? ' selected' : ''}`, role: 'option', 'aria-selected': String(l.key === chosen), draggable: 'true', 'data-key': String(l.key), onclick: () => {
            chosen = l.key;
            render();
          } },
          iconButton(l.visible ? 'eye' : 'eyeOff', t('texEditor.show'), (e) => {
            e.stopPropagation();
            l.visible = !l.visible;
            render();
            refresh();
          }, { pressed: l.visible, size: 14 }),
          iconButton('lock', t('texEditor.lock'), (e) => {
            e.stopPropagation();
            l.locked = !l.locked;
            render();
          }, { pressed: l.locked, size: 14 }),
          name,
        );
        name.addEventListener('dblclick', () => {
          if (l.locked) return;
          const input = h('input', { class: 'text-input', type: 'text', value: l.name, 'aria-label': t('texEditor.rename') });
          const done = () => {
            l.name = input.value.trim() || l.name;
            render();
          };
          input.addEventListener('keydown', (e) => {
            e.stopPropagation();
            if (e.key === 'Enter') done();
          });
          input.addEventListener('blur', done);
          name.replaceWith(input);
          input.select();
        });
        row.addEventListener('dragstart', (e) => e.dataTransfer?.setData('looma/layer', String(l.key)));
        row.addEventListener('dragover', (e) => {
          if (e.dataTransfer?.types.includes('looma/layer')) e.preventDefault();
        });
        row.addEventListener('drop', (e) => {
          const from = layers.findIndex((x) => String(x.key) === e.dataTransfer?.getData('looma/layer'));
          const to = layers.indexOf(l);
          if (from < 0 || from === to) return;
          e.preventDefault();
          const [moved] = layers.splice(from, 1);
          layers.splice(to, 0, moved!);
          render();
          refresh();
        });
        return row;
      }),
      h(
        'div',
        { class: 'row' },
        button(t('texEditor.copy'), () => {
          const l = layer();
          if (!l) return;
          const copy = { ...l, key: next++, name: `${l.name} 2`, locked: false, swaps: { ...l.swaps }, found: [...l.found] };
          layers.splice(layers.indexOf(l), 0, copy);
          chosen = copy.key;
          render();
          refresh();
        }, { icon: 'duplicate', disabled: !layer() }),
        button(t('common.delete'), () => {
          const l = layer();
          if (!l || l.locked) return;
          layers = layers.filter((x) => x !== l);
          chosen = layers[0]?.key ?? null;
          render();
          refresh();
        }, { icon: 'trash', disabled: !layer() || !!layer()?.locked }),
      ),
    );
  };

  // ---- what is edited
  const len = (label: string, px: number, set: (px: number) => void, lo = -100000) =>
    field(label, numberField(inUnit(px), { min: lo, max: 100000, step: canvas.unit === 'px' ? 1 : 0.1, digits: canvas.unit === 'px' ? 0 : 1, unit: canvas.unit }, (v) => set(pxOf(v))));
  const renderProps = () => {
    const l = layer();
    const off = !l || l.locked;
    const canvasFields = [
      h('h3', { class: 'section-head' }, t('texEditor.canvas')),
      field(t('texEditor.unit'), select((['px', 'mm', 'in'] as const).map((value) => ({ value, label: value })), canvas.unit, (unit) => {
        canvas.unit = unit;
        render();
      })),
      len(t('texture.width'), canvas.width, (v) => {
        canvas.width = Math.max(1, Math.min(4096, Math.round(v)));
        render();
        refresh();
      }, 1),
      len(t('texture.height'), canvas.height, (v) => {
        canvas.height = Math.max(1, Math.min(4096, Math.round(v)));
        render();
        refresh();
      }, 1),
      field(t('texEditor.ppi'), numberField(canvas.ppi, { min: 10, max: 2400 }, (ppi) => {
        canvas.ppi = ppi;
        render();
      })),
      field(t('texEditor.background'), h('input', { class: 'color', type: 'color', value: canvas.background, 'aria-label': t('texEditor.background'), onchange: (e: Event) => {
        canvas.background = (e.target as HTMLInputElement).value;
        refresh();
      } })),
      field(t('texEditor.clear'), toggle(canvas.clear, (clear) => {
        canvas.clear = clear;
        render();
        refresh();
      }, t('texEditor.clear'))),
      h('div', { class: 'row' }, button(t('texEditor.fit'), () => {
        const sel = layer();
        const pic = sel && images(app).find((i) => i.id === sel.image);
        if (!sel || !pic) return;
        [canvas.width, canvas.height] = [pic.width, pic.height];
        Object.assign(sel, { at: [pic.width / 2, pic.height / 2], size: [pic.width, pic.height], angle: 0 });
        render();
        refresh();
      }, { disabled: !l })),
      h('h3', { class: 'section-head' }, t('texEditor.previewTitle')),
      field(t('texEditor.tiles'), select([1, 2, 3, 4].map((value) => ({ value, label: `${value} × ${value}` })), preview.tiles, (tiles) => {
        preview.tiles = tiles;
        draw();
      })),
      field(t('texEditor.edges'), toggle(preview.edges, (edges) => {
        preview.edges = edges;
        render();
        draw();
      }, t('texEditor.edges'))),
    ];
    if (!l) {
      setChildren(props, ...canvasFields);
      return;
    }
    const swaps = l.found.map((from) =>
      field(from, h('input', { class: 'color', type: 'color', value: l.swaps[from] ?? from, disabled: off, 'aria-label': `${t('texEditor.becomes')} ${from}`, onchange: (e: Event) => change({ swaps: { ...l.swaps, [from]: (e.target as HTMLInputElement).value } }) })),
    );
    let count = Math.max(2, l.found.length || 4);
    setChildren(
      props,
      h('h3', { class: 'section-head' }, `${t('texEditor.layer')} · ${l.name}`),
      off ? h('p', { class: 'muted' }, t('texEditor.locked')) : null,
      h('h3', { class: 'section-head' }, t('texEditor.place')),
      len('X', l.at[0], (v) => change({ at: [v, l.at[1]] })),
      len('Y', l.at[1], (v) => change({ at: [l.at[0], v] })),
      len(t('texture.width'), l.size[0], (v) => change({ size: [Math.max(1, v), l.size[1]] }), 1),
      len(t('texture.height'), l.size[1], (v) => change({ size: [l.size[0], Math.max(1, v)] }), 1),
      field(t('texture.angle'), numberField(l.angle, { min: -360, max: 360, digits: 1, unit: '°' }, (angle) => change({ angle }))),
      h('div', { class: 'row' }, button(t('texture.flipH'), () => change({ flipX: !l.flipX })), button(t('texture.flipV'), () => change({ flipY: !l.flipY }))),
      h('h3', { class: 'section-head' }, t('texEditor.paint')),
      field(t('texEditor.blend'), select(BLENDS.map((value) => ({ value, label: t(`texEditor.blend.${value}`) })), l.blend, (blend) => change({ blend }))),
      field(t('fabric.color'), h('input', { class: 'color', type: 'color', value: l.color, disabled: off, 'aria-label': t('fabric.color'), onchange: (e: Event) => change({ color: (e.target as HTMLInputElement).value }) }), t('art.colorHint')),
      field(t('material.opacity'), slider(app, l.opacity, { min: 0, max: 1, step: 0.01, digits: 2 }, (opacity) => change({ opacity }))),
      field(t('texEditor.grey'), toggle(l.grey, (grey) => change({ grey }), t('texEditor.grey'))),
      h('h3', { class: 'section-head' }, t('texEditor.repeat')),
      field(t('texEditor.repeatOn'), toggle(l.repeat, (repeat) => change({ repeat }), t('texEditor.repeatOn'))),
      ...(l.repeat
        ? [len(t('prints.space_x'), l.space[0], (v) => change({ space: [Math.max(0, v), l.space[1]] }), 0), len(t('prints.space_y'), l.space[1], (v) => change({ space: [l.space[0], Math.max(0, v)] }), 0), len(t('prints.shift_x'), l.offset[0], (v) => change({ offset: [v, l.offset[1]] })), len(t('prints.shift_y'), l.offset[1], (v) => change({ offset: [l.offset[0], v] }))]
        : []),
      field(t('texEditor.wrap'), toggle(l.wrap, (wrap) => change({ wrap }), t('texEditor.wrap')), t('texEditor.wrapHint')),
      h('h3', { class: 'section-head' }, t('texEditor.switch')),
      h('div', { class: 'row' }, select([2, 3, 4, 5, 6, 8].map((value) => ({ value, label: String(value) })), count, (n) => (count = n)), button(t('texEditor.findColors'), () => {
        if (off) return;
        const found = app.engine.execute<{ colors: string[] }>('texture.colors', { image: l.image, count }).colors;
        change({ found, swaps: {} });
      }, { disabled: off })),
      ...swaps,
      field(t('common.name'), textField(l.name, (name) => change({ name: name.trim() || l.name }))),
      ...canvasFields,
    );
    // A locked layer is seen but not changed.
    if (off) props.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLButtonElement>('input, select, button').forEach((e) => {
      if (!canvasFields.some((c) => c.contains(e))) e.disabled = true;
    });
  };
  const render = () => {
    renderList();
    renderProps();
  };

  // ---- out of the editor
  const full = () => compose(1);
  const save = async () => {
    try {
      const made = full();
      const bytes = Uint8Array.from(atob(made.data), (c) => c.charCodeAt(0));
      const target = await app.host.save(safeFileName(layers.at(-1)?.name ?? 'texture', 'png'), bytes);
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const apply = () => {
    if (layers.length === 0) return;
    const made = full();
    const gesture = app.gesture();
    const added = addPicture(app, { name: `${layers.at(-1)?.name ?? 'texture'}_COL.png`, bytes: Uint8Array.from(atob(made.data), (c) => c.charCodeAt(0)) }, gesture);
    if (!added) return;
    const side = app.ui.art.side;
    app.run('fabric.set-map', { fabric, side, slot: 'color', image: added.image, gesture });
    app.run('fabric.set-texture', { fabric, side, width: mm(canvas.width), height: mm(canvas.height), keep_ratio: false, gesture });
    close();
  };

  const observer = new ResizeObserver(() => draw());
  render();
  document.body.appendChild(box);
  observer.observe(view);
  observer.observe(tiled);
  refresh();
}
