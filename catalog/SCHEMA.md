# Catalogue schema

The catalogue is the contract of the product: one entry per function of the
reference garment-design application (CLO), written in our own words from
its public manual. It is data, not prose: the engine embeds it, the CLI and
the MCP server report it, and tests check that it covers every article of
the public manual index (`source-index.tsv`).

There is one file per area, `catalog/<area>.json`, a JSON object:

```json
{
  "file": "sewing",
  "entries": [ Entry, ... ]
}
```

`source-index.tsv` lists every article of the public manual the catalogue was
written from; a test (`engine/crates/cc-engine/tests/catalogue.rs`) checks
that every one of them is cited by some entry, that keys are unique and that
every entry follows this schema. `notes/` holds "how it works" notes per
batch of the manual, written while cataloguing.

## Entry

| Field      | Type            | Required | Meaning |
|------------|-----------------|----------|---------|
| `key`      | string          | yes | Stable id, `area.feature` or `area.feature.variant`. Lowercase `a-z0-9-`, dot separated, 2 to 4 segments. Never renamed once published. |
| `area`     | string          | yes | One of the areas listed below. Equals the first segment of `key`. |
| `name`     | string          | yes | Our name for the function, English, sentence case, at most 48 characters. |
| `name_es`  | string          | yes | The same in Spanish (Spain). |
| `ref`      | string          | yes | What the reference product calls it (its own label), for people coming from it. |
| `kind`     | string          | yes | `tool` (an interactive mode of the pointer), `action` (a one-shot command), `property` (a value edited in an inspector), `panel` (a window or panel), `mode` (a workspace or display mode), `format` (a file format, import or export), `setting` (a preference), `asset` (library content), `concept` (background a user must know, no control of its own). |
| `summary`  | string          | yes | What it does, one to three sentences, in our own words. Never a sentence copied from the manual. |
| `summary_es` | string        | no  | The summary in Spanish. Machine-translated from `summary` and not yet reviewed by a person; `summary` is the reference. |
| `where`    | string          | yes | Where it lives in the reference product: window, toolbar or menu path. `""` when the manual does not say. |
| `shortcut` | string          | no  | The reference shortcut as documented (Windows form), e.g. `Ctrl+Q`. |
| `params`   | array of Param  | no  | Options, fields and modifiers: everything a user can set or hold while using it. |
| `behaviour`| array of string | no  | Rules worth knowing to rebuild it: constraints, defaults, units, limits, what it needs, what it changes, edge cases, interactions with other functions. One fact per string. |
| `since`    | string          | no  | Version of the reference product that introduced or changed it, when the manual says so. |
| `platform` | string          | no  | `desktop-only`, `online-only` or similar, when the manual limits it. |
| `sources`  | array of number | yes | Article ids from `source-index.tsv` the entry was written from. At least one. |
| `closed`   | object          | no  | Only for an entry that describes the reference product itself rather than a function to build (its accounts, installers, licences, online services): `{"reason": "…", "reason_es": "…"}`, why it is not applicable, in both languages. A closed entry is neither built nor left, and no command may name it. |

## Param

```json
{ "name": "Particle distance", "type": "length", "range": "1-20 mm", "default": "20 mm", "note": "Smaller means a finer mesh and slower simulation." }
```

`type` is one of `bool`, `int`, `number`, `length`, `angle`, `percent`,
`enum`, `color`, `text`, `file`, `modifier` (a key or mouse button held
while using the tool), `choice-list`. `range`, `default` and `note` are
optional; give them only when the manual states them. For `enum`, put the
options in `range`, separated by ` | `.

## Rules

0. Whether a function is built is not written here. It is worked out: a
   function is built when a command of the engine's registry names its key.
   Whether it is not applicable is written here, with its reason (`closed`),
   because it is a decision about the entry, not a fact about the code.
1. One entry per function a user can invoke or set, not per article. An
   article that documents six tools yields six entries; six articles on one
   tool yield one entry with six sources.
2. Every article in the files you were given must appear in the `sources`
   of at least one entry. Articles with no product function (billing,
   training, licences) go into one `concept` entry per topic.
3. Own words. Names of menus, tools and options are facts and are kept
   as they are; sentences are rewritten.
4. Nothing is invented. If the manual does not give a range or a default,
   leave the field out.
5. Valid JSON, UTF-8, two-space indentation.

## Areas

`pattern` `pattern-edit` `pattern-info` `arrangement2d` `dart-pleat`
`grading` `pom` `print-layout` `guide` `sewing` `design3d` `details3d`
`arrangement3d` `mesh` `pin` `measure3d` `simulation` `fit` `gluing`
`lacing` `fabric` `emulator` `graphic` `colorway` `uv` `display` `button`
`buttonhole` `topstitch` `puckering` `piping` `binding` `zipper` `trim`
`bom` `avatar` `animation` `render` `review` `ai` `file` `import` `export`
`api` `modular` `cloud` `config` `preferences` `interface` `install`
`appendix` `account`
