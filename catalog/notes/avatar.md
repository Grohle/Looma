# Avatar: how it works

Notes for the `avatar` catalogue file. Written from the public manual (Avatar section, 42 articles)
and the "Avatars & Fitting" FAQ (8 articles). Keys in backticks refer to `catalog/avatar.json`.

## Objects and how they relate

- **Avatar**: a skinned body mesh with a skeleton, a material, surface settings used by the cloth
  solver, and a bundle of helpers that travel with it. Several avatars can be in one scene; one is
  the *active* avatar that the editor tabs act on. An avatar can be deactivated (ignored by the
  simulation) and parts of it can be deactivated and hidden.
- **Kinds of avatar** (they decide which functions are available):
  - *Parametric stock avatar*: body rebuilt from size values; has a fitting suit, arrangement
    helpers, style parts. Only this kind can be resized.
  - *Converted avatar*: made from a dummy or scan (`avatar.convert`). Three outputs: stock skin on
    the original shape (not resizable), joints only, or size-editable body with original looks.
  - *Imported rigged avatar* (FBX and similar): needs IK joint mapping before IK posing and shared
    poses or motions work.
  - *OBJ imported as avatar*: no skeleton; can be scaled with a gizmo, morphed, and (if the mesh is
    closed and not self-intersecting) soft-body simulated.
  - *MetaHuman DNA avatar*: carries DNA rig data, loaded blend shapes and a control rig.
- **Skeleton**: named joints in a hierarchy rooted at the pelvis (drawn purple). Each joint has
  position, rotation and (read-only except on the root of a "Joint Avatar") scale. Joint names
  matter everywhere: compatibility with stock poses and motions, auto IK mapping, merging of rigged
  accessories, symmetric mapping.
- **Size data**: overall width basis + overall height basis + optional pinned detail measurements +
  cup definitions + shape sliders. Stored inside the avatar file and separately as `.avs`.
- **Blend shape**: named per-vertex delta (optionally with joint deltas) with a weight 0-100 %.
  Either loaded with the avatar or created from two avatars of identical topology.
- **Avatar measure** (tape): a ring, an open tape, a straight line or a height drop anchored on the
  body. Each stores a name, a type, a basic length and a surface length. Garment lines can be
  attached to a tape. Stored as `.mea`.
- **Bounding volume**: a cylinder or rounded cuboid spanning two joints. **Arrangement point**: a
  spot on a bounding volume (X, Y, offset from the body, wrap direction) where a pattern can be
  placed. Stored as `.pan` and `.arr`. Deleting a volume takes its points with it.
- **Fitting suit**: invisible garment-like layer built from circumference lines on the body; the
  re-drape feature needs it. Stock avatars have one; custom avatars need one made.
- **Accessory**: hair, shoes, earrings, glasses or a free rigged object, registered against an
  avatar and saved as `.zacs` with a thumbnail.
- **Pose** (`.pos`) and **motion** (`.mtn`): joint data for one frame or many.
- **IK map** (`.iks`): role-to-joint table plus a registered T-pose.
- **Control rig**: widget layer over a DNA avatar (body FK/IK controls, face board, eye aim).

## Avatar editor tabs

`Main Menu > Avatar > Avatar Editor` with tabs Avatar Size, Blend Shape, IK Joint, Fitting Suit,
Arrangement, Measure. The Avatar Joint window (from Avatar Display > Show Avatar Joints) holds the
FK/IK switch, IK options, joint size and the control rig switches.

## Every body measurement the manual names

Overall (Size):
- Width basis, one of: **Bust**, **Under Bust**, **Weight** (ver 7.1).
- Height basis, one of: **Total Height** (ground to top of head), **HPS Height** (ground to neck),
  **Inseam** (ground to crotch).
- **Cup Size** (only with the Under Bust basis): user-defined list; each cup = a name and the
  difference bust minus under bust.
- **Proportion** (ver 7.2, older layout): **Inseam** or **CF Neck to Waist**.

Detailed measurements named: **Bust**, **Under Bust**, **Waist**, **High Hip**, **Low Hip**,
**Thigh**, **Inseam Height**, **CF Neck to Waist**, **CB Neck to Waist**, **CF Neck to Wrist**,
**Arm > Hand**, **Apex to Apex**, **HPS length**. The manual says the list contains
circumferences, heights and lengths in groups (Arm is the only group named) and never prints the
whole list. Movable measuring levels exist for Under Bust, Waist, High Hip, Low Hip and Thigh.

Shape: **Hands & Head** (size), **Crotch** (gap), **Crotch Volume** (male only), **Breast Shape**,
**Breast Space**, **Breast Height**, **Hip Dips**, **Hip Volume** (hip controls: Female and Male
avatars only).

## Every editor field the manual names

