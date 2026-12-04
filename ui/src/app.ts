// The application's state and the only way to change it.
//
// The garment lives in the engine. Every change is a command sent through `run`, after which the
// engine's state is read back and the listeners are told. What is kept here is only what the
// engine has no business knowing: what is selected, which tool is in hand, how the window is
// laid out.

import { zip } from './zip';
import { clamp, PANEL, SPLIT } from './panels/frame';
import { CommandError, type CommandSpec, type EdgeRef, type Engine, type EngineState, type Label, type MaterialData, type PatternData, type PointData, type SizeStandard } from './engine';
import { artGone, type ArtSelection, type ArtUi, freshArtUi } from './artwork';
import { Dress } from './dress';
import { type FileTarget, type Host, safeFileName, toBase64 } from './host';
import { type Posing, posing } from './mannequin';
import type { MeasureData } from './seeing';
import type { Bench, MeasureMode } from './production';
import { type Lang, setLang, t } from './strings';
import { freshTrimUi, type StyleSelection, tidyTrimUi, trimGone, type TrimSelection, type TrimUi } from './trims';
import { type DetailSelection, type DetailUi, detailGone, freshDetailUi, tidyDetailUi } from './details';
import type { Updates } from './updates';
import { freshWareUi, type WareUi } from './wares';

export type Selection =
  | { kind: 'pattern'; id: number }
  | { kind: 'point'; pattern: number; point: number }
  | { kind: 'edge'; pattern: number; point: number }
  | { kind: 'seam'; id: number }
  | { kind: 'line'; pattern: number; id: number }
  | { kind: 'note'; pattern: number; id: number }
  | { kind: 'notch'; pattern: number; id: number }
  | { kind: 'symbol'; pattern: number; id: number }
  | { kind: 'fabric'; id: number }
  | { kind: 'prop'; id: number }
  | { kind: 'pin'; id: number }
  | { kind: 'tack'; id: number }
  | { kind: 'wind'; id: number }
  | TrimSelection
  | StyleSelection
  | DetailSelection
  | ArtSelection
  | { kind: 'avatar' }
  | null;

/** The tools of the pattern table, with the names and keys a drawing program gives them. */
export const TOOLS = ['select', 'direct', 'pen', 'add', 'remove', 'convert', 'bend', 'rectangle', 'ellipse', 'sew', 'note', 'notch', 'symbol', 'allowance', 'trim', 'detail', 'texture', 'graphic', 'grade', 'measure', 'hand'] as const;
export type Tool = (typeof TOOLS)[number];
export type Layout = 'both' | 'table' | 'room' | 'nest' | 'render' | 'animation';
export type Theme = 'dark' | 'light' | 'system';
export type Tab = 'pieces' | 'seams' | 'fabrics' | 'graphics' | 'trims' | 'details' | 'objects';

/** Part of an edge: where it starts and ends as shares of the edge's length. */
export interface Stretch extends EdgeRef {
  span: [number, number];
  /** Which way it was drawn, when it was. */
  way?: 1 | -1;
}

