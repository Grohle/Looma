// The fabric library: a window beside the views with the fabrics that come with Looma and the fabric files
// the designer keeps in it. A double click, or a drag onto the list of fabrics, brings one into the
// garment; resting the pointer on one shows what it is. The designer's own are kept by the browser.

import type { App } from '../app';
import { button, iconButton } from '../controls';
import { h, setChildren } from '../dom';
import { t } from '../strings';

/** A fabric file kept in the library. */
interface Kept {
  id: number;
  name: string;
  text: string;
}

/** What a fabric file says of its first fabric (`fabric.read-file`). */
interface Read {
  name: string;
  color: string;
  weight: number;
  thickness: number;
  item?: string;
  classification?: string;
  supplier?: string;
  owner?: string;
}

type Source = 'ready' | 'mine';
const view = { source: 'ready' as Source, search: '', icons: false };
let open: HTMLElement | null = null;

// ---- what the browser keeps -----------------------------------------------------------------------------

let db: Promise<IDBDatabase> | null = null;
function store(mode: IDBTransactionMode): Promise<IDBObjectStore> {
  db ??= new Promise((resolve, reject) => {
    const req = indexedDB.open('looma-library', 1);
    req.onupgradeneeded = () => req.result.createObjectStore('fabrics', { keyPath: 'id' });
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('IndexedDB does not open'));
  });
  return db.then((d) => d.transaction('fabrics', mode).objectStore('fabrics'));
}
function done<T>(req: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('the library did not answer'));
  });
}
async function keptFabrics(): Promise<Kept[]> {
  try {
    return ((await done((await store('readonly')).getAll())) as Kept[]).sort((a, b) => a.name.localeCompare(b.name));
  } catch {
    return [];
  }
}

// ---- into the garment ----------------------------------------------------------------------------------

/** What is dragged from the library onto the list of fabrics. */
export const LIBRARY_DRAG = 'looma/library';

/** Brings a library fabric into the garment, into a folder if one is given; says so. */
export async function addFromLibrary(app: App, what: string, folder?: number): Promise<void> {
  const [source, key] = what.split(':') as [Source, string];
  const gesture = app.gesture();
  let made: number | undefined;
  let name = '';
  if (source === 'ready') {
    const m = app.materials.find((x) => x.key === key);
    if (!m) return;
    name = app.label(m.name);
    made = app.run<{ fabric: number }>('fabric.add', { gesture })?.fabric;
    if (made === undefined) return;
    app.run('fabric.apply-preset', { fabric: made, preset: key, look: true, gesture });
    app.run('fabric.update', { fabric: made, name, gesture });
  } else {
    const kept = (await keptFabrics()).find((k) => String(k.id) === key);
    if (!kept) return;
    name = kept.name;
    made = app.run<{ fabrics: number[] }>('fabric.load', { text: kept.text, gesture })?.fabrics[0];
  }
  if (made === undefined) return;
  if (folder) app.run('fabric.set-folder', { fabric: made, folder, gesture });
  app.setUi({ tab: 'fabrics', selection: { kind: 'fabric', id: made } });
  app.say(t('library.added', { name }));
}

/** Lets library fabrics be dropped on an element of the list of fabrics. */
export function takesLibrary(app: App, el: HTMLElement, folder?: number): HTMLElement {
  el.addEventListener('dragover', (e) => {
    if (e.dataTransfer?.types.includes(LIBRARY_DRAG)) {
      e.preventDefault();
      el.classList.add('is-over');
    }
  });
  el.addEventListener('dragleave', () => el.classList.remove('is-over'));
  el.addEventListener('drop', (e) => {
    const what = e.dataTransfer?.getData(LIBRARY_DRAG);
    el.classList.remove('is-over');
    if (!what) return;
    e.preventDefault();
    e.stopPropagation();
    void addFromLibrary(app, what, folder);
  });
  return el;
}

// ---- the window -----------------------------------------------------------------------------------------

