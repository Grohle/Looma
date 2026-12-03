# Materials and display: how it works

Notes for `catalog/materials-display.json`: `emulator`, `graphic`, `colorway`,
`uv`, `display`, plus FAQ-derived entries in other areas.

## 1. Fabric emulator
### Objects
- **Swatch set**: three strips of one fabric, 220 mm x 30 mm, cut along
  weft, warp and bias.
- **Measurement record**: combined weight of the three strips, one
  thickness, and per grain direction a bending pair (Contact Distance A,
  Length B) and 3 to 5 stretch pairs (elongation, force in kgf).
- **Emulated fabric**: the physical properties computed from the record,
  saved as a `.zfab` file. A texture is added afterwards; a fabric is
  always "physical material + print".

### Workflow
Open the emulator (Fabric menu from 2026.2; earlier, the mode drop-down at
the top right); follow the pages in order with Next (weight and thickness,
bending x3, stretch x3) or jump to the last page with "Enter All Values";
Compute; save as `.zfab`.

### Numbers
- Swatch 220 x 30 mm, clamped on its 10 mm marks; 3 to 5 stretch sets each.
- Soft fabric rule (1 mm pull < 0.01 kgf): pre-load to 0.01 kgf, then read
  every 10 mm, up to 10 sections, keep only sections whose force differs
  by at least 0.02 kgf from the neighbour, enter 3 to 5 of them.
- Stiff fabric rule (1 mm pull > 0.01 kgf): read every 1 mm, 3 to 5 sections.
- Stated: about 90% accuracy, 15 to 20 minutes per fabric, 300+ library fabrics.

### Must get right
- The input model is "three directions x (bending pair + N stretch pairs)
  + weight + thickness". How it becomes stretch and bending stiffness is
  not described anywhere; that computation is ours to design and validate.
- Weight is entered for the three strips together, so areal density is
  weight / (3 x 0.22 m x 0.03 m).
- No dependency on the vendor's hardware: any equivalent measuring method
  must be able to feed the same fields.

## 2. Graphics
### Objects
- **Graphic style**: artwork image + material (print type, texture, colour,
  transparency, PBR maps) + information (name, item number, classification,
  tech-pack flag, description, custom fields) + size (width, height, Lock
  Size). Lives in the Graphic tab of the Object Browser.
- **Graphic placement (instance)**: one use of a style on a pattern, with
  position, angle, Z-offset, face (front/back/both), tile mode, Over
  Seamline, Fur Trimmer, crop, Lock Placement, per-size substitution and
  its custom measurements.
- **Custom measurement**: a named dimension from an anchor on the graphic
  to the pattern outline or a pattern point. Editable: writing its X or Y
  moves the graphic.

Editing the style changes all its placements; editing after selecting with
the Transform Graphic tool changes that one placement.

### Workflows
- Select: click; Shift+click adds; marquee in 2D; overlapping graphics
  raise a chooser.
- Move: drag (Shift = horizontal, vertical or 45°), arrow keys, or typed
  distance (right click or F1 during the move).
- Resize by gizmo in 2D only; width and height on the style; Revert to
  Original Size.
- Right-click menu: Delete, Copy/Paste/Mirror Paste, Order (2D), Rotate,
  Tile, Revert to Original Size, Flip, Lock Placement, Crop Graphic, Trace
  as Internal Shape, Custom Measurements, Duplicate to Symmetric Pattern.
- Crop: drag a frame (Shift keeps ratio, right click for exact size). The
  crop is a toggle, not destructive. A frame larger than the artwork adds
  area filled by Edge Extend Fill: Transparent (default), Edge Extend,
  Tile, Solid Color.
- Custom measurement, straight: click the pattern outline level with the
  graphic. X and Y: pick a start point on the graphic (Shift shows bounding
  box corners, midpoints, centre and image-derived points with snapping),
  then click an outline or point. "Lock to" chooses the anchor behaviour:
  Graphic Outline (default) or Pattern Outline.
- Pitch sheet: from a graphic's context menu (that graphic pre-checked) or
  File > Export > Graphics (all pre-checked); pick styles, instances,
  colorways, sizes; hide fields with the eye buttons; Download as PDF. One
  sheet per graphic and colorway.

### Must get right
- Value fields of placement measurements evaluate arithmetic (`50 + 15`,
  `100 / 2`) and apply instantly in 2D and 3D.
- Over Seamline and Per-Size Graphic exclude each other. Over Seamline
  draws nothing past a seam whose sides differ too much, and it also
  reaches double-layer pieces (pockets).
- Blend with Base Fabric pulls Normal, Displacement, Opacity, Roughness and
  Metalness from the fabric of the host pattern; other print types allow a
  per-map "same as fabric" choice.
- Fur Trimmer removes fur strands under the graphic.
- Flip is 2D only. Duplicate to Symmetric Pattern needs a symmetric pattern.
- Angle and position can be unlinked per colorway (Link All Colorways).
- Formats: JPEG, PNG, AI, PSD; transparency only from PNG and AI.

## 3. Colorways
### Objects
- **Colorway**: a named variant of the garment. One is current.
- **Item** (fabric, graphic, button, buttonhole, topstitch, puckering,
  accessory/trim): per colorway it is one of
  - *linked*: the same object in several colorways, edited once;
  - *material variant*: same item, different material (colour, texture);
  - *independent copy*: a separate item that may differ in everything.
- The Object Browser shows a colour chip per colorway on each item; a click
  on a chip switches the current colorway.

