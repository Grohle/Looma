# Fabric: how it works

Scope: fabric styles, their materials and maps, special material types, the physical properties that feed the
cloth simulation, the fabric files, the texture tools, prints, the colour window, the knit swatch editor and the
fabric digitizer. Catalogue entries: `catalog/fabric.json` (keys `fabric.*`).

## 1. Data model

- **Project fabric list.** An ordered list of fabric styles, optionally inside folders (groups, since 7.1). One
  fabric, `Default_Fabric`, always exists. Edits to it last only until a garment is reopened or the program
  restarts.
- **Fabric style.** Owns:
  - information: name, item number, classification, supplier, owner, and a revision history of its file;
  - three materials: Front, Back, Side. Back and Side each have `Use Same Material as Front` and `Use Same Color
    as Front`; front and back can be swapped when the back is independent;
  - one rendering thickness (default 0.5 mm, display only);
  - physical properties: an optional preset plus the detail values;
  - zero or more prints (child items);
  - the texture transformation (angle, width, height, lock ratio).
- **Material of one side.** A material type plus the PBR slots: base colour and base colour map (with Desaturate
  / Color Switch), normal map (file, or generated from the texture through Intensity), displacement map (Amount,
  Clipping, Particle Distance, Keep Continuity), opacity value and opacity map (RGB or Alpha mode), roughness
  (value or map, map intensity, Invert), reflection intensity, metalness (value or map).
- **Pattern piece.** References exactly one fabric and stores what is per-pattern: where the texture sits on the
  piece, the grain direction (optionally per colourway when `Link All Colorways` is off), extra rendering
  thickness and collision thickness.
- **Print.** Child of a fabric: image, face (Front, Back, Side since 2026.2), repeat type (Block, Half Drop,
  Brick, Diamond, Stripe), space and shift on X/Y, material (own, or sharing the fabric's PBR maps, all or per
  map), width, height, angle. Saved alone as PRT, or inside the fabric file.
- **Split of responsibilities to keep:** image size and rotation belong to the fabric (all pieces change
  together); texture position and grain belong to the pattern piece. A fabric assigned to any piece cannot be
  deleted.

## 2. Material types

Enum on each side's material (also on buttons, trims, avatars):

| Type | Where it shows | Own parameters |
|---|---|---|
| Fabric_Matte, Fabric_Shiny, Fabric_Silk/Satin, Fabric_Velvet, Leather, Metal, Plastic | no restriction stated | none beyond roughness / reflection |
| Glass | no restriction stated | Absorption |
| Gem | render only | Absorption, Abbe |
| Light | render only | Color Mult |
| Glitter (5.0.0) | render only | Color, Number, Saturation Variation 0 to 1 |
| Iridescence (6.0) | render only | Color 1 to 5, Roughness, Hue Shift, Weight |
| Skin / SSS | render only | Mix 0 to 1, Mix Map (7.1), Density Scale, 3 layers x (Color, Color Map, Weight, Radius) |
| Fur (Render Only) | interactive render only | fur set below |
| Fur_Strand (2025.0, beta, Windows) | 3D and render | fur set + Seed |
| Denim (2025.1) | no restriction stated | wet wash preset + wash parameters |
| Knitwear | 3D (toggle) and render | yarn geometry parameters |
| Substance | no restriction stated | SBSAR file, preset, resolution, file-defined parameters |
| Toon (2026.0) | 3D window only | MToon-style groups |

Facts to respect:

- Absorption is relative to object thickness (thicker object, lower value).
- Light: brighter means the colour drifts from the picked colour.
- Skin must not be combined with displacement; overlapping meshes break it.
- Roughness intensity range was widened in 2024.0: old files are converted on load (displayed 50 becomes 100)
  with no visual change. Invert is needed for the specular maps of versions before 4.0.0.
- Metal look with a metalness map: example Roughness 10, Reflection 90; reuse the metalness map inverted as
  roughness map for the non-metal areas.
- Displacement: height = grey level x Amount (Amount 10 mm: white 10, mid grey 5, black 0). Geometry below
  Clipping is deleted. Particle Distance under 1 over large areas is discouraged. Keep Continuity only on welded
  OBJs.
- Substance fabrics cannot be exported to glTF/GLB (licence).

