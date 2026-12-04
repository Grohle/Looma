// The frame around the two views: header, the garment's contents on the left, the bar with the
// one button that matters at the bottom, the tools floating over each view.

import { exportMenu } from './formats';
import { aroundMenu } from './around';
import { toolBar } from './files';
import { artGizmo, graphicCard } from '../art-tools';
import { fabricsList, fabricSwatch } from './fabrics';
import { graphicsList } from './graphics';
import type { App, Layout, Tab, Tool } from '../app';
import { button, iconButton, segmented } from '../controls';
import { h, icon, type IconName, setChildren } from '../dom';
import { BENCHES, production } from '../production';
import type { Nesting } from '../nesting';
import { t } from '../strings';
import type { View2d } from '../view2d';
import type { View3d } from '../view3d';
import { rail, resizer, togglePanel, togglePanels } from './frame';
import { autoSewButton, sewCard } from './sewing';
import { trimCard, trimsList } from './trims';
import { detailCard, detailsList } from './details';
import { openPictures } from './pictures';
import { openReview } from './review';
import { openDrafter } from './drafter';
import { startDrafting } from '../drafts2d';
import { openSizeReview } from './size-review';
import { cardButton } from './room';
import { doctorIssues, formatLength, patternName, seamLengths } from './inspector';
import { objectsList } from './wares';

const BLOCKS = ['t-shirt', 'skirt', 'dress', 'trousers'] as const;

/** A menu that opens under a button and closes on the next click anywhere, or on Escape. */
export function menu(anchor: HTMLElement, items: (({ label: string; icon?: IconName; kbd?: string; run: () => void; disabled?: boolean } | 'line' | { heading: string }) | null)[]): void {
  document.querySelector('.menu')?.remove();
  const el = h(
    'div',
    { class: 'menu floating', role: 'menu' },
    items.map((item) => {
      if (item === null) return null;
      if (item === 'line') return h('div', { class: 'menu-line' });
      if ('heading' in item) return h('div', { class: 'menu-heading' }, item.heading);
      return h(
        'button',
        {
          class: 'menu-item',
          type: 'button',
          role: 'menuitem',
          disabled: item.disabled,
          onclick: () => {
            el.remove();
            item.run();
          },
        },
        item.icon ? icon(item.icon, 14) : h('span', { class: 'menu-gap' }),
        h('span', { class: 'menu-label' }, item.label),
        item.kbd ? h('kbd', null, item.kbd) : null,
      );
    }),
  );
  document.body.appendChild(el);
  const r = anchor.getBoundingClientRect();
  const width = el.offsetWidth;
  el.style.left = `${Math.max(8, Math.min(window.innerWidth - width - 8, r.left))}px`;
  el.style.top = `${Math.min(window.innerHeight - el.offsetHeight - 8, r.bottom + 4)}px`;
  const close = (e: Event) => {
    if (e instanceof KeyboardEvent && e.key !== 'Escape') return;
    if (e instanceof MouseEvent && el.contains(e.target as Node)) return;
    el.remove();
    document.removeEventListener('pointerdown', close, true);
    document.removeEventListener('keydown', close, true);
  };
  setTimeout(() => {
    document.addEventListener('pointerdown', close, true);
    document.addEventListener('keydown', close, true);
  });
  (el.querySelector('button:not([disabled])') as HTMLElement | null)?.focus();
}

const MOD = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘' : 'Ctrl';

