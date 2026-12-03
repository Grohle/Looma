//! The project as a file among others: the sheet that describes the garment, its earlier states, the list
//! of what was done, parts of a garment saved and put into another, and what goes with it to a workshop.

use super::{desk, Entry, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::base64;
use cc_core::doc::{Document, Id};
use cc_core::gather::With;
use cc_core::json::Json;
use cc_core::math::{v2, v3};
use cc_core::more::{clean_text, Row, State, CATEGORIES, MAX_ROWS, MAX_STATES};
use cc_core::project::{self, clean_name};

/// Which files go with the project.
pub const BESIDE: &[&str] = &["dxf", "pdf", "svg", "table", "picture"];

/// What of a file or of the garment is wanted: everything that is not said to stay out.
fn with(a: &Args<'_>) -> Result<With, CommandError> {
    let on = |name| a.flag(name).map(|f| f.unwrap_or(true));
    Ok(With { sewing: on("sewing")?, pins: on("pins")?, trims: on("trims")?, blocks: on("blocks")? })
}

pub fn read(text: &str) -> Result<Document, CommandError> {
    project::read(text).map_err(|e| CommandError::refused(e.to_string()))
}

impl Session {
    // ---- the sheet ------------------------------------------------------------------------------

    fn row(&self, a: &Args<'_>, name: &str) -> Result<usize, CommandError> {
        let rows = self.doc.more.rows.len() as i64;
        match a.integer(name, 1, MAX_ROWS as i64)? {
            Some(n) if n <= rows => Ok(n as usize - 1),
            _ => Err(CommandError::refused(format!("the sheet has {rows} rows"))),
        }
    }

    fn sheet_command(&mut self, id: &str, a: &Args<'_>) -> CommandResult {
        let category = || {
            Ok::<_, CommandError>(a.choice("category")?.and_then(|c| CATEGORIES.iter().position(|x| *x == c)))
        };
        match id {
            "sheet.add" => {
                if self.doc.more.rows.len() >= MAX_ROWS {
                    return Err(CommandError::refused("the sheet already has as many rows as it can"));
                }
                let text = clean_text(a.text("text")?.unwrap_or(""));
                self.doc.more.rows.push(Row { category: category()?.unwrap_or(0), text });
                return Ok(Json::obj().with("row", self.doc.more.rows.len().into()));
            }
            "sheet.update" => {
                let (k, text, category) = (self.row(a, "row")?, a.text("text")?.map(clean_text), category()?);
                let row = &mut self.doc.more.rows[k];
                row.category = category.unwrap_or(row.category);
                row.text = text.unwrap_or_else(|| row.text.clone());
            }
            "sheet.delete" => {
                let k = self.row(a, "row")?;
                self.doc.more.rows.remove(k);
            }
            "sheet.move" => {
                let (from, to) = (self.row(a, "row")?, self.row(a, "to")?);
                let row = self.doc.more.rows.remove(from);
                self.doc.more.rows.insert(to, row);
            }
            "sheet.show" => self.doc.more.show = a.flag("on")?.unwrap_or(true),
            _ => {
                let json = desk::parse(a.text("text")?.unwrap_or(""))?;
                let rows = json
                    .get("sheet")
                    .ok_or_else(|| CommandError::refused("there is no sheet in that file"))?;
                self.doc.more.rows = desk::read_rows(rows)?;
            }
        }
        Ok(Json::obj())
    }

    // ---- states ---------------------------------------------------------------------------------

    fn keep_state(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.more.states.len() >= MAX_STATES {
            return Err(CommandError::refused(format!(
                "a project keeps at most {MAX_STATES} states; delete one"
            )));
        }
        // A state does not hold the others: the file would double with each.
        let states = std::mem::take(&mut self.doc.more.states);
        let text = self.project_text();
        self.doc.more.states = states;
        let name = match a.text("name")?.filter(|n| !n.trim().is_empty()) {
            Some(name) => clean_name(name),
            None => format!("{} {}", self.language.pick("State", "Estado"), self.doc.more.states.len() + 1),
        };
        let picture = base64::encode(&self.snapshot("three-quarter", 180, 240, false));
        let id = self.doc.new_id();
        self.doc.more.states.push(State { id, name, text: text.into(), picture: picture.into() });
        Ok(Json::obj().with("state", id.into()))
    }

    fn find_state(&self, id: Id) -> Result<usize, CommandError> {
        let k = self.doc.more.states.iter().position(|s| s.id == id);
        k.ok_or_else(|| CommandError::not_found("state", id))
    }

    /// Goes back to a state. It can be undone like any change, and the states stay.
    fn open_state(&mut self, a: &Args<'_>) -> CommandResult {
        let state = self.doc.more.states[self.find_state(a.need_id("state")?)?].clone();
        let (mut doc, drape) =
            project::read_with(&state.text).map_err(|e| CommandError::refused(e.to_string()))?;
        doc.more.states = self.doc.more.states.clone();
        doc.next_id = doc.next_id.max(self.doc.next_id);
        let before = std::mem::replace(&mut self.doc, doc);
        self.undo.push(Entry { doc: before, label: ("Open state", "Abrir estado") });
        self.redo.clear();
        self.gesture = None;
        self.revision += 1;
        self.cloth = None;
        self.hang(drape);
        Ok(Json::obj().with("name", Json::str(&state.name)))
    }

    // ---- what was done --------------------------------------------------------------------------

    fn history(&self) -> Json {
        let step = |e: &Entry, at: i64| {
            Json::obj()
                .with("steps", Json::int(at))
                .with("title", Json::obj().with("en", Json::str(e.label.0)).with("es", Json::str(e.label.1)))
        };
        let n = self.undo.len() as i64;
        let past = self.undo.iter().enumerate().map(|(k, e)| step(e, k as i64 + 1 - n));
        // What was undone is done again from the last to the first.
        let next = self.redo.iter().rev().enumerate().map(|(k, e)| step(e, k as i64 + 1));
        Json::obj().with("steps", Json::Arr(past.chain(next).collect())).with("done", self.undo.len().into())
    }

    fn history_go(&mut self, a: &Args<'_>) -> CommandResult {
        let steps = a.integer("steps", -1000, 1000)?.unwrap_or(-1);
        let there = if steps < 0 { self.undo.len() } else { self.redo.len() };
        if steps.unsigned_abs() as usize > there {
            return Err(CommandError::refused(format!("there are only {there} steps that way")));
        }
        for _ in 0..steps.unsigned_abs() {
            self.execute(if steps < 0 { "edit.undo" } else { "edit.redo" }, &Json::Null)?;
        }
        Ok(Json::obj())
    }

    // ---- parts of garments ----------------------------------------------------------------------

    fn part(&mut self, a: &Args<'_>) -> CommandResult {
        let (patterns, objects) = (a.ids("patterns", 2000)?, a.ids("objects", 2000)?);
        for &id in &patterns {
            self.pattern(id)?;
        }
        if let Some(&id) = objects.iter().find(|id| self.doc.prop(**id).is_none()) {
            return Err(CommandError::not_found("object", id));
        }
        if patterns.is_empty() && objects.is_empty() {
            return Err(CommandError::refused("pick the pieces or objects to save"));
        }
        let mut doc = self.doc.part(&patterns, &objects, with(a)?);
        if let Some(name) = a.text("name")? {
            doc.name = clean_name(name);
        }
        Ok(Json::obj()
            .with("text", Json::str(project::write(&doc)))
            .with("extension", Json::str(project::EXTENSION))
            .with("patterns", doc.patterns.len().into())
            .with("seams", doc.seams.len().into()))
    }

    /// What a project file holds, to choose from before it is put in.
    fn look_into(&self, a: &Args<'_>) -> CommandResult {
        let doc = read(a.text("text")?.unwrap_or(""))?;
        let t = &doc.trims;
        let trims =
            t.fasteners.len() + t.stitches.len() + t.pipings.len() + t.bindings.len() + t.zippers.len();
        let patterns =
            doc.patterns.iter().map(|p| Json::obj().with("id", p.id.into()).with("name", Json::str(&p.name)));
        Ok(Json::obj()
            .with("name", Json::str(&doc.name))
            .with("patterns", Json::Arr(patterns.collect()))
            .with("sewing", (doc.seams.len() + doc.tacks.len() + doc.elastics.len()).into())
            .with("pins", doc.pins.len().into())
            .with("trims", trims.into())
            .with("blocks", doc.more.modular.boxes.len().into())
            .with("objects", doc.props.len().into()))
    }

    /// Puts the pieces of a project file beside those there are.
    fn add_garment(&mut self, a: &Args<'_>) -> CommandResult {
        let doc = read(a.text("text")?.unwrap_or(""))?;
        let wanted = a.ids("patterns", 2000)?;
        if let Some(&id) = wanted.iter().find(|id| doc.pattern(**id).is_none()) {
            return Err(CommandError::not_found("pattern in that file", id));
        }
        let patterns: Vec<Id> =
            doc.patterns.iter().map(|p| p.id).filter(|id| wanted.is_empty() || wanted.contains(id)).collect();
        let objects: Vec<Id> = match a.flag("objects")? {
            Some(false) => Vec::new(),
            _ => doc.props.iter().map(|p| p.id).collect(),
        };
        let part = doc.part(&patterns, &objects, with(a)?);
        if part.patterns.is_empty() && part.props.is_empty() {
            return Err(CommandError::refused("there is nothing in that file to add"));
        }
        // On the table it goes to the right of what is there, unless it is told where.
        let side = |d: &Document, right: bool| {
            let all = d.patterns.iter().flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q).x));
            all.fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| if right { m.max(x) } else { m.min(x) })))
        };
        let beside = side(&self.doc, true).zip(side(&part, false)).map_or(0.0, |(r, l)| r - l + 60.0);
        let c = 10_000.0;
        let table = v2(a.number("x", -c, c)?.unwrap_or(beside), a.number("y", -c, c)?.unwrap_or(0.0));
        let room = v3(
            a.number("dx", -c, c)?.unwrap_or(0.0),
            a.number("dy", -c, c)?.unwrap_or(0.0),
            a.number("dz", -c, c)?.unwrap_or(0.0),
        );
        let (patterns, objects) = self.doc.take_in(&part, table, room).map_err(CommandError::refused)?;
        // As a file would be, so that nothing beyond the table or the room gets in this way.
        read(&project::write(&self.doc))?;
        let list = |l: Vec<Id>| Json::Arr(l.into_iter().map(Json::from).collect());
        Ok(Json::obj().with("patterns", list(patterns)).with("objects", list(objects)))
    }

    /// The project with the files a workshop asks for, as names and bytes.
    fn package(&mut self, a: &Args<'_>) -> CommandResult {
        let base: String =
            self.doc.name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
        let base = base.trim().trim_matches('.').to_string();
        let base = if base.is_empty() { "garment".to_string() } else { base };
        let file = |name: String, bytes: &[u8]| {
            Json::obj().with("name", Json::str(name)).with("data", Json::str(base64::encode(bytes)))
        };
        let mut files = vec![file(format!("{base}.{}", project::EXTENSION), self.project_text().as_bytes())];
        for what in BESIDE {
            if a.flag(what)? == Some(false) {
                continue;
            }
            if *what == "picture" {
                files.push(file(format!("{base}.png"), &self.snapshot("three-quarter", 900, 1200, false)));
                continue;
            }
            if self.doc.patterns.is_empty() {
                continue;
            }
            let (command, args) = match *what {
                "dxf" => ("export.dxf", Json::obj()),
                "pdf" => ("export.pdf", Json::obj()),
                "svg" => ("export.svg", Json::obj()),
                _ => ("export.pattern-table", Json::obj()),
            };
            let made = self.execute(command, &args)?;
            let extension = made.get("extension").and_then(Json::as_str).unwrap_or(what).to_string();
            let text = made.get("text").and_then(Json::as_str);
            let data = made.get("data").and_then(Json::as_str).and_then(|d| base64::decode(d).ok());
            let bytes = data.unwrap_or_else(|| text.unwrap_or("").as_bytes().to_vec());
            files.push(file(format!("{base}.{extension}"), &bytes));
        }
        Ok(Json::obj().with("files", Json::Arr(files)))
    }

    pub(super) fn query_project(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let settings = |part: &str, json: Json| {
            let text = Json::obj().with("format", Json::str(desk::FORMAT)).with(part, json).to_pretty();
            Ok(Json::obj().with("text", Json::str(text)).with("extension", Json::str(desk::EXTENSION)))
        };
        Some(match id {
            "sheet.save" => {
                let more = self.doc.more.to_json();
                settings("sheet", more.get("rows").cloned().unwrap_or(Json::Null))
            }
            "sim.save-settings" => settings("simulation", desk::sim_args(&self.doc)),
            "state.list" => {
                let states = self.doc.more.states.iter().map(|s| {
                    Json::obj()
                        .with("state", s.id.into())
                        .with("name", Json::str(&s.name))
                        .with("size", s.text.len().into())
                        .with("picture", Json::str(&*s.picture))
                });
                Ok(Json::obj().with("states", Json::Arr(states.collect())))
            }
            "history.list" => Ok(self.history()),
            "garment.part" => self.part(a),
            "garment.look" => self.look_into(a),
            "project.package" => self.package(a),
            _ => return self.query_library(id, a).or_else(|| self.query_scripts(id, a)),
        })
    }

    pub(super) fn edit_project(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "sheet.add" | "sheet.update" | "sheet.delete" | "sheet.move" | "sheet.show" | "sheet.open" => {
                self.sheet_command(id, a)
            }
            "state.keep" => self.keep_state(a),
            "state.rename" => (|| {
                let k = self.find_state(a.need_id("state")?)?;
                self.doc.more.states[k].name = clean_name(a.text("name")?.unwrap_or(""));
                Ok(Json::obj())
            })(),
            "state.delete" => (|| {
                let k = self.find_state(a.need_id("state")?)?;
                self.doc.more.states.remove(k);
                Ok(Json::obj())
            })(),
            "garment.add" => self.add_garment(a),
            "sim.load-settings" => (|| {
                let json = desk::parse(a.text("text")?.unwrap_or(""))?;
                let sim = json.get("simulation").filter(|s| !s.is_null());
                let sim = sim
                    .ok_or_else(|| CommandError::refused("there are no simulation settings in that file"))?;
                self.nested("sim.settings", sim)
            })(),
            _ => {
                return self
                    .edit_table(id, a)
                    .or_else(|| self.edit_modular(id, a))
                    .or_else(|| self.edit_library(id, a))
            }
        })
    }

    pub(super) fn session_files(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "state.open" => self.open_state(a),
            "history.go" => self.history_go(a),
            _ => return self.session_desk(id, a),
        })
    }
}
