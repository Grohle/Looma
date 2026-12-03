# index-3: how it works

Notes for the last third of the manual's alphabetical function index (83 one-page
references across the whole product), grouped by the object each function acts on.

## Objects and how they relate

- **Pattern**: a closed 2D outline made of *segment points* joined by *segments*. A
  segment can carry *curve points* that bend it. A pattern also owns *internal lines*
  and *internal shapes*, an optional *reference line* (a frozen trace of an earlier
  outline), a *grainline* with a numeric direction, and one assigned *fabric*.
- **Pattern state flags** used by simulation: active (default), frozen, deactivated
  (pattern only), deactivated (pattern and sewing). Each has its own display colour.
- **Linked editing**: a relation between patterns. Three kinds: symmetry, symmetry with
  sewing, instance. Layer Clone creates a linked pair too.
- **Sewing line**: always a pair of halves. Each half lies on a stretch of pattern
  outline or internal line, has a start, an end and a *directional notch* (the notch
  is at the start end). A sewing line can be active, deactivated or hidden, and has
  Fold Angle and Fold Strength values.
- **Line properties**: outlines and internal lines carry Elastic and a Fold Angle.
- **Fabric item**: an entry of the Object Browser list: texture maps (colour texture,
  normal map, roughness map), material values (colour, specular colour with shininess,
  emission colour, opacity, desaturation with shadow intensity and brightness) and a
  per-fabric texture size. Patterns point to one fabric; pipings point to one too.
- **Per-pattern texture placement**: offset, gizmo scale and rotation, and grainline
  rotation are stored on the pattern, not on the fabric.
- **Colour palette**: ordered list of named swatches. One editable *custom palette*
  plus a *palette library* of loaded palette files shown as tabs.
- **Avatar extras**: measurements (basic or surface type, name, visibility), avatar
  tapes (circumference tapes on the body), attachments between a pattern line and a
  tape, joints with optional translation and rotation constraints.
- **3D line**: a line drawn on the draped garment; it can cut the pattern, cut and sew
  it, or become an internal shape. Avatar lines (drawn elsewhere) feed Flatten.
- **Trims on patterns**: puckering instances (each referring to a puckering item),
  pipings, buttons and buttonholes. Pins live on the 3D garment.
- **Custom resolution**: a named record of particle distance, additional thickness for
  collision and for rendering, avatar skin offset and simulation preset.
- **Files**: project file (garment + environment + animation), garment file `.zpac`
  (3D garment, 2D patterns, colorways, print layout, comments), measurement file
  `.mea`, palette file `.aco`.

## Workflows

### Editing a pattern outline
1. Edit Pattern: click a point or line, Shift-click to add, drag a box, or double-click
   to start a lasso (close it on its first point; only fully enclosed items count).
2. Drag to move. Shift constrains to straight or diagonal guides, Ctrl to the item's
   own slope. Right-click during the drag opens Moving Distance for a typed value.
   Arrow keys nudge.
3. Edit Curve Point: click a segment to add a curve point, drag it, or drag the segment
   to add and bend at once. Delete removes selected curve points. Right-click menu:
   Delete All Curve Point, Convert to Segment Point. The reverse conversion (segment
   point to curve point) is on the Edit Pattern right-click menu.
4. Edit Curvature: drag a line to bend it or to change an existing bend.
5. Add Point/Split Line: click to add a point; right-click a segment, Split, for the
   three numeric methods (two lines by length or ratio, by segment length with count
   and direction, uniform by count). A purple guide point previews a two-way split.

### Copy, paste, clone
- Copy a pattern or internal shape, then Paste or Mirror Paste: the copy follows the
  pointer and a click drops it (internal shapes inside a pattern). A right-click
  instead opens the Paste window: Interval, Number Of Shapes, Position (shapes only).
- Clone variants place a copy the same way but keep a link (symmetry with sewing,
  instance) or change type (internal shape). Clone as Reference Line leaves a trace.
- Layer Clone (Over/Under) copies a draped pattern, stacks the copy on the chosen side
  in 3D and sews copy and original along outlines and internal lines automatically.

### Sewing
- Free Sewing takes four clicks: start and end of each half. A blue marker shows the
  hover position and, on the second half, the point of equal length. Right-click
  during a half asks for an exact length. Esc or Ctrl+Z cancels the first half,
  Delete or Backspace the second.
- Edit Sewing: click selects (bold); overlapping seams are disambiguated by a pop-up
  list with colour chips, newest last. Drag the middle to slide, an end to resize that
  half only. Right-click menu: select by equal Fold Strength or Fold Angle, Reverse
  Sewing, Delete Sewing (removes both halves), Merge, add an outline point at the
  seam's start or end, deactivate/activate, hide/show all.
- Check Sewing Length marks seams whose halves differ: red above the built-in
  threshold, or above user thresholds by length or by ratio.

### Arranging and simulating
- Fold Arrangement: click an internal or sewing line, drag the gizmo; the line's Fold
  Angle follows unless the Sync Fold Arrangement Angle preference is off.
- Right-click menu of the Select/Move tool in 3D: Superimpose Over/Under/Side (needs a
  sewn partner), Smart Arrangement, Reverse Arrange vertically, Flip Normal, Flip
  Horizontally, Focus Zoom, pin deletion, Refresh Textures.
- Freeze / Deactivate from the pattern right-click menu change how a piece takes part
  in simulation (see the table below).
- Elastic: select lines with Edit Pattern (or a whole pattern with Transform Pattern),
  turn Elastic on, set ratio or a target length, then simulate.

