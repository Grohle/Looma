// The formats of other programs in the main menu: what the garment is written in for them. The commands
// are the engine's (formats/, mesh3d.rs); a set of files is saved as one ZIP (app.saveResult).

import type { App } from '../app';
import type { IconName } from '../dom';
import { t } from '../strings';

export interface FormatItem {
  label: string;
  icon?: IconName;
  run: () => void;
}

export function exportMenu(app: App): FormatItem[] {
  return [
    { label: t('formats.objSet'), run: () => void app.saveResult('export.obj-set') },
    { label: t('formats.gltf'), run: () => void app.saveResult('export.model', { format: 'gltf' }) },
    { label: t('formats.fbx'), run: () => void app.saveResult('export.fbx') },
    { label: t('formats.fbxText'), run: () => void app.saveResult('export.fbx', { text: true }) },
    { label: t('formats.usd'), run: () => void app.saveResult('export.usd') },
    { label: t('formats.pc2'), run: () => void app.saveResult('export.animation', { format: 'pc2' }) },
    { label: t('formats.mdd'), run: () => void app.saveResult('export.animation', { format: 'mdd' }) },
    { label: t('formats.sequence'), run: () => void app.saveResult('export.animation', { format: 'obj-sequence' }) },
  ];
}