export function header(app: App, view3d: () => View3d | null, openPlugins: () => void, openPreferences: () => void): HTMLElement {
  const name = h('button', { class: 'doc-name', type: 'button', title: t('header.rename') });
  const dirty = h('span', { class: 'dot dot-full dirty', title: t('header.unsaved') });
  const undo = iconButton('undo', t('edit.undo'), () => app.run('edit.undo'), { kbd: `${MOD}+Z` });
  const redo = iconButton('redo', t('edit.redo'), () => app.run('edit.redo'), { kbd: `${MOD}+Shift+Z` });
  const layout = h('div', { class: 'layout-switch' });
  const more = h(
    'button',
    {
      class: 'brand',
      type: 'button',
      'aria-haspopup': 'menu',
      onclick: () =>
    menu(more, [
      { label: t('file.new'), icon: 'file', run: () => app.newGarment() },
      { heading: t('file.newFrom') },
      ...BLOCKS.map((block) => ({ label: t(`block.${block}`), run: () => app.newGarment(block) })),
      'line',
      { label: t('file.open'), icon: 'open', kbd: `${MOD}+O`, run: () => void app.open() },
      { label: t('files.importPatterns'), run: () => void app.importPatterns() },
      { label: t('file.save'), icon: 'save', kbd: `${MOD}+S`, run: () => void app.save() },
      { label: t('file.saveAs'), kbd: `${MOD}+Shift+S`, run: () => void app.save(true) },
      'line',
      { heading: t('file.export') },
      { label: t('file.exportRepackshot'), icon: 'camera', run: () => void app.exportAs('repackshot') },
      { label: t('file.exportObj'), icon: 'export', run: () => void app.exportAs('obj') },
      { label: t('file.exportSvg'), run: () => void app.exportAs('svg') },
      { label: t('file.exportDxf'), run: () => void app.exportAs('dxf') },
      { label: t('files.dwg'), run: () => void app.exportAs('dwg') },
      { label: t('files.blocks'), run: () => void app.exportAs('dxf', { style: 'blocks', sizes: 'all' }) },
      { label: t('files.pdf'), run: () => void app.exportAs('pdf', { paper: 'a4' }) },
      { label: t('files.plt'), run: () => void app.exportAs('plt') },
      { label: t('files.glb'), run: () => void app.exportAs('model', { format: 'glb' }) },
      ...exportMenu(app),
      { label: t('files.stl'), run: () => void app.exportAs('model', { format: 'stl', thick: true }) },
      { label: t('files.ply'), run: () => void app.exportAs('model', { format: 'ply' }) },
      { label: t('file.exportTable'), run: () => void app.exportAs('pattern-table') },
      {
        label: t('file.picture'),
        icon: 'camera',
        run: () => {
          const view = view3d();
          if (view) {
            view.draw();
            void app.savePicture(view.canvas);
          }
        },
      },
      { label: t('picture.open'), icon: 'layers', run: () => openPictures(app) },
      'line',
      { heading: t('files.menu') },
      ...aroundMenu(app),
      'line',
      { heading: t('bench.title') },
      ...BENCHES.map((bench) => ({ label: t(`bench.${bench}`), run: () => app.setUi({ bench }) })),
      'line',
      { label: t('timeline.title'), icon: 'play', run: () => app.setUi({ timeline: !app.ui.timeline, bench: null }) },
      { label: t('review.open'), icon: 'layers', run: () => openReview(app) },
      { label: t('sizeReview.open'), icon: 'grade', run: () => openSizeReview(app) },
      { label: t('remark.note'), icon: 'pin', run: () => app.setUi({ roomTool: 'note', remarks: true, layout: app.ui.layout === 'table' ? 'both' : app.ui.layout }) },
      { label: t('remark.sketch'), icon: 'pen', run: () => app.setUi({ roomTool: 'sketch', remarks: true, layout: app.ui.layout === 'table' ? 'both' : app.ui.layout }) },
      { label: t('remark.show'), icon: app.ui.remarks ? 'eye' : 'eyeOff', run: () => app.setUi({ remarks: !app.ui.remarks }) },
      { label: t('light.marks'), icon: app.ui.lamps ? 'eye' : 'eyeOff', run: () => app.setUi({ lamps: !app.ui.lamps }) },
      'line',
      { heading: t('frame.view') },
      { label: t('frame.left'), icon: 'panelLeft', run: () => togglePanel(app, 'left') },
      { label: t('frame.right'), icon: 'panelRight', run: () => togglePanel(app, 'right') },
      { label: t('frame.both'), kbd: 'Tab', run: () => togglePanels(app) },
      { label: t('help.toggle'), icon: 'help', kbd: '?', run: () => app.setUi({ help: !app.ui.help }) },
      'line',
      { label: t('prefs.open'), icon: 'sliders', run: openPreferences },
      { label: t('plugins.open'), icon: 'pieces', run: openPlugins },
      { label: t('catalog.open'), icon: 'catalog', run: () => app.setUi({ catalog: true }) },
      { label: app.ui.lang === 'es' ? 'English' : 'Español', icon: 'globe', run: () => app.setUi({ lang: app.ui.lang === 'es' ? 'en' : 'es' }) },
      {
        label: app.ui.theme === 'light' ? t('theme.dark') : t('theme.light'),
        icon: app.ui.theme === 'light' ? 'moon' : 'sun',
        run: () => app.setUi({ theme: app.ui.theme === 'light' ? 'dark' : 'light' }),
      },
      app.updates ? { label: app.updates.menuLabel(), icon: 'reset', run: () => app.updates?.open() } : null,
      { label: `Looma ${app.state.version}`, icon: 'info', run: () => app.say(t('about.line', { version: app.state.version })) },
    ]),
    },
    icon('logo', 22),
    icon('caret', 12),
  );
  name.addEventListener('click', () => {
    const input = h('input', { class: 'text-input doc-name-input', type: 'text', value: app.state.garment.name, maxlength: 120 });
    const done = (commit: boolean) => {
      if (commit && input.value.trim() && input.value !== app.state.garment.name) app.run('project.rename', { name: input.value });
      input.replaceWith(name);
    };
    input.addEventListener('blur', () => done(true));
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') input.blur();
      if (e.key === 'Escape') done(false);
    });
    name.replaceWith(input);
    input.select();
  });
  const search = h('button', { class: 'search', type: 'button', onclick: () => app.setUi({ palette: true }) }, icon('search', 14), h('span', null, t('palette.placeholder')), h('kbd', null, `${MOD} K`));
  const root = h(
    'header',
    { class: 'header' },
    h('div', { class: 'header-side' }, more, name, dirty),
    h('div', { class: 'header-mid' }, layout),
    h('div', { class: 'header-side header-end' }, search, undo, redo),
  );
  const render = () => {
    name.textContent = app.state.garment.name;
    name.title = `${app.state.garment.name}. ${t('header.rename')}`;
    more.title = t('header.menu');
    more.setAttribute('aria-label', `Looma: ${t('header.menu')}`);
    search.title = t('palette.placeholder');
    dirty.style.visibility = app.dirty ? 'visible' : 'hidden';
    undo.disabled = !app.state.undo;
    redo.disabled = !app.state.redo;
    undo.title = app.state.undo ? `${t('edit.undo')}: ${app.label(app.state.undo)} (${MOD}+Z)` : t('edit.undo');
    redo.title = app.state.redo ? `${t('edit.redo')}: ${app.label(app.state.redo)} (${MOD}+Shift+Z)` : t('edit.redo');
    setChildren(
      layout,
      segmented<Layout>(
        [
          { value: 'table', label: t('layout.table'), icon: 'table' },
          { value: 'both', label: t('layout.both'), icon: 'split' },
          { value: 'room', label: t('layout.room'), icon: 'room' },
          { value: 'nest', label: t('layout.nest'), icon: 'nest' },
          { value: 'render', label: t('layout.render'), icon: 'camera' },
          { value: 'animation', label: t('layout.animation'), icon: 'play' },
        ],
        app.ui.layout,
        (value) => app.setUi({ layout: value }),
      ),
    );
  };
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return root;
}

