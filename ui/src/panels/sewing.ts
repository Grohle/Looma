// The sewing tool's own controls: what the card beside the tools says and sets, the bar over the fitting
// room with what is done to the seams selected there, and the little window that asks for a length.

import type { App } from '../app';
import { button, field, iconButton, numberField, select, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { chosenSeams, toSeams } from '../sewing';
import { t } from '../strings';

/** The ways seams are chosen by what they share. */
export const SEAM_WAYS = ['fold', 'fold-strength', 'tension', 'active', 'fabrics'] as const;

export interface UnevenSeam {
  seam: number;
  lengthA: number;
  lengthB: number;
}

/** The seams whose sides differ by more than was set, while the check is on. */
export function unevenSeams(app: App): UnevenSeam[] {
  const c = app.ui.seamCheck;
  if (!c.on) return [];
  return app.engine.execute<{ seams: UnevenSeam[] }>('seam.check', { ...(c.byLength ? { length: c.length } : {}), ...(c.byRatio ? { ratio: c.ratio / 100 } : {}) }).seams;
}

/** Whether the sewing card shows its options as well as how the tool works: short by default, so
 * that it covers little of the table. */
let more = false;

/** The sewing tool's part of the help card. */
export function sewCard(app: App): HTMLElement {
  const c = app.ui.seamCheck;
  const set = (patch: Partial<typeof c>) => app.setUi({ seamCheck: { ...c, ...patch } });
  const shown = app.state.view.show.table_seams;
  const options = more
    ? [
        [5, 6].map((i) => h('p', null, t(`help.sew${i}` as 'help.sew1'))),
        autoSewButton(app),
        field(t('show.table_seams'), toggle(shown, (table_seams) => app.run('view.show', { table_seams }), t('show.table_seams'))),
        field(t('sewing.pleats'), toggle(app.ui.sewPleats, (sewPleats) => app.setUi({ sewPleats }), t('sewing.pleats')), t('sewing.pleatsHint')),
        field(t('sewing.check'), toggle(c.on, (on) => set({ on }), t('sewing.check')), t('sewing.checkHint')),
        c.on ? h('div', { class: 'row' }, toggle(c.byLength, (byLength) => set({ byLength }), t('sewing.byLength')), h('span', null, t('sewing.byLength')), numberField(c.length, { min: 0.1, max: 500, step: 1, digits: 1, unit: 'mm' }, (length) => set({ length }))) : null,
        c.on ? h('div', { class: 'row' }, toggle(c.byRatio, (byRatio) => set({ byRatio }), t('sewing.byRatio')), h('span', null, t('sewing.byRatio')), numberField(c.ratio, { min: 0.1, max: 100, step: 1, digits: 1, unit: '%' }, (ratio) => set({ ratio }))) : null,
      ]
    : [];
  return h(
    'div',
    { class: 'sew-card' },
    [1, 2, 3, 4].map((i) => h('p', null, t(`help.sew${i}` as 'help.sew1'))),
    ...options,
    // What the check finds is said even while the options are folded away.
    c.on ? h('p', { class: 'muted' }, t('sewing.found', { count: unevenSeams(app).length })) : null,
    h(
      'div',
      { class: 'row' },
      button(t(more ? 'sewing.less' : 'sewing.more'), () => {
        more = !more;
        app.setUi({});
      }),
    ),
  );
}

/** Selects the seams that share something with the one selected. */
export function chooseSeams(app: App, how: string): void {
  const first = chosenSeams(app)[0];
  if (first === undefined) return;
  const found = app.run<{ seams: number[] }>('seam.choose', { seam: first, how })?.seams ?? [];
  app.setUi({ also: found.filter((id) => id !== first) });
}

/** Choosing by what is shared, and hiding: the inspector and the bar over the room have both. */
export function seamActions(app: App): HTMLElement[] {
  const hidden = app.state.view.hiddenSeams;
  const chosen = chosenSeams(app);
  const all = [{ value: '', label: t('sewing.choose') }, ...SEAM_WAYS.map((value) => ({ value: value as string, label: t(`sewing.by.${value}`) }))];
  return [
    h('div', { class: 'row' }, select(all, '', (how) => how !== '' && chooseSeams(app, how))),
    h('div', { class: 'row' }, button(t('sewing.hide'), () => app.run('seam.show', { seams: chosen, shown: false })), button(t('sewing.showAll'), () => app.run('seam.show', { shown: true }), { disabled: hidden.length === 0 })),
  ];
}

/** The bar over the fitting room while seams are selected with the sewing tool. */
export function sewBar(app: App): HTMLElement {
  const bar = h('div', { class: 'ov sew-bar', role: 'toolbar' });
  const render = () => {
    const chosen = chosenSeams(app);
    const s = app.state.garment.seams.find((x) => x.id === chosen[0]);
    const hidden = app.state.view.hiddenSeams.length > 0;
    bar.hidden = app.ui.tool !== 'sew' || (!s && !hidden);
    if (bar.hidden) return;
    setChildren(
      bar,
      s
        ? [
            h('span', { class: 'muted' }, t(chosen.length > 1 ? 'sewing.several' : 'sewing.one', { count: chosen.length })),
            button(t('sewing.reverse'), () => toSeams(app, 'seam.flip')),
            button(t(s.active ? 'sewing.off' : 'sewing.on'), () => toSeams(app, 'seam.update', { active: !s.active })),
            button(t('sewing.merge'), () => app.run('pattern.merge', { seam: s.id }), { title: t('seam.merge') }),
            button(t('sewing.hide'), () => app.run('seam.show', { seams: chosen, shown: false })),
          ]
        : null,
      hidden ? button(t('sewing.showAll'), () => app.run('seam.show', { shown: true })) : null,
      s ? iconButton('trash', t('seam.unpick'), () => toSeams(app, 'seam.delete'), { size: 16 }) : null,
    );
  };
  app.subscribe((change) => change !== 'frame' && render());
  render();
  return bar;
}

/** Sews the free edges that lie together as the pieces are arranged; with pieces selected, only theirs. */
export function autoSewButton(app: App): HTMLElement {
  const s = app.ui.selection;
  const patterns = s?.kind === 'pattern' ? [s.id, ...app.ui.also] : [];
  return h(
    'div',
    { class: 'row sew-auto' },
    button(
      t(patterns.length > 0 ? 'sewing.autoChosen' : 'sewing.auto'),
      () => {
        const made = app.run<{ seams: number[] }>('seam.auto', patterns.length > 0 ? { patterns } : {});
        if (made) app.say(t('sewing.autoMade', { count: made.seams.length }));
      },
      { icon: 'sew', title: t('sewing.autoHint') },
    ),
  );
}

/** Doubles the pieces selected with a linked copy over them or under, sewn all round. */
export function layerButtons(app: App, id: number): HTMLElement[] {
  const patterns = [id, ...app.ui.also];
  const copy = (side: 'over' | 'under') => {
    const made = app.run<{ patterns: number[] }>('pattern.layer-clone', { patterns, side });
    if (made?.patterns[0] !== undefined) app.setUi({ selection: { kind: 'pattern', id: made.patterns[0] }, also: made.patterns.slice(1) });
  };
  return [button(t('layer.over'), () => copy('over'), { title: t('layer.hint') }), button(t('layer.under'), () => copy('under'), { title: t('layer.hint') })];
}

/** Asks for a length at a place of the window while something is being drawn. */
export function askLength(app: App, x: number, y: number, now: number, done: (length: number | null) => void): void {
  let open = true;
  const close = (length: number | null) => {
    if (!open) return;
    open = false;
    box.remove();
    done(length);
  };
  const input = h('input', { type: 'text', inputmode: 'decimal', 'aria-label': t('sewing.length') });
  input.value = now.toFixed(1);
  input.addEventListener('keydown', (e) => {
    e.stopPropagation();
    if (e.key === 'Escape') close(null);
    if (e.key !== 'Enter') return;
    const v = Number(input.value.replace(',', '.'));
    if (Number.isFinite(v) && v > 0) close(v);
    else app.say(t('sewing.length'), true);
  });
  input.addEventListener('blur', () => close(null));
  const box = h('div', { class: 'ask-length' }, h('span', null, t('sewing.length')), input, h('span', { class: 'muted' }, 'mm'));
  box.style.left = `${Math.min(x, window.innerWidth - 190)}px`;
  box.style.top = `${Math.min(y, window.innerHeight - 50)}px`;
  document.body.append(box);
  input.focus();
  input.select();
}
