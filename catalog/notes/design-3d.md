# design-3d: how it works

Scope: drawing and reshaping garments directly in the 3D view (`design3d`), surface and
edge details set on patterns (`details3d`), plus the neighbours these articles touch:
animation curves, view navigation, display toggles, resolution, layer and pressure,
seam folds, and two BOM sections.

## 1. Objects and how they relate

- **Avatar line (3D pen line)**: a polyline with segment points and curve points that lives on
  the avatar surface (or in free space around it). Owned by the avatar: deleting the avatar
  deletes its lines, hiding the avatar hides them. Saved in project, garment and avatar files.
  A line may carry a "flatten as straight" flag and a "hide length" flag.
- **Sketch stroke**: a freehand stroke drawn with the pencil while the camera is locked to the
  front or the back. Strokes are temporary; a conversion step turns them into avatar lines.
- **NURBS curve**: read-only curve that arrives with a file loaded as avatar type. It can be
  shown, selected (single, connected chain, all) and converted into avatar lines.
- **Garment line**: a line drawn on the dressed garment. It is stored as a baseline of the
  pattern under it and therefore appears in 2D too. From it: cut, cut and sew, copy to the
  symmetric pattern, trace or convert to an internal shape.
- **Style line edit**: no object of its own; it edits pattern outline points and segments
  through the 3D view, and sewn counterparts follow.
- **Knot**: a set of 3D curves with crossing order, optional controllers (control rigs) that
  group curve points, pairs (curve span to pattern span, with direction), slide handles, twist
  handles, one tightness value, and a tied or not-tied state. A library item (list entry or
  `.knot` file) and a placed knot are separate copies.
- **Seam rip**: a span on one sewing line, with a synchronised twin on the paired sewing line.
  Holds tear settings (active, restore on deactivation, resistance) and a fray setting block.
- **Fray span**: a span on a pattern outline or internal line, independent of sewing. Holds a
  name (`Fray_<UID>`), hidden flag, optional mirror link on symmetric patterns and its own
  fray setting block. Listed under its pattern in the scene list.
- **Fray setting block**: common values plus one sub-block per strand family: Fuzz, Loose Weft,
  Exposed Weft, Exposed Warp, and (seam rip only) Loose Warp. Serialised as a `.zfray` preset.
- **Elastic band style**: soft-trim asset with info, appearance, tension, tension sustain,
  width, weight, thickness. **Elastic band pattern**: an ordinary pattern that references a
  style and adds length and stretch direction. Legacy elastics are fabrics flagged as elastic.
- **Fill pattern**: a pattern duplicated as a second layer and sewn to the original along the
  outline. Internal lines crossing it are quilting lines (flag per line); the regions between
  them are **quilting areas**, each referencing a **Filler style** (Down or Batting) and
  holding its own weight and density.
- **Edge paint**: a span on a pattern outline referencing an **edge paint style** (name,
  colour, material type), with its own thickness and roundness. Paints of sewn layers can be
  merged into one.
- **Skive**: per line/shape record (style, face, width, depth, angle, offset, curvature) plus
  one minimum-thickness percentage per pattern.
- **Embossed region**: bound to a closed internal shape; direction, face, depth, offset,
  slope profile, curvature, resolution.
- Per-pattern values: rendering thickness and its faces, side curvature, double sided,
  bond (preset + detail), solidify strength, pressure, layer, particle distance.
- Per-line values: fold angle, fold strength, fold rendering, elastic (strength, ratio,
  length), shirring (interval, height), seam tape (extend at start and end).

## 2. Usual workflows

**Patterns from the avatar**
1. Draw closed shapes on the avatar with the pen (click per point, Ctrl for a curve point,
   click the start point or Enter to finish), or sketch freehand and convert, or convert
   imported NURBS curves.
2. Optional: symmetry mode mirrors each line across the centre line; free-space mode (P)
   places points off the surface with per-axis guide circles, D for distance to the avatar,
   Shift for a locked view with eight-direction guides.
