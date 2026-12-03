// The command palette, the form that any command can be run from, and the catalogue window.
//
// The palette lists the engine's own command registry: a command added to the engine appears
// here, with a form built from its declared arguments, without a line of interface code.

import type { App } from '../app';
import { button } from '../controls';
import { h, icon, setChildren } from '../dom';
import { CommandError, type CommandSpec, type ParamSpec } from '../engine';
import { t } from '../strings';
import { keepsOptions, presetRow } from './commands';

/** Lower case without accents, so "patron" finds "patrón". */
export function fold(text: string): string {
  return text
    .toLowerCase()
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '');
}

/** How well `text` answers `query`: 0 is no match. Every word of the query must be found. */
export function score(query: string, text: string): number {
  const haystack = fold(text);
  let total = 0;
  for (const word of fold(query).split(/\s+/).filter(Boolean)) {
    const at = haystack.indexOf(word);
    if (at < 0) return 0;
    total += at === 0 ? 100 : haystack[at - 1] === ' ' || haystack[at - 1] === '.' || haystack[at - 1] === '-' ? 60 : 20;
  }
  return total || 1;
}

export interface Item {
  title: string;
  about: string;
  group: string;
  kbd?: string;
  run: () => void;
}

export function modal(className: string, label: string, onClose: () => void, ...children: Node[]): HTMLElement {
  const box = h('div', { class: `window ${className}`, role: 'dialog', 'aria-modal': 'true', 'aria-label': label }, children);
  const backdrop = h(
    'div',
    {
      class: 'backdrop',
      onpointerdown: (e: PointerEvent) => {
        if (e.target === backdrop) onClose();
      },
      onkeydown: (e: KeyboardEvent) => {
        if (e.key === 'Escape') {
          e.stopPropagation();
          onClose();
        }
      },
    },
    box,
  );
  return backdrop;
}

/** The value a command's argument starts with: what is selected, when the argument asks for it. */
function initial(app: App, p: ParamSpec): string {
  const s = app.ui.selection;
  if (p.kind !== 'id') return '';
  if (p.name === 'pattern' || p.name === 'pattern_a') return s && 'pattern' in s ? String(s.pattern) : s?.kind === 'pattern' ? String(s.id) : '';
  if (p.name === 'point' || p.name === 'point_a') return s?.kind === 'point' || s?.kind === 'edge' ? String(s.point) : '';
  if (p.name === 'seam') return s?.kind === 'seam' ? String(s.id) : '';
  if (p.name === 'fabric') return s?.kind === 'fabric' ? String(s.id) : '';
  return '';
}

/**
 * A form for a command's arguments. It runs the command, or hands the arguments to `runWith`: then
 * the form stays until that settles, and shows its error if it fails.
 */
