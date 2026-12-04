//! Files that keep a part of the work by itself: the 2D pieces as a native pattern file, the
//! objects of the room with the render settings as a scene file, the options of a 2D snapshot,
//! and the values a snapshot dialog starts from.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::base64;
use cc_core::doc::{Document, Id, Prop};
use cc_core::gather::With;
use cc_core::json::Json;
use cc_core::math::{v3, Vec3};
use cc_core::project;
use cc_core::stage::Studio;
use cc_core::ware::{self, Filed};
use std::sync::Arc;

/// A pattern file is a project with only the 2D garment in it.
pub const PATTERN_FILE: &str = "looma-pattern";
/// A scene file holds the objects of the room and the render properties.
pub const SCENE_FILE: &str = "looma-scene";
/// A 2D snapshot settings file.
pub const SNAPSHOT_SETTINGS_FILE: &str = "looma-snapshot-2d";
/// How many scene objects one file may bring in.
const MAX_SCENE_PROPS: usize = 2_000;
/// The most a scene object may be placed from the origin, in millimetres.
const PLACE: f32 = 1.0e6;

fn refused(message: impl Into<String>) -> CommandError {
    CommandError::refused(message)
}

fn text(text: String, extension: &str) -> CommandResult {
    Ok(Json::obj().with("text", Json::str(text)).with("extension", Json::str(extension)))
}

#[cfg(test)]
fn number(j: &Json, key: &str) -> Option<f32> {
    j.get(key).and_then(Json::as_f32)
}

fn list3(j: &Json, key: &str) -> Result<[f32; 3], CommandError> {
    let values = j
        .get(key)
        .and_then(Json::as_array)
        .filter(|a| a.len() == 3)
        .ok_or_else(|| refused(format!("the scene object has no {key}")))?;
    let mut out = [0.0; 3];
    for (k, value) in values.iter().enumerate() {
        out[k] = value
            .as_f32()
            .filter(|v| v.is_finite() && v.abs() <= PLACE)
            .ok_or_else(|| refused(format!("the scene object's {key} is not three numbers within reach")))?;
    }
    Ok(out)
}

// ---- pattern files ------------------------------------------------------------------------------

/// Reads a native pattern file: a project that carries only the 2D garment.
fn read_pattern(text: &str) -> Result<Document, CommandError> {
    let mut json = Json::parse(text).map_err(|_| refused("this is not a pattern file"))?;
    if json.get("format").and_then(Json::as_str) != Some(PATTERN_FILE) {
        return Err(refused("this is not a pattern file"));
    }
    // The reader knows the whole envelope; only the name of the file changes.
    json.set("format", Json::str(project::FORMAT));
    let doc = project::read(&json.to_compact()).map_err(|e| refused(e.to_string()))?;
    if doc.patterns.is_empty() {
        return Err(refused("that pattern file has no pieces"));
    }
    Ok(doc)
}

// ---- scene files --------------------------------------------------------------------------------

fn scene_prop_json(p: &Prop) -> Json {
    let place = [p.origin.x, p.origin.y, p.origin.z].map(Json::f32).to_vec();
    let angles = [p.yaw, p.pitch, p.roll].map(Json::f32).to_vec();
    ware::file_json(p).with("origin", Json::Arr(place)).with("angles", Json::Arr(angles))
}

/// An object of a scene file, checked and waiting for its identifier.
struct SceneProp {
    filed: Filed,
    origin: Vec3,
    angles: [f32; 3],
}

fn read_scene_prop(json: &Json) -> Result<SceneProp, CommandError> {
    let filed = ware::read_file(json).map_err(refused)?;
    let [x, y, z] = list3(json, "origin")?;
    let angles = list3(json, "angles")?;
    Ok(SceneProp { filed, origin: v3(x, y, z), angles })
}

/// The objects, the render properties and the thumbnail a scene file holds.
type SceneParts = (Vec<SceneProp>, Option<Studio>, Option<String>);

