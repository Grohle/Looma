// Tapes on the mannequin, made and used in the fitting room: one round a part of the body (a click
// where it starts, one for its direction, one to lay it), one along clicked points (a double click ends
// it), picking one to delete it, and tying a line of the garment to one (the line, then the tape) or
// letting it go. The tapes and the ties are the engine's; this keeps only the clicks in hand.

import type { App } from './app';
import { button, field } from './controls';
import { h, isTyping } from './dom';
import { ask, type ClothHit, design, setDesign, type SkinHit, skinLines, type Vec3 } from './design';
import { formatLength } from './panels/inspector';
import { t } from './strings';
import type { Hold, Ray, View3d } from './view3d';

const NS = 'http://www.w3.org/2000/svg';
const NEAR_PX = 9;
const still: Hold = { move: () => undefined, end: () => undefined };
const rayArgs = (ray: Ray) => ({ ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
const triples = (flat: number[]): Vec3[] => {
  const out: Vec3[] = [];
  for (let i = 0; i + 2 < flat.length; i += 3) out.push([flat[i]!, flat[i + 1]!, flat[i + 2]!]);
  return out;
};

export type TapeTool = 'none' | 'ring' | 'linear' | 'edit' | 'attach';

/** The tool in hand, and what it has been given so far. */
export const tapes = {
  tool: 'none' as TapeTool,
  /** Places clicked: a ring's start and direction, or a linear tape's points. */
  places: [] as Vec3[],
  last: 0,
  /** The tape picked, by its line. */
  picked: null as number | null,
  /** The garment line picked to be tied: its piece and the point its edge starts at. */
  edge: null as { pattern: number; point: number } | null,
};

interface Tie {
  id: number;
  pattern: number;
  point: number;
  tape: number;
}

const tiesOf = (app: App): Tie[] => (app.state.garment as unknown as { design?: { ties?: Tie[] } }).design?.ties ?? [];
const tapeLines = (app: App) => skinLines(app).filter((l) => l.kind === 'tape');

export function setTapes(app: App, tool: TapeTool): void {
  tapes.tool = tapes.tool === tool ? 'none' : tool;
  tapes.places = [];
  tapes.edge = null;
  if (tapes.tool !== 'none') setDesign(app, { tool: 'none' });
  else app.setUi({});
}

export interface TapesLayer {
  node: SVGSVGElement;
  grab(ray: Ray): Hold | null | undefined;
  hover(ray: Ray): void;
  draw(): void;
}

export function tapesLayer(app: App, view: View3d, showCloth: () => boolean): TapesLayer {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('design-marks', 'tape-marks');
  let pointer: Vec3 | null = null;
  let preview: Vec3[] = [];

  const el = (name: string, attrs: Record<string, string | number>, text?: string): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    if (text !== undefined) e.textContent = text;
    return svg.appendChild(e);
  };
  const path = (points: Vec3[], cls: string, data: Record<string, string | number> = {}) => {
    let d = '';
    let pen = false;
    for (const p of points) {
      const [x, y, z] = view.project(p);
      if (z <= 0) {
        pen = false;
        continue;
      }
      d += `${pen ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`;
      pen = true;
    }
    if (d) el('path', { d, class: cls, ...data });
  };
  const dot = (p: Vec3, cls: string) => {
    const [x, y, z] = view.project(p);
    if (z > 0) el('circle', { cx: x.toFixed(1), cy: y.toFixed(1), r: 4, class: cls });
  };

  const draw = () => {
    svg.replaceChildren();
    if (tapes.tool === 'none' || !app.state.garment.avatar.visible) return;
    const tied = new Set(tiesOf(app).map((x) => x.tape));
    for (const l of tapeLines(app)) {
      const points = triples(l.path);
      if (l.closed && points.length > 1) points.push(points[0]!);
      path(points, l.line === tapes.picked ? 'design-picked' : tied.has(l.line) ? 'design-straight tape-tied' : 'design-guide', { 'data-tape': l.line });
      const mid = points[Math.floor(points.length / 2)];
      if (mid) {
        const [x, y, z] = view.project(mid);
        if (z > 0) el('text', { x: (x + 8).toFixed(1), y: (y - 8).toFixed(1), class: 'design-length' }, formatLength(app, l.length));
      }
    }
    tapes.places.forEach((p, i) => dot(p, `design-point placed${i === 0 ? ' first' : ''}`));
    if (tapes.tool === 'ring' && tapes.places.length === 1 && pointer) path([tapes.places[0]!, pointer], 'design-preview');
    if (preview.length > 1) path(preview, 'design-preview');
  };

  const skinAt = (ray: Ray) => ask<SkinHit>(app, 'skin.pick', rayArgs(ray));
  const placeOf = (hit: SkinHit): Vec3 => [hit.x!, hit.y!, hit.z!];
  const tapeAt = (ray: Ray): number | null => {
    const hit = skinAt(ray);
    if (!hit?.hit || !hit.line) return null;
    const line = tapeLines(app).find((l) => l.line === hit.line!.line);
    return line && hit.line.off < Math.max(6, 2 * NEAR_PX * view.scaleAt(placeOf(hit))) ? line.line : null;
  };

  const finishLinear = () => {
    const places = tapes.places;
    tapes.places = [];
    preview = [];
    if (places.length >= 2) {
      const made = app.run<{ lines: number[] }>('skin.draw', { places, kind: 'tape' });
      tapes.picked = made?.lines[0] ?? null;
    }
    draw();
  };

  const grab = (ray: Ray): Hold | null | undefined => {
    const tool = tapes.tool;
    if (tool === 'none') return undefined;
    if (tool === 'attach') {
      if (!tapes.edge) {
        // First the line of the garment.
        if (!app.state.cloth.built && !showCloth()) return null;
        const hit = ask<ClothHit>(app, 'draw.pick', rayArgs(ray));
        if (!hit?.hit || !hit.at) return null;
        const reach = Math.max(10, 2 * NEAR_PX * view.scaleAt(hit.at));
        const held = hit.line && hit.line.off < reach ? { pattern: hit.pattern!, point: hit.line.point } : hit.edge && hit.edge.off < reach ? { pattern: hit.pattern!, point: hit.edge.point } : null;
        if (!held) {
          app.say(t('tapes.pickLine'));
          return still;
        }
        tapes.edge = held;
        app.setUi({});
        return still;
      }
      // Then the tape.
      const tape = tapeAt(ray);
      if (tape === null) {
        app.say(t('tapes.pickTape'));
        return still;
      }
      app.run('skin.tie', { ...tapes.edge, tape });
      tapes.edge = null;
      tapes.picked = tape;
      app.setUi({});
      return still;
    }
    if (tool === 'edit') {
      tapes.picked = tapeAt(ray);
      app.setUi({});
      return tapes.picked === null ? null : still;
    }
    const hit = skinAt(ray);
    if (!hit?.hit) return null;
    const at = placeOf(hit);
    if (tool === 'ring') {
      if (tapes.places.length < 2) {
        // The direction with Shift held runs level round the body.
        const p: Vec3 = tapes.places.length === 1 && shift ? [at[0], tapes.places[0]![1], at[2]] : at;
        tapes.places.push(p);
        draw();
        return still;
      }
      const [a, b] = tapes.places as [Vec3, Vec3];
      tapes.places = [];
      const made = app.run<{ line: number }>('skin.ring', { x: a[0], y: a[1], z: a[2], to_x: b[0], to_y: b[1], to_z: b[2], kind: 'tape' });
      tapes.picked = made?.line ?? null;
      draw();
      return still;
    }
    // Linear: a point a click; twice on the same place ends it.
    const now = performance.now();
    const last = tapes.places[tapes.places.length - 1];
    if (last && now - tapes.last < 400) {
      const [lx, ly] = view.project(last);
      const [ax, ay] = view.project(at);
      if (Math.hypot(lx - ax, ly - ay) < NEAR_PX) {
        finishLinear();
        return still;
      }
    }
    tapes.places.push(at);
    tapes.last = now;
    draw();
    return still;
  };

  let shift = false;
  for (const type of ['keydown', 'keyup', 'pointerdown', 'pointermove'] as const) {
    window.addEventListener(type, (e) => (shift = e.shiftKey), { capture: true });
  }
  let hoverFrame = 0;
  const hover = (ray: Ray) => {
    if (tapes.tool !== 'ring' && tapes.tool !== 'linear') return;
    if (tapes.places.length === 0) return;
    window.cancelAnimationFrame(hoverFrame);
    hoverFrame = window.requestAnimationFrame(() => {
      const hit = skinAt(ray);
      pointer = hit?.hit ? placeOf(hit) : null;
      if (tapes.tool === 'linear' && pointer) {
        const got = ask<{ paths: number[][] }>(app, 'skin.preview', { places: [...tapes.places, pointer] });
        preview = got?.paths[0] ? triples(got.paths[0]) : [];
      } else preview = [];
      draw();
    });
  };

  window.addEventListener(
    'keydown',
    (e) => {
      if (tapes.tool === 'none' || isTyping(e)) return;
      let used = true;
      if (tapes.tool === 'linear' && e.key === 'Enter') finishLinear();
      else if ((e.key === 'Delete' || e.key === 'Backspace') && tapes.tool === 'edit' && tapes.picked !== null) {
        app.run('skin.delete', { lines: [tapes.picked] });
        tapes.picked = null;
      } else if ((e.key === 'Delete' || e.key === 'Backspace') && tapes.tool === 'attach' && tapes.edge) {
        app.run('skin.untie', tapes.edge);
        tapes.edge = null;
      } else if (e.key === 'Escape') {
        if (tapes.places.length || tapes.edge) {
          tapes.places = [];
          tapes.edge = null;
          preview = [];
        } else tapes.tool = 'none';
        app.setUi({});
      } else used = false;
      if (used) {
        e.preventDefault();
        e.stopImmediatePropagation();
        draw();
      }
    },
    { capture: true },
  );

  app.subscribe((change) => {
    if (change === 'frame') return;
    // One tool at a time in the fitting room.
    if (design.tool !== 'none' || app.ui.roomTool !== 'hand') tapes.tool = 'none';
    if (tapes.tool === 'none') {
      tapes.places = [];
      preview = [];
    }
    draw();
  });
  return { node: svg, grab, hover, draw };
}

/** The tools and the tapes, for the mannequin's panel. */
export function tapesPart(app: App): (Node | null)[] {
  const list = tapeLines(app);
  const ties = tiesOf(app);
  const name = (pattern: number) => app.state.garment.patterns.find((p) => p.id === pattern)?.name ?? '?';
  const tool = (key: Exclude<TapeTool, 'none'>) =>
    h('button', { class: 'chip', type: 'button', 'aria-pressed': String(tapes.tool === key), 'data-tape-tool': key, onclick: () => setTapes(app, key) }, t(`tapes.${key}`));
  const hint = tapes.tool === 'none' ? null : h('p', { class: 'muted', 'data-tape-hint': tapes.tool }, t(tapes.tool === 'attach' && tapes.edge ? 'tapes.hint.attachTape' : (`tapes.hint.${tapes.tool}` as const)));
  return [
    h('div', { class: 'row' }, tool('ring'), tool('linear'), tool('edit'), tool('attach')),
    hint,
    list.length
      ? h(
          'div',
          { class: 'design-list' },
          list.map((l) =>
            h(
              'div',
              { class: 'row', 'data-tape-row': l.line },
              h('button', { class: 'chip', type: 'button', 'aria-pressed': String(l.line === tapes.picked), onclick: () => ((tapes.picked = l.line), app.setUi({})) }, `${l.name} · ${formatLength(app, l.length)}`),
              button(t('common.delete'), () => app.run('skin.delete', { lines: [l.line] }), { icon: 'trash' }),
            ),
          ),
        )
      : h('p', { class: 'muted' }, t('tapes.none')),
    ...ties.map((tie) =>
      field(
        `${name(tie.pattern)} → ${list.find((l) => l.line === tie.tape)?.name ?? ''}`,
        button(t('tapes.detach'), () => app.run('skin.untie', { tie: tie.id })),
      ),
    ),
  ];
}
