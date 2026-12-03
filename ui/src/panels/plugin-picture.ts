// The picture of the fitting room through an image plugin (Repackshot's ABI): a preview, the
// plugin's recipes and controls as its manifest declares them, and saving the result as a PNG.

import type { App } from '../app';
import { button } from '../controls';
import { h, setChildren } from '../dom';
import type { PluginManager } from '../plugins/manager';
import { type Control, type ControlValue, controlsFor, type ImageManifest } from '../plugins/manifest';
import { PluginError } from '../plugins/package';
import { t } from '../strings';
import type { View3d } from '../view3d';
import { modal } from './palette';

const PREVIEW_WIDTH = 640;

/** A copy of `source` scaled to `width`, whose pixels can be read. */
function copyOf(source: HTMLCanvasElement, width: number): { canvas: HTMLCanvasElement; context: CanvasRenderingContext2D } {
  const height = Math.max(1, Math.round((source.height * width) / source.width));
  const canvas = h('canvas', { width, height });
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (!context) throw new Error('no 2D canvas');
  context.drawImage(source, 0, 0, width, height);
  return { canvas, context };
}

export function openPicture(app: App, view: View3d, manager: PluginManager, m: ImageManifest, faultText: (error: unknown) => string): void {
  view.draw();
  // Taken once: the view may go on moving behind the window.
  const full = copyOf(view.canvas, view.canvas.width).canvas;
  const preview = copyOf(full, Math.min(PREVIEW_WIDTH, full.width));
  preview.canvas.className = 'plugin-preview';
  const original = preview.context.getImageData(0, 0, preview.canvas.width, preview.canvas.height);

  const values: Record<string, ControlValue> = controlsFor(m);
  let recipe: string | null = null;
  let running: AbortController | null = null;
  let timer = 0;
  const status = h('p', { class: 'plugin-text', role: 'status' });
  const problem = h('p', { class: 'warn', hidden: true, role: 'alert' });
  const recipes = h('select', { class: 'select' }, h('option', { value: '' }, t('plugins.recipeNone')));

  /** Runs the plugin over a canvas's pixels and puts the answer in their place. */
  const render = async (context: CanvasRenderingContext2D, source: ImageData) => {
    running?.abort();
    const mine = new AbortController();
    running = mine;
    problem.hidden = true;
    status.textContent = t('plugins.working');
    try {
      const session = await manager.image(m.id);
      const { width, height } = source;
      const out = await session.render(new Uint8ClampedArray(source.data), width, height, recipe, controlsFor(m, values), mine.signal);
      context.putImageData(new ImageData(out.rgba8, width, height), 0, 0);
      status.textContent = out.info.map((i) => `${app.label(i.label)} ${i.value}${i.unit ? ` ${i.unit}` : ''}`).join('  ·  ');
      return true;
    } catch (error) {
      if (running !== mine || (error instanceof PluginError && error.fault === 'STOPPED')) return false;
      status.textContent = '';
      problem.hidden = false;
      problem.textContent = faultText(error);
      return false;
    }
  };
  const update = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void render(preview.context, original), 150);
  };

  const set = (c: Control, value: ControlValue) => {
    values[c.key] = value;
    update();
  };
  const controlRow = (c: Control): HTMLElement => {
    let input: HTMLElement;
    if (c.kind === 'slider') {
      const read = (v: number) => (c.minLabel && v <= c.min ? app.label(c.minLabel) : `${v}${c.unit ? ` ${c.unit}` : ''}`);
      const text = h('span', { class: 'slider-value' }, read(c.default));
      const range = h('input', {
        type: 'range',
        min: c.min,
        max: c.max,
        step: c.step,
        value: c.default,
        oninput: () => {
          text.textContent = read(Number(range.value));
          set(c, Number(range.value));
        },
      });
      input = h('div', { class: 'slider' }, range, text);
    } else if (c.kind === 'select') {
      const el = h('select', { class: 'select', onchange: () => set(c, el.value) }, c.options.map((o) => h('option', { value: o.value, selected: o.value === c.default }, app.label(o.label))));
      input = el;
    } else {
      const el = h('input', { type: 'checkbox', checked: c.default, onchange: () => set(c, el.checked) });
      input = el;
    }
    return h('label', { class: 'field field-wide' }, h('span', { class: 'field-label' }, app.label(c.label)), input, c.aux ? h('span', { class: 'field-hint' }, app.label(c.aux)) : null);
  };

  recipes.addEventListener('change', () => {
    recipe = recipes.value || null;
    update();
  });

  const save = button(
    t('plugins.savePicture'),
    () => {
      save.disabled = true;
      const target = copyOf(full, full.width);
      void render(target.context, target.context.getImageData(0, 0, full.width, full.height))
        .then((done) => (done ? app.savePicture(target.canvas) : undefined))
        .finally(() => (save.disabled = false));
    },
    { primary: true, icon: 'save' },
  );
  const close = () => {
    window.clearTimeout(timer);
    running?.abort();
    // Ends the worker too: it may be in the middle of a long render.
    void manager.closeSession(m.id);
    box.remove();
  };
  const box = modal(
    'catalog plugins',
    app.label(m.name),
    close,
    h('h2', { class: 'window-title' }, app.label(m.name)),
    h('p', { class: 'muted' }, app.label(m.notice)),
    h(
      'div',
      { class: 'plugin-scroll' },
      preview.canvas,
      status,
      problem,
      h('label', { class: 'field field-wide' }, h('span', { class: 'field-label' }, t('plugins.recipe')), recipes),
      m.groups.map((g) => {
        const rows = m.controls.filter((c) => c.group === g.id).map(controlRow);
        return rows.length > 0 ? h('fieldset', { class: 'plugin-group' }, h('legend', null, app.label(g.label)), rows) : null;
      }),
    ),
    h('div', { class: 'row plugin-foot' }, h('span', { class: 'spacer' }), button(t('plugins.close'), close), save),
  );
  document.body.appendChild(box);
  (box.querySelector('select') as HTMLElement | null)?.focus();

  manager
    .image(m.id)
    .then((session) => session.presets())
    .then(({ categories, presets }) => {
      setChildren(
        recipes,
        h('option', { value: '' }, t('plugins.recipeNone')),
        categories.map((c) => h('optgroup', { label: app.label(c.label) }, presets.filter((p) => p.category === c.id).map((p) => h('option', { value: p.id }, app.label(p.name))))),
      );
      update();
    })
    .catch((error: unknown) => {
      problem.hidden = false;
      problem.textContent = faultText(error);
    });
}
