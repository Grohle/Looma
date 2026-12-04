//! What a person prefers: units, steps, saving by itself, how things are moved and the keys. The
//! interface keeps them between visits; here they are checked, so that the command line and the
//! interface mean the same by them.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::registry::{self, UNITS};
use cc_core::doc::Unit;
use cc_core::json::Json;

use registry::{CURRENCIES, LANGUAGES, SMOOTHING};

pub const THEMES: &[&str] = &["dark", "light", "system"];
pub const GIZMOS: &[&str] = &["one", "divided"];
pub const AXES: &[&str] = &["room", "piece", "screen"];
/// Whose way of moving the view with the mouse: Looma's, or those of two known programs.
pub const NAVIGATION: &[&str] = &["looma", "maya", "3ds-max"];
/// The combinations that can be given to turning, moving sideways and zooming. See `registry::BINDINGS`.
pub const BINDINGS: &[&str] = crate::registry::BINDINGS;
const MAX_SHORTCUTS: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    theme: usize,
    /// The language the interface itself is written in; none is whatever the browser speaks.
    language: Option<usize>,
    /// The unit new garments are shown in; none leaves the garment's own.
    unit: Option<usize>,
    /// Decimals of the lengths shown, for millimetres, centimetres and inches.
    decimals: [u32; 3],
    /// Millimetres an arrow key moves things, on the table and in the fitting room.
    step_table: f32,
    step_room: f32,
    /// Minutes between automatic saves (0: never), how many are kept, and for how many days.
    autosave: u32,
    autosave_count: u32,
    autosave_days: u32,
    gizmo: usize,
    axes: usize,
    /// Turn the view round what is selected, and back round everything when nothing is.
    focus: bool,
    unfocus: bool,
    /// How far the ready-made views stand, in millimetres; none fits the mannequin.
    view_distance: Option<f32>,
    /// Pixels across an arrangement point.
    point_size: f32,
    /// Pieces put on an arrangement point stay flat unless they are told otherwise.
    pub flat: bool,
    navigation: usize,
    /// The combinations that turn the room, move it sideways and zoom, when they are not the
    /// preset's own.
    rotate: Option<usize>,
    pan: Option<usize>,
    zoom: Option<usize>,
    /// Pixels per point the views draw with: 1 is the display's own sharpness.
    antialias: usize,
    /// What the bill of materials counts its money in.
    currency: usize,
    /// Whether folding a piece in the room gives its line the same fold angle.
    pub sync_fold: bool,
    /// Functions and the keys a person gave them; no keys is a function without any.
    shortcuts: Vec<(String, String)>,
}

impl Default for Preferences {
    fn default() -> Preferences {
        Preferences {
            theme: 2,
            language: None,
            unit: None,
            decimals: [0, 1, 2],
            step_table: 1.0,
            step_room: 10.0,
            autosave: 10,
            autosave_count: 5,
            autosave_days: 30,
            gizmo: 0,
            axes: 0,
            focus: false,
            unfocus: false,
            view_distance: None,
            point_size: 12.0,
            flat: false,
            navigation: 0,
            rotate: None,
            pan: None,
            zoom: None,
            antialias: 0,
            currency: 0,
            sync_fold: true,
            shortcuts: Vec::new(),
        }
    }
}

impl Preferences {
    pub fn unit(&self) -> Option<Unit> {
        self.unit.and_then(|u| Unit::from_key(UNITS[u]))
    }

    pub fn decimals(&self, unit: Unit) -> usize {
        self.decimals[UNITS.iter().position(|u| *u == unit.key()).unwrap_or(0)] as usize
    }

