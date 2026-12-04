// Ways to reach commands besides the palette: the menu of what is under the pointer, with its commands
// in tabs by what they are about and a field to find one; the calculator of the number fields, which
// also turns one unit into another; and the options of an export or an import kept under a name.

import type { App } from '../app';
import { button, select } from '../controls';
import type { Preset } from '../desk';
import { h, icon, setChildren } from '../dom';
import { CommandError, type CommandSpec } from '../engine';
import { t } from '../strings';
import { openText, saveText } from './files';
import { score } from './palette';

// ---- the menu of what is under the pointer ---------------------------------------------------------

type On = 'everything' | 'pattern' | 'point' | 'line' | 'seam' | 'fabric' | 'object' | 'guide';

function onWhat(app: App): On {
  const s = app.ui.selection;
  if (!s) return 'everything';
  if (s.kind === 'pattern') return 'pattern';
  if (s.kind === 'point' || s.kind === 'edge' || s.kind === 'note' || s.kind === 'notch' || s.kind === 'symbol') return 'point';
  if (s.kind === 'line') return 'line';
  if (s.kind === 'seam') return 'seam';
  if (s.kind === 'fabric') return 'fabric';
  if (s.kind === 'prop') return 'object';
  return 'everything';
}

/** Opens the menu where the pointer is, with the commands that fit what is selected. */
export function contextMenu(app: App, x: number, y: number): void {
  document.querySelector('.context-menu')?.remove();
  const on = onWhat(app);
  let groups: { group: string; commands: string[] }[];
  try {
    groups = app.engine.execute<{ groups: { group: string; commands: string[] }[] }>('window.commands', { on }).groups;
  } catch {
    return;
  }
  const specs = new Map(app.commands.map((c) => [c.id, c]));
  let tab = groups[0]?.group ?? '';
  const input = h('input', { class: 'palette-input', type: 'text', placeholder: t('ctx.find'), 'aria-label': t('ctx.find') });
  const tabs = h('div', { class: 'ctx-tabs', role: 'tablist' });
  const list = h('div', { class: 'ctx-list', role: 'menu' });
  const close = () => {
    el.remove();
    document.removeEventListener('pointerdown', outside, true);
  };
  const run = (spec: CommandSpec) => {
    close();
    app.start(spec.id);
  };
  const render = () => {
    const q = input.value.trim();
    setChildren(
      tabs,
      q ? null : groups.map((g) => h('button', { class: `ctx-tab${g.group === tab ? ' active' : ''}`, type: 'button', role: 'tab', 'aria-selected': String(g.group === tab), onclick: () => ((tab = g.group), render()) }, g.group)),
    );
    const shown = q
      ? groups
          .flatMap((g) => g.commands)
          .map((id) => specs.get(id))
          .filter((s): s is CommandSpec => !!s)
          .map((s) => ({ s, score: Math.max(score(q, app.label(s.title)) * 2, score(q, s.id)) }))
          .filter((x) => x.score > 0)
          .sort((a, b) => b.score - a.score)
          .slice(0, 40)
          .map((x) => x.s)
      : (groups.find((g) => g.group === tab)?.commands ?? []).map((id) => specs.get(id)).filter((s): s is CommandSpec => !!s);
    setChildren(
      list,
      shown.length === 0 ? h('div', { class: 'palette-empty' }, t('palette.none')) : shown.map((s) => h('button', { class: 'menu-item', type: 'button', role: 'menuitem', title: app.label(s.about), onclick: () => run(s) }, h('span', { class: 'menu-label' }, app.label(s.title)), h('span', { class: 'ctx-id' }, s.id))),
    );
  };
  input.addEventListener('input', render);
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') close();
    if (e.key === 'Enter') (list.querySelector('button') as HTMLButtonElement | null)?.click();
  });
  const el = h('div', { class: 'menu floating context-menu', role: 'dialog', 'aria-label': t('ctx.title'), 'data-on': on }, h('div', { class: 'palette-top' }, icon('search', 14), input), tabs, list);
  document.body.appendChild(el);
  el.style.left = `${Math.max(8, Math.min(window.innerWidth - el.offsetWidth - 8, x))}px`;
  el.style.top = `${Math.max(8, Math.min(window.innerHeight - el.offsetHeight - 8, y))}px`;
  const outside = (e: Event) => {
    if (!el.contains(e.target as Node)) close();
  };
  setTimeout(() => document.addEventListener('pointerdown', outside, true));
  render();
  input.focus();
}

/** A click of the other button that does not drag opens the menu; a drag moves the view as before. */
export function listenForMenu(app: App, canvas: HTMLElement): void {
  let from: [number, number] | null = null;
  canvas.addEventListener('pointerdown', (e) => {
    if (e.button === 2) from = [e.clientX, e.clientY];
  });
  canvas.addEventListener('pointerup', (e) => {
    if (e.button !== 2 || !from) return;
    const still = Math.hypot(e.clientX - from[0], e.clientY - from[1]) < 5;
    from = null;
    if (still) contextMenu(app, e.clientX, e.clientY);
  });
}

