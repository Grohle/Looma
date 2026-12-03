// Pictures for the checks, made here: a PNG of any size from a function that gives each pixel its colour.
import { deflateSync } from 'node:zlib';

const table = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc = (bytes) => (bytes.reduce((c, b) => table[(c ^ b) & 255] ^ (c >>> 8), 0xffffffff) ^ 0xffffffff) >>> 0;

function chunk(kind, data) {
  const body = Buffer.concat([Buffer.from(kind), data]);
  const out = Buffer.alloc(8 + body.length);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc(body), 4 + body.length);
  return out;
}

/** `color(x, y)` gives red, green, blue and opacity, 0 to 255. `ppi` says how large it is. */
export function png(width, height, color, ppi = 150) {
  const raw = Buffer.alloc(height * (width * 4 + 1));
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) raw.set(color(x, y).map((v) => Math.max(0, Math.min(255, Math.round(v)))), y * (width * 4 + 1) + 1 + x * 4);
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 6, 0, 0, 0], 8);
  const size = Buffer.alloc(9);
  size.writeUInt32BE(Math.round(ppi / 0.0254), 0);
  size.writeUInt32BE(Math.round(ppi / 0.0254), 4);
  size[8] = 1;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10]), chunk('IHDR', head), chunk('pHYs', size), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

/** A tartan of 60 mm, two colours crossing over a third. */
export const tartan = () =>
  png(240, 240, (x, y) => {
    const band = (v) => (v % 240 < 60 ? 1 : v % 240 > 140 && v % 240 < 156 ? 2 : 0);
    const of = [[34, 62, 92], [150, 28, 34], [236, 214, 120]];
    const [a, b] = [of[band(x)], of[band(y)]];
    const over = (x + y) % 4 < 2;
    const c = over ? a : b;
    return [...c.map((v, k) => v * 0.7 + (over ? b : a)[k] * 0.3), 255];
  }, 101.6);

/** An arrow pointing up to the right, with a dot at its top left: whatever way it is turned is seen. */
export const arrow = () =>
  png(160, 160, (x, y) => {
    const shaft = Math.abs(x + y - 160) < 14 && x > 30 && x < 130;
    const head = x > 84 && y < 76 && x - y > 34 - 10 && (x > 124 || y < 36);
    const dot = Math.hypot(x - 28, y - 28) < 16;
    const ring = Math.max(Math.abs(x - 80), Math.abs(y - 80)) > 74;
    return dot ? [240, 180, 20, 255] : shaft || head ? [220, 30, 40, 255] : ring ? [20, 20, 20, 255] : [255, 255, 255, 0];
  });

/** Lace: holes in a net. */
export const lace = () =>
  png(96, 96, (x, y) => {
    const hole = Math.hypot((x % 48) - 24, (y % 48) - 24) < 17 || Math.hypot(((x + 24) % 48) - 24, ((y + 24) % 48) - 24) < 5;
    return hole ? [255, 255, 255, 0] : [245, 240, 232, 255];
  }, 120);
