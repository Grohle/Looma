// The preferences: what the engine keeps of them (session.preferences and session.shortcut), shown
// and changed, with the copies made by saving by itself. They are read again at the next start.

import type { App } from '../app';
import type { Autosave } from '../autosave';
import { button, field, iconButton, numberField, section, select, segmented, toggle } from '../controls';
import { h, setChildren } from '../dom';
import type { Preferences } from '../seeing';
import { type KeyFunction, keysFor, keysOf, showKeys } from '../shortcuts';
import { t } from '../strings';
import { fold, modal } from './palette';

const KEY = 'looma-preferences';
const LOOK_KEY = 'looma-view';
/** The combinations a way of moving the view can be given, as the engine takes them. */
const BINDINGS = ['preset', 'left', 'middle', 'right', 'shift-left', 'ctrl-left', 'alt-left', 'shift-middle', 'ctrl-middle', 'alt-middle', 'shift-right', 'ctrl-right', 'alt-right'] as const;

function kept(key: string): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? 'null');
    return value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

/** Gives the engine what was kept from the last visit. Anything it does not take is left out. */
export function restorePreferences(app: App): void {
  const give = (command: string, args: Record<string, unknown>) => {
    try {
      app.engine.execute(command, args);
    } catch {
      // From another version, or damaged: the default stays.
    }
  };
  const p = kept(KEY) as Partial<Preferences> | null;
  for (const [name, value] of Object.entries(p ?? {})) {
    if (name === 'decimals' && Array.isArray(value)) ['mm', 'cm', 'in'].forEach((unit, i) => give('session.preferences', { decimals: (value as number[])[i], decimals_of: unit }));
    else if (name === 'shortcuts' && Array.isArray(value)) for (const s of value as Preferences['shortcuts']) give('session.shortcut', { function: s?.function, keys: s?.keys });
    else if (value !== null) give('session.preferences', { [name]: value });
  }
  const look = kept(LOOK_KEY);
  // Which pieces are hidden belongs to the garment that was open, and a map to what was being looked at.
  if (look) give('view.load-settings', { text: JSON.stringify({ ...look, hidden: [], map: { ...(look.map as object), kind: 'none' } }) });
  let last = '';
  app.subscribe((change) => {
    if (change === 'frame') return;
    const now = [JSON.stringify(app.state.preferences), JSON.stringify(app.state.view, (key, value: unknown) => (key === 'draw' || key === 'alone' || key === 'limits' ? undefined : value))] as const;
    if (now.join() === last) return;
    last = now.join();
    try {
      localStorage.setItem(KEY, now[0]);
      localStorage.setItem(LOOK_KEY, now[1]);
    } catch {
      // Storage is unavailable (private mode): they last for this visit only.
    }
  });
}

/** Offers the garment an earlier run was left with, if there is one. */
export async function offerRecovery(app: App, autosave: Autosave): Promise<void> {
  const copy = await autosave.lost();
  if (!copy) return;
  const leave = () => {
    box.remove();
    void autosave.settle(true);
  };
  const box = modal(
    'form-window recover',
    t('recover.title'),
    leave,
    h('h2', { class: 'window-title' }, t('recover.title')),
    h('p', { class: 'muted' }, t('recover.about', { name: copy.name, date: new Date(copy.id).toLocaleString(app.ui.lang) })),
    h(
      'div',
      { class: 'row row-end window-foot' },
      h('span', { class: 'spacer' }),
      button(t('recover.leave'), leave),
      button(t('recover.open'), () => {
        leave();
        openCopy(app, copy.text);
      }, { primary: true }),
    ),
  );
  document.body.appendChild(box);
  (box.querySelector('.btn-primary') as HTMLElement | null)?.focus();
}

/** Opens a copy as a garment without a file of its own, so that saving it asks where. */
function openCopy(app: App, text: string): void {
  app.setUi({ draping: false, selection: null });
  if (app.run('project.load', { text })) app.file = null;
}