export function leftPanel(app: App): HTMLElement {
  const list = h('div', { class: 'panel-body list' });
  const tabs = h('div', { class: 'tabs', role: 'tablist' });
  const add = iconButton('plus', t('left.add'), () =>
    menu(add, [
      { heading: t('left.blocks') },
      ...BLOCKS.map((block) => ({ label: t(`block.${block}`), run: () => app.run('block.add', { block }) })),
      { label: t('drafter.open'), icon: 'table' as IconName, run: () => openDrafter(app) },
      'line',
      { heading: t('left.draw') },
      { label: t('tool.rectangle'), icon: 'rectangle' as IconName, kbd: 'M', run: () => app.setUi({ tool: 'rectangle', layout: app.ui.layout === 'room' ? 'both' : app.ui.layout }) },
      { label: t('tool.ellipse'), icon: 'ellipse' as IconName, kbd: 'L', run: () => app.setUi({ tool: 'ellipse', layout: app.ui.layout === 'room' ? 'both' : app.ui.layout }) },
      { label: t('tool.pen'), icon: 'pen' as IconName, kbd: 'P', run: () => app.setUi({ tool: 'pen', layout: app.ui.layout === 'room' ? 'both' : app.ui.layout }) },
      ...(['pen', 'rectangle', 'ellipse'] as const).map((tool) => ({ label: t(`drafts.${tool === 'pen' ? 'line' : tool}`), icon: tool as IconName, run: () => startDrafting(app, tool) })),
      'line',
      { label: t('left.addFabric'), icon: 'fabric' as IconName, run: () => addFabric() },
      { label: t('left.importObject'), icon: 'open' as IconName, run: () => void app.importModel('object') },
      { label: t('left.importMannequin'), icon: 'body' as IconName, run: () => void app.importModel('mannequin') },
    ]),
  );
  const addFabric = () => {
    const made = app.run<{ fabric: number }>('fabric.add');
    if (made) app.setUi({ tab: 'fabrics', selection: { kind: 'fabric', id: made.fabric } });
  };
  const TAB_ICONS: Record<Tab, IconName> = { pieces: 'pieces', seams: 'seam', fabrics: 'fabric', graphics: 'picture', trims: 'button', details: 'paint', objects: 'arrange' };
  const heading = h('h2', { class: 'panel-title' });
  const root = h(
    'aside',
    { class: 'panel panel-left' },
    h('div', { class: 'panel-main' }, h('div', { class: 'panel-head' }, heading, h('div', { class: 'tools' }, add, iconButton('panelLeft', t('frame.hide'), () => togglePanel(app, 'left'), { kbd: 'Tab' }))), tabs, list),
    rail(app, 'left', () => (['pieces', 'seams', 'fabrics', 'graphics', 'trims', 'details', 'objects'] as Tab[]).map((tab) => ({ icon: TAB_ICONS[tab], label: t(`left.${tab}`), run: () => app.setUi({ tab }) }))),
    resizer(app, 'left'),
  );

  const row = (selected: boolean, onClick: () => void, ...children: (Node | string | null)[]) => h('button', { class: `list-row${selected ? ' selected' : ''}`, type: 'button', onclick: onClick }, children);

  const render = () => {
    const g = app.state.garment;
    const s = app.ui.selection;
    heading.textContent = t('left.title');
    root.setAttribute('aria-label', t('left.title'));
    const counts: Record<Tab, number> = { pieces: g.patterns.length, seams: g.seams.length, fabrics: g.fabrics.length, graphics: g.artwork.graphics?.length ?? 0, trims: g.trims.fasteners.length + g.trims.topstitches.length + g.trims.pipings.length + g.trims.bindings.length + g.trims.zippers.length, details: g.details.paints.length + g.details.tapes.length + g.details.bonds.length, objects: g.props.length };
    const counts: Record<Tab, number> = { pieces: g.patterns.length, seams: g.seams.length, fabrics: g.fabrics.length, graphics: g.artwork.graphics?.length ?? 0, trims: g.trims.fasteners.length + g.trims.topstitches.length + g.trims.pipings.length + g.trims.bindings.length + g.trims.zippers.length + g.trims.puckering.length, objects: g.props.length };
    const counts: Record<Tab, number> = { pieces: g.patterns.length, seams: g.seams.length, fabrics: g.fabrics.length, graphics: g.artwork.graphics?.length ?? 0, trims: g.trims.fasteners.length + g.trims.topstitches.length + g.trims.pipings.length + g.trims.bindings.length + g.trims.zippers.length + g.trims.puckering.length + g.trims.glues.length, objects: g.props.length };
    const counts: Record<Tab, number> = { pieces: g.patterns.length, seams: g.seams.length, fabrics: g.fabrics.length, graphics: g.artwork.graphics?.length ?? 0, trims: g.trims.fasteners.length + g.trims.topstitches.length + g.trims.pipings.length + g.trims.bindings.length + g.trims.zippers.length + g.trims.puckering.length + g.trims.glues.length + g.trims.lacings.length, objects: g.props.length };
    setChildren(
      tabs,
      (['pieces', 'seams', 'fabrics', 'graphics', 'trims', 'details', 'objects'] as Tab[]).map((tab) =>
        h('button', { class: 'tab', type: 'button', role: 'tab', 'aria-selected': String(app.ui.tab === tab), title: t(`left.${tab}`), onclick: () => app.setUi({ tab }) }, h('span', { class: 'tab-name' }, t(`left.${tab}`)), h('span', { class: 'count' }, String(counts[tab]))),
      ),
    );
    if (app.ui.tab === 'pieces') {
      setChildren(
        list,
        g.patterns.length === 0
          ? h(
              'div',
              { class: 'empty' },
              h('p', null, t('left.empty')),
              BLOCKS.map((block) => button(t(`block.${block}`), () => app.run('block.add', { block }))),
            )
          : g.patterns.map((p) => {
              const fabric = g.fabrics.find((f) => f.id === p.fabric);
              const active = (s?.kind === 'pattern' && s.id === p.id) || (!!s && 'pattern' in s && s.pattern === p.id);
              return row(active, () => app.select({ kind: 'pattern', id: p.id }), fabricSwatch(app, fabric), h('span', { class: 'row-name' }, p.name), h('span', { class: 'row-aux' }, fabric?.name ?? ''));
            }),
      );
    } else if (app.ui.tab === 'seams') {
      setChildren(
        list,
        autoSewButton(app),
        g.seams.length === 0
          ? h('div', { class: 'empty' }, h('p', null, t('left.noSeams')))
          : g.seams.map((seam, i) => {
              const [la, lb] = seamLengths(app, seam);
              const uneven = Math.min(la, lb) > 0 && Math.max(la, lb) / Math.min(la, lb) > 1.08;
              return row(
                s?.kind === 'seam' && s.id === seam.id,
                () => app.select({ kind: 'seam', id: seam.id }),
                h('span', { class: 'tag' }, String(i + 1)),
                h('span', { class: 'row-name' }, `${patternName(app, seam.a.pattern)} ↔ ${patternName(app, seam.b.pattern)}`),
                h('span', { class: `row-aux${uneven ? ' strong' : ''}` }, uneven ? `${formatLength(app, la)} / ${formatLength(app, lb)}` : formatLength(app, la)),
              );
            }),
      );
    } else if (app.ui.tab === 'graphics') {
      setChildren(list, graphicsList(app, row));
    } else if (app.ui.tab === 'trims') {
      setChildren(list, trimsList(app, row));
    } else if (app.ui.tab === 'details') {
      setChildren(list, detailsList(app, row));
    } else if (app.ui.tab === 'objects') {
      setChildren(list, objectsList(app));
    } else {
      // The colourways by their colours: one is worn by clicking it.
      const ways = production(app).colorways ?? [];
      const worn = ways.find((c) => c.id === production(app).colorway);
      setChildren(
        list,
        fabricsList(
          app,
          row,
          ways.length > 0
          ? h(
              'div',
              { class: 'list-ways' },
              ways.map((c) => h('button', { class: 'chip way-chip', type: 'button', 'aria-pressed': String(c === worn), title: t('colors.wear'), onclick: () => app.run('colorway.switch', { colorway: c.id }) }, c.looks.slice(0, 3).map((l) => h('span', { class: 'swatch', style: `background:${l.color}` })), c.name)),
              iconButton(app.ui.allWays ? 'eye' : 'eyeOff', t('colors.all'), () => app.setUi({ allWays: !app.ui.allWays }), { pressed: app.ui.allWays }),
            )
          : null,
          (f) => (app.ui.allWays ? h('span', { class: 'row-aux list-ways' }, ways.map((c) => h('span', { class: 'swatch', title: c.name, style: `background:${c.looks.find((l) => l.item === f.id)?.color ?? f.color}` }))) : h('span', { class: 'row-aux' }, `${Math.round(f.weight)} g/m²`)),
        ),
      );
    }
  };
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return root;
}

