// The final render beside the fitting room: the picture as it clears up, and in the inspector the lights,
// the camera, the quality and what comes out.

import type { App } from '../app';
import { button, field, iconButton, numberField, section, select, slider, textField, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName, toBase64 } from '../host';
import { production } from '../production';
import { type Graded, gradedSizes } from './size-review';
import { Rendering, type Shot, Stopped } from '../rendering';
import type { CameraData } from '../seeing';
import { DOMES, LIGHT_KINDS, type LightData, LIGHTINGS, type StudioData } from '../stage';
import { t } from '../strings';
import { zip } from '../zip';
import { menu } from './chrome';
import { saveText } from './seeing';

const SIZES: { name: string; width: number; height: number; ppi: number }[] = [
  { name: '480 × 640', width: 480, height: 640, ppi: 0 },
  { name: '900 × 1200', width: 900, height: 1200, ppi: 0 },
  { name: '1200 × 1600', width: 1200, height: 1600, ppi: 0 },
  { name: '1080 × 1920', width: 1080, height: 1920, ppi: 0 },
  { name: '2000 × 2000', width: 2000, height: 2000, ppi: 0 },
  { name: 'A5, 300 ppi', width: 1748, height: 2480, ppi: 300 },
  { name: 'A4, 300 ppi', width: 2480, height: 3508, ppi: 300 },
];

/** What the final render makes, which is the person's business and not the garment's. */
interface Output {
  what: 'image' | 'turntable' | 'video' | 'animation';
  views: 'current' | 'saved';
  ways: 'worn' | 'all' | 'chosen';
  chosenWays: Set<number>;
  sizes: 'worn' | 'all' | 'chosen';
  chosenSizes: Set<string>;
  sheetWays: boolean;
  sheetViews: boolean;
  format: 'png' | 'jpg';
  film: 'avi' | 'apng' | 'gif' | 'zip';
  count: number;
  seconds: number;
  direction: 'counterclockwise' | 'clockwise';
  region: 'play' | 'all';
  fps: number;
  name: 'garment' | 'own';
  own: string;
  /** A picture behind the garment, fitted to the frame; the render is made see-through and laid over it. */
  backdrop: { name: string; image: ImageBitmap; url: string } | null;
}

export interface RenderUi {
  view: HTMLElement;
  inspector: () => [HTMLElement[], string];
  rendering: Rendering;
  /** The light that is chosen. */
  light: () => number;
  choose: (light: number) => void;
}

