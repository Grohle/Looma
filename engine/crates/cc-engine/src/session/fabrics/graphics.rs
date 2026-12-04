//! Graphics on pieces, their styles and groups, and prints over whole fabrics.

use super::looks::{edit_lay, edit_material, edit_size};
use super::{color, ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::artwork::{
    is_frame, shown, Fill, Graphic, GraphicStyle, Group, Ink, Print, Repeat, Technique, Tile, MAX_GRAPHICS,
};
use cc_core::doc::{limits, Id};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::material::Slot;
use cc_core::math::{v2, Vec2};
use cc_core::project::clean_name;
use cc_core::trims::Face;

/// Where a graphic goes among the others.
pub const ORDERS: &[&str] = &["top", "up", "down", "bottom"];
const C: f32 = limits::COORD;

impl Session {
    pub(super) fn edit_graphics(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "graphic.add" => self.graphic_add(a),
            "graphic.update" => self.graphic_update(a),
            "graphic.move" => self.graphic_move(a),
            "graphic.measure" => self.graphic_measure(a),
            "graphic.crop" => self.graphic_crop(a),
            "graphic.order" => self.graphic_order(a),
            "graphic.duplicate" => self.graphic_duplicate(a),
            "graphic.to-twin" => self.graphic_to_twin(a),
            "graphic.delete" => self.graphic_delete(a),
            "graphic.set-size-style" => self.graphic_set_size_style(a),
            "graphic.trace" => self.graphic_trace(a),
            "graphic.group" => self.graphic_group(a),
            "graphic.update-group" => self.group_update(a),
            "graphic.ungroup" => self.graphic_ungroup(a),
            "graphic.add-style" => self.artwork_add(a),
            "graphic.update-style" => self.artwork_update(a),
            "graphic.delete-style" => self.artwork_delete(a),
            "print.add" => self.print_add(a),
            "print.update" => self.print_update(a),
            "print.duplicate" => self.print_duplicate(a),
            "print.delete" => self.print_delete(a),
            _ => return None,
        })
    }

    pub(super) fn query_graphics(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "graphic.pick" => self.graphic_pick(a),
            "graphic.measures" => self.graphic_measures(a),
            _ => return None,
        })
    }

    fn graphic_mut(&mut self, id: Id) -> Result<&mut Graphic, CommandError> {
        let found = self.doc.artwork.graphics.iter_mut().find(|g| g.id == id);
        found.ok_or_else(|| CommandError::not_found("graphic", id))
    }

    fn need_graphic(&self, id: Id) -> Result<&Graphic, CommandError> {
        self.doc.artwork.graphic(id).ok_or_else(|| CommandError::not_found("graphic", id))
    }

    fn artwork_mut(&mut self, id: Id) -> Result<&mut GraphicStyle, CommandError> {
        let found = self.doc.artwork.styles.iter_mut().find(|s| s.id == id);
        found.ok_or_else(|| CommandError::not_found("graphic style", id))
    }

    fn size_of(&self, g: &Graphic) -> Vec2 {
        self.doc.artwork.style(g.style).map_or(Vec2::ZERO, |s| s.material.size)
    }

    // ---- styles ------------------------------------------------------------------------------

    fn new_artwork(&mut self, a: &Args<'_>) -> Result<Id, CommandError> {
        let id = a.need_id("image")?;
        let image = self.need_image(id)?.clone();
        if self.doc.artwork.styles.len() >= MAX_GRAPHICS {
            return Err(refused("the garment already has as many graphics as it can hold"));
        }
        let style = GraphicStyle::new(self.doc.new_id(), &image);
        let id = style.id;
        self.doc.artwork.styles.push(style);
        Ok(id)
    }

    fn artwork_add(&mut self, a: &Args<'_>) -> CommandResult {
        Ok(Json::obj().with("style", self.new_artwork(a)?.into()))
    }

    fn artwork_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("style")?;
        let image = a.id("image")?;
        let size = image.map(|i| self.need_image(i).map(|i| i.size_mm())).transpose()?;
        let original = self.doc.artwork.style(id).and_then(|s| s.material.map(Slot::Color));
        let original = original.and_then(|i| self.doc.artwork.image(i)).map(|i| i.size_mm());
        let new_color = color(a, "color")?;
        let line = |key: &str, most: usize| -> Result<Option<String>, CommandError> {
            Ok(a.text(key)?.map(|t| t.chars().take(most).collect()))
        };
        let (name, item, note) = (a.text("name")?.map(clean_name), line("item", 120)?, line("note", 2000)?);
        let (field, value) = (line("field", 120)?, line("value", 500)?);
        let roughness = a.number("roughness", 0.0, 1.0)?;
        let locked = a.flag("locked")?;
        let s = self.artwork_mut(id)?;
        s.locked = locked.unwrap_or(s.locked);
        let before = s.material.size;
        if let (Some(image), Some(size)) = (image, size) {
            s.material.maps[Slot::Color as usize] = Some(image);
            // As wide as the one before.
            s.material.size = v2(before.x, before.x * size.y / size.x);
        }
        if a.flag("original_size")?.unwrap_or(false) {
            s.material.size = original.unwrap_or(before);
        }
        edit_material(&mut s.material, a, true)?;
        edit_size(&mut s.material, a)?;
        if s.locked && locked != Some(true) && s.material.size != before {
            return Err(refused("the size of this graphic is locked"));
        }
        s.name = name.unwrap_or_else(|| std::mem::take(&mut s.name));
        s.item = item.unwrap_or_else(|| std::mem::take(&mut s.item));
        s.note = note.unwrap_or_else(|| std::mem::take(&mut s.note));
        s.color = new_color.unwrap_or(s.color);
        s.roughness = roughness.unwrap_or(s.roughness);
        s.technique = a.choice("technique")?.and_then(Technique::from_key).unwrap_or(s.technique);
        s.ink = a.choice("ink")?.and_then(Ink::from_key).unwrap_or(s.ink);
        if let Some(field) = field.filter(|f| !f.trim().is_empty()) {
            s.fields.retain(|f| f.0 != field);
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                if s.fields.len() >= 50 {
                    return Err(refused("a graphic can have fifty fields"));
                }
                s.fields.push((field, value));
            }
        }
        ok()
    }

    /// Removes a style with everything that shows it.
    fn artwork_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("style")?;
        self.artwork_mut(id)?;
        self.doc.artwork.styles.retain(|s| s.id != id);
        ok()
    }

    // ---- placing -----------------------------------------------------------------------------

    fn graphic_add(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        let (lo, hi) = self.pattern(pattern)?.bounds();
        let middle = (lo + hi) * 0.5;
        if self.doc.artwork.graphics.len() >= MAX_GRAPHICS {
            return Err(refused("the garment already has as many graphics as it can hold"));
        }
        let style = match a.id("style")? {
            Some(id) => self.artwork_mut(id)?.id,
            None => {
                let id = self.new_artwork(a)?;
                let s = self.artwork_mut(id)?;
                // A picture larger than the piece starts as large as fits on it.
                let room = (hi - lo) * 0.8;
                let k = (room.x / s.material.size.x).min(room.y / s.material.size.y).min(1.0);
                s.material.size *= k;
                edit_size(&mut s.material, a)?;
                id
            }
        };
        let at = v2(a.number("x", -C, C)?.unwrap_or(middle.x), a.number("y", -C, C)?.unwrap_or(middle.y));
        let id = self.doc.new_id();
        let mut g = Graphic::new(id, style, pattern, at);
        g.face = a.choice("face")?.and_then(Face::from_key).unwrap_or(g.face);
        self.doc.artwork.graphics.push(g);
        Ok(Json::obj().with("graphic", id.into()).with("style", style.into()))
    }

    fn graphic_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("graphic")?;
        let pattern = a.id("pattern")?;
        pattern.map(|p| self.pattern(p).map(|_| ())).transpose()?;
        let locked = a.flag("locked")?;
        let g = self.graphic_mut(id)?;
        let before = g.clone();
        g.locked = locked.unwrap_or(g.locked);
        g.pattern = pattern.unwrap_or(g.pattern);
        g.at = v2(a.number("x", -C, C)?.unwrap_or(g.at.x), a.number("y", -C, C)?.unwrap_or(g.at.y));
        g.angle = a.number("angle", -3600.0, 3600.0)?.map_or(g.angle, |v| v.rem_euclid(360.0));
        g.flip =
            [a.flag("flip_horizontal")?.unwrap_or(g.flip[0]), a.flag("flip_vertical")?.unwrap_or(g.flip[1])];
        g.face = a.choice("face")?.and_then(Face::from_key).unwrap_or(g.face);
        g.tile = a.choice("tile")?.and_then(Tile::from_key).unwrap_or(g.tile);
        g.lift = a.number("lift", 0.0, 20.0)?.unwrap_or(g.lift);
        g.over = a.flag("over_seams")?.unwrap_or(g.over);
        g.pinned = a.flag("pinned")?.unwrap_or(g.pinned);
        if g.over && (g.tile != Tile::None || !g.per_size.is_empty()) {
            return Err(refused("a graphic that goes over seams is one picture, the same in every size"));
        }
        let moved = (g.at, g.angle, g.lift, g.face, g.tile, g.pattern)
            != (before.at, before.angle, before.lift, before.face, before.tile, before.pattern);
        if before.locked && locked != Some(false) && moved {
            return Err(refused("the graphic is locked where it is"));
        }
        let style = g.style;
        if a.has("width") || a.has("height") || a.has("scale") {
            let s = self.artwork_mut(style)?;
            if s.locked {
                return Err(refused("the size of this graphic is locked"));
            }
            edit_size(&mut s.material, a)?;
        }
        ok()
    }

    /// The graphics a command is about: those named and, unless told not to, the groups they are in.
    fn with_groups(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let named = a.ids("graphics", MAX_GRAPHICS)?;
        let mut groups = Vec::new();
        for id in &named {
            groups.extend(self.need_graphic(*id)?.group);
        }
        if a.flag("alone")?.unwrap_or(false) {
            let held = |id: &Id| {
                let g = self.doc.artwork.graphic(*id);
                let group =
                    g.and_then(|g| g.group).and_then(|g| self.doc.artwork.groups.iter().find(|x| x.id == g));
                g.is_some_and(|g| g.pinned) || group.is_some_and(|g| g.locked)
            };
            if named.iter().any(held) {
                return Err(refused("it is held where it is in its group"));
            }
            return Ok(named);
        }
        let all = self.doc.artwork.graphics.iter();
        Ok(all
            .filter(|g| named.contains(&g.id) || g.group.is_some_and(|x| groups.contains(&x)))
            .map(|g| g.id)
            .collect())
    }

    /// Moves, turns and scales graphics together, about their common middle.
    fn graphic_move(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = self.with_groups(a)?;
        let by = v2(a.number("dx", -C, C)?.unwrap_or(0.0), a.number("dy", -C, C)?.unwrap_or(0.0));
        let turn = a.number("turn", -3600.0, 3600.0)?.unwrap_or(0.0);
        let scale = a.number("scale", 0.01, 100.0)?.unwrap_or(1.0);
        let graphics: Vec<Graphic> =
            chosen.iter().filter_map(|&id| self.doc.artwork.graphic(id)).cloned().collect();
        if graphics.iter().any(|g| g.locked) {
            return Err(refused("a graphic is locked where it is"));
        }
        if scale != 1.0 {
            let mut styles: Vec<Id> = graphics.iter().map(|g| g.style).collect();
            styles.sort_unstable();
            styles.dedup();
            for id in styles {
                let s = self.artwork_mut(id)?;
                if s.locked {
                    return Err(refused("the size of a graphic is locked"));
                }
                let range = cc_core::material::SIZE;
                s.material.size *= scale;
                if [s.material.size.x, s.material.size.y].iter().any(|v| !(range.0..=range.1).contains(v)) {
                    return Err(refused("the graphic would be too small or too large"));
                }
            }
        }
        for pattern in graphics.iter().map(|g| g.pattern).collect::<std::collections::BTreeSet<_>>() {
            let here: Vec<Vec2> = graphics.iter().filter(|g| g.pattern == pattern).map(|g| g.at).collect();
            let (lo, hi) = geom::bounds(&here);
            let middle = (lo + hi) * 0.5;
            for g in self.doc.artwork.graphics.iter_mut() {
                if g.pattern == pattern && chosen.contains(&g.id) {
                    let at = middle + ((g.at - middle) * scale).rotated(turn.to_radians()) + by;
                    g.at = v2(at.x.clamp(-C, C), at.y.clamp(-C, C));
                    g.angle = (g.angle + turn).rem_euclid(360.0);
                }
            }
        }
        ok()
    }

    /// Where a graphic is on its piece: its distances to the outline, straight left, right, up and down, from
    /// its own outline and from its middle.
    fn distances(&self, g: &Graphic) -> Result<[[f32; 4]; 2], CommandError> {
        let outline = self.pattern(g.pattern)?.outline();
        let corners = g.corners(self.size_of(g));
        let (lo, hi) = geom::bounds(&corners);
        let reach = |from: Vec2, way: Vec2| -> f32 {
            let n = outline.len();
            let mut best = f32::INFINITY;
            for i in 0..n {
                let (p, q) = (outline[i], outline[(i + 1) % n]);
                let d = q - p;
                let det = way.x * d.y - way.y * d.x;
                if det.abs() < 1e-9 {
                    continue;
                }
                let r = p - from;
                let (t, u) = ((r.x * d.y - r.y * d.x) / det, (r.x * way.y - r.y * way.x) / det);
                if t > 0.0 && (-1e-6..=1.0 + 1e-6).contains(&u) {
                    best = best.min(t);
                }
            }
            if best.is_finite() {
                best
            } else {
                0.0
            }
        };
        let m = (lo + hi) * 0.5;
        let ways = [v2(-1.0, 0.0), v2(1.0, 0.0), v2(0.0, 1.0), v2(0.0, -1.0)];
        let centre = ways.map(|w| reach(m, w));
        let half = [m.x - lo.x, hi.x - m.x, hi.y - m.y, m.y - lo.y];
        Ok([[0, 1, 2, 3].map(|k| centre[k] - half[k]), centre])
    }

    fn graphic_measures(&mut self, a: &Args<'_>) -> CommandResult {
        let g = self.need_graphic(a.need_id("graphic")?)?.clone();
        let [outline, centre] = self.distances(&g)?;
        let row = |v: [f32; 4]| {
            Json::obj()
                .with("left", v[0].into())
                .with("right", v[1].into())
                .with("up", v[2].into())
                .with("down", v[3].into())
        };
        Ok(Json::obj().with("outline", row(outline)).with("centre", row(centre)))
    }

    /// Puts a graphic at some distances from the outline of its piece, from its own outline or its middle.
    fn graphic_measure(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("graphic")?;
        let g = self.need_graphic(id)?.clone();
        if g.locked {
            return Err(refused("the graphic is locked where it is"));
        }
        let centre = a.choice("from")? == Some("centre");
        let mut at = g.at;
        // One way at a time: what is to the left changes as it goes up.
        for (k, (name, way)) in
            [("left", v2(1.0, 0.0)), ("right", v2(-1.0, 0.0)), ("up", v2(0.0, -1.0)), ("down", v2(0.0, 1.0))]
                .into_iter()
                .enumerate()
        {
            if let Some(wanted) = a.number(name, -C, C)? {
                let now = self.distances(&Graphic { at, ..g.clone() })?[usize::from(centre)][k];
                at += way * (wanted - now);
            }
        }
        self.graphic_mut(id)?.at = v2(at.x.clamp(-C, C), at.y.clamp(-C, C));
        ok()
    }

    fn graphic_crop(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("graphic")?;
        let fill_color = color(a, "fill_color")?;
        let g = self.graphic_mut(id)?;
        let mut frame = g.crop;
        for (to, name) in frame.iter_mut().zip(["left", "top", "right", "bottom"]) {
            if let Some(v) = a.number(name, -5.0, 6.0)? {
                *to = v;
                g.cropped = true;
            }
        }
        if !is_frame(frame) {
            return Err(refused("the frame of the crop would be nothing"));
        }
        g.crop = frame;
        g.cropped = a.flag("on")?.unwrap_or(g.cropped);
        g.fill = a.choice("fill")?.and_then(Fill::from_key).unwrap_or(g.fill);
        g.fill_color = fill_color.unwrap_or(g.fill_color);
        ok()
    }

    fn graphic_order(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("graphic")?;
        let pattern = self.need_graphic(id)?.pattern;
        let list = &mut self.doc.artwork.graphics;
        // Only those of the same piece can lie on it.
        let mut own: Vec<usize> = (0..list.len()).filter(|&i| list[i].pattern == pattern).collect();
        let slots = own.clone();
        let now = own.iter().position(|&i| list[i].id == id).unwrap_or(0);
        let last = own.len() - 1;
        // Just above another graphic of the piece: how the layers of a group are put in order.
        if let Some(other) = a.id("over")? {
            let Some(below) = own.iter().position(|&i| list[i].id == other) else {
                return Err(refused("a graphic can only be put over another of the same piece"));
            };
            let moved = own.remove(now);
            let below = if below > now { below - 1 } else { below };
            own.insert(below + 1, moved);
            let new: Vec<Graphic> = own.iter().map(|&i| list[i].clone()).collect();
            for (slot, g) in slots.into_iter().zip(new) {
                list[slot] = g;
            }
            return ok();
        }
        let to = match a.choice("to")? {
            Some("up") => (now + 1).min(last),
            Some("down") => now.saturating_sub(1),
            Some("bottom") => 0,
            _ => last,
        };
        let moved = own.remove(now);
        own.insert(to, moved);
        let new: Vec<Graphic> = own.iter().map(|&i| list[i].clone()).collect();
        for (slot, g) in slots.into_iter().zip(new) {
            list[slot] = g;
        }
        ok()
    }

    /// A copy of a graphic, somewhere else or on another piece, or its mirror image.
    fn graphic_duplicate(&mut self, a: &Args<'_>) -> CommandResult {
        let mut made = Vec::new();
        let chosen = a.ids("graphics", MAX_GRAPHICS)?;
        if self.doc.artwork.graphics.len() + chosen.len() > MAX_GRAPHICS {
            return Err(refused("the garment already has as many graphics as it can hold"));
        }
        let pattern = a.id("pattern")?;
        pattern.map(|p| self.pattern(p).map(|_| ())).transpose()?;
        let mirror = a.flag("mirror")?.unwrap_or(false);
        let first =
            self.need_graphic(*chosen.first().ok_or_else(|| CommandError::bad("no graphic was named"))?)?.at;
        let to = v2(
            a.number("x", -C, C)?.unwrap_or(first.x + 20.0),
            a.number("y", -C, C)?.unwrap_or(first.y - 20.0),
        );
        for id in chosen {
            let g = self.need_graphic(id)?.clone();
            let mut copy = Graphic {
                id: self.doc.new_id(),
                pattern: pattern.unwrap_or(g.pattern),
                group: None,
                locked: false,
                ..g
            };
            let off = copy.at - first;
            copy.at = to + if mirror { v2(-off.x, off.y) } else { off };
            if mirror {
                (copy.angle, copy.flip[0]) = ((-copy.angle).rem_euclid(360.0), !copy.flip[0]);
            }
            made.push(copy.id.into());
            self.doc.artwork.graphics.push(copy);
        }
        Ok(Json::obj().with("graphics", Json::Arr(made)))
    }

    /// The same graphic on the linked piece, at the place that mirrors its own.
    fn graphic_to_twin(&mut self, a: &Args<'_>) -> CommandResult {
        let g = self.need_graphic(a.need_id("graphic")?)?.clone();
        let twin = self.doc.twins.iter().find(|t| t.other(g.pattern).is_some()).copied();
        let twin = twin.ok_or_else(|| refused("the piece has no linked piece"))?;
        let to = twin.other(g.pattern).expect("just found");
        let (a0, b0) = (self.pattern(g.pattern)?, self.pattern(to)?);
        let (n, closed) = (a0.points.len(), true);
        // The twins' points correspond; their first one says where the copy goes.
        let image = twin.image(0, n, closed);
        let (from, there) = (a0.points[0].p, b0.points[image].p);
        let off = g.at - from;
        let off = if twin.mirrored { v2(-off.x, off.y) } else { off };
        let mut copy =
            Graphic { id: self.doc.new_id(), pattern: to, at: there + off, group: None, locked: false, ..g };
        if twin.mirrored {
            copy.angle = (-copy.angle).rem_euclid(360.0);
        }
        let id = copy.id;
        self.doc.artwork.graphics.push(copy);
        Ok(Json::obj().with("graphic", id.into()))
    }

    fn graphic_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("graphics", MAX_GRAPHICS)?;
        for id in &chosen {
            if self.need_graphic(*id)?.locked {
                return Err(refused("the graphic is locked where it is"));
            }
        }
        self.doc.artwork.graphics.retain(|g| !chosen.contains(&g.id));
        ok()
    }

    /// Another style for a graphic in one size of its piece.
    fn graphic_set_size_style(&mut self, a: &Args<'_>) -> CommandResult {
        let (id, size) = (a.need_id("graphic")?, a.need_id("size")?);
        let style = a.id("style")?;
        style.map(|s| self.artwork_mut(s).map(|_| ())).transpose()?;
        let g = self.need_graphic(id)?;
        let graded = self.doc.production.graded(g.pattern).map(|x| x.group);
        if graded.is_none() || self.doc.production.group_of(size).map(|x| x.id) != graded {
            return Err(refused("that is no size of the piece the graphic is on"));
        }
        let g = self.graphic_mut(id)?;
        g.per_size.retain(|(s, _)| *s != size);
        g.per_size.extend(style.map(|s| (size, s)));
        if !g.per_size.is_empty() && g.over {
            return Err(refused("a graphic that goes over seams is the same in every size"));
        }
        ok()
    }

    /// The outline of the artwork as a shape inside the piece.
    fn graphic_trace(&mut self, a: &Args<'_>) -> CommandResult {
        let g = self.need_graphic(a.need_id("graphic")?)?.clone();
        let style =
            self.doc.artwork.style(g.style).cloned().ok_or_else(|| refused("the graphic has no style"))?;
        let m = style.material;
        let picture = self.textures.pixels(&self.doc.artwork, m.map(Slot::Color));
        let picture = picture.ok_or_else(|| refused("the graphic has no picture"))?;
        let small = crate::textures::no_larger((*picture).clone(), 256);
        let line = contour(&small)
            .ok_or_else(|| refused("the picture has no outline that can be told from what is round it"))?;
        let tolerance = a.number("tolerance", 0.1, 50.0)?.unwrap_or(1.0);
        let place = |q: Vec2| {
            let turn = |on: bool, v: f32| if on { 1.0 - v } else { v };
            let q = v2(turn(g.flip[0], q.x) - 0.5, 0.5 - turn(g.flip[1], q.y));
            g.at + v2(q.x * m.size.x, q.y * m.size.y).rotated(g.angle.to_radians())
        };
        // Round the corners of the pixels first: what is followed is the motif, not its stairs.
        let n = line.len();
        let soft = (0..n).map(|i| (0..5).fold(Vec2::ZERO, |sum, k| sum + line[(i + n + k - 2) % n]) * 0.2);
        let points = simpler(&soft.map(place).collect::<Vec<_>>(), tolerance);
        if points.len() < 3 {
            return Err(refused("the picture has no outline that can be told from what is round it"));
        }
        let points = Json::Arr(points.into_iter().map(super::pair).collect());
        let args =
            Json::obj().with("pattern", g.pattern.into()).with("closed", true.into()).with("points", points);
        let spec = crate::registry::find("line.add").expect("it is in the list");
        self.edit_inner("line.add", &Args::new(spec, &args)?)
            .unwrap_or_else(|| Err(refused("lines cannot be added")))
    }

    /// The graphics at a place of a piece, from the one on top.
    fn graphic_pick(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        let at = v2(a.need_number("x", -C, C)?, a.need_number("y", -C, C)?);
        let mut found = Vec::new();
        for (g, way) in self.graphics_on(pattern).into_iter().rev() {
            let m = cc_core::material::after(&g.to_picture(self.size_of(&g)), &way);
            let frame = match g.tile {
                Tile::None => g.frame(),
                Tile::Row => [-1.0e9, g.frame()[1], 1.0e9, g.frame()[3]],
                Tile::Column => [g.frame()[0], -1.0e9, g.frame()[2], 1.0e9],
                Tile::All => [-1.0e9, -1.0e9, 1.0e9, 1.0e9],
            };
            if shown(&m, frame, at) {
                found.push(g.id.into());
            }
        }
        Ok(Json::obj().with("graphics", Json::Arr(found)))
    }

    // ---- groups ------------------------------------------------------------------------------

    fn graphic_group(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("graphics", MAX_GRAPHICS)?;
        if chosen.len() < 2 {
            return Err(refused("a group needs two graphics"));
        }
        let mut pieces = Vec::new();
        for id in &chosen {
            let g = self.need_graphic(*id)?;
            if g.group.is_some() {
                return Err(refused("one of them is in a group already"));
            }
            pieces.push(g.pattern);
        }
        if pieces.iter().any(|p| *p != pieces[0]) {
            return Err(refused("a group is on one piece"));
        }
        let id = self.doc.new_id();
        let name = clean_name(a.text("name")?.unwrap_or(self.language.name("Group")));
        self.doc.artwork.groups.push(Group { id, name, locked: false });
        self.doc
            .artwork
            .graphics
            .iter_mut()
            .filter(|g| chosen.contains(&g.id))
            .for_each(|g| g.group = Some(id));
        Ok(Json::obj().with("group", id.into()))
    }

    fn group_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("group")?;
        let name = a.text("name")?.map(clean_name);
        let locked = a.flag("locked")?;
        let more = a.ids("graphics", MAX_GRAPHICS)?;
        let there = self.doc.artwork.groups.iter_mut().find(|g| g.id == id);
        let group = there.ok_or_else(|| CommandError::not_found("group", id))?;
        group.name = name.unwrap_or_else(|| group.name.clone());
        group.locked = locked.unwrap_or(group.locked);
        let pattern = self.doc.artwork.graphics.iter().find(|g| g.group == Some(id)).map(|g| g.pattern);
        for x in more {
            let g = self.graphic_mut(x)?;
            if g.group.is_some() || Some(g.pattern) != pattern {
                return Err(refused("only a graphic of the same piece that is in no group can join it"));
            }
            g.group = Some(id);
        }
        ok()
    }

    fn graphic_ungroup(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("group")?;
        if !self.doc.artwork.groups.iter().any(|g| g.id == id) {
            return Err(CommandError::not_found("group", id));
        }
        self.doc.artwork.groups.retain(|g| g.id != id);
        ok()
    }

    // ---- prints ------------------------------------------------------------------------------

    fn print_mut(&mut self, a: &Args<'_>) -> Result<&mut Print, CommandError> {
        let id = a.need_id("print")?;
        let found = self.doc.artwork.prints.iter_mut().find(|p| p.id == id);
        found.ok_or_else(|| CommandError::not_found("print", id))
    }

    fn print_add(&mut self, a: &Args<'_>) -> CommandResult {
        let fabric = self.need_fabric(a)?.id;
        let image = self.need_image(a.need_id("image")?)?.clone();
        let style = GraphicStyle::new(0, &image);
        let id = self.doc.new_id();
        self.doc.artwork.prints.push(Print {
            id,
            fabric,
            name: clean_name(&style.name),
            face: Face::Front,
            repeat: Repeat::Block,
            space: Vec2::ZERO,
            shift: Vec2::ZERO,
            color: [1.0; 3],
            roughness: 0.7,
            material: style.material,
            blend: false,
        });
        Ok(Json::obj().with("print", id.into()))
    }

    fn print_update(&mut self, a: &Args<'_>) -> CommandResult {
        let image = a.id("image")?;
        image.map(|i| self.need_image(i).map(|_| ())).transpose()?;
        let new_color = color(a, "color")?;
        let p = self.print_mut(a)?;
        if image.is_some() {
            p.material.maps[Slot::Color as usize] = image;
        }
        edit_material(&mut p.material, a, true)?;
        edit_size(&mut p.material, a)?;
        edit_lay(&mut p.material, a)?;
        p.name = a.text("name")?.map_or_else(|| p.name.clone(), clean_name);
        p.color = new_color.unwrap_or(p.color);
        p.roughness = a.number("roughness", 0.0, 1.0)?.unwrap_or(p.roughness);
        p.face = a.choice("face")?.and_then(Face::from_key).unwrap_or(p.face);
        p.repeat = a.choice("repeat")?.and_then(Repeat::from_key).unwrap_or(p.repeat);
        p.blend = a.flag("blend")?.unwrap_or(p.blend);
        let put = |x: &str, y: &str, old: Vec2, lo: f32| -> Result<Vec2, CommandError> {
            Ok(v2(a.number(x, lo, 5000.0)?.unwrap_or(old.x), a.number(y, lo, 5000.0)?.unwrap_or(old.y)))
        };
        p.space = put("space_x", "space_y", p.space, 0.0)?;
        p.shift = put("shift_x", "shift_y", p.shift, -5000.0)?;
        ok()
    }

    fn print_duplicate(&mut self, a: &Args<'_>) -> CommandResult {
        let mut copy = self.print_mut(a)?.clone();
        if let Some(to) = a.id("fabric")? {
            copy.fabric = self.need_fabric(a)?.id;
            debug_assert_eq!(copy.fabric, to);
        }
        copy.id = self.doc.new_id();
        copy.name = clean_name(&self.language.copy_of(&copy.name));
        let id = copy.id;
        self.doc.artwork.prints.push(copy);
        Ok(Json::obj().with("print", id.into()))
    }

    fn print_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.print_mut(a)?.id;
        self.doc.artwork.prints.retain(|p| p.id != id);
        ok()
    }
}

