//! The colour window's palettes: the custom palette of the project, the library of palettes (the ready-made
//! ones and those added from files), and palette files in and out. The data is `cc_core::swatches`.

use super::{color, ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::json::Json;
use cc_core::project::color_to_hex;
use cc_core::swatches::{self, named, Palette, Swatch, MAX_PALETTES, MAX_SWATCHES};

/// How swatches from elsewhere join the custom palette.
pub const MODES: &[&str] = &["new", "add"];

fn list_json(list: &[Swatch]) -> Json {
    Json::Arr(
        list.iter()
            .map(|s| {
                Json::obj().with("name", Json::str(&s.name)).with("color", Json::str(color_to_hex(s.color)))
            })
            .collect(),
    )
}

impl Session {
    pub(super) fn edit_colors(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "color.add" => self.color_add(a),
            "color.update" => self.color_update(a),
            "color.move" => self.color_move(a),
            "color.delete" => self.color_delete(a),
            "color.reset" => {
                self.doc.artwork.colors.custom.clear();
                ok()
            }
            "color.open" => self.color_open(a),
            "color.add-library" => self.color_add_library(a),
            "color.remove-library" => self.color_remove_library(a),
            "color.copy-library" => self.color_copy_library(a),
            _ => return None,
        })
    }

    pub(super) fn query_colors(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "color.palettes" => Ok(self.color_palettes()),
            "color.save" => Ok(self.color_save()),
            _ => {
                let _ = a;
                return None;
            }
        })
    }

    /// Every palette of the library: the ready-made ones first.
    fn library(&self) -> Vec<(Palette, bool)> {
        let own = self.doc.artwork.colors.library.iter().map(|p| (p.clone(), false));
        swatches::ready_made().into_iter().map(|p| (p, true)).chain(own).collect()
    }

    fn color_palettes(&self) -> Json {
        let library = self.library().into_iter().map(|(p, ready)| {
            Json::obj()
                .with("name", Json::str(&p.name))
                .with("readyMade", ready.into())
                .with("swatches", list_json(&p.swatches))
        });
        Json::obj()
            .with("custom", list_json(&self.doc.artwork.colors.custom))
            .with("library", Json::Arr(library.collect()))
    }

    fn custom_index(&self, a: &Args<'_>, name: &str) -> Result<usize, CommandError> {
        let n = self.doc.artwork.colors.custom.len();
        if n == 0 {
            return Err(refused("the custom palette is empty"));
        }
        let k = a
            .integer(name, 0, n as i64 - 1)?
            .ok_or_else(|| CommandError::bad(format!("'{name}' is needed")))?;
        Ok(k as usize)
    }

    fn custom_room(&self, more: usize) -> Result<(), CommandError> {
        if self.doc.artwork.colors.custom.len() + more > MAX_SWATCHES {
            return Err(refused(format!("a palette holds at most {MAX_SWATCHES} colours")));
        }
        Ok(())
    }

    fn color_add(&mut self, a: &Args<'_>) -> CommandResult {
        let c = color(a, "color")?.ok_or_else(|| CommandError::bad("'color' is needed"))?;
        self.custom_room(1)?;
        let s = named(a.text("name")?.unwrap_or(""), c);
        let list = &mut self.doc.artwork.colors.custom;
        list.push(s);
        Ok(Json::obj().with("index", (list.len() as u32 - 1).into()))
    }

    fn color_update(&mut self, a: &Args<'_>) -> CommandResult {
        let k = self.custom_index(a, "index")?;
        let (name, c) = (a.text("name")?, color(a, "color")?);
        let s = &mut self.doc.artwork.colors.custom[k];
        let c = c.unwrap_or(s.color);
        *s = named(name.unwrap_or(&s.name), c);
        ok()
    }

    fn color_move(&mut self, a: &Args<'_>) -> CommandResult {
        let from = self.custom_index(a, "index")?;
        let to = self.custom_index(a, "to")?;
        let list = &mut self.doc.artwork.colors.custom;
        let s = list.remove(from);
        list.insert(to, s);
        ok()
    }

    fn color_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let k = self.custom_index(a, "index")?;
        self.doc.artwork.colors.custom.remove(k);
        ok()
    }

    /// The swatches of a palette file given as base64.
    fn palette_file(a: &Args<'_>) -> Result<Vec<Swatch>, CommandError> {
        let bytes = cc_core::base64::decode(a.text("data")?.unwrap_or(""))
            .map_err(|e| CommandError::bad(format!("the file is not base64 ({e})")))?;
        swatches::read_file(&bytes).map_err(|e| refused(format!("the palette cannot be read: {e}")))
    }

    fn join_custom(&mut self, list: Vec<Swatch>, a: &Args<'_>) -> CommandResult {
        let fresh = a.choice("mode")?.unwrap_or("add") == "new";
        if fresh {
            if list.len() > MAX_SWATCHES {
                return Err(refused(format!("a palette holds at most {MAX_SWATCHES} colours")));
            }
            self.doc.artwork.colors.custom.clear();
        } else {
            self.custom_room(list.len())?;
        }
        let n = list.len();
        self.doc.artwork.colors.custom.extend(list);
        Ok(Json::obj().with("added", (n as u32).into()))
    }

    fn color_open(&mut self, a: &Args<'_>) -> CommandResult {
        let list = Self::palette_file(a)?;
        self.join_custom(list, a)
    }

    fn color_save(&self) -> Json {
        let file = swatches::aco(&self.doc.artwork.colors.custom);
        Json::obj()
            .with("data", Json::str(cc_core::base64::encode(&file)))
            .with("extension", Json::str("aco"))
    }

    fn color_add_library(&mut self, a: &Args<'_>) -> CommandResult {
        let swatches = Self::palette_file(a)?;
        if self.doc.artwork.colors.library.len() >= MAX_PALETTES {
            return Err(refused(format!("the library holds at most {MAX_PALETTES} palettes")));
        }
        let file = a.text("name")?.unwrap_or("Palette");
        // The name of the file, without where it was or what kind it is.
        let stem = file.rsplit(['/', '\\']).next().unwrap_or(file);
        let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
        let n = swatches.len();
        self.doc.artwork.colors.library.push(Palette { name: cc_core::project::clean_name(stem), swatches });
        let at = swatches::ready_made().len() + self.doc.artwork.colors.library.len() - 1;
        Ok(Json::obj().with("palette", (at as u32).into()).with("colors", (n as u32).into()))
    }

    fn library_index(&self, a: &Args<'_>) -> Result<usize, CommandError> {
        let n = self.library().len();
        Ok(a.integer("palette", 0, n as i64 - 1)?.ok_or_else(|| CommandError::bad("'palette' is needed"))?
            as usize)
    }

    fn color_remove_library(&mut self, a: &Args<'_>) -> CommandResult {
        let k = self.library_index(a)?;
        let ready = swatches::ready_made().len();
        if k < ready {
            return Err(refused("the palettes that come with Looma stay"));
        }
        self.doc.artwork.colors.library.remove(k - ready);
        ok()
    }

    /// A whole palette of the library, or one of its colours with `index`, into the custom palette.
    fn color_copy_library(&mut self, a: &Args<'_>) -> CommandResult {
        let k = self.library_index(a)?;
        let palette = self.library().swap_remove(k).0;
        match a.integer("index", 0, palette.swatches.len() as i64 - 1)? {
            Some(i) => {
                self.custom_room(1)?;
                self.doc.artwork.colors.custom.push(palette.swatches[i as usize].clone());
                Ok(Json::obj().with("added", 1u32.into()))
            }
            None => self.join_custom(palette.swatches, a),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::production::bench::{num, Bench};
    use super::*;

    fn names(b: &Bench) -> Vec<String> {
        b.doc().artwork.colors.custom.iter().map(|s| s.name.clone()).collect()
    }

    #[test]
    fn the_custom_palette_is_built_saved_and_opened() {
        let mut b = Bench::new();
        b.run("color.add", r##"{"color":"#1f2a44","name":"Navy"}"##);
        b.run("color.add", r##"{"color":"#ff0000"}"##);
        b.run("color.add", r##"{"color":"#00ff00","name":"Green"}"##);
        // One without a name is called by its code.
        assert_eq!(names(&b), ["Navy", "#ff0000", "Green"]);
        b.run("color.update", r#"{"index":1,"name":"Signal red"}"#);
        b.run("color.move", r#"{"index":2,"to":0}"#);
        assert_eq!(names(&b), ["Green", "Navy", "Signal red"]);
        b.run("color.delete", r#"{"index":1}"#);
        assert_eq!(names(&b), ["Green", "Signal red"]);
        assert!(b.fails("color.delete", r#"{"index":2}"#).contains("index"));
        assert!(b.fails("color.add", r#"{"color":"red"}"#).contains("#a1b2c3"));
        // Saved as .aco and opened again, adding to it or anew.
        let saved = b.run("color.save", "{}");
        let data = saved.get("data").and_then(Json::as_str).unwrap().to_string();
        assert_eq!(saved.get("extension").and_then(Json::as_str), Some("aco"));
        let added = b.run("color.open", &format!(r#"{{"data":"{data}","mode":"add"}}"#));
        assert_eq!((num(&added, "added"), names(&b).len()), (2.0, 4));
        b.run("color.open", &format!(r#"{{"data":"{data}","mode":"new"}}"#));
        assert_eq!(names(&b), ["Green", "Signal red"]);
        assert_eq!(color_to_hex(b.doc().artwork.colors.custom[1].color), "#ff0000");
        assert!(b.fails("color.open", r#"{"data":"aGVsbG8="}"#).contains("not a palette"));
        b.run("color.reset", "{}");
        assert!(names(&b).is_empty());
        assert!(b.fails("color.update", r#"{"index":0}"#).contains("empty"));
    }

    #[test]
    fn the_library_has_ready_made_palettes_and_files() {
        let mut b = Bench::new();
        let all = b.run("color.palettes", "{}");
        let library = all.get("library").and_then(Json::as_array).unwrap();
        let ready = swatches::ready_made().len();
        assert!(library.len() == ready && ready >= 3);
        let gpl = cc_core::base64::encode(b"GIMP Palette\n10 20 30 Ink\n200 100 50 Rust\n");
        let made =
            b.run("color.add-library", &format!(r#"{{"data":"{gpl}","name":"C:\\x\\Autumn 26.gpl"}}"#));
        assert_eq!((num(&made, "palette") as usize, num(&made, "colors")), (ready, 2.0));
        assert_eq!(b.doc().artwork.colors.library[0].name, "Autumn 26");
        // One colour of it, then the whole of a ready-made one, added and anew.
        b.run("color.copy-library", &format!(r#"{{"palette":{ready},"index":1}}"#));
        assert_eq!(names(&b), ["Rust"]);
        b.run("color.copy-library", r#"{"palette":0,"mode":"add"}"#);
        assert_eq!(names(&b).len(), 1 + swatches::ready_made()[0].swatches.len());
        b.run("color.copy-library", &format!(r#"{{"palette":{ready},"mode":"new"}}"#));
        assert_eq!(names(&b), ["Ink", "Rust"]);
        assert!(b.fails("color.remove-library", r#"{"palette":0}"#).contains("come with"));
        b.run("color.remove-library", &format!(r#"{{"palette":{ready}}}"#));
        assert!(b.doc().artwork.colors.library.is_empty());
        assert!(b.fails("color.copy-library", &format!(r#"{{"palette":{ready}}}"#)).contains("palette"));
    }
}
