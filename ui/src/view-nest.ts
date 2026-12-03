// The fabric with the pieces on it: moved by hand here, laid by the engine, which also says what each
// may do. Its length runs along the longer side of the view.

import type { App } from './app';
import { iconButton } from './controls';
import { h, setChildren } from './dom';
import type { Nesting } from './nesting';
import { insidePolygon } from './view2d';
import { type BoltLaid, type FoldData, type MarkerReport, production } from './production';
import { t } from './strings';
import { formatLength } from './panels/inspector';

type V = [number, number];
type Laid = MarkerReport['pieces'][number];

const PAPERS = [
  ['dxf', 'DXF', {}],
  ['dwg', 'DWG', {}],
  ['pdf', 'PDF A4', { paper: 'a4' }],
  ['pdf', 'PDF A3', { paper: 'a3' }],
  ['pdf', 'PDF A2', { paper: 'a2' }],
  ['pdf', 'PDF A1', { paper: 'a1' }],
  ['pdf', 'PDF A0', { paper: 'a0' }],
  ['pdf', 'PDF Letter', { paper: 'letter' }],
  ['pdf', 'PDF Legal', { paper: 'legal' }],
  ['pdf', 'PDF Tabloid', { paper: 'tabloid' }],
  ['pdf', 'PDF', { paper: 'roll' }],
  ['svg', 'SVG', {}],
  ['plt', 'PLT (HPGL)', {}],
] as const;

const ALIGN = { left: 'alignLeft', center: 'alignCenter', right: 'alignRight', top: 'alignTop', middle: 'alignMiddle', bottom: 'alignBottom' } as const;

const pairs = (flat: number[]): V[] => Array.from({ length: flat.length / 2 }, (_, i) => [flat[2 * i]!, flat[2 * i + 1]!]);