/// The outline of the largest thing on a picture, in shares of it from its top left: what is not see-through
/// or, on a picture that is whole, what is not like its corners.
fn contour(p: &cc_core::image::Pixels) -> Option<Vec<Vec2>> {
    let (w, h) = (p.width as i32, p.height as i32);
    let clear = p.has_alpha();
    let corner = p.at(0, 0);
    let inside = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= w || y >= h {
            return false;
        }
        let c = p.at(x, y);
        if clear {
            c[3] > 127
        } else {
            (0..3).map(|k| i32::from(c[k].abs_diff(corner[k]))).sum::<i32>() > 60
        }
    };
    let mut seen = vec![0u32; (w * h) as usize];
    let mut best: (usize, (i32, i32)) = (0, (0, 0));
    for start in 0..w * h {
        let (x, y) = (start % w, start / w);
        if seen[start as usize] > 0 || !inside(x, y) {
            continue;
        }
        let (mut count, mut waiting) = (0, vec![(x, y)]);
        seen[start as usize] = 1;
        while let Some((x, y)) = waiting.pop() {
            count += 1;
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if inside(nx, ny) && seen[(ny * w + nx) as usize] == 0 {
                    seen[(ny * w + nx) as usize] = 1;
                    waiting.push((nx, ny));
                }
            }
        }
        if count > best.0 {
            best = (count, (x, y));
        }
    }
    if best.0 < 12 || best.0 as i32 >= w * h {
        return None;
    }
    // Round its border along the sides of its pixels, with the thing on the right; the first pixel found has
    // nothing above it.
    let start = best.1;
    let (mut at, mut way) = (start, (1, 0));
    let mut line = Vec::new();
    for _ in 0..4 * w * h {
        line.push(v2(at.0 as f32 / w as f32, at.1 as f32 / h as f32));
        at = (at.0 + way.0, at.1 + way.1);
        // The pixels ahead on the left and on the right.
        let side = |left: bool| {
            let turn = if left { (way.1, -way.0) } else { (-way.1, way.0) };
            let (x, y) = (2 * at.0 + way.0 + turn.0, 2 * at.1 + way.1 + turn.1);
            inside((x - 1).div_euclid(2), (y - 1).div_euclid(2))
        };
        way = if !side(false) {
            (-way.1, way.0)
        } else if side(true) {
            (way.1, -way.0)
        } else {
            way
        };
        if at == start {
            return Some(line);
        }
    }
    None
}