function commandForm(app: App, spec: CommandSpec, close: () => void, runWith?: (args: Record<string, unknown>) => Promise<void>): HTMLElement {
  const g = app.state.garment;
  const output = h('pre', { class: 'form-output', hidden: true });
  const error = h('p', { class: 'warn', hidden: true });
  const readers: (() => [string, unknown] | null)[] = [];
  /** How each control is given a value, for options kept under a name. */
  const setters = new Map<string, (v: unknown) => void>();
  const rows = spec.params.map((p) => {
    let control: HTMLElement;
    const start = initial(app, p);
    if (p.kind === 'choice' || (p.kind === 'id' && ['pattern', 'pattern_a', 'pattern_b', 'to_pattern', 'fabric', 'seam'].includes(p.name))) {
      const options: [string, string][] =
        p.kind === 'choice'
          ? (p.options ?? []).map((o) => [o, o])
          : p.name === 'fabric'
            ? g.fabrics.map((f) => [String(f.id), f.name])
            : p.name === 'seam'
              ? g.seams.map((s, i) => [String(s.id), `${i + 1}`])
              : g.patterns.map((x) => [String(x.id), x.name]);
      const el = h('select', { class: 'select' }, h('option', { value: '' }, p.required ? '' : '–'), options.map(([value, label]) => h('option', { value, selected: value === start }, label)));
      control = el;
      setters.set(p.name, (v) => (el.value = String(v)));
      readers.push(() => (el.value === '' ? null : [p.name, p.kind === 'id' ? Number(el.value) : el.value]));
    } else if (p.kind === 'bool') {
      const el = h('input', { type: 'checkbox' });
      control = el;
      setters.set(p.name, (v) => (el.checked = v === true));
      readers.push(() => [p.name, el.checked]);
    } else if (p.kind === 'ids') {
      const picked = app.ui.selection?.kind === 'pattern' ? [app.ui.selection.id, ...app.ui.also] : [];
      const el = h('input', { class: 'text-input', type: 'text', placeholder: '12, 34', value: p.name.startsWith('patterns') ? picked.join(', ') : '' });
      control = el;
      setters.set(p.name, (v) => (el.value = Array.isArray(v) ? v.join(', ') : ''));
      readers.push(() => (el.value.trim() === '' ? null : [p.name, el.value.split(/[\s,]+/).filter(Boolean).map(Number)]));
    } else if (p.kind === 'points' || p.kind === 'places') {
      const el = h('textarea', { class: 'text-input', rows: 2, placeholder: p.kind === 'points' ? '[[0,0],[300,0],[300,400]]' : '[[0,1200,150],[80,1150,140]]' });
      control = el;
      setters.set(p.name, (v) => (el.value = JSON.stringify(v)));
      readers.push(() => (el.value.trim() === '' ? null : [p.name, JSON.parse(el.value)]));
    } else if (p.kind === 'text' || p.kind === 'color') {
      const el = h('input', { class: 'text-input', type: 'text', placeholder: p.kind === 'color' ? '#a1b2c3' : '' });
      control = el;
      setters.set(p.name, (v) => (el.value = String(v)));
      readers.push(() => (el.value === '' ? null : [p.name, el.value]));
    } else {
      const el = h('input', { class: 'text-input num', type: 'number', step: 'any', value: start });
      setters.set(p.name, (v) => (el.value = String(v)));
      control = h('span', { class: 'num-wrap' }, el, p.kind === 'length' ? h('span', { class: 'unit' }, 'mm') : p.kind === 'angle' ? h('span', { class: 'unit' }, '°') : null);
      readers.push(() => (el.value === '' ? null : [p.name, Number(el.value)]));
    }
    return h('label', { class: 'field field-wide' }, h('span', { class: 'field-label' }, `${p.name}${p.required ? ' *' : ''}`), control, h('span', { class: 'field-hint' }, app.label(p.about)));
  });
  const collect = () => {
    const args: Record<string, unknown> = {};
    for (const read of readers) {
      const pair = read();
      if (pair) args[pair[0]] = pair[1];
    }
    return args;
  };
  const presets = keepsOptions(spec)
    ? presetRow(app, spec, collect, (args) => {
        for (const [name, set] of setters) set(args[name] ?? '');
      })
    : null;
  const run = () => {
    error.hidden = true;
    try {
      const args = collect();
      if (runWith) {
        submit.disabled = true;
        runWith(args).then(close, (e: unknown) => {
          submit.disabled = false;
          error.hidden = false;
          error.textContent = e instanceof Error ? e.message : String(e);
        });
        return;
      }
      // What an export gives is a file, not something to read here.
      if (spec.id.startsWith('export.') || spec.id === 'colorway.picture') {
        close();
        void app.saveResult(spec.id, args);
        return;
      }
      const result = app.engine.execute(spec.id, args);
      app.refresh();
      if (spec.effect === 'query') {
        output.hidden = false;
        output.textContent = JSON.stringify(result, null, 2);
      } else {
        close();
      }
    } catch (e) {
      error.hidden = false;
      error.textContent = e instanceof CommandError || e instanceof Error ? e.message : String(e);
    }
  };
  const submit = h('button', { class: 'btn btn-primary', type: 'submit' }, t('common.run'));
  return modal(
    'form-window',
    app.label(spec.title),
    close,
    h('h2', { class: 'window-title' }, app.label(spec.title)),
    h('p', { class: 'muted' }, app.label(spec.about)),
    h(
      'form',
      {
        class: 'form',
        onsubmit: (e: Event) => {
          e.preventDefault();
          run();
        },
      },
      presets,
      rows,
      error,
      output,
      h('div', { class: 'row row-end' }, h('code', { class: 'muted' }, spec.id), h('span', { class: 'spacer' }), button(t('common.cancel'), close), submit),
    ),
  );
}

/** Opens the form of something that is not a command of the engine: an action of a plugin. */
export function openForm(app: App, spec: CommandSpec, runWith: (args: Record<string, unknown>) => Promise<void>, onClose: () => void): void {
  const form = commandForm(
    app,
    spec,
    () => {
      form.remove();
      onClose();
    },
    runWith,
  );
  document.body.appendChild(form);
  (form.querySelector('input, select, textarea, button[type=submit]') as HTMLElement | null)?.focus();
}

