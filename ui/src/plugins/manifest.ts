// What a plugin says of itself (`manifest.json`), checked field by field, and the values it is given.
//
// Two kinds of plugin open in Looma. A garment plugin is Looma's own (`"app": "looma"`): it declares
// actions with typed arguments and the permissions it asks for. An image plugin is Repackshot's, with
// Repackshot's manifest unchanged: that part is ported from its src/core/plugins.ts (same owner, same
// licence) without what only Repackshot's render window uses (jobs, thumbnails, recipe filters).
//
// No run-time imports: tools/plugin-pack.mjs reads this file with Node's type stripping.

import type { Label, ParamSpec } from '../engine';

/** The ABI of image plugins: Repackshot's messages, version 1. */
export const IMAGE_ABI = 1;
/** The ABI of garment plugins: Looma's messages, version 1. */
export const GARMENT_ABI = 1;

/** What a garment plugin may ask for. Nothing is granted that its manifest does not list. */
export const PERMISSIONS = ['garment.read', 'garment.edit'] as const;
export type Permission = (typeof PERMISSIONS)[number];

interface Common {
  abi: number;
  id: string;
  name: Label;
  version: string;
  publisher: string;
  licence: { label: Label; file?: string };
  homepage?: string;
  summary: Label;
  /** The plugin's code: one ES module, run in a worker. */
  entry: string;
  /** Its WebAssembly module, if any; with `noImports` a module that imports anything is refused. */
  wasm: { file: string; noImports: boolean } | null;
  /** The files of the package the plugin is sent at start, besides the entry. */
  files: string[];
}

export interface PluginAction {
  id: string;
  title: Label;
  about: Label;
  /** Described as the engine describes a command's, so the palette builds the same form. */
  params: ParamSpec[];
}

export interface GarmentManifest extends Common {
  app: 'looma';
  permissions: Permission[];
  actions: PluginAction[];
}

export type ControlValue = number | boolean | string;
interface ControlBase {
  key: string;
  label: Label;
  group: string;
  aux?: Label;
}
export interface SliderControl extends ControlBase {
  kind: 'slider';
  min: number;
  max: number;
  step: number;
  default: number;
  unit?: string;
  /** What the value reads at `min` instead of the number: the plugin uses its recipe's own there. */
  minLabel?: Label;
  role?: 'seed';
}
export interface SelectControl extends ControlBase {
  kind: 'select';
  options: { value: string; label: Label }[];
  default: string;
}
export interface ToggleControl extends ControlBase {
  kind: 'toggle';
  default: boolean;
}
export type Control = SliderControl | SelectControl | ToggleControl;

export interface ImageManifest extends Common {
  app?: undefined;
  licence: { kind: 'closed'; label: Label; file?: string };
  homepage: string;
  notice: Label;
  logo: string;
  slots: string[];
  notices?: string;
  base?: string;
  groups: { id: string; label: Label }[];
  controls: Control[];
}

export type Manifest = GarmentManifest | ImageManifest;
export type Parsed = { ok: true; manifest: Manifest } | { ok: false; problems: string[] };

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

export const PLUGIN_ID = /^[a-z0-9][a-z0-9.-]{0,63}$/;
const ACTION_ID = /^[a-z0-9][a-z0-9-]{0,31}$/;
const PARAM_NAME = /^[a-z][a-z0-9_]{0,31}$/;
const CONTROL_KEY = /^[A-Za-z][A-Za-z0-9_]{0,31}$/;
const FILE = /^[A-Za-z0-9_][A-Za-z0-9._-]*(\/[A-Za-z0-9_][A-Za-z0-9._-]*)*$/;
const KINDS: readonly ParamSpec['kind'][] = ['length', 'angle', 'number', 'integer', 'bool', 'text', 'id', 'choice', 'points', 'color'];
const MAX_ACTIONS = 32;
const MAX_PARAMS = 24;
const MAX_CONTROLS = 128;

function label(v: unknown): Label | null {
  return isRecord(v) && typeof v.en === 'string' && typeof v.es === 'string' && v.en.trim() !== '' && v.es.trim() !== '' && v.en.length <= 400 && v.es.length <= 400 ? { en: v.en, es: v.es } : null;
}

const fileName = (v: unknown): v is string => typeof v === 'string' && v.length <= 255 && FILE.test(v);
const httpsUrl = (v: unknown): v is string => typeof v === 'string' && /^https:\/\/[^\s]+$/.test(v) && v.length <= 2048;
const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);