3. Edit points, add points, mark centre lines as straight.
4. Flatten: Shift-click the closed areas, Enter. One pattern per area, sewn to its neighbours;
   Shift+Enter merges the selection into one pattern. NURBS curves inside become baselines.

**Reshape a dressed garment**: edit style line (drag points and segments), scale/move style
line (drag a segment, sewn lines follow), add style line (draw across a pattern, it is cut).
Right-click during a drag to type a dimension.

**Knot**: open dialog (avatar required) > add or pick a knot > place on the avatar > Shape tab
(sketch, curve points, controllers, crossing order) > Tying tab, Layout (pair curve spans
with pattern spans) > Adjust (tightness, slide and twist handles) > Tie (runs to 100% or
until clicked again) > optionally Save as `.knot`. Any later edit re-lays the patterns and
asks for another Tie.

**Seam rip**: mark a span on a sewing line (or batch-add over whole selected sewing lines) >
turn Activate on > simulate > pull the seam (for example by pinching) > the seam opens when
tension meets the resistance > tune fray. To close it again: tick Restore on Deactivation,
turn Activate off, simulate. Deleting the rip and simulating also closes it.

**Fray span**: pick the tool > click start and end on an outline or internal line (or type a
length) > threads grow only on that span > tune tabs or apply a preset. No simulation needed.

**Elastic band**: create with width and length, or assign a style to an existing pattern >
sew, arrange, simulate. Measured data path: converter window > sample info + at least five
elongation/force points (typed or CSV) > Convert > new style with fitted tension values.

**Fill**: Fill tool > pick patterns > place the duplicate > outlines sewn, quilting areas
created with a default Filler style > set style, weight or density per area > simulate.

**Fold a garment**: Auto: choose Tops or Bottoms > Lay Flat (or Skip to Fold) > type fold
line dimensions > Fold Garment; Unfold to retry. Manual: delete the avatar, rotate/flip,
optimise resolution, set spreading or folding physics, draw fold lines, rotate with the
gizmo, simulate.

**Layering**: give outer patterns a higher Layer than inner ones > simulate > set all back
to 0 once the order is right.

## 3. Numeric facts stated by the manual

| Item | Value |
|---|---|
| Particle distance | 0.8 to 700.0; 20 mm while working, under 5 mm to finish |
| Hi-Res defaults | particle 5 mm, collision thickness 1 mm, skin offset 0 mm, quality Complete |
| Low-Res defaults | particle 20 mm, collision thickness 2.5 mm, skin offset 3 mm, quality Normal |
| Hi/Low-Res particle tolerance | default range 5 mm to 20 mm |
| Fold angle | 0 to 360 degrees, 180 flat, toward 0 folds to the front, toward 360 to the back |
| Fold strength (internal line) | 0 to 20 |
| Layer | default 0 = off |
| Side curvature | at most 50% of fabric thickness |
| Skiving angle | up to 90 degrees; Step fixed at 90 |
| Embossing curvature | 0 to 100 %; resolution 1 to 15 rings; depth and offset always in mm |
| Knot tightness | -100 (looser) to 100 (tighter) |
| Knot slide handles | three per pair by default: both ends and the middle |
| Roll up | at most 3 turns |
| Elastic converter | at least 5 data points |
| Elastic width | values above 100 mm are flagged in red |
| Elastic weight | 0.00 when not given |
| Fill pouch for fill power test | 500 x 500 mm |
| Fray tilt | 0 outward in plane, 90 front face, -90 back face, 180 inward |
| Fray taper | 0 uniform, 1 pointed |
| Fray coverage | 100% keeps every strand |
| Fray rolling balance | -1 back, 0 even, 1 front; distribution 0 mixed, 1 patches |
| Animation key scaling | gap never below about 0.1 frame |
| Bond presets | 47, 30, 40, 32, 38-42 and 180 gsm materials (see `details3d.bond-preset`) |

