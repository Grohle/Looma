// Around the garment: the sheet that describes it, its history and earlier states, parts of a garment
// saved and put into another, the settings kept between garments (default files, the window, the tool
// bar, user settings), the properties of the table, and what the fitting room shows in its corners.
// Commands of session/files.rs, desk.rs and table.rs.

import type { App, Tool } from '../app';
import { TOOLS } from '../app';
import { button, field, iconButton, numberField, section, select, toggle } from '../controls';
import { CATEGORIES, type Category, loadSettings, TABLE_SHOWN, TABLE_STYLES } from '../desk';
import { h, setChildren } from '../dom';
import { safeFileName } from '../host';
import { t } from '../strings';
import { PANEL, SPLIT } from './frame';
import { modal } from './palette';

/** Reads a file the person picks as text, or null when they do not pick one. */
export async function openText(app: App, extensions: string[]): Promise<string | null> {
  const file = await app.host.openBinary(extensions);
  return file ? new TextDecoder().decode(file.bytes) : null;
}

/** Runs a command that gives a file and saves it under a name of the garment's. */
export async function saveText(app: App, command: string, args: Record<string, unknown> = {}, name?: string): Promise<void> {
  try {
    const made = app.engine.execute<{ text: string; extension: string }>(command, args);
    const target = await app.host.save(safeFileName(name ?? app.state.garment.name, made.extension), made.text);
    if (target) app.say(t('file.saved', { name: target.name }));
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}

/** A window that draws itself again at every change while it is open. */
function liveWindow(app: App, title: string, about: string, body: (close: () => void) => (Node | null)[]): void {
  const content = h('div', { class: 'files-body' });
  let open = true;
  const close = () => {
    open = false;
    win.remove();
  };
  const win = modal('form-window files-window', title, close, h('h2', { class: 'window-title' }, title), h('p', { class: 'muted' }, about), content, h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('card.close'), close)));
  const render = () => {
    if (!open) return;
    // What has the focus keeps it while the window is drawn again.
    const focused = document.activeElement instanceof HTMLElement && content.contains(document.activeElement) ? document.activeElement.dataset.key : undefined;
    setChildren(content, body(close));
    if (focused) (content.querySelector(`[data-key="${focused}"]`) as HTMLElement | null)?.focus();
  };
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  document.body.appendChild(win);
  render();
}

// ---- the sheet that describes the garment ---------------------------------------------------------

export function openSheet(app: App): void {
  let editing = false;
  let adding: Category = 'memo';
  let dragged = -1;
  liveWindow(app, t('sheet.title'), t('sheet.about'), () => {
    const more = app.state.garment.more;
    const rows = more?.rows ?? [];
    const category = (c: Category) => t(`sheet.${c}`);
    return [
      h(
        'div',
        { class: 'row' },
        toggle(editing, (on) => {
          editing = on;
          app.setUi({});
        }, t('sheet.edit')),
        h('span', null, t('sheet.edit')),
        h('span', { class: 'spacer' }),
        button(t('sheet.save'), () => void saveText(app, 'sheet.save')),
        button(t('sheet.open'), async () => {
          const text = await openText(app, ['lset', 'json']);
          if (text !== null) app.run('sheet.open', { text });
        }),
      ),
      h(
        'div',
        { class: 'sheet-rows' },
        rows.length === 0 ? h('p', { class: 'muted' }, t('sheet.empty')) : null,
        rows.map((r, i) =>
          h(
            'div',
            {
              class: 'sheet-row',
              draggable: 'true',
              'data-row': i + 1,
              ondragstart: () => (dragged = i),
              ondragover: (e: DragEvent) => e.preventDefault(),
              ondrop: (e: DragEvent) => {
                e.preventDefault();
                if (dragged >= 0 && dragged !== i) app.run('sheet.move', { row: dragged + 1, to: i + 1 });
                dragged = -1;
              },
            },
            h('span', { class: 'grip', title: t('sheet.drag') }, '⋮⋮'),
            editing
              ? select(
                  CATEGORIES.map((value) => ({ value, label: category(value) })),
                  r.category,
                  (c) => app.run('sheet.update', { row: i + 1, category: c }),
                )
              : h('strong', { class: 'sheet-category' }, category(r.category)),
            editing
              ? h('textarea', {
                  class: 'text-input sheet-text',
                  rows: Math.min(6, Math.max(1, r.text.split('\n').length)),
                  'data-key': `row-${i}`,
                  onchange: (e: Event) => app.run('sheet.update', { row: i + 1, text: (e.target as HTMLTextAreaElement).value }),
                }, r.text)
              : h('span', { class: 'sheet-text' }, r.text || '–'),
            iconButton('chevron', t('sheet.up'), () => app.run('sheet.move', { row: i + 1, to: i }), { disabled: i === 0, size: 14 }),
            iconButton('trash', t('sheet.delete'), () => app.run('sheet.delete', { row: i + 1 }), { size: 14 }),
          ),
        ),
      ),
      h(
        'div',
        { class: 'row' },
        select(
          CATEGORIES.map((value) => ({ value, label: category(value) })),
          adding,
          (c) => (adding = c),
        ),
        button(t('sheet.add'), () => {
          if (app.run('sheet.add', { category: adding })) {
            editing = true;
            app.setUi({});
          }
        }),
      ),
      field(t('sheet.onOpen'), toggle(more?.showSheet ?? false, (on) => app.run('sheet.show', { on }), t('sheet.onOpen'))),
    ];
  });
}

