// The entries of the main menu for what goes round the garment (panels/files.ts, blocks.ts, scripts.ts).

import type { App } from '../app';
import type { IconName } from '../dom';
import { t } from '../strings';
import { openBlocks, openLibrary } from './blocks';
import { addGarment, openHistory, openSettings, openSheet, saveSelected } from './files';
import { openScripts } from './scripts';

export interface AroundItem {
  label: string;
  icon?: IconName;
  run: () => void;
}

export function aroundMenu(app: App): AroundItem[] {
  return [
    { label: t('sheet.title'), icon: 'info', run: () => openSheet(app) },
    { label: t('history.title'), icon: 'undo', run: () => openHistory(app) },
    { label: t('parts.addMenu'), run: () => void addGarment(app) },
    { label: t('parts.save'), run: () => void saveSelected(app, false) },
    { label: t('parts.saveTrims'), run: () => void saveSelected(app, true) },
    { label: t('blocks.open.menu'), icon: 'pieces', run: () => openBlocks(app) },
    { label: t('library.open.menu'), icon: 'catalog', run: () => openLibrary(app) },
    { label: t('scripts.open.menu'), icon: 'menu', run: () => openScripts(app) },
    { label: t('desk.open'), icon: 'sliders', run: () => openSettings(app) },
  ];
}