- Avatar Size: Avatar Size (preset), Width, Height, Cup Size, Detailed Measurements, link button,
  Set Details, Exit to Complete, Show All Measurements, Details level Basic / Advanced / Simple
  (older layout), Total Body, Proportion, Shape groups, Open, Save, Reset.
- Blend Shape: Base Avatar, Target Avatar, Swap Base/Target, Show Base/Target, New Shape, Joint
  (Sync Joints / Keep Joints), Create, Reset; list header avatar selector, Show Selected Only, Show
  Favorites Only, Reset; per row slider, value, Favorite, Add Animation Keyframe, More (Rename,
  Delete, Apply, Apply (Keep Shape)).
- IK Joint: role picture and list (required and optional), Auto Mapping, Symmetry Mapping, Set
  T-Pose, Reset Pose, Save, Open.
- Fitting Suit: circumference lines, Symmetry, Drape Fitting Suit, Auto-Create Fitting Suit,
  delete, reset.
- Arrangement, point: Name, Arrangement BV, X, Y, Offset, Wrap Direction; Add, Delete, Open, Save.
- Arrangement, volume: Board, Name, Joint Name 0, Joint Name 1, Shape (Cylinder / Cuboid), Height,
  Length X, Length Y, Round Corner, Hands/Feet; Add, Delete, Reset Bounding Volumes, Open, Save.
- Measure: Name, Basic Length, Measurement Type, Surface Length, Measurement Information, Show;
  Open, Save, Fit to Avatar, Delete.
- Avatar Joint window: FK / IK, Full Body / Body Part, Constrain Joint Translation, Constrain
  Joint Rotation, joint size, Control Rig, Body Controls, Facial Controls.
- Property Editor, avatar: Name, Item NO., Tech Pack, Style Configurator, Eye Control, Skin Offset,
  Friction (Static, Kinetic), Soft Body Simulation, Divide Mesh, Material.
- Property Editor, joint: Transform Position / Rotation / Scale (X, Y, Z each) and key buttons.
- Property Editor, control rig: Control Value (U, V), Appearance (Scale, Shape, Color), Rotation
  Limit (per axis, order), Face Control Board Offset, Follow Head Rotation, Line / Background Color.
- Style Configurator: Color (hair, skin, eyebrow, lip, underwear, eye), Blend Mode, Shape (eyebrow,
  lips, underwear), Reset.
- Register Accessory: Rigging Type, Accessory Type, Object (File / Pattern), File, Scale / Axis
  Conversion, Pattern, Mirror Creation, Thumbnail (Auto / Custom), Save.
- Register Hair/Shoes (older): Hair/Shoes type, File Path (FBX), Thumbnail, Create.
- Register Pose/Motion: type (Pose / Motion), Open (FBX), Gender, Shoe Type, Save.
- Auto Convert to Motion: Gender, Motion File (FBX), Convert, Save.
- Auto Convert to Avatar: file, Gender, Converting Option, Converted Output (three), Save, Convert.
- AI Pose Generator: Text Prompt, gender, Keyword Suggestions, Maintain Prompt, Random, Image
  Upload, Generate, Save.

## Usual workflows

1. **Resize a stock avatar**: open `.avt` > Avatar Editor > pick width and height basis and type
   them > unlink and type detail values where needed > tune Shape > save `.avs` or the avatar.
   Measures drawn on the body: black = editable, grey = not.
2. **Cup sizes**: width basis Under Bust > Set Details > tick Cup Size > count, names, differences
   > Exit to Complete > pick a cup under Size.
3. **Pose by joints**: Show Avatar Joints > FK (one joint at a time) or IK (Full Body or Body
   Part, optional soft constraints on the selected joint) > gizmo, or numbers in Transform.
   Show X-Ray Joints (Shift+X) and drag the purple pelvis to move the whole avatar.
4. **Make a foreign rig usable**: IK Joint tab > Auto Mapping or manual role-to-joint clicks
   (Symmetry Mapping helps) > put the avatar in a T-pose > Set T-Pose > save `.iks`.
5. **Bring in poses and motions**: Register Pose/Motion (FBX to POS or MTN), Auto Convert to
   Motion (FBX to MTN), AI Pose Generator (text or image to POS). Per-motion joint offsets fix
   body-shape mismatches without editing the motion.
6. **Change pose under a garment**: open a POS (joint-driven, stable); or morph to an OBJ or AVT
   target (exact final shape, risky across very different poses, so go in stages).
7. **Convert a scan**: Auto Convert to Avatar > file, gender, outputs > Convert (5 to 10 minutes).
   It clears all avatars from the scene first.
8. **Measure**: pick a measure tool, click on the body, manage the result in the Measure tab,
   Fit to Avatar after a resize, attach garment lines to a tape if wanted.
