# How it works: pattern information, 2D arrangement, darts and pleats, grading, POM, print layout

Notes for `catalog/patterns-info.json`, restated from the public manual.

## 1. Objects and how they relate

- **Notch**: a mark owned by one line (outline or internal line) at a position
  along it: name, shape (T, V, I, L, U, Box), angle (Perpendicular or Custom),
  length, flip, lock (Start/End reference); for corner notches a direction
  (Point (Center), Segment 1, Segment 2) and a placement in the seam allowance.
  A notch on a point can be linked to that point.
- **Wedge notch**: a shape cut into the outline (footwear, leather goods). The
  pattern keeps that original outline beside the flattened one with notches.
- **Seam allowance**: per outline line (and per point for corners). Width,
  optional hem allowance, end shapes (Seam Type: Start, End, Intersection) and
  a Corner Type per point. Per pattern: Custom on/off and Lock.
- **Annotation**: text placed on a pattern, with orientation, font size,
  colour, rotation, and an optional link to a line or point (then optionally
  Follow Path and a side). The pattern name is editable the same way.
- **Pattern symbol**: instruction mark on one line segment; default Place on Fold 1.
- **Pattern information row**: Item No., thumbnail, Name, Type, Fabric, Grainline,
  Shrinkage (H, V), Mirror, Cut Amount, Description, Stage, saved versions.
- **Dart**: either an internal dart (a shape inside the pattern, four
  half-dimensions from its centre) or a segment dart on the outline (two legs
  grouped and equal, a tip, a fold direction, optional blending and cap).
- **Pleat**: extra width inserted along a reference line plus internal fold
  lines with fold angles; pleat sewing works in units of three segments.
- **Size group**: ordered sizes with one base size; assigned to patterns. Each
  graded point stores a per-size X/Y displacement from the base size. Points
  are grade points (own rule, green halo) or non-grade points (interpolated).
- **POM** (point of measure): a stored ruler: polyline through clicked points,
  path along outline/internal lines (may span two patterns), traced segments,
  or X/Y distance. Filed in a folder; length per graded size; 3D Length.
- **Marker** (print layout): per fabric, a roll of given width; placed copies
  of patterns (sizes × quantities × colorways), nesting groups, buffers.

## 2. Usual workflows

### Notches
1. Notch tool, point at the outline: notch appears, properties open. Or
   right-click the outline for the split dialog: two-part split by length or
   ratio, repeat by segment length, or uniform split into N parts.
2. Click selects (yellow), Ctrl+A selects all, drag slides, right-click while
   dragging asks for an exact Distance Moved, Delete removes.
3. Add Notch on a point (Edit Pattern / Edit Curve Point); Add Point to Notch
   makes a straight point at the notch.

### Wedge to flat and back
1. Select a pattern (Transform Pattern) or points/lines (Edit Pattern).
2. Flat Notch (Auto) finds small clear wedges; (Selected) flattens exactly the
   chosen points. Each wedge becomes a straight line with a notch at its centre.
3. Convert to Wedge Notch splits that line and restores the wedge.

### Seam allowance and hem
1. Seam Allowance tool, click an outline: grey allowance appears; select a
   line or point and set Width and end/corner types.
2. For a turned hem: type Hem Allowance on the hem line, press Enter; corners
   become Turnback; optionally tick Ironing; simulate.
3. Custom Seam Allowance on gives free editing; F4 re-derives from the outline.

### Darts
- Internal: Dart tool, drag, or click once for the Create Dart dialog.
- On the outline: Edit Pattern, right-click a point, Add Dart, fill the dialog.
  Drag the tip later (snaps to an arc of the original length).
- Rotate Dart: select both legs, pick the new opening on the outline, pick the
  pivot on the old centreline, swing, then set the new length. Clicking another
  dart instead transfers into it, pivoting at the crossing of the centrelines.
