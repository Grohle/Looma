//! The list of fabrics as a library: folders, what is written about each, copies, and fabrics as files.
//!
//! A fabric file is text like a project (`.looma`), with the pictures it needs inside. It may hold one
//! fabric or many.

use super::{ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::artwork::{Artwork, Folder, Print};
use cc_core::doc::{limits, Fabric, Id};
use cc_core::json::Json;
use cc_core::project::{self, clean_name};

pub const FORMAT: &str = "looma-fabrics";
const SCHEMA: u32 = 1;

/// What can be taken from a fabric file.
pub const PARTS: &[&str] = &["all", "physical", "look", "front", "back", "edge", "info"];

impl Session {
    pub(super) fn edit_shelf(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "fabric.info" => self.fabric_info(a),
            "fabric.duplicate" => self.fabric_duplicate(a),
            "fabric.assign" => self.fabric_assign(a),
            "fabric.assign-new" => self.fabric_assign_new(a),
            "fabric.reset" => self.fabric_reset(a),
            "fabric.replace" => self.fabric_replace(a),
            "fabric.load" => self.fabric_load(a),
            "fabric.from-measures" => self.fabric_measured(a),
            "fabric.import-gltf" => self.fabric_import_gltf(a),
            "fabric.add-folder" => self.folder_add(a),
            "fabric.rename-folder" => self.folder_rename(a),
            "fabric.delete-folder" => self.folder_delete(a),
            "fabric.set-folder" => self.set_folder(a),
            _ => return None,
        })
    }

    pub(super) fn query_shelf(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "fabric.file" => self.fabric_file(a),
            "fabric.read-file" => Self::fabric_read(a),
            "image.file" => self.image_file(a),
            _ => return None,
        })
    }

    fn fabric_info(&mut self, a: &Args<'_>) -> CommandResult {
        let line = |key: &str, most: usize| -> Result<Option<String>, CommandError> {
            Ok(a.text(key)?
                .map(|t| t.chars().filter(|c| !c.is_control()).take(most).collect::<String>().trim().into()))
        };
        let (name, item) = (a.text("name")?.map(clean_name), line("item", 120)?);
        let (class, supplier, owner) =
            (line("classification", 500)?, line("supplier", 200)?, line("owner", 200)?);
        let f = self.need_fabric(a)?;
        f.name = name.unwrap_or_else(|| f.name.clone());
        let info = &mut f.info;
        for (to, new) in [
            (&mut info.item, item),
            (&mut info.classification, class),
            (&mut info.supplier, supplier),
            (&mut info.owner, owner),
        ] {
            *to = new.unwrap_or_else(|| std::mem::take(to));
        }
        ok()
    }

    /// Another fabric like one, with its prints.
    fn fabric_duplicate(&mut self, a: &Args<'_>) -> CommandResult {
        let from = self.need_fabric(a)?.clone();
        let id = self.doc.new_id();
        let name = clean_name(&self.language.copy_of(&from.name));
        let prints: Vec<Print> =
            self.doc.artwork.prints.iter().filter(|p| p.fabric == from.id).cloned().collect();
        let at = self.doc.fabrics.iter().position(|f| f.id == from.id).map_or(0, |i| i + 1);
        let roll = self.doc.production.rolls.iter().find(|r| r.fabric == from.id).cloned();
        self.doc.fabrics.insert(at, Fabric { id, name, ..from });
        for p in prints {
            let print = Print { id: self.doc.new_id(), fabric: id, ..p };
            self.doc.artwork.prints.push(print);
        }
        self.doc.production.rolls.extend(roll.map(|r| cc_core::production::Roll { fabric: id, ..r }));
        Ok(Json::obj().with("fabric", id.into()))
    }

    fn fabric_assign(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.need_fabric(a)?.id;
        for p in a.ids("patterns", limits::MAX_PATTERNS)? {
            self.pattern_mut(p)?.fabric = id;
        }
        ok()
    }

    /// A new fabric, and some pieces cut from it.
    fn fabric_assign_new(&mut self, a: &Args<'_>) -> CommandResult {
        let pieces = a.ids("patterns", limits::MAX_PATTERNS)?;
        let id = self.doc.new_id();
        let name = a.text("name")?.map_or(self.language.name("Fabric").to_string(), clean_name);
        self.doc.fabrics.push(Fabric::new(id, &name));
        for p in pieces {
            self.pattern_mut(p)?.fabric = id;
        }
        Ok(Json::obj().with("fabric", id.into()))
    }

    /// A fabric as a new one is, keeping its name, its folder and the pieces cut from it. Given a piece, the
    /// fabric that one is cut from.
    fn fabric_reset(&mut self, a: &Args<'_>) -> CommandResult {
        let id = match (a.id("fabric")?, a.id("pattern")?) {
            (Some(id), _) => id,
            (None, Some(p)) => self.pattern(p)?.fabric,
            _ => return Err(CommandError::bad("a fabric or a piece is needed")),
        };
        let f = self.doc.fabric_mut(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
        let fresh = Fabric::new(id, &f.name);
        *f = Fabric { folder: f.folder, info: std::mem::take(&mut f.info), ..fresh };
        self.doc.artwork.prints.retain(|p| p.fabric != id);
        self.tell_roll(id);
        ok()
    }

    /// Every piece cut from one fabric is cut from another.
    fn fabric_replace(&mut self, a: &Args<'_>) -> CommandResult {
        let from = self.need_fabric(a)?.id;
        let with = a.need_id("with")?;
        self.doc.fabric(with).ok_or_else(|| CommandError::not_found("fabric", with))?;
        let mut count = 0u32;
        for p in self.doc.patterns.iter_mut().filter(|p| p.fabric == from) {
            p.fabric = with;
            count += 1;
        }
        if a.flag("delete")?.unwrap_or(false) && from != with {
            self.doc.fabrics.retain(|f| f.id != from);
        }
        Ok(Json::obj().with("patterns", count.into()))
    }

    // ---- folders -----------------------------------------------------------------------------

    fn folder_add(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.artwork.folders.len() >= 1_000 {
            return Err(refused("there are as many folders as the list can hold"));
        }
        let id = self.doc.new_id();
        let name = clean_name(a.text("name")?.unwrap_or(self.language.name("Folder")));
        self.doc.artwork.folders.push(Folder { id, name });
        Ok(Json::obj().with("folder", id.into()))
    }

    fn folder_rename(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("folder")?;
        let name = clean_name(a.text("name")?.unwrap_or(""));
        let folder = self.doc.artwork.folders.iter_mut().find(|f| f.id == id);
        folder.ok_or_else(|| CommandError::not_found("folder", id))?.name = name;
        ok()
    }

    /// The fabrics in it stay, in no folder.
    fn folder_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("folder")?;
        self.need_folder(id)?;
        self.doc.artwork.folders.retain(|f| f.id != id);
        self.doc.fabrics.iter_mut().filter(|f| f.folder == Some(id)).for_each(|f| f.folder = None);
        ok()
    }

    fn need_folder(&self, id: Id) -> Result<(), CommandError> {
        let there = self.doc.artwork.folders.iter().any(|f| f.id == id);
        there.then_some(()).ok_or_else(|| CommandError::not_found("folder", id))
    }

    fn set_folder(&mut self, a: &Args<'_>) -> CommandResult {
        let folder = a.id("folder")?;
        folder.map(|id| self.need_folder(id)).transpose()?;
        self.need_fabric(a)?.folder = folder;
        ok()
    }

    // ---- files -------------------------------------------------------------------------------

    /// One fabric, or all of them, as a file with the pictures they need.
    fn fabric_file(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen: Vec<Fabric> = match a.id("fabric")? {
            Some(_) => vec![self.need_fabric(a)?.clone()],
            None => self.doc.fabrics.clone(),
        };
        let ids: Vec<Id> = chosen.iter().map(|f| f.id).collect();
        let art = &self.doc.artwork;
        let prints: Vec<Print> = art.prints.iter().filter(|p| ids.contains(&p.fabric)).cloned().collect();
        let needed = |id: Id| {
            chosen.iter().flat_map(Fabric::looks).any(|l| l.material.uses(id))
                || prints.iter().any(|p| p.material.uses(id))
        };
        let images = art.images.iter().filter(|i| needed(i.id)).cloned().collect();
        let kept = Artwork { images, prints: prints.clone(), ..Artwork::default() };
        let fabrics = chosen.iter().map(|f| project::fabric_json(&Fabric { folder: None, ..f.clone() }));
        let text = Json::obj()
            .with("format", Json::str(FORMAT))
            .with("schema", SCHEMA.into())
            .with("app", Json::str(format!("Looma {}", cc_core::VERSION)))
            .with("fabrics", Json::Arr(fabrics.collect()))
            .with("artwork", kept.to_json(true))
            .to_pretty();
        Ok(Json::obj().with("text", Json::str(text)).with("extension", Json::str(project::EXTENSION)))
    }

    /// What is in a fabric file, to be looked at before it is brought in.
    fn fabric_read(a: &Args<'_>) -> CommandResult {
        let (fabrics, art) = read(a.text("text")?.unwrap_or(""))?;
        let list = fabrics.iter().map(project::fabric_json).collect();
        Ok(Json::obj().with("fabrics", Json::Arr(list)).with("pictures", art.images.len().into()))
    }

    /// Brings the fabrics of a file into the list; with `fabric`, gives what the first of them has, or the
    /// part that is asked for, to that one.
    fn fabric_load(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut fabrics, art) = read(a.text("text")?.unwrap_or(""))?;
        let folder = a.id("folder")?;
        folder.map(|id| self.need_folder(id)).transpose()?;
        // The pictures first: one the project has already is not kept twice.
        let mut now: Vec<(Id, Id)> = Vec::new();
        for i in &art.images {
            now.push((i.id, self.keep_image(&i.name, i.data.to_vec())?));
        }
        let to = |maps: &mut [Option<Id>]| {
            for m in maps.iter_mut() {
                *m = m.and_then(|old| now.iter().find(|n| n.0 == old).map(|n| n.1));
            }
        };
        fabrics.iter_mut().flat_map(Fabric::looks_mut).for_each(|l| to(&mut l.material.maps));
        let parts: Vec<&str> =
            a.text("parts")?.unwrap_or("all").split([',', ' ']).filter(|p| !p.is_empty()).collect();
        if let Some(wrong) = parts.iter().find(|p| !PARTS.contains(p)) {
            return Err(CommandError::bad(format!(
                "'{wrong}' is no part of a fabric; they are {}",
                PARTS.join(", ")
            )));
        }
        let mut made = Vec::new();
        if a.id("fabric")?.is_some() {
            let from = fabrics.swap_remove(0);
            let f = self.need_fabric(a)?;
            let has = |p: &str| parts.contains(&p) || parts.contains(&"all");
            if has("physical") {
                let kept = Fabric {
                    id: f.id,
                    name: f.name.clone(),
                    color: f.color,
                    look: f.look,
                    sides: f.sides,
                    info: f.info.clone(),
                    folder: f.folder,
                    ..from.clone()
                };
                *f = kept;
            }
            if has("look") || has("front") {
                (f.color, f.look) = (from.color, from.look);
            }
            for (k, side) in ["back", "edge"].into_iter().enumerate() {
                if has("look") || has(side) {
                    f.sides[k] = from.sides[k];
                }
            }
            if has("info") {
                (f.name, f.info) = (from.name.clone(), from.info.clone());
            }
            let id = f.id;
            if has("look") {
                self.doc.artwork.prints.retain(|p| p.fabric != id);
                made.push((from.id, id));
            }
            self.tell_roll(id);
        } else {
            for from in fabrics {
                let id = self.doc.new_id();
                made.push((from.id, id));
                self.doc.fabrics.push(Fabric { id, folder, ..from });
                self.tell_roll(id);
            }
        }
        for p in &art.prints {
            let Some(&(_, fabric)) = made.iter().find(|(old, _)| *old == p.fabric) else { continue };
            let mut print = Print { id: self.doc.new_id(), fabric, ..p.clone() };
            to(&mut print.material.maps);
            self.doc.artwork.prints.push(print);
        }
        Ok(Json::obj().with("fabrics", Json::Arr(made.iter().map(|m| m.1.into()).collect())))
    }

    /// The file of a picture, as it came.
    fn image_file(&mut self, a: &Args<'_>) -> CommandResult {
        let image = self.need_image(a.need_id("image")?)?;
        let png = image.format == cc_core::image::Format::Png;
        // Not every host writes JPEG files: as a PNG it can be saved anywhere.
        let file = if png || !a.flag("png")?.unwrap_or(true) {
            image.data.to_vec()
        } else {
            let p = cc_core::image::decode(&image.data).map_err(refused)?.pixels;
            crate::png::encode(p.width, p.height, 3, &crate::render::opaque(&p.rgba))
        };
        Ok(Json::obj()
            .with("data", Json::str(cc_core::base64::encode(&file)))
            .with("name", Json::str(&image.name))
            .with("extension", Json::str(if file.starts_with(&[0xFF]) { "jpg" } else { "png" })))
    }
}

/// Reads a fabric file: all of it or nothing, like a project.
fn read(text: &str) -> Result<(Vec<Fabric>, Artwork), CommandError> {
    let root = Json::parse(text).map_err(|e| refused(format!("the file is not a fabric: {e}")))?;
    if root.get("format").and_then(Json::as_str) != Some(FORMAT) {
        return Err(refused("the file is not a fabric of Looma"));
    }
    if root.get("schema").and_then(Json::as_u32).is_none_or(|s| s > SCHEMA) {
        return Err(refused("the fabric was saved by a newer version"));
    }
    let wrong = |e: project::ProjectError| refused(e.to_string().replace("project", "fabric file"));
    project::read_fabrics(&root).map_err(wrong)
}
