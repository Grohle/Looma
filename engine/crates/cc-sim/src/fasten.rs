//! Closed buttons, snaps and zippers, as tacks between points of the mesh.
//!
//! A tack only keeps two points from going further apart than its thread, and mesh points are never
//! just where a button is. So each fastening is several tacks: from every corner of the triangle the
//! one is on to every corner of the triangle the other is on, each as long as those corners are apart
//! when the two places lie on each other. The place being inside both triangles, no slide or turn
//! keeps all of them slack, and the two are held as by a pin through both.

use crate::mesh::PatternMesh;
use cc_core::doc::{Document, Id, Pattern};
use cc_core::geom;
use cc_core::math::{v3, Vec2, Vec3};
use cc_core::trims::{Part, Run, Trims};

/// Two points of the garment's mesh and how far apart, in metres, they may be.
pub type Rope = (u32, u32, f32);

/// The way a piece's x and y run in the room where it is arranged, at a point of it.
fn axes(p: &Pattern, at: Vec2) -> (Vec3, Vec3) {
    let f = p.placement.frame();
    let turn = if p.placement.radius.abs() > 1.0 { at.x / p.placement.radius } else { 0.0 };
    (f.rotate(v3(turn.cos(), 0.0, -turn.sin())), f.y)
}

/// The triangle a point of a piece is in; the nearest one when it is in none.
pub(crate) fn triangle_at(mesh: &PatternMesh, at: Vec2) -> Option<[u32; 3]> {
    let inside = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| mesh.points[i as usize]);
        let area = (b - a).cross(c - a).max(1e-6);
        let w = [(b - at).cross(c - at), (c - at).cross(a - at), (a - at).cross(b - at)];
        w[0].min(w[1]).min(w[2]) / area
    };
    let best = mesh.triangles.iter().max_by(|s, t| inside(s).total_cmp(&inside(t)))?;
    Some(*best)
}

/// How far apart two cloths that touch keep their middles, in millimetres.
fn between(doc: &Document, a: &Pattern, b: &Pattern) -> f32 {
    let of = |p: &Pattern| doc.fabric(p.fabric).map_or(0.4, |f| f.thickness);
    0.5 * (of(a) + of(b)) + crate::cloth::CLOTH_GAP
}

/// What the garment's closed fastenings ask for. `firsts` is where each piece's points begin.
pub fn ropes(doc: &Document, meshes: &[PatternMesh], firsts: &[u32]) -> Vec<Rope> {
    let mut out = Vec::new();
    let find = |id: Id| doc.patterns.iter().position(|p| p.id == id);
    let trims = &doc.trims;
    for (f, to) in trims.fastenings() {
        let (Some(i), Some(j)) = (find(f.pattern), find(to.pattern)) else { continue };
        let (at, on) = (f.at, trims.hold_point(to));
        let (Some(ta), Some(tb)) = (triangle_at(&meshes[i], at), triangle_at(&meshes[j], on)) else {
            continue;
        };
        let ((ax, ay), (bx, by)) = (axes(&doc.patterns[i], at), axes(&doc.patterns[j], on));
        let mut gap = between(doc, &doc.patterns[i], &doc.patterns[j]);
        if f.part == Part::Stud {
            // The two halves of a snap stand between the cloths.
            let s = trims.snap_style(f.style);
            gap += s.width * 0.2 + s.spacing;
        }
        for a in ta {
            let here = meshes[i].points[a as usize] - at;
            for b in tb {
                // The other piece as it lies on this one: seen along its normal, at its true size.
                let d = meshes[j].points[b as usize] - on;
                let room = bx * d.x + by * d.y;
                let seen = cc_core::math::v2(room.dot(ax), room.dot(ay));
                let there = if seen.length() > 1e-3 { seen.normalized() * d.length() } else { d };
                push(&mut out, a + firsts[i], b + firsts[j], here.distance(there), gap);
            }
        }
    }
    for zip in trims.zippers.iter().filter(|z| z.active && z.slider > 0.0) {
        let (Some(i), Some(j)) = (find(zip.a.pattern), find(zip.b.pattern)) else { continue };
        let a = along(&meshes[i], &doc.patterns[i], &zip.a, false);
        let b = along(&meshes[j], &doc.patterns[j], &zip.b, !zip.flip);
        let length = zip.a.length(&doc.patterns[i]).min(zip.b.length(&doc.patterns[j]));
        let closed = |s: f32| {
            let s = if zip.reverse { length - s } else { s };
            s <= length * zip.slider + 1e-2
        };
        let gap = trims.zip_style(zip.style).gauge;
        for (near, far, first_near, first_far) in
            [(&a, &b, firsts[i], firsts[j]), (&b, &a, firsts[j], firsts[i])]
        {
            for &(p, s) in near.iter().filter(|(_, s)| closed(*s)) {
                // The points on the other half just before and just after.
                let k = far.partition_point(|(_, t)| *t < s);
                for &(q, t) in [k.checked_sub(1), Some(k)].into_iter().flatten().filter_map(|k| far.get(k)) {
                    push(&mut out, p + first_near, q + first_far, (s - t).abs(), gap);
                }
            }
        }
    }
    out.sort_by(|x, y| (x.0, x.1).cmp(&(y.0, y.1)).then(x.2.total_cmp(&y.2)));
    out.dedup_by_key(|r| (r.0, r.1));
    out
}