export function bottomBar(app: App, toggleDrape: () => void, resetDrape: () => void, nesting: Nesting): HTMLElement {
  // While nesting, the one button lays the pieces, and the one beside it takes them off.
  const nest = h('button', { class: 'btn btn-primary btn-big drape', type: 'button', onclick: () => nesting.start() });
  const clear = button(t('nest.clear'), () => app.run('marker.remove', { fabric: nesting.fabric }), { icon: 'reset' });
  const ways = iconButton('caret', t('nest.options'), () =>
    menu(ways, [
      { label: t('nest.again'), run: () => nesting.start() },
      { label: t('nest.pending'), run: () => nesting.start('pending') },
      { label: t('nest.improve'), run: () => nesting.start('improve') },
      { label: t('nest.rows'), run: () => app.run('marker.reset', { fabric: nesting.fabric }) },
    ]),
  );
  const drape = h('button', { class: 'btn btn-primary btn-big drape', type: 'button', onclick: toggleDrape });
  const reset = button(t('drape.reset'), resetDrape, { icon: 'reset', title: t('drape.resetHint') });
  const status = h('div', { class: 'status-line' });
  const bench = iconButton('table', t('bench.title'), () => app.setUi({ bench: app.ui.bench ? null : 'colors' }));
  const doctor = h('button', { class: 'btn doctor-chip', type: 'button', onclick: () => app.select(null) });
  const centre = h('div', { class: 'bottom-centre' }, reset, drape);
  const root = h('footer', { class: 'bottom' }, h('div', { class: 'bottom-left tools' }, bench, doctor), centre, status);
  let issuesAt = -1;
  const render = (change: string) => {
    const cloth = app.state.cloth;
    if (app.ui.layout === 'nest') {
      if (change === 'frame') return;
      const laid = nesting.report().fabrics.find((f) => f.fabric === nesting.fabric);
      setChildren(centre, clear, nest, ways);
      setChildren(nest, icon(nesting.running ? 'pause' : 'nest', 18), h('span', null, t(nesting.running ? 'nest.stop' : 'nest.start')), h('kbd', null, t('key.space')));
      nest.disabled = (laid?.wanted ?? 0) === 0;
      clear.disabled = (laid?.placed ?? 0) === 0 || nesting.running;
      ways.disabled = nest.disabled || nesting.running;
      status.textContent = nesting.running ? t('nest.improving') : '';
      return;
    }
    if (centre.firstChild !== reset) setChildren(centre, reset, drape);
    if (change !== 'frame') {
      setChildren(drape, icon(app.ui.draping ? 'pause' : 'play', 18), h('span', null, app.ui.draping ? t('drape.pause') : t('drape.start')), h('kbd', null, t('key.space')));
      drape.disabled = app.state.garment.patterns.length === 0;
      reset.disabled = !cloth.built;
      if (issuesAt !== app.state.revision || change === 'state') {
        issuesAt = app.state.revision;
        const issues = doctorIssues(app);
        const problems = issues.filter((i) => i.severity === 'problem').length;
        setChildren(
          doctor,
          icon(issues.length === 0 ? 'check' : 'doctor', 14),
          h('span', null, issues.length === 0 ? t('doctor.clean') : t('doctor.count', { count: issues.length })),
          problems > 0 ? h('span', { class: 'dot dot-full' }) : null,
        );
        doctor.title = t('doctor.hint');
      }
    }
    const parts: string[] = [];
    if (cloth.built) {
      parts.push(t('status.points', { count: cloth.points ?? 0 }));
      if ((cloth.seamGapMax ?? 0) > 1) parts.push(t('status.seams', { gap: (cloth.seamGapMax ?? 0).toFixed(0) }));
      else if (app.state.garment.seams.length > 0) parts.push(t('status.sewn'));
      if (app.ui.draping) parts.push(`${Math.round(app.ui.fps)} fps`);
      else if ((cloth.seconds ?? 0) > 0) parts.push((cloth.speed ?? 0) < 15 ? t('status.rest') : t('status.paused'));
    } else {
      parts.push(app.state.garment.patterns.length === 0 ? t('status.empty') : t('status.flat'));
    }
    status.textContent = parts.join('  ·  ');
  };
  app.subscribe(render);
  render('state');
  return root;
}

