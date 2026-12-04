// The mesh each piece is simulated with, drawn over it on the pattern table while it is asked for.

import type { App } from './app';
import { CommandError, type GarmentData, type PatternData } from './engine';
import type { P } from './nodes';
import { toTable } from './view2d';

interface FlatPiece {
  pattern: number;
  points: number[];
  triangles: number[];
}

/** The mesh as it was last asked for, and for which garment. */
let cached: { of: GarmentData; pieces: FlatPiece[] } | null = null;

export function drawMesh(app: App, ctx: CanvasRenderingContext2D, toScreen: (q: P) => P, ink: string): void {
  const g = app.state.garment;
  if (!app.state.view.show.table_mesh || g.patterns.length === 0) return;
  if (cached?.of !== g) {
    try {
      cached = { of: g, pieces: app.engine.execute<{ pieces: FlatPiece[] }>('cloth.flat', {}).pieces };
    } catch (error) {
      if (!(error instanceof CommandError)) throw error;
      cached = { of: g, pieces: [] };
    }
  }
  ctx.save();
  ctx.strokeStyle = ink;
  ctx.globalAlpha = 0.35;
  ctx.lineWidth = 0.6;
  ctx.beginPath();
  for (const piece of cached.pieces) {
    const p = g.patterns.find((x) => x.id === piece.pattern) as PatternData | undefined;
    if (!p) continue;
    const at = (i: number): P => toScreen(toTable(p, [piece.points[2 * i]!, piece.points[2 * i + 1]!]));
    for (let k = 0; k + 2 < piece.triangles.length; k += 3) {
      const [a, b, c] = [at(piece.triangles[k]!), at(piece.triangles[k + 1]!), at(piece.triangles[k + 2]!)];
      ctx.moveTo(a[0], a[1]);
      ctx.lineTo(b[0], b[1]);
      ctx.lineTo(c[0], c[1]);
      ctx.closePath();
    }
  }
  ctx.stroke();
  ctx.restore();
}
