// What the cloth is dressed in: the engine says what is drawn on each piece (`fabric.drawing`) and makes
// the pictures it names; this keeps both, and the pictures as canvases for the pattern table and the lists.

import type { App } from './app';

/** `x' = a x + b y + c`, `y' = d x + e y + f`. */
export type Affine = [number, number, number, number, number, number];

/** How a surface takes the light. The engine's `render::Material`, number by number. */
export interface DrawMaterial {
  warp: string;
  weft: string;
  weave: number;
  threads: number;
  depth: number;
  fuzz: number;
  roughness: number;
  kind: number;
  metalness: number;
  reflection: number;
  specular: string;
  opacity: number;
  emission: string;
  colors: string[];
  amounts: number[];
  /** From the pattern to the pictures, and to the fabric. */
  onto: Affine;
  fabric: Affine;
  laid: Affine | null;
  /** The keys of its pictures. */
  color: string | null;
  surface: string | null;
  normal: string | null;
}

export interface DrawDecal {
  material: DrawMaterial;
  back: boolean;
  frame: [number, number, number, number];
  tile: [boolean, boolean];
  fill: number;
  fillColor: string;
  lift: number;
}

export interface DrawPiece {
  pattern: number;
  /** The face, the back and the cut edge. */
  sides: [DrawMaterial, DrawMaterial, DrawMaterial];
  /** Whether the back has a look of its own. */
  own: boolean;
  decals: DrawDecal[];
}

export interface Drawing {
  pieces: DrawPiece[];
  fabrics: { fabric: number; material: DrawMaterial }[];
  images: { image: number; key: string | null }[];
  styles: { style: number; key: string | null }[];
}

export const GLASS = 7;

/** A picture and its smaller copies, each half the one before. */
interface Canvases {
  levels: HTMLCanvasElement[];
  clear: boolean;
}

const CANVASES = 40;

export class Dress {
  drawing: Drawing = { pieces: [], fabrics: [], images: [], styles: [] };
  private revision = -1;
  private canvases = new Map<string, Canvases | null>();
  private tinted = new Map<string, HTMLCanvasElement>();
  private asked = new Map<string, boolean>();

  constructor(private app: App) {}

  /** The drawing as the garment is now. */
  now(): Drawing {
    if (this.revision !== this.app.state.revision) {
      this.revision = this.app.state.revision;
      this.drawing = this.app.engine.execute<Drawing>('fabric.drawing');
    }
    return this.drawing;
  }

  /** As it is in a colourway that need not be the one worn. */
  of(colorway: number): Drawing {
    this.revision = -1;
    return this.app.engine.execute<Drawing>('fabric.drawing', { colorway });
  }

  piece(pattern: number): DrawPiece | undefined {
    return this.now().pieces.find((p) => p.pattern === pattern);
  }

  /** A picture's pixels, freshly made. */
  pixels(key: string): { width: number; height: number; data: Uint8Array } | null {
    return this.app.engine.sheet(key);
  }

  private levels(key: string): Canvases | null {
    const known = this.canvases.get(key);
    if (known !== undefined) {
      this.canvases.delete(key);
      this.canvases.set(key, known);
      return known;
    }
    const p = this.pixels(key);
    let made: Canvases | null = null;
    if (p) {
      const whole = document.createElement('canvas');
      [whole.width, whole.height] = [p.width, p.height];
      const data = new ImageData(new Uint8ClampedArray(p.data), p.width, p.height);
      whole.getContext('2d')?.putImageData(data, 0, 0);
      let clear = false;
      for (let i = 3; i < p.data.length && !clear; i += 4) clear = p.data[i]! < 255;
      made = { levels: [whole], clear };
      for (let last = whole; last.width > 32 && last.height > 32; ) {
        const half = document.createElement('canvas');
        [half.width, half.height] = [Math.ceil(last.width / 2), Math.ceil(last.height / 2)];
        half.getContext('2d')?.drawImage(last, 0, 0, half.width, half.height);
        made.levels.push(half);
        last = half;
      }
    }
    this.canvases.set(key, made);
    if (this.canvases.size > CANVASES) {
      const oldest = this.canvases.keys().next().value as string;
      this.canvases.delete(oldest);
      for (const k of [...this.tinted.keys()]) if (k.startsWith(`${oldest}|`)) this.tinted.delete(k);
    }
    return made;
  }

