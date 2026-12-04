// A body brought with a skeleton of its own: its joints over the fitting room, and which of them plays
// each role of the built-in skeleton, recognised by name or given by hand (a role, then a joint in the
// room, or the other way round). The engine keeps the roles; this keeps only what is in hand.

import type { App } from '../app';
import { button, field, select, toggle } from '../controls';
import { h } from '../dom';
import type { Label } from '../engine';
import { loadFile, type Vec3 } from '../mannequin';
import { t } from '../strings';
import type { View3d } from '../view3d';

const NS = 'http://www.w3.org/2000/svg';

export interface FileJoints {
  joints: { name: string; parent: number | null; at: Vec3 }[];
  roles: { key: string; title: Label; required: boolean; joint: string | null }[];
  ready: boolean;
  rigged: boolean;
}

/** What is in hand while the roles are given. */
export const mapping = { show: true, symmetric: true, role: null as string | null, joint: null as string | null };

/** The body's own skeleton, or nothing when it has none or was already given one. */
export function fileJoints(app: App): FileJoints | null {
  const av = app.state.garment.avatar;
  if (!av.imported || av.rigged) return null;
  try {
    return app.engine.execute<FileJoints>('avatar.file-joints');
  } catch {
    return null;
  }
}

/** Gives the role in hand to the joint in hand, once both are. */
function pair(app: App): void {
  if (!mapping.role || !mapping.joint) return;
  app.run('avatar.map-joint', { role: mapping.role, joint: mapping.joint, symmetric: mapping.symmetric });
  mapping.role = null;
  mapping.joint = null;
}

/** The roles, for the panel. */
export function rolesPart(app: App, data: FileJoints): (Node | null)[] {
  const names = data.joints.map((j) => j.name);
  const done = data.roles.filter((r) => r.joint).length;
  const rows = data.roles.map((r) =>
    h(
      'div',
      { class: `role${r.key === mapping.role ? ' armed' : ''}`, 'data-role': r.key },
      h(
        'button',
        {
          class: 'chip',
          type: 'button',
          'aria-pressed': String(r.key === mapping.role),
          title: t('skeleton.pickHint'),
          onclick: () => {
            mapping.role = mapping.role === r.key ? null : r.key;
            pair(app);
            app.setUi({});
          },
        },
        `${app.label(r.title)}${r.required ? ' *' : ''}`,
      ),
      select([{ value: '', label: '—' }, ...names.map((n) => ({ value: n, label: n }))], r.joint ?? '', (joint) =>
        app.run('avatar.map-joint', { role: r.key, joint, symmetric: mapping.symmetric }),
      ),
    ),
  );
  return [
    h('p', { class: 'readout' }, t('skeleton.own', { joints: data.joints.length, roles: done })),
    h('div', { class: 'row' }, button(t('skeleton.auto'), () => app.run('avatar.map-auto'), { icon: 'joints' })),
    field(t('skeleton.show'), toggle(mapping.show, (v) => ((mapping.show = v), app.setUi({})), t('skeleton.show'))),
    field(t('joint.symmetric'), toggle(mapping.symmetric, (v) => ((mapping.symmetric = v), app.setUi({})), t('joint.symmetric')), t('skeleton.symmetricHint')),
    h('p', { class: 'muted' }, t('skeleton.hint')),
    h('div', { class: 'roles' }, rows),
    h(
      'div',
      { class: 'row' },
      button(t('pose.open'), () => void loadFile(app, 'lmap', 'avatar.load-mapping'), { icon: 'open' }),
      button(t('pose.save'), () => void app.saveResult('avatar.save-mapping'), { icon: 'save', disabled: done === 0 }),
    ),
  ];
}

export interface FileJointsLayer {
  node: SVGSVGElement;
  draw(): void;
}

/** The body's own joints over the room: a click gives one the role in hand, or takes it in hand. */
export function fileJointsLayer(app: App, view: View3d): FileJointsLayer {
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('joints', 'file-joints');
  let read = '';
  let data: FileJoints | null = null;
  const el = (name: string, attrs: Record<string, string | number>): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    return svg.appendChild(e);
  };
  const draw = () => {
    const key = `${app.state.revision}`;
    if (key !== read) {
      read = key;
      data = fileJoints(app);
    }
    svg.replaceChildren();
    if (!data || !mapping.show || !app.state.garment.avatar.visible) return;
    const seen = data.joints.map((j) => view.project(j.at));
    const playing = new Map(data.roles.filter((r) => r.joint).map((r) => [r.joint!, r]));
    data.joints.forEach((j, k) => {
      const parent = j.parent === null ? null : seen[j.parent];
      if (parent && parent[2] > 0 && seen[k]![2] > 0) el('line', { class: 'bone', x1: seen[k]![0], y1: seen[k]![1], x2: parent[0], y2: parent[1] });
    });
    data.joints.forEach((j, k) => {
      const [x, y, z] = seen[k]!;
      if (z <= 0) return;
      const role = playing.get(j.name);
      const mark = el('circle', { class: `joint${j.name === mapping.joint ? ' picked' : ''}${role ? '' : ' kept'}`, cx: x, cy: y, r: role ? 5 : 4, 'data-file-joint': j.name });
      const title = document.createElementNS(NS, 'title');
      title.textContent = role ? `${j.name}: ${app.label(role.title)}` : j.name;
      mark.appendChild(title);
      mark.addEventListener('pointerdown', (e) => {
        e.preventDefault();
        e.stopPropagation();
        mapping.joint = mapping.joint === j.name ? null : j.name;
        pair(app);
        app.setUi({});
        draw();
      });
      if (role && app.ui.posing.names) el('text', { class: 'joint-name', x: x + 8, y: y + 4 }).textContent = app.label(role.title);
    });
  };
  app.subscribe((change) => {
    if (change !== 'frame') draw();
  });
  return { node: svg, draw };
}
