// The camera that is animated, as a thing in the fitting room: while its viewfinder is open the room is looked
// at from anywhere, the camera is drawn where it stands with the point it aims at, a gizmo moves either along
// the room's axes (writing a camera key at the frame looked at), and a window shows what the camera sees.

import type { App } from '../app';
import { iconButton } from '../controls';
import { h, setChildren } from '../dom';
import type { CameraData, PictureFile, Vec3 } from '../seeing';
import { t } from '../strings';
import { cameraFrame, type View3d } from '../view3d';

const NS = 'http://www.w3.org/2000/svg';
const AXES: [string, Vec3][] = [['X', [1, 0, 0]], ['Y', [0, 1, 0]], ['Z', [0, 0, 1]]];
const ARROW = 350;

export interface Viewfinder {
  nodes: Node[];
  /** Puts the marks where they are seen now. */
  draw: () => void;
  /** After the garment or the camera changed: the marks and the preview again. */
  refresh: () => void;
}

const add = (a: Vec3, b: Vec3, k = 1): Vec3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];

/** The camera that looks from `eye` at `target`, keeping its lens. */
export function cameraBetween(c: CameraData, eye: Vec3, target: Vec3): CameraData {
  const d: Vec3 = [eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]];
  const distance = Math.max(50, Math.hypot(...d));
  return { ...c, x: target[0], y: target[1], z: target[2], distance, yaw: (Math.atan2(d[0], d[2]) * 180) / Math.PI, pitch: (Math.asin(Math.max(-1, Math.min(1, d[1] / distance))) * 180) / Math.PI };
}

