// The garment in every graded size at once: draped on its mannequin in the fitting room, or as its pieces on
// the table. The sizes are the grading's own; each is draped by a helper with an engine of its own, so the
// garment being worked on is left as it is.

import type { App } from '../app';
import { button, iconButton, numberField, select } from '../controls';
import { h, setChildren } from '../dom';
import type { Drawing } from '../dress';
import { Engine, type Mesh } from '../engine';
import { safeFileName } from '../host';
import { artwork, sizeOf, styleOf } from '../artwork';
import { nest, pomTable, production } from '../production';
import { engineModule, Helper } from '../rendering';
import type { CameraData, PictureFile } from '../seeing';
import { t } from '../strings';
import { View3d } from '../view3d';
import { zip } from '../zip';
import { menu } from './chrome';
import { modal } from './palette';

/** One size of the review: what is worn for it, and its name. */
export interface Graded {
  key: string;
  name: string;
  wear: Record<string, unknown>;
  /** A drape of the size is kept, and it is of the garment as it is now. */
  kept?: boolean;
  current?: boolean;
}

type Layout = 'wrap' | 'horizontal' | 'vertical' | 'panoramic';
type Style = 'fabric' | 'plain' | 'pieces' | 'outline';

/** Every size the garment is graded in, as the engine lists them for a review (`review.sizes`). */
export function gradedSizes(app: App): Graded[] {
  return app.engine.execute<{ sizes: Graded[] }>('review.sizes').sizes;
}

/**
 * The project file of the garment draped in each of these sizes, made by helpers side by side. `done` hears
 * of each one as it comes; the promise ends with all of them.
 */
export async function drapeSizes(app: App, sizes: Graded[], done: (size: Graded, text: string) => void, stopped: () => boolean): Promise<void> {
  const module = await engineModule();
  const text = app.engine.execute<{ text: string }>('project.save').text;
  const view = app.engine.execute<{ text: string }>('view.settings').text;
  const count = Math.max(1, Math.min(sizes.length, (navigator.hardwareConcurrency || 2) - 1, 6));
  const helpers = Array.from({ length: count }, () => new Helper());
  const queue = [...sizes];
  try {
    await Promise.all(
      helpers.map(async (helper) => {
        await helper.ask({ type: 'engine', module });
        for (let size = queue.shift(); size && !stopped(); size = queue.shift()) {
          await helper.ask({ type: 'garment', text, view, commands: [['grade.wear', size.wear], ['sim.drape', {}]] });
          done(size, await helper.ask<string>({ type: 'text' }));
        }
      }),
    );
  } finally {
    helpers.forEach((helper) => helper.end());
  }
}

interface Pane {
  size: Graded;
  root: HTMLElement;
  canvas: HTMLCanvasElement;
  /** The pieces on the table: a canvas of its own, the other one draws with WebGL. */
  table: HTMLCanvasElement;
  engine: Engine | null;
  view: View3d | null;
  /** Its drape: being made, made now, kept, or kept of the garment as it was. */
  state: 'draping' | 'fresh' | 'kept' | 'stale';
  caption: HTMLElement;
}

/** Puts meshes side by side in one: each moved along x and turned about its own upright. */
function joined(meshes: (Mesh | null)[], step: number, turn: number): Mesh | null {
  const there = meshes.filter((m): m is Mesh => !!m);
  if (there.length === 0) return null;
  const points = there.reduce((n, m) => n + m.positions.length, 0);
  const triangles = there.reduce((n, m) => n + m.triangles.length, 0);
  const out: Mesh = { version: Date.now() % 1e9, positions: new Float32Array(points), normals: new Float32Array(points), triangles: new Uint32Array(triangles), runs: [] };
  const flat = there.every((m) => m.flat) ? new Float32Array(points / 1.5) : undefined;
  const colors = there.every((m) => m.colors && m.colors.length > 0) ? new Float32Array(there.reduce((n, m) => n + m.colors!.length, 0)) : undefined;
  const [c, s] = [Math.cos((turn * Math.PI) / 180), Math.sin((turn * Math.PI) / 180)];
  let [p, k, f, col, tri] = [0, 0, 0, 0, 0];
  meshes.forEach((m, i) => {
    if (!m) return;
    const dx = (i - (meshes.length - 1) / 2) * step;
    for (let j = 0; j < m.positions.length; j += 3) {
      const [x, y, z] = [m.positions[j]!, m.positions[j + 1]!, m.positions[j + 2]!];
      const [nx, ny, nz] = [m.normals[j]!, m.normals[j + 1]!, m.normals[j + 2]!];
      out.positions.set([x * c + z * s + dx, y, -x * s + z * c], p + j);
      out.normals.set([nx * c + nz * s, ny, -nx * s + nz * c], p + j);
    }
    for (let j = 0; j < m.triangles.length; j++) out.triangles[k + j] = m.triangles[j]! + p / 3;
    for (const r of m.runs ?? []) out.runs!.push({ ...r, firstTriangle: r.firstTriangle + tri });
    if (flat && m.flat) flat.set(m.flat, f);
    if (colors && m.colors) colors.set(m.colors, col);
    p += m.positions.length;
    k += m.triangles.length;
    tri += m.triangles.length / 3;
    f += m.flat?.length ?? 0;
    col += m.colors?.length ?? 0;
  });
  if (flat) out.flat = flat;
  if (colors) out.colors = colors;
  return out;
}

