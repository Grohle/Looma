// What the engine says of lights, final renders, the timeline and remarks (cc-core/src/stage.rs).

export const LIGHT_KINDS = ['rectangle', 'sphere', 'spot', 'directional', 'ies', 'dome'] as const;
export type LightKind = (typeof LIGHT_KINDS)[number];
export const DOMES = ['studio', 'soft', 'window', 'daylight', 'evening', 'boutique'] as const;
export const LIGHTINGS = ['studio', 'three-point', 'soft', 'contrast', 'backlight', 'window', 'daylight', 'evening', 'boutique'] as const;

export interface LightData {
  id: number;
  name: string;
  kind: LightKind;
  on: boolean;
  shown: boolean;
  seen: boolean;
  color: string;
  strength: number;
  x: number;
  y: number;
  z: number;
  turn: number;
  tilt: number;
  width: number;
  height: number;
  radius: number;
  cone: number;
  penumbra: number;
  soft: number;
  surroundings: number;
  picture?: boolean;
  profile?: boolean;
  lumens?: number;
  finite?: boolean;
  reach?: number;
  projection?: number;
  blend?: number;
}

export interface StudioData {
  panorama: boolean;
  near: number;
  far: number;
  iso: number;
  shutter: number;
  f_number: number;
  blur: boolean;
  focus: number;
  stretch_x: number;
  stretch_y: number;
  light_quality: 'low' | 'medium' | 'high' | 'very-high';
  material_quality: 'low' | 'medium' | 'high' | 'very-high';
  noise: number;
  minutes: number;
  cap: 'none' | 'low' | 'medium' | 'high' | 'custom';
  cap_value: number;
  clean: number;
  smooth: number;
  curve: 'natural' | 'hsv-exponential' | 'reinhard';
  burn: number;
  exposure: number;
  contrast: number;
  width: number;
  height: number;
  ppi: number;
  clear: boolean;
  top: string;
  bottom: string;
  shadow: boolean;
  shadow_strength: number;
  section_light: boolean;
  orientation: 'orbit' | 'standing';
}

export type TargetKind = 'camera' | 'light' | 'simulation' | 'pin' | 'tack';
export type Way = 'linear' | 'cubic' | 'constant';
/** Its frame, how it goes on, and its numbers. */
export type KeyData = [number, Way, ...number[]];

export interface LayerData {
  property: string;
  on: boolean;
  keys: KeyData[];
}

export interface RowData {
  of: TargetKind;
  id?: number;
  on: boolean;
  layers: LayerData[];
  clips?: { id: number; name: string; start: number; end: number; shade: number }[];
}

export interface TimelineData {
  fps: number;
  length: number;
  start: number;
  end: number;
  rows: RowData[];
  markers: { id: number; name: string; frame: number }[];
}

export interface RemarkData {
  id: number;
  text: string;
  places: [number, number, number][];
  closed: boolean;
  curved: boolean;
}

export interface VersionData {
  id: number;
  name: string;
  note: string;
  when: string;
  patterns: number;
  draped: boolean;
}

export interface StageData {
  lights: LightData[];
  /** The lights a render is made with: the garment's, or the default ones; as keys have them now. */
  lighting: LightData[];
  dark: boolean;
  studio: StudioData;
  timeline: TimelineData;
  remarks: RemarkData[];
  versions: VersionData[];
}

/** The recording, and the frame that is looked at. */
export interface FilmData {
  frames: number;
  fps: number;
  bytes: number;
  recording: boolean;
  frame: number | null;
  shown: number;
}

export interface TargetData {
  of: TargetKind;
  id: number | null;
  name: string;
  properties: { property: string; parts: string[]; unit: 'length' | 'angle' | 'number' | 'bool' | 'color'; lo: number; hi: number; value: number[] }[];
}
