//! Running scripts, and the scripts a person keeps.

use super::Session;
use crate::command::{Args, CommandError, CommandResult, Effect};
use crate::registry;
use crate::script::{self, Machine, Problem};
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::more::clean_tag;
use cc_core::project::clean_name;

pub const EXTENSION: &str = "lscript";
pub const UNITS_TO: &[&str] = &["mm", "cm", "in"];
const MAX_SCRIPTS: usize = 1_000;
const MAX_TEXT: usize = 1_000_000;
/// Commands that change nothing of the garment and that a script may run: how it is simulated and seen.
/// What opens, closes, undoes or keeps things for other garments stays in a person's hands.
const ALLOWED: &[&str] = &["sim.", "view.", "map.", "measure.", "cloth.", "table.", "avatar.play"];

#[derive(Clone, Debug, PartialEq)]
struct Kept {
    id: Id,
    name: String,
    text: String,
    /// Its group by name, or none.
    group: Option<String>,
    pinned: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    scripts: Vec<Kept>,
    groups: Vec<String>,
}

impl Shelf {
    pub fn summary(&self) -> Json {
        Json::Arr(
            self.scripts
                .iter()
                .map(|s| Json::obj().with("id", s.id.into()).with("name", Json::str(&s.name)))
                .collect(),
        )
    }

    pub fn to_json(&self) -> Json {
        let scripts = self.scripts.iter().map(|s| {
            Json::obj()
                .with("id", s.id.into())
                .with("name", Json::str(&s.name))
                .with("text", Json::str(&s.text))
                .with("group", s.group.as_ref().map_or(Json::Null, Json::str))
                .with("pinned", s.pinned.into())
        });
        Json::obj()
            .with("groups", Json::Arr(self.groups.iter().map(Json::str).collect()))
            .with("scripts", Json::Arr(scripts.collect()))
    }

    pub fn read(&mut self, json: &Json) -> Result<(), CommandError> {
        let wrong = || CommandError::refused("the scripts are damaged");
        let mut out = Shelf::default();
        for g in json.get("groups").and_then(Json::as_array).unwrap_or(&[]).iter().take(MAX_SCRIPTS) {
            let name = clean_name(g.as_str().ok_or_else(wrong)?);
            if !out.groups.contains(&name) {
                out.groups.push(name);
            }
        }
        let list = json.get("scripts").and_then(Json::as_array).ok_or_else(wrong)?;
        for s in list.iter().take(MAX_SCRIPTS) {
            let id = s.get("id").and_then(Json::as_u32).filter(|id| *id > 0);
            let id = id.filter(|id| !out.scripts.iter().any(|x| x.id == *id)).ok_or_else(wrong)?;
            let text =
                s.get("text").and_then(Json::as_str).filter(|t| t.len() <= MAX_TEXT).ok_or_else(wrong)?;
            let group = s.get("group").and_then(Json::as_str).filter(|g| out.groups.iter().any(|x| x == g));
            out.scripts.push(Kept {
                id,
                name: clean_name(s.get("name").and_then(Json::as_str).unwrap_or("")),
                text: text.to_string(),
                group: group.map(str::to_string),
                pinned: s.get("pinned").and_then(Json::as_bool).unwrap_or(false),
            });
        }
        *self = out;
        Ok(())
    }

    fn find(&mut self, id: Id) -> Result<&mut Kept, CommandError> {
        self.scripts.iter_mut().find(|s| s.id == id).ok_or_else(|| CommandError::not_found("script", id))
    }

    fn group(&self, name: &str) -> Result<Option<String>, CommandError> {
        let name = clean_tag(name);
        if name.is_empty() || self.groups.contains(&name) {
            return Ok((!name.is_empty()).then_some(name));
        }
        Err(CommandError::refused(format!("there is no group '{name}'")))
    }
}

fn is_command(name: &str) -> bool {
    registry::find(name).is_some()
}

fn told(p: Problem) -> CommandError {
    CommandError::refused(if p.line == 0 { p.message } else { format!("line {}: {}", p.line, p.message) })
}

