# Trims: how it works

Scope: buttons, buttonholes, snap fasteners, topstitches, seam puckering, piping, binding, zippers, free-standing 3D trims and the bill of materials. Written from the public manual of the reference product, in our own words.

## 1. One pattern repeated everywhere: style and instance

Every trim family uses the same two-level model.

- A **style** lives in a per-family list in the Object Browser (Button, Buttonhole, Topstitch, Puckering, Zipper, Trim tabs). It owns shape, size, material and identification (name, item number, supplier, tech-pack flag).
- An **instance** is one placed object. It references a style and adds only local data: position, angle, face, offsets, state flags.
- Editing a style changes every instance that references it.
- Each list has the same verbs: Add, Copy, Delete, Reset, assign to the selection, assign a brand-new style to the selection. Topstitch, puckering and zipper styles can also be saved to and loaded from a file.
- Each family has a default style that new instances get. For buttons, buttonholes and puckering it cannot be deleted, and edits to it are forgotten when the program restarts.
- Topstitch, puckering and zipper styles cannot be deleted while in use.

Piping and binding are the exception: they have no style list, each one carries its own properties and points to a fabric from the fabric list.

Style files: `.sst` topstitch, `.ptp` puckering, `.zps` zipper, `.btn` registered button shape, `.sbtn` snap set, `.trm` trim.

## 2. Buttons and buttonholes

### Data model
- Button instance: host pattern, 2D position, angle, thread length (-1.00 to 1.00 cm), style, collision flag, face, number of sewing layers, active/frozen state, optional fastened partner, per-size presence flags.
- Buttonhole instance: host pattern, 2D position, angle, Z offset, bind position (percent or length), style, face, number of layers.
- Button style: thread type (Cross, Parallel, Square), width (mm or ligne), thickness, weight, material for button and optionally a separate one for the thread, "link width to fastened buttonhole" flag (2024.1).
- Buttonhole style: name, shape (preset or registered image), size, material (colour, type, opacity).
- A **group** is a row created along a line. It is selected and edited as a whole, cannot be moved, and is not preserved by copy/paste. Unlink turns it into loose instances.

### Workflows
1. Place: pick the tool, click a pattern in 2D or 3D. Buttonholes ask for the number of garment layers first. Right-click in 2D opens a numeric placement window with a live preview at the pointer.
2. Row along a line: right-click an outline or internal line (Shift-click to add segments). Two layouts: repeat from a start at a fixed interval and count, or distribute a count between start and end. Both take an offset from the line and an inset from its end.
3. Move: Select/Move Button drags in 2D or 3D; right-click during the drag opens a numeric window (distance moved, or position of the centre from the left/right/top/bottom of the outline). Buttonholes cannot leave their pattern.
4. Copy, paste, mirror paste (Ctrl+C, Ctrl+V, Ctrl+R). Right-click at the paste target opens a window with interval, count and position. Mirror paste mirrors positions only, not angle.
5. Symmetric helpers: duplicate to the symmetric pattern, or duplicate as the opposite kind (button to buttonhole and back), or convert in place.
6. Fasten: with the Fasten tool click a button then a buttonhole. The button jumps over the hole; lock icons mark the pair in 3D. Clicking a fastened item releases it and the button returns to where it was. Box selection fastens or releases many at once. Fastened items can still be moved, one alone or both together with Shift.
7. Align and distribute act on a multi-selection.
8. Per graded size: with the grading edit tool a button shows one checkbox per size. Build the largest size with the maximum count, then switch buttons off for smaller sizes. Switched-off buttons appear as markers in 2D only while that tool is active.

### Custom shapes
- Button from OBJ: units mm, under 1000 vertices recommended. Since 7.3 orientation and attach point can be fixed in the dialog (axis conversion, mesh choice for button and thread, preview). Several named sizes per shape, one marked default.
- Thread-type variants are picked by file suffix: `_Cross`, `_Parallel`, `_Square`.
- Button artwork: the default buttons ship with UV templates; a texture painted on them scales with the button.
- Buttonhole from an image: name plus picture, added to the shape list.

