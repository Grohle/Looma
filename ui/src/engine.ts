// The engine: the Rust core compiled to WebAssembly, behind a typed wrapper.
//
// The module imports nothing and exports plain functions (see engine/crates/cc-wasm). Everything
// the application knows about garments lives in there; this file only moves text and numbers
// across the boundary.

import type { FigureData } from './mannequin';
import type { TrimLine, TrimRange, TrimsData } from './trims';
import type { DetailLine, DetailsData } from './details';
import type { LookData, Preferences } from './seeing';
import type { ProductionData } from './production';
import type { DeskData, MoreData, TableLook } from './desk';
import type { WareData } from './wares';
import type { FilmData, StageData } from './stage';

export interface Label {
  en: string;
  es: string;
}

export interface PointData {
  id: number;
  p: [number, number];
  curve?: [number, number][];
}

export interface PlacementData {
  origin: [number, number, number];
  yaw: number;
  pitch: number;
  roll: number;
  radius: number;
}

export interface PatternData {
  id: number;
  name: string;
  fabric: number;
  position: [number, number];
  rotation: number;
  points: PointData[];
  placement: PlacementData;
  particleDistance?: number;
  layer?: number;
  frozen?: boolean;
  cutting?: CuttingData;
  inner?: InnerData[];
}

/** A line or a shape inside a piece. */
export interface InnerData {
  id: number;
  points: PointData[];
  closed: boolean;
  hole: boolean;
  /** The angle of the fold along it, at the back of the cloth: 180 is flat. */
  fold: number;
  foldStrength: number;
  taper: 'uniform' | 'start' | 'end';
  locked: boolean;
  guide: boolean;
}

export interface PinData {
  id: number;
  pattern: number;
  at: [number, number];
  /** Where in the room it is held, in millimetres. */
  to: [number, number, number];
}

export interface ElasticData {
  id: number;
  pattern: number;
  point: number;
  ratio: number;
  strength: number;
}

export type Weave = 'smooth' | 'plain' | 'twill' | 'twill31' | 'satin' | 'canvas' | 'knit' | 'felt';

/** A fabric to start from: Looma's own or one of Repackshot's. */
export interface MaterialData {
  key: string;
  name: Label;
  group: 'textile' | 'leather' | 'rubber' | 'paper';
  origin: 'looma' | 'repackshot';
  color: string;
  weight: number;
}

export interface EdgeRef {
  pattern: number;
  point: number;
}

export interface SeamData {
  id: number;
  a: EdgeRef;
  b: EdgeRef;
  /** The stretch of each edge that is sewn, as shares of its length. */
  spanA: [number, number];
  spanB: [number, number];
  /** Seams made together share this and are edited as one. */
  group: number | null;
  active: boolean;
  tension: number;
  tensionStrength: number;
  fold: number;
  foldStrength: number;
  flip: boolean;
}

export interface NotchData {
  id: number;
  point: number;
  at: number;
  shape: 'slit' | 'wedge' | 'tee' | 'box';
  length: number;
  angle: number;
  name: string;
  flip: boolean;
  direction: 'center' | 'first' | 'second';
  placement: 'point' | 'seamline' | 'point-perpendicular' | 'allowance-perpendicular';
  wedge: [number, number][];
}

export interface SymbolData {
  id: number;
  point: number;
  at: number;
  line: 'place-on-fold' | 'grain';
  name: string;
  flip: boolean;
}

/** What a piece carries for the cutting table; absent while nothing was set. */
export interface CuttingData {
  locked: boolean;
  grain: number;
  count: number;
  role: 'main' | 'lining' | 'interlining' | 'trim' | 'template';
  stage: 'drafting' | 'checked' | 'final';
  notches: NotchData[];
  notes: { id: number; text: string; at: [number, number]; angle: number }[];
  allowances: { point: number; width: number; corner: 'extension' | 'perpendicular' }[];
  symbols: SymbolData[];
}

export const SLOTS = ['color', 'normal', 'roughness', 'metalness', 'opacity', 'height', 'wash'] as const;
export type Slot = (typeof SLOTS)[number];
export const KINDS = ['matte', 'shiny', 'satin', 'velvet', 'leather', 'metal', 'plastic', 'glass', 'denim', 'iridescent', 'glitter', 'toon'] as const;
export type Kind = (typeof KINDS)[number];

