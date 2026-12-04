// The entries of the main menu for what goes round the garment (panels/files.ts, blocks.ts, scripts.ts).

import type { App } from '../app';
import type { IconName } from '../dom';
import { t } from '../strings';
import { openPatternFile, openSceneProps, savePatternFile, saveSceneProps } from './archive';
import { openBlocks, openLibrary } from './blocks';
import { openPlotter, openSnapshot, openTurntable } from './capture';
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
    { label: t('pattern.open'), icon: 'open', run: () => void openPatternFile(app) },
    { label: t('pattern.save'), icon: 'save', run: () => savePatternFile(app) },
    { label: t('scene.open'), icon: 'open', run: () => void openSceneProps(app) },
    { label: t('scene.save'), icon: 'save', run: () => saveSceneProps(app) },
    { label: t('scene.show'), icon: 'eye', run: () => app.run('scene-props.show') },
    { label: t('blocks.open.menu'), icon: 'pieces', run: () => openBlocks(app) },
    { label: t('library.open.menu'), icon: 'catalog', run: () => openLibrary(app) },
    { label: t('capture.snapshot'), icon: 'picture', run: () => openSnapshot(app) },
    { label: t('capture.plotter'), icon: 'way1', run: () => openPlotter(app) },
    { label: t('capture.turntable'), icon: 'play', run: () => openTurntable(app) },
    { label: t('scripts.open.menu'), icon: 'menu', run: () => openScripts(app) },
    { label: t('desk.open'), icon: 'sliders', run: () => openSettings(app) },
  ];
}
