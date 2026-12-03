# System: how it works

Notes for the `system` catalogue file: application shell, display toggles,
preferences, installation and the account-side FAQ. Written from the public
manual of the reference product, in our own words.

## 1. Objects and how they relate

**Shell.** One main window with a menu bar (top left), a mode switch, a
library button and a feature-search icon (top right), two work windows (2D
and 3D), and dockable panels: Object Browser, Property Editor, History,
Library. Layout buttons at the lower right swap preset 2D/3D arrangements.

**Mode.** Exactly one workspace mode is active: Simulation (draft in 2D,
drape in 3D), Print Layout (place patterns on printed fabric, consumption,
printable layouts) or Emulator (enter measured fabric values). A preference
picks the mode used at start-up.

**Selection drives the inspector.** The Property Editor has no content of its
own: it shows the properties of the current selection (pattern, internal
shape, sewing line, stitch, sewing style, fabric, button, buttonhole, avatar)
or, on request, a scene-wide page (simulation, wind, 2D window/grid, 3D render
properties). The Object Browser is a second way to select: a Scene tree in
creation order plus one tab per resource kind (Fabric, Graphic, Fastener,
Topstitch, Puckering, Edge Paint, Trim, Soft Trim, Filler, Grading, POM).
Arrow keys walk the Scene tree and the windows and inspector follow.

**Display state per window.** Each work window owns a column of toggle icons:
- 3D: render mode (Default / Quality, plus Schematic), show/hide switches
  grouped as garment, trim, avatar and environment, one garment rendering
  style, optional overlays (wireframe, knitwear, fur), one fit map, one
  avatar style.
- 2D: show/hide switches grouped as sewing, pattern and information, one
  pattern fill style, the fit-map overlay, and four lock switches (outlines,
  internal lines, baselines, guidelines).
The manual presents rendering styles and fit maps as alternatives (treat them
as one-of-many choices) and show/hide switches as independent booleans. None
of this changes the garment data.

**3D render properties (2026.2).** A scene-level record stored in the project
file: transparency sorting (one boolean for Default mode, one for Quality
mode), background (colour, picture or texture, with keep-proportions), floor
grid (visible, brightness), 3D arrow-key step, and the viewport lights (an
environment light with intensity and angle, a directional light with colour).
It can be saved and loaded as a `.3rp` preset. It is separate from the
offline renderer's properties.

**Wind controller.** A scene object under Scene ▶ Environment ▶ Wind; several
may exist. Fields: name, active, unlimited bound, type (Spherical / Planar),
strength, decay 0 to 100, frequency in seconds, turbulence, position. With
unlimited bound off, a scale gizmo sizes the affected region.

**Ground.** Part of the simulation properties: collision on/off and height.

**Guides in 2D.** Rulers (own unit, movable origin), guidelines (horizontal,
vertical, or along two points; lockable; offset copies), the grid (visible,
spacing, adaptive spacing, snap) and the 2D arrow-key step.

**Preferences.** A User Settings dialog with pages Shortcuts, Graphic
Options, View Control, User Interface, 3D, Default Files and Others, plus a
few switches in the menu itself (language, smart guide, snap to pattern,
gizmo axes, grid properties). Preferences are per user and are kept apart
from the project.

**Toolbars.** Per-window toolbars (2D, 3D, Print Layout, UV Editor, Render)
made of groups of tools; a group shows its first tool. A layout is a preset
(four built in, plus user presets) and can be exported as a JSON tool-set
file.

**Library.** Assets in five categories (Garment, Avatar, Fabric, Trim,
Scene) from four origins: built-in, community marketplace, linked cloud
account, and user folders (custom library tabs).

**History.** A list of work steps plus named 3D states.

## 2. Usual workflows

