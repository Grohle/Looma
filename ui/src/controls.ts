// The handful of controls every panel is built from.

import type { App } from './app';
import { h, icon, type IconName } from './dom';

export function button(label: string, onClick: () => void, options: { primary?: boolean; icon?: IconName; title?: string; disabled?: boolean; big?: boolean } = {}): HTMLButtonElement {
  return h(
    'button',
    {
      class: `btn${options.primary ? ' btn-primary' : ''}${options.big ? ' btn-big' : ''}`,
      type: 'button',
      title: options.title,
      disabled: options.disabled,
      onclick: onClick,
    },
    options.icon ? icon(options.icon, options.big ? 18 : 14) : null,
    label ? h('span', null, label) : null,
  );
}

export function iconButton(name: IconName, label: string, onClick: (event: MouseEvent) => void, options: { pressed?: boolean; disabled?: boolean; kbd?: string; size?: number } = {}): HTMLButtonElement {
  return h(
    'button',
    {
      class: 'icon-btn',
      type: 'button',
      'aria-label': label,
      title: options.kbd ? `${label} (${options.kbd})` : label,
      'aria-pressed': options.pressed === undefined ? undefined : String(options.pressed),
      disabled: options.disabled,
      onclick: onClick,
    },
    icon(name, options.size ?? 16),
  );
}

export function segmented<T extends string>(options: { value: T; label: string; icon?: IconName }[], value: T, onChange: (value: T) => void): HTMLElement {
  return h(
    'div',
    { class: 'seg', role: 'group' },
    options.map((o) =>
      h('button', { type: 'button', 'aria-pressed': String(o.value === value), title: o.label, onclick: () => onChange(o.value) }, o.icon ? icon(o.icon, 14) : null, h('span', null, o.label)),
    ),
  );
}

export function select<T extends string | number>(options: { value: T; label: string }[], value: T, onChange: (value: T) => void): HTMLSelectElement {
  const el = h(
    'select',
    {
      class: 'select',
      onchange: () => {
        const chosen = options[el.selectedIndex];
        if (chosen) onChange(chosen.value);
      },
    },
    options.map((o) => h('option', { selected: o.value === value }, o.label)),
  );
  return el;
}

export function textField(value: string, onCommit: (value: string) => void, placeholder = ''): HTMLInputElement {
  const el = h('input', {
    class: 'text-input',
    type: 'text',
    value,
    placeholder,
    maxlength: 120,
    onchange: () => onCommit(el.value),
    onkeydown: (e: KeyboardEvent) => {
      if (e.key === 'Enter') el.blur();
    },
  });
  return el;
}

/** What opens from a number field with = (the calculator of panels/commands.ts). */
export const numberHelp: { open: ((input: HTMLInputElement, unit: string | undefined) => void) | null } = { open: null };

/** A number typed in, committed when the field is left or Enter is pressed. = opens the calculator. */
export function numberField(value: number, options: { min: number; max: number; step?: number; digits?: number; unit?: string }, onCommit: (value: number) => void): HTMLElement {
  const digits = options.digits ?? 0;
  const input = h('input', {
    class: 'text-input num',
    type: 'number',
    inputmode: 'decimal',
    value: value.toFixed(digits),
    min: options.min,
    max: options.max,
    step: options.step ?? 1,
    onchange: () => {
      const typed = Number(input.value);
      if (!Number.isFinite(typed)) {
        input.value = value.toFixed(digits);
        return;
      }
      onCommit(Math.max(options.min, Math.min(options.max, typed)));
    },
    onkeydown: (e: KeyboardEvent) => {
      if (e.key === 'Enter') input.blur();
      if (e.key === '=' && numberHelp.open) {
        e.preventDefault();
        numberHelp.open(input, options.unit);
      }
    },
  });
  return h('span', { class: 'num-wrap' }, input, options.unit ? h('span', { class: 'unit' }, options.unit) : null);
}

/**
 * A slider with its value beside it. While it is dragged every step is sent with the same
 * gesture token, so the whole drag is one undo entry.
 */
export function slider(app: App, value: number, options: { min: number; max: number; step?: number; digits?: number; unit?: string }, onInput: (value: number, gesture: string) => void): HTMLElement {
  const digits = options.digits ?? 0;
  let gesture = '';
  const readout = h('span', { class: 'slider-value' }, `${value.toFixed(digits)}${options.unit ? ` ${options.unit}` : ''}`);
  const range = h('input', {
    type: 'range',
    min: options.min,
    max: options.max,
    step: options.step ?? 1,
    value,
    onpointerdown: () => {
      gesture = app.gesture();
    },
    onkeydown: () => {
      if (!gesture) gesture = app.gesture();
    },
    oninput: () => {
      if (!gesture) gesture = app.gesture();
      const v = Number(range.value);
      readout.textContent = `${v.toFixed(digits)}${options.unit ? ` ${options.unit}` : ''}`;
      onInput(v, gesture);
    },
    onchange: () => {
      gesture = '';
    },
  });
  return h('div', { class: 'slider' }, range, readout);
}

export function toggle(value: boolean, onChange: (value: boolean) => void, label: string): HTMLButtonElement {
  return h('button', { class: 'toggle', type: 'button', role: 'switch', 'aria-checked': String(value), 'aria-label': label, onclick: () => onChange(!value) }, h('span', { class: 'knob' }));
}

export function field(label: string, control: Node, hint?: string): HTMLElement {
  return h('label', { class: 'field', title: hint }, h('span', { class: 'field-label' }, label), control);
}

export function section(title: string, ...children: (Node | null | false)[]): HTMLElement {
  return h('section', { class: 'section' }, h('h3', { class: 'section-head' }, title), h('div', { class: 'section-body' }, children));
}
