# Architecture

Short on purpose. A rule that is here is enforced by a test or by CI; the
code's own comments say the rest.

## 1. The shape of it

```
            ┌────────────────────────── engine/ (Rust, no external crates) ─────────────────────────┐
            │  cc-core     maths, JSON, 2D geometry, the garment document, the .looma file         │
            │  cc-sim      pattern meshing, the mannequin (a distance field), the cloth solver      │
            │  cc-engine   the session, the command registry, blocks, exports, snapshots, catalogue │
            └───────┬───────────────────────────┬──────────────────────────────┬────────────────────┘
                    │                           │                              │
              cc-wasm (cdylib)             cc-cli (bin)                   cc-app (bin)
          the engine as WebAssembly     looma-cli            looma: the desktop
                    │                  commands + MCP server        shell, interface embedded
                    ▼
            ui/ (TypeScript, no framework, no run-time dependencies)
            served by: the desktop shell · the Android app · any web server
```

**The engine holds all the logic.** What a garment is, what can be done to
it, whether an edit is allowed, how cloth falls: all of it is Rust. The
interface draws state and sends commands. Nothing about garments is decided
twice, in two languages.

## 2. One registry of commands

`cc-engine/src/registry.rs` lists every command: id, titles and descriptions
in English and Spanish, typed arguments, the catalogue keys it implements.
`Session::execute(id, args)` is the only way to change a garment.

Everything else is a view of that list:

| View | How it uses the registry |
|---|---|
| Interface | buttons call `execute`; the palette lists every command and builds a form from its arguments |
| `looma-cli run` | turns `--argument value` into the command's arguments by their declared kind |
| MCP `execute`, `list_commands` | hands the list to the assistant, with a JSON Schema per command |
| Catalogue | a function is *built* when a command names its key |

So the interface, the command line and the MCP server cannot drift apart: a
command added to the engine is in all three at once.

An edit either succeeds completely and becomes one undo entry, or fails and
leaves the garment exactly as it was (the document is restored). Undo keeps
snapshots of the document; the steps of one drag share a `gesture` token and
collapse into one entry.

## 3. Rules

1. **Zero external crates in `engine/`.** Only `std`. `engine/Cargo.lock`
   lists the workspace crates and nothing else; the gate fails on any
   `source =` line. This is why the workspace has its own JSON, Delaunay triangulation,
   PNG and DEFLATE writers, software renderer and HTTP server.
2. **No `unsafe`** (`unsafe_code = "deny"` for the workspace), except the
   `ffi` module of `cc-wasm`, which is the WebAssembly boundary and nothing
   else.
3. **No run-time dependencies in `ui/`.** `package.json` has
   `devDependencies` only (TypeScript, Vite, Vitest). No framework, no icon
   or web fonts, no 3D library: the fitting room is WebGL 2 written by hand.
4. **Deterministic.** The same garment drapes to the same positions on every
   machine: `f32` everywhere, fixed iteration order, no clock, no threads in
   the solver, no hash-map iteration.
5. **Units.** Millimetres and degrees everywhere a value crosses a boundary
   (files, commands, the interface). Only inside the solver are lengths
   metres.
6. **Files are never trusted.** Reading a project checks every number and
   reference and is all or nothing; a file from a newer version is refused,
   not half understood.
7. **One scale of spacing.** Every gap, padding and margin in the stylesheets
   is a step of it (`--s1` to `--s5`), every control one of two heights, and
   buttons that stand together use one rule. Tests check it, and
   `ui/tools/ui-check.mjs` opens the window in Chrome at eight sizes, in both
   languages, and fails if anything is cut or covered. Parts measure
   themselves (container queries), not the window.
8. **The chrome is achromatic** in both themes; a test fails on any colour
   with a hue in the stylesheets. Every string exists in English and Spanish;
   a test checks that too.
9. **Clean room.** Nothing derived from another product's binaries or files.
   The catalogue is written from public documentation in our own words.
10. **A bug fixed comes with the test that fails without the fix.**

## 4. The pieces

### The document (`cc-core::doc`)

A garment is patterns, seams, fabrics, a mannequin and simulation settings.
A pattern is a closed outline of corner points, counter-clockwise, seen from
the outside of the garment; an edge runs from one corner to the next and may
pass through curve points as a smooth spline. An edge is named by the corner
it starts at. A seam joins two whole edges; since outlines run
counter-clockwise, two edges that face each other run in opposite directions
and are sewn start to end, which is right for every ordinary garment.

A pattern also has lines inside (`Inner`): open lines and closed shapes whose
points are like the outline's, so an edge of one is named, sewn and gathered the
same way. `Pattern::all_edges` is the list both share: outline first. One can be
a hole, a fold to an angle, or only a guide.

A pattern is placed twice: on the table (`position`, `rotation`) and in the
fitting room (`placement`: an origin, three angles and a radius it is wrapped
around).

### The mannequin (`cc-sim::human`, `surface`, `body`)