export interface MaterialJson {
  kind?: Kind;
  metalness?: number;
  reflection?: number;
  specular?: string;
  opacity?: number;
  emission?: string;
  relief?: number;
  height?: number;
  clip?: number;
  roughMap?: number;
  roughInvert?: boolean;
  byAlpha?: boolean;
  recolor?: 'none' | 'grey' | 'switch';
  shadow?: [number, number];
  size?: [number, number];
  angle?: number;
  at?: [number, number];
  flip?: [boolean, boolean];
  unified?: [number, number];
  wash?: string;
  washBlend?: 'normal' | 'overlay' | 'screen' | 'soft-light';
  colors?: string[];
  amounts?: number[];
  maps?: Partial<Record<Slot, number>>;
}

/** A side of a fabric with a look of its own. */
export interface SideJson {
  color: string;
  sameColor: boolean;
  weave: Weave;
  weftColor: string;
  threads: number;
  depth: number;
  fuzz: number;
  roughness: number;
  material?: MaterialJson;
}

export interface PictureData {
  id: number;
  name: string;
  width: number;
  height: number;
  bytes: number;
  size: [number, number];
}

export interface GraphicStyleData {
  id: number;
  name: string;
  item: string;
  technique: 'print' | 'embroidery' | 'logo' | 'wash';
  ink: 'plain' | 'blend' | 'crack' | 'distress' | 'foil';
  color: string;
  roughness: number;
  material: MaterialJson;
  locked: boolean;
  note: string;
  fields: [string, string][];
}

export interface GraphicData {
  id: number;
  style: number;
  pattern: number;
  at: [number, number];
  angle: number;
  flip: [boolean, boolean];
  face: 'front' | 'back' | 'both';
  tile: 'none' | 'row' | 'column' | 'all';
  lift: number;
  locked: boolean;
  over: boolean;
  crop: [number, number, number, number];
  cropped: boolean;
  fill: 'clear' | 'extend' | 'tile' | 'color';
  fillColor: string;
  group: number | null;
  pinned: boolean;
  perSize: [number, number][];
}

export interface PrintData {
  id: number;
  fabric: number;
  name: string;
  face: 'front' | 'back' | 'both';
  repeat: 'block' | 'half-drop' | 'brick' | 'diamond' | 'stripe';
  space: [number, number];
  shift: [number, number];
  color: string;
  roughness: number;
  material: MaterialJson;
  blend: boolean;
}

/** Pictures and what is done with them; a list that is empty is left out. */
export interface ArtworkData {
  images?: PictureData[];
  folders?: { id: number; name: string }[];
  pieces?: { pattern: number; at: [number, number]; drawn: number; collision: number }[];
  styles?: GraphicStyleData[];
  graphics?: GraphicData[];
  groups?: { id: number; name: string; locked: boolean }[];
  prints?: PrintData[];
  uv?: { pattern: number; at: [number, number]; scale: number; angle: number }[];
  uvArea?: [[number, number], [number, number]];
  palette?: [string, string][];
}

export interface FabricData {
  id: number;
  name: string;
  color: string;
  weight: number;
  thickness: number;
  stretchWeft: number;
  stretchWarp: number;
  shear: number;
  bendWeft: number;
  bendWarp: number;
  friction: number;
  weave: Weave;
  weftColor: string;
  threads: number;
  depth: number;
  fuzz: number;
  roughness: number;
  /** What it is made of to the eye; only what is not as usual. See the engine's `cc_core::material`. */
  material?: MaterialJson;
  back?: SideJson;
  edge?: SideJson;
  item?: string;
  classification?: string;
  supplier?: string;
  owner?: string;
  folder?: number;
  bendBias?: number;
  damping?: number;
  /** Buckling: how readily a fold gives way (0 never), and the share of bending left once it has. */
  buckleRatio?: number;
  buckleRatioBias?: number;
  buckleWeft?: number;
  buckleWarp?: number;
  buckleBias?: number;
  /** Present while the fabric behaves as one of a measured table says. */
  measured: { stretch: number; shear: number; bend: number; damping: number } | null;
}

export interface AvatarData {
  body: 'female' | 'male';
  height: number;
  bust: number;
  waist: number;
  hip: number;
  inseam: number;
  visible: boolean;
  /** True when the body came from a file rather than from measurements. */
  imported: boolean;
  /** An imported body that was given a skeleton. */
  rigged?: boolean;
  /** What of it is not as it comes: its pose, finer measurements, skin. */
  figure?: FigureData;
}

export interface PropData {
  id: number;
  name: string;
  color: string;
  origin: [number, number, number];
  yaw: number;
  pitch: number;
  roll: number;
  scale: number;
  attach?: { pattern: number; at: [number, number]; lift: number };
  ware: WareData;
}

