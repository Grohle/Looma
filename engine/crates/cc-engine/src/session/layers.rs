//! Seams of more than two layers: the folds of pleats sewn, fold by fold, to a plain edge, and pieces
//! doubled by a linked copy that lies over or under them, sewn to them all round. Both sew stretches
//! that are sewn already, which `Session::add_seam` allows and the mesh is cut for (`cc_sim::mesh`).

use super::inner::meetings;
use super::seeing::cloth_spot;
use super::sewing::SHORTEST;
use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, EdgeRef, Id, Seam, Twin};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::Vec3;
use cc_sim::cloth::Cloth;

/// Millimetres within which two folds, or a fold and a corner, are one place.
const SAME_PLACE: f32 = 0.5;

/// A cloth to hang the next one from, after a command changed the mesh: for each new piece, the piece
/// it lies on (itself when it was there before) and how far off that piece's face, in millimetres.
pub(super) type Carry = (Cloth, Vec<(Id, Id, f32)>);

/// One stretch of the pleated row, as it is walked: its edge, the shares it runs from and to (from
/// may be the larger) and the edge's length.
type Leg = (EdgeRef, f32, f32, f32);

impl Session {
    pub(super) fn edit_layers(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "seam.add-pleats" => self.seam_add_pleats(a),
            "pattern.layer-clone" => self.layer_clone(a),
            _ => return None,
        })
    }

    /// Sews a row of pleated stretches to a plain row. The pleated cloth is laid flat as its folds
    /// lay it: it turns back at every line that folds (not at those left flat), and each stretch
    /// between two folds is sewn to the part of the plain row it lies on. What lies under a pleat is
    /// sewn there too, over what is sewn already.
    fn seam_add_pleats(&mut self, a: &Args<'_>) -> CommandResult {
        let (plain, pleated) = (self.stretches(a, "a")?, self.stretches(a, "b")?);
        let flip = a.flag("flip")?.unwrap_or(false);
        let length = |s: &Session, e: EdgeRef| s.doc.edge_length(e).unwrap_or(0.0).max(1e-3);
        // The pleated row, walked from the end that meets the start of the plain one.
        let mut legs: Vec<Leg> = pleated.iter().map(|&(e, s)| (e, s[0], s[1], length(self, e))).collect();
        if !flip {
            legs.reverse();
            legs.iter_mut().for_each(|l| (l.1, l.2) = (l.2, l.1));
        }
        let mut folds = Vec::new();
        let mut joints = Vec::new();
        let mut at = 0.0;
        for &(e, from, to, len) in &legs {
            let p = self.pattern(e.pattern)?;
            let line = p.line_of(e.point).ok_or_else(|| CommandError::not_found("point", e.point))?;
            for l in p.inner.iter().filter(|l| !l.guide && !l.hole && l.fold != 180.0) {
                let poly = l.polyline();
                let mut shares = meetings(&line, &poly);
                // A fold that ends on the edge, rather than crossing it.
                for end in [poly[0], poly[poly.len() - 1]] {
                    let (off, share) = geom::distance_to_polyline(end, &line);
                    if off < SAME_PLACE {
                        shares.push(share);
                    }
                }
                let (lo, hi) = (from.min(to), from.max(to));
                for s in shares.into_iter().filter(|s| *s > lo - 1e-4 && *s < hi + 1e-4) {
                    folds.push(at + (s - from).abs() * len);
                }
            }
            at += (to - from).abs() * len;
            joints.push(at);
        }
        let total = at;
        folds.retain(|f| *f > SAME_PLACE && *f < total - SAME_PLACE);
        folds.sort_by(f32::total_cmp);
        folds.dedup_by(|x, y| (*x - *y).abs() < SAME_PLACE);
        if folds.is_empty() {
            return Err(CommandError::refused(
                "no fold of a pleat crosses these edges: fold the pleats' lines first, or sew it as a plain seam",
            ));
        }
        let mut cuts: Vec<f32> =
            [0.0, total].into_iter().chain(folds.iter().copied()).chain(joints).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < SAME_PLACE);
        // Laid flat: each stretch between two cuts, and where it goes on a line that turns at every fold.
        let mut laid = Vec::new();
        let (mut x, mut way) = (0.0f32, 1.0f32);
        for w in cuts.windows(2) {
            let end = x + way * (w[1] - w[0]);
            laid.push((w[0], w[1], x, end));
            x = end;
            if folds.iter().any(|f| (f - w[1]).abs() < SAME_PLACE) {
                way = -way;
            }
        }
        let lo = laid.iter().map(|l| l.2.min(l.3)).fold(f32::INFINITY, f32::min);
        let hi = laid.iter().map(|l| l.2.max(l.3)).fold(f32::NEG_INFINITY, f32::max);
        if hi - lo < 1.0 {
            return Err(CommandError::refused("the pleats fold their cloth onto nothing"));
        }
        // The plain row, forward, and where each of its stretches starts along it.
        let plain_legs: Vec<Leg> = plain.iter().map(|&(e, s)| (e, s[0], s[1], length(self, e))).collect();
        let starts = |row: &[Leg]| -> Vec<f32> {
            let mut at = vec![0.0];
            for l in row {
                at.push(at[at.len() - 1] + (l.2 - l.1).abs() * l.3);
            }
            at
        };
        let (pleated_at, plain_at) = (starts(&legs), starts(&plain_legs));
        let scale = plain_at[plain_legs.len()] / (hi - lo);
        // Which stretch of a row a place along it falls in, and the share of its edge there.
        let share = |row: &[Leg], at: &[f32], pos: f32, middle: f32| -> (EdgeRef, f32) {
            let k = (0..row.len()).find(|&k| middle < at[k + 1]).unwrap_or(row.len() - 1);
            let (e, from, to, len) = row[k];
            (e, (from + (to - from).signum() * (pos - at[k]) / len).clamp(0.0, 1.0))
        };
        let mut made: Vec<Id> = Vec::new();
        for (p, q, xs, xe) in laid {
            let (u0, u1) = ((xs - lo) * scale, (xe - lo) * scale);
            // Cut again where the plain row goes from one edge to the next.
            let mut marks: Vec<f32> = plain_at[1..plain_legs.len()]
                .iter()
                .copied()
                .filter(|j| *j > u0.min(u1) + SAME_PLACE && *j < u0.max(u1) - SAME_PLACE)
                .chain([u0, u1])
                .collect();
            marks.sort_by(f32::total_cmp);
            if u1 < u0 {
                marks.reverse();
            }
            for m in marks.windows(2) {
                let f = |v: f32| (v - u0) / (u1 - u0);
                let (b0, b1) = (p + f(m[0]) * (q - p), p + f(m[1]) * (q - p));
                let (eb, sb0) = share(&legs, &pleated_at, b0, 0.5 * (b0 + b1));
                let (_, sb1) = share(&legs, &pleated_at, b1, 0.5 * (b0 + b1));
                let (ea, sa0) = share(&plain_legs, &plain_at, m[0], 0.5 * (m[0] + m[1]));
                let (_, sa1) = share(&plain_legs, &plain_at, m[1], 0.5 * (m[0] + m[1]));
                if (sa1 - sa0).abs() < SHORTEST || (sb1 - sb0).abs() < SHORTEST {
                    continue;
                }
                let id = self.doc.new_id();
                let seam = Seam {
                    span_a: [sa0.min(sa1), sa0.max(sa1)],
                    span_b: [sb0.min(sb1), sb0.max(sb1)],
                    group: Some(made.first().copied().unwrap_or(id)),
                    // The two sides run the same way when both grow together.
                    ..Seam::whole(id, ea, eb, (sa1 > sa0) == (sb1 > sb0))
                };
                made.push(self.add_seam(seam)?);
            }
        }
        if made.len() == 1 {
            self.doc.seams.last_mut().expect("a seam was just added").group = None;
        }
        Ok(Json::obj()
            .with("seams", Json::Arr(made.into_iter().map(Json::from).collect()))
            .with("folds", folds.len().into()))
    }

    /// Doubles pieces with a linked copy lying over them (or under), a few millimetres off their
    /// face, its outline and lines sewn to theirs. A garment that hangs keeps hanging, the copy on it.
    fn layer_clone(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = a.ids("patterns", 200)?;
        if ids.is_empty() {
            return Err(CommandError::bad("name the pieces to double"));
        }
        let under = a.choice("side")? == Some("under");
        let gap = a.number("gap", 0.5, 50.0)?.unwrap_or(3.0);
        let off = if under { -gap } else { gap };
        let mut copies = Vec::new();
        for id in ids {
            let original = self.pattern(id)?.clone();
            // On the table it goes beyond everything, where it covers nothing.
            let free = self.next_free_x();
            let copy = self.duplicate(id, false)?;
            self.doc.twins.push(Twin { a: id, b: copy, mirrored: false, sewing: false });
            let p = self.pattern_mut(copy)?;
            p.position.x = free - p.bounds().0.x;
            p.layer = (original.layer + if under { -1 } else { 1 }).clamp(limits::LAYER.0, limits::LAYER.1);
            let z = original.placement.frame().z;
            p.placement.origin = original.placement.origin + z * off;
            // Wrapped round a cylinder, the copy goes round the same axis.
            if original.placement.radius.abs() > 1.0 {
                p.placement.radius = original.placement.radius + off;
            }
            let edges: Vec<(Id, Id)> = original
                .all_edges()
                .iter()
                .zip(self.pattern(copy)?.all_edges())
                .map(|(o, c)| (o.0, c.0))
                .collect();
            let guides: Vec<Id> = original
                .inner
                .iter()
                .filter(|l| l.guide)
                .flat_map(|l| l.points.iter().map(|q| q.id))
                .collect();
            let mut first = None;
            for (o, c) in edges.into_iter().filter(|(o, _)| !guides.contains(o)) {
                let seam_id = self.doc.new_id();
                let seam = Seam {
                    group: Some(*first.get_or_insert(seam_id)),
                    ..Seam::whole(
                        seam_id,
                        EdgeRef { pattern: id, point: o },
                        EdgeRef { pattern: copy, point: c },
                        true,
                    )
                };
                self.add_seam(seam)?;
            }
            copies.push((copy, id, off));
        }
        // How the garment hangs is carried over to the cloth of the doubled pieces.
        if let Some(old) = self.cloth.take().filter(|c| c.time > 0.0) {
            self.carried = Some((old, copies.clone()));
        }
        Ok(Json::obj().with("patterns", Json::Arr(copies.iter().map(|c| Json::from(c.0)).collect())))
    }

    /// Hangs a cloth just rebuilt where the old one was, when a command asked for it: each piece
    /// where it hung, at the same place of its pattern, and each new piece on the one it lies on.
    pub(super) fn carry_drape(&mut self) {
        let Some((old, new)) = self.carried.take() else { return };
        let Ok(mut fresh) = Cloth::build(&self.doc.as_worn()) else { return };
        let normals = old.normals();
        let was = |pattern: Id, at: cc_core::math::Vec2, off: f32| -> Option<Vec3> {
            let (spot, _) = cloth_spot(&old, pattern, at)?;
            let corners = old.triangles[spot.triangle as usize];
            Some((0..3).fold(Vec3::ZERO, |p, c| {
                let i = corners[c];
                p + (old.point_mm(i) + normals[i as usize] * off) * spot.weights[c]
            }))
        };
        let pieces: Vec<Id> = fresh.pieces.iter().map(|p| p.pattern).collect();
        for pattern in pieces {
            let (from, off) = new.iter().find(|n| n.0 == pattern).map_or((pattern, 0.0), |n| (n.1, n.2));
            if old.pieces.iter().any(|p| p.pattern == from) {
                fresh.put(pattern, |flat, now| was(from, flat, off).unwrap_or(now));
            }
        }
        fresh.time = old.time;
        self.cloth = Some(fresh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::v2;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        let text = s.project_text();
        assert_eq!(&cc_core::project::read(&text).unwrap(), s.doc(), "after {id}");
        out
    }

    fn fails(s: &mut Session, id: &str, args: &str) {
        let before = s.doc().clone();
        assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args} should fail");
        assert_eq!(*s.doc(), before);
    }

    fn rectangle(s: &mut Session, w: f32, h: f32, x: f32, z: f32) -> (Id, Vec<Id>) {
        run(s, "pattern.add-rectangle", &format!(r#"{{"width":{w},"height":{h}}}"#));
        let p = s.doc().patterns.last().unwrap();
        let (id, points) = (p.id, p.points.iter().map(|q| q.id).collect());
        run(s, "pattern.place", &format!(r#"{{"pattern":{id},"x":{x},"y":1100,"z":{z}}}"#));
        (id, points)
    }

    #[test]
    fn knife_pleats_are_sewn_fold_by_fold_to_a_plain_edge() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":10,"gravity":0}"#);
        // A band of 300 and a skirt with three knife pleats of 20 opened in it: 420 at the top.
        let (band, b) = rectangle(&mut s, 300.0, 60.0, 0.0, 700.0);
        let (skirt, k) = rectangle(&mut s, 300.0, 400.0, 0.0, 690.0);
        let pleats = format!(
            r#"{{"pattern":{skirt},"point":{},"at":0.3,"to_point":{},"to_at":0.7,"depth":20,"count":3,"gap":60}}"#,
            k[0], k[2]
        );
        run(&mut s, "pattern.add-pleats", &pleats);
        // The top of the skirt is now several edges, from its top right corner to its top left.
        let p = s.doc().pattern(skirt).unwrap().clone();
        let top: Vec<Id> = {
            let at = |id: Id| p.points.iter().position(|q| q.id == id).unwrap();
            (at(k[2])..at(k[3])).map(|i| p.points[i].id).collect()
        };
        assert!(top.len() >= 4, "the pleats put corners on the top: {}", top.len());
        let row = |ids: &[Id]| ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let sew = format!(
            r#"{{"patterns_a":[{band}],"points_a":[{}],"patterns_b":[{}],"points_b":[{}]}}"#,
            b[0],
            vec![skirt.to_string(); top.len()].join(","),
            row(&top)
        );
        let out = run(&mut s, "seam.add-pleats", &sew);
        assert_eq!(out.get("folds").and_then(Json::as_u32), Some(6));
        // Every stretch of the top is sewn, and the band is covered once by the faces and three times
        // where the pleats lie: 300 + 2 x 3 x 20.
        let made: Vec<&Seam> = s.doc().seams.iter().collect();
        let (on_band, on_skirt): (f32, f32) = made.iter().fold((0.0, 0.0), |(x, y), seam| {
            let (la, lb) = s.doc().seam_lengths(seam);
            (x + la, y + lb)
        });
        assert!((on_skirt - 420.0).abs() < 0.5, "{on_skirt}");
        assert!((on_band - 420.0).abs() < 0.5, "{on_band}");
        for seam in &made {
            let (la, lb) = s.doc().seam_lengths(seam);
            assert!((la - lb).abs() < 0.5, "{la} {lb}");
        }
        // Under each pleat the band carries three layers: two of its stretches are sewn twice more.
        let band_edge = EdgeRef { pattern: band, point: b[0] };
        let over = |u: f32| made.iter().filter(|m| m.uses(band_edge, [u - 0.001, u + 0.001])).count();
        let layered = (1..300).filter(|&i| over(i as f32 / 300.0) == 3).count();
        assert!((55..=62).contains(&layered), "{layered} of 300");
        // It hangs sewn, the band where it was and the folds closed up under it.
        run(&mut s, "sim.step", r#"{"frames":200}"#);
        let cloth = s.cloth().unwrap();
        assert!(cloth.seam_gap().1 < 2.0, "{:?}", cloth.seam_gap());
        // Sewn twice is refused, and nothing is left half done.
        fails(&mut s, "seam.add-pleats", &sew);
        let plain = format!(
            r#"{{"patterns_a":[{band}],"points_a":[{}],"patterns_b":[{band}],"points_b":[{}]}}"#,
            b[1], b[3]
        );
        fails(&mut s, "seam.add-pleats", &plain);
    }

    #[test]
    fn a_layer_clone_lies_over_its_piece_sewn_all_round_and_stays_on_it() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":20}"#);
        // Two panels side by side, sewn where they meet and pinned by their top corners.
        let (front, f) = rectangle(&mut s, 200.0, 300.0, 0.0, 700.0);
        run(&mut s, "line.add", &format!(r#"{{"pattern":{front},"points":[[-50,0],[50,0]]}}"#));
        let (back, k) = rectangle(&mut s, 200.0, 300.0, 200.0, 700.0);
        let side =
            format!(r#"{{"pattern_a":{front},"point_a":{},"pattern_b":{back},"point_b":{}}}"#, f[1], k[3]);
        run(&mut s, "seam.add", &side);
        for id in [front, back] {
            for x in [-90, 90] {
                run(&mut s, "pin.add", &format!(r#"{{"pattern":{id},"x":{x},"y":140}}"#));
            }
        }
        run(&mut s, "sim.step", r#"{"frames":150}"#);
        let gap = s.cloth().unwrap().seam_gap().1;
        let hung = s.cloth().unwrap().point_at(front, v2(90.0, -140.0)).unwrap();
        let out =
            run(&mut s, "pattern.layer-clone", &format!(r#"{{"patterns":[{front}],"side":"over","gap":4}}"#));
        let copy = out.get("patterns").and_then(Json::as_array).unwrap()[0].as_u32().unwrap();
        let doc = s.doc();
        let c = doc.pattern(copy).unwrap();
        assert_eq!(c.layer, 1);
        assert_eq!(doc.twins.last().map(|t| (t.a, t.b, t.mirrored)), Some((front, copy, false)));
        // Its four edges and its line, each sewn to the same edge of the piece, start to start.
        let sewn: Vec<&Seam> = doc.seams.iter().filter(|s| s.b.pattern == copy).collect();
        assert_eq!(sewn.len(), 5);
        assert!(sewn
            .iter()
            .all(|s| s.a.pattern == front && s.flip && doc.seam_lengths(s).0 == doc.seam_lengths(s).1));
        // The side edge carries the back and the copy: a stretch sewn twice.
        assert_eq!(
            doc.seams.iter().filter(|s| s.uses(EdgeRef { pattern: front, point: f[1] }, [0.0, 1.0])).count(),
            2
        );
        // The garment kept hanging, the copy 4 mm off the face of the piece it doubles.
        let cloth = s.cloth().expect("the cloth was carried over");
        assert!(cloth.time > 0.0);
        let still = cloth.point_at(front, v2(90.0, -140.0)).unwrap();
        assert!(still.distance(hung) < 1.0, "{still:?} {hung:?}");
        let over = cloth.point_at(copy, v2(90.0, -140.0)).unwrap();
        assert!((over.distance(hung) - 4.0).abs() < 1.0 && over.z > hung.z, "{over:?} {hung:?}");
        // Sewn on, it does not pull the seams there were apart.
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        let now = s.cloth().unwrap().seam_gap().1;
        assert!(now < gap.max(4.0) + 2.0, "{gap} -> {now}");
        // Under goes the other way; a piece that is not there is refused.
        run(&mut s, "pattern.layer-clone", &format!(r#"{{"patterns":[{back}],"side":"under"}}"#));
        assert_eq!(s.doc().patterns.last().unwrap().layer, -1);
        fails(&mut s, "pattern.layer-clone", r#"{"patterns":[99999]}"#);
        fails(&mut s, "pattern.layer-clone", r#"{"patterns":[]}"#);
        // What is done to the piece is done to its copy, and the seams between them stay even.
        run(&mut s, "point.add", &format!(r#"{{"pattern":{front},"point":{},"at":0.4}}"#, f[2]));
        let doc = s.doc();
        assert_eq!(doc.pattern(copy).unwrap().points.len(), doc.pattern(front).unwrap().points.len());
        for seam in doc.seams.iter().filter(|s| s.b.pattern == copy) {
            let (la, lb) = doc.seam_lengths(seam);
            assert!((la - lb).abs() < 0.5, "{la} {lb}");
        }
    }
}
