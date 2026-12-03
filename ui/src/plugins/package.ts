// Opening a plugin package of either kind: the container, then the manifest, then whether every file
// the manifest names is there. Adapted from openPackage in Repackshot's src/plugins/host.ts.

import { readBundle } from './bundle.ts';
import { type Manifest, neededFiles, parseManifest } from './manifest.ts';
import { isRpk, parseKey, RpkError, unpackRpk } from './rpk.ts';

/** The largest package that is read at all. */
export const MAX_PACKAGE_BYTES = 64 * 1024 * 1024;

/**
 * What to ask a file dialog for. The desktop shell refuses extensions of more than eight letters
 * (cc-app/src/dialogs.rs), which would leave its dialog closed: there, every file is offered.
 */
export function packageExtensions(host: 'desktop' | 'android' | 'browser'): string[] {
  return host === 'desktop' ? [] : ['loomaplugin', 'rpk'];
}

/** Why something about a plugin did not happen; the interface words each one. */
export type PluginFault =
  /** The file is neither kind of package, or damaged. */
  | 'PACKAGE'
  | 'SIZE'
  /** The activation key does not open the package, or is not a key at all. */
  | 'KEY'
  | 'MANIFEST'
  /** The plugin speaks a version of the ABI this Looma does not. */
  | 'ABI'
  /** Its WebAssembly module imports something its manifest says it does not. */
  | 'IMPORTS'
  | 'STORE'
  /** Its worker did not start, or stopped. */
  | 'START'
  | 'TIMEOUT'
  /** It asked for more commands than one run may. */
  | 'LIMIT'
  /** It asked for something plugins may not do, or that its permissions do not cover. */
  | 'FORBIDDEN'
  /** It said itself that it failed. */
  | 'FAILED'
  /** The garment changed while the plugin was working on a copy of it. */
  | 'CHANGED'
  | 'STOPPED';

export class PluginError extends Error {
  constructor(
    readonly fault: PluginFault,
    message: string,
  ) {
    super(message);
    this.name = 'PluginError';
  }
}

export interface OpenedPlugin {
  manifest: Manifest;
  files: Map<string, Uint8Array>;
}

/** Opens a package in memory. `key` is the activation key of an .rpk; an open package has none. */
export async function openPackage(bytes: Uint8Array, key: string | null, subtle?: SubtleCrypto): Promise<OpenedPlugin> {
  if (bytes.length > MAX_PACKAGE_BYTES) throw new PluginError('SIZE', `${bytes.length} bytes; a package has at most ${MAX_PACKAGE_BYTES}`);
  let list;
  let header = null;
  try {
    if (isRpk(bytes)) ({ header, files: list } = await unpackRpk(bytes, parseKey(key ?? ''), subtle ? { subtle } : {}));
    else list = readBundle(bytes);
  } catch (error) {
    const wrongKey = error instanceof RpkError && (error.code === 'KEY' || error.code === 'BAD_KEY');
    throw new PluginError(wrongKey ? 'KEY' : 'PACKAGE', error instanceof Error ? error.message : String(error));
  }
  const files = new Map(list.map((f) => [f.name, f.bytes] as const));
  const raw = files.get('manifest.json');
  if (!raw) throw new PluginError('MANIFEST', 'the package has no manifest.json');
  let json: unknown;
  try {
    json = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(raw));
  } catch {
    throw new PluginError('MANIFEST', 'manifest.json is not JSON');
  }
  const abi = (json as { abi?: unknown } | null)?.abi;
  const parsed = parseManifest(json);
  if (!parsed.ok) throw new PluginError(typeof abi === 'number' && parsed.problems.some((p) => p.startsWith('abi ')) ? 'ABI' : 'MANIFEST', `manifest.json: ${parsed.problems.slice(0, 12).join(', ')}`);
  const m = parsed.manifest;
  if (header && (m.id !== header.id || m.version !== header.version || m.abi !== header.abi)) throw new PluginError('MANIFEST', `the manifest (${m.id} ${m.version}) is not the package's header (${header.id} ${header.version})`);
  const missing = neededFiles(m).filter((name) => !files.has(name));
  if (missing.length > 0) throw new PluginError('MANIFEST', `the package lacks ${missing.join(', ')}`);
  return { manifest: m, files };
}