export function viewfinder(app: App, view: View3d): Viewfinder {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('room-marks', 'finder-marks');
  const picture = h('img', { class: 'finder-picture', alt: '' });
  const bar = h('div', { class: 'finder-bar' });
  const preview = h('div', { class: 'finder', hidden: true }, bar, picture);
  /** What the gizmo moves: the camera itself or the point it aims at. */
  let chosen: 'eye' | 'target' | null = null;
  let together = false;
  let shown = '';
  let waiting = 0;

  const el = (name: string, attrs: Record<string, string | number>, parent: Element = svg): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    parent.appendChild(e);
    return e;
  };
  const camera = () => app.state.view.camera;
  const points = () => {
    const c = camera();
    const f = cameraFrame({ target: [c.x, c.y, c.z], yaw: c.yaw, pitch: c.pitch, distance: c.distance, fov: c.fov, parallel: c.parallel });
    return { ...f, target: [c.x, c.y, c.z] as Vec3 };
  };

  /** Moves the camera or what it aims at, and keys the camera at the frame looked at. */
  const put = (eye: Vec3, target: Vec3, gesture: string) => {
    const next = cameraBetween(camera(), eye, target);
    if (!app.run('view.camera', { ...next, gesture }, true)) return;
    app.run('timeline.key', { of: 'camera', frame: Math.round(app.state.film.frame ?? 0), gesture }, true);
  };

  const drag = (e: PointerEvent, axis: Vec3) => {
    e.preventDefault();
    e.stopPropagation();
    const p = points();
    const from = chosen === 'eye' ? p.eye : p.target;
    const a = view.project(from);
    const b = view.project(add(from, axis, ARROW));
    const along = [b[0] - a[0], b[1] - a[1]];
    const pixels = Math.hypot(along[0]!, along[1]!) || 1;
    const [sx, sy] = [e.clientX, e.clientY];
    const gesture = app.gesture();
    const move = (m: PointerEvent) => {
      // The pointer's way along the arrow on the screen, in millimetres along the axis.
      const mm = (((m.clientX - sx) * along[0]! + (m.clientY - sy) * along[1]!) / pixels / pixels) * ARROW;
      const by: Vec3 = [axis[0] * mm, axis[1] * mm, axis[2] * mm];
      const eye = chosen === 'eye' || together ? add(p.eye, by) : p.eye;
      const target = chosen === 'target' || together ? add(p.target, by) : p.target;
      put(eye, target, gesture);
    };
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  };

  const draw = () => {
    svg.replaceChildren();
    preview.hidden = !app.ui.viewfinder;
    if (!app.ui.viewfinder) return;
    const p = points();
    const c = camera();
    const half = Math.tan((c.fov * Math.PI) / 360);
    const s = app.state.garment.stage.studio;
    const aspect = s.width / Math.max(1, s.height);
    const deep = Math.min(500, c.distance * 0.25);
    const corner = (x: number, y: number): Vec3 => add(add(add(p.eye, p.forward, deep), p.right, x * half * aspect * deep), p.up, y * half * deep);
    const flat = (v: Vec3) => {
      const q = view.project(v);
      return q[2] > 0 ? `${q[0]} ${q[1]}` : null;
    };
    const eye = flat(p.eye);
    const corners = [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)].map(flat);
    if (eye && corners.every((x) => x)) {
      el('path', { class: 'finder-body', d: `M${corners.join('L')}Z${corners.map((x) => `M${eye}L${x}`).join('')}` });
      const top = flat(add(corner(0, 1), p.up, half * deep * 0.5));
      if (top) el('path', { class: 'finder-body', d: `M${flat(corner(-0.4, 1))}L${top}L${flat(corner(0.4, 1))}` });
    }
    const aim = flat(p.target);
    if (eye && aim) el('path', { class: 'finder-aim', d: `M${eye}L${aim}` });
    for (const [what, at] of [['eye', p.eye], ['target', p.target]] as const) {
      const q = view.project(at);
      if (q[2] <= 0) continue;
      const grip = el('circle', { class: `finder-grip${chosen === what ? ' chosen' : ''}`, cx: q[0], cy: q[1], r: what === 'eye' ? 8 : 6 });
      el('title', {}, grip).textContent = t(what === 'eye' ? 'finder.camera' : 'finder.target');
      grip.addEventListener('pointerdown', (e) => {
        e.stopPropagation();
        chosen = chosen === what ? null : what;
        draw();
      });
    }
    if (chosen) {
      const from = chosen === 'eye' ? p.eye : p.target;
      const a = view.project(from);
      for (const [name, axis] of AXES) {
        const far = view.project(add(from, axis, ARROW));
        if (a[2] <= 0 || far[2] <= 0) continue;
        // As long on the screen whatever the distance: the way it points is what counts.
        const n = Math.hypot(far[0] - a[0], far[1] - a[1]) || 1;
        const b = [a[0] + ((far[0] - a[0]) / n) * 64, a[1] + ((far[1] - a[1]) / n) * 64];
        const g = el('g', { class: 'finder-axis' });
        el('path', { d: `M${a[0]} ${a[1]}L${b[0]} ${b[1]}` }, g);
        el('circle', { cx: b[0]!, cy: b[1]!, r: 7 }, g);
        el('text', { x: b[0]! + 10, y: b[1]! + 4 }, g).textContent = name;
        g.addEventListener('pointerdown', (e) => drag(e as PointerEvent, axis));
      }
    }
  };

  /** The camera's own picture, made by the engine, when what it would show has changed. */
  const look = () => {
    window.clearTimeout(waiting);
    if (!app.ui.viewfinder) return;
    const s = app.state.garment.stage.studio;
    const box = picture.getBoundingClientRect();
    const height = Math.round(Math.max(120, Math.min(600, box.height || 240)));
    const width = Math.round(height * (s.width / Math.max(1, s.height)));
    const key = JSON.stringify([camera(), app.state.revision, app.state.cloth.seconds, app.state.film.shown, width, height]);
    if (key === shown) return;
    waiting = window.setTimeout(() => {
      shown = key;
      try {
        const files = app.engine.execute<{ files: PictureFile[] }>('picture.render', { width, height, clean: false });
        if (files.files[0]) picture.src = `data:image/png;base64,${files.files[0].data}`;
      } catch {
        // The picture waits for the next change.
      }
    }, 150);
  };

  const refresh = () => {
    setChildren(
      bar,
      h('span', { class: 'finder-title' }, t('finder.title')),
      iconButton('magnet', t('finder.together'), () => { together = !together; refresh(); }, { pressed: together, size: 14 }),
      iconButton('close', t('common.cancel'), () => app.setUi({ viewfinder: false }), { size: 14 }),
    );
    draw();
    look();
  };
  // The window keeps the picture's proportions; dragging its corner makes it larger.
  new ResizeObserver(() => look()).observe(picture);
  return { nodes: [svg, preview], draw, refresh };
}
