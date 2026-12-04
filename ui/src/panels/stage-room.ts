// What the final render, the timeline and the remarks put over the fitting room: the lights as things one
// takes and turns, the path and the body of the camera that is animated, and what people said of the cloth.

import type { App } from '../app';
import { button } from '../controls';
import { h, setChildren } from '../dom';
import type { Vec3 } from '../seeing';
import type { LightData } from '../stage';
import { t } from '../strings';
import type { Ray, View3d } from '../view3d';
import { menu } from './chrome';

const NS = 'http://www.w3.org/2000/svg';
const rad = (a: number) => (a * Math.PI) / 180;
const ARM = 420;

export interface StageRoom {
  nodes: Node[];
  /** A click of the room while a remark is being made; `true` when it was one. */
  click: (ray: Ray) => boolean;
  /** Puts the marks where they are seen now. */
  draw: () => void;
  /** Asks the engine again where they are. */
  refresh: () => void;
}

export function pointing(l: LightData): Vec3 {
  const [a, b] = [rad(l.turn), rad(l.tilt)];
  return [Math.sin(a) * Math.cos(b), Math.sin(b), Math.cos(a) * Math.cos(b)];
}

export function stageRoom(app: App, view: View3d, light: () => number, choose: (id: number) => void): StageRoom {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('room-marks', 'stage-marks');
  const box = h('div', { class: 'remark-box', hidden: true });
  let path: number[] = [];
  let lines: { id: number; line: number[] }[] = [];
  let draft: [number, number, number][] = [];
  let curved = false;
  let hidden = new Set<number>();

  const el = (name: string, attrs: Record<string, string | number>, parent: Element = svg): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    parent.appendChild(e);
    return e;
  };
  const to2d = (points: number[]): [number, number][] | null => {
    const out: [number, number][] = [];
    for (let i = 0; i + 2 < points.length; i += 3) {
      const p = view.project([points[i]!, points[i + 1]!, points[i + 2]!]);
      if (p[2] <= 0) return null;
      out.push([p[0], p[1]]);
    }
    return out;
  };
  /** The parts of a line that lie in front of the camera, each as points on the screen. */
  const runs = (points: number[]): [number, number][][] => {
    const all: [number, number][][] = [[]];
    for (let i = 0; i + 2 < points.length; i += 3) {
      const p = view.project([points[i]!, points[i + 1]!, points[i + 2]!]);
      if (p[2] > 50) all[all.length - 1]!.push([p[0], p[1]]);
      else if (all[all.length - 1]!.length > 0) all.push([]);
    }
    return all.filter((r) => r.length > 1);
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

  const drawLight = (l: LightData) => {
    const at: Vec3 = l.kind === 'directional' ? [-pointing(l)[0] * 1400, 1200 - pointing(l)[1] * 1400, -pointing(l)[2] * 1400] : [l.x, l.y, l.z];
    const p = view.project(at);
    if (p[2] <= 0) return;
    const on = l.id === light();
    const g = el('g', { class: `lamp${on ? ' chosen' : ''}${l.on ? '' : ' off'}` });
    const d = pointing(l);
    const tip: Vec3 = [at[0] + d[0] * ARM, at[1] + d[1] * ARM, at[2] + d[2] * ARM];
    const q = view.project(tip);
    if (l.kind !== 'sphere' && q[2] > 0) el('path', { class: 'lamp-line', d: `M${p[0]} ${p[1]}L${q[0]} ${q[1]}` }, g);
    if (l.kind === 'rectangle') {
      const x: Vec3 = [Math.cos(rad(l.turn)), 0, -Math.sin(rad(l.turn))];
      const y: Vec3 = [d[1] * x[2] - d[2] * x[1], d[2] * x[0] - d[0] * x[2], d[0] * x[1] - d[1] * x[0]];
      const corner = (a: number, b: number) => [0, 1, 2].map((k) => at[k]! + (x[k]! * a * l.width + y[k]! * b * l.height) / 2);
      const c = to2d([corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)].flat());
      if (c) el('path', { class: 'lamp-line', d: `M${c.map((v) => v.join(' ')).join('L')}Z` }, g);
    }
    const grip = el('circle', { class: 'lamp-body', cx: p[0], cy: p[1], r: l.kind === 'sphere' ? Math.max(8, l.radius / view.scaleAt(at)) : 9 }, g);
    grip.addEventListener('pointerdown', (e) => {
      const ev = e as PointerEvent;
      choose(l.id);
      if (l.kind === 'directional' || ev.button !== 0) return;
      const from = view.onViewPlane(view.rayAt(ev.clientX, ev.clientY), at);
      drag(ev, (ray, gesture) => {
        const to = view.onViewPlane(ray, at);
        app.run('light.update', { light: l.id, x: at[0] + to[0] - from[0], y: at[1] + to[1] - from[1], z: at[2] + to[2] - from[2], gesture }, true);
      });
    });
    grip.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      const all = app.state.garment.stage.lighting;
      menu(grip as unknown as HTMLElement, [
        { label: t(l.on ? 'light.off' : 'light.on'), run: () => app.run('light.update', { light: l.id, on: !l.on }) },
        { label: t('light.hide'), run: () => app.run('light.update', { light: l.id, shown: false }) },
        { label: t('light.showAll'), run: () => app.run('light.show-all') },
        { label: t('light.delete'), run: () => app.run('light.delete', { lights: [l.id] }) },
        { label: t('light.deleteAll', { count: all.length }), run: () => app.run('light.delete', { lights: all.map((x) => x.id) }) },
      ]);
    });
    if (on && l.kind !== 'sphere' && q[2] > 0) {
      // The end of its line turns it.
      const end = el('circle', { class: 'lamp-turn', cx: q[0], cy: q[1], r: 7 }, g);
      end.addEventListener('pointerdown', (e) =>
        drag(e as PointerEvent, (ray, gesture) => {
          const to = view.onViewPlane(ray, tip);
          const v = [0, 1, 2].map((k) => to[k]! - at[k]!);
          const length = Math.hypot(v[0]!, v[1]!, v[2]!) || 1;
          app.run('light.update', { light: l.id, turn: (((Math.atan2(v[0]!, v[2]!) * 180) / Math.PI) + 360) % 360, tilt: (Math.asin(v[1]! / length) * 180) / Math.PI, gesture }, true);
        }),
      );
    }
    el('text', { class: 'lamp-name', x: p[0] + 13, y: p[1] + 4 }, g).textContent = l.name;
  };

  const draw = () => {
    svg.replaceChildren();
    const s = app.state.garment.stage;
    if (app.ui.layout === 'render' && app.ui.lamps) s.lighting.filter((l) => l.shown && l.kind !== 'dome').forEach(drawLight);
    if (app.ui.timeline && app.ui.cameraPath) {
      for (const p of runs(path)) el('path', { class: 'lamp-line', d: `M${p.map((v) => v.join(' ')).join('L')}` });
    }
    for (const r of app.ui.remarks ? lines : []) {
      const data = s.remarks.find((x) => x.id === r.id);
      const p = to2d(r.line);
      if (!data || !p || p.length === 0 || hidden.has(r.id)) continue;
      const g = el('g', { class: 'remark' });
      if (p.length > 1) el('path', { class: 'remark-line', d: `M${p.map((v) => v.join(' ')).join('L')}${data.closed ? 'Z' : ''}` }, g);
      const at = p[0]!;
      const pin = el('circle', { class: 'remark-pin', cx: at[0], cy: at[1], r: 8 }, g);
      el('text', { class: 'remark-number', x: at[0], y: at[1] + 4 }, g).textContent = String(s.remarks.indexOf(data) + 1);
      // A click opens it to be written again; a drag moves the whole remark over the cloth.
      pin.addEventListener('pointerdown', (e) => {
        e.stopPropagation();
        e.preventDefault();
        const ev = e as PointerEvent;
        const [sx, sy] = [ev.clientX, ev.clientY];
        let moved = false;
        const go = (m: PointerEvent) => {
          const [dx, dy] = [m.clientX - sx, m.clientY - sy];
          moved ||= Math.hypot(dx, dy) > 4;
          if (moved) g.setAttribute('transform', `translate(${dx} ${dy})`);
        };
        const up = (m: PointerEvent) => {
          window.removeEventListener('pointermove', go);
          window.removeEventListener('pointerup', up);
          if (!moved) return edit(data.id, at);
          shift(data, r.line, m.clientX - sx, m.clientY - sy);
        };
        window.addEventListener('pointermove', go);
        window.addEventListener('pointerup', up);
      });
      if (data.text) el('text', { class: 'lamp-name', x: at[0] + 13, y: at[1] + 4 }, g).textContent = data.text.split('\n')[0]!.slice(0, 48);
    }
    if (draft.length > 0) {
      const p = draft.map((d) => view.project([d[0], d[1], d[2]]));
      el('path', { class: 'remark-line', d: `M${p.map((v) => `${v[0]} ${v[1]}`).join('L')}` });
      // Clicks go through to the cloth: the first point is clicked again to close the line.
      p.forEach((v) => el('circle', { class: 'remark-pin remark-draft', cx: v[0], cy: v[1], r: 4 }));
    }
  };

  // ---- remarks --------------------------------------------------------------------------------------
  /** The places of the line being drawn, as pieces and points on them. */
  let places: string[] = [];
  const edit = (id: number, at: [number, number]) => {
    const r = app.state.garment.stage.remarks.find((x) => x.id === id);
    if (!r) return;
    write(at, r.text, (text) => (text ? app.run('remark.update', { remark: id, text }) : null), () => app.run('remark.delete', { remark: id }));
  };
  const write = (at: [number, number], text: string, done: (text: string) => void, remove: (() => void) | null) => {
    const area = h('textarea', { class: 'text-input', rows: 3, maxlength: 2000, 'aria-label': t('remark.text') });
    area.value = text;
    const close = () => (box.hidden = true);
    setChildren(box, area, h('div', { class: 'row row-end' }, remove ? button(t('remark.delete'), () => { remove(); close(); }, { icon: 'trash' }) : null, button(t('common.cancel'), close), button(t('common.ok'), () => { done(area.value.trim()); close(); }, { primary: true })));
    box.hidden = false;
    const w = view.canvas.clientWidth;
    box.setAttribute('style', `left:${Math.max(8, Math.min(w - 268, at[0] + 12))}px;top:${Math.max(8, Math.min(view.canvas.clientHeight - 150, at[1] + 12))}px`);
    area.focus();
  };
  /** Moves every place of a remark by as much on the screen, onto the cloth found there. */
  const shift = (data: { id: number; places: [number, number, number][]; curved: boolean }, line: number[], dx: number, dy: number) => {
    const box = view.canvas.getBoundingClientRect();
    const places = data.places.map((old, i) => {
      const k = (data.curved && data.places.length > 2 ? i * 8 : i) * 3;
      const p = view.project([line[k]!, line[k + 1]!, line[k + 2]!]);
      const ray = view.rayAt(box.left + p[0] + dx, box.top + p[1] + dy);
      const hit = app.engine.execute<{ hit: boolean; pattern: number; u: number; v: number }>('sim.pick', { ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
      return hit.hit ? `${hit.pattern} ${hit.u.toFixed(2)} ${hit.v.toFixed(2)}` : `${old[0]} ${old[1]} ${old[2]}`;
    });
    app.run('remark.update', { remark: data.id, places: places.join('; ') });
  };
  const click = (ray: Ray): boolean => {
    const tool = app.ui.roomTool;
    if (tool !== 'note' && tool !== 'sketch') return false;
    const hit = app.engine.execute<{ hit: boolean; pattern: number; x: number; y: number; z: number; u: number; v: number }>('sim.pick', { ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
    // Off the cloth the room turns as it always does.
    if (!hit.hit) return false;
    const place = `${hit.pattern} ${hit.u.toFixed(2)} ${hit.v.toFixed(2)}`;
    if (tool === 'note') {
      const p = view.project([hit.x, hit.y, hit.z]);
      write([p[0], p[1]], '', (text) => text && app.run('remark.add', { places: place, text }), null);
      return true;
    }
    const first = draft[0];
    const now = view.project([hit.x, hit.y, hit.z]);
    const near = first ? view.project([first[0], first[1], first[2]]) : null;
    const closes = near && places.length > 2 && Math.hypot(near[0] - now[0], near[1] - now[1]) < 12;
    if (closes) return finish(true), true;
    draft.push([hit.x, hit.y, hit.z]);
    places.push(place);
    draw();
    return true;
  };
  const finish = (closed: boolean) => {
    if (places.length > 1) app.run('remark.add', { places: places.join('; '), closed, curved });
    draft = [];
    places = [];
    curved = false;
    draw();
  };
  view.canvas.addEventListener('dblclick', () => app.ui.roomTool === 'sketch' && finish(false));
  // A right click on the mannequin, not a drag of the right button (which moves the view): its menu.
  let pressed: [number, number] | null = null;
  view.canvas.addEventListener('pointerdown', (e) => {
    pressed = e.button === 2 ? [e.clientX, e.clientY] : null;
  });
  view.canvas.addEventListener('pointerup', (e) => {
    const from = pressed;
    pressed = null;
    if (e.button !== 2 || !from || Math.hypot(e.clientX - from[0], e.clientY - from[1]) > 4) return;
    const ray = view.rayAt(e.clientX, e.clientY);
    const hit = app.engine.execute<{ hit: boolean; on?: string }>('room.pick', { ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
    if (!hit.hit || hit.on !== 'mannequin') return;
    const where = h('span', { style: `position:fixed;left:${e.clientX}px;top:${e.clientY}px` });
    document.body.appendChild(where);
    menu(where, [{ label: t('room.hideMannequin'), run: () => app.run('view.show', { mannequin: false }) }]);
    where.remove();
  });
  window.addEventListener('keydown', (e) => {
    const tool = app.ui.roomTool;
    if ((tool !== 'sketch' && tool !== 'note') || box.contains(e.target as Node) || (e.target as HTMLElement).closest?.('input, textarea, select')) return;
    if (e.key === 'Escape' && draft.length === 0) return app.setUi({ roomTool: 'hand' });
    if (tool !== 'sketch') return;
    if (e.key === 'Control') curved = true;
    if (e.key === 'Enter') finish(false);
    if (e.key === 'Escape') {
      draft = [];
      places = [];
      curved = false;
      draw();
    }
  });

  const refresh = () => {
    if (app.ui.timeline && app.ui.cameraPath) path = app.engine.execute<{ path: number[] }>('timeline.path').path;
    lines = app.ui.remarks && app.state.garment.stage.remarks.length > 0 ? app.engine.execute<{ remarks: typeof lines }>('remark.list').remarks : [];
    hidden = new Set(app.state.garment.stage.remarks.filter((r) => r.places.some((p) => app.state.view.hidden.includes(p[0]))).map((r) => r.id));
    draw();
  };
  return { nodes: [svg, box], click, draw, refresh };
}

