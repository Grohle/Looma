//! What a person keeps from one garment to the next: how the table and the window are set, options of
//! exports under a name, what new garments start with, scripts and the library of blocks. The engine
//! checks all of it; the interface stores the text that `desk.save` gives and hands it back.

use super::library::Library;
use super::scripts::Shelf;
use super::table::Table;
use super::Session;
use crate::command::{Args, CommandError, CommandResult, Effect};
use crate::{materials, registry};
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::more::{Row, CATEGORIES, MAX_ROWS};
use cc_core::project::clean_name;

pub const FORMAT: &str = "looma-settings";
pub const EXTENSION: &str = "lset";
/// The parts of the settings that can be saved and opened by themselves.
pub const PARTS: &[&str] =
    &["preferences", "shortcuts", "table", "window", "presets", "defaults", "scripts", "library"];
pub const VIEWS: &[&str] = &["both", "table", "room", "nest"];
pub const STARTS: &[&str] = &["last", "both", "table", "room", "nest"];
pub const DEFAULTS: &[&str] = &["garment", "simulation", "sheet", "fabric"];
const MAX_PRESETS: usize = 500;
/// The tools of the table, in the order and the groups they come in.
pub const TOOLS: &[&[&str]] = &[
    &["select", "direct"],
    &["pen", "add", "remove", "convert", "bend"],
    &["rectangle", "ellipse"],
    &["sew", "trim", "grade", "measure", "hand"],
];
/// Ready-made arrangements: every tool by itself, the groups folded, only what drawing asks, only what
/// finishing a pattern asks.
pub const BARS: &[&str] = &["open", "folded", "designer", "pattern-maker"];

/// Options of a command under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub id: Id,
    pub name: String,
    pub command: &'static str,
    pub args: Json,
}

/// The tools of one button of the bar: the first is the one it shows.
pub type Group = Vec<&'static str>;

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub groups: Vec<Group>,
    /// Arrangements a person gave a name to.
    pub kept: Vec<(String, Vec<Group>)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Defaults {
    /// A whole project to open when the application starts.
    pub garment: Option<String>,
    /// As `sim.settings` takes them.
    pub simulation: Option<Json>,
    pub sheet: Option<Vec<Row>>,
    /// A material new fabrics are given.
    pub fabric: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct Desk {
    pub table: Table,
    pub views: usize,
    pub start: usize,
    /// Goes up when the window is to go back to how it came, and the interface's answer to that.
    pub reset: u32,
    pub bar: Bar,
    pub presets: Vec<Preset>,
    pub defaults: Defaults,
    pub scripts: Shelf,
    pub library: Library,
    /// Goes up with every change of what is stored.
    pub kept: u32,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk {
            table: Table::default(),
            views: 0,
            start: 0,
            reset: 0,
            bar: Bar { groups: ready(0), kept: Vec::new() },
            presets: Vec::new(),
            defaults: Defaults::default(),
            scripts: Shelf::default(),
            library: Library::default(),
            kept: 0,
        }
    }
}

