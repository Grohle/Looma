<p align="center">
  <img src="docs/media/logo.svg" width="112" alt="Looma logo">
</p>

<h1 align="center">Looma</h1>

<p align="center">
  <b>Garment design the way a pattern maker thinks about it: cut the pieces, sew the edges, drape it on a body.</b>
</p>

---

Looma is a 3D garment design application: you draw flat patterns, sew
their edges together, arrange the pieces around a mannequin built from your
measurements, and a cloth simulation drapes the garment. It is written **from
scratch as a clean-room implementation**: an engine in Rust with **no external
crates**, an interface in TypeScript with no framework and no run-time
dependencies, a command line and an MCP server.

It is free for noncommercial use (see [Licence](#licence)).

![The interface: pattern table, fitting room and inspector](docs/media/ui-dark.png)

## What it does today (0.1.1)

The whole pipeline works from end to end, on a growing set of functions:
[docs/PROGRESS.md](docs/PROGRESS.md) says how many of the
[catalogue](#the-catalogue)'s are built, area by area, as the program itself
counts them.

- **Three columns and one button.** Left, what the garment is made of
  (pieces, seams, fabrics). Centre, the pattern table and the fitting room,
  side by side. Right, an inspector that edits whatever is selected, and the
  garment itself when nothing is. At the bottom, **Drape**.
- **Garment blocks**: a T-shirt, a skirt, a dress and trousers drafted to the
  mannequin's own measurements, already sewn and arranged, so the first
  drape is one click away.
- **Pattern table, with the tools and keys of a drawing program**: selection (V)
  with a frame to resize and turn pieces, direct selection (A) of points and
  handles, pen (P), add, remove and convert anchor points, curve an edge (K),
  rectangle and ellipse. Curves are Bézier. A card says how the tool in hand
  works. Everything can be undone, a whole drag at a time.
- **A window you arrange**: every option behind the mark in the corner, panels
  that are resized and folded away (Tab), the line between the two views, and a
  layout that gives way without cutting or covering anything, down to a phone.
- **Sewing**: click an edge, then the edge it joins; drag along an edge to sew
  part of it; one edge to several, or several to several, with Shift. Seams are
  listed as sentences (*Front ↔ Back, 39.0 cm*), can be switched off or drawn
  in, and a check warns when the two sides differ in length.
- **The cutting table**: align, space out and turn pieces, set an edge's length,
  divide it, darts, slash and spread, round or square a corner, join two pieces,
  unfold a half, notches, seam allowances, grain, notes and a table of pieces.
- **Production**, in a panel under the views: colourways side by side; grading, with
  a rule for each corner and size, nested sizes on the table and the garment worn in
  any of them; points of measure in every size and on the draped garment, with what
  they should be; the bill of materials;
  and the table of pieces, with versions to go back to.
- **Seeing the garment**: in its fabrics, with their thickness, see-through, as a mesh or
  with a colour per piece; pieces hidden or alone; a section; lights, backgrounds and
  saved views. Maps of strain, stress, pressure, distance to the body and fit, with their
  scale; stress and pressure are estimates from the fabric's stiffness, and the quick
  simulator's cloth is settled finely before it is judged. A tape measure on the garment
  and the mannequin that follows the cloth.
- **Placing pieces**: points and volumes round the mannequin, a handle to move and turn,
  standing a piece where you click, arranging by name.
- **Pictures** drawn by the engine, the same from the window and the command line: any
  size, transparent, every saved view, a turn as a numbered set of PNG.
- **The final render** (Render, beside the fitting room): a path tracer of the engine's own
  that clears up as you look, follows the camera or holds it, and renders a region. Lights
  of six kinds taken and turned in the room, presets, measured lamps (IES) and surroundings
  from a picture (HDR), a dome at a distance; a camera with exposure, depth of field and a
  panoramic lens; pictures, turns, films (AVI, animated PNG, GIF) and the timeline, in the
  colourways and graded sizes ticked, over a picture of your own if you like.
- **The timeline**, under the views: record the cloth as it is simulated, play it, key the
  camera, the lights, gravity and pins, move and scale keys, marks, and film the room. Keys
  as marks or as curves with handles; the camera seen in the room through its viewfinder and
  moved with a gizmo; its movement out to and in from glTF.
- **Remarks and reviews**: notes and lines drawn on the cloth; kept versions of the garment
  side by side with what differs between them; and every graded size draped side by side, or
  laid on the table, in rows, a row, a column or all in one room.
- **Preferences**: every key can be changed, steps, decimals, mouse, copies saved by
  themselves and offered again if the garment was left without saving.
- **Lines inside a piece** (I, then the pen, the rectangle or the ellipse): sew to
  them, gather along them, make them holes, cut the piece along them, take a new
  piece from them, or fold the cloth along them to an angle, as seams can be too.
- **Nesting** (N), to the left of the pattern table: what is pending and what is laid,
  the fabric it takes and how much of it is used. One button lays everything and goes
  on improving until you stop it. Each piece follows its own direction (one way, two,
  four, bias, free) and can match the fabric's design; pieces are dragged, turned and
  fixed by hand. Several rolls, resized by their edges; fabric doubled, with one fold or both
  selvedges to the middle, or open with fold lines drawn where it is folded, straight or at any
  angle; pieces cut on the fold and hands that come out in pairs. What is left over becomes remnants: limited,
  trimmed, named and kept for another garment. Out as DXF, DWG, PDF, SVG or HPGL.
- **Linked pieces**: a mirrored or identical copy that follows every edit of the
  other, with its seams if you want.
- **A mannequin from measurements**: height, bust, waist, hip and inseam
  shape a MakeHuman body until a tape measure around it reads the numbers you
  typed. Or choose a size from a **sizing standard** (EN 13402, ASTM D5585,
  JIS L 4005, the German DOB table and others: 16 published tables, each with
  its sources), or **import a body** from an OBJ, STL, PLY or glTF file: it is
  measured as it comes in.
- **A mannequin that moves**: 31 joints to drag, turn or type, eleven poses and three
  movements of Looma's own, yours kept in the project or in files. A garment draped in one
  pose is worn in another: the cloth goes along. Sixteen finer measurements, from neck to
  ankle, and shapes such as belly and seat.
- **Trims made here**: buttons, buttonholes and snaps placed by hand or in a row
  along an edge, and fastened, so that the simulator holds them together;
  topstitches with their stitch, thread, rows and distance, on an edge, a part of
  it or a seam; piping, binding, and zippers with a slider. All of it is geometry
  on the draped cloth, in the exports too, and comes in styles edited once.
- **Objects from other programs**: buttons, zipper pulls and buckles come in
  from the same file formats and can be fastened to a point of a piece, where
  they follow the cloth.
- **Hands on the garment**: in the fitting room, drag a piece to place it
  before draping, and drag the cloth itself to pull it once it is draped.
- **Two cloth simulators to choose from**: Looma's own, quick, and
  **Repackshot's**, several times slower, with bending and shear in measured
  units. With either, the cloth keeps out of itself, pieces have layers and can
  be frozen, pins hold the cloth, and elastics gather an edge.
- **Materials**: fourteen of Looma's and twenty-three from Repackshot (textiles,
  leather, rubber, silicone, neoprene), each with how it moves and how it looks.
- **Repackshot, both ways**: a garment is exported as a `.repack` project, with
  its fabrics as materials and a studio round it, and `.repack` models come in
  as mannequins or objects.
- **Files**: projects in one readable file (`.looma`); the way the
  garment hangs is kept in it; export the draped garment as OBJ, glTF, STL or PLY, and the patterns as SVG, DXF, DWG,
  HPGL or a true-size PDF in pages; bring patterns in from DXF, SVG and HPGL.
- **Command palette** (`Ctrl K`) over every command of the engine, each with
  a form built from its declared arguments.
- **Plugins** installed from a file: garment plugins that run the engine's
  commands in a sandbox without network, as one undo step, and Repackshot's
  image plugins over the picture of the fitting room. What they may do is
  shown before installing. See [docs/PLUGINS.md](docs/PLUGINS.md).
- **A command line and an MCP server** with the same commands as the
  interface, because all three are views of one registry. `render` draws the
  fitting room to a PNG without a window or a GPU, so an assistant can see
  what it made.
- **English and Spanish**, dark and light themes, both without colour: the
  only colour on screen is the garment's.

What it does **not** do yet, plainly: a mannequin from a file has no joints, imported
objects do not collide with the cloth, and there are no pleats made in one step,
image textures or final renders of its own. Its DXF files follow the public descriptions
of the apparel formats and have not been tried in other pattern CAD; its DWG files
(release 2000) are read without errors by GNU LibreDWG and have not been tried in
AutoCAD. With Repackshot's simulator, narrow shoulder straps may settle a little high.
Piping, binding and zipper tape follow the cloth without stiffening it, and trims do not
collide with it. These are in the
[roadmap](docs/ROADMAP.md).

## Install

Releases carry four files:

| Platform | File |
|---|---|
| Linux | `Looma-<version>-linux-x64.tar.gz`, or `looma_<version>_amd64.deb` |
| Windows | `Looma-<version>-windows-x64.zip` |
| Android | `Looma-<version>-android.apk` |

On the desktop the application opens in its own window through an installed
Chromium-family browser (Edge on Windows; Chromium, Chrome, Edge or Brave on
Linux), and falls back to the default browser. On Linux, file dialogs need
`zenity` or `kdialog`.

**Check for updates** in the menu looks for a new release on GitHub and installs
it when you press Install (the unpacked Linux and Windows copies and the Android
app; the `.deb` is left to the package manager). Looma also looks by itself when
it starts, at most once a day, and the same dialog has the switch to turn that
off. See [docs/HOST.md](docs/HOST.md#updates).

## Command line

```bash
looma-cli new shirt.looma --block t-shirt
looma-cli run shirt.looma fabric.add --preset denim
looma-cli inspect shirt.looma
looma-cli render shirt.looma -o shirt.png --view three-quarter
looma-cli export shirt.looma -o shirt.obj
looma-cli commands            # everything that can be done
looma-cli catalog sewing      # search the function catalogue
```

See [docs/CLI.md](docs/CLI.md).

## MCP

Any client that speaks the Model Context Protocol runs `looma-cli mcp` (see
[docs/CLI.md](docs/CLI.md#mcp) for the entry to add to its settings).

The server keeps one garment in memory and offers a dozen tools:
`new_project`, `open_project`, `save_project`, `list_commands`, `execute`,
`batch`, `inspect`, `doctor`, `drape`, `snapshot`, `export`, `import_model`,
`search_catalog`.
`execute` runs any command of the registry, so an assistant can do
everything the application can; `snapshot` returns a picture of the result.

## The catalogue

`catalog/` holds the contract of the product: **3,064 functions** of
professional garment-design software, in 52 areas, written in our own words
from the public manual of the reference product and covering every one of
its 1,001 articles (a test checks it). Each entry has a stable key, names in
English and Spanish, what it does, its options and the rules worth knowing
to rebuild it.

A function counts as *built* when a command of the engine names its key,
never because someone typed "done":

```bash
looma-cli catalog stats
```

## Build from source

Requirements: a stable Rust toolchain with the `wasm32-unknown-unknown`
target, and Node 22 for the interface.

```bash
cd engine
cargo test --workspace                 # the engine's tests
cargo build --release -p cc-cli        # target/release/looma-cli

cd ../ui
npm ci
npm run qa                             # types, build, tests (builds the engine as wasm first)
npm run dev                            # http://localhost:5174

cd ../engine
cargo build --release -p cc-app        # the desktop shell, with the interface inside

cd ..
tools/ci.sh                            # the whole gate, as run before every release
packaging/release.sh                   # build and verify every package (see packaging/README.md)
```

## How it is made

- `engine/` is a Rust workspace with **zero external crates** (`Cargo.lock`
  lists the workspace and nothing else; the local gate checks it): maths,
  JSON, 2D geometry, Delaunay meshing, readers for OBJ, STL, PLY and glTF,
  the cloth solver, a software renderer and a PNG writer are all written here.
- The mannequin's body, shape targets and skeleton are **MakeHuman's assets, released
  under CC0** (`engine/crates/cc-sim/data/`, with their provenance). Only the
  data is used; how it is shaped to measurements is this project's own code.
- **Everything is checked and built on the developer's machine**: `tools/ci.sh`
  is the gate, `packaging/release.sh` builds, verifies and publishes. There
  are no hosted CI workflows.
- The engine holds **all the logic**. The interface, the command line and
  the MCP server send it commands and show its answers.
- `ui/` is TypeScript with no framework and no run-time dependencies. The 3D
  view is WebGL 2 written by hand.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Clean room

Nothing in this repository is derived from the binaries, installers, project
files or assets of any other garment application. The catalogue was written
from public documentation, in our own words; the code was written from
public literature and first principles. The one third-party asset is the
MakeHuman body, which its authors placed in the public domain (CC0). `.gitignore` refuses the reference
product's file types as a second line of defence.

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE): free to use, study, change and share
for any noncommercial purpose. Commercial use needs a separate licence from
the copyright holder.