/** The fields both kinds of manifest share. */
function common(raw: Record<string, unknown>, problems: string[]): Common {
  const name = label(raw.name);
  const summary = label(raw.summary);
  const licence = isRecord(raw.licence) ? raw.licence : {};
  const licenceLabel = label(licence.label);
  if (typeof raw.id !== 'string' || !PLUGIN_ID.test(raw.id)) problems.push('id');
  if (!name) problems.push('name');
  if (typeof raw.version !== 'string' || !/^[0-9A-Za-z.+-]{1,32}$/.test(raw.version)) problems.push('version');
  if (typeof raw.publisher !== 'string' || raw.publisher.trim() === '' || raw.publisher.length > 120) problems.push('publisher');
  if (!licenceLabel || (licence.file !== undefined && !fileName(licence.file))) problems.push('licence');
  if (!summary) problems.push('summary');
  if (!fileName(raw.entry) || !raw.entry.endsWith('.js')) problems.push('entry');
  let wasm: Common['wasm'] = null;
  if (raw.wasm !== undefined && raw.wasm !== null) {
    if (!isRecord(raw.wasm) || !fileName(raw.wasm.file) || typeof raw.wasm.noImports !== 'boolean') problems.push('wasm');
    else wasm = { file: raw.wasm.file, noImports: raw.wasm.noImports };
  }
  const files = Array.isArray(raw.files) ? raw.files : raw.files === undefined && raw.app === 'looma' ? [] : null;
  if (!files || files.length > 4096 || !files.every(fileName) || new Set(files).size !== files.length) problems.push('files');
  return {
    abi: raw.abi as number,
    id: raw.id as string,
    name: name as Label,
    version: raw.version as string,
    publisher: raw.publisher as string,
    licence: { label: licenceLabel as Label, ...(licence.file !== undefined ? { file: licence.file as string } : {}) },
    summary: summary as Label,
    entry: raw.entry as string,
    wasm,
    files: [...((files ?? []) as string[])],
  };
}

// ---- garment plugins -------------------------------------------------------------------------

function param(raw: unknown, at: string, problems: string[]): ParamSpec | null {
  if (!isRecord(raw)) {
    problems.push(at);
    return null;
  }
  const before = problems.length;
  const about = label(raw.about);
  if (typeof raw.name !== 'string' || !PARAM_NAME.test(raw.name)) problems.push(`${at}.name`);
  if (!KINDS.includes(raw.kind as ParamSpec['kind'])) problems.push(`${at}.kind`);
  if (typeof raw.required !== 'boolean') problems.push(`${at}.required`);
  if (!about) problems.push(`${at}.about`);
  const options = raw.options;
  if (raw.kind === 'choice' && (!Array.isArray(options) || options.length === 0 || options.length > 256 || !options.every((o) => typeof o === 'string' && o !== '' && o.length <= 64))) problems.push(`${at}.options`);
  if (problems.length > before) return null;
  return {
    name: raw.name as string,
    kind: raw.kind as ParamSpec['kind'],
    required: raw.required as boolean,
    about: about as Label,
    ...(raw.kind === 'choice' ? { options: [...(options as string[])] } : {}),
  };
}

function garmentManifest(raw: Record<string, unknown>): Parsed {
  const problems: string[] = [];
  const base = common(raw, problems);
  if (raw.abi !== GARMENT_ABI) problems.push(`abi ${String(raw.abi)} (this Looma speaks ${GARMENT_ABI})`);
  if (raw.homepage !== undefined && !httpsUrl(raw.homepage)) problems.push('homepage');
  const asked = raw.permissions;
  if (!Array.isArray(asked) || !asked.every((p) => (PERMISSIONS as readonly unknown[]).includes(p))) problems.push('permissions');
  const actions: PluginAction[] = [];
  if (!Array.isArray(raw.actions) || raw.actions.length === 0 || raw.actions.length > MAX_ACTIONS) problems.push('actions');
  else {
    raw.actions.forEach((a: unknown, i) => {
      const at = `actions[${i}]`;
      const r = isRecord(a) ? a : {};
      const title = label(r.title);
      const about = label(r.about);
      if (typeof r.id !== 'string' || !ACTION_ID.test(r.id) || actions.some((x) => x.id === r.id)) problems.push(`${at}.id`);
      if (!title) problems.push(`${at}.title`);
      if (!about) problems.push(`${at}.about`);
      const list = r.params === undefined ? [] : r.params;
      const params: ParamSpec[] = [];
      if (!Array.isArray(list) || list.length > MAX_PARAMS) problems.push(`${at}.params`);
      else {
        list.forEach((p: unknown, k) => {
          const read = param(p, `${at}.params[${k}]`, problems);
          if (read && params.some((x) => x.name === read.name)) problems.push(`${at}.params[${k}].name (twice)`);
          else if (read) params.push(read);
        });
      }
      if (title && about) actions.push({ id: r.id as string, title, about, params });
    });
  }
  if (problems.length > 0) return { ok: false, problems };
  return {
    ok: true,
    manifest: { ...base, app: 'looma', ...(raw.homepage !== undefined ? { homepage: raw.homepage as string } : {}), permissions: PERMISSIONS.filter((p) => (asked as unknown[]).includes(p)), actions },
  };
}

