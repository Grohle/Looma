//! Sewing what lies together: the free edges of pieces arranged round the mannequin that face each
//! other across the air, and never across the body. The arrangement says which edges belong
//! together, as a person dressing a form would see it; seams already there are kept.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{EdgeRef, Id, Seam};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::Vec3;

/// Places looked at along each edge, ends included.
const STEPS: usize = 16;
/// The most two edges sewn together may differ in length: the longer by this share of the shorter.
const UNEVEN: f32 = 0.3;
/// How far apart two edges may lie on average, in millimetres: across the body and the ease round
/// it, as pieces are arranged.
const ACROSS: f32 = 340.0;
/// How much more the distance between two edges may change along them than it is on average.
const SPREAD: f32 = 1.4;
/// A piece whose middle is this far (millimetres) to one side, below the crotch, is on one leg.
const LEG_SIDE: f32 = 30.0;
/// Two edges of one piece lie closer for their length than this: a sleeve wrapped round an arm.
const WRAPPED: f32 = 0.75;
/// A thread between two edges that goes this much deeper into the body (millimetres) than where it
/// starts goes through it (an armhole to the other side of the same armhole); the threads of a pair
/// may do so at fewer than a place in eight.
const THROUGH: f32 = 32.0;

/// A free edge of an outline, where it is in the room.
struct Free {
    edge: EdgeRef,
    /// Which edge of its outline, and how many there are.
    slot: usize,
    of: usize,
    length: f32,
    places: Vec<Vec3>,
    /// Where the middle of its piece is.
    centre: Vec3,
}

impl Session {
    pub(super) fn edit_autosew(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "seam.auto" => self.seam_auto(a),
            _ => return None,
        })
    }

    fn seam_auto(&mut self, a: &Args<'_>) -> CommandResult {
        let only = a.ids("patterns", 2_000)?;
        for &id in &only {
            self.pattern(id)?;
        }
        let worn = self.doc.as_worn().into_owned();
        let mut free = Vec::new();
        for p in worn.patterns.iter().filter(|p| only.is_empty() || only.contains(&p.id)) {
            let n = p.points.len();
            let outline = p.outline();
            let centre = outline.iter().fold(Vec3::ZERO, |c, &q| c + p.placement.apply(q))
                / outline.len().max(1) as f32;
            for i in 0..n {
                let edge = EdgeRef { pattern: p.id, point: p.points[i].id };
                if self.doc.seam_on(edge, [0.0, 1.0]).is_some() {
                    continue;
                }
                let line = p.edge_polyline(i);
                let places = (0..=STEPS)
                    .map(|k| p.placement.apply(geom::point_at(&line, k as f32 / STEPS as f32)))
                    .collect();
                free.push(Free {
                    edge,
                    slot: i,
                    of: n,
                    length: geom::polyline_length(&line),
                    places,
                    centre,
                });
            }
        }
        let body = self.ensure_body();
        let (grid, crotch) = (&body.grid, body.landmarks.crotch_y);
        // Every two edges that could be sewn: how far apart they lie. Pieces are cut and arranged
        // right side out, so two edges that are sewn run opposite ways.
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for (i, x) in free.iter().enumerate() {
            for (j, y) in free.iter().enumerate().skip(i + 1) {
                let own = x.edge.pattern == y.edge.pattern;
                // Two edges of one outline that meet at a corner are never sewn to each other.
                let next = |a: usize, b: usize| (a + 1) % x.of == b;
                if own && (next(x.slot, y.slot) || next(y.slot, x.slot)) {
                    continue;
                }
                let (short, long) = (x.length.min(y.length), x.length.max(y.length));
                if short < 1.0 || long > short * (1.0 + UNEVEN) {
                    continue;
                }
                let other = |k: usize| y.places[STEPS - k];
                let apart =
                    (0..=STEPS).map(|k| x.places[k].distance(other(k))).sum::<f32>() / (STEPS + 1) as f32;
                if apart > ACROSS || (own && apart > WRAPPED * 0.5 * (x.length + y.length)) {
                    continue;
                }
                // Two pieces that hang below the crotch on either side are on two legs: joined only above it,
                // or about it (a crotch seam).
                let side = |c: Vec3| if c.x.abs() > LEG_SIDE && c.y < crotch { c.x.signum() } else { 0.0 };
                let legs = side(x.centre) * side(y.centre) < 0.0;
                // Into the body deeper than either end of the thread is through it.
                let wrong = (0..=STEPS)
                    .filter(|&k| {
                        let (p, q) = (x.places[k], other(k));
                        let middle = (p + q) * 0.5;
                        let ends = grid.distance(p).min(grid.distance(q)).min(0.0);
                        grid.distance(middle) < ends - THROUGH || (legs && middle.y < crotch - THROUGH)
                    })
                    .count();
                // Edges that lie together keep about the same distance along; two that open from one
                // end like a V (the two halves of a waist) are not a seam.
                let gaps = (0..=STEPS).map(|k| x.places[k].distance(other(k)));
                let spread = gaps.clone().fold(0.0f32, f32::max) - gaps.fold(f32::INFINITY, f32::min);
                if spread > (SPREAD * apart).max(ACROSS * 0.75) {
                    continue;
                }
                if wrong * 8 < STEPS {
                    pairs.push((apart, i, j));
                }
            }
        }
        pairs.sort_by(|p, q| p.0.total_cmp(&q.0));
        // Which corners the seams join, those there are and those made here. Two edges whose ends are
        // sewn already, each to the other's, go round an opening (a hem, a neckline): sewing them would
        // close it.
        let mut corners = Corners::default();
        for s in &self.doc.seams {
            corners.sew(&self.doc, s.a, s.span_a, s.b, s.span_b, s.flip);
        }
        let mut used = vec![false; free.len()];
        let mut made: Vec<Id> = Vec::new();
        for (_, i, j) in pairs {
            let (a, b) = (free[i].edge, free[j].edge);
            if used[i] || used[j] || corners.round_an_opening(&self.doc, a, b) {
                continue;
            }
            (used[i], used[j]) = (true, true);
            corners.sew(&self.doc, a, [0.0, 1.0], b, [0.0, 1.0], false);
            let id = self.doc.new_id();
            made.push(self.add_seam(Seam::whole(id, a, b, false))?);
        }
        if made.is_empty() {
            return Err(CommandError::refused(
                "no free edges lie together: arrange the pieces round the mannequin first",
            ));
        }
        Ok(Json::obj().with("seams", Json::Arr(made.into_iter().map(Json::from).collect())))
    }
}

