// Start-up: find the host, load the engine, build the window, and keep the two views in step
// with the garment.

import './styles/theme.css';
import './styles/layout.css';
import { Nesting } from './nesting';
import { nestInspector, nestPanel } from './panels/nest';
import { nestView } from './view-nest';
import './styles/components.css';
import './styles/plugins.css';
import './styles/trims.css';
import './styles/fabric.css';
import './styles/seeing.css';
import './styles/sewing.css';
import './styles/production.css';
import './styles/mannequin.css';
import './styles/nest.css';
import './styles/files.css';
import './styles/wares.css';
import './styles/stage.css';
import './styles/prefs.css';
import './styles/design.css';
import './styles/responsive.css';

import { App, type Layout, type Theme, TOOLS } from './app';
import { Autosave } from './autosave';
import { h, isTyping } from './dom';
import { CommandError, Engine, type ClothInfo } from './engine';
import { Host } from './host';
import { bottomBar, header, leftPanel, menu, roomOverlay, tableOverlay, toasts, TOOL_BAR } from './panels/chrome';
import { inspectorPanel } from './panels/inspector';
import { type JointsLayer, jointsLayer } from './panels/joints';
import { mountPalette, openForm } from './panels/palette';
import { openPictures } from './panels/pictures';
import { offerRecovery, openPreferences, restorePreferences } from './panels/preferences';
import { type RoomOverlay, roomOverlayLayer } from './panels/room';
import { renderUi } from './panels/render';
import { openReview } from './panels/review';
import { openSizeReview } from './panels/size-review';
import { roomCard } from './panels/seeing';
import { type StageRoom, stageRoom } from './panels/stage-room';
import { windRoom } from './panels/wind-room';
import { timelinePanel } from './panels/timeline';
import { viewfinder } from './panels/viewfinder';
import { applyFrame, togglePanels, viewSplitter } from './panels/frame';
import { pluginsUi } from './panels/plugins';
import { productionPanel } from './panels/production';
import { askLength, sewBar } from './panels/sewing';
import { tackBar } from './panels/holds';
import { holdsLayer, type HoldsLayer } from './holds';
import { startUpdates } from './panels/updates';
import { type KeyFunction, keysFor, keysOf, runKeys } from './shortcuts';
import { BENCHES } from './production';
import { finishRow, toSeams } from './sewing';
import { sewingLayer, type SewingLayer } from './sewing3d';
import { type Lang, setLang, t } from './strings';
import { cancelTrim, deleteTrims, setTrim } from './trims';
import { trimGrab } from './trims3d';
import { deleteDetails } from './details';
import { detailGrab } from './details3d';
import { tieGrab, tintProps } from './wares';
import { artGizmo, artGrab } from './art-tools';
import { chosenGraphics, copyGraphics } from './artwork';
import { copyFabric, pasteFabric } from './panels/fabrics';
import { type DesignLayer, designLayer } from './design3d';
import { type FileJointsLayer, fileJointsLayer } from './panels/skeleton';
import { type TapesLayer, tapesLayer } from './tapes3d';
import { installColorWindow } from './panels/colors';
import { takesMaps } from './panels/maptype';
import { View2d } from './view2d';
import { numberHelp } from './controls';
import { restoreDesk, startingGarment } from './desk';
import { aroundMenu } from './panels/around';
import { dropInBox } from './panels/blocks';
import { listenForMenu, openCalculator, setCalculator } from './panels/commands';
import { nextInGroup, openSheet, roomMarks } from './panels/files';
import { type Hold, hexToRgb, type Ray, View3d } from './view3d';

const root = document.getElementById('app') as HTMLElement;

