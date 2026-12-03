// The Plugins window: what is installed, installing from a file (with what the plugin may do shown
// first), switching on and off, removing. And the plugins' actions as items of the palette.

import type { App } from '../app';
import { button, toggle } from '../controls';
import { h, setChildren } from '../dom';
import { type CommandSpec, Engine, type Label } from '../engine';
import { type Candidate, type InstalledPlugin, PluginManager } from '../plugins/manager';
import type { GarmentManifest, Manifest, PluginAction } from '../plugins/manifest';
import { packageExtensions, PluginError } from '../plugins/package';
import { isRpk } from '../plugins/rpk';
import { spawnSandboxed } from '../plugins/sandbox';
import { openStore } from '../plugins/store';
import { t } from '../strings';
import type { View3d } from '../view3d';
import { type Item, modal, openForm } from './palette';
import { openPicture } from './plugin-picture';

/** What went wrong, in the person's language, with the plugin's or the reader's own words after it. */
export function faultText(error: unknown): string {
  if (!(error instanceof PluginError)) return error instanceof Error ? error.message : String(error);
  return error.fault === 'STOPPED' ? t('plugins.fault.STOPPED') : `${t(`plugins.fault.${error.fault}`)} (${error.message})`;
}

/** What a plugin may do, one sentence each. */
export function mayDo(m: Manifest): string[] {
  if (m.app !== 'looma') return [t('plugins.may.picture')];
  return m.permissions.length > 0 ? m.permissions.map((p) => t(`plugins.may.${p}`)) : [t('plugins.may.nothing')];
}

function facts(app: App, m: Manifest): HTMLElement {
  return h(
    'div',
    { class: 'plugin-facts' },
    h('div', { class: 'plugin-name' }, app.label(m.name), h('span', { class: 'plugin-kind' }, t(m.app === 'looma' ? 'plugins.kind.garment' : 'plugins.kind.image'))),
    h('div', { class: 'plugin-line' }, t('plugins.by', { publisher: m.publisher, version: m.version })),
    h('div', { class: 'plugin-line' }, `${t('plugins.licence')}: ${app.label(m.licence.label)}`),
    h('p', { class: 'plugin-text' }, app.label(m.summary)),
  );
}

const permissions = (m: Manifest) => h('div', { class: 'plugin-may' }, h('div', { class: 'plugin-line' }, t('plugins.mayTitle')), h('ul', null, mayDo(m).map((line) => h('li', null, line))));

export interface PluginsUi {
  open: () => void;
  /** The palette's entries: one per action of each garment plugin that is on, one per image plugin. */
  items: () => Item[];
}