impl Session {
    fn script_text(&mut self, a: &Args<'_>) -> Result<String, CommandError> {
        match (a.text("text")?, a.id("script")?) {
            (Some(text), _) => Ok(text.to_string()),
            (None, Some(id)) => Ok(self.desk.scripts.find(id)?.text.clone()),
            _ => Err(CommandError::bad("give the text of a script, or one that is kept")),
        }
    }

    /// Runs a script as one change: it is undone in one go, and a script that fails leaves the garment as
    /// it was.
    fn run_script(&mut self, a: &Args<'_>) -> CommandResult {
        let script = script::read(&self.script_text(a)?, &is_command).map_err(told)?;
        let variables = match a.text("variables")? {
            None => Vec::new(),
            Some(text) => match Json::parse(text) {
                Ok(Json::Obj(fields)) => fields,
                _ => return Err(CommandError::bad(r#"the variables are an object, like {"width": 120}"#)),
            },
        };
        let (before, clean) = (self.doc.clone(), !self.is_dirty());
        let redo = std::mem::take(&mut self.redo);
        let gesture = format!("script {}", self.revision);
        self.gesture = None;
        let mut run = |id: &str, args: &Json| -> Result<Json, String> {
            let spec = registry::find(id).ok_or_else(|| format!("there is no command '{id}'"))?;
            let allowed = match spec.effect {
                Effect::Edit | Effect::Query => true,
                Effect::Session => ALLOWED.iter().any(|g| id.starts_with(g)),
            };
            if !allowed || id.starts_with("script.") {
                return Err(format!("{id} cannot be run from a script"));
            }
            let mut args = args.clone();
            if spec.effect == Effect::Edit {
                args.set("gesture", Json::str(&gesture));
            }
            self.execute(id, &args).map_err(|e| format!("{id}: {}", e.message))
        };
        let mut m = Machine::new(&mut run);
        variables.into_iter().for_each(|(name, value)| m.set(&name, value));
        let done = m.play(&script);
        let (printed, commands) = (m.printed, m.commands);
        let changed = self.gesture.as_deref() == Some(&gesture);
        self.gesture = None;
        if let Err(p) = done {
            if changed {
                self.undo.pop();
                let current = std::mem::replace(&mut self.doc, before);
                self.refresh_cloth(&current);
                // A new number, so that nothing worked out for what the script made is taken for this.
                self.revision += 1;
                if clean {
                    self.saved = self.revision;
                }
            }
            self.redo = redo;
            let said = if printed.is_empty() { String::new() } else { format!("\n{}", printed.join("\n")) };
            let e = told(p);
            return Err(CommandError::new(e.code, e.message + &said));
        }
        if changed {
            self.undo.last_mut().expect("the script made an entry").label = ("Run script", "Ejecutar guion");
        } else {
            self.redo = redo;
        }
        Ok(Json::obj()
            .with("printed", Json::Arr(printed.into_iter().map(Json::Str).collect()))
            .with("commands", commands.into())
            .with("changed", changed.into()))
    }

    pub(super) fn query_scripts(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "script.check" => self.script_text(a).map(|text| match script::read(&text, &is_command) {
                Ok(_) => Json::obj().with("ok", true.into()),
                Err(p) => Json::obj()
                    .with("ok", false.into())
                    .with("line", p.line.into())
                    .with("message", Json::str(p.message)),
            }),
            "script.list" => Ok(self.desk.scripts.to_json()),
            "script.save" => self
                .script_text(a)
                .map(|t| Json::obj().with("text", Json::str(t)).with("extension", Json::str(EXTENSION))),
            "calculate" => (|| {
                let mm = script::sum(a.text("sum")?.unwrap_or("")).map_err(CommandError::refused)?;
                let by = match a.choice("to")? {
                    Some("cm") => 10.0,
                    Some("in") => 25.4,
                    _ => 1.0,
                };
                // Sums of lengths leave crumbs far beyond what can be cut.
                Ok(Json::obj().with("value", Json::num((mm / by * 1e6).round() / 1e6)))
            })(),
            _ => return None,
        })
    }