/** The arguments of an action, each of its declared kind; anything else is an error that names it. */
export function checkArguments(action: PluginAction, args: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const name of Object.keys(args)) if (!action.params.some((p) => p.name === name)) throw new Error(`${action.id} has no argument '${name}'`);
  for (const p of action.params) {
    const v = args[p.name];
    if (v === undefined || v === null) {
      if (p.required) throw new Error(`${action.id} needs the argument '${p.name}'`);
      continue;
    }
    const fine = {
      length: finite,
      angle: finite,
      number: finite,
      integer: (x: unknown) => Number.isSafeInteger(x),
      id: (x: unknown) => Number.isSafeInteger(x) && (x as number) > 0,
      bool: (x: unknown) => typeof x === 'boolean',
      text: (x: unknown) => typeof x === 'string' && x.length <= 10_000,
      color: (x: unknown) => typeof x === 'string' && /^#[0-9a-fA-F]{6}$/.test(x),
      choice: (x: unknown) => (p.options ?? []).includes(x as string),
      points: (x: unknown) => Array.isArray(x) && x.length <= 10_000 && x.every((q) => Array.isArray(q) && q.length === 2 && q.every(finite)),
      places: (x: unknown) => Array.isArray(x) && x.length <= 10_000 && x.every((q) => Array.isArray(q) && q.length === 3 && q.every(finite)),
      ids: (x: unknown) => Array.isArray(x) && x.length <= 10_000 && x.every((id) => Number.isInteger(id) && (id as number) >= 0),
    }[p.kind](v);
    if (!fine) throw new Error(`the argument '${p.name}' is not a valid ${p.kind}`);
    out[p.name] = v;
  }
  return out;
}

// ---- image plugins (Repackshot's) --------------------------------------------------------------

function control(raw: unknown, groups: Set<string> | null, problems: string[], at: string): Control | null {
  if (!isRecord(raw)) {
    problems.push(`${at}: not an object`);
    return null;
  }
  const before = problems.length;
  const { key, group, min, max, step } = raw;
  const def = raw.default;
  const lab = label(raw.label);
  if (typeof key !== 'string' || !CONTROL_KEY.test(key)) problems.push(`${at}.key`);
  if (!lab) problems.push(`${at}.label`);
  if (typeof group !== 'string' || group === '' || (groups && !groups.has(group))) problems.push(`${at}.group`);
  const aux = raw.aux === undefined ? undefined : label(raw.aux);
  if (aux === null) problems.push(`${at}.aux`);
  const base = { key: key as string, label: lab as Label, group: group as string, ...(aux ? { aux } : {}) };
  if (raw.kind === 'slider') {
    if (!finite(min) || !finite(max) || !(max > min)) problems.push(`${at}.min/max`);
    if (!finite(step) || !(step > 0)) problems.push(`${at}.step`);
    if (!finite(def) || (finite(min) && def < min) || (finite(max) && def > max)) problems.push(`${at}.default`);
    if (raw.unit !== undefined && (typeof raw.unit !== 'string' || raw.unit.length > 12)) problems.push(`${at}.unit`);
    const minLabel = raw.minLabel === undefined ? undefined : label(raw.minLabel);
    if (minLabel === null) problems.push(`${at}.minLabel`);
    if (raw.role !== undefined && (raw.role !== 'seed' || !Number.isInteger(min) || !Number.isInteger(max) || step !== 1 || !Number.isInteger(def))) problems.push(`${at}.role`);
    if (problems.length > before) return null;
    return { ...base, kind: 'slider', min: min as number, max: max as number, step: step as number, default: def as number, ...(typeof raw.unit === 'string' ? { unit: raw.unit } : {}), ...(minLabel ? { minLabel } : {}), ...(raw.role === 'seed' ? { role: 'seed' as const } : {}) };
  }
  if (raw.kind === 'select') {
    const options: SelectControl['options'] = [];
    if (!Array.isArray(raw.options) || raw.options.length === 0 || raw.options.length > 256) problems.push(`${at}.options`);
    else {
      raw.options.forEach((o: unknown, i) => {
        const l = isRecord(o) ? label(o.label) : null;
        if (!isRecord(o) || typeof o.value !== 'string' || o.value === '' || o.value.length > 64 || options.some((x) => x.value === o.value) || !l) problems.push(`${at}.options[${i}]`);
        else options.push({ value: o.value, label: l });
      });
    }
    if (!options.some((o) => o.value === def)) problems.push(`${at}.default`);
    return problems.length > before ? null : { ...base, kind: 'select', options, default: def as string };
  }
  if (raw.kind === 'toggle') {
    if (typeof def !== 'boolean') problems.push(`${at}.default`);
    return problems.length > before ? null : { ...base, kind: 'toggle', default: def as boolean };
  }
  problems.push(`${at}.kind`);
  return null;
}

