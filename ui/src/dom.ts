// Building the page without a framework: a component is a function that returns DOM nodes.

type Child = Node | string | number | null | undefined | false | Child[];
type Attrs = Record<string, unknown>;

/** Creates an element. `on*` attributes are listeners, `class` and `style` are text. */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs?: Attrs | null, ...children: Child[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs ?? {})) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith('on') && typeof value === 'function') {
      el.addEventListener(key.slice(2).toLowerCase(), value as EventListener);
    } else if (key === 'class') {
      el.className = String(value);
    } else if (key === 'style') {
      el.setAttribute('style', String(value));
    } else if (value === true) {
      el.setAttribute(key, '');
    } else if (key in el && typeof value !== 'string') {
      (el as unknown as Record<string, unknown>)[key] = value;
    } else {
      el.setAttribute(key, String(value));
    }
  }
  if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
    el.autocomplete = 'off';
    el.spellcheck = false;
  }
  append(el, children);
  return el;
}

function append(parent: Node, children: Child[]): void {
  for (const child of children) {
    if (child === null || child === undefined || child === false) continue;
    if (Array.isArray(child)) append(parent, child);
    else parent.appendChild(child instanceof Node ? child : document.createTextNode(String(child)));
  }
}

export function setChildren(parent: Element, ...children: Child[]): void {
  parent.replaceChildren();
  append(parent, children);
}

/** True while the person is typing in a field, so single-key shortcuts must not fire. */
export function isTyping(event: Event): boolean {
  const target = event.target;
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  if (target instanceof HTMLInputElement) return !['checkbox', 'radio', 'range', 'button', 'color'].includes(target.type);
  return false;
}

