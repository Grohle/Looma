// Files of parts of the work that keep themselves: the 2D pieces as a native pattern file, and the
// objects of the room with the render properties as one scene file. Commands of session/archive.rs.

import type { App } from '../app';
import { button, field, select } from '../controls';
import { h } from '../dom';
import { safeFileName, toBase64 } from '../host';
import { t } from '../strings';
import { openText, picked, saveText } from './files';
import { modal } from './palette';

/** Opens a native pattern file beside the pieces there are. */
export async function openPatternFile(app: App): Promise<void> {
  const text = await openText(app, ['pacx']);
  if (text === null) return;
  const made = app.run<{ patterns: number[] }>('pattern.open-file', { text });
  const first = made?.patterns[0];
  if (first !== undefined) app.setUi({ selection: { kind: 'pattern', id: first }, also: made!.patterns.slice(1) });
}

/** Saves the picked pieces, or all of them when none is picked, as a pattern file. */
export function savePatternFile(app: App): void {
  const patterns = picked(app);
  void saveText(app, 'pattern.save-file', patterns.length > 0 ? { patterns } : {});
}

/** Writes the scene objects and the render properties, with a thumbnail of the front or one chosen. */
export function saveSceneProps(app: App): void {
  let thumbnail: 'auto' | 'custom' | 'none' = 'auto';
  let image: string | null = null;
  let imageName = '';
  const body = h('div', { class: 'files-body' });
  const close = () => win.remove();
  const picture = h('span', { class: 'muted' }, t('scene.noImage'));
  const render = () => {
    const rows: (Node | null)[] = [
      field(
        t('scene.thumbnail'),
        select(
          (['auto', 'custom', 'none'] as const).map((value) => ({ value, label: t(`scene.thumbnail.${value}`) })),
          thumbnail,
          (value) => {
            thumbnail = value;
            render();
          },
        ),
      ),
      thumbnail === 'custom'
        ? h(
            'div',
            { class: 'row' },
            button(t('scene.chooseImage'), () => void chooseImage(), { icon: 'open' }),
            picture,
          )
        : null,
    ];
    body.replaceChildren(...rows.filter((row): row is Node => row !== null));
  };
  const chooseImage = async () => {
    const file = await app.host.openBinary(['png']);
    if (!file) return;
    image = toBase64(file.bytes);
    imageName = file.name;
    picture.textContent = imageName;
  };
  const save = async () => {
    if (thumbnail === 'custom' && image === null) {
      app.say(t('scene.needImage'), true);
      return;
    }
    try {
      const args: Record<string, unknown> = { thumbnail };
      if (thumbnail === 'custom') args.image = image;
      const made = app.engine.execute<{ text: string; extension: string }>('scene-props.save', args);
      const target = await app.host.save(safeFileName(app.state.garment.name, made.extension), made.text);
      if (target) {
        app.say(t('file.saved', { name: target.name }));
        close();
      }
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const win = modal(
    'form-window',
    t('scene.save'),
    close,
    h('h2', { class: 'window-title' }, t('scene.save')),
    h('p', { class: 'muted' }, t('scene.saveAbout')),
    body,
    h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('common.cancel'), close), button(t('file.save'), () => void save(), { primary: true })),
  );
  render();
  document.body.appendChild(win);
}

/** Loads the objects, the render properties or both from a scene file. */
export async function openSceneProps(app: App): Promise<void> {
  const file = await app.host.openBinary(['zse']);
  if (!file) return;
  const text = new TextDecoder().decode(file.bytes);
  let load: 'open' | 'add' = 'open';
  let object: 'both' | 'scene' | 'render' = 'both';
  const body = h('div', { class: 'files-body' });
  const close = () => win.remove();
  const open = () => {
    if (app.run('scene-props.open', { text, load, object })) close();
  };
  const render = () =>
    body.replaceChildren(
      field(
        t('scene.load'),
        select(
          (['open', 'add'] as const).map((value) => ({ value, label: t(`scene.load.${value}`) })),
          load,
          (value) => {
            load = value;
            render();
          },
        ),
      ),
      field(
        t('scene.objects'),
        select(
          (['both', 'scene', 'render'] as const).map((value) => ({ value, label: t(`scene.objects.${value}`) })),
          object,
          (value) => {
            object = value;
            render();
          },
        ),
      ),
    );
  const win = modal(
    'form-window',
    t('scene.open'),
    close,
    h('h2', { class: 'window-title' }, t('scene.open')),
    h('p', { class: 'muted' }, file.name),
    body,
    h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('common.cancel'), close), button(t('common.ok'), open, { primary: true })),
  );
  render();
  document.body.appendChild(win);
}