export interface UiState {
  selection: Selection;
  tool: Tool;
  /** Whether the pen, the rectangle and the ellipse draw inside the piece they start on. */
  inside: boolean;
  /**
   * What a click does in the fitting room: take hold of the cloth, put a pin in it, measure it (between
   * two points, round it, up from the floor), read the map at a point, or stand the selection there.
   */
  roomTool: 'hand' | 'pin' | 'tack' | 'line' | 'ring' | 'height' | 'probe' | 'place' | 'note' | 'sketch';
  /** The tack tool ties points, or lines along edges; a tack copied is pasted where the cloth is clicked. */
  tackMode: 'point' | 'line';
  tackClip: { tack: number; mirror: boolean } | null;
  /** The card open over the fitting room. */
  roomCard: 'view' | 'map' | 'measures' | 'arrange' | 'design' | null;
  /** Which handle is out when moving and turning have one each. */
  gizmo: 'select' | 'move' | 'rotate';
  /** The chosen measure, and what the next one is taken on and how. */
  measure: number | null;
  /** The chosen volume measure. */
  volume: number | null;
  measureOn: 'garment' | 'mannequin';
  measureHow: 'straight' | 'surface' | 'taut';
  /** The view that was used last: the arrow keys move things there. */
  lastView: 'table' | 'room';
  /** How the mannequin is posed by hand. */
  posing: Posing;
  layout: Layout;
  tab: Tab;
  lang: Lang;
  theme: Theme;
  draping: boolean;
  /** The first edge clicked with the sewing tool, waiting for its partner. */
  sewFrom: Stretch | null;
  /** Stretches picked with Shift for the side of a seam that has several, and the first side once it is complete. */
  sewRow: Stretch[];
  sewFirst: Stretch[] | null;
  /** What the check of lengths is told: whether it is on, and the most the two sides may differ, in mm and in per cent. */
  seamCheck: { on: boolean; byLength: boolean; length: number; byRatio: boolean; ratio: number };
  /** Pleats to put into a piece, while their line is being drawn across it. */
  pleating: ({ pattern: number } & import('./pleats2d').Pleating) | null;
  /** The second side picked is pleated: it is sewn fold by fold. */
  sewPleats: boolean;
  /** Pieces picked besides the selected one, to be arranged together; or seams besides the selected one. */
  also: number[];
  /** The frame: widths of the side panels in pixels, the share of the views the table takes, what is folded away. */
  leftWidth: number;
  rightWidth: number;
  split: number;
  leftHidden: boolean;
  rightHidden: boolean;
  /** Whether the card that explains the tool in hand is open. */
  help: boolean;
  /** What the trims tool is doing. See trims.ts. */
  trim: TrimUi;
  /** What the details tool is doing. See details.ts. */
  detail: DetailUi;
  /** The tools of textures and graphics, and the list of fabrics. See artwork.ts. */
  art: ArtUi;
  /** The timeline, under the views, and what the stage marks in the fitting room. */
  timeline: boolean;
  cameraPath: boolean;
  /** The camera that is animated, drawn in the room with its gizmo and its own picture. */
  viewfinder: boolean;
  lamps: boolean;
  remarks: boolean;
  /** The garment's style lines over the fitting room, and the schematic drawing they make. */
  styleLines: boolean;
  schematic: boolean;
  /** How the style lines are drawn: their thickness in pixels, their colour (empty: the ink's) and whether the silhouette is. */
  styleLine: { thickness: number; color: string; silhouette: boolean };
  palette: boolean;
  catalog: boolean;
  /** The production panel: which of its tabs is open, and what is picked in them. */
  bench: Bench | null;
  measureMode: MeasureMode;
  /** The measure and the folder new ones go to. */
  pom: number;
  pomFolder: number;
  /** Whether the list of fabrics shows their colour in every colourway. */
  allWays: boolean;
  /** Corners being graded besides the selected one, the step of the arrows, and whether sizes further out move along. */
  alsoPoints: number[];
  gradeStep: number;
  keepSteps: boolean;
  /** Objects picked together, their colours of state, and tying one. See wares.ts. */
  ware: WareUi;
  /** On a narrow window, which side panel is slid over the views. */
  drawer: 'left' | 'right' | null;
  /** Frames simulated per second of wall clock, for the status line. */
  fps: number;
}

/** Every point of a piece: the outline's and those of the lines inside it. */
export const points = (p: PatternData | undefined): PointData[] => [...(p?.points ?? []), ...(p?.inner ?? []).flatMap((l) => l.points)];

/** What of the interface is kept between visits. */
const KEPT = ['lang', 'theme', 'layout', 'leftWidth', 'rightWidth', 'split', 'leftHidden', 'rightHidden', 'help'] as const;
type Kept = (typeof KEPT)[number];

export type Change = 'state' | 'ui' | 'frame';
type Listener = (change: Change) => void;

export interface Toast {
  text: string;
  bad: boolean;
}

const SETTINGS_KEY = 'looma-settings';

export class App {
  state: EngineState;
  ui: UiState;
  commands: CommandSpec[];
  /** The sizing standards a mannequin can be made to. */
  standards: SizeStandard[];
  materials: MaterialData[];
  file: FileTarget | null = null;
  toast: Toast | null = null;
  /** Updating from inside the application; null where the host has no such thing (a browser). */
  updates: Updates | null = null;
  /** What the cloth is dressed in, as it is drawn. */
  dress: Dress;
  /** The measures as they read last. */
  measures: MeasureData[] = [];
  /** Runs a command as the palette does: at once, or with its form. */
  start: (command: string) => void = () => undefined;
  private listeners: Listener[] = [];
  private toastTimer = 0;
  private gestureCount = 0;

