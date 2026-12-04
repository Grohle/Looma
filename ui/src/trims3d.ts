// The trims tool in the fitting room: the same clicks as on the table, on the hanging cloth.

import type { App } from './app';
import { fastenAt, followsEdges, glueAt, holeNear, laceAt, lacingOf, pickFastener, placeAt, placedPart, runBetween, trimAlong, wholeEdge } from './trims';
import type { Hold, Ray } from './view3d';

interface Touched {
  hit: boolean;
  pattern: number;
  x: number;
  y: number;
  fastener?: number;
  edge?: { point: number; at: number; off: number };
  zipper?: { id: number; share: number; away: number };
}

/** How near an edge (mm, on the cloth) a click has to be to mean it. */
const NEAR_EDGE = 30;

/** Returns what the drag does, or null to let it turn the camera. */
export function trimGrab(app: App, rayArgs: (ray: Ray) => Record<string, unknown>, ray: Ray): Hold | null {
  const { tool, paste } = app.ui.trim;
  const pick = (r: Ray) => app.engine.execute<Touched>('trims.pick', rayArgs(r));
  const hit = pick(ray);
  if (!hit.hit) return null;
  const nothing: Hold = { move: () => undefined, end: () => undefined };
  if (tool === 'glue' && !paste) {
    glueAt(app, hit.pattern, hit.x, hit.y);
    return nothing;
  }
  if (tool === 'lace' && !paste) {
    // In the room a hole has no cloth to click: the cloth round it, a little way out, picks it.
    const lacing = lacingOf(app, hit.pattern);
    if (lacing) {
      app.setUi({ selection: { kind: 'trim', of: 'lacing', ids: [lacing.id] } });
      return nothing;
    }
    const hole = holeNear(app, hit.pattern, hit.x, hit.y);
    if (hole !== null) laceAt(app, hole);
    return nothing;
  }
  if (paste || placedPart(tool)) {
    placeAt(app, hit.pattern, hit.x, hit.y);
    return nothing;
  }
  if (tool === 'fasten') {
    if (hit.fastener === undefined) return null;
    fastenAt(app, hit.fastener);
    return nothing;
  }
  if (followsEdges(tool)) {
    if (!hit.edge || hit.edge.off > NEAR_EDGE) return null;
    const from = { pattern: hit.pattern, point: hit.edge.point, at: hit.edge.at };
    let to = from;
    let moved = false;
    return {
      move: (r) => {
        const now = pick(r);
        if (!now.hit || now.pattern !== from.pattern || !now.edge) return;
        to = { pattern: now.pattern, point: now.edge.point, at: now.edge.at };
        moved ||= Math.hypot(now.x - hit.x, now.y - hit.y) > 10;
      },
      end: () => {
        const run = moved ? runBetween(app, from, to) : wholeEdge(from);
        if (run) trimAlong(app, run);
      },
    };
  }
  if (hit.fastener !== undefined) {
    const id = hit.fastener;
    pickFastener(app, id, false);
    const gesture = app.gesture();
    let moved = false;
    return {
      move: (r) => {
        const now = pick(r);
        const f = app.state.garment.trims.fasteners.find((x) => x.id === id);
        moved ||= now.hit && Math.hypot(now.x - hit.x, now.y - hit.y) > 2;
        if (moved && now.hit && f && f.pattern === now.pattern) app.run('fastener.move', { fasteners: [id], x: now.x, y: now.y, gesture }, true);
      },
      end: () => undefined,
    };
  }
  if (hit.zipper) {
    const { id, away } = hit.zipper;
    app.setUi({ selection: { kind: 'trim', of: 'zipper', ids: [id] } });
    if (away > 25) return nothing;
    const gesture = app.gesture();
    return {
      move: (r) => {
        const now = pick(r).zipper;
        if (now?.id === id) app.run('zipper.update', { zipper: id, slider: now.share, gesture }, true);
      },
      end: () => undefined,
    };
  }
  // The nearest topstitch, piping or binding to the place, on its piece.
  let best: { d: number; select: () => void } | null = null;
  for (const x of app.state.trimLines) {
    if (x.pattern !== hit.pattern) continue;
    for (const flat of x.lines) {
      for (let i = 0; i + 3 < flat.length; i += 2) {
        const [ax, ay, bx, by] = [flat[i]!, flat[i + 1]!, flat[i + 2]!, flat[i + 3]!];
        const l2 = (bx - ax) ** 2 + (by - ay) ** 2 || 1;
        const u = Math.max(0, Math.min(1, ((hit.x - ax) * (bx - ax) + (hit.y - ay) * (by - ay)) / l2));
        const d = Math.hypot(hit.x - ax - u * (bx - ax), hit.y - ay - u * (by - ay));
        if (d < 12 && (!best || d < best.d)) best = { d, select: () => app.setUi({ selection: { kind: 'trim', of: x.kind, ids: [x.id] } }) };
      }
    }
  }
  if (!best) return null;
  best.select();
  return nothing;
}
