// The physical properties of a fabric past its weight: each value on its own, or a category at once with
// one slider that moves all its values together ("grouped"), keeping the differences between them.

import type { App } from '../app';
import { field, slider, toggle } from '../controls';
import { h } from '../dom';
import type { FabricData } from '../engine';
import { t } from '../strings';

/** Whether the inspector edits the categories at once; kept while the panel is drawn again. */
let grouped = false;

type Item = { key: string; label: string; value: number; hint: string };

export function physicalFields(app: App, f: FabricData): HTMLElement[] {
  const set = (key: string) => (value: number, gesture: string) => app.run('fabric.update', { fabric: f.id, [key]: value, gesture }, true);
  const bendBias = f.bendBias ?? (f.bendWeft + f.bendWarp) / 2;
  const buckleWeft = f.buckleWeft ?? 50;
  const buckleWarp = f.buckleWarp ?? 50;
  const categories: { name: string; items: Item[] }[] = [
    {
      name: t('physical.stretch'),
      items: [
        { key: 'stretch_weft', label: t('fabric.stretchWeft'), value: f.stretchWeft, hint: t('fabric.stretchHint') },
        { key: 'stretch_warp', label: t('fabric.stretchWarp'), value: f.stretchWarp, hint: t('fabric.stretchHint') },
        { key: 'shear', label: t('fabric.shear'), value: f.shear, hint: t('fabric.shearHint') },
      ],
    },
    {
      name: t('physical.bending'),
      items: [
        { key: 'bend_weft', label: t('fabric.bendWeft'), value: f.bendWeft, hint: t('fabric.bendHint') },
        { key: 'bend_warp', label: t('fabric.bendWarp'), value: f.bendWarp, hint: t('fabric.bendHint') },
        { key: 'bend_bias', label: t('fabric.bendBias'), value: bendBias, hint: t('fabric.bendBiasHint') },
      ],
    },
    {
      name: t('physical.buckling'),
      items: [
        { key: 'buckle_ratio', label: t('physical.buckleRatio'), value: f.buckleRatio ?? 0, hint: t('physical.buckleRatioHint') },
        { key: 'buckle_ratio_bias', label: t('physical.buckleRatioBias'), value: f.buckleRatioBias ?? f.buckleRatio ?? 0, hint: t('physical.buckleRatioHint') },
        { key: 'buckle_weft', label: t('physical.buckleWeft'), value: buckleWeft, hint: t('physical.buckleHint') },
        { key: 'buckle_warp', label: t('physical.buckleWarp'), value: buckleWarp, hint: t('physical.buckleHint') },
        { key: 'buckle_bias', label: t('physical.buckleBias'), value: f.buckleBias ?? (buckleWeft + buckleWarp) / 2, hint: t('physical.buckleHint') },
      ],
    },
    { name: t('fabric.damping'), items: [{ key: 'damping', label: t('fabric.damping'), value: f.damping ?? 0, hint: t('fabric.dampingHint') }] },
  ];
  const one = (x: Item) => field(x.label, slider(app, x.value, { min: 0, max: 100 }, set(x.key)), x.hint);
  /** One slider for a category: its mean, and every value moves by as much as the mean does. */
  const all = (c: { name: string; items: Item[] }) => {
    const mean = c.items.reduce((s, x) => s + x.value, 0) / c.items.length;
    return field(
      c.name,
      slider(app, mean, { min: 0, max: 100 }, (v, gesture) => {
        const args: Record<string, unknown> = { fabric: f.id, gesture };
        for (const x of c.items) args[x.key] = Math.max(0, Math.min(100, x.value + v - mean));
        app.run('fabric.update', args, true);
      }),
      c.items.map((x) => x.label).join(' · '),
    );
  };
  return [
    field(t('physical.grouped'), toggle(grouped, (v) => {
      grouped = v;
      app.setUi({});
    }, t('physical.grouped')), t('physical.groupedHint')),
    ...(grouped ? categories.map(all) : [h('h4', { class: 'physical-sub' }, t('physical.detail')), ...categories.flatMap((c) => c.items.map(one))]),
  ];
}
