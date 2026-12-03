# Sewing, 3D arrangement and simulation: how it works

Notes for `catalog/sewing-simulation.json`, in our own words from the public
manual. "Not stated" marks a gap to settle by test or design decision.

## 1. Objects and how they relate

- **Pattern**: a 2D outline (segments between points) with internal lines and
  shapes. It has a 2D layout position and, separately, a 3D state.
- **3D state of a pattern**, three layers stored apart: the flat placement
  that mirrors the 2D layout (target of "Reset 2D Arrangement"), the arranged
  placement around the avatar before simulation (target of "Reset 3D
  Arrangement"), and the draped per-vertex shape produced by simulation.
- **Mesh**: each synchronised pattern is meshed. Type is per pattern:
  triangular (general use) or quadrangular (smooth round details such as
  collars and piping). The layout depends on outline, internal lines and
  sewing. Sub-areas of a mesh can carry local states: subdivided (Level,
  Smooth), frozen, solidified, strengthened (each with a colour; the last two
  with a Strength).
- **Sewing line (seam)**: a pair of *halves*. A half lies on an outline segment,
  an internal line or an internal shape, either as a whole segment or as a free
  stretch between two points. Cardinalities: 1:1, 1:N, M:N (grouped).
  Each half has a direction (shown as a notch). Per-seam state: active or
  inactive, visible or hidden, line type, fold angle, fold strength, tension
  (ease or stretch basis, strength, ratio), sublayer (on, direction, front or
  back), topstitch or puckering, 3D seamline (allowance direction, normal map,
  intensity %, thickness), fur trimmer (thickness, gradation).
- **Tack**: temporary two-point constraint, garment to garment or garment to
  avatar; exists in 2D and 3D at once; copy, mirror paste, symmetric duplicate.
- **Pin**: fixes mesh vertices; movable by drag or gizmo; attachable to the
  avatar; created per vertex, area, segment, internal line or whole pattern.
- **Arrangement point / bounding volume**: shells around avatar parts (neck,
  body, arm, wrist, leg) carrying named points. A pattern placed on a point
  stores: point name, shape style (flat or curved), position X and Y on the
  shell, offset from it, orientation.
- **Pattern states** (independent toggles): frozen, strengthened, deactivated
  (alone or with its seams), archived (hidden in 3D, dotted in 2D).
- **Glue object** (2026.0): bonds a secondary pattern to a base pattern over an
  area (whole shape, internal shape, or painted region). Name (`Glue_001`
  style), Strength (default 1.000), Thickness in mm (default 0.0).
- **Lacing** (2026.0): ordered holes, per-hole direction, curvature; yields an
  ordinary, editable lace pattern piece.
- **3D measures**: linear (two points), circumference (one click), volume
  (enclosing patterns plus a snapshot mesh).
- **Mask** (2026.2): hidden flag per face and per side; display and export only.

## 2. Usual workflows

### Build and drape a garment
1. Draw patterns in 2D. Edits are synchronised to 3D (automatic since 2.3.0;
   the Sync command is Ctrl+D).
2. Sew: Segment Sewing for whole segments, Free Sewing for arbitrary stretches.
   Click first half, aim at second half, pick the notch direction by moving the
   pointer, click. Shift after the first half gives 1:N; the M:N tools use
   Enter to close the M group and Enter again to close N.
3. Arrange in 3D with simulation off: show arrangement points, select a
   pattern, click a point (hover previews; symmetric partners go together).
   Refine with the gizmo, arrow keys, or the Arrangement properties.
   Alternative: Auto 3D Arrangement (7.1), which proposes placements in stages.
4. Optionally pre-fold collars, cuffs and allowances with Fold Arrangement.
5. Turn Simulate on. Pull the cloth with the mouse (Quick Pinch) to settle it.
6. Fix problems: Reverse Sewing for twisted seams, Check Sewing Length for
   mismatches, Reset 3D Arrangement when the drape went wrong.

### Other recurring flows
- **Add a piece to a draped garment**: sew it to the draped pattern in 2D,
  then Superimpose (Over / Under / Side) or Smart Arrangement, then simulate.
  Both need the piece to be sewn already.
- **Layered outfits**: drape the inner garment, Freeze it (immobile, still
  collides), drape the outer one, unfreeze. A deactivated pattern is instead
  ignored completely: cloth passes through it and simulation gets faster.
- **Stubborn folds or tangles**: Strengthen (temporary stiffness; fold-angle
  lines act more strongly), simulate, unstrengthen. For self-folding parts
  turn on Set Sublayer on the seam to order its two halves.
- **Seams that act only after draping** (jacket back vent): deactivate the
  seam (white line, greyed name in the Scene tab), drape, activate.
- **Fit check**: Strain Map (Alt+7), Global or Fabric scale; click a point for
  dominant direction, raw stretch and closeness to the limit. Tacks try a fit
  change without editing patterns.

## 3. Numeric facts stated by the manual

| Item | Value |
|------|-------|
| Fold angle | 180° flat; toward 0° folds to the front face, toward 360° to the back |
| Fold strength | 0 flattens a seam (lining joined to shell) |
| Check Sewing Length threshold | default 5 mm difference |
| Fur trimmer examples | Thickness 10 mm vs 50 mm; Gradation 0 vs 80 |
| Advanced Pinching: Falloff Distance | 1 to 500 (unit not stated) |
| Advanced Pinching: Falloff Power | -2.0 to +2.0 |
| Advanced Pinching: Falloff Shape | Bump or Linear |
| Tool-group hold time | more than 2 seconds (pinching, mesh and pin groups, display icons) |
| Strain map scale | 100% (blue, no strain) to maximum (red), 8 segments, linear gradient |
| Strain map Global example maximum | 120% |
| Strain map Force | 100% = fabric's defined limit; may exceed 100% |
| Mask brush Size | 1 to 500, default 50; `[` and `]` change it |
| Mask defaults | Type Brush, Mode Add, Enclosed Region off, Apply To Both Sides, 2D Side Front |
| Pin on segment from 2D | spreads to adjacent segments when the angle difference is under 20° |
| Linear measure with Shift | direction snaps in 45° steps |
| Volume | litres; tolerance in L or %; example 10 L ± 2 L accepts 8 to 12 L |
| Glue | Strength default 1.000; Thickness default 0.0 mm |
| Glue rotate | 45° and 90° steps, both directions |
| 3D flips | 180° rotation |
| Arrow-key nudge | step set by "3D Arrow Key Movement"; default not stated |

Shortcuts stated: Edit Sewing `B`; line type `'`; Reverse Sewing `Ctrl+B`;
Sync `Ctrl+D`; Symmetric Pinch `Ctrl+Q`; Strain Map `Alt+7`; divided gizmo
`Q`/`W`/`E`; pin `W`+click; 3D copy, paste, mirror paste `Ctrl+C`/`V`/`R`;
mask `Ctrl+Tab` and `` Ctrl+` ``; glue rotate `Ctrl+Arrow`; `Del`.

Axes (arrow-key and gizmo articles): X right (red), Y up (green), Z toward the viewer (blue).

## 4. Simulation model as the manual describes it

- Simulate is a toggle, not a one-shot. While on: gravity, collision against
  the avatar and other static objects, seams pulling their halves together.
- Three modes: Normal (default, fastest), Fitting (more detail, truer fabric
  stretch), Animation (stable, may be slower). Each on CPU or GPU, so six
  toolbar variants. GPU is described as equal to CPU in accuracy and
  collision handling. Trim collision and weight exist only on CPU.
- Starting simulation forces a sync. Editing a 2D pattern stops simulation.
- The pointer tool changes meaning with the toggle: off = rigid arrangement
  (gizmo, direct positioning), on = pinching.
- Advanced Pinching adds a weighted region: distance measured on the picked
  layer only (Surface) or through space across layers (Straight), optionally
  limited to the first picked pattern.
- The bundles hold **no** article on simulation properties (time step,
  gravity, damping, collision thickness, particle distance, layers), so
  this file cannot specify them.

## 5. Dependencies on other areas

- `pattern`, `pattern-edit`: segments, points, internal lines, symmetry.
- `avatar`: arrangement points, bounding volumes, Fitting Suit (Re-drape on
  custom avatars), surface for tacks and attached pins.
- `fabric`: physics set the strain map's stretch limit; fur materials unlock
  the fur trimmer. `topstitch`, `puckering`: assigned from seam properties.
- `display`: Mesh and Thick styles, Show/Hide Color, Show Pins, Show Sewing,
  Fit Map icons. `print-layout`: shows archived patterns, can hide pins.
- `preferences`: Divided Gizmo, grid properties, shortcut remapping.
- `export`: masked faces are omitted. `trim`: collision is CPU only.
  EveryWear hosts the Mask Mesh window and is mutually exclusive with it.

## 6. What a reimplementation must get right

1. **Seam direction.** Every half has an orientation. Parallel notches join
   start to start; crossed ones are legal but make the solver flip one
   pattern over. Reverse must exist as a cheap fix.
2. **Length mapping.** 1:1 seams with different lengths are legal and are the
   basis of ease. 1:N splits the single side into equal parts per N segment
   when totals differ; M:N splits N in proportion to M. Free sewing offers
   a snap at the equal-length point, and a typed length.
3. **Seams on internal lines**, not only outlines (pockets, plackets,
   layered pieces).
4. **Line type.** Custom Angle = dihedral target (angle + strength) across the
   seam; Turned = two layers lying flat on each other, no angle controls.
   Flipping a pattern's normal must also flip its fold angles.
5. **Sublayer.** An explicit order between the two halves, with a fixed half
   and a moving half, plus which fabric face is attached. It is a stability
   aid for self-overlapping cloth, applied at simulation time.
6. **Three placement layers** (flat, arranged, draped), each restorable.
7. **Curved placement.** Patterns on arrangement points are bent around a
   shell and keep editable shell coordinates; "reverse-arrange" flips while
   keeping curvature, plain "flip" is a rigid 180° turn; over-long pieces
   wrap spirally with a selectable winding direction.
8. **State matrix.** Frozen = immobile but collides. Deactivated = absent
   from collision and solving (with or without its seams). Strengthened =
   temporarily stiffer. Archived = hidden from 3D but kept. Pins = vertex
   fix. Each has a colour that can be hidden.
9. **Mode-dependent pointer.** Rigid move when simulation is off, pinch when
   on. Editing 2D geometry stops a running simulation. Each pattern shows
   its sync status (never, once, live) by colour.
10. **Tacks and pins live in both views**; symmetric duplicates are unlinked copies.
11. **Strain map.** Per-point stretch in warp, weft and bias; report the
    direction closest to its limit; two scales (user maximum, or per-fabric
    limit derived from fabric physics and overridable); 8 editable colours.
12. **Volume measure is a snapshot**: it never follows later edits or
    re-simulation. Target and tolerance (L or %) are stored with it.
13. **Mask is cosmetic**: separate front and back flags, omitted on export,
    ignored by simulation, "Clear All" is one undo step.
14. **Glue follows deformation** of the base piece and can be transformed
    afterwards without breaking the bond.
15. **Lacing output is a normal pattern**; curvature keeps the cord clear of cloth.

## 7. Gaps and contradictions to resolve by decision

- Auto Sewing lists bottoms as unsupported, yet gives a 6.1 rule for them.
- Menu paths differ between articles of different ages ("Sewing",
  "2D ▶ Sewing", "3D", "3D Garment").
- Free Sewing ends the first half with a click (2D) or a double click (3D).
- Alt + left drag is given both for zoom and, on a Magic Mouse, for panning.
- Flip Horizontally / Vertically: axis pairing reversed versus the names.
- Mask Mesh shortcuts appear only under the EveryWear section.
- Not stated: ranges and defaults of fold angle and strength, tension,
  seamline intensity and thickness, subdivision level; Solidify versus
  Strengthen physics; Superimpose (Side) placement; strain map Graph Types;
  lacing curvature range; toolbar location of the glue tools; where the
  sewing-length threshold is changed.