export interface PropRange {
  prop: number;
  firstTriangle: number;
  triangles: number;
  color: string;
}

export interface SizeStandard {
  key: string;
  name: Label;
  region: string;
  body: 'female' | 'male';
  basis: Label;
  confidence: 'high' | 'medium' | 'low';
  notes: string | null;
  sizes: string[];
}

export interface SimData {
  solver: 'looma' | 'repackshot';
  selfCollision: boolean;
  particleDistance: number;
  gravity: number;
  substeps: number;
  collisionGap: number;
  airDamping: number;
  /** Whether the floor stops the cloth, and how high it stands in millimetres. */
  ground: boolean;
  groundHeight: number;
  /** Pieces made much stiffer for a while, pieces left out, and the seams switched off with them. */
  strengthened: number[];
  heldOut: number[];
  muted: number[];
}

export interface GarmentData {
  name: string;
  unit: 'mm' | 'cm' | 'in';
  fabrics: FabricData[];
  patterns: PatternData[];
  seams: SeamData[];
  props: PropData[];
  pins: PinData[];
  /** Pairs of pieces edited as one. */
  twins: { a: number; b: number; mirrored: boolean; sewing: boolean }[];
  elastics: ElasticData[];
  avatar: AvatarData;
  simulation: SimData;
  trims: TrimsData;
  details: DetailsData;
  production?: ProductionData;
  /** The sheet, the states, the guidelines and the blocks (desk.ts). */
  more: MoreData;
  artwork: ArtworkData;
  stage: StageData;
  /** The wind controllers of the room, as the engine keeps them. */
  wind: WindData[];
}

/** One wind controller: what blows on the cloth while it is simulated. */
export interface WindData {
  id: number;
  name: string;
  kind: 'spherical' | 'planar';
  on: boolean;
  x: number;
  y: number;
  z: number;
  /** The one way a planar wind blows: round from the front, and up or down, in degrees. */
  turn: number;
  tilt: number;
  strength: number;
  decay: number;
  frequency: number;
  turbulence: number;
  /** How far it reaches in millimetres; null is the whole room. */
  reach: number | null;
}

export interface ClothInfo {
  built: boolean;
  points?: number;
  triangles?: number;
  seconds?: number;
  speed?: number;
  seamGapMean?: number;
  seamGapMax?: number;
  strain?: number;
  /** After a step: whether the mannequin is still moving. */
  moves?: boolean;
  /** And whether its seams let the garment be called at rest. */
  sewn?: boolean;
}

export interface PieceInfo {
  pattern: number;
  fabric: number;
  firstPoint: number;
  points: number;
  firstTriangle: number;
  triangles: number;
}

export interface ShapeData {
  pattern: number;
  /** One flat `x, y, x, y, ...` polyline per edge, in the pattern's own coordinates. */
  edges: number[][];
  /** The same edges as Bézier controls (see nodes.ts); empty for a straight one. */
  controls: number[][];
  /** The lines inside, each with its edges the same two ways. */
  inner: { line: number; edges: number[][]; controls: number[][] }[];
  /** The line it is cut along, with its seam allowances; empty when it has none. */
  cut: number[];
}

export interface EngineState {
  revision: number;
  dirty: boolean;
  undo: Label | null;
  redo: Label | null;
  garment: GarmentData;
  cloth: ClothInfo;
  /** Whether the mannequin is on its way to a pose, or playing a movement. */
  mannequin: { moves: boolean; plays: boolean; beat: number | null };
  pieces: PieceInfo[];
  shapes: ShapeData[];
  trimLines: TrimLine[];
  detailLines: DetailLine[];
  /** The edge paint style the session has chosen for new paint. */
  detail: { paintStyle: number };
  version: string;
  /** How the fitting room is shown, and what the person prefers. */
  view: LookData;
  film: FilmData;
  preferences: Preferences;
  /** How the table is shown, and what is kept between garments (desk.ts). */
  table: TableLook;
  desk: DeskData;
}

export interface ParamSpec {
  name: string;
  kind: 'length' | 'angle' | 'number' | 'integer' | 'bool' | 'text' | 'id' | 'choice' | 'points' | 'places' | 'ids' | 'color';
  required: boolean;
  about: Label;
  options?: string[];
}

export interface CommandSpec {
  id: string;
  title: Label;
  about: Label;
  effect: 'query' | 'edit' | 'session';
  params: ParamSpec[];
  catalog: string[];
}

