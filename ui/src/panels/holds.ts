// Pins and tacks in the inspector, and the bar over the fitting room while the tack tool is in hand.

import type { App } from '../app';
import { button, field, numberField, section, segmented, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { tacksOf } from '../holds';
import { t } from '../strings';
import { patternName } from './inspector';

/** How a piece takes part in the simulation: strengthened, or left out (with its seams) and brought back. */
export function simulationFields(app: App, id: number): HTMLElement[] {
  const sim = app.state.garment.simulation;
  const patterns = [id];
  const strong = sim.strengthened.includes(id);
  const out = sim.heldOut.includes(id);
  return [
    field(t('sim.strengthen'), toggle(strong, (on) => app.run('sim.strengthen', { patterns, on }), t('sim.strengthen')), t('sim.strengthenHint')),
    field(
      t('sim.leftOut'),
      out
        ? button(t('sim.bringIn'), () => app.run('sim.bring-in', { patterns }))
        : h('div', { class: 'row' }, button(t('sim.leaveOut'), () => app.run('sim.leave-out', { patterns })), button(t('sim.leaveOutSewn'), () => app.run('sim.leave-out', { patterns, seams: true }))),
      t('sim.leftOutHint'),
    ),
  ];
}

/** The inspector for the pins picked. */
export function pinInspector(app: App, id: number): [HTMLElement[], string] | null {
  const g = app.state.garment;
  const pin = g.pins.find((p) => p.id === id);
  if (!pin) return null;
  const chosen = [id, ...app.ui.also].filter((x) => g.pins.some((p) => p.id === x));
  const several = chosen.length > 1;
  const sameRow = () => app.setUi({ selection: { kind: 'pin', id }, also: g.pins.filter((p) => p.pattern === pin.pattern && p.id !== id).map((p) => p.id) });
  const remove = () => {
    for (const x of chosen) app.run('pin.delete', { pin: x });
  };
  return [
    [
      section(
        several ? t('pins.several', { count: chosen.length }) : t('pins.one'),
        h('p', { class: 'muted' }, t('pins.on', { piece: patternName(app, pin.pattern) })),
        h('div', { class: 'row' }, button(t('pins.samePiece'), sameRow), button(t('pins.mirror'), () => {
            const made = app.run<{ pins: number[] }>('pin.mirror', { pins: chosen });
            if (made?.pins[0] !== undefined) app.setUi({ selection: { kind: 'pin', id: made.pins[0] }, also: made.pins.slice(1) });
          }, { title: t('pins.mirrorHint') })),
        h('div', { class: 'row' }, button(t(several ? 'pins.removeAll' : 'pins.remove'), remove, { icon: 'trash' })),
      ),
    ],
    t(several ? 'pins.several' : 'pins.one', { count: chosen.length }),
  ];
}

/** The inspector for a tack. */
export function tackInspector(app: App, id: number): [HTMLElement[], string] | null {
  const tack = tacksOf(app).find((x) => x.id === id);
  if (!tack) return null;
  const other = tack.toPattern !== undefined ? patternName(app, tack.toPattern) : t('tack.mannequin');
  const copy = (mirror: boolean) => app.setUi({ tackClip: { tack: id, mirror }, roomTool: 'tack', tackMode: 'point' });
  return [
    [
      section(
        t(tack.line ? 'tack.line' : 'tack.point'),
        h('p', { class: 'sentence' }, `${patternName(app, tack.pattern)} → ${other}`),
        field(t('tack.thread'), numberField(tack.thread, { min: 0, max: 1000, step: 1, digits: 1, unit: 'mm' }, (thread) => app.run('tack.update', { tack: id, thread })), t('tack.threadHint')),
        tack.line ? h('div', { class: 'row' }, button(t('tack.reverse'), () => app.run('tack.reverse', { tack: id }))) : null,
        tack.line
          ? null
          : h('div', { class: 'row' }, button(t('tack.copy'), () => copy(false), { title: t('tack.copyHint') }), button(t('tack.mirrorPaste'), () => copy(true), { title: t('tack.copyHint') }), button(t('tack.symmetric'), () => {
              const made = app.run<{ tack: number }>('tack.mirror', { tack: id });
              if (made) app.setUi({ selection: { kind: 'tack', id: made.tack } });
            })),
        h('div', { class: 'row' }, button(t('tack.remove'), () => app.run('tack.delete', { tack: id }), { icon: 'trash' })),
      ),
    ],
    t(tack.line ? 'tack.line' : 'tack.point'),
  ];
}

/** The bar over the room while pins or tacks are in hand: which of them, and pasting. */
export function tackBar(app: App): HTMLElement {
  const bar = h('div', { class: 'ov tack-bar', role: 'toolbar' });
  const render = () => {
    const tool = app.ui.roomTool;
    bar.hidden = tool !== 'tack' && tool !== 'pin';
    if (bar.hidden) return;
    const clip = app.ui.tackClip;
    const way = tool === 'pin' ? 'pins' : app.ui.tackMode;
    setChildren(
      bar,
      segmented(
        [
          { value: 'pins', label: t('room.pin') },
          { value: 'point', label: t('tack.byPoint') },
          { value: 'line', label: t('tack.byLine') },
        ],
        way,
        (v) => app.setUi(v === 'pins' ? { roomTool: 'pin', tackClip: null } : { roomTool: 'tack', tackMode: v, tackClip: null }),
      ),
      h('span', { class: 'muted' }, t(clip ? (clip.mirror ? 'tack.pastingMirror' : 'tack.pasting') : way === 'pins' ? 'room.pinHint' : way === 'line' ? 'tack.lineHint' : 'tack.pointHint')),
      clip ? button(t('tack.stopPasting'), () => app.setUi({ tackClip: null })) : null,
    );
  };
  app.subscribe((change) => change !== 'frame' && render());
  render();
  return bar;
}