/** Each tool's icon and key, the keys of the drawing programs pattern makers already use. A blank starts a group. */
export const TOOL_BAR: ({ tool: Tool; icon: IconName; key: string } | null)[] = [
  { tool: 'select', icon: 'select', key: 'V' },
  { tool: 'direct', icon: 'direct', key: 'A' },
  null,
  { tool: 'pen', icon: 'pen', key: 'P' },
  { tool: 'add', icon: 'add', key: '+' },
  { tool: 'remove', icon: 'remove', key: '-' },
  { tool: 'convert', icon: 'convert', key: 'Shift+C' },
  { tool: 'bend', icon: 'bend', key: 'K' },
  null,
  { tool: 'rectangle', icon: 'rectangle', key: 'M' },
  { tool: 'ellipse', icon: 'ellipse', key: 'L' },
  null,
  { tool: 'sew', icon: 'sew', key: 'S' },
  { tool: 'note', icon: 'info', key: 'O' },
  { tool: 'notch', icon: 'seam', key: 'U' },
  { tool: 'symbol', icon: 'pieces', key: 'Y' },
  { tool: 'allowance', icon: 'inside', key: 'C' },
  { tool: 'trim', icon: 'button', key: 'B' },
  { tool: 'detail', icon: 'paint', key: 'E' },
  { tool: 'texture', icon: 'texture', key: 'T' },
  { tool: 'graphic', icon: 'picture', key: 'J' },
  { tool: 'grade', icon: 'grade', key: 'G' },
  { tool: 'measure', icon: 'measure', key: 'R' },
  { tool: 'hand', icon: 'hand', key: 'H' },
];