    pub fn to_json(&self) -> Json {
        let keys = self.shortcuts.iter().map(|(f, k)| {
            Json::obj().with("function", Json::str(f.as_str())).with("keys", Json::str(k.as_str()))
        });
        Json::obj()
            .with("theme", Json::str(THEMES[self.theme]))
            .with("language", self.language.map_or(Json::Null, |l| Json::str(LANGUAGES[l])))
            .with("unit", self.unit.map_or(Json::Null, |u| Json::str(UNITS[u])))
            .with("decimals", Json::Arr(self.decimals.iter().map(|&d| d.into()).collect()))
            .with("step_table", Json::f32(self.step_table))
            .with("step_room", Json::f32(self.step_room))
            .with("autosave", self.autosave.into())
            .with("autosave_count", self.autosave_count.into())
            .with("autosave_days", self.autosave_days.into())
            .with("gizmo", Json::str(GIZMOS[self.gizmo]))
            .with("axes", Json::str(AXES[self.axes]))
            .with("focus", self.focus.into())
            .with("unfocus", self.unfocus.into())
            .with("view_distance", self.view_distance.map_or(Json::Null, Json::f32))
            .with("point_size", Json::f32(self.point_size))
            .with("flat", self.flat.into())
            .with("navigation", Json::str(NAVIGATION[self.navigation]))
            .with("rotate", self.rotate.map_or(Json::Null, |r| Json::str(BINDINGS[r])))
            .with("pan", self.pan.map_or(Json::Null, |r| Json::str(BINDINGS[r])))
            .with("zoom", self.zoom.map_or(Json::Null, |r| Json::str(BINDINGS[r])))
            .with("antialias", Json::str(SMOOTHING[self.antialias]))
            .with("currency", Json::str(CURRENCIES[self.currency]))
            .with("sync_fold", self.sync_fold.into())
            .with("shortcuts", Json::Arr(keys.collect()))
    }
}

/// `ctrl+shift+k`: the modifiers in one order and the key last, or the reason it cannot be.
fn tidy_keys(text: &str) -> Result<String, CommandError> {
    let wrong = || CommandError::bad("keys are written like ctrl+shift+k, alt+3, f9 or q");
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Ok(text);
    }
    // The plus key is itself the sign between keys.
    let (mods, key) = match text.strip_suffix("++") {
        Some(mods) => (mods, "+"),
        None if text == "+" => ("", "+"),
        None => text.rsplit_once('+').unwrap_or(("", &text)),
    };
    const NAMED: &[&str] =
        &["space", "enter", "tab", "delete", "backspace", "insert", "home", "end", "pageup", "pagedown"];
    let function =
        key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (1..=12).contains(&n));
    let single = key.chars().count() == 1 && !key.chars().any(|c| c.is_whitespace() || c.is_control());
    if !(function || single || NAMED.contains(&key)) {
        return Err(wrong());
    }
    let mut has = [false; 3];
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        match ["ctrl", "alt", "shift"].iter().position(|x| *x == m) {
            Some(k) if !has[k] => has[k] = true,
            _ => return Err(wrong()),
        }
    }
    let mut out = String::new();
    for (on, name) in has.iter().zip(["ctrl+", "alt+", "shift+"]) {
        if *on {
            out += name;
        }
    }
    Ok(out + key)
}

impl Session {
    fn set_preferences(&mut self, a: &Args<'_>) -> CommandResult {
        let mut p = if a.flag("reset")?.unwrap_or(false) {
            Preferences::default()
        } else {
            self.seeing.preferences.clone()
        };
        p.theme = super::word(a, "theme", THEMES)?.unwrap_or(p.theme);
        if let Some(l) = super::word(a, "language", LANGUAGES)? {
            p.language = Some(l);
        }
        p.unit = super::word(a, "unit", UNITS)?.or(p.unit);
        if let Some(d) = a.integer("decimals", 0, 5)? {
            // For the unit given with it, or the one in use.
            let shown = UNITS.iter().position(|u| *u == self.doc.unit.key()).unwrap_or(1);
            p.decimals[super::word(a, "decimals_of", UNITS)?.unwrap_or(shown)] = d as u32;
        }
        p.step_table = a.number("step_table", 0.01, 1000.0)?.unwrap_or(p.step_table);
        p.step_room = a.number("step_room", 0.01, 1000.0)?.unwrap_or(p.step_room);
        let whole = |name, hi, now: u32| a.integer(name, 0, hi).map(|v| v.map_or(now, |v| v as u32));
        p.autosave = whole("autosave", 240, p.autosave)?;
        p.autosave_count = whole("autosave_count", 50, p.autosave_count)?.max(1);
        p.autosave_days = whole("autosave_days", 3650, p.autosave_days)?.max(1);
        p.gizmo = super::word(a, "gizmo", GIZMOS)?.unwrap_or(p.gizmo);
        p.axes = super::word(a, "axes", AXES)?.unwrap_or(p.axes);
        p.focus = a.flag("focus")?.unwrap_or(p.focus);
        p.unfocus = a.flag("unfocus")?.unwrap_or(p.unfocus);
        if let Some(d) = a.number("view_distance", 0.0, crate::look::DISTANCE.1)? {
            // Nothing is what fits the mannequin.
            p.view_distance = (d >= crate::look::DISTANCE.0).then_some(d);
        }
        p.point_size = a.number("point_size", 4.0, 40.0)?.unwrap_or(p.point_size);
        p.flat = a.flag("flat")?.unwrap_or(p.flat);
        p.navigation = super::word(a, "navigation", NAVIGATION)?.unwrap_or(p.navigation);
        // A combination given takes the place of the preset's own; 'preset' gives it back.
        for (name, into) in [("rotate", &mut p.rotate), ("pan", &mut p.pan), ("zoom", &mut p.zoom)] {
            if let Some(word) = a.choice(name)? {
                *into = (word != "preset").then(|| BINDINGS.iter().position(|b| *b == word).unwrap_or(0));
            }
        }
        p.antialias = super::word(a, "antialias", SMOOTHING)?.unwrap_or(p.antialias);
        p.currency = super::word(a, "currency", CURRENCIES)?.unwrap_or(p.currency);
        p.sync_fold = a.flag("sync_fold")?.unwrap_or(p.sync_fold);
        self.seeing.preferences = p;
        Ok(self.seeing.preferences.to_json())
    }