Fur (both types): presets (Fox, Mink, Angora, Sherpa...); colour model with Melanin (darker, browner),
Pheomelanin (redder, scaled by Melanin, no effect at Melanin 0), Glossiness, Glossiness Boost (coating),
Softness, Transmission Tint (default white), Compensate Energy; optional root/mid/tip gradation (Color,
Position, Interpolation); base Length, Thickness, Bend, Taper, Density, Segments; Gravity (Force, per-axis
Vector); Curl (Radius, Number); Variance (Length, Thickness, Direction, Gravity, the last needs Bend > 0). Maps:
greyscale multipliers (black x0, white x1) for length, thickness, density, curl, bend, gravity; RGB direction
maps for initial direction and bend direction. A Fur Cluster Generator produces clumped length and bend
direction maps. Fur_Strand adds display toggles (Show Fur Strand, Random Fur Strand Color), a display shape
preference (Cylinder, Plane, Line) and a USD export option that writes the strands.

Denim: preset enum Unwashed (default), Rinse, Enzyme, Stone, Acid, Bleach, Ozone, Custom; parameters Wash Map
(intensity, transform), Blend (Overlay recommended), Absorbency, Cycle Duration (longer removes more dye), Seam
Abrasion (acts on puckering). The effect is computed over the base colour map.

Knitwear: Stitching, Yarn Thickness, Gauge (stitches per inch; higher is finer), Knit Direction (linked to
pattern grain or free), Position X/Y, Ply Amount, Ply Color per thread, Ply Normal Map, Ply Randomization
(factor, seed position), Yarn irregularity (Scale, Frequency), Slub (Length mm, Thickness, Frequency), Generate
Seams. Heavy: a display toggle (Show Knitwear) hides it, and render Mesh Optimization trims what the camera
cannot see.

Toon: Base Color and map, Opacity and map, Shade (Color, map, Hardness, Shift), Emission (Color, map), MatCap
(Color, map), Rim Light (Color, Fresnel Power, Lift), Outline (Mode, mask map, Color, Width mm).

## 3. Physical properties (simulation inputs)

All under Physical Property > Detail. Two input forms per item: slider 0 to 99 (the commonly used span cut into
99 steps) and constant 0 to 1000000000 (exact value). Grouped Edit mode moves a whole category with one pill
slider (ends show group min and max; dragging shifts all, spread preserved).

| Property | Meaning | Higher value | Lower value |
|---|---|---|---|
| Stretch-Weft | resistance to horizontal stretch | harder to stretch | stretchier |
| Stretch-Warp | resistance to vertical stretch | harder to stretch | stretchier |
| Shear | resistance to diagonal stretch | creases easily (cotton, denim) when raised in step with weft/warp | elastic (silk, jersey) |
| Bending-Weft / Warp / Bias (bias 5.1.0) | resistance to bending | stiff (denim, leather) | drapey (silk) |
| Buckling Ratio (+ Bias 5.1.0) | percent; shape-holding before folding | near 100 %: folds easily (silk, jersey) | near 0 %: holds shape (denim, wool) |
| Buckling Stiffness-Weft / Warp / Bias | percent of Bending used where the cloth is folding | folds harder to form | folds easily |
| Internal Damping | resistance to bounce speed | slow, as under water | springs back fast |
| Density | weight per square metre | heavier | lighter |
| Friction | garment against garment friction | more grip | more slide |

- Buckling stiffness example from the manual: Bending 60, Buckling Stiffness 80 gives an effective bending of 48
  in the folded part.
- Internal damping barely matters while draping; it matters in animation.
- Properties interact; the look is the combination of all of them.
- Weft = horizontal and warp = vertical in the 2D window; they turn with the grain direction of each piece, so
  changing grain changes drape.
- Thickness: fabric rendering thickness (default 0.5 mm from the surface centre, visible only in Thick Textured
  Surface style, never simulated); pattern extra rendering thickness (2.3.0); pattern collision thickness
  (invisible, simulation only; avatar Skin Offset default is 3 mm; both should be tuned together for tight
  garments; its direction matches the rendering thickness).

## 4. Files and exchange

- `.zfab`: one fabric with everything (three sides, maps, physical values, prints, preview image). Open replaces
  all; Open (Select Material) loads ticked items per side (Ctrl while dropping the file opens that dialog). Save
  asks for the preview image and how to treat texture transparency.
- AxF (X-Rite): Import replaces the material; Import (Add) fills only what is missing. Also by drag and drop,
  and from DMIx Cloud through a download manager with `Assign to Selected Fabric`.
- xTex (Vizoo): import from the fabric right-click menu. U3M: vendor plugin.
- glTF / GLB (6.1): export and import of PBR material plus physical values.
- PRT: one print. ACO, ASE, CCO, QTX: palettes (write only ACO and CCO).
- Map sets by file name, `Name_SUFFIX`, case-insensitive, same folder: base/basecolor/color/col/diffuse/diff (or
  no suffix), normal/nrm, displacement/disp/height, opacity/opa/alpha/alp, roughness/rough, metalness/mtl.
  Loading a base colour map prompts Yes/No to load the rest. The digitizer uses a wider list (adds albedo/alb,
  normalmap/norm/nor, rgh, mask/transparency, displace/heightmap) and no metalness.