function imageManifest(raw: Record<string, unknown>): Parsed {
  const problems: string[] = [];
  if (raw.abi !== IMAGE_ABI) problems.push(`abi ${String(raw.abi)} (this Looma speaks ${IMAGE_ABI})`);
  const base = common(raw, problems);
  const notice = label(raw.notice);
  if (!isRecord(raw.licence) || raw.licence.kind !== 'closed') problems.push('licence.kind');
  if (!httpsUrl(raw.homepage)) problems.push('homepage');
  if (!notice) problems.push('notice');
  if (!fileName(raw.logo)) problems.push('logo');
  if (!Array.isArray(raw.slots) || raw.slots.length === 0 || !raw.slots.every((s) => s === 'render.plugins')) problems.push('slots');
  if (raw.notices !== undefined && !fileName(raw.notices)) problems.push('notices');
  if (raw.base !== undefined && (!fileName(raw.base) || !raw.base.toLowerCase().endsWith('.png'))) problems.push('base');
  const groups: ImageManifest['groups'] = [];
  if (raw.groups !== undefined) {
    if (!Array.isArray(raw.groups)) problems.push('groups');
    else {
      raw.groups.forEach((g: unknown, i) => {
        const l = isRecord(g) ? label(g.label) : null;
        if (!isRecord(g) || typeof g.id !== 'string' || g.id === '' || g.id.length > 32 || groups.some((x) => x.id === g.id) || !l) problems.push(`groups[${i}]`);
        else groups.push({ id: g.id, label: l });
      });
    }
  }
  const controls: Control[] = [];
  const rawControls = raw.controls === undefined ? [] : raw.controls;
  if (!Array.isArray(rawControls) || rawControls.length > MAX_CONTROLS) problems.push('controls');
  else {
    const ids = raw.groups === undefined ? null : new Set(groups.map((g) => g.id));
    rawControls.forEach((c: unknown, i) => {
      const read = control(c, ids, problems, `controls[${i}]`);
      if (!read) return;
      if (controls.some((x) => x.key === read.key)) problems.push(`controls[${i}].key (twice)`);
      else if (read.kind === 'slider' && read.role === 'seed' && controls.some((x) => x.kind === 'slider' && x.role === 'seed')) problems.push(`controls[${i}].role (a second seed)`);
      else controls.push(read);
    });
  }
  if (problems.length > 0) return { ok: false, problems };
  // Groups the manifest does not list are shown under their id, in the order they first appear.
  for (const c of controls) if (!groups.some((g) => g.id === c.group)) groups.push({ id: c.group, label: { en: c.group, es: c.group } });
  return {
    ok: true,
    manifest: {
      ...base,
      licence: { kind: 'closed', ...base.licence },
      homepage: raw.homepage as string,
      notice: notice as Label,
      logo: raw.logo as string,
      slots: ['render.plugins'],
      ...(raw.notices !== undefined ? { notices: raw.notices as string } : {}),
      ...(raw.base !== undefined ? { base: raw.base as string } : {}),
      groups,
      controls,
    },
  };
}