  /** Whether a picture has see-through parts. */
  isClear(key: string): boolean {
    const known = this.asked.get(key);
    if (known !== undefined) return known;
    const clear = this.levels(key)?.clear ?? false;
    this.asked.set(key, clear);
    return clear;
  }

  /** A picture with a colour laid over it, about as large as it is to be shown (`wide` pixels). */
  canvas(key: string, color: string, wide: number): HTMLCanvasElement | null {
    const all = this.levels(key);
    if (!all) return null;
    let level = 0;
    while (level + 1 < all.levels.length && all.levels[level + 1]!.width >= wide) level++;
    const plain = all.levels[level]!;
    if (/^#?f{6}$/i.test(color)) return plain;
    const name = `${key}|${level}`;
    const known = this.tinted.get(name);
    if (known?.dataset.color === color) return known;
    const out = known ?? document.createElement('canvas');
    [out.width, out.height] = [plain.width, plain.height];
    const ctx = out.getContext('2d');
    if (!ctx) return plain;
    ctx.drawImage(plain, 0, 0);
    ctx.globalCompositeOperation = 'multiply';
    ctx.fillStyle = color;
    ctx.fillRect(0, 0, out.width, out.height);
    ctx.globalCompositeOperation = 'destination-in';
    ctx.drawImage(plain, 0, 0);
    out.dataset.color = color;
    this.tinted.set(name, out);
    return out;
  }

  /** A little picture of a fabric for the lists, or null when its colour says it all. */
  swatch(fabric: number): string | null {
    const m = this.now().fabrics.find((f) => f.fabric === fabric)?.material;
    return m?.color ? this.thumb(m.color, m.warp) : null;
  }

  private thumbs = new Map<string, string>();

  /** A picture as a small one that fits in a style. */
  thumb(key: string | null, color = '#ffffff'): string | null {
    if (!key) return null;
    const name = `${key}|${color}`;
    const known = this.thumbs.get(name);
    if (known) return known;
    const from = this.canvas(key, color, 64);
    if (!from) return null;
    const out = document.createElement('canvas');
    const k = 64 / Math.max(from.width, from.height);
    [out.width, out.height] = [Math.max(1, Math.round(from.width * k)), Math.max(1, Math.round(from.height * k))];
    out.getContext('2d')?.drawImage(from, 0, 0, out.width, out.height);
    const url = out.toDataURL();
    if (this.thumbs.size > 400) this.thumbs.clear();
    this.thumbs.set(name, url);
    return url;
  }
}

const inverse = (m: Affine): Affine => {
  const det = m[0] * m[4] - m[1] * m[3];
  const [a, b, d, e] = [m[4] / det, -m[1] / det, -m[3] / det, m[0] / det];
  return [a, b, -(a * m[2] + b * m[5]), d, e, -(d * m[2] + e * m[5])];
};

/** Where the pattern's coordinates fall on the screen, as a drawing context wants it. */
export type ToScreen = Affine;

const after = (t: Affine, f: Affine): Affine => [t[0] * f[0] + t[1] * f[3], t[0] * f[1] + t[1] * f[4], t[0] * f[2] + t[1] * f[5] + t[2], t[3] * f[0] + t[4] * f[3], t[3] * f[1] + t[4] * f[4], t[3] * f[2] + t[4] * f[5] + t[5]];

/**
 * Paints what a piece wears on a 2D canvas, inside `path` (the piece's outline, already on the screen).
 * `back` paints what is seen from behind.
 */
export function paintPiece(ctx: CanvasRenderingContext2D, dress: Dress, piece: DrawPiece, path: () => void, screen: ToScreen, back = false): void {
  const m = piece.sides[back ? 1 : 0];
  /** The place of a whole picture on the screen: 0 to 1 across and down. */
  const place = (onto: Affine) => after(screen, inverse(onto));
  const set = (p: Affine, w: number, h: number, ratio: DOMMatrix) => ctx.setTransform(ratio.multiply(new DOMMatrix([p[0] / w, p[3] / w, p[1] / h, p[4] / h, p[2], p[5]])));
  const base = ctx.getTransform();
  ctx.save();
  path();
  ctx.clip();
  const picture = m.color ? place(m.onto) : null;
  if (m.color && picture) {
    const wide = Math.hypot(picture[0], picture[3]) * base.a;
    const canvas = dress.canvas(m.color, m.warp, wide);
    const fill = canvas && ctx.createPattern(canvas, 'repeat');
    if (canvas && fill && wide > 1.5) {
      set(picture, canvas.width, canvas.height, base);
      ctx.globalAlpha = Math.max(m.opacity, 0.15);
      ctx.fillStyle = fill;
      // Everything there is, in the picture's own pixels.
      const inv = ctx.getTransform().inverse();
      const corners = [[0, 0], [ctx.canvas.width, 0], [0, ctx.canvas.height], [ctx.canvas.width, ctx.canvas.height]].map(([x, y]) => inv.transformPoint({ x, y }));
      const xs = corners.map((c) => c.x);
      const ys = corners.map((c) => c.y);
      ctx.fillRect(Math.min(...xs), Math.min(...ys), Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
      ctx.globalAlpha = 1;
    }
  }
  for (const d of piece.decals) {
    if (d.back !== back || !d.material.color) continue;
    const at = place(d.material.onto);
    const wide = Math.hypot(at[0], at[3]) * base.a;
    const canvas = dress.canvas(d.material.color, d.material.warp, wide);
    if (!canvas || wide < 2) continue;
    const [l, t, r, b] = d.frame;
    ctx.save();
    ctx.globalAlpha = d.material.opacity;
    const [w, h] = [canvas.width, canvas.height];
    const one = (dx: number, dy: number) => {
      ctx.save();
      set(after(at, [1, 0, dx, 0, 1, dy]), w, h, base);
      ctx.beginPath();
      ctx.rect(l * w, t * h, (r - l) * w, (b - t) * h);
      ctx.clip();
      if (d.fill === 3) {
        ctx.fillStyle = d.fillColor;
        ctx.fillRect(l * w, t * h, (r - l) * w, (b - t) * h);
      }
      if (d.fill === 1) {
        // The rows at the edge drawn out to the frame.
        const [x0, x1, y0, y1] = [Math.min(l, 0) * w, Math.max(r, 1) * w, Math.min(t, 0) * h, Math.max(b, 1) * h];
        const part = (sx: number, sy: number, sw: number, sh: number, x: number, y: number, x2: number, y2: number) => x2 > x && y2 > y && ctx.drawImage(canvas, sx, sy, sw, sh, x, y, x2 - x, y2 - y);
        part(0, 0, 1, h, x0, 0, 0, h);
        part(w - 1, 0, 1, h, w, 0, x1, h);
        part(0, 0, w, 1, 0, y0, w, 0);
        part(0, h - 1, w, 1, 0, h, w, y1);
        for (const [cx, sx] of [[0, 0], [1, w - 1]] as const) for (const [cy, sy] of [[0, 0], [1, h - 1]] as const) part(sx, sy, 1, 1, cx ? w : x0, cy ? h : y0, cx ? x1 : 0, cy ? y1 : 0);
      }
      const [i0, i1, j0, j1] = d.fill === 2 ? [Math.floor(l), Math.ceil(r), Math.floor(t), Math.ceil(b)] : [0, 1, 0, 1];
      for (let i = i0; i < i1; i++) for (let j = j0; j < j1; j++) ctx.drawImage(canvas, i * w, j * h);
      ctx.restore();
    };
    if (!d.tile[0] && !d.tile[1]) one(0, 0);
    else {
      // As many copies as can be on the screen.
      const inv = inverse(at);
      const corners = [[0, 0], [ctx.canvas.width / base.a, 0], [0, ctx.canvas.height / base.d], [ctx.canvas.width / base.a, ctx.canvas.height / base.d]].map(([x, y]) => [inv[0] * x! + inv[1] * y! + inv[2], inv[3] * x! + inv[4] * y! + inv[5]] as const);
      const range = (k: 0 | 1, lo: number, size: number) => {
        if (!d.tile[k]) return [0, 0] as const;
        const v = corners.map((c) => (c[k] - lo) / size);
        return [Math.max(-400, Math.floor(Math.min(...v))), Math.min(400, Math.ceil(Math.max(...v)))] as const;
      };
      const [i0, i1] = range(0, l, r - l);
      const [j0, j1] = range(1, t, b - t);
      for (let i = i0; i <= i1; i++) for (let j = j0; j <= j1; j++) one(i * (r - l), j * (b - t));
    }
    ctx.restore();
  }
  ctx.restore();
}