    fn set_shortcut(&mut self, a: &Args<'_>) -> CommandResult {
        let p = &mut self.seeing.preferences;
        if a.flag("reset")?.unwrap_or(false) && !a.has("function") {
            p.shortcuts.clear();
            return Ok(Json::obj());
        }
        let function = a.text("function")?.unwrap_or("").trim();
        // Functions of the interface itself are named ui.something; every other is a command.
        let own = function.strip_prefix("ui.").is_some_and(|f| {
            !f.is_empty()
                && f.len() <= 60
                && f.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        });
        if !own && registry::find(function).is_none() {
            return Err(CommandError::bad(format!("there is no function '{function}'")));
        }
        let function = function.to_string();
        if a.flag("reset")?.unwrap_or(false) {
            p.shortcuts.retain(|s| s.0 != function);
            return Ok(Json::obj());
        }
        let keys = tidy_keys(a.text("keys")?.unwrap_or(""))?;
        if let Some(other) = p.shortcuts.iter().find(|s| !keys.is_empty() && s.1 == keys && s.0 != function) {
            return Err(CommandError::refused(format!("{keys} already belongs to {}", other.0)));
        }
        if p.shortcuts.len() >= MAX_SHORTCUTS {
            return Err(CommandError::refused("there are too many shortcuts"));
        }
        p.shortcuts.retain(|s| s.0 != function);
        p.shortcuts.push((function, keys.clone()));
        p.shortcuts.sort();
        Ok(Json::obj().with("keys", Json::str(keys)))
    }

    /// Makes the last change again, on other things when they are given.
    fn repeat(&mut self, a: &Args<'_>) -> CommandResult {
        let Some((id, mut args)) = self.seeing.last.clone() else {
            return Err(CommandError::refused("nothing has been done yet that can be repeated"));
        };
        for name in ["pattern", "point", "seam", "fabric", "prop", "pin"] {
            if let (Some(new), Some(_)) = (a.id(name)?, args.get(name)) {
                args.set(name, new.into());
            }
        }
        let result = self.execute(id, &args)?;
        let spec = registry::find(id).expect("it ran before");
        Ok(Json::obj()
            .with("command", Json::str(id))
            .with("en", Json::str(spec.title.0))
            .with("es", Json::str(spec.title.1))
            .with("result", result))
    }

    pub(super) fn session_preferences(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "session.preferences" => self.set_preferences(a),
            "session.shortcut" => self.set_shortcut(a),
            "edit.repeat" => self.repeat(a),
            _ => return None,
        })
    }
}

impl super::Seeing {
    /// Keeps a change that was made in one go, unless it carried a whole file with it.
    pub fn remember(&mut self, id: &'static str, args: &Json) {
        let heavy = args.get("data").is_some()
            || args.get("text").and_then(Json::as_str).is_some_and(|t| t.len() > 2000);
        self.last = if heavy { None } else { Some((id, args.clone())) };
    }
}