1. *Repeat a command on several targets.* Run a one-shot command once, select the next target, press Shift+R. The Edit menu names the stored command.
2. *Find a command.* Type its name in the feature search and click the result, or right-click an object and use the context menu's category tabs or search box.
3. *Customise a toolbar.* Right-click the toolbar ▶ Group Tools; pick the toolbar; drag tools within, between or out of groups; hide unused ones; OK. Save a preset or a JSON file before Reset to Default, which cannot be undone.
4. *Review transparency without slowing simulation.* In the 3D render properties set transparent-object rendering Off for Default and On for Quality; flip the Quality Render toggle when inspecting.
5. *Lay out with guides.* Show rulers; drag a guideline out of a ruler (Ctrl flips its direction) or create one along a segment; right-click while dragging to type a distance; lock guidelines when done.
6. *Blow wind on a garment.* Show wind controllers; click one; set type and strength; optionally turn off unlimited bound and size the region with the scale gizmo; start simulation.
7. *Return to an earlier 3D state.* History ▶ double-click the state ▶ confirm; the current history is discarded.
8. *Apply an update.* The download runs in the background after start-up; a tray or menu-bar icon offers Restart Now, or the update is applied when the program is next closed.
9. *Recover a broken layout.* Others ▶ Reset Window Layout and Dialog Positions, restart; Undo after the restart restores the old layout.

## 3. Numeric facts and defaults

| Item | Value |
|---|---|
| Units | Millimeter, Centimeter, Inch; 1 to 5 decimals per unit |
| Repeat last action | Shift+R, one remembered command |
| Library window | Y |
| Grid properties | F12 |
| 3D window pixel size | F9 |
| Focus on selection (2D and 3D) | F |
| 3D views | 2 front, 8 back, 6 left, 4 right, 5 top, 0 bottom, 3 three-quarter left, 1 three-quarter right |
| 3D zoom by keyboard | + and - (held) |
| 3D show/hide | Shift+C garment, Shift+S seam lines, Shift+A avatar, Shift+F arrangement points, Shift+X joints |
| 3D garment styles | Alt+1 thick textured, Alt+2 textured, Alt+3 thick monochrome, Alt+4 monochrome, Alt+5 translucent, Alt+W random colour, Alt+9 wireframe |
| Fit maps | Alt+6 stress (kPa), Alt+7 strain (%, 100% = no strain), Alt+8 fit |
| Divided gizmo | Q select, W move, E rotate; Pin moves from W to P |
| Tool groups | Tab next, Shift+Tab previous, Shift+Esc first |
| Auto-save interval | default 10 min; save waits for a pause of about 30 s; forced after twice the interval |
| Wind decay | 0 to 100 (0 = never weakens); frequency 0 = steady |
| Snap to pattern | on by default |
| Adaptive grid spacing | on by default |
| Simulation speed guideline | 25 to 30 FPS on the default garment |
| Particle distance | default 20 |
| PDF / 2D snapshot export | default 127 ppi; above 200 ppi may fail |
| Texture size guideline | above 4000 x 4000 px may be slow |
| Noise threshold (offline render) | default 0.05, practical floor about 0.001 |
| Max render time | up to 100 min |
| Languages | Chinese, English, French, Italian, Japanese, Korean, Portuguese, Spanish, Taiwanese, Vietnamese |

Reference system requirements (2026.2): 16 GB RAM minimum, 64 GB advised;
SSD with 10 GB free (20 GB advised); 1920x1080 display; 3-button mouse;
GPU with Vulkan 1.3; Windows 11 24H2 or macOS 15 on Apple silicon. Not
supported: Linux, ARM Windows, 32-bit systems, virtual machines, mobile.

## 4. Dependencies on other areas

- `display` / `fit`: this file records the toggle icons; the meaning of fit
  maps, knitwear and fur display belongs to those areas.
- `simulation`: ground, wind, simulation presets (Normal, Fitting,
  Animation), CPU or GPU solver, particle distance.
- `render`: Quality Render and the 3D render properties are real-time only;
  engine choice, noise threshold and time limit belong to the offline
  renderer and are listed here only because the troubleshooting article
  defines them.
- `guide`, `pattern-edit`: rulers, guidelines, smart guide, snapping and
  arrow-key moves act on 2D editing tools.