### Workflows
- Open the editor (shortcut O). Update refreshes previews from the 3D view.
- Add: new colorway from the selected one, all items as material variants.
- Add as Custom Settings: per item choose Materials, All Properties or Link.
- Dropping an item on the 3D garment asks: current colorway only / all,
  chips linked / all, chips unlinked. The answer is stored as a preference
  (User Settings > Other > Colorway); Ctrl during the drop asks again.
- Dropping onto a thumbnail in the editor affects that colorway only.
- Context menus: colorway Delete, Rename; item Unlink All Colorways, Select
  All with Same Color, Hide Other Graphics.
- Viewer mode shows thumbnails only (size slider, one or several rows).
- Save Image: all colorways as 3D garments, or the editor layout at 1x-4x.

### Must get right
- The three-level sharing model is the core. It dates from 7.3; before it
  colorways differed only by colour and texture.
- Files with colorways are not backward compatible; offer an explicit
  compatible export.

## 4. UV
### Objects
- **UV island**: the UV outline of a pattern or trim (button, zipper...).
- **UV tile**: unit square; 0-1 is the default tile, others are addressed
  by UV coordinates (multi-tile layouts are supported in baking).
- Islands shared by all colorways are "common"; trims with a per-colorway
  style have per-colorway islands.
- **Unified Map**: a per-fabric texture mapping mode (the other is Texture
  Repeat) with Repeat U and Repeat V in 0-1. Under it the Edit Texture tool
  rotates the grainline, not the image.

### Workflows
- Move UV: drag, or step by a distance (1 = one tile) with arrows.
- Auto UV Packing: Padding 0.001-0.999 of a tile, Fidelity 1-5, Fix Scale
  Ratio, Advanced Placement, target 0-1 or a chosen tile.
- Background menu: Fit All UV to 0-1 (margin as real length or as 0-1 UV
  value), Reset UV to 2D Arrangement. Pattern menu: select all with the
  same particle distance + layer + fabric, select all sewn.
- Colorway menu: select common UVs, all patterns, all trims, common trims.
- Bake Textures: square image, PNG/JPEG/PDF, area 0-1 / one tile / all
  tiles, seam fill in pixels or infinite, choice of texture types.
- UV Snapshot: square wireframe image, edge colour, optional anti-aliasing.
- UV Display: all or selected objects; all colorways overlay (faded, not
  editable, off by default and not persisted); garment and avatar toggles
  (locked while "selected objects" is on).

### Must get right
- One edit of a common island applies to all colorways; fit, reset and
  zoom act on the current colorway only.
- Overlapping islands get a red outline during a move, only with the
  all-colorways overlay on.

## 5. Display
- **Cross-section view** (2026.2): a mode with a cutting plane shown as a
  fixed-size gridded frame. Frame has Show (Shift+G), Position X/Y/Z in mm,
  Rotation X/Y/Z in degrees (0 = flat, upper side removed). Cap: None,
  Material Color, Custom Color; only closed volumes are capped (avatar,
  thick garments). The cut spans the whole garment, persists its last
  position, appears in snapshots and V-Ray renders (two render-only
  options: Affect Lights, Camera Rays Only).
- **Cameras** (2026.1): scene objects in the Scene Graph; imported and
  exported through FBX and glTF 2.0; one Main Camera; a Default Camera
  always exists and cannot be deleted.
- **Isolate selection** (2026.0, Shift+I): view-only filter frozen at
  activation; empty selection gives an empty view; does not touch Show/Hide
  flags or renders.
- **Fit maps**: stress (0-100 kPa, blue to red, eight colours), strain
  (100-120%, eight colours), fit (red can't wear, orange very tight,
  yellow tight), pressure (no scale given). They read simulation results.
- **Style lines** (Alt+0): thickness, colour, silhouette; per-object
  opt-out on internal shapes, patterns and segments.
- **Schematic render**: line-drawing mode with per-kind line visibility
  and thickness (silhouette, seam, internal, topstitch), line and garment
  colour, brightness, 2D measurement overlay (colour, text size %),
  per-topstitch Local Schematic Scale (Length, Spacing, Offset, Thickness,
  Width, Distance) and per-line Face (Front / Back / Both, default Both).
- **Custom views**: stored cameras, optionally with display state (Load
  Mode: View Only / View with Display Settings); saved and loaded as ZCMR.
- **Zoom Extents All (2D)**: frame all patterns, or recentre when empty.

## 6. From the FAQ
- Scene simulation properties (Object Browser > Scene > Environment):
  preset, time step, substeps (effective step = time step / substeps, e.g.
  0.03 / 10 = 0.003), CG stop condition (iteration count or residual),
  self-collision iterations, air damping, gravity, CPU cores (max 12),
  nonlinear switch (on for fitting), collision switches, save/open.
- Mode drop-down: Simulation, Print Layout, Emulator. Reference platform:
  4K since 4.0.0, no Linux build, little gain beyond four cores.

## 7. Dependencies on other areas
- `fabric`: material maps for graphics and baking, `.zfab`, texture formats.
- `grading`: sizes for Per-Size Graphic and the pitch sheet.
- `sewing`: Over Seamline; "select all sewn" in the UV editor.
- `topstitch`, `trim`, `button`, `zipper`: colorway items, UV islands.
- `render`: V-Ray output of the cross section. `fit`: fit-map data.
- `import`, `export`: FBX and glTF cameras, pitch-sheet PDF.
