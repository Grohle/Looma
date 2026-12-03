// Updates, as the page sees them: what it makes of a host's answers, what it asks for and when, and
// that it never installs anything by itself. The host's own side is tested in engine/crates/cc-app.
import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { allStrings } from '../src/strings';
import { androidUpdates, type AndroidUpdates, desktopUpdates, FAILURES, type Found, OUTCOMES, progress, readFound, readStatus, type Status, type UpdateHost, Updates } from '../src/updates';

const root = new URL('../../', import.meta.url).pathname;
const read = (path: string) => readFileSync(root + path, 'utf8');

const NEWER = { outcome: 'newer', version: '0.2.0', date: '2026-12-24', notes: 'Darts.', page: 'https://github.com/Grohle/Looma/releases', how: 'install', file: '' };

/** A host that answers from lists and writes down what it was asked. */
function fake(found: unknown, statuses: unknown[] = []): UpdateHost & { asked: string[] } {
  const asked: string[] = [];
  const next = (what: string) => {
    asked.push(what);
    const raw = statuses.length > 1 ? statuses.shift() : statuses[0];
    if (raw instanceof Error) return Promise.reject(raw);
    return Promise.resolve(readStatus(raw ?? { state: 'idle' }));
  };
  return {
    android: false,
    asked,
    status: () => next('status'),
    check: (quiet) => {
      asked.push(quiet ? 'quiet check' : 'check');
      return found instanceof Error ? Promise.reject(found) : Promise.resolve(readFound(found));
    },
    install: (version) => next(`install ${version}`),
    cancel: () => next('cancel'),
    setAuto: (auto) => next(`auto ${auto}`),
    restart: (grant) => next(`restart ${grant ?? ''}`),
  };
}

function watch(host: UpdateHost) {
  const updates = new Updates(host, 1);
  const news: string[] = [];
  updates.onNews = (what, version) => news.push(`${what} ${version}`);
  return { updates, news };
}

describe('answers of a host', () => {
  it('are read field by field', () => {
    expect(readFound(NEWER)).toEqual(NEWER);
    expect(readStatus({ state: 'downloading', version: '0.2.0', received: 5, total: 10, error: null, auto: false, restart: false })).toEqual({ state: 'downloading', version: '0.2.0', received: 5, total: 10, error: null, auto: false, restart: false });
  });

  it('that make no sense are an error, not an exception', () => {
    for (const raw of [null, 7, 'newer', [], {}, { outcome: 'great' }, { outcome: 'newer' }, { ...NEWER, version: '../../x' }]) expect(readFound(raw).outcome).toBe('error');
    for (const raw of [null, {}, { state: 'dancing' }, { state: 'failed', error: 'gremlins' }]) expect(readStatus(raw)).toMatchObject({ state: 'failed', error: 'unknown' });
    expect(readStatus({ state: 'downloading', received: -1, total: Number.NaN })).toMatchObject({ received: 0, total: 0 });
  });

  it('become a link only when they are a web page', () => {
    for (const page of ['javascript:alert(1)', 'http://github.com', 'file:///etc/passwd', '', 7]) expect(readFound({ ...NEWER, page }).page).toBe('');
  });

  it('tell how far a download is', () => {
    const at = (received: number, total: number, state = 'downloading') => progress(readStatus({ state, received, total }));
    expect(at(25, 100)).toBe(0.25);
    expect(at(200, 100)).toBe(1);
    expect(at(25, 0)).toBeNull();
    expect(at(25, 100, 'verifying')).toBeNull();
  });
});

