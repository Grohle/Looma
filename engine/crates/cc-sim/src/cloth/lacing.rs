//! Lacing in the cloth: a cord is a piece like any other, and where it passes through a hole it is held
//! there by the cloth round the hole.
//!
//! Contacts here are of points against triangles: a cord pulled along through a hole would cut through
//! the cloth at its rim between two of its points, and nothing would see it. So the point of the cord in
//! each hole keeps its distance to every point of the rim, as a wheel keeps to its spokes: it hangs from
//! the hole, tilts and turns in it, and does not leave it.

use super::{Cloth, Link, Tied};
use crate::mesh::PatternMesh;
use cc_core::doc::Document;
use cc_core::geom;
use cc_core::math::{v2, Vec2};

/// How firmly the rim holds the cord: as a seam does.
const COMPLIANCE: f32 = 1e-9;

pub(super) fn add(cloth: &mut Cloth, doc: &Document, meshes: &[PatternMesh]) {
    for l in &doc.trims.lacings {
        let find = |id| doc.patterns.iter().position(|p| p.id == id);
        let Some(ci) = find(l.piece) else { continue };
        let (cord, cm) = (&doc.patterns[ci], &meshes[ci]);
        let (lo, hi) = geom::bounds(&cord.outline());
        let cf = cloth.pieces[ci].first_point;
        for h in &l.holes {
            let Some(hi_) = find(h.pattern) else { continue };
            let Some(line) = doc.patterns[hi_].inner.iter().find(|x| x.id == h.line) else { continue };
            let ring = line.polyline();
            if ring.len() < 3 {
                continue;
            }
            let middle = ring.iter().fold(Vec2::ZERO, |s, &q| s + q) * (1.0 / ring.len() as f32);
            // The point of the cord where it passes: so far along it, in the middle of its width.
            let at = v2(lo.x + (hi.x - lo.x) * h.at, (lo.y + hi.y) * 0.5);
            let Some(point) = nearest(cm, at) else { continue };
            let point = cf + point;
            let (hm, hf) = (&meshes[hi_], cloth.pieces[hi_].first_point);
            let rim: Vec<(u32, f32)> = hm
                .points
                .iter()
                .enumerate()
                .filter(|(_, &q)| geom::distance_to_polygon(q, &ring) < 0.5)
                .map(|(i, &q)| (hf + i as u32, q.distance(middle) * 0.001))
                .collect();
            for &(b, rest) in &rim {
                cloth.stretch.push(Link { a: point, b, rest, compliance: COMPLIANCE });
                // Both simulators keep it within reach of every point of the rim, a millimetre to spare.
                cloth.held.tacks.push((point, Tied::Point(b), rest + 0.001));
            }
        }
    }
}

fn nearest(mesh: &PatternMesh, at: Vec2) -> Option<u32> {
    (0..mesh.points.len() as u32).min_by(|&a, &b| {
        mesh.points[a as usize].distance(at).total_cmp(&mesh.points[b as usize].distance(at))
    })
}