// ---- the history and the states -------------------------------------------------------------------

interface Step {
  steps: number;
  title: { en: string; es: string };
}

export function openHistory(app: App): void {
  let naming = '';
  liveWindow(app, t('history.title'), t('history.about'), () => {
    const list = app.engine.execute<{ steps: Step[]; done: number }>('history.list');
    const states = app.engine.execute<{ states: { state: number; name: string; size: number; picture: string }[] }>('state.list').states;
    return [
      section(
        t('history.steps'),
        h(
          'ol',
          { class: 'history-list' },
          h('li', null, h('button', { class: `history-step${list.done === 0 ? ' current' : ''}`, type: 'button', onclick: () => app.run('history.go', { steps: -list.done }) }, t('history.start'))),
          list.steps.map((s) =>
            h(
              'li',
              null,
              h(
                'button',
                { class: `history-step${s.steps === 0 ? ' current' : ''}${s.steps > 0 ? ' undone' : ''}`, type: 'button', 'data-steps': s.steps, onclick: () => s.steps !== 0 && app.run('history.go', { steps: s.steps }) },
                app.label(s.title),
              ),
            ),
          ),
        ),
      ),
      section(
        t('state.title'),
        h(
          'div',
          { class: 'row' },
          h('input', { class: 'text-input', type: 'text', placeholder: t('state.name'), value: naming, 'data-key': 'state-name', oninput: (e: Event) => (naming = (e.target as HTMLInputElement).value) }),
          button(t('state.add'), () => {
            if (app.run('state.keep', naming.trim() ? { name: naming } : {})) naming = '';
          }, { primary: true }),
        ),
        states.length === 0 ? h('p', { class: 'muted' }, t('state.none')) : null,
        h(
          'div',
          { class: 'state-grid' },
          states.map((s) =>
            h(
              'div',
              { class: 'state-card', 'data-state': s.state },
              s.picture ? h('img', { src: `data:image/png;base64,${s.picture}`, alt: s.name, width: 90, height: 120 }) : h('div', { class: 'state-blank' }),
              h('input', { class: 'text-input', type: 'text', value: s.name, 'data-key': `state-${s.state}`, onchange: (e: Event) => app.run('state.rename', { state: s.state, name: (e.target as HTMLInputElement).value }) }),
              h('div', { class: 'row' }, button(t('state.open'), () => app.run('state.open', { state: s.state })), iconButton('trash', t('state.delete'), () => app.run('state.delete', { state: s.state }), { size: 14 })),
            ),
          ),
        ),
      ),
    ];
  });
}