- Convert Dart to Outline ungroups the legs; Edit Dart regroups and equalises.

### Fullness and pleats
- Fullness (Point): draw or pick a slash line, click the side to rotate, move
  or type distance and angle. D keeps the original curvature.
- Fullness (Line): fullness line, slash line, then Direction and Length.
- Pleats: reference line, side, dialog (type, count, depth, interval, notches,
  direction, fold angles). Pleats Fold sets fold angles on existing internal
  lines. Pleats Sewing: stroke on the receiving seam, then on the pleat edge.

### Grading
1. Grading tab: add a size group, add sizes (Add Size appends larger ones,
   Insert 1 Size Above inserts elsewhere), or open a RUL rule file.
2. Select patterns, Assign to Selected Pattern.
3. Edit Grading tool: tick the size to work on, click a point or outline, enter
   Distance (from base) or Offset (between sizes), or drag / use arrow keys.
4. Check with Stack, graded line lengths, the floating table.
5. Notches: Ratio, Fixed, or Fixed Start Point with a per-size Distance Chart.
   Graphics and trims use the same tool (trims: placement only).
6. Pair tab: attach an avatar or avatar size to each size combination.

### POM
1. Point of Measure tool, choose a mode (P cycles Point, Along, Select); click
   the path; double-click or Enter finishes; Backspace/Esc/Ctrl+Z cancel.
2. The POM appears in the POM tab; organise in folders by drag and drop.
3. Edit Point of Measure moves points or segments; right-click to delete,
   include/exclude from total, swap base point, or change Measure As.

### Print layout
1. Switch to Print Layout mode; choose marker orientation; set Sync with
   Simulation before nesting.
2. Nest Setting: sizes and quantities, colorways, grain rule, tolerance,
   buffers, preferred outline, fabric width, marker length.
3. Hold the Nest tool to pick mode (Sample or Costing) and scope (all fabrics
   or current fabric); click to run; Stop Nesting at any time.
4. Adjust by hand (drag, Align, Distribute, Manual Nesting), group pieces that
   must stay together, Auto-Arrange Labels, then Snapshot.

## 3. Numeric facts stated by the manual

| Fact | Value |
|---|---|
| Seam allowance texture opacity | 0 to 100, default 60 |
| Hem Allowance default | 0.0 (no hem); field shown as Width (mm) |
| Hem total width | seam allowance + hem allowance (10 mm + 20 mm = 30 mm) |
| Notch split, Number of Segments default | 2 |
| Rotate presets | 45° and 90°, clockwise and counterclockwise |
| Pleat fold line colours | yellow = outside fold, 0°; light blue = inside fold, 360°; none = 180° |
| Pleat sewing unit | every 3 segments make one pleat |
| Dart angle after Convert Dart to Outline | outer angle = 360° − inner angle |
| Graded notch warning | highlighted when under 1 mm from a sewing line end |
| Auto Fitting recommended Particle Distance | 20 mm |
| Grain Direction; nesting modes | 1-way, 2-way (180°), 4-way (90° steps); Sample (Default), Costing (Estimate) |
| Defaults | One Bundle One Direction OFF; Rotation Tolerance None; Sync with Simulation ON |
| Snapshot line styles | Solid Line (default), Dotted Line, Dashed Line |
| POM guidelines with Shift | vertical, horizontal, 45° |
| Project file size limit | 2 GB per .zprj |
| Seam Type options | Start 3, End 3, Intersection 6 (8 from 2026.1); Corner Type 8 |

Shortcuts: Ctrl+A (all notches), Delete, Ctrl+Enter (finish annotation), F4
(refresh custom seam allowance), Z (Edit Pattern), Enter (finish walk or POM),
P (cycle POM modes), D (keep curvature in Fullness; move only selected POM
points), Shift+Z (line lengths), Ctrl+Shift+Z (graded length vs difference).

