// Saving by itself: copies of the garment kept on this device, apart from its file, for when the
// application closes without it being saved.
//
// A copy is made at the first pause after the chosen time has passed, and while working if twice
// that time goes by without one.

import type { App } from './app';

export interface AutoCopy {
  /** Milliseconds since 1970: when it was made. */
  id: number;
  name: string;
  text: string;
  /** Which run of the application made it, and whether the garment was left without being saved. */
  run: number;
  unsaved: boolean;
}

/** Without input for this long is a pause. */
const PAUSE = 30_000;

function request<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error ?? new Error('IndexedDB request failed'));
  });
}

/** Whether a copy is due. Times are milliseconds. */
export function isDue(now: number, interval: number, lastCopy: number, lastInput: number): boolean {
  if (interval <= 0) return false;
  const passed = now - lastCopy;
  return (passed >= interval && now - lastInput >= Math.min(PAUSE, interval)) || passed >= 2 * interval;
}

/** Which copies are kept: the newest, as many as chosen, and none older than the days chosen. */
export function expired(copies: { id: number }[], now: number, count: number, days: number): number[] {
  const newest = [...copies].sort((a, b) => b.id - a.id);
  return newest.filter((c, i) => i >= count || now - c.id > days * 86_400_000).map((c) => c.id);
}

export class Autosave {
  private db: Promise<IDBDatabase> | null = null;
  private readonly run = Date.now();
  private lastCopy = Date.now();
  private lastInput = Date.now();
  private copied = -1;
  private wasDirty = false;

  constructor(
    private app: App,
    /** Milliseconds between checks; tests make it short, and with it the minutes. */
    private minute = 60_000,
  ) {
    const touched = () => (this.lastInput = Date.now());
    for (const type of ['pointerdown', 'pointermove', 'keydown', 'wheel']) window.addEventListener(type, touched, { passive: true, capture: true });
    window.setInterval(() => void this.check(), Math.min(5_000, this.minute));
    // What is too old goes even if nothing new is saved.
    void this.prune().catch(() => undefined);
    app.subscribe((change) => {
      if (change !== 'state') return;
      // Saved, or closed for another: what was copied of it is no longer the only place it is.
      if (this.wasDirty && !app.state.dirty) void this.settle();
      this.wasDirty = app.state.dirty;
    });
  }

  private store(mode: IDBTransactionMode): Promise<IDBObjectStore> {
    this.db ??= new Promise((resolve, reject) => {
      const open = indexedDB.open('looma-autosave', 1);
      open.onupgradeneeded = () => open.result.createObjectStore('copies', { keyPath: 'id' });
      open.onsuccess = () => resolve(open.result);
      open.onerror = () => reject(open.error ?? new Error('IndexedDB does not open'));
    });
    return this.db.then((db) => db.transaction('copies', mode).objectStore('copies'));
  }

  /** The copies there are, newest first; none where the browser keeps no data. */
  async list(): Promise<AutoCopy[]> {
    try {
      const all = (await request((await this.store('readonly')).getAll())) as AutoCopy[];
      return all.sort((a, b) => b.id - a.id);
    } catch {
      return [];
    }
  }

  async remove(id: number): Promise<void> {
    await request((await this.store('readwrite')).delete(id));
  }

  /** The newest copy of a garment an earlier run left without saving. */
  async lost(): Promise<AutoCopy | null> {
    return (await this.list()).find((c) => c.unsaved && c.run !== this.run) ?? null;
  }

  /** Marks copies as no longer the only place a garment is: this run's, or all but this run's. */
  async settle(earlier = false): Promise<void> {
    try {
      for (const copy of await this.list()) {
        if (copy.unsaved && (copy.run !== this.run) === earlier) await request((await this.store('readwrite')).put({ ...copy, unsaved: false }));
      }
    } catch {
      // The browser keeps no data: there is nothing to mark.
    }
  }

  private async prune(): Promise<void> {
    const { autosave_count, autosave_days } = this.app.state.preferences;
    for (const id of expired(await this.list(), Date.now(), autosave_count, autosave_days)) await this.remove(id);
  }

  private async check(): Promise<void> {
    const { dirty, revision, preferences, garment } = this.app.state;
    if (!dirty || revision === this.copied || !isDue(Date.now(), preferences.autosave * this.minute, this.lastCopy, this.lastInput)) return;
    this.lastCopy = Date.now();
    this.copied = revision;
    try {
      const text = this.app.engine.execute<{ text: string }>('project.save').text;
      const copy: AutoCopy = { id: Date.now(), name: garment.name, text, run: this.run, unsaved: true };
      await request((await this.store('readwrite')).put(copy));
      await this.prune();
    } catch {
      // No room, or no storage: there will be another try after the next change.
      this.copied = -1;
    }
  }
}