/** A manifest from its JSON. `app` says whose it is; a Repackshot manifest has none. */
export function parseManifest(raw: unknown): Parsed {
  if (!isRecord(raw)) return { ok: false, problems: ['not an object'] };
  if (raw.app === 'looma') return garmentManifest(raw);
  if (raw.app !== undefined) return { ok: false, problems: [`app "${String(raw.app)}" is not looma`] };
  return imageManifest(raw);
}

/** The files a manifest says the package has. */
export function neededFiles(m: Manifest): string[] {
  const own = [m.entry, ...(m.wasm ? [m.wasm.file] : []), ...(m.licence.file ? [m.licence.file] : []), ...m.files];
  return m.app === 'looma' ? own : [...own, m.logo, ...(m.notices ? [m.notices] : []), ...(m.base ? [m.base] : [])];
}

/** A slider's value on its step from `min`, inside its range. */
function clampSlider(c: SliderControl, v: number): number {
  const x = Math.max(c.min, Math.min(c.max, v));
  const steps = Math.round((x - c.min) / c.step);
  const k = 10 ** Math.max(0, Math.min(8, Math.ceil(-Math.log10(c.step)) + 1));
  return Math.max(c.min, Math.min(c.max, Math.round((c.min + steps * c.step) * k) / k));
}

/** The values an image plugin is given: every control of its manifest, each valid, else its default. */
export function controlsFor(m: Pick<ImageManifest, 'controls'>, kept: Readonly<Record<string, unknown>> = {}): Record<string, ControlValue> {
  const out: Record<string, ControlValue> = {};
  for (const c of m.controls) {
    const raw = kept[c.key];
    if (c.kind === 'slider') out[c.key] = finite(raw) ? clampSlider(c, raw) : c.default;
    else if (c.kind === 'select') out[c.key] = c.options.some((o) => o.value === raw) ? (raw as string) : c.default;
    else out[c.key] = typeof raw === 'boolean' ? raw : c.default;
  }
  return out;
}

// ---- what an image plugin answers ---------------------------------------------------------------

export interface Presets {
  categories: { id: string; label: Label }[];
  presets: { id: string; name: Label; category: string }[];
}

const isLabelLike = (v: unknown): v is Label => isRecord(v) && typeof v.en === 'string' && typeof v.es === 'string';

/** The plugin's recipes as the host keeps them: well-formed entries, unique ids, a category for each. */
export function cleanPresets(raw: unknown): Presets {
  const r = isRecord(raw) ? raw : {};
  const categories: Presets['categories'] = [];
  for (const c of Array.isArray(r.categories) ? r.categories : []) {
    if (isRecord(c) && typeof c.id === 'string' && c.id !== '' && isLabelLike(c.label) && !categories.some((x) => x.id === c.id)) categories.push({ id: c.id, label: { en: c.label.en, es: c.label.es } });
  }
  const presets: Presets['presets'] = [];
  const seen = new Set<string>();
  for (const p of (Array.isArray(r.presets) ? r.presets : []).slice(0, 4096)) {
    if (!isRecord(p) || typeof p.id !== 'string' || p.id === '' || p.id.length > 128 || !isLabelLike(p.name) || typeof p.category !== 'string' || seen.has(p.id)) continue;
    const category = p.category;
    seen.add(p.id);
    if (!categories.some((c) => c.id === category)) categories.push({ id: category, label: { en: category, es: category } });
    presets.push({ id: p.id, name: { en: p.name.en, es: p.name.es }, category });
  }
  return { categories, presets };
}

export interface InfoItem {
  key: string;
  label: Label;
  value: number | string;
  unit?: string;
}

/** What a render says of itself: well-formed items only (finite numbers, short words). */
export function cleanInfo(raw: unknown): InfoItem[] {
  const items: InfoItem[] = [];
  for (const it of (isRecord(raw) && Array.isArray(raw.items) ? raw.items : []).slice(0, 16)) {
    if (!isRecord(it) || typeof it.key !== 'string' || !isLabelLike(it.label)) continue;
    const v = it.value;
    if (!finite(v) && !(typeof v === 'string' && v.length <= 64)) continue;
    items.push({ key: it.key, label: { en: it.label.en, es: it.label.es }, value: v, ...(typeof it.unit === 'string' && it.unit.length <= 12 ? { unit: it.unit } : {}) });
  }
  return items;
}