A body is a triangle mesh, whatever its source. The built-in one is
MakeHuman's base body with its shape targets (CC0 data, packed by
`tools/makehuman-import.py`); `human` mixes the targets, and `surface`
measures the result by slicing it horizontally and pulling a tape round each
slice. Bust, waist, hip and inseam are matched by the secant method: turn a
target, measure again, a few times over. A body imported from a file skips
the mixing and is only measured.

The same slicing finds the landmarks that blocks and arrangement need
(crotch, waist, bust, armpit, shoulder, the arm's axis), so nothing depends
on a particular mesh's vertex numbering.

`pose` is the skeleton: 31 joints of three angles each (`cc-core::figure`), shared among the 68
bones of `human-rig.bin` so that shoulders, hips and forearms keep their shape, with the skin
blended linearly between them. The angles of a right joint mean the mirror image of the left
one's. `reach` works angles out from places by damped least squares, within each joint's limits.
Landmarks follow the pose; what a tape reads does not, so blocks are drafted to the body standing
by itself and then put round it as it stands. The document says how the mannequin is asked to
stand; `session/avatar.rs` takes it there. While a garment hangs, the body moves at every second
frame, its grid is made again, coarser, and `Cloth::carry` takes each point of the cloth where the
skin it faces went.

A body brought from a file can be given the same skeleton (`rigging`): the built-in mannequin is made
to its measurements and stood as it stands, each point of the file's skin takes the bones of the
nearest points of the mannequin's that face the same way, and the skin is taken back to how the
skeleton stands by itself; the stance it came in becomes its pose. Hair and shoes (`accessories`) are
shells over chosen points of the skin, chosen on the body standing by itself and made over the posed
one, so they follow it; they are drawn and exported as objects of the room.

`body` turns the mesh into a grid of signed distances: exact within a band
of the surface, with the sign decided by three axis-aligned parity scans
voting. The cloth collides with that grid, so what is drawn is exactly what
the cloth rests on.

### The cloth (`cc-sim::mesh`, `cc-sim::cloth`)

Each outline edge is cut into equal pieces, and two sewn edges get the same
number of pieces, so a seam joins two meshes point to point. The inside is a
jittered triangular lattice, Delaunay-triangulated and trimmed to the
outline.

Lines inside a piece are laid over the mesh: cut like the outline's edges, joined
where they cross or come near the outline, and forced into the triangulation. A
fold turns the hinge between two triangles towards its angle, in both simulators
(`cloth::Held::fold`).

The solver is position based with compliant links (XPBD), small steps, one
fixed pass order. Draping has two phases: while any seam is open, gravity
waits and motion is heavily damped, so the pieces come together around the
body; once sewn, seams hold firmly and gravity is let go. Friction against
the body is dry (Coulomb). Fabric resistances from 0 to 100 map
logarithmically to link compliance.

Cloth against cloth (`contact`): every point is kept on its side of the
triangles it could reach in the frame; between layers, the higher one outside.

`rt-cloth` is **Repackshot's simulator**, copied by `tools/sync-repackshot.py`
and not edited by hand: its own parity scene gives the same bits here (a test).
Seams, pins, layers, the hand and the mannequin reach it through one hook, and
are the same code for both simulators (`cloth::Held`).


### Production (`cc-core::production`, `grade`, `cc-engine::nest`, `sheet`, `patternin`)

Sizes are not copies of the pieces: a piece is drawn once, in its base size, with how far
each corner moves in the others. `grade::in_size` gives the piece in any of them, with the
same ids, so seams, marks and measures hold; `Document::as_worn` is the garment the cloth is
cut from. What hangs from a piece names it by id, and `Document::settle` runs after every edit
to drop what names something gone and to give the colourway worn the looks the garment has.

`nest` lays pieces on a grid of cells each covers whole, so two never overlap; `sheet` is the
one drawing that SVG, DXF, `dwg`, HPGL and `pdf` write; `patternin` reads drawings into pieces.

### Nesting (`cc-engine::nest`, `session/production/marker.rs`)

Pieces are laid by cells, which cannot overlap whatever the shape, in an order and a
way each that are changed at random (from a number, so the same every time) and kept
when they take less fabric; then they slide together by exact geometry. A piece that
matches the design is put on it inside its cell. The interface calls `improve` again
and again: no call takes long, and any can be the last.

A fabric is its own roll (bolt 0) and other `Bolt`s: rolls, and remnants by their outline.
Pieces go to them in turn. On doubled fabric `fold.rs` gives the half that lies on the
fold and says which pieces come out of one cut. `remnants.rs` finds free fabric by cells;
those kept become bolts, and the interface also keeps them between garments (`stock.ts`).

### Trims (`cc-core::trims`, `cc-sim::fasten`, `cc-engine::trims`)

What is put on a garment points to a style, and each kind has a default one,
number 0. What goes along edges is a `Run`: a place on an edge, the way the
edges run, to a place on another. `Trims::settle` keeps all of it in step with
the pieces after every edit; cutting, mirroring, copying and joining pieces
call it by name.

The solver knows nothing of buttons: `fasten` turns a closed one into tacks
between the corners of the two triangles it goes through, which hold the two
places on each other although neither is a point of the mesh. `trims::Plan`
looks up once where on the mesh every thread and tooth is; following the cloth
is then a few multiplications, and the stitching is left out while it moves.
### Seeing (`cc-engine::look`, `render`, `session/seeing`, `cc-sim::maps`, `tape`)

How the garment is looked at belongs to the session, never to the document: `Look` holds it, the
commands of `session/seeing` change it (they have no undo), and the interface keeps it between
visits. `drawn_cloth`, `room_lines` and `Look::drawing_json` say what is drawn; the fitting room
(WebGL) and `render` (software) both draw that, with the same shading written twice, so a switch
changes both. `maps` compares each triangle with its flat shape along its threads; pressure is
what the skin must push with for the cloth's pull to be in balance. `tape` measures any surface:
rings are plane cuts through the welded seams, ways along it an A* search over points on the
mesh's edges, then pulled straight. A measure names its place on a pattern or on the skin and is
read again each time. Points of measure (`production`) are another thing: they are the garment's
own, per size, with what they should be.

### Round the garment (`cc-core::more`, `gather`, `cc-engine::script`, `session/{files,desk,table,modular,library,scripts}`)

What a project carries besides the garment itself is `More`: the sheet that describes it, its
earlier states (whole project texts, each read and checked only when it is opened), the guidelines
of the table, and the structure of a garment made of blocks (boxes, joined sides, edges tied to
sides, and the seams that come of them). `gather` takes part of a garment out as a garment of its
own and puts one garment into another, giving every identifier a new number. What a person keeps
from one garment to the next (how the table is shown, the tool bar, kept options, default files,
scripts, the library of blocks) is the session's `Desk`: the engine checks it, and the interface
stores the text `desk.save` gives and hands it back. A script is the commands of the registry one
to a line, read by `script`; it reaches nothing else, is bounded in steps, and runs as one change
that is undone whole, or leaves nothing when it fails.

### The interface (`ui/`)

`engine.ts` wraps the WebAssembly module (which imports nothing). `app.ts`
keeps what the engine has no business knowing: selection, tool, layout.
`view2d.ts` draws the pattern table from polylines the engine supplies and
turns gestures into commands; `view3d.ts` draws the fitting room. Panels are
functions that return DOM nodes and re-render on change.

### Plugins (`ui/src/plugins/`, `docs/PLUGINS.md`)

Third-party code, so it is the one part of the interface that trusts
nothing. `rpk` and `bundle` read the two packages, `manifest` checks what a
plugin says of itself, `store` keeps it. `sandbox` starts its worker inside
a frame whose policy has no network. `garment` judges every command a plugin
asks for against the engine's registry (what it does not know, it refuses)
and runs them on a copy of the garment in a second engine; only a run that
finished well is repeated on the real one, under one `gesture` token, which
makes it one undo entry. The package format and the image ABI are
Repackshot's and must stay compatible with it: a test opens a package its
own tool made.

### Hosts (`docs/HOST.md`)

The same static files run in the desktop shell (a local server with a
token, native file dialogs, files reached only through grants), in the
Android app (a WebView over the APK's assets, a small Java bridge for
saving) and in a plain browser.

Looking for a new version and installing it is the host's work too: the page
asks and shows, and has no network of its own.

## 5. Testing

| Where | What |
|---|---|
| `cargo test --workspace` | geometry, file round trips and refusals, meshing quality, the tape measure, draping of every block, undo, every command having a handler, the catalogue's schema and its coverage of the manual |
| `npm test` (in `ui/`) | the real engine module loaded in Node: commands, draping, mesh hand-over; strings in two languages; the achromatic rule |
| `node tools/plugins-check.mjs` | the plugin sandbox in a real Chrome, over the built interface or a running desktop shell (by hand: the gate does not need a browser) |
| `node tools/ui-check.mjs`, `production-check.mjs`, `trims-check.mjs` | the window, the production panel and the trims used as a person would in a real Chrome (by hand) |
| `npm run screenshot` | the built interface in headless Chrome, set up through URL parameters |
| `tools/ci.sh` | all of the above plus formatting, lints, the WebAssembly and Windows builds and the zero-dependency check: the gate before a push (`tools/install-hooks.sh`) and before a release |

There is no hosted CI: checks, builds and releases run on the developer's
machine (`packaging/README.md`).

## 6. What this structure fixes

The sibling project Repackshot keeps its document model and commands in
TypeScript and its engine in Rust, so rules exist twice, its command line
needs Node, and its MCP tools are a separate, smaller list. Here the model
and the commands are in the engine, the command line is one native binary,
and the three front ends share one registry. The interface is embedded in
the desktop binary instead of shipped beside it, and a release fails without
the Android signing key instead of falling back to a debug key.
