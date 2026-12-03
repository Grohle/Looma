// Where installed plugins are kept: IndexedDB, as in Repackshot (adapted from its src/plugins/store.ts).
// `packages` holds each package exactly as it arrived (an .rpk stays encrypted) and `keys` the
// activation keys, apart; both are written in one transaction. Without IndexedDB (a private window,
// blocked site data) plugins live in memory for the session, and `persistent` says so.

export interface StoredPlugin {
  id: string;
  bytes: ArrayBuffer;
  /** Hex SHA-256 of the package file; empty where the page has no WebCrypto. */
  sha256: string;
  enabled: boolean;
  /** Milliseconds since 1970. */
  installedAt: number;
}

export interface PluginStore {
  readonly persistent: boolean;
  list(): Promise<StoredPlugin[]>;
  key(id: string): Promise<string | null>;
  /** The package and its key (null for an open package), together. */
  put(plugin: StoredPlugin, key: string | null): Promise<void>;
  remove(id: string): Promise<void>;
}

const byId = (a: StoredPlugin, b: StoredPlugin) => (a.id < b.id ? -1 : 1);

export function memoryStore(): PluginStore {
  const packages = new Map<string, StoredPlugin>();
  const keys = new Map<string, string>();
  return {
    persistent: false,
    list: async () => [...packages.values()].sort(byId),
    key: async (id) => keys.get(id) ?? null,
    async put(plugin, key) {
      packages.set(plugin.id, { ...plugin });
      if (key === null) keys.delete(plugin.id);
      else keys.set(plugin.id, key);
    },
    async remove(id) {
      packages.delete(id);
      keys.delete(id);
    },
  };
}

function request<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error ?? new Error('IndexedDB request failed'));
  });
}

function done(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onabort = tx.onerror = () => reject(tx.error ?? new Error('IndexedDB transaction failed'));
  });
}

function open(factory: IDBFactory): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const r = factory.open('looma-plugins', 1);
    r.onupgradeneeded = () => {
      r.result.createObjectStore('packages', { keyPath: 'id' });
      r.result.createObjectStore('keys', { keyPath: 'id' });
    };
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error ?? new Error('IndexedDB did not open'));
    r.onblocked = () => reject(new Error('IndexedDB is blocked'));
  });
}

/** The IndexedDB store, or the memory one where IndexedDB cannot be opened. */
export async function openStore(): Promise<PluginStore> {
  let db: IDBDatabase;
  try {
    db = await open(globalThis.indexedDB);
  } catch {
    return memoryStore();
  }
  return {
    persistent: true,
    list: async () => ((await request(db.transaction('packages').objectStore('packages').getAll())) as StoredPlugin[]).sort(byId),
    key: async (id) => ((await request(db.transaction('keys').objectStore('keys').get(id))) as { key: string } | undefined)?.key ?? null,
    async put(plugin, key) {
      const tx = db.transaction(['packages', 'keys'], 'readwrite');
      tx.objectStore('packages').put(plugin);
      if (key === null) tx.objectStore('keys').delete(plugin.id);
      else tx.objectStore('keys').put({ id: plugin.id, key });
      await done(tx);
    },
    async remove(id) {
      const tx = db.transaction(['packages', 'keys'], 'readwrite');
      tx.objectStore('packages').delete(id);
      tx.objectStore('keys').delete(id);
      await done(tx);
    },
  };
}