- `arrangement3d`, `avatar`: arrangement-point size and shape defaults,
  gizmo types, joints display.
- `file`: default files (project, fabric PSP, simulation MSTP, palette ACO,
  avatar permission AVTP/APF), thumbnails, auto-save, `.3rp`, tool-set JSON.
- `import`: Illustrator/PDF import validation errors, DXF-AAMA and DXF-ASTM.
- `cloud`: library cloud tab, marketplace assets, online viewer parity of
  the 3D render properties.
- `bom`: currency unit. `button`: ligne unit. `topstitch`: thread thickness
  unit. `modular`: modular library folder. `print-layout`: plotter settings.

## 5. What a reimplementation must get right

1. **Repeat rules.** Only one-shot, non-toggle commands are stored; tool or
   mode switches, view changes, file open/save, settings, help and undo/redo
   never overwrite the slot; an inapplicable repeat is a silent no-op; the
   menu label names the stored command.
2. **Display toggles are view state.** They never alter geometry or
   simulation, and they are independent per window. Styles are radio
   choices; overlays and show/hide are checkboxes.
3. **Two transparency flags.** The Default and Quality render modes each
   keep their own transparency setting, and the whole 3D render record is
   saved with the project so that another viewer reproduces the look.
4. **Selection synchronisation.** Stepping through the Object Browser's
   Scene tree updates the 2D window, the 3D window and the Property Editor
   together; the inspector always mirrors the current selection.
5. **Inspector numeric fields** offer a calculator and a unit converter; a
   converted value is entered as a number in the program's current unit.
6. **Preference scope.** User settings survive a layout reset; a layout
   reset is undoable after restart; a toolbar reset is not undoable.
   Several preferences (theme, language) need a restart.
7. **Shortcut conflicts.** Choosing the divided gizmo reassigns Pin from W
   to P only when P is free; a new default shortcut never steals a key the
   user already uses (the new function starts unbound).
8. **Auto-save timing.** Minimum interval, wait for idle, hard limit at
   twice the interval, a file-count cap and a retention period in days.
9. **Guideline behaviour.** Snap to pattern segment points, direction flip
   with Ctrl, typed distance while dragging, per-guideline and global lock.
10. **Ruler origin.** Drag from the corner, Shift snaps to graduations,
    double-click resets; the ruler unit is independent of the program unit.
11. **Wind region.** The region gizmo exists only when unlimited bound is
    off; spherical wind depends on position, planar wind only on direction.
12. **Ground collision off** means the floor is absent: cloth falls without
    end.
13. **Camera views follow the avatar's facing**, not the world axes.
14. **Background updates** resume after an interrupted download, fall back
    to a full installer after repeated failure, and are superseded by a
    newer release.
15. **Import validation.** Outlines with near-coincident points, crossing
    lines or open paths must be reported with distinct messages, and the
    import scale/unit must be adjustable to work around the first.

## 6. Points where the manual is unclear

- Show Archived Pattern is printed with the same shortcut as Show Garment.
- The Display Setting article swaps the internal-line and baseline lock descriptions.
- Avatar wireframe is a style in one article and an option in another.
- Divided gizmo: Move is printed once as M, elsewhere as W.
- Vulkan replaces OpenGL generally in one place and on Windows only in another; AMD GPU rendering is denied on the requirements page and announced on the rendering page.
- How a 3D state is saved is not described in the History article.
- Option labels and ranges are missing for many preferences (antialiasing levels, texture resolution caps, view-control presets, transparency quality); the catalogue leaves those ranges empty.

## 7. Account-side articles

Billing, licences, trials, discounts, training and support are policies of the reference vendor, not functions to rebuild; they are summarised as `account.*` concept entries. The only desktop behaviours found in them are the single-device sign-in rule, the device-release command on the website, the misuse pop-up with on-screen watermark, and the need to be online at login. Three product facts were moved to their own entries: `fabric.scanned-texture-scale`, `import.dxf-cad-interchange`, `review.legacy-size-states`.
