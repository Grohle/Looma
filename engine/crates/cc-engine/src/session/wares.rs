//! Imported objects as hardware: what the cloth makes of them, articles they share, groups, threads,
//! copies, and the trims kept as files.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::hardware;
use cc_core::doc::{limits, Attach, Id, Prop};
use cc_core::json::Json;
use cc_core::math::{v2, v3, Frame, Vec3};
use cc_core::meshio::TriMesh;
use cc_core::project::clean_name;
use cc_core::ware::{self, plain, ranges, Motion, Tie, Ware, MAX_PARTS, MAX_TIES};
use cc_sim::objects::own_frame;
use cc_sim::surface::Surface;
use cc_sim::tape::Skin;
use std::sync::Arc;

/// How a mirrored copy goes with what it was copied from.
pub const KIN: &[&str] = &["linked", "new"];
const MOST: usize = 2_000;

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

fn all_json(ids: &[Id]) -> Json {
    Json::obj().with("props", Json::Arr(ids.iter().map(|&i| i.into()).collect()))
}

/// What the cloth and the solver make of an object: when it changes the cloth is tied anew.
pub(super) fn felt(p: &Prop) -> impl PartialEq + '_ {
    let w = &p.ware;
    let place = (p.origin, p.yaw, p.pitch, p.roll, p.scale, p.attach.map(|a| (a.pattern, a.at)));
    let shape = (Arc::as_ptr(&p.mesh) as usize, w.stretch, w.mirrored);
    (p.id, place, shape, (w.motion, w.solid, w.gap, w.weight, w.group), &w.ties)
}

