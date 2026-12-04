// Pictures, fabrics and graphics as the interface handles them: bringing files in, what is in hand, and
// what is selected.

import { addGraphicWindow } from './panels/addgraphic';
import type { App } from './app';
import type { ArtworkData, FabricData, GraphicData, GraphicStyleData, MaterialJson, PictureData, Slot } from './engine';
import { toBase64 } from './host';
import { t } from './strings';

export type ArtSelection = { kind: 'graphic'; id: number } | { kind: 'graphicStyle'; id: number } | { kind: 'print'; id: number };

/** What the tools of textures and graphics are doing, and how the list of fabrics is shown. */
export interface ArtUi {
  /** Graphics picked besides the selected one. */
  also: number[];
  /** The picture or the style that a click puts down, with a size if one was given. */
  adding: { image?: number; style?: number; width?: number } | null;
  /** Copied graphics, waiting for a click to be put down. */
  paste: { ids: number[]; mirror: boolean } | null;
  /** Dragging the sides of a graphic crops it. */
  crop: boolean;
  /** Within its group a graphic is moved alone. */
  alone: boolean;
  /** Dragging on the table measures from the graphic: which distances are shown. */
  measures: 'outline' | 'centre' | null;
  side: 'front' | 'back' | 'edge';
  search: string;
  sort: 'list' | 'name' | 'weight' | 'used';
  closed: number[];
  /** A fabric that was copied, to be pasted on another or as a new one. */
  copied: string | null;
}

export const freshArtUi = (): ArtUi => ({ also: [], adding: null, paste: null, crop: false, alone: false, measures: null, side: 'front', search: '', sort: 'list', closed: [], copied: null });

export const artwork = (app: App): ArtworkData => app.state.garment.artwork;
export const images = (app: App): PictureData[] => artwork(app).images ?? [];
export const graphicOf = (app: App, id: number): GraphicData | undefined => artwork(app).graphics?.find((g) => g.id === id);
export const styleOf = (app: App, id: number): GraphicStyleData | undefined => artwork(app).styles?.find((s) => s.id === id);
export const sizeOf = (m: MaterialJson | undefined): [number, number] => m?.size ?? [100, 100];

export function setArt(app: App, patch: Partial<ArtUi>): void {
  app.setUi({ art: { ...app.ui.art, ...patch } });
}

export function artGone(g: ArtworkData, s: ArtSelection): boolean {
  if (s.kind === 'graphic') return !g.graphics?.some((x) => x.id === s.id);
  if (s.kind === 'graphicStyle') return !g.styles?.some((x) => x.id === s.id);
  return !g.prints?.some((x) => x.id === s.id);
}

/** The graphics picked: the selected one and the others. */
export function chosenGraphics(app: App): number[] {
  const s = app.ui.selection;
  return s?.kind === 'graphic' ? [s.id, ...app.ui.art.also.filter((id) => id !== s.id && graphicOf(app, id))] : [];
}

export interface PictureFile {
  name: string;
  bytes: Uint8Array;
}

const isPicture = (name: string) => /\.(png|jpe?g)$/i.test(name);

/** Lets the person choose picture files, several at once where the host can. */
export function choosePictures(app: App, several = false): Promise<PictureFile[]> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.multiple = several;
    if (app.host.kind !== 'android') input.accept = '.png,.jpg,.jpeg';
    input.addEventListener('change', () => void readFiles(input.files).then(resolve));
    input.addEventListener('cancel', () => resolve([]));
    input.click();
  });
}

export async function readFiles(files: FileList | null | undefined): Promise<PictureFile[]> {
  return Promise.all([...(files ?? [])].map(async (f) => ({ name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) })));
}

interface Added {
  image: number;
  width: number;
  height: number;
  size: [number, number];
  slot: Slot | null;
}

/** Puts a picture in the project; tells the person why when the engine refuses it. */
export function addPicture(app: App, file: PictureFile, gesture?: string): Added | null {
  return app.run<Added>('image.add', { data: toBase64(file.bytes), name: file.name, ...(gesture ? { gesture } : {}) });
}

