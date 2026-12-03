// Files: opening and saving through whichever host runs the page (see docs/HOST.md). The rest of
// the interface asks for "a project to open" or "this saved there" and never knows which host.

/** A file the person chose, kept so that Save can write back to it without asking again. */
export interface FileTarget {
  name: string;
  /** Desktop shell: the grant id. Browser: a file handle. Otherwise absent (downloads). */
  grant?: string;
  handle?: FileSystemFileHandle;
}

export interface OpenedFile {
  target: FileTarget;
  text: string;
}

export type HostKind = 'desktop' | 'android' | 'browser';

interface AndroidBridge {
  saveBegin(name: string, mime: string): string;
  saveAppend(id: string, base64: string): void;
  saveFinish(id: string): string;
  saveAbort(id: string): void;
  version(): string;
}

declare global {
  interface Window {
    LoomaAndroid?: AndroidBridge;
    showSaveFilePicker?: (options?: unknown) => Promise<FileSystemFileHandle>;
  }
}

const MIME: Record<string, string> = {
  looma: 'application/x-looma',
  png: 'image/png',
  obj: 'model/obj',
  repack: 'application/json',
  csv: 'text/csv',
  lpose: 'application/json',
  lsize: 'application/json',
  lmotion: 'application/json',
  svg: 'image/svg+xml',
  dxf: 'image/vnd.dxf',
  zip: 'application/zip',
  lview: 'application/json',
  ltape: 'application/json',
  dwg: 'image/vnd.dwg',
  pdf: 'application/pdf',
  plt: 'application/vnd.hp-hpgl',
  glb: 'model/gltf-binary',
  stl: 'model/stl',
  ply: 'application/octet-stream',
};

function extensionOf(name: string): string {
  const dot = name.lastIndexOf('.');
  return dot < 0 ? '' : name.slice(dot + 1).toLowerCase();
}

