// The installed plugins: reading a package before it is installed, keeping it, switching it on and
// off, and starting it. Adapted from Repackshot's src/plugins/host.ts, without its registry: plugins
// are installed from a file the person chose, and nothing here ever downloads anything.

import { commit, LIMITS, rehearse, type RunEngine, type RunLimits } from './garment.ts';
import { checkArguments, type Manifest } from './manifest.ts';
import { openPackage, type OpenedPlugin, PluginError, type PluginFault } from './package.ts';
import { sha256Hex } from './rpk.ts';
import { ImageSession, type Spawn, startWorker } from './session.ts';
import type { PluginStore, StoredPlugin } from './store.ts';
import type { Label } from '../engine';

export interface ManagerDeps {
  store: PluginStore | Promise<PluginStore>;
  spawn: Spawn;
  /** A fresh engine for a garment plugin to work in. */
  copy(): Promise<RunEngine>;
  now?(): number;
  limits?: RunLimits;
  startTimeoutMs?: number;
}

export interface InstalledPlugin {
  id: string;
  bytes: number;
  sha256: string;
  enabled: boolean;
  installedAt: number;
  /** Null when the kept package no longer opens; `problem` says why. */
  manifest: Manifest | null;
  problem: PluginFault | null;
}

/** A package that opened and has not been installed: what the person is shown before saying yes. */
export interface Candidate {
  manifest: Manifest;
  bytes: Uint8Array;
  sha256: string;
  key: string | null;
  /** The installed plugin it would replace. */
  replaces: InstalledPlugin | null;
}

export class PluginManager {
  installed: InstalledPlugin[] = [];
  /** Installed plugins outlast the session. */
  persistent = false;
  private listeners: (() => void)[] = [];
  private readonly store: Promise<PluginStore>;
  private readonly opened = new Map<string, OpenedPlugin>();
  private readonly sessions = new Map<string, Promise<ImageSession>>();

  constructor(private readonly deps: ManagerDeps) {
    this.store = Promise.resolve(deps.store);
  }

  subscribe(listener: () => void): () => void {
    this.listeners.push(listener);
    return () => {
      this.listeners = this.listeners.filter((l) => l !== listener);
    };
  }

  /** Reads what is installed. A package that does not open is listed with its problem, never run. */
  async refresh(): Promise<void> {
    const store = await this.store;
    const installed: InstalledPlugin[] = [];
    for (const p of await store.list()) {
      const entry = { id: p.id, bytes: p.bytes.byteLength, sha256: p.sha256, enabled: p.enabled, installedAt: p.installedAt };
      try {
        const opened = await this.open(p.id, p);
        installed.push({ ...entry, manifest: opened.manifest, problem: null });
      } catch (error) {
        installed.push({ ...entry, enabled: false, manifest: null, problem: error instanceof PluginError ? error.fault : 'STORE' });
      }
    }
    this.installed = installed;
    this.persistent = store.persistent;
    for (const listener of this.listeners) listener();
  }

  private async open(id: string, stored: StoredPlugin): Promise<OpenedPlugin> {
    const known = this.opened.get(id);
    if (known) return known;
    const opened = await openPackage(new Uint8Array(stored.bytes), await (await this.store).key(id));
    this.opened.set(id, opened);
    return opened;
  }

  /** Opens a package to show what it is. Nothing is kept and none of its code runs. */
  async inspect(bytes: Uint8Array, key: string | null): Promise<Candidate> {
    const { manifest } = await openPackage(bytes, key);
    // WebCrypto is missing on a page served over plain http from another machine.
    const sha256 = globalThis.crypto?.subtle ? await sha256Hex(bytes) : '';
    return { manifest, bytes, sha256, key: key?.trim() || null, replaces: this.installed.find((p) => p.id === manifest.id) ?? null };
  }

  async install(candidate: Candidate): Promise<void> {
    const { manifest, bytes, sha256, key } = candidate;
    const id = manifest.id;
    await this.closeSession(id);
    try {
      await (await this.store).put({ id, bytes: bytes.slice().buffer as ArrayBuffer, sha256, enabled: true, installedAt: (this.deps.now ?? Date.now)() }, key);
    } catch (error) {
      throw new PluginError('STORE', error instanceof Error ? error.message : String(error));
    }
    this.opened.delete(id);
    await this.refresh();
  }

  async setEnabled(id: string, enabled: boolean): Promise<void> {
    const store = await this.store;
    const stored = (await store.list()).find((p) => p.id === id);
    if (!stored) return;
    if (!enabled) await this.closeSession(id);
    await store.put({ ...stored, enabled }, await store.key(id));
    await this.refresh();
  }

  async remove(id: string): Promise<void> {
    await this.closeSession(id);
    await (await this.store).remove(id);
    this.opened.delete(id);
    await this.refresh();
  }

  /** A text file of an installed plugin (its licence). */
  text(id: string, file: string): string | null {
    const bytes = this.opened.get(id)?.files.get(file);
    return bytes ? new TextDecoder().decode(bytes) : null;
  }

  private ready(id: string): OpenedPlugin {
    const opened = this.opened.get(id);
    if (!opened || !this.installed.some((p) => p.id === id && p.enabled)) throw new PluginError('START', `${id} is not installed and switched on`);
    return opened;
  }

  /** A running image plugin, started on first use and kept until it is closed, removed or stops. */
  async image(id: string): Promise<ImageSession> {
    const live = this.sessions.get(id);
    if (live && (await live.catch(() => null))?.alive) return live;
    const opened = this.ready(id);
    const manifest = opened.manifest;
    if (manifest.app === 'looma') throw new PluginError('START', `${id} does not work on pictures`);
    const started = startWorker(this.deps.spawn, opened, this.deps.startTimeoutMs ?? 20_000).then((worker) => new ImageSession(manifest, worker));
    this.sessions.set(id, started);
    started.catch(() => this.sessions.delete(id));
    return started;
  }

  async closeSession(id: string): Promise<void> {
    const session = this.sessions.get(id);
    this.sessions.delete(id);
    (await session?.catch(() => null))?.close();
  }

  /**
   * Runs an action of a garment plugin on `engine`'s garment: on a copy first, and on the garment
   * itself, as one undo entry, only once it has finished well. Each run has a worker of its own.
   */
  async run(id: string, actionId: string, given: Record<string, unknown>, on: { engine: RunEngine; lang: 'en' | 'es'; gesture: string; signal?: AbortSignal }): Promise<{ edits: number; message: Label | null }> {
    const opened = this.ready(id);
    const manifest = opened.manifest;
    const action = manifest.app === 'looma' ? manifest.actions.find((a) => a.id === actionId) : undefined;
    if (manifest.app !== 'looma' || !action) throw new PluginError('START', `${id} has no action ${actionId}`);
    const args = checkArguments(action, given);
    const revision = on.engine.state().revision;
    const copy = await this.deps.copy();
    // New pieces are named in the person's language there too, or the two would not match.
    copy.execute('session.language', { language: on.lang });
    copy.execute('project.load', { text: on.engine.execute<{ text: string }>('project.save').text });
    const worker = await startWorker(this.deps.spawn, opened, this.deps.startTimeoutMs ?? 20_000, on.signal);
    const { edits, message } = await rehearse(worker, manifest, action, args, on.lang, copy, this.deps.limits ?? LIMITS, on.signal);
    commit(on.engine, edits, on.gesture, revision, copy.state().garment);
    return { edits: edits.length, message };
  }
}
