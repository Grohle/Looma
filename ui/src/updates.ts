// Updating Looma from inside it: the page's side (docs/HOST.md, "Updates"). Adapted from Repackshot
// (src/core/updates.ts, src/ui/updates.ts and src/io/android-update.ts, same owner and licence).
//
// The page asks and shows; the host does everything else. Where the releases are, what may be
// downloaded, whether a check is due and what is newer are decided by the desktop shell and by the
// Android app, so the page needs no network of its own. A plain browser has no updates: it shows
// whatever its server has.

import type { Host } from './host';

export const OUTCOMES = ['skipped', 'none', 'current', 'newer', 'offline', 'rate-limited', 'no-curl', 'error'] as const;
export type Outcome = (typeof OUTCOMES)[number];

/** What a check found. */
export interface Found {
  outcome: Outcome;
  version: string;
  /** `2026-12-24`, or nothing. */
  date: string;
  /** The release notes, as plain text. */
  notes: string;
  /** The page with all releases, or nothing. */
  page: string;
  how: 'install' | 'packaged' | 'incomplete' | 'other';
  /** The package to install by hand, when `how` is `packaged`. */
  file: string;
}

export const STATES = ['idle', 'downloading', 'verifying', 'installing', 'ready', 'failed'] as const;
export const FAILURES = [
  'no-curl',
  'offline',
  'download',
  'disk-full',
  'sums',
  'checksum',
  'package',
  'older',
  'signature',
  'install',
  'android',
  'not-writable',
  'busy',
  'packaged',
  'other',
  'no-update',
  'lost',
  'unknown',
] as const;

/** Where an install is. */
export interface Status {
  state: (typeof STATES)[number];
  version: string;
  received: number;
  total: number;
  error: (typeof FAILURES)[number] | null;
  /** Whether the host looks for a new version at start. */
  auto: boolean;
  /** Whether the host can restart into the new version. */
  restart: boolean;
}

const record = (raw: unknown): Record<string, unknown> => (typeof raw === 'object' && raw !== null ? (raw as Record<string, unknown>) : {});
const text = (raw: unknown, most: number): string => (typeof raw === 'string' ? raw.slice(0, most) : '');
const amount = (raw: unknown): number => (typeof raw === 'number' && Number.isFinite(raw) && raw > 0 ? raw : 0);
const oneOf = <T extends string>(list: readonly T[], raw: unknown, otherwise: T): T => list.find((x) => x === raw) ?? otherwise;

/** A check's answer. Whatever cannot be understood is the outcome `error`, never an exception. */
export function readFound(raw: unknown): Found {
  const o = record(raw);
  const version = text(o.version, 40);
  let outcome = oneOf(OUTCOMES, o.outcome, 'error');
  if (outcome === 'newer' && !/^\d+\.\d+\.\d+$/.test(version)) outcome = 'error';
  const page = text(o.page, 500);
  return {
    outcome,
    version,
    date: /^\d{4}-\d{2}-\d{2}$/.test(text(o.date, 10)) ? text(o.date, 10) : '',
    notes: text(o.notes, 20_000),
    // It becomes a link: nothing but a web page will do.
    page: page.startsWith('https://') ? page : '',
    how: oneOf(['install', 'packaged', 'incomplete', 'other'], o.how, 'other'),
    file: text(o.file, 100),
  };
}

export function readStatus(raw: unknown): Status {
  const o = record(raw);
  const state = oneOf(STATES, o.state, 'failed');
  return {
    state,
    version: text(o.version, 40),
    received: amount(o.received),
    total: amount(o.total),
    error: state === 'failed' ? oneOf(FAILURES, o.error, 'unknown') : null,
    auto: o.auto !== false,
    restart: o.restart === true,
  };
}

export const isBusy = (s: Status): boolean => s.state === 'downloading' || s.state === 'verifying' || s.state === 'installing';

/** How far a download is, from 0 to 1; null when its size is not known. */
export function progress(s: Status): number | null {
  if (s.state !== 'downloading') return null;
  return s.total > 0 ? Math.min(1, s.received / s.total) : null;
}

/** What a host can do about updates. */
export interface UpdateHost {
  /** Android replaces the app itself and closes it; there is no "ready" there. */
  android: boolean;
  status(): Promise<Status>;
  check(quiet: boolean): Promise<Found>;
  install(version: string): Promise<Status>;
  cancel(): Promise<Status>;
  setAuto(auto: boolean): Promise<Status>;
  /** Ends this run and starts the new version with the file of that grant open. */
  restart(grant?: string): Promise<Status>;
}

/** `window.LoomaAndroidUpdates` (UpdateBridge.java). Each call answers at once, with a JSON text. */
export interface AndroidUpdates {
  status(): string;
  /** Starts a check; `checked()` has its answer once there is one, and is empty until then. */
  check(quiet: boolean): void;
  checked(): string;
  install(version: string): string;
  cancel(): string;
  setAuto(auto: boolean): string;
}

declare global {
  interface Window {
    LoomaAndroidUpdates?: AndroidUpdates;
  }
}

const pause = (ms: number): Promise<void> => new Promise((done) => setTimeout(done, ms));