/// The corners of the outlines that seams join, two by two: a corner is a pattern and its point.
#[derive(Default)]
struct Corners {
    joined: std::collections::BTreeSet<((Id, Id), (Id, Id))>,
}

impl Corners {
    /// The corners an edge starts and ends at.
    fn ends(doc: &cc_core::doc::Document, e: EdgeRef) -> Option<[(Id, Id); 2]> {
        let p = doc.pattern(e.pattern)?;
        let i = p.point_index(e.point)?;
        Some([(e.pattern, p.points[i].id), (e.pattern, p.points[(i + 1) % p.points.len()].id)])
    }

    /// A seam joins the ends of its stretches that are corners: start to end, or start to start.
    fn sew(
        &mut self,
        doc: &cc_core::doc::Document,
        a: EdgeRef,
        sa: [f32; 2],
        b: EdgeRef,
        sb: [f32; 2],
        flip: bool,
    ) {
        let (Some(ea), Some(eb)) = (Self::ends(doc, a), Self::ends(doc, b)) else { return };
        let at = |e: [(Id, Id); 2], s: [f32; 2], k: usize| match s[k] {
            t if t < 1e-3 => Some(e[0]),
            t if t > 1.0 - 1e-3 => Some(e[1]),
            _ => None,
        };
        for k in 0..2 {
            if let (Some(x), Some(y)) = (at(ea, sa, k), at(eb, sb, if flip { k } else { 1 - k })) {
                self.joined.insert((x.min(y), x.max(y)));
            }
        }
    }

