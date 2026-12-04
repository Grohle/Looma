// What lies over the fitting room and follows it: the handle that moves and turns what is selected,
// the arrangement points, the measures with their lengths, the axes in the corner and the scale of
// the map. And what a click on the room does with the tools of these.

import type { App } from '../app';
import { iconButton } from '../controls';
import { h, setChildren } from '../dom';
import { CommandError } from '../engine';
import type { LegendData, MeasureData, PointOnBody, PointReading, RoomHit, Vec3 } from '../seeing';
import { t } from '../strings';
import { cameraFrame, type Hold, type Ray, type View3d } from '../view3d';
import { formatLength } from './inspector';
import { threadPaths } from '../wares';

const NS = 'http://www.w3.org/2000/svg';
const rayArgs = (ray: Ray) => ({ ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
const add = (a: Vec3, b: Vec3, k = 1): Vec3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const DEG = 180 / Math.PI;

/** Turns `v` about the unit axis `u`. */
function turned(v: Vec3, u: Vec3, degrees: number): Vec3 {
  const [s, c] = [Math.sin(degrees / DEG), Math.cos(degrees / DEG)];
  return add(add([v[0] * c, v[1] * c, v[2] * c], cross(u, v), s), u, dot(u, v) * (1 - c));
}

/** The axes of something turned by yaw, pitch and roll, as the engine counts them. */
export function axesOf(yaw: number, pitch: number, roll: number): [Vec3, Vec3, Vec3] {
  const [sy, cy, sp, cp, sr, cr] = [Math.sin(yaw / DEG), Math.cos(yaw / DEG), Math.sin(pitch / DEG), Math.cos(pitch / DEG), Math.sin(roll / DEG), Math.cos(roll / DEG)];
  return [
    [cy * cr + sy * sp * sr, cp * sr, -sy * cr + cy * sp * sr],
    [-cy * sr + sy * sp * cr, cp * cr, sy * sr + cy * sp * cr],
    [sy * cp, -sp, cy * cp],
  ];
}

/** The angles that give these axes: pitch, yaw and roll, as `view.section` takes them. */
export function anglesOf([x, y, z]: [Vec3, Vec3, Vec3]): Vec3 {
  const pitch = Math.asin(Math.max(-1, Math.min(1, -z[1])));
  if (Math.cos(pitch) < 1e-4) return [pitch * DEG, Math.atan2(-x[2], x[0]) * DEG, 0];
  return [pitch * DEG, Math.atan2(z[0], z[2]) * DEG, Math.atan2(x[1], y[1]) * DEG];
}

/** What the handle is holding, and how it is moved. */
interface Target {
  at: Vec3;
  axes: [Vec3, Vec3, Vec3];
  move(shift: Vec3, gesture: string): void;
  turn(axis: Vec3, degrees: number, gesture: string): void;
  done(): void;
}

export interface RoomOverlay {
  nodes: Element[];
  /** A press on the room with one of the tools here; undefined when the hand is in use. */
  grab(ray: Ray): Hold | null | undefined;
  hover(ray: Ray): void;
  /** Reads the measures and the map again and draws everything over the room. */
  refresh(): void;
}

export function roomOverlayLayer(app: App, view: View3d, showCloth: () => void): RoomOverlay {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('room-marks');
  const legend = h('div', { class: 'ov legend', hidden: true });
  const cube = document.createElementNS(NS, 'svg');
  const projection = h('button', { class: 'nav-button', type: 'button' });
  const home = h('button', { class: 'nav-button', type: 'button', onclick: () => app.run('view.reset-camera') }, '');
  const navigator = h('div', { class: 'ov navigator' }, cube, h('div', { class: 'nav-buttons' }, home, projection));

  let measures: MeasureData[] = [];
  let points: PointOnBody[] = [];
  let pointsFor = '';
  let reading: PointReading | null = null;
  let first: { at: Vec3; on: 'garment' | 'mannequin' } | null = null;
  let pointer: Vec3 | null = null;

  const el = (name: string, attrs: Record<string, string | number>, parent: Element = svg): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    parent.appendChild(e);
    return e;
  };
  const line = (from: Vec3, to: Vec3): string | null => {
    const [a, b] = [view.project(from), view.project(to)];
    return a[2] > 0 && b[2] > 0 ? `M${a[0].toFixed(1)} ${a[1].toFixed(1)}L${b[0].toFixed(1)} ${b[1].toFixed(1)}` : null;
  };
  const query = <T>(command: string, args: Record<string, unknown> = {}): T | null => {
    try {
      return app.engine.execute<T>(command, args);
    } catch (error) {
      if (!(error instanceof CommandError)) throw error;
      return null;
    }
  };

  // ---- what is held ---------------------------------------------------------------------------

  const target = (): Target | null => {
    const { garment: g, cloth, view: look, preferences } = app.state;
    const s = app.ui.selection;
    if (app.ui.draping) return null;
    const c = cameraFrame(view.camera);
    const screen: [Vec3, Vec3, Vec3] = [c.right, c.up, [-c.forward[0], -c.forward[1], -c.forward[2]]];
    const room: [Vec3, Vec3, Vec3] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
    const choose = (own: [Vec3, Vec3, Vec3]) => (preferences.axes === 'screen' ? screen : preferences.axes === 'piece' ? own : room);
    const args = (shift: Vec3) => ({ dx: shift[0], dy: shift[1], dz: shift[2] });
    const about = (u: Vec3, angle: number) => ({ ux: u[0], uy: u[1], uz: u[2], angle });
    if (s?.kind === 'pattern' && g.patterns.some((p) => p.id === s.id)) {
      const patterns = [s.id, ...app.ui.also];
      const at = view.middleOf(patterns);
      if (!at) return null;
      // Draped cloth is moved as it hangs; a piece that is not is moved where it starts.
      const draped = (cloth.seconds ?? 0) > 0;
      const p = g.patterns.find((x) => x.id === s.id)!.placement;
      const send = (extra: Record<string, unknown>, gesture: string) => {
        if (draped) query('cloth.move', { patterns, ...extra });
        else app.run('arrange.move', { patterns, ...extra, gesture }, true);
        showCloth();
      };
      return {
        at,
        axes: draped && preferences.axes === 'piece' ? room : choose(axesOf(p.yaw, p.pitch, p.roll)),
        move: (shift, gesture) => send(args(shift), gesture),
        turn: (u, angle, gesture) => send(about(u, angle), gesture),
        done: () => app.refresh(),
      };
    }
    const prop = s?.kind === 'prop' ? g.props.find((p) => p.id === s.id) : undefined;
    // While it is being tied, a click on it is a point of it, not a handle.
    if (prop && !prop.attach && !app.ui.ware.tying) {
      const send = (extra: Record<string, unknown>, gesture: string) => app.run('arrange.move', { objects: [prop.id], ...extra, gesture }, true);
      return { at: prop.origin, axes: choose(axesOf(prop.yaw, prop.pitch, prop.roll)), move: (shift, gesture) => send(args(shift), gesture), turn: (u, angle, gesture) => send(about(u, angle), gesture), done: () => app.refresh() };
    }
    if (look.section.on && look.section.frame && !s) {
      const [u, v, away] = look.draw.sectionAxes;
      return {
        at: look.section.at,
        axes: choose([u, away, v]),
        move: (shift) => {
          const [x, y, z] = add(app.state.view.section.at, shift);
          app.run('view.section', { x, y, z }, true);
        },
        turn: (axis, degrees) => {
          const now = app.state.view.draw.sectionAxes;
          const [x, z, y] = now.map((d) => turned(d, axis, degrees)) as [Vec3, Vec3, Vec3];
          const [turn_x, turn_y, turn_z] = anglesOf([x, y, z]);
          app.run('view.section', { turn_x, turn_y, turn_z }, true);
        },
        done: () => undefined,
      };
    }
    return null;
  };

  /** Follows the pointer from a press on a handle. `follow` gets the ray and answers with what to send. */
  const hold = (e: PointerEvent, held: Target, follow: (ray: Ray, gesture: string) => void) => {
    e.preventDefault();
    e.stopPropagation();
    const gesture = app.gesture();
    const move = (ev: PointerEvent) => follow(view.rayAt(ev.clientX, ev.clientY), gesture);
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
      dragging = false;
      held.done();
      view.requestDraw();
    };
    dragging = true;
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
  };
  let dragging = false;

  /** How far along an axis through `at` the ray passes nearest. */
  const along = (ray: Ray, at: Vec3, axis: Vec3): number => {
    const w = add(at, ray.origin, -1);
    const b = dot(axis, ray.direction);
    const d = 1 - b * b;
    return d < 1e-4 ? 0 : (b * dot(ray.direction, w) - dot(axis, w)) / d;
  };
  /** The angle of the point where the ray meets the plane of a ring, or null when it is seen edge on. */
  const angleOn = (ray: Ray, at: Vec3, axis: Vec3): number | null => {
    const k = dot(axis, ray.direction);
    if (Math.abs(k) < 0.02) return null;
    const p = add(add(ray.origin, ray.direction, dot(add(at, ray.origin, -1), axis) / k), at, -1);
    const u: Vec3 = Math.abs(axis[1]) < 0.9 ? cross([0, 1, 0], axis) : cross([1, 0, 0], axis);
    return Math.atan2(dot(p, cross(axis, u)), dot(p, u)) * DEG;
  };

  const drawGizmo = () => {
    const held = target();
    if (!held) return;
    // With what lies on the cloth in hand, the handles that move the cloth would be in the way.
    if (app.ui.tool === 'texture' || app.ui.tool === 'graphic') return;
    const mode = app.state.preferences.gizmo === 'one' ? 'both' : app.ui.gizmo;
    if (mode === 'select') return;
    const size = view.scaleAt(held.at);
    const group = el('g', { class: 'gizmo' });
    const names = app.state.preferences.axes === 'room' ? ['X', 'Y', 'Z'] : ['x', 'y', 'z'];
    if (mode !== 'move') {
      held.axes.forEach((axis, k) => {
        const u: Vec3 = held.axes[(k + 1) % 3]!;
        const v: Vec3 = held.axes[(k + 2) % 3]!;
        const ring = Array.from({ length: 49 }, (_, i) => view.project(add(add(held.at, u, Math.cos((i / 24) * Math.PI) * 62 * size), v, Math.sin((i / 24) * Math.PI) * 62 * size)));
        const d = `M${ring.map((p) => `${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join('L')}`;
        el('path', { d, class: 'gizmo-ring' }, group);
        const grip = el('path', { d, class: 'gizmo-grip', 'data-turn': k }, group);
        grip.addEventListener('pointerdown', (e) => {
          let last = angleOn(view.rayAt(e.clientX, e.clientY), held.at, axis);
          hold(e, held, (ray, gesture) => {
            const now = angleOn(ray, held.at, axis);
            if (now === null) return;
            const by = last === null ? 0 : ((((now - last + 180) % 360) + 360) % 360) - 180;
            last = now;
            if (by !== 0) held.turn(axis, by, gesture);
          });
        });
      });
    }
    if (mode !== 'rotate') {
      held.axes.forEach((axis, k) => {
        const tip = add(held.at, axis, 92 * size);
        const [a, b] = [view.project(held.at), view.project(tip)];
        const d = `M${a[0]} ${a[1]}L${b[0]} ${b[1]}`;
        el('path', { d, class: 'gizmo-arrow' }, group);
        el('circle', { cx: b[0], cy: b[1], r: 4, class: 'gizmo-tip' }, group);
        el('text', { x: b[0] + 8, y: b[1] + 4, class: 'gizmo-name' }, group).textContent = names[k]!;
        const grip = el('path', { d: `M${(a[0] * 2 + b[0]) / 3} ${(a[1] * 2 + b[1]) / 3}L${b[0]} ${b[1]}`, class: 'gizmo-grip', 'data-move': k }, group);
        grip.addEventListener('pointerdown', (e) => {
          let last = along(view.rayAt(e.clientX, e.clientY), held.at, axis);
          hold(e, held, (ray, gesture) => {
            const now = along(ray, held.at, axis);
            if (now !== last) held.move([axis[0] * (now - last), axis[1] * (now - last), axis[2] * (now - last)], gesture);
            last = now;
          });
        });
      });
      const c = view.project(held.at);
      const middle = el('rect', { x: c[0] - 8, y: c[1] - 8, width: 16, height: 16, class: 'gizmo-free', 'data-move': 'free' }, group);
      middle.addEventListener('pointerdown', (e) => {
        let last = view.onViewPlane(view.rayAt(e.clientX, e.clientY), held.at);
        hold(e, held, (ray, gesture) => {
          const now = view.onViewPlane(ray, held.at);
          held.move(add(now, last, -1), gesture);
          last = now;
        });
      });
    }
  };

  // ---- arrangement points ---------------------------------------------------------------------

  const drawPoints = () => {
    if (!app.state.view.show.points) return;
    const body = JSON.stringify(app.state.garment.avatar);
    if (body !== pointsFor) {
      points = query<{ points: PointOnBody[] }>('arrange.points')?.points ?? [];
      pointsFor = body;
    }
    const { forward } = cameraFrame(view.camera);
    const s = app.ui.selection;
    for (const p of points) {
      const at = view.project(p.at);
      // The points on the far side would be picked by mistake through the mannequin.
      if (at[2] <= 0 || dot(p.out, forward) > 0.25) continue;
      const dotEl = el('circle', { cx: at[0], cy: at[1], r: app.state.preferences.point_size / 2, class: `body-point${s?.kind === 'pattern' ? ' ready' : ''}`, 'data-point': p.point });
      el('title', {}, dotEl).textContent = app.label(p.name);
      dotEl.addEventListener('pointerdown', (e) => {
        e.stopPropagation();
        if (s?.kind !== 'pattern') {
          app.say(t('arrange.pickFirst'));
          return;
        }
        if (app.run('arrange.on-point', { pattern: s.id, point: p.point })) showCloth();
      });
    }
  };

  // ---- measures -------------------------------------------------------------------------------

  const label = (at: Vec3, text: string, chosen = false) => {
    const p = view.project(at);
    if (p[2] <= 0) return;
    const group = el('g', { class: `tape-label${chosen ? ' chosen' : ''}`, transform: `translate(${p[0].toFixed(1)} ${p[1].toFixed(1)})` });
    const words = el('text', { 'text-anchor': 'middle', y: 4 }, group);
    words.textContent = text;
    const width = text.length * 6.6 + 8;
    group.insertBefore(el('rect', { x: -width / 2, y: -9, width, height: 18, rx: 3 }, group), words);
  };
  const drawMeasures = () => {
    const look = app.state.view;
    if (look.show.measures) {
      for (const m of measures) {
        if (!m.shown || m.value === null || !m.path || !m.label) continue;
        const pts = Array.from({ length: m.path.length / 3 }, (_, i) => m.path!.slice(i * 3, i * 3 + 3) as Vec3);
        const d = pts.slice(1).map((p, i) => line(pts[i]!, p) ?? '').join('');
        const chosen = app.ui.measure === m.measure;
        el('path', { d, class: `tape${chosen ? ' chosen' : ''}` });
        if (m.marker > 0 && m.kind !== 'ring') {
          for (const end of [pts[0]!, pts[pts.length - 1]!]) {
            const p = view.project(end);
            el('rect', { x: p[0] - m.marker / 2, y: p[1] - m.marker / 2, width: m.marker, height: m.marker, class: 'tape-mark' });
          }
        }
        if (look.show.lengths && m.labelled !== false) label(m.label, formatLength(app, m.value), chosen);
        if (!chosen) continue;
        // The ends of the chosen one are taken to another place by dragging them.
        const ends: [Vec3, '' | 'to_'][] = m.kind === 'line' ? [[pts[0]!, ''], [pts[pts.length - 1]!, 'to_']] : [[m.kind === 'ring' ? m.label : pts[0]!, '']];
        for (const [at, side] of ends) {
          const p = view.project(at);
          const grip = el('circle', { cx: p[0], cy: p[1], r: 7, class: 'tape-end', 'data-end': side || 'from' });
          grip.addEventListener('pointerdown', (e) => {
            const nothing: Target = { at, axes: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move: () => undefined, turn: () => undefined, done: () => app.refresh() };
            hold(e, nothing, (ray) => {
              const hit = query<RoomHit>('room.pick', { ...rayArgs(ray), on: m.on });
              if (!hit?.hit) return;
              if (query('measure.update', { measure: m.measure, [`${side}x`]: hit.x, [`${side}y`]: hit.y, [`${side}z`]: hit.z })) refresh();
            });
          });
        }
      }
    }
    if (first && pointer) {
      const d = line(first.at, pointer);
      if (d) el('path', { d, class: 'tape chosen' });
    }
    if (reading?.hit) {
      const at: Vec3 = [reading.x, reading.y, reading.z];
      const p = view.project(at);
      el('circle', { cx: p[0], cy: p[1], r: 4, class: 'gizmo-tip' });
    }
  };

  // ---- the corner and the scale ---------------------------------------------------------------

  cube.setAttribute('viewBox', '-40 -40 80 80');
  cube.setAttribute('class', 'nav-cube');
  cube.addEventListener('pointerdown', (e) => {
    const start = [e.clientX, e.clientY];
    let last = start;
    let moved = false;
    const axis = (e.target as Element).getAttribute('data-axis');
    const move = (ev: PointerEvent) => {
      if (Math.hypot(ev.clientX - start[0]!, ev.clientY - start[1]!) > 3) moved = true;
      if (moved) view.orbit(ev.clientX - last[0]!, ev.clientY - last[1]!);
      last = [ev.clientX, ev.clientY];
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      if (moved) view.onCamera?.();
      // Let go outside the axes after a drag, the view stays as it was turned.
      else if (axis && ev.type === 'pointerup') app.run('view.turn-to', { axis });
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    e.preventDefault();
  });
  const drawNavigator = () => {
    navigator.hidden = !app.state.view.show.navigator;
    if (navigator.hidden) return;
    const { right, up, forward } = cameraFrame(view.camera);
    cube.replaceChildren();
    const ends = (['x', 'y', 'z'] as const).flatMap((name, k) =>
      [1, -1].map((side) => ({ name: side > 0 ? name : `-${name}`, main: side > 0, x: right[k]! * side * 28, y: -up[k]! * side * 28, near: -forward[k]! * side })),
    );
    ends.sort((a, b) => a.near - b.near);
    for (const e of ends) {
      if (e.main) el('path', { d: `M0 0L${e.x} ${e.y}`, class: 'nav-axis' }, cube);
      el('circle', { cx: e.x, cy: e.y, r: 8, class: e.main ? 'nav-end main' : 'nav-end', 'data-axis': e.name }, cube);
      // The far end of an axis is named only when it points at the viewer.
      if (e.main || e.near > 0.9) el('text', { x: e.x, y: e.y + 3.5, 'text-anchor': 'middle', class: e.main ? 'nav-name main' : 'nav-name' }, cube).textContent = e.name.toUpperCase();
    }
    const parallel = app.state.view.camera.parallel;
    projection.textContent = parallel ? '⊞' : '⟁';
    projection.title = t(parallel ? 'view.toPerspective' : 'view.toParallel');
    projection.setAttribute('aria-label', projection.title);
    projection.onclick = () => app.run('view.camera', { parallel: !parallel });
    home.textContent = '⌂';
    home.title = t('view.default');
    home.setAttribute('aria-label', home.title);
    cube.setAttribute('aria-label', t('view.axes'));
  };

  const drawLegend = () => {
    const look = app.state.view;
    const data = look.map.kind !== 'none' && look.show.legend && app.state.cloth.built ? query<LegendData>('map.read') : null;
    legend.hidden = !data;
    if (!data) return;
    const digits = (v: number) => v.toFixed(Math.abs(v) < 10 ? 1 : 0);
    const draped = (app.state.cloth.seconds ?? 0) > 0;
    setChildren(
      legend,
      h('strong', null, t(`map.${data.map as 'strain'}`)),
      [...data.steps]
        .sort((a, b) => (data.map === 'fit' ? data.steps.indexOf(b) - data.steps.indexOf(a) : 0))
        .map((s) =>
          h('div', { class: 'legend-step' }, h('span', { class: 'swatch', style: `background:${s.color}` }), h('span', null, s.class ? `${t(`fit.${s.class}`)} ${(s.share ?? 0).toFixed(1)} %` : `${digits(s.value ?? 0)} ${data.unit}`)),
        ),
      data.map === 'fit' ? null : h('div', { class: 'muted' }, t('map.most', { value: `${digits(data.most)} ${data.unit}` })),
      draped ? (data.fair ? null : h('div', { class: 'legend-point' }, t('map.rough'))) : h('div', { class: 'muted' }, t('map.drapeFirst')),
      reading?.hit
        ? h(
            'div',
            { class: 'legend-point' },
            h('div', null, t('map.direction', { direction: t(`map.${reading.direction}`) })),
            h('div', null, t('map.stretch', { value: reading.stretch.toFixed(1) })),
            h('div', null, t('map.force', { value: reading.force.toFixed(0) })),
            h('div', null, `${reading.stress.toFixed(0)} kPa · ${reading.pressure.toFixed(2)} kPa · ${reading.distance.toFixed(0)} mm`),
          )
        : null,
    );
  };

  const draw = () => {
    svg.replaceChildren();
    svg.setAttribute('viewBox', `0 0 ${Math.max(view.canvas.clientWidth, 1)} ${Math.max(view.canvas.clientHeight, 1)}`);
    drawMeasures();
    for (const d of threadPaths(app, line)) el('path', { d, class: 'tape ware-thread' });
    drawPoints();
    drawGizmo();
    drawNavigator();
  };
  // While a handle is dragged it must stay: the one under the pointer is the one that moves.
  view.onDraw = () => {
    if (!dragging || !svg.querySelector('.gizmo')) draw();
  };

  const refresh = () => {
    measures = query<{ measures: MeasureData[] }>('measure.list')?.measures ?? [];
    app.measures = measures;
    if (app.state.view.map.kind === 'none') reading = null;
    drawLegend();
    draw();
  };

  // ---- tools ----------------------------------------------------------------------------------

  /** With Shift held, the second end of a measure goes in steps of 45 degrees from the first. */
  let shift = false;
  for (const type of ['keydown', 'keyup', 'pointerdown', 'pointermove'] as const) window.addEventListener(type, (e) => (shift = e.shiftKey), { capture: true });
  const straighten = (ray: Ray): Ray => {
    if (!shift || !first) return ray;
    const [a, b] = [view.project(first.at), view.project(add(ray.origin, ray.direction, 1000))];
    const angle = (Math.round(Math.atan2(b[1] - a[1], b[0] - a[0]) / (Math.PI / 4)) * Math.PI) / 4;
    const length = (b[0] - a[0]) * Math.cos(angle) + (b[1] - a[1]) * Math.sin(angle);
    const r = view.canvas.getBoundingClientRect();
    return view.rayAt(r.left + a[0] + Math.cos(angle) * length, r.top + a[1] + Math.sin(angle) * length);
  };
  const still: Hold = { move: () => undefined, end: () => undefined };
  const grab = (ray: Ray): Hold | null | undefined => {
    const tool = app.ui.roomTool;
    if (tool === 'hand' || tool === 'pin' || tool === 'tack') return undefined;
    if (tool === 'probe') {
      reading = query<PointReading>('map.at', rayArgs(ray));
      if (!reading?.hit) return null;
      drawLegend();
      draw();
      return still;
    }
    if (tool === 'place') {
      const s = app.ui.selection;
      const what = s?.kind === 'pattern' ? { pattern: s.id } : s?.kind === 'prop' ? { object: s.id } : null;
      if (!what) {
        app.say(t('arrange.pickFirst'));
        return still;
      }
      // Picking the piece itself would stand it on its own cloth.
      const hit = query<RoomHit>('room.pick', { ...rayArgs(ray), ...(s?.kind === 'pattern' ? { except: s.id } : {}) });
      if (!hit?.hit || !hit.normal) return null;
      app.run('arrange.at', { ...what, x: hit.x, y: hit.y, z: hit.z, nx: hit.normal[0], ny: hit.normal[1], nz: hit.normal[2], gesture: placing });
      placing = app.gesture();
      app.setUi({ roomTool: 'hand' });
      return still;
    }
    const on = first?.on ?? app.ui.measureOn;
    const hit = query<RoomHit>('room.pick', { ...rayArgs(straighten(ray)), on });
    if (!hit?.hit) return null;
    const at = { x: hit.x, y: hit.y, z: hit.z, on };
    const how = app.ui.measureHow;
    let made: MeasureData | null = null;
    if (tool === 'ring') made = app.run<MeasureData>('measure.ring', { ...at, how: how === 'straight' ? 'taut' : how });
    else if (tool === 'height') made = app.run<MeasureData>('measure.height', at);
    else if (!first) {
      first = { at: [hit.x!, hit.y!, hit.z!], on };
      pointer = first.at;
      return still;
    } else {
      const from = first.at;
      first = null;
      made = app.run<MeasureData>('measure.line', { x: from[0], y: from[1], z: from[2], to_x: hit.x, to_y: hit.y, to_z: hit.z, on, how });
    }
    if (made) app.setUi({ measure: made.measure });
    refresh();
    return still;
  };
  let placing = app.gesture();
  const hover = (ray: Ray) => {
    if (first) {
      const to = straighten(ray);
      const hit = query<RoomHit>('room.pick', { ...rayArgs(to), on: first.on });
      pointer = hit?.hit ? [hit.x!, hit.y!, hit.z!] : view.onViewPlane(to, first.at);
      draw();
    } else if (app.ui.roomTool === 'place') {
      const s = app.ui.selection;
      const what = s?.kind === 'pattern' ? { pattern: s.id } : s?.kind === 'prop' ? { object: s.id } : null;
      const hit = what ? query<RoomHit>('room.pick', { ...rayArgs(ray), ...(s?.kind === 'pattern' ? { except: s.id } : {}) }) : null;
      if (!what || !hit?.hit || !hit.normal) return;
      app.run('arrange.at', { ...what, x: hit.x, y: hit.y, z: hit.z, nx: hit.normal[0], ny: hit.normal[1], nz: hit.normal[2], gesture: placing }, true);
      showCloth();
    }
  };

  app.subscribe((change) => {
    if (change === 'ui' && app.ui.roomTool !== 'line') first = null;
    if (change !== 'frame') refresh();
  });
  return { nodes: [svg, navigator, legend], grab, hover, refresh };
}

/** The button that opens one of the cards over the room. */
export function cardButton(app: App, card: 'view' | 'map' | 'measures' | 'arrange' | 'design', name: Parameters<typeof iconButton>[0], label: string): HTMLButtonElement {
  return iconButton(name, label, () => app.setUi({ roomCard: app.ui.roomCard === card ? null : card }), { pressed: app.ui.roomCard === card, size: 20 });
}
