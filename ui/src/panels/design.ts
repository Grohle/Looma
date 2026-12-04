// The card of designing in the fitting room: the tools that draw on the garment and on the mannequin,
// what each draws, the lines of the mannequin and their areas laid flat, the lines drawn on the
// garment, and the pieces folded, laid and turned by hand before they are draped.

import type { App } from '../app';
import { button, field, numberField, section, segmented, select, slider, textField, toggle } from '../controls';
import { type ActiveTool, type Becomes, design, DESIGN_TOOLS, onAvatar, setDesign, skinAreas, skinLines } from '../design';
import { h } from '../dom';
import { t } from '../strings';
import { copyPaste, copyPieces } from '../design3d';
import { formatLength } from './inspector';

function pressed(b: HTMLButtonElement, on: boolean): HTMLButtonElement {
  b.setAttribute('aria-pressed', String(on));
  return b;
}

/** What is picked in the room, if it is pieces. */
function pieces(app: App): number[] {
  const s = app.ui.selection;
  return s?.kind === 'pattern' ? [s.id, ...app.ui.also] : s && 'pattern' in s ? [s.pattern] : [];
}

function tools(app: App): HTMLElement {
  const pick = (tool: ActiveTool) => setDesign(app, { tool: design.tool === tool ? 'none' : tool, fold: null });
  const row = (list: ActiveTool[]) => h('div', { class: 'row' }, list.map((tool) => pressed(button(t(`design.tool.${tool}`), () => pick(tool), { title: t(`design.help.${tool}`) }), design.tool === tool)));
  return section(
    t('design.tools'),
    h('p', { class: 'muted design-on' }, t('design.onGarment')),
    row(DESIGN_TOOLS.filter((x) => x === 'pen-garment' || x === 'base-pen' || x === 'styleline' || x === 'edit-garment' || x === 'fold')),
    h('p', { class: 'muted design-on' }, t('design.onAvatar')),
    row(DESIGN_TOOLS.filter((x) => onAvatar(x))),
    design.tool === 'none' ? null : h('p', { class: 'design-hint' }, t(`design.help.${design.tool}`)),
  );
}

/** The buttons that make the next click on the line put a point on it. */
function adding(app: App): HTMLElement {
  const arm = (kind: 'point' | 'curve') => setDesign(app, { adding: design.adding === kind ? null : kind });
  return h(
    'div',
    { class: 'row' },
    pressed(button(t('design.addPoint'), () => arm('point'), { title: t('design.addHint') }), design.adding === 'point'),
    pressed(button(t('design.addCurve'), () => arm('curve'), { title: t('design.addHint') }), design.adding === 'curve'),
  );
}

function garmentOptions(app: App): HTMLElement | null {
  if (design.tool !== 'pen-garment' && design.tool !== 'base-pen') return null;
  const becomes: Becomes[] = ['baseline', 'inner', 'cut', 'cut-sew'];
  return section(
    t('design.drawn'),
    field(t('design.becomes'), select(becomes.map((value) => ({ value, label: t(`design.becomes.${value}`) })), design.becomes, (v) => setDesign(app, { becomes: v }))),
    field(t('design.symmetric'), toggle(design.symmetric, (v) => setDesign(app, { symmetric: v }), t('design.symmetric'))),
  );
}

