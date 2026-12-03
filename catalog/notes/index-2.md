# index-2: how it works

Notes for the second third of the alphabetical function index (85 reference
pages across the whole product), grouped by the objects they touch.

## 1. Data model seen through these pages

- **Pattern**: closed outline made of points and segments (a segment is the
  stretch between two points; points may be straight or curve points).
  A pattern owns internal lines / internal shapes, baselines, notches,
  pattern symbols, seam allowances, seam tapes, graphics, puckering and
  topstitch lines. It has one 2D placement and one 3D placement.
- **Per-pattern simulation properties** (Property Editor ▶ Simulation
  Properties): Particle Distance, Layer, Pressure, plus Solidify (toggle +
  Strengthen value) and the transient Strengthen state.
- **Internal line / shape**: open or closed polyline inside a pattern. Source
  for Cut, Cut & Sew, Extend/Trim, Offset as Internal Line, slash lines,
  seam allowance, notches, symbols, piping and zippers.
- **Baseline**: reference line on a pattern. Lines drawn on the 3D garment
  land on the 2D pattern as baselines; Trace turns baselines into internal
  lines, shapes or patterns.
- **Notch**: point attached to an outline or internal line at a position
  along it, with Name, Type, Angle (Perpendicular | Custom), Direction (corner
  only), Flip, Length. Drawn a second time on the seam allowance edge.
- **Seam allowance**: belongs to one segment; has Width and a Seam Type for
  Start, End or Intersection (3, 3 and 6 shapes).
- **Sewing line pair**: two lines with a direction mark each. M:N seams are a
  linked group of M lines against N lines.
- **Style items in the Object Browser**: topstitch items and puckering items
  are shared definitions; lines on patterns are *assigned* to an item.
  Default_Topstitch is permanent. Topstitch items save to `.sst`.
- **Zipper**: two halves, each along an outline or internal line, plus a tape
  object and a slider object with separate property sets.
- **Sublayer relation**: directed pair of patterns with a sign (+ / -).
- **Avatar annotations**: measurements (basic and surface circumference,
  surface tape, height), avatar tapes, 3D lines; one visibility toggle each.
- **Render configuration**: three property sheets (Image/Video, Light,
  Render); the first two can be saved to and loaded from files.

## 2. Selection and the two main 2D tools

- Transform Pattern works on whole patterns: click, box, lasso. Edit Pattern
  works on points and segments; double click on a point or segment takes the
  whole pattern.
- Colours: hover light blue, selection yellow, linked symmetric pair light
  blue, Layer != 0 neon green, strengthened orange, locked grey, seam tape
  orange, selected topstitch line pink, mesh selection yellow-green.
- Box and lasso take only patterns that are *fully* enclosed.
- Lasso: double click on empty 2D space, click corners, click the first
  corner again to close.
- Shift adds to a selection. Click on empty space clears it.
- Ctrl+A is tool dependent: patterns (both windows), sewing lines under Edit
  Sewing, buttons under Select/Move Button, pattern symbols under the symbol
  tool.
- Most editing commands are right-click items whose availability depends on
  the active tool and on what was clicked (point, segment, internal line,
  pattern, empty space). A reimplementation needs that context matrix:
  - Edit Pattern on a point: Add Dart.
  - Edit Pattern on a segment: Split, Change Length, Offset Pattern Outline,
    Unfold, Delete Line; on selected dart segments: Edit Dart.
  - Transform/Edit Pattern on a pattern: Offset Pattern Outline, Lock Pattern,
    Clone with Linked Editing – Symmetry, Strengthen, Solidify, Select All
    with Same Property.
  - Transform/Edit Pattern (and Trace) on an internal line: Cut, Cut & Sew,
    Extend/Trim to Pattern Outline, Extend/Trim & Add Point, Offset as
    Internal Line.
  - Empty 2D space: Lock All Patterns, Lock All Internal Lines, Unlock All
    Pattern Outlines, Show Seam Allowance, Show Reference Line; with Edit
    Curve Point: Optimize All Curve Points.
  - Empty 3D space: Zoom Extents All, Hide/Show All 3D Patterns, Show All
    Piping. On a 3D pattern: Hide 3D Pattern, Reset 3D/2D Arrangement
    (Selected). On an avatar: Hide Avatar.

## 3. Drawing conventions shared by the point-by-point tools

Polygon, Internal Polygon/Line, Line (3D Pattern), avatar tape and the
measurement tools use the same grammar:

- click adds a point; clicking the first point closes a shape; double click
  ends an open line;
- Ctrl+click adds a free curve point; click-and-drag adds a Bézier point;
- Shift constrains to straight/diagonal guide directions;
- a right click after a click opens a small numeric window (Length, and
  Position for internal lines);
- Delete removes the last point; Esc or Ctrl+Z cancels the whole drawing.

"Right click while dragging opens a numeric window" is a general pattern:
Moving Distance (notch), Transform (pattern scale: Percentage, Dimension),
Spread (slash and spread: Distance, Angle).

## 4. Numeric facts