export class CommandError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

export interface Mesh {
  version: number;
  positions: Float32Array;
  normals: Float32Array;
  triangles: Uint32Array;
  /** Cloth only: where each point lies on its pattern, in millimetres. */
  flat?: Float32Array;
  /** Cloth only: a colour for each point, or empty when the fabrics are drawn as they look. */
  colors?: Float32Array;
  /** Cloth only: which triangles are of which piece; hidden pieces have none. */
  runs?: ClothRun[];
}

/** The triangles of one piece in the cloth as it is drawn. */
export interface ClothRun {
  pattern: number;
  fabric: number;
  firstTriangle: number;
  triangles: number;
  /** Drawn with its thickness: from which of its triangles on they are of the back, and of the cut edge. */
  parts: [number, number] | null;
}

/** Lines drawn in the room besides the surfaces: pairs of points. */
export interface LineRange {
  kind: 'seams' | 'lines' | 'edges' | 'guides' | 'section' | 'volumes' | 'threads' | 'baselines';
  first: number;
  points: number;
}

interface Exports {
  memory: WebAssembly.Memory;
  cc_alloc(len: number): number;
  cc_free(ptr: number, len: number): void;
  cc_execute(ptr: number, len: number): number;
  cc_state(): void;
  cc_commands(): void;
  cc_result_ptr(): number;
  cc_result_len(): number;
  cc_cloth_build(): number;
  cc_cloth_update(): number;
  cc_cloth_point_count(): number;
  cc_cloth_triangle_count(): number;
  cc_cloth_positions(): number;
  cc_cloth_normals(): number;
  cc_cloth_triangles(): number;
  cc_cloth_flat(): number;
  cc_cloth_color_count(): number;
  cc_cloth_colors(): number;
  cc_lines_update(): number;
  cc_lines_positions(): number;
  cc_props_update(): number;
  cc_props_point_count(): number;
  cc_props_positions(): number;
  cc_props_normals(): number;
  cc_props_triangles(): number;
  cc_trims_update(threads: number): number;
  cc_trims_point_count(): number;
  cc_trims_positions(): number;
  cc_trims_normals(): number;
  cc_trims_triangles(): number;
  cc_sheet(ptr: number, len: number): number;
  cc_sheet_pixels(): number;
  cc_sheet_width(): number;
  cc_sheet_height(): number;
  cc_body_update(): number;
  cc_body_point_count(): number;
  cc_body_triangle_count(): number;
  cc_body_positions(): number;
  cc_body_normals(): number;
  cc_body_triangles(): number;
  cc_trace_begin(ptr: number, len: number): number;
  cc_trace_tile(x: number, y: number, w: number, h: number, from: number, count: number): number;
  cc_trace_numbers(): number;
  cc_numbers(len: number): number;
  cc_film_begin(w: number, h: number): number;
  cc_film_add(x: number, y: number, w: number, h: number, count: number): number;
  cc_film_noise(x: number, y: number, w: number, h: number): number;
  cc_film_develop(clean: number): number;
  cc_film_pixels(): number;
  cc_picture_file(ptr: number, len: number, w: number, h: number, jpg: number): number;
  cc_video_begin(ptr: number, len: number, w: number, h: number, fps: number): number;
  cc_video_push(ptr: number, len: number): number;
  cc_video_end(): number;
}

/** A rectangle of a render: left, top, width, height. */
export type Tile = [number, number, number, number];

const encoder = new TextEncoder();
const decoder = new TextDecoder();

export class Engine {
  private constructor(private x: Exports) {}

  /** Instantiates the module from its bytes. It needs nothing from the page: no imports. */
  static async fromBytes(bytes: BufferSource): Promise<Engine> {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new Engine(instance.exports as unknown as Exports);
  }