/// Reads what a scene file holds, checking all of it before anything is changed.
fn read_scene(text: &str) -> Result<SceneParts, CommandError> {
    let json = Json::parse(text).map_err(|_| refused("this is not a scene and props file"))?;
    if json.get("format").and_then(Json::as_str) != Some(SCENE_FILE) {
        return Err(refused("this is not a scene and props file"));
    }
    if json.get("version").and_then(Json::as_u32).is_none_or(|v| v > 1) {
        return Err(refused("that scene was saved by a newer version of Looma"));
    }
    let list = json.get("props").and_then(Json::as_array).unwrap_or(&[]);
    if list.len() > MAX_SCENE_PROPS {
        return Err(refused("that scene has more objects than the room can hold"));
    }
    let mut props = Vec::with_capacity(list.len());
    for (k, p) in list.iter().enumerate() {
        props.push(
            read_scene_prop(p).map_err(|e| {
                CommandError::refused(format!("object {} of the scene: {}", k + 1, e.message))
            })?,
        );
    }
    let studio = match json.get("studio") {
        Some(s) if !s.is_null() => Some(Studio::read(s, "scene.studio").map_err(|e| refused(e.to_string()))?),
        _ => None,
    };
    let thumbnail = json.get("thumbnail").and_then(Json::as_str).map(str::to_string);
    Ok((props, studio, thumbnail))
}

// ---- snapshot settings --------------------------------------------------------------------------

fn snapshot_settings(json: &Json) -> Result<Json, CommandError> {
    let word = |key: &str, allowed: &[&str], fallback: &str| -> Result<String, CommandError> {
        let value = json.get(key).and_then(Json::as_str).unwrap_or(fallback);
        if !allowed.contains(&value) {
            return Err(refused(format!("'{value}' is not a {key} of a 2D snapshot")));
        }
        Ok(value.to_string())
    };
    let flag = |key: &str, fallback: bool| -> Result<bool, CommandError> {
        match json.get(key) {
            None | Some(Json::Null) => Ok(fallback),
            Some(v) => v.as_bool().ok_or_else(|| refused(format!("{key} is not yes or no"))),
        }
    };
    let length = |key: &str, fallback: f32| -> Result<f32, CommandError> {
        match json.get(key).and_then(Json::as_f32) {
            None => Ok(fallback),
            Some(v) if v.is_finite() && (20.0..=3000.0).contains(&v) => Ok(v),
            Some(_) => Err(refused(format!("{key} must be from 20 to 3000 mm"))),
        }
    };
    let dpi = match json.get("dpi").and_then(Json::as_f32) {
        None => 150.0,
        Some(v) if v.is_finite() && (30.0..=600.0).contains(&v) => v,
        Some(_) => return Err(refused("dpi must be from 30 to 600")),
    };
    let format = word("format", &["png", "pdf", "dxf"], "png")?;
    let paper = word("paper", crate::pdf::PAPER_KEYS, "a4")?;
    let lines = word("lines", &["all", "cut", "sew", "inner", "sizes"], "all")?;
    Ok(Json::obj()
        .with("format", Json::str(format))
        .with("paper", Json::str(paper))
        .with("landscape", flag("landscape", false)?.into())
        .with("width", length("width", 420.0)?.into())
        .with("height", length("height", 594.0)?.into())
        .with("dpi", dpi.into())
        .with("lines", Json::str(lines))
        .with("names", flag("names", true)?.into())
        .with("transparent", flag("transparent", false)?.into()))
}

fn snapshot_settings_from_args(a: &Args<'_>) -> Result<Json, CommandError> {
    let mut json = Json::obj()
        .with("format", Json::str(a.choice("format")?.unwrap_or("png")))
        .with("paper", Json::str(a.choice("paper")?.unwrap_or("a4")))
        .with("lines", Json::str(a.choice("lines")?.unwrap_or("all")));
    let mut put = |key: &str, value: Option<Json>| {
        if let Some(value) = value {
            json.set(key, value);
        }
    };
    put("landscape", a.flag("landscape")?.map(Json::from));
    put("width", a.number("width", 20.0, 3000.0)?.map(Json::f32));
    put("height", a.number("height", 20.0, 3000.0)?.map(Json::f32));
    put("dpi", a.number("dpi", 30.0, 600.0)?.map(Json::f32));
    put("names", a.flag("names")?.map(Json::from));
    put("transparent", a.flag("transparent")?.map(Json::from));
    snapshot_settings(&json)
}