// ---- parts of garments ----------------------------------------------------------------------------

/** The pieces picked now. */
export function picked(app: App): number[] {
  const s = app.ui.selection;
  return s?.kind === 'pattern' ? [s.id, ...app.ui.also] : s && 'pattern' in s && typeof s.pattern === 'number' ? [s.pattern] : [];
}

export async function saveSelected(app: App, trims: boolean): Promise<void> {
  const patterns = picked(app);
  if (patterns.length === 0) {
    app.say(t('parts.pick'), true);
    return;
  }
  const name = patterns.length === 1 ? (app.state.garment.patterns.find((p) => p.id === patterns[0])?.name ?? app.state.garment.name) : app.state.garment.name;
  await saveText(app, 'garment.part', { patterns, trims, name }, name);
}

/** Puts the pieces of another project beside those there are, as chosen from what it holds. */
export async function addGarment(app: App): Promise<void> {
  const text = await openText(app, ['looma']);
  if (text === null) return;
  let look: { name: string; patterns: { id: number; name: string }[]; sewing: number; pins: number; trims: number; blocks: number; objects: number };
  try {
    look = app.engine.execute('garment.look', { text });
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
    return;
  }
  const chosen = new Set(look.patterns.map((p) => p.id));
  const what = { sewing: true, pins: true, trims: true, blocks: true, objects: true };
  const body = h('div', { class: 'files-body' });
  const close = () => win.remove();
  const add = () => {
    const made = app.run<{ patterns: number[] }>('garment.add', { text, patterns: [...chosen], ...what });
    if (made) {
      close();
      app.setUi({ selection: made.patterns[0] ? { kind: 'pattern', id: made.patterns[0] } : null, also: made.patterns.slice(1) });
    }
  };
  const win = modal('form-window', t('parts.add'), close, h('h2', { class: 'window-title' }, t('parts.add')), h('p', { class: 'muted' }, look.name), body, h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('common.cancel'), close), button(t('parts.addRun'), add, { primary: true })));
  const render = () =>
    setChildren(
      body,
      section(
        t('parts.pieces'),
        ...look.patterns.map((p) =>
          field(
            p.name,
            toggle(chosen.has(p.id), (on) => {
              if (on) chosen.add(p.id);
              else chosen.delete(p.id);
              render();
            }, p.name),
          ),
        ),
      ),
      section(
        t('parts.with'),
        ...(['sewing', 'pins', 'trims', 'blocks', 'objects'] as const).map((k) =>
          field(
            `${t(`parts.${k}`)} (${look[k]})`,
            toggle(what[k], (on) => {
              what[k] = on;
              render();
            }, t(`parts.${k}`)),
          ),
        ),
      ),
    );
  document.body.appendChild(win);
  render();
}

// ---- settings kept between garments -------------------------------------------------------------

const START = ['last', 'both', 'table', 'room', 'nest'] as const;
const BARS = ['open', 'folded', 'designer', 'pattern-maker'] as const;

