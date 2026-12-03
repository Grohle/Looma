//! Places on the garment as it hangs: what a ray meets, the edge beside it, and where an edge lies in
//! the room. The only module that knows; tools that pick in the fitting room ask it.

use super::seeing::cloth_spot;
use super::{ray, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{EdgeRef, Id};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{Vec2, Vec3};
use cc_sim::cloth::Cloth;
use cc_sim::tape::Spot;

/// How far behind the cloth a ray meets first an edge may be and still be the one that is seen.
const BEHIND: f32 = 30.0;
/// Millimetres the edges are drawn off the cloth, and how long their steps are at most.
const OFF: f32 = 0.8;
const MAX_STEPS: f32 = 400.0;

/// Where a ray meets the cloth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub pattern: Id,
    /// The place on the pattern, and in the room. Millimetres.
    pub at: Vec2,
    pub hit: Vec3,
}

/// An edge near a place, and where on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnEdge {
    pub edge: EdgeRef,
    pub share: f32,
    /// Where that is in the room, and how far from the ray.
    pub place: Vec3,
    pub off: f32,
}

/// Every edge as places on the cloth evenly spaced along it, for the garment and the mesh they were
/// looked up on.
#[derive(Default)]
pub struct Edges {
    made_of: (u64, usize),
    lines: Vec<(EdgeRef, Vec<Spot>)>,
}

impl Session {
    /// The place a ray meets first on the pieces that are shown.
    pub fn place_under(&self, origin: Vec3, direction: Vec3) -> Option<Place> {
        let (_, hit, piece) = self.pick_shown(origin, direction)?;
        let cloth = self.cloth.as_ref()?;
        let piece = &cloth.pieces[piece];
        let first = piece.first_triangle as usize;
        // The triangle the hit lies in: the one it is least outside of.
        let mut best: Option<(f32, Vec2)> = None;
        for t in &cloth.triangles[first..first + piece.triangle_count as usize] {
            let [a, b, c] = t.map(|i| cloth.point_mm(i));
            let n = (b - a).cross(c - a);
            let all = n.length_sq();
            if all < 1e-9 {
                continue;
            }
            let w = [(b - hit).cross(c - hit).dot(n) / all, (c - hit).cross(a - hit).dot(n) / all];
            let w = [w[0], w[1], 1.0 - w[0] - w[1]];
            let out = w.iter().map(|w| (-w).max(0.0)).sum::<f32>() * all.sqrt().sqrt()
                + ((hit - a).dot(n) / all.sqrt()).abs();
            if best.is_none_or(|b| out < b.0) {
                let flat = t.map(|i| cloth.flat[i as usize]);
                best = Some((out, flat[0] * w[0] + flat[1] * w[1] + flat[2] * w[2]));
            }
        }
        Some(Place { pattern: piece.pattern, at: best?.1, hit })
    }

    /// Looks up where every edge lies on the cloth, when that is not known yet.
    fn find_edges(&mut self) {
        let Some(cloth) = &self.cloth else { return };
        let made_of = (self.revision, cloth.triangles.len());
        if self.seeing.edges.made_of == made_of && !self.seeing.edges.lines.is_empty() {
            return;
        }
        let mut lines = Vec::new();
        // The cloth is cut in the size that is worn.
        for p in &self.doc.as_worn().patterns {
            let step = p.particle_distance.unwrap_or(self.doc.sim.particle_distance);
            let guides: Vec<Id> =
                p.inner.iter().filter(|l| l.guide).flat_map(|l| l.points.iter().map(|q| q.id)).collect();
            for (point, line) in p.all_edges() {
                if guides.contains(&point) {
                    continue;
                }
                let parts = (geom::polyline_length(&line) / step).ceil().clamp(2.0, MAX_STEPS);
                let spots = (0..=parts as usize)
                    .filter_map(|k| cloth_spot(cloth, p.id, geom::point_at(&line, k as f32 / parts)))
                    .map(|s| s.0)
                    .collect();
                lines.push((EdgeRef { pattern: p.id, point }, spots));
            }
        }
        self.seeing.edges = Edges { made_of, lines };
    }

