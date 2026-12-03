//! How a fabric lies on each piece: where its design starts and which way its threads run.

use super::{ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, EdgeRef, Id, Seam};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};

/// What a grain is lined up with: the table's axes, or an angle to them.
pub const AXES: &[&str] = &["x", "y", "custom"];

impl Session {
    pub(super) fn edit_on_pieces(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "texture.move" => self.texture_move(a),
            "texture.turn" => self.texture_turn(a),
            "texture.reset-angle" => self.texture_reset(a),
            "texture.align-grain" => self.align_grain(a),
            "texture.match" => self.texture_match(a),
            "pattern.set-thickness" => self.set_thickness(a),
            _ => return None,
        })
    }

    fn free_grain(&self, id: Id) -> Result<(), CommandError> {
        if self.pattern(id)?.cutting.locked {
            return Err(refused("the piece is locked, and its grain with it"));
        }
        Ok(())
    }

    /// Slides the design over one piece: by some millimetres of the pattern, or to a place on the fabric.
    fn texture_move(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        self.free_grain(id)?;
        let c = limits::COORD;
        let by = v2(a.number("dx", -c, c)?.unwrap_or(0.0), a.number("dy", -c, c)?.unwrap_or(0.0));
        let p = self.pattern(id)?;
        let by = by.rotated(-p.cutting.grain.to_radians());
        let m = self.doc.fabric(p.fabric).map(|f| f.look.material).unwrap_or_default();
        let (x, y) = (a.number("x", -c, c)?, a.number("y", -c, c)?);
        let on = self.doc.artwork.piece_mut(id);
        let to = v2(x.unwrap_or(on.at.x), y.unwrap_or(on.at.y)) + by;
        // A whole repeat further is the same place: the number stays small.
        let repeat = m.repeat();
        let near = |v: f32, r: f32| if r > 0.0 && v.abs() > r { v % r } else { v };
        on.at = v2(near(to.x, repeat.x), near(to.y, repeat.y));
        Ok(Json::obj().with("x", on.at.x.into()).with("y", on.at.y.into()))
    }

    /// Turns the fabric on a piece: its threads and, with them, what is on it.
    fn texture_turn(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        self.free_grain(id)?;
        let by = a.number("by", -3600.0, 3600.0)?.unwrap_or(0.0);
        let to = a.number("angle", -3600.0, 3600.0)?;
        let grain = &mut self.pattern_mut(id)?.cutting.grain;
        *grain = signed(to.unwrap_or(*grain) + by);
        Ok(Json::obj().with("grain", (*grain).into()))
    }

    /// The fabric lies on the piece as if nobody had touched it.
    fn texture_reset(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        self.free_grain(id)?;
        self.pattern_mut(id)?.cutting.grain = 0.0;
        if a.flag("place")?.unwrap_or(false) {
            self.doc.artwork.piece_mut(id).at = Vec2::ZERO;
        }
        ok()
    }

    /// Turns the grain of pieces until it runs along an axis of the table.
    fn align_grain(&mut self, a: &Args<'_>) -> CommandResult {
        let pieces = a.ids("patterns", limits::MAX_PATTERNS)?;
        let angle = match a.choice("axis")? {
            Some("x") => 90.0,
            Some("custom") => a.number("angle", -3600.0, 3600.0)?.unwrap_or(0.0),
            _ => 0.0,
        };
        for id in pieces {
            self.free_grain(id)?;
            let p = self.pattern_mut(id)?;
            // The warp is as happy one way as the other: the smaller turn is taken.
            let to = signed(angle - p.rotation);
            let other = signed(to + 180.0);
            p.cutting.grain = if other.abs() < to.abs() { other } else { to };
        }
        ok()
    }

    /// Lays the fabric on one piece so that its design goes on, over a seam, from the piece on the other
    /// side, as when both are cut and sewn to match.
    fn texture_match(&mut self, a: &Args<'_>) -> CommandResult {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        self.free_grain(edge.pattern)?;
        self.doc.edge_polyline(edge).ok_or_else(|| CommandError::not_found("point", edge.point))?;
        let to = match (a.id("to_pattern")?, a.id("to_point")?) {
            (Some(pattern), Some(point)) => Some(EdgeRef { pattern, point }),
            _ => None,
        };
        let seam = match to {
            // Two edges that need not be sewn yet: they are laid on each other as a seam would.
            Some(to) => {
                self.doc.edge_polyline(to).ok_or_else(|| CommandError::not_found("point", to.point))?;
                Seam::whole(0, to, edge, false)
            }
            None => match self.doc.seam_of(edge).cloned() {
                Some(s) if s.a == edge => Seam { a: s.b, b: s.a, span_a: s.span_b, span_b: s.span_a, ..s },
                Some(s) => s,
                // Against itself: the two halves of a piece on the fold.
                None => return Err(refused("the edge is not sewn; say which one it has to match")),
            },
        };
        if seam.a.pattern == seam.b.pattern {
            return Err(refused("both edges are of the same piece: its design is one already"));
        }
        let way =
            self.beside(&seam, true).ok_or_else(|| refused("the two edges are too different in length"))?;
        let (near, far) = (self.pattern(seam.a.pattern)?.clone(), self.pattern(seam.b.pattern)?.clone());
        if near.fabric != far.fabric {
            return Err(refused("the two pieces are cut from different fabrics"));
        }
        // The far piece's coordinates lead to the near one's by a turn and a move; the fabric has to lie on
        // it turned and moved the same.
        let turn = way[3].atan2(way[0]).to_degrees();
        let grain = signed(near.cutting.grain - turn);
        let line = self.doc.edge_polyline(seam.b).unwrap_or_default();
        let middle = geom::point_at(&line, (seam.span_b[0] + seam.span_b[1]) * 0.5);
        let there = cc_core::material::apply(&way, middle);
        let own = self.doc.artwork.piece(near.id).at;
        // The place on the fabric that is at the middle of the seam, on either side.
        let on_fabric = there.rotated(-near.cutting.grain.to_radians()) - own;
        let m = self.doc.fabric(near.fabric).map(|f| f.look.material).unwrap_or_default();
        let repeat = m.repeat();
        self.pattern_mut(far.id)?.cutting.grain = grain;
        let at = middle.rotated(-grain.to_radians()) - on_fabric;
        let near = |v: f32, r: f32| if r > 0.0 { v - (v / r).round() * r } else { v };
        self.doc.artwork.piece_mut(far.id).at = v2(near(at.x, repeat.x), near(at.y, repeat.y));
        Ok(Json::obj().with("grain", grain.into()))
    }

    /// What a piece adds to the thickness of its fabric.
    fn set_thickness(&mut self, a: &Args<'_>) -> CommandResult {
        let pieces = a.ids("patterns", limits::MAX_PATTERNS)?;
        let (drawn, collision) = (a.number("drawn", 0.0, 50.0)?, a.number("collision", 0.0, 50.0)?);
        for id in pieces {
            self.pattern(id)?;
            let on = self.doc.artwork.piece_mut(id);
            on.drawn = drawn.unwrap_or(on.drawn);
            on.collision = collision.unwrap_or(on.collision);
        }
        ok()
    }
}

/// An angle from -180 to 180.
fn signed(angle: f32) -> f32 {
    let a = angle.rem_euclid(360.0);
    if a > 180.0 {
        a - 360.0
    } else {
        a
    }
}