export function openSettings(app: App): void {
  let keepName = '';
  liveWindow(app, t('desk.title'), t('desk.about'), () => {
    const desk = app.state.desk;
    if (!desk) return [];
    const d = desk.defaults;
    const defaultRow = (what: 'garment' | 'simulation' | 'sheet') =>
      field(
        t(`desk.default.${what}`),
        h(
          'span',
          { class: 'row' },
          h('span', { class: 'muted', 'data-default': what }, d[what] ? t('desk.set') : t('desk.unset')),
          button(t('desk.useThis'), () => app.run('project.default', { what })),
          button(t('desk.clear'), () => app.run('project.default', { what, clear: true }), { disabled: !d[what] }),
        ),
      );
    const bar = desk.bar;
    const groups = bar.groups.map((g) => [...g]);
    const arrange = (next: Tool[][]) => app.run('toolbar.arrange', { groups: JSON.stringify(next.filter((g) => g.length > 0)) });
    const hidden = TOOLS.filter((tool) => !groups.some((g) => g.includes(tool)));
    return [
      section(
        t('desk.user'),
        h(
          'div',
          { class: 'row' },
          button(t('desk.saveAll'), () => void saveText(app, 'desk.save', {}, 'looma-settings')),
          button(t('desk.openAll'), async () => {
            const text = await openText(app, ['lset', 'json']);
            if (text === null) return;
            const done = loadSettings(app, text, ['preferences', 'shortcuts', 'table', 'window', 'presets', 'defaults', 'scripts', 'library']);
            app.refresh();
            app.say(done.length > 0 ? t('desk.opened', { parts: done.join(', ') }) : t('desk.nothing'), done.length === 0);
          }),
        ),
      ),
      section(
        t('desk.defaults'),
        defaultRow('garment'),
        defaultRow('simulation'),
        defaultRow('sheet'),
        field(
          t('desk.default.fabric'),
          select([{ value: '', label: t('desk.unset') }, ...app.materials.map((m) => ({ value: m.key, label: app.label(m.name) }))], d.fabric ?? '', (material) =>
            app.run('project.default', material ? { what: 'fabric', material } : { what: 'fabric', clear: true }),
          ),
        ),
      ),
      section(
        t('desk.window'),
        field(t('desk.start'), select(START.map((value) => ({ value, label: t(`desk.start.${value}`) })), desk.start, (start) => app.run('window.arrange', { start }))),
        h(
          'div',
          { class: 'row' },
          button(t('desk.resetWindow'), () => {
            // The views side by side, the panels as they came and none folded away.
            app.run('window.arrange', { reset: true });
            app.setUi({ layout: 'both', leftWidth: PANEL.left, rightWidth: PANEL.right, split: SPLIT.start, leftHidden: false, rightHidden: false, drawer: null });
          }),
        ),
      ),
      section(
        t('bar.title'),
        field(
          t('bar.preset'),
          select(
            [...BARS.map((value) => ({ value: value as string, label: t(`bar.preset.${value}`) })), ...bar.kept.map((k) => ({ value: k.name, label: k.name })), ...(bar.preset ? [] : [{ value: '', label: t('bar.own') }])],
            bar.preset ?? '',
            (preset) => preset && app.run('toolbar.arrange', { preset }),
          ),
        ),
        h(
          'ol',
          { class: 'bar-groups' },
          groups.map((g, k) =>
            h(
              'li',
              { class: 'bar-group', 'data-group': k },
              g.map((tool, i) =>
                h(
                  'span',
                  { class: 'bar-tool' },
                  h('span', null, t(`tool.${tool}`)),
                  iconButton('chevron', t('bar.earlier'), () => {
                    // Earlier in its group, or to the end of the group before.
                    if (i > 0) [g[i - 1], g[i]] = [g[i]!, g[i - 1]!];
                    else if (k > 0) {
                      groups[k - 1]!.push(tool);
                      g.splice(i, 1);
                    } else return;
                    arrange(groups);
                  }, { disabled: i === 0 && k === 0, size: 12 }),
                  g.length > 1
                    ? iconButton('split', t('bar.split'), () => {
                        g.splice(i, 1);
                        groups.splice(k + 1, 0, [tool]);
                        arrange(groups);
                      }, { size: 12 })
                    : k > 0
                      ? iconButton('pieces', t('bar.join'), () => {
                          groups[k - 1]!.push(tool);
                          g.splice(i, 1);
                          arrange(groups);
                        }, { size: 12 })
                      : null,
                  iconButton('eyeOff', t('bar.hide'), () => app.run('toolbar.arrange', { hide: tool }), { size: 12 }),
                ),
              ),
              g.length > 1 ? button(t('bar.ungroup'), () => app.run('toolbar.arrange', { ungroup: g[0] })) : null,
            ),
          ),
        ),
        hidden.length > 0
          ? h(
              'div',
              { class: 'row' },
              h('span', { class: 'muted' }, t('bar.hidden')),
              hidden.map((tool) => button(t(`tool.${tool}`), () => arrange([...groups, [tool]]))),
            )
          : null,
        h(
          'div',
          { class: 'row' },
          h('input', { class: 'text-input', type: 'text', placeholder: t('bar.name'), value: keepName, 'data-key': 'bar-name', oninput: (e: Event) => (keepName = (e.target as HTMLInputElement).value) }),
          button(t('bar.keep'), () => keepName.trim() && app.run('toolbar.arrange', { keep: keepName })),
          button(t('bar.forget'), () => bar.preset && app.run('toolbar.arrange', { forget: bar.preset }), { disabled: !bar.kept.some((k) => k.name === bar.preset) }),
          button(t('bar.reset'), () => app.run('toolbar.arrange', { preset: 'open' })),
        ),
        h(
          'div',
          { class: 'row' },
          button(t('bar.save'), () => void saveText(app, 'desk.save', { part: 'window' }, 'looma-toolbar')),
          button(t('bar.open'), async () => {
            const text = await openText(app, ['lset', 'json']);
            if (text !== null && app.run('desk.load', { text, part: 'window' })) app.say(t('bar.opened'));
          }),
        ),
      ),
    ];
  });
}