fn ready(preset: usize) -> Vec<Group> {
    let folded = || TOOLS.iter().map(|g| g.to_vec()).collect::<Vec<Group>>();
    let only = |names: &[&'static str]| names.iter().map(|n| vec![*n]).collect();
    match preset {
        0 => TOOLS.iter().flat_map(|g| g.iter().map(|t| vec![*t])).collect(),
        1 => folded(),
        2 => only(&["select", "direct", "pen", "rectangle", "ellipse", "sew", "trim"]),
        _ => only(&["select", "direct", "pen", "add", "remove", "bend", "sew", "grade", "measure"]),
    }
}

fn groups_json(groups: &[Group]) -> Json {
    Json::Arr(groups.iter().map(|g| Json::Arr(g.iter().map(|t| Json::str(*t)).collect())).collect())
}

/// Groups of known tools, none of them twice and none empty.
fn read_groups(json: &Json) -> Result<Vec<Group>, CommandError> {
    let wrong = || CommandError::bad("the tools are a list of groups, each a list of names of tools");
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for g in json.as_array().ok_or_else(wrong)? {
        let mut group = Vec::new();
        for t in g.as_array().filter(|g| !g.is_empty()).ok_or_else(wrong)? {
            let name = t.as_str().ok_or_else(wrong)?;
            let known = TOOLS.iter().flat_map(|g| g.iter()).find(|k| **k == name);
            let known = *known.ok_or_else(|| CommandError::bad(format!("there is no tool '{name}'")))?;
            if seen.contains(&known) {
                return Err(CommandError::bad(format!("'{known}' is in two places")));
            }
            seen.push(known);
            group.push(known);
        }
        out.push(group);
    }
    if out.is_empty() {
        return Err(CommandError::refused("a bar without tools would leave nothing to work with"));
    }
    Ok(out)
}

impl Desk {
    /// What the interface needs at every change; the texts kept are asked for apart.
    pub fn to_json(&self) -> Json {
        let presets = self.presets.iter().map(|p| {
            Json::obj()
                .with("id", p.id.into())
                .with("name", Json::str(&p.name))
                .with("command", Json::str(p.command))
                .with("args", p.args.clone())
        });
        let d = &self.defaults;
        Json::obj()
            .with("kept", self.kept.into())
            .with("views", Json::str(VIEWS[self.views]))
            .with("start", Json::str(STARTS[self.start]))
            .with("reset", self.reset.into())
            .with("bar", self.bar_json())
            .with("presets", Json::Arr(presets.collect()))
            .with(
                "defaults",
                Json::obj()
                    .with("garment", d.garment.is_some().into())
                    .with("simulation", d.simulation.is_some().into())
                    .with("sheet", d.sheet.is_some().into())
                    .with("fabric", d.fabric.map_or(Json::Null, Json::str)),
            )
            .with("scripts", self.scripts.summary())
            .with("library", self.library.summary())
    }

    fn bar_json(&self) -> Json {
        let named = (0..BARS.len()).find(|&k| ready(k) == self.bar.groups).map(|k| BARS[k].to_string());
        let own = || self.bar.kept.iter().find(|k| k.1 == self.bar.groups).map(|k| k.0.clone());
        let kept = self.bar.kept.iter().map(|(name, groups)| {
            Json::obj().with("name", Json::str(name)).with("groups", groups_json(groups))
        });
        Json::obj()
            .with("groups", groups_json(&self.bar.groups))
            .with("preset", named.or_else(own).map_or(Json::Null, Json::str))
            .with("kept", Json::Arr(kept.collect()))
    }

    fn read_bar(&mut self, json: &Json) -> Result<(), CommandError> {
        let groups = read_groups(json.get("groups").unwrap_or(&Json::Null))?;
        let mut kept = Vec::new();
        for k in json.get("kept").and_then(Json::as_array).unwrap_or(&[]).iter().take(100) {
            let name = clean_name(k.get("name").and_then(Json::as_str).unwrap_or(""));
            kept.push((name, read_groups(k.get("groups").unwrap_or(&Json::Null))?));
        }
        self.bar = Bar { groups, kept };
        Ok(())
    }
}

fn rows_json(rows: &[Row]) -> Json {
    let row = |r: &Row| {
        Json::obj().with("category", Json::str(CATEGORIES[r.category])).with("text", Json::str(&r.text))
    };
    Json::Arr(rows.iter().map(row).collect())
}

pub fn read_rows(json: &Json) -> Result<Vec<Row>, CommandError> {
    let wrong = || CommandError::refused("the sheet is not a list of categories and texts");
    let list = json.as_array().filter(|l| l.len() <= MAX_ROWS).ok_or_else(wrong)?;
    list.iter()
        .map(|r| {
            let category = r.get("category").and_then(Json::as_str);
            let category =
                category.and_then(|c| CATEGORIES.iter().position(|x| *x == c)).ok_or_else(wrong)?;
            let text = r.get("text").and_then(Json::as_str).ok_or_else(wrong)?;
            Ok(Row { category, text: cc_core::more::clean_text(text) })
        })
        .collect()
}

pub fn parse(text: &str) -> Result<Json, CommandError> {
    let json = Json::parse(text).map_err(|e| CommandError::refused(format!("the file is not JSON: {e}")))?;
    if json.get("format").and_then(Json::as_str) != Some(FORMAT) {
        return Err(CommandError::refused("the file is not one of Looma's settings"));
    }
    Ok(json)
}

impl Session {
    /// The settings of a command as it may be run later: known arguments, of the right kind.
    fn options_of(&self, command: &str, args: &Json) -> Result<&'static str, CommandError> {
        let spec = registry::find(command)
            .ok_or_else(|| CommandError::bad(format!("there is no command '{command}'")))?;
        let fields = args.as_object().ok_or_else(|| CommandError::bad("the options must be an object"))?;
        for (name, _) in fields {
            if !spec.params.iter().any(|p| p.name == name) {
                return Err(CommandError::bad(format!("{command} has no argument '{name}'")));
            }
        }
        Ok(spec.id)
    }

    fn add_preset(&mut self, name: &str, command: &str, args: Json) -> Result<Id, CommandError> {
        let command = self.options_of(command, &args)?;
        let presets = &mut self.desk.presets;
        let name = clean_name(name);
        // The same name for the same command is the same preset, made again.
        if let Some(p) = presets.iter_mut().find(|p| p.command == command && p.name == name) {
            p.args = args;
            return Ok(p.id);
        }
        if presets.len() >= MAX_PRESETS {
            return Err(CommandError::refused("there are already as many presets as there can be"));
        }
        let id = presets.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        presets.push(Preset { id, name, command, args });
        Ok(id)
    }

    fn part_json(&self, part: &str) -> Json {
        let d = &self.desk;
        let preferences = self.seeing.preferences.to_json();
        match part {
            "preferences" => {
                let fields = preferences.as_object().unwrap_or(&[]);
                Json::Obj(fields.iter().filter(|f| f.0 != "shortcuts").cloned().collect())
            }
            "shortcuts" => preferences.get("shortcuts").cloned().unwrap_or(Json::Null),
            "table" => {
                let table = Table { before: Vec::new(), frame: (0, None), ..d.table.clone() };
                let json = table.to_json();
                let fields = json.as_object().unwrap_or(&[]);
                Json::Obj(fields.iter().filter(|f| f.0 != "before" && f.0 != "frame").cloned().collect())
            }
            "window" => Json::obj().with("start", Json::str(STARTS[d.start])).with("bar", d.bar_json()),
            "presets" => d.to_json().get("presets").cloned().unwrap_or(Json::Null),
            "defaults" => {
                let d = &d.defaults;
                Json::obj()
                    .with("garment", d.garment.as_ref().map_or(Json::Null, Json::str))
                    .with("simulation", d.simulation.clone().unwrap_or(Json::Null))
                    .with("sheet", d.sheet.as_ref().map_or(Json::Null, |r| rows_json(r)))
                    .with("fabric", d.fabric.map_or(Json::Null, Json::str))
            }
            "scripts" => d.scripts.to_json(),
            _ => d.library.to_json(),
        }
    }

    fn save_desk(&self, a: &Args<'_>) -> CommandResult {
        let only = a.choice("part")?;
        let mut json = Json::obj().with("format", Json::str(FORMAT)).with("version", 1u32.into());
        for part in PARTS.iter().filter(|p| only.is_none_or(|o| o == **p)) {
            json.set(part, self.part_json(part));
        }
        Ok(Json::obj().with("text", Json::str(json.to_pretty())).with("extension", Json::str(EXTENSION)))
    }

    /// Runs a command of the preferences with one argument at a time, as a person would.
    fn settle_fields(
        &mut self,
        command: &str,
        json: &Json,
        rename: &[(&str, &str)],
    ) -> Result<(), CommandError> {
        for (name, value) in json.as_object().unwrap_or(&[]) {
            let name = rename.iter().find(|r| r.0 == name).map_or(name.as_str(), |r| r.1);
            if !value.is_null() {
                self.execute(command, &Json::obj().with(name, value.clone()))?;
            }
        }
        Ok(())
    }

    fn read_desk(&mut self, json: &Json, only: Option<&str>) -> Result<Vec<Json>, CommandError> {
        let mut done = Vec::new();
        for part in PARTS.iter().filter(|p| only.is_none_or(|o| o == **p)) {
            let Some(v) = json.get(part).filter(|v| !v.is_null()) else { continue };
            match *part {
                "preferences" => {
                    for (k, unit) in registry::UNITS.iter().enumerate() {
                        if let Some(d) = v.get("decimals").and_then(Json::as_array).and_then(|d| d.get(k)) {
                            let args =
                                Json::obj().with("decimals", d.clone()).with("decimals_of", Json::str(*unit));
                            self.execute("session.preferences", &args)?;
                        }
                    }
                    let rest = v.as_object().unwrap_or(&[]).iter().filter(|f| f.0 != "decimals").cloned();
                    self.settle_fields("session.preferences", &Json::Obj(rest.collect()), &[])?;
                }
                "shortcuts" => {
                    self.execute("session.shortcut", &Json::obj().with("reset", true.into()))?;
                    for s in v.as_array().unwrap_or(&[]) {
                        self.execute("session.shortcut", s)?;
                    }
                }
                "table" => {
                    let fields = v.as_object().unwrap_or(&[]);
                    for (name, value) in fields {
                        match name.as_str() {
                            "show" => self.settle_fields("table.show", value, &[])?,
                            "style" => self.settle_fields(
                                "table.style",
                                &Json::obj().with("style", value.clone()),
                                &[],
                            )?,
                            "origin" => {
                                let [x, y] = value.as_array().unwrap_or(&[]) else { continue };
                                let args =
                                    Json::obj().with("origin_x", x.clone()).with("origin_y", y.clone());
                                self.execute("table.settings", &args)?;
                            }
                            _ => self.settle_fields(
                                "table.settings",
                                &Json::obj().with(name, value.clone()),
                                &[],
                            )?,
                        }
                    }
                }
                "window" => {
                    self.settle_fields(
                        "window.arrange",
                        &Json::obj().with("start", v.get("start").cloned().unwrap_or(Json::Null)),
                        &[],
                    )?;
                    if let Some(bar) = v.get("bar") {
                        self.desk.read_bar(bar)?;
                    }
                }
                "presets" => {
                    for p in v.as_array().unwrap_or(&[]) {
                        let text = |k: &str| p.get(k).and_then(Json::as_str).unwrap_or("");
                        self.add_preset(
                            text("name"),
                            text("command"),
                            p.get("args").cloned().unwrap_or(Json::obj()),
                        )?;
                    }
                }
                "defaults" => self.read_defaults(v)?,
                "scripts" => self.desk.scripts.read(v)?,
                _ => self.desk.library.read(v)?,
            }
            done.push(Json::str(*part));
        }
        Ok(done)
    }

    fn read_defaults(&mut self, v: &Json) -> Result<(), CommandError> {
        let mut d = Defaults::default();
        if let Some(text) = v.get("garment").and_then(Json::as_str) {
            cc_core::project::read(text).map_err(|e| CommandError::refused(e.to_string()))?;
            d.garment = Some(text.to_string());
        }
        if let Some(sim) = v.get("simulation").filter(|s| !s.is_null()) {
            self.options_of("sim.settings", sim)?;
            d.simulation = Some(sim.clone());
        }
        if let Some(rows) = v.get("sheet").filter(|s| !s.is_null()) {
            d.sheet = Some(read_rows(rows)?);
        }
        if let Some(key) = v.get("fabric").and_then(Json::as_str) {
            let known = materials::KEYS.iter().find(|k| **k == key);
            d.fabric =
                Some(known.ok_or_else(|| CommandError::refused(format!("there is no material '{key}'")))?);
        }
        self.desk.defaults = d;
        Ok(())
    }

    fn load_desk(&mut self, a: &Args<'_>) -> CommandResult {
        let json = parse(a.text("text")?.unwrap_or(""))?;
        let (desk, preferences) = (self.desk.clone(), self.seeing.preferences.clone());
        match self.read_desk(&json, a.choice("part")?) {
            Ok(done) if !done.is_empty() => Ok(Json::obj().with("parts", Json::Arr(done))),
            other => {
                (self.desk, self.seeing.preferences) = (desk, preferences);
                match other {
                    Err(e) => Err(CommandError::refused(format!("the settings are damaged: {e}"))),
                    Ok(_) => Err(CommandError::refused("there is nothing in that file to open here")),
                }
            }
        }
    }

    fn set_default(&mut self, a: &Args<'_>) -> CommandResult {
        let clear = a.flag("clear")?.unwrap_or(false);
        let what = a.choice("what")?.unwrap_or("");
        let text = if what == "garment" && !clear { Some(self.project_text()) } else { None };
        let d = &mut self.desk.defaults;
        match what {
            _ if clear => match what {
                "garment" => d.garment = None,
                "simulation" => d.simulation = None,
                "sheet" => d.sheet = None,
                _ => d.fabric = None,
            },
            "garment" => d.garment = text,
            "simulation" => d.simulation = Some(sim_args(&self.doc)),
            "sheet" => d.sheet = Some(self.doc.more.rows.clone()),
            _ => {
                let key = a.choice("material")?.ok_or_else(|| CommandError::bad("which material?"))?;
                d.fabric = materials::KEYS.iter().find(|k| **k == key).copied();
            }
        }
        Ok(Json::obj())
    }

    /// Gives a new garment what the person wants new garments to start with.
    pub(super) fn dress_new(&mut self) {
        let d = self.desk.defaults.clone();
        if let Some(rows) = d.sheet {
            self.doc.more.rows = rows;
        }
        if let Some(sim) = d.simulation {
            let _ = self.nested("sim.settings", &sim);
        }
        for id in self.doc.fabrics.iter().map(|f| f.id).collect::<Vec<_>>() {
            self.dress_fabric(id);
        }
    }

    pub(super) fn dress_fabric(&mut self, id: Id) {
        if let Some(material) = self.desk.defaults.fabric.and_then(materials::find) {
            if let Some(f) = self.doc.fabric_mut(id) {
                materials::apply(f, &material, false);
            }
        }
    }

    fn arrange_bar(&mut self, a: &Args<'_>) -> CommandResult {
        if let Some(text) = a.text("groups")? {
            let json =
                Json::parse(text).map_err(|e| CommandError::bad(format!("the groups are not JSON: {e}")))?;
            self.desk.bar.groups = read_groups(&json)?;
            return Ok(self.desk.bar_json());
        }
        let bar = &mut self.desk.bar;
        if let Some(tool) = a.choice("hide")? {
            let mut left: Vec<Group> = bar.groups.clone();
            left.iter_mut().for_each(|g| g.retain(|t| *t != tool));
            left.retain(|g| !g.is_empty());
            if left.is_empty() {
                return Err(CommandError::refused("a bar without tools would leave nothing to work with"));
            }
            bar.groups = left;
        }
        if let Some(tool) = a.choice("ungroup")? {
            let k = bar.groups.iter().position(|g| g.contains(&tool));
            let k = k.ok_or_else(|| CommandError::refused("that tool is not on the bar"))?;
            let alone: Vec<Group> = bar.groups[k].iter().map(|t| vec![*t]).collect();
            bar.groups.splice(k..=k, alone);
        }
        if let Some(name) = a.text("preset")? {
            let own = bar.kept.iter().find(|k| k.0 == name).map(|k| k.1.clone());
            let made = BARS.iter().position(|b| *b == name).map(ready);
            bar.groups = made
                .or(own)
                .ok_or_else(|| CommandError::refused(format!("there is no bar called '{name}'")))?;
        }
        if let Some(name) = a.text("keep")? {
            let name = clean_name(name);
            if BARS.contains(&name.as_str()) {
                return Err(CommandError::refused("that name is one of Looma's own"));
            }
            bar.kept.retain(|k| k.0 != name);
            bar.kept.push((name, bar.groups.clone()));
        }
        if let Some(name) = a.text("forget")? {
            let before = bar.kept.len();
            bar.kept.retain(|k| k.0 != name);
            if bar.kept.len() == before {
                return Err(CommandError::refused(format!("there is no bar called '{name}' to forget")));
            }
        }
        Ok(self.desk.bar_json())
    }

    pub(super) fn query_desk(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "desk.save" => self.save_desk(a),
            "window.commands" => self.commands_for(a),
            "project.starting" => {
                Ok(Json::obj()
                    .with("text", self.desk.defaults.garment.as_ref().map_or(Json::Null, Json::str)))
            }
            "preset.fill" => (|| {
                let id = a.need_id("preset")?;
                let p = self.desk.presets.iter().find(|p| p.id == id);
                let p = p.ok_or_else(|| CommandError::not_found("preset", id))?;
                Ok(Json::obj().with("command", Json::str(p.command)).with("args", p.args.clone()))
            })(),
            _ => return None,
        })
    }

    /// Commands that can work on what is picked, by what they are about.
    fn commands_for(&self, a: &Args<'_>) -> CommandResult {
        let on = a.choice("on")?.unwrap_or("everything");
        let given: &[&str] = match on {
            "pattern" => &["pattern", "patterns"],
            "point" => &["pattern", "point", "points", "patterns"],
            "line" => &["line", "lines", "pattern"],
            "seam" => &["seam", "seams"],
            "fabric" => &["fabric"],
            "object" => &["prop", "objects"],
            "guide" => &["guide"],
            _ => &[],
        };
        let mut groups: Vec<(&str, Vec<Json>)> = Vec::new();
        for spec in registry::COMMANDS {
            let fits = if on == "everything" {
                true
            } else {
                // It takes what is picked first of all, and is not one the interface runs by the ray.
                let named = spec.params.iter().filter(|p| given.contains(&p.name)).count();
                let first = spec.params.first().is_some_and(|p| given.contains(&p.name));
                let point =
                    on != "point" || spec.params.iter().any(|p| p.name == "point" || p.name == "points");
                named > 0 && first && point && spec.effect != Effect::Query
            };
            if !fits {
                continue;
            }
            let group = spec.id.split('.').next().unwrap_or("");
            match groups.iter_mut().find(|g| g.0 == group) {
                Some(g) => g.1.push(Json::str(spec.id)),
                None => groups.push((group, vec![Json::str(spec.id)])),
            }
        }
        let list = groups
            .into_iter()
            .map(|(name, ids)| Json::obj().with("group", Json::str(name)).with("commands", Json::Arr(ids)));
        Ok(Json::obj().with("groups", Json::Arr(list.collect())))
    }

    pub(super) fn session_desk(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let stored = !matches!(id, "table.frame" | "table.forget-outlines" | "window.arrange");
        let done = match id {
            "desk.load" => self.load_desk(a),
            "project.default" => self.set_default(a),
            "toolbar.arrange" => self.arrange_bar(a),
            "window.arrange" => (|| {
                let word = |name, words: &[&str]| {
                    Ok::<_, CommandError>(a.choice(name)?.and_then(|w| words.iter().position(|x| *x == w)))
                };
                let (views, start) = (word("views", VIEWS)?, word("start", STARTS)?);
                let reset = a.flag("reset")?.unwrap_or(false);
                let d = &mut self.desk;
                (d.views, d.start) = (views.unwrap_or(d.views), start.unwrap_or(d.start));
                if reset {
                    (d.views, d.reset) = (0, d.reset + 1);
                }
                d.kept += u32::from(start.is_some());
                Ok(Json::obj())
            })(),
            "preset.add" => (|| {
                let args = a.text("options")?.unwrap_or("{}");
                let args = Json::parse(args)
                    .map_err(|e| CommandError::bad(format!("the options are not JSON: {e}")))?;
                let (name, command) = (a.text("name")?.unwrap_or(""), a.text("command")?.unwrap_or(""));
                Ok(Json::obj().with("preset", self.add_preset(name, command, args)?.into()))
            })(),
            "preset.delete" => (|| {
                let id = a.need_id("preset")?;
                let before = self.desk.presets.len();
                self.desk.presets.retain(|p| p.id != id);
                if self.desk.presets.len() == before {
                    return Err(CommandError::not_found("preset", id));
                }
                Ok(Json::obj())
            })(),
            _ => {
                return self
                    .session_table(id, a)
                    .or_else(|| self.session_scripts(id, a))
                    .or_else(|| self.session_library(id, a))
                    .inspect(|done| self.desk.kept += u32::from(stored && done.is_ok()))
            }
        };
        self.desk.kept += u32::from(stored && done.is_ok());
        Some(done)
    }
}

/// The settings of the simulation as the command that sets them takes them.
pub fn sim_args(doc: &cc_core::doc::Document) -> Json {
    let s = &doc.sim;
    Json::obj()
        .with("solver", Json::str(s.solver.key()))
        .with("self_collision", s.self_collision.into())
        .with("particle_distance", Json::f32(s.particle_distance))
        .with("gravity", Json::f32(s.gravity))
        .with("substeps", s.substeps.into())
        .with("collision_gap", Json::f32(s.collision_gap))
        .with("air_damping", Json::f32(s.air_damping))
}
