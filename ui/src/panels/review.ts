// Versions of the garment side by side, with what was said of each and what differs: in the room, with one
// camera for all of them or one each, and on the table.

import type { App } from '../app';
import { button, iconButton, select, textField } from '../controls';
import { h, setChildren } from '../dom';
import type { Drawing } from '../dress';
import { Engine, type EngineState } from '../engine';
import { safeFileName } from '../host';
import { t } from '../strings';
import { View3d } from '../view3d';
import { modal } from './palette';

interface Difference {
  what: string;
  name: string;
  before: string | number | boolean | null;
  after: string | number | boolean | null;
}

interface Pane {
  version: number;
  root: HTMLElement;
  view: View3d | null;
  state: EngineState;
  table: HTMLCanvasElement;
}

let module: Promise<WebAssembly.Module> | null = null;

/** A garment in an engine of its own, so that looking at it leaves the one being worked on alone. */
async function apart(text: string): Promise<Engine> {
  module ??= fetch(new URL('./engine/looma.wasm', document.baseURI).href).then(async (r) => WebAssembly.compile(await r.arrayBuffer()));
  const engine = await Engine.fromModule(await module);
  engine.execute('project.load', { text });
  return engine;
}

function drawTable(state: EngineState, canvas: HTMLCanvasElement, paper: string, ink: string): void {
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  [canvas.width, canvas.height] = [Math.max(1, canvas.clientWidth * ratio), Math.max(1, canvas.clientHeight * ratio)];
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  ctx.fillStyle = paper;
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  const outlines = state.garment.patterns.map((p) => {
    const a = (p.rotation * Math.PI) / 180;
    const flat = state.shapes.find((s) => s.pattern === p.id)?.edges.flat() ?? [];
    const points: [number, number][] = [];
    for (let i = 0; i + 1 < flat.length; i += 2) points.push([p.position[0] + flat[i]! * Math.cos(a) - flat[i + 1]! * Math.sin(a), p.position[1] + flat[i]! * Math.sin(a) + flat[i + 1]! * Math.cos(a)]);
    return { p, points };
  });
  const all = outlines.flatMap((o) => o.points);
  if (all.length === 0) return;
  const [x0, x1, y0, y1] = [Math.min(...all.map((v) => v[0])), Math.max(...all.map((v) => v[0])), Math.min(...all.map((v) => v[1])), Math.max(...all.map((v) => v[1]))];
  const k = Math.min(canvas.width / (x1 - x0 + 60), canvas.height / (y1 - y0 + 60));
  const at = (v: [number, number]): [number, number] => [canvas.width / 2 + (v[0] - (x0 + x1) / 2) * k, canvas.height / 2 - (v[1] - (y0 + y1) / 2) * k];
  ctx.font = `${11 * ratio}px system-ui, sans-serif`;
  ctx.textAlign = 'center';
  for (const { p, points } of outlines) {
    ctx.beginPath();
    points.forEach((v) => ctx.lineTo(...at(v)));
    ctx.closePath();
    ctx.fillStyle = state.garment.fabrics.find((f) => f.id === p.fabric)?.color ?? '#cccccc';
    ctx.fill();
    ctx.strokeStyle = ink;
    ctx.lineWidth = ratio;
    ctx.stroke();
    const c = at(p.position);
    ctx.lineWidth = 3 * ratio;
    ctx.strokeStyle = paper;
    ctx.strokeText(p.name, ...c);
    ctx.fillStyle = ink;
    ctx.fillText(p.name, ...c);
  }
}

