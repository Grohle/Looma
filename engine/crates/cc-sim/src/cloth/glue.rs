//! Glue in the cloth: every point of a glued piece inside its area is held to where it is bonded on the
//! base, so that the piece follows that one wherever it goes.
//!
//! The place on the base is inside one of its triangles. The point keeps its distance to that triangle's
//! corners, as firmly as the glue's strength (Looma's own solver), and cannot leave the corner nearest it
//! further than it was laid (a tack, which both simulators keep).

use super::{stretch_compliance, Cloth, Link, Tied, CLOTH_GAP};
use crate::fasten;
use crate::mesh::PatternMesh;
use cc_core::doc::Document;
use cc_core::geom;
use cc_core::math::Vec3;

/// A point of a glued piece and where it is bonded: inside a triangle of the base, so far off it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bond {
    point: u32,
    corners: [u32; 3],
    weights: [f32; 3],
    /// Millimetres, towards the base's front or its back.
    off: f32,
}

/// Lays glued points where they are bonded, still: on the base as it is now.
pub(super) fn lay(cloth: &mut Cloth, bonds: &[Bond]) {
    if bonds.is_empty() {
        return;
    }
    let normals = cloth.normals();
    for b in bonds {
        let at = (0..3).fold(Vec3::ZERO, |s, k| s + cloth.pos[b.corners[k] as usize] * b.weights[k]);
        let n =
            (0..3).fold(Vec3::ZERO, |s, k| s + normals[b.corners[k] as usize] * b.weights[k]).normalized();
        let i = b.point as usize;
        cloth.pos[i] = at + n * (b.off * 0.001);
        if let Some(p) = cloth.prev.get_mut(i) {
            *p = cloth.pos[i];
        }
        if let Some(v) = cloth.vel.get_mut(i) {
            *v = Vec3::ZERO;
        }
    }
}

/// Adds the bonds of every glue, and lays a glued piece built afresh on its base.
pub(super) fn add(cloth: &mut Cloth, doc: &Document, meshes: &[PatternMesh], layer: &mut [i32], fresh: bool) {
    // Where the whole of a glued piece lies over its base, as it lies on the table: a piece built afresh
    // is laid there, its part outside the area glued too.
    let mut laid: Vec<Bond> = Vec::new();
    for g in &doc.trims.glues {
        let find = |id| doc.patterns.iter().position(|p| p.id == id);
        let (Some(pi), Some(bi)) = (find(g.piece), find(g.base)) else { continue };
        let (piece, base) = (&doc.patterns[pi], &doc.patterns[bi]);
        let (pm, bm) = (&meshes[pi], &meshes[bi]);
        let (pf, bf) = (cloth.pieces[pi].first_point, cloth.pieces[bi].first_point);
        let thick = |id| doc.fabric(id).map_or(0.4, |f| f.thickness);
        // Its middle is as far off the base's as the two halves of cloth, the gap kept, and the glue.
        let gap = 0.5 * (thick(piece.fabric) + thick(base.fabric)) + CLOTH_GAP + g.thickness;
        // Over the base, or under it where it is on a lower layer. Its contacts know it as the layer
        // next to the base's on that side, so that a jolt that carries it through the base is undone.
        let side = if piece.layer >= base.layer { 1.0 } else { -1.0 };
        let own = if side > 0.0 { base.layer + 1 } else { base.layer - 1 };
        let range = pf as usize..(pf + cloth.pieces[pi].point_count) as usize;
        layer[range].iter_mut().for_each(|l| *l = own);
        let outline = base.outline();
        let compliance = stretch_compliance(g.strength);
        for (i, &p) in pm.points.iter().enumerate() {
            let q = g.on_base(piece, base, p);
            if !geom::point_in_polygon(q, &outline) {
                continue;
            }
            let Some(t) = fasten::triangle_at(bm, q) else { continue };
            let point = pf + i as u32;
            let [a, b, c] = t.map(|k| bm.points[k as usize]);
            let area = (b - a).cross(c - a);
            let weights = if area.abs() < 1e-9 {
                [1.0, 0.0, 0.0]
            } else {
                let (u, v) = ((b - q).cross(c - q) / area, (c - q).cross(a - q) / area);
                [u, v, 1.0 - u - v]
            };
            let bond = Bond { point, corners: t.map(|k| bf + k), weights, off: side * gap };
            laid.push(bond.clone());
            if !g.holds(piece, p) {
                continue;
            }
            let corners = t.map(|k| (bf + k, bm.points[k as usize].distance(q)));
            for &(corner, d) in &corners {
                let rest = d.hypot(gap) * 0.001;
                cloth.stretch.push(Link { a: point, b: corner, rest, compliance });
            }
            let (near, d) =
                corners.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((bf + t[0], 0.0));
            cloth.held.tacks.push((point, Tied::Point(near), d.hypot(gap) * 0.001));
            cloth.glued.push(bond);
        }
    }
    if fresh {
        // Built afresh, a glued piece is laid where it is bonded: on the base, off it by the gap.
        lay(cloth, &laid);
    }
}
