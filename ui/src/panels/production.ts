// The production panel, under the views: colourways, sizes, measures, the marker, materials and the
// table of pieces. Each tab is drawn from the engine's data and sends commands; what it shows is
// never worked out here.

import type { App } from '../app';
import { button, field, iconButton, numberField, segmented, select, toggle } from '../controls';
import { h, setChildren } from '../dom';

import { type Bench, BENCHES, bomReport, type ColorwayData, gradedChoice, MEASURE_MODES, nest, pomTable, production } from '../production';
import { t } from '../strings';
import { styleOfItem } from '../trims';
import { styleName } from './trims';
import type { View3d } from '../view3d';
import { formatLength, lengthField } from './inspector';

interface Tab {
  root: HTMLElement;
  render: () => void;
}

const pressed = (label: string, on: boolean, onclick: () => void, title = '') => h('button', { class: 'btn', type: 'button', 'aria-pressed': String(on), title, onclick }, label);
const textCell = (value: string, commit: (v: string) => void, label: string) => {
  const el = h('input', { class: 'text-input', type: 'text', value, 'aria-label': label, onchange: () => commit(el.value) });
  return el;
};
const table = (heads: (string | Node)[], rows: (Node | string | null)[][]) =>
  h('table', { class: 'bench-table' }, h('thead', null, h('tr', null, heads.map((x) => h('th', null, x)))), h('tbody', null, rows.map((r) => h('tr', null, r.map((x) => h('td', null, x))))));

// ---- colourways -----------------------------------------------------------------------------------

function colorsTab(app: App, view: () => View3d | null): Tab {
  const root = h('div', { class: 'bench-main' });
  const pictures = new Map<number, HTMLCanvasElement>();
  let drawnAt = '';
  let only = false;
  let wide = 150;
  let lines = true;
  let scale = 1;
  /** The colours picked to be changed together. */
  let picked: { colorway: number; item: number }[] = [];

  /** The previews are taken from the fitting room as it is seen when this is asked for. */
  const take = () => {
    const room = view();
    if (!room || room.canvas.clientWidth < 10) return;
    for (const c of production(app).colorways ?? []) {
      const canvas = pictures.get(c.id) ?? h('canvas', { width: 480, height: 600 });
      pictures.set(c.id, canvas);
      room.picture(app.dress.of(c.id), new Map(c.looks.map((l) => [l.item, l])), canvas);
    }
  };

  /** The panel itself as a picture: each colourway with its name and its colours. */
  const sheet = async () => {
    const list = production(app).colorways ?? [];
    const [w, hgt] = [260, 420];
    const canvas = h('canvas', { width: Math.max(1, list.length) * w * scale, height: hgt * scale });
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.scale(scale, scale);
    ctx.fillStyle = '#ffffff';
    ctx.fillRect(0, 0, list.length * w, hgt);
    list.forEach((c, i) => {
      const picture = pictures.get(c.id);
      if (picture) ctx.drawImage(picture, i * w + 10, 34, w - 20, (w - 20) * 1.25);
      ctx.fillStyle = '#000000';
      ctx.font = '600 14px Inter, system-ui, sans-serif';
      ctx.fillText(c.name, i * w + 10, 22, w - 20);
      ctx.font = '400 11px Inter, system-ui, sans-serif';
      c.looks.slice(0, 5).forEach((l, k) => {
        ctx.fillStyle = l.color;
        ctx.fillRect(i * w + 10, 342 + k * 15, 24, 12);
        ctx.strokeRect(i * w + 10, 342 + k * 15, 24, 12);
        ctx.fillStyle = '#000000';
        ctx.fillText(`${nameOf(l.item)}  ${l.color}`, i * w + 40, 352 + k * 15, w - 50);
      });
    });
    await app.savePicture(canvas);
  };
  const nameOf = (item: number) => {
    const style = styleOfItem(app.state.garment.trims, item);
    return style ? styleName(style.kind, style) : (app.state.garment.fabrics.find((f) => f.id === item)?.name ?? app.state.garment.props.find((x) => x.id === item)?.name ?? app.state.garment.artwork.styles?.find((x) => x.id === item)?.name ?? '');
  };

  const render = () => {
    const p = production(app);
    const list = p.colorways ?? [];
    const items = list[0]?.looks.map((l) => l.item) ?? [];
    picked = picked.filter((x) => list.some((c) => c.id === x.colorway && c.looks.some((l) => l.item === x.item)));
    const at = `${app.state.revision}`;
    if (at !== drawnAt && !app.ui.draping) {
      drawnAt = at;
      take();
    }
    const change = h('input', {
      class: 'color',
      type: 'color',
      'aria-label': t('fabric.color'),
      value: list.find((c) => c.id === picked[0]?.colorway)?.looks.find((l) => l.item === picked[0]?.item)?.color ?? '#000000',
      onchange: () => {
        const gesture = app.gesture();
        for (const x of picked) app.run('colorway.set-look', { ...x, color: change.value, gesture }, true);
      },
    });
    const same = () => {
      const c = list.find((x) => x.id === picked[0]?.colorway);
      const color = c?.looks.find((l) => l.item === picked[0]?.item)?.color;
      if (c && color) picked = c.looks.filter((l) => l.color === color).map((l) => ({ colorway: c.id, item: l.item }));
      render();
    };
    const card = (c: ColorwayData) => {
      const picture = h('canvas', { class: 'way-picture', width: 480, height: 600, style: `width:${only ? wide : 110}px` });
      const taken = pictures.get(c.id);
      if (taken) picture.getContext('2d')?.drawImage(taken, 0, 0);
      const worn = c.id === p.colorway;
      return h(
        'div',
        { class: `way${worn ? ' selected' : ''}` },
        h('button', { class: 'way-wear', type: 'button', title: t('colors.wear'), 'aria-pressed': String(worn), onclick: () => app.run('colorway.switch', { colorway: c.id }) }, picture),
        only
          ? h('span', null, c.name)
          : h(
              'div',
              { class: 'way-items' },
              textCell(c.name, (name) => app.run('colorway.rename', { colorway: c.id, name }), t('common.name')),
              ...c.looks.map((l) =>
                h(
                  'button',
                  {
                    class: 'way-item',
                    type: 'button',
                    'aria-pressed': String(picked.some((x) => x.colorway === c.id && x.item === l.item)),
                    title: t('colors.pick'),
                    onclick: (e: MouseEvent) => {
                      const x = { colorway: c.id, item: l.item };
                      picked = e.shiftKey ? [...picked, x] : [x];
                      // Its properties open in the inspector, as they are in this colourway.
                      if (p.colorway !== c.id) app.run('colorway.switch', { colorway: c.id });
                      const style = styleOfItem(app.state.garment.trims, l.item);
                      if (style) {
                        app.setUi({ tab: 'trims', selection: { kind: 'trimStyle', of: style.kind, id: style.id } });
                        return;
                      }
                      // A graphic's style, with the colour it has in this colourway.
                      if (app.state.garment.artwork.styles?.some((x) => x.id === l.item)) {
                        app.setUi({ tab: 'graphics', selection: { kind: 'graphicStyle', id: l.item } });
                        return;
                      }
                      const fabric = app.state.garment.fabrics.some((f) => f.id === l.item);
                      app.setUi({ tab: fabric ? 'fabrics' : 'objects', selection: { kind: fabric ? 'fabric' : 'prop', id: l.item } });
                    },
                  },
                  h('span', { class: 'swatch', style: `background:${l.color}` }),
                  h('span', { class: 'row-name' }, nameOf(l.item)),
                ),
              ),
              h('div', { class: 'tools' }, iconButton('duplicate', t('colors.copy'), () => app.run('colorway.add', { from: c.id })), iconButton('trash', t('common.delete'), () => app.run('colorway.delete', { colorway: c.id }))),
            ),
      );
    };
    setChildren(
      root,
      h(
        'div',
        { class: 'bench-row' },
        button(t('colors.add'), () => app.run('colorway.add'), { icon: 'plus', primary: list.length === 0 }),
        ...(list.length === 0
          ? []
          : [
              button(t('colors.update'), () => {
                take();
                render();
              }, { title: t('colors.updateHint') }),
              pressed(t('colors.only'), only, () => {
                only = !only;
                render();
              }),
              ...(only
                ? [
                    h('input', { type: 'range', min: 80, max: 320, value: wide, 'aria-label': t('colors.size'), oninput: (e: Event) => {
                      wide = Number((e.target as HTMLInputElement).value);
                      root.querySelectorAll<HTMLElement>('.way-picture').forEach((x) => x.setAttribute('style', `width:${wide}px`));
                    } }),
                    pressed(t('colors.lines'), lines, () => {
                      lines = !lines;
                      render();
                    }),
                  ]
                : []),
              picked.length > 0 ? h('span', { class: 'tools' }, change, button(t('colors.same'), same, { title: t('colors.sameHint') })) : null,
              button(t('colors.picture'), () => void app.saveResult('colorway.picture', { view: 'front' }), { icon: 'camera' }),
              button(t('colors.sheet'), () => void sheet(), { icon: 'camera' }),
              select([1, 2, 3, 4].map((v) => ({ value: v, label: `${v}x` })), scale, (v) => {
                scale = v;
              }),
            ]),
      ),
      list.length === 0 ? h('p', { class: 'muted' }, t('colors.empty')) : h('div', { class: `ways${only && !lines ? ' ways-one' : ''}` }, list.map(card)),
      items.length > 0 && !only
        ? h('div', { class: 'bench-row' }, h('span', { class: 'muted' }, t('colors.shared')), ...items.map((item) => pressed(nameOf(item), p.linked?.includes(item) ?? false, () => app.run('colorway.link', { item, linked: !(p.linked?.includes(item) ?? false) }), t('colors.sharedHint'))))
        : null,
    );
  };
  return { root, render };
}