## 5. Workflows

1. **Dress a piece:** add fabric (or drop a `.zfab`), select patterns, Assign (or drag the fabric onto the
   piece), load base colour map, accept the PBR prompt, pick material type, tune roughness / reflection.
2. **Place the texture:** Edit Texture tool; drag to slide on one piece; gizmo diagonal = uniform scale,
   horizontal/vertical = one axis, circle = rotate image; grain arc = rotate fabric on the piece, then simulate.
   Right-click for exact values and for: Assign to New Fabric, Reset to Basic Fabric, Reset Fabric Angle, Align
   Grain (X, Y, custom), Match up Grain (7.3), Delete Texture, Flip.
3. **Edit an image outside:** map's menu > external app, save in place, Refresh Textures (F5).
4. **Compose a texture:** Texture Editor: layers (add from image / AI / PDF, copy, lock, order, show, delete,
   rename), canvas (size, unit, PPI, transparent background), per layer blend, colour, colour switch, opacity,
   desaturate, repeat with space / shift / wrap to other side, transform; Apply & Close or Save Image (PNG,
   JPEG, TIFF, merged option).
5. **Make a seamless texture from a scan:** Texture Generator (7.1): open, drag the smallest repeating area,
   Auto analysis (Fabric Type, Equalize, Smooth) or Manual, grid preview, Save (PNG per map) or Apply & Close.
6. **Digitize a fabric (CLOFAB):** Map tab: open up to 5 maps per side or scan; Source > Clean Up > Tiling (Auto
   Standard with optional minimum repeat size, Auto Guided with three clicks, Manual box/polygon) > Flatten >
   Adjustments > Map Size (single repeat, or whole repeats up to at least 1K/2K/4K/custom; PPI default same as
   source). Physical Property tab: type, composition %, weight gsm, thickness mm, Compute, preview on circle
   cylinder / square cylinder / cape, Advanced Details. Apply, Save (.zfab), Close, New. Optional hardware:
   scanner and draper.
7. **Design a knit:** Knit Swatch Editor replaces the 2D window. Set Wales and Courses Amount, yarn thickness,
   gauge (linked = automatic; unlinked = type WPI, CPI, fabric thickness). Paint stitches (Front Knit Q, Back
   Knit, Front Miss, Back Miss, Tuck; Tab cycles), Transfer (T), Cable (K, stamp). Select/Edit (S) with row R,
   column C, wale W, box; Ctrl+C/X/V, mirror paste Ctrl+R, stamp with Shift, Del resets to front stitch.
   Simulate (Space) applies shrinkage with tension and flattening settings. Apply maps the result on the garment
   and hides the swatch-driven fields in the inspector.
8. **Colours:** colour chip opens the colour window; custom palette (add, rename, reorder, delete, view modes,
   file open/save) and palette library (search by name or code, copy to custom). Selecting another object while
   it is open retargets it (7.1).

## 6. Depends on other areas

- Simulation: consumes the detail values, the grain direction and the collision thickness.
- Display: Thick Textured Surface, Back Texture Surface, Show Knitwear, Show Fur Strand; preferences hold fur
  strand shape, external editors, sRGB load.
- Render: all render-only types, displacement, Mesh Optimization.
- Puckering (denim seam abrasion), colourway (grain per colourway), graphic (drop target for map sets), avatar
  (Skin Offset; material types on avatars).
- Export / import: USD (fur strands), glTF, Library panel.

## 7. What a reimplementation must get right

- Fabric-level versus pattern-level state exactly as in section 1.
- Slider and constant are the same quantity; the slider-to-constant mapping and the units are not in the manual
  and must be designed (keep it monotonic, with slider 0 to 99 covering the useful span).
- Buckling stiffness multiplies bending locally where the cloth folds.
- Rendering thickness never affects collision; collision thickness never shows; both grow in the same direction.
- Greyscale multiplier maps and RGB direction maps for fur; height-from-grey for displacement.
- Old-file conversion of roughness intensity (manual's example: a displayed 50 becomes 100).
- Suffix recognition tables, case-insensitive, per-folder grouping.
- Import (Add) semantics: fill only empty slots.
- The bundled Pantone, Coloro and YKK palettes are third-party systems: do not ship them; support palette files
  instead.
- Gaps in the manual to settle by design: preset list, option lists for Stitching, toon Outline Mode, denim
  Blend, texture editor Blend, numeric ranges of almost every material parameter.
