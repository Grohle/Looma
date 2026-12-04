// What the engine says about how the fitting room is shown, what is measured in it and what the
// person prefers. The engine decides all of it (session/seeing.rs); these are its shapes.

import type { Label } from './engine';

export type Vec3 = [number, number, number];

export const SHOWN = ['mannequin', 'garment', 'objects', 'pins', 'seams', 'lines', 'grid', 'points', 'volumes', 'measures', 'lengths', 'legend', 'navigator', 'threads', 'baselines', 'thirds', 'size', 'speed', 'table_seams', 'table_mesh'] as const;
export type Shown = (typeof SHOWN)[number];

export interface CameraData {
  x: number;
  y: number;
  z: number;
  yaw: number;
  pitch: number;
  distance: number;
  fov: number;
  parallel: boolean;
}

export interface SavedView {
  id: number;
  name: string;
  camera: CameraData;
  display?: unknown;
  focus?: number;
}

export interface LookData {
  garment: 'textured' | 'thick' | 'transparent' | 'plain' | 'mesh' | 'pieces';
  mannequin: 'plain' | 'transparent' | 'mesh';
  faces: 'both' | 'outside' | 'inside';
  map: {
    kind: 'none' | 'strain' | 'stress' | 'pressure' | 'distance' | 'fit';
    scale: 'garment' | 'fabric';
    direction: 'all' | 'weft' | 'warp' | 'bias';
    graph: 'smooth' | 'steps';
    palette: 'color' | 'grey';
    max: (number | null)[];
    colors: string[];
  };
  show: Record<Shown, boolean>;
  hidden: number[];
  hiddenSeams: number[];
  alone: number[] | null;
  background: { top: string; bottom: string } | null;
  light: 'studio' | 'soft' | 'side' | 'back' | 'even';
  strength: number;
  section: { on: boolean; at: Vec3; turn: Vec3; frame: boolean };
  camera: CameraData;
  views: SavedView[];
  limits: { fabric: number; stretch: number; chosen: boolean }[];
  /** What the choices mean when they are drawn. */
  draw: {
    clothAlpha: number;
    bodyAlpha: number;
    back: number;
    faces: 'both' | 'outside' | 'inside';
    ambient: number;
    key: number[];
    fill: number[];
    rim: number[];
    sectionAxes: [Vec3, Vec3, Vec3];
  };
}

export interface Preferences {
  theme: 'dark' | 'light' | 'system';
  /** The language the interface itself is written in; null is whatever the browser speaks. */
  language: 'en' | 'es' | null;
  unit: 'mm' | 'cm' | 'in' | null;
  /** For millimetres, centimetres and inches. */
  decimals: [number, number, number];
  step_table: number;
  step_room: number;
  autosave: number;
  autosave_count: number;
  autosave_days: number;
  gizmo: 'one' | 'divided';
  axes: 'room' | 'piece' | 'screen';
  focus: boolean;
  unfocus: boolean;
  view_distance: number | null;
  point_size: number;
  flat: boolean;
  navigation: 'looma' | 'maya' | '3ds-max';
  /** Combinations that take the place of the preset's own; null follows the preset. */
  rotate: string | null;
  pan: string | null;
  zoom: string | null;
  /** Pixels per point the views draw with. */
  antialias: '1' | '2' | '4';
  /** What the bill of materials counts its money in. */
  currency: string;
  /** Whether folding in the room writes the angle on the line. */
  sync_fold: boolean;
  shortcuts: { function: string; keys: string }[];
}

export interface MeasureData {
  measure: number;
  name: string;
  kind: 'line' | 'ring' | 'height';
  on: 'garment' | 'mannequin';
  how: 'straight' | 'surface' | 'taut';
  shown: boolean;
  /** Its length is written beside it; absent counts as so. */
  labelled?: boolean;
  tilt: number;
  turn: number;
  /** Width in pixels of the squares at its ends. */
  marker: number;
  /** Null when the piece it was on is gone. */
  value: number | null;
  straight?: number | null;
  surface?: number | null;
  taut?: number | null;
  closed?: boolean;
  diameter?: number | null;
  label?: Vec3;
  /** The line it follows: x, y, z, x, y, z... */
  path?: number[];
}

export interface PointOnBody {
  point: string;
  volume: string;
  name: Label;
  at: Vec3;
  out: Vec3;
}

export interface Standing {
  placed: boolean;
  point?: string;
  name?: Label;
  away?: number;
  around?: number;
  along?: number;
  offset?: number;
  orientation?: '0' | '90' | '180' | '270';
  flat?: boolean;
}

export interface LegendData {
  map: LookData['map']['kind'];
  unit: string;
  steps: { color: string; value?: number; class?: 'loose' | 'tight' | 'very-tight' | 'unwearable'; share?: number }[];
  /** False while the strain is in part the quick simulator's own. */
  fair: boolean;
  least: number;
  mean: number;
  most: number;
}

export interface RoomHit {
  hit: boolean;
  on?: 'garment' | 'mannequin';
  pattern?: number;
  x?: number;
  y?: number;
  z?: number;
  normal?: Vec3;
}

export interface PointReading {
  hit: boolean;
  x: number;
  y: number;
  z: number;
  direction: 'weft' | 'warp' | 'bias';
  stretch: number;
  force: number;
  stress: number;
  pressure: number;
  distance: number;
}

export interface PictureFile {
  name: string;
  /** Base64 of a PNG. */
  data: string;
}