export function desktopUpdates(host: Pick<Host, 'json'>): UpdateHost {
  const post = async (what: string, body: unknown = {}) => host.json('POST', `/api/update/${what}`, body);
  return {
    android: false,
    status: async () => readStatus(await host.json('GET', '/api/update')),
    check: async (quiet) => readFound(await post('check', { quiet })),
    install: async (version) => readStatus(await post('install', { version })),
    cancel: async () => readStatus(await post('cancel')),
    setAuto: async (auto) => readStatus(await post('settings', { auto })),
    restart: async (grant) => readStatus(await post('restart', grant ? { grant } : {})),
  };
}

export function androidUpdates(bridge: AndroidUpdates, every = 250, patience = 60_000): UpdateHost {
  return {
    android: true,
    status: async () => readStatus(JSON.parse(bridge.status())),
    check: async (quiet) => {
      bridge.check(quiet);
      for (let waited = 0; waited < patience; waited += every) {
        const answer = bridge.checked();
        if (answer) return readFound(JSON.parse(answer));
        await pause(every);
      }
      return readFound({ outcome: 'offline' });
    },
    install: async (version) => readStatus(JSON.parse(bridge.install(version))),
    cancel: async () => readStatus(JSON.parse(bridge.cancel())),
    setAuto: async (auto) => readStatus(JSON.parse(bridge.setAuto(auto))),
    restart: () => Promise.reject(new Error('Android restarts the app by itself')),
  };
}

/** The updates of the host this page runs in; null in a plain browser. */
export function updatesOf(host: Host): UpdateHost | null {
  if (host.kind === 'desktop') return desktopUpdates(host);
  if (host.kind === 'android' && window.LoomaAndroidUpdates) return androidUpdates(window.LoomaAndroidUpdates);
  return null;
}

/** Answers in a row a host may fail to give before an install counts as lost. */
const LOST_AFTER = 10;

/** The state behind the menu entry and the dialog. It shows nothing itself. */
export class Updates {
  found: Found | null = null;
  status: Status = readStatus({ state: 'idle' });
  checking = false;
  restarting = false;
  /** Told after every change. */
  onChange: () => void = () => undefined;
  /** Told when there is something to say outside the dialog. */
  onNews: (what: 'found' | 'ready', version: string) => void = () => undefined;
  open: () => void = () => undefined;
  menuLabel: () => string = () => '';
  private following = false;

  constructor(
    readonly host: UpdateHost,
    private readonly every = 400,
  ) {}

  /** At start: picks up an install under way (the page was reloaded) and does the quiet check. */
  async start(): Promise<void> {
    await this.ask(() => this.host.status());
    if (isBusy(this.status)) void this.follow();
    await this.check(true);
  }

  /** An install is under way or done: there is nothing to check until the next start. */
  private isTaken(): boolean {
    return isBusy(this.status) || this.status.state === 'ready';
  }

  /** A quiet check that finds nothing new, or fails, leaves no trace. */
  async check(quiet = false): Promise<void> {
    if (this.checking || this.isTaken()) return;
    if (!quiet) {
      this.checking = true;
      this.onChange();
      // What the host is doing may not be known here yet: the page was just loaded, or reloaded.
      await this.ask(() => this.host.status());
      if (this.isTaken()) {
        this.checking = false;
        this.onChange();
        return this.follow();
      }
    }
    let found: Found;
    try {
      found = await this.host.check(quiet);
    } catch {
      found = readFound({ outcome: 'error' });
    }
    if (quiet) {
      if (found.outcome === 'newer' && !this.checking) {
        this.found = found;
        this.onNews('found', found.version);
      }
    } else {
      this.checking = false;
      this.found = found;
    }
    this.onChange();
  }

  /** The one way an install starts: the person pressed Install. */
  async install(): Promise<void> {
    if (this.found?.outcome !== 'newer' || this.found.how !== 'install' || isBusy(this.status)) return;
    const version = this.found.version;
    await this.ask(() => this.host.install(version));
    await this.follow();
  }

  async cancel(): Promise<void> {
    await this.ask(() => this.host.cancel());
  }

  async setAuto(auto: boolean): Promise<void> {
    await this.ask(() => this.host.setAuto(auto));
  }

  /** True when the host is restarting and the window should close. */
  async restart(grant?: string): Promise<boolean> {
    try {
      this.status = await this.host.restart(grant);
      this.restarting = true;
    } catch {
      this.status = { ...this.status, restart: false };
    }
    this.onChange();
    return this.restarting;
  }

  private async ask(question: () => Promise<Status>): Promise<boolean> {
    try {
      this.status = await question();
      this.onChange();
      return true;
    } catch {
      return false;
    }
  }

  /** Asks for the status until the install has ended. One follower at a time. */
  private async follow(): Promise<void> {
    if (this.following) return;
    this.following = true;
    const began = isBusy(this.status);
    let silent = 0;
    while (isBusy(this.status)) {
      await pause(this.every);
      silent = (await this.ask(() => this.host.status())) ? 0 : silent + 1;
      if (silent >= LOST_AFTER) {
        this.status = { ...this.status, state: 'failed', error: 'lost' };
        this.onChange();
      }
    }
    this.following = false;
    // Said when an install ends, not when one that ended before is found.
    if (began && this.status.state === 'ready') this.onNews('ready', this.status.version);
  }
}
