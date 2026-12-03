// The dialog about updates: what there is, its notes, the one button that installs it, how far the
// download is, and what went wrong. All of its logic is in ../updates.ts.

import '../styles/updates.css';

import type { App } from '../app';
import { button, toggle } from '../controls';
import { h, icon, setChildren } from '../dom';
import { getLang, t } from '../strings';
import { isBusy, progress, Updates, updatesOf } from '../updates';
import { modal } from './palette';

/** A day as the person writes it. The date has no time, so it is read and written without a zone. */
function day(date: string): string {
  return new Intl.DateTimeFormat(getLang() === 'es' ? 'es-ES' : 'en-GB', { dateStyle: 'long', timeZone: 'UTC' }).format(new Date(`${date}T00:00:00Z`));
}

function megabytes(bytes: number): string {
  return new Intl.NumberFormat(getLang() === 'es' ? 'es-ES' : 'en-GB', { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(bytes / 1e6);
}

/** Connects the host's updates to the application. In a plain browser it does nothing. */
export function startUpdates(app: App): void {
  const host = updatesOf(app.host);
  if (!host) return;
  const updates = new Updates(host);
  app.updates = updates;

  const body = h('div', { class: 'update-body', 'aria-live': 'polite' });
  const actions = h('div', { class: 'row update-actions' });
  const auto = h('div', { class: 'update-auto' });
  let dialog: HTMLElement | null = null;
  let drawn = '';

  const close = () => {
    dialog?.remove();
    dialog = null;
  };

  const restart = async () => {
    // Nothing is thrown away to restart: what is not saved is saved first, or it does not restart.
    if (app.dirty) await app.save();
    if (app.dirty) return render();
    if (await updates.restart(app.file?.grant)) window.close();
  };

  /** What is said and what can be done, in the state things are in. */
  const content = (): { say: (Node | null)[]; buttons: (Node | null)[] } => {
    const { status, found } = updates;
    const p = (line: string, strong = false) => h('p', { class: strong ? 'sentence' : 'update-line' }, line);
    const closing = button(t(status.state === 'ready' ? 'update.later' : 'update.close'), close);
    const page = found?.page ? h('a', { class: 'btn', href: found.page, target: '_blank', rel: 'noopener noreferrer' }, t('update.page')) : null;

    if (updates.restarting) return { say: [p(t('update.restarting'))], buttons: [] };
    if (status.state === 'ready') {
      if (!status.restart) return { say: [p(t('update.readyByHand', { version: status.version }))], buttons: [closing] };
      const go = button(t(app.dirty ? 'update.saveRestart' : 'update.restart'), () => void restart(), { primary: true });
      return { say: [p(t('update.ready', { version: status.version }))], buttons: [closing, go] };
    }
    if (isBusy(status)) {
      const ratio = progress(status);
      const size = status.total > 0 ? t('update.amount', { received: megabytes(status.received), total: megabytes(status.total) }) : `${megabytes(status.received)} MB`;
      const line =
        status.state === 'downloading'
          ? t('update.downloading', { version: status.version, amount: size })
          : status.state === 'verifying'
            ? t('update.verifying')
            : t(host.android ? 'update.installingAndroid' : 'update.installing');
      const percent = ratio === null ? 100 : Math.round(ratio * 100);
      const bar = h(
        'div',
        { class: 'update-progress', role: 'progressbar', 'aria-label': line, 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': ratio === null ? undefined : String(percent) },
        h('div', { class: ratio === null ? 'update-bar waiting' : 'update-bar', style: `width:${percent}%` }),
      );
      // Files being moved on a computer take a moment and are not interrupted; Android's question can be taken back.
      const stop = status.state !== 'installing' || host.android ? button(t('common.cancel'), () => void updates.cancel()) : null;
      return { say: [p(line), bar], buttons: [stop, closing] };
    }
    if (status.state === 'failed' && status.error) {
      const retry = button(t('update.retry'), () => void updates.install(), { primary: true });
      const again = button(t('update.again'), () => void updates.cancel().then(() => updates.check()));
      const canRetry = found?.outcome === 'newer' && found.how === 'install' && status.error !== 'no-update';
      const line = h('p', { class: 'warn update-fault' }, icon('warning', 14), t(`update.fail.${status.error}`));
      return { say: [line, p(t('update.unchanged'))], buttons: [page, again, canRetry ? retry : null, closing] };
    }
    if (updates.checking || !found) return { say: [p(t(updates.checking ? 'update.checking' : 'update.skipped'))], buttons: [closing] };

    const again = button(t('update.again'), () => void updates.check());
    if (found.outcome !== 'newer') return { say: [p(t(`update.${found.outcome}`))], buttons: [again, closing] };
    const { version } = found;
    const install = found.how === 'install' ? button(t('update.install'), () => void updates.install(), { primary: true }) : null;
    return {
      say: [
        p(found.date ? t('update.newerDated', { version, date: day(found.date) }) : t('update.newer', { version }), true),
        found.how === 'install' ? null : p(t(`update.how.${found.how}`, { file: found.file })),
        // Android closes the app without asking the page.
        host.android && app.dirty ? h('p', { class: 'warn update-fault' }, icon('warning', 14), t('update.saveFirst')) : null,
        found.notes ? h('h3', { class: 'update-heading' }, t('update.notes')) : null,
        // Text, never markup: it comes from outside.
        found.notes ? h('div', { class: 'update-notes', tabindex: 0 }, found.notes) : null,
      ],
      buttons: [page, again, closing, install],
    };
  };

  const render = () => {
    if (!dialog) return;
    const { say, buttons } = content();
    setChildren(body, h('p', { class: 'muted' }, t('update.running', { version: app.state.version })), say);
    // The buttons stay the same nodes while only the progress moves, so that the one a person is
    // about to press, or has the focus on, is not taken from under them.
    const now = `${updates.status.state} ${updates.checking} ${updates.restarting} ${updates.found?.outcome} ${updates.found?.version} ${app.dirty}`;
    if (now !== drawn) {
      drawn = now;
      setChildren(actions, buttons);
      // The focus goes to the dialog, so that Escape works, and never to a button: an Enter meant
      // for something else must not install or restart.
      if (!dialog.contains(document.activeElement)) (dialog.firstElementChild as HTMLElement).focus();
    }
    const label = t('update.auto');
    setChildren(auto, h('label', { class: 'field update-auto-row' }, h('span', { class: 'field-label' }, label), toggle(updates.status.auto, (value) => void updates.setAuto(value), label)));
  };

  updates.onChange = render;
  updates.onNews = (what, version) => {
    // Once, in passing, and only when the dialog is not there to say it. The menu keeps it.
    if (!dialog) app.say(t(what === 'ready' ? 'update.toastReady' : 'update.toastFound', { version }));
  };
  updates.menuLabel = () => {
    if (updates.status.state === 'ready') return t('update.openReady', { version: updates.status.version });
    return updates.found?.outcome === 'newer' ? t('update.openFound', { version: updates.found.version }) : t('update.open');
  };
  updates.open = () => {
    if (dialog) return;
    drawn = '';
    dialog = modal('update-window', t('update.title'), close, h('h2', { class: 'window-title' }, t('update.title')), body, auto, actions);
    document.body.appendChild(dialog);
    const box = dialog.firstElementChild as HTMLElement;
    box.tabIndex = -1;
    box.focus();
    render();
    if (updates.found?.outcome !== 'newer') void updates.check();
  };
  // After the window is drawn: nothing the person waits for depends on it.
  window.setTimeout(() => void updates.start(), 3000);
}
