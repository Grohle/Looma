# Roadmap

The destination is the whole [catalogue](../catalog/SCHEMA.md): 3,064
functions in 52 areas. This file says in what order, and why. It never says
how much is done: ask the application, which counts built functions from its
own commands.

```bash
looma-cli catalog stats
```

A phase is finished when its functions are commands of the engine (with
tests), reachable from the interface, the command line and MCP alike, and
their catalogue keys are named by those commands.

## Released

### 0.1.0

The whole pipeline, end to end: the garment document and its file, pattern drawing with the pen and
its tools, lines inside a piece, the cutting table (arranging pieces, measured changes to outlines,
darts, notches, seam allowances, grain and notes), sewing by stretches and by rows, seams switched
off or drawn in, tacks, linked pieces and pieces made from pieces. A MakeHuman mannequin shaped to
measurements or to a size of a published sizing standard, with joints, poses and movement; imported
bodies and objects (OBJ, STL, PLY, glTF); four garment blocks. Cloth on cloth (phase 1): collisions
of the cloth with itself, layers, pins, frozen pieces, the drape stored in the project, elastics on
an edge; Repackshot's simulator, materials and project files beside Looma's own. Trims (buttons,
buttonholes, snaps, topstitching, piping, binding, zippers), what is seen of the garment and its
maps, and much of phases 9 and 10: colourways, grading, points of measure, nesting with remnants,
the bill of materials, DXF, SVG and HPGL both ways, DWG, PDF, glTF, STL and PLY. Plugins, updating
from inside the application, a window whose panels are resized and folded, the command line, the
MCP server, and packages for Linux, Windows and Android.

Known limits of 0.1.0, each of which a phase below removes:

- Two edges of cloth can cross where no corner meets a triangle; cloth that starts tangled stays
  tangled; with Repackshot's simulator narrow shoulder straps may settle a little high.
- Fabrics have a colour but no texture.
- Nesting looks for good markers, not for the best there is, and on doubled fabric only lays on
  rectangles. A copy in DXF follows the public descriptions of the AAMA and ASTM layers and has not
  been tried in other CAD programs; a copy in DWG has been read back with LibreDWG, not opened in
  AutoCAD.
- The corners a mirrored half gains when it is unfolded have no grading rule of their own until
  they are given one; trims made of parameters are not in the bill yet.
- Stress and pressure come from the strain and the fabric's stiffness (estimated from its 0 to 100
  resistances when it was not measured) on a body that does not give, and have not been compared
  with a measured garment; the distance to the body is known up to 25 mm; measures and views belong
  to the session and are kept in files of their own.
- The desktop window is a browser's application window, not our own.
- The catalogue's Spanish summaries are machine-translated and unreviewed; options and behaviour
  notes are in English only.
- The catalogue's Spanish summaries are machine-translated and unreviewed;
  options and behaviour notes are in English only.

### 0.1.1

Cloth on cloth (phase 1): collisions of the cloth with itself, layers, pins,
frozen pieces, the drape stored in the project, elastics on an edge. With it,
Repackshot's simulator and materials and its project files, plugins, updating
from inside the application, the pen and its tools, and a window whose panels
are resized and folded. Sewing by stretches and by rows, seams that are switched
off or drawn in, and tacks (much of phase 2); and from phase 3, arranging pieces,
measured changes to outlines, darts, notches, seam allowances, grain and notes.

Known limits of it: two edges of cloth can cross where no corner meets a
triangle; cloth that starts tangled stays tangled; with Repackshot's simulator
narrow shoulder straps may settle a little high.

With its usual 12 passes a frame the quick simulator leaves long garments longer than their cloth is: the
T-shirt's hem hangs 28 mm lower and the dress's 113 mm lower than with 48 passes (mean strain 1.0 and
0.9 % against 0.1 %). A coarse second mesh and over-relaxed links were tried and won back only a sixth
of that, at the cost of every garment hanging otherwise, so they were left out.