describe('the check', () => {
  it('at start is quiet: no release, no connection and no change say nothing', async () => {
    for (const found of [{ outcome: 'none' }, { outcome: 'offline' }, { outcome: 'current' }, { outcome: 'skipped' }, { outcome: 'error' }, new Error('gone')]) {
      const host = fake(found);
      const { updates, news } = watch(host);
      await updates.start();
      expect(host.asked).toEqual(['status', 'quiet check']);
      expect(news).toEqual([]);
      expect(updates.found).toBeNull();
      expect(updates.checking).toBe(false);
    }
  });

  it('at start announces a newer version once and installs nothing', async () => {
    const host = fake(NEWER);
    const { updates, news } = watch(host);
    await updates.start();
    expect(news).toEqual(['found 0.2.0']);
    expect(updates.found?.version).toBe('0.2.0');
    expect(host.asked.some((a) => a.startsWith('install'))).toBe(false);
  });

  it('asked for shows whatever it finds, a repository without public releases included', async () => {
    for (const outcome of OUTCOMES.filter((o) => o !== 'newer')) {
      const { updates, news } = watch(fake({ outcome }));
      await updates.check();
      expect(updates.found?.outcome).toBe(outcome);
      expect(news).toEqual([]);
    }
    const { updates } = watch(fake(new Error('gone')));
    await updates.check();
    expect(updates.found?.outcome).toBe('error');
    expect(updates.checking).toBe(false);
  });
});

describe('an install', () => {
  const going = (state: string, received = 0) => ({ state, version: '0.2.0', received, total: 100 });

  it('is followed to the end and then waits for the person', async () => {
    const host = fake(NEWER, [{ state: 'idle' }, going('downloading'), going('downloading', 50), going('verifying', 100), going('installing', 100), { ...going('ready', 100), restart: true }]);
    const { updates, news } = watch(host);
    const seen: string[] = [];
    updates.onChange = () => seen.push(updates.status.state);
    await updates.check();
    await updates.install();
    expect(host.asked).toEqual(['status', 'check', 'install 0.2.0', 'status', 'status', 'status', 'status']);
    expect([...new Set(seen)]).toEqual(['idle', 'downloading', 'verifying', 'installing', 'ready']);
    expect(news).toEqual(['ready 0.2.0']);
    // Restarting is asked for, never done on the way.
    expect(host.asked.some((a) => a.startsWith('restart'))).toBe(false);
    expect(await updates.restart('abc')).toBe(true);
    expect(host.asked.at(-1)).toBe('restart abc');
  });

  it('starts only for a newer version that this copy can install', async () => {
    for (const found of [{ outcome: 'current' }, { outcome: 'none' }, { ...NEWER, how: 'packaged', file: 'looma_0.2.0_amd64.deb' }, { ...NEWER, how: 'incomplete' }, { ...NEWER, how: 'other' }]) {
      const host = fake(found);
      const { updates } = watch(host);
      await updates.install();
      await updates.check();
      await updates.install();
      expect(host.asked).toEqual(['status', 'check']);
    }
  });

  it('that fails says why and can be tried again', async () => {
    const host = fake(NEWER, [{ state: 'idle' }, going('downloading'), { ...going('failed'), error: 'checksum' }, going('downloading'), going('ready')]);
    const { updates, news } = watch(host);
    await updates.check();
    await updates.install();
    expect(updates.status).toMatchObject({ state: 'failed', error: 'checksum' });
    expect(news).toEqual([]);
    await updates.install();
    expect(updates.status.state).toBe('ready');
  });

  it('whose host goes silent is called lost, after a while and not at once', async () => {
    const silent = new Error('connection refused');
    const brief = fake(NEWER, [{ state: 'idle' }, going('downloading'), silent, silent, silent, going('ready')]);
    const first = watch(brief).updates;
    await first.check();
    await first.install();
    expect(first.status.state).toBe('ready');
    const { updates } = watch(fake(NEWER, [{ state: 'idle' }, going('downloading'), silent]));
    await updates.check();
    await updates.install();
    expect(updates.status).toMatchObject({ state: 'failed', error: 'lost' });
  });

  it('under way when the page is loaded is picked up, and no check gets in its way', async () => {
    const host = fake(NEWER, [going('downloading'), going('downloading', 60), going('ready')]);
    const { updates, news } = watch(host);
    await updates.check();
    expect(host.asked).toEqual(['status', 'status', 'status']);
    expect(updates.status.state).toBe('ready');
    expect(news).toEqual(['ready 0.2.0']);
  });

  it('that cannot restart by itself is left to the person', async () => {
    const { updates } = watch(fake(NEWER, [new Error('409')]));
    expect(await updates.restart()).toBe(false);
    expect(updates.status.restart).toBe(false);
  });
});

