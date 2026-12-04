// The timeline, under the views: recording the garment as it is simulated, playing it, the keys of the
// camera, the lights, the forces and what holds the cloth, marks, and films of it all.

import type { App } from '../app';
import { button, iconButton, numberField, select, textField } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName, toBase64 } from '../host';
import type { KeyData, LayerData, RowData, TargetData, TimelineData, Way } from '../stage';
import { t } from '../strings';
import type { View3d } from '../view3d';
import { menu } from './chrome';
import { saveText } from './seeing';

const SPEEDS = [0.25, 0.5, 1, 2, 4, 8];
const WAYS: Way[] = ['linear', 'cubic', 'constant'];
const ROW = 22;
const RULER = 34;

/** The frames a person sees, and what is picked. */
export interface TimelineUi {
  root: HTMLElement;
  toggle: () => void;
  stop: () => void;
}

export function timelinePanel(app: App, view: () => View3d | null, record: (on: boolean) => boolean): TimelineUi {
  let playing = false;
  let repeat = false;
  let speed = 1;
  let real = true;
  let auto = false;
  let film: 'avi' | 'apng' | 'gif' = 'avi';
  let seen: [number, number] = [0, 160];
  /** Clips chosen, the one open to edit its keys, one being dragged, and whether one waits to be pasted. */
  const clipsChosen = new Set<number>();
  let editing: number | null = null;
  let clipPull: { id: number; start: number; end: number } | null = null;
  let clipCopied = false;
  let loadAsClip = true;
  /** The tracks as marks of keys, or the graph of their values. */
  let mode: 'keys' | 'graph' = 'keys';
  /** The frames seen are those of the whole timeline when it is first opened. */
  let fitted = false;
  let filming: { stop: boolean } | null = null;
  const open = new Set<string>(['camera']);
  const keys = new Set<string>();
  const marks = new Set<number>();
  const rows = new Set<string>();
  let copied: string[] = [];
  let targets: TargetData[] = [];
  let readout = '';

  const line = (): TimelineData => app.state.garment.stage.timeline;
  const frame = () => app.state.film.frame ?? 0;
  const nameOf = (r: { of: string; id?: number | null }) => (r.id ? `${r.of}:${r.id}` : r.of);
  const args = (r: { of: string; id?: number | null }) => ({ of: r.of, ...(r.id ? { id: r.id } : {}) });
  const keyName = (r: RowData, l: LayerData, k: KeyData) => `${nameOf(r)}/${l.property}@${k[0]}`;
  const title = (r: { of: string; id?: number | null }) => {
    const found = targets.find((x) => x.of === r.of && (x.id ?? undefined) === (r.id ?? undefined));
    return found?.name || `${t(`target.${r.of as 'camera'}`)}${r.id ? ` ${r.id}` : ''}`;
  };
  const list = (set: Iterable<string>) => [...set].join(', ');

  const seek = (f: number) => {
    if (app.ui.draping || app.state.film.recording) return false;
    return app.run('timeline.seek', { frame: Math.max(0, Math.min(line().length, f)) }) !== null;
  };

  // ---- playing --------------------------------------------------------------------------------------
  const play = (on: boolean) => {
    playing = on;
    if (!on) return render();
    const l = line();
    let at = frame() >= l.end || frame() < l.start ? l.start : frame();
    let before = performance.now();
    const tick = (now: number) => {
      if (!playing) return;
      const t0 = line();
      at += real ? ((now - before) / 1000) * t0.fps * speed : Math.max(1, speed);
      before = now;
      if (at > t0.end) {
        if (repeat) at = t0.start;
        else {
          seek(t0.end);
          return play(false);
        }
      }
      if (!seek(real ? at : Math.round(at))) return play(false);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    render();
  };
  const stop = () => {
    playing = false;
    if (filming) filming.stop = true;
  };

  /** Plays it from its start while the fitting room's canvas is kept, picture by picture. */
  const capture = async () => {
    const v = view();
    if (!v || filming) return;
    const l = line();
    const was = app.state.film.frame;
    filming = { stop: false };
    const mine = filming;
    playing = false;
    render();
    const [w, hh] = [v.canvas.width & ~1, v.canvas.height & ~1];
    const still = document.createElement('canvas');
    [still.width, still.height] = [w, hh];
    const ctx = still.getContext('2d', { willReadFrequently: true });
    try {
      app.engine.videoBegin(film, w, hh, l.fps);
      for (let f = l.start; f <= l.end && !mine.stop; f++) {
        if (!seek(f)) break;
        v.draw();
        ctx?.drawImage(v.canvas, 0, 0);
        const data = ctx?.getImageData(0, 0, w, hh).data;
        if (data) app.engine.videoPush(data);
        readout = t('timeline.filming', { frame: f, last: l.end });
        await new Promise((r) => setTimeout(r));
      }
      const bytes = app.engine.videoEnd();
      const target = await app.host.save(safeFileName(app.state.garment.name, film === 'apng' ? 'png' : film), bytes);
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    } finally {
      filming = null;
      readout = '';
      if (was === null) app.run('timeline.leave');
      else seek(was);
    }
  };

  // ---- the ruler and the tracks ----------------------------------------------------------------------
  const NS = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(NS, 'svg');
  svg.classList.add('track');
  svg.setAttribute('tabindex', '0');
  const width = () => Math.max(svg.clientWidth, 100);
  // A little room at each end, so that the marks of the first and the last frame are whole.
  const EDGE = 10;
  const x = (f: number) => EDGE + ((f - seen[0]) / (seen[1] - seen[0])) * (width() - 2 * EDGE);
  const at = (px: number) => seen[0] + ((px - EDGE) / (width() - 2 * EDGE)) * (seen[1] - seen[0]);
  const el = (name: string, a: Record<string, string | number>, parent: Element = svg): SVGElement => {
    const e = document.createElementNS(NS, name);
    for (const [k, v] of Object.entries(a)) e.setAttribute(k, String(v));
    parent.appendChild(e);
    return e;
  };
  /** What is drawn in each row: an object, or one of its layers. */
  const shown = (): { row: RowData; layer: LayerData | null }[] => line().rows.flatMap((row) => [{ row, layer: null }, ...(open.has(nameOf(row)) ? row.layers.filter((layer) => keyedNow(row, layer)).map((layer) => ({ row, layer })) : [])]);
  /** A layer whose property cannot be keyed now (a dome's distance while it is not finite) waits hidden. */
  const keyedNow = (row: RowData, layer: LayerData) => {
    const found = targets.find((x) => x.of === row.of && (x.id ?? undefined) === row.id);
    return !found || found.properties.some((p) => p.property === layer.property);
  };

  const follow = (e: PointerEvent, move: (px: number, py: number, ev: PointerEvent) => void, end: (cancelled: boolean) => void) => {
    e.preventDefault();
    e.stopPropagation();
    svg.focus();
    const go = (ev: PointerEvent) => {
      const r = svg.getBoundingClientRect();
      move(ev.clientX - r.left, ev.clientY - r.top, ev);
    };
    const finish = (cancelled: boolean) => {
      window.removeEventListener('pointermove', go);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('keydown', esc, true);
      window.removeEventListener('contextmenu', right, true);
      end(cancelled);
    };
    const up = () => finish(false);
    const esc = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape') return;
      ev.stopPropagation();
      finish(true);
    };
    const right = (ev: Event) => {
      ev.preventDefault();
      finish(true);
    };
    window.addEventListener('pointermove', go);
    window.addEventListener('pointerup', up);
    window.addEventListener('keydown', esc, true);
    window.addEventListener('contextmenu', right, true);
  };
  /** The frame of the key clicked last, where a range picked with Shift starts. */
  let base: number | null = null;
  let shift = 0;
  let squeeze: { pivot: number; factor: number } | null = null;
  const placed = (name: string, f: number) => (keys.has(name) ? (squeeze ? squeeze.pivot + (f - squeeze.pivot) * squeeze.factor : f + shift) : f);

  const dragKeys = (e: PointerEvent) => {
    const r = svg.getBoundingClientRect();
    const from = at(e.clientX - r.left);
    const first = Math.min(...[...keys].map((k) => Number(k.split('@')[1])));
    follow(
      e,
      (px) => {
        shift = Math.max(-first, Math.round(at(px) - from));
        // An open clip's keys move only within it.
        const open = editingClip();
        if (open) {
          const frames = [...keys].map((k) => Number(k.split('@')[1]));
          shift = Math.max(open.start - Math.min(...frames), Math.min(open.end - 1 - Math.max(...frames), shift));
        }
        readout = t('timeline.offset', { by: `${shift < 0 ? '' : '+'}${shift}`, seconds: (Math.abs(shift) / line().fps).toFixed(2), frame: first + shift });
        draw();
      },
      (cancelled) => {
        const by = shift;
        shift = 0;
        readout = '';
        if (!cancelled && by !== 0) {
          const before = list(keys);
          const moved = [...keys].map((k) => `${k.split('@')[0]}@${Number(k.split('@')[1]) + by}`);
          if (app.run('timeline.move-keys', { keys: before, by })) {
            keys.clear();
            moved.forEach((k) => keys.add(k));
          }
        }
        render();
      },
    );
  };
  const dragGrip = (e: PointerEvent, lo: number, hi: number, right: boolean) =>
    follow(
      e,
      (px, _, ev) => {
        const pivot = ev.altKey ? (lo + hi) / 2 : right ? lo : hi;
        const held = right ? hi : lo;
        const factor = Math.max(0.02, (Math.round(at(px)) - pivot) / (held - pivot));
        squeeze = { pivot, factor };
        readout = t('timeline.scale', { factor: factor.toFixed(2), before: Math.round(hi - lo), after: Math.round((hi - lo) * factor) });
        draw();
      },
      (cancelled) => {
        const s = squeeze;
        squeeze = null;
        readout = '';
        if (!cancelled && s && s.factor !== 1 && app.run('timeline.scale-keys', { keys: list(keys), ...s })) keys.clear();
        render();
      },
    );

  const draw = () => {
    svg.replaceChildren();
    if (mode === 'graph') return drawGraph();
    const l = line();
    const all = shown();
    svg.setAttribute('height', String(RULER + Math.max(all.length, 3) * ROW));
    const high = RULER + Math.max(all.length, 3) * ROW;
    el('rect', { class: 'track-range', x: x(l.start), y: 0, width: Math.max(0, x(l.end) - x(l.start)), height: high });
    const step = [1, 2, 5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10_000].find((s) => (s / (seen[1] - seen[0])) * width() > 46) ?? 25_000;
    for (let f = Math.ceil(seen[0] / step) * step; f <= seen[1]; f += step) {
      el('path', { class: 'track-tick', d: `M${x(f)} ${RULER - 8}V${high}` });
      // A number is written only where it fits before the edge.
      if (x(f) + 3 + 7 * String(f).length <= width()) el('text', { class: 'track-number', x: x(f) + 3, y: RULER - 10 }).textContent = String(f);
    }
    if (app.state.film.frames > 0) el('rect', { class: 'track-film', x: x(0), y: RULER - 4, width: Math.max(0, x((app.state.film.frames * l.fps) / app.state.film.fps) - x(0)), height: 4 });
    all.forEach(({ row, layer }, i) => {
      const y = RULER + i * ROW;
      el('path', { class: 'track-row', d: `M0 ${y + ROW}H${width()}` });
      const own = (layer ? [layer] : row.layers).flatMap((q) => q.keys.map((k) => ({ name: keyName(row, q, k), k })));
      const dead = !row.on || (layer !== null && !layer.on);
      if (!layer && own.length > 1) {
        const f = own.map((o) => placed(o.name, o.k[0]));
        const [lo, hi] = [Math.min(...f), Math.max(...f)];
        const bar = el('rect', { class: 'track-bar', x: x(lo), y: y + 5, width: Math.max(1, x(hi) - x(lo)), height: ROW - 10 });
        const pick = () => {
          keys.clear();
          own.forEach((o) => keys.add(o.name));
        };
        bar.addEventListener('pointerdown', (e) => {
          pick();
          dragKeys(e as PointerEvent);
        });
        for (const right of [false, true]) el('rect', { class: 'track-grip', x: x(right ? hi : lo) - 4, y: y + 3, width: 8, height: ROW - 6 }).addEventListener('pointerdown', (e) => {
          pick();
          dragGrip(e as PointerEvent, lo, hi, right);
        });
      }
      // One mark for the keys of an object on the same frame: picking it picks them all.
      const groups = new Map<number, string[]>();
      for (const o of own) groups.set(o.k[0], [...(groups.get(o.k[0]) ?? []), o.name]);
      // Clips over the keys of the object: a block, moved, stretched and cut as one.
      if (!layer) for (const c of row.clips ?? []) drawClip(row, c, y);
      for (const [f, names] of groups) {
        const px = x(placed(names[0]!, f));
        const on = names.every((n) => keys.has(n));
        // Inside a clip that is not open, a key is the clip's: it is taken with it.
        const closed = (row.clips ?? []).some((c) => c.id !== editing && f >= c.start - 0.001 && f < c.end - 0.001);
        const key = el('path', { class: `track-key${on ? ' chosen' : ''}${dead ? ' off' : ''}${closed ? ' in-clip' : ''}`, d: `M${px} ${y + 4}l7 7l-7 7l-7 -7Z` });
        el('title', {}, key).textContent = `${f}`;
        key.addEventListener('pointerdown', (e) => {
          const ev = e as PointerEvent;
          if (ev.button !== 0) return ev.stopPropagation();
          if (ev.ctrlKey || ev.metaKey) names.forEach((n) => (on ? keys.delete(n) : keys.add(n)));
          else if (ev.shiftKey && base !== null) {
            // From the key clicked before to this one, in the rows that are open.
            const [lo, hi] = [Math.min(base, f), Math.max(base, f)];
            for (const s of shown()) for (const q of s.layer ? [s.layer] : []) for (const k of q.keys) if (k[0] >= lo - 0.001 && k[0] <= hi + 0.001) keys.add(keyName(s.row, q, k));
          } else if (ev.shiftKey) names.forEach((n) => keys.add(n));
          else if (!on) {
            keys.clear();
            names.forEach((n) => keys.add(n));
          }
          if (!ev.shiftKey) base = f;
          draw();
          if (names.some((n) => keys.has(n))) dragKeys(ev);
        });
        key.addEventListener('contextmenu', (e) => {
          e.preventDefault();
          e.stopPropagation();
          if (!on) {
            keys.clear();
            names.forEach((n) => keys.add(n));
            draw();
          }
          keyMenu(key as unknown as HTMLElement);
        });
      }
    });
    const picked = [...keys].map((k) => Number(k.split('@')[1]));
    const [lo, hi] = [Math.min(...picked), Math.max(...picked)];
    if (keys.size > 1 && hi > lo) for (const right of [false, true]) {
      const f = right ? hi : lo;
      const px = x(squeeze ? squeeze.pivot + (f - squeeze.pivot) * squeeze.factor : f + shift);
      el('path', { class: 'track-scale', d: `M${px} ${RULER}V${high}` }).addEventListener('pointerdown', (e) => dragGrip(e as PointerEvent, lo, hi, right));
    }
    for (const m of l.markers) {
      const g = el('g', { class: `track-mark${marks.has(m.id) ? ' chosen' : ''}` });
      const px = x(m.frame);
      el('path', { d: `M${px} ${RULER - 20}l6 -6v-8h-12v8Z` }, g);
      el('title', {}, g).textContent = `${m.name} (${m.frame})`;
      el('text', { class: 'track-number', x: px + 9, y: 11 }, g).textContent = m.name;
      g.addEventListener('pointerdown', (e) => {
        const ev = e as PointerEvent;
        ev.stopPropagation();
        if (ev.button !== 0) return;
        if (!ev.shiftKey && !ev.ctrlKey && !marks.has(m.id)) marks.clear();
        marks.add(m.id);
        let to = m.frame;
        const gesture = app.gesture();
        follow(ev, (p) => {
          const f = Math.max(0, Math.round(at(p)));
          if (f !== to && app.run('timeline.change-mark', { mark: m.id, frame: f, gesture }, true)) to = f;
        }, (cancelled) => {
          if (cancelled) app.run('timeline.change-mark', { mark: m.id, frame: m.frame, gesture });
          draw();
        });
      });
      g.addEventListener('dblclick', () => markForm(m.id, m.name, m.frame));
      g.addEventListener('contextmenu', (e) => {
        e.preventDefault();
        e.stopPropagation();
        marks.add(m.id);
        menu(g as unknown as HTMLElement, [
          { label: t('mark.edit'), run: () => markForm(m.id, m.name, m.frame) },
          { label: t('mark.copy'), run: () => app.run('timeline.copy-marks', { marks: [...marks], frame: frame() }) },
          { label: t('mark.delete'), run: () => { if (app.run('timeline.delete-marks', { marks: [...marks] })) marks.clear(); } },
        ]);
      });
    }
    const now = x(frame());
    el('path', { class: 'track-now', d: `M${now} 0V${high}` });
    note.textContent = readout;
  };
  svg.addEventListener('pointerdown', (e) => {
    if (mode === 'graph') return graphDown(e);
    if (e.button === 1) {
      const from = seen;
      const start = e.clientX;
      return follow(e, (_, __, ev) => {
        const by = ((start - ev.clientX) / width()) * (from[1] - from[0]);
        const back = Math.max(-from[0], by);
        seen = [from[0] + back, from[1] + back];
        draw();
      }, () => undefined);
    }
    if (e.button !== 0) return;
    const r = svg.getBoundingClientRect();
    const [x0, y0] = [e.clientX - r.left, e.clientY - r.top];
    if (y0 < RULER) {
      const go = (px: number) => seek(Math.round(at(px)));
      go(x0);
      return follow(e, go, () => undefined);
    }
    // A frame drawn from an empty place picks the keys in it.
    const before = new Set(keys);
    const box = el('rect', { class: 'track-box' });
    const add = e.shiftKey || e.ctrlKey;
    let used = false;
    follow(e, (px, py) => {
      used = true;
      const [a, b, c, d] = [Math.min(x0, px), Math.max(x0, px), Math.min(y0, py), Math.max(y0, py)];
      keys.clear();
      if (add) before.forEach((k) => keys.add(k));
      shown().forEach(({ row, layer }, i) => {
        const y = RULER + i * ROW + ROW / 2;
        if (!layer || y < c || y > d) return;
        for (const k of layer.keys) if (x(k[0]) >= a && x(k[0]) <= b) {
          const n = keyName(row, layer, k);
          if (e.ctrlKey && before.has(n)) keys.delete(n);
          else keys.add(n);
        }
      });
      draw();
      svg.appendChild(box);
      for (const [k, v] of Object.entries({ x: a, y: c, width: b - a, height: d - c })) box.setAttribute(k, String(v));
    }, (cancelled) => {
      if (cancelled) {
        keys.clear();
        before.forEach((k) => keys.add(k));
      } else if (!used && !add) {
        keys.clear();
        clipsChosen.clear();
      }
      render();
    });
  });
  svg.addEventListener('wheel', (e) => {
    if (mode === 'graph') return graphWheel(e);
    if (!e.ctrlKey) return;
    e.preventDefault();
    const c = at(e.clientX - svg.getBoundingClientRect().left);
    const k = Math.exp(e.deltaY * 0.002);
    const lo = Math.max(0, c + (seen[0] - c) * k);
    seen = [lo, Math.max(lo + 5, c + (seen[1] - c) * k)];
    draw();
  }, { passive: false });
  svg.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    if (mode === 'graph') return graphMenu(e, null);
    const r = svg.getBoundingClientRect();
    const f = Math.max(0, Math.round(at(e.clientX - r.left)));
    const where = h('span', { style: `position:fixed;left:${e.clientX}px;top:${e.clientY}px` });
    document.body.appendChild(where);
    const l = line();
    const all = [...l.rows.flatMap((q) => q.layers.flatMap((y) => y.keys.map((k) => k[0])))];
    menu(where, [
      { label: t('mark.add'), run: () => markForm(0, '', f) },
      { label: t('clip.paste'), disabled: !clipCopied, run: clipPaste },
      { label: t('clip.make'), disabled: keys.size === 0, run: makeClip },
      { label: t('mark.paste'), disabled: marks.size === 0, run: () => app.run('timeline.copy-marks', { marks: [...marks], frame: frame() }) },
      { label: t('timeline.paste'), disabled: copied.length === 0, run: paste },
      'line',
      { label: t('timeline.setStart'), disabled: frame() > l.end, run: () => app.run('timeline.settings', { start: Math.round(frame()) }) },
      { label: t('timeline.setEnd'), disabled: frame() < l.start, run: () => app.run('timeline.settings', { end: Math.round(frame()) }) },
      { label: t('timeline.fitKeys'), run: () => app.run('timeline.settings', { fit: true }) },
      { label: t('timeline.fitChosen'), disabled: chosenFrames().length === 0, run: () => { const f = chosenFrames(); app.run('timeline.settings', { start: Math.floor(Math.min(...f)), end: Math.ceil(Math.max(...f)) }); } },
      'line',
      { label: t('timeline.seeAll'), run: () => { seen = [0, l.length]; draw(); } },
      { label: t('timeline.seeRange'), run: () => { seen = [l.start, Math.max(l.start + 5, l.end)]; draw(); } },
      { label: t('timeline.seeKeys'), disabled: all.length === 0, run: () => { const lo = Math.min(...all); seen = [lo, Math.max(lo + 5, ...all)]; draw(); } },
    ]);
    where.remove();
  });
  svg.addEventListener('keydown', (e) => {
    const key = e.key.toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    if ((key === 'delete' || key === 'backspace') && keys.size > 0) removeKeys();
    else if (key === 'delete' && marks.size > 0) { if (app.run('timeline.delete-marks', { marks: [...marks] })) marks.clear(); }
    else if (ctrl && key === 'c' && keys.size > 0) copied = [...keys];
    else if (ctrl && key === 'v' && copied.length > 0) paste();
    else if (ctrl && key === 'a' && mode === 'graph') {
      // On the graph: the keys that are in sight.
      for (const c of curves) for (const k of c.keys) if (k.frame >= seen[0] && k.frame <= seen[1]) keys.add(curveKey(c, k.frame));
      draw();
    } else if (key === 'f' && !ctrl && mode === 'graph') fit();
    else if (ctrl && key === 'a') {
      for (const row of line().rows) for (const l of row.layers) for (const k of l.keys) keys.add(keyName(row, l, k));
      draw();
    } else if (key === 'escape') {
      keys.clear();
      marks.clear();
      draw();
    } else if (key === 'arrowleft' || key === 'arrowright') seek(Math.round(frame()) + (key === 'arrowleft' ? -1 : 1));
    else return;
    e.preventDefault();
    e.stopPropagation();
  });
  /** The frames of the keys of the rows chosen: a whole object, or some of its layers. */
  const chosenFrames = (): number[] =>
    line().rows.flatMap((r) => r.layers.filter((l) => rows.has(nameOf(r)) || rows.has(`${nameOf(r)}/${l.property}`)).flatMap((l) => l.keys.map((k) => k[0])));
  const removeKeys = () => { if (app.run('timeline.delete-keys', { keys: list(keys) })) keys.clear(); };
  const paste = () => {
    const gesture = app.gesture();
    if (app.run('timeline.move-keys', { keys: list(copied), to: Math.round(frame()), copy: true, gesture })) hold(Math.round(frame()), gesture);
  };
  const keyMenu = (anchor: HTMLElement) =>
    menu(anchor, [
      { label: t('timeline.copy'), kbd: 'Ctrl+C', run: () => { copied = [...keys]; } },
      { label: t('timeline.paste'), kbd: 'Ctrl+V', disabled: copied.length === 0, run: paste },
      { label: t('timeline.deleteKeys'), kbd: 'Del', run: removeKeys },
      { label: t('clip.make'), run: makeClip },
      'line',
      { heading: t('timeline.way') },
      ...WAYS.map((way) => ({ label: t(`way.${way}`), run: () => app.run('timeline.key-way', { keys: list(keys), way }) })),
    ]);

  // ---- clips -----------------------------------------------------------------------------------------------
  type ClipData = NonNullable<RowData['clips']>[number];
  const clipOf = (id: number) => line().rows.flatMap((r) => (r.clips ?? []).map((c) => ({ row: r, c }))).find((x) => x.c.id === id) ?? null;
  const editingClip = () => (editing === null ? null : (clipOf(editing)?.c ?? null));
  /** A key put while a clip is open becomes the clip's: it grows to hold it, in the same step. */
  const hold = (f: number, gesture: string) => {
    if (editing !== null) app.run('timeline.clip-update', { clip: editing, hold: f, gesture }, true);
  };
  /** A movement loaded as a clip is named after its file. */
  const asClip = (file: string) => (loadAsClip ? { clip: file.replace(/\.[^.]+$/, '') } : {});
  /** The keys chosen, of one object, wrapped in a clip. */
  const makeClip = () => {
    const picked = [...keys].map((k) => ({ place: k.split('/')[0]!, f: Number(k.split('@')[1]) }));
    const places = new Set(picked.map((p) => p.place));
    if (places.size !== 1) return app.say(t('clip.oneRow'), true);
    const [of, id] = [...places][0]!.split(':');
    const made = app.run<{ clip: number }>('timeline.clip', { of, ...(id ? { id: Number(id) } : {}), from: Math.min(...picked.map((p) => p.f)), to: Math.max(...picked.map((p) => p.f)) + 1 });
    if (made) {
      clipsChosen.clear();
      clipsChosen.add(made.clip);
      keys.clear();
      render();
    }
  };
  const drawClip = (row: RowData, c: ClipData, y: number) => {
    const pull = clipPull?.id === c.id ? clipPull : null;
    const [a, b] = [x(pull ? pull.start : c.start), x(pull ? pull.end : c.end)];
    const g = el('g', { class: `track-clip shade-${c.shade}${clipsChosen.has(c.id) ? ' chosen' : ''}${editing === c.id ? ' open' : ''}` });
    el('rect', { x: a, y: y + 2, width: Math.max(4, b - a), height: ROW - 4, rx: 3 }, g);
    // A name too long for the block is cut, and is whole in its tooltip.
    const room = Math.floor((b - a - 8) / 7);
    if (room > 0) el('text', { class: 'track-clip-name', x: a + 4, y: y + ROW / 2 + 4 }, g).textContent = c.name.length > room ? `${c.name.slice(0, Math.max(0, room - 1))}…` : c.name;
    el('title', {}, g).textContent = `${c.name} (${c.start}–${c.end})`;
    g.addEventListener('pointerdown', (e) => clipDown(e as PointerEvent, c));
    g.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (!clipsChosen.has(c.id)) {
        clipsChosen.clear();
        clipsChosen.add(c.id);
      }
      clipMenu(e as MouseEvent, c);
    });
    void row;
  };
  /** Clicking a clip chooses it; dragging its body moves it, dragging either end changes its length. */
  const clipDown = (e: PointerEvent, c: ClipData) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    if (e.ctrlKey || e.metaKey || e.shiftKey) {
      if (!clipsChosen.delete(c.id)) clipsChosen.add(c.id);
    } else if (!clipsChosen.has(c.id)) {
      clipsChosen.clear();
      clipsChosen.add(c.id);
    }
    keys.clear();
    render();
    const r = svg.getBoundingClientRect();
    const px0 = e.clientX - r.left;
    const edge = Math.abs(px0 - x(c.start)) <= 6 ? 'start' : Math.abs(px0 - x(c.end)) <= 6 ? 'end' : 'body';
    const f0 = at(px0);
    follow(
      e,
      (px) => {
        const by = Math.round(at(px) - f0);
        clipPull =
          edge === 'body' ? { id: c.id, start: Math.max(0, c.start + by), end: Math.max(0, c.start + by) + (c.end - c.start) }
          : edge === 'start' ? { id: c.id, start: Math.min(c.end - 1, Math.max(0, c.start + by)), end: c.end }
          : { id: c.id, start: c.start, end: Math.max(c.start + 1, c.end + by) };
        draw();
      },
      (cancelled) => {
        const pull = clipPull;
        clipPull = null;
        if (!cancelled && pull && (pull.start !== c.start || pull.end !== c.end)) {
          if (edge === 'body') app.run('timeline.clip-move', { clip: c.id, to: pull.start });
          else app.run('timeline.clip-update', { clip: c.id, start: pull.start, end: pull.end });
        }
        render();
      },
    );
  };
  const clipCopy = (cut: boolean) => {
    const id = [...clipsChosen][0];
    if (id === undefined || !app.run('timeline.clip-copy', { clip: id })) return;
    clipCopied = true;
    if (cut && app.run('timeline.clip-delete', { clips: [id] })) clipsChosen.clear();
  };
  const clipPaste = () => {
    const made = app.run<{ clip: number }>('timeline.clip-paste', { frame: Math.round(frame()) });
    if (made) {
      clipsChosen.clear();
      clipsChosen.add(made.clip);
      render();
    }
  };
  /** A clip's menu: what can be done with it now, under its headings. */
  const clipMenu = (e: MouseEvent, c: ClipData) => {
    const where = h('span', { style: `position:fixed;left:${e.clientX}px;top:${e.clientY}px` });
    document.body.appendChild(where);
    const f = Math.round(frame());
    menu(where, [
      { heading: t('clip.heading') },
      ...(editing === c.id ? [] : [{ label: t('clip.edit'), run: () => { editing = c.id; render(); } }]),
      // Only what can be done now is offered.
      ...(f > c.start && f < c.end ? [{ label: t('clip.split'), run: () => app.run('timeline.clip-split', { clip: c.id, frame: f }) }] : []),
      ...(clipsChosen.size > 1 ? [{ label: t('clip.merge'), run: () => app.run('timeline.clip-merge', { clips: [c.id, ...[...clipsChosen].filter((x) => x !== c.id)] }) }] : []),
      { label: t('clip.rename'), run: () => { clipsChosen.clear(); clipsChosen.add(c.id); render(); clipForm.querySelector('input')?.focus(); } },
      { label: t('clip.delete'), run: () => { if (app.run('timeline.clip-delete', { clips: [...clipsChosen] })) clipsChosen.clear(); } },
      ...(editing === c.id ? ['line' as const, { heading: t('clip.editHeading') }, { label: t('clip.back'), run: () => { editing = null; render(); } }] : []),
      'line',
      { heading: t('clip.track') },
      { label: t('clip.cut'), run: () => clipCopy(true) },
      { label: t('clip.copy'), run: () => clipCopy(false) },
      ...(clipCopied ? [{ label: t('clip.paste'), run: clipPaste }] : []),
      ...(keys.size > 0 ? ['line' as const, { heading: t('clip.keyframe') }, { label: t('timeline.deleteKeys'), run: removeKeys }] : []),
    ]);
    where.remove();
  };
  /** The chosen clip's name, grey and frames. */
  const clipForm = h('div', { class: 'bench-row track-tools clip-form', hidden: true });
  const showClipForm = () => {
    const one = clipsChosen.size === 1 ? clipOf([...clipsChosen][0]!) : null;
    clipForm.hidden = !one;
    if (!one) return;
    const c = one.c;
    const up = (args: Record<string, unknown>) => app.run('timeline.clip-update', { clip: c.id, ...args });
    setChildren(
      clipForm,
      h('strong', null, t('clip.heading')),
      h('label', { class: 'track-field' }, t('mark.name'), textField(c.name, (name) => up({ name }), t('mark.name'))),
      h('label', { class: 'track-field' }, t('clip.shade'), select(Array.from({ length: 6 }, (_, i) => ({ value: i, label: t('clip.grey', { n: i + 1 }) })), c.shade, (shade) => up({ shade }))),
      h('label', { class: 'track-field' }, t('timeline.start'), numberField(c.start, { min: 0, max: 108_000 }, (start) => up({ start }))),
      h('label', { class: 'track-field' }, t('timeline.end'), numberField(c.end, { min: 1, max: 108_001 }, (end) => up({ end }))),
      h('label', { class: 'track-field' }, t('timeline.length'), numberField(c.end - c.start, { min: 1, max: 108_000 }, (length) => up({ length }))),
      editing === c.id ? button(t('clip.back'), () => { editing = null; render(); }) : button(t('clip.edit'), () => { editing = c.id; render(); }),
    );
  };

  // ---- the graph: each layer's numbers as curves over the frames -------------------------------------------
  interface CurveKey { frame: number; way: Way; value: number[]; in: number[]; out: number[]; own: boolean; broken: boolean }
  interface Curve { row: RowData; layer: LayerData; values: number[][]; keys: CurveKey[] }
  const GRAPH = 280;
  /** The values seen, low and high; worked out from what is drawn until the person moves them. */
  let vseen: [number, number] | null = null;
  let handles: 'all' | 'chosen' | 'none' = 'chosen';
  let curves: Curve[] = [];
  /** While keys are dragged on the graph: frames and value they move by, and of which part. */
  let pull: { by: number; dv: number; part: number } | null = null;
  const curveKey = (c: Curve, frame: number) => `${nameOf(c.row)}/${c.layer.property}@${frame}`;
  const gy = (v: number) => {
    const [lo, hi] = vseen ?? [0, 1];
    return RULER + 8 + (1 - (v - lo) / (hi - lo || 1)) * (GRAPH - RULER - 16);
  };
  const vAt = (py: number) => {
    const [lo, hi] = vseen ?? [0, 1];
    return lo + (1 - (py - RULER - 8) / (GRAPH - RULER - 16)) * (hi - lo);
  };
  const loadCurves = () => {
    const count = Math.max(2, Math.min(800, Math.round(width() / 3)));
    curves = shown()
      .filter((x): x is { row: RowData; layer: LayerData } => x.layer !== null && x.layer.keys.length > 0)
      // The rows chosen, when there are any: values of another size would flatten them.
      .filter(({ row, layer }) => rows.size === 0 || rows.has(nameOf(row)) || rows.has(`${nameOf(row)}/${layer.property}`))
      .map(({ row, layer }) => ({ row, layer, ...app.engine.execute<{ values: number[][]; keys: CurveKey[] }>('timeline.curve', { ...args(row), property: layer.property, from: seen[0], to: seen[1], count }) }));
  };
  /** Frames and values to show every key of the curves drawn. */
  const fit = () => {
    const all = curves.flatMap((c) => c.keys);
    if (all.length === 0) return;
    const frames = all.map((k) => k.frame);
    const lo = Math.min(...frames);
    seen = [Math.max(0, lo - 5), Math.max(lo + 10, Math.max(...frames) + 5)];
    loadCurves();
    const v = curves.flatMap((c) => [...c.values.flat(), ...c.keys.flatMap((k) => k.value)]);
    const [a, b] = [Math.min(...v), Math.max(...v)];
    const pad = Math.max((b - a) * 0.1, 0.5);
    vseen = [a - pad, b + pad];
    draw();
  };
  const drawGraph = () => {
    svg.setAttribute('height', String(GRAPH));
    loadCurves();
    if (!vseen) {
      const v = curves.flatMap((c) => [...c.values.flat(), ...c.keys.flatMap((k) => k.value)]);
      const [a, b] = v.length > 0 ? [Math.min(...v), Math.max(...v)] : [0, 1];
      const pad = Math.max((b - a) * 0.1, 0.5);
      vseen = [a - pad, b + pad];
    }
    const l = line();
    el('rect', { class: 'track-range', x: x(l.start), y: 0, width: Math.max(0, x(l.end) - x(l.start)), height: GRAPH });
    const step = [1, 2, 5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10_000].find((s) => (s / (seen[1] - seen[0])) * width() > 46) ?? 25_000;
    for (let f = Math.ceil(seen[0] / step) * step; f <= seen[1]; f += step) {
      el('path', { class: 'track-tick', d: `M${x(f)} ${RULER - 8}V${GRAPH}` });
      if (x(f) + 3 + 7 * String(f).length <= width()) el('text', { class: 'track-number', x: x(f) + 3, y: RULER - 10 }).textContent = String(f);
    }
    // Lines across at round values, with their numbers on the left.
    const [lo, hi] = vseen!;
    const vstep = 10 ** Math.floor(Math.log10((hi - lo) / 4 || 1));
    const nice = [1, 2, 5, 10].map((m) => m * vstep).find((s) => (hi - lo) / s <= 6) ?? vstep * 10;
    for (let v = Math.ceil(lo / nice) * nice; v <= hi; v += nice) {
      el('path', { class: 'graph-level', d: `M0 ${gy(v)}H${width()}` });
      el('text', { class: 'track-number', x: 3, y: gy(v) - 3 }).textContent = String(Math.round(v * 1000) / 1000);
    }
    const looked = (k: CurveKey, c: Curve) => keys.has(curveKey(c, k.frame));
    curves.forEach((c, ci) => {
      const parts = c.values[0]?.length ?? 1;
      for (let p = 0; p < parts; p++) {
        const d = c.values.map((v, i) => `${i ? 'L' : 'M'}${x(seen[0] + ((seen[1] - seen[0]) * i) / Math.max(1, c.values.length - 1))} ${gy(v[p]!)}`).join('');
        const path = el('path', { class: `graph-curve part-${p}${c.row.on && c.layer.on ? '' : ' off'}`, d });
        el('title', {}, path).textContent = `${title(c.row)} · ${t(`property.${c.layer.property}` as 'property.aim')}${parts > 1 ? ` ${p + 1}` : ''}`;
        // A double click on a curve picks all its keys.
        path.addEventListener('dblclick', () => {
          for (const k of c.keys) keys.add(curveKey(c, k.frame));
          draw();
        });
        for (const k of c.keys) {
          const chosen = looked(k, c);
          const [kx, ky] = [x(k.frame + (chosen && pull ? pull.by : 0)), gy(k.value[p]! + (chosen && pull && pull.part === p ? pull.dv : 0))];
          const show = k.way === 'cubic' && (handles === 'all' || (handles === 'chosen' && chosen));
          if (show && !pull) for (const side of ['in', 'out'] as const) {
            const slope = k[side][p]!;
            const [dx, dy] = [x(k.frame + 1) - x(k.frame), gy(k.value[p]! + slope) - gy(k.value[p]!)];
            const n = Math.hypot(dx, dy) || 1;
            const sign = side === 'in' ? -1 : 1;
            const [hx, hy] = [kx + (sign * dx * 40) / n, ky + (sign * dy * 40) / n];
            el('path', { class: 'graph-handle-line', d: `M${kx} ${ky}L${hx} ${hy}` });
            const grip = el('rect', { class: `graph-handle${k.broken ? ' broken' : ''}`, x: hx - 4, y: hy - 4, width: 8, height: 8 });
            el('title', {}, grip).textContent = t(side === 'in' ? 'graph.handleIn' : 'graph.handleOut');
            grip.addEventListener('pointerdown', (e) => dragHandle(e as PointerEvent, c, k, p, side));
          }
          const dot = el('circle', { class: `graph-key${chosen ? ' chosen' : ''}`, cx: kx, cy: ky, r: 5, 'data-curve': ci, 'data-part': p });
          el('title', {}, dot).textContent = `${k.frame}: ${Math.round(k.value[p]! * 1000) / 1000}`;
          dot.addEventListener('pointerdown', (e) => graphKeyDown(e as PointerEvent, c, k, p));
          dot.addEventListener('contextmenu', (e) => {
            e.preventDefault();
            e.stopPropagation();
            if (!looked(k, c)) {
              keys.clear();
              keys.add(curveKey(c, k.frame));
              draw();
            }
            graphMenu(e as MouseEvent, { c, k, p });
          });
        }
      }
    });
    const picked = [...keys].map((n) => Number(n.split('@')[1]));
    if (keys.size > 1 && Math.max(...picked) > Math.min(...picked)) {
      const [plo, phi] = [Math.min(...picked), Math.max(...picked)];
      for (const right of [false, true]) {
        const f = right ? phi : plo;
        el('path', { class: 'track-scale', d: `M${x(squeeze ? squeeze.pivot + (f - squeeze.pivot) * squeeze.factor : f)} ${RULER}V${GRAPH}` }).addEventListener('pointerdown', (e) => dragGrip(e as PointerEvent, plo, phi, right));
      }
    }
    el('path', { class: 'track-now', d: `M${x(frame())} 0V${GRAPH}` });
    note.textContent = readout;
  };

  /** A key taken on the graph moves along the frames and in value; Esc or a right click puts it back. */
  const graphKeyDown = (e: PointerEvent, c: Curve, k: CurveKey, p: number) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    const name = curveKey(c, k.frame);
    if (e.ctrlKey || e.metaKey) {
      if (!keys.delete(name)) keys.add(name);
    } else if (e.shiftKey) keys.add(name);
    else if (!keys.has(name)) {
      keys.clear();
      keys.add(name);
    }
    draw();
    if (!keys.has(name)) return;
    const r = svg.getBoundingClientRect();
    const [f0, v0] = [at(e.clientX - r.left), vAt(e.clientY - r.top)];
    const first = Math.min(...[...keys].map((n) => Number(n.split('@')[1])));
    follow(
      e,
      (px, py) => {
        pull = { by: Math.max(-first, Math.round(at(px) - f0)), dv: vAt(py) - v0, part: p };
        readout = t('graph.moving', { by: pull.by, value: (Math.round(pull.dv * 1000) / 1000).toString() });
        draw();
      },
      (cancelled) => {
        const m = pull;
        pull = null;
        readout = '';
        if (!cancelled && m && (m.by !== 0 || Math.abs(m.dv) > 1e-6)) {
          const before = list(keys);
          const moved = [...keys].map((n) => `${n.split('@')[0]}@${Number(n.split('@')[1]) + m.by}`);
          if (app.run('timeline.move-keys', { keys: before, by: m.by, value: m.dv, part: m.part })) {
            keys.clear();
            moved.forEach((n) => keys.add(n));
          }
        }
        render();
      },
    );
  };
  /** A handle sets the slope its key arrives or leaves with; both move together unless they were broken. */
  const dragHandle = (e: PointerEvent, c: Curve, k: CurveKey, p: number, side: 'in' | 'out') => {
    if (e.button !== 0) return;
    const gesture = app.gesture();
    follow(e, (px, py) => {
      const df = at(px) - k.frame;
      if ((side === 'out' && df <= 0.01) || (side === 'in' && df >= -0.01)) return;
      const slope = (vAt(py) - k.value[p]!) / df;
      app.run('timeline.tangent', { keys: curveKey(c, k.frame), part: p, [side]: Math.max(-1e6, Math.min(1e6, slope)), gesture }, true);
    }, () => render());
  };
  const graphDown = (e: PointerEvent) => {
    const r = svg.getBoundingClientRect();
    const [x0, y0] = [e.clientX - r.left, e.clientY - r.top];
    if (e.button === 1) {
      // The middle button moves the graph both ways.
      const [from, vfrom] = [seen, vseen!];
      return follow(e, (px, py) => {
        const by = ((x0 - px) / width()) * (from[1] - from[0]);
        const back = Math.max(-from[0], by);
        seen = [from[0] + back, from[1] + back];
        const dv = ((py - y0) / (GRAPH - RULER - 16)) * (vfrom[1] - vfrom[0]);
        vseen = [vfrom[0] + dv, vfrom[1] + dv];
        draw();
      }, () => undefined);
    }
    if (e.button !== 0) return;
    if (y0 < RULER) {
      const go = (px: number) => seek(Math.round(at(px)));
      go(x0);
      return follow(e, go, () => undefined);
    }
    const before = new Set(keys);
    const add = e.shiftKey || e.ctrlKey;
    const box = el('rect', { class: 'track-box' });
    let used = false;
    follow(e, (px, py) => {
      used = true;
      const [a, b, c, d] = [Math.min(x0, px), Math.max(x0, px), Math.min(y0, py), Math.max(y0, py)];
      keys.clear();
      if (add) before.forEach((n) => keys.add(n));
      for (const cv of curves) for (const k of cv.keys) for (const v of k.value) {
        const [kx, ky] = [x(k.frame), gy(v)];
        if (kx >= a && kx <= b && ky >= c && ky <= d) {
          const n = curveKey(cv, k.frame);
          if (e.ctrlKey && before.has(n)) keys.delete(n);
          else keys.add(n);
        }
      }
      draw();
      svg.appendChild(box);
      for (const [k, v] of Object.entries({ x: a, y: c, width: b - a, height: d - c })) box.setAttribute(k, String(v));
    }, (cancelled) => {
      if (cancelled) {
        keys.clear();
        before.forEach((n) => keys.add(n));
      } else if (!used && !add) keys.clear();
      render();
    });
  };
  /** The wheel zooms both ways about the pointer. */
  const graphWheel = (e: WheelEvent) => {
    e.preventDefault();
    const r = svg.getBoundingClientRect();
    const [c, v] = [at(e.clientX - r.left), vAt(e.clientY - r.top)];
    const k = Math.exp(e.deltaY * 0.002);
    const lo = Math.max(0, c + (seen[0] - c) * k);
    seen = [lo, Math.max(lo + 5, c + (seen[1] - c) * k)];
    if (vseen) vseen = [v + (vseen[0] - v) * k, v + (vseen[1] - v) * k];
    draw();
  };
  const graphMenu = (e: MouseEvent, on: { c: Curve; k: CurveKey; p: number } | null) => {
    const where = h('span', { style: `position:fixed;left:${e.clientX}px;top:${e.clientY}px` });
    document.body.appendChild(where);
    const tangent = (args: Record<string, unknown>) => app.run('timeline.tangent', { keys: list(keys), ...(on ? { part: on.p } : {}), ...args });
    menu(where, [
      ...(on
        ? [
            { label: t('timeline.copy'), kbd: 'Ctrl+C', run: () => { copied = [...keys]; } },
            { label: t('timeline.paste'), kbd: 'Ctrl+V', disabled: copied.length === 0, run: paste },
            { label: t('timeline.deleteKeys'), kbd: 'Del', run: removeKeys },
            'line' as const,
            { heading: t('timeline.way') },
            ...WAYS.map((way) => ({ label: t(`way.${way}`), run: () => app.run('timeline.key-way', { keys: list(keys), way }) })),
            'line' as const,
            { label: t('graph.break'), run: () => tangent({ broken: true }) },
            { label: t('graph.unify'), run: () => tangent({ broken: false }) },
            { label: t('graph.reset'), run: () => tangent({ reset: true }) },
            'line' as const,
          ]
        : []),
      { label: t('graph.fit'), kbd: 'F', run: fit },
      { label: t('graph.visible'), kbd: 'Ctrl+A', run: () => { for (const c of curves) for (const k of c.keys) if (k.frame >= seen[0] && k.frame <= seen[1]) keys.add(curveKey(c, k.frame)); draw(); } },
      { label: t('graph.clear'), kbd: 'Esc', disabled: keys.size === 0, run: () => { keys.clear(); draw(); } },
      'line',
      { heading: t('graph.handles') },
      ...(['all', 'chosen', 'none'] as const).map((v) => ({ label: t(`graph.handles.${v}`), icon: handles === v ? ('check' as const) : undefined, run: () => { handles = v; draw(); } })),
    ]);
    where.remove();
  };

  // ---- marks ------------------------------------------------------------------------------------------
  const form = h('div', { class: 'mark-form floating', hidden: true });
  const markForm = (id: number, name: string, f: number) => {
    let [text, at0] = [name, f];
    const close = () => (form.hidden = true);
    const nameField = textField(text, (v) => (text = v), t('mark.name'));
    setChildren(form, h('strong', null, t(id ? 'mark.edit' : 'mark.add')), nameField, numberField(at0, { min: 0, max: 108_000 }, (v) => (at0 = v)), h('div', { class: 'row row-end' }, button(t('common.cancel'), close), button(t('common.ok'), () => {
      const given = nameField.value.trim();
      app.run(id ? 'timeline.change-mark' : 'timeline.mark', { ...(id ? { mark: id } : {}), ...(given ? { name: given } : {}), frame: Math.round(at0) });
      close();
    }, { primary: true })));
    form.hidden = false;
    nameField.focus();
  };

  // ---- the rows on the left ----------------------------------------------------------------------------
  const names = h('div', { class: 'track-names', tabindex: 0 });
  // The arrows move the row chosen in the list, from the one chosen now.
  names.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    const list = shown().map(({ row, layer }) => `${nameOf(row)}${layer ? `/${layer.property}` : ''}`);
    if (list.length === 0) return;
    const now = list.findIndex((n) => rows.has(n));
    const next = now < 0 ? 0 : Math.max(0, Math.min(list.length - 1, now + (e.key === 'ArrowDown' ? 1 : -1)));
    rows.clear();
    rows.add(list[next]!);
    e.preventDefault();
    render();
    names.focus();
  });
  const note = h('span', { class: 'muted track-note' });
  const bar = h('div', { class: 'bench-row track-tools' });
  const root = h('section', { class: 'bench timeline', hidden: true }, bar, clipForm, h('div', { class: 'bench-body track-body' }, names, h('div', { class: 'track-scroll' }, svg)), form);

  const value = (r: RowData, l: LayerData): HTMLElement | null => {
    const p = targets.find((x) => x.of === r.of && (x.id ?? undefined) === r.id)?.properties.find((q) => q.property === l.property);
    if (!p) return null;
    const put = (v: number[]) => app.run('timeline.key', { ...args(r), property: l.property, frame: Math.round(frame()), a: v[0], ...(p.parts.length > 1 ? { b: v[1] } : {}), ...(p.parts.length > 2 ? { c: v[2] } : {}) });
    if (p.unit === 'bool') return h('input', { type: 'checkbox', checked: p.value[0]! >= 0.5, 'aria-label': l.property, onchange: (e: Event) => put([(e.target as HTMLInputElement).checked ? 1 : 0]) });
    if (p.unit === 'color') {
      const hex = `#${p.value.map((c) => Math.round(c * 255).toString(16).padStart(2, '0')).join('')}`;
      const input = h('input', { class: 'color', type: 'color', value: hex, 'aria-label': l.property, onchange: () => put([1, 3, 5].map((i) => parseInt(input.value.slice(i, i + 2), 16) / 255)) });
      return input;
    }
    return h('span', { class: 'track-values' }, p.value.map((v, i) => {
      const e = h('input', { class: 'text-input num', type: 'number', step: 'any', value: String(Math.round(v * 100) / 100), title: p.parts[i], 'aria-label': `${l.property} ${p.parts[i]}`, onchange: () => {
        const n = Number(e.value);
        if (Number.isFinite(n)) put(p.value.map((w, k) => (k === i ? n : w)));
      } });
      return e;
    }));
  };
  const step = (l: LayerData, way: -1 | 1) => {
    const all = l.keys.map((k) => k[0]).filter((f) => (way < 0 ? f < frame() - 0.01 : f > frame() + 0.01));
    if (all.length > 0) seek(way < 0 ? Math.max(...all) : Math.min(...all));
  };
  const rowMenu = (anchor: HTMLElement, r: RowData, l: LayerData | null) => {
    const one = { ...args(r), ...(l ? { property: l.property } : {}) };
    const found = targets.find((x) => x.of === r.of && (x.id ?? undefined) === r.id);
    const lost = (found?.properties ?? []).filter((p) => !r.layers.some((q) => q.property === p.property));
    const picked = [...rows];
    const every = (command: string) => {
      const gesture = app.gesture();
      const own = `${nameOf(r)}${l ? `/${l.property}` : ''}`;
      const many = picked.includes(own) ? picked : [own];
      for (const n of many) {
        const [place, property] = n.split('/');
        const [of, id] = place!.split(':');
        app.run(command, { of, ...(id ? { id: Number(id) } : {}), ...(property ? { property } : {}), gesture });
      }
      rows.clear();
    };
    menu(anchor, [
      ...(l ? [] : lost.map((p) => ({ label: `${t('timeline.addLayer')}: ${t(`property.${p.property}` as 'property.aim')}`, run: () => app.run('timeline.add-row', { ...one, property: p.property }) }))),
      { label: t('timeline.fitThese'), run: () => app.run('timeline.settings', { fit: true, ...args(r) }) },
      { label: t('timeline.delete'), run: () => every('timeline.remove-row') },
      'line',
      { label: t('timeline.bake'), disabled: !(l ? [l] : r.layers).some((q) => q.keys.length > 1), run: () => every('timeline.bake') },
      { label: t('timeline.whole'), disabled: !(l ? [l] : r.layers).some((q) => q.keys.some((k) => k[0] % 1 !== 0)), run: () => every('timeline.whole-frames') },
    ]);
  };

  const render = () => {
    root.hidden = !app.ui.timeline;
    if (!app.ui.timeline) return stop();
    const l = line();
    if (!fitted) [seen, fitted] = [[0, Math.max(10, l.length)], true];
    targets = app.engine.execute<{ targets: TargetData[] }>('timeline.list').targets;
    for (const id of [...clipsChosen]) if (!clipOf(id)) clipsChosen.delete(id);
    if (editing !== null && !clipOf(editing)) editing = null;
    showClipForm();
    for (const k of [...keys]) {
      const [place, f] = k.split('@');
      const there = l.rows.some((r) => r.layers.some((y) => `${nameOf(r)}/${y.property}` === place && y.keys.some((q) => Math.abs(q[0] - Number(f)) < 0.006)));
      if (!there) keys.delete(k);
    }
    const f = app.state.film;
    const busy = !!filming;
    const addRow = iconButton('plus', t('timeline.add'), () => menu(addRow, [
      ...targets.filter((x) => !l.rows.some((r) => r.of === x.of && (r.id ?? null) === x.id)).map((x) => ({ label: title(x), run: () => {
        // Open before it is drawn: the row comes with its layers showing.
        open.add(nameOf(x));
        if (!app.run('timeline.add-row', args(x))) open.delete(nameOf(x));
      } })),
      'line',
      { label: t('timeline.addAll'), run: () => app.run('timeline.add-all') },
    ]));
    const more = iconButton('menu', t('timeline.more'), () => menu(more, [
      { label: t('timeline.trim'), disabled: f.frames === 0, run: () => app.run('timeline.trim', { from: l.start, to: Math.min(l.end, (f.frames - 1) * (l.fps / (f.fps || 1))) }) },
      { label: t('timeline.erase'), disabled: f.frames === 0, run: () => window.confirm(t('timeline.eraseSure')) && app.run('timeline.erase') },
      'line',
      { label: t('timeline.path'), icon: app.ui.cameraPath ? 'check' : undefined, run: () => app.setUi({ cameraPath: !app.ui.cameraPath }) },
      { label: t('timeline.saveCamera'), run: () => void saveText(app, 'timeline.save-camera') },
      { label: t('timeline.openCamera'), run: () => void app.host.openBinary(['lcamera']).then((x) => x && app.run('timeline.load-camera', { text: new TextDecoder().decode(x.bytes), ...asClip(x.name) })) },
      { label: t('timeline.exportGltf'), run: () => void saveText(app, 'timeline.export-camera') },
      { label: t('timeline.importGltf'), run: () => void app.host.openBinary(['gltf', 'glb']).then((x) => x && app.run('timeline.import-camera', { file: toBase64(x.bytes), ...asClip(x.name) })) },
      { label: t('clip.loadAs'), icon: loadAsClip ? ('check' as const) : undefined, run: () => { loadAsClip = !loadAsClip; } },
      'line',
      { heading: t('timeline.filmAs') },
      ...(['avi', 'apng', 'gif'] as const).map((k) => ({ label: t(`film.${k}`), icon: film === k ? ('check' as const) : undefined, run: () => { film = k; } })),
    ]));
    setChildren(
      bar,
      h('button', { class: 'btn', type: 'button', 'aria-pressed': String(f.recording), disabled: busy || playing, onclick: () => record(!f.recording) }, h('span', { class: 'record-dot' }), t(f.recording ? 'timeline.stopRecord' : 'timeline.record')),
      h('span', { class: 'ov-gap' }),
      iconButton('toStart', t('timeline.toStart'), () => seek(l.start), { disabled: busy }),
      iconButton(playing ? 'pause' : 'play', t(playing ? 'timeline.pause' : 'timeline.play'), () => play(!playing), { disabled: busy || f.recording }),
      iconButton('toEnd', t('timeline.toEnd'), () => seek(l.end), { disabled: busy }),
      iconButton('reset', t('timeline.repeat'), () => { repeat = !repeat; render(); }, { pressed: repeat }),
      select(SPEEDS.map((v) => ({ value: v, label: `${v < 1 ? `1/${1 / v}` : v}×` })), speed, (v) => { speed = v; }),
      select([{ value: 'real', label: t('timeline.real') }, { value: 'step', label: t('timeline.step') }], real ? 'real' : 'step', (v) => { real = v === 'real'; }),
      select([{ value: 'keys', label: t('timeline.keysView') }, { value: 'graph', label: t('timeline.graphView') }], mode, (v) => { mode = v as typeof mode; vseen = null; render(); }),
      h('span', { class: 'ov-gap' }),
      h('label', { class: 'track-field' }, t('timeline.frame'), numberField(frame(), { min: 0, max: l.length, digits: frame() % 1 ? 2 : 0 }, seek)),
      h('label', { class: 'track-field' }, t('timeline.start'), numberField(l.start, { min: 0, max: l.end }, (start) => app.run('timeline.settings', { start }))),
      h('label', { class: 'track-field' }, t('timeline.end'), numberField(l.end, { min: l.start, max: l.length }, (end) => app.run('timeline.settings', { end }))),
      h('label', { class: 'track-field' }, t('timeline.length'), numberField(l.length, { min: 1, max: 108_000 }, (length) => app.run('timeline.settings', { length }))),
      h('label', { class: 'track-field' }, 'fps', numberField(l.fps, { min: 1, max: 240 }, (fps) => app.run('timeline.settings', { fps }))),
      h('label', { class: 'track-field', title: t('timeline.warpHint') }, t('timeline.warp'), numberField(1, { min: 0.05, max: 20, step: 0.1, digits: 2 }, (v) => v !== 1 && app.run('timeline.warp', { speed: v }))),
      h('span', { class: 'ov-gap' }),
      h('button', { class: 'btn', type: 'button', 'aria-pressed': String(auto), title: t('timeline.autoHint'), onclick: () => { auto = !auto; render(); } }, t('timeline.auto')),
      iconButton('pin', t('timeline.keyAll'), () => app.run('timeline.key', { all: true, frame: Math.round(frame()) }), { disabled: l.rows.length === 0 }),
      h('button', { class: 'btn', type: 'button', 'aria-pressed': String(app.ui.viewfinder), title: t('finder.hint'), onclick: () => app.setUi({ viewfinder: !app.ui.viewfinder }) }, t('finder.open')),
      iconButton('camera', t('timeline.keyCamera'), () => {
        open.add('camera');
        const gesture = app.gesture();
        if (app.run('timeline.key', { of: 'camera', frame: Math.round(frame()), gesture })) hold(Math.round(frame()), gesture);
      }),
      button(t('timeline.keyPicked'), () => {
        const gesture = app.gesture();
        for (const n of rows) {
          const [place, property] = n.split('/');
          const [of, id] = place!.split(':');
          app.run('timeline.key', { of, ...(id ? { id: Number(id) } : {}), ...(property ? { property } : {}), frame: Math.round(frame()), gesture });
        }
      }, { disabled: rows.size === 0 }),
      h('span', { class: 'ov-gap' }),
      button(t(busy ? 'timeline.stopFilm' : 'timeline.capture'), () => (filming ? (filming.stop = true) : void capture()), { icon: 'camera', disabled: f.recording || (f.frames === 0 && l.rows.length === 0) }),
      more,
      note,
      h('span', { class: 'spacer' }),
      f.frame !== null ? button(t('timeline.leave'), () => { stop(); app.run('timeline.leave'); }) : null,
      iconButton('close', t('frame.hide'), () => { stop(); if (app.state.film.frame !== null) app.run('timeline.leave'); app.setUi({ timeline: false, ...(app.ui.layout === 'animation' ? { layout: 'room' as const } : {}) }); }),
    );
    setChildren(
      names,
      h('div', { class: 'track-head' }, addRow, h('span', { class: 'muted' }, f.frames > 0 ? t('timeline.recorded', { frames: f.frames, size: (f.bytes / 1e6).toFixed(1) }) : t('timeline.nothing'))),
      shown().map(({ row, layer }) => {
        const n = `${nameOf(row)}${layer ? `/${layer.property}` : ''}`;
        const on = layer ? layer.on : row.on;
        const e = h(
          'div',
          { class: `track-name${layer ? ' is-layer' : ''}${rows.has(n) ? ' chosen' : ''}`, onclick: (ev: MouseEvent) => { if ((ev.target as HTMLElement).closest('input, button')) return; if (!ev.shiftKey && !ev.ctrlKey) rows.clear(); if (!rows.delete(n)) rows.add(n); vseen = null; render(); }, oncontextmenu: (ev: Event) => { ev.preventDefault(); rowMenu(e, row, layer); } },
          layer ? null : iconButton('caret', t('timeline.open'), () => { if (!open.delete(nameOf(row))) open.add(nameOf(row)); render(); }, { pressed: open.has(nameOf(row)) }),
          iconButton(on ? 'eye' : 'eyeOff', t('timeline.active'), () => app.run('timeline.update-row', { ...args(row), ...(layer ? { property: layer.property } : {}), on: !on }), { pressed: on }),
          h('span', { class: 'row-name' }, layer ? t(`property.${layer.property}` as 'property.aim') : title(row)),
          layer ? value(row, layer) : null,
          layer ? h('span', { class: 'track-steps' }, iconButton('toStart', t('timeline.before'), () => step(layer, -1), { size: 12 }), iconButton('plus', t('timeline.insert'), () => { const gesture = app.gesture(); if (app.run('timeline.key', { ...args(row), property: layer.property, frame: Math.round(frame()), gesture })) hold(Math.round(frame()), gesture); }, { size: 12 }), iconButton('toEnd', t('timeline.after'), () => step(layer, 1), { size: 12 })) : null,
        );
        return e;
      }),
    );
    draw();
  };

  // With automatic keys, moving the camera or a light that has a key writes another.
  let last = '';
  const automatic = () => {
    const l = line();
    const c = app.state.view.camera;
    const lights = app.state.garment.stage.lights.map((x) => JSON.stringify(x));
    const now = JSON.stringify([c, lights]);
    const before = last;
    last = now;
    // What changed because another frame is looked at is not a change to key.
    const sought = app.state.film.shown !== seeking;
    seeking = app.state.film.shown;
    if (!auto || playing || filming || sought || !before || before === now || app.state.film.frame === null) return;
    const [c0, lights0] = JSON.parse(before) as [unknown, string[]];
    const at0 = Math.round(frame());
    const write = (r: RowData) => {
      for (const q of r.layers) if (q.keys.length > 0) app.engine.execute('timeline.key', { ...args(r), property: q.property, frame: at0 });
    };
    if (JSON.stringify(c0) !== JSON.stringify(c)) l.rows.filter((r) => r.of === 'camera').forEach(write);
    app.state.garment.stage.lights.forEach((x, i) => { if (lights0[i] !== lights[i]) l.rows.filter((r) => r.of === 'light' && r.id === x.id).forEach(write); });
    app.state = app.engine.state();
    last = JSON.stringify([app.state.view.camera, app.state.garment.stage.lights.map((x) => JSON.stringify(x))]);
  };
  let seeking = -1;

  app.subscribe((change) => {
    if (change === 'frame') {
      if (app.ui.timeline && app.state.film.recording) note.textContent = t('timeline.recorded', { frames: app.state.film.frames, size: (app.state.film.bytes / 1e6).toFixed(1) });
      return;
    }
    if (change === 'state' && app.ui.timeline) automatic();
    render();
  });
  new ResizeObserver(() => app.ui.timeline && draw()).observe(svg);
  return { root, toggle: () => app.setUi({ timeline: !app.ui.timeline, bench: null }), stop };
}
