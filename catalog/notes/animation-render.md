# Animation, render, grading review and AI tools: how it works

Notes for `catalog/animation-render.json`, from the public manual, in our own words.

## 1. Animation
### Objects
- **Timeline**: a frame axis with a ruler, a playhead (the current frame), a playback range
  (start frame, end frame) inside a full extent (minimum frame, maximum frame), and a slider
  that picks the visible part. The project has one FPS value; seconds = frames / FPS.
- **Layer**: a row bound to a scene object (top level) or to one keyable property of it
  (children). Fields per row: active switch, name (mirrors the target's name), live value
  (two-way bound to the Property Editor), key controller (insert, previous key, next key).
  A child is only effective while its parent is active.
- **Key**: (frame, value, interpolation) on a property layer; `Linear`, `Cubic` or `Constant`
  (hold until just before the next key). The frame can be fractional after a retime.
- **Parent key**: grouped property layers show one key standing for all child keys on that
  frame; edits on it fan out. **Object bar**: on a top-level track, a bar from first to last
  key whose ends retime all child keys proportionally.
- **Clip** (2026.2): a named, coloured, half-open frame span `[start, end)` that owns the keys
  inside it. Exists on Joint Motion, Blend Shape and Facial Controls layers. Created when a
  motion is loaded with `Load as Clip` (default on); one clip per loaded file, plus a separate
  grey clip for transition keys.
- **Marker** (2026.0): name + frame on the ruler; names are usable as API event triggers.
- **Recorded cache**: per-frame simulation result. Two kinds: garment cache (split into Pattern
  and Trim layers) and softbody cache (avatar motion recorded with Softbody on). Cache layers
  accept only cut and merge, within their own kind.
- **Camera layer**: Transform, Local Camera Position, Aim Position, Field of View. An older
  workflow stores camera keys from the viewport and saves them to a CAK file.

### Keyable object types and their properties
Colorway (active colorway) | Fabric (front/back/side material, physical property) |
Pattern (fabric index, solidify, shrinkage weft/warp %, pressure) | Avatar (joints) |
Trim (weight, g) | Camera | Pin (activate) | Tack (activate, thread length mm) |
Wind controller (active, unlimited bound, transform, strength, decay, frequency, turbulence) |
Simulation property (gravity, air damping) | Cache | Render lights (see section 2).
Keying a pattern's fabric index blends between fabrics: their property values are interpolated.

### Workflows
1. **Key by hand**: Add Animation, pick an object (empty layer), expand, set a value, Insert Key,
   move the playhead, change the value, Insert Key. Insert Key in the Property Editor is the
   same command.
2. **Auto keying**: once a property has its first manual key, later edits write keys at the
   current frame automatically. No first key, no auto key.
   Batch commands: key all selected layers, key all layers, a layer for every scene object.
3. **Load a motion**: open/add a `.mtn`, `.pos` or DNA-animation FBX; with Load as Clip each file
   becomes a clip; layer and clip get selected, tree expands, timeline scrolls to it.
4. **Record a garment**: Record turns simulation on and stores frames until the avatar motion
   ends (Pause stops early). If a transition animation exists, recording halts at its end.
5. **Retime**: Scene Time Warp (one number for all garment and avatar animation), FPS change,
   object bar drag, or Scale Keys; then Bake Keyframes or Clean Up Sub-frame Keys.
6. **Output**: video capture of the 3D window (File menu), or frame-by-frame render (section 2).

### Rules a rebuild must get right
- **Sub-frame keys**: a FPS or time-warp change multiplies every key time by one ratio
  (0, 10, 20 at 30 fps becomes 0, 8.33, 16.67 at 24 fps). Such keys block registering a motion
  to the library and misalign FBX, glTF and USD export.
- **Bake Keyframes**: per layer, between that layer's own first and last key (ranges of several
  layers are not unioned); values sampled from the *original* curve before inserting; keys
  already on whole frames keep value and interpolation; sub-frame keys are then deleted, after
  a confirmation that only appears if there is something to delete. Needs two or more keys.
- **Clean Up Sub-frame Keys**: move, do not resample. Collision rules: an existing key on the
  target frame wins; of two keys rounding to the same frame the closer moves, ties go to the
  earlier key; losers are deleted. Enabled only if a sub-frame key exists.
- Both act on all selected layers; an object layer recurses into its keyed channels; parent +
  children selected equals parent only; the whole thing is one undo step.