### Fabric and colour
- Fabric items: Add button, dropped fabric file, or Library; Copy duplicates; Assign
  (or the pattern menu's Assign to New Fabric) creates and assigns; unused ones delete.
- Material values are edited in the Property Editor with the fabric selected. Every
  colour chip opens the same Color window (browser, RGB entry, eyedropper, palettes).
- Texture placement: Edit Texture (2D) and (3D) drag the texture, use a corner gizmo
  for scale and rotation, and rotate the grainline. Per-fabric size is typed in
  Texture Transformation.
- Normal map: either load an image (browse, drop on the browse button, or drop on an
  object and pick the map type) or raise Intensity from zero to have one generated.

### Avatar
- Basic Tape Measurement: click, move (purple line), double-click to finish. Edit
  Measurement selects one; the Measure tab edits it and saves, opens and deletes.
- Avatar tape: three clicks create a circumference tape; Attach to Avatar Tape pairs a
  pattern line with a tape (two clicks); Delete on the attached line detaches.
- Posing: Show X-Ray Joints reveals joints and the Human IK window. Drag a joint to
  move it, click it for a rotation gizmo. Choose Edit Full Body or Edit Body Part.
  Constrain icons pin a selected joint (grey, with a T or an R above it).

### 3D lines, Flatten and output
- Edit Line (3D Pattern): drag points, delete, or right-click for Cut, Cut & Sew, the
  two symmetric variants, Trace as Internal Shape, Convert to Internal Shape.
- Flatten: click the avatar shapes to extract (light blue hover, click again to
  deselect, Ctrl+A for all, Esc or Ctrl+Z to clear), then Enter.
- 3D snapshot: file name first, then the Snapshot window (Single or Multiview), Save.
- Turntable video: settings, Record, trim in the preview (Split, Delete), Save.

## Numeric facts and defaults stated by the manual

| Item | Value |
|---|---|
| Elastic Strength | default 10, also the recommended value |
| Elastic Ratio | 0 to 200; 100 % = drawn length; lower = shorter |
| Piping Particle Distance | default 1.5 mm; smaller for narrower piping |
| Check Sewing Length | flags differences above 3 mm when simply switched on |
| Arrow-key nudge (Edit Pattern) | 0.25 in per press |
| Fold Angle for a crisp fold | 0 or 360 |
| Texture rotate with Shift (3D) | steps of 45° or 90° |
| Palette display styles | 3, cycled by one button |
| Defaults | Edit UV: Automatic; avatar style: Textured Surface; Human IK: on |
| Sewing layers example | folded placket or two pieces = 2 |

Versions named: 4.1.0 snapshot with measurements and zoom-aware multiview; 4.2.0 fold
angle sync, curve-point multi-edit, maps kept when the texture is deleted; 5.0.0 random
colour style, texture size in percent, trims copied with patterns, button conversion.

Shortcuts named: F (Focus Zoom), Delete, Backspace, Ctrl+A and Enter (Flatten).

## State colours (must match, users rely on them)

| State | Colour |
|---|---|
| Frozen pattern | light blue |
| Deactivated pattern | translucent navy |
| Deactivated sewing line | white |
| Symmetry link | light blue |
| Symmetry with sewing link | blue |
| Instance link | yellow-green |
| Layer clone pair | light green |
| Patterns using the selected fabric | pink |
| Selected points/lines (lasso), piping, measurement | yellow |
| Line attached to an avatar tape | red (black when not attached) |
| Fit map: can't wear / tight / rest | red / yellow / white |
| Joints / constrained joint | yellow-green / grey |

Simulation participation:

- Frozen: does not move, still collides as a solid like the avatar.
- Deactivated (Pattern Only): does not move, no collision, its seams stay active.
- Deactivated (Pattern & Sewing): does not move, no collision, seams off.

## Dependencies on other areas

- Flatten needs the avatar-line drawing tool; Reverse Arrange assumes arrangement
  points; Superimpose and Smart Arrangement need sewing; button symmetric duplication
  needs symmetric linked editing.
- Snapshot depends on colorways (save all colorways) and on the garment-measurement
  display. Surface texture saving and OBJ/FBX/LXO export carry generated normal maps.
- Edit UV shares pattern placement with the 2D window.
- Fit Map shares its flyout with the garment rendering styles; custom resolution
  reads and writes simulation and mesh settings defined elsewhere.

## What a reimplementation must get right

1. A seam is two halves with directions; deleting one half deletes both; lengths of the
   halves are independent and a length check must exist.
2. Texture placement is split in two levels: per fabric (tile size) and per pattern
   (offset, gizmo transform, grainline). Grainline changes affect drape, not just looks.
3. Elastic ratio and segment length describe the same target: typing a segment length
   recomputes the ratio. Total Length sets the summed length of a multi-selection.
4. A fabric in use cannot be deleted, and the UI must offer the path to free it.
5. Linked editing must survive or be dropped predictably: an asymmetric 3D-line cut
   drops it, the symmetric cut keeps it.
6. Frozen pieces stay in the collision world; deactivated pieces leave it.
7. Fold Arrangement writes Fold Angle only when the sync preference is on; Flip Normal
   reverses fold angles.
8. Placement gestures are uniform: the copy follows the pointer, click drops,
   right-click asks for numbers. Keep that across patterns, shapes and buttons.
9. Button and buttonhole menu commands are unavailable while the pair is fastened.

## Gaps and oddities in the source pages

- Garment Rendering Style opens with the Fit Map description; Piping Width repeats
  the Line Length sentence; the twisted-notch advice sits under Delete Sewing.
- Edit Puckering is a 2D tool but its selection is described on the 3D garment.
- Edit Texture says scale is per fabric, then documents a per-pattern gizmo scale.
- No ranges for opacity, shininess, normal-map intensity or shadow values; capture
  fields, snapshot presets, map types and the project extension are not listed.
