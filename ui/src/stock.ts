// Remnants kept from one garment to the next: what is left of a fabric is worth something only if
// another garment can use it up. Kept by this copy of the application, beside its settings.

const KEY = 'looma-stock';

export interface Kept {
  name: string;
  /** The fabric it is of, by name and colour: other garments have fabrics of their own. */
  fabric: string;
  color: string;
  width: number;
  length: number;
  shape: [number, number][];
}

const number = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);

function sound(v: unknown): v is Kept {
  const k = v as Kept;
  return typeof k === 'object' && k !== null && typeof k.name === 'string' && typeof k.fabric === 'string' && /^#[0-9a-f]{6}$/i.test(k.color) && number(k.width) && number(k.length) && Array.isArray(k.shape) && k.shape.every((p) => Array.isArray(p) && p.length === 2 && p.every(number));
}

export function stock(): Kept[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(raw) ? raw.filter(sound) : [];
  } catch {
    return [];
  }
}

/** Returns whether it could be written: private windows have no storage. */
export function keep(list: Kept[]): boolean {
  try {
    localStorage.setItem(KEY, JSON.stringify(list));
    return true;
  } catch {
    return false;
  }
}