export function pluginsUi(app: App, view3d: () => View3d | null): PluginsUi {
  const manager = new PluginManager({
    store: openStore(),
    spawn: spawnSandboxed,
    copy: () => Engine.load(new URL('./engine/looma.wasm', document.baseURI).href),
  });
  void manager.refresh().catch((error: unknown) => console.error(error));

  const runAction = (m: GarmentManifest, action: PluginAction) => {
    const from = (text: Label): Label => ({ en: `${text.en} (${m.name.en}, ${m.publisher})`, es: `${text.es} (${m.name.es}, ${m.publisher})` });
    const spec: CommandSpec = { id: `${m.id}/${action.id}`, title: action.title, about: from(action.about), effect: 'edit', params: action.params, catalog: [] };
    // Closing the form, by any of its ways, stops the run.
    const stop = new AbortController();
    openForm(
      app,
      spec,
      async (args) => {
        try {
          const { edits, message } = await manager.run(m.id, action.id, args, { engine: app.engine, lang: app.ui.lang, gesture: app.gesture(), signal: stop.signal });
          if (edits > 0) app.refresh();
          app.say(message ? `${app.label(m.name)}: ${app.label(message)}` : t('plugins.ran', { name: app.label(action.title) }));
        } catch (error) {
          // A run that got as far as the garment and was taken back still moved its revision.
          app.refresh();
          throw new Error(faultText(error));
        }
      },
      () => stop.abort(),
    );
  };

  const picture = (p: InstalledPlugin) => {
    const view = view3d();
    if (view && p.manifest && p.manifest.app !== 'looma') openPicture(app, view, manager, p.manifest, faultText);
  };

  const items = (): Item[] =>
    manager.installed.flatMap((p) => {
      const m = p.manifest;
      if (!m || !p.enabled) return [];
      if (m.app === 'looma') return m.actions.map((a) => ({ title: app.label(a.title), about: app.label(a.about), group: app.label(m.name), run: () => runAction(m, a) }));
      return view3d() ? [{ title: t('plugins.pictureWith', { name: app.label(m.name) }), about: app.label(m.summary), group: t('plugins.title'), run: () => picture(p) }] : [];
    });

  const open = () => {
    const list = h('div', { class: 'plugin-list' });
    const step = h('div', { class: 'plugin-step' });
    const problem = h('p', { class: 'warn plugin-problem', hidden: true, role: 'alert' });
    const show = (error: unknown) => {
      problem.hidden = error === null;
      problem.textContent = error === null ? '' : faultText(error);
    };
    const attempt = (work: () => Promise<void>) => {
      show(null);
      work().catch(show);
    };

    const card = (p: InstalledPlugin): HTMLElement => {
      const m = p.manifest;
      const name = m ? app.label(m.name) : p.id;
      const licence = m?.licence.file;
      return h(
        'div',
        { class: 'plugin-card', 'data-plugin': p.id },
        h(
          'div',
          { class: 'plugin-head' },
          m ? facts(app, m) : h('div', { class: 'plugin-facts' }, h('div', { class: 'plugin-name' }, p.id), p.problem ? h('p', { class: 'warn' }, t(`plugins.fault.${p.problem}`)) : null),
          m ? toggle(p.enabled, (on) => attempt(() => manager.setEnabled(p.id, on)), t('plugins.enabled', { name })) : null,
        ),
        m ? permissions(m) : null,
        licence ? h('details', { class: 'plugin-licence' }, h('summary', null, t('plugins.licenceText')), h('pre', { class: 'form-output' }, manager.text(p.id, licence) ?? '')) : null,
        h(
          'div',
          { class: 'row' },
          m && m.app !== 'looma' && view3d()
            ? button(
                t('plugins.picture'),
                () => {
                  close();
                  picture(p);
                },
                { icon: 'camera', disabled: !p.enabled },
              )
            : null,
          button(
            t('plugins.remove'),
            () => {
              if (window.confirm(t('plugins.removeAsk', { name }))) attempt(() => manager.remove(p.id));
            },
            { icon: 'trash' },
          ),
        ),
      );
    };

    const render = () => {
      setChildren(
        list,
        manager.installed.length === 0 ? h('p', { class: 'plugin-text' }, t('plugins.none')) : manager.installed.map(card),
        manager.persistent ? null : h('p', { class: 'plugin-text' }, t('plugins.session')),
      );
    };

    /** The consent: everything the package says of itself, before anything is kept or run. */
    const consent = (c: Candidate) => {
      const old = c.replaces?.manifest;
      const cancel = button(t('common.cancel'), () => setChildren(step));
      setChildren(
        step,
        h(
          'div',
          { class: 'plugin-card plugin-consent' },
          facts(app, c.manifest),
          permissions(c.manifest),
          old ? h('p', { class: 'plugin-text' }, t('plugins.replaces', { version: old.version, publisher: old.publisher })) : null,
          c.sha256 ? h('p', { class: 'plugin-text' }, `${t('plugins.sha')}: `, h('code', { class: 'plugin-sha' }, c.sha256)) : null,
          h('p', { class: 'warn' }, t('plugins.warning')),
          h(
            'div',
            { class: 'row row-end' },
            h('span', { class: 'spacer' }),
            cancel,
            button(
              t('plugins.install'),
              () =>
                attempt(async () => {
                  await manager.install(c);
                  setChildren(step);
                  app.say(t('plugins.installed', { name: app.label(c.manifest.name), version: c.manifest.version }));
                }),
              { primary: true },
            ),
          ),
        ),
      );
      step.scrollIntoView({ block: 'nearest' });
      // Not the Install button: a stray Enter must not say yes.
      cancel.focus();
    };

    const askKey = (bytes: Uint8Array, name: string) => {
      const input = h('input', { class: 'text-input', type: 'text', 'aria-label': t('plugins.keyTitle') });
      setChildren(
        step,
        h(
          'form',
          {
            class: 'plugin-card',
            onsubmit: (e: Event) => {
              e.preventDefault();
              attempt(async () => consent(await manager.inspect(bytes, input.value)));
            },
          },
          h('div', { class: 'plugin-name' }, `${t('plugins.keyTitle')}: ${name}`),
          h('p', { class: 'plugin-text' }, t('plugins.keyAbout')),
          input,
          h('div', { class: 'row row-end' }, h('span', { class: 'spacer' }), button(t('common.cancel'), () => setChildren(step)), h('button', { class: 'btn btn-primary', type: 'submit' }, t('plugins.keyOpen'))),
        ),
      );
      input.focus();
    };

    const install = () =>
      attempt(async () => {
        setChildren(step);
        const file = await app.host.openBinary(packageExtensions(app.host.kind));
        if (!file) return;
        if (isRpk(file.bytes)) askKey(file.bytes, file.name);
        else consent(await manager.inspect(file.bytes, null));
      });

    const unsubscribe = manager.subscribe(render);
    const close = () => {
      unsubscribe();
      box.remove();
    };
    const box = modal(
      'catalog plugins',
      t('plugins.title'),
      close,
      h('h2', { class: 'window-title' }, t('plugins.title')),
      h('p', { class: 'muted' }, t('plugins.about')),
      h('div', { class: 'plugin-scroll' }, problem, step, list),
      h('div', { class: 'row plugin-foot' }, button(t('plugins.installFile'), install, { icon: 'plus' }), h('span', { class: 'spacer' }), button(t('plugins.close'), close)),
    );
    document.body.appendChild(box);
    render();
    (box.querySelector('.plugin-foot button') as HTMLElement | null)?.focus();
  };

  return { open, items };
}