/** Adds files and puts each on a fabric as what its name says; one alone goes where `slot` says. */
export function dressFabric(app: App, fabric: number, files: PictureFile[], slot?: Slot): void {
  const gesture = app.gesture();
  const added = files.filter((f) => isPicture(f.name)).map((f) => addPicture(app, f, gesture)).filter((x) => x !== null);
  const side = app.ui.art.side;
  if (added.length === 1) app.run('fabric.set-map', { fabric, side, slot: slot ?? added[0]!.slot ?? 'color', image: added[0]!.image, gesture });
  else if (added.length > 1) app.run('fabric.set-maps', { fabric, side, images: added.map((x) => x.image), gesture });
}

/** A fabric's looks by side, as the panels edit them. */
export function sideLook(f: FabricData, side: 'front' | 'back' | 'edge'): { color: string; material: MaterialJson; weave: string; roughness: number } | null {
  if (side === 'front') return { color: f.color, material: f.material ?? {}, weave: f.weave, roughness: f.roughness };
  const own = f[side];
  return own ? { color: own.sameColor ? f.color : own.color, material: own.material ?? {}, weave: own.weave, roughness: own.roughness } : null;
}

const TEXT = new TextDecoder();

/** Brings a file that was dropped or chosen in as fabrics, or as pictures for one. */
export function bringIn(app: App, files: PictureFile[], fabric?: number, folder?: number): void {
  const pictures = files.filter((f) => isPicture(f.name));
  for (const f of files.filter((x) => /\.looma$/i.test(x.name))) {
    const made = app.run<{ fabrics: number[] }>('fabric.load', { text: TEXT.decode(f.bytes), ...(fabric ? { fabric } : {}), ...(folder ? { folder } : {}) });
    if (made?.fabrics[0]) app.setUi({ tab: 'fabrics', selection: { kind: 'fabric', id: made.fabrics[0] } });
  }
  for (const f of files.filter((x) => /\.gl(b|tf)$/i.test(x.name))) {
    const made = app.run<{ fabrics: number[] }>('fabric.import-gltf', { data: toBase64(f.bytes), ...(folder ? { folder } : {}) });
    if (made?.fabrics[0]) app.setUi({ tab: 'fabrics', selection: { kind: 'fabric', id: made.fabrics[0] } });
  }
  if (pictures.length === 0) return;
  let to = fabric;
  if (!to) {
    const name = pictures[0]!.name.replace(/\.[^.]*$/, '').replace(/_[a-z]+$/i, '');
    to = app.run<{ fabric: number }>('fabric.add', { name })?.fabric;
    if (to && folder) app.run('fabric.set-folder', { fabric: to, folder });
    if (to) app.setUi({ tab: 'fabrics', selection: { kind: 'fabric', id: to } });
  }
  if (to) dressFabric(app, to, pictures);
}

/** Copies the selected graphics; the next click puts them down. */
export function copyGraphics(app: App, mirror = false): boolean {
  const ids = chosenGraphics(app);
  if (ids.length === 0) return false;
  setArt(app, { paste: { ids, mirror }, adding: null });
  app.setUi({ tool: 'graphic' });
  app.say(t('art.pasteHint'));
  return true;
}

/** A click of the graphic tool on a piece, at a place of it. Returns whether it put something down. */
export function putGraphic(app: App, pattern: number, x: number, y: number, onTable = true): boolean {
  const { adding, paste } = app.ui.art;
  if (paste) {
    const made = app.run<{ graphics: number[] }>('graphic.duplicate', { graphics: paste.ids, pattern, x, y, mirror: paste.mirror });
    app.setUi({ selection: made ? { kind: 'graphic', id: made.graphics[0]! } : app.ui.selection, art: { ...app.ui.art, paste: null, also: made?.graphics.slice(1) ?? [] } });
    return true;
  }
  if (!adding) return false;
  // The window asks how large it is, and on the table how far from the outline, before it is made.
  addGraphicWindow(app, { pattern, x, y }, adding, onTable);
  return true;
}

/** Starts placing a graphic: the file first, then a click on a piece. */
export async function startGraphic(app: App): Promise<void> {
  const [file] = await choosePictures(app);
  const added = file && addPicture(app, file);
  if (!added) return;
  app.setUi({ tool: 'graphic', art: { ...app.ui.art, adding: { image: added.image }, paste: null } });
}