// ---- sizes ----------------------------------------------------------------------------------------

function sizesTab(app: App): Tab {
  const groups = h('div', { class: 'bench-side' });
  const grading = h('div', { class: 'bench-main' });
  const root = h('div', { class: 'bench-split bench-split-left' }, groups, grading);
  let standard = '';
  let base = '';
  let clip: { pattern: number; point: number } | null = null;
  let lengths: 'length' | 'difference' = 'length';
  let cells = new Set<string>();
  let shown = true;

  const groupBlock = () => {
    const p = production(app);
    const s = app.ui.selection;
    const pattern = s?.kind === 'pattern' ? s.id : s && 'pattern' in s ? s.pattern : 0;
    const patterns = pattern ? [pattern, ...app.ui.also] : [];
    const standards = app.standards.filter((x) => x.body === app.state.garment.avatar.body);
    const chosen = standards.find((x) => x.key === standard) ?? standards[0];
    const names = h('input', { class: 'text-input', type: 'text', value: 'S, M, L, XL', 'aria-label': t('sizes.names') });
    const worn = (size: number) => p.worn?.includes(size) ?? false;
    const all = p.sizeGroups ?? [];
    const wear = (group: number, size: number) => {
      const own = all.find((g) => g.id === group);
      app.run('grade.wear', { sizes: [...(p.worn ?? []).filter((x) => !own?.sizes.some((z) => z.id === x)), ...(size === own?.base ? [] : [size])] });
    };
    return [
      h('div', { class: 'bench-row' }, names, button(t('sizes.add'), () => app.run('size-group.add', { sizes: names.value, base: names.value.split(',')[Math.floor((names.value.split(',').length - 1) / 2)]?.trim(), patterns: patterns.length > 0 ? patterns : app.state.garment.patterns.map((x) => x.id) }), { title: t('sizes.addHint') })),
      ...all.map((g) =>
        h(
          'section',
          { class: 'bench-group' },
          h('div', { class: 'bench-row' }, textCell(g.name, (name) => app.run('size-group.update', { group: g.id, name }), t('common.name')), iconButton(g.show ? 'eye' : 'eyeOff', t('sizes.show'), () => app.run('size-group.update', { group: g.id, show: !g.show }), { pressed: g.show }), iconButton('trash', t('common.delete'), () => app.run('size-group.delete', { group: g.id }))),
          table(
            [t('sizes.edited'), t('common.name'), t('sizes.show'), t('sizes.base'), t('sizes.worn'), ''],
            g.sizes.map((z) => [
              h('input', { type: 'radio', name: `edited-${g.id}`, checked: g.edited === z.id, 'aria-label': `${t('sizes.edited')} ${z.name}`, title: t('sizes.editedHint'), onchange: () => app.run('size-group.update', { group: g.id, edited: z.id }) }),
              textCell(z.name, (name) => app.run('size.update', { size: z.id, name }), t('common.name')),
              h('input', { type: 'checkbox', checked: z.show, 'aria-label': `${t('sizes.show')} ${z.name}`, onchange: () => app.run('size.update', { size: z.id, show: !z.show }) }),
              h('input', { type: 'radio', name: `base-${g.id}`, checked: g.base === z.id, 'aria-label': `${t('sizes.base')} ${z.name}`, title: t('sizes.baseHint'), onchange: () => app.run('size-group.set-base', { size: z.id }) }),
              h('input', { type: 'radio', name: `worn-${g.id}`, checked: worn(z.id) || (z.id === g.base && !g.sizes.some((x) => worn(x.id))), 'aria-label': `${t('sizes.worn')} ${z.name}`, title: t('sizes.wornHint'), onchange: () => wear(g.id, z.id) }),
              h('span', { class: 'tools' }, iconButton('plus', t('sizes.insert'), () => app.run('size.add', { group: g.id, before: z.id })), iconButton('trash', t('common.delete'), () => app.run('size.delete', { size: z.id }))),
            ]),
          ),
          h(
            'div',
            { class: 'bench-row' },
            button(t('sizes.more'), () => app.run('size.add', { group: g.id }), { icon: 'plus' }),
            button(t('sizes.assign'), () => app.run('size-group.assign', { group: g.id, patterns }), { disabled: patterns.length === 0 }),
            button(t('sizes.unassign'), () => app.run('size-group.unassign', { patterns }), { disabled: patterns.length === 0 }),
          ),
        ),
      ),
      h(
        'section',
        { class: 'bench-group' },
        h('strong', null, t('sizes.standard')),
        h('p', { class: 'muted' }, t('sizes.standardHint')),
        h(
          'div',
          { class: 'bench-row' },
          select(standards.map((x) => ({ value: x.key, label: app.label(x.name) })), chosen?.key ?? '', (key) => {
            standard = key;
            render();
          }),
          select((chosen?.sizes ?? []).map((v) => ({ value: v, label: v })), base || (chosen?.sizes[0] ?? ''), (v) => {
            base = v;
          }),
          button(t('sizes.grade'), () => chosen && app.run('grade.from-standard', { standard: chosen.key, base: chosen.sizes.includes(base) ? base : (chosen.sizes[0] ?? '') })),
        ),
      ),
      all.length > 0
        ? h(
            'section',
            { class: 'bench-group' },
            h('strong', null, t('sizes.pairs')),
            (p.pairs?.length ?? 0) > 0
              ? table(
                  [...all.map((g) => g.name), t('sizes.body'), ''],
                  (p.pairs ?? []).map((x) => [
                    ...all.map((g) => select(g.sizes.map((z) => ({ value: z.id, label: z.name })), x.sizes.find((y) => y[0] === g.id)?.[1] ?? g.base, (size) => app.run('size-pair.update', { pair: x.id, size }))),
                    h('span', { class: 'tools' }, h('span', null, x.body?.label ?? t('sizes.noBody')), x.body ? iconButton('close', t('sizes.dropBody'), () => app.run('size-pair.set-body', { pair: x.id })) : iconButton('body', t('sizes.keepBody'), () => app.run('size-pair.set-body', { pair: x.id, current: true }))),
                    h('span', { class: 'tools' }, button(t('sizes.wear'), () => app.run('grade.wear', { pair: x.id })), iconButton('trash', t('common.delete'), () => app.run('size-pair.delete', { pair: x.id }))),
                  ]),
                )
              : null,
            button(t('sizes.addPair'), () => app.run('size-pair.add'), { icon: 'plus' }),
          )
        : null,
    ];
  };

  const gradeBlock = (): (Node | null)[] => {
    const choice = gradedChoice(app);
    const toggleAll = pressed(t('sizes.showAll'), shown, () => {
      shown = !shown;
      const gesture = app.gesture();
      for (const g of production(app).sizeGroups ?? []) app.run('size-group.update', { group: g.id, show: shown, gesture });
    });
    if (!choice) return [h('div', { class: 'bench-row' }, toggleAll), h('p', { class: 'muted' }, t('sizes.pick'))];
    const { graded, group, points, edge } = choice;
    const piece = app.state.garment.patterns.find((x) => x.id === graded.pattern);
    const at = { pattern: graded.pattern, points };
    const rule = graded.rules.find((r) => r.point === points[0]);
    const move = (size: number): [number, number] => rule?.moves.find((m) => m[0] === size)?.[1] ?? [0, 0];
    const baseAt = group.sizes.findIndex((z) => z.id === group.base);
    const lined = nest(app).pieces.find((x) => x.pattern === graded.pattern);
    const of = (size: number) => lined?.sizes.find((x) => x.size === size)?.lengths[edge] ?? 0;
    /** One cell of the table. Shift and Ctrl gather cells; what is typed in one goes to all of them. */
    const cell = (size: number, as: 'distance' | 'offset', axis: 'x' | 'y', value: number) => {
      const key = `${size} ${as} ${axis}`;
      const el = h('input', {
        class: `text-input cell${cells.has(key) ? ' cell-on' : ''}`,
        type: 'text',
        value: String(Math.round(value * 100) / 100),
        disabled: size === group.base,
        'aria-label': `${group.sizes.find((z) => z.id === size)?.name} ${t(`sizes.${as}`)} ${axis}`,
        onpointerdown: (e: PointerEvent) => {
          if (!e.ctrlKey && !e.metaKey && !e.shiftKey) {
            if (!cells.has(key)) {
              cells = new Set();
              grading.querySelectorAll('.cell-on').forEach((x) => x.classList.remove('cell-on'));
            }
            return;
          }
          e.preventDefault();
          if (e.shiftKey && cells.size > 0) {
            // Everything between the first and this one, down the column or across.
            const list = [...grading.querySelectorAll<HTMLInputElement>('.cell:not(:disabled)')];
            const first = list.findIndex((x) => x.classList.contains('cell-on'));
            const last = list.indexOf(el);
            list.slice(Math.min(first, last), Math.max(first, last) + 1).forEach((x) => {
              cells.add(x.dataset.key!);
              x.classList.add('cell-on');
            });
          } else if (cells.has(key)) {
            cells.delete(key);
            el.classList.remove('cell-on');
          } else {
            cells.add(key);
            el.classList.add('cell-on');
          }
        },
        onkeydown: (e: KeyboardEvent) => {
          if (e.key === 'Enter') el.blur();
        },
        onchange: () => {
          const all = cells.has(key) && cells.size > 1 ? [...cells] : [key];
          const gesture = app.gesture();
          for (const ways of ['distance x', 'distance y', 'offset x', 'offset y']) {
            const [how, axes] = ways.split(' ');
            const sizes = all.filter((k) => k.endsWith(ways)).map((k) => Number(k.split(' ')[0]));
            if (sizes.length > 0) app.run('grade.set', { ...at, sizes, value: el.value, axes, as: how, keep_steps: app.ui.keepSteps, gesture });
          }
          cells = new Set();
          app.setUi({});
        },
      });
      el.dataset.key = key;
      return el;
    };
    const steps = { x: h('input', { class: 'text-input cell', type: 'text', 'aria-label': `${t('sizes.all')} x`, onchange: () => app.run('grade.set-steps', { ...at, x: Number(steps.x.value) || 0 }) }), y: h('input', { class: 'text-input cell', type: 'text', 'aria-label': `${t('sizes.all')} y`, onchange: () => app.run('grade.set-steps', { ...at, y: Number(steps.y.value) || 0 }) }) };
    const paste = (more: Record<string, unknown>) => clip && app.run('grade.paste', { ...at, from_pattern: clip.pattern, from_point: clip.point, ...more });
    const stack = (args: Record<string, unknown>) => app.run('grade.stack', { pattern: graded.pattern, ...args });
    const corner = points[0] ? { point: points[0], ...(points[1] ? { to_point: points[1] } : {}) } : {};
    const onWhat = ['none', 'point', 'segment', 'left', 'right', 'top', 'bottom', 'center'] as const;
    const notches = piece?.cutting?.notches ?? [];
    return [
      h(
        'div',
        { class: 'bench-row' },
        h('strong', null, piece?.name ?? ''),
        h('span', { class: 'muted' }, t(edge >= 0 ? 'sizes.onEdge' : 'sizes.onPoints', { count: points.length })),
        toggleAll,
        pressed(t('sizes.keep'), app.ui.keepSteps, () => app.setUi({ keepSteps: !app.ui.keepSteps }), t('sizes.keepHint')),
        h('label', { class: 'tools' }, h('span', { class: 'muted' }, t('sizes.step')), numberField(app.ui.gradeStep, { min: 0.1, max: 100, step: 0.5, digits: 1, unit: 'mm' }, (gradeStep) => app.setUi({ gradeStep }))),
      ),
      h(
        'div',
        { class: 'bench-row' },
        h('span', { class: 'muted' }, t('sizes.stack')),
        select(onWhat.map((v) => ({ value: v, label: t(`stack.${v}`) })), (graded.stack?.on as (typeof onWhat)[number]) ?? 'none', (on) => (on === 'none' ? stack({}) : stack({ on, axes: graded.stack?.axes ?? 'xy', ...(on === 'point' || on === 'segment' ? corner : {}) }))),
        graded.stack ? segmented((['xy', 'x', 'y'] as const).map((v) => ({ value: v, label: v.toUpperCase() })), graded.stack.axes, (axes) => stack({ on: graded.stack!.on, axes, ...(graded.stack!.point ? { point: graded.stack!.point, to_point: graded.stack!.to } : {}) })) : null,
      ),
      points.length === 0
        ? h('p', { class: 'muted' }, t('sizes.pickPoint'))
        : h(
            'div',
            null,
            h(
              'div',
              { class: 'bench-row' },
              button(t('sizes.copy'), () => {
                clip = { pattern: graded.pattern, point: points[0]! };
                render();
              }),
              button(t('sizes.paste'), () => paste({}), { disabled: !clip }),
              button(t('sizes.pasteX'), () => paste({ axes: 'x' }), { disabled: !clip }),
              button(t('sizes.pasteY'), () => paste({ axes: 'y' }), { disabled: !clip }),
              button(t('sizes.pasteMirror'), () => paste({ mirror: 'x' }), { disabled: !clip }),
              button(t('sizes.flipX'), () => app.run('grade.flip', { ...at, axis: 'horizontal' })),
              button(t('sizes.flipY'), () => app.run('grade.flip', { ...at, axis: 'vertical' })),
              pressed(t('sizes.ruled'), rule !== undefined, () => app.run('grade.point', { ...at, own_rule: rule === undefined }), t('sizes.ruledHint')),
            ),
            table(
              [t('sizes.size'), `${t('sizes.distance')} X`, `${t('sizes.distance')} Y`, `${t('sizes.offset')} X`, `${t('sizes.offset')} Y`, ...(edge >= 0 ? [segmented((['length', 'difference'] as const).map((v) => ({ value: v, label: t(`sizes.${v}`) })), lengths, (v) => { lengths = v; render(); })] : [])],
              [
                ...group.sizes.map((z, i) => {
                  const [x, y] = move(z.id);
                  const inward = i === baseAt ? null : group.sizes[i > baseAt ? i - 1 : i + 1];
                  const near = inward ? move(inward.id) : [0, 0];
                  return [
                    h('span', null, z.id === group.base ? `${z.name} ·` : z.name),
                    cell(z.id, 'distance', 'x', x),
                    cell(z.id, 'distance', 'y', y),
                    cell(z.id, 'offset', 'x', x - near[0]!),
                    cell(z.id, 'offset', 'y', y - near[1]!),
                    ...(edge >= 0 ? [lengths === 'length' ? of(z.id).toFixed(1) : (of(z.id) - of(group.base)).toFixed(1)] : []),
                  ];
                }),
                [t('sizes.all'), null, null, steps.x, steps.y, ...(edge >= 0 ? [null] : [])],
              ],
            ),
          ),
      notches.length > 0
        ? h(
            'section',
            { class: 'bench-group' },
            h('strong', null, t('sizes.notches')),
            table(
              [t('sizes.notch'), t('sizes.notchMode'), t('sizes.reverse'), ...group.sizes.map((z) => z.name)],
              notches.map((n, i) => {
                const r = graded.notches.find((x) => x.notch === n.id);
                return [
                  n.name || String(i + 1),
                  select((['ratio', 'fixed', 'fixed-start'] as const).map((v) => ({ value: v, label: t(`notchMode.${v}`) })), r?.mode ?? 'ratio', (mode) => app.run('grade.notch', { notch: n.id, mode })),
                  h('input', { type: 'checkbox', checked: r?.reverse ?? false, disabled: r?.mode !== 'fixed-start', 'aria-label': t('sizes.reverse'), onchange: () => app.run('grade.notch', { notch: n.id, reverse: !r?.reverse }) }),
                  ...group.sizes.map((z) => {
                    const value = r?.moves.find((m) => m[0] === z.id)?.[1] ?? 0;
                    const el = h('input', { class: 'text-input', type: 'text', value: String(value), disabled: r?.mode !== 'fixed-start' || z.id === group.base, 'aria-label': `${t('sizes.notch')} ${z.name}`, onchange: () => app.run('grade.notch', { notch: n.id, size: z.id, distance: Number(el.value) || 0 }) });
                    return el;
                  }),
                ];
              }),
            ),
          )
        : null,
    ];
  };
  const render = () => {
    setChildren(groups, groupBlock());
    setChildren(grading, gradeBlock());
  };
  return { root, render };
}