impl Session {
    pub(super) fn query_archive(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pattern.save-file" => self.save_pattern_file(a),
            "scene-props.save" => self.save_scene(a),
            "snapshot.settings-save" => self.save_snapshot_settings(a),
            "snapshot.settings-open" => self.open_snapshot_settings(a),
            "picture.defaults" => Ok(picture_defaults()),
            _ => return None,
        })
    }

    pub(super) fn edit_archive(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pattern.open-file" => self.open_pattern_file(a),
            "scene-props.open" => self.open_scene(a),
            "scene-props.show" => self.show_scene(a),
            _ => return None,
        })
    }

    /// The 2D pieces as a native file of their own.
    fn save_pattern_file(&mut self, a: &Args<'_>) -> CommandResult {
        let wanted = a.ids("patterns", 2_000)?;
        let ids: Vec<Id> = self
            .doc
            .patterns
            .iter()
            .map(|p| p.id)
            .filter(|id| wanted.is_empty() || wanted.contains(id))
            .collect();
        if ids.is_empty() {
            return Err(refused("there are no pieces to save"));
        }
        if let Some(&id) = wanted.iter().find(|id| !self.doc.patterns.iter().any(|p| p.id == **id)) {
            return Err(CommandError::not_found("pattern", id));
        }
        let with = With { sewing: true, pins: false, trims: false, blocks: false };
        let doc = self.doc.part(&ids, &[], with);
        let mut json = Json::parse(&project::write(&doc)).map_err(|e| refused(e.to_string()))?;
        json.set("format", Json::str(PATTERN_FILE));
        json.set("kind", Json::str("patterns"));
        let mut made = text(json.to_pretty(), "pacx")?;
        made.set("patterns", doc.patterns.len().into());
        made.set("seams", doc.seams.len().into());
        Ok(made)
    }

    /// Puts the pieces of a native pattern file beside those there are.
    fn open_pattern_file(&mut self, a: &Args<'_>) -> CommandResult {
        let doc = read_pattern(a.text("text")?.unwrap_or(""))?;
        let wanted = a.ids("patterns", 2_000)?;
        if let Some(&id) = wanted.iter().find(|id| doc.patterns.iter().all(|p| p.id != **id)) {
            return Err(CommandError::not_found("pattern in that file", id));
        }
        let ids: Vec<Id> =
            doc.patterns.iter().map(|p| p.id).filter(|id| wanted.is_empty() || wanted.contains(id)).collect();
        let with = With { sewing: true, pins: false, trims: false, blocks: false };
        let part = doc.part(&ids, &[], with);
        if part.patterns.is_empty() {
            return Err(refused("there is nothing in that pattern file to add"));
        }
        // The pieces go to the right of what is on the table unless they are told where.
        let right = self
            .doc
            .patterns
            .iter()
            .flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q).x))
            .fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| m.max(x))));
        let left = part
            .patterns
            .iter()
            .flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q).x))
            .fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| m.min(x))));
        let beside = right.zip(left).map_or(0.0, |(r, l)| r - l + 60.0);
        let c = 10_000.0;
        let table =
            cc_core::math::v2(a.number("x", -c, c)?.unwrap_or(beside), a.number("y", -c, c)?.unwrap_or(0.0));
        let (patterns, _) = self.doc.take_in(&part, table, Vec3::ZERO).map_err(CommandError::refused)?;
        // A file as it would be written again: nothing beyond the table got in.
        project::read(&project::write(&self.doc)).map_err(|e| refused(e.to_string()))?;
        Ok(Json::obj().with("patterns", Json::Arr(patterns.into_iter().map(Json::from).collect())))
    }

    /// The objects of the room with the render properties, as one scene file.
    fn save_scene(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.props.iter().all(|p| p.attach.is_some()) {
            return Err(refused("there is no scene object to save: bring a 3D file in as an object first"));
        }
        let thumbnail = match a.choice("thumbnail")?.unwrap_or("auto") {
            "none" => Json::Null,
            "custom" => {
                let data = a
                    .text("image")?
                    .ok_or_else(|| CommandError::bad("say which picture is the thumbnail"))?;
                base64::decode(data).map_err(|_| CommandError::bad("the thumbnail is not base64"))?;
                Json::str(data)
            }
            _ => Json::str(base64::encode(&self.snapshot("front", 240, 320, false))),
        };
        let objects: Vec<Json> =
            self.doc.props.iter().filter(|p| p.attach.is_none()).map(scene_prop_json).collect();
        let json = Json::obj()
            .with("format", Json::str(SCENE_FILE))
            .with("version", 1u32.into())
            .with("name", Json::str(&self.doc.name))
            .with("studio", self.doc.stage.studio.to_json())
            .with("props", Json::Arr(objects))
            .with("thumbnail", thumbnail);
        let mut made = text(json.to_pretty(), "zse")?;
        made.set("objects", self.doc.props.iter().filter(|p| p.attach.is_none()).count().into());
        Ok(made)
    }

    /// Loads the objects and render properties of a scene file, replacing the scene or adding to it.
    fn open_scene(&mut self, a: &Args<'_>) -> CommandResult {
        let (scene, studio, thumbnail) = read_scene(a.text("text")?.unwrap_or(""))?;
        let object = a.choice("object")?.unwrap_or("both");
        let load = a.choice("load")?.unwrap_or("open");
        let with_scene = object != "render";
        let with_render = object != "scene";
        if with_scene && scene.is_empty() {
            return Err(refused("that scene file has no objects"));
        }
        if with_scene {
            let keep = if load == "add" {
                self.doc.props.len()
            } else {
                self.doc.props.iter().filter(|p| p.attach.is_some()).count()
            };
            if keep + scene.len() > MAX_SCENE_PROPS {
                return Err(refused("the room would have more objects than it can hold"));
            }
        }
        if with_scene {
            if load != "add" {
                self.doc.props.retain(|p| p.attach.is_some());
            }
            for object in scene {
                let id = self.doc.new_id();
                self.doc.props.push(Prop {
                    id,
                    name: object.filed.name,
                    mesh: Arc::new(cc_core::meshio::TriMesh {
                        positions: object.filed.positions,
                        triangles: object.filed.triangles,
                    }),
                    color: object.filed.color,
                    origin: object.origin,
                    yaw: object.angles[0],
                    pitch: object.angles[1],
                    roll: object.angles[2],
                    scale: object.filed.scale,
                    attach: None,
                    ware: object.filed.ware,
                });
            }
            self.doc.settle_wares();
        }
        if with_render {
            if let Some(studio) = studio {
                self.doc.stage.studio = studio;
            }
        }
        project::read(&project::write(&self.doc)).map_err(|e| refused(e.to_string()))?;
        let mut made = Json::obj()
            .with("objects", self.doc.props.iter().filter(|p| p.attach.is_none()).count().into())
            .with("render", with_render.into());
        if let Some(thumb) = thumbnail {
            made.set("thumbnail", Json::str(thumb));
        }
        Ok(made)
    }

    /// Shows or hides the objects of the room, all at once when not told which.
    fn show_scene(&mut self, a: &Args<'_>) -> CommandResult {
        let now = a.flag("on")?;
        let on = now.unwrap_or_else(|| self.doc.props.iter().any(|p| p.attach.is_none() && p.ware.hidden));
        let mut changed = 0usize;
        for p in self.doc.props.iter_mut().filter(|p| p.attach.is_none()) {
            if p.ware.hidden == on {
                changed += 1;
            }
            p.ware.hidden = !on;
        }
        Ok(Json::obj().with("on", on.into()).with("objects", changed.into()))
    }

    fn save_snapshot_settings(&mut self, a: &Args<'_>) -> CommandResult {
        let settings = snapshot_settings_from_args(a)?;
        let json = Json::obj()
            .with("format", Json::str(SNAPSHOT_SETTINGS_FILE))
            .with("version", 1u32.into())
            .with("settings", settings);
        text(json.to_pretty(), "pss")
    }

    fn open_snapshot_settings(&mut self, a: &Args<'_>) -> CommandResult {
        let json = Json::parse(a.text("text")?.unwrap_or(""))
            .map_err(|_| refused("this is not a 2D snapshot settings file"))?;
        if json.get("format").and_then(Json::as_str) != Some(SNAPSHOT_SETTINGS_FILE) {
            return Err(refused("this is not a 2D snapshot settings file"));
        }
        if json.get("version").and_then(Json::as_u32).is_none_or(|v| v > 1) {
            return Err(refused("those settings were saved by a newer version of Looma"));
        }
        let settings = json.get("settings").ok_or_else(|| refused("that file has no snapshot settings"))?;
        let settings = snapshot_settings(settings)?;
        Ok(Json::obj().with("settings", settings).with("extension", Json::str("pss")))
    }
}