  static async load(url: string): Promise<Engine> {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`cannot load the engine (${response.status})`);
    return Engine.fromBytes(await response.arrayBuffer());
  }

  /** The same from a module compiled once, for several engines. */
  static async fromModule(module: WebAssembly.Module): Promise<Engine> {
    return new Engine((await WebAssembly.instantiate(module, {})).exports as unknown as Exports);
  }

  // ---- final renders and films ---------------------------------------------------------------

  /** Calls with some bytes in the engine's memory, for the length of the call. */
  private give<T>(bytes: Uint8Array, call: (ptr: number) => T): T {
    const ptr = this.x.cc_alloc(bytes.length);
    new Uint8Array(this.x.memory.buffer, ptr, bytes.length).set(bytes);
    try {
      return call(ptr);
    } finally {
      this.x.cc_free(ptr, bytes.length);
    }
  }

  private must(done: number): void {
    if (done) return;
    const answer = JSON.parse(this.result()) as { error?: { code: string; message: string } };
    throw new CommandError(answer.error?.code ?? 'failed', answer.error?.message ?? 'the engine refused');
  }

  private bytes(): Uint8Array {
    return new Uint8Array(this.x.memory.buffer, this.x.cc_result_ptr(), this.x.cc_result_len()).slice();
  }

  /** Gets a render ready (see `trace_begin` in cc-wasm). */
  traceBegin(request: Record<string, unknown>): void {
    const bytes = encoder.encode(JSON.stringify(request));
    this.must(this.give(bytes, (ptr) => this.x.cc_trace_begin(ptr, bytes.length)));
  }

  traceTile(tile: Tile, from: number, count: number): Float32Array {
    const length = this.x.cc_trace_tile(...tile, from, count);
    return new Float32Array(this.x.memory.buffer, this.x.cc_trace_numbers(), length).slice();
  }

  filmBegin(width: number, height: number): boolean {
    return this.x.cc_film_begin(width, height) !== 0;
  }

  filmAdd(tile: Tile, count: number, numbers: Float32Array): void {
    const at = this.x.cc_numbers(numbers.length);
    new Float32Array(this.x.memory.buffer, at, numbers.length).set(numbers);
    this.x.cc_film_add(...tile, count);
  }

  filmNoise(tile: Tile): number {
    return this.x.cc_film_noise(...tile);
  }

  filmDevelop(clean: boolean): Uint8ClampedArray {
    const length = this.x.cc_film_develop(clean ? 1 : 0);
    return new Uint8ClampedArray(this.x.memory.buffer, this.x.cc_film_pixels(), length).slice();
  }

  /** A picture as a file: PNG, see-through when the settings say so, or JPG. */
  pictureFile(rgba: Uint8Array | Uint8ClampedArray, width: number, height: number, jpg: boolean): Uint8Array {
    const pixels = new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.length);
    const done = this.give(pixels, (ptr) => this.x.cc_picture_file(ptr, pixels.length, width, height, jpg ? 1 : 0));
    if (!done) throw new CommandError('failed', 'the picture is not of its size');
    return this.bytes();
  }

  videoBegin(kind: string, width: number, height: number, fps: number): void {
    const bytes = encoder.encode(kind);
    this.must(this.give(bytes, (ptr) => this.x.cc_video_begin(ptr, bytes.length, width, height, fps)));
  }

  videoPush(rgba: Uint8Array | Uint8ClampedArray): void {
    const pixels = new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.length);
    this.must(this.give(pixels, (ptr) => this.x.cc_video_push(ptr, pixels.length)));
  }

  videoEnd(): Uint8Array {
    this.must(this.x.cc_video_end());
    return this.bytes();
  }

  private result(): string {
    // The memory may have grown during the call, so the view is made afresh each time.
    const bytes = new Uint8Array(this.x.memory.buffer, this.x.cc_result_ptr(), this.x.cc_result_len());
    return decoder.decode(bytes);
  }

  /** Runs a command of the registry. Throws `CommandError` when the engine refuses it. */
  execute<T = Record<string, unknown>>(command: string, args: Record<string, unknown> = {}): T {
    const request = encoder.encode(JSON.stringify({ command, args }));
    const ptr = this.x.cc_alloc(request.length);
    new Uint8Array(this.x.memory.buffer, ptr, request.length).set(request);
    this.x.cc_execute(ptr, request.length);
    this.x.cc_free(ptr, request.length);
    const answer = JSON.parse(this.result()) as { ok: boolean; result?: T; error?: { code: string; message: string } };
    if (!answer.ok) throw new CommandError(answer.error?.code ?? 'failed', answer.error?.message ?? 'the command failed');
    return answer.result as T;
  }

  state(): EngineState {
    this.x.cc_state();
    return JSON.parse(this.result()) as EngineState;
  }

  commands(): CommandSpec[] {
    this.x.cc_commands();
    return JSON.parse(this.result()) as CommandSpec[];
  }

  /**
   * The cloth as it is now. `build` meshes the patterns first if there is no cloth yet; it
   * throws when they cannot be meshed. Without it, no cloth gives null.
   *
   * The arrays are views into the engine's memory: use them before the next engine call.
   */
  cloth(build: boolean): Mesh | null {
    const version = build ? this.x.cc_cloth_build() : this.x.cc_cloth_update();
    if (version === 0) {
      if (build) {
        const answer = JSON.parse(this.result()) as { error?: { code: string; message: string } };
        if (answer.error) throw new CommandError(answer.error.code, answer.error.message);
      }
      return null;
    }
    const runs = JSON.parse(this.result()) as ClothRun[];
    const points = this.x.cc_cloth_point_count();
    const buffer = this.x.memory.buffer;
    return {
      version,
      positions: new Float32Array(buffer, this.x.cc_cloth_positions(), points * 3),
      normals: new Float32Array(buffer, this.x.cc_cloth_normals(), points * 3),
      triangles: new Uint32Array(buffer, this.x.cc_cloth_triangles(), this.x.cc_cloth_triangle_count() * 3),
      flat: new Float32Array(buffer, this.x.cc_cloth_flat(), points * 2),
      colors: new Float32Array(buffer, this.x.cc_cloth_colors(), this.x.cc_cloth_color_count()),
      runs,
    };
  }

  /** The seams, the lines inside the pieces and the other lines that are shown, as they are now. */
  lines(): { positions: Float32Array; ranges: LineRange[] } {
    const points = this.x.cc_lines_update();
    const ranges = JSON.parse(this.result()) as LineRange[];
    return { ranges, positions: new Float32Array(this.x.memory.buffer, this.x.cc_lines_positions(), points * 3) };
  }

  /** The imported objects where they are now, as one mesh, and which triangles are whose. */
  props(): { mesh: Mesh | null; ranges: PropRange[] } {
    const triangles = this.x.cc_props_update();
    const ranges = JSON.parse(this.result()) as PropRange[];
    if (triangles === 0) return { mesh: null, ranges };
    const points = this.x.cc_props_point_count();
    const buffer = this.x.memory.buffer;
    this.propsVersion += 1;
    return {
      ranges,
      mesh: {
        version: this.propsVersion,
        positions: new Float32Array(buffer, this.x.cc_props_positions(), points * 3),
        normals: new Float32Array(buffer, this.x.cc_props_normals(), points * 3),
        triangles: new Uint32Array(buffer, this.x.cc_props_triangles(), triangles * 3),
      },
    };
  }

  /** The trims where they are on the cloth now, like `props`. Without `threads` the stitching is left out. */
  trims(threads: boolean): { mesh: Mesh | null; ranges: TrimRange[] } {
    const triangles = this.x.cc_trims_update(threads ? 1 : 0);
    if (triangles === 0) return { mesh: null, ranges: [] };
    const ranges = JSON.parse(this.result()) as TrimRange[];
    const points = this.x.cc_trims_point_count();
    const buffer = this.x.memory.buffer;
    this.propsVersion += 1;
    return {
      ranges,
      mesh: {
        version: this.propsVersion,
        positions: new Float32Array(buffer, this.x.cc_trims_positions(), points * 3),
        normals: new Float32Array(buffer, this.x.cc_trims_normals(), points * 3),
        triangles: new Uint32Array(buffer, this.x.cc_trims_triangles(), triangles * 3),
      },
    };
  }

  private propsVersion = 0;

  /** A picture that `fabric.drawing` named, four bytes a pixel in rows from the top; a copy of its own. */
  sheet(key: string): { width: number; height: number; data: Uint8Array } | null {
    const text = encoder.encode(key);
    const ptr = this.x.cc_alloc(text.length);
    new Uint8Array(this.x.memory.buffer, ptr, text.length).set(text);
    const made = this.x.cc_sheet(ptr, text.length);
    this.x.cc_free(ptr, text.length);
    if (!made) return null;
    const [width, height] = [this.x.cc_sheet_width(), this.x.cc_sheet_height()];
    const data = new Uint8Array(this.x.memory.buffer, this.x.cc_sheet_pixels(), width * height * 4).slice();
    // The engine need not keep it.
    this.x.cc_sheet(0, 0);
    return { width, height, data };
  }

  /** The mannequin's surface; its version changes when its measurements do. */
  body(): Mesh {
    const version = this.x.cc_body_update();
    const points = this.x.cc_body_point_count();
    const buffer = this.x.memory.buffer;
    return {
      version,
      positions: new Float32Array(buffer, this.x.cc_body_positions(), points * 3),
      normals: new Float32Array(buffer, this.x.cc_body_normals(), points * 3),
      triangles: new Uint32Array(buffer, this.x.cc_body_triangles(), this.x.cc_body_triangle_count() * 3),
    };
  }
}
