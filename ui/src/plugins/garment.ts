// Running an action of a garment plugin: Looma's own ABI, version 1.
//
//   host → plugin   init { abi, manifest, files, wasm }           → ready { abi }
//   host → plugin   run { id, action, args, lang }
//   plugin → host   execute { id, call, command, args }           → result { id, call, ok, result | error }
//   plugin → host   garment { id, call }                          → result { id, call, ok, result }
//   plugin → host   done { id, message? }    or    error { id, message }
//
// The plugin never touches the garment on screen. It works on a copy in an engine of its own, and
// only when it has finished are its edits run on the real garment, in one go, under one `gesture`
// token, which the engine collapses into one undo entry. So a plugin that fails, is stopped or never
// answers leaves nothing to take back: not the garment, nor its drape, nor what Redo offers.

import type { CommandSpec, GarmentData, Label } from '../engine';
import type { GarmentManifest, Permission, PluginAction } from './manifest.ts';
import { PluginError } from './package.ts';
import type { WorkerLike } from './sandbox.ts';

/** The part of the engine's wrapper a run uses. */
export interface RunEngine {
  execute<T = Record<string, unknown>>(command: string, args?: Record<string, unknown>): T;
  state(): { revision: number; garment: GarmentData };
  commands(): CommandSpec[];
}

export interface RunLimits {
  timeoutMs: number;
  /** Requests of any kind in one run. */
  commands: number;
  /** Characters of one command's arguments as JSON: enough to bring in an object. */
  argumentChars: number;
}

export const LIMITS: RunLimits = { timeoutMs: 20_000, commands: 500, argumentChars: 32 * 1024 * 1024 };

export type Edit = [command: string, args: Record<string, unknown>];

/** Commands on the project itself: only these, which are plain edits of the garment, are open to plugins. */
const PROJECT_EDITS = ['project.rename', 'project.set-unit'];