Versions: Pattern Information 2026.0; flat/wedge notch, Convert Dart to
Outline and pair size dropdowns 2026.2; hem allowance after 2026.1; Pattern
Dimension removed 2026.1; POM folders and trim grading 2024.2; Match
Measurement 7.3; walk options 6.1; Add Dart with Fullness 5.2.

## 4. Dependencies on other areas

- **Sewing**: pleats sew automatically if the edge was sewn; graded notches
  stay synced with sewing lines; hems are sewn by the program.
- **Simulation**: hem folding and Ironing act on Simulate; sublayer order
  stabilises layered garments; Auto Fitting needs a draped garment.
- **Fabric**: shrinkage in the information table and in nesting comes from the
  fabric; roll width, position and description are fabric properties; texture
  shows through seam allowances.
- **Graphics and trims**: graded with the grading tool; graphic Lock Aspect
  Ratio is shared with the graphic's own property.
- **Avatar**: Auto Fitting (own avatars, or custom with a Fitting Suit); pairing.
- **Import/export**: DXF export always writes the wedge outline; notch grading
  mode Fixed can be set on DXF import; RUL rule files; CSV export of the
  information table; marker snapshot image.
- **Preferences**: default notch shape and length (User Settings ▶ 2D), seam
  allowance texture opacity (User Interface ▶ Appearance). Linked editing
  (symmetry) fixes Mirror to Horizontal and sets Cut Amount.

## 5. What a reimplementation must get right

1. A notch is parametric on its line. Store position so that Ratio, Fixed and
   Fixed Start Point grading can all be derived; keep it valid when the line is
   edited, and honour Lock with its Start/End reference.
2. Notches must be mirrored into the seam allowance; a corner notch shows in
   one of the two allowances only.
3. Flattening a wedge must be reversible and must not lose the wedge outline:
   export and nesting (Pattern Outline or Shrinkage) use the original.
4. Seam allowance is derived geometry by default (regenerated on each outline
   edit); with Custom on it is independent and refreshed on demand (F4).
5. Hem allowance rules: only between corners of type Extension, Perpendicular
   or Turnback; never on two adjacent lines; single fold; same fabric; one hem
   per pattern, not joined across patterns; value propagates along the
   connected lines of the hem; 0 removes it.
6. Linked annotations follow their parent line through every transformation;
   the link indicator shows only when selected or when the tool is active.
7. Segment darts keep legs grouped and equal; rotation is offered only when
   both legs are exactly equal and leaves a baseline on the rotated dart.
   Dragging the tip recomputes adjacent segment lengths and shapes.
8. Slash-and-spread and pleats must carry internal lines along with the moved
   part of the pattern.
9. Grading: base size is always 0 and read-only; Offset "All" sets equal
   steps; Maintain Grading Relation shifts all later sizes; non-grade points
   interpolate between grade points; multi-cell entry accepts a value or a
   relative operator applied per cell; fields evaluate arithmetic.
10. POM: Along mode across two patterns excludes the dotted link from the
    length and yields one measurement; Add Point only on point-to-point POMs
    and on the topmost (latest) where they overlap; POMs follow the lines they
    intersect; lengths are reported per graded size.
11. Nesting: iterative and interruptible with a usable partial result; groups
    move as rigid units and propagate to other sizes; buffers rotate with the
    piece and bind both automatic and manual nesting; Individual tolerance is
    inherited by graded and bulk copies; all settings persist in the project.
12. Sync with Simulation off must fully decouple marker placement from
    grainline and texture, disable texture display and texture matching, and
    make Reset Default Arrangement restore the original grainline.
13. Marker orientation swap must preserve placement and grainline alignment.
14. The print-layout tape measure is single-instance: a new start clears it.

## 6. Gaps in the source

Option names shown only as icons are missing (seam and corner types, annotation
Orientation, Keep Line Length, full Preferred Outline list); the Edit Grading
variants and the Walk Pattern options are named only; guides are download links.
