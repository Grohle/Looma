// The final render as the window drives it: a few helpers draw the tiles of one pass after another, one
// keeps the film, and what there is so far is shown after each pass. Nothing here knows about light: that
// is the engine's (cc-engine/src/trace).

import type { App } from './app';
import type { EngineState, Tile } from './engine';
import type { FromWorker, ToWorker } from './render-worker';
import type { CameraData } from './seeing';

const TILE = 48;
/** The most samples a pixel gets, whatever the noise. */
const MOST = 4096;

/** An engine of its own in a worker, asked one thing at a time. */
export class Helper {
  private worker = new Worker(new URL('./render-worker.ts', import.meta.url), { type: 'module', name: 'looma-render' });
  private waiting = new Map<number, { done: (v: unknown) => void; fail: (e: Error) => void }>();
  private next = 0;

  constructor() {
    this.worker.onmessage = ({ data }: MessageEvent<FromWorker>) => {
      const w = this.waiting.get(data.id);
      this.waiting.delete(data.id);
      if (data.error === undefined) w?.done(data.result);
      else w?.fail(new Error(data.error));
    };
    this.worker.onerror = (e) => {
      for (const w of this.waiting.values()) w.fail(new Error(e.message || 'a render helper stopped'));
      this.waiting.clear();
    };
  }

  ask<T = unknown>(message: ToWorker, moved: Transferable[] = []): Promise<T> {
    this.next += 1;
    const id = this.next;
    return new Promise<T>((done, fail) => {
      this.waiting.set(id, { done: done as (v: unknown) => void, fail });
      this.worker.postMessage({ id, message }, moved);
    });
  }

  end(): void {
    this.worker.terminate();
    for (const w of this.waiting.values()) w.fail(new Stopped());
    this.waiting.clear();
  }
}

export class Stopped extends Error {}

let compiledModule: Promise<WebAssembly.Module> | null = null;
/** The engine, compiled once for every helper. */
export function engineModule(): Promise<WebAssembly.Module> {
  compiledModule ??= (async () => WebAssembly.compile(await (await fetch(new URL('./engine/looma.wasm', document.baseURI).href)).arrayBuffer()))();
  return compiledModule;
}

export interface Shot {
  width: number;
  height: number;
  /** The part that is drawn. */
  region?: { x: number; y: number; w: number; h: number };
  camera?: CameraData;
  focus?: number | null;
  /** Commands run in the helpers before it: wearing a colourway, going to a frame. */
  before?: [string, Record<string, unknown>][];
  /** The helpers' garment is kept as the shot before left it (a size draped once for a whole turn). */
  keep?: boolean;
}

export interface Progress {
  samples: number;
  noise: number;
  seconds: number;
  /** 0 to 1, of this picture. */
  share: number;
  done: boolean;
  /** Ended before it was as clean as asked. */
  stopped?: boolean;
}

/** The pictures one after another: those of a view in every colourway, or the frames of a film. */
export class Rendering {
  private helpers: Helper[] = [];
  private film: Helper | null = null;
  private garment = '';
  /** Commands of a shot changed the helpers' garment: it is not the window's any more. */
  private changed = false;
  /** A size was worn and draped in the helpers by the shots before. */
  private sized = false;
  private turn = 0;
  progress: Progress | null = null;
  /** What is on show, and its size. */
  picture: { rgba: Uint8ClampedArray; width: number; height: number } | null = null;
  onChange: () => void = () => undefined;

  constructor(private app: App) {}

  get running(): boolean {
    return this.progress !== null && !this.progress.done;
  }