// ---- measures -------------------------------------------------------------------------------------

function measuresTab(app: App): Tab {
  const main = h('div', { class: 'bench-main' });
  const side = h('div', { class: 'bench-side' });
  const root = h('div', { class: 'bench-split' }, main, side);
  const hidden = new Set<number>();
  const closed = new Set<number>();
  let sum = '';
  let open = new Set<number>();

  const render = () => {
    const p = production(app);
    const list = pomTable(app);
    const measures = p.measures ?? [];
    const folders = [{ id: 0, name: t('measures.loose') }, ...(p.folders ?? [])];
    const long = (v: number | null) => (v === null ? '–' : formatLength(app, v));
    const columns = list.columns.map((c, i) => ({ ...c, i })).filter((c) => !hidden.has(c.size));
    const chosen = measures.find((m) => m.id === app.ui.pom);
    const row = (id: number) => list.rows.find((r) => r.id === id);
    const line = (m: (typeof measures)[number]) => {
      const r = row(m.id);
      return h(
        'tr',
        { class: m.id === app.ui.pom ? 'selected' : '', draggable: true, ondragstart: (e: DragEvent) => e.dataTransfer?.setData('text/plain', String(m.id)), onclick: () => app.ui.pom !== m.id && app.setUi({ pom: m.id }) },
        h('td', null, textCell(m.name, (name) => app.run('pom.update', { pom: m.id, name }), t('common.name'))),
        columns.map((c) => {
          const right = r?.right[c.i];
          const wanted = r?.wanted[c.i];
          return h('td', { class: right === false ? 'strong' : '', title: wanted == null ? '' : t('measures.off', { wanted: long(wanted) }) }, r?.x !== undefined ? `${long(r.x)} × ${long(r.y ?? 0)}` : long(r?.values[c.i] ?? null), right === false ? ' ≠' : right ? ' ✓' : '');
        }),
        h('td', null, long(r?.garment ?? null)),
        h('td', null, h('span', { class: 'tools' }, iconButton('plus', t('measures.toSum'), () => {
          sum = `${sum}${sum && !/[-+*/(\s]$/.test(sum) ? ' + ' : ''}#${m.id}`;
          render();
        }), iconButton('trash', t('common.delete'), () => app.run('pom.delete', { pom: m.id })))),
      );
    };
    const tool = (mode: (typeof MEASURE_MODES)[number]) => pressed(t(`measures.mode.${mode}`), app.ui.tool === 'measure' && app.ui.measureMode === mode, () => app.setUi({ tool: 'measure', measureMode: mode, layout: app.ui.layout === 'room' ? 'both' : app.ui.layout }), t(`measures.hint.${mode}`));
    setChildren(
      main,
      h(
        'div',
        { class: 'bench-row' },
        MEASURE_MODES.map(tool),
        button(t('measures.folder'), () => {
          const made = app.run<{ folder: number }>('pom.add-folder');
          if (made) app.setUi({ pomFolder: made.folder });
        }),
        button('CSV', () => void app.saveResult('export.measures'), { icon: 'export', title: t('measures.csv') }),
        list.columns.length > 1 ? h('span', { class: 'tools' }, list.columns.map((c) => pressed(c.name, !hidden.has(c.size), () => {
          if (hidden.has(c.size)) hidden.delete(c.size);
          else hidden.add(c.size);
          render();
        }, t('measures.column')))) : null,
      ),
      measures.length === 0 ? h('p', { class: 'muted' }, t('measures.empty')) : null,
      h(
        'table',
        { class: 'bench-table' },
        h('thead', null, h('tr', null, h('th', null, t('common.name')), columns.map((c) => h('th', null, c.name || t('measures.flat'))), h('th', { title: t('measures.garmentHint') }, t('measures.garment')), h('th', null, ''))),
        folders.map((f) => {
          const own = measures.filter((m) => m.folder === f.id && m.listed);
          if (f.id === 0 && own.length === 0) return null;
          const total = list.totals.find((x) => x.folder === f.id);
          return h(
            'tbody',
            {
              ondragover: (e: DragEvent) => e.preventDefault(),
              ondrop: (e: DragEvent) => {
                e.preventDefault();
                const id = Number(e.dataTransfer?.getData('text/plain'));
                if (measures.some((m) => m.id === id)) app.run('pom.move', { poms: [id], ...(f.id ? { folder: f.id } : {}) });
              },
            },
            h(
              'tr',
              { class: 'bench-folder' },
              h('td', null, h('span', { class: 'tools' }, iconButton('caret', t('measures.fold'), () => {
                if (closed.has(f.id)) closed.delete(f.id);
                else closed.add(f.id);
                render();
              }, { pressed: !closed.has(f.id) }), f.id === 0 ? h('span', null, f.name) : textCell(f.name, (name) => app.run('pom.rename-folder', { folder: f.id, name }), t('common.name')))),
              columns.map((c) => h('td', null, long(total?.values[c.i] ?? null))),
              h('td', null, ''),
              h('td', null, f.id === 0 ? '' : h('span', { class: 'tools' }, iconButton('pen', t('measures.into'), () => app.setUi({ pomFolder: app.ui.pomFolder === f.id ? 0 : f.id }), { pressed: app.ui.pomFolder === f.id }), iconButton('trash', t('common.delete'), () => app.run('pom.delete-folder', { folder: f.id, with_measures: own.length > 0 && window.confirm(t('measures.deleteAsk', { count: own.length })) })))),
            ),
            closed.has(f.id) ? null : own.map(line),
          );
        }),
      ),
    );
    const said = (() => {
      if (!sum.trim()) return '';
      try {
        return app.engine.execute<{ values: { name: string; value: number }[] }>('pom.calculate', { formula: sum }).values.map((v) => `${v.name ? `${v.name}: ` : '= '}${formatLength(app, v.value)}`).join('   ');
      } catch (error) {
        return error instanceof Error ? error.message : String(error);
      }
    })();
    const input = h('input', { class: 'text-input', type: 'text', value: sum, placeholder: '#12 + 2 * 15', 'aria-label': t('measures.sum'), oninput: () => { sum = input.value; }, onkeydown: (e: KeyboardEvent) => { if (e.key === 'Enter') render(); } });
    const type = (c: string) => {
      sum += c;
      render();
    };
    setChildren(
      side,
      chosen && chosen.formula === ''
        ? h(
            'section',
            { class: 'bench-group' },
            h('strong', null, chosen.name),
            field(t('measures.taken'), select((['straight', 'along', 'xy'] as const).map((v) => ({ value: v, label: t(`measures.taken.${v}`) })), chosen.taken, (taken) => app.run('pom.update', { pom: chosen.id, taken }))),
            chosen.taken === 'along' ? button(t('measures.reverse'), () => app.run('pom.reverse', { pom: chosen.id })) : null,
            field(t('measures.counted'), toggle(chosen.counted, (counted) => app.run('pom.update', { pom: chosen.id, counted }), t('measures.counted')), t('measures.countedHint')),
            field(t('measures.onCloth'), toggle(chosen.onCloth, (on_cloth) => app.run('pom.update', { pom: chosen.id, on_cloth }), t('measures.onCloth')), t('measures.onClothHint')),
            field(t('measures.minus'), lengthField(app, chosen.minus, { min: 0, max: 1000 }, (minus) => app.run('pom.update', { pom: chosen.id, minus }))),
            field(t('measures.plus'), lengthField(app, chosen.plus, { min: 0, max: 1000 }, (plus) => app.run('pom.update', { pom: chosen.id, plus }))),
            ...list.columns.map((c, i) => field(`${t('measures.wanted')} ${c.name}`, lengthField(app, row(chosen.id)?.wanted[i] ?? 0, { min: 0, max: 100000 }, (value) => app.run('pom.want', { pom: chosen.id, ...(c.size ? { size: c.size } : {}), ...(value > 0 ? { value } : {}) })), t('measures.wantedHint'))),
          )
        : null,
      h(
        'section',
        { class: 'bench-group' },
        h('strong', null, t('measures.sum')),
        h('p', { class: 'muted' }, t('measures.sumHint')),
        input,
        h('div', { class: 'sizes' }, ['7', '8', '9', '/', '4', '5', '6', '*', '1', '2', '3', '-', '0', '.', '(', ')', '+'].map((c) => h('button', { class: 'chip', type: 'button', onclick: () => type(c) }, c)), h('button', { class: 'chip', type: 'button', onclick: () => { sum = ''; render(); } }, 'C'), h('button', { class: 'chip', type: 'button', onclick: render }, '=')),
        h('p', { class: 'readout' }, said),
        button(t('measures.apply'), () => app.run('pom.add-formula', { formula: sum, listed: false, ...(app.ui.pomFolder ? { folder: app.ui.pomFolder } : {}) }), { disabled: !sum.trim() }),
        ...measures
          .filter((m) => m.formula !== '')
          .map((m) => {
            const names = m.formula.replace(/#(\d+)/g, (all, id: string) => measures.find((x) => x.id === Number(id))?.name ?? all);
            const r = row(m.id);
            return h(
              'div',
              { class: 'bench-note' },
              h('div', { class: 'bench-row' }, textCell(m.name, (name) => app.run('pom.update', { pom: m.id, name }), t('common.name')), h('span', { class: 'readout' }, long(r?.values[0] ?? null))),
              h('p', { class: 'muted' }, names),
              open.has(m.id) ? h('p', { class: 'readout' }, list.columns.map((c, i) => `${c.name} ${long(r?.values[i] ?? null)}`).join('   ')) : null,
              h(
                'div',
                { class: 'bench-row' },
                list.columns.length > 1 ? pressed(t('measures.bySize'), open.has(m.id), () => {
                  open = new Set(open.has(m.id) ? [...open].filter((x) => x !== m.id) : [...open, m.id]);
                  render();
                }) : null,
                select(folders.map((f) => ({ value: f.id, label: f.name })), m.folder, (folder) => app.run('pom.move', { poms: [m.id], ...(folder ? { folder } : {}) })),
                pressed(t('measures.listed'), m.listed, () => app.run('pom.update', { pom: m.id, listed: !m.listed })),
                iconButton('trash', t('common.delete'), () => app.run('pom.delete', { pom: m.id })),
              ),
            );
          }),
      ),
    );
  };
  return { root, render };
}

// ---- materials ------------------------------------------------------------------------------------

function materialsTab(app: App): Tab {
  const root = h('div', { class: 'bench-main' });
  let colorway = 0;
  const render = () => {
    const ways = production(app).colorways ?? [];
    if (!ways.some((c) => c.id === colorway)) colorway = production(app).colorway ?? 0;
    const bill = bomReport(app, colorway || undefined);
    // What the money is counted in, as the person prefers; none is a bare number.
    const currency = app.state.preferences.currency;
    const sign = currency === 'none' ? '' : { usd: '$', eur: '€', gbp: '£', jpy: '¥', cny: '¥', inr: '₹', brl: 'R$' }[currency] ?? '';
    const money = (v: number) => `${sign}${v.toFixed(2)}`;
    const units = { fabric: ['m', 'm2', 'kg'], object: ['piece', 'm'], elastic: ['m', 'piece'], button: ['piece'], snap: ['piece'], zipper: ['piece', 'm'], topstitch: ['m', 'piece'], piping: ['m', 'piece'], binding: ['m', 'piece'] } as const;
    setChildren(
      root,
      h(
        'div',
        { class: 'bench-row' },
        ways.length > 0 ? select(ways.map((c) => ({ value: c.id, label: c.name })), colorway, (id) => {
          colorway = id;
          render();
        }) : null,
        h('strong', null, t('materials.total', { each: money(bill?.costEach ?? 0), total: money(bill?.costTotal ?? 0), count: bill?.garments ?? 1 })),
        ...ways.map((c) => h('span', { class: 'muted' }, `${c.name} ${money(bomReport(app, c.id)?.costEach ?? 0)}`)),
        h('span', { class: 'muted' }, t('materials.seams', { length: formatLength(app, bill?.seams ?? 0) })),
        button('CSV', () => void app.saveResult('export.bom', colorway ? { colorway } : {}), { icon: 'export', title: t('materials.csv') }),
      ),
      table(
        ['', t('common.name'), t('materials.details'), t('materials.each'), t('materials.unit'), t('materials.price'), t('materials.costEach'), t('materials.costTotal')],
        (bill?.rows ?? []).map((r) => [
          h('span', { class: 'tools' }, r.color ? h('span', { class: 'swatch', style: `background:${r.color}` }) : null, h('span', { class: 'muted' }, t(`materials.${r.section}`))),
          ((style) => (style ? styleName(style.kind, style) : r.name))(styleOfItem(app.state.garment.trims, r.item)),
          h('span', { class: 'muted' }, r.note, r.section === 'fabric' ? ` · ${t(r.nested ? 'materials.nested' : 'materials.notNested', { area: r.area.toFixed(2) })}` : ''),
          r.each.toFixed(r.unit === 'piece' ? 0 : 3),
          select(units[r.section].map((v) => ({ value: v as string, label: t(`unit.${v}`) })), r.unit, (unit) => app.run('bom.set-cost', { item: r.item, unit })),
          numberField(r.price, { min: 0, max: 1e7, step: 0.1, digits: 2 }, (price) => app.run('bom.set-cost', { item: r.item, price })),
          money(r.costEach),
          money(r.costTotal),
        ]),
      ),
      h('p', { class: 'muted' }, t('materials.hint')),
    );
  };
  return { root, render };
}

// ---- pieces ---------------------------------------------------------------------------------------

function piecesTab(app: App): Tab {
  const root = h('div', { class: 'bench-main' });
  let ticked = new Set<number>();
  const render = () => {
    const g = app.state.garment;
    const p = production(app);
    ticked = new Set([...ticked].filter((id) => g.patterns.some((x) => x.id === id)));
    /** What is changed in a ticked row is changed in all of them, as one step. */
    const all = (id: number) => (ticked.has(id) ? [...ticked] : [id]);
    const each = (id: number, command: string, args: Record<string, unknown>) => {
      const gesture = app.gesture();
      for (const pattern of all(id)) app.run(command, { pattern, ...args, gesture });
    };
    const thumb = (id: number) => {
      const flat = app.state.shapes.find((s) => s.pattern === id)?.edges.flat() ?? [];
      const xs = flat.filter((_, i) => i % 2 === 0);
      const ys = flat.filter((_, i) => i % 2 === 1);
      const [x0, y0, w, hgt] = [Math.min(...xs), Math.min(...ys), Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys)];
      const canvas = h('canvas', { width: 48, height: 48, class: 'piece-thumb' });
      const ctx = canvas.getContext('2d');
      const k = 44 / Math.max(w, hgt, 1);
      if (ctx) {
        ctx.strokeStyle = getComputedStyle(document.documentElement).getPropertyValue('--ink-1').trim() || '#808080';
        ctx.beginPath();
        xs.forEach((x, i) => ctx.lineTo(24 + (x - x0 - w / 2) * k, 24 - (ys[i]! - y0 - hgt / 2) * k));
        ctx.closePath();
        ctx.stroke();
      }
      return canvas;
    };
    setChildren(
      root,
      h('div', { class: 'bench-row' }, h('span', { class: 'muted' }, t('piecesTable.hint')), button('CSV', () => void app.exportAs('pattern-table'), { icon: 'export', title: t('file.exportTable') })),
      table(
        ['', '', t('piecesTable.number'), t('common.name'), t('cutting.role'), t('pattern.fabric'), t('cutting.grain'), t('piecesTable.shrink'), t('cutting.count'), t('piecesTable.mirror'), t('piecesTable.description'), t('cutting.stage'), t('piecesTable.versions')],
        g.patterns.map((x) => {
          const c = x.cutting;
          const info = p.pieces?.find((y) => y.pattern === x.id);
          const roll = p.rolls?.find((r) => r.fabric === x.fabric);
          const versions = (p.versions ?? []).filter((v) => v.pattern.id === x.id);
          return [
            h('input', { type: 'checkbox', checked: ticked.has(x.id), 'aria-label': x.name, onchange: () => { if (!ticked.delete(x.id)) ticked.add(x.id); } }),
            thumb(x.id),
            textCell(info?.number ?? '', (number) => app.run('pattern.set-info', { patterns: all(x.id), number }), t('piecesTable.number')),
            textCell(x.name, (name) => each(x.id, 'pattern.rename', { name }), t('common.name')),
            select((['main', 'lining', 'interlining', 'trim', 'template'] as const).map((v) => ({ value: v, label: t(`role.${v}`) })), c?.role ?? 'main', (role) => each(x.id, 'pattern.set-cutting', { role })),
            select(g.fabrics.map((f) => ({ value: f.id, label: f.name })), x.fabric, (fabric) => each(x.id, 'pattern.set-fabric', { fabric })),
            numberField(c?.grain ?? 0, { min: -180, max: 180, unit: '°' }, (grain) => each(x.id, 'pattern.set-cutting', { grain })),
            h('span', { class: 'tools', title: t('piecesTable.shrinkHint') }, numberField(roll?.shrinkWeft ?? 0, { min: -50, max: 50, step: 0.5, digits: 1, unit: '%' }, (shrink_weft) => app.run('fabric.set-roll', { fabric: x.fabric, shrink_weft })), numberField(roll?.shrinkWarp ?? 0, { min: -50, max: 50, step: 0.5, digits: 1, unit: '%' }, (shrink_warp) => app.run('fabric.set-roll', { fabric: x.fabric, shrink_warp }))),
            numberField(c?.count ?? 1, { min: 0, max: 1000 }, (count) => each(x.id, 'pattern.set-cutting', { count: Math.round(count) })),
            select((['none', 'horizontal', 'vertical'] as const).map((v) => ({ value: v, label: t(`mirror.${v}`) })), info?.mirror ?? 'none', (mirror) => app.run('pattern.set-info', { patterns: all(x.id), mirror })),
            textCell(info?.description ?? '', (description) => app.run('pattern.set-info', { patterns: all(x.id), description }), t('piecesTable.description')),
            select((['drafting', 'checked', 'final'] as const).map((v) => ({ value: v, label: t(`stage.${v}`) })), c?.stage ?? 'drafting', (stage) => each(x.id, 'pattern.set-cutting', { stage })),
            h(
              'span',
              { class: 'tools' },
              versions.length > 0 ? select([{ value: 0, label: t('piecesTable.now') }, ...versions.map((v) => ({ value: v.id, label: v.name }))], 0, (version) => version && app.run('pattern.restore-version', { version })) : null,
              iconButton('save', t('piecesTable.keep'), () => app.run('pattern.keep-version', { pattern: x.id })),
            ),
          ];
        }),
      ),
    );
  };
  return { root, render };
}

