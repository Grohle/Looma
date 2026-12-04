// The colour window, shared by every colour chip of the interface: a colour field with its numbers, an
// eyedropper, the custom palette of the project and the library of palettes. The palettes are the
// engine's (`color.*`); the chip only learns the colour when the window is confirmed.

import type { App } from '../app';
import { button, field, iconButton, select } from '../controls';
import { h, setChildren } from '../dom';
import { safeFileName, toBase64 } from '../host';
import { t } from '../strings';
import { modal } from './palette';

interface Swatch {
  name: string;
  color: string;
}
interface Palettes {
  custom: Swatch[];
  library: { name: string; readyMade: boolean; swatches: Swatch[] }[];
}

type Hsv = [number, number, number];
const VIEWS = ['icon', 'list', 'detail'] as const;
type View = (typeof VIEWS)[number];

/** What the window remembers between openings. */
const kept = { view: 'icon' as View, size: 28, palette: 0, search: '' };

export function hexToRgb(hex: string): [number, number, number] {
  const n = Number.parseInt(hex.replace('#', '').padEnd(6, '0').slice(0, 6), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export function rgbToHex(rgb: number[]): string {
  return `#${rgb.map((v) => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, '0')).join('')}`;
}

export function rgbToHsv([r, g, b]: number[]): Hsv {
  const [x, y, z] = [r! / 255, g! / 255, b! / 255];
  const max = Math.max(x, y, z);
  const d = max - Math.min(x, y, z);
  const hue = d === 0 ? 0 : max === x ? ((y - z) / d + 6) % 6 : max === y ? (z - x) / d + 2 : (x - y) / d + 4;
  return [hue * 60, max === 0 ? 0 : d / max, max];
}

export function hsvToRgb([hue, s, v]: Hsv): [number, number, number] {
  const f = (n: number) => {
    const k = (n + hue / 60) % 6;
    return 255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1)));
  };
  return [f(5), f(3), f(1)];
}

