# patterns-2d: how it works

Scope: creating patterns and internal geometry in the 2D window (`pattern`),
editing them (`pattern-edit`), plus the measurement calculator (`pom`).
Written from the public manual sections "2D Pattern" and "2D Pattern Edit".
Seam allowance and notches have no article in these two sections.

## Data model

- **Pattern**: a closed outline in the 2D plane. It owns internal geometry,
  baselines, an optional reference line, grain settings, and (through other
  areas) sewing, fabric, graphics, grading, POMs.
- **Outline**: an ordered loop of **segments** separated by **segment points**
  (corners). A segment is one of:
  - straight (no curve points, no handles);
  - free curve: shaped by **free curve points** lying on the segment;
  - Bézier ("AI Bezier Curve"): shaped by a pair of **handles** on its segment
    points. Bézier is an internal representation; DXF export flattens it to
    curve points.
- **Internal line / internal shape**: open polyline or closed loop inside a
  pattern, same segment types as the outline. End points have a state:
  *open* (drawn hollow) or *closed/joined* (drawn filled). A closed internal
  shape can become a **hole** and back.
- **Internal line fold**: fold mode (Uniform | Variable), fold angle 0-360
  degrees where 180 is flat, and for Variable a direction (which end carries
  the angle; the other end is flat).
- **Baseline / base shape**: guide geometry on a pattern, drawn purple. Used
  as a guide; can be traced back into internal lines, shapes or patterns.
- **Reference line**: a frozen copy of an earlier outline, kept for
  comparison. Created explicitly (Clone as Reference Line) or as a by-product
  (Replace as Pattern Outline).
- **Seamless block line**: a line that splits a pattern into closed regions
  without cutting it. Each region has its own fabric; everything else
  (information, bond/skive, geometry, arrangement) stays per pattern.
- **Draft line / draft shape** (2026.2): free construction geometry in the 2D
  window that belongs to no pattern, is never filled, may be open or closed.
  Becomes a pattern only by tracing.
- **Groups**: a group of patterns, and separately a group of internal
  lines/shapes/baselines inside patterns. First click selects the group,
  second click the member.
- **Links**:
  - *Pattern linked editing*: symmetric (mirrored) or instance (unmirrored)
    relation between two patterns. Can be removed for selected internal lines
    only, keeping the pattern link.
  - *Line link* (Link Lines): relation between outline segments of different
    patterns; has a direction flag (mirrored by default, Flip Direction makes
    it same-direction) and can optionally generate a sewing line.
  - *Half symmetry*: a pattern mirrored about one of its own edges; unfolding
    turns it into a full pattern.
- **Parametric pattern**: pattern set produced by Pattern Drafter. Keeps its
  garment type and measurement table; generated POMs are bound to it.
  Hand-editing its geometry severs the parametric link.
- **Grain**: direction (angle), orientation (One/Two/Four Way), per-colourway
  link flag, lock flag.
- **Calculator notepad entry**: an arithmetic expression over POMs and
  numbers, optionally in a folder, optionally published as a POM. It is
  recomputed only on an explicit Update.

## Tools and how they divide the work

- **Transform Pattern (A)**: whole patterns. Select (click, Shift, marquee,
  polygon lasso), move (drag, arrows), scale/rotate via a box and a pivot that
  must be activated by double-click. Its right-click menu holds
  pattern-level commands.
- **Edit Pattern (Z)**: points and segments of outlines, internal and base
  shapes, draft lines, seamless block lines. Its right-click menu is where
  most editing commands live. Overlapping candidates produce a pick list.
- **Transform Point/Segment**: box transform of a point/segment selection.
- **Edit Curve Point**, **Edit Curvature**, **Add Point/Split Line**: curve
  and point insertion tools.
- **Trace**: Line mode (selected lines to pattern / internal shape / internal
  lines / POM / seamless block line, also Cut) and Shape mode (boolean
  operations on overlapping patterns, click-to-trace closed draft areas).
- **Edit Link**: right-click menu on linked segments.
- **Creation tools**: Polygon, Rectangle, Ellipse, Spiral, Internal
  Polygon/Line, Internal Rectangle, Internal Ellipse, Seamless Blocking,
  Draft Polygon/Line, Draft Rectangle, Draft Ellipse.

## Usual workflows

1. **Draw a pattern by hand**: Polygon tool, click points, Ctrl for curve
   points, drag for Bézier, Shift for 0/45/90 guides, right-click for an exact
   segment length (and mirror creation), click the start point to close.
2. **Shape by numbers**: Rectangle/Ellipse tool, single click instead of drag,
   fill in the dialog; optional Replicate (count, interval, angle).
3. **Draft then trace** (2026.2): draw draft lines freely, clean up with the
   Edit Pattern menu, then Trace: Line mode + Trace as a Pattern (exact
   closure) or Trace as a Pattern (Close Gap) (tolerance 5 mm), or Shape mode +
   click inside a closed area. Draft stays; pattern is new.
4. **Parametric draft**: Pattern Drafter, choose type, choose measurement
   list, optionally match to avatar, type values (optionally a size table),
   Create. Later: reopen and Update / Create as New, or type a POM length
   with Edit POM.
5. **Half to full**: right-click the centre edge with Edit Pattern, Unfold (or
   Unfold Pattern Outline Only).
6. **Symmetric pair**: Transform Pattern right-click, Clone Pattern with
   Linked Editing, Symmetric Pattern (with Sewing).
7. **Split a pattern**: draw an internal line across it, right-click, Cut or
   Cut & Sew. Join two patterns: select one outline on each, Merge (or Merge
   on their sewing line).