/// The points round each fastening, of one cloth and of the other. Repackshot's simulator keeps the
/// points of two cloths further apart than buttoned cloths lie; not these.
pub fn together(doc: &Document, meshes: &[PatternMesh], firsts: &[u32]) -> Vec<(u32, u32)> {
    let find = |id: Id| doc.patterns.iter().position(|p| p.id == id);
    let mut out = Vec::new();
    for (f, to) in doc.trims.fastenings() {
        let (Some(i), Some(j)) = (find(f.pattern), find(to.pattern)) else { continue };
        let near = |k: usize, at: Vec2| -> Vec<u32> {
            let reach = 2.5 * meshes[k].spacing;
            let points = (0..meshes[k].points.len() as u32)
                .filter(|&p| meshes[k].points[p as usize].distance(at) < reach);
            points.map(|p| p + firsts[k]).collect()
        };
        let there = near(j, doc.trims.hold_point(to));
        for a in near(i, f.at) {
            out.extend(there.iter().filter(|&&b| a != b).map(|&b| (a.min(b), a.max(b))));
        }
    }
    // A closed zipper: every two points it ties, and those within reach of them along it.
    for zip in doc.trims.zippers.iter().filter(|z| z.active && z.slider > 0.0) {
        let (Some(i), Some(j)) = (find(zip.a.pattern), find(zip.b.pattern)) else { continue };
        let a = along(&meshes[i], &doc.patterns[i], &zip.a, false);
        let b = along(&meshes[j], &doc.patterns[j], &zip.b, !zip.flip);
        let reach = 2.0 * meshes[i].spacing.max(meshes[j].spacing);
        for &(p, s) in &a {
            let k = b.partition_point(|(_, t)| *t < s - reach);
            for &(q, _) in b[k..].iter().take_while(|(_, t)| *t <= s + reach) {
                let (p, q) = (p + firsts[i], q + firsts[j]);
                out.push((p.min(q), p.max(q)));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn push(out: &mut Vec<Rope>, a: u32, b: u32, apart: f32, gap: f32) {
    if a != b {
        out.push((a.min(b), a.max(b), apart.hypot(gap) * 0.001));
    }
}

/// The mesh points on a run, each with how far along it is, in millimetres; from its end if `back`.
pub(crate) fn along(mesh: &PatternMesh, pattern: &Pattern, run: &Run, back: bool) -> Vec<(u32, f32)> {
    let mut out: Vec<(u32, f32)> = Vec::new();
    let mut walked = 0.0;
    for (edge, span) in run.stretches(pattern).unwrap_or_default() {
        let (Some(slot), Some(line)) = (pattern.edge_slot(edge), pattern.line_of(edge)) else { continue };
        let length = geom::polyline_length(&line);
        for &i in &mesh.edges[slot] {
            let (_, share) = geom::distance_to_polyline(mesh.points[i as usize], &line);
            if share >= span[0] - 1e-4 && share <= span[1] + 1e-4 {
                let s = walked + (share - span[0]) * length;
                if out.last().is_none_or(|l| l.0 != i) {
                    out.push((i, s));
                }
            }
        }
        walked += (span[1] - span[0]) * length;
    }
    if back {
        out.iter_mut().for_each(|p| p.1 = walked - p.1);
        out.reverse();
    }
    out
}

/// The points held where they are: the cloth under a frozen button, buttonhole or snap, as far
/// round as it is wide, and along both halves of a frozen zipper. `firsts` as for `ropes`.
pub fn frozen(doc: &Document, meshes: &[PatternMesh], firsts: &[u32]) -> Vec<u32> {
    let find = |id: Id| doc.patterns.iter().position(|p| p.id == id);
    let trims = &doc.trims;
    let mut out = Vec::new();
    for f in trims.fasteners.iter().filter(|f| f.frozen) {
        let Some(i) = find(f.pattern) else { continue };
        let width = match f.part {
            Part::Button => trims.button_style(f.style).width,
            Part::Hole => trims.hole_style(f.style).size,
            _ => trims.snap_style(f.style).width,
        };
        let mesh = &meshes[i];
        // At least the points round it, however small it is.
        let reach = (width * 0.5).max(1.2 * mesh.spacing);
        let near = (0..mesh.points.len() as u32).filter(|&p| mesh.points[p as usize].distance(f.at) < reach);
        out.extend(near.map(|p| p + firsts[i]));
    }
    for zip in trims.zippers.iter().filter(|z| z.frozen) {
        for run in [&zip.a, &zip.b] {
            let Some(i) = find(run.pattern) else { continue };
            out.extend(
                along(&meshes[i], &doc.patterns[i], run, false).into_iter().map(|(p, _)| p + firsts[i]),
            );
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// What zippers that are in use weigh on a piece: the slider and its puller where the slider is, on
/// both halves, and a stopper at each end of each half. Kilograms for points of its mesh.
pub fn zip_loads(doc: &Document, pattern: &Pattern, mesh: &PatternMesh) -> Vec<(u32, f32)> {
    let mut out = Vec::new();
    for zip in doc.trims.zippers.iter().filter(|z| z.active) {
        let style = doc.trims.zip_style(zip.style);
        let [slider, puller, stopper] = style.weights;
        if slider + puller + stopper <= 0.0 {
            continue;
        }
        let (Some(p), Some(q)) = (doc.pattern(zip.a.pattern), doc.pattern(zip.b.pattern)) else { continue };
        let length = zip.a.length(p).min(zip.b.length(q));
        for (run, back) in [(&zip.a, false), (&zip.b, !zip.flip)] {
            if run.pattern != pattern.id {
                continue;
            }
            let points = along(mesh, pattern, run, back);
            // The point nearest a place along the zipper, measured from where it closes.
            let at = |s: f32| {
                let s = if zip.reverse { length - s } else { s };
                points.iter().min_by(|x, y| (x.1 - s).abs().total_cmp(&(y.1 - s).abs())).map(|x| x.0)
            };
            // The slider rides both halves: half of it on each.
            let mut put = |s: f32, grams: f32| {
                if let Some(i) = at(s).filter(|_| grams > 0.0) {
                    out.push((i, grams * 0.001));
                }
            };
            put(length * zip.slider, (slider + puller) * 0.5);
            put(0.0, stopper);
            put(length, stopper);
        }
    }
    out
}

/// What buttons and snaps weigh: for each point of a piece's mesh near one, kilograms to add to it.
pub fn loads(trims: &Trims, pattern: Id, mesh: &PatternMesh) -> Vec<(u32, f32)> {
    /// The weight is spread over the cloth this far round, in millimetres: more than a button's own
    /// width, but a point that weighs fifty times its neighbours is nothing a solver holds well.
    const REACH: f32 = 30.0;
    let mut out = Vec::new();
    for f in trims.fasteners.iter().filter(|f| f.active && f.pattern == pattern) {
        let grams = match f.part {
            Part::Button => trims.button_style(f.style).weight,
            Part::Hole => continue,
            _ => trims.snap_style(f.style).weight * 0.5,
        };
        let near: Vec<u32> = (0..mesh.points.len() as u32)
            .filter(|&i| mesh.points[i as usize].distance(f.at) < REACH.max(1.2 * mesh.spacing))
            .collect();
        let share = grams * 0.001 / near.len().max(1) as f32;
        out.extend(near.into_iter().map(|i| (i, share)));
    }
    out
}