/** A file name made safe for any system: no separators, no control characters, never empty. */
export function safeFileName(name: string, extension: string): string {
  const base = name
    .replace(/[\u0000-\u001f\u007f<>:"/\\|?*]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/^\.+/, '')
    .slice(0, 80);
  return `${base || 'garment'}.${extension}`;
}

export function toBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

export class Host {
  kind: HostKind = 'browser';
  private token = '';
  private dialogs = false;
  version = '';

  /** Finds out which host this is. Never throws: without a host it is a plain browser. */
  async detect(): Promise<void> {
    if (window.LoomaAndroid) {
      this.kind = 'android';
      try {
        this.version = window.LoomaAndroid.version();
      } catch {
        this.version = '';
      }
      return;
    }
    const match = /(?:^#|&)token=([0-9a-f]{16,128})/.exec(location.hash);
    const token = match?.[1] ?? sessionStorage.getItem('looma-token') ?? '';
    if (!token) return;
    try {
      const info = await this.api('GET', '/api/info', undefined, token);
      const data = (await info.json()) as { app?: string; version?: string; dialogs?: boolean };
      if (data.app !== 'looma') return;
      this.kind = 'desktop';
      this.token = token;
      this.dialogs = data.dialogs === true;
      this.version = data.version ?? '';
      sessionStorage.setItem('looma-token', token);
      // The token has done its job in the address; drop it so it is not copied by accident.
      history.replaceState(null, '', location.pathname + location.search);
      setInterval(() => void this.api('POST', '/api/alive').catch(() => undefined), 5000);
    } catch {
      // No shell behind this address: stay a plain browser.
    }
  }

  private async api(method: string, path: string, body?: BodyInit, token = this.token): Promise<Response> {
    const response = await fetch(path, { method, body, headers: { 'X-Looma-Token': token }, cache: 'no-store' });
    if (!response.ok) {
      let message = `${response.status}`;
      try {
        message = ((await response.json()) as { message?: string }).message ?? message;
      } catch {
        // Not JSON: keep the status.
      }
      throw new Error(message);
    }
    return response;
  }

  /** A request of the shell that answers with JSON (docs/HOST.md), for the parts with their own file. */
  async json(method: string, path: string, body?: unknown): Promise<unknown> {
    return (await this.api(method, path, body === undefined ? undefined : JSON.stringify(body))).json();
  }

  private async grantFrom(path: string, body: unknown): Promise<FileTarget | null> {
    const response = await this.api('POST', path, JSON.stringify(body));
    const data = (await response.json()) as { grant?: string; name?: string; cancelled?: boolean };
    return data.grant ? { grant: data.grant, name: data.name ?? 'garment.looma' } : null;
  }

  /** A project named on the command line when the shell was started, if any. */
  async startupProject(): Promise<OpenedFile | null> {
    if (this.kind !== 'desktop') return null;
    try {
      const data = (await (await this.api('GET', '/api/startup')).json()) as { grant?: string; name?: string };
      if (!data.grant) return null;
      const text = await (await this.api('GET', `/api/file?grant=${encodeURIComponent(data.grant)}`)).text();
      return { target: { grant: data.grant, name: data.name ?? 'garment.looma' }, text };
    } catch {
      return null;
    }
  }

  /** Asks the person for a project file. Null when they cancel. */
  async openProject(): Promise<OpenedFile | null> {
    if (this.kind === 'desktop' && this.dialogs) {
      const target = await this.grantFrom('/api/dialog/open', { extensions: ['looma'] });
      if (!target?.grant) return null;
      const text = await (await this.api('GET', `/api/file?grant=${encodeURIComponent(target.grant)}`)).text();
      return { target, text };
    }
    return new Promise((resolve) => {
      const input = document.createElement('input');
      input.type = 'file';
      // Android's picker does not know the extension, so it is not restricted there.
      if (this.kind !== 'android') input.accept = '.looma,application/x-looma,application/json';
      input.addEventListener('change', () => {
        const file = input.files?.[0];
        if (!file) return resolve(null);
        void file.text().then((text) => resolve({ target: { name: file.name }, text }));
      });
      input.addEventListener('cancel', () => resolve(null));
      input.click();
    });
  }

  /** Asks the person for a file of one of the given kinds and reads it whole. */
  async openBinary(extensions: string[]): Promise<{ name: string; bytes: Uint8Array } | null> {
    if (this.kind === 'desktop' && this.dialogs) {
      const target = await this.grantFrom('/api/dialog/open', { extensions });
      if (!target?.grant) return null;
      const response = await this.api('GET', `/api/file?grant=${encodeURIComponent(target.grant)}`);
      return { name: target.name, bytes: new Uint8Array(await response.arrayBuffer()) };
    }
    return new Promise((resolve) => {
      const input = document.createElement('input');
      input.type = 'file';
      if (this.kind !== 'android') input.accept = extensions.map((e) => `.${e}`).join(',');
      input.addEventListener('change', () => {
        const file = input.files?.[0];
        if (!file) return resolve(null);
        void file.arrayBuffer().then((buffer) => resolve({ name: file.name, bytes: new Uint8Array(buffer) }));
      });
      input.addEventListener('cancel', () => resolve(null));
      input.click();
    });
  }

  /**
   * Writes a file. With `target` it is written there without asking; otherwise the person is
   * asked where (or, where the host cannot ask, it is saved to their downloads).
   * Returns where it went, or null when they cancel.
   */
  async save(name: string, content: string | Uint8Array, target?: FileTarget): Promise<FileTarget | null> {
    const extension = extensionOf(name);
    const mime = MIME[extension] ?? 'application/octet-stream';
    const bytes = typeof content === 'string' ? new TextEncoder().encode(content) : content;
    if (this.kind === 'desktop' && this.dialogs) {
      const where = target?.grant ? target : await this.grantFrom('/api/dialog/save', { suggested: name, extensions: [extension] });
      if (!where?.grant) return null;
      await this.api('PUT', `/api/file?grant=${encodeURIComponent(where.grant)}`, bytes as BodyInit);
      return where;
    }
    const android = window.LoomaAndroid;
    if (this.kind === 'android' && android) {
      const id = android.saveBegin(name, mime);
      try {
        // 180 KiB of bytes is 240 KiB of base64: under the bridge's limit for one piece.
        for (let i = 0; i < bytes.length; i += 180 * 1024) android.saveAppend(id, toBase64(bytes.subarray(i, i + 180 * 1024)));
        return { name: android.saveFinish(id) };
      } catch (error) {
        android.saveAbort(id);
        throw error;
      }
    }
    if (target?.handle || window.showSaveFilePicker) {
      try {
        const handle =
          target?.handle ??
          (await window.showSaveFilePicker?.({ suggestedName: name, types: [{ description: extension, accept: { [mime]: [`.${extension}`] } }] }));
        if (handle) {
          const writable = await handle.createWritable();
          await writable.write(bytes as BufferSource);
          await writable.close();
          return { name: handle.name, handle };
        }
      } catch (error) {
        if (error instanceof DOMException && error.name === 'AbortError') return null;
        // The picker is not allowed here (an embedded page, for one): fall through to a download.
      }
    }
    const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: mime }));
    const link = document.createElement('a');
    link.href = url;
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
    return { name };
  }
}