/** Why a plugin may not run a command, or null when it may. Commands it does not know are refused. */
export function forbidden(spec: CommandSpec, permissions: readonly Permission[]): string | null {
  if (spec.id.startsWith('project.') && !PROJECT_EDITS.includes(spec.id)) return `${spec.id} replaces, loads or saves the project, which plugins may not do`;
  if (spec.effect !== 'edit' && spec.effect !== 'query') return `${spec.id} changes the session, not the garment, which plugins may not do`;
  const needed: Permission = spec.effect === 'edit' ? 'garment.edit' : 'garment.read';
  return permissions.includes(needed) ? null : `${spec.id} needs the permission ${needed}, which the plugin did not ask for`;
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

function label(v: unknown): Label | null {
  return isRecord(v) && typeof v.en === 'string' && typeof v.es === 'string' ? { en: v.en.slice(0, 200), es: v.es.slice(0, 200) } : null;
}

/**
 * Runs an action on `copy` and returns the edits it made there, in order, and what it has to say.
 * The worker is ended in every case.
 */
export function rehearse(worker: WorkerLike, manifest: GarmentManifest, action: PluginAction, args: Record<string, unknown>, lang: 'en' | 'es', copy: RunEngine, limits: RunLimits = LIMITS, signal?: AbortSignal): Promise<{ edits: Edit[]; message: Label | null }> {
  const specs = new Map(copy.commands().map((c) => [c.id, c]));
  const edits: Edit[] = [];
  const id = 1;
  const deadline = Date.now() + limits.timeoutMs;
  let count = 0;
  return new Promise((resolve, reject) => {
    let over = false;
    const end = () => {
      over = true;
      clearTimeout(timer);
      signal?.removeEventListener('abort', stop);
      worker.terminate();
    };
    const fail = (error: PluginError) => {
      if (over) return;
      end();
      reject(error);
    };
    const stop = () => fail(new PluginError('STOPPED', 'stopped'));
    const late = () => fail(new PluginError('TIMEOUT', `it did not finish in ${limits.timeoutMs / 1000} s`));
    const timer = setTimeout(late, limits.timeoutMs);
    signal?.addEventListener('abort', stop);

    const execute = (msg: Record<string, unknown>): Record<string, unknown> => {
      const command = String(msg.command).slice(0, 100);
      const refused = (code: string, message: string) => ({ ok: false, error: { code, message } });
      const spec = specs.get(command);
      if (!spec) return refused('unknown-command', `there is no command '${command}'`);
      const why = forbidden(spec, manifest.permissions);
      if (why) throw new PluginError('FORBIDDEN', why);
      const given = msg.args ?? {};
      let text: string | undefined;
      try {
        text = JSON.stringify(given);
      } catch {
        // Cyclic, or with values JSON does not have: refused below.
      }
      if (text === undefined || !isRecord(given)) return refused('bad-argument', 'the arguments must be a plain object');
      if (text.length > limits.argumentChars) throw new PluginError('LIMIT', `the arguments of ${command} are too long`);
      // What is run is what was read, and what will be run again on the real garment.
      const clean = JSON.parse(text) as Record<string, unknown>;
      // `gesture` among others: the engine takes it with any command, but it is the host's to set.
      const extra = Object.keys(clean).find((name) => !spec.params.some((p) => p.name === name));
      if (extra !== undefined) return refused('bad-argument', `${command} has no argument '${extra.slice(0, 40)}'`);
      try {
        const result = copy.execute(command, clean);
        if (spec.effect === 'edit') edits.push([command, clean]);
        return { ok: true, result };
      } catch (error) {
        return refused((error as { code?: string }).code ?? 'failed', error instanceof Error ? error.message : String(error));
      }
    };

    worker.onerror = (e) => {
      (e as Event | null)?.preventDefault?.();
      fail(new PluginError('FAILED', String((e as { message?: string } | null)?.message ?? 'it stopped').slice(0, 400)));
    };
    worker.onmessage = (e) => {
      if (over) return;
      const msg = isRecord(e.data) ? e.data : {};
      // Messages can arrive faster than the timer is served: the clock is read here too.
      if (Date.now() > deadline) return late();
      if (msg.type === 'done' && msg.id === id) {
        end();
        resolve({ edits, message: label(msg.message) });
        return;
      }
      if (msg.type === 'error') return fail(new PluginError('FAILED', String(msg.message).slice(0, 400)));
      count += 1;
      if (count > limits.commands) return fail(new PluginError('LIMIT', `more than ${limits.commands} requests in one run`));
      if (msg.id !== id) return;
      try {
        let answer: Record<string, unknown>;
        if (msg.type === 'execute') answer = execute(msg);
        else if (msg.type === 'garment') {
          if (!manifest.permissions.includes('garment.read')) throw new PluginError('FORBIDDEN', 'reading the garment needs the permission garment.read, which the plugin did not ask for');
          answer = { ok: true, result: copy.state().garment };
        } else return;
        worker.postMessage({ type: 'result', id, call: msg.call, ...answer });
      } catch (error) {
        fail(error instanceof PluginError ? error : new PluginError('FAILED', String(error)));
      }
    };
    if (signal?.aborted) return stop();
    worker.postMessage({ type: 'run', id, action: action.id, args, lang });
  });
}

/**
 * Runs the rehearsed edits on the real garment as one undo entry. The garment must be as it was at
 * `revision`, when the copy was made. If an edit fails, or the garment does not come out as the copy
 * did, everything is taken back.
 */
export function commit(engine: RunEngine, edits: readonly Edit[], gesture: string, revision: number, expected: GarmentData): void {
  if (edits.length === 0) return;
  if (engine.state().revision !== revision) throw new PluginError('CHANGED', 'the garment changed meanwhile');
  let problem: string | null = null;
  try {
    for (const [command, args] of edits) engine.execute(command, { ...args, gesture });
    if (JSON.stringify(engine.state().garment) !== JSON.stringify(expected)) problem = 'the garment did not come out as the copy did';
  } catch (error) {
    problem = error instanceof Error ? error.message : String(error);
  }
  if (problem === null) return;
  if (engine.state().revision !== revision) engine.execute('edit.undo');
  throw new PluginError('FAILED', problem);
}