/** The colour under a point of the page: a canvas's pixel, or what an element is painted with. */
function colorAt(x: number, y: number): string | null {
  const under = document.elementFromPoint(x, y);
  if (under instanceof HTMLCanvasElement) {
    const r = under.getBoundingClientRect();
    const one = document.createElement('canvas');
    one.width = one.height = 1;
    const g = one.getContext('2d');
    if (!g) return null;
    const [sx, sy] = [((x - r.left) * under.width) / r.width, ((y - r.top) * under.height) / r.height];
    g.drawImage(under, Math.floor(sx), Math.floor(sy), 1, 1, 0, 0, 1, 1);
    const d = g.getImageData(0, 0, 1, 1).data;
    return rgbToHex([d[0]!, d[1]!, d[2]!]);
  }
  for (let el: Element | null = under; el; el = el.parentElement) {
    const m = getComputedStyle(el).backgroundColor.match(/rgba?\((\d+)[, ]+(\d+)[, ]+(\d+)(?:[, /]+([\d.]+))?/);
    if (m && (m[4] === undefined || Number(m[4]) > 0.5)) return rgbToHex([Number(m[1]), Number(m[2]), Number(m[3])]);
  }
  return null;
}

/** Opens the window on a colour; `done` gets the colour chosen when it is confirmed. */
export function openColorWindow(app: App, start: string, label: string, done: (color: string) => void): void {
  let hsv = rgbToHsv(hexToRgb(start));
  let picked: number | null = null;
  let libraryPick: number | null = null;
  const area = h('canvas', { class: 'color-area', width: 240, height: 160, 'aria-label': t('colorWindow.area') });
  const hueBar = h('canvas', { class: 'color-hue', width: 240, height: 14, 'aria-label': t('colorWindow.hue') });
  const before = h('span', { class: 'color-before', style: `background:${start}`, title: t('colorWindow.before') });
  const now = h('span', { class: 'color-now', title: t('colorWindow.now') });
  const numbers = h('div', { class: 'color-numbers' });
  const custom = h('div', { class: 'color-palette' });
  const library = h('div', { class: 'color-library' });
  const close = () => box.remove();
  const ok = button(t('colorWindow.ok'), () => {
    done(hex());
    close();
  }, { primary: true });
  const box = modal(
    'form-window color-window',
    t('colorWindow.title'),
    close,
    h('h2', { class: 'window-title' }, label && label !== t('colorWindow.title') ? `${t('colorWindow.title')} · ${label}` : t('colorWindow.title')),
    h('div', { class: 'color-body' }, h('div', { class: 'color-browser' }, area, hueBar, h('div', { class: 'row' }, before, now, iconButton('pen', t('colorWindow.eyedropper'), () => eyedropper(), {})), numbers), h('div', { class: 'color-sets' }, custom, library)),
    h('div', { class: 'row row-end window-foot' }, h('span', { class: 'spacer' }), button(t('common.cancel'), close), ok),
  );
  const hex = () => rgbToHex(hsvToRgb(hsv));
  const palettes = () => app.engine.execute<Palettes>('color.palettes');

  // ---- the colour field
  const paint = () => {
    const g = area.getContext('2d');
    const gh = hueBar.getContext('2d');
    if (!g || !gh) return;
    const [w, hh] = [area.width, area.height];
    g.fillStyle = rgbToHex(hsvToRgb([hsv[0], 1, 1]));
    g.fillRect(0, 0, w, hh);
    const white = g.createLinearGradient(0, 0, w, 0);
    white.addColorStop(0, '#ffffff');
    white.addColorStop(1, 'rgba(255,255,255,0)');
    g.fillStyle = white;
    g.fillRect(0, 0, w, hh);
    const black = g.createLinearGradient(0, 0, 0, hh);
    black.addColorStop(0, 'rgba(0,0,0,0)');
    black.addColorStop(1, '#000000');
    g.fillStyle = black;
    g.fillRect(0, 0, w, hh);
    const [x, y] = [hsv[1] * w, (1 - hsv[2]) * hh];
    g.strokeStyle = hsv[2] > 0.5 ? '#000000' : '#ffffff';
    g.lineWidth = 2;
    g.beginPath();
    g.arc(x, y, 6, 0, Math.PI * 2);
    g.stroke();
    for (let i = 0; i < hueBar.width; i++) {
      gh.fillStyle = rgbToHex(hsvToRgb([(i / hueBar.width) * 360, 1, 1]));
      gh.fillRect(i, 0, 1, hueBar.height);
    }
    gh.fillStyle = '#ffffff';
    gh.fillRect((hsv[0] / 360) * hueBar.width - 1, 0, 3, hueBar.height);
    now.style.background = hex();
  };
  const set = (next: Hsv, typed = false) => {
    hsv = next;
    paint();
    if (!typed) showNumbers();
  };
  const drag = (el: HTMLCanvasElement, at: (u: number, v: number) => Hsv) => {
    const move = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      const [u, v] = [Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, (e.clientY - r.top) / r.height))];
      set(at(u, v));
    };
    el.addEventListener('pointerdown', (e) => {
      el.setPointerCapture(e.pointerId);
      move(e);
      const up = () => {
        el.removeEventListener('pointermove', move);
        el.removeEventListener('pointerup', up);
      };
      el.addEventListener('pointermove', move);
      el.addEventListener('pointerup', up);
    });
  };
  drag(area, (u, v) => [hsv[0], u, 1 - v]);
  drag(hueBar, (u) => [u * 359.9, hsv[1], hsv[2]]);

  const showNumbers = () => {
    const rgb = hsvToRgb(hsv).map(Math.round);
    const num = (label: string, value: number, max: number, take: (v: number) => Hsv) =>
      field(
        label,
        h('input', {
          class: 'text-input num',
          type: 'number',
          min: 0,
          max,
          value: String(Math.round(value)),
          'aria-label': label,
          onchange: (e: Event) => {
            const v = Number((e.target as HTMLInputElement).value);
            if (Number.isFinite(v)) set(take(Math.min(max, Math.max(0, v))));
          },
        }),
      );
    const code = h('input', {
      class: 'text-input',
      type: 'text',
      value: hex(),
      'aria-label': t('colorWindow.code'),
      onchange: () => {
        if (/^#?[0-9a-f]{6}$/i.test(code.value.trim())) set(rgbToHsv(hexToRgb(code.value.trim())));
        else code.value = hex();
      },
    });
    setChildren(
      numbers,
      field(t('colorWindow.code'), code),
      num('R', rgb[0]!, 255, (v) => rgbToHsv([v, rgb[1]!, rgb[2]!])),
      num('G', rgb[1]!, 255, (v) => rgbToHsv([rgb[0]!, v, rgb[2]!])),
      num('B', rgb[2]!, 255, (v) => rgbToHsv([rgb[0]!, rgb[1]!, v])),
      num('H', hsv[0], 360, (v) => [v % 360, hsv[1], hsv[2]]),
      num('S', hsv[1] * 100, 100, (v) => [hsv[0], v / 100, hsv[2]]),
      num('V', hsv[2] * 100, 100, (v) => [hsv[0], hsv[1], v / 100]),
    );
  };

  const eyedropper = () => {
    // Where the browser has its own, it takes a colour from anywhere on the screen, other windows too.
    const native = (window as { EyeDropper?: new () => { open: () => Promise<{ sRGBHex: string }> } }).EyeDropper;
    if (native) {
      box.style.display = 'none';
      void new native()
        .open()
        .then((r) => set(rgbToHsv(hexToRgb(r.sRGBHex))))
        .catch(() => undefined)
        .finally(() => (box.style.display = ''));
      return;
    }
    box.style.display = 'none';
    document.body.classList.add('is-sampling');
    const finish = (color: string | null) => {
      document.removeEventListener('pointerdown', take, true);
      document.removeEventListener('keydown', escape, true);
      document.body.classList.remove('is-sampling');
      box.style.display = '';
      if (color) set(rgbToHsv(hexToRgb(color)));
    };
    const take = (e: PointerEvent) => {
      e.preventDefault();
      e.stopPropagation();
      finish(colorAt(e.clientX, e.clientY));
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.stopPropagation();
      finish(null);
    };
    document.addEventListener('pointerdown', take, true);
    document.addEventListener('keydown', escape, true);
  };

  // ---- swatches
  const chip = (s: Swatch, on: boolean, choose: () => void, extra: Record<string, unknown> = {}) =>
    h(
      'button',
      { type: 'button', class: `color-swatch view-${kept.view}${on ? ' is-on' : ''}`, title: `${s.name} ${s.color}`, 'aria-label': s.name, 'aria-pressed': String(on), onclick: choose, ...extra },
      h('span', { class: 'color-chip', style: `background:${s.color};width:${kept.size}px;height:${kept.size}px` }),
      kept.view === 'icon' ? null : h('span', { class: 'color-name' }, s.name),
      kept.view === 'detail' ? h('span', { class: 'color-code' }, s.color) : null,
    );
  const run = (command: string, args: Record<string, unknown> = {}) => {
    const out = app.run(command, args);
    render();
    return out;
  };
  const chooseFile = async (then: (data: string, name: string) => void) => {
    const file = await app.host.openBinary(['aco', 'ase', 'gpl']);
    if (file) then(toBase64(file.bytes), file.name);
  };
  const viewTools = () =>
    h(
      'span',
      { class: 'tools' },
      button(t(`colorWindow.view.${kept.view}`), () => {
        kept.view = VIEWS[(VIEWS.indexOf(kept.view) + 1) % VIEWS.length]!;
        render();
      }, { title: t('colorWindow.display') }),
      h('input', {
        type: 'range',
        class: 'color-size',
        min: 16,
        max: 56,
        step: 4,
        value: String(kept.size),
        'aria-label': t('colorWindow.size'),
        onchange: (e: Event) => {
          kept.size = Number((e.target as HTMLInputElement).value);
          render();
        },
      }),
    );

  const render = () => {
    const all = palettes();
    // The custom palette.
    const mode = h('select', { class: 'select', 'aria-label': t('colorWindow.mode') }, h('option', { value: 'add' }, t('colorWindow.mode.add')), h('option', { value: 'new' }, t('colorWindow.mode.new')));
    const list = h(
      'div',
      { class: 'color-grid', role: 'listbox', 'aria-label': t('colorWindow.custom'), tabindex: 0, onkeydown: (e: KeyboardEvent) => {
        if ((e.key === 'Delete' || e.key === 'Backspace') && picked !== null) {
          e.preventDefault();
          e.stopPropagation();
          run('color.delete', { index: picked });
          picked = null;
          render();
        }
      } },
      all.custom.map((s, k) => {
        const el = chip(s, picked === k, () => {
          picked = k;
          set(rgbToHsv(hexToRgb(s.color)));
          render();
          list.focus();
        }, { draggable: 'true', 'data-index': String(k) });
        el.addEventListener('dragstart', (e) => e.dataTransfer?.setData('looma/swatch', String(k)));
        el.addEventListener('dragover', (e) => {
          if (e.dataTransfer?.types.includes('looma/swatch')) e.preventDefault();
        });
        el.addEventListener('drop', (e) => {
          const from = Number(e.dataTransfer?.getData('looma/swatch'));
          if (Number.isInteger(from) && from !== k) {
            e.preventDefault();
            run('color.move', { index: from, to: k });
            picked = k;
            render();
          }
        });
        el.addEventListener('dblclick', () => {
          const name = h('input', { class: 'text-input', type: 'text', value: s.name, 'aria-label': t('colorWindow.rename') });
          const commit = () => run('color.update', { index: k, name: name.value });
          name.addEventListener('keydown', (e) => {
            e.stopPropagation();
            if (e.key === 'Enter') commit();
            if (e.key === 'Escape') render();
          });
          name.addEventListener('blur', commit);
          el.replaceWith(name);
          name.select();
        });
        return el;
      }),
    );
    setChildren(
      custom,
      h('div', { class: 'list-head' }, h('span', null, t('colorWindow.custom')), viewTools()),
      all.custom.length === 0 ? h('p', { class: 'muted' }, t('colorWindow.emptyCustom')) : list,
      h(
        'div',
        { class: 'row' },
        button(t('colorWindow.add'), () => {
          const made = run('color.add', { color: hex() }) as { index: number } | null;
          if (made) picked = made.index;
          render();
        }, { icon: 'plus' }),
        mode,
        button(t('colorWindow.open'), () => void chooseFile((data) => run('color.open', { data, mode: mode.value })), { icon: 'open' }),
        button(t('colorWindow.save'), () => void saveFile(), { icon: 'save', disabled: all.custom.length === 0 }),
        button(t('colorWindow.reset'), () => {
          if (window.confirm(t('colorWindow.resetAsk'))) run('color.reset');
        }, { icon: 'trash', disabled: all.custom.length === 0 }),
      ),
    );
    // The library.
    kept.palette = Math.min(kept.palette, all.library.length - 1);
    const shown = all.library[kept.palette];
    const query = kept.search.trim().toLowerCase();
    const found = query
      ? all.library.flatMap((p, pi) => p.swatches.map((s, si) => ({ s, pi, si }))).filter(({ s }) => s.name.toLowerCase().includes(query) || s.color.includes(query.replace(/^#?/, '#')) || s.color.slice(1).startsWith(query))
      : (shown?.swatches ?? []).map((s, si) => ({ s, pi: kept.palette, si }));
    const search = h('input', {
      class: 'text-input',
      type: 'search',
      value: kept.search,
      placeholder: t('colorWindow.search'),
      'aria-label': t('colorWindow.search'),
      onchange: () => {
        kept.search = search.value;
        libraryPick = null;
        render();
      },
    });
    const copyMode = h('select', { class: 'select', 'aria-label': t('colorWindow.mode') }, h('option', { value: 'add' }, t('colorWindow.mode.add')), h('option', { value: 'new' }, t('colorWindow.mode.new')));
    setChildren(
      library,
      h('div', { class: 'list-head' }, h('span', null, t('colorWindow.library')), h('span', { class: 'tools' }, iconButton('plus', t('colorWindow.addLibrary'), () => void chooseFile((data, name) => {
        const made = run('color.add-library', { data, name }) as { palette: number } | null;
        if (made) {
          kept.palette = made.palette;
          kept.search = '';
        }
        render();
      })), shown && !shown.readyMade ? iconButton('trash', t('colorWindow.removeLibrary'), () => run('color.remove-library', { palette: kept.palette })) : null)),
      h('div', { class: 'row' }, select(all.library.map((p, i) => ({ value: i, label: p.name })), kept.palette, (i) => {
        kept.palette = i;
        kept.search = '';
        libraryPick = null;
        render();
      }), search),
      h(
        'div',
        { class: 'color-grid', role: 'listbox', 'aria-label': t('colorWindow.library') },
        found.slice(0, 600).map(({ s, pi, si }) =>
          chip(s, libraryPick === si && kept.palette === pi, () => {
            kept.palette = pi;
            libraryPick = si;
            set(rgbToHsv(hexToRgb(s.color)));
            render();
          }),
        ),
      ),
      query && found.length === 0 ? h('p', { class: 'muted' }, t('colorWindow.noneFound')) : null,
      h(
        'div',
        { class: 'row' },
        button(t('colorWindow.toCustom'), () => libraryPick !== null && run('color.copy-library', { palette: kept.palette, index: libraryPick }), { disabled: libraryPick === null }),
        copyMode,
        button(t('colorWindow.copyPalette'), () => run('color.copy-library', { palette: kept.palette, mode: copyMode.value })),
      ),
    );
  };
  const saveFile = async () => {
    try {
      const file = app.engine.execute<{ data: string; extension: string }>('color.save');
      const bytes = Uint8Array.from(atob(file.data), (c) => c.charCodeAt(0));
      const target = await app.host.save(safeFileName(t('colorWindow.fileName'), file.extension), bytes);
      if (target) app.say(t('file.saved', { name: target.name }));
    } catch (error) {
      app.say(error instanceof Error ? error.message : String(error), true);
    }
  };

  set(hsv);
  render();
  document.body.appendChild(box);
  ok.focus();
}

/**
 * Every colour chip of the interface opens the colour window instead of the browser's own: what is chosen
 * there goes into the chip as if it had been picked in it.
 */
export function installColorWindow(app: App): void {
  document.addEventListener(
    'click',
    (e) => {
      const input = e.target;
      if (!(input instanceof HTMLInputElement) || input.type !== 'color' || input.disabled) return;
      e.preventDefault();
      const label = input.getAttribute('aria-label') ?? input.title ?? '';
      openColorWindow(app, input.value, label, (color) => {
        input.value = color;
        input.dispatchEvent(new Event('input', { bubbles: true }));
        input.dispatchEvent(new Event('change', { bubbles: true }));
      });
    },
    true,
  );
}