Fray densities are per millimetre of edge and add up where spans overlap.

## 4. Dependencies on other areas

- **Avatar**: pen lines, sketching, knots and NURBS all need an avatar-type object; flatten
  places 2D patterns best with a native avatar.
- **Sewing**: flatten creates sewing between adjacent patterns; seam rips live on sewing
  lines; fill sews outlines; edge paint merge and Press rely on the Turned sewing type; seam
  fold angle and strength are locked for Turned sewing.
- **Simulation**: seam rips tear only while simulating; knots have their own tying run; bond,
  solidify, pressure, layer, steam, shirring, seam tape and filler thickness only show after
  simulating. Fray appearance and embossing update without simulating.
- **Pattern editing (2D)**: skiving, embossing, shirring, elastic, fold and side geometry are
  set on lines or shapes selected with the 2D pattern tools; cut and trace produce 2D
  geometry.
- **Rendering/display**: rendering thickness and side curvature need a thick-surface
  rendering style; several show/hide toggles sit in the 3D window display panels.
- **Topstitch and puckering**: fill assigns quilting presets automatically.
- **BOM**: elastic bands and fillers get their own sections with automatic quantity.
- **Export**: thick export writes side and back faces and UVs; USD export can include fray
  curves.
- **Symmetry**: fray spans, shirring, garment lines and sketching all have symmetric
  behaviour tied to symmetric patterns or the avatar centre line.

## 5. What a reimplementation must get right

1. Flatten only accepts closed regions, creates seams between neighbours automatically and
   honours straight-line flags; front and back sketches flattened together end up sewn.
2. The pencil locks the camera (zoom only) and hides the view navigator; the conversion guide
   decides where corners survive.
3. A placed knot is a copy; list, file and scene instances never alias each other. Knot data
   must survive without an avatar, while editing is refused until one is loaded.
4. Knot pairing rules: one pattern per knot, no overlapping spans, no crossing pairs; the end
   point snaps at equal lengths; click order sets direction.
5. A seam rip is confined to one sewing line, always has a synchronised twin, and stops a
   running simulation when its span is edited or deleted. A fray span never does.
6. Fray spans and seam rips share the preset format but not their values: each object owns
   its settings, a preset load resets to defaults first, and missing keys take defaults.
7. Overlapping fray spans generate independently (additive density); on internal lines growth
   is one-sided and depends on drawing direction.
8. Skiving depth is derived, not free, in Progressive and Furrow; sliders are clamped by the
   per-pattern minimum thickness, which is shared by all skives of that pattern.
9. Skiving and embossing change 3D thickness or mesh only; 2D outlines never change. Deleting
   an embossed shape must warn first.
10. Rendering thickness is visual only; collision thickness is a different value.
11. Quilting-area weight and density show a sum for multi-selection and distribute a typed
    value evenly; batting edits flip the preset to Custom.
12. Elastic width mismatch is allowed but flagged, with a one-click fix that creates a new
    style instead of resizing the pattern. Legacy and new elastics are never converted.
13. Hi/Low-Res only touches patterns inside the tolerance range, protecting small pieces.
14. Layer values are a temporary steering aid: results must persist after resetting to 0.
15. Animation graph: one drag = one undo step; scaling never merges or flips keys; untouched
    tangents must reproduce the old playback exactly.

## 6. Points where the manual is unclear

- Snapping probability of exposed weft is described in opposite senses by the two fray
  articles; the seam rip table also swaps the Weft/Warp descriptions of Activate.
- Edge paint: "several paints on one segment" versus "paints cannot overlap".
- Trace versus Convert to internal shape: the difference is not explained.
- Fray is called render-only in the 2026.1 article, yet 2026.2 adds a USD curve export.
- Tool locations are missing for Edit Fray, Edit Rip, Roll Up and the edge paint visibility
  toggle.