8. **Blocking without seams**: Seamless Blocking tool from outline to outline,
   then drag fabrics from the Object Browser onto each region.
9. **Layering**: Layer Clone (Over/Under), then simulate.
10. **Boolean on patterns**: Trace in Shape mode, select overlapping patterns
    (order matters), press Trace / Fill & Trace / Trim / Slice, click to place.

## Numeric facts and defaults

- Close-gap tracing tolerance: 5 mm.
- Cut / Cut & Sew: an internal line ending less than 5 mm from the outline is
  extended to the outline first.
- Fold angle: 0-360 degrees; 180 = flat; default mode Uniform.
- Perpendicular internal line: default angle 90 degrees.
- Shift constraint while drawing: horizontal, vertical, 45 degree diagonals.
- Grain direction arrow-key step: 45 degrees with One Way, 90 degrees with Two
  or Four Way. Two Way = direction and direction+180. Four Way = direction
  and +90, +180, +270.
- Offset Pattern Outline: Total Distance = Distance x Number of Offsets.
- Pattern Drafter custom distance units: in, cm, mm (stored in the unit
  chosen, independent of the user unit setting). Built-in reference
  distances are in inches (1, 4, 5, 6).
- Hemline default: Straight Hem, for body and sleeve.
- Optimize curve points: a percentage; lower means fewer points.
- Shortcuts: A Transform Pattern, Z Edit Pattern, Ctrl+C / Ctrl+V / Ctrl+R
  copy, paste, mirror paste, Ctrl+G / Ctrl+Delete group and ungroup internal
  lines, Ctrl+Alt+A Select All Sewn, F1 or right-click during a drag for an
  exact distance, D to hold curve end points still.
- The manual gives no ranges for lengths, counts or slider values in this
  area; none are recorded.

## Dependencies on other areas

- `sewing`: Cut & Sew, Merge by sewing line, Link Lines from a sewing line,
  Add Sewing to Linking, Clone as Pattern (with Sewing), Symmetric Pattern
  (with Sewing), Layer Clone, Select All Sewn.
- `pom`: Trace as Point of Measure, Pattern Drafter generated POMs, Edit POM
  driving a parametric pattern, calculator.
- `grading`: Pattern Drafter size table, Replace carries grading, Stamp does
  not copy grading, notepad shows per-size results.
- `fabric` / `colorway`: seamless block regions, Slice picks fabric by area
  share, grain per colourway.
- `print-layout`: honours grain orientation and lock; excludes seamless
  blocked patterns.
- `gluing`: Set Sublayer (Glue) reads glue relations.
- `dart-pleat`: Dart on draft lines; dart centre point constraint when moving.
- `avatar`, `ai`: Match to Avatar Size, AI Pattern Drafter.
- `topstitch`, `puckering`, `graphic`: seamless block lines accept topstitch
  and puckering like internal lines; graphics ignore them.
- `export`: DXF export converts Bézier curves to curve points.

## What a reimplementation must get right

- **Three curve representations on one segment model** (straight, free curve
  points, Bézier handles) with lossless-looking conversions: Bézier to free
  curve adds as many curve points as needed to keep the shape; segment point
  to curve point has a shape-preserving and a plain variant; deleting all
  curve points or a handle straightens the segment.
- **Open versus joined internal end points** as explicit state, with the
  three merge flavours (onto a point, at the average, at the intersection of
  the prolonged lines) and the inverse operations (divide at a point, detach
  a segment).
- **Minimum point distance**: points closer than the minimum freeze a
  pattern; a global clean-up command must exist and import/cut must be able
  to produce such points.
- **Symmetry propagation**: edits, grouping, fold settings and seamless block
  lines mirror to the counterpart, except where the manual carves out an
  exception (fabric per block region ignores symmetry; a block line crossing
  the half-symmetry line is not mirrored; internal lines can be unlinked
  individually).
- **Data inheritance rules** in Replace / Replaced by (shape, notches,
  baselines, name, grading come from the new one; sewing, internal shapes,
  graphics, fabric, topstitch, puckering, buttons stay) and in Shape-mode
  tracing (last selected; the one before the cutter; largest area share for
  Slice fabric).
- **Point matching** in Replaced by when segment counts differ: interactive
  pairing, auto-complete when enough pairs exist, automatic pairing of
  half-symmetry centres and of open-shape end points, step undo with Delete.
- **Closed-region invariant** for seamless blocking: a block line must start
  and end on an outline or another block line; offsets are always extended;
  converting an open line is refused.
- **Outline replacement leaves traces**: Merge turns the joined edges into
  baselines; Replace as Pattern Outline leaves a reference line; Offset can
  leave internal lines where the outline was.
- **Mid-gesture numeric entry**: nearly every drag or draw accepts a
  right-click (or F1) to type the value; point moves expose X and Y
  components, segment moves only a distance.
- **Selection semantics**: tool-scoped selection (the lasso and marquee only
  pick what the active tool edits), group-then-member click, category locks
  and per-element locks, pick list for coincident elements.
- **Parametric link fragility**: direct geometry edits detach a drafted
  pattern; edits through the drafter or a POM length keep it.
- **Calculated POMs are not live**: they refresh on Update only.

## Open points in the manual

- "Reference angle" for Shift in the draft tools is not defined.
- Split by Length is described as taking a number of segments.
- Offset Pattern Outline lists corner options without a group name.
- Clone as Internal Shape, the Perpendicular Pattern Corner directions and
  the Pattern Drafter garment types are named but not described.