export function openReview(app: App): void {
  let panes: Pane[] = [];
  let what: 'room' | 'table' = 'room';
  let linked = true;
  let chosen: number[] = [0, ...app.state.garment.stage.versions.slice(-2).map((v) => v.id)];
  const grid = h('div', { class: 'review-grid' });
  const side = h('div', { class: 'review-side' });
  const bar = h('div', { class: 'bench-row' });
  const css = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const close = () => window_.remove();
  const window_ = modal('review-window', t('review.title'), close, h('div', { class: 'row' }, h('h2', { class: 'window-title' }, t('review.title')), h('span', { class: 'spacer' }), iconButton('close', t('common.cancel'), close)), bar, h('div', { class: 'review-body' }, grid, side));

  const textOf = (version: number) => app.engine.execute<{ text: string }>(version ? 'version.open' : 'project.save', version ? { version } : {}).text;
  const make = async () => {
    const made: Pane[] = [];
    for (const version of chosen) {
      const engine = await apart(textOf(version));
      const state = engine.state();
      const canvas = h('canvas', { class: 'view-canvas', 'aria-label': t('layout.room') });
      const table = h('canvas', { class: 'view-canvas', 'aria-label': t('layout.table') });
      const name = version ? (app.state.garment.stage.versions.find((v) => v.id === version)?.name ?? '') : t('review.now');
      const root = h('figure', { class: 'review-pane' }, h('div', { class: 'review-picture' }, canvas, table), h('figcaption', null, name));
      let view: View3d | null = null;
      try {
        view = new View3d(canvas);
        view.background = [0.5, 0.5, 0.5];
        view.setLook(app.state.view);
        view.setBody(engine.body(), state.garment.avatar.visible);
        view.setCloth(state.garment.patterns.length > 0 ? engine.cloth(true) : null, engine.execute<Drawing>('fabric.drawing'));
        const trims = engine.trims(true);
        view.setTrims(trims.mesh, trims.ranges);
        const props = engine.props();
        view.setProps(props.mesh, props.ranges);
        view.cameraData = app.state.view.camera;
        const own = view;
        // Whatever moves one moves all of them, unless they were let go.
        view.onDraw = () => {
          if (!linked) return;
          const c = JSON.stringify(own.cameraData);
          for (const p of panes) if (p.view && p.view !== own && JSON.stringify(p.view.cameraData) !== c && own.canvas.matches(':hover')) p.view.cameraData = own.cameraData;
        };
      } catch {
        view = null;
      }
      made.push({ version, root, view, state, table });
    }
    panes = made;
    show();
  };
  const show = () => {
    setChildren(grid, panes.map((p) => p.root));
    grid.dataset.what = what;
    for (const p of panes) {
      p.view?.requestDraw();
      if (what === 'table') drawTable(p.state, p.table, css('--viewport-bg'), css('--ink-0'));
    }
  };
  const differences = () => {
    const versions = app.state.garment.stage.versions;
    const say = (v: Difference['before'], on: string) => (typeof v === 'boolean' ? t(v ? 'review.there' : 'review.notThere') : v === null ? '—' : on === 'area' ? `${v} cm²` : typeof v === 'number' && on !== 'seams' && on !== 'weight' ? `${v} mm` : String(v));
    setChildren(
      side,
      versions.length === 0 ? h('p', { class: 'muted' }, t('review.none')) : null,
      versions.map((v) => {
        const on = chosen.includes(v.id);
        const diff = on ? app.engine.execute<{ differences: Difference[] }>('version.compare', { version: v.id }).differences : [];
        const note = h('textarea', { class: 'text-input', rows: 2, maxlength: 2000, placeholder: t('review.note'), 'aria-label': t('review.note'), onchange: () => app.run('version.update', { version: v.id, note: note.value }) });
        note.value = v.note;
        return h(
          'section',
          { class: 'bench-note' },
          h('label', { class: 'row' }, h('input', { type: 'checkbox', checked: on, 'aria-label': v.name, onchange: () => { chosen = on ? chosen.filter((c) => c !== v.id) : [...chosen, v.id].slice(0, 6); render(); void make().catch(fail); } }), textField(v.name, (name) => { app.run('version.update', { version: v.id, name }); render(); void make().catch(fail); })),
          h('span', { class: 'muted' }, v.when),
          note,
          on ? h('table', { class: 'bench-table' }, h('tbody', null, diff.length === 0 ? h('tr', null, h('td', null, t('review.same'))) : diff.slice(0, 60).map((d) => h('tr', null, h('td', null, `${d.name} ${t(`differs.${d.what}` as 'differs.area')}`), h('td', null, say(d.before, d.what)), h('td', null, say(d.after, d.what)))))) : null,
          h('div', { class: 'row' }, button(t('review.restore'), () => { if (app.run('version.restore', { version: v.id })) { app.say(t('review.restored', { name: v.name })); close(); } }, { icon: 'reset' }), iconButton('trash', t('review.delete'), () => { app.run('version.delete', { version: v.id }); chosen = chosen.filter((c) => c !== v.id); render(); void make().catch(fail); })),
        );
      }),
    );
  };
  const picture = async () => {
    const list = panes.map((p) => (what === 'room' ? p.view?.canvas : p.table)).filter((c): c is HTMLCanvasElement => !!c);
    panes.forEach((p) => p.view?.draw());
    if (list.length === 0) return;
    const all = document.createElement('canvas');
    [all.width, all.height] = [list.reduce((s, c) => s + c.width, 0), Math.max(...list.map((c) => c.height))];
    const ctx = all.getContext('2d');
    let x = 0;
    for (const c of list) {
      ctx?.drawImage(c, x, 0);
      x += c.width;
    }
    const blob = await new Promise<Blob | null>((done) => all.toBlob(done, 'image/png'));
    const target = blob && (await app.host.save(safeFileName(app.state.garment.name, 'png'), new Uint8Array(await blob.arrayBuffer())));
    if (target) app.say(t('file.saved', { name: target.name }));
  };
  const fail = (error: unknown) => app.say(error instanceof Error ? error.message : String(error), true);
  const render = () => {
    setChildren(
      bar,
      button(t('review.keep'), () => { const made = app.run<{ version: number }>('version.keep', { when: new Date().toLocaleString(app.ui.lang) }); if (made) { chosen = [...chosen, made.version].slice(0, 6); render(); void make().catch(fail); } }, { primary: true, icon: 'save' }),
      select([{ value: 'room', label: t('layout.room') }, { value: 'table', label: t('layout.table') }], what, (v) => { what = v as typeof what; show(); }),
      h('button', { class: 'btn', type: 'button', 'aria-pressed': String(linked), onclick: () => { linked = !linked; render(); } }, t('review.linked')),
      button(t('review.picture'), () => void picture().catch(fail), { icon: 'camera' }),
    );
    differences();
  };
  document.body.appendChild(window_);
  render();
  void make().catch(fail);
}
