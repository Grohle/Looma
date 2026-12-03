// The functions of the interface that keys run, and which keys run what. Each has its own keys; a
// person may give it others, or give keys to any command of the engine. The engine checks and keeps
// what was chosen (session.shortcut).

import type { App } from './app';
import type { StringKey } from './strings';

export interface KeyFunction {
  id: string;
  title: StringKey;
  /** Its own keys; the first is the one shown. */
  keys: string[];
  /** Runs while a field is being typed in too. */
  always?: boolean;
  run: () => void;
}

/** A key press as the engine writes it: `ctrl+shift+k`. Empty for a modifier alone. */
export function keysOf(e: KeyboardEvent): string {
  const key = e.key === ' ' ? 'space' : e.key.toLowerCase();
  if (['control', 'shift', 'alt', 'meta', 'altgraph', 'dead', 'unidentified', 'capslock'].includes(key)) return '';
  // With Shift, a sign is already another character: Shift is only named with letters and named keys.
  const shift = e.shiftKey && (key.length > 1 || key !== key.toUpperCase());
  return `${e.ctrlKey || e.metaKey ? 'ctrl+' : ''}${e.altKey ? 'alt+' : ''}${shift ? 'shift+' : ''}${key}`;
}

/** Keys as a person reads them. */
export function showKeys(keys: string): string {
  return keys
    .replace(/\+\+$/, '+PLUS')
    .split('+')
    .map((k) => (k === 'PLUS' ? '+' : k.charAt(0).toUpperCase() + k.slice(1)))
    .join('+');
}

/** The keys a function has now. */
export function keysFor(app: App, id: string, own: string[] = []): string[] {
  const chosen = app.state.preferences.shortcuts.find((s) => s.function === id);
  if (chosen) return chosen.keys ? [chosen.keys] : [];
  // Keys a person gave to something else are no longer this function's.
  return own.filter((k) => !app.state.preferences.shortcuts.some((s) => s.keys === k));
}

/** Runs what the keys are for. Returns whether there was something. */
export function runKeys(app: App, functions: KeyFunction[], keys: string, typing: boolean): boolean {
  if (!keys) return false;
  const f = functions.find((x) => keysFor(app, x.id, x.keys).includes(keys));
  if (f) {
    if (typing && !f.always) return false;
    f.run();
    return true;
  }
  const command = app.state.preferences.shortcuts.find((s) => s.keys === keys && !s.function.startsWith('ui.'));
  if (!command || typing) return false;
  app.start(command.function);
  return true;
}
