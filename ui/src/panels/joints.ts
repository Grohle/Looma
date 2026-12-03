// The mannequin's joints over the fitting room: a mark for each, the rings that turn the one in hand,
// and what dragging them does.

import type { App } from '../app';
import { type JointData, jointsOf, reachFor, ANGLES, type Vec3 } from '../mannequin';
import type { View3d } from '../view3d';

const NS = 'http://www.w3.org/2000/svg';
const add = (a: Vec3, b: Vec3, k = 1): Vec3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: Vec3): Vec3 => add([0, 0, 0], a, 1 / (Math.hypot(...a) || 1));
const isFinger = (key: string) => /thumb|index|middle|ring|little/.test(key);

export interface JointsLayer {
  node: SVGSVGElement;
  /** Reads where the joints are and draws them. */
  refresh(): void;
  /** Draws them again as the camera sees them now. */
  draw(): void;
}

export function jointsLayer(app: App, view: View3d): JointsLayer {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('joints');
  let joints: JointData[] = [];

  const el = (name: string, attrs: Record<string, string | number>): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    return svg.appendChild(e);
  };
  /** Follows the pointer until it is let go. */
  const drag = (e: PointerEvent, move: (e: PointerEvent) => void) => {
    e.preventDefault();
    e.stopPropagation();
    const end = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', end);
      window.removeEventListener('pointercancel', end);
      draw();
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', end);
    window.addEventListener('pointercancel', end);
  };

  const dragJoint = (e: PointerEvent, joint: JointData) => {
    const gesture = app.gesture();
    const from: [number, number] = [e.clientX, e.clientY];
    const start = view.onViewPlane(view.rayAt(...from), joint.at);
    let away = false;
    if (app.ui.posing.joint !== joint.key) app.setUi({ posing: { ...app.ui.posing, joint: joint.key } });
    drag(e, (now) => {
      // A click picks the joint; it moves only once the pointer does.
      away ||= Math.hypot(now.clientX - from[0], now.clientY - from[1]) > 4;
      if (!away) return;
      const p = view.onViewPlane(view.rayAt(now.clientX, now.clientY), joint.at);
      reachFor(app, joint.key, add(joint.at, add(p, start, -1)), joints, gesture);
    });
  };

  const dragRing = (e: PointerEvent, joint: JointData, k: number) => {
    const gesture = app.gesture();
    const project = (p: Vec3) => view.project(p);
    const [cx, cy] = project(joint.at);
    const axis = joint.axes[k]!;
    // Seen from the front the ring is a wheel; seen on edge it is pulled along, like a rope over a pulley.
    const toEye = unit(add(view.rayAt(e.clientX, e.clientY).origin, joint.at, -1));
    const faced = dot(axis, toEye);
    const wheel = Math.abs(faced) > 0.25;
    const along = unit(cross(axis, toEye));
    const [ax, ay] = project(add(joint.at, along, 60));
    const way: [number, number] = [(ax - cx) / (Math.hypot(ax - cx, ay - cy) || 1), (ay - cy) / (Math.hypot(ax - cx, ay - cy) || 1)];
    const box = view.canvas.getBoundingClientRect();
    const angleAt = (p: PointerEvent) => Math.atan2(p.clientY - box.top - cy, p.clientX - box.left - cx);
    let last = angleAt(e);
    let total = 0;
    let before: [number, number] = [e.clientX, e.clientY];
    drag(e, (now) => {
      if (wheel) {
        const a = angleAt(now);
        let step = a - last;
        if (step > Math.PI) step -= 2 * Math.PI;
        if (step < -Math.PI) step += 2 * Math.PI;
        last = a;
        // With y going down the screen, angles grow clockwise; a turn about an axis that comes towards
        // the eye is positive the other way.
        total += (step * 180) / Math.PI / (faced > 0 ? -1 : 1);
      } else {
        // The near side of the ring goes with the pointer.
        total += ((now.clientX - before[0]) * way[0] + (now.clientY - before[1]) * way[1]) * 0.7;
        before = [now.clientX, now.clientY];
      }
      app.run('avatar.joint', { joint: joint.key, [ANGLES[k]!]: joint.turn[k]! + total, symmetric: app.ui.posing.symmetric, gesture }, true);
    });
  };

  function draw(): void {
    const p = app.ui.posing;
    svg.replaceChildren();
    if (!p.on || joints.length === 0 || !app.state.garment.avatar.visible) return;
    const project = (p: Vec3) => view.project(p);
    const chosen = joints.find((j) => j.key === p.joint);
    const seen = new Map(joints.map((j) => [j.key, project(j.at)]));
    for (const j of joints) {
      const a = seen.get(j.key)!;
      const b = j.parent && seen.get(j.parent);
      if (b) el('line', { class: 'bone', x1: a[0], y1: a[1], x2: b[0], y2: b[1] });
    }
    if (chosen) {
        // As large on the screen whatever the distance.
      const radius = (isFinger(chosen.key) ? 34 : 62) * view.scaleAt(chosen.at);
      chosen.axes.forEach((axis, k) => {
        if (chosen.limits[k]![0] === chosen.limits[k]![1]) return;
        const side = unit(cross(axis, Math.abs(axis[0]) < 0.8 ? [1, 0, 0] : [0, 0, 1]));
        const up = cross(axis, side);
        const points = Array.from({ length: 49 }, (_, i) => {
          const t = (i / 48) * 2 * Math.PI;
          return project(add(add(chosen.at, side, Math.cos(t) * radius), up, Math.sin(t) * radius)).slice(0, 2).join(',');
        }).join(' ');
        el('polyline', { class: `ring ring-${ANGLES[k]}`, points });
        // What is grabbed is wider than what is seen.
        const grip = el('polyline', { class: 'ring-grip', points, 'data-ring': ANGLES[k]! });
        grip.addEventListener('pointerdown', (e) => dragRing(e, chosen, k));
      });
    }
    // Over the rings, so a joint in hand can be dragged again; the further ones first, under the nearer.
    for (const j of [...joints].sort((a, b) => seen.get(b.key)![2] - seen.get(a.key)![2])) {
      const [x, y] = seen.get(j.key)!;
      const held = p.hold.includes(j.key);
      const still = p.still.includes(j.key);
      const r = (p.size / 2) * (isFinger(j.key) ? 0.55 : j.key === 'hips' ? 1.4 : 1);
      const mark = el('circle', { class: `joint${j.key === p.joint ? ' picked' : ''}${held || still ? ' kept' : ''}${j.key === 'hips' ? ' hips' : ''}`, cx: x, cy: y, r, 'data-joint': j.key });
      const title = document.createElementNS(NS, 'title');
      title.textContent = app.label(j.title);
      mark.appendChild(title);
      mark.addEventListener('pointerdown', (e) => dragJoint(e, j));
      if (held || still) el('text', { class: 'joint-kept', x, y: y - r - 4 }).textContent = `${still ? 'T' : ''}${held ? 'R' : ''}`;
      if (p.names) el('text', { class: 'joint-name', x: x + r + 4, y: y + 4 }).textContent = app.label(j.title);
    }
  }

  const refresh = () => {
    joints = app.ui.posing.on ? jointsOf(app) : [];
    draw();
  };
  return { node: svg, refresh, draw };
}