  constructor(
    public engine: Engine,
    public host: Host,
  ) {
    this.state = engine.state();
    this.dress = new Dress(this);
    this.commands = engine.commands();
    this.standards = engine.execute<{ standards: SizeStandard[] }>('avatar.standards').standards;
    this.materials = engine.execute<{ materials: MaterialData[] }>('fabric.presets').materials;
    const saved = App.readSettings();
    this.ui = {
      selection: null,
      tool: 'select',
      inside: false,
      roomTool: 'hand',
      tackMode: 'point',
      tackClip: null,
      posing: posing(),
      roomCard: null,
      gizmo: 'select',
      measure: null,
      volume: null,
      measureOn: 'garment',
      measureHow: 'straight',
      lastView: 'table',
      layout: saved.layout ?? (window.innerWidth < 900 ? 'room' : 'both'),
      tab: 'pieces',
      lang: saved.lang ?? ((navigator.language || 'en').toLowerCase().startsWith('es') ? 'es' : 'en'),
      theme: saved.theme ?? 'system',
      draping: false,
      sewFrom: null,
      sewRow: [],
      sewFirst: null,
      seamCheck: { on: false, byLength: true, length: 3, byRatio: false, ratio: 2 },
      sewPleats: false,
      pleating: null,
      also: [],
      leftWidth: saved.leftWidth ?? PANEL.left,
      rightWidth: saved.rightWidth ?? PANEL.right,
      split: saved.split ?? SPLIT.start,
      leftHidden: saved.leftHidden ?? false,
      rightHidden: saved.rightHidden ?? false,
      help: saved.help ?? true,
      trim: freshTrimUi(),
      detail: freshDetailUi(),
      art: freshArtUi(),
      timeline: false,
      cameraPath: true,
      viewfinder: false,
      lamps: true,
      remarks: true,
      styleLines: false,
      schematic: false,
      styleLine: { thickness: 2.25, color: '', silhouette: true },
      palette: false,
      catalog: false,
      bench: null,
      measureMode: 'point',
      pom: 0,
      pomFolder: 0,
      allWays: false,
      alsoPoints: [],
      gradeStep: 1,
      keepSteps: false,
      ware: freshWareUi(),
      drawer: null,
      fps: 0,
    };
    this.applyLang();
  }

  /** The interface's texts and the names the engine gives to new things follow one setting. */
  applyLang(): void {
    setLang(this.ui.lang);
    this.engine.execute('session.language', { language: this.ui.lang });
    this.state = this.engine.state();
  }