### Snap fasteners
- A snap style is four parts: cap + socket on one layer, stud + post on the other. Only stud and socket are placed as instances.
- A stud fastens only to the socket of the same style. Two clicks, either order; a second click on the same kind is ignored; the valid partners are highlighted after the first click.
- Style values: overall size driven by cap width (others scale in proportion), stud-socket spacing, and per-part width, thickness, weight and material. Per instance: style, face, Z offset.
- Z offset is the gap that holds the fabric between cap and socket (and stud and post). It follows fabric thickness automatically, but not fur or displacement.
- A custom set is four imported meshes (.obj or .btn) saved as one `.sbtn`; saving never overwrites an existing set.
- In the bill of materials a stud and its socket count as one unit.

## 3. Topstitch

### Data model
- Instance: host line (outline, internal line or seam line), start and end along it, style, extend-start / extend-end flags, corner mode (curved, right-angled, smooth), Z offset, flip side, stacking order, symmetric link.
- Style: type (Texture or OBJ), offset from the line, stitch count (up to five stitches in one style, 4.1.0), and per stitch: shape or preset, length in stitches per inch, space, thread thickness, stitch width where the stitch kind has one, material. Then face (front, back, both), number of parallel lines and their distance, a 3D flag and polygon optimisation for OBJ type.

### Workflows
- Three creation tools: whole segment (one click), free (two clicks anywhere on a line, right-click to type a length), seam line (same, on sewing lines). Box and lasso selection apply to many lines at once.
- The style highlighted in the list is the one applied.
- Edit tool: drag an end or the whole stitch along its line.
- Right-click: select all with same properties, assign new style, delete, add an internal line on top of it, break the symmetric link, change order.

### Numeric facts
- Stitches per inch: 4 means four stitches in an inch; 11 is quoted as usual.
- Thread thickness accepts inch, mm, cm and, since 4.0.0, Tex, Ticket, Metric (Nm) and Denier.
- Texture stitches use five PNG images with alpha, chosen by thickness band: 0.2-0.4, 0.5-0.6, 0.7-1.0, 1.0-1.5 and above 1.5 mm. All five must exist and share a folder; they are packed into the `.sst`.
- A freshly loaded custom image is about 2 cm wide until stitch width is set.
- Presets: Custom, Bartack, Buttonhole, Single, Single_Offset_0, Overlock, Pickstitch, Zigzag. Touching any value switches the preset to Custom.
- Stitch width exists only for Overlock, Zigzag, Buttonhole and Bar Tack.

### Must get right
- Offsets and distances are shown in inches by default and convert both ways with the metric unit of the user settings.
- Flip is disabled on a cutting line: the stitch always goes to the inside.
- OBJ-type stitches are hidden while simulation runs.
- Back-face stitches are not drawn in 2D.

## 4. Puckering

- Purely visual: a normal-map band along a line, shown on the 3D garment.
- Instance: host line, range along it, style, name, extend flags, both-sides flag, offset from the outline (optionally including the band width), Z offset, symmetric link.
- Style: name, material preset (Cotton, Denim, Leather, Nylon, Polyester), texture with desaturation, shadow intensity and shadow brightness, normal map with opacity (%), density (%), width (mm).
- Tools mirror topstitch: segment, free (5.1.0), seam line, edit. Box selection applies to many lines.

## 5. Piping and binding

### Piping
- A tube along garment edges or seams. Create by click, extend, double-click; a closed loop round one pattern is made by returning to the first point. Works in 3D and, since 5.2, in 2D.
- Properties: name, item number, read-only length, width, particle distance, closed ends (7.3), hidden flag, fabric.
- Edit tool drags either end. Menu: delete, refresh (re-drape), activate/deactivate, freeze/unfreeze, quad or triangle mesh, hide, show all.