export function openLibrary(app: App): void {
  if (open) {
    open.querySelector<HTMLInputElement>('input')?.focus();
    return;
  }
  const body = h('div', { class: 'library-items', role: 'listbox', 'aria-label': t('library.title') });
  const preview = h('aside', { class: 'library-preview', hidden: true, role: 'tooltip' });
  const head = h('div', { class: 'library-tools' });
  const close = () => {
    win.remove();
    open = null;
  };
  const win = h(
    'section',
    { class: 'window library-window', role: 'dialog', 'aria-label': t('library.title'), onkeydown: (e: KeyboardEvent) => e.key === 'Escape' && close() },
    h('div', { class: 'window-head row' }, h('h2', { class: 'window-title' }, t('library.title')), h('span', { class: 'spacer' }), iconButton('close', t('library.close'), close)),
    head,
    body,
    preview,
  );
  open = win;
  let timer = 0;

  const show = (el: HTMLElement, lines: [string, string][]) => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      const r = el.getBoundingClientRect();
      const w = win.getBoundingClientRect();
      setChildren(preview, h('dl', null, lines.flatMap(([k, v]) => [h('dt', null, k), h('dd', null, v)])));
      preview.hidden = false;
      // Beside the window where there is room for it, at its foot where there is not.
      const under = w.left < 240;
      preview.classList.toggle('is-under', under);
      preview.style.top = under ? '' : `${Math.max(0, r.top - w.top)}px`;
    }, 500);
  };
  const hide = () => {
    window.clearTimeout(timer);
    preview.hidden = true;
  };
  const item = (what: string, name: string, color: string, aux: string, lines: () => [string, string][], extra: Node | null = null) => {
    const el = h(
      'div',
      { class: `library-item${view.icons ? ' is-icon' : ''}`, role: 'option', tabindex: 0, draggable: 'true', title: t('library.hint'), 'data-what': what, onkeydown: (e: KeyboardEvent) => e.key === 'Enter' && void addFromLibrary(app, what) },
      h('span', { class: 'swatch library-swatch', style: `background:${color}` }),
      h('span', { class: 'row-name' }, name),
      view.icons ? null : h('span', { class: 'row-aux' }, aux),
      extra,
    );
    el.addEventListener('dblclick', () => void addFromLibrary(app, what));
    el.addEventListener('dragstart', (e) => {
      e.dataTransfer?.setData(LIBRARY_DRAG, what);
      hide();
    });
    el.addEventListener('mouseenter', () => show(el, lines()));
    el.addEventListener('mouseleave', hide);
    return el;
  };

  const render = async () => {
    const query = view.search.trim().toLowerCase();
    const matches = (...words: string[]) => words.join(' ').toLowerCase().includes(query);
    const search = h('input', {
      class: 'text-input',
      type: 'search',
      value: view.search,
      placeholder: t('library.search'),
      'aria-label': t('library.search'),
      onchange: () => {
        view.search = search.value;
        void render();
      },
    });
    const tab = (source: Source) => h('button', { class: 'tab', type: 'button', role: 'tab', 'aria-selected': String(view.source === source), onclick: () => {
      view.source = source;
      void render();
    } }, t(`library.${source}`));
    setChildren(
      head,
      h('div', { class: 'tabs', role: 'tablist' }, tab('ready'), tab('mine')),
      h('div', { class: 'row' }, search, button(view.icons ? t('library.asList') : t('library.asIcons'), () => {
        view.icons = !view.icons;
        void render();
      })),
      view.source === 'mine'
        ? h(
            'div',
            { class: 'row' },
            button(t('library.addFiles'), () => void addFiles(), { icon: 'open' }),
            app.ui.selection?.kind === 'fabric' ? button(t('library.keepSelected'), () => void keepSelected(), { icon: 'plus' }) : null,
          )
        : null,
    );
    if (view.source === 'ready') {
      const list = app.materials.filter((m) => matches(app.label(m.name), m.group, m.key));
      setChildren(
        body,
        list.map((m) =>
          item(`ready:${m.key}`, app.label(m.name), m.color, `${Math.round(m.weight)} g/m²`, () => [
            [t('common.name'), app.label(m.name)],
            [t('library.group'), t(`library.group.${m.group}` as 'library.group.textile')],
            [t('fabric.weight'), `${Math.round(m.weight)} g/m²`],
            [t('library.origin'), m.origin === 'repackshot' ? 'Repackshot' : 'Looma'],
          ]),
        ),
        list.length === 0 ? h('p', { class: 'muted' }, t('library.none')) : null,
      );
      return;
    }
    const mine = await keptFabrics();
    const read = (k: Kept): Read | null => {
      try {
        return app.engine.execute<{ fabrics: Read[] }>('fabric.read-file', { text: k.text }).fabrics[0] ?? null;
      } catch {
        return null;
      }
    };
    const shown = mine.map((k) => ({ k, f: read(k) })).filter(({ k, f }) => matches(k.name, f?.item ?? '', f?.classification ?? '', f?.supplier ?? '', f?.owner ?? ''));
    setChildren(
      body,
      shown.map(({ k, f }) =>
        item(
          `mine:${k.id}`,
          k.name,
          f?.color ?? '#cccccc',
          f ? `${Math.round(f.weight)} g/m²` : '',
          () => [
            [t('common.name'), f?.name ?? k.name],
            [t('info.item'), f?.item || '–'],
            [t('info.classification'), f?.classification || '–'],
            [t('info.supplier'), f?.supplier || '–'],
            [t('info.owner'), f?.owner || '–'],
            [t('fabric.weight'), f ? `${Math.round(f.weight)} g/m²` : '–'],
            [t('fabric.thickness'), f ? `${f.thickness} mm` : '–'],
          ],
          iconButton('trash', t('library.remove'), () => void remove(k.id), { size: 14 }),
        ),
      ),
      shown.length === 0 ? h('p', { class: 'muted' }, mine.length === 0 ? t('library.empty') : t('library.none')) : null,
    );
  };
  const keep = async (name: string, text: string) => {
    try {
      const first = app.engine.execute<{ fabrics: Read[] }>('fabric.read-file', { text }).fabrics[0];
      if (!first) throw new Error(t('library.noFabric'));
      await done((await store('readwrite')).put({ id: Date.now() + Math.random(), name: first.name || name, text }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const addFiles = async () => {
    const file = await app.host.openBinary(['looma']);
    if (!file) return;
    await keep(file.name, new TextDecoder().decode(file.bytes));
    await render();
  };
  const keepSelected = async () => {
    const s = app.ui.selection;
    if (s?.kind !== 'fabric') return;
    await keep('', app.engine.execute<{ text: string }>('fabric.file', { fabric: s.id }).text);
    app.say(t('library.kept'));
    await render();
  };
  const remove = async (id: number) => {
    try {
      await done((await store('readwrite')).delete(id));
    } catch {
      // Nothing was kept.
    }
    hide();
    await render();
  };
  document.body.appendChild(win);
  void render().then(() => win.querySelector<HTMLInputElement>('input[type=search]')?.focus());
}
