// The tools of designing in the fitting room: the pen on the hanging garment and on the mannequin,
// the pencil and its eraser, picking and moving what was drawn, choosing areas to lay flat, and the
// fold made by hand. What they show over the room is drawn here too.

import type { App } from './app';
import { ask, type ClothHit, design, type DesignTool, onAvatar, setDesign, type SkinHit, skinAreas, skinLines, type Vec3 } from './design';
import { isTyping } from './dom';
import { layFlat } from './panels/design';
import { formatLength } from './panels/inspector';
import { t } from './strings';
import type { Hold, Ray, View3d } from './view3d';

const NS = 'http://www.w3.org/2000/svg';
const rayArgs = (ray: Ray) => ({ ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
const still: Hold = { move: () => undefined, end: () => undefined };
const triples = (flat: number[]): Vec3[] => {
  const out: Vec3[] = [];
  for (let i = 0; i + 2 < flat.length; i += 3) out.push([flat[i]!, flat[i + 1]!, flat[i + 2]!]);
  return out;
};
const far = (a: Vec3, b: Vec3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
/** Pixels within which a click is on a point drawn over the room. */
const NEAR_PX = 9;

export interface DesignLayer {
  node: SVGSVGElement;
  /** A press on the room: what it does, null to turn the camera, undefined when no tool here is in hand. */
  grab(ray: Ray): Hold | null | undefined;
  hover(ray: Ray): void;
  /** Draws again as the camera sees it now. */
  draw(): void;
}

/** A line being drawn point by point. */
interface Drawing {
  on: 'garment' | 'avatar';
  places: Vec3[];
  /** Which of them the line passes as a curve. */
  curves: number[];
  /** When the last point was put, to tell a double click. */
  last: number;
}

/** What the card asks of the room: paste the pieces copied, mirrored or not. */
export const copyPaste: { paste: (mirror: boolean) => void } = { paste: () => undefined };

/** Keeps the pieces picked, to be pasted in the room. */
export function copyPieces(app: App): void {
  const s = app.ui.selection;
  if (s?.kind !== 'pattern') return;
  design.copied = [s.id, ...app.ui.also];
  app.say(t('design.copied', { n: design.copied.length }));
}

export function designLayer(app: App, view: View3d, showCloth: () => void): DesignLayer {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('design-marks');
  let drawing: Drawing | null = null;
  let pointer: Vec3 | null = null;
  /** Where what is being drawn would lie, as the engine says, and how long it is. */
  let preview: { paths: Vec3[][]; length: number } | null = null;
  let stroke: Vec3[] = [];
  let foldPath: Vec3[] = [];
  let hoverTimer = 0;

  // Ctrl (or Cmd) held puts a curve point; read from the keyboard as the pointer cannot say.
  let ctrl = false;
  for (const type of ['keydown', 'keyup', 'pointerdown', 'pointermove'] as const) {
    window.addEventListener(type, (e) => (ctrl = e.ctrlKey || e.metaKey), { capture: true });
  }

  const el = (name: string, attrs: Record<string, string | number>, text?: string): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    if (text !== undefined) e.textContent = text;
    return svg.appendChild(e);
  };
  const path = (points: Vec3[], cls: string, closed = false) => {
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
    if (closed && d) d += 'Z';
    if (d) el('path', { d, class: cls });
  };
  const dot = (p: Vec3, cls: string, attrs: Record<string, string | number> = {}) => {
    const [x, y, z] = view.project(p);
    if (z > 0) el('circle', { cx: x.toFixed(1), cy: y.toFixed(1), r: 4, class: cls, ...attrs });
  };
  const label = (p: Vec3, text: string) => {
    const [x, y, z] = view.project(p);
    if (z > 0) el('text', { x: (x + 8).toFixed(1), y: (y - 8).toFixed(1), class: 'design-length' }, text);
  };
  const middleOf = (points: Vec3[]): Vec3 | null => points[Math.floor(points.length / 2)] ?? null;

  const draw = () => {
    while (svg.firstChild) svg.firstChild.remove();
    const tool = design.tool;
    svg.dataset.tool = tool;
    if (tool === 'none') return;
    if (onAvatar(tool)) {
      if (design.symmetric && (tool === 'pen-avatar' || tool === 'pencil')) path(centreLine(), 'design-centre');
      for (const l of skinLines(app)) {
        const points = triples(l.path);
        const picked = l.line === design.skinLine;
        if (picked) path(points, 'design-picked', false);
        else if (l.straight) path(points, 'design-straight', false);
        if (l.kind === 'pen' && l.shown && points.length > 1) {
          const at = middleOf(points);
          if (at) label(at, formatLength(app, l.length));
        }
        if (tool === 'edit-avatar' || tool === 'pen-avatar') {
          for (const p of l.points) dot(p.at, `design-point${p.curve ? ' curve' : ''}${p.point === design.skinPoint ? ' picked' : ''}`, { 'data-point': p.point });
        }
      }
      if (tool === 'areas' || design.areas.length > 0) {
        for (const area of skinAreas(app) ?? []) {
          if (!design.areas.includes(area.area)) continue;
          for (const rim of area.rims) path(triples(rim), 'design-area', true);
        }
      }
      if (tool === 'pencil' && design.guide) {
        for (const row of guideRows) {
          path(triples(row.path), 'design-guide');
          // Where the points will be: corners full, curve points hollow.
          for (const p of row.points) dot(p.at, `design-point${p.corner ? '' : ' curve'}`, { r: 3 });
        }
      }
    }
    if (tool === 'fold' && foldPath.length > 1) path(foldPath, 'design-picked');
    if (tool === 'styleline' && outline) {
      // The piece under the pointer: its outline and corners, and the place on an edge a line starts from.
      for (const e of outline.edges) path(e, 'design-outline');
      for (const p of outline.points) dot(p, 'design-corner', { r: 2.5 });
      if (onEdge) dot(onEdge, 'design-point first');
    }
    if (tool === 'edit-garment' || tool === 'pen-garment' || tool === 'base-pen') {
      const s = app.ui.selection;
      if (s?.kind === 'line') {
        const drawn = ask<{ edges: { path: number[] }[]; points: { point: number; at: Vec3; curve: boolean }[]; length: number }>(app, 'draw.line', { line: s.id });
        for (const e of drawn?.edges ?? []) path(triples(e.path), 'design-picked');
        for (const p of drawn?.points ?? []) dot(p.at, `design-point${p.curve ? ' curve' : ''}`);
        const mid = middleOf((drawn?.edges ?? []).flatMap((e) => triples(e.path)));
        if (drawn && mid) label(mid, formatLength(app, drawn.length));
      }
    }
    if (stroke.length > 1) path(stroke, 'design-stroke');
    for (const p of preview?.paths ?? []) path(p, 'design-preview');
    if (drawing) {
      drawing.places.forEach((p, i) => dot(p, `design-point placed${drawing?.curves.includes(i) ? ' curve' : ''}${i === 0 ? ' first' : ''}`));
      const last = preview?.paths[0];
      if (preview && last && last.length > 1) label(last[last.length - 1]!, formatLength(app, preview.length));
    }
  };

  // ---- the sketches as they would be converted -------------------------------------------------
  let guideRows: { path: number[]; points: { at: Vec3; corner: boolean }[] }[] = [];
  let guideFor = '';
  const readGuide = () => {
    const key = `${app.state.revision}:${design.detail}`;
    if (key === guideFor) return;
    guideFor = key;
    const any = skinLines(app).some((l) => l.kind === 'sketch');
    guideRows = any ? (ask<{ paths: { path: number[]; points: { at: Vec3; corner: boolean }[] }[] }>(app, 'skin.preview', { sketch: true, detail: design.detail })?.paths ?? []) : [];
  };
  // The line that parts the mannequin in left and right, for drawing on both sides.
  let centre: { body: string; path: Vec3[] } = { body: '', path: [] };
  const centreLine = () => {
    const body = JSON.stringify(app.state.garment.avatar);
    if (centre.body !== body) centre = { body, path: triples(ask<{ path: number[] }>(app, 'skin.centre')?.path ?? []) };
    return centre.path;
  };

  // ---- drawing point by point ------------------------------------------------------------------
  const lineArgs = (d: Drawing, more: Vec3 | null) => {
    const places = more ? [...d.places, more] : d.places;
    return { places, curves: d.curves, symmetric: design.symmetric };
  };
  /** Ends a few pixels short of a piece's outline go onto it, as near as the hand can tell. */
  const reach = (d: Drawing) => Math.min(60, NEAR_PX * view.scaleAt(d.places[0]!));
  const showPreview = () => {
    if (!drawing) return;
    const d = drawing;
    const ahead = pointer && far(pointer, d.places[d.places.length - 1]!) > 2 ? pointer : null;
    if (d.places.length + (ahead ? 1 : 0) < 2) {
      preview = null;
      draw();
      return;
    }
    if (d.on === 'garment') {
      const got = ask<{ length: number; paths: { path: number[] }[] }>(app, 'draw.preview', { ...lineArgs(d, ahead), seen: design.tool === 'base-pen', reach: reach(d) });
      preview = got ? { length: got.length, paths: got.paths.map((p) => triples(p.path)) } : null;
    } else {
      const got = ask<{ length: number; paths: number[][] }>(app, 'skin.preview', { ...lineArgs(d, ahead), straight: design.straight });
      preview = got ? { length: got.length, paths: got.paths.map(triples) } : null;
    }
    draw();
  };
  const finish = (closed: boolean, becomes: string = design.becomes) => {
    const d = drawing;
    drawing = null;
    preview = null;
    if (!d || d.places.length < (closed ? 3 : 2)) {
      draw();
      return;
    }
    if (d.on === 'garment') {
      const made = app.run<{ lines: number[]; pieces: number[] }>('draw.on-garment', { ...lineArgs(d, null), closed, becomes, seen: design.tool === 'base-pen', reach: reach(d) });
      const first = made?.lines[0];
      const owner = first === undefined ? undefined : app.state.garment.patterns.find((p) => p.inner?.some((l) => l.id === first));
      if (first !== undefined && owner) app.select({ kind: 'line', pattern: owner.id, id: first });
      showCloth();
    } else {
      const made = app.run<{ lines: number[] }>('skin.draw', { ...lineArgs(d, null), closed, straight: design.straight, kind: 'pen' });
      if (made?.lines[0] !== undefined) setDesign(app, { skinLine: made.lines[0], skinPoint: null });
    }
    draw();
  };
  const placeAt = (on: 'garment' | 'avatar', at: Vec3) => {
    const now = performance.now();
    const d = drawing;
    if (d) {
      const first = d.places[0]!;
      const [fx, fy] = view.project(first);
      const [ax, ay] = view.project(at);
      // Back on the first point: the shape is closed.
      if (d.places.length >= 3 && Math.hypot(fx - ax, fy - ay) < NEAR_PX) {
        finish(true);
        return;
      }
      // Twice on the same place: the line ends there.
      const last = d.places[d.places.length - 1]!;
      const [lx, ly] = view.project(last);
      if (now - d.last < 400 && Math.hypot(lx - ax, ly - ay) < NEAR_PX) {
        finish(false);
        return;
      }
      if (ctrl) d.curves.push(d.places.length);
      d.places.push(at);
      d.last = now;
    } else {
      drawing = { on, places: [at], curves: [], last: now };
    }
    showPreview();
  };

  // ---- the pick of each tool -------------------------------------------------------------------
  const clothAt = (ray: Ray) => ask<ClothHit>(app, 'draw.pick', rayArgs(ray));
  const skinAt = (ray: Ray, areas = false) => ask<SkinHit>(app, 'skin.pick', { ...rayArgs(ray), ...(areas ? { areas: true } : {}) });
  const placeOf = (hit: { x?: number; y?: number; z?: number }): Vec3 => [hit.x!, hit.y!, hit.z!];
  /** Whether a point of the room is under the pointer, within a few pixels. */
  const under = (p: Vec3, ray: Ray) => {
    const probe = view.project([ray.origin[0] + ray.direction[0] * 1000, ray.origin[1] + ray.direction[1] * 1000, ray.origin[2] + ray.direction[2] * 1000]);
    const q = view.project(p);
    return q[2] > 0 && Math.hypot(q[0] - probe[0], q[1] - probe[1]) < NEAR_PX;
  };

  // ---- the style line: from an edge of a piece, through it, to an edge, and the piece cut there ----
  let outline: { pattern: number; revision: number; edges: Vec3[][]; points: Vec3[] } | null = null;
  let onEdge: Vec3 | null = null;
  let lastOnEdge = false;
  const nearEdge = (hit: ClothHit) => hit.edge !== undefined && hit.at !== undefined && hit.edge.off <= Math.max(4, NEAR_PX * view.scaleAt(hit.at));
  const showOutline = (hit: ClothHit | null) => {
    if (!hit?.hit || hit.pattern === undefined) {
      onEdge = null;
      return;
    }
    if (outline?.pattern !== hit.pattern || outline.revision !== app.state.revision) {
      const got = ask<{ edges: { path: number[] }[]; points: { at: Vec3 }[] }>(app, 'draw.outline', { pattern: hit.pattern });
      outline = got ? { pattern: hit.pattern, revision: app.state.revision, edges: got.edges.map((e) => triples(e.path)), points: got.points.map((p) => p.at) } : null;
    }
    onEdge = nearEdge(hit) ? hit.at! : null;
  };
  const styleAt = (hit: ClothHit): Hold => {
    const at = hit.at!;
    const edge = nearEdge(hit);
    const now = performance.now();
    const d = drawing;
    if (!d) {
      if (!edge) {
        app.say(t('design.styleStart'));
        return still;
      }
      drawing = { on: 'garment', places: [at], curves: [], last: now };
      lastOnEdge = true;
      showPreview();
      return still;
    }
    const last = d.places[d.places.length - 1]!;
    const [lx, ly] = view.project(last);
    const [ax, ay] = view.project(at);
    if (now - d.last < 400 && Math.hypot(lx - ax, ly - ay) < NEAR_PX) {
      // Twice on the same place: the line ends, on an edge; through the points between it is curved.
      if (!lastOnEdge || d.places.length < 2) {
        app.say(t('design.styleEnd'));
        return still;
      }
      d.curves = d.places.map((_, i) => i).filter((i) => i > 0 && i < d.places.length - 1);
      finish(false, 'cut');
      return still;
    }
    d.places.push(at);
    d.last = now;
    lastOnEdge = edge;
    showPreview();
    return still;
  };

  const grabGarment = (ray: Ray, tool: DesignTool): Hold | null => {
    const hit = clothAt(ray);
    if (!hit?.hit || !hit.at) return null;
    if (tool === 'pen-garment' || tool === 'base-pen') {
      placeAt('garment', hit.at);
      return still;
    }
    if (tool === 'styleline') return styleAt(hit);
    // Picking and changing a line drawn on the garment.
    const line = hit.line;
    const pattern = hit.pattern!;
    // Near enough to the eye: a few pixels, whatever the zoom.
    const reachAt = Math.max(6, NEAR_PX * view.scaleAt(hit.at));
    if (!line || line.off > reachAt) {
      if (app.ui.selection?.kind === 'line') app.select(null);
      return null;
    }
    const owner = app.state.garment.patterns.find((p) => p.id === pattern);
    const inner = owner?.inner?.find((l) => l.id === line.line);
    if (!owner || !inner) return null;
    app.select({ kind: 'line', pattern, id: line.line });
    if (design.adding) {
      // A point where it was clicked, as the card asked: a corner, or one the line passes through.
      const curve = design.adding === 'curve';
      setDesign(app, { adding: null });
      if (curve) app.run('edge.add-curve-point', { pattern, point: line.point, at: Math.min(0.99, Math.max(0.01, line.at)) });
      else app.run('point.add', { pattern, point: line.point, at: Math.min(0.98, Math.max(0.02, line.at)) });
      showCloth();
      return still;
    }
    // An end, or a point of it, is dragged along the cloth of its own piece.
    if (line.near && line.near.off < reachAt) {
      const point = line.near.point;
      const gesture = app.gesture();
      return {
        move: (r) => {
          const now = clothAt(r);
          if (now?.hit && now.pattern === pattern) app.run('point.move', { pattern, point, x: now.x, y: now.y, gesture }, true);
          draw();
        },
        end: () => showCloth(),
      };
    }
    return still;
  };

  const grabAvatar = (ray: Ray, tool: DesignTool): Hold | null => {
    if (tool === 'areas') {
      const hit = skinAt(ray, true);
      if (!hit?.hit) return null;
      if (hit.area === undefined) {
        app.say(t('design.noArea'));
        return still;
      }
      const chosen = design.areas.includes(hit.area) ? design.areas.filter((a) => a !== hit.area) : [...design.areas, hit.area];
      setDesign(app, { areas: chosen });
      draw();
      return still;
    }
    const hit = skinAt(ray);
    if (!hit?.hit) return null;
    const at = placeOf(hit);
    if (tool === 'pen-avatar') {
      placeAt('avatar', at);
      return still;
    }
    if (tool === 'pencil') {
      stroke = [at];
      return {
        move: (r) => {
          const now = skinAt(r);
          if (!now?.hit) return;
          const p = placeOf(now);
          const last = stroke[stroke.length - 1]!;
          if (far(p, last) > 3) stroke.push(p);
          draw();
        },
        end: () => {
          const places = stroke;
          stroke = [];
          if (places.length >= 2) app.run('skin.draw', { places, kind: 'sketch', symmetric: design.symmetric });
          draw();
        },
      };
    }
    if (tool === 'eraser') {
      const gesture = app.gesture();
      const rub = (p: Vec3) => app.run('skin.erase', { x: p[0], y: p[1], z: p[2], radius: design.eraser, gesture }, true);
      rub(at);
      return {
        move: (r) => {
          const now = skinAt(r);
          if (now?.hit) rub(placeOf(now));
          draw();
        },
        end: () => draw(),
      };
    }
    // Editing: a point is dragged, a line is picked, and with Shift or Ctrl a point is put on it.
    const lines = skinLines(app);
    const near = design.adding ? undefined : lines.flatMap((l) => l.points.map((p) => ({ line: l.line, ...p }))).find((p) => under(p.at, ray));
    if (near) {
      setDesign(app, { skinLine: near.line, skinPoint: near.point });
      const gesture = app.gesture();
      let moved = false;
      return {
        move: (r) => {
          const now = skinAt(r);
          if (!now?.hit) return;
          moved = true;
          app.run('skin.move-point', { point: near.point, x: now.x, y: now.y, z: now.z, symmetric: design.symmetric, gesture }, true);
          draw();
        },
        end: () => {
          if (moved) draw();
        },
      };
    }
    if (hit.line && hit.line.off < Math.max(4, NEAR_PX * view.scaleAt(at))) {
      if (design.adding) {
        const made = app.run<{ point: number }>('skin.add-point', { line: hit.line.line, x: at[0], y: at[1], z: at[2], curve: design.adding === 'curve' });
        design.adding = null;
        setDesign(app, { skinLine: hit.line.line, skinPoint: made?.point ?? null });
      } else setDesign(app, { skinLine: hit.line.line, skinPoint: null });
      draw();
      return still;
    }
    setDesign(app, { skinLine: null, skinPoint: null });
    return null;
  };

  const grabFold = (ray: Ray): Hold | null => {
    const hit = clothAt(ray);
    if (!hit?.hit) return null;
    const pattern = hit.pattern!;
    // The line inside nearest the click, or else the edge.
    const near = Math.max(10, 2 * NEAR_PX * view.scaleAt(hit.at!));
    const held = hit.line && hit.line.off < near ? { line: hit.line.line } : hit.edge && hit.edge.off < near ? { pattern, point: hit.edge.point } : null;
    if (!held) {
      app.say(t('design.foldPick'));
      return still;
    }
    const at = ask<{ angle: number; path: number[]; folded: boolean }>(app, 'arrange.fold-at', held);
    if (!at) return still;
    setDesign(app, { fold: held });
    foldPath = triples(at.path);
    draw();
    // Dragging up and down turns the flap: up folds it towards the face, down towards the back.
    const start = view.project(hit.at!);
    const from = at.angle;
    const gesture = app.gesture();
    return {
      move: (r) => {
        const probe = view.project([r.origin[0] + r.direction[0] * 1000, r.origin[1] + r.direction[1] * 1000, r.origin[2] + r.direction[2] * 1000]);
        const angle = Math.round(Math.max(0, Math.min(360, from + (start[1] - probe[1]) * 0.9)));
        if (app.run('arrange.fold', { ...held, angle, gesture }, true)) showCloth();
      },
      end: () => {
        const now = ask<{ path: number[] }>(app, 'arrange.fold-at', held);
        foldPath = now ? triples(now.path) : [];
        draw();
      },
    };
  };

  // ---- copying pieces in the room and pasting them where the pointer is --------------------------
  let pasting: { ids: number[]; gesture: string } | null = null;
  const paste = (mirror: boolean) => {
    const ids: number[] = [];
    for (const id of design.copied) {
      const made = app.run<{ pattern: number }>('pattern.duplicate', { pattern: id, mirror });
      if (made) ids.push(made.pattern);
    }
    if (ids.length === 0) return;
    app.setUi({ selection: { kind: 'pattern', id: ids[0]! }, also: ids.slice(1) });
    pasting = { ids, gesture: app.gesture() };
    app.say(t('design.pasteHint'));
  };
  copyPaste.paste = paste;
  const follow = (ray: Ray) => {
    const p = pasting;
    if (!p) return;
    const [first, ...rest] = p.ids;
    const hit = ask<{ hit: boolean; x?: number; y?: number; z?: number; normal?: Vec3 }>(app, 'room.pick', { ...rayArgs(ray), except: first });
    if (!hit?.hit || !hit.normal) return;
    const was = app.state.garment.patterns.find((x) => x.id === first)?.placement.origin;
    app.run('arrange.at', { pattern: first, x: hit.x, y: hit.y, z: hit.z, nx: hit.normal[0], ny: hit.normal[1], nz: hit.normal[2], gesture: p.gesture }, true);
    const now = app.state.garment.patterns.find((x) => x.id === first)?.placement.origin;
    // The others go along, the way they lay beside it.
    if (was && now && rest.length > 0) app.run('arrange.move', { patterns: rest, dx: now[0] - was[0], dy: now[1] - was[1], dz: now[2] - was[2], gesture: p.gesture }, true);
    showCloth();
  };

  const grab = (ray: Ray): Hold | null | undefined => {
    if (pasting) {
      // The copies are put down where they are.
      follow(ray);
      pasting = null;
      return still;
    }
    const tool = design.tool;
    if (tool === 'none') return undefined;
    if (onAvatar(tool)) return grabAvatar(ray, tool);
    if (tool === 'fold') return grabFold(ray);
    return grabGarment(ray, tool);
  };

  const hover = (ray: Ray) => {
    if (pasting) {
      window.cancelAnimationFrame(hoverTimer);
      hoverTimer = window.requestAnimationFrame(() => follow(ray));
      return;
    }
    if (design.tool === 'styleline') {
      window.cancelAnimationFrame(hoverTimer);
      hoverTimer = window.requestAnimationFrame(() => {
        const hit = clothAt(ray);
        showOutline(hit);
        if (drawing) {
          pointer = hit?.hit ? (hit.at ?? null) : null;
          showPreview();
        } else draw();
      });
      return;
    }
    if (!drawing) return;
    // Asked again at most once a frame: finding the way over the skin takes a moment.
    window.cancelAnimationFrame(hoverTimer);
    hoverTimer = window.requestAnimationFrame(() => {
      const d = drawing;
      if (!d) return;
      const hit = d.on === 'garment' ? clothAt(ray) : skinAt(ray);
      pointer = hit?.hit ? (d.on === 'garment' ? ((hit as ClothHit).at ?? null) : placeOf(hit as SkinHit)) : null;
      showPreview();
    });
  };

  // ---- the keyboard while drawing --------------------------------------------------------------
  window.addEventListener(
    'keydown',
    (e) => {
      if (isTyping(e)) return;
      // Pieces copied and pasted in the room.
      const room = app.ui.lastView === 'room';
      const key = e.key.toLowerCase();
      if (pasting && e.key === 'Escape') {
        pasting = null;
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      if (room && (e.ctrlKey || e.metaKey) && key === 'c' && app.ui.selection?.kind === 'pattern') {
        copyPieces(app);
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      if (room && (e.ctrlKey || e.metaKey) && key === 'v' && design.copied.length > 0) {
        paste(e.shiftKey);
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      if (design.tool === 'none') return;
      let used = true;
      if (drawing && e.key === 'Enter') finish(false);
      else if (drawing && e.key === 'Escape') {
        drawing = null;
        preview = null;
      } else if (drawing && (e.key === 'Backspace' || e.key === 'Delete')) {
        drawing.places.pop();
        drawing.curves = drawing.curves.filter((k) => k < (drawing?.places.length ?? 0));
        if (drawing.places.length === 0) drawing = null;
        showPreview();
      } else if (design.tool === 'areas' && e.key === 'Enter') layFlat(app);
      else if (design.tool === 'areas' && e.key === 'Escape' && design.areas.length > 0) setDesign(app, { areas: [] });
      else if (design.tool === 'areas' && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') setDesign(app, { areas: (skinAreas(app) ?? []).map((a) => a.area) });
      else if (e.key === 'Escape') setDesign(app, { tool: 'none', fold: null });
      else if ((e.key === 'Delete' || e.key === 'Backspace') && design.tool === 'edit-avatar' && design.skinPoint !== null) {
        app.run('skin.delete-point', { point: design.skinPoint });
        setDesign(app, { skinPoint: null });
      } else if ((e.key === 'Delete' || e.key === 'Backspace') && design.tool === 'edit-avatar' && design.skinLine !== null) {
        app.run('skin.delete', { lines: [design.skinLine] });
        setDesign(app, { skinLine: null });
      } else used = false;
      if (used) {
        e.preventDefault();
        e.stopImmediatePropagation();
        draw();
      }
    },
    { capture: true },
  );

  let toolWas: DesignTool = 'none';
  app.subscribe((change) => {
    if (change === 'frame') return;
    // Sketching looks from the front or the back, and the camera stays there but for zooming.
    const sketching = design.tool === 'pencil' || design.tool === 'eraser';
    if (sketching && toolWas !== 'pencil' && toolWas !== 'eraser') design.look ??= design.viewpoint;
    view.fixed = sketching;
    toolWas = design.tool;
    if (design.look) {
      // Put down before the camera moves: moving it tells everyone again.
      const side = design.look;
      design.look = null;
      view.look(side);
    }
    // Another tool of the room, or the card put away, puts these down.
    if (design.tool !== 'none' && (app.ui.roomCard !== 'design' || app.ui.roomTool !== 'hand')) {
      design.tool = 'none';
      design.fold = null;
    }
    if (design.tool !== 'pen-garment' && design.tool !== 'base-pen' && design.tool !== 'styleline' && drawing?.on === 'garment') drawing = null;
    if (design.tool !== 'styleline') outline = null;
    if (design.tool !== 'pen-avatar' && drawing?.on === 'avatar') drawing = null;
    if (design.tool !== 'fold') foldPath = [];
    if (design.tool === 'pencil' && design.guide) readGuide();
    if (!drawing) preview = null;
    draw();
  });
  draw();
  return { node: svg, grab, hover, draw };
}