    /// Every edge as it lies in the room now, a little off the cloth, on the pieces that are shown.
    pub fn laid_edges(&mut self) -> Vec<(EdgeRef, Vec<Vec3>)> {
        self.find_edges();
        let Some(cloth) = &self.cloth else { return Vec::new() };
        let (look, normals) = (&self.seeing.look, cloth.normals());
        let shown = self.seeing.edges.lines.iter().filter(|l| look.shows_piece(l.0.pattern));
        shown.map(|(edge, spots)| (*edge, spots.iter().map(|s| laid(cloth, &normals, s)).collect())).collect()
    }

    /// A stretch of an edge as it lies in the room.
    pub fn edge_in_room(&mut self, edge: EdgeRef, span: [f32; 2]) -> Vec<Vec3> {
        self.find_edges();
        let Some(cloth) = &self.cloth else { return Vec::new() };
        let Some((_, spots)) = self.seeing.edges.lines.iter().find(|l| l.0 == edge) else {
            return Vec::new();
        };
        let normals = cloth.normals();
        part(&spots.iter().map(|s| laid(cloth, &normals, s)).collect::<Vec<_>>(), span)
    }

    /// The edge nearest to a ray, within `reach` millimetres of it and not hidden behind the cloth; or,
    /// when one edge is named (one that is held), the place on it nearest to the ray, however far.
    pub fn edge_under(
        &mut self,
        origin: Vec3,
        direction: Vec3,
        reach: f32,
        only: Option<EdgeRef>,
    ) -> Option<OnEdge> {
        let d = direction.normalized();
        let first = self.place_under(origin, direction);
        let wall = match only {
            Some(_) => f32::INFINITY,
            None => first.map_or(f32::INFINITY, |p| (p.hit - origin).dot(d) + BEHIND),
        };
        let reach = if only.is_some() { f32::INFINITY } else { reach };
        // The best so far, and how far it counts as: the edges of the piece pointed at are favoured by 2 mm.
        let mut best: Option<(OnEdge, f32)> = None;
        for (edge, line) in self.laid_edges() {
            if only.is_some_and(|o| o != edge) {
                continue;
            }
            // Where two edges are sewn together, the one of the piece pointed at.
            let favour = if first.is_some_and(|p| p.pattern == edge.pattern) { 0.0 } else { 2.0 };
            let steps = line.len().saturating_sub(1) as f32;
            for (i, w) in line.windows(2).enumerate() {
                let (u, along, off) = beside(origin, d, w[0], w[1]);
                if off <= reach && along > 1.0 && along < wall && best.is_none_or(|b| off + favour < b.1) {
                    let place = w[0] + (w[1] - w[0]) * u;
                    best = Some((OnEdge { edge, share: (i as f32 + u) / steps, place, off }, off + favour));
                }
            }
        }
        best.map(|b| b.0)
    }

    pub(super) fn query_picking(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "cloth.pick" => self.cloth_pick(a),
            "cloth.edge" => self.cloth_edge(a),
            _ => return None,
        })
    }

    fn cloth_pick(&mut self, a: &Args<'_>) -> CommandResult {
        let (origin, direction) = ray(a)?;
        let reach = a.number("reach", 0.1, 500.0)?.unwrap_or(15.0);
        let only = match (a.id("pattern")?, a.id("point")?) {
            (Some(pattern), Some(point)) => {
                self.pattern(pattern)?
                    .edge_slot(point)
                    .ok_or_else(|| CommandError::not_found("point", point))?;
                Some(EdgeRef { pattern, point })
            }
            (None, None) => None,
            _ => return Err(CommandError::bad("an edge is named by its pattern and its point")),
        };
        self.ensure_cloth()?;
        let mut out = match self.place_under(origin, direction) {
            None => Json::obj().with("hit", false.into()),
            Some(p) => Json::obj()
                .with("hit", true.into())
                .with("pattern", p.pattern.into())
                .with("x", Json::f32(p.at.x))
                .with("y", Json::f32(p.at.y))
                .with("at", room(p.hit)),
        };
        if let Some(e) = self.edge_under(origin, direction, reach, only) {
            let length = self.doc.as_worn().edge_length(e.edge).unwrap_or(0.0);
            let mut edge = Json::obj()
                .with("pattern", e.edge.pattern.into())
                .with("point", e.edge.point.into())
                .with("at", Json::f32(e.share))
                .with("off", Json::f32(e.off))
                .with("length", Json::f32(length))
                .with("place", room(e.place));
            let sewn = self.doc.seams.iter().find(|s| {
                let here = |(on, s): &(EdgeRef, [f32; 2])| *on == e.edge && (s[0]..=s[1]).contains(&e.share);
                s.sides().iter().any(here)
            });
            if let Some(s) = sewn {
                edge.set("seam", s.id.into());
            }
            out.set("edge", edge);
        }
        Ok(out)
    }

    fn cloth_edge(&mut self, a: &Args<'_>) -> CommandResult {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        let p = self.pattern(edge.pattern)?;
        p.edge_slot(edge.point).ok_or_else(|| CommandError::not_found("point", edge.point))?;
        let span = [a.number("from", 0.0, 1.0)?.unwrap_or(0.0), a.number("to", 0.0, 1.0)?.unwrap_or(1.0)];
        if span[0] > span[1] {
            return Err(CommandError::bad("a stretch starts before it ends"));
        }
        self.ensure_cloth()?;
        let line = self.edge_in_room(edge, span);
        Ok(Json::obj().with("line", Json::Arr(line.into_iter().map(room).collect())))
    }
}