/** The line of the garment picked, and what can be done with it. */
function garmentLine(app: App): HTMLElement | null {
  const s = app.ui.selection;
  if (design.tool !== 'edit-garment' && design.tool !== 'pen-garment' && design.tool !== 'base-pen' && design.tool !== 'fold') return null;
  if (s?.kind !== 'line') return null;
  const p = app.state.garment.patterns.find((x) => x.id === s.pattern);
  const line = p?.inner?.find((l) => l.id === s.id);
  if (!p || !line) return null;
  const twin = app.state.garment.twins?.some((x) => x.a === p.id || x.b === p.id) ?? false;
  const cut = (sew: boolean, both: boolean) => app.run('line.cut', { line: line.id, sew, both });
  return section(
    t('design.garmentLine', { piece: p.name }),
    h('p', { class: 'muted' }, t(line.guide ? 'design.isBaseline' : 'design.isInner')),
    h(
      'div',
      { class: 'row' },
      button(t(line.guide ? 'design.toInner' : 'design.toBaseline'), () => app.run('line.update', { line: line.id, guide: !line.guide })),
      button(
        t('design.toMirror'),
        () => {
          const made = app.run<{ line: number; pattern: number }>('line.to-mirror', { line: line.id });
          if (made) app.select({ kind: 'line', pattern: made.pattern, id: made.line });
        },
        { disabled: twin },
      ),
    ),
    adding(app),
    h('div', { class: 'row' }, button(t('design.cut'), () => cut(false, false)), button(t('design.cutSew'), () => cut(true, false)), button(t('design.cutBoth'), () => cut(false, true), { disabled: !twin }), button(t('design.cutSewBoth'), () => cut(true, true), { disabled: !twin })),
    h('div', { class: 'row' }, button(t('design.deleteLine'), () => app.run('line.delete', { line: line.id }), { icon: 'trash' })),
  );
}

function avatarOptions(app: App): HTMLElement | null {
  const tool = design.tool;
  if (tool === 'pen-avatar') {
    return section(
      t('design.drawn'),
      field(t('design.symmetric'), toggle(design.symmetric, (v) => setDesign(app, { symmetric: v }), t('design.symmetric'))),
      field(t('design.straight'), toggle(design.straight, (v) => setDesign(app, { straight: v }), t('design.straight'))),
    );
  }
  if (tool === 'pencil') {
    const sketches = skinLines(app).filter((l) => l.kind === 'sketch').length;
    return section(
      t('design.sketching'),
      field(t('design.symmetric'), toggle(design.symmetric, (v) => setDesign(app, { symmetric: v }), t('design.symmetric'))),
      field(t('design.guide'), toggle(design.guide, (v) => setDesign(app, { guide: v }), t('design.guide'))),
      field(t('design.detail'), select((['detailed', 'rough'] as const).map((value) => ({ value, label: t(`design.detail.${value}`) })), design.detail, (v) => setDesign(app, { detail: v }))),
      field(t('design.keepSketch'), toggle(design.keepSketch, (v) => setDesign(app, { keepSketch: v }), t('design.keepSketch'))),
      field(
        t('design.viewpoint'),
        segmented(
          (['front', 'back'] as const).map((value) => ({ value, label: t(`design.look.${value}`) })),
          design.viewpoint,
          (side) => setDesign(app, { viewpoint: side, look: side }),
        ),
      ),
      h(
        'div',
        { class: 'row' },
        button(
          t('design.convert'),
          () => {
            // What comes of it is to be put right at once.
            if (app.run('skin.convert', { detail: design.detail, keep: design.keepSketch })) setDesign(app, { tool: 'edit-avatar' });
          },
          { primary: true, disabled: sketches === 0 },
        ),
        button(t('design.deleteSketches'), () => app.run('skin.delete', { kind: 'sketch' }), { disabled: sketches === 0 }),
      ),
    );
  }
  if (tool === 'eraser') {
    return section(t('design.sketching'), field(t('design.eraserSize'), numberField(design.eraser, { min: 3, max: 150, unit: 'mm' }, (v) => setDesign(app, { eraser: v }))));
  }
  if (tool === 'areas') return flatten(app);
  return null;
}

