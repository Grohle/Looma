// Snapshots of the patterns and of the fitting room, plotter output, films of a turn. Commands of
// session/capture.rs; the drawing itself is the engine's.

import type { App } from '../app';
import { button, field, numberField, select, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName } from '../host';
import { t } from '../strings';
import { modal } from './palette';

const bytesOf = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

const PAPERS = ['a4', 'a3', 'a2', 'a1', 'a0', 'letter', 'legal', 'tabloid', 'roll'] as const;
const LINES = ['all', 'cut', 'sew', 'inner', 'sizes'] as const;

/** The 2D snapshot at true size: a PNG page, a PDF on paper or a DXF. */
export function openSnapshot(app: App): void {
  const form = { format: 'png' as 'png' | 'pdf' | 'dxf', paper: 'a4' as (typeof PAPERS)[number], landscape: false, width: 420, height: 594, dpi: 150, transparent: false, lines: 'all' as (typeof LINES)[number], names: true };
  const body = h('div', { class: 'picture-form' });
  const note = h('p', { class: 'muted' });
  let closed = false;
  const close = () => {
    closed = true;
    window_.remove();
  };
  const window_ = modal('form-window', t('capture.snapshot'), close, h('h2', { class: 'window-title' }, t('capture.snapshot')), h('p', { class: 'muted' }, t('capture.snapshotAbout')), body, h('div', { class: 'row row-end window-foot' }, note, h('span', { class: 'spacer' }), button(t('common.cancel'), close), button(t('capture.save'), () => void save(), { primary: true })));
  const set = (patch: Partial<typeof form>) => {
    Object.assign(form, patch);
    render();
  };
  const settingsArgs = () => {
    const args: Record<string, unknown> = { format: form.format, lines: form.lines, names: form.names };
    if (form.format === 'pdf') Object.assign(args, { paper: form.paper, landscape: form.landscape });
    else Object.assign(args, { width: form.width, height: form.height, dpi: form.dpi, transparent: form.transparent });
    return args;
  };
  const saveSettings = async () => {
    try {
      const made = app.engine.execute<{ text: string; extension: string }>('snapshot.settings-save', settingsArgs());
      const target = await app.host.save(safeFileName(`${app.state.garment.name} snapshot`, made.extension), made.text);
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const openSettings = async () => {
    const file = await app.host.openBinary(['pss']);
    if (!file) return;
    try {
      const made = app.engine.execute<{ settings: Partial<typeof form> }>('snapshot.settings-open', { text: new TextDecoder().decode(file.bytes) });
      Object.assign(form, made.settings);
      render();
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const render = () =>
    setChildren(
      body,
      h('div', { class: 'row' }, button(t('capture.settingsSave'), () => void saveSettings(), { icon: 'save' }), button(t('capture.settingsOpen'), () => void openSettings(), { icon: 'open' })),
      field(t('capture.format'), select((['png', 'pdf', 'dxf'] as const).map((value) => ({ value, label: value.toUpperCase() })), form.format, (format) => set({ format }))),
      form.format === 'pdf'
        ? field(t('capture.paper'), select(PAPERS.map((value) => ({ value, label: value.toUpperCase() })), form.paper, (paper) => set({ paper })))
        : form.format === 'png'
          ? field(t('capture.page'), h('span', { class: 'row' }, numberField(form.width, { min: 20, max: 3000, unit: 'mm' }, (width) => set({ width })), numberField(form.height, { min: 20, max: 3000, unit: 'mm' }, (height) => set({ height }))))
          : null,
      form.format === 'pdf' ? field(t('orientation.landscape'), toggle(form.landscape, (landscape) => set({ landscape }), t('orientation.landscape'))) : null,
      form.format === 'png' ? field(t('capture.dpi'), numberField(form.dpi, { min: 30, max: 600, unit: 'ppi' }, (dpi) => set({ dpi }))) : null,
      field(t('capture.lines'), select(LINES.map((value) => ({ value, label: t(`capture.lines.${value}`) })), form.lines, (lines) => set({ lines }))),
      field(t('capture.names'), toggle(form.names, (names) => set({ names }), t('capture.names'))),
      form.format === 'png' ? field(t('capture.transparent'), toggle(form.transparent, (transparent) => set({ transparent }), t('capture.transparent'))) : null,
    );
  const save = async () => {
    try {
      const args: Record<string, unknown> = { format: form.format, lines: form.lines, names: form.names };
      if (form.format === 'pdf') Object.assign(args, { paper: form.paper, landscape: form.landscape });
      if (form.format === 'png') Object.assign(args, { width: form.width, height: form.height, dpi: form.dpi, transparent: form.transparent });
      const made = app.engine.execute<{ data?: string; text?: string; extension: string; fits?: boolean }>('snapshot.patterns', args);
      if (closed) return;
      note.textContent = made.fits === false ? t('capture.doesNotFit') : made.fits === true ? t('capture.fits') : '';
      const content = made.data === undefined ? (made.text ?? '') : bytesOf(made.data);
      const target = await app.host.save(safeFileName(app.state.garment.name, made.extension), content);
      if (target) {
        app.say(made.fits === false ? `${t('file.saved', { name: target.name })} ${t('capture.doesNotFit')}` : t('file.saved', { name: target.name }), made.fits === false);
        close();
      }
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  render();
  document.body.appendChild(window_);
}

/** The patterns in rows on a roll, as HPGL. */
export function openPlotter(app: App): void {
  const form = { width: 1600, margin: 10, lines: 'all' as (typeof LINES)[number], names: true };
  const body = h('div', { class: 'picture-form' });
  const close = () => window_.remove();
  const window_ = modal('form-window', t('capture.plotter'), close, h('h2', { class: 'window-title' }, t('capture.plotter')), h('p', { class: 'muted' }, t('capture.plotAbout')), body, h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('common.cancel'), close), button(t('capture.save'), () => void save(), { primary: true })));
  const set = (patch: Partial<typeof form>) => {
    Object.assign(form, patch);
    render();
  };
  const render = () =>
    setChildren(
      body,
      field(t('capture.roll'), numberField(form.width, { min: 100, max: 3000, unit: 'mm' }, (width) => set({ width }))),
      field(t('capture.margin'), numberField(form.margin, { min: 0, max: 200, unit: 'mm' }, (margin) => set({ margin }))),
      field(t('capture.lines'), select(LINES.map((value) => ({ value, label: t(`capture.lines.${value}`) })), form.lines, (lines) => set({ lines }))),
      field(t('capture.names'), toggle(form.names, (names) => set({ names }), t('capture.names'))),
    );
  const save = async () => {
    try {
      const made = app.engine.execute<{ text: string; extension: string }>('plotter.plot', form);
      const target = await app.host.save(safeFileName(app.state.garment.name, made.extension), made.text);
      if (target) {
        app.say(t('file.saved', { name: target.name }));
        close();
      }
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  render();
  document.body.appendChild(window_);
}

/** Records a turn of the garment, then saves the film. */
export function openTurntable(app: App): void {
  const form = { width: 480, height: 600, fps: 12, seconds: 4, direction: 'counterclockwise' as 'counterclockwise' | 'clockwise', format: 'avi' as 'avi' | 'apng' | 'gif', transparent: false };
  let clip: { data: string; extension: string; frames: number } | null = null;
  const body = h('div', { class: 'picture-form' });
  const note = h('span', { class: 'muted' });
  const saveButton: HTMLButtonElement = button(t('capture.saveClip'), () => void save(), { primary: true, disabled: true });
  const close = () => window_.remove();
  const window_ = modal('form-window', t('capture.turntable'), close, h('h2', { class: 'window-title' }, t('capture.turntable')), h('p', { class: 'muted' }, t('capture.turntableAbout')), body, h('div', { class: 'row row-end window-foot' }, note, h('span', { class: 'spacer' }), button(t('common.cancel'), close), button(t('capture.record'), () => void record(), { primary: true }), saveButton));
  const set = (patch: Partial<typeof form>) => {
    Object.assign(form, patch);
    render();
  };
  const render = () =>
    setChildren(
      body,
      field(t('capture.pixels'), h('span', { class: 'row' }, numberField(form.width, { min: 32, max: 1280, unit: 'px' }, (width) => set({ width })), numberField(form.height, { min: 32, max: 1280, unit: 'px' }, (height) => set({ height })))),
      field(t('capture.fps'), numberField(form.fps, { min: 1, max: 30 }, (fps) => set({ fps }))),
      field(t('capture.seconds'), numberField(form.seconds, { min: 0.2, max: 60, step: 0.2, digits: 1, unit: 's' }, (seconds) => set({ seconds }))),
      field(t('picture.direction'), select((['counterclockwise', 'clockwise'] as const).map((value) => ({ value, label: t(`turns.${value}`) })), form.direction, (direction) => set({ direction }))),
      field(t('capture.format'), select((['avi', 'apng', 'gif'] as const).map((value) => ({ value, label: value.toUpperCase() })), form.format, (format) => set({ format }))),
      field(t('capture.transparent'), toggle(form.transparent, (transparent) => set({ transparent }), t('capture.transparent'))),
    );
  const record = async () => {
    try {
      note.textContent = t('picture.working', { done: 0, total: form.seconds });
      const made = app.engine.execute<{ data: string; extension: string; frames: number; fps: number }>('video.turntable', form);
      clip = made;
      note.textContent = t('capture.recorded', { frames: made.frames, fps: made.fps });
      saveButton.disabled = false;
    } catch (error) {
      note.textContent = '';
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  const save = async () => {
    if (!clip) return;
    try {
      const target = await app.host.save(safeFileName(app.state.garment.name, clip.extension), bytesOf(clip.data));
      if (target) {
        app.say(t('file.saved', { name: target.name }));
        close();
      }
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };
  render();
  document.body.appendChild(window_);
}