/** The buttons of the tool bar as the person arranged them: a group shows the tool last used in it. */
/** Whether the tool bar is being rearranged by dragging its tools. */
let rearranging = false;

export function toolBar(app: App, button_: (tool: Tool, more: Tool[]) => HTMLElement, gap: () => HTMLElement): HTMLElement[] {
  const groups = app.state.desk?.bar.groups ?? TOOLS.map((tool) => [tool]);
  const section = (tool: Tool) => (['select', 'direct'].includes(tool) ? 0 : ['pen', 'add', 'remove', 'convert', 'bend'].includes(tool) ? 1 : ['rectangle', 'ellipse'].includes(tool) ? 2 : 3);
  const out: HTMLElement[] = [];
  const toggle = iconButton('arrange', t(rearranging ? 'bar.rearranged' : 'bar.rearrange'), () => {
    rearranging = !rearranging;
    app.setUi({});
  }, { pressed: rearranging, size: 20 });
  if (rearranging) {
    // Every tool by itself, in its group: one dropped on another goes before it, in its group.
    let dragged: Tool | null = null;
    groups.forEach((g, k) => {
      const box = h('span', { class: 'tool-group-edit', 'data-group': k });
      for (const tool of g) {
        const b = button_(tool, []);
        b.setAttribute('draggable', 'true');
        b.dataset.tool = tool;
        b.addEventListener('dragstart', (e) => {
          dragged = tool;
          e.dataTransfer?.setData('text/plain', tool);
        });
        b.addEventListener('dragover', (e) => e.preventDefault());
        b.addEventListener('drop', (e) => {
          e.preventDefault();
          const moving = dragged ?? (e.dataTransfer?.getData('text/plain') as Tool | undefined);
          if (!moving || moving === tool) return;
          const next = groups.map((x) => x.filter((y) => y !== moving));
          const into = next.find((x) => x.includes(tool))!;
          into.splice(into.indexOf(tool), 0, moving);
          app.run('toolbar.arrange', { groups: JSON.stringify(next.filter((x) => x.length > 0)) });
        });
        box.append(b);
      }
      out.push(box);
    });
    out.push(toggle);
    return out;
  }
  groups.forEach((g, k) => {
    if (k > 0 && section(g[0]!) !== section(groups[k - 1]![0]!)) out.push(gap());
    const shown = g.includes(app.ui.tool) ? app.ui.tool : g[0]!;
    out.push(button_(shown, g.filter((x) => x !== shown)));
  });
  out.push(gap(), toggle);
  return out;
}

/** The next tool of the group the tool in hand is in, as a key goes round them. */
export function nextInGroup(app: App): Tool | null {
  const g = app.state.desk?.bar.groups.find((x) => x.includes(app.ui.tool));
  if (!g || g.length < 2) return null;
  return g[(g.indexOf(app.ui.tool) + 1) % g.length]!;
}

