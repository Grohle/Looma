// What the wind puts over the fitting room: a marker for each controller, taken to move it, its rim
// dragged to size the region it reaches, and its arrow turned to say which way a planar wind blows.

import { type App } from '../app';
import type { WindData } from '../engine';
import { t } from '../strings';
import type { View3d, Ray } from '../view3d';
import { pointing } from '../wind';
import { menu } from './chrome';

const NS = 'http://www.w3.org/2000/svg';
/** How far the arrow that says which way a planar wind blows reaches, in millimetres. */
const ARM = 420;

export interface WindRoom {
  node: Node;
  /** Puts the marks where they are seen now. */
  draw: () => void;
}

export function windRoom(app: App, view: View3d): WindRoom {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('room-marks', 'wind-marks');

  const el = (name: string, attrs: Record<string, string | number>, parent: Element = svg): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    parent.appendChild(e);
    return e;
  };

  /** Follows the pointer from a press to its release, as one undo step. */
  const drag = (e: PointerEvent, move: (ray: Ray, gesture: string) => void) => {
    e.preventDefault();
    e.stopPropagation();
    const gesture = app.gesture();
    const go = (ev: PointerEvent) => move(view.rayAt(ev.clientX, ev.clientY), gesture);
    const end = () => {
      window.removeEventListener('pointermove', go);
      window.removeEventListener('pointerup', end);
      window.removeEventListener('pointercancel', end);
    };
    window.addEventListener('pointermove', go);
    window.addEventListener('pointerup', end);
    window.addEventListener('pointercancel', end);
  };

  const drawWind = (w: WindData) => {
    const at = [w.x, w.y, w.z] as [number, number, number];
    const p = view.project(at);
    if (p[2] <= 0) return;
    const chosen = app.ui.selection?.kind === 'wind' && app.ui.selection.id === w.id;
    const g = el('g', { class: `wind${chosen ? ' chosen' : ''}${w.on ? '' : ' off'}` });
    let rim: number | null = null;
    if (w.reach !== null) {
      // The region the wind reaches, drawn at once at whatever size it is (scaleAt is millimetres a pixel).
      rim = Math.max(12, w.reach / view.scaleAt(at));
      el('circle', { class: 'wind-ring', cx: p[0], cy: p[1], r: rim }, g);
    }
    const body = el('circle', { class: 'wind-body', cx: p[0], cy: p[1], r: 9 }, g);
    body.addEventListener('pointerdown', (e) => {
      const ev = e as PointerEvent;
      app.select({ kind: 'wind', id: w.id });
      draw();
      if (ev.button !== 0) return;
      const from = view.onViewPlane(view.rayAt(ev.clientX, ev.clientY), at);
      drag(ev, (ray, gesture) => {
        const to = view.onViewPlane(ray, at);
        app.run('wind.update', { wind: w.id, x: w.x + to[0] - from[0], y: w.y + to[1] - from[1], z: w.z + to[2] - from[2], gesture }, true);
      });
    });
    body.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      const all = app.state.garment.wind;
      menu(body as unknown as HTMLElement, [
        { label: t(w.on ? 'wind.on' : 'wind.off'), run: () => app.run('wind.update', { wind: w.id, on: !w.on }) },
        { label: t('wind.duplicate'), run: () => {
          const made = app.run<{ wind: number }>('wind.duplicate', { wind: w.id });
          if (made) app.select({ kind: 'wind', id: made.wind });
        } },
        { label: t('wind.delete'), run: () => app.run('wind.delete', { winds: [w.id] }) },
        { label: t('wind.deleteAll', { count: all.length }), run: () => app.run('wind.delete', { winds: all.map((x) => x.id) }) },
      ]);
    });
    if (w.kind === 'planar') {
      // The arrow says which way it blows; its end turns it.
      const d = pointing(w);
      const tip: [number, number, number] = [at[0] + d[0] * ARM, at[1] + d[1] * ARM, at[2] + d[2] * ARM];
      const q = view.project(tip);
      if (q[2] > 0) {
        el('path', { class: 'wind-line', d: `M${p[0]} ${p[1]}L${q[0]} ${q[1]}` }, g);
        const end = el('circle', { class: 'wind-turn', cx: q[0], cy: q[1], r: 7 }, g);
        end.addEventListener('pointerdown', (e) =>
          drag(e as PointerEvent, (ray, gesture) => {
            const to = view.onViewPlane(ray, tip);
            const v = [0, 1, 2].map((k) => to[k]! - at[k]!);
            const length = Math.hypot(v[0]!, v[1]!, v[2]!) || 1;
            app.run('wind.update', { wind: w.id, turn: (((Math.atan2(v[0]!, v[2]!) * 180) / Math.PI + 360) % 360), tilt: (Math.asin(v[1]! / length) * 180) / Math.PI, gesture }, true);
          }),
        );
      }
    }
    if (rim !== null) {
      // The rim is taken to size the region the wind reaches.
      const [rx, ry] = [p[0] + rim * Math.SQRT1_2, p[1] - rim * Math.SQRT1_2];
      const grip = el('circle', { class: 'wind-grip', cx: rx, cy: ry, r: 7 }, g);
      grip.addEventListener('pointerdown', (e) =>
        drag(e as PointerEvent, (ray, gesture) => {
          const to = view.onViewPlane(ray, at);
          const reach = Math.hypot(to[0] - at[0], to[1] - at[1], to[2] - at[2]);
          app.run('wind.update', { wind: w.id, reach: Math.max(50, Math.min(100000, reach)), gesture }, true);
        }),
      );
    }
    el('text', { class: 'wind-name', x: p[0] + 13, y: p[1] + 4 }, g).textContent = w.name;
  };

  const draw = () => {
    svg.replaceChildren();
    for (const w of app.state.garment.wind) drawWind(w);
  };
  return { node: svg, draw };
}
