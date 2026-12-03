//! Folds drawn on open fabric. A piece cut on the fold lies whole, opened out, with its middle on one of
//! them: folded there, the scissors go round a half. So what is taken of the fabric is always what is
//! seen, whichever way the fold runs and whatever the fabric is cut like.

use super::{ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{Id, Pattern};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::production::{Bolt, FoldLine, OnFold, Placed, MAX_FOLDS};

/// How far (millimetres) the middle of a piece may be from a fold and still lie on it.
const ON: f32 = 0.5;

/// The angle between two ways, in degrees, within half a turn each way.
fn between(a: f32, b: f32) -> f32 {
    (a - b + 180.0).rem_euclid(360.0) - 180.0
}

fn degrees(d: Vec2) -> f32 {
    d.y.atan2(d.x).to_degrees()
}

impl Session {
    /// The folds drawn on a bolt. Fabric laid doubled has its own.
    pub(super) fn folds(&self, fabric: Id, bolt: Id) -> Vec<FoldLine> {
        let p = &self.doc.production;
        let here = |f: &&FoldLine| f.fabric == fabric && f.bolt == bolt && !p.roll(fabric).doubled();
        p.folds.iter().filter(here).copied().collect()
    }

    /// Whether the piece is cut on a fold that is drawn: there is one on some bolt pieces are laid on.
    pub(super) fn lies_on_line(&self, pattern: Id) -> bool {
        let p = &self.doc.production;
        let Some(fabric) = self.doc.pattern(pattern).map(|q| q.fabric) else { return false };
        p.piece(pattern).on_fold != OnFold::No
            && p.folds.iter().any(|f| f.fabric == fabric)
            && self.bolts(fabric).iter().any(|b| !self.folds(fabric, b.id).is_empty())
    }

    /// The line a piece is folded by, as it is cut from open fabric: one place of it and another.
    fn middle(&self, piece: &Pattern) -> (Vec2, Vec2) {
        if self.doc.production.piece(piece.id).on_fold == OnFold::Edge && piece.points.len() > 2 {
            // Unfolded, the fold goes from its first point to the one half way round.
            return (piece.points[piece.points.len() / 2].p, piece.points[0].p);
        }
        let grain = piece.cutting.grain.to_radians();
        let line: Vec<Vec2> = piece.outline().iter().map(|q| q.rotated(-grain)).collect();
        let (lo, hi) = geom::bounds(&line);
        let x = (lo.x + hi.x) * 0.5;
        (v2(x, lo.y).rotated(grain), v2(x, hi.y).rotated(grain))
    }

    /// The same on the fabric, where the piece lies.
    pub(super) fn middle_of(&self, piece: &Pattern, x: &Placed) -> (Vec2, Vec2) {
        let onto = self.onto_fabric(piece, x);
        let (a, b) = self.middle(piece);
        (onto(a), onto(b))
    }

    pub(super) fn is_on(&self, piece: &Pattern, x: &Placed, fold: &FoldLine) -> bool {
        let (a, b) = self.middle_of(piece, x);
        fold.off(a).abs() < ON && fold.off(b).abs() < ON
    }

    /// The two ways a piece lies with its middle along a fold, in degrees.
    fn along(&self, piece: &Pattern, x: &Placed, fold: &FoldLine) -> [f32; 2] {
        let (a, b) = self.middle_of(piece, x);
        let turn = (x.turn + between(degrees(fold.along()), degrees(b - a))).rem_euclid(360.0);
        // As whole as the fold is straight.
        let near = turn.round();
        let turn = if (turn - near).abs() < 0.01 { near.rem_euclid(360.0) } else { turn };
        [turn, (turn + 180.0).rem_euclid(360.0)]
    }

    /// Every way the piece may lie on a fold of a bolt, its grain where it has to be, and what moves it
    /// onto that fold.
    pub(super) fn ways_on_lines(
        &self,
        piece: &Pattern,
        x: &Placed,
        bolt: Id,
    ) -> Vec<(f32, (Vec2, Vec2), FoldLine)> {
        let lean = self.doc.production.piece(x.pattern).lean.unwrap_or(self.doc.production.marker.lean);
        let turns = self.turns(x.pattern, x.fabric);
        // However it lies now, its ways come in the same order.
        let x = &Placed { turn: 0.0, at: Vec2::ZERO, ..*x };
        let mut out = Vec::new();
        for fold in self.folds(x.fabric, bolt) {
            for turn in self.along(piece, x, &fold) {
                if turns.iter().any(|t| between(turn, *t).abs() <= lean + 0.1) {
                    let there = Placed { turn, ..*x };
                    let (a, _) = self.middle_of(piece, &there);
                    let d = fold.along();
                    let onto = v2(-d.y, d.x) * -fold.off(a);
                    out.push((turn, (onto, d), fold));
                }
            }
        }
        out
    }

    /// Puts the middle of a piece on the nearest fold of its bolt, as near as it was to how it lay, and
    /// along the fold within the fabric and on its design.
    pub(super) fn onto_line(&self, piece: &Pattern, x: &mut Placed, room: f32) -> bool {
        let centre = |s: &Session, x: &Placed| {
            let (lo, hi) = geom::bounds(&s.taken(piece, x));
            (lo + hi) * 0.5
        };
        let was = centre(self, x);
        let folds = self.folds(x.fabric, x.bolt);
        let Some(fold) = folds.iter().min_by(|a, b| a.off(was).abs().total_cmp(&b.off(was).abs())) else {
            return false;
        };
        let [one, other] = self.along(piece, x, fold);
        x.turn = if between(one, x.turn).abs() <= between(other, x.turn).abs() { one } else { other };
        x.at += was - centre(self, x);
        let d = fold.along();
        let (a, _) = self.middle_of(piece, x);
        x.at += v2(-d.y, d.x) * -fold.off(a);
        // Along it, as far as the fabric goes.
        let bolt = self.bolt(x.fabric, x.bolt);
        let (left, right) = self.usable(&bolt);
        let (lo, hi) = geom::bounds(&self.taken(piece, x));
        let (repeat, mark) = self.design(piece, x);
        let (mut least, mut most) = (f32::NEG_INFINITY, f32::INFINITY);
        for (d, down, up) in
            [(d.x, left + room - lo.x, right - room - hi.x), (d.y, room - lo.y, f32::INFINITY)]
        {
            if d.abs() > 1e-3 {
                let (p, q) = (down / d, up / d);
                (least, most) = (least.max(p.min(q)), most.min(p.max(q)));
            }
        }
        let mut by = 0.0f32.min(most).max(least);
        for (at, d, repeat) in [(mark.y, d.y, repeat.y), (mark.x, d.x, repeat.x)] {
            if repeat > 0.0 && d.abs() > 0.1 {
                let step = (repeat / d).abs();
                let first = (-at / d).rem_euclid(step);
                by = ((by - first) / step).round() * step + first;
                by += if by < least - 0.01 { step } else { 0.0 };
                break;
            }
        }
        x.at += d * by;
        true
    }

    /// From where to where a fold goes on a bolt of which so much is taken. On a remnant with a shape of
    /// its own, within its box.
    pub(super) fn across_fabric(&self, fold: &FoldLine, bolt: &Bolt, length: f32) -> Vec<Vec2> {
        let top = if bolt.shape.is_empty() { length } else { bolt.length };
        let d = fold.along();
        let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
        for (at, d, most) in [(fold.from.x, d.x, bolt.width), (fold.from.y, d.y, top)] {
            if d.abs() > 1e-4 {
                let (a, b) = (-at / d, (most - at) / d);
                (lo, hi) = (lo.max(a.min(b)), hi.min(a.max(b)));
            } else if at < 0.0 || at > most {
                return Vec::new();
            }
        }
        if hi > lo {
            vec![fold.from + d * lo, fold.from + d * hi]
        } else {
            Vec::new()
        }
    }

    /// Takes off what is cut on the fold and lies on none of those there are on its bolt.
    fn off_lines(&mut self, fabric: Id) {
        let stays = |x: &Placed| {
            let folds = self.folds(x.fabric, x.bolt);
            x.fabric != fabric
                || folds.is_empty()
                || !self.lies_on_line(x.pattern)
                || self
                    .cut_shape(x.pattern, x.size)
                    .is_some_and(|q| folds.iter().any(|f| self.is_on(&q, x, f)))
        };
        let placed = self.doc.production.marker.placed.iter().filter(|x| stays(x)).copied().collect();
        self.doc.production.marker.placed = placed;
    }

    pub(super) fn edit_lines(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "fold.add" => self.fold_add(a),
            "fold.move" => self.fold_move(a),
            "fold.delete" => self.fold_delete(a),
            _ => return None,
        })
    }

    fn fold_ends(&self, a: &Args<'_>, bolt: &Bolt) -> Result<(Vec2, Vec2), CommandError> {
        let n = |name: &str| a.need_number(name, -2.0e5, 2.0e5);
        let (from, to) = (v2(n("from_x")?, n("from_y")?), v2(n("to_x")?, n("to_y")?));
        if from.distance(to) < 1.0 {
            return Err(CommandError::bad("the fold needs two places apart"));
        }
        let (left, right) = self.usable(bolt);
        let top = if bolt.length > 0.0 { bolt.length } else { 2.0e5 };
        let fold = FoldLine { id: 0, fabric: bolt.fabric, bolt: bolt.id, from, to };
        // With fabric at both sides of it.
        let corners = [v2(left, 0.0), v2(right, 0.0), v2(right, top), v2(left, top)].map(|q| fold.off(q));
        if corners.iter().all(|d| *d > -1.0) || corners.iter().all(|d| *d < 1.0) {
            return Err(refused("the fold has to cross the fabric"));
        }
        Ok((from, to))
    }

    fn fold_add(&mut self, a: &Args<'_>) -> CommandResult {
        let fabric = a.need_id("fabric")?;
        self.doc.fabric(fabric).ok_or_else(|| CommandError::not_found("fabric", fabric))?;
        let bolt = self.own_bolt(fabric, a.id("bolt")?.unwrap_or(0))?;
        if self.doc.production.roll(fabric).doubled() {
            return Err(refused("that fabric is laid doubled: lay it open to draw where it is folded"));
        }
        if self.doc.production.folds.len() >= MAX_FOLDS {
            return Err(refused("the garment already keeps as many folds as it can hold"));
        }
        let (from, to) = self.fold_ends(a, &self.bolt(fabric, bolt))?;
        let id = self.doc.new_id();
        self.doc.production.folds.push(FoldLine { id, fabric, bolt, from, to });
        self.off_lines(fabric);
        Ok(Json::obj().with("fold", id.into()))
    }

    fn fold_arg(&self, id: Id) -> Result<FoldLine, CommandError> {
        let found = self.doc.production.folds.iter().find(|f| f.id == id).copied();
        found.ok_or_else(|| CommandError::not_found("fold", id))
    }

    /// Moves a fold, and what lies on it with it, as long as it runs the same way.
    fn fold_move(&mut self, a: &Args<'_>) -> CommandResult {
        let old = self.fold_arg(a.need_id("fold")?)?;
        let (from, to) = self.fold_ends(a, &self.bolt(old.fabric, old.bolt))?;
        let new = FoldLine { from, to, ..old };
        let mut placed = self.doc.production.marker.placed.clone();
        let d = old.along();
        if d.cross(new.along()).abs() < 1e-4 {
            let by = v2(-d.y, d.x) * old.off(new.from);
            for x in placed.iter_mut().filter(|x| (x.fabric, x.bolt) == (old.fabric, old.bolt)) {
                let Some(piece) = self.cut_shape(x.pattern, x.size) else { continue };
                if self.lies_on_line(x.pattern) && self.is_on(&piece, x, &old) {
                    x.at += by;
                }
            }
        }
        self.doc.production.marker.placed = placed;
        self.doc.production.folds.iter_mut().filter(|f| f.id == old.id).for_each(|f| *f = new);
        self.off_lines(old.fabric);
        ok()
    }

    fn fold_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let old = self.fold_arg(a.need_id("fold")?)?;
        self.doc.production.folds.retain(|f| f.id != old.id);
        self.off_lines(old.fabric);
        ok()
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, Bench};
    use super::*;

    fn boxes(b: &Bench, pattern: Id) -> Vec<(Vec2, Vec2)> {
        let of = |x: &Placed| geom::bounds(&b.0.taken(&b.0.cut_shape(x.pattern, x.size).unwrap(), x));
        b.doc().production.marker.placed.iter().filter(|x| x.pattern == pattern).map(of).collect()
    }

    fn fold(b: &mut Bench, fabric: Id, ends: [f32; 4]) -> Id {
        let [x, y, u, v] = ends;
        let args = format!(r#"{{"fabric":{fabric},"from_x":{x},"from_y":{y},"to_x":{u},"to_y":{v}}}"#);
        id(&b.run("fold.add", &args), "fold")
    }

    #[test]
    fn pieces_on_the_fold_lie_on_the_line_drawn_and_go_with_it() {
        let mut b = Bench::new();
        let (p, _) = b.piece(400.0, 600.0);
        let (q, _) = b.piece(300.0, 300.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"count":2}}"#));
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"on_fold":"middle"}}"#));
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1400}}"#));
        let line = fold(&mut b, fabric, [500.0, 900.0, 500.0, 100.0]);
        b.run("marker.nest", "{}");
        assert_eq!(boxes(&b, q).len(), 1);
        let on = boxes(&b, p);
        assert_eq!(on.len(), 2);
        assert!(on.iter().all(|(lo, hi)| (lo.x - 300.0).abs() < 0.1 && (hi.x - 700.0).abs() < 0.1), "{on:?}");
        // One after another, and close.
        assert!(on.iter().all(|(_, hi)| hi.y < 1201.0), "{on:?}");
        b.run("marker.nest", r#"{"mode":"improve"}"#);
        assert_eq!(boxes(&b, p).len(), 2);
        let move_to = |x: f32| format!(r#"{{"fold":{line},"from_x":{x},"from_y":0,"to_x":{x},"to_y":500}}"#);
        b.run("fold.move", &move_to(600.0));
        assert!(boxes(&b, p).iter().all(|(lo, _)| (lo.x - 400.0).abs() < 0.1));
        // By hand it slides along the fold, and goes over to another that is nearer.
        let first = b.doc().production.marker.placed.iter().find(|x| x.pattern == p).unwrap().id;
        b.run("marker.place", &format!(r#"{{"piece":{first},"dx":100,"dy":2000}}"#));
        assert!(boxes(&b, p).iter().all(|(lo, _)| (lo.x - 400.0).abs() < 0.1));
        let second = fold(&mut b, fabric, [1100.0, 0.0, 1100.0, 10.0]);
        b.run("marker.place", &format!(r#"{{"piece":{first},"dx":400}}"#));
        assert!(boxes(&b, p).iter().any(|(lo, _)| (lo.x - 900.0).abs() < 0.1));
        // Without its fold it is to be laid again; without any, whole and anywhere.
        b.run("fold.delete", &format!(r#"{{"fold":{second}}}"#));
        assert_eq!(boxes(&b, p).len(), 1);
        b.run("fold.delete", &format!(r#"{{"fold":{line}}}"#));
        b.run("marker.nest", "{}");
        assert_eq!(boxes(&b, p).len(), 2);
        b.fails("fold.add", &format!(r#"{{"fabric":{fabric},"from_x":-5,"from_y":0,"to_x":-5,"to_y":9}}"#));
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"fold":"one"}}"#));
        b.fails("fold.add", &format!(r#"{{"fabric":{fabric},"from_x":50,"from_y":0,"to_x":50,"to_y":9}}"#));
    }

    #[test]
    fn the_grain_says_which_folds_do() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(200.0, 400.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1400,"length":2000}}"#));
        // A half, its right edge on the fold.
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"on_fold":"edge","fold_edge":{}}}"#, pt[1]));
        fold(&mut b, fabric, [0.0, 1000.0, 900.0, 1000.0]);
        let left = |b: &mut Bench| num(&b.run("marker.nest", "{}"), "leftOut");
        // Across the fabric its grain would lie across.
        assert_eq!(left(&mut b), 1.0);
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"lay":"4-way"}}"#));
        assert_eq!(left(&mut b), 0.0);
        let at = boxes(&b, p)[0];
        assert!((at.0.y - 800.0).abs() < 0.2 && (at.1.y - 1200.0).abs() < 0.2, "{at:?}");
        assert!((at.1.x - at.0.x - 400.0).abs() < 0.2);
        // On the bias, a fold that leans is the one.
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"lay":"bias"}}"#));
        assert_eq!(left(&mut b), 1.0);
        let slanted = fold(&mut b, fabric, [0.0, 0.0, 1000.0, 1000.0]);
        assert_eq!(left(&mut b), 0.0);
        let x = b.doc().production.marker.placed[0];
        let line = *b.doc().production.folds.iter().find(|f| f.id == slanted).unwrap();
        assert!(b.0.is_on(&b.0.cut_shape(p, x.size).unwrap(), &x, &line));
        let (lo, hi) = boxes(&b, p)[0];
        assert!(lo.x > -0.1 && lo.y > -0.1 && hi.x < 1400.1 && hi.y < 2000.1);
    }

    #[test]
    fn the_design_is_matched_along_a_fold() {
        let mut b = Bench::new();
        let (p, _) = b.piece(400.0, 310.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1400,"repeat_along":80}}"#));
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"count":3}}"#));
        b.run(
            "pattern.set-info",
            &format!(r#"{{"patterns":[{p}],"on_fold":"middle","motif":"along","lay":"1-way"}}"#),
        );
        fold(&mut b, fabric, [700.0, 0.0, 700.0, 10.0]);
        b.run("marker.nest", "{}");
        let on = boxes(&b, p);
        assert_eq!(on.len(), 3);
        for (lo, _) in on {
            let off = lo.y.rem_euclid(80.0);
            assert!(off.min(80.0 - off) < 0.1, "{}", lo.y);
        }
    }
}