    /// Whether each end of one edge is sewn straight to the other end of the other: then the two go
    /// round an opening, as a front and a back hem between two side seams do.
    fn round_an_opening(&self, doc: &cc_core::doc::Document, a: EdgeRef, b: EdgeRef) -> bool {
        let (Some(ea), Some(eb)) = (Self::ends(doc, a), Self::ends(doc, b)) else { return false };
        let joined = |x: (Id, Id), y: (Id, Id)| self.joined.contains(&(x.min(y), x.max(y)));
        joined(ea[0], eb[1]) && joined(ea[1], eb[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        assert_eq!(&cc_core::project::read(&s.project_text()).unwrap(), s.doc(), "after {id}");
        out
    }

    /// The pairs of edges a garment's seams join, whatever their order.
    fn joined(s: &Session) -> BTreeSet<((Id, Id), (Id, Id))> {
        let key = |e: EdgeRef| (e.pattern, e.point);
        s.doc().seams.iter().map(|x| (key(x.a).min(key(x.b)), key(x.a).max(key(x.b)))).collect()
    }

    #[test]
    fn the_blocks_are_sewn_again_as_they_were_drafted() {
        for body in ["female", "male"] {
            for block in ["t-shirt", "skirt", "dress", "trousers"] {
                let mut s = Session::new();
                s.body_cell = 20.0;
                run(&mut s, "project.new", &format!(r#"{{"body":"{body}"}}"#));
                run(&mut s, "block.add", &format!(r#"{{"block":"{block}"}}"#));
                let drafted = joined(&s);
                assert!(s
                    .doc()
                    .seams
                    .iter()
                    .all(|x| !x.flip && x.span_a == [0.0, 1.0] && x.span_b == [0.0, 1.0]));
                let ids: Vec<Id> = s.doc().seams.iter().map(|x| x.id).collect();
                for id in &ids {
                    run(&mut s, "seam.delete", &format!(r#"{{"seam":{id}}}"#));
                }
                let out = run(&mut s, "seam.auto", "{}");
                assert_eq!(
                    out.get("seams").and_then(Json::as_array).map(|a| a.len()),
                    Some(drafted.len()),
                    "{body} {block}"
                );
                assert_eq!(joined(&s), drafted, "{body} {block}");
                // Sewn already, nothing is left to sew: refused, and nothing changes.
                let before = s.doc().clone();
                assert!(s.execute("seam.auto", &Json::parse("{}").unwrap()).is_err());
                assert_eq!(*s.doc(), before);
            }
        }
    }

    #[test]
    fn seams_there_are_kept_and_only_the_pieces_named_are_sewn() {
        let mut s = Session::new();
        s.body_cell = 20.0;
        run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
        let drafted = joined(&s);
        let names: Vec<(Id, String)> = s.doc().patterns.iter().map(|p| (p.id, p.name.clone())).collect();
        let body: Vec<Id> = names.iter().filter(|n| !n.1.contains("leeve")).map(|n| n.0).collect();
        // Every seam goes but one; then only the front and the back are sewn.
        let kept = s
            .doc()
            .seams
            .iter()
            .find(|x| body.contains(&x.a.pattern) && body.contains(&x.b.pattern))
            .unwrap()
            .id;
        let ids: Vec<Id> = s.doc().seams.iter().map(|x| x.id).filter(|&id| id != kept).collect();
        for id in &ids {
            run(&mut s, "seam.delete", &format!(r#"{{"seam":{id}}}"#));
        }
        let list = body.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        run(&mut s, "seam.auto", &format!(r#"{{"patterns":[{list}]}}"#));
        assert!(s.doc().seams.iter().any(|x| x.id == kept));
        assert!(s.doc().seams.iter().all(|x| body.contains(&x.a.pattern) && body.contains(&x.b.pattern)));
        // Front and back are sewn at the sides and the shoulders: four seams.
        assert_eq!(s.doc().seams.len(), 4);
        run(&mut s, "seam.auto", "{}");
        assert_eq!(joined(&s), drafted);
        let before = s.doc().clone();
        assert!(s.execute("seam.auto", &Json::parse(r#"{"patterns":[99999]}"#).unwrap()).is_err());
        assert_eq!(*s.doc(), before);
    }
}
