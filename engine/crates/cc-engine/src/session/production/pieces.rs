//! What the table of pieces says of each, the versions kept of them, and the fabrics' rolls.

use super::{ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, Id};
use cc_core::json::Json;
use cc_core::production::{
    name_or, Bolt, Fold, GrainWays, Lay, MirrorCut, Motif, OnFold, Version, MAX_BOLTS, MAX_SHAPE,
    MAX_VERSIONS,
};

pub const MIRROR_CUTS: &[&str] = MirrorCut::KEYS;

fn line(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

impl Session {
    pub(super) fn edit_pieces(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pattern.set-info" => self.set_info(a),
            "pattern.keep-version" => self.keep_version(a),
            "pattern.restore-version" => self.restore_version(a),
            "pattern.delete-version" => self.delete_version(a),
            "fabric.set-roll" => self.set_roll(a),
            "bolt.add" => self.bolt_add(a),
            "bolt.update" => self.bolt_update(a),
            "bolt.delete" => self.bolt_delete(a),
            _ => return None,
        })
    }

    fn set_info(&mut self, a: &Args<'_>) -> CommandResult {
        let patterns = a.ids("patterns", limits::MAX_PATTERNS)?;
        let (number, description) = (a.text("number")?, a.text("description")?);
        let mirror = a.choice("mirror")?.and_then(MirrorCut::from_key);
        let lay = a.choice("lay")?.and_then(Lay::from_key);
        let lay_turn = a.number("lay_turn", -360.0, 360.0)?;
        let lean = a.number("lean", -1.0, 45.0)?;
        let motif = a.choice("motif")?.and_then(Motif::from_key);
        let on_fold = a.choice("on_fold")?.and_then(OnFold::from_key);
        let edge = a.id("fold_edge")?;
        for id in patterns {
            self.pattern(id)?;
            let p = &mut self.doc.production;
            let mut info = p.piece(id);
            info.number = number.map_or(info.number, |n| line(n, 60));
            info.description = description.map_or(info.description, |d| line(d, 2000));
            info.mirror = mirror.unwrap_or(info.mirror);
            info.lay = lay.unwrap_or(info.lay);
            info.lay_turn = lay_turn.unwrap_or(info.lay_turn);
            if let Some(v) = lean {
                info.lean = (v >= 0.0).then_some(v);
            }
            info.motif = motif.unwrap_or(info.motif);
            if let Some(on) = on_fold {
                self.can_fold(id, on, edge)?;
                (info.on_fold, info.fold_edge) = (on, if on == OnFold::Edge { edge.unwrap_or(0) } else { 0 });
                // What lay on the fabric was another shape.
                self.doc.production.marker.placed.retain(|x| x.pattern != id);
            }
            let p = &mut self.doc.production;
            p.pieces.retain(|x| x.pattern != id);
            p.pieces.push(info);
        }
        ok()
    }

    /// Refuses a fold where the piece has none.
    fn can_fold(&self, id: Id, on: OnFold, edge: Option<Id>) -> Result<(), CommandError> {
        let piece = self.pattern(id)?;
        match on {
            OnFold::No => Ok(()),
            OnFold::Middle if self.is_symmetric(piece) => Ok(()),
            OnFold::Middle => {
                Err(refused(format!("{} is not alike on both sides of its middle", piece.name)))
            }
            OnFold::Edge => {
                let edge = edge.ok_or_else(|| CommandError::bad("say which edge lies on the fold"))?;
                let i = piece.point_index(edge).ok_or_else(|| CommandError::not_found("point", edge))?;
                if !piece.points[i].curve.is_empty() {
                    return Err(refused("only a straight edge lies on the fold"));
                }
                let d = (piece.points[(i + 1) % piece.points.len()].p - piece.points[i].p).normalized();
                // All of the piece has to be on one side of it.
                let out = |q: &cc_core::math::Vec2| d.cross(*q - piece.points[i].p) < -0.5;
                if piece.outline().iter().any(out) {
                    return Err(refused("part of the piece would lie beyond the fold"));
                }
                Ok(())
            }
        }
    }

    // ---- bolts -------------------------------------------------------------------------------

    fn bolt_add(&mut self, a: &Args<'_>) -> CommandResult {
        let fabric = a.need_id("fabric")?;
        self.doc.fabric(fabric).ok_or_else(|| CommandError::not_found("fabric", fabric))?;
        if self.doc.production.bolts.len() >= MAX_BOLTS {
            return Err(refused("the garment already keeps as many bolts as it can hold"));
        }
        let shape = a.points("shape", MAX_SHAPE)?.unwrap_or_default();
        let (mut width, mut length) =
            (a.number("width", 20.0, 10_000.0)?, a.number("length", 0.0, 200_000.0)?.unwrap_or(0.0));
        if !shape.is_empty() {
            let (lo, hi) = cc_core::geom::bounds(&shape);
            if shape.len() < 3 || lo.x < -0.1 || lo.y < -0.1 || cc_core::geom::signed_area(&shape) < 100.0 {
                return Err(CommandError::bad(
                    "its outline has to run counter-clockwise from its own corner",
                ));
            }
            (width, length) = (Some(hi.x), hi.y);
        }
        let number = self.doc.production.bolts.iter().filter(|b| b.fabric == fabric).count() + 2;
        let id = self.doc.new_id();
        let name = name_or(a.text("name")?, &format!("{} {number}", self.language.name("Roll")));
        let width = width.unwrap_or(self.doc.production.roll(fabric).width);
        self.doc.production.bolts.push(Bolt { id, fabric, name, width, length, shape, used: true });
        Ok(Json::obj().with("bolt", id.into()))
    }

    fn bolt_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("bolt")?;
        let (width, length) = (a.number("width", 20.0, 10_000.0)?, a.number("length", 0.0, 200_000.0)?);
        let (name, used) = (a.text("name")?, a.flag("used")?);
        let b = self
            .doc
            .production
            .bolts
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or_else(|| CommandError::not_found("bolt", id))?;
        if !b.shape.is_empty() && (width.is_some() || length.is_some()) {
            return Err(refused("what is left of a fabric has the size it has"));
        }
        b.width = width.unwrap_or(b.width);
        b.length = length.unwrap_or(b.length);
        b.used = used.unwrap_or(b.used);
        b.name = name.map_or(b.name.clone(), |n| name_or(Some(n), &b.name));
        ok()
    }

    fn bolt_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("bolt")?;
        let before = self.doc.production.bolts.len();
        self.doc.production.bolts.retain(|b| b.id != id);
        if self.doc.production.bolts.len() == before {
            return Err(CommandError::not_found("bolt", id));
        }
        ok()
    }

    /// Keeps a piece as it is now.
    fn keep_version(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = self.pattern(a.need_id("pattern")?)?.clone();
        if self.doc.production.versions.len() >= MAX_VERSIONS {
            return Err(refused("the garment already keeps as many versions as it can hold"));
        }
        let number = self.doc.production.versions.iter().filter(|v| v.pattern.id == pattern.id).count() + 1;
        let id = self.doc.new_id();
        let name = name_or(a.text("name")?, &format!("{} {number}", self.language.name("Version")));
        self.doc.production.versions.push(Version { id, name, pattern });
        Ok(Json::obj().with("version", id.into()))
    }

    /// Gives a piece the outline and the marks of a version. Where it lies, its fabric and how it is
    /// arranged stay; so do the seams on edges it still has.
    fn restore_version(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("version")?;
        let kept = self.doc.production.versions.iter().find(|v| v.id == id).cloned();
        let old = kept.ok_or_else(|| CommandError::not_found("version", id))?.pattern;
        let p = self.pattern_mut(old.id)?;
        *p = cc_core::doc::Pattern {
            name: p.name.clone(),
            position: p.position,
            rotation: p.rotation,
            fabric: p.fabric,
            placement: p.placement,
            particle_distance: p.particle_distance,
            layer: p.layer,
            frozen: p.frozen,
            ..old
        };
        let seams = self.doc.drop_dangling_seams();
        Ok(Json::obj().with("seamsRemoved", seams.into()))
    }

    fn delete_version(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("version")?;
        let before = self.doc.production.versions.len();
        self.doc.production.versions.retain(|v| v.id != id);
        if self.doc.production.versions.len() == before {
            return Err(CommandError::not_found("version", id));
        }
        ok()
    }

    /// How a fabric comes off the roll, and what it loses when it is washed and pressed.
    fn set_roll(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("fabric")?;
        self.doc.fabric(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
        let mut roll = self.doc.production.roll(id);
        roll.width = a.number("width", 50.0, 10_000.0)?.unwrap_or(roll.width);
        roll.shrink_weft = a.number("shrink_weft", -50.0, 50.0)?.unwrap_or(roll.shrink_weft);
        roll.shrink_warp = a.number("shrink_warp", -50.0, 50.0)?.unwrap_or(roll.shrink_warp);
        if let Some(ways) = a.choice("ways")? {
            roll.ways = GrainWays::from_key(ways);
        }
        roll.selvedge = a.number("selvedge", 0.0, 500.0)?.unwrap_or(roll.selvedge);
        roll.length = a.number("length", 0.0, 200_000.0)?.unwrap_or(roll.length);
        roll.layers = a.integer("layers", 1, 1000)?.map_or(roll.layers, |n| n as u32);
        let fold = a.choice("fold")?.and_then(Fold::from_key).unwrap_or(roll.fold);
        if fold != roll.fold {
            roll.fold = fold;
            self.doc.production.marker.placed.retain(|x| x.fabric != id);
            self.doc.production.remnants.retain(|x| x.fabric != id);
        }
        roll.idle = a.flag("idle")?.unwrap_or(roll.idle);
        roll.repeat.x = a.number("repeat_across", 0.0, 5_000.0)?.unwrap_or(roll.repeat.x);
        roll.repeat.y = a.number("repeat_along", 0.0, 5_000.0)?.unwrap_or(roll.repeat.y);
        if roll.width - 2.0 * roll.selvedge < 20.0 {
            return Err(refused("the selvedges leave nothing of the width"));
        }
        roll.description = a.text("description")?.map_or(roll.description, |d| line(d, 2000));
        let p = &mut self.doc.production;
        p.rolls.retain(|r| r.fabric != id);
        p.rolls.push(roll);
        ok()
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, Bench};
    use cc_core::production::MirrorCut;

    #[test]
    fn a_piece_goes_back_to_a_version_and_seams_hold_where_they_can() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(300.0, 400.0);
        let (q, qt) = b.piece(300.0, 400.0);
        let seam =
            |a: u32, c: u32| format!(r#"{{"pattern_a":{p},"point_a":{a},"pattern_b":{q},"point_b":{c}}}"#);
        b.run("seam.add", &seam(pt[1], qt[3]));
        b.run("notch.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, pt[0]));
        let kept = b.pattern(p).clone();
        let first = id(&b.run("pattern.keep-version", &format!(r#"{{"pattern":{p}}}"#)), "version");
        assert_eq!(b.doc().production.versions[0].name, "Version 1");
        // It moves, is recut and loses a corner, with the notch on its edge.
        b.run("pattern.move", &format!(r#"{{"pattern":{p},"dx":50}}"#));
        b.run("point.move", &format!(r#"{{"pattern":{p},"point":{},"dx":80}}"#, pt[2]));
        b.run("point.delete", &format!(r#"{{"pattern":{p},"point":{}}}"#, pt[0]));
        assert!(b.pattern(p).cutting.notches.is_empty());
        let new = id(&b.run("point.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, pt[2])), "point");
        b.run("seam.add", &seam(new, qt[0]));
        let second =
            id(&b.run("pattern.keep-version", &format!(r#"{{"pattern":{p},"name":"Wide"}}"#)), "version");
        let moved = b.pattern(p).position;
        b.run("pattern.restore-version", &format!(r#"{{"version":{first}}}"#));
        assert_eq!((&b.pattern(p).points, &b.pattern(p).cutting), (&kept.points, &kept.cutting));
        assert_eq!((b.pattern(p).position, b.doc().seams.len()), (moved, 1));
        b.run("pattern.restore-version", &format!(r#"{{"version":{second}}}"#));
        assert!(b.pattern(p).point_index(new).is_some() && b.pattern(p).point_index(pt[0]).is_none());
        b.run("pattern.delete-version", &format!(r#"{{"version":{first}}}"#));
        b.fails("pattern.restore-version", &format!(r#"{{"version":{first}}}"#));
        // An id that only a version still has is never given to something new.
        let text = b.0.project_text().replace("\"nextId\"", "\"older\"");
        let again = cc_core::project::read(&text).unwrap();
        assert!(again.next_id > b.doc().production.versions[0].id);
        b.run("pattern.delete", &format!(r#"{{"pattern":{p}}}"#));
        assert!(b.doc().production.versions.is_empty());
    }

    #[test]
    fn pieces_and_fabrics_say_more_of_themselves() {
        let mut b = Bench::new();
        let (p, _) = b.piece(300.0, 400.0);
        let (q, _) = b.piece(100.0, 100.0);
        b.run(
            "pattern.set-info",
            &format!(r#"{{"patterns":[{p},{q}],"mirror":"horizontal","description":"Two\nlines"}}"#),
        );
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{q}],"number":"A-7"}}"#));
        let info = b.doc().production.piece(q);
        assert_eq!(
            (info.number.as_str(), info.mirror, info.description.as_str()),
            ("A-7", MirrorCut::Horizontal, "Twolines")
        );
        b.fails("pattern.set-info", &format!(r#"{{"patterns":[{p},9999],"number":"x"}}"#));
        let fabric = b.doc().fabrics[0].id;
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1500,"shrink_warp":3}}"#));
        assert_eq!(
            (b.doc().production.roll(fabric).width, b.doc().production.roll(fabric).shrink_warp),
            (1500.0, 3.0)
        );
        b.fails("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":5}}"#));
    }
}
