// The texture generator: a photograph or scan of a fabric, a box drawn round the smallest part that
// repeats, and the engine's `image.seamless` making it into a picture that tiles without a seam. The result
// is seen repeated, saved as PNG files, or given to the fabric.

import type { App } from '../app';
import { addPicture, choosePictures, images, type PictureFile } from '../artwork';
import { button, field, select, slider, textField, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName } from '../host';
import { t } from '../strings';
import { zip } from '../zip';
import { modal } from './palette';

type Box = [number, number, number, number];
interface Made {
  files: { map: 'color' | 'normal'; data: string }[];
  width: number;
  height: number;
}

const bytesOf = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

export function openGenerator(app: App, fabric: number): void {
  const form = { mode: 'auto' as 'auto' | 'manual', kind: 'repeat' as 'plain' | 'repeat' | 'random', equalize: 0.5, smooth: 0.3, grid: true, normal: false, name: 'fabric' };
  let source: { image: number; width: number; height: number; ppi: number; fresh: boolean; picture: HTMLImageElement } | null = null;
  let area: Box | null = null;
  let made: Made | null = null;
  let tile: HTMLImageElement | null = null;
  const view = h('canvas', { class: 'generator-source', 'aria-label': t('generator.source') });
  const preview = h('canvas', { class: 'generator-preview', 'aria-label': t('generator.preview') });
  const info = h('p', { class: 'muted generator-info', role: 'status' });
  const options = h('div', { class: 'generator-options' });
  const foot = h('div', { class: 'row row-end window-foot' });
  const close = () => {
    observer.disconnect();
    box.remove();
    // The photograph was only worked from: what is kept is what was made of it.
    if (source?.fresh) app.run('image.delete', { image: source.image }, true);
  };
  const box = modal('form-window generator-window', t('generator.title'), close, h('h2', { class: 'window-title' }, t('generator.title')), info, h('div', { class: 'generator-body' }, h('div', { class: 'generator-views' }, view, preview), options), foot);

  // ---- where the picture is in its view
  const fit = () => {
    if (!source) return { k: 1, ox: 0, oy: 0 };
    const k = Math.min(view.clientWidth / source.width, view.clientHeight / source.height);
    return { k, ox: (view.clientWidth - source.width * k) / 2, oy: (view.clientHeight - source.height * k) / 2 };
  };
  const toPicture = (e: PointerEvent): [number, number] => {
    const r = view.getBoundingClientRect();
    const { k, ox, oy } = fit();
    return [Math.round((e.clientX - r.left - ox) / k), Math.round((e.clientY - r.top - oy) / k)];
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
    const p = sized(preview);
    if (!g || !p) return;
    g.clearRect(0, 0, view.clientWidth, view.clientHeight);
    p.clearRect(0, 0, preview.clientWidth, preview.clientHeight);
    if (!source) return;
    const { k, ox, oy } = fit();
    g.drawImage(source.picture, ox, oy, source.width * k, source.height * k);
    if (area) {
      const [x, y, w, hh] = area;
      g.strokeStyle = ink();
      g.lineWidth = 2;
      g.setLineDash([6, 4]);
      g.strokeRect(ox + x * k, oy + y * k, w * k, hh * k);
      g.setLineDash([]);
      g.fillStyle = ink();
      for (const [cx, cy] of corners(area)) g.fillRect(ox + cx * k - 4, oy + cy * k - 4, 8, 8);
    }
    if (tile && made) {
      // Three by three repeats, as large as the view allows.
      const s = Math.min(preview.clientWidth / (3 * made.width), preview.clientHeight / (3 * made.height));
      const [tw, th] = [made.width * s, made.height * s];
      const [x0, y0] = [(preview.clientWidth - 3 * tw) / 2, (preview.clientHeight - 3 * th) / 2];
      for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) p.drawImage(tile, x0 + i * tw, y0 + j * th, tw, th);
      if (form.grid) {
        p.strokeStyle = ink();
        p.lineWidth = 1;
        for (let i = 0; i <= 3; i++) {
          p.beginPath();
          p.moveTo(x0 + i * tw, y0);
          p.lineTo(x0 + i * tw, y0 + 3 * th);
          p.moveTo(x0, y0 + i * th);
          p.lineTo(x0 + 3 * tw, y0 + i * th);
          p.stroke();
        }
      }
    }
  };
  const corners = ([x, y, w, hh]: Box): [number, number][] => [[x, y], [x + w, y], [x, y + hh], [x + w, y + hh]];

  // ---- the analysis
  const analyse = () => {
    if (!source || !area) return;
    try {
      made = app.engine.execute<Made>('image.seamless', { image: source.image, x: area[0], y: area[1], width: area[2], height: area[3], mode: form.mode, kind: form.kind, equalize: form.equalize, smooth: form.smooth, maps: form.normal ? 'color,normal' : 'color' });
      const img = new Image();
      img.onload = () => draw();
      img.src = `data:image/png;base64,${made.files[0]!.data}`;
      tile = img;
      info.textContent = `${t('generator.sourceSize', { w: source.width, h: source.height, ppi: Math.round(source.ppi) })} · ${t('generator.repeat', { w: made.width, h: made.height })}`;
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
    render();
  };

  // ---- the box, drawn and moved by its corners
  let drag: { from: [number, number]; corner: number | null; start: Box | null } | null = null;
  view.addEventListener('pointerdown', (e) => {
    if (!source) return;
    const at = toPicture(e);
    const { k } = fit();
    const near = area ? corners(area).findIndex(([cx, cy]) => Math.hypot(cx - at[0], cy - at[1]) * k < 10) : -1;
    drag = { from: at, corner: near >= 0 ? near : null, start: area };
    view.setPointerCapture(e.pointerId);
  });
  view.addEventListener('pointermove', (e) => {
    if (!drag || !source) return;
    const [x, y] = toPicture(e);
    const clamp = (v: number, hi: number) => Math.max(0, Math.min(hi, v));
    let [ax, ay, bx, by] = [drag.from[0], drag.from[1], x, y];
    if (drag.corner !== null && drag.start) {
      // The corner across from the one held stays.
      const c = corners(drag.start)[3 - drag.corner]!;
      [ax, ay] = c;
    }
    [ax, bx, ay, by] = [clamp(ax, source.width), clamp(bx, source.width), clamp(ay, source.height), clamp(by, source.height)];
    area = [Math.min(ax, bx), Math.min(ay, by), Math.abs(bx - ax), Math.abs(by - ay)];
    draw();
  });
  view.addEventListener('pointerup', () => {
    drag = null;
    if (area && area[2] >= 4 && area[3] >= 4) analyse();
  });

  // ---- open, save, apply
  const open = async (files?: PictureFile[]) => {
    const [file] = files ?? (await choosePictures(app));
    if (!file) return;
    const known = new Set(images(app).map((i) => i.id));
    const added = addPicture(app, file);
    if (!added) return;
    if (source?.fresh && source.image !== added.image) app.run('image.delete', { image: source.image }, true);
    const picture = new Image();
    picture.onload = () => draw();
    picture.src = URL.createObjectURL(new Blob([file.bytes as BlobPart]));
    source = { image: added.image, width: added.width, height: added.height, ppi: added.width / (added.size[0] / 25.4), fresh: !known.has(added.image), picture };
    form.name = file.name.replace(/\.[^.]+$/, '').replace(/_(col|color|colour|diff|albedo)$/i, '');
    // A first guess: a quarter of the picture from its middle.
    area = [Math.round(added.width * 0.375), Math.round(added.height * 0.375), Math.round(added.width / 4), Math.round(added.height / 4)];
    analyse();
  };
  const files = () => (made?.files ?? []).map((f) => ({ name: `${form.name}_${f.map === 'color' ? 'COL' : 'NRM'}.png`, bytes: bytesOf(f.data) }));
  const save = async () => {
    const all = files();
    if (all.length === 0) return;
    try {
      const target = all.length === 1 ? await app.host.save(safeFileName(all[0]!.name.replace(/\.png$/, ''), 'png'), all[0]!.bytes) : await app.host.save(safeFileName(form.name, 'zip'), zip(all));
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const apply = () => {
    if (!made || !source) return;
    const gesture = app.gesture();
    for (const f of files()) {
      const added = addPicture(app, f, gesture);
      if (added) app.run('fabric.set-map', { fabric, side: app.ui.art.side, slot: f.name.endsWith('_NRM.png') ? 'normal' : 'color', image: added.image, gesture });
      // Its size on the cloth is that of the part of the photograph it came from.
      if (added && f.name.endsWith('_COL.png')) app.run('fabric.set-texture', { fabric, side: app.ui.art.side, width: (made.width / source.ppi) * 25.4, height: (made.height / source.ppi) * 25.4, keep_ratio: false, gesture });
    }
    close();
  };

  const render = () => {
    const auto = form.mode === 'auto';
    setChildren(
      options,
      field(t('generator.mode'), select([{ value: 'auto', label: t('generator.auto') }, { value: 'manual', label: t('generator.manual') }], form.mode, (mode) => {
        form.mode = mode;
        analyse();
      }), t('generator.modeHint')),
      auto ? field(t('generator.kind'), select((['plain', 'repeat', 'random'] as const).map((value) => ({ value, label: t(`generator.kind.${value}`) })), form.kind, (kind) => {
        form.kind = kind;
        analyse();
      })) : null,
      auto ? field(t('generator.equalize'), slider(app, form.equalize, { min: 0, max: 1, step: 0.05, digits: 2 }, (v) => {
        form.equalize = v;
        analyse();
      }), t('generator.equalizeHint')) : null,
      auto ? field(t('generator.smooth'), slider(app, form.smooth, { min: 0, max: 1, step: 0.05, digits: 2 }, (v) => {
        form.smooth = v;
        analyse();
      }), t('generator.smoothHint')) : null,
      field(t('generator.grid'), toggle(form.grid, (grid) => {
        form.grid = grid;
        render();
        draw();
      }, t('generator.grid'))),
      field(t('generator.normal'), toggle(form.normal, (normal) => {
        form.normal = normal;
        analyse();
      }, t('generator.normal'))),
      field(t('generator.name'), textField(form.name, (name) => (form.name = name.trim() || 'fabric'))),
      source ? null : h('p', { class: 'muted' }, t('generator.start')),
    );
    setChildren(
      foot,
      button(t('generator.openFile'), () => void open(), { icon: 'open' }),
      button(t('generator.save'), () => void save(), { icon: 'save', disabled: !made }),
      h('span', { class: 'spacer' }),
      button(t('common.cancel'), close),
      button(t('generator.apply'), apply, { primary: true, disabled: !made }),
    );
  };
  const observer = new ResizeObserver(() => draw());
  render();
  document.body.appendChild(box);
  observer.observe(view);
  observer.observe(preview);
}