- The export dialog's own Bake Keyframes option changes only the exported data.
- **Scale Keys**: grips at first and last selected frame once two or more keys on different
  frames are selected; drag scales about the opposite end, Alt scales about the centre; commit on
  release; live label `×ratio (old span → new span)`; Graph keeps a ghost of the old curve.
- **Key drag readout**: `Offset: ±Nf (S.SSs), Ff` where F is the frame of the first dragged key
  and seconds come from the FPS; Esc or right click cancels and restores positions.
- **Paste** is relative to the current frame and keeps spacing; only meaningful between layers of
  the same data type.
- **Clips**: split at the current frame inserts a key on every channel at the cut; merge keeps
  the first-selected clip as base; paste is refused if the current frame holds a key or clip;
  while editing a clip, new keys join it and it grows, and a dragged key cannot leave the clip's
  key span; saving a range trims clips; pre-clip files load with one clip per layer.
- **Playback**: start, play, pause, end, loop, speed 1/4x to 8x, frame-stepping vs real time.
  Range menu: Set Start is disabled past the end frame, Set End before the start frame; clamp
  to all keys or to the keys of the selected layers.
- **Camera import (FBX/glTF)**: first camera only; replaces the camera layer (undoable); drops
  keys at negative time or beyond 3600 s; no roll; glTF STEP becomes linear and has no FOV;
  aim-target-only or constraint-only FBX cameras unsupported.
- **Camera export**: first camera only; always baked per frame; at most 3600 s; FBX uses a
  separate stack named `CameraAnimation` and is the only format carrying FOV.
- **DNA animation import**: needs an open MetaHuman DNA avatar; body and/or face; overwrites only
  the file's frame range; body import deletes Control Rig body keys in that range; face goes to
  Control Rig ▶ Face as x/y channels per control, never to face joints; one undo step.
- The legacy "Delete animation" command is documented as not undoable, unlike clip operations.
- **Recording tips**: particle distance 20 mm for hidden inner layers, 10 mm for plain outer
  parts, 5 mm where wrinkles matter (7 mm if many layers would be at 5); quality `Complete` for
  first and final recordings, `Normal` tolerated mid-recording; slow transition ("5 FPS").

## 2. Render
### Objects
- **Render window** with a toolbar: Interactive Render, Stop Render, Final Render (Image/Video),
  Lock Camera, four property pages (Render, Light, Camera, Image/Video), light creation tools,
  Copy Current Image, Save Current Image. The window shows a preview; only the final render
  applies every property and writes the output files.
- **Render properties**: engine, finish conditions, quality, knit mesh optimisation, colour
  management; savable to and loadable from a settings file. **Lights**: Rectangle, Sphere, Spot,
  Directional, IES, Dome; scene objects with a direction line, moved with the Select/Move gizmo.
- **Camera**: the scene's default camera. **Output definition**: type (Image, Turntable Images,
  Animation), size, background, save rules.

### Numeric facts
| Setting | Values |
|---|---|
| Render Engine | CPU, GPU (CUDA), GPU (OpenCL) |
| Noise Threshold | 0.001 to 0.100, default 0.050; higher means noisier |
| Max Render Time | minutes per image; about 2 min typical at defaults; tips start at 20 |
| Max Ray Intensity (2026.2) | None, Low = 5, Medium = 20 (default for new files), High = 50, Custom value; older files open as None |
| Quality: Light, Material | Low, Medium, High, Very High |
| Color Mapping (Basic) | HSV exponential, Reinhard with a Burn value (the manual contrasts values near 0.0 and near 1.0) |
| Working Color Space (OCIO) | Linear Rec.709 (sRGB), ACEScg (ACES 2.0 SDR view) |
| Shutter Speed | entered as the denominator: 30 means 1/30 s |
| File format | JPG or PNG for stills; GIF mentioned for turntables; MP4/AVI (Windows), MOV (Mac) for video |

### Light properties
Common: preset (hover preview), name, intensity, colour, activate, show (sphere, rectangle and
dome can be hidden separately in the 3D and Render windows), ground shadow, open/save.
Per type: Rectangle width and height; Sphere radius; Spot cone angle, penumbra angle, shadow
radius; IES file and intensity in lumens (`Specified` from file or `Custom`); Dome environment
map (HDR) and light angle, plus Finite Dome with radius, projection height and ground blend
(named only in the keyable list). Almost all of these are keyable from the animation editor;
dome keys under Finite Dome are hidden, not lost, when Finite Dome is turned off.

### Camera properties
Lens: Default or Panorama (render only), field of view. View orientation: Spherical (distance,
horizontal and vertical orbit) or Absolute (horizontal and vertical pan). Clipping near and far.
Physical camera: exposure through ISO, F-Number and shutter speed; depth of field through focus
distance and F-Number, with click-to-focus and a focus distance stored per custom view; an
effect that stretches the image horizontally or vertically.

