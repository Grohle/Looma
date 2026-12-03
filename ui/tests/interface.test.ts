// Rules the interface keeps, checked on its sources: every text in two languages, a chrome
// without colour, and helpers that behave.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { safeFileName } from '../src/host';
import { fold, score } from '../src/panels/palette';
import { allStrings, setLang, t } from '../src/strings';
import { insidePolygon, nearestOnPolyline } from '../src/view2d';
import { cameraFrame, hexToRgb, viewProjection } from '../src/view3d';

const src = new URL('../src/', import.meta.url).pathname;

function files(dir: string, extension: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(dir, e.name), extension) : e.name.endsWith(extension) ? [join(dir, e.name)] : []));
}

describe('strings', () => {
  it('exist in English and Spanish with the same placeholders', () => {
    for (const [key, [en, es]] of Object.entries(allStrings())) {
      expect(en.trim(), key).not.toBe('');
      expect(es.trim(), key).not.toBe('');
      const holes = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
      expect(holes(es), key).toEqual(holes(en));
    }
  });

  it('fill placeholders and follow the language', () => {
    setLang('es');
    expect(t('file.saved', { name: 'falda.looma' })).toBe('Guardado falda.looma');
    expect(t('status.points', { count: 2444 })).toBe('2444 puntos');
    setLang('en');
    expect(t('status.points', { count: 2444 })).toBe('2,444 points');
  });

  it('are all used, and every key used exists', () => {
    const code = files(src, '.ts').map((f) => readFileSync(f, 'utf8')).join('\n');
    const known = new Set(Object.keys(allStrings()));
    for (const match of code.matchAll(/\bt\('([a-zA-Z0-9.-]+)'/g)) expect(known.has(match[1]!), `t('${match[1]}') has no entry`).toBe(true);
    for (const key of known) {
      const prefix = key.slice(0, key.lastIndexOf('.') + 1);
      const used = code.includes(`'${key}'`) || code.includes(`t(\`${prefix}\${`);
      expect(used, `the string ${key} is never used`).toBe(true);
    }
  });
});

describe('the chrome is achromatic', () => {
  it('has no colour with a hue in any stylesheet', () => {
    for (const file of files(src, '.css')) {
      const css = readFileSync(file, 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
      for (const [hex] of css.matchAll(/#[0-9a-fA-F]{3,8}\b/g)) {
        const [r, g, b] = hexToRgb(hex.slice(0, hex.length === 4 ? 4 : 7));
        expect(r === g && g === b, `${hex} in ${file}`).toBe(true);
      }
      for (const [, r, g, b] of css.matchAll(/rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)/g)) expect(r === g && g === b, `rgb(${r},${g},${b}) in ${file}`).toBe(true);
      expect(/\b(hsl|oklch|oklab|lab|lch|color)\(/.test(css), `a colour function in ${file}`).toBe(false);
      expect(/:\s*(red|blue|green|orange|yellow|purple|pink|teal|cyan|magenta)\b/.test(css), `a named colour in ${file}`).toBe(false);
    }
  });
});

/** A style's value cut at its spaces, except those inside brackets. */
function words(value: string): string[] {
  const out = [''];
  let depth = 0;
  for (const c of value.trim()) {
    if (c === '(') depth++;
    if (c === ')') depth--;
    if (/\s/.test(c) && depth === 0) out.push('');
    else out[out.length - 1] += c;
  }
  return out.filter((w) => w !== '');
}

describe('spacing', () => {
  it('uses the steps of the scale and nothing else', () => {
    const allowed = /^(0|auto|inherit|var\(--(s[1-5]|gap|pad|rail)\)|calc\(.*\)|env\(.*\)|max\(.*\))$/;
    for (const file of files(src, '.css')) {
      const css = readFileSync(file, 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
      for (const [, property, value] of css.matchAll(/(?:^|[\s;{])((?:row-|column-)?gap|padding(?:-\w+)?|margin(?:-\w+)?):\s*([^;}]+)/g)) {
        for (const word of words(value!)) expect(allowed.test(word) && !/\d(px|em|rem)\b/.test(word), `${property}: ${value} in ${file}`).toBe(true);
      }
    }
  });

  it('gives every control one of the two heights', () => {
    const css = readFileSync(join(src, 'styles/components.css'), 'utf8');
    for (const name of ['.btn', '.icon-btn', '.seg button', '.tab', '.search', '.doc-name', '.menu-item', '.ov .icon-btn']) {
      const block = css.split(`\n${name} {`)[1]?.split('}')[0] ?? '';
      expect(block, name).toMatch(/height: var\(--control(-lg)?\)/);
    }
  });
});

describe('helpers', () => {
  it('reads short and long hex colours', () => {
    expect(hexToRgb('#fff')).toEqual([1, 1, 1]);
    expect(hexToRgb('#ffffff')).toEqual([1, 1, 1]);
    expect(hexToRgb(' #000 ')).toEqual([0, 0, 0]);
    expect(hexToRgb('#336699')).toEqual([0x33 / 255, 0x66 / 255, 0x99 / 255]);
    expect(hexToRgb('tomato')).toEqual([0.5, 0.5, 0.5]);
  });

  it('makes file names safe', () => {
    expect(safeFileName('My shirt', 'looma')).toBe('My shirt.looma');
    expect(safeFileName('a/b\\c:d*?"<>|', 'obj')).toBe('a b c d.obj');
    expect(safeFileName('  ..  ', 'svg')).toBe('garment.svg');
    expect(safeFileName('x'.repeat(300), 'png').length).toBe(84);
  });

  it('searches without accents and ranks word starts first', () => {
    expect(fold('Patrón Cosído')).toBe('patron cosido');
    expect(score('patron', 'Eliminar patrón')).toBeGreaterThan(0);
    expect(score('sew edges', 'Sew edges')).toBeGreaterThan(score('sew edges', 'Unpick edges then sew'));
    expect(score('zip', 'Sew edges')).toBe(0);
    expect(score('sew zip', 'Sew edges')).toBe(0);
  });

  it('finds points in polygons and on polylines', () => {
    const square: [number, number][] = [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ];
    expect(insidePolygon([5, 5], square)).toBe(true);
    expect(insidePolygon([15, 5], square)).toBe(false);
    const n = nearestOnPolyline([5, 3], [
      [0, 0],
      [10, 0],
      [10, 10],
    ]);
    expect(n.distance).toBeCloseTo(3);
    expect(n.at).toBeCloseTo(0.25);
    expect(n.where).toEqual([5, 0]);
  });

  it('projects the camera target to the centre of the view', () => {
    const camera = { target: [100, 900, -50] as [number, number, number], yaw: 35, pitch: 12, distance: 4000 };
    const m = viewProjection(camera, 1.5);
    const [x, y, z] = camera.target;
    const clip = [0, 1, 2, 3].map((r) => m[r]! * x + m[4 + r]! * y + m[8 + r]! * z + m[12 + r]!);
    expect(clip[0]! / clip[3]!).toBeCloseTo(0, 5);
    expect(clip[1]! / clip[3]!).toBeCloseTo(0, 5);
    expect(clip[3]!).toBeCloseTo(4000, 1);
    // A point to the camera's right lands on the right of the screen, one above it at the top.
    const { right, up } = cameraFrame(camera);
    const side = [x + right[0] * 100, y + right[1] * 100, z + right[2] * 100];
    const sx = (m[0]! * side[0]! + m[4]! * side[1]! + m[8]! * side[2]! + m[12]!) / 4000;
    expect(sx).toBeGreaterThan(0);
    const top = [x + up[0] * 100, y + up[1] * 100, z + up[2] * 100];
    const sy = (m[1]! * top[0]! + m[5]! * top[1]! + m[9]! * top[2]! + m[13]!) / 4000;
    expect(sy).toBeGreaterThan(0);
  });
});
