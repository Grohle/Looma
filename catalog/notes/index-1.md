# How it works: index-1 (first third of the alphabetical function index)

Scope: 85 reference pages, one per function, spread over thirty areas. The pages are short and
task-shaped, so these notes group them by the objects they act on. Everything here is a restatement
of the public manual; where the manual is silent or contradicts itself, the notes say so.

## 1. Objects and how they relate

**Sewing line.** A pair (1:1) or two sets (M:N) of outline stretches. A stretch is either a whole
segment (segment sewing) or a free interval between two positions (free sewing). A sewing line has a
direction (drawn as a directional notch), an active flag, a hidden flag, a tension strength and a
tension ratio. The 2D and 3D windows are two editors of the same list: a line created in 3D shows up
in 2D and the other way round. Notches on an outline act as division points for segment sewing, so a
line may end at a notch without a segment point existing there (4.1.0).

**Tack.** A two-ended constraint with a thread length. Ends lie on the garment (tack) or one end on
the garment and one on the avatar (tack on avatar). **Line tack**: the same idea along two polylines
with optional curve points, a direction that can be reversed, and three legal pairings: pattern to
pattern, pattern to avatar, pattern to trim. A line tack is owned by its trim: deleting the trim
deletes it, and one undo restores both.

**Binding.** A strip attached to a stretch of pattern outline. Fields: name, read-only line length,
type (Under or Over the pattern), width, length (percent or absolute), particle distance, extra
collision thickness, fabric (reference to a fabric style), topstitch (reference to a topstitch
style), sewing line type, plus active and frozen flags.

**Topstitch.** An instance of a topstitch style laid on an interval of an outline, an internal line
or a seam. Several instances may share one segment. A seamline topstitch lives on both partners of a
sewing pair. Styles come from the Object Browser; ISO presets come from the library download area.

**Button and buttonhole.** Placed items that reference a style. A placed button has angle, thread
length (stand-off from the cloth), style and a collision flag; a placed buttonhole has angle, bind
position (which edge holds the button) and style. A fastening is a link between one button and one
buttonhole. A button style has name, shape, width, thickness, weight in grams, thread type and a
thread material that may be shared with the button or separate. Shapes include built-in ones and
shapes registered from OBJ files (buttons) or images (buttonholes).

**Hook and loop.** Styles are split by side (Hook, Loop) and by style type (Tape, Shape). A placed
piece references a style; a tape adds its own length and angle, a shape adds nothing (its size is on
the style). A fastened area links a region of a hook piece with a region of a loop piece and carries
Activate and Strength (%). Registered shapes form one shared list available to every Shape style.

**Graphic group.** An ordered list of graphics (layers). The group has a size lock, a placement
lock and a derived read-only cost; each sub-layer has a pin, its own properties, its own cost and a
colour per colorway. Membership is fixed between groups: a graphic never moves from one group to
another.

**Grading.** Size group → sizes, exactly one of which is the base size. A size group is assigned to
patterns. Each graded outline or point stores, per size, an X and a Y value, viewable either as
Distance (from the base size) or as Offset (from the neighbouring size). A graphic on a pattern can
carry a rule too; it changes only the graphic's position.

**Pattern annotations and symbols.** Text notes on a pattern, and symbols attached to an outline or
internal line (name, line type, and a flip flag on internal lines). They share one visibility switch.

**Custom view.** A named camera state of the 3D window kept in an ordered list.

**Garment information.** An ordered list of typed categories with text contents, plus a flag to show
the sheet whenever the garment file opens.

**Trim.** An OBJ loaded as a trim; it has a weight used by the simulation and can be saved to and
reopened from a trim file with a placement choice.

## 2. Workflows

Sew in 3D
1. Pick Segment, Free, M:N Segment or M:N Free Sewing on the 3D toolbar; all segments and points light up.
2. Segment: click first segment, click its partner. Free: click, move, double-click for each half.
3. M:N: mark the whole M set, Enter, mark the whole N set, Enter.
4. Edit Sewing afterwards: drag to move (a symmetric line drags its mirror), drag an end to resize,
   right-click for Delete, Merge, Reverse Sewing, Deactivate/Activate, Hide(Selected), Show(All).

Tack and line tack
1. Tack: click garment, click garment. Tack on avatar: click garment (it goes translucent), click avatar.
2. Line tack: click start, optional clicks for anchors (Ctrl for a curve), double-click end; repeat on the second part.
3. Edit Tack: drag ends, set thread length, right-click to delete; line tacks add Reverse, Add Point, Add Curve Point.

Binding
1. Binding tool: eligible outlines are dashed; click to start, double-click to end.
2. Select Binding (or Select/Move): garment translucent, bound segments grey; edit in the Property Editor.
3. Right-click: Delete, Reset Arrangement (cure for unstable simulation), Deactivate/Activate, Freeze/Unfreeze.

Buttons
1. Button or Buttonhole tool: click in 3D or 2D (red dot guide), or right-click in 2D for the Moving Distance window.
2. Select/Move Button: drag, use the 3D gizmo, or right-click during a 2D drag for typed values.
3. Fasten Button: click button then buttonhole; or box-select buttons in 2D and click the first buttonhole of the row.
4. Simulate: the button settles over the buttonhole; a lock icon marks a good pair.
5. Click a fastened item with Fasten Button to release it; box-select in 2D to release many.

Hook and loop
1. Choose side by long-pressing the create tool; drag a tape, or click for the length/angle dialog, or click to drop a shape.
2. Fasten: click a tape (whole) or drag on it (part), then click a piece of the other side.
3. Simulate to attach. Edit Hook & Loop resizes tapes and fastened areas; Activate off lets pieces stay apart.

