// A stand-in, in Node, for the sandboxed worker of src/plugins/sandbox.ts. The plugin's code and the
// sandbox's own PRELUDE run for real, in a worker thread; only the browser around them is replaced.
// Adapted from Repackshot's tests/module-worker-shim.ts. What the browser itself enforces (the
// policy that cuts the network) is checked in Chrome by tools/plugins-check.mjs.

import { Worker as ThreadWorker } from 'node:worker_threads';
import { PRELUDE, type WorkerLike } from '../src/plugins/sandbox';

const plumbing = (policy: boolean) => `import { parentPort } from 'node:worker_threads';
const listeners = [];
globalThis.self = globalThis;
globalThis.postMessage = (message, transfer) => parentPort.postMessage(message, transfer);
globalThis.addEventListener = (type, fn) => { if (type === 'message') listeners.push(fn); };
${policy ? "globalThis.fetch = () => Promise.reject(new TypeError('blocked'));" : ''}
parentPort.on('message', (data) => { globalThis.onmessage?.({ data }); for (const fn of listeners) fn({ data }); });
`;

/** Workers still running, to check that a run always ends its own. */
export const running = new Set<ThreadWorker>();

export function spawnThread(policy = true) {
  return async (source: Uint8Array): Promise<WorkerLike> => {
    const code = plumbing(policy) + PRELUDE + new TextDecoder().decode(source);
    const thread = new ThreadWorker(new URL(`data:text/javascript,${encodeURIComponent(code)}`));
    running.add(thread);
    const worker: WorkerLike = {
      onmessage: null,
      onerror: null,
      postMessage: (message, transfer) => thread.postMessage(message, transfer as never),
      terminate: () => {
        running.delete(thread);
        void thread.terminate();
      },
    };
    thread.on('message', (data) => worker.onmessage?.({ data }));
    thread.on('error', (error) => worker.onerror?.(error));
    return worker;
  };
}