  private static readSettings(): Partial<Pick<UiState, Kept>> {
    try {
      const raw = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? '{}') as Record<string, unknown>;
      const out: Partial<Pick<UiState, Kept>> = {};
      if (raw.lang === 'en' || raw.lang === 'es') out.lang = raw.lang;
      if (raw.theme === 'dark' || raw.theme === 'light' || raw.theme === 'system') out.theme = raw.theme;
      if (raw.layout === 'both' || raw.layout === 'table' || raw.layout === 'room' || raw.layout === 'nest' || raw.layout === 'render' || raw.layout === 'animation') out.layout = raw.layout;
      const measure = (key: 'leftWidth' | 'rightWidth' | 'split', range: { min: number; max: number }) => {
        const v = raw[key];
        if (typeof v === 'number' && Number.isFinite(v)) out[key] = clamp(v, range.min, range.max);
      };
      measure('leftWidth', PANEL);
      measure('rightWidth', PANEL);
      measure('split', SPLIT);
      for (const key of ['leftHidden', 'rightHidden', 'help'] as const) if (typeof raw[key] === 'boolean') out[key] = raw[key];
      return out;
    } catch {
      return {};
    }
  }

  subscribe(listener: Listener): void {
    this.listeners.push(listener);
  }

  private emit(change: Change): void {
    for (const listener of this.listeners) listener(change);
  }

  /** Tells the listeners the cloth moved, without re-reading the whole state. */
  frame(): void {
    this.emit('frame');
  }

  setUi(patch: Partial<UiState>): void {
    Object.assign(this.ui, patch);
    if (patch.lang) this.applyLang();
    if (KEPT.some((key) => key in patch)) {
      try {
        localStorage.setItem(SETTINGS_KEY, JSON.stringify(Object.fromEntries(KEPT.map((key) => [key, this.ui[key]]))));
      } catch {
        // Storage is unavailable (private mode): the choice lasts for this visit only.
      }
    }
    this.emit('ui');
  }

  select(selection: Selection): void {
    this.setUi({ selection, also: [], alsoPoints: [], ware: { ...this.ui.ware, also: [], tying: null } });
  }

  /** Picks pieces by one of the engine's ways of choosing, from those picked now. */
  choose(how: 'all' | 'others' | 'sewn' | 'linked' | 'fabric' | 'layer' | 'particle-distance'): void {
    const s = this.ui.selection;
    const patterns = s?.kind === 'pattern' ? [s.id, ...this.ui.also] : [];
    const found = this.run<{ patterns: number[] }>('pattern.select', { how, patterns })?.patterns ?? [];
    // The one picked first stays the one that says what the others are compared with.
    const first = s?.kind === 'pattern' && found.includes(s.id) ? s.id : found[0];
    this.setUi({ selection: first === undefined ? null : { kind: 'pattern', id: first }, also: found.filter((id) => id !== first) });
  }

  /** A fresh token that groups the steps of one drag into a single undo entry. */
  gesture(): string {
    this.gestureCount += 1;
    return `g${this.gestureCount}`;
  }

  say(text: string, bad = false): void {
    this.toast = { text, bad };
    window.clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => {
      this.toast = null;
      this.emit('ui');
    }, 4200);
    this.emit('ui');
  }

  /** Reads the engine's state again and drops a selection that no longer exists. */
  refresh(): void {
    this.state = this.engine.state();
    const g = this.state.garment;
    const s = this.ui.selection;
    const pattern = (id: number) => g.patterns.find((p) => p.id === id);
    const gone =
      s !== null &&
      ((s.kind === 'pattern' && !pattern(s.id)) ||
        ((s.kind === 'point' || s.kind === 'edge') && !points(pattern(s.pattern)).some((p) => p.id === s.point)) ||
        (s.kind === 'line' && !pattern(s.pattern)?.inner?.some((l) => l.id === s.id)) ||
        (s.kind === 'note' && !pattern(s.pattern)?.cutting?.notes.some((n) => n.id === s.id)) ||
        (s.kind === 'notch' && !pattern(s.pattern)?.cutting?.notches.some((n) => n.id === s.id)) ||
        (s.kind === 'symbol' && !pattern(s.pattern)?.cutting?.symbols.some((x) => x.id === s.id)) ||
        (s.kind === 'seam' && !g.seams.some((x) => x.id === s.id)) ||
        (s.kind === 'fabric' && !g.fabrics.some((x) => x.id === s.id)) ||
        ((s.kind === 'graphic' || s.kind === 'graphicStyle' || s.kind === 'print') && artGone(g.artwork, s)) ||
        ((s.kind === 'trim' || s.kind === 'trimStyle') && trimGone(g, s)) ||
        ((s.kind === 'paint' || s.kind === 'tape' || s.kind === 'paintStyle') && detailGone(g, s)) ||
        (s.kind === 'prop' && !g.props.some((x) => x.id === s.id)) ||
        (s.kind === 'wind' && !g.wind.some((x) => x.id === s.id)) ||
        (s.kind === 'pin' && !g.pins.some((x) => x.id === s.id)) ||
        (s.kind === 'tack' && !(g as unknown as { tacks?: { id: number }[] }).tacks?.some((x) => x.id === s.id)));
    if (gone) this.ui.selection = null;
    tidyTrimUi(g, this.ui.trim);
    tidyDetailUi(g, this.ui.detail);
    this.emit('state');
  }

  /**
   * Runs a command. On refusal it tells the person why and returns null, so callers that only
   * want the effect need no error handling of their own.
   */
  run<T = Record<string, unknown>>(command: string, args: Record<string, unknown> = {}, quiet = false): T | null {
    try {
      const result = this.engine.execute<T>(command, args);
      this.refresh();
      return result;
    } catch (error) {
      if (!(error instanceof CommandError)) throw error;
      // A failed step of a drag is expected (a corner pushed too far): say nothing, change nothing.
      if (!quiet) this.say(error.message, true);
      return null;
    }
  }

  label(label: Label): string {
    return this.ui.lang === 'es' ? label.es : label.en;
  }

  // ---- files -------------------------------------------------------------------------------

  /** Asks before throwing away unsaved work. */
  private mayDiscard(): boolean {
    return !this.state.dirty || window.confirm(t('file.discard'));
  }

  newGarment(block?: string): void {
    if (!this.mayDiscard()) return;
    this.setUi({ draping: false, selection: null, sewFrom: null });
    this.run('project.new');
    this.file = null;
    if (block) this.run('block.add', { block });
  }

  async open(): Promise<void> {
    if (!this.mayDiscard()) return;
    try {
      const opened = await this.host.openProject();
      if (!opened) return;
      this.setUi({ draping: false, selection: null, sewFrom: null });
      if (this.run('project.load', { text: opened.text })) {
        this.file = opened.target;
        this.opened();
      }
    } catch (error) {
      this.say(error instanceof Error ? error.message : String(error), true);
    }
  }

  loadText(text: string, target: FileTarget): void {
    if (this.run('project.load', { text })) {
      this.file = target;
      this.opened();
    }
  }

  /** Called when a garment has been opened from a file: what it asks to show is shown. */
  opened: () => void = () => undefined;

  async save(saveAs = false): Promise<void> {
    try {
      const name = this.file?.name ?? safeFileName(this.state.garment.name, 'looma');
      const text = this.engine.execute<{ text: string }>('project.save').text;
      const target = await this.host.save(name, text, saveAs ? undefined : (this.file ?? undefined));
      if (!target) return;
      // Only now, with the text safely written, does the garment count as saved.
      this.file = target;
      this.run('project.mark-saved');
      this.say(t('file.saved', { name: target.name }));
    } catch (error) {
      this.say(error instanceof Error ? error.message : String(error), true);
    }
  }

  get dirty(): boolean {
    return this.state.dirty;
  }

  /** Writes what an export command gives to a file the person chooses. */
  async exportAs(format: string, args: Record<string, unknown> = {}): Promise<void> {
    await this.saveResult(`export.${format}`, args);
  }

  async saveResult(command: string, args: Record<string, unknown> = {}): Promise<void> {
    try {
      const result = this.engine.execute<{ text?: string; data?: string; extension: string; files?: { name: string; data: string }[] }>(command, args);
      this.refresh();
      // Files that go together (a model, its materials and pictures) are saved as one ZIP.
      if (result.files) {
        const packed = zip(result.files.map((f) => ({ name: f.name, bytes: Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0)) })));
        const target = await this.host.save(safeFileName(this.state.garment.name, 'zip'), packed);
        if (target) this.say(t('file.saved', { name: target.name }));
        return;
      }
      const content = result.data === undefined ? (result.text ?? '') : Uint8Array.from(atob(result.data), (c) => c.charCodeAt(0));
      const target = await this.host.save(safeFileName(this.state.garment.name, result.extension), content);
      if (target) this.say(t('file.saved', { name: target.name }));
    } catch (error) {
      this.say(error instanceof Error ? error.message : String(error), true);
    }
  }

  /** Brings a 3D model file in, as the mannequin or as an object to fasten to the garment. */
  async importModel(as: 'mannequin' | 'object'): Promise<void> {
    try {
      const file = await this.host.openBinary(['obj', 'stl', 'ply', 'glb', 'gltf', 'fbx', 'repack']);
      if (!file) return;
      const args = { data: toBase64(file.bytes), name: file.name };
      if (as === 'mannequin') {
        if (this.run('avatar.import', args)) this.say(t('avatar.imported', { name: file.name }));
      } else {
        const made = this.run<{ prop: number }>('prop.add', args);
        if (made) this.setUi({ tab: 'objects', selection: { kind: 'prop', id: made.prop } });
      }
    } catch (error) {
      this.say(error instanceof Error ? error.message : String(error), true);
    }
  }

  /** Brings flat pieces in from a drawing: the file first, then how it is to be read. */
  async importPatterns(): Promise<void> {
    try {
      const file = await this.host.openBinary(['dxf', 'aam', 'svg', 'plt', 'hpgl', 'pdf', 'ai']);
      if (file) this.askHow('import.patterns', { data: toBase64(file.bytes), name: file.name });
    } catch (error) {
      this.say(error instanceof Error ? error.message : String(error), true);
    }
  }

  /** Starts draping, or stops it. Set by the window, which has the clock. */
  drape: () => void = () => undefined;

  /** A form for what a command still has to be told. Set by the window, which has the forms. */
  askHow: (command: string, known: Record<string, unknown>) => void = () => undefined;

  /** The pieces of a drawing, read as the form said. */
  patternsIn(args: Record<string, unknown>): void {
    const made = this.engine.execute<{ patterns: number[]; leftOut: number }>('import.patterns', args);
    this.refresh();
    this.setUi({ layout: this.ui.layout === 'room' ? 'both' : this.ui.layout, tab: 'pieces', selection: made.patterns[0] ? { kind: 'pattern', id: made.patterns[0] } : null });
    this.say(t(made.leftOut > 0 ? 'files.importedSome' : 'files.imported', { count: made.patterns.length, left: made.leftOut }));
  }

  async savePicture(canvas: HTMLCanvasElement): Promise<void> {
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
    if (!blob) return;
    try {
      const target = await this.host.save(safeFileName(this.state.garment.name, 'png'), new Uint8Array(await blob.arrayBuffer()));
      if (target) this.say(t('file.saved', { name: target.name }));
    } catch (error) {
      this.say(error instanceof Error ? error.message : String(error), true);
    }
  }
}
