// The UV editor: where each piece lies on the sheet for textures, moved by hand or packed, fitted or laid
// as on the table, with a picture of its lines and the textures baked by it.

import type { App } from '../app';
import { button, field, numberField, select, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName } from '../host';
import { t } from '../strings';
import { zip } from '../zip';
import { modal } from './palette';

type P = [number, number];

interface Island {
  pattern: number;
  name: string;
  /** u, v pairs one after the other. */
  outline: number[];
  moved: boolean;
}

interface Layout {
  pieces: Island[];
  overlapping: number[];
  area: [P, P];
  automatic: boolean;
}

interface Files {
  files: { name: string; data: string }[];
}

const MAPS = ['none', 'color', 'normal', 'roughness', 'metalness', 'opacity'] as const;
type Shown = (typeof MAPS)[number];
const BAKED = ['color', 'normal', 'roughness', 'metalness', 'opacity'] as const;

const bytesOf = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

/** Whether a point is inside a closed outline given as u, v pairs. */
export function inside(outline: number[], [u, v]: P): boolean {
  let hit = false;
  for (let i = 0, j = outline.length - 2; i < outline.length; j = i, i += 2) {
    const [ui, vi, uj, vj] = [outline[i]!, outline[i + 1]!, outline[j]!, outline[j + 1]!];
    if (vi > v !== vj > v && u < ((uj - ui) * (v - vi)) / (vj - vi) + ui) hit = !hit;
  }
  return hit;
}

