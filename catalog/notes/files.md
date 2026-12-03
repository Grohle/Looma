# files: how it works

Covers `file` (native files, open/save, snapshots, plotter, garment information, auto-save),
`import`, `export`, `api` (script editor, plug-ins), `modular`, `cloud`.

## 1. Data model

### Containers

- **Project** (`.zprj`): the whole session. Holds one avatar container, one garment container,
  optional animation, the 3D environment (background, lighting, wind, camera, simulation
  settings) and any recorded 3D states. It is the auto-save format.
- **Garment** (`.zpac`): simulated 3D state, 2D patterns, seam lines, fabrics, other materials,
  trims. Can be written for a selection only (selected patterns, or patterns plus trims).
- **Pattern** (`.pacx`): 2D pieces only, no simulation data. Native only.
- **Avatar** (`.avt`): mesh, size data, pose, motion, shoes, hair, glasses, bounding volumes,
  arrangement points. Its parts also exist as stand-alone files (size, pose, hand pose, motion,
  bounding volumes, arrangement points, accessory). An encrypted variant (`.avte`) is one-way:
  it cannot be converted back; a separate permission key file unlocks it.
- **Scene and props** (`.zse`): imported stage objects plus render properties, reusable across
  garments. Scene objects have a collision flag and per-component materials.
- **Small asset files**: one per reusable thing (button, buttonhole, topstitch, puckering preset,
  fabric, physical property, print, graphic properties, trim, zipper parts, camera and render
  property files, simulation properties, custom views). The manual only says what each contains;
  where each is read or written belongs to the catalogue file of its own area.
- **User settings** (`.cfg`): preferences; loading needs a restart to take effect.

### Dependencies between avatar files

bounding volumes -> arrangement points (points sit on the volumes; volumes are tied to joints
and follow the pose). A size file needs a compatible avatar loaded first. Pose and motion can be
saved only from a rigged avatar (COLLADA with joints; motion additionally needs animation data
and OpenCOLLADA form).

### Load dialog shared by project / garment / avatar / USD / FBX / glTF

`Load Type` = Open (replace) or Add (merge). Add exposes a position on X, Y, Z. An `Object`
checklist picks which parts of the file come in; parts the file lacks are disabled. Project and
garment also have `Display Settings` (restore saved 2D/3D display state, else reset to defaults)
and project has a colorway picker. The File menu mirrors this with Import vs Import (Add).

### USD layers

A list of layers (one per created or opened USD file, plus live session layers). Exactly one is
the **authoring layer**; `Export to USD Layer` on a selection always writes there. USDZ layers
are read-only and can never be the authoring layer. Mesh and material each get a prim path the
user can name; same name at the same path overwrites, otherwise a prim is appended. Textures go
to a `Texture` folder beside the USD file.

### Modular

Two generations are documented and both must be understood:

- *Earlier Modular Mode*: **module structure** (block boxes sewn to each other) -> **block box**
  (placeholder outline of a garment part) -> **block** (patterns sewn to their block boxes).
  Blocks sharing the same block boxes are interchangeable. Files: template `.zmdr`, block
  `.zblc`, plus a configuration file per folder recording show/hide per group.
- *Modular Library (7.2)*: folder hierarchy Group -> Category -> (optional Line) -> Style ->
  Block type (+ Tag) -> Block. A Style is effectively a fit. A block can be shared between
  styles (one instance, edits propagate). Current block file `.zmod`.

### Script editor

Registered scripts (each either file-backed or a draft with no file) live in sections: Pinned,
user groups (flat, no nesting), No Group. Tabs are either the single preview tab or permanent.
Two per-document flags: unsaved edit (blue) and changed on disk by another program (red; red
wins when both apply). List, groups and tabs persist across restarts; find/replace text does not.

## 2. Workflows

**Open a project**: choose file (menu, drag onto the 3D window, or Add to Workspace from the
library) -> dialog (Load Type, Object, Colorway, Display Settings) -> OK.
Adding more colorways than exist duplicates the current colorway to pad; padded items stay
linked until unlinked (materials only, or all properties).

