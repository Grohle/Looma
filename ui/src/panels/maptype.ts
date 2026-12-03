// A picture dropped on a piece, in either view, or on a fabric of the list asks what kind of map it is
// before it goes on the fabric. Several pictures at once find their places by their names.

import type { App } from '../app';
import { addPicture, dressFabric, images, type PictureFile, readFiles } from '../artwork';
import { button } from '../controls';
import { h } from '../dom';
import { type Slot, SLOTS } from '../engine';
import { t } from '../strings';
import { modal } from './palette';

const isPicture = (name: string) => /\.(png|jpe?g)$/i.test(name);

/** Asks what one picture is for on a fabric's side being edited, and puts it there on OK. */
export function askMapType(app: App, fabric: number, file: PictureFile): void {
  const gesture = app.gesture();
  const before = new Set(images(app).map((i) => i.id));
  const added = addPicture(app, file, gesture);
  if (!added) return;
  const f = app.state.garment.fabrics.find((x) => x.id === fabric);
  const slots = SLOTS.filter((s) => s !== 'wash' || f?.material?.kind === 'denim');
  let chosen: Slot = added.slot && slots.includes(added.slot) ? added.slot : 'color';
  let done = false;
  const close = () => {
    box.remove();
    // A picture that was not given to anything does not stay in the project.
    if (!done && !before.has(added.image)) app.run('image.delete', { image: added.image, gesture }, true);
  };
  const choices = h(
    'div',
    { class: 'map-types', role: 'radiogroup', 'aria-label': t('mapType.title') },
    slots.map((slot) =>
      h(
        'label',
        { class: 'map-type' },
        h('input', { type: 'radio', name: 'map-type', value: slot, checked: slot === chosen, onchange: () => (chosen = slot) }),
        h('span', null, t(`map.${slot}`)),
        h('span', { class: 'muted' }, t(`mapHint.${slot}`)),
      ),
    ),
  );
  const ok = button(t('colorWindow.ok'), () => {
    done = !!app.run('fabric.set-map', { fabric, side: app.ui.art.side, slot: chosen, image: added.image, gesture });
    close();
  }, { primary: true });
  const box = modal(
    'form-window map-type-window',
    t('mapType.title'),
    close,
    h('h2', { class: 'window-title' }, t('mapType.title')),
    h('p', { class: 'muted' }, t('mapType.about', { name: file.name, fabric: f?.name ?? '' })),
    h('div', { class: 'picture-form' }, choices),
    h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('common.cancel'), close), ok),
  );
  document.body.appendChild(box);
  ok.focus();
}

/** Pictures dropped: one asks what it is, several go by their names. */
export function dropPictures(app: App, fabric: number, files: PictureFile[]): boolean {
  const pictures = files.filter((f) => isPicture(f.name));
  if (pictures.length === 1) askMapType(app, fabric, pictures[0]!);
  else if (pictures.length > 1) dressFabric(app, fabric, pictures);
  return pictures.length > 0;
}

/** Lets pictures be dropped on a view, on the fabric of the piece under the pointer. */
export function takesMaps(app: App, el: HTMLElement, fabricAt: (clientX: number, clientY: number) => number | null): void {
  el.addEventListener('dragover', (e) => {
    if (!e.dataTransfer?.types.includes('Files')) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = fabricAt(e.clientX, e.clientY) === null ? 'none' : 'copy';
  });
  el.addEventListener('drop', (e) => {
    if (!e.dataTransfer?.files.length) return;
    e.preventDefault();
    const fabric = fabricAt(e.clientX, e.clientY);
    if (fabric === null) {
      app.say(t('mapType.nothing'), true);
      return;
    }
    void readFiles(e.dataTransfer.files).then((files) => {
      if (!dropPictures(app, fabric, files)) app.say(t('mapType.notPicture'), true);
    });
  });
}