/// A closed line with fewer points, nowhere further than a tolerance from it (Ramer, Douglas and Peucker).
fn simpler(line: &[Vec2], tolerance: f32) -> Vec<Vec2> {
    fn keep(line: &[Vec2], tolerance: f32, out: &mut Vec<Vec2>) {
        let (a, b) = (line[0], line[line.len() - 1]);
        let d = b - a;
        let off = |p: Vec2| {
            if d.length() < 1e-6 {
                p.distance(a)
            } else {
                ((p.x - a.x) * d.y - (p.y - a.y) * d.x).abs() / d.length()
            }
        };
        let far = (1..line.len() - 1).max_by(|&i, &j| off(line[i]).total_cmp(&off(line[j])));
        match far.filter(|&i| off(line[i]) > tolerance) {
            Some(i) => {
                keep(&line[..=i], tolerance, out);
                keep(&line[i..], tolerance, out);
            }
            None => out.push(a),
        }
    }
    if line.len() < 4 {
        return line.to_vec();
    }
    let far =
        (0..line.len()).max_by(|&i, &j| line[i].distance(line[0]).total_cmp(&line[j].distance(line[0])));
    let far = far.unwrap_or(1).max(1);
    let mut out = Vec::new();
    keep(&line[..=far], tolerance, &mut out);
    let back: Vec<Vec2> = line[far..].iter().chain([&line[0]]).copied().collect();
    keep(&back, tolerance, &mut out);
    out
}