/// Where a place on the cloth is in the room, a little off it.
fn laid(cloth: &Cloth, normals: &[Vec3], s: &Spot) -> Vec3 {
    let corners = cloth.triangles[s.triangle as usize];
    (0..3).fold(Vec3::ZERO, |p, c| {
        p + (cloth.point_mm(corners[c]) + normals[corners[c] as usize] * OFF) * s.weights[c]
    })
}

/// The part of an edge between two shares of it; its points are evenly spaced along the edge.
pub(super) fn part(line: &[Vec3], span: [f32; 2]) -> Vec<Vec3> {
    if line.len() < 2 {
        return Vec::new();
    }
    let last = line.len() as f32 - 1.0;
    let on = |t: f32| {
        let k = (t * last).clamp(0.0, last);
        let i = (k as usize).min(line.len() - 2);
        line[i] + (line[i + 1] - line[i]) * (k - i as f32)
    };
    let between = (1..line.len() - 1).filter(|&i| {
        let t = i as f32 / last;
        t > span[0] + 1e-3 && t < span[1] - 1e-3
    });
    std::iter::once(on(span[0])).chain(between.map(|i| line[i])).chain([on(span[1])]).collect()
}

fn room(p: Vec3) -> Json {
    Json::Arr(vec![Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)])
}

