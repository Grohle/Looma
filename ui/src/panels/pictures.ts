// Pictures of the fitting room, drawn by the engine: this view, the sides, the saved views or a
// turn all round, at any size. Several go in one ZIP file.

import { webPage } from './formats';
import type { App } from '../app';
import { button, field, numberField, select, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName } from '../host';
import type { PictureFile } from '../seeing';
import { t } from '../strings';
import { zip } from '../zip';
import { modal } from './palette';

/** Sizes people ask for, portrait: pixels, and pixels per inch for those that are paper. */
const SIZES: { name: string; width: number; height: number; ppi?: number }[] = [
  { name: '900 × 1200', width: 900, height: 1200 },
  { name: '1200 × 1600', width: 1200, height: 1600 },
  { name: '1080 × 1920', width: 1080, height: 1920 },
  { name: '2000 × 2000', width: 2000, height: 2000 },
  { name: 'A5, 300 ppi', width: 1748, height: 2480, ppi: 300 },
  { name: 'A4, 300 ppi', width: 2480, height: 3508, ppi: 300 },
];

const bytesOf = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

export function openPictures(app: App): void {
  const form = { what: 'current' as 'current' | 'sides' | 'views' | 'turntable', width: 1200, height: 1600, ratio: true, ppi: 0, background: 'studio' as 'studio' | 'room' | 'clear', clean: true, strip: false, layout: 'horizontal' as 'horizontal' | 'vertical' | 'box', count: 36, direction: 'counterclockwise' as 'counterclockwise' | 'clockwise' };
  const form = { page: false, what: 'current' as 'current' | 'sides' | 'views' | 'turntable', width: 1200, height: 1600, ratio: true, ppi: 0, background: 'studio' as 'studio' | 'room' | 'clear', clean: true, strip: false, count: 36, direction: 'counterclockwise' as 'counterclockwise' | 'clockwise' };
  const body = h('div', { class: 'picture-form' });
  const progress = h('span', { class: 'muted' });
  const make = h('button', { class: 'btn btn-primary', type: 'button', onclick: () => void go() }, t('picture.make'));
  let closed = false;
  const close = () => {
    closed = true;
    window_.remove();
  };
  const window_ = modal('form-window', t('picture.title'), close, h('h2', { class: 'window-title' }, t('picture.title')), h('p', { class: 'muted' }, t('picture.about')), body, h('div', { class: 'row row-end window-foot' }, progress, h('span', { class: 'spacer' }), button(t('picture.reset'), () => { Object.assign(form, app.engine.execute<typeof form>('picture.defaults')); render(); }), button(t('common.cancel'), close), make));

  const set = (patch: Partial<typeof form>) => {
    Object.assign(form, patch);
    render();
  };
  const render = () => {
    const at = SIZES.findIndex((s) => Math.min(s.width, s.height) === Math.min(form.width, form.height) && Math.max(s.width, s.height) === Math.max(form.width, form.height));
    const wide = form.width > form.height;
    const size = (key: 'width' | 'height') => (v: number) => {
      const other = key === 'width' ? 'height' : 'width';
      const kept = Math.round(Math.min(8192, Math.max(16, (form[other] * v) / form[key])));
      set({ [key]: v, ...(form.ratio ? { [other]: kept } : {}) });
    };
    setChildren(
      body,
      field(t('picture.what'), select((['current', 'sides', 'views', 'turntable'] as const).map((value) => ({ value, label: t(`what.${value}`) })), form.what, (what) => set({ what }))),
      field(
        t('picture.preset'),
        select([...SIZES.map((s, i) => ({ value: i, label: s.name })), { value: -1, label: t('picture.custom') }], at, (i) => {
          const s = SIZES[i];
          if (s) set({ width: wide ? s.height : s.width, height: wide ? s.width : s.height, ppi: s.ppi ?? form.ppi });
        }),
      ),
      field(t('picture.orientation'), select((['portrait', 'landscape'] as const).map((value) => ({ value, label: t(`orientation.${value}`) })), wide ? 'landscape' : 'portrait', (o) => {
        if ((o === 'landscape') !== wide) set({ width: form.height, height: form.width });
      })),
      field(t('picture.width'), numberField(form.width, { min: 16, max: 8192, unit: 'px' }, size('width'))),
      field(t('picture.height'), numberField(form.height, { min: 16, max: 8192, unit: 'px' }, size('height'))),
      field(t('picture.ratio'), toggle(form.ratio, (ratio) => set({ ratio }), t('picture.ratio'))),
      field(t('picture.ppi'), numberField(form.ppi, { min: 0, max: 2400 }, (ppi) => set({ ppi }))),
      field(t('picture.background'), select((['studio', 'room', 'clear'] as const).map((value) => ({ value, label: t(`background.${value}`) })), form.background, (background) => set({ background }))),
      field(t('picture.clean'), toggle(form.clean, (clean) => set({ clean }), t('picture.clean'))),
      field(t('formats.page'), toggle(form.page, (page) => set({ page }), t('formats.page'))),
      form.what === 'sides' || form.what === 'views' ? field(t('picture.strip'), toggle(form.strip, (strip) => set({ strip }), t('picture.strip'))) : null,
      (form.what === 'sides' || form.what === 'views') && form.strip ? field(t('picture.layout'), select((['horizontal', 'vertical', 'box'] as const).map((value) => ({ value, label: t(`sheet.${value}`) })), form.layout, (layout) => set({ layout }))) : null,
      form.what === 'turntable' ? field(t('picture.count'), numberField(form.count, { min: 2, max: 360 }, (count) => set({ count }))) : null,
      form.what === 'turntable' ? field(t('picture.direction'), select((['counterclockwise', 'clockwise'] as const).map((value) => ({ value, label: t(`turns.${value}`) })), form.direction, (direction) => set({ direction }))) : null,
      form.what === 'views' && app.state.view.views.length === 0 ? h('p', { class: 'warn' }, t('picture.noViews')) : null,
    );
  };

  const go = async () => {
    make.disabled = true;
    const paper = getComputedStyle(document.documentElement).getPropertyValue('--viewport-bg').trim();
    const room = app.state.view.background ?? { top: paper, bottom: paper };
    const shot = {
      width: form.width,
      height: form.height,
      clean: form.clean,
      ...(form.ppi >= 10 ? { ppi: form.ppi } : {}),
      ...(form.background === 'clear' ? { transparent: true } : form.background === 'room' ? room : { top: '#ededed', bottom: '#cccccc' }),
    };
    /** Lets the window say how far it is before the engine is busy again. */
    const breathe = (done: number, total: number) => {
      progress.textContent = t('picture.working', { done, total });
      return new Promise((r) => setTimeout(r, 20));
    };
    const files: PictureFile[] = [];
    const ask = (command: string, args: Record<string, unknown>) => files.push(...app.engine.execute<{ files: PictureFile[] }>(command, { ...shot, ...args }).files);
    try {
      if (form.what === 'turntable') {
        for (let frame = 1; frame <= form.count && !closed; frame++) {
          await breathe(frame, form.count);
          ask('picture.turntable', { count: form.count, direction: form.direction, frame });
        }
      } else {
        await breathe(1, 1);
        if (form.what === 'current') ask('picture.render', {});
        else if (form.what === 'sides') ask('picture.views', { sides: true, strip: form.strip, layout: form.layout });
        else if (app.state.view.views.length > 0) ask('picture.views', { strip: form.strip, layout: form.layout });
        else throw new Error(t('picture.noViews'));
      }
      if (closed) return;
      const name = app.state.garment.name;
      const all = files.map((f) => ({ name: f.name, bytes: bytesOf(f.data) }));
      // A page beside them to look at them in a browser (formats.ts).
      if (form.page) all.push({ name: 'index.html', bytes: webPage(name, all.map((f) => f.name), form.what === 'turntable') });
      const target = all.length === 1 ? await app.host.save(safeFileName(name, 'png'), all[0]!.bytes) : await app.host.save(safeFileName(name, 'zip'), zip(all));
      if (target) {
        app.say(t('file.saved', { name: target.name }));
        close();
      }
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    } finally {
      make.disabled = false;
      progress.textContent = '';
    }
  };
  render();
  document.body.appendChild(window_);
  make.focus();
}