export function mountPalette(app: App, extra: () => Item[]): HTMLElement {
  const host = h('div', { class: 'palette-host' });
  let open = false;
  let form: HTMLElement | null = null;
  let catalog: HTMLElement | null = null;

  const closeForm = () => {
    form?.remove();
    form = null;
  };

  const start = (spec: CommandSpec) => {
    // A command that needs nothing runs at once; any other opens its form.
    if (spec.params.length === 0 && spec.effect !== 'query') {
      app.run(spec.id);
    } else {
      closeForm();
      form = commandForm(app, spec, closeForm);
      document.body.appendChild(form);
      (form.querySelector('input, select, textarea, button[type=submit]') as HTMLElement | null)?.focus();
    }
  };
  app.start = (id) => {
    const spec = app.commands.find((c) => c.id === id);
    if (spec) start(spec);
  };

  const items = (): Item[] => [
    ...extra(),
    ...app.commands.map((spec) => ({
      title: app.label(spec.title),
      about: app.label(spec.about),
      group: spec.id,
      run: () => start(spec),
    })),
  ];

  const show = () => {
    const all = items();
    let active = 0;
    let shown: Item[] = [];
    const list = h('div', { class: 'palette-list', role: 'listbox' });
    const input = h('input', { class: 'palette-input', type: 'text', placeholder: t('palette.placeholder'), 'aria-label': t('palette.placeholder') });
    const close = () => app.setUi({ palette: false });
    const pick = (item: Item | undefined) => {
      if (!item) return;
      close();
      item.run();
    };
    const render = () => {
      const q = input.value.trim();
      shown = (q ? all.map((item) => ({ item, s: Math.max(score(q, item.title) * 2, score(q, item.group), score(q, item.about) / 2) })).filter((x) => x.s > 0).sort((a, b) => b.s - a.s) : all.map((item) => ({ item, s: 0 })))
        .slice(0, 60)
        .map((x) => x.item);
      active = Math.min(active, Math.max(shown.length - 1, 0));
      setChildren(
        list,
        shown.length === 0
          ? h('div', { class: 'palette-empty' }, t('palette.none'))
          : shown.map((item, i) =>
              h(
                'button',
                { class: `palette-item${i === active ? ' active' : ''}`, type: 'button', role: 'option', 'aria-selected': String(i === active), onclick: () => pick(item) },
                h('span', { class: 'palette-title' }, item.title),
                h('span', { class: 'palette-about' }, item.about),
                h('span', { class: 'palette-group' }, item.kbd ?? item.group),
              ),
            ),
      );
      list.querySelector('.active')?.scrollIntoView({ block: 'nearest' });
    };
    input.addEventListener('input', () => {
      active = 0;
      render();
    });
    input.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        active = (active + (e.key === 'ArrowDown' ? 1 : shown.length - 1)) % Math.max(shown.length, 1);
        render();
      } else if (e.key === 'Enter') {
        e.preventDefault();
        pick(shown[active]);
      }
    });
    setChildren(host, modal('palette', t('palette.placeholder'), close, h('div', { class: 'palette-top' }, icon('search', 16), input), list));
    render();
    input.focus();
  };

  const showCatalog = () => {
    const close = () => app.setUi({ catalog: false });
    const list = h('div', { class: 'catalog-list' });
    const summary = h('p', { class: 'muted' });
    const input = h('input', { class: 'palette-input', type: 'text', placeholder: t('catalog.search') });
    interface Entry {
      key: string;
      area: string;
      name: { en: string; es: string };
      ref: string;
      summary: string;
      summary_es: string;
      built: boolean;
    }
    const stats = app.engine.execute<{ entries: number; built: number }>('catalog.stats');
    const render = () => {
      const found = app.engine.execute<{ total: number; entries: Entry[] }>('catalog.search', { query: input.value, limit: 80 });
      summary.textContent = t('catalog.summary', { total: stats.entries, built: stats.built, shown: found.total });
      setChildren(
        list,
        found.entries.map((e) =>
          h(
            'div',
            { class: `catalog-row${e.built ? ' built' : ''}` },
            h('span', { class: `dot${e.built ? ' dot-full' : ''}`, title: e.built ? t('catalog.built') : t('catalog.planned') }),
            h('div', { class: 'catalog-text' }, h('div', { class: 'catalog-name' }, app.label(e.name), h('span', { class: 'catalog-ref' }, e.ref)), h('div', { class: 'catalog-summary' }, app.ui.lang === 'es' ? e.summary_es : e.summary)),
            h('span', { class: 'catalog-area' }, e.built ? t('catalog.built') : t('catalog.planned')),
          ),
        ),
      );
    };
    input.addEventListener('input', render);
    catalog = modal('catalog', t('catalog.title'), close, h('h2', { class: 'window-title' }, t('catalog.title')), h('p', { class: 'muted' }, t('catalog.about')), h('div', { class: 'palette-top' }, icon('search', 16), input), summary, list);
    document.body.appendChild(catalog);
    render();
    input.focus();
  };

  app.subscribe((change) => {
    if (change !== 'ui') return;
    if (app.ui.palette !== open) {
      open = app.ui.palette;
      if (open) show();
      else setChildren(host);
    }
    if (app.ui.catalog && !catalog) showCatalog();
    if (!app.ui.catalog && catalog) {
      catalog.remove();
      catalog = null;
    }
  });
  return host;
}