impl Session {
    pub(super) fn edit_wares(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "prop.behave" => self.prop_behave(a),
            "prop.show-all" => {
                self.doc.props.iter_mut().for_each(|p| p.ware.hidden = false);
                Ok(Json::obj())
            }
            "prop.article" => self.prop_article(a),
            "prop.name-part" => self.prop_name_part(a),
            "prop.size" => self.prop_size(a),
            "prop.group" => self.prop_group(a, true),
            "prop.ungroup" => self.prop_group(a, false),
            "prop.copy" => self.prop_copy(a),
            "prop.copy-symmetric" => self.prop_symmetric(a),
            "prop.tie" => self.prop_tie(a),
            "prop.untie" => self.prop_untie(a),
            "prop.make" => self.prop_make(a),
            "prop.open" => self.prop_open(a),
            "prop.from-pieces" => self.prop_from_pieces(a),
            _ => return None,
        })
    }

    pub(super) fn query_wares(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "prop.save" => self.prop_save(a),
            "prop.parts" => self.prop_parts(a),
            "prop.pick" => self.prop_pick(a),
            "prop.threads" => Ok(self.prop_threads()),
            _ => return None,
        })
    }

    fn props_arg(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let mut ids = a.ids("props", MOST)?;
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err(CommandError::bad("say which objects"));
        }
        match ids.iter().find(|&&p| self.doc.prop(p).is_none()) {
            Some(&p) => Err(CommandError::not_found("object", p)),
            None => Ok(ids),
        }
    }

    fn the_prop(&self, a: &Args<'_>) -> Result<&Prop, CommandError> {
        let id = a.need_id("prop")?;
        self.doc.prop(id).ok_or_else(|| CommandError::not_found("object", id))
    }

    /// Before an object that moved with the cloth is edited, the garment learns where it is.
    pub(super) fn land_objects(&mut self, a: &Args<'_>) {
        let Some(cloth) = self.cloth.as_ref() else { return };
        // An argument a command does not have is an error, and says nothing about objects.
        let one = |name| a.id_if_any(name);
        let mut ids: Vec<Id> = ["prop", "object"].into_iter().filter_map(one).collect();
        ids.extend(a.ids_if_any("props"));
        ids.extend(a.ids_if_any("objects"));
        let ids: Vec<Id> = ids.into_iter().flat_map(|id| self.doc.moves_with(id)).collect();
        for id in ids {
            let Some(p) = self.doc.prop_mut(id) else { continue };
            let Some(f) = cloth.object_frame(id).filter(|f| !same_place(f, &own_frame(p))) else { continue };
            p.origin = f.origin;
            (p.yaw, p.pitch, p.roll) = f.euler_deg();
        }
    }

    /// Gives the rest of an object's family what they share.
    pub(super) fn share_article(&mut self, id: Id) {
        let Some(like) = self.doc.prop(id).cloned() else { return };
        for p in self.doc.props.iter_mut().filter(|p| p.id != id && p.family() == like.family()) {
            p.as_its_kin(&like);
        }
    }

    fn prop_behave(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.props_arg(a)?;
        let motion = a.choice("motion")?.and_then(Motion::from_key);
        let (solid, hidden) = (a.flag("solid")?, a.flag("hidden")?);
        let gap = a.number("gap", ranges::GAP.0, ranges::GAP.1)?;
        for id in ids.into_iter().flat_map(|id| self.doc.moves_with(id)).collect::<Vec<_>>() {
            let Some(p) = self.doc.prop_mut(id) else { continue };
            let w = &mut p.ware;
            w.motion = motion.unwrap_or(w.motion);
            w.solid = solid.unwrap_or(w.solid);
            w.hidden = hidden.unwrap_or(w.hidden);
            w.gap = gap.unwrap_or(w.gap);
        }
        Ok(Json::obj())
    }

    fn prop_article(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.the_prop(a)?.id;
        let weight = a.number("weight", ranges::WEIGHT.0, ranges::WEIGHT.1)?;
        let shine = a.number("shine", 0.0, 1.0)?;
        let (item, supplier) = (a.text("item")?.map(plain), a.text("supplier")?.map(plain));
        let mut sizes = [None; 3];
        for (slot, name) in sizes.iter_mut().zip(["sx", "sy", "sz"]) {
            *slot = a.number(name, ranges::STRETCH.0, ranges::STRETCH.1)?;
        }
        let keep = a.flag("keep")?.unwrap_or(false);
        let Some(p) = self.doc.prop_mut(id) else { return Err(CommandError::not_found("object", id)) };
        let w = &mut p.ware;
        w.weight = weight.unwrap_or(w.weight);
        w.shine = shine.unwrap_or(w.shine);
        w.item = item.unwrap_or_else(|| w.item.clone());
        w.supplier = supplier.unwrap_or_else(|| w.supplier.clone());
        match (keep, (0..3).find(|&k| sizes[k].is_some())) {
            // In proportion to the one that is said.
            (true, Some(k)) => {
                let by = sizes[k].unwrap_or(1.0) / w.stretch[k];
                w.stretch = within(w.stretch.map(|s| s * by))?;
            }
            _ => w.stretch = [0, 1, 2].map(|k| sizes[k].unwrap_or(w.stretch[k])),
        }
        self.share_article(id);
        Ok(Json::obj())
    }

    /// The object a ray meets first, of those that are shown, and where.
    fn prop_pick(&mut self, a: &Args<'_>) -> CommandResult {
        let (origin, direction) = super::ray(a)?;
        let near = self
            .prop_surfaces()
            .into_iter()
            .filter_map(|(id, _, surface)| Some((id, Skin::of_body(&surface).hit(origin, direction)?)))
            .min_by(|x, y| x.1 .2.total_cmp(&y.1 .2));
        let Some((id, (_, p, _))) = near else { return Ok(Json::obj().with("hit", false.into())) };
        Ok(Json::obj()
            .with("hit", true.into())
            .with("prop", id.into())
            .with("x", p.x.into())
            .with("y", p.y.into())
            .with("z", p.z.into()))
    }

    /// Every thread an object shown hangs by, from its point of the object to its point of the cloth.
    fn prop_threads(&self) -> Json {
        let positions = self.cloth.as_ref().map(|c| c.positions_mm()).unwrap_or_default();
        let on_cloth = |pattern: Id, at: cc_core::math::Vec2| -> Option<Vec3> {
            let Some(cloth) = self.cloth.as_ref() else {
                // Not cut yet: where the piece is arranged.
                return self.doc.pattern(pattern).map(|p| p.placement.apply(at));
            };
            let piece = cloth.pieces.iter().find(|p| p.pattern == pattern)?;
            let range = piece.first_point as usize..(piece.first_point + piece.point_count) as usize;
            let near =
                range.min_by(|&i, &j| cloth.flat[i].distance(at).total_cmp(&cloth.flat[j].distance(at)))?;
            positions.get(near).copied()
        };
        let mut out = Vec::new();
        for p in self.doc.props.iter().filter(|p| !p.ware.hidden) {
            let frame = self.prop_frame(p);
            for t in &p.ware.ties {
                let Some(to) = on_cloth(t.pattern, t.on) else { continue };
                let from = frame.apply(p.sized(t.at));
                let xyz = |v: Vec3| Json::Arr([v.x, v.y, v.z].map(Json::f32).to_vec());
                out.push(
                    Json::obj()
                        .with("prop", p.id.into())
                        .with("tie", t.id.into())
                        .with("from", xyz(from))
                        .with("to", xyz(to)),
                );
            }
        }
        Json::obj().with("threads", Json::Arr(out))
    }

    fn prop_parts(&mut self, a: &Args<'_>) -> CommandResult {
        let p = self.the_prop(a)?;
        let n = p.part_count().min(MAX_PARTS);
        let name = |k: usize| Json::str(p.ware.parts.get(k).map_or("", String::as_str));
        Ok(Json::obj().with("parts", Json::Arr((0..n).map(name).collect())))
    }

    fn prop_name_part(&mut self, a: &Args<'_>) -> CommandResult {
        let p = self.the_prop(a)?;
        let (id, n) = (p.id, p.part_count().min(MAX_PARTS));
        let part = a.integer("part", 1, n as i64)?.unwrap_or(1) as usize - 1;
        let name = plain(a.text("name")?.unwrap_or(""));
        if let Some(p) = self.doc.prop_mut(id) {
            let parts = &mut p.ware.parts;
            parts.resize(parts.len().max(part + 1), String::new());
            parts[part] = name;
        }
        self.share_article(id);
        Ok(Json::obj())
    }

    /// Makes objects larger or smaller, along their own axes; a group about its middle.
    fn prop_size(&mut self, a: &Args<'_>) -> CommandResult {
        let ids: Vec<Id> = self.props_arg(a)?.into_iter().flat_map(|id| self.doc.moves_with(id)).collect();
        let by = |name| a.number(name, 0.01, 100.0);
        let all = by("by")?.unwrap_or(1.0);
        let f = [by("x")?.unwrap_or(1.0), by("y")?.unwrap_or(1.0), by("z")?.unwrap_or(1.0)];
        let uneven = f != [1.0; 3];
        if uneven && ids.len() > 1 {
            return Err(refused("several objects only grow in proportion; say 'by'"));
        }
        let middle = ids.iter().filter_map(|&i| self.doc.prop(i)).fold(Vec3::ZERO, |s, p| s + p.origin)
            / ids.len() as f32;
        let mut sized: Vec<Id> = Vec::new();
        for &id in &ids {
            let Some(p) = self.doc.prop_mut(id) else { continue };
            if p.attach.is_none() && ids.len() > 1 {
                p.origin = middle + (p.origin - middle) * all;
            }
            // Two of a family are sized once.
            if sized.contains(&p.family()) {
                continue;
            }
            sized.push(p.family());
            let stretch = [0, 1, 2].map(|k| p.ware.stretch[k] * f[k] * all);
            p.ware.stretch = within(stretch)?;
            self.share_article(id);
        }
        Ok(Json::obj())
    }

    fn prop_group(&mut self, a: &Args<'_>, join: bool) -> CommandResult {
        let ids: Vec<Id> = self.props_arg(a)?.into_iter().flat_map(|id| self.doc.moves_with(id)).collect();
        if join {
            if ids.len() < 2 {
                return Err(refused("a group is of two objects or more"));
            }
            if ids.iter().any(|&i| self.doc.prop(i).is_some_and(|p| p.attach.is_some())) {
                return Err(refused("an object fastened flat on a piece moves with it, not with a group"));
            }
        }
        let first = ids[0];
        for &id in &ids {
            if let Some(p) = self.doc.prop_mut(id) {
                p.ware.group = join.then_some(first);
            }
        }
        Ok(all_json(&ids))
    }

    fn room_for_props(&self, more: usize) -> Result<(), CommandError> {
        if self.doc.props.len() + more > MOST {
            return Err(refused("the garment already has as many objects as it can hold"));
        }
        Ok(())
    }

    /// A copy of an object; `linked`, it is one more of the same article.
    fn another(&mut self, of: Id, linked: bool) -> Result<Prop, CommandError> {
        let family =
            self.doc.prop(of).map(Prop::family).ok_or_else(|| CommandError::not_found("object", of))?;
        let id = self.doc.new_id();
        let mut p = self.doc.prop(of).cloned().ok_or_else(|| CommandError::not_found("object", of))?;
        p.id = id;
        (p.ware.ties, p.ware.group) = (Vec::new(), None);
        p.ware.family = if linked { family } else { 0 };
        if linked {
            if let Some(first) = self.doc.prop_mut(of) {
                first.ware.family = family;
            }
        }
        Ok(p)
    }

    fn prop_copy(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.props_arg(a)?;
        let count = a.integer("count", 1, 200)?.unwrap_or(1) as usize;
        self.room_for_props(ids.len() * count)?;
        let mirror = a.flag("mirror")?.unwrap_or(false);
        let linked = a.choice("kin")? != Some("new");
        let c = limits::COORD;
        let shift = |name| a.number(name, -c, c);
        let (dx, dy, dz) = (shift("dx")?, shift("dy")?, shift("dz")?);
        // A mirrored copy goes to the other side of the room's middle unless told where.
        let beside = if mirror || dx.or(dy).or(dz).is_some() { 0.0 } else { 40.0 };
        let by = v3(dx.unwrap_or(beside), dy.unwrap_or(0.0), dz.unwrap_or(0.0));
        let mut made = Vec::new();
        for k in 1..=count {
            let mut groups: Vec<(Id, Id)> = Vec::new();
            for &of in &ids {
                let was = self.doc.prop(of).and_then(|p| p.ware.group);
                let mut p = self.another(of, linked)?;
                if let Some(g) = was.filter(|g| {
                    ids.iter()
                        .filter(|i| self.doc.prop(**i).is_some_and(|p| p.ware.group == Some(*g)))
                        .count()
                        > 1
                }) {
                    let new = groups.iter().find(|x| x.0 == g).map_or(p.id, |x| x.1);
                    groups.push((g, new));
                    p.ware.group = Some(new);
                }
                let step = by * k as f32;
                if let Some(at) = p.attach.as_mut() {
                    at.at += v2(step.x, step.y);
                    let piece = self.pattern(at.pattern)?;
                    if !cc_core::geom::point_in_polygon(at.at, &piece.outline()) {
                        return Err(refused("the copy would not be on the piece"));
                    }
                    p.ware.mirrored ^= mirror;
                } else {
                    if mirror {
                        reflect(&mut p);
                    }
                    p.origin += step;
                }
                let o = p.origin;
                if o.x.abs().max(o.y.abs()).max(o.z.abs()) > c {
                    return Err(refused("that is too far away"));
                }
                made.push(p.id);
                self.doc.props.push(p);
            }
        }
        Ok(all_json(&made))
    }

    fn prop_symmetric(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.props_arg(a)?;
        self.room_for_props(ids.len())?;
        let linked = a.choice("kin")? != Some("new");
        let mut made = Vec::new();
        for of in ids {
            let on = self.doc.prop(of).and_then(|p| p.attach);
            let on = on.ok_or_else(|| refused("only an object fastened to a piece has a symmetric place"))?;
            let (pattern, shift) = self.mirror_piece(on.pattern)?;
            let mut p = self.another(of, linked)?;
            p.attach = Some(Attach { pattern, at: v2(-on.at.x, on.at.y) + shift, lift: on.lift });
            p.ware.mirrored = !p.ware.mirrored;
            (p.yaw, p.roll) = (-p.yaw, -p.roll);
            made.push(p.id);
            self.doc.props.push(p);
        }
        Ok(all_json(&made))
    }

    fn prop_tie(&mut self, a: &Args<'_>) -> CommandResult {
        let p = self.the_prop(a)?;
        if p.attach.is_some() {
            return Err(refused("it is fastened flat on a piece already; unfasten it to hang it by threads"));
        }
        if p.ware.motion == Motion::Off {
            return Err(refused("an object that is off cannot be tied; make it active first"));
        }
        if p.ware.ties.len() >= MAX_TIES {
            return Err(refused("it already hangs by as many threads as it can"));
        }
        let c = limits::COORD;
        let n = |name| a.need_number(name, -c, c);
        let room = v3(n("x")?, n("y")?, n("z")?);
        let pattern = a.need_id("pattern")?;
        let on = v2(n("u")?, n("v")?);
        let piece = self.pattern(pattern)?;
        if !cc_core::geom::point_in_polygon(on, &piece.outline()) {
            return Err(CommandError::refused(format!("that point is not on {}", piece.name)));
        }
        let thread = a.number("thread", ranges::THREAD.0, ranges::THREAD.1)?.unwrap_or(1.0);
        // The nearest point of the object to where it was touched, in the model's own coordinates.
        let f = self.prop_frame(p);
        let near = p.mesh.positions.iter().min_by(|x, y| {
            let d = |q: &Vec3| f.apply(p.sized(*q)).distance(room);
            d(x).total_cmp(&d(y))
        });
        let at = *near.ok_or_else(|| refused("the object has no shape"))?;
        // Where the ray met it, when that is on it: a large flat face has no point of its own there.
        let local = room - f.origin;
        let local = v3(local.dot(f.x), local.dot(f.y), local.dot(f.z));
        let [sx, sy, sz] = p.ware.stretch.map(|s| s * p.scale);
        let exact = v3(local.x / if p.ware.mirrored { -sx } else { sx }, local.y / sy, local.z / sz);
        let (lo, hi) = Surface::new(p.mesh.positions.clone(), Vec::new()).bounds();
        let inside = |v: f32, lo: f32, hi: f32| v >= lo - 0.5 && v <= hi + 0.5;
        let on_it = inside(exact.x, lo.x, hi.x) && inside(exact.y, lo.y, hi.y) && inside(exact.z, lo.z, hi.z);
        let (prop, at) = (p.id, if on_it { exact } else { at });
        let id = self.doc.new_id();
        if let Some(p) = self.doc.prop_mut(prop) {
            p.ware.ties.push(Tie { id, at, pattern, on, thread });
            // What hangs moves.
            p.ware.motion = Motion::Free;
        }
        Ok(Json::obj().with("tie", id.into()))
    }

    fn prop_untie(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.the_prop(a)?.id;
        let tie = a.id("tie")?;
        let Some(p) = self.doc.prop_mut(id) else { return Err(CommandError::not_found("object", id)) };
        let before = p.ware.ties.len();
        p.ware.ties.retain(|t| tie.is_some_and(|k| k != t.id));
        if p.ware.ties.len() == before {
            return Err(refused("it hangs by no such thread"));
        }
        Ok(Json::obj())
    }

    /// Puts a new object before the mannequin's chest, where imported ones come in.
    fn put_prop(&mut self, name: &str, mesh: TriMesh, color: [f32; 3], scale: f32, ware: Ware) -> Id {
        let (lm, id) = (self.landmarks(), self.doc.new_id());
        self.doc.props.push(Prop {
            id,
            name: clean_name(name),
            mesh: Arc::new(mesh),
            color,
            origin: v3(0.0, lm.bust_y, lm.front + 90.0),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale,
            attach: None,
            ware,
        });
        id
    }

    /// The same article once more, when the garment has it already.
    fn prop_make(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for_props(1)?;
        let shape = a.choice("shape")?.ok_or_else(|| CommandError::bad("say which shape"))?;
        let width = a.number("width", 4.0, 200.0)?;
        let made = hardware::make(shape, width).ok_or_else(|| CommandError::bad("there is no such shape"))?;
        let name = match a.text("name")? {
            Some(name) => name.to_string(),
            None => self.language.name(made.name).to_string(),
        };
        let ware = Ware { weight: made.weight, shine: made.shine, motion: Motion::Free, ..Ware::default() };
        let id = self.put_prop(&name, made.mesh, made.color, 1.0, ware);
        Ok(Json::obj().with("prop", id.into()))
    }

    fn prop_save(&mut self, a: &Args<'_>) -> CommandResult {
        let p = self.the_prop(a)?;
        let text = ware::file_json(p).to_compact();
        Ok(Json::obj()
            .with("file", Json::str(format!("{}.looma-trim", p.name)))
            .with("text", Json::str(text)))
    }

    fn prop_open(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for_props(1)?;
        let json = Json::parse(a.text("text")?.unwrap_or(""))
            .map_err(|_| refused("this is not a file with a trim"))?;
        let f = ware::read_file(&json).map_err(CommandError::refused)?;
        let mesh = TriMesh { positions: f.positions, triangles: f.triangles };
        let ware = Ware { motion: Motion::Free, ..f.ware };
        let id = self.put_prop(&f.name, mesh, f.color, f.scale, ware);
        Ok(Json::obj().with("prop", id.into()))
    }

    /// Pieces as they hang become one rigid object, as thick as their fabrics, and leave the table.
    fn prop_from_pieces(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for_props(1)?;
        let ids = a.ids("patterns", MOST)?;
        for &id in &ids {
            self.pattern(id)?;
        }
        if ids.is_empty() {
            return Err(CommandError::bad("say which pieces"));
        }
        if ids.len() == self.doc.patterns.len() {
            return Err(refused("a garment needs a piece of cloth left"));
        }
        self.ensure_cloth()?;
        let Some(cloth) = self.cloth.as_ref() else { return Err(refused("there is no cloth")) };
        let (positions, normals) = (cloth.positions_mm(), cloth.normals());
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        let (mut grams, mut color) = (0.0, None);
        for piece in cloth.pieces.iter().filter(|p| ids.contains(&p.pattern)) {
            let fabric = self.doc.fabric(piece.fabric);
            let half = fabric.map_or(0.4, |f| f.thickness).max(0.6) * 0.5;
            color = color.or(fabric.map(|f| f.color));
            let range = piece.first_point as usize..(piece.first_point + piece.point_count) as usize;
            let first = points.len() as u32;
            let n = piece.point_count;
            for side in [half, -half] {
                points.extend(range.clone().map(|i| positions[i] + normals[i] * side));
            }
            let own = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
            let own: Vec<[u32; 3]> =
                cloth.triangles[own].iter().map(|t| t.map(|i| i - piece.first_point + first)).collect();
            let mut sides: Vec<(u32, u32)> = Vec::new();
            for t in &own {
                triangles.push(*t);
                triangles.push([t[0] + n, t[2] + n, t[1] + n]);
                sides.extend([(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]);
                let [p, q, r] = t.map(|i| points[i as usize]);
                grams += 0.5 * (q - p).cross(r - p).length() * 1e-6 * fabric.map_or(150.0, |f| f.weight);
            }
            // A wall where the mesh ends: the sides only one triangle has.
            sides.sort_unstable();
            for &(p, q) in sides.iter().filter(|s| sides.binary_search(&(s.1, s.0)).is_err()) {
                triangles.extend([[p, p + n, q + n], [p, q + n, q]]);
            }
        }
        let (lo, hi) = Surface::new(points.clone(), Vec::new()).bounds();
        let middle = (lo + hi) * 0.5;
        points.iter_mut().for_each(|p| *p -= middle);
        let name = self.doc.pattern(ids[0]).map_or(String::new(), |p| p.name.clone());
        let ware = Ware {
            weight: grams.clamp(ranges::WEIGHT.0, ranges::WEIGHT.1),
            motion: Motion::Free,
            ..Ware::default()
        };
        let mesh = TriMesh { positions: points, triangles };
        let id = self.put_prop(&name, mesh, color.unwrap_or([0.5; 3]), 1.0, ware);
        if let Some(p) = self.doc.prop_mut(id) {
            p.origin = middle;
        }
        for pattern in ids {
            self.remove_piece(pattern);
        }
        Ok(Json::obj().with("prop", id.into()))
    }
}

fn within(stretch: [f32; 3]) -> Result<[f32; 3], CommandError> {
    let (lo, hi) = ranges::STRETCH;
    if stretch.iter().all(|s| (lo..=hi).contains(s)) {
        Ok(stretch)
    } else {
        Err(refused("that is too large or too small for an object"))
    }
}

/// Across the middle of the room.
fn reflect(p: &mut Prop) {
    p.ware.mirrored = !p.ware.mirrored;
    p.origin.x = -p.origin.x;
    let f = own_frame(p);
    let over = |v: Vec3| v3(-v.x, v.y, v.z);
    // Its own left and right change places too, which is what the mirrored shape undoes.
    (p.yaw, p.pitch, p.roll) =
        Frame { origin: Vec3::ZERO, x: -over(f.x), y: over(f.y), z: over(f.z) }.euler_deg();
}

fn same_place(a: &Frame, b: &Frame) -> bool {
    a.origin.distance(b.origin) < 1e-2 && a.x.distance(b.x) < 1e-4 && a.y.distance(b.y) < 1e-4
}

#[cfg(test)]
mod tests;
