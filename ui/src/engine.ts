// The engine: the Rust core compiled to WebAssembly, behind a typed wrapper.
//
// The module imports nothing and exports plain functions (see engine/crates/cc-wasm). Everything
// the application knows about garments lives in there; this file only moves text and numbers
// across the boundary.

import type { FigureData } from './mannequin';
import type { TrimLine, TrimRange, TrimsData } from './trims';
import type { LookData, Preferences } from './seeing';
import type { ProductionData } from './production';
import type { DeskData, MoreData, TableLook } from './desk';
import type { WareData } from './wares';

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
  allowances: { point: number; width: number }[];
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
  production?: ProductionData;
  /** The sheet, the states, the guidelines and the blocks (desk.ts). */
  more: MoreData;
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
  version: string;
  /** How the fitting room is shown, and what the person prefers. */
  view: LookData;
  preferences: Preferences;
  /** How the table is shown, and what is kept between garments (desk.ts). */
  table: TableLook;
  desk: DeskData;
}

export interface ParamSpec {
  name: string;
  kind: 'length' | 'angle' | 'number' | 'integer' | 'bool' | 'text' | 'id' | 'choice' | 'points' | 'ids' | 'color';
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
}

/** Lines drawn in the room besides the surfaces: pairs of points. */
export interface LineRange {
  kind: 'seams' | 'lines' | 'section' | 'volumes' | 'threads' | 'baselines';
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
  cc_body_update(): number;
  cc_body_point_count(): number;
  cc_body_triangle_count(): number;
  cc_body_positions(): number;
  cc_body_normals(): number;
  cc_body_triangles(): number;
}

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
