//! Several sets of colours and fabric looks for one garment.

use super::{binary_file, ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::png;
use cc_core::doc::{limits, Id, Look, Weave};
use cc_core::json::Json;
use cc_core::production::{name_or, Colorway, ItemLook, MAX_COLORWAYS};
use cc_core::project::color_from_hex;

/// The sides of the garment a picture of the colourways can show.
pub const VIEWS: &[&str] = &["three-quarter", "front", "back", "all"];

impl Session {
    pub(super) fn edit_colorways(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "colorway.add" => self.colorway_add(a),
            "colorway.switch" => self.colorway_switch(a),
            "colorway.rename" => self.colorway_rename(a),
            "colorway.delete" => self.colorway_delete(a),
            "colorway.link" => self.colorway_link(a),
            "colorway.set-look" => self.colorway_set_look(a),
            _ => return None,
        })
    }

    pub(super) fn query_colorways(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "colorway.picture" => self.colorway_picture(a),
            _ => return None,
        })
    }

    /// The looks the garment has now.
    fn looks_now(&self) -> Vec<ItemLook> {
        let fabrics = self.doc.fabrics.iter().map(|f| ItemLook {
            item: f.id,
            color: f.color,
            look: Some(f.look),
            sides: f.sides,
            more: [None; 2],
        });
        fabrics
            .chain(self.doc.props.iter().map(|p| ItemLook {
                item: p.id,
                color: p.color,
                look: None,
                sides: [None; 2],
                more: [None; 2],
            }))
            .chain(self.doc.trims.style_items().into_iter().map(|s| ItemLook {
                item: s.item,
                color: s.color,
                look: None,
                sides: [None; 2],
                more: s.more,
            }))
            .chain(self.doc.artwork.styles.iter().map(|s| ItemLook {
                item: s.id,
                color: s.color,
                look: None,
                sides: [None; 2],
                more: [None; 2],
            }))
            .collect()
    }

    pub(in crate::session) fn wear_colorway(&mut self, id: Id) -> Result<(), CommandError> {
        let found = self.doc.production.colorways.iter().find(|c| c.id == id).cloned();
        let colorway = found.ok_or_else(|| CommandError::not_found("colourway", id))?;
        self.dress(&colorway.looks);
        self.doc.production.colorway = id;
        Ok(())
    }

    /// Gives the fabrics, the objects and the trims these looks.
    pub(in crate::session) fn dress(&mut self, looks: &[ItemLook]) {
        for l in looks {
            if let Some(f) = self.doc.fabric_mut(l.item) {
                f.color = l.color;
                f.look = l.look.unwrap_or(f.look);
                f.sides = l.sides;
            } else if let Some(p) = self.doc.prop_mut(l.item) {
                p.color = l.color;
            } else if let Some(s) = self.doc.artwork.styles.iter_mut().find(|s| s.id == l.item) {
                s.color = l.color;
            } else {
                self.doc.trims.paint(l.item, l.color, l.more);
            }
        }
    }

    fn colorway_add(&mut self, a: &Args<'_>) -> CommandResult {
        let name = self.language.name("Colourway").to_string();
        let now = self.looks_now();
        let p = &self.doc.production;
        if p.colorways.len() >= MAX_COLORWAYS - 1 {
            return Err(refused("the garment already has as many colourways as it can hold"));
        }
        let from = match a.id("from")? {
            Some(id) => {
                let found = p.colorways.iter().find(|c| c.id == id);
                found.ok_or_else(|| CommandError::not_found("colourway", id))?.looks.clone()
            }
            None => now.clone(),
        };
        // The first one is the garment as it was before there were any.
        if p.colorways.is_empty() {
            let id = self.doc.new_id();
            let first = Colorway { id, name: format!("{name} 1"), looks: now };
            self.doc.production.colorways.push(first);
            self.doc.production.colorway = id;
        }
        let id = self.doc.new_id();
        let number = self.doc.production.colorways.len() + 1;
        let name = name_or(a.text("name")?, &format!("{name} {number}"));
        self.doc.production.colorways.push(Colorway { id, name, looks: from });
        self.wear_colorway(id)?;
        Ok(Json::obj().with("colorway", id.into()))
    }

    fn colorway_switch(&mut self, a: &Args<'_>) -> CommandResult {
        self.wear_colorway(a.need_id("colorway")?)?;
        ok()
    }

    fn colorway_mut(&mut self, a: &Args<'_>) -> Result<&mut Colorway, CommandError> {
        let id = a.need_id("colorway")?;
        let found = self.doc.production.colorways.iter_mut().find(|c| c.id == id);
        found.ok_or_else(|| CommandError::not_found("colourway", id))
    }

    fn colorway_rename(&mut self, a: &Args<'_>) -> CommandResult {
        let name = name_or(a.text("name")?, "");
        self.colorway_mut(a)?.name = name;
        ok()
    }

    fn colorway_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.colorway_mut(a)?.id;
        self.doc.production.colorways.retain(|c| c.id != id);
        if self.doc.production.colorway == id {
            match self.doc.production.colorways.first().map(|c| c.id) {
                Some(next) => self.wear_colorway(next)?,
                None => self.doc.production.colorway = 0,
            }
        }
        ok()
    }

    fn colorway_link(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.production.colorways.is_empty() {
            return Err(refused("the garment has no colourways yet"));
        }
        let item = a.need_id("item")?;
        if !self.looks_now().iter().any(|l| l.item == item) {
            return Err(CommandError::not_found("fabric or object", item));
        }
        self.doc.production.linked.retain(|i| *i != item);
        if a.flag("linked")?.unwrap_or(false) {
            self.doc.production.linked.push(item);
        }
        ok()
    }

    /// Changes how an item looks in one colourway, whether it is the one worn or not.
    fn colorway_set_look(&mut self, a: &Args<'_>) -> CommandResult {
        let item = a.need_id("item")?;
        let color = |name: &str| -> Result<Option<[f32; 3]>, CommandError> {
            let wrong = || CommandError::bad("the colour must look like #a1b2c3");
            a.text(name)?.map(|t| color_from_hex(t).ok_or_else(wrong)).transpose()
        };
        let (own, weft) = (color("color")?, color("weft_color")?);
        let weave = a.choice("weave")?.and_then(Weave::from_key);
        let threads = a.number("threads", limits::THREADS.0, limits::THREADS.1)?;
        let share = |n: &str| a.number(n, 0.0, 1.0);
        let (depth, fuzz, roughness) = (share("depth")?, share("fuzz")?, share("roughness")?);
        let linked = self.doc.production.linked.contains(&item);
        let chosen = self.colorway_mut(a)?;
        let found = chosen.looks.iter_mut().find(|l| l.item == item);
        let look = found.ok_or_else(|| CommandError::not_found("fabric or object", item))?;
        look.color = own.unwrap_or(look.color);
        look.look = look.look.map(|k| Look {
            weave: weave.unwrap_or(k.weave),
            weft_color: weft.unwrap_or(k.weft_color),
            threads_per_cm: threads.unwrap_or(k.threads_per_cm),
            depth: depth.unwrap_or(k.depth),
            fuzz: fuzz.unwrap_or(k.fuzz),
            roughness: roughness.unwrap_or(k.roughness),
            ..k
        });
        // The one worn is what the garment shows, and a linked item is the same in all of them.
        let (look, id) = (*look, chosen.id);
        if linked || id == self.doc.production.colorway {
            self.dress(&[look]);
        }
        ok()
    }

    /// The draped garment in every colourway, side by side, as one picture.
    fn colorway_picture(&mut self, a: &Args<'_>) -> CommandResult {
        let height = a.integer("height", 120, 1600)?.unwrap_or(640) as u32;
        let width = (height * 5).div_ceil(8);
        let views: &[&str] = match a.choice("view")? {
            Some("all") => &["front", "right", "back", "left"],
            Some("front") => &["front"],
            Some("back") => &["back"],
            _ => &["three-quarter"],
        };
        let before = self.looks_now();
        let sets: Vec<(String, Vec<ItemLook>)> = if self.doc.production.colorways.is_empty() {
            vec![(self.doc.name.clone(), before.clone())]
        } else {
            self.doc.production.colorways.iter().map(|c| (c.name.clone(), c.looks.clone())).collect()
        };
        // One view: the colourways in a row. Several: a row for each colourway.
        let (across, down) = if views.len() == 1 { (sets.len(), 1) } else { (views.len(), sets.len()) };
        let (w, h) = (width as usize * across, height as usize * down);
        if w * h > 60_000_000 {
            return Err(refused("the picture would be too large; ask for a smaller height"));
        }
        let mut sheet = vec![0u8; w * h * 3];
        for (i, (_, looks)) in sets.iter().enumerate() {
            self.dress(looks);
            for (k, view) in views.iter().enumerate() {
                let (column, row) = if views.len() == 1 { (i, 0) } else { (k, i) };
                let pixels = self.snapshot_pixels(view, width, height, false);
                for (y, line) in pixels.chunks_exact(width as usize * 3).enumerate() {
                    let at = ((row * height as usize + y) * w + column * width as usize) * 3;
                    sheet[at..at + line.len()].copy_from_slice(line);
                }
            }
        }
        self.dress(&before);
        let names = sets.iter().map(|(name, _)| Json::str(name)).collect();
        binary_file(&png::encode(w as u32, h as u32, 3, &sheet), "png")
            .map(|j| j.with("colorways", Json::Arr(names)).with("width", w.into()).with("height", h.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, text, Bench};
    use cc_core::project::color_to_hex;

    #[test]
    fn colourways_hold_their_own_looks_and_linked_items_are_shared() {
        let mut b = Bench::new();
        b.piece(300.0, 400.0);
        let shell = b.doc().fabrics[0].id;
        b.run("fabric.update", &format!(r##"{{"fabric":{shell},"color":"#102030"}}"##));
        let two = id(&b.run("colorway.add", r#"{"name":"Red"}"#), "colorway");
        assert_eq!(b.doc().production.colorways.len(), 2);
        let one = b.doc().production.colorways[0].id;
        // What is edited belongs to the colourway worn, the new one.
        b.run("fabric.update", &format!(r##"{{"fabric":{shell},"color":"#cc0000","roughness":0.2}}"##));
        b.run("colorway.switch", &format!(r#"{{"colorway":{one}}}"#));
        assert_eq!(color_to_hex(b.doc().fabrics[0].color), "#102030");
        assert_eq!(b.doc().fabrics[0].look.roughness, 0.75);
        b.run("colorway.switch", &format!(r#"{{"colorway":{two}}}"#));
        assert_eq!(color_to_hex(b.doc().fabrics[0].color), "#cc0000");
        // The other one is changed without wearing it.
        let set = format!(r##"{{"colorway":{one},"item":{shell},"color":"#00cc00","weave":"twill"}}"##);
        b.run("colorway.set-look", &set);
        assert_eq!(color_to_hex(b.doc().fabrics[0].color), "#cc0000");
        assert_eq!(color_to_hex(b.doc().production.colorways[0].looks[0].color), "#00cc00");
        // A fabric added now comes to both alike, until it is unlinked.
        let lining = id(&b.run("fabric.add", "{}"), "fabric");
        b.run("fabric.update", &format!(r##"{{"fabric":{lining},"color":"#333333"}}"##));
        let color = |b: &Bench, way: usize| {
            let looks = &b.doc().production.colorways[way].looks;
            color_to_hex(looks.iter().find(|l| l.item == lining).unwrap().color)
        };
        assert_eq!((color(&b, 0), color(&b, 1)), ("#333333".into(), "#333333".into()));
        b.run("colorway.link", &format!(r#"{{"item":{lining},"linked":false}}"#));
        b.run("fabric.update", &format!(r##"{{"fabric":{lining},"color":"#444444"}}"##));
        assert_eq!((color(&b, 0), color(&b, 1)), ("#333333".into(), "#444444".into()));
        // A copy starts from the one named; deleting the one worn wears the first.
        let three = id(&b.run("colorway.add", &format!(r#"{{"from":{one}}}"#)), "colorway");
        assert_eq!(color_to_hex(b.doc().fabrics[0].color), "#00cc00");
        b.run("colorway.rename", &format!(r#"{{"colorway":{three},"name":"Moss"}}"#));
        assert_eq!(b.doc().production.colorways[2].name, "Moss");
        b.run("colorway.delete", &format!(r#"{{"colorway":{three}}}"#));
        assert_eq!(b.doc().production.colorway, one);
        b.run("fabric.delete", &format!(r#"{{"fabric":{lining}}}"#));
        assert!(b.doc().production.colorways.iter().all(|c| c.looks.len() == 1));
        b.fails("colorway.switch", r#"{"colorway":9999}"#);
        b.fails("colorway.set-look", &format!(r##"{{"colorway":{one},"item":9999,"color":"#000000"}}"##));
        b.fails("colorway.set-look", &format!(r#"{{"colorway":{one},"item":{shell},"color":"red"}}"#));
        b.fails("colorway.link", r#"{"item":9999}"#);
        // Back to the beginning, one step at a time.
        for _ in 0..13 {
            b.run("edit.undo", "{}");
        }
        assert!(b.doc().production.colorways.is_empty());
    }

    #[test]
    fn the_picture_shows_every_colourway_and_changes_nothing() {
        let mut b = Bench::new();
        b.run("sim.settings", r#"{"particle_distance":40}"#);
        b.run("block.add", r#"{"block":"skirt"}"#);
        let shell = b.doc().fabrics[0].id;
        b.run("fabric.update", &format!(r##"{{"fabric":{shell},"color":"#0000ff"}}"##));
        b.run("colorway.add", "{}");
        b.run("fabric.update", &format!(r##"{{"fabric":{shell},"color":"#ff0000"}}"##));
        let before = b.doc().clone();
        let out = b.run("colorway.picture", r#"{"height":160,"view":"front"}"#);
        assert_eq!((num(&out, "width"), num(&out, "height")), (200.0, 160.0));
        assert_eq!(b.doc(), &before);
        let png = cc_core::base64::decode(text(&out, "data")).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let all = b.run("colorway.picture", r#"{"height":120,"view":"all"}"#);
        assert_eq!((num(&all, "width"), num(&all, "height")), (300.0, 240.0));
    }
}