/** How many sentences explain each tool. */
const HELP_LINES: Record<Tool, number> = { select: 4, direct: 4, pen: 4, add: 2, remove: 1, convert: 3, bend: 2, rectangle: 1, ellipse: 1, sew: 4, note: 2, notch: 2, symbol: 2, allowance: 2, trim: 1, detail: 3, texture: 3, graphic: 1, grade: 3, measure: 3, hand: 1 };

/** The tools of the pattern table down its left side, and the card that says how the one in hand works. */
export function tableOverlay(app: App, view: View2d): HTMLElement[] {
  const bar = h('div', { class: 'ov tool-bar', role: 'toolbar', 'aria-orientation': 'vertical' });
  const card = h('div', { class: 'ov help-card', role: 'note' });
  const title = h('div', { class: 'ov ov-tr view-title' });
  const render = () => {
    const { tool, help } = app.ui;
    title.textContent = t('layout.table');
    bar.setAttribute('aria-label', t('table.tools'));
    setChildren(
      bar,
      // As the person arranged it (panels/files.ts): a group of tools is one button with the rest behind it.
      toolBar(
        app,
        (shown, more) => {
          const pick = (x: Tool) => app.setUi({ tool: x, sewFrom: null, ...(x === 'trim' ? { tab: 'trims' } : x === 'detail' ? { tab: 'details' } : x === 'graphic' ? { tab: 'graphics' } : {}) });
          const of = (x: Tool) => TOOL_BAR.find((b) => b?.tool === x)!;
          const b = iconButton(of(shown).icon, t(`tool.${shown}`), () => pick(shown), { pressed: tool === shown, kbd: of(shown).key, size: 20 });
          if (more.length === 0) return b;
          const caret: HTMLButtonElement = h('button', { class: 'tool-more', type: 'button', title: t('bar.more'), 'aria-label': t('bar.more'), onclick: () => menu(caret, more.map((x) => ({ label: t(`tool.${x}`), icon: of(x).icon, kbd: of(x).key, run: () => pick(x) }))) }, icon('caret', 8));
          b.addEventListener('contextmenu', (e) => {
            e.preventDefault();
            caret.click();
          });
          return h('span', { class: 'tool-group' }, b, caret);
        },
        () => h('span', { class: 'ov-gap' }),
      ),
      h('span', { class: 'ov-gap' }),
      iconButton('inside', t('table.inside'), () => app.setUi({ inside: !app.ui.inside }), { pressed: app.ui.inside, kbd: 'I', size: 20 }),
      iconButton('grid', t('table.fit'), () => view.fit(), { kbd: 'F', size: 20 }),
      iconButton('help', t('help.toggle'), () => app.setUi({ help: !help }), { pressed: help, kbd: '?', size: 20 }),
    );
    card.hidden = !help;
    const key = TOOL_BAR.find((x) => x?.tool === tool)?.key ?? '';
    const waiting = tool === 'sew' && (app.ui.sewRow.length > 0 || app.ui.sewFirst ? 'hint.sewRow' : app.ui.sewFrom ? 'hint.sewSecond' : null);
    setChildren(
      card,
      h('div', { class: 'help-head' }, h('strong', null, t(`tool.${tool}`)), h('kbd', null, key), iconButton('close', t('help.hide'), () => app.setUi({ help: false }), { size: 14 })),
      app.ui.inside && (tool === 'pen' || tool === 'rectangle' || tool === 'ellipse') ? h('p', null, t(tool === 'pen' ? 'help.insidePen' : 'help.inside')) : null,
      tool === 'trim' ? trimCard(app) : tool === 'detail' ? detailCard(app) : tool === 'graphic' ? graphicCard(app) : tool === 'sew' && !waiting ? sewCard(app) : waiting ? h('p', null, t(waiting)) : Array.from({ length: HELP_LINES[tool] }, (_, i) => h('p', null, t(`help.${`${tool}${i + 1}` as 'pen1'}`))),
    );
  };
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return [bar, title, card, artGizmo(app)];
}

