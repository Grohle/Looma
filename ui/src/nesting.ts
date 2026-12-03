// Nesting as the window needs it: which fabric is looked at, which laid pieces are picked, and the
// work that goes on improving until there is nothing more to gain or it is stopped.

import type { App } from './app';
import { type MarkerReport, markerReport } from './production';
import { t } from './strings';

/** Rounds without any gain after which it has had enough. */
const PATIENCE = 24;

export type Way = 'all' | 'pending' | 'improve';
/** What the panel beside the fabric is about. */
export const NEST_TABS = ['pieces', 'bolts', 'remnants'] as const;
export type NestTab = (typeof NEST_TABS)[number];
/** What a drag on the fabric does. */
export type Hand = 'move' | 'tape' | 'limit' | 'erase' | 'fold';

const ORTHO_KEY = 'looma.nest.ortho';

export class Nesting {
  fabric = 0;
  chosen: number[] = [];
  running = false;
  tab: NestTab = 'pieces';
  hand: Hand = 'move';
  /** The remnants ticked to be kept, and the one being worked on. */
  ticked = new Set<number>();
  remnant = 0;
  /** The fold line picked on the fabric. */
  fold = 0;
  /** Lines are drawn straight along or across the fabric; Shift does the other. */
  ortho = (() => {
    try {
      return localStorage.getItem(ORTHO_KEY) !== '0';
    } catch {
      return true;
    }
  })();
  margin = 10;
  least = 200;
  private round = 0;

  constructor(private app: App) {}

  /** The report, with the fabric and the picked pieces that are still there. */
  report(): MarkerReport {
    const report = markerReport(this.app);
    const fabrics = this.app.state.garment.fabrics;
    if (!fabrics.some((f) => f.id === this.fabric)) this.fabric = report.fabrics.find((f) => f.wanted > 0)?.fabric ?? fabrics[0]?.id ?? 0;
    this.chosen = this.chosen.filter((id) => report.pieces.some((p) => p.id === id && p.fabric === this.fabric));
    return report;
  }

  show(fabric: number): void {
    this.fabric = fabric;
    this.chosen = [];
    this.app.select(null);
  }

  /** Picks laid pieces; the pattern of the last is the one selected everywhere. */
  pick(ids: number[]): void {
    this.chosen = ids;
    if (ids.length > 0) this.fold = 0;
    const last = markerReport(this.app).pieces.find((p) => p.id === ids.at(-1));
    this.app.select(last ? { kind: 'pattern', id: last.pattern } : null);
  }

  /** Looks again for what is left over; all of it is ticked. */
  findRemnants(): void {
    const found = this.app.run<{ remnants: number[] }>('remnant.find', { fabric: this.fabric, margin: this.margin, least: this.least });
    this.ticked = new Set(found?.remnants ?? []);
    this.remnant = 0;
    this.app.setUi({});
  }

  /** The parts a remnant became: ticked if it was. */
  parts(of: number, made: { remnants: number[] } | null): void {
    if (made && this.ticked.has(of)) made.remnants.forEach((id) => this.ticked.add(id));
    this.app.setUi({});
  }

  setOrtho(on: boolean): void {
    this.ortho = on;
    try {
      localStorage.setItem(ORTHO_KEY, on ? '1' : '0');
    } catch {
      // Remembered for this visit only.
    }
    this.app.setUi({});
  }

  /** Picks a fold line; nothing else stays picked. */
  pickFold(id: number): void {
    this.fold = id;
    this.chosen = [];
    this.app.select(null);
    this.app.setUi({});
  }

  use(hand: Hand): void {
    this.hand = this.hand === hand ? 'move' : hand;
    this.app.setUi({});
  }

  each(run: (piece: number, gesture: string) => void): void {
    const gesture = this.app.gesture();
    for (const id of [...this.chosen]) run(id, gesture);
  }

  turn(): void {
    this.each((piece, gesture) => this.app.run('marker.place', { piece, next_way: true, gesture }));
  }

  remove(): void {
    if (this.chosen.length > 0) this.app.run('marker.remove', { pieces: this.chosen });
  }

  lock(): void {
    const pieces = markerReport(this.app).pieces.filter((p) => this.chosen.includes(p.id));
    if (pieces.length > 0) this.app.run('marker.lock', { pieces: this.chosen, locked: !pieces.every((p) => p.locked) });
  }

  stop(): void {
    if (!this.running) return;
    this.running = false;
    this.app.setUi({});
  }

  /** Lays the pieces at once and goes on improving, all of it one step to undo. */
  start(way: Way = 'all'): void {
    if (this.running) return this.stop();
    this.report();
    this.chosen = [];
    const gesture = this.app.gesture();
    if (way !== 'improve') {
      const made = this.app.run<{ leftOut: number }>('marker.nest', { fabric: this.fabric, mode: way, gesture });
      if (!made) return;
      if (made.leftOut > 0) this.app.say(t('marker.leftOut', { count: made.leftOut }), true);
      // Only what was pending: the rest stays where a person put it.
      if (way === 'pending') return;
    }
    this.running = true;
    this.app.setUi({});
    const length = () => markerReport(this.app).fabrics.find((f) => f.fabric === this.fabric)?.length ?? 0;
    let [best, idle] = [length(), 0];
    const fabric = this.fabric;
    const step = () => {
      if (!this.running || this.fabric !== fabric || this.app.ui.layout !== 'nest') return this.stop();
      this.round += 1;
      const went = this.app.run('marker.nest', { fabric, mode: 'improve', round: this.round, gesture }, true);
      const now = length();
      idle = now < best - 0.1 ? 0 : idle + 1;
      best = Math.min(best, now);
      if (!went || idle >= PATIENCE) return this.stop();
      window.setTimeout(step, 16);
    };
    window.setTimeout(step, 16);
  }
}