### Binding
- A strip wrapped on an edge. Create by click and double-click on eligible lines (drawn dashed). Since 7.1 the strip is a pattern in the print layout.
- Type: Under, Over, Both (7.0).
- Width 1-50 mm. Length 50-200 % or an absolute value. Particle distance 4-20 mm. Extra collision thickness.
- Fabric from the fabric list; grain Bias, Warp or Custom angle.
- Optional topstitch from the topstitch list; sewing line type; extend flag (not possible where the neighbouring segments meet at more than 180 degrees).
- Menu: delete, reset arrangement (cure for unstable simulation), activate/deactivate, freeze/unfreeze, flip normal.

## 6. Zipper

### Data model
- A zipper joins two pattern edges of equal length. It owns two tape patterns (visible in 2D, sewable, editable), a chain of teeth, one or two sliders with pullers, and stoppers.
- Style: identification, function (one-way or two-way; two-way locks head-to-head or bottom-to-bottom), tooth type, gauge and component sizes.
- Chain: length, extend length and direction, one-sided collision with a face, particle distance, fold strength and angle, cloth physics.
- Hardware: size, weight, zip direction, side the slider rests on when open, material per component or per mesh.
- Slider state: puller position from 0 (bottom stopper) to 1 (top stopper), clamped by stoppers and by the other slider; a second value for the bottom slider of a two-way zipper.

### Workflows
1. Create: click and double-click along the first edge; on the second edge a marker shows the point of equal length; double-click it. Esc or Ctrl+Z cancels, Delete or Backspace steps back.
2. Edit length: drag one end, then the matching end to the marker.
3. Open or close: drag the slider with the general select tool, then simulate. With interactive zip-up (2026.2) dragging during simulation acts immediately, without remeshing.
4. Animate: key the puller position on chosen frames, then record. Values are interpolated. If two keyed sliders collide the top one wins; an unkeyed slider is pushed.
5. Slider gizmo (simulation off): one translation axis, three rotations; the puller can be rotated separately. Reset restores defaults.
6. Selection drills down by repeated clicks: all hardware, one component, one mesh.

### Must get right
- Mesh detail along a zipper is capped at 512 divisions.
- Turning interactive mode off disables and hides keys but does not delete them; undo restores keys and the recorded cache.
- Custom hardware follows strict axis conventions (slider travel along Y, teeth entering at X = 0, tooth side at Z = 0; puller attach point at the origin; teeth with the tape edge at the origin). A set can register every part plus the tape texture at once. Tooth spacing defaults to 0 mm.

## 7. Free-standing trims

- A trim style is an imported OBJ or a trim file; instances are created by dragging the style into the 3D view. Styles can be grouped.
- Style: information, scale X/Y/Z with ratio lock, weight (used by simulation), material. Instance: part names, collision flag, collision thickness, per-part material.
- Three ways to put it on the garment: direct positioning (place only), glue (one point, follows the cloth), tack (several points, possibly on different patterns; not on deactivated trims).
- Simulation applies to unglued trims only. States: active (simulation and collision), frozen (collision only), deactivated (neither). A status colour can be shown.
- Mirror paste asks whether the copy shares the style (same purchased item) or gets a new one (handed parts).
- Cloth pattern pieces can be converted into a trim.

## 8. Bill of materials

- One table per colourway listing fabrics, buttons, buttonholes, topstitches and zippers, each with a unit and a unit cost. Totals for all colourways are shown at the top.
- Costs can also be typed in each component's own properties.
- Fabric cost comes from the consumption of the print layout, so the layout must exist first.
- The table is refreshed on demand with Update.

## 9. Dependencies on other areas

- Grading: per-size presence of buttons; trims are graded with the garment.
- Sewing: seam-line tools need seam lines; zipper tapes take sewing lines.
- Fabric: piping, binding and zipper tape use fabrics and cloth physics.
- Simulation: fastening, zipping, trim collision, activate/freeze states.
- Print layout: binding strips and fabric cost.
- Animation: puller position keys live in the animation editor.
- Symmetry: duplicate to symmetric pattern, linked editing of mirrored topstitches and puckering.
- Display: per-family show/hide toggles in the 3D and 2D views.