export function nestView(app: App, nesting: Nesting, openMenu: (anchor: HTMLElement, items: ({ label: string; run: () => void } | 'line')[]) => void): { root: HTMLElement; draw: () => void; keyDown: (e: KeyboardEvent) => boolean } {
  const canvas = h('canvas', { class: 'view-canvas', tabindex: 0, 'aria-label': t('layout.nest') });
  const bar = h('div', { class: 'ov nest-bar', role: 'toolbar' });
  const out = h('div', { class: 'ov ov-tr', role: 'toolbar' });
  const root = h('div', { class: 'view view-nest' }, canvas, bar, out);
  let [scale, centre]: [number, V] = [0, [0, 0]];
  let across = false;
  let solid = true;
  let tape: V[] = [];
  let [sewn, byColour] = [false, false];
  let shown = '';
  /** Where the hand is, for the fold that would be drawn there. */
  let hover: V | null = null;
  let shift = false;
  let drag:
    | { kind: 'size'; bolt: BoltLaid; side: 'width' | 'length'; gesture: string }
    | { kind: 'cut'; from: V; to: V }
    | { kind: 'line'; from: V; to: V }
    | { kind: 'fold'; fold: FoldData; last: V; gesture: string }
    | { kind: 'pan'; at: V } | { kind: 'move'; last: V; gesture: string; moved: boolean } | { kind: 'box'; from: V; to: V } | null = null;

  const here = () => [canvas.clientWidth, canvas.clientHeight] as const;
  /** A place on the fabric (x across it, y along) on the screen, and back. */
  const put = ([x, y]: V): V => {
    const [w, hgt] = here();
    const [u, v] = across ? [y, x] : [x, y];
    return [w / 2 + (u - centre[0]) * scale, hgt / 2 + (v - centre[1]) * scale];
  };
  const take = (px: number, py: number): V => {
    const [w, hgt] = here();
    const [u, v] = [centre[0] + (px - w / 2) / scale, centre[1] + (py - hgt / 2) / scale];
    return across ? [v, u] : [u, v];
  };
  const laid = () => nesting.report().fabrics.find((f) => f.fabric === nesting.fabric);
  const doubled = () => (laid()?.fold ?? 'open') !== 'open';
  const own = (): Laid[] => nesting.report().pieces.filter((p) => p.fabric === nesting.fabric);

  /** The fabric's rolls one after another along it: where each begins, and how much of it is shown. */
  const bolts = (): { b: BoltLaid; from: number; end: number }[] => {
    let from = 0;
    return (laid()?.bolts ?? []).map((b) => {
      const end = b.shape.length > 0 ? b.available : Math.max(b.length, b.available, b.width * 0.6);
      const place = { b, from, end };
      from += end + 160;
      return place;
    });
  };
  const of = (bolt: number) => bolts().find((x) => x.b.bolt === bolt);
  /** A roll as it lies in the view. */
  const boltWhole = (x: { b: BoltLaid; from: number; end: number } | undefined): V[] => {
    if (!x) return [];
    const wide = doubled() ? x.b.width / 2 : x.b.width;
    const line: V[] = x.b.shape.length > 0 ? pairs(x.b.shape) : [[0, 0], [wide, 0], [wide, x.end], [0, x.end]];
    return line.map(([u, v]) => [u, v + x.from]);
  };
  const shape = (p: Laid): V[] => {
    const from = of(p.bolt)?.from ?? 0;
    return pairs(p.outline).map(([x, y]) => [x, y + from]);
  };
  const under = (q: V) => [...own()].reverse().find((p) => insidePolygon(q, shape(p)));
  /** The roll at a place, or the nearest one. */
  const boltAt = (y: number) => bolts().reduce((best, x) => (Math.abs(y - x.from - x.end / 2) - x.end / 2 < Math.abs(y - best.from - best.end / 2) - best.end / 2 ? x : best), bolts()[0]!);
  const remnants = () => (production(app).remnants ?? []).filter((r) => r.fabric === nesting.fabric);
  /** A remnant as it lies: of doubled fabric it is there opened out, about the fold. */
  const remnantLine = (r: { bolt: number; shape: V[] }): V[] => r.shape.map(([x, y]) => [x, y + (of(r.bolt)?.from ?? 0)]);
  const remnantAt = (q: V) => remnants().find((r) => insidePolygon(q, remnantLine(r)));
  /** The grips that change the size of a roll: at the end of it, and at its far edge. */
  const grips = () => bolts().filter((x) => x.b.shape.length === 0).flatMap((x) => {
    const wide = doubled() ? x.b.width / 2 : x.b.width;
    return [
      { x, side: 'length' as const, at: [wide / 2, x.from + (x.b.available || x.end)] as V },
      { x, side: 'width' as const, at: [wide, x.from + x.end / 2] as V },
    ];
  });
  const folds = () => (production(app).folds ?? []).filter((f) => f.fabric === nesting.fabric && !doubled());
  /** A fold on the screen: it goes on to the edges of its roll. */
  const foldEnds = (f: { bolt: number; from: V; to: V }): [V, V] => {
    const from = of(f.bolt)?.from ?? 0;
    const [dx, dy] = [f.to[0] - f.from[0], f.to[1] - f.from[1]];
    const k = 1e6 / Math.hypot(dx, dy);
    return [[f.from[0] - dx * k, f.from[1] - dy * k + from], [f.from[0] + dx * k, f.from[1] + dy * k + from]];
  };
  const foldAt = (px: V) =>
    folds().find((f) => {
      const [a, b] = foldEnds(f).map(put) as [V, V];
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
      return Math.abs(dx * (px[1] - a[1]) - dy * (px[0] - a[0])) / Math.hypot(dx, dy) < 6 && insidePolygon(take(...px), boltWhole(boltAt(take(...px)[1])));
    });
  /** A line from where it starts to the hand: straight along or across the fabric, or as drawn. */
  const square = (from: V, to: V): V => {
    if (nesting.ortho === shift) return to;
    return Math.abs(to[0] - from[0]) > Math.abs(to[1] - from[1]) ? [to[0], from[1]] : [from[0], to[1]];
  };
  const gripAt = (px: V) => (nesting.hand === 'move' ? grips().find((g) => Math.hypot(put(g.at)[0] - px[0], put(g.at)[1] - px[1]) < 11) : undefined);

  const fit = () => {
    const [w, hgt] = here();
    const f = laid();
    if (w < 20 || hgt < 20 || !f) return;
    const last = bolts().at(-1);
    const length = last ? last.from + last.end : f.width;
    const width = Math.max(...bolts().map((x) => (doubled() ? x.b.width / 2 : x.b.width)), 50);
    across = w > hgt;
    const [u, v] = across ? [length, width] : [width, length];
    // The tools lie over the bottom of it.
    scale = Math.min((w - 72) / u, (hgt - 130) / v);
    centre = [u / 2, v / 2 + 28 / scale];
  };

  const draw = () => {
    const ctx = canvas.getContext('2d');
    const [w, hgt] = here();
    if (!ctx || w < 20 || hgt < 20) return;
    const report = nesting.report();
    const f = laid();
    // Another fabric, or none laid before, is shown whole; what is being looked at stays put.
    const now = `${nesting.fabric} ${f?.fold} ${f?.bolts.map((b) => b.bolt).join()} ${f && f.length > 0}`;
    if (scale === 0 || now !== shown) {
      shown = now;
      fit();
    }
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    if (canvas.width !== Math.round(w * ratio) || canvas.height !== Math.round(hgt * ratio)) {
      canvas.width = Math.round(w * ratio);
      canvas.height = Math.round(hgt * ratio);
    }
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, w, hgt);
    if (!f) return;
    const ink = getComputedStyle(canvas).color;
    const roll = production(app).rolls?.find((r) => r.fabric === nesting.fabric);
    const color = app.state.garment.fabrics.find((x) => x.id === nesting.fabric)?.color ?? '#cccccc';
    const path = (line: V[], close = true) => {
      ctx.beginPath();
      line.map(put).forEach(([x, y], i) => (i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y)));
      if (close) ctx.closePath();
    };
    const line = (a: V, b: V, alpha: number, dash: number[] = []) => {
      path([a, b], false);
      ctx.globalAlpha = alpha;
      ctx.setLineDash(dash);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.globalAlpha = 1;
    };
    ctx.strokeStyle = ink;
    ctx.fillStyle = ink;
    ctx.lineWidth = 1;
    ctx.font = '400 11px Inter, system-ui, sans-serif';
    ctx.textBaseline = 'middle';
    for (const { b, from, end } of bolts()) {
      const wide = doubled() ? b.width / 2 : b.width;
      const at = ([x, y]: V): V => [x, y + from];
      const edge = (p: V, q: V, alpha: number, dash: number[] = []) => line(at(p), at(q), alpha, dash);
      const whole = b.shape.length > 0 ? pairs(b.shape).map(at) : ([[0, 0], [wide, 0], [wide, end], [0, end]] as V[]).map(at);
      path(whole);
      ctx.fillStyle = ink;
      ctx.globalAlpha = 0.05;
      ctx.fill();
      ctx.globalAlpha = 1;
      if (b.shape.length > 0) ctx.stroke();
      else {
        // The roll goes on where nothing says how much there is.
        edge([0, 0], [wide, 0], 1);
        if (b.available > 0) edge([0, b.available], [wide, b.available], 1);
        // The fold is a heavy edge: nothing is cut there.
        ctx.lineWidth = doubled() ? 4 : 1;
        edge([0, 0], [0, end], 1);
        ctx.lineWidth = f.fold === 'both' ? 4 : 1;
        edge([wide, 0], [wide, end], 1);
        ctx.lineWidth = 1;
        // The two selvedges, where they meet.
        for (const x of new Set(b.wall ?? [])) edge([x, 0], [x, end], 0.5, [2, 3]);
        if (b.to < wide) edge([b.to, 0], [b.to, end], 0.5, [2, 3]);
        if (b.from > 0) edge([b.from, 0], [b.from, end], 0.5, [2, 3]);
      }
      // The design, as often as it repeats.
      const [rx, ry] = roll?.repeat ?? [0, 0];
      ctx.save();
      path(whole);
      ctx.clip();
      if (rx * scale > 5) for (let x = rx; x < wide; x += rx) edge([x, 0], [x, end], 0.16);
      if (ry * scale > 5) for (let y = ry; y < end; y += ry) edge([0, y], [wide, y], 0.16);
      // Where it is folded, as far as the roll goes.
      for (const fl of folds().filter((x) => x.bolt === b.bolt)) {
        path(foldEnds(fl), false);
        ctx.lineWidth = nesting.fold === fl.id ? 3.5 : 2;
        ctx.setLineDash([14, 4, 3, 4]);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.lineWidth = 1;
      }
      ctx.restore();
      // Metres along the edge.
      const step = [100, 200, 500, 1000, 2000, 5000].find((s) => s * scale > 46) ?? 10000;
      ctx.textAlign = across ? 'center' : 'right';
      for (let y = 0; y <= end + 1; y += step) {
        const [x0, y0] = put(at([0, y]));
        ctx.globalAlpha = 0.6;
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.lineTo(across ? x0 : x0 - 5, across ? y0 - 5 : y0);
        ctx.stroke();
        ctx.fillText(String(y / 1000), across ? x0 : x0 - 8, across ? y0 - 12 : y0);
        ctx.globalAlpha = 1;
      }
      if (b.name) {
        const [x, y] = put(at([wide / 2, 0]));
        ctx.textAlign = 'center';
        ctx.fillText(b.name, across ? x - 14 : x, across ? y : y - 10);
      }
      if (b.length > 0 && b.shape.length === 0) {
        ctx.lineWidth = 2;
        edge([0, b.length], [wide, b.length], 1, [8, 5]);
        const [x, y] = put(at([wide, b.length]));
        ctx.textAlign = across ? 'center' : 'right';
        ctx.font = '600 12px Inter, system-ui, sans-serif';
        ctx.fillText(formatLength(app, b.length), x, y + 14);
        ctx.font = '400 11px Inter, system-ui, sans-serif';
        ctx.lineWidth = 1;
      }
    }
    if (nesting.hand === 'move') {
      for (const g of grips()) {
        const [x, y] = put(g.at);
        ctx.fillStyle = getComputedStyle(root).backgroundColor;
        ctx.fillRect(x - 4, y - 4, 8, 8);
        ctx.strokeRect(x - 4, y - 4, 8, 8);
      }
      ctx.fillStyle = ink;
    }
    const over = new Set(report.overlapping);
    const s = app.ui.selection;
    const pattern = s?.kind === 'pattern' ? s.id : -1;
    const paper = getComputedStyle(root).backgroundColor;
    for (const p of own()) {
      const own = shape(p);
      const at = own.map(put);
      const [xs, ys] = [at.map((q) => q[0]), at.map((q) => q[1])];
      const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
      if (x1 < 0 || y1 < 0 || x0 > w || y0 > hgt) continue;
      path(own);
      ctx.fillStyle = paper;
      ctx.fill();
      // Each size a colour of its own, as far from the others as the circle allows.
      const sizes = (production(app).sizeGroups ?? []).flatMap((g) => g.sizes.map((x) => x.name));
      const at0 = sizes.indexOf(p.size);
      ctx.fillStyle = byColour && at0 >= 0 ? `hsl(${(at0 * 360) / sizes.length} 60% 55%)` : color;
      ctx.globalAlpha = p.pattern === pattern ? 0.75 : 0.42;
      ctx.fill();
      ctx.globalAlpha = 1;
      ctx.lineWidth = nesting.chosen.includes(p.id) ? 3 : 1;
      if (over.has(p.id)) ctx.setLineDash([4, 3]);
      ctx.stroke();
      ctx.setLineDash([]);
      if (p.middle) {
        // Folded there, a half is cut.
        const [x0, y0, x1, y1] = p.middle;
        const from = of(p.bolt)?.from ?? 0;
        path([[x0, y0 + from], [x1, y1 + from]], false);
        ctx.lineWidth = 1;
        ctx.setLineDash([10, 3, 2, 3]);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      if (sewn && p.sew.length > 0) {
        const from = of(p.bolt)?.from ?? 0;
        path(pairs(p.sew).map(([x, y]): V => [x, y + from]));
        ctx.lineWidth = 1;
        ctx.setLineDash([4, 3]);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      ctx.fillStyle = ink;
      const [cx, cy] = [(x0 + x1) / 2, (y0 + y1) / 2];
      // Its grain, the way it lies.
      const a = (p.turn * Math.PI) / 180;
      const d: V = [-Math.sin(a), Math.cos(a)];
      const g = across ? [d[1], d[0]] : d;
      const size = Math.min(x1 - x0, y1 - y0);
      const full = p.size ? `${p.name} ${p.size}` : p.name;
      const named = size > 40 ? [full, p.size].find((x) => x && ctx.measureText(x).width < x1 - x0 - 14) : undefined;
      if (size > 26) {
        const r = Math.min(16, size / 4);
        const [bx, by] = [cx, cy + (named ? Math.min(16, r) : 0)];
        const tip: V = [bx + g[0]! * r, by + g[1]! * r];
        ctx.lineWidth = 1.25;
        ctx.beginPath();
        ctx.moveTo(bx - g[0]! * r, by - g[1]! * r);
        ctx.lineTo(...tip);
        for (const side of [1, -1]) {
          ctx.moveTo(...tip);
          ctx.lineTo(tip[0] - g[0]! * 5 + g[1]! * 3.5 * side, tip[1] - g[1]! * 5 - g[0]! * 3.5 * side);
        }
        ctx.stroke();
      }
      ctx.textAlign = 'center';
      if (named) ctx.fillText(named, cx, cy - 8);
      if (p.locked) {
        const [lx, ly] = [x0 + 10, y0 + 10];
        ctx.beginPath();
        ctx.rect(lx - 4, ly - 1, 8, 6);
        ctx.fill();
        ctx.beginPath();
        ctx.arc(lx, ly - 1, 2.6, Math.PI, 0);
        ctx.stroke();
      }
    }
    // What is left over, hatched: what is ticked more clearly.
    for (const x of nesting.tab === 'remnants' ? remnants() : []) {
      const around = remnantLine(x);
      const at = around.map(put);
      const [xs, ys] = [at.map((q) => q[0]), at.map((q) => q[1])];
      const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
      ctx.save();
      path(around);
      ctx.clip();
      ctx.globalAlpha = nesting.ticked.has(x.id) ? 0.55 : 0.2;
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (let d = x0 - (y1 - y0); d < x1; d += 9) {
        ctx.moveTo(d, y1);
        ctx.lineTo(d + (y1 - y0), y0);
      }
      ctx.stroke();
      ctx.restore();
      path(around);
      ctx.lineWidth = nesting.remnant === x.id ? 3 : 1.5;
      ctx.stroke();
      ctx.textAlign = 'center';
      ctx.font = '600 12px Inter, system-ui, sans-serif';
      const wide = ctx.measureText(x.name).width + 12;
      if (wide < x1 - x0) {
        ctx.fillStyle = getComputedStyle(root).backgroundColor;
        ctx.fillRect((x0 + x1 - wide) / 2, (y0 + y1) / 2 - 10, wide, 20);
        ctx.fillStyle = ink;
        ctx.fillText(x.name, (x0 + x1) / 2, (y0 + y1) / 2);
      }
      ctx.font = '400 11px Inter, system-ui, sans-serif';
    }
    // The fold that is being drawn, or that a click would draw, as far as the roll goes.
    const ghost = drag?.kind === 'line' ? ([drag.from, square(drag.from, drag.to)] as [V, V]) : nesting.hand === 'fold' && hover && nesting.ortho !== shift ? ([hover, [hover[0], hover[1] + 100]] as [V, V]) : null;
    const on = ghost && boltAt(ghost[0][1]);
    if (ghost && on && Math.hypot(ghost[1][0] - ghost[0][0], ghost[1][1] - ghost[0][1]) > 0.5) {
      ctx.save();
      path(boltWhole(on));
      ctx.clip();
      const shifted: [V, V] = [ghost[0], ghost[1]].map(([x, y]) => [x, y - on.from]) as [V, V];
      path(foldEnds({ bolt: on.b.bolt, from: shifted[0], to: shifted[1] }), false);
      ctx.lineWidth = 2;
      ctx.globalAlpha = 0.6;
      ctx.setLineDash([14, 4, 3, 4]);
      ctx.stroke();
      ctx.restore();
      // How far from the edge, where it runs along the fabric.
      const [[gx, gy], [hx, hy]] = ghost;
      if (Math.abs(hy - gy) >= Math.abs(hx - gx)) {
        const x = gx - ((gy - on.from) * (hx - gx)) / (hy - gy);
        const [sx, sy] = put([x, on.from]);
        ctx.textAlign = 'center';
        ctx.font = '600 12px Inter, system-ui, sans-serif';
        ctx.fillText(formatLength(app, x), across ? sx - 16 : sx, across ? sy : sy - 14);
        ctx.font = '400 11px Inter, system-ui, sans-serif';
      }
    }
    if (drag?.kind === 'cut') {
      const [a, b] = [put(drag.from), put(drag.to)];
      ctx.lineWidth = 2;
      ctx.setLineDash([7, 4]);
      ctx.beginPath();
      if (nesting.hand === 'limit') {
        ctx.moveTo(...a);
        ctx.lineTo(...b);
      } else ctx.rect(Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]));
      ctx.stroke();
      ctx.setLineDash([]);
    }
    if (tape.length > 0) {
      const ends = tape.map(put);
      ctx.lineWidth = 2;
      ctx.beginPath();
      ends.forEach(([x, y], i) => (i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y)));
      ctx.setLineDash([6, 3]);
      ctx.stroke();
      ctx.setLineDash([]);
      for (const [x, y] of ends) ctx.fillRect(x - 3, y - 3, 6, 6);
      if (tape.length === 2) {
        const [a, b] = tape as [V, V];
        const { distance } = app.engine.execute<{ distance: number }>('marker.measure', { from_x: a[0], from_y: a[1], to_x: b[0], to_y: b[1] });
        ctx.textAlign = 'center';
        ctx.font = '600 12px Inter, system-ui, sans-serif';
        ctx.fillText(formatLength(app, distance), (ends[0]![0] + ends[1]![0]) / 2, (ends[0]![1] + ends[1]![1]) / 2 - 10);
      }
    }
    if (drag?.kind === 'box') {
      const [a, b] = [put(drag.from), put(drag.to)];
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.strokeRect(Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]));
      ctx.setLineDash([]);
    }
  };

  const at = (e: MouseEvent): V => {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());
  canvas.addEventListener(
    'wheel',
    (e) => {
      e.preventDefault();
      const [x, y] = at(e);
      const before = take(x, y);
      scale = Math.max(0.01, Math.min(8, scale * Math.exp(-e.deltaY * 0.0015)));
      const after = take(x, y);
      const by: V = [before[0] - after[0], before[1] - after[1]];
      centre = across ? [centre[0] + by[1], centre[1] + by[0]] : [centre[0] + by[0], centre[1] + by[1]];
      draw();
    },
    { passive: false },
  );
  canvas.addEventListener('pointerdown', (e) => {
    canvas.setPointerCapture(e.pointerId);
    canvas.focus();
    const px = at(e);
    const q = take(...px);
    if (e.button !== 0) {
      drag = { kind: 'pan', at: px };
      return;
    }
    if (nesting.hand === 'tape') {
      tape = tape.length === 1 ? [tape[0]!, q] : [q];
      draw();
      return;
    }
    if (nesting.hand === 'limit' || nesting.hand === 'erase') {
      drag = { kind: 'cut', from: q, to: q };
      return;
    }
    if (nesting.hand === 'fold') {
      drag = { kind: 'line', from: q, to: q };
      return;
    }
    const grip = gripAt(px);
    if (grip) {
      drag = { kind: 'size', bolt: grip.x.b, side: grip.side, gesture: app.gesture() };
      return;
    }
    const left = nesting.tab === 'remnants' ? remnantAt(q) : undefined;
    if (left) {
      nesting.remnant = left.id;
      nesting.pick([]);
      return;
    }
    const hit = under(q);
    const fl = hit ? undefined : foldAt(px);
    if (fl) {
      nesting.pickFold(fl.id);
      drag = { kind: 'fold', fold: fl, last: q, gesture: app.gesture() };
      return;
    }
    if (nesting.fold) nesting.pickFold(0);
    if (!hit) {
      if (e.shiftKey) drag = { kind: 'box', from: q, to: q };
      else {
        nesting.pick([]);
        drag = { kind: 'pan', at: px };
      }
      return;
    }
    if (e.shiftKey) nesting.pick(nesting.chosen.includes(hit.id) ? nesting.chosen.filter((id) => id !== hit.id) : [...nesting.chosen, hit.id]);
    else if (!nesting.chosen.includes(hit.id)) nesting.pick([hit.id]);
    if (!hit.locked) drag = { kind: 'move', last: q, gesture: app.gesture(), moved: false };
  });
  canvas.addEventListener('pointermove', (e) => {
    const px = at(e);
    const q = take(...px);
    [hover, shift] = [q, e.shiftKey];
    if (!drag) {
      if (nesting.hand === 'fold') draw();
      const grip = gripAt(px);
      canvas.style.cursor = nesting.hand !== 'move' ? 'crosshair' : foldAt(px) && !under(q) ? (across ? 'ns-resize' : 'ew-resize') : grip ? ((grip.side === 'length') === across ? 'ew-resize' : 'ns-resize') : under(q) ? 'move' : 'grab';
      return;
    }
    if (drag.kind === 'pan') {
      centre = [centre[0] - (px[0] - drag.at[0]) / scale, centre[1] - (px[1] - drag.at[1]) / scale];
      drag.at = px;
      draw();
    } else if (drag.kind === 'size') {
      const place = of(drag.bolt.bolt);
      if (!place) return;
      const plies = doubled() ? 2 : 1;
      const size = drag.side === 'width' ? { width: Math.round(Math.max(50, Math.min(10000, q[0] * plies)) / 5) * 5 } : { length: Math.round(Math.max(50, Math.min(200000, q[1] - place.from)) / 10) * 10 };
      if (drag.bolt.bolt === 0) app.run('fabric.set-roll', { fabric: nesting.fabric, ...size, gesture: drag.gesture }, true);
      else app.run('bolt.update', { bolt: drag.bolt.bolt, ...size, gesture: drag.gesture }, true);
    } else if (drag.kind === 'box' || drag.kind === 'cut' || drag.kind === 'line') {
      drag.to = drag.kind === 'cut' && nesting.hand === 'limit' ? square(drag.from, q) : q;
      draw();
    } else if (drag.kind === 'fold') {
      const id = drag.fold.id;
      const now = folds().find((f) => f.id === id);
      if (!now) return;
      const [dx, dy] = [q[0] - drag.last[0], q[1] - drag.last[1]];
      const moved = app.run('fold.move', { fold: now.id, from_x: now.from[0] + dx, from_y: now.from[1] + dy, to_x: now.to[0] + dx, to_y: now.to[1] + dy, gesture: drag.gesture }, true);
      if (moved) drag.last = q;
    } else {
      const by = { dx: q[0] - drag.last[0], dy: q[1] - drag.last[1] };
      if (!drag.moved && Math.hypot(by.dx, by.dy) * scale < 3) return;
      drag.moved = true;
      // A step that would lie on another piece is refused: the hand goes on, the piece waits.
      const gesture = drag.gesture;
      const one = nesting.chosen.length === 1 ? own().find((p) => p.id === nesting.chosen[0]) : undefined;
      const target = boltAt(q[1]);
      const here = one && of(one.bolt);
      // What the edges, the fold or the design held back of a step is still to be made.
      const centre = () => {
        const line = own().filter((p) => p.id === one?.id).flatMap(shape);
        const mid = (v: number[]) => (Math.min(...v) + Math.max(...v)) / 2;
        return [mid(line.map((p) => p[0])), mid(line.map((p) => p[1]))] as V;
      };
      const before = centre();
      const follow = () => {
        const after = centre();
        if (drag?.kind === 'move') drag.last = one ? [drag.last[0] + after[0] - before[0], drag.last[1] + after[1] - before[1]] : q;
      };
      // Taken over another roll, a piece goes to it; its own place is counted from there.
      if (one && here && target && target.b.bolt !== one.bolt) {
        if (app.run('marker.place', { piece: one.id, bolt: target.b.bolt, dx: by.dx, dy: by.dy + here.from - target.from, solid, gesture }, true)) follow();
        return;
      }
      const moved = nesting.chosen.map((piece) => app.run('marker.place', { piece, ...by, solid: solid && nesting.chosen.length === 1, gesture }, true));
      if (moved.some((m) => m !== null)) follow();
    }
  });
  const up = () => {
    if (drag?.kind === 'line') {
      const [a, b] = [drag.from, square(drag.from, drag.to)];
      const on = boltAt(a[1]);
      // A click draws one along the fabric.
      const [from, to]: [V, V] = Math.hypot(b[0] - a[0], b[1] - a[1]) * scale < 6 ? (nesting.ortho !== shift ? [a, [a[0], a[1] + 100]] : [a, a]) : [a, b];
      if (on && (from[0] !== to[0] || from[1] !== to[1])) {
        const made = app.run<{ fold: number }>('fold.add', { fabric: nesting.fabric, ...(on.b.bolt ? { bolt: on.b.bolt } : {}), from_x: from[0], from_y: from[1] - on.from, to_x: to[0], to_y: to[1] - on.from });
        if (made) nesting.pickFold(made.fold);
      }
    }
    if (drag?.kind === 'box') {
      const { from: a, to: b } = drag;
      const within = ([x, y]: V) => x >= Math.min(a[0], b[0]) && x <= Math.max(a[0], b[0]) && y >= Math.min(a[1], b[1]) && y <= Math.max(a[1], b[1]);
      nesting.pick(own().filter((p) => shape(p).every(within)).map((p) => p.id));
    } else if (drag?.kind === 'cut') {
      const { from: a, to: b } = drag;
      const middle: V = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
      // The one under the line, or the one being worked on.
      const on = remnantAt(middle) ?? remnantAt(a) ?? remnantAt(b) ?? remnants().find((r) => r.id === nesting.remnant);
      const command = nesting.hand === 'limit' ? 'remnant.split' : 'remnant.erase';
      if (on && Math.hypot(a[0] - b[0], a[1] - b[1]) * scale > 6) {
        const from = of(on.bolt)?.from ?? 0;
        nesting.parts(on.id, app.run<{ remnants: number[] }>(command, { remnant: on.id, from_x: a[0], from_y: a[1] - from, to_x: b[0], to_y: b[1] - from }));
      }
    }
    drag = null;
    draw();
  };
  canvas.addEventListener('pointerup', up);
  canvas.addEventListener('pointercancel', up);
  // A piece dragged from the list is laid where it is let go.
  canvas.addEventListener('dragover', (e) => e.preventDefault());
  canvas.addEventListener('drop', (e) => {
    e.preventDefault();
    const [pattern, size] = (e.dataTransfer?.getData('text/plain') ?? '').split(' ').map(Number);
    if (!pattern) return;
    const [x, y] = take(...at(e));
    const target = boltAt(y);
    const made = app.run<{ piece: number }>('marker.add', { pattern, x, y: y - (target?.from ?? 0), bolt: target?.b.bolt ?? 0, ...(size ? { size } : {}) });
    if (made) nesting.pick([made.piece]);
  });

  /** The keys of the pieces picked. Returns whether it was one of them. */
  const keyDown = (e: KeyboardEvent): boolean => {
    const key = e.key.toLowerCase();
    const way: Record<string, V> = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] };
    const d = way[key];
    if (key === 'f') {
      fit();
      draw();
    } else if (key === 'escape') {
      if (nesting.running) nesting.stop();
      else {
        [nesting.hand, tape] = ['move', []];
        nesting.remnant = 0;
        nesting.fold = 0;
        nesting.pick([]);
      }
    } else if (nesting.fold && (key === 'delete' || key === 'backspace')) {
      app.run('fold.delete', { fold: nesting.fold });
      nesting.pickFold(0);
    } else if (nesting.remnant && nesting.tab === 'remnants' && (key === 'delete' || key === 'backspace')) {
      app.run('remnant.delete', { remnants: [nesting.remnant] });
      nesting.remnant = 0;
    } else if (nesting.chosen.length === 0) return false;
    else if (key === 'r') nesting.turn();
    else if (key === 'l') nesting.lock();
    else if (key === 'delete' || key === 'backspace') nesting.remove();
    else if (d) {
      const mm = e.shiftKey ? 10 : 1;
      const [dx, dy] = across ? [d[1] * mm, d[0] * mm] : [d[0] * mm, d[1] * mm];
      nesting.each((piece, gesture) => app.run('marker.place', { piece, dx, dy, solid: solid && nesting.chosen.length === 1, gesture }, true));
    } else return false;
    return true;
  };

  const render = () => {
    const none = nesting.chosen.length === 0;
    const pieces = own().filter((p) => nesting.chosen.includes(p.id));
    const gap = () => h('span', { class: 'ov-gap' });
    bar.setAttribute('aria-label', t('layout.nest'));
    setChildren(
      bar,
      iconButton('reset', t('nest.turn'), () => nesting.turn(), { kbd: 'R', size: 20, disabled: none }),
      iconButton('lock', t('nest.lock'), () => nesting.lock(), { kbd: 'L', size: 20, disabled: none, pressed: pieces.length > 0 && pieces.every((p) => p.locked) }),
      iconButton('trash', t('nest.remove'), () => nesting.remove(), { kbd: 'Supr', size: 20, disabled: none }),
      gap(),
      iconButton('magnet', t('nest.solid'), () => { solid = !solid; render(); }, { pressed: solid, size: 20 }),
      iconButton('measure', t('nest.tape'), () => { tape = []; nesting.use('tape'); }, { pressed: nesting.hand === 'tape', size: 20 }),
      iconButton('foldLine', t(doubled() ? 'nest.foldLineDoubled' : 'nest.foldLine'), () => nesting.use('fold'), { pressed: nesting.hand === 'fold', size: 20, disabled: doubled() }),
      ...(nesting.tab === 'remnants'
        ? [
            iconButton('limit', t('nest.limit'), () => nesting.use('limit'), { pressed: nesting.hand === 'limit', size: 20, disabled: remnants().length === 0 }),
            iconButton('eraser', t('nest.erase'), () => nesting.use('erase'), { pressed: nesting.hand === 'erase', size: 20, disabled: remnants().length === 0 }),
          ]
        : []),
      ...(nesting.hand === 'fold' || nesting.hand === 'limit' ? [iconButton('ortho', t('nest.ortho'), () => nesting.setOrtho(!nesting.ortho), { pressed: nesting.ortho, size: 20 })] : []),
      ...(nesting.chosen.length > 1 ? [gap(), ...(['left', 'center', 'right', 'top', 'middle', 'bottom'] as const).map((to) => iconButton(ALIGN[to], t(`align.${to}`), () => app.run('marker.align', { pieces: nesting.chosen, to }), { size: 20 }))] : []),
      ...(nesting.report().pieces.some((p) => p.sew.length > 0) ? [iconButton('seam', t('nest.sew'), () => { sewn = !sewn; render(); }, { pressed: sewn, size: 20 })] : []),
      ...((production(app).sizeGroups ?? []).length > 0 ? [iconButton('grade', t('nest.sizeColours'), () => { byColour = !byColour; render(); }, { pressed: byColour, size: 20 })] : []),
      iconButton('grid', t('nest.fit'), () => { fit(); draw(); }, { kbd: 'F', size: 20 }),
    );
    const save = iconButton('export', t('nest.export'), () =>
      openMenu(save, [...PAPERS.map(([format, label, args]) => ({ label: label === 'PDF' ? `PDF, ${t('nest.onePage')}` : label, run: () => void app.saveResult('export.marker', { fabric: nesting.fabric, format, ...args }) })), { label: 'PNG', run: () => void app.savePicture(canvas) }]),
    { size: 20, disabled: (laid()?.placed ?? 0) === 0 });
    setChildren(out, save);
    if (app.ui.layout === 'nest') draw();
  };
  new ResizeObserver(() => {
    shown = '';
    draw();
  }).observe(canvas);
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return { root, draw, keyDown };
}