export function openUvEditor(app: App): void {
  const ui = { picked: [] as number[], shown: 'none' as Shown, background: null as HTMLImageElement | null, margin: 0.02, padding: 0.01, fidelity: 3, keep: true, size: 1024, maps: ['color'] as string[], allTiles: false };
  const view = { center: [0.5, 0.5] as P, scale: 400 };
  let layout = app.engine.execute<Layout>('uv.layout');
  const canvas = h('canvas', { class: 'uv-canvas', tabindex: 0, 'aria-label': t('uv.sheet') });
  const status = h('p', { class: 'muted uv-status', role: 'status' });
  const tools = h('div', { class: 'uv-tools' });
  const close = () => {
    observer.disconnect();
    box.remove();
  };
  const box = modal('form-window uv-window', t('uv.title'), close, h('h2', { class: 'window-title' }, t('uv.title')), h('div', { class: 'uv-body' }, h('div', { class: 'uv-stage' }, canvas, status), tools), h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('emulator.close'), close)));

  // ---- the view
  const css = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || '#888';
  const toScreen = ([u, v]: P): P => [canvas.clientWidth / 2 + (u - view.center[0]) * view.scale, canvas.clientHeight / 2 - (v - view.center[1]) * view.scale];
  const toSheet = ([x, y]: P): P => [view.center[0] + (x - canvas.clientWidth / 2) / view.scale, view.center[1] - (y - canvas.clientHeight / 2) / view.scale];
  const extents = () => {
    let [lo, hi]: [P, P] = [[0, 0], [1, 1]];
    for (const p of layout.pieces)
      for (let i = 0; i < p.outline.length; i += 2) {
        lo = [Math.min(lo[0], p.outline[i]!), Math.min(lo[1], p.outline[i + 1]!)];
        hi = [Math.max(hi[0], p.outline[i]!), Math.max(hi[1], p.outline[i + 1]!)];
      }
    view.center = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2];
    view.scale = Math.max(20, 0.9 * Math.min(canvas.clientWidth / (hi[0] - lo[0]), canvas.clientHeight / (hi[1] - lo[1])));
  };
  const draw = () => {
    const ratio = window.devicePixelRatio || 1;
    const [w, hgt] = [canvas.clientWidth, canvas.clientHeight];
    if (canvas.width !== Math.round(w * ratio) || canvas.height !== Math.round(hgt * ratio)) [canvas.width, canvas.height] = [Math.round(w * ratio), Math.round(hgt * ratio)];
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.fillStyle = css('--viewport-bg');
    ctx.fillRect(0, 0, w, hgt);
    const [o, one] = [toScreen([0, 0]), toScreen([1, 1])];
    if (ui.background) ctx.drawImage(ui.background, o[0], one[1], one[0] - o[0], o[1] - one[1]);
    // The tiles round the first, and the first.
    ctx.strokeStyle = css('--line');
    ctx.lineWidth = 1;
    const [a, b] = [toSheet([0, hgt]), toSheet([w, 0])];
    for (let u = Math.floor(a[0]); u <= Math.ceil(b[0]); u++) {
      const x = toScreen([u, 0])[0];
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, hgt);
      ctx.stroke();
    }
    for (let v = Math.floor(a[1]); v <= Math.ceil(b[1]); v++) {
      const y = toScreen([0, v])[1];
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(w, y);
      ctx.stroke();
    }
    ctx.strokeStyle = css('--ink-1');
    ctx.lineWidth = 2;
    ctx.strokeRect(o[0], one[1], one[0] - o[0], o[1] - one[1]);
    for (const p of layout.pieces) {
      const picked = ui.picked.includes(p.pattern);
      const over = layout.overlapping.includes(p.pattern);
      ctx.beginPath();
      for (let i = 0; i < p.outline.length; i += 2) {
        const [x, y] = toScreen([p.outline[i]!, p.outline[i + 1]!]);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.closePath();
      ctx.fillStyle = css(picked ? '--ink-2' : '--bg-3');
      ctx.globalAlpha = ui.background ? 0.35 : 0.6;
      ctx.fill();
      ctx.globalAlpha = 1;
      // Pieces that overlap are drawn heavier and dashed, until they no longer do.
      ctx.setLineDash(over ? [6, 4] : []);
      ctx.lineWidth = over ? 3 : picked ? 2 : 1;
      ctx.strokeStyle = css(picked || over ? '--ink-0' : '--ink-1');
      ctx.stroke();
      ctx.setLineDash([]);
    }
    const n = layout.overlapping.length;
    // Where the selection starts: its lower left corner on the sheet.
    let corner: P = [Infinity, Infinity];
    for (const p of layout.pieces.filter((x) => ui.picked.includes(x.pattern)))
      for (let i = 0; i < p.outline.length; i += 2) corner = [Math.min(corner[0], p.outline[i]!), Math.min(corner[1], p.outline[i + 1]!)];
    const from = ui.picked.length > 0 ? ` · ${t('uv.picked', { count: ui.picked.length })}, ${t('uv.from', { u: corner[0].toFixed(3), v: corner[1].toFixed(3) })}` : '';
    status.textContent = `${t('uv.count', { count: layout.pieces.length })}${n > 0 ? ` · ${t('uv.overlap', { count: n })}` : ''}${from}`;
  };
  const reload = () => {
    layout = app.engine.execute<Layout>('uv.layout');
    ui.picked = ui.picked.filter((id) => layout.pieces.some((p) => p.pattern === id));
    if (ui.shown !== 'none') preview();
    draw();
    render();
  };
  const run = (command: string, args: Record<string, unknown> = {}, quiet = false) => {
    const done = app.run(command, args, quiet);
    if (done) reload();
    return done;
  };
  /** The chosen map baked small, behind the lines. */
  const preview = () => {
    if (ui.shown === 'none') {
      ui.background = null;
      return;
    }
    try {
      const file = app.engine.execute<Files>('uv.bake', { maps: ui.shown, size: 512, fill: 4 }).files[0];
      if (!file) return;
      const img = new Image();
      img.onload = () => draw();
      img.src = `data:image/png;base64,${file.data}`;
      ui.background = img;
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const save = async (command: string, args: Record<string, unknown>, stem: string) => {
    try {
      const { files } = app.engine.execute<Files>(command, args);
      const all = files.map((f) => ({ name: f.name, bytes: bytesOf(f.data) }));
      const name = `${app.state.garment.name}-${stem}`;
      const target = all.length === 1 ? await app.host.save(safeFileName(name, 'png'), all[0]!.bytes) : await app.host.save(safeFileName(name, 'zip'), zip(all));
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const pickSewn = () => {
    if (ui.picked.length === 0) return;
    ui.picked = app.engine.execute<{ patterns: number[] }>('pattern.select', { how: 'sewn', patterns: ui.picked }).patterns;
    draw();
    render();
  };

  // ---- by hand
  let drag: { from: P; last: P; gesture: string; moving: boolean } | null = null;
  canvas.addEventListener('pointerdown', (e) => {
    canvas.focus();
    const at: P = [e.offsetX, e.offsetY];
    const hit = [...layout.pieces].reverse().find((p) => inside(p.outline, toSheet(at)));
    if (hit) {
      if (e.shiftKey) ui.picked = ui.picked.includes(hit.pattern) ? ui.picked.filter((id) => id !== hit.pattern) : [...ui.picked, hit.pattern];
      else if (!ui.picked.includes(hit.pattern)) ui.picked = [hit.pattern];
    } else if (!e.shiftKey) ui.picked = [];
    drag = { from: at, last: at, gesture: app.gesture(), moving: !!hit && ui.picked.includes(hit.pattern) };
    canvas.setPointerCapture(e.pointerId);
    draw();
    render();
  });
  canvas.addEventListener('pointermove', (e) => {
    if (!drag) return;
    const at: P = [e.offsetX, e.offsetY];
    const [dx, dy] = [at[0] - drag.last[0], at[1] - drag.last[1]];
    drag.last = at;
    if (drag.moving) run('uv.move', { patterns: ui.picked, du: dx / view.scale, dv: -dy / view.scale, gesture: drag.gesture }, true);
    else {
      view.center = [view.center[0] - dx / view.scale, view.center[1] + dy / view.scale];
      draw();
    }
  });
  canvas.addEventListener('pointerup', () => (drag = null));
  canvas.addEventListener('wheel', (e) => {
    e.preventDefault();
    const at: P = [e.offsetX, e.offsetY];
    const before = toSheet(at);
    view.scale = Math.min(20000, Math.max(20, view.scale * Math.exp(-e.deltaY * 0.0015)));
    const after = toSheet(at);
    view.center = [view.center[0] + before[0] - after[0], view.center[1] + before[1] - after[1]];
    draw();
  }, { passive: false });
  canvas.addEventListener('keydown', (e) => {
    const ways: Record<string, P> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };
    const way = ways[e.key];
    if (!way || ui.picked.length === 0) return;
    e.preventDefault();
    e.stopPropagation();
    // A hundredth of a tile, or a tenth with Shift.
    const step = e.shiftKey ? 0.1 : 0.01;
    run('uv.move', { patterns: ui.picked, du: way[0] * step, dv: way[1] * step });
  });

  // ---- the tools beside it
  const render = () => {
    const area = layout.area;
    setChildren(
      tools,
      h('h3', { class: 'section-head' }, t('uv.select')),
      h('div', { class: 'row' }, button(t('uv.all'), () => {
        ui.picked = layout.pieces.map((p) => p.pattern);
        draw();
        render();
      }), button(t('uv.sewn'), pickSewn, { disabled: ui.picked.length === 0 }), button(t('uv.zoom'), () => {
        extents();
        draw();
      })),
      h('h3', { class: 'section-head' }, t('uv.arrange')),
      field(t('uv.margin'), numberField(ui.margin * 100, { min: 0, max: 45, step: 0.5, digits: 1, unit: '%' }, (v) => (ui.margin = v / 100))),
      h('div', { class: 'row' }, button(t('uv.fit'), () => run('uv.fit', { margin: ui.margin })), button(t('uv.reset'), () => run('uv.reset'))),
      field(t('uv.padding'), numberField(ui.padding * 100, { min: 0.1, max: 20, step: 0.1, digits: 1, unit: '%' }, (v) => (ui.padding = v / 100))),
      field(t('uv.fidelity'), numberField(ui.fidelity, { min: 1, max: 5 }, (v) => (ui.fidelity = v))),
      field(t('uv.keep'), toggle(ui.keep, (keep) => {
        ui.keep = keep;
        render();
      }, t('uv.keep'))),
      h('div', { class: 'row' }, button(t('uv.pack'), () => run('uv.pack', { padding: ui.padding, fidelity: ui.fidelity, keep_scale: ui.keep }), { primary: true })),
      h('h3', { class: 'section-head' }, t('uv.area')),
      field(t('uv.automatic'), toggle(layout.automatic, (automatic) => run('uv.area', automatic ? { automatic } : { left: area[0][0], bottom: area[0][1], size: Math.max(area[1][0] - area[0][0], area[1][1] - area[0][1]) }), t('uv.automatic')), t('uv.areaHint')),
      ...(layout.automatic
        ? []
        : [
            field(t('uv.left'), numberField(area[0][0], { min: -100000, max: 100000, digits: 1, unit: 'mm' }, (left) => run('uv.area', { left }))),
            field(t('uv.bottom'), numberField(area[0][1], { min: -100000, max: 100000, digits: 1, unit: 'mm' }, (bottom) => run('uv.area', { bottom }))),
            field(t('uv.side'), numberField(area[1][0] - area[0][0], { min: 10, max: 100000, digits: 1, unit: 'mm' }, (size) => run('uv.area', { size }))),
          ]),
      h('h3', { class: 'section-head' }, t('uv.pictures')),
      field(t('uv.behind'), select(MAPS.map((value) => ({ value, label: t(`uv.map.${value}`) })), ui.shown, (shown) => {
        ui.shown = shown;
        preview();
        draw();
        render();
      })),
      field(t('uv.size'), numberField(ui.size, { min: 64, max: 4096, step: 64 }, (size) => (ui.size = size)), t('uv.sizeHint')),
      field(t('uv.allTiles'), toggle(ui.allTiles, (allTiles) => {
        ui.allTiles = allTiles;
        render();
      }, t('uv.allTiles'))),
      h('div', { class: 'row' }, button(t('uv.snapshot'), () => void save('uv.snapshot', { size: ui.size, tiles: ui.allTiles ? 'all' : 'first' }, 'uv'), { icon: 'camera' })),
      h(
        'div',
        { class: 'uv-maps', role: 'group', 'aria-label': t('uv.bakeWhat') },
        BAKED.map((map) =>
          h(
            'label',
            { class: 'uv-map' },
            h('input', {
              type: 'checkbox',
              checked: ui.maps.includes(map),
              onchange: (e: Event) => {
                const on = (e.target as HTMLInputElement).checked;
                ui.maps = on ? [...ui.maps, map] : ui.maps.filter((m) => m !== map);
              },
            }),
            t(`uv.map.${map}`),
          ),
        ),
      ),
      h('div', { class: 'row' }, button(t('uv.bake'), () => (ui.maps.length > 0 ? void save('uv.bake', { maps: ui.maps.join(','), size: ui.size, tiles: ui.allTiles ? 'all' : 'first' }, 'textures') : app.say(t('uv.bakeNothing'), true)), { icon: 'save' })),
    );
  };

  const observer = new ResizeObserver(() => draw());
  render();
  document.body.appendChild(box);
  observer.observe(canvas);
  extents();
  draw();
  canvas.focus();
}