/// Where on the stretch from `a` to `b` a ray passes nearest: the share of the stretch, the distance
/// along the ray and the distance between the two there.
fn beside(origin: Vec3, d: Vec3, a: Vec3, b: Vec3) -> (f32, f32, f32) {
    let (e, w) = (b - a, a - origin);
    let (ee, ed) = (e.dot(e), e.dot(d));
    let det = ee - ed * ed;
    // Parallel to the ray any place does; the first is as good.
    let u = if det > 1e-6 * ee { ((w.dot(d) * ed - w.dot(e)) / det).clamp(0.0, 1.0) } else { 0.0 };
    let p = a + e * u;
    let along = (p - origin).dot(d);
    (u, along, p.distance(origin + d * along))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::v3;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"))
    }

    /// A panel of 200 by 300 at z = 700 and a smaller one behind it.
    fn panels() -> (Session, Vec<(Id, Vec<Id>)>) {
        let mut s = Session::new();
        s.body_cell = 30.0;
        for (w, h, z) in [(200, 300, 700), (100, 100, 400)] {
            run(&mut s, "pattern.add-rectangle", &format!(r#"{{"width":{w},"height":{h}}}"#));
            let id = s.doc().patterns.last().unwrap().id;
            run(&mut s, "pattern.place", &format!(r#"{{"pattern":{id},"x":0,"y":1100,"z":{z}}}"#));
        }
        let all = s.doc().patterns.iter().map(|p| (p.id, p.points.iter().map(|q| q.id).collect())).collect();
        s.ensure_cloth().unwrap();
        (s, all)
    }

    #[test]
    fn a_ray_finds_its_place_on_the_pattern_and_the_edge_beside_it() {
        let (mut s, p) = panels();
        let front = |x: f32, y: f32| (v3(x, y, 2000.0), v3(0.0, 0.0, -1.0));
        let (o, d) = front(33.0, 1071.0);
        let place = s.place_under(o, d).unwrap();
        assert_eq!(place.pattern, p[0].0);
        assert!((place.at - cc_core::math::v2(33.0, -29.0)).length() < 0.05, "{:?}", place.at);
        // The right edge runs up from its lower corner: three quarters of the way up it.
        let (o, d) = front(94.0, 1175.0);
        let e = s.edge_under(o, d, 15.0, None).unwrap();
        assert_eq!(e.edge, EdgeRef { pattern: p[0].0, point: p[0].1[1] });
        assert!((e.share - 0.75).abs() < 0.01 && (e.off - 6.0).abs() < 0.2, "{e:?}");
        // From just outside the cloth too, but no further than the reach.
        let (o, d) = front(110.0, 1175.0);
        assert!(s.place_under(o, d).is_none() && s.edge_under(o, d, 15.0, None).is_some());
        assert!(s.edge_under(o, d, 5.0, None).is_none());
        // An edge held is followed however far the ray passes, and whatever is in front of it.
        let held = EdgeRef { pattern: p[0].0, point: p[0].1[1] };
        let e = s.edge_under(front(400.0, 1125.0).0, d, 5.0, Some(held)).unwrap();
        assert!(e.edge == held && (e.share - 0.5833).abs() < 0.01 && (e.off - 300.0).abs() < 0.5, "{e:?}");
        let small = EdgeRef { pattern: p[1].0, point: p[1].1[0] };
        let e = s.edge_under(front(0.0, 1050.0).0, d, 5.0, Some(small)).unwrap();
        assert!(e.edge == small && (e.share - 0.5).abs() < 0.01 && e.off < 0.5, "{e:?}");
        // The small panel's edge is hidden behind the big one.
        let (o, d) = front(50.0, 1100.0);
        assert!(s.edge_under(o, d, 15.0, None).is_none());
        run(&mut s, "view.hide", &format!(r#"{{"patterns":[{}]}}"#, p[0].0));
        let e = s.edge_under(o, d, 15.0, None).unwrap();
        assert_eq!(e.edge.pattern, p[1].0);
    }

    #[test]
    fn a_stretch_of_an_edge_is_where_it_hangs() {
        let (mut s, p) = panels();
        let line = s.edge_in_room(EdgeRef { pattern: p[0].0, point: p[0].1[1] }, [0.25, 0.5]);
        let ends = (line[0], line[line.len() - 1]);
        assert!((ends.0 - v3(100.0, 1025.0, 700.8)).length() < 0.1, "{ends:?}");
        assert!((ends.1 - v3(100.0, 1100.0, 700.8)).length() < 0.1, "{ends:?}");
        let args = format!(r#"{{"pattern":{},"point":{},"from":0.25,"to":0.5}}"#, p[0].0, p[0].1[1]);
        let out = run(&mut s, "cloth.edge", &args);
        assert_eq!(out.get("line").and_then(Json::as_array).unwrap().len(), line.len());
        let out = run(&mut s, "cloth.pick", r#"{"ox":94,"oy":1175,"oz":2000,"dx":0,"dy":0,"dz":-1}"#);
        let edge = out.get("edge").unwrap();
        assert_eq!(edge.get("point").and_then(Json::as_u32), Some(p[0].1[1]));
        assert!(edge.get("seam").is_none());
        assert!((edge.get("length").and_then(Json::as_f32).unwrap() - 300.0).abs() < 0.1);
        let before = s.doc().clone();
        let half = r#"{"ox":0,"oy":0,"oz":2000,"dx":0,"dy":0,"dz":-1,"pattern":1}"#;
        assert!(s.execute("cloth.pick", &Json::parse(half).unwrap()).is_err());
        let wrong = r#"{"ox":0,"oy":0,"oz":2000,"dx":0,"dy":0,"dz":-1,"pattern":99999,"point":1}"#;
        assert!(s.execute("cloth.pick", &Json::parse(wrong).unwrap()).is_err());
        assert_eq!(*s.doc(), before);
    }
}
