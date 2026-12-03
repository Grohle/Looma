// A helper of the final render: an engine of its own in a worker, so that the window never waits. It
// loads the garment as the project file has it and draws the tiles it is asked for; one of them keeps the
// film instead and develops it.

import { Engine, type Tile } from './engine';

export type ToWorker =
  | { type: 'engine'; module: WebAssembly.Module }
  | { type: 'garment'; text: string; view: string; commands: [string, Record<string, unknown>][] }
  | { type: 'run'; commands: [string, Record<string, unknown>][] }
  | { type: 'begin'; request: Record<string, unknown> }
  | { type: 'tile'; tile: Tile; from: number; count: number }
  | { type: 'film'; width: number; height: number }
  | { type: 'add'; tile: Tile; count: number; numbers: Float32Array }
  | { type: 'noise'; tiles: Tile[] }
  | { type: 'develop'; clean: boolean }
  | { type: 'file'; rgba: Uint8ClampedArray; width: number; height: number; jpg: boolean }
  | { type: 'video'; kind: string; width: number; height: number; fps: number }
  | { type: 'frame'; rgba: Uint8ClampedArray }
  | { type: 'videoEnd' }
  | { type: 'text' };

export interface FromWorker {
  id: number;
  result?: unknown;
  error?: string;
}

let engine: Engine | null = null;

async function answer(m: ToWorker): Promise<unknown> {
  if (m.type === 'engine') {
    engine = await Engine.fromModule(m.module);
    return null;
  }
  if (!engine) throw new Error('the helper has no engine yet');
  const e = engine;
  switch (m.type) {
    case 'garment':
      e.execute('project.load', { text: m.text });
      e.execute('view.load-settings', { text: m.view });
      for (const [command, args] of m.commands) e.execute(command, args);
      return null;
    case 'run':
      for (const [command, args] of m.commands) e.execute(command, args);
      return null;
    case 'begin':
      return e.traceBegin(m.request);
    case 'tile':
      return e.traceTile(m.tile, m.from, m.count);
    case 'film':
      return e.filmBegin(m.width, m.height);
    case 'add':
      return e.filmAdd(m.tile, m.count, m.numbers);
    case 'noise':
      return m.tiles.map((t) => e.filmNoise(t));
    case 'develop':
      return e.filmDevelop(m.clean);
    case 'file':
      return e.pictureFile(m.rgba, m.width, m.height, m.jpg);
    case 'video':
      return e.videoBegin(m.kind, m.width, m.height, m.fps);
    case 'frame':
      return e.videoPush(m.rgba);
    case 'videoEnd':
      return e.videoEnd();
    case 'text':
      return e.execute<{ text: string }>('project.save').text;
  }
}

// One at a time, in the order they came.
let last: Promise<void> = Promise.resolve();
self.addEventListener('message', (event: MessageEvent<{ id: number; message: ToWorker }>) => {
  const { id, message } = event.data;
  last = last.then(async () => {
    try {
      const result = await answer(message);
      const moved = ArrayBuffer.isView(result) ? [result.buffer as ArrayBuffer] : [];
      (self as unknown as Worker).postMessage({ id, result } satisfies FromWorker, moved);
    } catch (error) {
      (self as unknown as Worker).postMessage({ id, error: error instanceof Error ? error.message : String(error) } satisfies FromWorker);
    }
  });
});
