// What the engine says of the mannequin's joints, poses and measurements, as data, and what of posing
// is the interface's own: which joint is in hand and how a drag is meant. Nothing is worked out here.

import type { App } from './app';
import type { Label } from './engine';

export type Vec3 = [number, number, number];

export interface JointData {
  key: string;
  title: Label;
  parent: string | null;
  mirror: string;
  at: Vec3;
  /** What its three angles turn about: bend, side and twist. */
  axes: [Vec3, Vec3, Vec3];
  turn: Vec3;
  limits: [[number, number], [number, number], [number, number]];
}

export interface PosesData {
  poses: { key: string; title: Label }[];
  saved: string[];
  motions: { key: string; title: Label }[];
  motion?: { name: string; beats: number; seconds: number; loops: boolean };
}

export interface MeasurementData {
  key: string;
  title: Label;
  /** A length in millimetres; otherwise a shape, from -100 to 100. */
  length: boolean;
  main: boolean;
  least: number;
  most: number;
  asked: number | null;
  reads: number | null;
}

/** What of the mannequin is written in the garment, when it is not as it comes. */
export interface FigureData {
  skin?: { hold: number; slide: number; color?: string };
  solid?: boolean;
  details?: Record<string, number>;
  table?: import('./panels/size-table').SizeRow[];
  registered?: Record<string, unknown>;
  divide?: number;
  hair?: { style: 'short' | 'bob' | 'bun'; color: string };
  shoes?: { style: 'low' | 'boots'; heel: number; color: string; raised: boolean };
}

export const ANGLES = ['bend', 'side', 'twist'] as const;

/** How the mannequin is posed by hand. */
export interface Posing {
  on: boolean;
  /** The joint in hand. */
  joint: string;
  names: boolean;
  /** The mannequin is drawn see-through. */
  xray: boolean;
  /** Size of the marks, pixels across. */
  size: number;
  symmetric: boolean;
  /** Whether the joints linked to one that is dragged follow it. */
  linked: boolean;
  range: 'part' | 'body';
  /** Joints that keep their turn, and joints that keep their place, while another is dragged. */
  hold: string[];
  still: string[];
}

export const posing = (): Posing => ({ on: false, joint: '', names: false, xray: true, size: 12, symmetric: false, linked: true, range: 'part', hold: [], still: [] });

/** The joints, or none when the mannequin has no skeleton. */
export function jointsOf(app: App): JointData[] {
  const av = app.state.garment.avatar;
  if (av.imported && !av.rigged) return [];
  return app.engine.execute<{ joints: JointData[] }>('avatar.joints').joints;
}

/** Brings a joint to a place, as the settings of posing say. */
export function reachFor(app: App, joint: string, to: Vec3, joints: JointData[], gesture: string): void {
  const p = app.ui.posing;
  // Not linked, only the joint it hangs from turns.
  const alone = p.linked ? [] : joints.filter((j) => j.key !== joints.find((x) => x.key === joint)?.parent).map((j) => j.key);
  app.run('avatar.reach', { joint, x: to[0], y: to[1], z: to[2], range: p.linked ? p.range : 'part', hold: [...new Set([...p.hold, ...alone])].join(','), still: p.linked ? p.still.join(',') : '', gesture }, true);
}

/** Reads a file of ours and gives its text to a command. */
export async function loadFile(app: App, extension: string, command: string, args: Record<string, unknown> = {}): Promise<void> {
  try {
    const file = await app.host.openBinary([extension]);
    if (file) app.run(command, { text: new TextDecoder().decode(file.bytes), ...args });
  } catch (error) {
    app.say(error instanceof Error ? error.message : String(error), true);
  }
}