function cssColor(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

function applyTheme(theme: Theme): void {
  const dark = theme === 'dark' || (theme === 'system' && !window.matchMedia('(prefers-color-scheme: light)').matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
}

async function boot(): Promise<void> {
  const params = new URLSearchParams(location.search);
  const queryLang = params.get('lang');
  if (queryLang === 'es' || queryLang === 'en') setLang(queryLang);
  root.append(h('div', { class: 'boot' }, t('boot.loading')));

  const host = new Host();
  await host.detect();
  const engine = await Engine.load(new URL('./engine/looma.wasm', document.baseURI).href);
  const app = new App(engine, host);
  installColorWindow(app);
  engine.execute('session.preferences', { theme: app.ui.theme });
  restorePreferences(app);
  const startLayout = await restoreDesk(app);
  if (startLayout) app.ui.layout = startLayout;
  setCalculator(app);
  numberHelp.open = openCalculator;
  app.opened = () => {
    if (app.state.garment.more?.showSheet) openSheet(app);
  };
  app.refresh();
  app.ui.theme = app.state.preferences.theme;
  if (queryLang === 'es' || queryLang === 'en') app.ui.lang = queryLang as Lang;
  const queryTheme = params.get('theme');
  if (queryTheme === 'dark' || queryTheme === 'light') app.ui.theme = queryTheme;
  const queryLayout = params.get('layout');
  if (queryLayout === 'both' || queryLayout === 'table' || queryLayout === 'room' || queryLayout === 'nest' || queryLayout === 'render') app.ui.layout = queryLayout as Layout;
  // What the address asks for is for this visit, like a choice made in the window.
  engine.execute('session.preferences', { theme: app.ui.theme });
  app.applyLang();
  applyTheme(app.ui.theme);

  // ---- the two views --------------------------------------------------------------------------
  const tableCanvas = h('canvas', { class: 'view-canvas', tabindex: 0, 'aria-label': t('layout.table') });
  const roomCanvas = h('canvas', { class: 'view-canvas', tabindex: 0, 'aria-label': t('layout.room') });
  const view2d = new View2d(tableCanvas, app);
  view2d.onDropped = (pattern) => dropInBox(app, pattern);
  listenForMenu(app, tableCanvas);
  listenForMenu(app, roomCanvas);
  let view3d: View3d | null = null;
  let roomNote: HTMLElement | null = null;
  let joints: JointsLayer | null = null;
  let sewing: SewingLayer | null = null;
  let holds: HoldsLayer | null = null;
  let overlay: RoomOverlay | null = null;
  let stage: StageRoom | null = null;
  let windMarks: Node | null = null;
  let designing: DesignLayer | null = null;
  let ownJoints: FileJointsLayer | null = null;
  let taping: TapesLayer | null = null;
  let finderNodes: Node[] = [];
  let finderOpen = false;
  try {
    view3d = new View3d(roomCanvas);
  } catch {
    roomNote = h('div', { class: 'view-note' }, t('boot.noWebgl'));
  }

  if (view3d) view3d.pictures = app.dress;
  let clothProblem = '';
  let stitchTimer = 0;
  let stitchCost = 0;
  const showProps = () => {
    if (!view3d) return;
    const { mesh, ranges } = engine.props();
    view3d.setProps(mesh, tintProps(app, ranges));
    // Stitching is drawn thread by thread: too much to follow a garment while it moves, and, when there
    // is a lot of it, while something is being dragged. It comes back when there is a pause.
    window.clearTimeout(stitchTimer);
    const all = !app.ui.draping && stitchCost < 16;
    const draw = (threads: boolean) => {
      const start = performance.now();
      const trims = engine.trims(threads);
      view3d?.setTrims(trims.mesh, trims.ranges);
      if (threads) stitchCost = performance.now() - start;
    };
    draw(all);
    if (!all && !app.ui.draping && app.state.garment.trims.topstitches.length + app.state.garment.trims.bindings.length > 0) stitchTimer = window.setTimeout(() => draw(!app.ui.draping), 200);
  };
  /** Shows the cloth as it is; with `build`, cuts it from the patterns first if it is not there. */
  const showCloth = (build: boolean): boolean => {
    if (!view3d) return false;
    try {
      const mesh = app.state.garment.patterns.length > 0 ? engine.cloth(build) : null;
      view3d.setCloth(mesh, app.dress.now());
      const { positions, ranges } = engine.lines();
      view3d.setLines(positions, ranges);
      if (build) app.state = engine.state();
      view3d.setPins(app.state.garment.pins.map((p) => p.to));
      // Objects fastened to the cloth move with it.
      showProps();
      clothProblem = '';
      return mesh !== null;
    } catch (error) {
      view3d.setCloth(null, app.dress.now());
      const message = error instanceof CommandError ? error.message : String(error);
      // Said once per problem, not on every step of the drag that causes it.
      if (message !== clothProblem) app.say(message, true);
      clothProblem = message;
      return false;
    }
  };

  const bodyShown = () => app.state.garment.avatar.visible && app.state.view.show.mannequin && !app.state.view.alone;

  // Cutting the cloth again after every step of a drag would make dragging heavy: wait for a
  // short pause instead.
  let meshTimer = 0;
  const showBody = () => {
    if (!view3d) return;
    const { avatar } = app.state.garment;
    const color = avatar.figure?.skin?.color;
    view3d.bodyColor = color ? hexToRgb(color) : [0.62, 0.62, 0.62];
    view3d.seeThrough = app.ui.posing.on && app.ui.posing.xray;
    view3d.setBody(engine.body(), bodyShown());
    joints?.refresh();
  };
  const syncRoom = () => {
    if (!view3d) return;
    showBody();
    showProps();
    if (app.state.cloth.built) {
      showCloth(false);
    } else {
      window.clearTimeout(meshTimer);
      meshTimer = window.setTimeout(() => {
        if (!app.state.cloth.built && !app.ui.draping) showCloth(true);
        app.frame();
      }, 180);
    }
  };

  const syncColors = () => {
    const paper = cssColor('--viewport-bg');
    const ink = cssColor('--ink-0');
    view2d.paper = paper;
    view2d.ink = ink;
    view2d.draw();
    if (view3d) {
      view3d.background = hexToRgb(paper);
      view3d.ink = hexToRgb(ink);
      view3d.requestDraw();
    }
  };

  // ---- draping --------------------------------------------------------------------------------
  let calm = 0;
  let last = 0;
  let frames = 0;
  const stopDraping = () => {
    if (!app.ui.draping) return;
    app.setUi({ draping: false });
    app.refresh();
  };
  const tick = (now: number) => {
    if (!app.ui.draping) return;
    try {
      const info = engine.execute<ClothInfo>('sim.step', { frames: 1 });
      app.state.cloth = info;
      if (app.state.film.recording) {
        app.state.film = engine.execute<typeof app.state.film>('timeline.film');
        if (!app.state.film.recording) {
          stopDraping();
          return;
        }
        calm = 0;
      }
      if (info.moves || app.state.mannequin.moves) showBody();
      app.state.mannequin.moves = info.moves ?? false;
      showCloth(false);
      if (last > 0) app.ui.fps = app.ui.fps * 0.9 + (1000 / Math.max(now - last, 1)) * 0.1;
      last = now;
      calm = !holding && !info.moves && (info.speed ?? 0) < 12 && info.sewn !== false ? calm + 1 : 0;
      app.frame();
      // What is measured follows the cloth, a few times a second.
      if (++frames % 12 === 0) overlay?.refresh();
      if (calm > 45) {
        root.dataset.settled = '1';
        stopDraping();
        return;
      }
    } catch (error) {
      stopDraping();
      app.say(error instanceof Error ? error.message : String(error), true);
      return;
    }
    requestAnimationFrame(tick);
  };
  let holding = false;
  const toggleDrape = () => {
    if (app.ui.draping) {
      stopDraping();
      return;
    }
    if (app.state.garment.patterns.length === 0 && !app.state.mannequin.moves) return;
    if (app.state.garment.patterns.length > 0 && !showCloth(true)) return;
    calm = 0;
    last = 0;
    delete root.dataset.settled;
    app.setUi({ draping: true, layout: app.ui.layout === 'table' ? 'both' : app.ui.layout });
    requestAnimationFrame(tick);
  };
  const resetDrape = () => {
    stopDraping();
    app.run('sim.reset');
  };

  // Taking hold of the garment in the fitting room. Before it is draped, a drag moves the piece
  // to where it should start; once draped, it pulls the cloth as a hand would.
  interface Picked {
    hit: boolean;
    pattern: number;
    x: number;
    y: number;
    z: number;
    /** The same point on the pattern. */
    u: number;
    v: number;
  }
  const rayArgs = (ray: Ray) => ({ ox: ray.origin[0], oy: ray.origin[1], oz: ray.origin[2], dx: ray.direction[0], dy: ray.direction[1], dz: ray.direction[2] });
  // A picture dropped on a piece asks what kind of map it is for the piece's fabric (panels/maptype.ts).
  takesMaps(app, tableCanvas, (x, y) => {
    const r = tableCanvas.getBoundingClientRect();
    return view2d.pieceUnder(view2d.toWorld(x - r.left, y - r.top))?.fabric ?? null;
  });
  takesMaps(app, roomCanvas, (x, y) => {
    if (!view3d || (!app.state.cloth.built && !showCloth(true))) return null;
    const hit = engine.execute<Picked>('sim.pick', rayArgs(view3d.rayAt(x, y)));
    return hit.hit ? (app.state.garment.patterns.find((p) => p.id === hit.pattern)?.fabric ?? null) : null;
  });
  const grab = (ray: Ray): Hold | null => {
    if (!view3d) return null;
    if (stage?.click(ray)) return { move: () => undefined, end: () => undefined };
    const taped = taping?.grab(ray);
    if (taped !== undefined) return taped;
    const drawn = designing?.grab(ray);
    if (drawn !== undefined) return drawn;
    const own = overlay?.grab(ray);
    if (own !== undefined) return own;
    if (app.state.garment.patterns.length === 0) return null;
    const view = view3d;
    if (!app.state.cloth.built && !showCloth(true)) return null;
    const draped = (app.state.cloth.seconds ?? 0) > 0;
    try {
      if (app.ui.ware.tying) return tieGrab(app, rayArgs, ray);
      if (app.ui.tool === 'trim') return trimGrab(app, rayArgs, ray);
      if (app.ui.tool === 'detail') return detailGrab(app, rayArgs, ray);
      if (app.ui.tool === 'texture' || app.ui.tool === 'graphic') return artGrab(app, rayArgs, ray);
      if (app.ui.tool === 'sew' && app.ui.roomTool === 'hand') return sewing?.grab(ray) ?? null;
      if (app.ui.roomTool === 'pin' || app.ui.roomTool === 'tack') return holds?.grab(ray) ?? null;
      if (!draped) {
        const hit = engine.execute<Picked>('sim.pick', rayArgs(ray));
        const pattern = app.state.garment.patterns.find((p) => p.id === hit.pattern);
        if (!hit.hit || !pattern) return null;
        app.select({ kind: 'pattern', id: pattern.id });
        const start: [number, number, number] = [hit.x, hit.y, hit.z];
        const from = pattern.placement.origin;
        const gesture = app.gesture();
        return {
          move: (r) => {
            const p = view.onViewPlane(r, start);
            app.run('pattern.place', { pattern: pattern.id, x: from[0] + p[0] - start[0], y: from[1] + p[1] - start[1], z: from[2] + p[2] - start[2], gesture }, true);
            // Shown at once, not after the usual pause: the piece must follow the hand.
            showCloth(true);
          },
          end: () => app.refresh(),
        };
      }
      const hit = engine.execute<Picked>('sim.grab', rayArgs(ray));
      if (!hit.hit) return null;
      const start: [number, number, number] = [hit.x, hit.y, hit.z];
      holding = true;
      if (!app.ui.draping) toggleDrape();
      return {
        move: (r) => {
          const p = view.onViewPlane(r, start);
          try {
            engine.execute('sim.drag', { x: p[0], y: p[1], z: p[2] });
          } catch {
            // The cloth was rebuilt under the hand: there is nothing left to pull.
          }
        },
        end: () => {
          holding = false;
          engine.execute('sim.release');
        },
      };
    } catch (error) {
      holding = false;
      if (error instanceof CommandError) app.say(error.message, true);
      return null;
    }
  };
  // The camera is the engine's: what a person does with the mouse is told to it, and what a command
  // does to it is taken over here.
  let camera = '';
  if (view3d) {
    const view = view3d;
    view.onGrab = grab;
    overlay = roomOverlayLayer(app, view, () => showCloth(true));
    const over = overlay;
    joints = jointsLayer(app, view);
    ownJoints = fileJointsLayer(app, view);
    const theirs = ownJoints;
    taping = tapesLayer(app, view, () => showCloth(true));
    const tapeMarks = taping;
    const threads = sewingLayer(app, view, askLength);
    sewing = threads;
    designing = designLayer(app, view, () => showCloth(true));
    const [marks, drawn, lines] = [joints, view.onDraw, designing];
    const held = holdsLayer(app, view);
    holds = held;
    view.onDraw = () => {
      drawn?.();
      marks.draw();
      theirs.draw();
      tapeMarks.draw();
      threads.draw();
      lines.draw();
      held.draw();
    };
    view.onHover = (ray) => {
      over.hover(ray);
      tapeMarks.hover(ray);
      threads.hover(ray);
      lines.hover(ray);
    };
    view.onCamera = () => {
      // With the viewfinder open the room is looked at from anywhere: the camera is moved by its gizmo.
      if (app.ui.viewfinder) return;
      const c = view.cameraData;
      c.yaw = ((c.yaw % 360) + 360) % 360;
      app.state.view.camera = engine.execute('view.camera', { ...c });
      camera = JSON.stringify(app.state.view.camera);
      app.refresh();
    };
  }
  const autosave = new Autosave(app, Number(params.get('minute')) || undefined);
  app.drape = toggleDrape;

  app.askHow = (command, known) => {
    const spec = app.commands.find((c) => c.id === command);
    if (spec) openForm(app, { ...spec, params: spec.params.filter((p) => !(p.name in known)) }, async (args) => app.patternsIn({ ...known, ...args }), () => undefined);
  };
  const plugins = pluginsUi(app, () => view3d);
  startUpdates(app);

  const nesting = new Nesting(app);
  const rendering = renderUi(app);
  if (view3d) {
    const marks = stageRoom(app, view3d, rendering.light, rendering.choose);
    stage = marks;
    // The wind of the room, over the same canvas: markers that are taken to move and turned.
    const winds = windRoom(app, view3d);
    windMarks = winds.node;
    const drawn = view3d.onDraw;
    const finder = viewfinder(app, view3d);
    finderNodes = finder.nodes;
    view3d.onDraw = () => {
      drawn?.();
      marks.draw();
      winds.draw();
      finder.draw();
    };
    app.subscribe(() => {
      marks.refresh();
      winds.draw();
      finder.refresh();
    });
  }
  // Recording is simulating with the film running; whichever ends first ends the other.
  const recordFilm = (on: boolean): boolean => {
    if (on) {
      if (!showCloth(true) || !app.run('timeline.record', { on: true })) return false;
      if (!app.ui.draping) toggleDrape();
      return true;
    }
    stopDraping();
    return app.run('timeline.record', { on: false }) !== null;
  };
  const timeline = timelinePanel(app, () => view3d, recordFilm);

  // ---- the window -----------------------------------------------------------------------------
  const tablePane = h('div', { class: 'view view-table', onpointerdown: () => (app.ui.lastView = 'table') }, tableCanvas, tableOverlay(app, view2d), view2d.drafts.node);
  const roomPane = h('div', { class: 'view view-room', onpointerdown: () => (app.ui.lastView = 'room') }, roomNote ?? roomCanvas, view3d ? roomMarks(app, roomCanvas) : null, overlay?.nodes ?? null, joints?.node ?? null, sewing?.node ?? null, designing?.node ?? null, holds?.node ?? null, view3d ? sewBar(app) : null, view3d ? tackBar(app) : null, stage?.nodes ?? null, ...finderNodes, view3d ? roomOverlay(app, view3d) : null, view3d ? roomCard(app, view3d) : null, view3d ? artGizmo(app) : null, windMarks ?? null);
  const roomPane = h('div', { class: 'view view-room', onpointerdown: () => (app.ui.lastView = 'room') }, roomNote ?? roomCanvas, view3d ? roomMarks(app, roomCanvas) : null, overlay?.nodes ?? null, joints?.node ?? null, ownJoints?.node ?? null, sewing?.node ?? null, designing?.node ?? null, holds?.node ?? null, view3d ? sewBar(app) : null, view3d ? tackBar(app) : null, stage?.nodes ?? null, ...finderNodes, view3d ? roomOverlay(app, view3d) : null, view3d ? roomCard(app, view3d) : null, view3d ? artGizmo(app) : null);
  const roomPane = h('div', { class: 'view view-room', onpointerdown: () => (app.ui.lastView = 'room') }, roomNote ?? roomCanvas, view3d ? roomMarks(app, roomCanvas) : null, overlay?.nodes ?? null, joints?.node ?? null, ownJoints?.node ?? null, taping?.node ?? null, sewing?.node ?? null, designing?.node ?? null, holds?.node ?? null, view3d ? sewBar(app) : null, view3d ? tackBar(app) : null, stage?.nodes ?? null, ...finderNodes, view3d ? roomOverlay(app, view3d) : null, view3d ? roomCard(app, view3d) : null, view3d ? artGizmo(app) : null);
  const nestPane = nestView(app, nesting, menu);
  const views: HTMLElement = h('main', { class: 'views' }, tablePane, rendering.view, viewSplitter(app, () => views), roomPane, nestPane.root);
  const shell = h(
    'div',
    { class: 'app' },
    header(app, () => view3d, plugins.open, () => openPreferences(app, functions, autosave)),
    leftPanel(app),
    nestPanel(app, nesting),
    views,
    productionPanel(app, () => view3d),
    timeline.root,
    inspectorPanel(app, () => nestInspector(app, nesting), rendering.inspector),
    bottomBar(app, toggleDrape, resetDrape, nesting),
    toasts(app),
    mountPalette(app, () => [
      { title: t('drape.start'), about: t('status.flat'), group: t('key.space'), run: toggleDrape },
      { title: t('drape.reset'), about: t('drape.resetHint'), group: '', run: resetDrape },
      { title: t('wind.add'), about: t('wind.addAbout'), group: t('wind.title'), run: () => {
        const made = app.run<{ wind: number }>('wind.add');
        if (made) app.select({ kind: 'wind', id: made.wind });
      } },
      { title: t('file.open'), about: '', group: t('palette.file'), run: () => void app.open() },
      { title: t('file.save'), about: '', group: t('palette.file'), run: () => void app.save() },
      { title: t('file.exportRepackshot'), about: '', group: t('palette.file'), run: () => void app.exportAs('repackshot') },
      { title: t('file.exportObj'), about: '', group: t('palette.file'), run: () => void app.exportAs('obj') },
      { title: t('file.exportSvg'), about: '', group: t('palette.file'), run: () => void app.exportAs('svg') },
      { title: t('file.exportDxf'), about: '', group: t('palette.file'), run: () => void app.exportAs('dxf') },
      { title: t('picture.open'), about: t('picture.about'), group: t('palette.file'), run: () => openPictures(app) },
      { title: t('timeline.title'), about: '', group: t('palette.view'), run: timeline.toggle },
      { title: t('review.open'), about: '', group: t('palette.view'), run: () => openReview(app) },
      { title: t('sizeReview.open'), about: '', group: t('palette.view'), run: () => openSizeReview(app) },
      { title: t('prefs.open'), about: '', group: '', run: () => openPreferences(app, functions, autosave) },
      { title: t('prefs.shortcuts'), about: t('prefs.shortcutsHint'), group: t('prefs.title'), run: () => openPreferences(app, functions, autosave, 'shortcuts') },
      { title: t('files.dwg'), about: '', group: t('palette.file'), run: () => void app.exportAs('dwg') },
      { title: t('files.importPatterns'), about: '', group: t('palette.file'), run: () => void app.importPatterns() },
      { title: t('files.pdf'), about: '', group: t('palette.file'), run: () => void app.exportAs('pdf', { paper: 'a4' }) },
      { title: t('files.glb'), about: '', group: t('palette.file'), run: () => void app.exportAs('model', { format: 'glb' }) },
      ...BENCHES.map((bench) => ({ title: t(`bench.${bench}`), about: '', group: t('bench.title'), run: () => app.setUi({ bench }) })),
      { title: t('catalog.open'), about: t('catalog.about'), group: '', run: () => app.setUi({ catalog: true }) },
      ...(app.updates ? [{ title: t('update.open'), about: '', group: '', run: () => app.updates?.open() }] : []),
      ...TOOLS.map((tool) => ({ title: t(`tool.${tool}`), about: t(`help.${`${tool}1` as 'pen1'}`), group: t('palette.tools'), run: () => app.setUi({ tool, sewFrom: null }) })),
      ...(['table', 'both', 'room', 'nest', 'render'] as const).map((layout) => ({ title: t(`layout.${layout}`), about: '', group: t('palette.view'), run: () => app.setUi({ layout }) })),
      { title: 'English', about: '', group: '', run: () => app.setUi({ lang: 'en' }) },
      { title: 'Español', about: '', group: '', run: () => app.setUi({ lang: 'es' }) },
      { title: t('theme.dark'), about: '', group: '', run: () => app.setUi({ theme: 'dark' }) },
      { title: t('theme.light'), about: '', group: '', run: () => app.setUi({ theme: 'light' }) },
      ...aroundMenu(app).map((x) => ({ title: x.label, about: '', group: t('files.menu'), run: x.run })),
      ...plugins.items(),
    ]),
  );
  root.replaceChildren(shell);

  let lang = app.ui.lang;
  let theme = app.ui.theme;
  // The language the engine was last seen to keep: a language asked for in the address is for this
  // visit, one kept from before is followed otherwise.
  let spoken = queryLang === 'es' || queryLang === 'en' ? app.state.preferences.language : null;
  let revision = -1;
  /** The change the garment last went along with: one stopped halfway is not started again by itself. */
  let followed = '';
  let selection = JSON.stringify([null, []]);
  let tinted = false;
  const sync = (change: string) => {
    if (change === 'frame') return;
    applyFrame(app, shell);
    if (app.ui.bench && app.ui.timeline) app.ui.timeline = false;
    if (app.ui.bench || app.ui.timeline) shell.dataset.bench = app.ui.bench ?? 'timeline';
    else delete shell.dataset.bench;
    shell.dataset.layout = app.ui.layout;
    shell.dataset.tool = app.ui.tool;
    if (app.ui.drawer) shell.dataset.drawer = app.ui.drawer;
    else delete shell.dataset.drawer;
    const { preferences: prefs, view: look } = app.state;
    // How sharp the views are drawn with, as the person prefers.
    view2d.smoothing = Number(prefs.antialias) || 1;
    // The theme is a preference like the others: whichever side changes it, the other follows.
    if (prefs.theme !== theme && change === 'state') app.ui.theme = prefs.theme;
    if (app.ui.theme !== prefs.theme) app.state.preferences = engine.execute('session.preferences', { theme: app.ui.theme });
    // So is the language of the interface: whichever side changed it last, the other follows.
    if (prefs.language && prefs.language !== spoken) {
      spoken = prefs.language;
      if (app.ui.lang !== spoken) app.setUi({ lang: spoken });
    } else if (app.ui.lang !== prefs.language) {
      app.state.preferences = engine.execute('session.preferences', { language: app.ui.lang });
      spoken = app.ui.lang;
    }
    shell.dataset.card = app.ui.roomCard ?? '';
    shell.dataset.legend = look.map.kind !== 'none' && look.show.legend ? '1' : '';
    if (view3d) {
      view3d.navigation = prefs.navigation;
      view3d.bindings = { rotate: prefs.rotate, pan: prefs.pan, zoom: prefs.zoom };
      view3d.viewDistance = prefs.view_distance;
      view3d.smoothing = Number(prefs.antialias) || 1;
      // The floor is drawn where it stops the cloth, and not at all when it does not.
      view3d.floor = app.state.garment.simulation.ground ? app.state.garment.simulation.groundHeight : null;
      view3d.measuring = app.ui.roomTool === 'line' || app.ui.roomTool === 'pin' || app.ui.roomTool === 'tack' || app.ui.tool === 'sew';
      view3d.sewing = app.ui.tool === 'sew' && app.ui.roomTool === 'hand';
      view3d.setLook(look);
      // Pins put in or taken out show at once, not with the next cloth.
      if (change === 'state') view3d.setPins(app.state.garment.pins.map((p) => p.to));
      const now = JSON.stringify(look.camera);
      // Closing the viewfinder brings the room back to the camera.
      if (finderOpen && !app.ui.viewfinder) camera = '';
      finderOpen = app.ui.viewfinder;
      if (now !== camera && !app.ui.viewfinder) {
        camera = now;
        view3d.cameraData = look.camera;
      }
    }
    if (app.ui.ware.tint !== tinted) {
      tinted = app.ui.ware.tint;
      showProps();
    }
    const chosen = JSON.stringify([app.ui.selection, app.ui.also]);
    if (chosen !== selection) {
      selection = chosen;
      const s = app.ui.selection;
      if (prefs.focus && s?.kind === 'pattern') app.run('view.focus', { patterns: [s.id] }, true);
      else if (prefs.focus && s?.kind === 'prop') app.run('view.focus', { objects: [s.id] }, true);
      else if (prefs.focus && prefs.unfocus && !s) app.run('view.focus', {}, true);
    }
    if (app.ui.theme !== theme) {
      theme = app.ui.theme;
      applyTheme(theme);
      syncColors();
    }
    if (app.ui.lang !== lang) {
      // Every label is read when its panel renders, and panels render on any change: a second
      // pass after the language is set repaints them all.
      lang = app.ui.lang;
      app.setUi({});
    }
    view2d.draw();
    if (change === 'state' && app.state.revision !== revision) {
      revision = app.state.revision;
      syncRoom();
    } else if (change === 'state') {
      showBody();
      showCloth(false);
    } else showBody();
    // A garment that hangs goes with the mannequin only as it is simulated.
    const asked = `${app.state.revision} ${app.state.mannequin.plays}`;
    if (app.state.mannequin.moves && !app.ui.draping && asked !== followed) toggleDrape();
    if (change === 'state') followed = asked;
    document.title = `${app.dirty ? '• ' : ''}${app.state.garment.name} - Looma`;
  };
  app.subscribe(sync);
  app.subscribe((change) => change === 'frame' && joints?.draw());
  window.matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => {
    applyTheme(app.ui.theme);
    syncColors();
  });
  window.addEventListener('beforeunload', (e) => {
    if (app.dirty) e.preventDefault();
  });

  // ---- keyboard -------------------------------------------------------------------------------
  const s = () => app.ui.selection;
  const layoutFor = (tool: (typeof TOOLS)[number]) => (tool === 'trim' ? app.setUi({ tool, tab: 'trims' }) : tool === 'detail' ? app.setUi({ tool, tab: 'details', layout: app.ui.layout === 'room' ? 'both' : app.ui.layout }) : tool === 'texture' ? app.setUi({ tool }) : tool === 'graphic' ? app.setUi({ tool, tab: 'graphics' }) : app.setUi({ tool, sewFrom: null, layout: app.ui.layout === 'room' && tool !== 'sew' ? 'both' : app.ui.layout }));
  /** Makes the last change again on what is selected now. */
  const repeat = () => {
    const x = s();
    const args = !x || x.kind === 'avatar' || x.kind === 'line' || x.kind === 'trim' || x.kind === 'trimStyle' || x.kind === 'paint' || x.kind === 'tape' || x.kind === 'paintStyle' || x.kind === 'graphic' || x.kind === 'graphicStyle' || x.kind === 'print' ? {} : 'point' in x ? { pattern: x.pattern, point: x.point } : { [x.kind]: x.id };
    const done = app.run<{ en: string; es: string }>('edit.repeat', args);
    if (done) app.say(app.label(done));
  };
  // Everything keys run. A person may change them (the preferences list them); the keys that end, take
  // back or delete what is in hand are below and stay as they are.
  const functions: KeyFunction[] = [
    { id: 'ui.palette', title: 'palette.toggle', keys: ['ctrl+k'], always: true, run: () => app.setUi({ palette: !app.ui.palette }) },
    { id: 'ui.save', title: 'file.save', keys: ['ctrl+s'], always: true, run: () => void app.save() },
    { id: 'ui.save-as', title: 'file.saveAs', keys: ['ctrl+shift+s'], always: true, run: () => void app.save(true) },
    { id: 'ui.open', title: 'file.open', keys: ['ctrl+o'], always: true, run: () => void app.open() },
    { id: 'ui.undo', title: 'edit.undo', keys: ['ctrl+z'], run: () => void app.run('edit.undo') },
    { id: 'ui.redo', title: 'edit.redo', keys: ['ctrl+shift+z', 'ctrl+y'], run: () => void app.run('edit.redo') },
    { id: 'ui.repeat', title: 'repeat.nothing', keys: ['.'], run: repeat },
    {
      id: 'ui.duplicate',
      title: 'pattern.duplicate',
      keys: ['ctrl+d'],
      run: () => {
        const x = s();
        if (x?.kind === 'pattern') app.run('pattern.duplicate', { pattern: x.id });
      },
    },
    {
      id: 'ui.copy',
      title: 'trims.copy',
      keys: ['ctrl+c', 'ctrl+shift+c'],
      run: () => {
        const x = s();
        if (x?.kind === 'trim' && x.of === 'fastener') setTrim(app, { paste: { ids: x.ids, mirror: false } });
        else if (x?.kind === 'graphic') copyGraphics(app);
        else if (x?.kind === 'fabric') copyFabric(app, x.id);
      },
    },
    { id: 'ui.paste', title: 'fabrics.paste', keys: ['ctrl+v'], run: () => void pasteFabric(app, app.ui.selection?.kind === 'fabric' ? app.ui.selection.id : undefined) },
    { id: 'ui.choose-all', title: 'choose.all', keys: ['ctrl+a'], run: () => app.choose('all') },
    { id: 'ui.choose-others', title: 'choose.others', keys: ['ctrl+shift+i'], run: () => app.choose('others') },
    { id: 'ui.drape', title: 'drape.start', keys: ['space'], run: () => (app.ui.layout === 'nest' ? nesting.start() : toggleDrape()) },
    { id: 'ui.nest', title: 'layout.nest', keys: ['n'], run: () => app.setUi({ layout: app.ui.layout === 'nest' ? 'table' : 'nest' }) },
    { id: 'ui.panels', title: 'frame.both', keys: ['tab'], run: () => togglePanels(app) },
    { id: 'ui.inside', title: 'table.inside', keys: ['i'], run: () => app.setUi({ inside: !app.ui.inside }) },
    {
      id: 'ui.tool-cycle',
      title: 'bar.cycle',
      keys: ['`'],
      run: () => {
        const next = nextInGroup(app);
        if (next) app.setUi({ tool: next, sewFrom: null });
      },
    },
    { id: 'ui.help', title: 'help.toggle', keys: ['?'], run: () => app.setUi({ help: !app.ui.help }) },
    {
      id: 'ui.frame',
      title: 'table.fit',
      keys: ['f'],
      run: () => {
        view2d.fit();
        const x = s();
        // In the fitting room what is selected, if anything; otherwise the whole mannequin.
        const only = app.ui.lastView === 'room' && (x?.kind === 'pattern' ? { patterns: [x.id, ...app.ui.also] } : x?.kind === 'prop' ? { objects: [x.id] } : null);
        if (only && view3d) app.run('view.frame', { ...only, aspect: view3d.canvas.clientWidth / Math.max(view3d.canvas.clientHeight, 1) });
        else view3d?.frame(app.state.garment.avatar.height);
      },
    },
    { id: 'ui.front', title: 'room.front', keys: ['1'], run: () => view3d?.look('front') },
    { id: 'ui.back', title: 'room.back', keys: ['2'], run: () => view3d?.look('back') },
    { id: 'ui.left', title: 'room.side', keys: ['3'], run: () => view3d?.look('left') },
    { id: 'ui.right', title: 'room.right', keys: ['4'], run: () => view3d?.look('right') },
    { id: 'ui.three-quarter', title: 'room.threeQuarter', keys: ['5'], run: () => view3d?.look('three-quarter') },
    { id: 'ui.top', title: 'room.top', keys: ['7'], run: () => app.run('view.from', { side: 'top' }) },
    { id: 'ui.bottom', title: 'room.bottom', keys: ['8'], run: () => app.run('view.from', { side: 'bottom' }) },
    // Held down, the key repeats: the camera keeps coming nearer, or going away.
    { id: 'ui.zoom-in', title: 'room.zoomIn', keys: [']'], run: () => app.run('view.zoom', { by: 1.08 }) },
    { id: 'ui.zoom-out', title: 'room.zoomOut', keys: ['['], run: () => app.run('view.zoom', { by: 1 / 1.08 }) },
    { id: 'ui.pictures', title: 'picture.open', keys: [], run: () => openPictures(app) },
    { id: 'ui.preferences', title: 'prefs.open', keys: ['ctrl+,'], always: true, run: () => openPreferences(app, functions, autosave) },
    ...TOOL_BAR.flatMap((x) => (x ? [{ id: `ui.tool-${x.tool}`, title: `tool.${x.tool}` as const, keys: [x.key.toLowerCase()], run: () => layoutFor(x.tool) }] : [])),
  ];
  /** The handles of the divided gizmo, which are only out of hand when there is something to hold. */
  const gizmoKey = (key: string): boolean => {
    if (app.state.preferences.gizmo !== 'divided' || app.ui.lastView !== 'room') return false;
    const gizmo = ({ q: 'select', w: 'move', e: 'rotate' } as const)[key];
    if (!gizmo) return false;
    app.setUi({ gizmo });
    return true;
  };
  /** Arrow keys move what is selected by the steps of the preferences, in the view used last. */
  const nudge = (key: string, deep: boolean): boolean => {
    const x = s();
    const [dx, dy] = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, 1], arrowdown: [0, -1] }[key] ?? [0, 0];
    if (!x || (dx === 0 && dy === 0)) return false;
    const { step_table: flat, step_room: step } = app.state.preferences;
    if (app.ui.lastView === 'room') {
      const way = deep ? { dz: -dy! * step } : { dx: dx! * step, dy: dy! * step };
      if (deep && dy === 0) return false;
      if (x.kind === 'prop') app.run('arrange.move', { objects: [x.id], ...way });
      else if (x.kind === 'pattern') app.run((app.state.cloth.seconds ?? 0) > 0 ? 'cloth.move' : 'arrange.move', { patterns: [x.id, ...app.ui.also], ...way });
      else return false;
      showCloth(true);
      app.refresh();
    } else if (x.kind === 'pattern') {
      const gesture = app.gesture();
      for (const pattern of [x.id, ...app.ui.also]) app.run('pattern.move', { pattern, dx: dx! * flat, dy: dy! * flat, gesture });
    } else if (x.kind === 'graphic') app.run('graphic.move', { graphics: chosenGraphics(app), dx: dx! * flat, dy: dy! * flat });
    else if (x.kind === 'point') app.run('point.move', { pattern: x.pattern, point: x.point, dx: dx! * flat, dy: dy! * flat });
    else return false;
    return true;
  };
  window.addEventListener('keydown', (e) => {
    const keys = keysOf(e);
    const key = e.key.toLowerCase();
    if (document.querySelector('.backdrop') && !app.ui.palette) return;
    if (app.ui.palette || app.ui.catalog) {
      if (runKeys(app, functions.filter((f) => f.id === 'ui.palette'), keys, true)) e.preventDefault();
      return;
    }
    // Tab folds both panels away, as in Repackshot; from inside a panel it still moves the focus.
    if (key === 'tab' && document.activeElement && document.activeElement !== document.body && !(document.activeElement instanceof HTMLCanvasElement)) return;
    const typing = isTyping(e);
    const plain = !typing && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (plain && app.ui.layout === 'nest' && !['ui.drape', 'ui.panels', 'ui.nest'].some((id) => keysFor(app, id, functions.find((f) => f.id === id)?.keys).includes(keys)) && nestPane.keyDown(e)) {
      e.preventDefault();
      return;
    }
    if (!typing && !e.altKey && (!(e.ctrlKey || e.metaKey) || e.key === 'Control') && view2d.more.key(e)) return;
    if (!typing && !e.altKey && !e.metaKey && app.ui.layout !== 'nest' && key.startsWith('arrow') && (document.activeElement === document.body || document.activeElement instanceof HTMLCanvasElement) && nudge(key, e.ctrlKey)) {
      e.preventDefault();
      return;
    }
    if (!typing && !e.ctrlKey && !e.altKey && gizmoKey(key)) return;
    if (runKeys(app, functions, keys, typing)) {
      e.preventDefault();
      return;
    }
    if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
    const x = s();
    if (key === 'escape') {
      if (app.ui.tackClip) app.setUi({ tackClip: null });
      else if (app.ui.roomTool !== 'hand') app.setUi({ roomTool: 'hand' });
      else if (!cancelTrim(app) && !view2d.cancel()) app.setUi({ selection: null, tool: 'select' });
    } else if (key === 'enter') {
      if (!view2d.more.finish() && !finishRow(app)) view2d.finishPath();
    } else if (key === 'delete' || key === 'backspace') {
      if (app.ui.lastView === 'room' && app.ui.measure !== null && app.ui.roomCard === 'measures') {
        app.run('measure.delete', { measure: app.ui.measure });
        app.setUi({ measure: null });
        return;
      }
      if (view2d.removeChosen()) return;
      if (x?.kind === 'pattern') app.run('pattern.delete', { pattern: x.id });
      else if (x?.kind === 'point') app.run('point.delete', { pattern: x.pattern, point: x.point });
      else if (x?.kind === 'trim') deleteTrims(app, x);
      else if (x?.kind === 'paint' || x?.kind === 'tape') deleteDetails(app, x);
      else if (x?.kind === 'graphic') app.run('graphic.delete', { graphics: chosenGraphics(app) });
      else if (x?.kind === 'print') app.run('print.delete', { print: x.id });
      else if (x?.kind === 'fabric' && !app.state.garment.patterns.some((p) => p.fabric === x.id)) app.run('fabric.delete', { fabric: x.id });
      else if (x?.kind === 'seam') toSeams(app, 'seam.delete');
      else if (x?.kind === 'pin') for (const pin of [x.id, ...app.ui.also]) app.run('pin.delete', { pin });
      else if (x?.kind === 'tack') app.run('tack.delete', { tack: x.id });
      else if (x?.kind === 'line') app.run('line.delete', { line: x.id });
      else if (x?.kind === 'note') app.run('note.delete', { note: x.id });
      else if (x?.kind === 'notch') app.run('notch.delete', { notch: x.id });
      else if (x?.kind === 'symbol') app.run('symbol.delete', { symbol: x.id });
      else if (x?.kind === 'edge') app.run('edge.set-curve', { pattern: x.pattern, point: x.point, through: [] });
    }
  });

  // ---- first paint ----------------------------------------------------------------------------
  const startup = await host.startupProject();
  if (startup) app.loadText(startup.text, startup.target);
  const block = params.get('block');
  // The garment chosen to start with; or, when new garments are to start with something, a new one.
  const starting = startup || block ? null : startingGarment(app);
  if (starting && app.run('project.load', { text: starting })) app.opened();
  else if (!startup && !block && app.state.desk && (app.state.desk.defaults.simulation || app.state.desk.defaults.sheet || app.state.desk.defaults.fabric)) app.run('project.new', {}, true);
  if (!startup && block) app.run('block.add', { block });
  // For pictures: which fabric the garment is cut from and which simulator drapes it.
  const preset = params.get('material');
  if (preset) app.run('fabric.apply-preset', { fabric: app.state.garment.fabrics[0]!.id, preset, look: true });
  const solver = params.get('solver');
  if (solver) app.run('sim.settings', { solver });
  sync('ui');
  sync('state');
  syncColors();
  requestAnimationFrame(() => {
    view2d.fit();
    view3d?.frame(app.state.garment.avatar.height);
    const view = params.get('view');
    if (view === 'front' || view === 'back' || view === 'left' || view === 'right') view3d?.look(view);
    root.dataset.ready = '1';
    if (params.get('drape') === '1') toggleDrape();
    // For pictures and tests: a row of buttons down the first piece, made here as OBJ text and
    // brought in through the same command a file would use.
    if (params.get('buttons') === '1' && app.state.garment.patterns[0]) {
      let obj = '';
      const sides = 20;
      for (const z of [0, 3]) for (let i = 0; i < sides; i++) obj += `v ${9 * Math.cos((i / sides) * 2 * Math.PI)} ${9 * Math.sin((i / sides) * 2 * Math.PI)} ${z}\n`;
      obj += `f ${Array.from({ length: sides }, (_, i) => sides - i).join(' ')}\nf ${Array.from({ length: sides }, (_, i) => sides + i + 1).join(' ')}\n`;
      for (let i = 0; i < sides; i++) obj += `f ${i + 1} ${((i + 1) % sides) + 1} ${sides + ((i + 1) % sides) + 1} ${sides + i + 1}\n`;
      const pattern = app.state.garment.patterns[0].id;
      for (const y of [150, 60, -30, -120]) {
        const made = app.run<{ prop: number }>('prop.add', { data: btoa(obj), name: 'button.obj', unit: 'mm' });
        if (made) {
          app.run('prop.attach', { prop: made.prop, pattern, x: 0, y, lift: 1 });
          app.run('prop.update', { prop: made.prop, color: '#202020' });
        }
      }
      app.setUi({ tab: 'objects', selection: app.state.garment.props[0] ? { kind: 'prop', id: app.state.garment.props[0].id } : null });
    }
    // For pictures and tests: drape to rest before the first frame is shown.
    if (params.get('settle') === '1' && showCloth(true)) {
      app.run('sim.drape');
      root.dataset.settled = '1';
    }
    // For pictures and tests: take the garment by the chest and pull it to one side, through
    // the same code a pointer drives.
    if (params.get('pull') === '1' && view3d) {
      const r = view3d.canvas.getBoundingClientRect();
      const [x, y] = [r.left + r.width * 0.5, r.top + r.height * 0.4];
      const hold = grab(view3d.rayAt(x, y));
      if (hold) {
        stopDraping();
        hold.move(view3d.rayAt(x + r.width * 0.22, y - r.height * 0.05));
        engine.execute('sim.step', { frames: 45 });
        showCloth(false);
        root.dataset.pulled = '1';
        hold.end();
        app.refresh();
      }
    }
    const bench = BENCHES.find((x) => x === params.get('bench'));
    if (bench) app.setUi({ bench });
    const tool = TOOLS.find((x) => x === params.get('tool'));
    if (tool) app.setUi({ tool });
    const select = params.get('select');
    if (select === 'pattern' && app.state.garment.patterns[0]) app.select({ kind: 'pattern', id: app.state.garment.patterns[0].id });
    if (select === 'fabric' && app.state.garment.fabrics[0]) app.select({ kind: 'fabric', id: app.state.garment.fabrics[0].id });
    if (select === 'seam' && app.state.garment.seams[0]) app.select({ kind: 'seam', id: app.state.garment.seams[0].id });
    if (params.get('palette') === '1') app.setUi({ palette: true });
    if (params.get('catalog') === '1') app.setUi({ catalog: true });
    if (params.get('updates') === '1') app.updates?.open();
    if (!startup && !block) void offerRecovery(app, autosave);
  });
}

boot().catch((error: unknown) => {
  const reason = error instanceof Error ? error.message : String(error);
  root.replaceChildren(h('div', { class: 'boot boot-failed' }, t('boot.failed', { reason })));
  console.error(error);
});