9. **Arrangement helpers for a custom body**: add bounding volumes between joint pairs > add
   arrangement points and assign each to a volume > name mirrored pairs `name_R` / `name_L` > save
   avatar, `.pan`, `.arr` and reload.
10. **Fitting suit for a custom body**: Fitting Suit tab > draw rings (mirrored) or Auto-Create >
    Drape Fitting Suit.
11. **Blend shape between two bodies**: two same-topology avatars > Blend Shape tab > base,
    target, name, joint mode > Create > drive the slider, key it, or Apply to bake.

## Numeric facts stated by the manual

- Skin Offset default: 3 mm. Blend shape weight: 0 to 100 %.
- Eye controls C_eye + L_eye + R_eye: summed, clamped to -1..1.
- Joint rotation is in degrees; values above 360 are kept, not wrapped. Transform has nine axes.
- Rotation Limit: six rotation orders. Eye aim: six key rows.
- IK limb solve in the control rig: exactly three joints (root, hinge, end).
- Conversion to avatar: about 5 to 10 minutes. Control rig adds about 3.4 MB to an `.avt`.
- Accessory source files: Y up, millimetres, translate/rotate 0, scale 1; mesh names `hair`,
  `shoes_r`, `shoes_l`; heel material last.
- Stock library: 3 female, 4 male, 7 child avatars. Library shortcut Y.
- Custom-rig aid: object opacity 50.
- No units, ranges or defaults are given for any size or shape field, friction, joint size, divide
  mesh, bounding volume dimensions or arrangement point coordinates.

## Dependencies on other areas

- `simulation`: skin offset, static and kinetic friction, soft body, deactivated avatars, particle
  distance of the garment (interacts with skin offset), pose changes run with simulation on.
- `animation`: Animation Mode, timeline, Auto Key, blend shape and joint channels, motion layers
  (Offset Joint lives on a layer's right-click menu), recording.
- `arrangement3d`: arrangement points and bounding volumes are what pattern placement snaps to.
- `fit`: re-drape depends on the fitting suit.
- `import` / `export` / `file`: OBJ, FBX, COLLADA, DNA, glTF/GLB, USD, Alembic; Open/Add Avatar
  with Load Type; Save Pose; project `.zprj`, avatar `.avt` / `.avte`.
- `display`: Avatar Display hover menu (joints, X-ray joints, measurements).
- `interface` / `preferences`: gizmo coordinate mode (Local Coordinate), Property Editor, Library.
- `render` / `cloud`: EcoShot compositing and its web hub; tech pack inclusion flag.
- `ai`: AI Pose Generator is an online beta service.

## What a reimplementation must get right

- The size editor is a statistical body model, not a set of independent scalings: a few inputs
  drive the whole body, unpinned measurements follow plausibly, pinned ones stay fixed, and the
  achieved value can differ slightly from the typed one (the difference is shown to the user).
- Width and height bases are alternatives; switching basis changes which value is the driver.
  Cup size exists only on the Under Bust basis.
- Resizing an avatar never touches patterns.
- Sizing circumference levels are movable and resettable; measures must refit after a resize.
- Two measuring conventions for the same geometry: taut (basic) and skin-following (surface).
- IK constraints are soft. Undo of an IK drag is one step. Symmetric editing needs symmetric
  joints and axes.
- Blend shape creation rules: same vertex count and topology, per-part skipping with a message,
  no-delta refusal, unique non-empty names, joint mode, blocked while Divide Mesh is on, size
  editing blocked while created shapes exist, export bakes when any Sync Joints shape exists.
- Bounding volume joint order defines left and right of placed patterns.
- Arrangement point symmetry is name-driven (`_R` / `_L`) and applied on reload.
- Name-driven compatibility: stock joint names for poses and motions, side prefixes or suffixes
  for symmetric IK mapping, same-name joint merge for rigged accessories.
- File round trips: `.avs`, `.mea`, `.arr`, `.pan`, `.iks`, `.pos`, `.mtn`, `.zacs`; rig and blend
  shape state inside `.avt` and `.zprj`; old files without a rig still open.
- Clean room: the stock avatars, hair, poses and motions are the vendor's assets and are not part
  of this contract; Looma needs its own body model and library content.

## Open points in the source

- The complete list of detailed measurements and their groups is never printed.
- "HPS length" in the breast note is not defined; probably HPS to bust point.
- Two size-editor layouts coexist in the manual (current page and an older one).
- The FAQ denies flesh simulation while Avatar Properties documents Soft Body Simulation.
- Play Motion is placed on the "2D Toolbar" by its article.
- The toolbar name of Attach to Measure alternates with "Attach to Avatar Tape".
- Wrap Direction, Blend Mode, Measurement Type, control Shape and Scale / Axis Conversion options
  are not enumerated.