export function openSizeReview(app: App): void {
  const sizes = gradedSizes(app);
  if (sizes.length === 0) return app.say(t('sizeReview.none'), true);
  let what: 'room' | 'table' = 'room';
  let layout: Layout = 'wrap';
  let [width, height] = [0, 0];
  let apart = false;
  let pressure = false;
  let style: Style = 'fabric';
  const info = { names: true, grain: true, lengths: false, notes: false, measures: false, graphics: false };
  let distance = 900;
  let turn = 0;
  let hidden = new Set<string>();
  let closed = false;
  let camera: CameraData = { ...app.state.view.camera };
  /** Where the table panes look: the middle, and millimetres a pixel. */
  let table: { x: number; y: number; k: number } | null = null;
  const tables = new Map<string, { x: number; y: number; k: number }>();
  const texts = new Map<string, string>();
  const panes = new Map<string, Pane>();
  let wide: { root: HTMLElement; view: View3d | null; canvas: HTMLCanvasElement } | null = null;

  const grid = h('div', { class: 'sizes-grid' });
  const bar = h('div', { class: 'bench-row sizes-bar' });
  const status = h('span', { class: 'muted' });
  const close = () => {
    closed = true;
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
    win.remove();
  };
  const win = modal('sizes-window', t('sizeReview.title'), close, h('div', { class: 'row' }, h('h2', { class: 'window-title' }, t('sizeReview.title')), status, h('span', { class: 'spacer' }), iconButton('close', t('common.cancel'), close)), bar, grid);
  const css = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

  // ---- the panes ---------------------------------------------------------------------------------------
  const paneOf = (size: Graded): Pane => {
    let pane = panes.get(size.key);
    if (pane) return pane;
    const canvas = h('canvas', { class: 'view-canvas sizes-room', 'aria-label': size.name });
    const tableCanvas = h('canvas', { class: 'view-canvas sizes-table', 'aria-label': size.name });
    const caption = h('figcaption', { class: 'sizes-caption' });
    const root = h('figure', { class: 'sizes-pane', 'data-size': size.key }, h('div', { class: 'sizes-picture' }, canvas, tableCanvas), caption);
    root.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      e.stopPropagation();
      menu(root, [
        { label: t('sizeReview.hide'), run: () => { hidden.add(size.key); show(); } },
        { label: t('sizeReview.showAll'), disabled: hidden.size === 0, run: () => { hidden = new Set(); show(); } },
      ]);
    });
    pane = { size, root, canvas, table: tableCanvas, engine: null, view: null, state: 'draping', caption };
    describe(pane);
    panes.set(size.key, pane);
    tableNavigation(pane);
    return pane;
  };

  /** What a pane says of its drape, with what can be done about it. */
  const describe = (pane: Pane) => {
    const key = pane.size.key;
    const fail = (e: unknown) => app.say(e instanceof Error ? e.message : String(e), true);
    setChildren(
      pane.caption,
      h('span', { class: 'sizes-name' }, pane.size.name),
      pane.state === 'kept' || pane.state === 'stale' ? h('span', { class: 'sizes-chip' }, t(pane.state === 'kept' ? 'sizeReview.kept' : 'sizeReview.stale')) : null,
      h('span', { class: 'spacer' }),
      pane.state === 'fresh'
        ? iconButton('save', t('sizeReview.keep'), () => {
            if (app.run('review.keep-size', { size: key, text: texts.get(key) })) pane.state = 'kept';
            describe(pane);
          }, { size: 14 })
        : null,
      pane.state === 'kept'
        ? iconButton('trash', t('sizeReview.forget'), () => {
            if (app.run('review.forget-size', { size: key })) pane.state = 'fresh';
            describe(pane);
          }, { size: 14 })
        : null,
      pane.state === 'stale'
        ? iconButton('reset', t('sizeReview.again'), () => {
            pane.state = 'draping';
            describe(pane);
            void drapeSizes(app, [pane.size], (size, text) => void arrive(size, text, 'fresh').catch(fail), () => closed).catch(fail);
          }, { size: 14 })
        : null,
    );
    pane.root.dataset.waiting = pane.state === 'draping' && what === 'room' ? '1' : '';
  };

  /** A garment draped in a size comes in: an engine of its own and a view of it. */
  const arrive = async (size: Graded, text: string, state: Pane['state']) => {
    texts.set(size.key, text);
    const pane = paneOf(size);
    const engine = await Engine.fromModule(await engineModule());
    engine.execute('project.load', { text });
    engine.execute('view.load-settings', { text: app.engine.execute<{ text: string }>('view.settings').text });
    pane.engine = engine;
    pane.state = state;
    describe(pane);
    // Draped again, the same view shows the new drape.
    if (pane.view) {
      dress(pane);
      show();
      return;
    }
    try {
      const view = new View3d(pane.canvas);
      view.cameraData = camera;
      view.onDraw = () => {
        if (apart || !pane.canvas.matches(':hover')) return;
        const c = view.cameraData;
        if (JSON.stringify(c) === JSON.stringify(camera)) return;
        camera = { ...c };
        for (const p of panes.values()) if (p.view && p !== pane) p.view.cameraData = camera;
      };
      pane.view = view;
      dress(pane);
    } catch {
      pane.view = null;
    }
    status.textContent = t('sizeReview.draped', { done: texts.size, total: sizes.length });
    show();
  };

  const dress = (pane: Pane) => {
    const { engine, view } = pane;
    if (!engine || !view) return;
    engine.execute('view.map', { map: pressure ? 'pressure' : 'none' });
    const state = engine.state();
    view.background = [0.5, 0.5, 0.5];
    view.setLook(state.view);
    view.setBody(engine.body(), state.garment.avatar.visible);
    view.setCloth(state.garment.patterns.length > 0 ? engine.cloth(true) : null, engine.execute<Drawing>('fabric.drawing'));
    const trims = engine.trims(true);
    view.setTrims(trims.mesh, trims.ranges);
    const props = engine.props();
    view.setProps(props.mesh, props.ranges);
    view.requestDraw();
  };

  /** All the sizes in one fitting room, side by side. */
  const panorama = () => {
    if (!wide) {
      const canvas = h('canvas', { class: 'view-canvas', 'aria-label': t('sizeReview.panoramic') });
      const root = h('figure', { class: 'sizes-pane sizes-wide' }, h('div', { class: 'sizes-picture' }, canvas), h('figcaption', null, t('sizeReview.panoramic')));
      let view: View3d | null = null;
      try {
        view = new View3d(canvas);
        view.background = [0.5, 0.5, 0.5];
      } catch {
        view = null;
      }
      wide = { root, view, canvas };
    }
    const shown = sizes.filter((s) => !hidden.has(s.key)).map((s) => panes.get(s.key)).filter((p): p is Pane => !!p?.engine);
    const v = wide.view;
    if (v && shown.length > 0) {
      const first = shown[0]!.engine!;
      for (const p of shown) p.engine!.execute('view.map', { map: pressure ? 'pressure' : 'none' });
      v.setLook(first.state().view);
      v.setBody(joined(shown.map((p) => p.engine!.body()), distance, turn) ?? first.body(), first.state().garment.avatar.visible);
      v.setCloth(joined(shown.map((p) => p.engine!.cloth(true)), distance, turn), first.execute<Drawing>('fabric.drawing'));
      v.setTrims(null, []);
      v.setProps(null, []);
      v.cameraData = { ...camera, distance: Math.max(camera.distance, distance * shown.length * 1.6) };
      v.requestDraw();
    }
    return wide.root;
  };

  // ---- the pieces on the table ---------------------------------------------------------------------------
  const outlines = (size: Graded) => {
    const ids = idsOf(size);
    const graded = nest(app).pieces;
    return app.state.garment.patterns.map((p) => {
      const g = graded.find((x) => x.pattern === p.id);
      const own = g?.sizes.find((s) => ids.includes(s.size)) ?? g?.sizes.find((s) => s.base);
      const a = (p.rotation * Math.PI) / 180;
      const place = (x: number, y: number): [number, number] => [p.position[0] + x * Math.cos(a) - y * Math.sin(a), p.position[1] + x * Math.sin(a) + y * Math.cos(a)];
      let points: [number, number][];
      let corners: [number, number][] = [];
      let lengths: number[] = [];
      if (own) {
        points = [];
        // In the piece's own coordinates, as the table draws its nested sizes.
        for (let i = 0; i + 1 < own.outline.length; i += 2) points.push(place(own.outline[i]!, own.outline[i + 1]!));
        for (let i = 0; i + 1 < own.corners.length; i += 2) corners.push(place(own.corners[i]!, own.corners[i + 1]!));
        lengths = own.lengths;
      } else {
        const flat = app.state.shapes.find((s) => s.pattern === p.id)?.edges ?? [];
        points = [];
        for (const e of flat) for (let i = 0; i + 1 < e.length; i += 2) points.push(place(e[i]!, e[i + 1]!));
        corners = p.points.map((q) => place(q.p[0], q.p[1]));
        lengths = flat.map((e) => {
          let l = 0;
          for (let i = 2; i + 1 < e.length; i += 2) l += Math.hypot(e[i]! - e[i - 2]!, e[i + 1]! - e[i - 1]!);
          return l;
        });
      }
      return { p, points, corners, lengths, place };
    });
  };

  /** The sizes of the grading a size of the review is made of. */
  const idsOf = (size: Graded): number[] => (size.wear.sizes as number[] | undefined) ?? (production(app).pairs?.find((x) => `pair:${x.id}` === size.key)?.sizes.map((s) => s[1]) ?? []);
  const drawTable = (pane: Pane, transparent = false) => {
    const canvas = pane.table;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    [canvas.width, canvas.height] = [Math.max(1, Math.round(canvas.clientWidth * ratio)), Math.max(1, Math.round(canvas.clientHeight * ratio))];
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const [paper, ink] = [css('--viewport-bg'), css('--ink-0')];
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    if (!transparent) {
      ctx.fillStyle = paper;
      ctx.fillRect(0, 0, canvas.width, canvas.height);
    }
    const pieces = outlines(pane.size);
    const ids = idsOf(pane.size);
    const write = (text: string, x: number, y: number) => {
      ctx.lineWidth = 3 * ratio;
      ctx.strokeStyle = paper;
      ctx.strokeText(text, x, y);
      ctx.fillStyle = ink;
      ctx.fillText(text, x, y);
    };
    const all = pieces.flatMap((o) => o.points);
    if (all.length === 0) return;
    const [x0, x1, y0, y1] = [Math.min(...all.map((v) => v[0])), Math.max(...all.map((v) => v[0])), Math.min(...all.map((v) => v[1])), Math.max(...all.map((v) => v[1]))];
    const fit = { x: (x0 + x1) / 2, y: (y0 + y1) / 2, k: Math.max((x1 - x0 + 60) / canvas.width, (y1 - y0 + 60) / canvas.height) };
    const look = (apart ? tables.get(pane.size.key) : table) ?? fit;
    const at = (v: [number, number]): [number, number] => [canvas.width / 2 + (v[0] - look.x) / look.k, canvas.height / 2 - (v[1] - look.y) / look.k];
    ctx.font = `${11 * ratio}px system-ui, sans-serif`;
    ctx.textAlign = 'center';
    pieces.forEach(({ p, points, corners, lengths, place }, i) => {
      ctx.beginPath();
      points.forEach((v) => ctx.lineTo(...at(v)));
      ctx.closePath();
      if (style !== 'outline') {
        const fabric = app.state.garment.fabrics.find((f) => f.id === p.fabric)?.color ?? '#cccccc';
        ctx.fillStyle = style === 'plain' ? '#bdbdbd' : style === 'pieces' ? `hsl(${(i * 137) % 360} 45% 62%)` : fabric;
        ctx.fill();
      }
      ctx.strokeStyle = ink;
      ctx.lineWidth = ratio;
      ctx.stroke();
      const middle = at([points.reduce((s, v) => s + v[0], 0) / points.length, points.reduce((s, v) => s + v[1], 0) / points.length]);
      const label = (text: string, x: number, y: number) => {
        ctx.lineWidth = 3 * ratio;
        ctx.strokeStyle = paper;
        ctx.strokeText(text, x, y);
        ctx.fillStyle = ink;
        ctx.fillText(text, x, y);
      };
      if (info.grain) {
        const g = (((p.cutting?.grain ?? 0) + p.rotation + 90) * Math.PI) / 180;
        const shown = points.map(at);
        const r = 0.35 * (Math.max(...shown.map((v) => v[1])) - Math.min(...shown.map((v) => v[1])));
        const [dx, dy] = [Math.cos(g) * r, -Math.sin(g) * r];
        ctx.beginPath();
        ctx.moveTo(middle[0] - dx, middle[1] - dy);
        ctx.lineTo(middle[0] + dx, middle[1] + dy);
        ctx.strokeStyle = ink;
        ctx.lineWidth = ratio;
        ctx.stroke();
      }
      if (info.names) label(p.name, middle[0], middle[1]);
      if (info.lengths) {
        corners.forEach((c, j) => {
          const d = corners[(j + 1) % corners.length]!;
          const l = lengths[j];
          if (l === undefined) return;
          const m = at([(c[0] + d[0]) / 2, (c[1] + d[1]) / 2]);
          label((l / 10).toFixed(1), m[0], m[1]);
        });
      }
      if (info.notes) for (const n of p.cutting?.notes ?? []) label(n.text.split('\n')[0]!.slice(0, 40), ...at(place(n.at[0], n.at[1])));
      // Graphics: their frame, and how large they are in this size.
      if (info.graphics) {
        for (const g of (artwork(app).graphics ?? []).filter((x) => x.pattern === p.id)) {
          const style = g.perSize.find((x) => ids.includes(x[0]))?.[1] ?? g.style;
          const [w, gh] = sizeOf(styleOf(app, style)?.material);
          const a = (g.angle * Math.PI) / 180;
          const corner = (u: number, v: number) => at(place(g.at[0] + (u * w * Math.cos(a) - v * gh * Math.sin(a)) / 2, g.at[1] + (u * w * Math.sin(a) + v * gh * Math.cos(a)) / 2));
          ctx.beginPath();
          [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)].forEach((c) => ctx.lineTo(...c));
          ctx.closePath();
          ctx.setLineDash([4 * ratio, 3 * ratio]);
          ctx.strokeStyle = ink;
          ctx.lineWidth = ratio;
          ctx.stroke();
          ctx.setLineDash([]);
          const under = corner(0, -1);
          label(`${(w / 10).toFixed(1)} × ${(gh / 10).toFixed(1)}`, under[0], under[1] + 12 * ratio);
        }
      }
    });
    // Points of measure: their tape on the pieces, and what they read in this size.
    if (info.measures) {
      const table = pomTable(app);
      const column = table.columns.findIndex((c) => ids.includes(c.size));
      for (const row of table.rows) {
        let end: [number, number] | null = null;
        for (const l of row.lines) {
          const piece = pieces.find((x) => x.p.id === l.pattern);
          if (!piece) continue;
          const line: [number, number][] = [];
          for (let i = 0; i + 1 < l.line.length; i += 2) line.push(at(piece.place(l.line[i]!, l.line[i + 1]!)));
          ctx.beginPath();
          line.forEach((q) => ctx.lineTo(...q));
          ctx.setLineDash([8 * ratio, 3 * ratio]);
          ctx.strokeStyle = ink;
          ctx.lineWidth = 1.5 * ratio;
          ctx.stroke();
          ctx.setLineDash([]);
          end = line.at(-1) ?? end;
        }
        const value = row.values[column >= 0 ? column : 0];
        if (end && value !== null && value !== undefined) write((value / 10).toFixed(1), end[0], end[1] - 6 * ratio);
      }
    }
  };

  /** The wheel zooms where the pointer is, and a drag moves the table: every pane or only this one. */
  const tableNavigation = (pane: Pane) => {
    const current = () => (apart ? tables.get(pane.size.key) : table);
    const keep = (v: { x: number; y: number; k: number }) => {
      if (apart) tables.set(pane.size.key, v);
      else table = v;
      draw();
    };
    const fitted = () => {
      // The look of a pane before it was moved: as drawn last.
      const pieces = outlines(pane.size).flatMap((o) => o.points);
      const [x0, x1, y0, y1] = [Math.min(...pieces.map((v) => v[0])), Math.max(...pieces.map((v) => v[0])), Math.min(...pieces.map((v) => v[1])), Math.max(...pieces.map((v) => v[1]))];
      const c = pane.table;
      return { x: (x0 + x1) / 2, y: (y0 + y1) / 2, k: Math.max((x1 - x0 + 60) / c.width, (y1 - y0 + 60) / c.height) };
    };
    pane.table.addEventListener('wheel', (e) => {
      if (what !== 'table') return;
      e.preventDefault();
      const v = current() ?? fitted();
      const r = pane.table.getBoundingClientRect();
      const ratio = pane.table.width / Math.max(r.width, 1);
      const [px, py] = [(e.clientX - r.left) * ratio - pane.table.width / 2, (e.clientY - r.top) * ratio - pane.table.height / 2];
      const k = v.k * Math.exp(e.deltaY * 0.0015);
      keep({ x: v.x + px * (v.k - k), y: v.y - py * (v.k - k), k });
    }, { passive: false });
    pane.table.addEventListener('pointerdown', (e) => {
      if (what !== 'table' || e.button !== 0) return;
      const v = current() ?? fitted();
      const ratio = pane.table.width / Math.max(pane.table.getBoundingClientRect().width, 1);
      const [sx, sy] = [e.clientX, e.clientY];
      const move = (ev: PointerEvent) => keep({ x: v.x - (ev.clientX - sx) * ratio * v.k, y: v.y + (ev.clientY - sy) * ratio * v.k, k: v.k });
      const up = () => {
        window.removeEventListener('pointermove', move);
        window.removeEventListener('pointerup', up);
      };
      window.addEventListener('pointermove', move);
      window.addEventListener('pointerup', up);
    });
  };

  // ---- showing and saving ----------------------------------------------------------------------------------
  const draw = () => {
    for (const pane of panes.values()) {
      if (hidden.has(pane.size.key)) continue;
      if (what === 'table') drawTable(pane);
      else pane.view?.requestDraw();
    }
  };
  const show = () => {
    if (closed) return;
    const panorama3d = what === 'room' && layout === 'panoramic';
    grid.dataset.layout = what === 'table' && layout === 'panoramic' ? 'wrap' : layout;
    grid.dataset.what = what;
    grid.style.setProperty('--pane-width', width > 0 ? `${width}px` : '');
    grid.style.setProperty('--pane-height', height > 0 ? `${height}px` : '');
    const list = sizes.filter((s) => !hidden.has(s.key)).map(paneOf);
    for (const p of list) p.root.dataset.waiting = what === 'room' && p.state === 'draping' ? '1' : '';
    setChildren(grid, panorama3d ? panorama() : list.map((p) => p.root));
    render();
    requestAnimationFrame(draw);
  };

  const pictures = async (transparent: boolean): Promise<{ name: string; canvas: HTMLCanvasElement; root: HTMLElement }[]> => {
    const out: { name: string; canvas: HTMLCanvasElement; root: HTMLElement }[] = [];
    const panorama3d = what === 'room' && layout === 'panoramic';
    const list = panorama3d && wide ? [{ name: t('sizeReview.panoramic'), canvas: wide.canvas, view: wide.view, engine: null as Engine | null, root: wide.root }] : sizes.filter((s) => !hidden.has(s.key)).map((s) => panes.get(s.key)!).map((p) => ({ name: p.size.name, canvas: p.canvas, view: p.view, engine: p.engine, root: p.root }));
    for (const item of list) {
      const c = document.createElement('canvas');
      [c.width, c.height] = [item.canvas.width, item.canvas.height];
      const ctx = c.getContext('2d')!;
      if (what === 'table') {
        const pane = [...panes.values()].find((p) => p.canvas === item.canvas)!;
        [c.width, c.height] = [pane.table.width, pane.table.height];
        drawTable(pane, transparent);
        ctx.drawImage(pane.table, 0, 0);
        drawTable(pane);
      } else if (transparent && item.engine) {
        // The engine draws the same view again, with nothing behind the garment.
        item.engine.execute('view.camera', { ...(item.view?.cameraData ?? camera) });
        const files = item.engine.execute<{ files: PictureFile[] }>('picture.render', { width: c.width, height: c.height, transparent: true }).files;
        const picture = await createImageBitmap(new Blob([Uint8Array.from(atob(files[0]!.data), (ch) => ch.charCodeAt(0))], { type: 'image/png' }));
        ctx.drawImage(picture, 0, 0);
      } else {
        item.view?.draw();
        ctx.drawImage(item.canvas, 0, 0);
      }
      out.push({ name: item.name, canvas: c, root: item.root });
    }
    return out;
  };
  const save = async (format: 'png' | 'jpg', transparent: boolean, separate: boolean) => {
    const made = await pictures(transparent && format === 'png');
    if (made.length === 0) return;
    const type = format === 'jpg' ? 'image/jpeg' : 'image/png';
    const bytes = async (c: HTMLCanvasElement) => {
      if (format === 'jpg') {
        // A JPG has nothing to see through: the paper goes behind.
        const solid = document.createElement('canvas');
        [solid.width, solid.height] = [c.width, c.height];
        const g = solid.getContext('2d')!;
        g.fillStyle = css('--viewport-bg') || '#808080';
        g.fillRect(0, 0, c.width, c.height);
        g.drawImage(c, 0, 0);
        c = solid;
      }
      const blob = await new Promise<Blob | null>((done) => c.toBlob(done, type, 0.92));
      return new Uint8Array(await blob!.arrayBuffer());
    };
    let file: Uint8Array;
    let name: string;
    if (separate && made.length > 1) {
      const files = await Promise.all(made.map(async (m, i) => ({ name: `${String(i + 1).padStart(2, '0')} ${m.name.replace(/[<>:"/\\|?*]+/g, '-')}.${format}`, bytes: await bytes(m.canvas) })));
      [file, name] = [zip(files), safeFileName(app.state.garment.name, 'zip')];
    } else {
      // As the window lays them: in a row, a column, or rows as wide as the window.
      const rects = made.map((m) => m.root.getBoundingClientRect());
      const [left, top] = [Math.min(...rects.map((r) => r.left)), Math.min(...rects.map((r) => r.top))];
      const ratio = made[0]!.canvas.width / Math.max(made[0]!.root.querySelector('.sizes-picture')!.getBoundingClientRect().width, 1);
      const places = made.map((_, i) => [(rects[i]!.left - left) * ratio, (rects[i]!.top - top) * ratio]);
      const all = document.createElement('canvas');
      all.width = Math.max(...made.map((m, i) => places[i]![0]! + m.canvas.width));
      all.height = Math.max(...made.map((m, i) => places[i]![1]! + m.canvas.height));
      const g = all.getContext('2d')!;
      made.forEach((m, i) => g.drawImage(m.canvas, places[i]![0]!, places[i]![1]!));
      [file, name] = [await bytes(all), safeFileName(app.state.garment.name, format)];
    }
    const target = await app.host.save(name, file);
    if (target) app.say(t('file.saved', { name: target.name }));
  };

  const saveForm = (anchor: HTMLElement) => {
    let [format, transparent, separate] = ['png' as 'png' | 'jpg', false, false];
    const form = h('div', { class: 'mark-form floating sizes-save' });
    const paint = () =>
      setChildren(
        form,
        h('label', { class: 'row' }, t('render.format'), select([{ value: 'png', label: 'PNG' }, { value: 'jpg', label: 'JPG' }], format, (v) => { format = v as typeof format; paint(); })),
        h('label', { class: 'row' }, h('input', { type: 'checkbox', checked: transparent, disabled: format === 'jpg', onchange: (e: Event) => (transparent = (e.target as HTMLInputElement).checked) }), t('sizeReview.transparent')),
        h('label', { class: 'row' }, h('input', { type: 'checkbox', checked: separate, onchange: (e: Event) => (separate = (e.target as HTMLInputElement).checked) }), t('sizeReview.separate')),
        h('div', { class: 'row row-end' }, button(t('common.cancel'), () => form.remove()), button(t('render.saveSettings'), () => { form.remove(); void save(format, transparent, separate).catch((e: unknown) => app.say(e instanceof Error ? e.message : String(e), true)); }, { primary: true })),
      );
    paint();
    anchor.after(form);
  };

  const render = () => {
    const room = what === 'room';
    const layouts: Layout[] = room ? ['wrap', 'horizontal', 'vertical', 'panoramic'] : ['wrap', 'horizontal', 'vertical'];
    const saveButton = button(t('sizeReview.save'), () => saveForm(saveButton), { icon: 'save' });
    setChildren(
      bar,
      select([{ value: 'room', label: t('layout.room') }, { value: 'table', label: t('layout.table') }], what, (v) => { what = v as typeof what; show(); }),
      h('label', { class: 'track-field' }, t('sizeReview.layout'), select(layouts.map((value) => ({ value, label: t(`sizeReview.${value}`) })), layout === 'panoramic' && !room ? 'wrap' : layout, (v) => { layout = v as Layout; show(); })),
      layout === 'panoramic' && room ? h('label', { class: 'track-field' }, t('sizeReview.distance'), numberField(distance, { min: 100, max: 5000, unit: 'mm' }, (v) => { distance = v; show(); })) : null,
      layout === 'panoramic' && room ? h('label', { class: 'track-field' }, t('sizeReview.turn'), numberField(turn, { min: -180, max: 180, unit: '°' }, (v) => { turn = v; show(); })) : null,
      h('label', { class: 'track-field' }, t('picture.width'), numberField(width, { min: 0, max: 4000, unit: 'px' }, (v) => { width = Math.round(v); show(); })),
      h('label', { class: 'track-field' }, t('picture.height'), numberField(height, { min: 0, max: 4000, unit: 'px' }, (v) => { height = Math.round(v); show(); })),
      button(t('sizeReview.reset'), () => { [layout, width, height, table, apart] = ['wrap', 0, 0, null, false]; tables.clear(); hidden = new Set(); show(); }, { icon: 'reset' }),
      h('button', { class: 'btn', type: 'button', 'aria-pressed': String(apart), title: t('sizeReview.apartHint'), onclick: () => { apart = !apart; render(); } }, t('sizeReview.apart')),
      room ? h('button', { class: 'btn', type: 'button', 'aria-pressed': String(pressure), onclick: () => { pressure = !pressure; for (const p of panes.values()) dress(p); show(); } }, t('sizeReview.pressure')) : null,
      room ? null : h('label', { class: 'track-field' }, t('sizeReview.style'), select((['fabric', 'plain', 'pieces', 'outline'] as const).map((value) => ({ value, label: t(`sizeReview.style.${value}`) })), style, (v) => { style = v as Style; draw(); })),
      ...(room ? [] : (['names', 'grain', 'lengths', 'notes', 'measures', 'graphics'] as const).map((k) => h('button', { class: 'btn', type: 'button', 'aria-pressed': String(info[k]), onclick: () => { info[k] = !info[k]; render(); draw(); } }, t(`sizeReview.info.${k}`)))),
      iconButton('fullscreen', t('sizeReview.full'), () => { if (document.fullscreenElement) void document.exitFullscreen(); else void win.requestFullscreen?.().catch(() => undefined); }, { pressed: !!document.fullscreenElement }),
      saveButton,
    );
  };

  win.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    menu(grid, [{ label: t('sizeReview.showAll'), disabled: hidden.size === 0, run: () => { hidden = new Set(); show(); } }]);
  });
  document.addEventListener('fullscreenchange', () => { render(); requestAnimationFrame(draw); });
  new ResizeObserver(() => requestAnimationFrame(draw)).observe(grid);
  document.body.appendChild(win);
  status.textContent = t('sizeReview.draping', { total: sizes.length });
  show();
  // A size whose drape was kept is shown as it was kept; the others are draped now.
  const fail = (e: unknown) => app.say(e instanceof Error ? e.message : String(e), true);
  for (const size of sizes.filter((x) => x.kept)) {
    const kept = app.engine.execute<{ text: string; current: boolean }>('review.size-state', { size: size.key });
    void arrive(size, kept.text, kept.current ? 'kept' : 'stale').catch(fail);
  }
  void drapeSizes(app, sizes.filter((x) => !x.kept), (size, text) => void arrive(size, text, 'fresh').catch(fail), () => closed).catch(fail);
}