    pub(super) fn session_scripts(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let text = || match a.text("text") {
            Ok(Some(t)) if t.len() > MAX_TEXT => Err(CommandError::refused("the script is too long to keep")),
            other => other,
        };
        Some(match id {
            "script.run" => self.run_script(a),
            "script.add" => (|| {
                let group = match a.text("group")? {
                    Some(g) => self.desk.scripts.group(g)?,
                    None => None,
                };
                let of = match a.id("copy")? {
                    Some(id) => Some(self.desk.scripts.find(id)?.clone()),
                    None => None,
                };
                let own = format!(
                    "{} {}",
                    self.language.pick("Script", "Guion"),
                    self.desk.scripts.scripts.len() + 1
                );
                let own = of.as_ref().map_or(own, |s| self.language.copy_of(&s.name));
                let s = &mut self.desk.scripts;
                if s.scripts.len() >= MAX_SCRIPTS {
                    return Err(CommandError::refused("there are already as many scripts as there can be"));
                }
                let id = s.scripts.iter().map(|x| x.id).max().unwrap_or(0) + 1;
                let written = text()?.map(str::to_string).or(of.as_ref().map(|s| s.text.clone()));
                s.scripts.push(Kept {
                    id,
                    name: clean_name(a.text("name")?.filter(|n| !n.trim().is_empty()).unwrap_or(&own)),
                    text: written.unwrap_or_default(),
                    group: group.or(of.and_then(|s| s.group)),
                    pinned: false,
                });
                Ok(Json::obj().with("script", id.into()))
            })(),
            "script.update" => (|| {
                let group = match a.text("group")? {
                    Some(g) => Some(self.desk.scripts.group(g)?),
                    None => None,
                };
                let (name, text, pinned) = (a.text("name")?, text()?, a.flag("pinned")?);
                let s = self.desk.scripts.find(a.need_id("script")?)?;
                s.name = name.map_or_else(|| s.name.clone(), clean_name);
                s.text = text.map_or_else(|| s.text.clone(), str::to_string);
                // A script that goes to a group is no longer at the top.
                s.pinned = pinned.unwrap_or(s.pinned && group.is_none());
                s.group = group.unwrap_or_else(|| s.group.clone());
                Ok(Json::obj())
            })(),
            "script.delete" => (|| {
                let id = a.need_id("script")?;
                self.desk.scripts.find(id)?;
                self.desk.scripts.scripts.retain(|s| s.id != id);
                Ok(Json::obj())
            })(),
            "script.group" => (|| {
                let name = clean_name(a.text("name")?.unwrap_or(""));
                let (rename, to, remove) = (
                    a.text("rename")?.map(clean_name),
                    a.integer("to", 1, 1000)?,
                    a.flag("remove")?.unwrap_or(false),
                );
                let s = &mut self.desk.scripts;
                let k = s.groups.iter().position(|g| *g == name);
                if remove {
                    // Its scripts stay, in no group.
                    s.groups.remove(
                        k.ok_or_else(|| CommandError::refused(format!("there is no group '{name}'")))?,
                    );
                    s.scripts
                        .iter_mut()
                        .filter(|x| x.group.as_ref() == Some(&name))
                        .for_each(|x| x.group = None);
                    return Ok(Json::obj());
                }
                if let Some(new) = rename {
                    let k = k.ok_or_else(|| CommandError::refused(format!("there is no group '{name}'")))?;
                    if s.groups.contains(&new) {
                        return Err(CommandError::refused(format!("there is already a group '{new}'")));
                    }
                    for x in s.scripts.iter_mut().filter(|x| x.group.as_ref() == Some(&name)) {
                        x.group = Some(new.clone());
                    }
                    s.groups[k] = new;
                } else if let Some(to) = to {
                    let g = s.groups.remove(
                        k.ok_or_else(|| CommandError::refused(format!("there is no group '{name}'")))?,
                    );
                    s.groups.insert((to as usize - 1).min(s.groups.len()), g);
                } else if k.is_some() {
                    return Err(CommandError::refused(format!("there is already a group '{name}'")));
                } else {
                    s.groups.push(name);
                }
                Ok(Json::obj())
            })(),
            _ => return None,
        })
    }
}