/** Lays the areas chosen flat as pieces, all of them when none is, and says how much they stretch. */
export function layFlat(app: App): void {
  const areas = skinAreas(app);
  const chosen = design.areas.filter((a) => (areas ?? []).some((x) => x.area === a));
  const made = app.run<{ patterns: { stretchMean: number; stretchMost: number }[]; seams: number }>('skin.flatten', { areas: chosen, merged: design.merged, ease: design.ease, darts: design.darts });
  if (!made) return;
  const most = made.patterns.reduce((m, p) => Math.max(m, p.stretchMost), 0);
  const mean = made.patterns.reduce((m, p) => Math.max(m, p.stretchMean), 0);
  app.say(t(made.patterns.length === 1 ? 'design.laidOne' : 'design.laid', { pieces: made.patterns.length, seams: made.seams, mean: mean.toFixed(1), most: most.toFixed(1) }));
  setDesign(app, { areas: [] });
}

/** Laying the areas of the mannequin flat as pieces. */
function flatten(app: App): HTMLElement {
  const areas = skinAreas(app);
  const chosen = design.areas.filter((a) => (areas ?? []).some((x) => x.area === a));
  const lay = () => layFlat(app);
  return section(
    t('design.flatten'),
    h('p', { class: 'muted' }, areas === null ? t('design.noAreas') : chosen.length > 0 ? t('design.areasChosen', { chosen: chosen.length, all: areas.length }) : t('design.areasAll', { all: areas.length })),
    field(t('design.ease'), numberField(design.ease, { min: 0, max: 80, unit: 'mm' }, (v) => setDesign(app, { ease: v }))),
    field(t('design.darts'), toggle(design.darts, (v) => setDesign(app, { darts: v }), t('design.darts'))),
    field(t('design.merged'), toggle(design.merged, (v) => setDesign(app, { merged: v }), t('design.merged'))),
    h('div', { class: 'row' }, button(t('design.lay'), lay, { primary: true, disabled: !areas || areas.length === 0 || (design.merged && chosen.length < 2) }), button(t('design.clearAreas'), () => setDesign(app, { areas: [] }), { disabled: chosen.length === 0 })),
  );
}

/** The lines on the mannequin, the one picked first. */
function avatarLines(app: App): HTMLElement | null {
  if (!onAvatar(design.tool)) return null;
  const lines = skinLines(app);
  const picked = lines.find((l) => l.line === design.skinLine);
  const edit = picked
    ? h(
        'div',
        { class: 'design-line' },
        field(t('design.name'), textField(picked.name, (name) => app.run('skin.update', { line: picked.line, name }))),
        picked.kind === 'pen' ? field(t('design.straight'), toggle(picked.straight, (v) => app.run('skin.update', { line: picked.line, straight: v }), t('design.straight'))) : null,
        picked.kind === 'pen' ? field(t('design.showLength'), toggle(picked.shown, (v) => app.run('skin.update', { line: picked.line, length: v }), t('design.showLength'))) : null,
        adding(app),
        h(
          'div',
          { class: 'row' },
          design.skinPoint !== null ? button(t('design.deletePoint'), () => app.run('skin.delete-point', { point: design.skinPoint })) : null,
          design.skinPoint !== null
            ? button(t(picked.points.find((p) => p.point === design.skinPoint)?.curve ? 'design.toCorner' : 'design.toCurve'), () => app.run('skin.move-point', { point: design.skinPoint, curve: !picked.points.find((p) => p.point === design.skinPoint)?.curve }))
            : null,
          button(t('design.deleteLine'), () => {
            app.run('skin.delete', { lines: [picked.line] });
            setDesign(app, { skinLine: null, skinPoint: null });
          }, { icon: 'trash' }),
        ),
      )
    : null;
  return section(
    t('design.avatarLines', { n: lines.length }),
    lines.length === 0
      ? h('p', { class: 'muted' }, t('design.noLines'))
      : h(
          'div',
          { class: 'design-list' },
          lines.map((l) =>
            h(
              'button',
              { class: `design-row${l.line === design.skinLine ? ' picked' : ''}`, type: 'button', onclick: () => setDesign(app, { skinLine: l.line, skinPoint: null }) },
              h('span', { class: 'design-row-name' }, l.name),
              h('span', { class: 'muted' }, l.kind === 'pen' ? (l.laid ? formatLength(app, l.length) : t('design.notLaid')) : t(`design.kind.${l.kind}`)),
            ),
          ),
        ),
    edit,
    lines.length > 0 ? h('div', { class: 'row' }, button(t('design.deleteAll'), () => app.run('skin.delete', {}) && setDesign(app, { skinLine: null, skinPoint: null }), { icon: 'trash' })) : null,
  );
}

