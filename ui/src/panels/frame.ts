// The parts of the window a person arranges: how wide each side panel is, where the two views
// meet, and which panels are folded away into a rail. The measures are the interface's settings
// and are kept between visits.

import type { App } from '../app';
import { iconButton } from '../controls';
import { h, type IconName } from '../dom';
import { t } from '../strings';

export const PANEL = { min: 220, max: 480, left: 280, right: 320 } as const;
export const SPLIT = { min: 0.2, max: 0.8, start: 0.5 } as const;

export const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));

/** Drags a bar. `move` gets the pointer's position and how far it went since the drag began. */
function draggable(el: HTMLElement, begin: () => (delta: number, x: number) => void, end: () => void): void {
  el.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    el.setPointerCapture(e.pointerId);
    el.classList.add('is-dragging');
    const start = e.clientX;
    const go = begin();
    const move = (ev: PointerEvent) => go(ev.clientX - start, ev.clientX);
    const up = () => {
      el.classList.remove('is-dragging');
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
      end();
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
  });
}

/** The edge of a side panel: drag it to resize, double click for the usual width, arrows with the keyboard. */
export function resizer(app: App, side: 'left' | 'right'): HTMLElement {
  const key = side === 'left' ? 'leftWidth' : 'rightWidth';
  const el = h('div', { class: 'resizer', role: 'separator', tabindex: 0, 'aria-orientation': 'vertical', 'aria-label': t('frame.resize'), title: t('frame.resize') });
  const set = (width: number) => app.setUi({ [key]: Math.round(clamp(width, PANEL.min, PANEL.max)) });
  draggable(
    el,
    () => {
      const start = app.ui[key];
      return (delta) => set(start + (side === 'left' ? delta : -delta));
    },
    () => undefined,
  );
  el.addEventListener('dblclick', () => set(PANEL[side]));
  el.addEventListener('keydown', (e) => {
    const step = e.key === 'ArrowLeft' ? -16 : e.key === 'ArrowRight' ? 16 : 0;
    if (step === 0) return;
    e.preventDefault();
    set(app.ui[key] + (side === 'left' ? step : -step));
  });
  return el;
}

/** The line between the pattern table and the fitting room. */
export function viewSplitter(app: App, views: () => HTMLElement): HTMLElement {
  const el = h('div', { class: 'view-splitter', role: 'separator', tabindex: 0, 'aria-orientation': 'vertical', 'aria-label': t('frame.split'), title: t('frame.split') });
  const set = (share: number) => app.setUi({ split: clamp(share, SPLIT.min, SPLIT.max) });
  draggable(
    el,
    () => {
      const box = views().getBoundingClientRect();
      return (_, x) => set((x - box.left) / Math.max(box.width, 1));
    },
    () => undefined,
  );
  el.addEventListener('dblclick', () => set(SPLIT.start));
  el.addEventListener('keydown', (e) => {
    const step = e.key === 'ArrowLeft' ? -0.04 : e.key === 'ArrowRight' ? 0.04 : 0;
    if (step === 0) return;
    e.preventDefault();
    set(app.ui.split + step);
  });
  return el;
}

/** Folds a panel away, or brings it back. In a narrow window the panel is a drawer over the views instead. */
export function togglePanel(app: App, side: 'left' | 'right'): void {
  if (isNarrow()) app.setUi({ drawer: app.ui.drawer === side ? null : side });
  else if (side === 'left') app.setUi({ leftHidden: !app.ui.leftHidden });
  else app.setUi({ rightHidden: !app.ui.rightHidden });
}

/** Both panels at once, as Tab does in Repackshot. */
export function togglePanels(app: App): void {
  if (isNarrow()) {
    app.setUi({ drawer: null });
    return;
  }
  const hide = !(app.ui.leftHidden && app.ui.rightHidden);
  app.setUi({ leftHidden: hide, rightHidden: hide });
}

/** The window is too narrow for panels beside the views (the same width as in layout.css). */
export function isNarrow(): boolean {
  return window.matchMedia('(max-width: 1099px)').matches;
}

/** What stays of a folded panel: a narrow strip that brings it back, at what was asked for. */
export function rail(app: App, side: 'left' | 'right', items: () => { icon: IconName; label: string; run: () => void }[]): HTMLElement {
  const root = h('div', { class: 'rail' });
  const render = () => {
    const open = () => togglePanel(app, side);
    root.replaceChildren(
      iconButton(side === 'left' ? 'panelLeft' : 'panelRight', t(side === 'left' ? 'frame.showLeft' : 'frame.showRight'), open, { kbd: 'Tab' }),
      ...items().map((item) =>
        iconButton(item.icon, item.label, () => {
          item.run();
          open();
        }),
      ),
    );
  };
  app.subscribe((change) => {
    if (change === 'ui') render();
  });
  render();
  return root;
}

/** Puts the measures where the styles read them. */
export function applyFrame(app: App, shell: HTMLElement): void {
  const { ui } = app;
  shell.style.setProperty('--left-w', `${ui.leftWidth}px`);
  shell.style.setProperty('--right-w', `${ui.rightWidth}px`);
  shell.style.setProperty('--table-share', `${ui.split}fr`);
  shell.style.setProperty('--room-share', `${1 - ui.split}fr`);
  shell.toggleAttribute('data-left-hidden', ui.leftHidden);
  shell.toggleAttribute('data-right-hidden', ui.rightHidden);
}