// Icons: drawn here, on a 24 x 24 grid, as stroke paths. Each entry is a list of path data;
// "c:cx,cy,r" is a circle. One weight (1.5 px on screen at any size), round joins, no fills.
const ICONS = {
  // The mark of docs/media/logo.svg, redrawn for this grid (no stitches: they would fill it).
  logo: ['M9.500 3h5c0 2.200 4 1.800 4 5S15 11 15 13s2.300 1.800 2.500 4h-11C6.700 14.800 9 15 9 13S5.500 11.200 5.500 8s4-2.800 4-5Z', 'M12 17v4', 'M3.500 21h17'],
  select: ['M5 3l12 9-5.200 1.200L9.500 19Z'],
  direct: ['M6 3l11 9-5 1.200L9.300 18.500Z', 'M16 16h5v5h-5Z'],
  pen: ['M12 3l4.500 8.500L13.500 18h-3L7.500 11.500Z', 'M12 3v9', 'c:12,13,1.200', 'M9 21h6'],
  add: ['M10 4l4 7.500L11.500 17h-3L6 11.500Z', 'M10 4v7', 'M19 14v6', 'M16 17h6'],
  remove: ['M10 4l4 7.500L11.500 17h-3L6 11.500Z', 'M10 4v7', 'M16 17h6'],
  convert: ['M4 18 12 7l8 11', 'M9.500 4.500h5v5h-5Z'],
  bend: ['M4 18C6 6 18 6 20 18', 'c:12,9,2'],
  button: ['c:12,12,8', 'c:9.500,9.500,1', 'c:14.500,9.500,1', 'c:9.500,14.500,1', 'c:14.500,14.500,1'],
  buttonhole: ['M4 10h16v4H4Z', 'M7 12h10'],
  hand: ['M8 12V6.500a1.500 1.500 0 0 1 3 0V11', 'M11 11V5a1.500 1.500 0 0 1 3 0v6', 'M14 11V6.500a1.500 1.500 0 0 1 3 0V15c0 3.500-2 6-5 6-2.500 0-4-1-5.500-3.500L4.500 14c-.8-1.500 1-2.700 2-1.500L8 14'],
  panelLeft: ['M4 5h16v14H4Z', 'M9 5v14'],
  panelRight: ['M4 5h16v14H4Z', 'M15 5v14'],
  help: ['c:12,12,8.500', 'M9.500 9.500a2.500 2.500 0 1 1 3.700 2.200c-.8.500-1.200 1-1.200 2', 'M12 16.500v.5'],
  caret: ['M8 10l4 4 4-4'],
  grade: ['M5 19V9l6-4h8v14Z', 'M8 19v-8l5-3h3v11'],
  measure: ['M4 15 15 4l5 5L9 20Z', 'M8 11l2 2', 'M11 8l2 2', 'M14 5.500l1.500 1.500'],
  sew: ['M4 20 20 4', 'M17 4h3v3', 'M6 14l1.500 1.500', 'M9 11l1.500 1.500', 'M12 8l1.500 1.500'],
  rectangle: ['M4 6h16v12H4Z'],
  ellipse: ['c:12,12,8'],
  undo: ['M8 7 4 11l4 4', 'M4 11h10a5 5 0 0 1 0 10h-3'],
  redo: ['M16 7l4 4-4 4', 'M20 11H10a5 5 0 0 0 0 10h3'],
  menu: ['M4 7h16', 'M4 12h16', 'M4 17h16'],
  search: ['c:11,11,6', 'M16 16l4 4'],
  plus: ['M12 5v14', 'M5 12h14'],
  close: ['M6 6l12 12', 'M18 6 6 18'],
  play: ['M8 5l11 7-11 7Z'],
  toStart: ['M18 6l-9 6 9 6Z', 'M6 6v12'],
  toEnd: ['M6 6l9 6-9 6Z', 'M18 6v12'],
  pause: ['M8 5v14', 'M16 5v14'],
  reset: ['M5 12a7 7 0 1 0 2.200-5.100', 'M5 4v4h4'],
  trash: ['M5 7h14', 'M9 7V5h6v2', 'M7 7l1 13h8l1-13'],
  duplicate: ['M8 8h11v11H8Z', 'M5 16V5h11'],
  flip: ['M12 3v18', 'M9 7 4 12l5 5Z', 'M15 7l5 5-5 5'],
  body: ['c:12,5,2.200', 'M12 7.500v7', 'M6 10l6-1.500 6 1.500', 'M12 14.500 9 21', 'M12 14.500 15 21'],
  joints: ['c:12,4.500,2', 'c:6,11,1.500', 'c:18,11,1.500', 'c:12,14,1.500', 'c:9,20.500,1.500', 'c:15,20.500,1.500', 'M12 6.500v6', 'M7.300 10.200 12 8l4.700 2.200', 'M11.300 15.400 9.500 19', 'M12.700 15.400l1.800 3.600'],
  fabric: ['M4 7c3-2 5 2 8 0s5-2 8 0', 'M4 12c3-2 5 2 8 0s5-2 8 0', 'M4 17c3-2 5 2 8 0s5-2 8 0'],
  picture: ['M4 5h16v14H4Z', 'c:9,10,1.500', 'M4 17l5-4 3 2 4-5 4 4'],
  texture: ['M4 4h16v16H4Z', 'M4 9.500h16', 'M4 14.500h16', 'M9.500 4v16', 'M14.500 4v16'],
  pieces: ['M4 4h7v7H4Z', 'M13 13h7v7h-7Z', 'M13 4h7v5h-7Z', 'M4 13h7v7H4Z'],
  pin: ['c:15.500,8.500,4', 'M12.700 11.300 4 20'],
  // Two points of the cloth tied by a thread.
  tack: ['c:6,17,2.200', 'c:18,7,2.200', 'M8.200 15.200l1.600-1.300', 'M11.400 12.500l1.600-1.300', 'M14.400 9.900l1.400-1.100'],
  seam: ['M4 12h3', 'M10 12h4', 'M17 12h3', 'M7 8v8', 'M17 8v8'],
  doctor: ['c:12,12,8', 'M12 8v8', 'M8 12h8'],
  warning: ['M12 4 3 20h18Z', 'M12 10v5', 'M12 17.500v.5'],
  check: ['M5 12.500l4.500 4.500L19 7.500'],
  eye: ['M2.500 12s3.500-6 9.500-6 9.500 6 9.500 6-3.500 6-9.500 6-9.500-6-9.500-6Z', 'c:12,12,2.500'],
  eyeOff: ['M4 4l16 16', 'M9.500 6.400A9 9 0 0 1 12 6c6 0 9.500 6 9.500 6a14 14 0 0 1-3 3.500', 'M6.300 8A14 14 0 0 0 2.500 12s3.500 6 9.500 6a9 9 0 0 0 3-.5'],
  nest: ['M4 4h16v16H4Z', 'M4 12h7V4', 'M11 12v8', 'M11 15h9'],
  lock: ['M6 11h12v9H6Z', 'M8.500 11V8a3.500 3.500 0 0 1 7 0v3'],
  magnet: ['M6 4v8a6 6 0 0 0 12 0V4h-4v8a2 2 0 0 1-4 0V4Z', 'M6 8h4', 'M14 8h4'],
  alignLeft: ['M4 4v16', 'M8 7h10v4H8Z', 'M8 14h6v4H8Z'],
  alignCenter: ['M12 4v16', 'M6 7h12v4H6Z', 'M9 14h6v4H9Z'],
  alignRight: ['M20 4v16', 'M6 7h10v4H6Z', 'M10 14h6v4h-6Z'],
  alignTop: ['M4 4h16', 'M7 8h4v10H7Z', 'M14 8h4v6h-4Z'],
  alignMiddle: ['M4 12h16', 'M7 6h4v12H7Z', 'M14 9h4v6h-4Z'],
  alignBottom: ['M4 20h16', 'M7 6h4v10H7Z', 'M14 10h4v6h-4Z'],
  open2: ['M4 6h16v12H4Z'],
  doubledBoth: ['M11 6H7a3 3 0 0 0 0 6', 'M13 6h4a3 3 0 0 1 0 6', 'M7 12a3 3 0 0 0 0 6h10a3 3 0 0 0 0-6'],
  doubled: ['M8 5h12v10H8', 'M8 5a2 2 0 0 0 0 10', 'M8 15v4h12v-4', 'M6 14v3'],
  foldMiddle: ['M12 3v18', 'M12 6h7v12h-7', 'M5 6h3', 'M5 18h3', 'M5 10v4'],
  foldEdge: ['M5 3v18', 'M5 6h13v12H5'],
  foldLine: ['M4 4h16v16H4Z', 'M12 4v3', 'M12 10.500v3', 'M12 17v3'],
  ortho: ['M5 4v15h15', 'M5 14h5v5'],
  limit: ['M4 20 20 4', 'M4 9V4h5', 'M20 15v5h-5'],
  eraser: ['M9 19 4 14 14 4l6 6-9 9Z', 'M9 9l6 6', 'M9 19h11'],
  way1: ['M12 20V4', 'M7 9l5-5 5 5'],
  way2: ['M12 20V4', 'M8 8l4-4 4 4', 'M8 16l4 4 4-4'],
  way4: ['M12 20V4', 'M4 12h16', 'M9.500 6.500 12 4l2.500 2.500', 'M9.500 17.500 12 20l2.500-2.500', 'M6.500 9.500 4 12l2.500 2.500', 'M17.500 9.500 20 12l-2.500 2.500'],
  wayBias: ['M5 19 19 5', 'M13 5h6v6', 'M11 19H5v-6'],
  wayFree: ['M12 5a7 7 0 1 1-6.500 4.500', 'M5 4v5.500h5.500'],
  motifAlong: ['M4 7h16', 'M4 12h16', 'M4 17h16'],
  motifAcross: ['M7 4v16', 'M12 4v16', 'M17 4v16'],
  inside: ['M4 4h16v16H4Z', 'M8 15c2-6 6-6 8-7'],
  layers: ['M12 4 3 9l9 5 9-5Z', 'M3 13.500l9 5 9-5'],
  map: ['M4 5h16v14H4Z', 'M4 15c4-6 6 1 9-4s4-3 7-5', 'M4 10c3-3 5-1 7-3'],
  tape: ['M3 15h18v5H3Z', 'M7 15v2.500', 'M11 15v2.500', 'M15 15v2.500', 'M4 9h16', 'M6 7 4 9l2 2', 'M18 7l2 2-2 2'],
  sliders: ['M4 7h9', 'M17 7h3', 'c:15,7,2', 'M4 17h3', 'M11 17h9', 'c:9,17,2'],
  grid: ['M4 4h16v16H4Z', 'M4 12h16', 'M12 4v16'],
  front: ['c:12,6,2.500', 'M7 21v-8l2-3h6l2 3v8'],
  side: ['c:12,6,2.500', 'M10 21V10h4v11'],
  save: ['M5 4h11l3 3v13H5Z', 'M8 4v5h7V4', 'M8 20v-6h8v6'],
  open: ['M3 7h6l2 2h10v10H3Z'],
  file: ['M6 3h8l4 4v14H6Z', 'M14 3v4h4'],
  export: ['M12 15V4', 'M8 8l4-4 4 4', 'M5 14v6h14v-6'],
  camera: ['M4 8h3l2-3h6l2 3h3v11H4Z', 'c:12,13,3.500'],
  sun: ['c:12,12,4', 'M12 2v3', 'M12 19v3', 'M2 12h3', 'M19 12h3', 'M5 5l2 2', 'M17 17l2 2', 'M19 5l-2 2', 'M7 17l-2 2'],
  moon: ['M20 14.500A8 8 0 0 1 9.500 4a8 8 0 1 0 10.500 10.500Z'],
  globe: ['c:12,12,8.500', 'M3.500 12h17', 'M12 3.500c3 3 3 14 0 17', 'M12 3.500c-3 3-3 14 0 17'],
  arrange: ['c:12,12,3', 'M12 3v4', 'M12 17v4', 'M3 12h4', 'M17 12h4'],
  catalog: ['M5 4h14v16H5Z', 'M8 8h8', 'M8 12h8', 'M8 16h5'],
  chevron: ['M9 6l6 6-6 6'],
  split: ['M4 5h7v14H4Z', 'M13 5h7v14h-7Z'],
  table: ['M4 5h16v14H4Z', 'M4 10h16'],
  room: ['M4 20V8l8-4 8 4v12', 'M4 20h16'],
  info: ['c:12,12,8.500', 'M12 11v6', 'M12 7.500v.5'],
} satisfies Record<string, string[]>;

export type IconName = keyof typeof ICONS;

/** An inline SVG icon. Without a label it is decoration and hidden from screen readers. */
export function icon(name: IconName, size = 16, label?: string): SVGSVGElement {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  // The stroke is 1.5 pixels on screen whatever the icon's size.
  svg.setAttribute('stroke-width', String((1.5 * 24) / size));
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.classList.add('icon');
  if (label) {
    svg.setAttribute('role', 'img');
    svg.setAttribute('aria-label', label);
  } else {
    svg.setAttribute('aria-hidden', 'true');
  }
  for (const d of ICONS[name]) {
    if (d.startsWith('c:')) {
      const [cx, cy, r] = d.slice(2).split(',');
      const circle = document.createElementNS(ns, 'circle');
      circle.setAttribute('cx', cx ?? '0');
      circle.setAttribute('cy', cy ?? '0');
      circle.setAttribute('r', r ?? '0');
      svg.appendChild(circle);
    } else {
      const path = document.createElementNS(ns, 'path');
      path.setAttribute('d', d);
      svg.appendChild(path);
    }
  }
  return svg;
}

export function iconNames(): IconName[] {
  return Object.keys(ICONS) as IconName[];
}