Pleats
1. Prepare internal lines; add segment points where they meet the outline.
2. Pleats Fold: draw a direction line across the lines, double-click, choose type, angle, lines per pleat.
3. Pleats Sewing: stroke the partner pattern first, then the pleated pattern, both in the pleat direction.
4. Simulate to fold.

Grading
1. Add a size group (it starts with a base size); add sizes; tick the base.
2. Select a pattern with Transform Pattern; assign an existing group or use Assign To New Rule.
3. Grading tool: click an outline or point; edit Distance or Offset per size, or nudge with arrow keys.

Convert a scan into an avatar
1. Load the body file (attention pose preferred) and choose the avatar to convert; Next.
2. Load the attention pose with Joint Rotation Only; match height (shoulders) and inseam (crotch) in the size editor.
3. Align joints: total body, ankle, arm, neck; Convert.
4. Inspect, then Save as Avatar or go Back.

Animation transport: Record (stops itself at the end of a motion), Play (stops at the last frame),
Go to Start, Go to End, Repeat.

## 3. Numeric facts stated by the manual

| Item | Value |
|---|---|
| Binding width | 1-50 mm on one page, 1-30 mm on the other |
| Binding length | 50-200 % (5.0.0), or an absolute value in the default unit |
| Binding particle distance | 1-20 mm |
| Sewing tension ratio | maximum 200 % |
| Hook and loop default shape | circle, 2 x 2 in |
| Hook and loop tape drawing | Shift snaps the angle to 45 degree steps |
| Hook and loop library | two Tape presets |
| Pleats sewing line ratio | 3 lines on the pleated pattern per 1 on its partner |
| Pleats per-pleat internal lines | 2 or 3 |
| Fabric preview hover delay | about 0.5 s; files from 3.1.0 on |
| Button weight | grams |
| Button width unit | user unit, or ligne (L) by preference |
| 2D snapshot scale | 1:1; output PNG or PDF; settings file .pss (2026.2) |
| OBJ avatar auto arrangement points | on by default; T-pose or A-pose required |
| Trim open position | Original, or Reset (0,0) = centre of the 3D grid |

Units named: mm for binding and hook and loop fields, % for binding length, tension ratio and
fastening strength, grams for button weight, degrees for angles. No defaults are given for tension
strength, thread lengths, fold angles or grading step.

## 4. Dependencies on other areas

- Simulation: fastened buttons, hook and loop areas, pleat fold angles and trim weight only take
  effect when the simulation runs; the zipper slider gizmo needs the simulation off.
- Fabric and topstitch libraries: binding fabric and binding topstitch are pickers over the styles
  currently in the Object Browser.
- Import: OBJ import owns "Load as Trim", "Load as Avatar" and the automatic arrangement points;
  DXF import owns "Import Pattern Annotation"; Illustrator import owns the artboard list and
  "Import selected as a group".
- Export: USD export owns "Include Hook & Loop"; OBJ export never writes strands.
- BOM: graphic groups and hook and loop styles each produce rows; tape quantity is total length in
  mm, shape quantity is a count.
- Colorway: sub-layer colours, and the snapshot option that saves every colorway.
- Print layout: alignment commands, automatic placement, and a separate memory of snapshot settings.
- Cloud service: Render via CLOSET leaves the application; comment mode is announced as replaced by
  the cloud annotation feature.
- Preferences: the ligne option changes how button width is shown.

## 5. What a reimplementation must get right

1. One sewing model, two views: every 3D sewing command must leave the 2D window consistent.
2. Typed-value entry during a drag: right-click while the left button is held opens a numeric dialog
   (Moving Distance, Transform, Round Corner by Length, graphic transform). This gesture recurs
   across point, segment, button and graphic editing and should be one shared mechanism.
3. Click versus drag on creation tools: drag draws, plain click opens the exact-value dialog
   (rectangle, internal rectangle, internal ellipse, hook and loop tape). Shift constrains (square,
   circle, 45 degree steps).
4. Style versus instance: width and shape of hook and loop, and shape, width, thickness and weight
   of buttons, belong to the style; editing the style must update every placed piece at once.
5. Hook and loop pairing rules: opposite sides only; fastened area is the smaller of the two free
   areas; a full tape refuses; both halves of an area resize together.
6. Fastening state survives moves: a fastened button, alone or with its buttonhole, stays fastened
   when dragged.
7. Group invariants for graphics: fixed membership across groups, order shared by 2D and 3D, cost
   of the group derived from members and never editable.
8. Grading has two views of one rule (Distance and Offset); pasting needs a size group on the
   target, accepts one value onto many points but not many values at once, and is undoable. Grading
   survives cutting a pattern (4.2.0).
9. Replace-style edits keep history as baselines: Shape Dart Cap and Replace as Pattern Outline both
   leave the former outline as a baseline.
10. Pivot handling in Transform Point/Segment: the pivot starts at the box centre, is activated by
    double-click (orange) and then governs both rotation and scaling.
11. Visibility coupling: using the annotation or symbol tool forces both annotations and symbols
    visible; Show Grading and Show 2D Topstitches are plain toggles.
12. Zoom Extents All keeps the viewing direction and falls back to the grid centre when the scene
    has no patterns.

## 6. Points the manual leaves open

- Two pages describe binding properties with different width ranges and different field sets.
- Move and delete of annotations appear under two tool names (Edit Annotation, Select/Move Pattern
  Annotation) with no statement that they are the same tool.
- The animation page titled "Tile" describes the Repeat button.
- The Illustrator export is labelled PDF in menus and described as producing an AI format file.
- Play Motion is listed under the 2D toolbar while its icon file is named for the 3D toolbar.
- The Emulator index page has no body beyond a link title.
- Garment fit maps are said to be four, but the page does not name them.
- Copy and paste of grading values is described by its rules only; no menu or shortcut is given.