**Save a project with side files**: location and name -> tick Texture / DXF / PDF -> OK.

**Load a pose on a dressed avatar**: choose pose -> options -> avatar interpolates over the 30
frames before the current frame while the garment simulates -> current frame and playback range
are restored. With "Add Animation Keyframe" the result becomes a key at the current frame
(replace existing key; create a motion if none; partial pose keys only its joints; one undo).

**Recover after a crash**: on next start an Auto Save File Open prompt offers the saved project.

**3D snapshot**: F10 -> name and location -> single view or multi view (up to 10 views, layout
horizontal / vertical / box, per-view preset or custom camera) -> optional transparent
background, HTML page, per-colorway output; multi-view settings round-trip through `.mvs`.

**Turntable video**: set size, rotation axis (auto / origin / custom X,Z), direction, duration,
codec -> record -> preview window (transport buttons, split and delete on the timeline) -> save.

**Plot**: File > Plotter switches to Print Layout Mode -> choose cut reference, lines, extra
information, auto-arranged labels -> preview -> Plot (to a device) or Save (`.plt`).

**Import a 3D mesh as avatar**: OBJ / FBX / glTF / VRM / USD / COLLADA / DNA -> object type ->
scale (unit or number) -> axis conversion -> optional automatic arrangement points -> optional
align-to-ground. OBJ can also come in as trim (no collision), as garment (optionally tracing 2D
patterns from the UV map) or as morph target (needs identical topology; frame count sets speed).

**Export a garment to another DCC**: pick objects -> single vs multiple objects -> weld vs
unweld seams -> thin vs thick -> unified UVs (0-1) and texture options -> scale and axes ->
animation range -> texture path policy / zip -> optional colorways. Presets (`.json`, one per
format) store the whole dialog.

**Pattern exchange with CAD**: DXF import asks dialect (Standard / AAMA / ASTM), unit, rotation,
and handles annotations, notches, swapped cutting/sewing lines, curve point optimisation.
Export picks one grading size group, dialect, where grading goes (inside or rule file).

**Build a block (earlier mode)**: open template -> add garment -> drag patterns onto block
boxes -> sew pattern edges to box edges -> simulate -> save block (thumbnail choice).
**Build a block (7.2 library)**: create group/category/style -> add block types -> Auto Modular
Labeling -> check and correct in Modular Creator -> Save Block per type -> Add -> confirm sewing.

**Run a script**: Edit > Python Script -> open or write `.py` -> Run Script (Ctrl+Return) ->
read console.

**Omniverse live session**: add Nucleus server -> import the same USD on both sides -> session
is created in the other application -> Join Session here (its layer becomes the authoring
layer, typed Live) -> Export to USD Layer pushes changes -> Leave Session.

## 3. Numeric facts

| Fact | Value |
|---|---|
| Auto-save interval | default 10 min, minimum 5 min (was 3 / 3 before 6.0) |
| Project size threshold for the newer compression | 2 GB; above it always compressed |
| "Compressed" setting | default Off; compressed files readable from 2026.1 |
| Pose interpolation | 30 frames ending at the current frame (older: frames 0-45) |
| Pose options defaults | keyframe Off, keep shoe pose On, align to ground On; session-only memory |
| Multi-view snapshot | up to 10 views |
| Turntable duration | 1-60 s |
| OBJ sequence | one file per frame (1 s at 30 fps = 30 files) |
| glTF reflection factor extension | default 1.0; the reference product's own material default is 0.15 |
| glTF usual unit | metre |
| Alpha Myu unit | millimetre |
| Up axis | Y |
| Unified / combined UV range | 0 to 1 |
| Script file limits | `.py` only, 2 MB max; file name 255 chars max; group name 80 chars max |
| Garment information | 6 default categories, 11 available |
| Recommended plotter | Graphtec CE-6000AP, RS-232C, HP-GL, Windows only |
| MetaHuman poses | 'Default_Pose' for export (arms bent), 'Apose' for fitting |