Since then, on the main branch: lines inside a piece, and much of phases 9 and 10
(colourways, grading, points of measure, markers, bill of materials, DXF, SVG and HPGL
both ways, PDF, glTF, STL and PLY). Known limits of these: nesting looks for good markers,
not for the best there is, and does not fold the fabric; a copy in DXF follows the public
descriptions of the AAMA and ASTM layers and has not been tried in other CAD programs; the
corners a mirrored half gains when it is unfolded have no grading rule of their own until
they are given one; trims made of parameters are not in the bill yet.

Known limits of what is seen: stress and pressure come from the strain and the fabric's
stiffness (estimated from its 0 to 100 resistances when it was not measured) on a body that
does not give, and have not been compared with a measured garment; the distance to the body is
known up to 25 mm; measures and views belong to the session and are kept in files of their own;
mannequins have one pose.

## Next, in order

Order follows what a pattern maker needs first to make a real garment, then
what makes it look right, then what takes it to production.

| Phase | What it brings | Catalogue areas |
|---|---|---|
| **1. Cloth on cloth** | Built, except lassoing pins and edge against edge. | `simulation`, `pin`, `mesh` |
| **2. Sewing in full** | Left: seams sewn in the 3D view, automatic sewing, turned seams. | `sewing`, `measure3d` |
| **3. Drafting in full** | Left: pleats in one step, seamless blocks, measurements on the table. | `pattern`, `pattern-edit`, `pattern-info`, `dart-pleat`, `arrangement2d` |
| **4. Arranging by hand** | Left: points and volumes one makes, laying a piece over another, moving draped pieces back beside their seams, selecting cloth in the fitting room. | `arrangement3d`, `design3d` |
| **5. Fit** | Left: tapes the cloth is tied to, volumes, and fit checked against measured garments. | `fit`, `measure3d`, `avatar` (measuring) |
| **6. Fabrics that look like fabrics** | Textures and their placement, material types, a fabric library, prints and graphics, colourways, the UV editor. | `fabric`, `graphic`, `colorway`, `uv`, `emulator` |
| **7. Trims** | Buttons, buttonholes, snaps, topstitching, piping, binding and zippers are there. Left: puckering, stitches from pictures, trims that are cloth themselves (piping, binding, tape), imported shapes as styles, imported objects that collide with the cloth. | `button`, `buttonhole`, `zipper`, `topstitch`, `puckering`, `piping`, `binding`, `trim`, `details3d`, `gluing`, `lacing` |
| **8. A fuller mannequin** | Built: joints, poses, movements, detailed measurements, skin. Left: hair and shoes, size sets, cup sizes, imported skeletons, more sizing standards. | `avatar` |
| **9. Interchange** | DXF (AAMA, ASTM) in and out, OBJ, glTF, FBX and USD in and out, PDF patterns. | `import`, `export`, `file` |
| **10. Production** | Grading and sizes, points of measure, print layout and markers, bill of materials. | `grading`, `pom`, `print-layout`, `bom` |
| **11. Pictures and motion** | Left: a path-traced render, lights one places, video, an animation timeline. | `render`, `animation`, `display` |
| **12. Around the garment** | Reviewing and comparing versions, modular garments, scripting, toolbars one arranges. | `review`, `modular`, `api`, `config`, `preferences`, `interface`, `ai`, `cloud` |

Some catalogue entries describe the reference product itself rather than a
function to build (`account`, `install`, `appendix`, `guide`, parts of
`cloud` and `ai`). They stay in the catalogue because the catalogue covers
the whole manual, and are closed as "not applicable" when their phase is
reached, with the reason written in the entry.

## Alongside the phases

- **Our own window.** A WebView2 window on Windows and a native window on
  Linux instead of a browser's application window; an iOS app.
- **Live control.** The MCP server and the command line driving the running
  application, not only project files.
- **Speed.** The solver on a worker thread in the interface, then natively
  inside the desktop shell, then on the GPU.
- **Catalogue in Spanish.** A person's review of the translated summaries,
  and options and behaviour notes translated too.
