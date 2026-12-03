// Starting a plugin's worker, and talking Repackshot's ABI v1 to an image plugin. Adapted from
// Repackshot's src/plugins/host.ts and abi.ts (same owner, same licence); the messages are unchanged:
//
//   host → plugin   init { abi, manifest, files, wasm }   → ready { abi }
//   host → plugin   info { id }                           → info { id, info }
//   host → plugin   presets { id }                        → presets { id, presets, categories }
//   host → plugin   render { id, width, height, pixels, recipe, controls }
//                                                         → render { id, width, height, rgba8, info }
//   host → plugin   cancel { id }                         → cancelled { id } when it had not started
//   plugin → host   error { id, message }                 (id null: the plugin itself)

import { cleanInfo, cleanPresets, type ControlValue, type ImageManifest, type InfoItem, type Presets } from './manifest.ts';
import { type OpenedPlugin, PluginError } from './package.ts';
import { BOOTED, type WorkerLike } from './sandbox.ts';

export type Spawn = (source: Uint8Array) => Promise<WorkerLike>;

type Message = Record<string, unknown>;
const asMessage = (data: unknown): Message => (typeof data === 'object' && data !== null ? (data as Message) : {});
const words = (v: unknown): string => String(v).slice(0, 400);

/** Starts the worker, sends `init` and waits for `ready`. The caller takes over `onmessage`. */
export async function startWorker(spawn: Spawn, opened: OpenedPlugin, timeoutMs: number, signal?: AbortSignal): Promise<WorkerLike> {
  const m = opened.manifest;
  let wasm: ArrayBuffer | null = null;
  if (m.wasm) {
    wasm = opened.files.get(m.wasm.file)!.slice().buffer as ArrayBuffer;
    let module: WebAssembly.Module;
    try {
      module = await WebAssembly.compile(wasm.slice(0));
    } catch (error) {
      throw new PluginError('START', `its WebAssembly module does not compile: ${String(error)}`);
    }
    const imports = WebAssembly.Module.imports(module);
    if (m.wasm.noImports && imports.length > 0) throw new PluginError('IMPORTS', `its module imports ${imports.slice(0, 8).map((i) => `${i.module}.${i.name}`).join(', ')}`);
  }
  const files: Record<string, ArrayBuffer> = {};
  for (const name of m.files) files[name] = opened.files.get(name)!.slice().buffer as ArrayBuffer;
  let worker: WorkerLike;
  try {
    worker = await spawn(opened.files.get(m.entry)!);
  } catch (error) {
    throw new PluginError('START', String(error));
  }
  return new Promise((resolve, reject) => {
    const settle = (error?: PluginError) => {
      clearTimeout(timer);
      signal?.removeEventListener('abort', stop);
      worker.onmessage = null;
      worker.onerror = null;
      if (error) {
        worker.terminate();
        reject(error);
      } else resolve(worker);
    };
    const stop = () => settle(new PluginError('STOPPED', 'stopped'));
    const timer = setTimeout(() => settle(new PluginError('TIMEOUT', 'the plugin did not start in time')), timeoutMs);
    signal?.addEventListener('abort', stop);
    let booted = false;
    worker.onerror = (e) => {
      (e as Event | null)?.preventDefault?.();
      settle(new PluginError('START', words((e as { message?: string } | null)?.message ?? 'its code could not be loaded')));
    };
    worker.onmessage = (e) => {
      const msg = asMessage(e.data);
      if (msg.type === BOOTED && !booted) {
        booted = true;
        worker.postMessage({ type: 'init', abi: m.abi, manifest: m, files, wasm }, [...Object.values(files), ...(wasm ? [wasm] : [])]);
      } else if (msg.type === 'error') settle(new PluginError('START', words(msg.message)));
      else if (msg.type === 'ready') settle(msg.abi === m.abi && booted ? undefined : new PluginError('ABI', `the plugin speaks ABI ${words(msg.abi)}`));
    };
    if (signal?.aborted) stop();
  });
}

export interface Rendered {
  rgba8: Uint8ClampedArray<ArrayBuffer>;
  info: InfoItem[];
}

/** A running image plugin and the requests in flight. Any answer it should not give is an error. */
export class ImageSession {
  private seq = 0;
  private readonly pending = new Map<number, { type: string; resolve(v: Message): void; reject(e: unknown): void }>();
  private dead: Error | null = null;

