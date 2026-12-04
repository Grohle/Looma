// The formats of other programs in the main menu: what the garment is written in for them. The commands
// are the engine's (formats/, mesh3d.rs); a set of files is saved as one ZIP (app.saveResult).

import type { App } from '../app';
import type { IconName } from '../dom';
import { t } from '../strings';
import { picked } from './files';

export interface FormatItem {
  label: string;
  icon?: IconName;
  run: () => void;
}

export function exportMenu(app: App): FormatItem[] {
  return [
    { label: t('formats.objSet'), run: () => void app.saveResult('export.obj-set') },
    {
      label: t('formats.objSelected'),
      run: () => {
        const patterns = picked(app);
        if (patterns.length === 0) app.say(t('parts.pick'), true);
        else void app.saveResult('export.obj-set', { patterns });
      },
    },
    { label: t('formats.gltf'), run: () => void app.saveResult('export.model', { format: 'gltf' }) },
    { label: t('formats.fbx'), run: () => void app.saveResult('export.fbx') },
    { label: t('formats.fbxText'), run: () => void app.saveResult('export.fbx', { text: true }) },
    { label: t('formats.usd'), run: () => void app.saveResult('export.usd') },
    { label: t('formats.pc2'), run: () => void app.saveResult('export.animation', { format: 'pc2' }) },
    { label: t('formats.mdd'), run: () => void app.saveResult('export.animation', { format: 'mdd' }) },
    { label: t('formats.sequence'), run: () => void app.saveResult('export.animation', { format: 'obj-sequence' }) },
  ];
}

/**
 * A web page to look at pictures in a browser, beside them in their ZIP: one after another, or, for a turn
 * all round, one at a time with a slider that turns the garment. It needs nothing but the pictures.
 */
export function webPage(title: string, pictures: string[], turn: boolean): Uint8Array<ArrayBuffer> {
  const esc = (text: string) => text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
  const list = pictures.map((p) => `"${esc(p)}"`).join(',');
  const body = turn
    ? `<img id="shot" src="${esc(pictures[0] ?? '')}" alt=""><input id="turn" type="range" min="0" max="${Math.max(pictures.length - 1, 0)}" value="0" aria-label="Turn">
<script>const shots=[${list}];const img=document.getElementById('shot');document.getElementById('turn').addEventListener('input',(e)=>{img.src=shots[e.target.value];});</script>`
    : pictures.map((p) => `<figure><img src="${esc(p)}" alt=""><figcaption>${esc(p)}</figcaption></figure>`).join('\n');
  const page = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>${esc(title)}</title>
<style>body{margin:0;padding:16px;background:#f4f4f4;color:#161616;font-family:system-ui,sans-serif;text-align:center}img{max-width:100%;height:auto}figure{display:inline-block;margin:8px}input{display:block;width:min(600px,100%);margin:16px auto}</style>
</head><body><h1>${esc(title)}</h1>
${body}
</body></html>
`;
  return new TextEncoder().encode(page);
}