// ---- the panel ------------------------------------------------------------------------------------

export function productionPanel(app: App, view: () => View3d | null): HTMLElement {
  const tabs = h('div', { class: 'tabs', role: 'tablist' });
  const body = h('div', { class: 'bench-body' });
  const root = h('section', { class: 'bench' }, h('div', { class: 'bench-head' }, tabs, iconButton('close', t('frame.hide'), () => app.setUi({ bench: null }))), body);
  const made = new Map<Bench, Tab>();
  const make: Record<Bench, () => Tab> = {
    colors: () => colorsTab(app, view),
    sizes: () => sizesTab(app),
    measures: () => measuresTab(app),
    materials: () => materialsTab(app),
    pieces: () => piecesTab(app),
  };
  const render = () => {
    const open = app.ui.bench;
    root.hidden = open === null;
    if (open === null) return;
    root.setAttribute('aria-label', t('bench.title'));
    setChildren(tabs, BENCHES.map((b) => h('button', { class: 'tab', type: 'button', role: 'tab', 'aria-selected': String(b === open), onclick: () => app.setUi({ bench: b }) }, h('span', { class: 'tab-name' }, t(`bench.${b}`)))));
    let tab = made.get(open);
    if (!tab) {
      tab = make[open]();
      made.set(open, tab);
    }
    if (body.firstChild !== tab.root) setChildren(body, tab.root);
    tab.render();
  };
  // While a field of it is being typed in, it is drawn again only once that is done.
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return root;
}

export const modelFile = (app: App, format: string, thick = false) => void app.saveResult('export.model', { format, thick });