  private async start(): Promise<void> {
    if (this.film) return;
    const module = await engineModule();
    // One core is left for the window.
    const count = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 2) - 1));
    this.helpers = Array.from({ length: count }, () => new Helper());
    this.film = new Helper();
    await Promise.all([...this.helpers, this.film].map((h) => h.ask({ type: 'engine', module })));
    this.garment = '';
  }

  /** Gives the helpers the garment as it is now, unless they have it. */
  private async dress(keep: boolean): Promise<void> {
    const { engine, state } = this.app;
    const key = JSON.stringify([state.revision, state.cloth.seconds, state.film, { ...state.view, camera: 0, draw: 0 }]);
    if (key === this.garment && (keep || !this.changed)) return;
    this.changed = false;
    this.sized = false;
    // Not `project.save`'s business: that the garment is read here does not mean it was saved.
    const text = engine.execute<{ text: string }>('project.save').text;
    const view = engine.execute<{ text: string }>('view.settings').text;
    const commands: [string, Record<string, unknown>][] = [['session.language', { language: this.app.ui.lang }]];
    if (state.view.alone) commands.push(['view.isolate', { patterns: state.view.alone }]);
    if (state.film.frame !== null) commands.push(['timeline.seek', { frame: state.film.frame }], ['view.camera', { ...state.view.camera }]);
    const all = [...this.helpers, this.film!];
    await Promise.all(all.map((h) => h.ask({ type: 'garment', text, view, commands })));
    this.garment = key;
  }

  stop(): void {
    this.turn += 1;
    if (this.progress && !this.progress.done) this.progress = { ...this.progress, done: true, stopped: true };
    this.onChange();
  }

  /** Ends the helpers: their memory goes with them. */
  close(): void {
    this.stop();
    [...this.helpers, ...(this.film ? [this.film] : [])].forEach((h) => h.end());
    this.helpers = [];
    this.film = null;
  }

  /**
   * Renders one picture until it is as clean as the settings ask, or their time is over. A quick one is
   * what follows the fitting room: smaller passes, shown as they come, and no end but that of the settings.
   */
  async render(shot: Shot, quick = false): Promise<Uint8ClampedArray> {
    this.turn += 1;
    const turn = this.turn;
    const alive = () => {
      if (turn !== this.turn) throw new Stopped();
    };
    const region = shot.region ?? { x: 0, y: 0, w: shot.width, h: shot.height };
    const started = performance.now();
    this.progress = { samples: 0, noise: 1, seconds: 0, share: 0, done: false };
    this.onChange();
    await this.start();
    alive();
    // Commands alone are run on the helpers' garment as it is, unless a size was draped there.
    await this.dress(!!shot.keep || ((shot.before?.length ?? 0) > 0 && !this.sized));
    alive();
    const film = this.film!;
    if (shot.before?.length) {
      this.changed = true;
      await Promise.all([...this.helpers, film].map((h) => h.ask({ type: 'run', commands: shot.before! })));
      alive();
      if (shot.keep) this.sized = true;
    }
    const request = { width: shot.width, height: shot.height, ...region, ...(shot.camera ? { camera: shot.camera } : {}), ...(shot.focus ? { focus: shot.focus } : {}) };
    await Promise.all(this.helpers.map((h) => h.ask({ type: 'begin', request })));
    if (!(await film.ask<boolean>({ type: 'film', width: region.w, height: region.h }))) throw new Error('that render is too large');
    alive();
    const studio = this.app.state.garment.stage.studio;
    const tiles: Tile[] = [];
    for (let y = 0; y < region.h; y += TILE) for (let x = 0; x < region.w; x += TILE) tiles.push([x, y, Math.min(TILE, region.w - x), Math.min(TILE, region.h - y)]);
    const limit = studio.minutes * 60_000;
    let left = tiles.map((_, i) => i);
    let samples = 0;
    for (let pass = 0; left.length > 0 && samples < MOST; pass++) {
      // Two at first, so that there is something to see; then as many again as there are.
      const count = pass === 0 ? 2 : Math.min(samples, 32);
      const queue = [...left];
      const adding: Promise<unknown>[] = [];
      let done = 0;
      await Promise.all(
        this.helpers.map(async (h) => {
          for (let i = queue.shift(); i !== undefined; i = queue.shift()) {
            const tile = tiles[i]!;
            const numbers = await h.ask<Float32Array>({ type: 'tile', tile, from: samples, count });
            alive();
            adding.push(film.ask({ type: 'add', tile, count, numbers }, [numbers.buffer as ArrayBuffer]));
            done += 1;
            if (!quick && done % 24 === 0) {
              this.progress = { ...this.progress!, seconds: (performance.now() - started) / 1000 };
              this.onChange();
            }
            if (performance.now() - started > limit && pass > 1) queue.length = 0;
          }
        }),
      );
      await Promise.all(adding);
      alive();
      samples += count;
      const noise = await film.ask<number[]>({ type: 'noise', tiles });
      left = left.filter((i) => noise[i]! > studio.noise);
      const worst = noise.reduce((s, n) => Math.max(s, n), 0);
      const over = performance.now() - started > limit;
      const last = left.length === 0 || samples >= MOST || over;
      // Taking the noise away costs as much as some passes: while it goes on, only every now and then.
      const clean = last || (quick ? pass >= 2 : pass % 2 === 1);
      const rgba = await film.ask<Uint8ClampedArray>({ type: 'develop', clean });
      alive();
      this.picture = { rgba, width: region.w, height: region.h };
      this.progress = { samples, noise: worst, seconds: (performance.now() - started) / 1000, share: last ? 1 : 1 - left.length / tiles.length, done: last };
      this.onChange();
      if (over) break;
    }
    return this.picture!.rgba;
  }

  /** The file of a picture, made out of the window's way. */
  async file(rgba: Uint8ClampedArray, width: number, height: number, jpg: boolean): Promise<Uint8Array> {
    return this.film!.ask<Uint8Array>({ type: 'file', rgba, width, height, jpg });
  }

  async videoBegin(kind: string, width: number, height: number, fps: number): Promise<void> {
    await this.start();
    await this.film!.ask({ type: 'video', kind, width, height, fps });
  }

  async videoPush(rgba: Uint8ClampedArray): Promise<void> {
    await this.film!.ask({ type: 'frame', rgba });
  }

  async videoEnd(): Promise<Uint8Array> {
    return this.film!.ask<Uint8Array>({ type: 'videoEnd' });
  }

  /** The state of the engine that a render depends on, for telling when to begin again. */
  static key(state: EngineState): string {
    return JSON.stringify([state.revision, state.cloth.seconds, state.film, state.view]);
  }
}
