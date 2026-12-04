// The Add graphic window: once the place is clicked, how large the graphic is and, on the pattern table,
// how far it lies from the outline of its piece.

import type { App } from '../app';
import { images, styleOf } from '../artwork';
import { button, field, select, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { t } from '../strings';
import { lengthField } from './inspector';
import { modal } from './palette';

export function addGraphicWindow(app: App, place: { pattern: number; x: number; y: number }, adding: { image?: number; style?: number }, onTable: boolean): void {
  const own = adding.style !== undefined ? styleOf(app, adding.style)?.material.size : images(app).find((i) => i.id === adding.image)?.size;
  const start = own ?? [100, 100];
  const form = { width: start[0], height: start[1], keep: true, from: 'outline' as 'outline' | 'centre', left: null as number | null, up: null as number | null };
  const body = h('div', { class: 'picture-form' });
  const close = () => box.remove();
  const ok = button(t('colorWindow.ok'), () => {
    const gesture = app.gesture();
    const made = app.run<{ graphic: number }>('graphic.add', { ...place, ...adding, width: form.width, height: form.height, gesture });
    if (made && onTable && (form.left !== null || form.up !== null)) {
      app.run('graphic.measure', { graphic: made.graphic, from: form.from, ...(form.left !== null ? { left: form.left } : {}), ...(form.up !== null ? { up: form.up } : {}), gesture });
    }
    app.setUi({ selection: made ? { kind: 'graphic', id: made.graphic } : app.ui.selection, art: { ...app.ui.art, adding: null } });
    close();
  }, { primary: true });
  const box = modal('form-window add-graphic-window', t('addGraphic.title'), () => {
    app.setUi({ art: { ...app.ui.art, adding: null } });
    close();
  }, h('h2', { class: 'window-title' }, t('addGraphic.title')), body, h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('common.cancel'), () => {
    app.setUi({ art: { ...app.ui.art, adding: null } });
    close();
  }), ok));
  const render = () => {
    const ratio = start[1] / start[0];
    setChildren(
      body,
      field(t('texture.width'), lengthField(app, form.width, { min: 0.5, max: 10000 }, (w) => {
        form.width = w;
        if (form.keep) form.height = w * ratio;
        render();
      })),
      field(t('texture.height'), lengthField(app, form.height, { min: 0.5, max: 10000 }, (v) => {
        form.height = v;
        if (form.keep) form.width = v / ratio;
        render();
      })),
      field(t('texture.ratio'), toggle(form.keep, (keep) => {
        form.keep = keep;
        render();
      }, t('texture.ratio'))),
      ...(onTable
        ? [
            h('p', { class: 'muted' }, t('addGraphic.distancesHint')),
            field(t('addGraphic.from'), select([{ value: 'outline', label: t('addGraphic.fromOutline') }, { value: 'centre', label: t('addGraphic.fromCentre') }], form.from, (from) => {
              form.from = from;
              render();
            })),
            field(t('addGraphic.left'), lengthField(app, form.left ?? 0, { min: -10000, max: 10000 }, (v) => (form.left = v))),
            field(t('addGraphic.up'), lengthField(app, form.up ?? 0, { min: -10000, max: 10000 }, (v) => (form.up = v))),
          ]
        : []),
    );
  };
  render();
  document.body.appendChild(box);
  ok.focus();
}