  constructor(
    readonly manifest: ImageManifest,
    private readonly worker: WorkerLike,
  ) {
    worker.onmessage = (e) => this.receive(asMessage(e.data));
    worker.onerror = (e) => this.fail(new PluginError('START', words((e as { message?: string } | null)?.message ?? 'it stopped')));
  }

  get alive(): boolean {
    return this.dead === null;
  }

  private receive(msg: Message): void {
    if (msg.type === 'error' && msg.id === null) return this.fail(new PluginError('FAILED', words(msg.message)));
    const p = this.pending.get(msg.id as number);
    if (!p) return; // Cancelled or answered already: dropped.
    this.pending.delete(msg.id as number);
    if (msg.type === 'error') p.reject(new PluginError('FAILED', words(msg.message)));
    else if (msg.type === 'cancelled') p.reject(new PluginError('STOPPED', 'stopped'));
    else if (msg.type !== p.type) p.reject(new PluginError('FAILED', `it answered ${words(msg.type)} to ${p.type}`));
    else p.resolve(msg);
  }

  private fail(error: Error): void {
    if (this.dead) return;
    this.dead = error;
    for (const p of this.pending.values()) p.reject(error);
    this.pending.clear();
    this.worker.terminate();
  }

  private ask(type: string, body: Message, timeoutMs: number, transfer: Transferable[] = [], signal?: AbortSignal): Promise<Message> {
    if (this.dead) return Promise.reject(this.dead);
    if (signal?.aborted) return Promise.reject(new PluginError('STOPPED', 'stopped'));
    const id = ++this.seq;
    return new Promise<Message>((resolve, reject) => {
      // A worker that does not answer may be in an endless loop: it can only be ended.
      const timer = setTimeout(() => this.fail(new PluginError('TIMEOUT', `no answer in ${timeoutMs / 1000} s`)), timeoutMs);
      const finish = <T>(then: (v: T) => void) => (v: T) => {
        clearTimeout(timer);
        then(v);
      };
      this.pending.set(id, { type, resolve: finish(resolve), reject: finish(reject) });
      signal?.addEventListener(
        'abort',
        () => {
          const p = this.pending.get(id);
          if (!p) return;
          this.pending.delete(id);
          this.worker.postMessage({ type: 'cancel', id });
          p.reject(new PluginError('STOPPED', 'stopped'));
        },
        { once: true },
      );
      this.worker.postMessage({ type, id, ...body }, transfer);
    });
  }

  async presets(): Promise<Presets> {
    return cleanPresets(await this.ask('presets', {}, 20_000));
  }

  /** Runs the plugin over display pixels (sRGB, straight alpha). `pixels` is transferred: give it up. */
  async render(pixels: Uint8ClampedArray<ArrayBuffer>, width: number, height: number, recipe: string | null, controls: Record<string, ControlValue>, signal?: AbortSignal, timeoutMs = 120_000): Promise<Rendered> {
    const size = width * height * 4;
    if (!(size > 0) || pixels.length !== size) throw new Error(`${pixels.length} values are not ${width} × ${height} pixels`);
    const alpha = pixels.slice();
    const msg = await this.ask('render', { width, height, pixels: { kind: 'rgba8', data: pixels }, recipe, controls }, timeoutMs, [pixels.buffer], signal);
    // Not `instanceof`: what the worker sends is made in the sandbox frame's realm, with its own classes.
    const data = msg.rgba8 as Uint8ClampedArray;
    const bytes = ArrayBuffer.isView(data) && /^\[object Uint8(Clamped)?Array\]$/.test(Object.prototype.toString.call(data));
    if (msg.width !== width || msg.height !== height || !bytes || data.length !== size) throw new PluginError('FAILED', `it did not answer a picture of ${width} × ${height}`);
    const rgba8 = new Uint8ClampedArray(size);
    rgba8.set(data);
    // A plugin's pixels are colour; what is transparent stays the picture's own.
    for (let i = 3; i < size; i += 4) rgba8[i] = alpha[i]!;
    return { rgba8, info: cleanInfo(msg.info) };
  }

  close(): void {
    this.fail(new PluginError('STOPPED', 'closed'));
  }
}