/** Folding, laying and turning pieces by hand before they are draped. */
function byHand(app: App): HTMLElement {
  const picked = pieces(app);
  const one = picked.length === 1 ? picked[0] : undefined;
  const fold = design.fold;
  const bends = (app.state.garment as unknown as { design?: { bends?: { pattern: number; along: number; angle: number }[] } }).design?.bends ?? [];
  const along = fold?.line ?? fold?.point;
  // Laid on its partner, and taken there at once if the garment hangs; the rest goes on hanging.
  const lay = (how: 'over' | 'under' | 'side') => {
    if (app.run('arrange.superimpose', { pattern: one, how }) && (app.state.cloth.seconds ?? 0) > 0) app.run('cloth.move', { patterns: [one] });
  };
  const bend = bends.find((b) => b.along === along);
  return section(
    t('design.byHand'),
    design.tool === 'fold' && fold
      ? h(
          'div',
          null,
          field(
            t('design.foldAngle'),
            slider(app, bend?.angle ?? 180, { min: 0, max: 360, unit: '°' }, (angle, gesture) => {
              app.run('arrange.fold', { ...fold, angle, gesture }, true);
            }),
          ),
          h(
            'div',
            { class: 'row' },
            (['left', 'right'] as const).map((side) => button(t(`design.foldSide.${side}`), () => app.run('arrange.fold', { ...fold, angle: bend?.angle ?? 90, side }))),
          ),
        )
      : null,
    h('div', { class: 'row' }, button(t('design.unfold'), () => app.run('arrange.unfold', { patterns: picked }), { disabled: bends.length === 0 })),
    h(
      'div',
      { class: 'row' },
      (['over', 'under', 'side'] as const).map((how) => button(t(`design.lay.${how}`), () => lay(how), { disabled: one === undefined })),
    ),
    h('div', { class: 'row' }, button(t('design.atSeam'), () => lay('side'), { disabled: one === undefined, title: t('design.atSeamHint') })),
    h(
      'div',
      { class: 'row' },
      button(t('design.flipAcross'), () => app.run('arrange.flip', { patterns: picked }), { disabled: picked.length === 0 }),
      button(t('design.flipUpside'), () => app.run('arrange.flip', { patterns: picked, axis: 'vertical' }), { disabled: picked.length === 0 }),
    ),
    h(
      'div',
      { class: 'row' },
      button(t('design.copy'), () => copyPieces(app), { disabled: picked.length === 0, title: 'Ctrl+C' }),
      button(t('design.paste'), () => copyPaste.paste(false), { disabled: design.copied.length === 0, title: 'Ctrl+V' }),
      button(t('design.pasteMirror'), () => copyPaste.paste(true), { disabled: design.copied.length === 0, title: 'Ctrl+Shift+V' }),
    ),
    h('div', { class: 'row' }, button(t('design.swapFaces'), () => app.run('pattern.swap-faces', { patterns: picked }), { disabled: picked.length === 0 }), button(t('design.redrape'), () => app.run('cloth.redrape'), { disabled: (app.state.cloth.seconds ?? 0) === 0 })),
  );
}

export function designCard(app: App): Node[] {
  return [tools(app), garmentOptions(app), garmentLine(app), avatarOptions(app), avatarLines(app), byHand(app)].filter((x): x is HTMLElement => x !== null);
}