| Item | Value |
|---|---|
| Arrow-key nudge of a pattern | 1 cm per press |
| Sewing length difference warning | shown in red above 1 mm |
| Particle Distance default | 20 (mm); manual's quality suggestion 5 |
| Low-Res targets | particle 20 mm (tolerance default 5-20 mm), add'l collision thickness 2.5 mm, skin offset 3 mm, quality Normal |
| Hi-Res targets | particle 5 mm, add'l collision thickness 1 mm, skin offset 0 mm, quality Complete (Nonlinear) |
| Pressure example | outer pattern 10, inner pattern -10 (equal magnitude) |
| Render noise threshold | default 0.01, range 0.001-0.015 |
| Render light intensity | default 1.00, range 0.00-4.00 |
| Rectangle lights; environment maps | at most 3; 6 supplied |
| Topstitch layers per item | at most 5 |
| Topstitch presets | Custom, Bartack, Buttonhole, Overlock, Pickstitch, Single, Single_Offset_0, Zigzag |
| Thread thickness units | Tex, Ticket, Metric (Nm), Denier, Millimeter |
| Puckering presets; seam type shapes | 5; 3 for Start, 3 for End, 6 for Intersection |
| Notch split ratio; outline offset | Line 1 + Line 2 = 100%; Total Distance = Distance x Number of Offsets |
| Toolbar child menus | open after holding the parent button more than 2 s |
| Shortcuts | Strengthen Ctrl+H (Mac Ctrl+L from 5.0.0); Select All Ctrl+A |

## 5. Workflows

**Zipper.** Zipper tool in 3D; lines turn dashed. Click, trace, double click
for half one; same for half two (a blue dot shows the first half's length).
Tape and slider appear; slider at the drawing start. Simulate to close. To
open part-way: simulation off, Select/Move, drag the slider (grey preview),
simulate. Both halves must run the same way, otherwise Reverse one half.

**Layering.** Either give patterns Layer numbers (higher = further out),
simulate, then set all back to 0; or use Set Sublayer to declare pairwise
order (arrow with + / -, click the sign to flip, Delete to remove).

**Inflating.** Pressure +v on the outer pattern, -v on the inner; simulate.

**Quality switch.** Work in low resolution, finish with Hi-Res Garment. Both
rewrite particle distance, collision thickness, skin offset and simulation
preset, each with a tolerance range and an on/off box; applied on simulate.

**Half pattern.** Unfold on the fold segment (one pattern) or Clone with
Linked Editing – Symmetry (two linked patterns).

**Slash and spread.** Draw a slash line outline-to-outline (or reuse a
baseline / internal line), click the side to turn, move or type Distance /
Angle. Pivot is the slash line's start point.

**Press.** Press tool, click the pattern to flatten (it hides), click the
pattern it is sewn to (first reappears), simulate. Since 4.1.0 the sewing
lines of the pressed pattern become type Turned.

**Render.** Open the Render window (stopped by default) ▶ Interactive Render
for a live preview ▶ set the three property sheets ▶ Final Render writes to
the configured path. The preview can be copied or saved at any time.

**Topstitch styling.** Add or copy an item, edit it, select a line with Edit
Topstitch, press Assign; or right click the line ▶ Assign to New Topstitch.

**DXF in.** Load Type (open/add), Scale (Auto Scale), Rotation, five options
(annotations, auto-trace, swap cutting/sewing line, auto distribute, optimize
curve points); preview since 2026.2.

## 6. Dependencies on other areas

- Simulation: Layer, Sublayer, Pressure, Particle Distance, Solidify,
  Strengthen, Press, Seam Taping, zipper fastening and low/hi-res only show
  their effect after the simulation runs.
- Display: the fit maps (Stress = force along the grain per area, blue to
  red; Strain = stretch, green to red) and the avatar toggles live in the
  3D window's vertical toggle menu (avatar group = 2nd icon, maps = 3rd).
- Preferences: notch display type decides whether Notch Length is editable;
  the default thread thickness unit feeds the topstitch editor.
- Colorway and Custom View: the renderer can output every colorway in one
  run, and a still can use a stored custom view.
- Print Layout shares the seam allowance toggle; Show UV Guide frames the UV
  area in the 2D window before export.
- Segment sewing can stop at notches (4.1.0) without adding points; zipper
  thickness shows only in the Thick Textured Surface rendering style.

## 7. What a reimplementation must get right

1. Selection is context sensitive and the context menu is the main command
   surface; the tool + target matrix in section 2 is part of the contract.
2. "Fully enclosed" rule for box and lasso selection of patterns.
3. Notches are positioned along their line (by ratio, length or count) and
   are repeated on the seam allowance edge.
4. Offset Pattern Outline has two scopes with different live options:
   segment (Extend Side Segments) and whole pattern (three corner styles).
5. Split and the notch placement window share three modes: two lines by
   ratio or length, repeated length with direction, uniform count.
6. Style items are shared, reference-counted objects: a used topstitch item
   cannot be deleted; the default one never.
7. Display toggles are stateful and start visible (seam allowance, reference
   line, 2D textures); the first use hides.
8. Low/Hi-Res only touch items whose current value is inside the tolerance
   range, per setting, and each setting can be skipped.
9. Interactive render mirrors the 3D view only while running; settings are
   fully honoured only by the final render.
10. Strengthen is temporary and toggled by one shortcut; Solidify is a stored
    property with a strength value.

## 8. Unclear or inconsistent in the source

- Sublayer: one passage puts the first pattern clicked on top, another says
  the initial "+" puts the second pattern above the first.
- Seam Type: Start and End have the same enabling rule; shapes are not named.
- Rectangle Light is called "point lights" yet has width and height.
- Interactive Render and the zipper context menu are placed on the 2D
  toolbar / 2D window, against the rest of their own pages.
- Zoom Extents All (3D) shows all patterns "without changing the view".
- Not enumerated: Notch Type, symbol Line Type, OBJ Object Type, tape presets.