// ---- the table's properties, in the inspector -----------------------------------------------------

export function tableSection(app: App): HTMLElement {
  const look = app.state.table;
  const set = (args: Record<string, unknown>) => app.run('table.settings', args);
  return section(
    t('look.title'),
    field(t('look.style'), select(TABLE_STYLES.map((value) => ({ value, label: t(`look.style.${value}`) })), look.style, (style) => app.run('table.style', { style }))),
    field(t('look.grid'), numberField(look.grid, { min: 0.5, max: 1000, step: 1, digits: 1, unit: 'mm' }, (grid) => set({ grid }))),
    // Whether the grid follows the zoom only matters while it is drawn.
    look.show.grid ? field(t('look.adapt'), toggle(look.adapt, (adapt) => set({ adapt }), t('look.adapt'))) : null,
    field(t('look.snap'), toggle(look.snap_grid, (snap_grid) => set({ snap_grid }), t('look.snap'))),
    field(t('look.pan'), toggle(look.pan, (pan) => set({ pan }), t('look.pan'))),
    field(t('look.unit'), select([{ value: '', label: t('look.unitGarment') }, ...(['mm', 'cm', 'in'] as const).map((value) => ({ value: value as string, label: value }))], look.ruler_unit ?? '', (u) => set({ ruler_unit: u || app.state.garment.unit }))),
    field(t('look.notches'), select((['actual', 'fixed'] as const).map((value) => ({ value, label: t(`look.notches.${value}`) })), look.notches, (notches) => set({ notches }))),
    field(t('look.font'), numberField(look.font, { min: 6, max: 40, unit: 'px' }, (font) => set({ font }))),
    h('div', { class: 'row' }, button(t('look.origin'), () => set({ origin_x: 0, origin_y: 0 })), button(t('look.reset'), () => set({ reset: true }))),
    h(
      'details',
      { class: 'look-switches' },
      h('summary', null, t('look.show')),
      ...TABLE_SHOWN.map((what) => field(t(`look.show.${what}`), toggle(look.show[what], (on) => app.run('table.show', { [what]: on }), t(`look.show.${what}`)))),
    ),
  );
}

/** Saving and opening the simulation's properties, under them in the inspector. */
export function simulationFiles(app: App): HTMLElement {
  return h(
    'div',
    { class: 'row' },
    button(t('sim.saveSettings'), () => void saveText(app, 'sim.save-settings', {}, `${app.state.garment.name} simulation`)),
    button(t('sim.openSettings'), async () => {
      const text = await openText(app, ['lset', 'json']);
      if (text !== null) app.run('sim.load-settings', { text });
    }),
  );
}

// ---- the corners of the fitting room ------------------------------------------------------------

/** Lines at the thirds of the view, its size in pixels, and how fast it is simulated. */
export function roomMarks(app: App, canvas: HTMLCanvasElement): HTMLElement {
  const thirds = h('div', { class: 'room-thirds', 'aria-hidden': 'true' }, h('span'), h('span'), h('span'), h('span'));
  const size = h('div', { class: 'ov room-size' });
  const speed = h('div', { class: 'ov room-speed' });
  const root = h('div', { class: 'room-corners' }, thirds, size, speed);
  const render = () => {
    const show = app.state.view.show as Record<string, boolean>;
    thirds.hidden = !show.thirds;
    size.hidden = !show.size;
    speed.hidden = !show.speed;
    if (show.size) size.textContent = `${canvas.clientWidth} × ${canvas.clientHeight} px`;
    if (show.speed) {
      const c = app.state.cloth;
      speed.textContent = t('room.speed', { fps: Math.round(app.ui.draping ? app.ui.fps : 0), points: c.points ?? 0, triangles: c.triangles ?? 0 });
    }
  };
  app.subscribe(render);
  new ResizeObserver(render).observe(canvas);
  render();
  return root;
}
