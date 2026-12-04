// Style lines: the garment drawn as a technical drawing would have it. Over the fitting room, strong lines
// along the outlines and seams of its pieces, the lines inside them and their folds, and its silhouette
// where the cloth turns away. Only what faces the camera is drawn; the cloth is the engine's, as the room
// shows it. With the schematic, the garment is plain and the mannequin put away, for a flat drawing.

import type { App } from '../app';
import type { Mesh } from '../engine';
import { cameraFrame, type View3d } from '../view3d';

const NS = 'http://www.w3.org/2000/svg';

export interface StyleLines {
  node: SVGElement;
  /** Draws the lines where the cloth is seen now. */
  draw: () => void;
}

interface Edges {
  triangles: Uint32Array;
  /** Edges of one triangle of their piece: its outline and seams. */
  outline: [number, number, number][];
  /** Edges between two triangles, where the silhouette may pass. */
  inner: [number, number, number, number][];
}

/** The edges of a mesh, piece by piece: those of one triangle and those of two. */
function edgesOf(mesh: Mesh): Edges {
  const t = mesh.triangles;
  const outline: Edges['outline'] = [];
  const inner: Edges['inner'] = [];
  const runs = mesh.runs && mesh.runs.length > 0 ? mesh.runs : [{ firstTriangle: 0, triangles: t.length / 3, pattern: 0, fabric: 0 }];
  for (const run of runs) {
    const seen = new Map<number, [number, number, number, number]>();
    for (let i = run.firstTriangle; i < run.firstTriangle + run.triangles; i++) {
      for (let k = 0; k < 3; k++) {
        const [a, b] = [t[i * 3 + k]!, t[i * 3 + ((k + 1) % 3)]!];
        const key = Math.min(a, b) * 1_000_003 + Math.max(a, b);
        const there = seen.get(key);
        if (there) there[3] = i;
        else seen.set(key, [a, b, i, -1]);
      }
    }
    for (const [a, b, i, j] of seen.values()) {
      if (j < 0) outline.push([a, b, i]);
      else inner.push([a, b, i, j]);
    }
  }
  return { triangles: t, outline, inner };
}

export function styleLines(app: App, view: View3d): StyleLines {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('room-marks', 'style-lines');
  const path = document.createElementNS(NS, 'path');
  path.classList.add('style-line');
  const thin = document.createElementNS(NS, 'path');
  thin.classList.add('style-line', 'inside');
  svg.append(path, thin);
  let edges: Edges | null = null;

  const draw = () => {
    const on = app.ui.styleLines || app.ui.schematic;
    svg.style.display = on ? '' : 'none';
    const mesh = on ? view.clothMesh : null;
    if (!mesh) {
      path.setAttribute('d', '');
      thin.setAttribute('d', '');
      return;
    }
    if (!edges || edges.triangles.length !== mesh.triangles.length || edges.triangles[0] !== mesh.triangles[0]) edges = edgesOf(mesh);
    const p = mesh.positions;
    const c = view.cameraData;
    const { eye } = cameraFrame({ target: [c.x, c.y, c.z], yaw: c.yaw, pitch: c.pitch, distance: c.distance, fov: c.fov, parallel: c.parallel });
    const t = edges.triangles;
    // Which way each triangle faces: towards the camera or away.
    const facing = (i: number) => {
      const [a, b, d] = [t[i * 3]! * 3, t[i * 3 + 1]! * 3, t[i * 3 + 2]! * 3];
      const u = [p[b]! - p[a]!, p[b + 1]! - p[a + 1]!, p[b + 2]! - p[a + 2]!];
      const v = [p[d]! - p[a]!, p[d + 1]! - p[a + 1]!, p[d + 2]! - p[a + 2]!];
      const n = [u[1]! * v[2]! - u[2]! * v[1]!, u[2]! * v[0]! - u[0]! * v[2]!, u[0]! * v[1]! - u[1]! * v[0]!];
      const to = c.parallel ? [eye[0] - c.x, eye[1] - c.y, eye[2] - c.z] : [eye[0] - p[a]!, eye[1] - p[a + 1]!, eye[2] - p[a + 2]!];
      return n[0]! * to[0]! + n[1]! * to[1]! + n[2]! * to[2]! > 0;
    };
    const front = new Map<number, boolean>();
    const faces = (i: number) => {
      let f = front.get(i);
      if (f === undefined) front.set(i, (f = facing(i)));
      return f;
    };
    const at = (i: number) => view.project([p[i * 3]!, p[i * 3 + 1]!, p[i * 3 + 2]!]);
    const segment = (a: number, b: number) => {
      const [q, r] = [at(a), at(b)];
      return q[2] > 0 && r[2] > 0 ? `M${q[0].toFixed(1)} ${q[1].toFixed(1)}L${r[0].toFixed(1)} ${r[1].toFixed(1)}` : '';
    };
    let d = '';
    // The outer side of the cloth faces out of the garment: an outline shows where that side faces the camera.
    for (const [a, b, i] of edges.outline) if (faces(i)) d += segment(a, b);
    // The silhouette: where the cloth turns from the camera to away from it.
    if (app.ui.styleLine.silhouette) for (const [a, b, i, j] of edges.inner) if (faces(i) !== faces(j)) d += segment(a, b);
    path.setAttribute('d', d);
    const line = app.ui.styleLine;
    path.style.strokeWidth = `${line.thickness}px`;
    thin.style.strokeWidth = `${Math.max(0.5, line.thickness * 0.55)}px`;
    path.style.stroke = thin.style.stroke = line.color;
    // Lines inside the pieces and their folds, as the room draws them.
    let inside = '';
    if (app.state.view.show.lines) {
      const lines = app.engine.lines();
      for (const r of lines.ranges.filter((x) => x.kind === 'lines')) {
        for (let k = r.first; k + 1 < r.first + r.points; k += 2) {
          const q = view.project([lines.positions[k * 3]!, lines.positions[k * 3 + 1]!, lines.positions[k * 3 + 2]!]);
          const s = view.project([lines.positions[k * 3 + 3]!, lines.positions[k * 3 + 4]!, lines.positions[k * 3 + 5]!]);
          if (q[2] > 0 && s[2] > 0) inside += `M${q[0].toFixed(1)} ${q[1].toFixed(1)}L${s[0].toFixed(1)} ${s[1].toFixed(1)}`;
        }
      }
    }
    thin.setAttribute('d', inside);
  };
  return { node: svg, draw };
}

/**
 * The schematic drawing: the garment plain, the mannequin put away and its style lines over it; turned off,
 * the room is as it was.
 */
let before: { garment: string; mannequin: boolean } | null = null;
export function schematic(app: App, on: boolean): void {
  if (on && !app.ui.schematic) {
    before = { garment: app.state.view.garment, mannequin: app.state.view.show.mannequin };
    app.run('view.style', { garment: 'plain' });
    app.run('view.show', { mannequin: false });
  } else if (!on && app.ui.schematic && before) {
    app.run('view.style', { garment: before.garment });
    app.run('view.show', { mannequin: before.mannequin });
    before = null;
  }
  app.setUi({ schematic: on });
}