Version gates worth encoding as feature flags: hand pose 7.1; modular library 7.2; USD file
2024.0; USD layers and Omniverse 2025.0; option presets 2025.1; DNA import 2025.2; VRM and the
APEXFiz plug-in 2026.0; DXF seam allowance auto-conversion and removal of Shrink to Fit /
Actual Size 2026.1; >2 GB projects and the script editor rewrite 2026.2.

## 4. Dependencies on other areas

- `avatar`: arrangement points, bounding volumes, fitting suit, joints, size editor, morph targets.
- `animation`: motion, cache animation, play region vs entire region, keyframes, FPS.
- `simulation`: auto-simulation after pose load; frozen blocks while editing a block;
  trims imported from OBJ do not collide; scene objects may.
- `sewing`: weld/unweld follows seam lines; modular blocks rely on segment sewing (1:1 or 1:N
  only against block boxes); notch-based modular sewing.
- `uv` and `render`: unified UV export, texture baking, fill texture seams, rendering thickness
  (thin vs thick), garment rendering style decides thickness in layer export.
- `colorway`: per-colorway snapshots and exports, colorway picker on open.
- `print-layout`: plotter and the 1:1 2D snapshot reuse its layout, line options and labels.
- `graphic`: Jeanologia washings are graphics with a classification; PNG only.
- `grading`: DXF export of one size group; rule file; non-grading point removal on AAMA import.
- `preferences`: default files, auto-save, modular access switches, plug-in registration page.
- `bom` / tech pack: BOM (XML) export; tech pack and rendering are delegated to the cloud service.

## 5. What a reimplementation must get right

1. **Open vs Add** is a first-class distinction on every loader, with per-part selection and a
   placement offset when adding. Missing parts are disabled, not hidden.
2. **Backward compatibility flags** stored in files: display settings and colorway thumbnails
   are simply unavailable for files written by older versions until re-saved.
3. **Export geometry switches are orthogonal**: object grouping, seam welding, thickness, UV
   unification. Weld can also be limited to the selected patterns.
4. **Texture path policy** on export: names only (relative), absolute path, or packed archive;
   plus "colour baked into texture" because some formats cannot carry colour and map together.
5. **Unit handling**: every importer/exporter takes either a unit or a raw scale; axis
   conversion is per-axis; importers can drop the object onto the ground.
6. **DXF dialect is explicit**, seam allowance arrives as a locked custom allowance, and the
   cutting/sewing swap must move notches when asked.
7. **Authoring-layer rule** for USD, including the cases where "Set Authoring Layer" and
   "Delete" are not offered (already authoring, USDZ, missing file / is authoring).
8. **Pose load is an animated, undoable operation**, not a snap, when a garment is present.
9. **Script editor conflict policy**: clean tabs auto-reload on outside change; saving a tab
   flagged red silently overwrites the outside change. Rename renames the file. Removing from
   the list never deletes a file. Removing a group keeps its scripts and asks nothing.
10. **Modular sewing constraint**: block box segments are sewn one at a time; add points on the
    pattern to equalise segment counts. Length mismatch against a box is harmless.
11. **Deleting a configurator category deletes its block files** (earlier mode): destructive,
    so we should at least confirm.
12. **Plug-ins are version-locked** native libraries registered with a name and a menu position;
    the scripting path (Python) is the portable one.

## 6. Gaps and oddities in the source

- The format table lists many asset extensions with contents only; no menu path.
- "Compatible File Format" is older than the USD, glTF, VRM and DNA articles and omits them.
- Several dialogs are named but their options are not listed (Import PLT, Export LXO, BOM).
- VRM dialogs are said to equal glTF 2.0 dialogs; the catalogue reuses the glTF parameter list.
- Block files are `.zblc` in the Modular Mode articles but that extension is marked deprecated
  in the format table, which names `.zmod` as current; the 7.2 article names no extension.
- Some articles of this product's manual mention the sister product's name by mistake.