export function openPreferences(app: App, functions: KeyFunction[], autosave: Autosave, page: 'general' | 'shortcuts' = 'general'): void {
  const body = h('div', { class: 'prefs-body' });
  const close = () => {
    window.removeEventListener('keydown', press, true);
    box.remove();
  };
  const box = modal('form-window prefs', t('prefs.title'), close, h('h2', { class: 'window-title' }, t('prefs.title')), body, h('div', { class: 'row row-end window-foot' }, button(t('prefs.resetAll'), () => {
    app.run('session.preferences', { reset: true });
    app.run('session.shortcut', { reset: true });
    render();
  }), h('span', { class: 'spacer' }), button(t('card.close'), close, { primary: true })));

  const set = (args: Record<string, unknown>) => {
    app.run('session.preferences', args);
    render();
  };
  const setTable = (args: Record<string, unknown>) => {
    app.run('table.settings', args);
    render();
  };
  let query = '';
  let all = false;
  let waiting: string | null = null;

  /** Every function that keys can run: the interface's own, then the engine's commands. */
  const rows = () => [...functions.map((f) => ({ id: f.id, title: t(f.title), own: f.keys })), ...app.commands.map((c) => ({ id: c.id, title: app.label(c.title), own: [] as string[] }))];
  const press = (e: KeyboardEvent) => {
    if (!waiting) return;
    e.preventDefault();
    e.stopPropagation();
    const keys = keysOf(e);
    if (!keys) return;
    const id = waiting;
    if (keys !== 'escape') app.run('session.shortcut', { function: id, keys: keys === 'backspace' ? '' : keys });
    waiting = null;
    render();
  };
  window.addEventListener('keydown', press, true);

  const list = h('div', { class: 'keys-list' });
  const renderKeys = () => {
    const wanted = fold(query.trim());
    const shown = rows().filter((r) => {
      const keys = keysFor(app, r.id, r.own);
      if (!all && keys.length === 0) return false;
      return !wanted || fold(`${r.title} ${r.id} ${keys.join(' ')} ${keys.map(showKeys).join(' ')}`).includes(wanted);
    });
    setChildren(
      list,
      shown.map((r) => {
        const keys = keysFor(app, r.id, r.own);
        const changed = app.state.preferences.shortcuts.some((s) => s.function === r.id);
        return h(
          'div',
          { class: 'keys-row', 'data-function': r.id },
          h('span', { class: 'row-name', title: r.id }, r.title),
          h('button', { class: 'btn keys-btn', type: 'button', onclick: () => {
            waiting = waiting === r.id ? null : r.id;
            renderKeys();
          } }, waiting === r.id ? t('prefs.press') : keys.length > 0 ? keys.map(showKeys).join(', ') : t('prefs.noKeys')),
          changed
            ? iconButton('reset', t('prefs.reset'), () => {
                app.run('session.shortcut', { function: r.id, reset: true });
                renderKeys();
              })
            : h('span'),
        );
      }),
    );
  };

  const copies = h('div');
  const renderCopies = () =>
    void autosave.list().then((found) =>
      setChildren(
        copies,
        found.length === 0 ? h('p', { class: 'muted' }, t('prefs.copiesNone')) : null,
        found.map((c) =>
          h(
            'div',
            { class: 'copy-row' },
            h('span', { class: 'row-name' }, `${c.name}, ${new Date(c.id).toLocaleString(app.ui.lang)}`),
            button(t('prefs.copyOpen'), () => {
              if (app.state.dirty && !window.confirm(t('file.discard'))) return;
              close();
              openCopy(app, c.text);
            }),
            iconButton('trash', t('tape.delete'), () => void autosave.remove(c.id).then(renderCopies)),
          ),
        ),
      ),
    );

  const render = () => {
    const p = app.state.preferences;
    const words = <T extends string>(values: readonly T[], label: (v: T) => string) => values.map((value) => ({ value, label: label(value) }));
    const top = body.scrollTop;
    const units = ['mm', 'cm', 'in'] as const;
    const search = h('input', { class: 'text-input', type: 'text', placeholder: t('prefs.search'), 'aria-label': t('prefs.search'), value: query, oninput: () => {
      query = search.value;
      renderKeys();
    } });
    setChildren(
      body,
      section(
        t('prefs.general'),
        field(t('prefs.language'), select([{ value: 'en' as const, label: 'English' }, { value: 'es' as const, label: 'Español' }], app.ui.lang, (lang) => {
          app.setUi({ lang });
          close();
          openPreferences(app, functions, autosave);
        })),
        field(t('prefs.theme'), select(words(['dark', 'light', 'system'] as const, (v) => t(`theme.${v}`)), p.theme, (theme) => set({ theme }))),
        field(t('prefs.unit'), select(words(units, (v) => v), p.unit ?? app.state.garment.unit, (unit) => {
          app.run('project.set-unit', { unit });
          set({ unit });
        })),
        ...units.map((unit, i) => field(t('prefs.decimals', { unit }), numberField(p.decimals[i as 0]!, { min: 0, max: 5 }, (decimals) => set({ decimals, decimals_of: unit })))),
        field(t('prefs.sharpness'), select(words(['1', '2', '4'] as const, (v) => v), p.antialias, (antialias) => set({ antialias })), t('prefs.sharpnessHint')),
        field(t('prefs.currency'), select((['none', 'usd', 'eur', 'gbp', 'jpy', 'cny', 'inr', 'brl'] as const).map((v) => ({ value: v, label: v === 'none' ? t('prefs.currency.none') : v.toUpperCase() })), p.currency, (currency) => set({ currency }))),
      ),
      section(
        t('prefs.moving'),
        field(t('prefs.stepTable'), numberField(p.step_table, { min: 0.01, max: 1000, digits: 2, step: 0.5, unit: 'mm' }, (step_table) => set({ step_table }))),
        field(t('prefs.stepRoom'), numberField(p.step_room, { min: 0.01, max: 1000, digits: 2, step: 0.5, unit: 'mm' }, (step_room) => set({ step_room }))),
        field(t('prefs.gizmo'), select(words(['one', 'divided'] as const, (v) => t(`gizmo.${v}`)), p.gizmo, (gizmo) => set({ gizmo }))),
        field(t('arrange.axes'), select(words(['room', 'piece', 'screen'] as const, (v) => t(`axes.${v}`)), p.axes, (axes) => set({ axes }))),
        field(t('prefs.navigation'), select(words(['looma', 'maya', '3ds-max'] as const, (v) => ({ looma: 'Looma', maya: 'Maya', '3ds-max': '3ds Max' })[v]), p.navigation, (navigation) => set({ navigation }))),
        field(t('prefs.rotate'), select(words(BINDINGS, (v) => t(`prefs.binding.${v}`)), (p.rotate ?? 'preset') as (typeof BINDINGS)[number], (rotate) => set({ rotate }))),
        field(t('prefs.pan'), select(words(BINDINGS, (v) => t(`prefs.binding.${v}`)), (p.pan ?? 'preset') as (typeof BINDINGS)[number], (pan) => set({ pan }))),
        field(t('prefs.zoom'), select(words(BINDINGS, (v) => t(`prefs.binding.${v}`)), (p.zoom ?? 'preset') as (typeof BINDINGS)[number], (zoom) => set({ zoom }))),
        field(t('prefs.syncFold'), toggle(p.sync_fold, (sync_fold) => set({ sync_fold }), t('prefs.syncFold'))),
        field(t('prefs.focus'), toggle(p.focus, (focus) => set({ focus }), t('prefs.focus'))),
        p.focus ? field(t('prefs.unfocus'), toggle(p.unfocus, (unfocus) => set({ unfocus }), t('prefs.unfocus'))) : null,
        field(t('prefs.viewDistance'), numberField(p.view_distance ?? 0, { min: 0, max: 50000, unit: 'mm' }, (view_distance) => set({ view_distance }))),
        field(t('prefs.pointSize'), numberField(p.point_size, { min: 4, max: 40, unit: 'px' }, (point_size) => set({ point_size }))),
        field(t('prefs.flat'), toggle(p.flat, (flat) => set({ flat }), t('prefs.flat'))),
      ),
      section(
        t('prefs.table'),
        field(t('prefs.snapPattern'), toggle(app.state.table.snap_pattern, (snap_pattern) => setTable({ snap_pattern }), t('prefs.snapPatternHint'))),
        field(t('prefs.smartGuide'), toggle(app.state.table.smart_guide, (smart_guide) => setTable({ smart_guide }), t('prefs.smartGuideHint'))),
      ),
      section(
        t('prefs.autosave'),
        field(t('prefs.autosaveEvery'), numberField(p.autosave, { min: 0, max: 240 }, (v) => set({ autosave: v }))),
        field(t('prefs.autosaveCount'), numberField(p.autosave_count, { min: 1, max: 50 }, (autosave_count) => set({ autosave_count }))),
        field(t('prefs.autosaveDays'), numberField(p.autosave_days, { min: 1, max: 3650 }, (autosave_days) => set({ autosave_days }))),
        h('p', { class: 'field-label' }, t('prefs.copies')),
        copies,
      ),
      section(
        t('prefs.shortcuts'),
        h('p', { class: 'muted' }, t('prefs.shortcutsHint')),
        h('div', { class: 'row' }, search, segmented([{ value: 'assigned', label: t('prefs.assigned') }, { value: 'all', label: t('prefs.allFunctions') }], all ? 'all' : 'assigned', (v) => {
          all = v === 'all';
          render();
        })),
        list,
      ),
    );
    renderKeys();
    renderCopies();
    body.scrollTop = top;
  };
  render();
  document.body.appendChild(box);
  if (page === 'shortcuts') list.parentElement?.scrollIntoView();
  (box.querySelector('select, input, button') as HTMLElement | null)?.focus({ preventScroll: true });
}