/** View buttons over the fitting room. */
export function roomOverlay(app: App, view: View3d): HTMLElement[] {
  const bar = h('div', { class: 'ov ov-tl', role: 'toolbar', 'aria-label': t('room.views') });
  const title = h('div', { class: 'ov ov-tr view-title' });
  const hint = h('div', { class: 'ov ov-bl hint' });
  const render = () => {
    title.textContent = t('layout.room');
    const pinning = app.ui.roomTool === 'pin';
    hint.textContent = t(pinning ? 'room.pinHint' : app.ui.tool === 'sew' ? (app.ui.sewFirst || app.ui.sewRow.length > 0 ? 'hint.sewRow' : app.ui.sewFrom ? 'hint.sewSecond' : 'help.sew1') : app.ui.roomTool === 'note' ? 'remark.noteHint' : app.ui.roomTool === 'sketch' ? 'remark.sketchHint' : 'room.hint');
    const visible = app.state.garment.avatar.visible && app.state.view.show.mannequin;
    setChildren(
      bar,
      iconButton('front', t('room.front'), () => view.look('front'), { kbd: '1', size: 20 }),
      iconButton('side', t('room.side'), () => view.look('left'), { kbd: '3', size: 20 }),
      iconButton('room', t('room.threeQuarter'), () => view.look('three-quarter'), { kbd: '5', size: 20 }),
      h('span', { class: 'ov-gap' }),
      iconButton('sew', t('tool.sew'), () => app.setUi({ tool: app.ui.tool === 'sew' ? 'select' : 'sew', roomTool: 'hand', sewFrom: null }), { pressed: app.ui.tool === 'sew', kbd: 'S', size: 20 }),
      iconButton('pin', t('room.pin'), () => app.setUi({ roomTool: pinning || app.ui.roomTool === 'tack' ? 'hand' : 'pin', tackClip: null }), { pressed: pinning || app.ui.roomTool === 'tack', size: 20 }),
      iconButton(visible ? 'eye' : 'eyeOff', t('avatar.show'), () => {
        // Hidden in the file or only here: showing it undoes both, hiding it is only of the view.
        if (!visible && !app.state.garment.avatar.visible) app.run('avatar.set', { visible: true });
        app.run('view.show', { mannequin: !visible });
      }, { pressed: visible, size: 20 }),
      iconButton('joints', t('joint.show'), () => app.setUi({ posing: { ...app.ui.posing, on: !app.ui.posing.on } }), { pressed: app.ui.posing.on, disabled: app.state.garment.avatar.imported && !app.state.garment.avatar.rigged, size: 20 }),
      iconButton('body', t('avatar.title'), () => app.select(null), { size: 20 }),
      h('span', { class: 'ov-gap' }),
      cardButton(app, 'view', 'layers', t('card.view')),
      cardButton(app, 'map', 'map', t('card.map')),
      cardButton(app, 'measures', 'tape', t('card.measures')),
      cardButton(app, 'arrange', 'arrange', t('card.arrange')),
      cardButton(app, 'design', 'pen', t('card.design')),
    );
  };
  app.subscribe((change) => {
    if (change !== 'frame') render();
  });
  render();
  return [bar, title, hint];
}

export function toasts(app: App): HTMLElement {
  const root = h('div', { class: 'toasts', role: 'status', 'aria-live': 'polite' });
  app.subscribe(() => {
    setChildren(root, app.toast ? h('div', { class: `toast${app.toast.bad ? ' toast-bad' : ''}` }, app.toast.bad ? icon('warning', 14) : null, app.toast.text) : null);
  });
  return root;
}