describe('the two hosts', () => {
  it('the desktop shell is asked as docs/HOST.md says, and is never told an address', async () => {
    const sent: unknown[] = [];
    const host = desktopUpdates({
      json: (method: string, path: string, body?: unknown) => {
        sent.push([method, path, body]);
        return Promise.resolve(path.endsWith('check') ? NEWER : { state: 'idle' });
      },
    });
    expect((await host.check(true)).version).toBe('0.2.0');
    await host.status();
    await host.install('0.2.0');
    await host.cancel();
    await host.setAuto(false);
    await host.restart('abc');
    await host.restart();
    expect(sent).toEqual([
      ['POST', '/api/update/check', { quiet: true }],
      ['GET', '/api/update', undefined],
      ['POST', '/api/update/install', { version: '0.2.0' }],
      ['POST', '/api/update/cancel', {}],
      ['POST', '/api/update/settings', { auto: false }],
      ['POST', '/api/update/restart', { grant: 'abc' }],
      ['POST', '/api/update/restart', {}],
    ]);
    const contract = read('docs/HOST.md');
    for (const [, path] of sent as [string, string][]) expect(contract).toContain(`${path}\``);
  });

  it('the Android app is asked for a check and waited for', async () => {
    let left = 3;
    const asked: string[] = [];
    const bridge: AndroidUpdates = {
      status: () => '{"state":"idle"}',
      check: (quiet) => void asked.push(`check ${quiet}`),
      checked: () => (left-- > 0 ? '' : JSON.stringify(NEWER)),
      install: (version) => `{"state":"downloading","version":"${version}"}`,
      cancel: () => '{"state":"idle"}',
      setAuto: (auto) => `{"state":"idle","auto":${auto}}`,
    };
    const host = androidUpdates(bridge, 1);
    const found: Found = await host.check(false);
    expect([found.version, asked]).toEqual(['0.2.0', ['check false']]);
    const status: Status = await host.install('0.2.0');
    expect(status.state).toBe('downloading');
    expect((await host.setAuto(false)).auto).toBe(false);
    await expect(host.restart()).rejects.toThrow();
    // An app that never answers does not leave the dialog checking for ever.
    expect((await androidUpdates({ ...bridge, checked: () => '' }, 1, 5).check(false)).outcome).toBe('offline');
  });

  it('say nothing this page has no words for', () => {
    const words = allStrings();
    for (const outcome of OUTCOMES) if (outcome !== 'newer') expect(words[`update.${outcome}`], outcome).toBeDefined();
    for (const failure of FAILURES) expect(words[`update.fail.${failure}`], failure).toBeDefined();
    const java = read('packaging/android/app/src/main/java/app/looma/Updater.java');
    const codes = [...java.matchAll(/new Failure\("([a-z-]+)"/g)].map((m) => m[1]!).filter((c) => c !== 'stopped');
    const shell = readdirSync(`${root}engine/crates/cc-app/src/update`).map((f) => read(`engine/crates/cc-app/src/update/${f}`)).join('\n');
    codes.push(...[...shell.matchAll(/Failure\(\s*"([a-z-]+)"/g)].map((m) => m[1]!).filter((c) => c !== 'stopped'));
    expect(codes.length).toBeGreaterThan(15);
    for (const code of codes) expect(FAILURES as readonly string[], code).toContain(code);
  });
});

describe('the repository of the releases', () => {
  it('is named in one place, and the page knows no address at all', () => {
    expect(read('packaging/update-feed.txt')).toBe('Grohle/Looma\n');
    const sources = (dir: string): string[] => readdirSync(dir, { withFileTypes: true, recursive: true }).filter((e) => e.isFile()).map((e) => readFileSync(`${e.parentPath}/${e.name}`, 'utf8'));
    for (const text of sources(`${root}ui/src`)) expect(text).not.toMatch(/api\.github\.com|Grohle\/Looma/);
    for (const text of sources(`${root}packaging/android/app/src/main/java`)) expect(text).not.toContain('Grohle/Looma');
  });
});
