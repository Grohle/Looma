// The details tool in the fitting room: the same clicks as on the table, on the hanging cloth.

import type { App } from './app';
import { detailAlong, detailFollowsEdges, nearestDetailLine, pickDetail, runBetween, wholeEdge } from './details';
import type { Hold, Ray } from './view3d';

interface Touched {
  hit: boolean;
  pattern: number;
  x: number;
  y: number;
  edge?: { point: number; at: number; off: number };
}

/** How near an edge, or paint or tape (mm, on the cloth), a click has to be to mean it. */
const NEAR_EDGE = 30;

/** Returns what the drag does, or null to let it turn the camera. */
export function detailGrab(app: App, rayArgs: (ray: Ray) => Record<string, unknown>, ray: Ray): Hold | null {
  const { tool } = app.ui.detail;
  const pick = (r: Ray) => app.engine.execute<Touched>('trims.pick', rayArgs(r));
  const hit = pick(ray);
  if (!hit.hit) return null;
  const nothing: Hold = { move: () => undefined, end: () => undefined };
  if (detailFollowsEdges(tool)) {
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
        // A click on a tape with the tape in hand picks it, rather than lay another.
        const taped = !moved && tool === 'tape' ? nearestDetailLine(app.state.detailLines.filter((l) => l.kind === 'tape'), hit.pattern, hit.x, hit.y) : null;
        if (taped && taped.distance < NEAR_EDGE) return pickDetail(app, taped.line);
        const run = moved ? runBetween(app, from, to) : wholeEdge(from);
        if (run) detailAlong(app, run);
      },
    };
  }
  const line = nearestDetailLine(app.state.detailLines, hit.pattern, hit.x, hit.y);
  if (line && line.distance < NEAR_EDGE) {
    pickDetail(app, line.line);
    return nothing;
  }
  return null;
}
