# Command line and MCP

`looma-cli` is one native program with no run-time requirements. It
holds no logic of its own: it reads a project into a session of the engine,
runs commands from the engine's registry, and writes the result. What it can
do is what `looma-cli commands` lists, which is also what the
interface can do.

Lengths are millimetres and angles degrees, everywhere.

## Projects

```bash
looma-cli new shirt.looma --block t-shirt --body female --name "Summer shirt"
looma-cli inspect shirt.looma            # pieces, seams, fabrics, mannequin
looma-cli inspect shirt.looma --json     # the same, for programs
looma-cli doctor shirt.looma             # problems worth fixing
```

Blocks are `t-shirt`, `skirt`, `dress` and `trousers`, drafted to the
mannequin's measurements.

## Running commands

```bash
looma-cli commands                        # every command, by group
looma-cli help seam.add                   # one command's arguments
looma-cli run shirt.looma <command> [--argument value ...]
```

`run` executes one command and saves the project if the command changed it.
Arguments are the command's own, with `_` written as `-`:

```bash
looma-cli run shirt.looma fabric.add --preset denim --name "Indigo"
looma-cli run shirt.looma pattern.add-rectangle --width 180 --height 120 --name Pocket
looma-cli run shirt.looma avatar.set --waist 760 --hip 1010
looma-cli run shirt.looma seam.add --pattern-a 10 --point-a 3 --pattern-b 19 --point-b 14
```

Pieces, points, seams and fabrics are named by the numeric ids `inspect`
shows. An edge of a piece is named by the corner point it starts at
(outlines run counter-clockwise).

`--json '<object>'` gives the arguments as JSON instead, `--dry-run` runs the
command without saving. `batch <file> <script.json>` runs a JSON list of
`[command, arguments]` pairs and saves only if every one succeeds.

## Mannequins and objects

```bash
looma-cli run shirt.looma avatar.standards --dry-run        # the sizing standards and their sizes
looma-cli run shirt.looma avatar.size --standard en-13402-women --size 96
looma-cli run shirt.looma avatar.import --file body.obj     # a body of your own (OBJ, STL, PLY, glTF, GLB)
looma-cli run shirt.looma prop.add --file button.glb        # an object: a button, a zipper pull
looma-cli run shirt.looma prop.attach --prop 61 --pattern 10 --x 0 --y 120
```

The built-in mannequin has joints. Angles are degrees from how it stands by itself, and the
same ones on the other side are the mirror image. A garment that hangs on it goes along as it is
simulated:

```bash
looma-cli run shirt.looma sim.drape
looma-cli run shirt.looma avatar.pose --pose sitting
looma-cli run shirt.looma sim.drape                          # the mannequin sits down, dressed
looma-cli run shirt.looma avatar.joint --joint left-elbow --bend 60 --symmetric
looma-cli run shirt.looma avatar.reach --joint left-wrist --x 260 --y 1150 --z 330
looma-cli run shirt.looma avatar.load-pose --file mine.lpose
looma-cli run shirt.looma avatar.detail --measure neck --value 360
looma-cli run shirt.looma avatar.measurements --dry-run      # what was asked and what the tape reads
```

An imported body has no skeleton and keeps its pose and measurements.

An imported body must stand upright with its arms away from its sides; it is
measured as it comes in. `--unit` (`mm`, `cm`, `m`, `in`) and `--up z` say
how the file is drawn when that cannot be told from its size.

## Seeing and exporting

```bash
looma-cli render shirt.looma -o shirt.png --view front --size 900x1200
looma-cli render shirt.looma -o fit.png --map fit           # or strain, stress, pressure, distance
looma-cli render shirt.looma -o shirt.png --look look.lview # as the fitting room was set up
looma-cli render shirt.looma -o turn.png --turntable 36 --transparent   # turn-001.png ... turn-036.png
looma-cli export shirt.looma -o shirt.obj --avatar
looma-cli export shirt.looma -o shirt.repack --avatar   # a Repackshot project, ready to render
looma-cli run shirt.looma sim.settings --solver repackshot
looma-cli export shirt.looma -o shirt.svg     # patterns at true size
looma-cli export shirt.looma -o shirt.dxf     # outlines for CAD and cutting
looma-cli export shirt.looma -o shirt.pdf     # true size, in A4 pages to put together
looma-cli export shirt.looma -o shirt.dwg     # the same drawing for AutoCAD and others (release 2000)
looma-cli export shirt.looma -o shirt.plt     # HPGL, for a plotter or a cutter
looma-cli export shirt.looma -o shirt.glb     # the draped garment; also .stl and .ply
looma-cli run shirt.looma import.patterns --file old.dxf
looma-cli run shirt.looma marker.nest         # the pieces laid on their fabric
looma-cli run shirt.looma marker.nest --mode improve --round 1    # on from how they lie
```

`render` and OBJ export drape the garment first: until it comes to rest, or
for `--frames <n>` frames of 1/60 s (`--frames 0` shows the pieces as
arranged). `render` needs no window and no GPU; views are `front`, `back`,
`left`, `right` and `three-quarter`. `--look` reads the settings the
interface saves from its View panel (the text of `view.settings`): styles,
map, lights, background, what is hidden and the saved views. Measures and
maps come with their numbers; the pictures obey the same switches as the
fitting room.

## The catalogue

```bash
looma-cli catalog stats                   # functions per area, and how many are built
looma-cli catalog zipper --limit 5        # search, in English or Spanish
looma-cli catalog --area sewing --json
```

## Exit status

`0` success, `1` the command failed (a sentence on standard error says why),
`2` the command line itself was wrong.

## MCP

`looma-cli mcp` speaks the Model Context Protocol over standard input
and output.

```json
{ "mcpServers": { "looma": { "command": "looma-cli", "args": ["mcp"] } } }
```

The server keeps one garment in memory for as long as it runs. Nothing is
written to disk until `save_project`, `export`, or `snapshot` with a path.

| Tool | Does |
|---|---|
| `new_project` | Starts a garment, optionally from a block. |
| `open_project`, `save_project` | Read and write `.looma` files. |
| `list_commands` | The commands `execute` accepts, with a JSON Schema of each one's arguments. |
| `execute` | Runs any command of the registry. |
| `batch` | Runs several; if one fails, the edits before it are undone. |
| `inspect`, `doctor` | Describe the garment and its problems. |
| `drape` | Simulates until rest, or for a number of frames. |
| `snapshot` | Returns a picture of the fitting room (and can write it to a `.png`). |
| `export` | Writes `.repack`, `.obj`, `.glb`, `.stl`, `.ply`, `.svg`, `.dxf`, `.dwg`, `.plt`, `.pdf` or `.csv`. |
| `import_model` | Brings a 3D model file in as the mannequin or as an object. |
| `search_catalog` | Searches the function catalogue. |

A failed command is a tool result with `isError`, not a protocol error, so
an assistant can read why and try again. The server writes only files whose
names end in `.looma`, `.png` or one of the extensions of `export`.
