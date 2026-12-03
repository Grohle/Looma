// The open plugin package, `.loomaplugin`: one JSON file anybody can write, read and review.
//
//   { "looma-plugin": 1, "files": [ { "name": "manifest.json", "text": "..." },
//                                   { "name": "shape.png", "base64": "..." } ] }
//
// Names follow the rule of an .rpk's container: relative paths of plain segments, no `..`, no
// leading dot or slash, none twice. Nothing is compressed, so nothing can unpack to more than it is.
//
// Shared by the interface and tools/plugin-pack.mjs (Node's type stripping), hence the `.ts` import.

import { fromBase64, type RpkFile, toBase64, validEntryName } from './rpk.ts';

export const BUNDLE_VERSION = 1;
const MAX_FILES = 256;

export class BundleError extends Error {}

export function readBundle(bytes: Uint8Array): RpkFile[] {
  let json: unknown;
  try {
    json = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  } catch {
    throw new BundleError('the file is not JSON');
  }
  const root = json as { 'looma-plugin'?: unknown; files?: unknown } | null;
  if (typeof root !== 'object' || root === null || root['looma-plugin'] === undefined) throw new BundleError('the file is not a Looma plugin');
  if (root['looma-plugin'] !== BUNDLE_VERSION) throw new BundleError(`the package is of version ${String(root['looma-plugin'])}; this Looma reads ${BUNDLE_VERSION}`);
  if (!Array.isArray(root.files) || root.files.length > MAX_FILES) throw new BundleError(`"files" must be a list of at most ${MAX_FILES}`);
  const seen = new Set<string>();
  return root.files.map((entry: unknown) => {
    const { name, text, base64 } = (typeof entry === 'object' && entry !== null ? entry : {}) as Record<string, unknown>;
    if (typeof name !== 'string' || !validEntryName(name)) throw new BundleError(`"${String(name).slice(0, 80)}" is not a file name a package can hold`);
    if (seen.has(name)) throw new BundleError(`"${name}" is in the package twice`);
    seen.add(name);
    if (typeof text === 'string' && base64 === undefined) return { name, bytes: new TextEncoder().encode(text) };
    const data = typeof base64 === 'string' && text === undefined ? fromBase64(base64) : null;
    if (!data) throw new BundleError(`"${name}" needs either "text" or valid "base64"`);
    return { name, bytes: data };
  });
}

/** Writes a package: what is UTF-8 goes in as text, so that it can be read in any editor. */
export function writeBundle(files: readonly RpkFile[]): string {
  const entries = files.map(({ name, bytes }) => {
    try {
      const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
      return { name, text };
    } catch {
      return { name, base64: toBase64(bytes) };
    }
  });
  const out = `${JSON.stringify({ 'looma-plugin': BUNDLE_VERSION, files: entries }, null, 1)}\n`;
  readBundle(new TextEncoder().encode(out));
  return out;
}