/// What a snapshot window starts with. The interface uses it for its Reset button.
fn picture_defaults() -> Json {
    Json::obj()
        .with("what", Json::str("current"))
        .with("width", 1200u32.into())
        .with("height", 1600u32.into())
        .with("ratio", true.into())
        .with("ppi", 0u32.into())
        .with("background", Json::str("studio"))
        .with("clean", true.into())
        .with("strip", false.into())
        .with("layout", Json::str("horizontal"))
        .with("count", 36u32.into())
        .with("direction", Json::str("counterclockwise"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let args = Json::parse(args).unwrap();
        s.execute(id, &args).unwrap_or_else(|e| panic!("{id} failed: {e}"))
    }

    fn fails(s: &mut Session, id: &str, args: &str) -> CommandError {
        let (text, undo) = (s.project_text(), s.undo.len());
        let args = Json::parse(args).unwrap();
        let error = s.execute(id, &args).expect_err("the command should fail");
        assert_eq!(s.project_text(), text, "{id} changed the garment when it refused");
        assert_eq!(s.undo.len(), undo, "{id} kept a change when it refused");
        error
    }

    fn piece(s: &mut Session, x: i32) -> Id {
        let made = run(s, "pattern.add-rectangle", &format!(r#"{{"width":200,"height":400,"x":{x},"y":0}}"#));
        made.get("pattern").and_then(Json::as_u32).unwrap()
    }

    fn saved_and_read(s: &mut Session) {
        let text = run(s, "project.save", "{}").get("text").and_then(Json::as_str).unwrap().to_string();
        run(s, "project.load", &Json::obj().with("text", Json::str(&text)).to_compact());
    }

    #[test]
    fn a_pattern_file_keeps_only_the_pieces_and_opens_in_another_garment() {
        let mut first = Session::new();
        let a = piece(&mut first, 0);
        let b = piece(&mut first, 400);
        // A seam between the two pieces is part of the 2D garment too.
        let pa = first.doc().pattern(a).unwrap().points[1].id;
        let pb = first.doc().pattern(b).unwrap().points[3].id;
        run(
            &mut first,
            "seam.add",
            &format!(r#"{{"pattern_a":{a},"point_a":{pa},"pattern_b":{b},"point_b":{pb}}}"#),
        );
        let before = first.project_text();
        let made = run(&mut first, "pattern.save-file", "{}");
        assert_eq!(made.get("extension").and_then(Json::as_str), Some("pacx"));
        let contents = made.get("text").and_then(Json::as_str).unwrap().to_string();
        assert!(contents.contains("\"format\": \"looma-pattern\""), "{contents}");
        assert_eq!(made.get("patterns").and_then(Json::as_u32), Some(2));
        assert_eq!(first.project_text(), before, "saving a pattern file changes nothing");

        let mut second = Session::new();
        piece(&mut second, 0);
        let opened = run(
            &mut second,
            "pattern.open-file",
            &Json::obj().with("text", Json::str(&contents)).to_compact(),
        );
        assert_eq!(opened.get("patterns").and_then(Json::as_array).map(|v| v.len()), Some(2));
        assert_eq!(second.doc().patterns.len(), 3);
        assert_eq!(second.doc().seams.len(), 1);
        // The pieces that came in have identifiers of their own.
        let mut ids: Vec<Id> = second.doc().patterns.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 3);
        saved_and_read(&mut second);
        assert_eq!(second.doc().patterns.len(), 3);

        let unchanged = second.project_text();
        let wrong = fails(&mut second, "pattern.open-file", r#"{"text":"not a pattern file"}"#);
        assert_eq!(wrong.code, "refused");
        assert_eq!(second.project_text(), unchanged);
        let damaged = contents.replace("\"patterns\": [", "\"patterns\": [{\"id\": 1},");
        assert_eq!(
            fails(
                &mut second,
                "pattern.open-file",
                &Json::obj().with("text", Json::str(&damaged)).to_compact()
            )
            .code,
            "refused"
        );
    }

    #[test]
    fn a_scene_file_keeps_the_objects_and_the_render_properties() {
        let mut first = Session::new();
        run(&mut first, "prop.make", r#"{"shape":"ring","width":20,"name":"Ring"}"#);
        first.doc.stage.studio.exposure = 2.0;
        let saved = run(&mut first, "scene-props.save", r#"{"thumbnail":"none"}"#);
        assert_eq!(saved.get("extension").and_then(Json::as_str), Some("zse"));
        assert_eq!(saved.get("objects").and_then(Json::as_u32), Some(1));
        let contents = saved.get("text").and_then(Json::as_str).unwrap().to_string();
        assert!(contents.contains("\"format\": \"looma-scene\""), "{contents}");
        assert!(contents.contains("\"Ring\""), "the object's article is kept");

        let mut second = Session::new();
        run(&mut second, "prop.make", r#"{"shape":"hook","width":18}"#);
        let opened = run(
            &mut second,
            "scene-props.open",
            &Json::obj().with("text", Json::str(&contents)).to_compact(),
        );
        assert_eq!(opened.get("objects").and_then(Json::as_u32), Some(1));
        assert_eq!(second.doc().props.len(), 1, "open replaces the scene");
        assert!((second.doc().stage.studio.exposure - 2.0).abs() < 1e-4);
        assert_eq!(second.doc().props[0].name, "Ring");
        saved_and_read(&mut second);
        assert_eq!(second.doc().props.len(), 1);
        assert!((second.doc().stage.studio.exposure - 2.0).abs() < 1e-4);

        let added = run(
            &mut second,
            "scene-props.open",
            &Json::obj()
                .with("text", Json::str(&contents))
                .with("load", Json::str("add"))
                .with("object", Json::str("scene"))
                .to_compact(),
        );
        assert_eq!(added.get("objects").and_then(Json::as_u32), Some(2));

        let shown = run(&mut second, "scene-props.show", "{}");
        assert_eq!(shown.get("on").and_then(Json::as_bool), Some(false));
        assert!(second.doc().props.iter().all(|p| p.ware.hidden));
        let again = run(&mut second, "scene-props.show", "{}");
        assert_eq!(again.get("on").and_then(Json::as_bool), Some(true));
        assert!(second.doc().props.iter().all(|p| !p.ware.hidden));

        let before = second.project_text();
        assert_eq!(fails(&mut second, "scene-props.open", r#"{"text":"no scene"}"#).code, "refused");
        assert_eq!(second.project_text(), before);
        let mut none = Session::new();
        assert_eq!(fails(&mut none, "scene-props.save", r#"{"thumbnail":"none"}"#).code, "refused");
    }

    #[test]
    fn snapshot_settings_go_out_and_come_back() {
        let mut s = Session::new();
        let made = run(
            &mut s,
            "snapshot.settings-save",
            r#"{"format":"pdf","paper":"a3","landscape":true,"width":500,"height":700,"dpi":300,"lines":"cut","names":false,"transparent":true}"#,
        );
        assert_eq!(made.get("extension").and_then(Json::as_str), Some("pss"));
        let contents = made.get("text").and_then(Json::as_str).unwrap().to_string();
        let opened = run(
            &mut s,
            "snapshot.settings-open",
            &Json::obj().with("text", Json::str(&contents)).to_compact(),
        );
        let settings = opened.get("settings").unwrap();
        assert_eq!(settings.get("format").and_then(Json::as_str), Some("pdf"));
        assert_eq!(settings.get("paper").and_then(Json::as_str), Some("a3"));
        assert_eq!(settings.get("landscape").and_then(Json::as_bool), Some(true));
        assert_eq!(number(settings, "width"), Some(500.0));
        assert_eq!(number(settings, "dpi"), Some(300.0));
        assert_eq!(settings.get("lines").and_then(Json::as_str), Some("cut"));
        assert_eq!(settings.get("names").and_then(Json::as_bool), Some(false));
        let before = s.project_text();
        assert_eq!(fails(&mut s, "snapshot.settings-open", r#"{"text":"{}"}"#).code, "refused");
        assert_eq!(fails(&mut s, "snapshot.settings-save", r#"{"format":"bmp"}"#).code, "bad-argument");
        assert_eq!(s.project_text(), before);
    }

    #[test]
    fn a_snapshot_dialog_starts_from_defaults_and_a_loading_pose_can_be_a_key() {
        let mut s = Session::new();
        let defaults = run(&mut s, "picture.defaults", "{}");
        assert_eq!(defaults.get("width").and_then(Json::as_u32), Some(1200));
        assert_eq!(defaults.get("height").and_then(Json::as_u32), Some(1600));
        assert_eq!(defaults.get("background").and_then(Json::as_str), Some("studio"));

        let pose = run(&mut s, "avatar.save-pose", "{}");
        let pose_text = pose.get("text").and_then(Json::as_str).unwrap().to_string();
        let load = Json::obj().with("text", Json::str(&pose_text)).with("keyframe", true.into()).to_compact();
        let beats = |s: &Session| -> Vec<f32> {
            s.doc()
                .avatar
                .figure
                .motion
                .as_ref()
                .map_or(Vec::new(), |m| m.beats.iter().map(|b| b.seconds).collect())
        };
        // Without a movement, one is made with the loaded pose as its key.
        run(&mut s, "avatar.joint", r#"{"joint":"neck","bend":15}"#);
        let loaded = run(&mut s, "avatar.load-pose", &load);
        assert!(loaded.get("pose").is_some());
        assert_eq!(beats(&s).len(), 1);
        let neck =
            |s: &Session, k: usize| s.doc().avatar.figure.motion.as_ref().unwrap().beats[k].pose.clone();
        assert_eq!(neck(&s, 0), s.doc().avatar.figure.pose, "the key holds the loaded pose");
        // The same frame again: the key there is the one overwritten.
        run(&mut s, "avatar.load-pose", &load);
        assert_eq!(beats(&s).len(), 1);
        saved_and_read(&mut s);
        assert_eq!(beats(&s).len(), 1);

        // A movement of two keys a second apart, looked at on the timeline at 30 frames a second.
        s.doc.avatar.figure.motion = None;
        run(&mut s, "avatar.add-beat", r#"{"seconds":1}"#);
        run(&mut s, "avatar.add-beat", r#"{"seconds":1}"#);
        s.doc.stage.timeline.fps = 30.0;
        // Halfway between them, at 1.5 s: a key goes in and the second keeps its time.
        s.film.frame = Some(45.0);
        let undo = s.undo.len();
        run(&mut s, "avatar.load-pose", &load);
        assert_eq!(s.undo.len(), undo + 1, "one undo takes the whole of it back");
        let times = beats(&s);
        assert_eq!(times.len(), 3);
        assert!(
            (times[0] - 1.0).abs() < 1e-4 && (times[1] - 0.5).abs() < 1e-4 && (times[2] - 0.5).abs() < 1e-4,
            "{times:?}"
        );
        // On the first key, at 1 s: only that key changes.
        s.film.frame = Some(30.0);
        run(&mut s, "avatar.load-pose", &load);
        assert_eq!(beats(&s), times);
        // After the end, at 3 s: a key one second after the last.
        s.film.frame = Some(90.0);
        run(&mut s, "avatar.load-pose", &load);
        let times = beats(&s);
        assert_eq!(times.len(), 4);
        assert!((times[3] - 1.0).abs() < 1e-4, "{times:?}");
        run(&mut s, "edit.undo", "{}");
        assert_eq!(beats(&s).len(), 3);
        saved_and_read(&mut s);
        assert_eq!(beats(&s).len(), 3);

        let before = s.project_text();
        assert_eq!(
            fails(&mut s, "avatar.load-pose", r#"{"text":"not a pose","keyframe":true}"#).code,
            "refused"
        );
        assert_eq!(s.project_text(), before);
    }
}