// ---- the calculator of the number fields ------------------------------------------------------------

let calculate: ((sum: string, to: string) => number) | null = null;

/** Gives the calculator the engine that works out its sums. */
export function setCalculator(app: App): void {
  calculate = (sum, to) => app.engine.execute<{ value: number }>('calculate', { sum, to }).value;
}

/**
 * Opens the calculator beside a number field: a sum in any unit (2in + 1.5cm), worked out in the unit
 * chosen, and written into the field with OK.
 */
export function openCalculator(input: HTMLInputElement, unit: string | undefined): void {
  if (!calculate) return;
  document.querySelector('.calculator')?.remove();
  const units = ['mm', 'cm', 'in'];
  let to = unit && units.includes(unit) ? unit : 'mm';
  const sum = h('input', { class: 'text-input', type: 'text', value: input.value, 'aria-label': t('calc.sum') });
  const result = h('output', { class: 'calc-result' }, '');
  let value: number | null = null;
  const work = () => {
    try {
      value = calculate!(sum.value, to);
      result.textContent = `= ${+value.toFixed(4)} ${unit && units.includes(unit) ? to : ''}`.trim();
      result.classList.remove('warn');
    } catch (error) {
      value = null;
      result.textContent = error instanceof CommandError ? error.message : String(error);
      result.classList.add('warn');
    }
  };
  const close = () => {
    el.remove();
    input.focus();
  };
  const apply = () => {
    work();
    if (value === null) return;
    input.value = String(+value.toFixed(4));
    input.dispatchEvent(new Event('change'));
    close();
  };
  sum.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === '=') {
      e.preventDefault();
      if (e.key === '=') work();
      else apply();
    }
    if (e.key === 'Escape') close();
  });
  const el = h(
    'div',
    { class: 'menu floating calculator', role: 'dialog', 'aria-label': t('calc.title') },
    h('div', { class: 'menu-heading' }, t('calc.title')),
    sum,
    h('div', { class: 'row' }, h('span', { class: 'muted' }, t('calc.to')), select(units.map((u) => ({ value: u, label: u })), to, (u) => ((to = u), work())), button('=', work)),
    result,
    h('p', { class: 'muted calc-hint' }, t('calc.hint')),
    h('div', { class: 'row row-end' }, button(t('common.cancel'), close), button(t('calc.ok'), apply, { primary: true })),
  );
  document.body.appendChild(el);
  const r = input.getBoundingClientRect();
  el.style.left = `${Math.max(8, Math.min(window.innerWidth - el.offsetWidth - 8, r.left))}px`;
  el.style.top = `${Math.max(8, Math.min(window.innerHeight - el.offsetHeight - 8, r.bottom + 4))}px`;
  sum.focus();
  sum.select();
  work();
}

// ---- options kept under a name ------------------------------------------------------------------------

/** Whether a command's form offers its options to be kept: those of exports and imports. */
export function keepsOptions(spec: CommandSpec): boolean {
  return spec.id.startsWith('export.') || spec.id.startsWith('import.');
}

/**
 * The row of kept options at the top of a form: choosing one fills the form; the options as they are
 * can be kept under a name, and the one chosen deleted.
 */
export function presetRow(app: App, spec: CommandSpec, read: () => Record<string, unknown>, fill: (args: Record<string, unknown>) => void): HTMLElement {
  const row = h('div', { class: 'row preset-row' });
  let chosen = 0;
  const render = () => {
    const presets: Preset[] = (app.state.desk?.presets ?? []).filter((p) => p.command === spec.id);
    const name = h('input', { class: 'text-input', type: 'text', placeholder: t('preset.name'), 'aria-label': t('preset.name') });
    setChildren(
      row,
      select([{ value: 0, label: presets.length > 0 ? t('preset.pick') : t('preset.none') }, ...presets.map((p) => ({ value: p.id, label: p.name }))], chosen, (id) => {
        chosen = id;
        render();
        if (id === 0) return;
        const filled = app.run<{ args: Record<string, unknown> }>('preset.fill', { preset: id });
        if (filled) fill(filled.args);
      }),
      button(t('preset.delete'), () => {
        if (chosen && app.run('preset.delete', { preset: chosen })) {
          chosen = 0;
          render();
        }
      }, { disabled: chosen === 0 }),
      name,
      button(t('preset.keep'), () => {
        if (!name.value.trim()) return;
        const made = app.run<{ preset: number }>('preset.add', { command: spec.id, name: name.value, options: JSON.stringify(read()) });
        if (made) {
          chosen = made.preset;
          app.say(t('preset.kept', { name: name.value }));
          render();
        }
      }),
      // Kept options go to a file and come back from one, to hand to someone else.
      button(t('preset.save'), () => void saveText(app, 'desk.save', { part: 'presets' }, 'looma-options')),
      button(t('preset.open'), async () => {
        const text = await openText(app, ['lset', 'json']);
        if (text !== null && app.run('desk.load', { text, part: 'presets' })) render();
      }),
    );
  };
  render();
  return row;
}
