// The script editor (session/scripts.rs, script.rs): scripts kept in groups, with those pinned at the
// top, each open in a tab of its own; what a script prints, and where it went wrong, in the console
// below it. A script runs the engine's commands, so it changes the garment as one undoable step.

import type { App } from '../app';
import { button, iconButton, select } from '../controls';
import { h, icon, setChildren } from '../dom';
import { t } from '../strings';
import { openText, saveText } from './files';
import { modal } from './palette';

interface Kept {
  id: number;
  name: string;
  text: string;
  group: string | null;
  pinned: boolean;
}

const EXAMPLE = '# A row of three pieces\nwidth = 12cm\nfor i in 1 to 3\n  made = pattern.add-rectangle width=width height=width*2 x=i*150 y=0\n  pattern.rename pattern=made.pattern name="Panel " + i\nend\nprint "done"\n';

export function openScripts(app: App): void {
  const tabs: number[] = [];
  let active = 0;
  let naming = '';
  const lines: { text: string; bad: boolean }[] = [];
  const content = h('div', { class: 'scripts' });
  const consoleEl = h('pre', { class: 'script-console', 'aria-live': 'polite' });
  let open = true;
  const close = () => {
    open = false;
    win.remove();
  };
  const say = (text: string, bad = false) => {
    lines.push({ text, bad });
    if (lines.length > 300) lines.splice(0, lines.length - 300);
    setChildren(consoleEl, lines.map((l) => h('span', { class: l.bad ? 'warn' : '' }, `${l.text}\n`)));
    consoleEl.scrollTop = consoleEl.scrollHeight;
  };
  const list = (): { groups: string[]; scripts: Kept[] } => app.engine.execute('script.list');
  let editor: HTMLTextAreaElement | null = null;

  const keep = () => {
    if (editor && active) app.run('script.update', { script: active, text: editor.value }, true);
  };
  const show = (id: number) => {
    keep();
    if (!tabs.includes(id)) tabs.push(id);
    active = id;
    render();
  };
  const made = (args: Record<string, unknown>) => {
    const done = app.run<{ script: number }>('script.add', args);
    if (done) show(done.script);
  };
  const run = () => {
    if (!editor || !active) return;
    keep();
    const k = list().scripts.find((s) => s.id === active);
    say(`▶ ${k?.name ?? ''}`);
    try {
      const done = app.engine.execute<{ printed: string[]; commands: number; changed: boolean }>('script.run', { script: active });
      app.refresh();
      done.printed.forEach((p) => say(p));
      say(t('scripts.ran', { commands: done.commands }));
    } catch (error) {
      say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const check = () => {
    if (!editor) return;
    const found = app.engine.execute<{ ok: boolean; line?: number; message?: string }>('script.check', { text: editor.value });
    if (found.ok) say(t('scripts.fine'));
    else say(t('scripts.problem', { line: found.line ?? 0, message: found.message ?? '' }), true);
  };

  const render = () => {
    if (!open) return;
    const { groups, scripts } = list();
    for (let i = tabs.length - 1; i >= 0; i--) if (!scripts.some((s) => s.id === tabs[i])) tabs.splice(i, 1);
    if (!tabs.includes(active)) active = tabs[0] ?? 0;
    const current = scripts.find((s) => s.id === active);
    const entry = (s: Kept) => h('button', { class: `script-entry${s.id === active ? ' active' : ''}`, type: 'button', 'data-script': s.id, onclick: () => show(s.id) }, s.pinned ? icon('pin', 12) : null, s.name);
    const pinned = scripts.filter((s) => s.pinned);
    const side = h(
      'div',
      { class: 'script-side' },
      h('div', { class: 'row' }, button(t('scripts.new'), () => made({ text: '' }), { primary: true }), button(t('scripts.example'), () => made({ text: EXAMPLE, name: t('scripts.exampleName') })), button(t('scripts.openFile'), async () => {
        const text = await openText(app, ['lscript', 'txt']);
        if (text !== null) made({ text });
      })),
      pinned.length > 0 ? h('div', { class: 'script-group' }, h('div', { class: 'menu-heading' }, t('scripts.pinned')), pinned.map(entry)) : null,
      groups.map((g, k) =>
        h(
          'div',
          { class: 'script-group', 'data-group': g },
          h(
            'div',
            { class: 'row' },
            h('input', { class: 'text-input script-group-name', type: 'text', value: g, 'aria-label': t('scripts.groupName'), onchange: (e: Event) => app.run('script.group', { name: g, rename: (e.target as HTMLInputElement).value }) && render() }),
            iconButton('chevron', t('scripts.groupUp'), () => app.run('script.group', { name: g, to: k }) && render(), { disabled: k === 0, size: 12 }),
            iconButton('plus', t('scripts.newIn'), () => made({ text: '', group: g }), { size: 12 }),
            iconButton('trash', t('scripts.groupRemove'), () => app.run('script.group', { name: g, remove: true }) && render(), { size: 12 }),
          ),
          scripts.filter((s) => s.group === g && !s.pinned).map(entry),
        ),
      ),
      h('div', { class: 'script-group' }, h('div', { class: 'menu-heading' }, t('scripts.noGroup')), scripts.filter((s) => s.group === null && !s.pinned).map(entry)),
      h(
        'div',
        { class: 'row' },
        h('input', { class: 'text-input', type: 'text', placeholder: t('scripts.groupName'), value: naming, oninput: (e: Event) => (naming = (e.target as HTMLInputElement).value) }),
        button(t('scripts.newGroup'), () => {
          if (!naming.trim() || !app.run('script.group', { name: naming })) return;
          // The script in hand goes into the group made for it.
          if (active) app.run('script.update', { script: active, group: naming });
          naming = '';
          render();
        }),
      ),
    );
    editor = current ? h('textarea', { class: 'text-input script-text', rows: 16, 'aria-label': current.name, onchange: keep }, current.text) : null;
    if (editor) {
      const ed = editor;
      ed.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
          e.preventDefault();
          run();
        }
        if (e.key === 'Tab') {
          // Two spaces, as the blocks of a script are written.
          e.preventDefault();
          ed.setRangeText('  ', ed.selectionStart, ed.selectionEnd, 'end');
        }
      });
    }
    const main = h(
      'div',
      { class: 'script-main' },
      h(
        'div',
        { class: 'script-tabs', role: 'tablist' },
        tabs.map((id) => {
          const s = scripts.find((x) => x.id === id);
          return h(
            'span',
            { class: `script-tab${id === active ? ' active' : ''}`, role: 'tab', 'aria-selected': String(id === active) },
            h('button', { type: 'button', class: 'script-tab-name', onclick: () => show(id) }, s?.name ?? ''),
            iconButton('close', t('files.close'), () => {
              keep();
              tabs.splice(tabs.indexOf(id), 1);
              render();
            }, { size: 10 }),
          );
        }),
      ),
      current
        ? h(
            'div',
            { class: 'row' },
            h('input', { class: 'text-input', type: 'text', value: current.name, 'aria-label': t('common.name'), onchange: (e: Event) => app.run('script.update', { script: current.id, name: (e.target as HTMLInputElement).value }) && render() }),
            select([{ value: '', label: t('scripts.noGroup') }, ...groups.map((g) => ({ value: g, label: g }))], current.group ?? '', (group) => {
              keep();
              if (app.run('script.update', { script: current.id, group })) render();
            }),
            button(t(current.pinned ? 'scripts.unpin' : 'scripts.pin'), () => {
              keep();
              if (app.run('script.update', { script: current.id, pinned: !current.pinned })) render();
            }),
            iconButton('trash', t('scripts.delete'), () => {
              if (window.confirm(t('scripts.sure', { name: current.name })) && app.run('script.delete', { script: current.id })) render();
            }, { size: 14 }),
          )
        : h('p', { class: 'muted' }, t('scripts.none')),
      editor,
      current
        ? h(
            'div',
            { class: 'row' },
            button(t('scripts.run'), run, { primary: true }),
            button(t('scripts.check'), check),
            button(t('scripts.saveFile'), () => {
              keep();
              void saveText(app, 'script.save', { script: current.id }, current.name);
            }),
            h('span', { class: 'spacer' }),
            button(t('scripts.clear'), () => {
              lines.length = 0;
              setChildren(consoleEl);
            }),
          )
        : null,
      h('div', { class: 'menu-heading' }, t('scripts.console')),
      consoleEl,
    );
    setChildren(content, side, main);
  };

  const win = modal('form-window scripts-window', t('scripts.title'), () => (keep(), close()), h('h2', { class: 'window-title' }, t('scripts.title')), h('p', { class: 'muted' }, t('scripts.about')), content, h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('files.close'), () => (keep(), close()))));
  document.body.appendChild(win);
  const first = list().scripts[0];
  if (first) show(first.id);
  else render();
}