### Workflow
Open the Render window and start Interactive Render (it follows the 3D view and material
edits); optionally Lock Camera; tune lights, camera and render properties; Stop Render; define
the output and run Final Render, which writes files to the configured path and name.
Output types: **Image** (current view or custom views, all or chosen colorways, all or chosen
grading sizes, optional combined sheets across custom views or colorways), **Turntable** (image
count, start/end frame, direction, optional video with total or per-frame duration),
**Animation** (entire recording or play range, optional video with FPS).

### Rules a rebuild must get right
- CPU Supporting is shown only for GPU (CUDA); Low GPU Priority only for the two GPU engines.
- Knit frustum culling and LOD apply to the final render only and are hidden with the Panorama
  lens. Colour management applies to the final render only.
- Basic colour management must reproduce pre-2026.2 results; OCIO picks the display transform
  from the working space automatically.
- Combined ("panoramic") sheets need Viewpoint = Custom View and Colorways = All or Custom.
- Transparent background is available for stills and for GIF turntables. Animation render time
  is roughly single-frame time times frame count. Exposure, not light intensity, is the
  intended brightness control.

## 3. Grading review
- **Data model**: per grading size, an assigned avatar and a stored 3D state (its simulated
  drape). The Pair Avatar tab lists the sizes; Update rebuilds the list after grading changes,
  assigns the current avatar to all, and merges several size groups around the base size.
- **Preparing**: tick a size (it becomes the base), simulate, and the state is stored (one
  article says automatically, the other says with a Save 3D State button). A changed pattern
  mesh invalidates the stored states; from 2026.2 the other sizes keep most of their drape so a
  short re-simulation suffices.
- **3D review**: one 3D window per size; per-size simulate button; display style icons;
  pressure map through a long press (over 2 s) on Fit Maps followed by a re-simulation.
- **2D review** (2026.0): one 2D window per size; linked pan/zoom unless Lock Camera is on;
  toggles for pattern names, annotations, line lengths, grain lines, 2D measurements, graphic
  dimensions; seven display styles, default Front Texture Surface, last choice remembered.
- **Layout**: typed width and height per window; Wrap (default), Horizontal, Vertical; the 3D
  review adds Panoramic (all sizes in one window, rotation and spacing); Reset; Full Screen (Esc).
- **Snapshot**: PNG, JPG or PDF; options for transparent background and one file per window.
  Sizes can be hidden per window and all shown again from the right-click menu.

## 4. AI tools
- A hub button (top right) leads to four tools: texture generator, graphic generator, AI render,
  image generator. From 2025.1 they are off until enabled per account on the vendor's web admin
  page (accept terms once, switch each feature on, restart and sign in).
- Results differ on every run even for the same prompt, generation can be slow when many people
  use it at once, and two of the tools are labelled beta.
- Shared prompt model: free text (word lists preferred), `(word)` = weight 1.1, `((word))` = 1.21,
  a pin that keeps the new result close to the previous one, a dice button for a sample prompt,
  and a per-session history that is cleared when the application closes.
- **Texture generator** (opened from the fabric's material properties): fabric type, content
  type, style, repeat pattern, pattern size, English-only prompt; Apply writes the fabric texture.
- **Graphic generator** (opened from the graphic tab or graphic material properties): content
  type (embroidery and Pop Art are named), transparent background (not for Pop Art); Apply
  writes the graphic image.
- **AI render**: two tabs, Face and Background. Each takes a target image (the last final render
  is picked up automatically; 2160 to 4320 px recommended) and a face or background that is
  either generated from a prompt or uploaded (face photo 1080 px or more, background 1024 px or
  more). Results chain between tabs. Hair, Hands and Garment Details buttons refine the output;
  garment refinement can distort prints.
- **Image generator**: generate or edit from a prompt, virtual try-on from garment + model
  images, flat lay from a worn-garment photo; results can be downloaded or fed back as input.

## 5. Dependencies on other areas
- Simulation (quality, particle distance, tack, avatar tape, wind, gravity, softbody) and avatar
  (motion and pose files, joints, MetaHuman DNA import, control rig).
- File import/export (FBX, glTF, USD, motion library registration, export-time bake option).
- Colorway, fabric, pattern, trim, pin (keyable layers); display (custom views, fit maps) and
  grading (sizes, size groups); Hi-Res Garment, fur and knitwear materials for rendering.