export function renderUi(app: App): RenderUi {
  const r = new Rendering(app);
  const out: Output = { what: 'image', views: 'current', ways: 'worn', chosenWays: new Set(), sizes: 'worn', chosenSizes: new Set(), sheetWays: false, sheetViews: false, format: 'png', film: 'avi', count: 48, seconds: 4, direction: 'counterclockwise', region: 'play', fps: 24, name: 'garment', own: '', backdrop: null };
  let chosen = 0;
  /** Several lights chosen at once: what is changed is changed in all of them. */
  let several = new Set<number>();
  let live = false;
  let picking = false;
  let locked: CameraData | null = null;
  let region: { x0: number; y0: number; x1: number; y1: number } | null = null;
  let drawingRegion = false;
  let scale = 1;
  let making = '';
  let key = '';

  const set = (args: Partial<StudioData>, gesture?: string) => app.run('render.settings', gesture ? { ...args, gesture } : args);
  const studio = () => app.state.garment.stage.studio;
  const camera = () => locked ?? app.state.view.camera;

  // ---- the picture --------------------------------------------------------------------------------
  const canvas = h('canvas', { class: 'render-canvas', width: 1, height: 1 });
  const mark = h('div', { class: 'render-region', hidden: true });
  const frame = h('div', { class: 'render-frame' }, canvas, mark);
  const prompt = h('button', { class: 'render-prompt', type: 'button', onclick: () => follow(true) });
  const status = h('div', { class: 'ov ov-bl hint render-status' });
  const tools = h('div', { class: 'ov ov-tl' });
  const view = h('div', { class: 'view view-render' }, frame, prompt, tools, status);

  /** With a picture behind, the helpers render see-through: only their copy of the garment is changed. */
  const see = (): [string, Record<string, unknown>][] => (out.backdrop && !studio().clear ? [['render.settings', { clear: true }]] : []);
  /** Lays a see-through render over the picture behind, fitted to the whole frame as it covers it. */
  const behind = (rgba: Uint8ClampedArray, w: number, hh: number, part: { x: number; y: number } | null = null, whole: [number, number] = [studio().width, studio().height]): Uint8ClampedArray => {
    const b = out.backdrop;
    if (!b || studio().clear) return rgba;
    const s = { width: whole[0], height: whole[1] };
    const c = document.createElement('canvas');
    [c.width, c.height] = [w, hh];
    const g = c.getContext('2d', { willReadFrequently: true })!;
    const k = Math.max(s.width / b.image.width, s.height / b.image.height);
    const [iw, ih] = [b.image.width * k, b.image.height * k];
    g.drawImage(b.image, (s.width - iw) / 2 - (part?.x ?? 0), (s.height - ih) / 2 - (part?.y ?? 0), iw, ih);
    const over = document.createElement('canvas');
    [over.width, over.height] = [w, hh];
    over.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(rgba) as Uint8ClampedArray<ArrayBuffer>, w, hh), 0, 0);
    g.drawImage(over, 0, 0);
    return g.getImageData(0, 0, w, hh).data;
  };
  const openBackdrop = async () => {
    const f = await app.host.openBinary(['png', 'jpg', 'jpeg', 'webp']).catch(() => null);
    if (!f) return;
    try {
      const blob = new Blob([new Uint8Array(f.bytes)]);
      const image = await createImageBitmap(blob);
      if (out.backdrop) URL.revokeObjectURL(out.backdrop.url);
      out.backdrop = { name: f.name, image, url: URL.createObjectURL(blob) };
      key = '';
      app.setUi({});
      watch();
    } catch {
      app.say(t('render.notPicture'), true);
    }
  };

  /** The live render's size: that of the picture, no larger than the view shows. */
  const liveShot = (): Shot => {
    const s = studio();
    const room = view.getBoundingClientRect();
    const k = Math.min(1, (Math.max(room.width - 24, 64) * scale) / s.width, (Math.max(room.height - 24, 64) * scale) / s.height);
    return { width: Math.max(16, Math.round(s.width * k)), height: Math.max(16, Math.round(s.height * k)), camera: camera(), before: see() };
  };

  const paint = () => {
    const p = r.picture;
    if (p && p.rgba.length === p.width * p.height * 4) {
      if (canvas.width !== p.width || canvas.height !== p.height) [canvas.width, canvas.height] = [p.width, p.height];
      canvas.getContext('2d')?.putImageData(new ImageData(p.rgba as Uint8ClampedArray<ArrayBuffer>, p.width, p.height), 0, 0);
    }
    frame.hidden = !p;
    frame.style.background = out.backdrop && !studio().clear ? `center / cover no-repeat url("${out.backdrop.url}")` : '';
    prompt.hidden = !!p || r.running;
    const g = r.progress;
    status.hidden = !g;
    if (g) {
      const line = t('render.progress', { samples: g.samples, noise: (g.noise * 100).toFixed(1), seconds: g.seconds.toFixed(0) });
      status.textContent = `${making ? `${making} · ` : ''}${line}${g.done ? ` · ${t(g.stopped ? 'render.stopped' : 'render.done')}` : ''}`;
    }
  };

  let again = 0;
  const refresh = () => {
    window.clearTimeout(again);
    again = window.setTimeout(() => {
      if (!live || app.ui.layout !== 'render' || app.ui.draping) return;
      r.render(liveShot(), true).catch(fail);
    }, 160);
  };
  const fail = (error: unknown) => {
    if (error instanceof Stopped) return;
    r.stop();
    app.say(error instanceof Error ? error.message : String(error), true);
  };
  const follow = (on: boolean) => {
    live = on;
    key = '';
    if (on) watch();
    else r.stop();
    render();
  };
  const now = () => JSON.stringify([Rendering.key({ ...app.state, view: { ...app.state.view, camera: camera() } }), scale]);
  const watch = () => {
    if (!live || making) return;
    const next = now();
    if (next === key) return;
    key = next;
    refresh();
  };

  // ---- what comes out -----------------------------------------------------------------------------
  const baseName = () => (out.name === 'own' && out.own.trim() ? out.own.trim() : app.state.garment.name);
  const final = async () => {
    const s = { ...studio() };
    const views = out.views === 'saved' && out.what === 'image' ? app.state.view.views : [];
    if (out.views === 'saved' && out.what === 'image' && views.length === 0) return app.say(t('picture.noViews'), true);
    const all = production(app).colorways ?? [];
    const ways: ((typeof all)[number] | null)[] = out.ways === 'all' && all.length > 0 ? all : out.ways === 'chosen' ? all.filter((c) => out.chosenWays.has(c.id)) : [null];
    if (ways.length === 0) return app.say(t('render.noneChosen'), true);
    const graded = gradedSizes(app);
    const sizes: (Graded | null)[] = out.sizes === 'all' && graded.length > 0 ? graded : out.sizes === 'chosen' ? graded.filter((g) => out.chosenSizes.has(g.key)) : [null];
    if (sizes.length === 0) return app.say(t('render.noneChosen'), true);
    const part = region && out.what === 'image' ? { x: Math.round(region.x0 * s.width), y: Math.round(region.y0 * s.height), w: Math.max(1, Math.round((region.x1 - region.x0) * s.width)), h: Math.max(1, Math.round((region.y1 - region.y0) * s.height)) } : null;
    const [w, hh] = part ? [part.w, part.h] : [s.width, s.height];
    live = false;
    // The inspector says it is busy until the files are saved.
    making = t('render.final');
    app.setUi({});
    const files: { name: string; bytes: Uint8Array }[] = [];
    const jpg = out.format === 'jpg';
    const start = camera();
    const turning = out.what === 'turntable' || out.what === 'video';
    const filming = out.what === 'video' || out.what === 'animation';
    try {
      for (const [z, size] of sizes.entries()) {
        // A size is draped once in the helpers, and kept for every picture made of it.
        let fitting: [string, Record<string, unknown>][] = size ? [['grade.wear', size.wear], ['sim.drape', {}]] : [];
        const fit = (): [string, Record<string, unknown>][] => {
          const now = fitting;
          fitting = [];
          return now;
        };
        for (const way of ways) {
          const wear: [string, Record<string, unknown>][] = way ? [['colorway.switch', { colorway: way.id }]] : [];
          const tail = `${size ? ` ${size.name}` : ''}${way ? ` ${way.name}` : ''}`;
          if (out.what === 'image') {
            const shots = views.length > 0 ? views.map((v) => ({ name: v.name, camera: v.camera, focus: v.focus ?? null })) : [{ name: '', camera: start, focus: null }];
            for (const [i, shot] of shots.entries()) {
              making = t('picture.working', { done: files.length + 1, total: shots.length * ways.length * sizes.length });
              const rgba = await r.render({ width: s.width, height: s.height, ...(part ? { region: part } : {}), camera: shot.camera, focus: shot.focus, before: [...fit(), ...wear, ...see()], keep: !!size });
              const laid = behind(rgba, w, hh, part);
              files.push({ name: `${String(i + 1).padStart(2, '0')} ${shot.name || baseName()}${tail}.${out.format}`, bytes: await r.file(laid, w, hh, jpg) });
              if ((out.sheetWays && ways.length > 1) || (out.sheetViews && shots.length > 1)) sheet.push({ way: ways.indexOf(way), view: i, size: z, rgba: laid });
            }
            continue;
          }
          const line = app.state.garment.stage.timeline;
          const [from, to] = out.region === 'play' ? [line.start, line.end] : [0, line.length];
          const fps = out.what === 'animation' ? out.fps : out.count / out.seconds;
          const count = turning ? out.count : Math.floor(((to - from) * out.fps) / line.fps) + 1;
          const film = filming && out.film !== 'zip';
          if (film) await r.videoBegin(out.film, w, hh, fps);
          for (let k = 0; k < count; k++) {
            making = t('picture.working', { done: k + 1, total: count });
            const sign = out.direction === 'clockwise' ? 1 : -1;
            const shot: Shot = { width: s.width, height: s.height, before: [...fit(), ...wear, ...see()], keep: !!size };
            if (turning) shot.camera = { ...start, yaw: start.yaw + (sign * 360 * k) / count };
            else shot.before!.push(['timeline.seek', { frame: Math.min(to, from + (k * line.fps) / out.fps) }]);
            const rgba = behind(await r.render(shot), w, hh);
            if (film) await r.videoPush(rgba);
            else files.push({ name: `${baseName()}${tail}-${String(k + 1).padStart(4, '0')}.${out.format}`, bytes: await r.file(rgba, w, hh, jpg) });
          }
          if (film) files.push({ name: `${baseName()}${tail}.${out.film === 'apng' ? 'png' : out.film}`, bytes: await r.videoEnd() });
        }
      }
      for (const made of sheets(w, hh, ways.length, sizes)) files.push({ name: made.name, bytes: await r.file(made.rgba, made.width, hh, jpg) });
      if (files.length === 0) return;
      const single = files.length === 1 ? files[0]! : null;
      const extension = single ? (single.name.split('.').pop() ?? 'png') : 'zip';
      const target = await app.host.save(safeFileName(baseName(), extension), single ? single.bytes : zip(files.map((f) => ({ ...f, name: f.name.replace(/[<>:"/\\|?*]+/g, '-') }))));
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      fail(error);
    } finally {
      making = '';
      sheet.length = 0;
      app.setUi({});
    }
  };
  /** The pictures kept to be laid side by side, and the sheets they make. */
  const sheet: { way: number; view: number; size: number; rgba: Uint8ClampedArray }[] = [];
  const sheets = (w: number, hh: number, ways: number, sizes: (Graded | null)[]) => {
    const row = (name: string, list: Uint8ClampedArray[]) => {
      const rgba = new Uint8ClampedArray(w * list.length * hh * 4);
      list.forEach((p, i) => {
        for (let y = 0; y < hh; y++) rgba.set(p.subarray(y * w * 4, (y + 1) * w * 4), (y * w * list.length + i * w) * 4);
      });
      return { name: `${name}.${out.format}`, width: w * list.length, rgba };
    };
    const made: { name: string; width: number; rgba: Uint8ClampedArray }[] = [];
    sizes.forEach((size, z) => {
      const own = sheet.filter((s) => s.size === z);
      const tail = size ? ` ${size.name}` : '';
      if (out.sheetWays) for (const v of new Set(own.map((s) => s.view))) made.push(row(`${t('render.sheetWays')} ${v + 1}${tail}`, own.filter((s) => s.view === v).map((s) => s.rgba)));
      if (out.sheetViews) for (let c = 0; c < ways; c++) made.push(row(`${t('render.sheetViews')} ${c + 1}${tail}`, own.filter((s) => s.way === c).map((s) => s.rgba)));
    });
    return made.filter((m) => m.rgba.length > 0 && m.width * hh <= 60e6);
  };

  const keepPreview = async (copy: boolean) => {
    const p = r.picture;
    if (!p) return;
    try {
      if (copy) {
        const shown = document.createElement('canvas');
        [shown.width, shown.height] = [p.width, p.height];
        shown.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(behind(p.rgba, p.width, p.height, null, [p.width, p.height])) as Uint8ClampedArray<ArrayBuffer>, p.width, p.height), 0, 0);
        const blob = await new Promise<Blob | null>((done) => shown.toBlob(done, 'image/png'));
        if (blob) await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
        app.say(t('render.copied'));
        return;
      }
      const target = await app.host.save(safeFileName(baseName(), 'png'), app.engine.pictureFile(behind(p.rgba, p.width, p.height, null, [p.width, p.height]), p.width, p.height, false));
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      fail(error);
    }
  };

  // Clicking what is to be sharp, or dragging the part that is to be rendered.
  let from: [number, number] | null = null;
  const place = (e: PointerEvent): [number, number] => {
    const b = canvas.getBoundingClientRect();
    return [Math.min(1, Math.max(0, (e.clientX - b.left) / b.width)), Math.min(1, Math.max(0, (e.clientY - b.top) / b.height))];
  };
  frame.addEventListener('pointerdown', (e) => {
    const at = place(e);
    if (picking) {
      picking = false;
      const own = app.state.view.camera;
      if (locked) app.run('view.camera', { ...locked });
      const done = app.run<{ focus: number }>('render.focus', { x: at[0], y: at[1] });
      if (locked) app.run('view.camera', { ...own });
      if (done) app.say(t('render.focused', { distance: Math.round(done.focus) }));
      render();
    } else if (drawingRegion) {
      from = at;
      frame.setPointerCapture(e.pointerId);
    }
  });
  frame.addEventListener('pointermove', (e) => {
    if (!from) return;
    const at = place(e);
    region = { x0: Math.min(from[0], at[0]), y0: Math.min(from[1], at[1]), x1: Math.max(from[0], at[0]), y1: Math.max(from[1], at[1]) };
    showRegion();
  });
  frame.addEventListener('pointerup', () => {
    if (!from) return;
    from = null;
    drawingRegion = false;
    if (region && (region.x1 - region.x0 < 0.01 || region.y1 - region.y0 < 0.01)) region = null;
    render();
  });
  const showRegion = () => {
    mark.hidden = !region;
    if (region) mark.setAttribute('style', `left:${region.x0 * 100}%;top:${region.y0 * 100}%;width:${(region.x1 - region.x0) * 100}%;height:${(region.y1 - region.y0) * 100}%`);
  };

  const render = () => {
    if (app.ui.layout !== 'render') {
      if (r.running && !making) r.stop();
      return;
    }
    prompt.textContent = t('render.prompt');
    setChildren(
      tools,
      iconButton('play', t('render.live'), () => follow(true), { pressed: live && r.running, disabled: !!making }),
      iconButton('pause', t('render.stop'), () => { making = ''; follow(false); }, { disabled: !r.running && !live }),
      iconButton('camera', t('render.final'), () => void final(), { disabled: !!making }),
      h('span', { class: 'ov-gap' }),
      iconButton('lock', t('render.lock'), () => { locked = locked ? null : { ...app.state.view.camera }; watch(); render(); }, { pressed: !!locked }),
      iconButton('pin', t('render.pickFocus'), () => { picking = !picking; drawingRegion = false; render(); }, { pressed: picking, disabled: !r.picture }),
      iconButton('rectangle', t('render.region'), () => { if (region) region = null; else drawingRegion = !drawingRegion; picking = false; render(); }, { pressed: drawingRegion || !!region, disabled: !r.picture }),
      h('span', { class: 'ov-gap' }),
      iconButton('duplicate', t('render.copy'), () => void keepPreview(true), { disabled: !r.picture }),
      iconButton('save', t('render.savePreview'), () => void keepPreview(false), { disabled: !r.picture }),
      select([0.5, 0.75, 1].map((v) => ({ value: v, label: `${v * 100} %` })), scale, (v) => { scale = v; watch(); }),
    );
    frame.dataset.hand = picking || drawingRegion ? '1' : '';
    showRegion();
    paint();
  };
  r.onChange = () => {
    paint();
    if (!r.running) render();
  };

  // ---- the inspector --------------------------------------------------------------------------------
  const tab = { open: 'lights' as 'lights' | 'camera' | 'quality' | 'output' };
  const number = (label: string, name: keyof StudioData, o: { min: number; max: number; step?: number; digits?: number; unit?: string }) => field(label, numberField(studio()[name] as number, o, (v) => set({ [name]: v })));
  const flag = (label: string, name: keyof StudioData) => field(label, toggle(studio()[name] as boolean, (v) => set({ [name]: v }), label));
  const colorField = (value: string, label: string, onInput: (v: string) => void) => {
    const el = h('input', { class: 'color', type: 'color', value, 'aria-label': label, onchange: () => onInput(el.value) });
    return el;
  };

  /** What lights chosen together have in common, changed in all of them as one step. */
  const severalFields = (list: LightData[]): HTMLElement => {
    const all = (args: Record<string, unknown>) => {
      const gesture = app.gesture();
      for (const l of list) app.run('light.update', { light: l.id, ...args, gesture });
    };
    const first = list[0]!;
    return section(
      t('light.several', { count: list.length }),
      field(t('light.on'), toggle(list.every((l) => l.on), (on) => all({ on }), t('light.on'))),
      field(t('light.strength'), numberField(first.strength, { min: 0, max: 10_000, step: 0.1, digits: 2 }, (strength) => all({ strength }))),
      field(t('light.color'), colorField(first.color, t('light.color'), (color) => all({ color }))),
      field(t('light.shown'), toggle(list.every((l) => l.shown), (shown) => all({ shown }), t('light.shown'))),
      button(t('light.deleteThese', { count: list.length }), () => { app.run('light.delete', { lights: list.map((l) => l.id) }); several = new Set(); }, { icon: 'trash' }),
    );
  };

  const lightFields = (l: LightData): HTMLElement => {
    const up = (args: Record<string, unknown>) => app.run('light.update', { light: l.id, ...args });
    const n = (label: string, name: keyof LightData, o: { min: number; max: number; step?: number; digits?: number; unit?: string }) => field(label, numberField(l[name] as number, o, (v) => up({ [name]: v })));
    const mm = { min: -10_000, max: 10_000, unit: 'mm' };
    const placed = l.kind !== 'dome' && l.kind !== 'directional';
    const file = async (extension: string, name: string) => {
      const f = await app.host.openBinary([extension]).catch(() => null);
      if (f) up({ [name]: toBase64(f.bytes) });
    };
    return section(
      l.name,
      field(t('common.name'), textField(l.name, (name) => up({ name }))),
      field(t('light.on'), toggle(l.on, (on) => up({ on }), t('light.on'))),
      l.kind === 'ies' ? null : n(t('light.strength'), 'strength', { min: 0, max: 10_000, step: 0.1, digits: 2 }),
      field(t('light.color'), colorField(l.color, t('light.color'), (color) => up({ color }))),
      l.kind === 'rectangle' ? n(t('light.width'), 'width', { min: 1, max: 20_000, unit: 'mm' }) : null,
      l.kind === 'rectangle' ? n(t('light.height'), 'height', { min: 1, max: 20_000, unit: 'mm' }) : null,
      l.kind === 'sphere' ? n(t('light.radius'), 'radius', { min: 1, max: 5000, unit: 'mm' }) : null,
      l.kind === 'spot' ? n(t('light.cone'), 'cone', { min: 1, max: 170, unit: '°' }) : null,
      l.kind === 'spot' ? n(t('light.penumbra'), 'penumbra', { min: 0, max: 80, unit: '°' }) : null,
      l.kind === 'spot' ? n(t('light.soft'), 'soft', { min: 0, max: 2000, unit: 'mm' }) : null,
      l.kind === 'ies' ? field(t('light.lumens'), select([{ value: 'file', label: t('light.ownLumens') }, { value: 'custom', label: t('picture.custom') }], l.lumens === undefined ? 'file' : 'custom', (v) => up(v === 'file' ? { own_lumens: true } : { lumens: 1000 }))) : null,
      l.kind === 'ies' && l.lumens !== undefined ? n(t('light.lumens'), 'lumens', { min: 0, max: 1e7, unit: 'lm' }) : null,
      l.kind === 'ies' ? button(t('light.openIes'), () => void file('ies', 'profile'), { icon: 'open' }) : null,
      l.kind === 'dome' ? field(t('light.surroundings'), select([...DOMES.map((d) => ({ value: d as string, label: t(`dome.${d}`) })), ...(l.picture ? [{ value: 'picture', label: t('light.ownPicture') }] : [])], l.picture ? 'picture' : DOMES[l.surroundings]!, (v) => v !== 'picture' && up({ surroundings: v }))) : null,
      l.kind === 'dome' ? button(t('light.openHdr'), () => void file('hdr', 'picture'), { icon: 'open' }) : null,
      l.kind === 'dome' ? field(t('light.finite'), toggle(!!l.finite, (finite) => up({ finite }), t('light.finite'))) : null,
      l.kind === 'dome' && l.finite ? n(t('light.reach'), 'reach', { min: 1000, max: 1_000_000, unit: 'mm' }) : null,
      l.kind === 'dome' && l.finite ? n(t('light.projection'), 'projection', { min: 0, max: 100_000, unit: 'mm' }) : null,
      l.kind === 'dome' && l.finite ? field(t('light.blend'), slider(app, l.blend ?? 0.25, { min: 0, max: 1, step: 0.05, digits: 2 }, (blend, g) => up({ blend, gesture: g }))) : null,
      l.kind === 'sphere' ? null : n(l.kind === 'dome' ? t('light.angle') : t('light.turn'), 'turn', { min: -360, max: 360, unit: '°' }),
      l.kind === 'sphere' || l.kind === 'dome' ? null : n(t('light.tilt'), 'tilt', { min: -90, max: 90, unit: '°' }),
      placed ? n('X', 'x', mm) : null,
      placed ? n('Y', 'y', mm) : null,
      placed ? n('Z', 'z', mm) : null,
      l.kind === 'dome' ? null : field(t('light.shown'), toggle(l.shown, (shown) => up({ shown }), t('light.shown'))),
      l.kind === 'rectangle' || l.kind === 'sphere' ? field(t('light.seen'), toggle(l.seen, (seen) => up({ seen }), t('light.seen'))) : null,
      button(t('light.delete'), () => app.run('light.delete', { lights: [l.id] }), { icon: 'trash' }),
    );
  };

  const openFile = async (extension: string, command: string) => {
    const f = await app.host.openBinary([extension]).catch(() => null);
    if (f) app.run(command, { text: new TextDecoder().decode(f.bytes) });
  };
  const files = (save: string, extension: string, load: string) =>
    h('div', { class: 'row' }, button(t('render.openSettings'), () => void openFile(extension, load), { icon: 'open' }), button(t('render.saveSettings'), () => void saveText(app, save), { icon: 'save' }));

  const inspector = (): [HTMLElement[], string] => {
    const s = studio();
    const lights = app.state.garment.stage.lighting;
    const tabs = h('div', { class: 'tabs', role: 'tablist' }, (['lights', 'camera', 'quality', 'output'] as const).map((k) => h('button', { class: 'tab', type: 'button', role: 'tab', 'aria-selected': String(tab.open === k), onclick: () => { tab.open = k; app.setUi({}); } }, h('span', { class: 'tab-name' }, t(`renderTab.${k}`)))));
    const body: HTMLElement[] = [tabs];
    if (tab.open === 'lights') {
      const add = button(t('light.add'), () =>
        menu(
          add,
          LIGHT_KINDS.map((kind) => ({
            label: t(`light.${kind}`),
            run: () => {
              if (kind === 'ies') {
                void app.host.openBinary(['ies']).then((f) => {
                  const made = f && app.run<{ light: number }>('light.add', { kind, profile: toBase64(f.bytes) });
                  if (made) choose(made.light);
                });
                return;
              }
              const made = app.run<{ light: number }>('light.add', { kind });
              if (made) choose(made.light);
            },
          })),
        ), { icon: 'plus' });
      const here = lights.find((l) => l.id === chosen);
      body.push(
        section(
          t('render.lighting'),
          field(t('render.preset'), select([{ value: '', label: '—' }, ...LIGHTINGS.map((l) => ({ value: l as string, label: t(`lighting.${l}`) }))], '', (preset) => preset && app.run('light.preset', { preset }))),
          h('div', { class: 'light-list' }, lights.map((l) => h('div', { class: `list-row${l.id === chosen || several.has(l.id) ? ' selected' : ''}`, role: 'button', tabindex: 0, onclick: (e: MouseEvent) => {
            // Ctrl or Shift adds a light to those chosen, or takes it away.
            if (e.ctrlKey || e.metaKey || e.shiftKey) {
              if (several.size === 0 && chosen) several.add(chosen);
              if (!several.delete(l.id)) several.add(l.id);
              app.setUi({});
            } else {
              several = new Set();
              choose(l.id);
            }
          } }, h('span', { class: 'swatch', style: `background:${l.color}` }), h('span', { class: 'row-name' }, l.name), iconButton(l.on ? 'eye' : 'eyeOff', t('light.on'), (e) => { e.stopPropagation(); app.run('light.update', { light: l.id, on: !l.on }); }, { pressed: l.on })))),
          h('div', { class: 'row' }, add, button(t('light.showAll'), () => app.run('light.show-all'), { icon: 'eye' }), button(t('light.chooseAll'), () => { several = new Set(lights.map((l) => l.id)); app.setUi({}); }, { icon: 'check' })),
          files('light.save', 'llights', 'light.load'),
        ),
        several.size > 1 ? severalFields(lights.filter((l) => several.has(l.id))) : here ? lightFields(here) : h('p', { class: 'muted render-note' }, t('light.pick')),
        section(t('render.floor'), flag(t('render.shadow'), 'shadow'), field(t('render.shadowStrength'), slider(app, s.shadow_strength, { min: 0, max: 1, step: 0.05, digits: 2 }, (shadow_strength, g) => set({ shadow_strength }, g)))),
      );
    } else if (tab.open === 'camera') {
      const c = app.state.view.camera;
      // Standing, the camera turns where it is: what it looks at moves round it instead.
      const standing = s.orientation === 'standing';
      const turnAt = (yaw: number, pitch: number) => {
        const r = (a: number) => (a * Math.PI) / 180;
        const dir = (y: number, p: number) => [Math.sin(r(y)) * Math.cos(r(p)), Math.sin(r(p)), Math.cos(r(y)) * Math.cos(r(p))];
        const [d0, d1] = [dir(c.yaw, c.pitch), dir(yaw, pitch)];
        const eye = [c.x + d0[0]! * c.distance, c.y + d0[1]! * c.distance, c.z + d0[2]! * c.distance];
        app.run('view.camera', { x: eye[0]! - d1[0]! * c.distance, y: eye[1]! - d1[1]! * c.distance, z: eye[2]! - d1[2]! * c.distance, yaw, pitch });
      };
      const cam = (label: string, name: keyof CameraData, o: { min: number; max: number; digits?: number; unit?: string }) =>
        field(label, numberField(c[name] as number, o, (v) => (standing && (name === 'yaw' || name === 'pitch') ? turnAt(name === 'yaw' ? v : c.yaw, name === 'pitch' ? v : c.pitch) : app.run('view.camera', { [name]: v }))));
      body.push(
        section(t('camera.lens'), field(t('camera.lens'), select([{ value: 'default', label: t('camera.default') }, { value: 'panorama', label: t('camera.panorama') }], s.panorama ? 'panorama' : 'default', (v) => set({ panorama: v === 'panorama' }))), cam(t('camera.fov'), 'fov', { min: 5, max: 100, digits: 1, unit: '°' })),
        section(t('camera.orientation'), field(t('camera.turns'), select((['orbit', 'standing'] as const).map((value) => ({ value, label: t(`turnsAs.${value}`) })), s.orientation, (orientation) => set({ orientation }))), cam(t('camera.horizontal'), 'yaw', { min: -360, max: 720, digits: 1, unit: '°' }), cam(t('camera.vertical'), 'pitch', { min: -90, max: 90, digits: 1, unit: '°' }), cam(t('camera.distance'), 'distance', { min: 50, max: 50_000, unit: 'mm' })),
        section(t('camera.limits'), number(t('camera.near'), 'near', { min: 0.1, max: 100_000, digits: 1, unit: 'mm' }), number(t('camera.far'), 'far', { min: 1, max: 1e7, unit: 'mm' })),
        section(t('camera.exposure'), number('ISO', 'iso', { min: 1, max: 100_000 }), number(t('camera.shutter'), 'shutter', { min: 0.01, max: 100_000, digits: 1 }), number(t('camera.aperture'), 'f_number', { min: 0.5, max: 64, step: 0.1, digits: 1 })),
        section(t('camera.depth'), flag(t('camera.blur'), 'blur'), number(t('camera.focus'), 'focus', { min: 10, max: 100_000, unit: 'mm' }), h('p', { class: 'muted' }, t('camera.focusHint')), ...app.state.view.views.map((v) => field(v.name, numberField(v.focus ?? 0, { min: 0, max: 100_000, unit: 'mm' }, (focus) => app.run('view.set-focus', focus >= 10 ? { view: v.id, focus } : { view: v.id }))))),
        section(t('camera.stretch'), number(t('camera.stretchX'), 'stretch_x', { min: 0.1, max: 10, step: 0.05, digits: 2 }), number(t('camera.stretchY'), 'stretch_y', { min: 0.1, max: 10, step: 0.05, digits: 2 })),
      );
    } else if (tab.open === 'quality') {
      const levels = (['low', 'medium', 'high', 'very-high'] as const).map((value) => ({ value, label: t(`quality.${value}`) }));
      body.push(
        section(t('render.guide'), ...(['guide1', 'guide2', 'guide3', 'guide4'] as const).map((k) => h('p', { class: 'muted' }, t(`render.${k}`)))),
        section(t('render.finish'), number(t('render.noise'), 'noise', { min: 0.001, max: 0.1, step: 0.005, digits: 3 }), number(t('render.minutes'), 'minutes', { min: 0.05, max: 1440, step: 0.5, digits: 2, unit: 'min' })),
        section(
          t('render.quality'),
          field(t('render.lightQuality'), select(levels, s.light_quality, (light_quality) => set({ light_quality }))),
          field(t('render.materialQuality'), select(levels, s.material_quality, (material_quality) => set({ material_quality }))),
          field(t('render.cap'), select((['none', 'low', 'medium', 'high', 'custom'] as const).map((value) => ({ value, label: t(`cap.${value}`) })), s.cap, (cap) => set({ cap }))),
          s.cap === 'custom' ? number(t('render.capValue'), 'cap_value', { min: 0.1, max: 10_000, digits: 1 }) : null,
          field(t('render.clean'), slider(app, s.clean, { min: 0, max: 1, step: 0.05, digits: 2 }, (clean, g) => set({ clean }, g))),
          number(t('render.smooth'), 'smooth', { min: 0, max: 3 }),
          flag(t('render.sectionLight'), 'section_light'),
        ),
        section(
          t('render.color'),
          field(t('render.curve'), select((['natural', 'hsv-exponential', 'reinhard'] as const).map((value) => ({ value, label: t(`curve.${value}`) })), s.curve, (curve) => set({ curve }))),
          s.curve === 'reinhard' ? field(t('render.burn'), slider(app, s.burn, { min: 0, max: 1, step: 0.05, digits: 2 }, (burn, g) => set({ burn }, g))) : null,
          field(t('render.exposure'), slider(app, s.exposure, { min: -4, max: 4, step: 0.1, digits: 1 }, (exposure, g) => set({ exposure }, g))),
          field(t('render.contrast'), slider(app, s.contrast, { min: -1, max: 1, step: 0.05, digits: 2 }, (contrast, g) => set({ contrast }, g))),
        ),
        files('render.save-settings', 'lrender', 'render.load-settings'),
      );
    } else {
      const put = (patch: Partial<Output>) => { Object.assign(out, patch); app.setUi({}); };
      const at = SIZES.findIndex((z) => Math.min(z.width, z.height) === Math.min(s.width, s.height) && Math.max(z.width, z.height) === Math.max(s.width, s.height));
      const wide = s.width > s.height;
      const ratio = s.width / s.height;
      const turning = out.what === 'turntable' || out.what === 'video';
      body.push(
        section(
          t('render.what'),
          field(t('render.what'), select((['image', 'turntable', 'video', 'animation'] as const).map((value) => ({ value, label: t(`makes.${value}`) })), out.what, (what) => put({ what }))),
          out.what === 'image' ? field(t('render.viewpoint'), select((['current', 'saved'] as const).map((value) => ({ value, label: t(`viewpoint.${value}`) })), out.views, (views) => put({ views }))) : null,
          field(t('render.ways'), select((['worn', 'all', 'chosen'] as const).map((value) => ({ value, label: t(`ways.${value}`) })), out.ways, (ways) => put({ ways }))),
          out.ways === 'chosen' ? picks((production(app).colorways ?? []).map((c) => ({ key: c.id, name: c.name })), out.chosenWays) : null,
          gradedSizes(app).length > 0 ? field(t('render.sizes'), select((['worn', 'all', 'chosen'] as const).map((value) => ({ value, label: t(`sizesOf.${value}`) })), out.sizes, (sizes) => put({ sizes }))) : null,
          out.sizes === 'chosen' ? picks(gradedSizes(app).map((g) => ({ key: g.key, name: g.name })), out.chosenSizes) : null,
          out.what === 'image' ? field(t('render.sheetWays'), toggle(out.sheetWays, (sheetWays) => put({ sheetWays }), t('render.sheetWays'))) : null,
          out.what === 'image' ? field(t('render.sheetViews'), toggle(out.sheetViews, (sheetViews) => put({ sheetViews }), t('render.sheetViews'))) : null,
          turning ? field(t('picture.count'), numberField(out.count, { min: 2, max: 720 }, (count) => put({ count: Math.round(count) }))) : null,
          out.what === 'video' ? field(t('render.seconds'), numberField(out.seconds, { min: 0.5, max: 120, step: 0.5, digits: 1, unit: 's' }, (seconds) => put({ seconds }))) : null,
          turning ? field(t('picture.direction'), select((['counterclockwise', 'clockwise'] as const).map((value) => ({ value, label: t(`turns.${value}`) })), out.direction, (direction) => put({ direction }))) : null,
          out.what === 'animation' ? field(t('render.stretchOf'), select((['play', 'all'] as const).map((value) => ({ value, label: t(`stretch.${value}`) })), out.region, (v) => put({ region: v }))) : null,
          out.what === 'animation' ? field(t('render.fps'), numberField(out.fps, { min: 1, max: 120 }, (fps) => put({ fps }))) : null,
          out.what === 'video' || out.what === 'animation' ? field(t('render.film'), select((['avi', 'apng', 'gif', 'zip'] as const).map((value) => ({ value, label: t(`film.${value}`) })), out.film, (film) => put({ film }))) : null,
        ),
        section(
          t('render.size'),
          field(t('picture.preset'), select([...SIZES.map((z, i) => ({ value: i, label: z.name })), { value: -1, label: t('picture.custom') }], at, (i) => { const z = SIZES[i]; if (z) set({ width: wide ? z.height : z.width, height: wide ? z.width : z.height, ppi: z.ppi }); })),
          field(t('picture.orientation'), select((['portrait', 'landscape'] as const).map((value) => ({ value, label: t(`orientation.${value}`) })), wide ? 'landscape' : 'portrait', (o) => { if ((o === 'landscape') !== wide) set({ width: s.height, height: s.width }); })),
          field(t('picture.width'), numberField(s.width, { min: 16, max: 8192, unit: 'px' }, (width) => set(keepRatio ? { width, height: Math.min(8192, Math.max(16, Math.round(width / ratio))) } : { width }))),
          field(t('picture.height'), numberField(s.height, { min: 16, max: 8192, unit: 'px' }, (height) => set(keepRatio ? { height, width: Math.min(8192, Math.max(16, Math.round(height * ratio))) } : { height }))),
          field(t('picture.ratio'), toggle(keepRatio, (v) => { keepRatio = v; app.setUi({}); }, t('picture.ratio'))),
          number(t('picture.ppi'), 'ppi', { min: 0, max: 2400 }),
        ),
        section(
          t('picture.background'),
          flag(t('render.clear'), 'clear'),
          s.clear ? null : field(t('render.backdrop'), h('div', { class: 'row' }, button(out.backdrop ? out.backdrop.name : t('render.openBackdrop'), () => void openBackdrop(), { icon: 'open' }), out.backdrop ? iconButton('close', t('render.noBackdrop'), () => { if (out.backdrop) URL.revokeObjectURL(out.backdrop.url); put({ backdrop: null }); key = ''; watch(); }) : null)),
          s.clear || out.backdrop ? null : field(t('render.top'), colorField(s.top, t('render.top'), (top) => set({ top }))),
          s.clear || out.backdrop ? null : field(t('render.bottom'), colorField(s.bottom, t('render.bottom'), (bottom) => set({ bottom }))),
        ),
        section(
          t('render.files'),
          field(t('render.format'), select([{ value: 'png' as const, label: 'PNG' }, ...(s.clear ? [] : [{ value: 'jpg' as const, label: 'JPG' }])], s.clear ? 'png' : out.format, (format) => put({ format }))),
          field(t('render.name'), select((['garment', 'own'] as const).map((value) => ({ value, label: t(`nameOf.${value}`) })), out.name, (name) => put({ name }))),
          out.name === 'own' ? field(t('common.name'), textField(out.own, (own) => put({ own }))) : null,
          button(t('render.final'), () => void final(), { primary: true, icon: 'camera', disabled: !!making }),
        ),
      );
      if (s.clear) out.format = 'png';
    }
    return [body, t('layout.render')];
  };
  let keepRatio = true;
  /** Boxes to tick the ones that are rendered. */
  const picks = <K,>(items: { key: K; name: string }[], chosen: Set<K>): HTMLElement =>
    h('div', { class: 'render-picks' }, items.map((item) => h('label', { class: 'row' }, h('input', { type: 'checkbox', checked: chosen.has(item.key), onchange: (e: Event) => { if ((e.target as HTMLInputElement).checked) chosen.add(item.key); else chosen.delete(item.key); } }), item.name)));
  const choose = (light: number) => {
    chosen = light;
    if (light) tab.open = 'lights';
    app.setUi({});
  };

  app.subscribe((change) => {
    if (change === 'frame') return;
    render();
    watch();
  });
  new ResizeObserver(() => watch()).observe(view);
  return { view, inspector, rendering: r, light: () => chosen, choose };
}
