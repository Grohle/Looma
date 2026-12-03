//! Turns patterns into triangle meshes ready to be simulated.
//!
//! Every outline edge is cut into equal pieces, and two edges sewn together get the same number
//! of pieces, so a seam joins the two meshes point to point. The inside is filled with points on
//! a triangular lattice and everything is triangulated.

use crate::delaunay::{force_edge, triangulate, Tri};
use cc_core::doc::{Document, EdgeRef, Id, Pattern};
use cc_core::geom;
use cc_core::math::{v2, Vec2};

/// Upper bound on the points of one pattern's mesh, so a typing mistake (a ten-metre pattern at
/// four millimetres) asks for a coarser mesh instead of freezing the application.
pub const MAX_POINTS_PER_PATTERN: usize = 60_000;

#[derive(Clone, Debug)]
pub struct PatternMesh {
    pub pattern: Id,
    /// Points in the pattern's own coordinates (millimetres). The outline's points come first,
    /// in order around the outline starting at the first corner.
    pub points: Vec<Vec2>,
    pub triangles: Vec<Tri>,
    /// For each edge (see `Pattern::all_edges`), the indices of its points from its start to its end.
    /// Empty for a line that only guides or that lies in a hole.
    pub edges: Vec<Vec<u32>>,
    /// For each edge, its cuts (see `plan_edges`), in order.
    pub cuts: Vec<Vec<Cut>>,
    /// The particle distance the mesh was built with.
    pub spacing: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MeshError {
    /// The outline cannot be meshed; the string says why.
    BadOutline { pattern: Id, reason: String },
    /// The mesh would have more points than `MAX_POINTS_PER_PATTERN`.
    TooFine { pattern: Id, points: usize },
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeshError::BadOutline { reason, .. } => write!(f, "{reason}"),
            MeshError::TooFine { points, .. } => {
                write!(
                    f,
                    "the particle distance is too small for a pattern this large (about {points} points)"
                )
            }
        }
    }
}

/// The particle distance a pattern is meshed with.
pub fn spacing_of(doc: &Document, pattern: &Pattern) -> f32 {
    pattern.particle_distance.unwrap_or(doc.sim.particle_distance).max(1.0)
}

/// A stretch of an edge between two cuts: where it starts and ends (shares of the edge) and how many
/// equal pieces it is meshed in.
pub type Cut = (f32, f32, usize);

/// How each edge of each pattern is cut: `plan[pattern index][edge index]`. Edges are cut where
/// seams begin and end, and the stretches a seam joins get the same number of pieces: what their
/// average length asks for at the finest of their spacings. Seams may overlap (a third layer sewn
/// over a seam, the folds of a pleat): a cut inside one side of a seam is carried to the other, so
/// that every seam still joins point to point. Seams that are switched off count too, so that
/// switching one does not change the mesh.
pub fn plan_edges(doc: &Document) -> Vec<Vec<Vec<Cut>>> {
    /// Shares of an edge closer than this are one place.
    const NEAR: f32 = 1e-4;
    let pieces = |len: f32, h: f32| ((len / h).round() as usize).clamp(1, 4_000);
    let lengths: Vec<Vec<f32>> = doc
        .patterns
        .iter()
        .map(|p| p.all_edges().iter().map(|(_, line)| geom::polyline_length(line)).collect())
        .collect();
    let spacing: Vec<f32> = doc.patterns.iter().map(|p| spacing_of(doc, p)).collect();
    let locate = |e: EdgeRef| -> Option<(usize, usize)> {
        let pi = doc.patterns.iter().position(|p| p.id == e.pattern)?;
        Some((pi, doc.patterns[pi].edge_slot(e.point)?))
    };
    // Each seam as its two sides, (pattern, edge, stretch), and whether they run the same way.
    type Side = (usize, usize, [f32; 2]);
    let seams: Vec<(Side, Side, bool)> = doc
        .seams
        .iter()
        .filter_map(|s| {
            let ((pa, ea), (pb, eb)) = (locate(s.a)?, locate(s.b)?);
            Some(((pa, ea, s.span_a), (pb, eb, s.span_b), s.flip))
        })
        .filter(|(a, b, _)| a.2[1] - a.2[0] > NEAR && b.2[1] - b.2[0] > NEAR)
        .collect();
    let mut cuts: Vec<Vec<Vec<f32>>> = lengths.iter().map(|l| vec![vec![0.0, 1.0]; l.len()]).collect();
    let add = |cuts: &mut Vec<Vec<Vec<f32>>>, (p, e): (usize, usize), t: f32| {
        let here = &mut cuts[p][e];
        let new = !here.iter().any(|c| (c - t).abs() < NEAR);
        if new {
            here.push(t.clamp(0.0, 1.0));
        }
        new
    };
    for (a, b, _) in &seams {
        for (p, e, s) in [a, b] {
            add(&mut cuts, (*p, *e), s[0]);
            add(&mut cuts, (*p, *e), s[1]);
        }
    }
    // Carried from side to side until nothing new is found; a few rounds settle any real garment.
    for _ in 0..8 {
        let mut changed = false;
        for (a, b, same) in &seams {
            for (from, to) in [(a, b), (b, a)] {
                for t in cuts[from.0][from.1].clone() {
                    if t > from.2[0] + NEAR && t < from.2[1] - NEAR {
                        let u = (t - from.2[0]) / (from.2[1] - from.2[0]);
                        let u = if *same { u } else { 1.0 - u };
                        changed |= add(&mut cuts, (to.0, to.1), to.2[0] + u * (to.2[1] - to.2[0]));
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    // The stretches between two cuts, numbered edge after edge, and which of them are joined.
    let mut first = Vec::new();
    let mut count = 0;
    for edges in cuts.iter_mut() {
        let mut firsts = Vec::new();
        for c in edges.iter_mut() {
            c.sort_by(f32::total_cmp);
            firsts.push(count);
            count += c.len() - 1;
        }
        first.push(firsts);
    }
    let mut group: Vec<usize> = (0..count).collect();
    fn root(group: &mut [usize], mut k: usize) -> usize {
        while group[k] != k {
            group[k] = group[group[k]];
            k = group[k];
        }
        k
    }
    let within = |(p, e, s): &Side| -> Vec<usize> {
        let c = &cuts[*p][*e];
        (0..c.len() - 1)
            .filter(|&k| c[k] >= s[0] - NEAR && c[k + 1] <= s[1] + NEAR)
            .map(|k| first[*p][*e] + k)
            .collect()
    };
    for (a, b, same) in &seams {
        let (ka, mut kb) = (within(a), within(b));
        // When the cuts could not be made to agree the seam is left alone, and is not sewn.
        if ka.len() != kb.len() {
            continue;
        }
        if !same {
            kb.reverse();
        }
        for (x, y) in ka.into_iter().zip(kb) {
            let (x, y) = (root(&mut group, x), root(&mut group, y));
            group[x] = y;
        }
    }
    // What each group asks for: its length and how many there are, and the finest spacing.
    let mut asks = vec![(0.0f32, 0usize, f32::INFINITY); count];
    for (p, edges) in cuts.iter().enumerate() {
        for (e, c) in edges.iter().enumerate() {
            for k in 0..c.len() - 1 {
                let g = root(&mut group, first[p][e] + k);
                let ask = &mut asks[g];
                *ask = (ask.0 + lengths[p][e] * (c[k + 1] - c[k]), ask.1 + 1, ask.2.min(spacing[p]));
            }
        }
    }
    cuts.iter()
        .enumerate()
        .map(|(p, edges)| {
            edges
                .iter()
                .enumerate()
                .map(|(e, c)| {
                    (0..c.len() - 1)
                        .map(|k| {
                            let (sum, n, h) = asks[root(&mut group, first[p][e] + k)];
                            (c[k], c[k + 1], pieces(sum / n as f32, h))
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// A number in `[-1, 1)` that depends only on the two integers: the same lattice point is nudged
/// the same way on every machine.
fn jitter(ix: i32, iy: i32, salt: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x9E37_79B1)
        ^ (iy as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

/// Meshes one pattern. `cuts[i]` is how edge `i` is cut (see `plan_edges`).
pub fn mesh_pattern(pattern: &Pattern, spacing: f32, cuts: &[Vec<Cut>]) -> Result<PatternMesh, MeshError> {
    let bad = |reason: String| MeshError::BadOutline { pattern: pattern.id, reason };
    if let Some(problem) = pattern.problems().into_iter().next() {
        return Err(bad(format!("{}: {problem}", pattern.name)));
    }
    let n_edges = pattern.points.len();
    let h = spacing.max(1.0);

    // The outline, resampled: each edge contributes its points except its last, which is the
    // next edge's first.
    let mut points: Vec<Vec2> = Vec::new();
    let mut edges: Vec<Vec<u32>> = Vec::with_capacity(n_edges);
    for i in 0..n_edges {
        let whole = pattern.edge_polyline(i);
        let first = points.len() as u32;
        for &(from, to, n) in cuts.get(i).map_or(&[(0.0, 1.0, 1)][..], Vec::as_slice) {
            let line = geom::resample(&geom::part(&whole, from, to), n.max(1));
            points.extend_from_slice(&line[..n.max(1)]);
        }
        edges.push((first..=points.len() as u32).collect());
    }
    let rim = points.len() as u32;
    for e in edges.iter_mut() {
        if let Some(last) = e.last_mut() {
            *last %= rim;
        }
    }
    let outline: Vec<Vec2> = points.clone();
    if geom::signed_area(&outline) <= 0.0 {
        return Err(bad(format!("{}: the outline must run counter-clockwise", pattern.name)));
    }

    // Lattice points inside, kept clear of the outline so no thin triangles form along it.
    let (lo, hi) = geom::bounds(&outline);
    let row = h * 0.866_025_4;
    let cols = ((hi.x - lo.x) / h).ceil() as i64 + 2;
    let rows = ((hi.y - lo.y) / row).ceil() as i64 + 2;
    let estimate = (geom::signed_area(&outline) / (h * row)) as usize + rim as usize;
    if estimate > MAX_POINTS_PER_PATTERN || cols * rows > 40 * MAX_POINTS_PER_PATTERN as i64 {
        return Err(MeshError::TooFine { pattern: pattern.id, points: estimate });
    }
    let clear = 0.55 * h;
    let inside = inner_lines(pattern, h, cuts, &outline);
    points.extend_from_slice(&inside.points);
    let first_lattice = points.len();
    for iy in 0..rows {
        let y = lo.y + iy as f32 * row;
        let shift = if iy % 2 == 0 { 0.0 } else { 0.5 * h };
        for ix in 0..cols {
            let nudge = v2(jitter(ix as i32, iy as i32, 1), jitter(ix as i32, iy as i32, 2)) * (0.04 * h);
            let p = v2(lo.x + ix as f32 * h + shift, y) + nudge;
            if geom::point_in_polygon(p, &outline)
                && geom::distance_to_polygon(p, &outline) >= clear
                && !inside.holes.iter().any(|hole| geom::point_in_polygon(p, hole))
                && !inside.near(p, clear)
            {
                points.push(p);
            }
        }
    }

    let mut triangles = triangulate(&points);
    // The triangulation covers the convex hull; make it follow the outline, then keep the inside.
    for k in 0..rim {
        force_edge(&mut triangles, &points, k, (k + 1) % rim);
    }
    let at = |i: u32| points[i as usize];
    for pair in inside.edges.iter().flat_map(|e| e.windows(2)) {
        force_edge(&mut triangles, &points, pair[0], pair[1]);
    }
    triangles.retain(|t| {
        let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
        let centre = (a + b + c) / 3.0;
        (b - a).cross(c - a) > 1e-6
            && geom::point_in_polygon(centre, &outline)
            && !inside.holes.iter().any(|hole| geom::point_in_polygon(centre, hole))
    });
    edges.extend(inside.edges);
    // Lines drawn inside a hole have no cloth: their points go, and with them their edges.
    let mut used = vec![false; points.len()];
    triangles.iter().flatten().for_each(|&i| used[i as usize] = true);
    if (rim as usize..first_lattice).any(|i| !used[i]) {
        let mut kept = 0;
        let now: Vec<Option<u32>> = (0..points.len())
            .map(|i| {
                let keep = i < rim as usize || used[i];
                kept += keep as u32;
                keep.then(|| kept - 1)
            })
            .collect();
        let mut i = 0;
        points.retain(|_| {
            i += 1;
            now[i - 1].is_some()
        });
        triangles.iter_mut().flatten().for_each(|v| *v = now[*v as usize].expect("it is used"));
        for e in edges.iter_mut() {
            *e = e.iter().map(|&v| now[v as usize]).collect::<Option<Vec<u32>>>().unwrap_or_default();
        }
    }
    if triangles.is_empty() {
        return Err(bad(format!("{}: the outline is too small for this particle distance", pattern.name)));
    }
    Ok(PatternMesh { pattern: pattern.id, points, triangles, edges, cuts: cuts.to_vec(), spacing: h })
}

/// The lines inside a piece, as points and edges of its mesh.
#[derive(Default)]
struct InnerLines {
    /// The points that are not the outline's.
    points: Vec<Vec2>,
    /// One list for each edge of `Pattern::all_edges` after the outline's.
    edges: Vec<Vec<u32>>,
    lines: Vec<Vec<Vec2>>,
    holes: Vec<Vec<Vec2>>,
}

impl InnerLines {
    fn near(&self, p: Vec2, distance: f32) -> bool {
        self.lines.iter().any(|l| geom::distance_to_polyline(p, l).0 < distance)
    }
}

/// Lays the lines inside a piece over its mesh. Lines meet, and reach the outline, at points they
/// share: where they cross, the nearest point of each is brought to the crossing; an end that stops
/// within reach of the outline joins it, and so does whatever lies outside.
fn inner_lines(pattern: &Pattern, h: f32, cuts: &[Vec<Cut>], rim: &[Vec2]) -> InnerLines {
    let mut out = InnerLines::default();
    // Each line whole, with where each of its edges begins, and whether it closes.
    let mut paths: Vec<(Vec<Vec2>, Vec<usize>, bool)> = Vec::new();
    let mut slot = pattern.points.len();
    for l in &pattern.inner {
        let (mut line, mut starts) = (Vec::new(), Vec::new());
        for i in 0..l.edge_count() {
            starts.push(line.len());
            let whole = l.edge_polyline(i);
            for &(from, to, n) in cuts.get(slot + i).map_or(&[(0.0, 1.0, 1)][..], Vec::as_slice) {
                let part = geom::resample(&geom::part(&whole, from, to), n.max(1));
                line.extend_from_slice(&part[..n.max(1)]);
            }
        }
        starts.push(line.len());
        slot += l.edge_count();
        line.extend(if l.closed { line.first().copied() } else { l.points.last().map(|p| p.p) });
        if l.guide {
            line.clear();
        } else if l.hole {
            out.holes.push(l.polyline());
        }
        paths.push((line, starts, l.closed));
    }
    let mut moved: Vec<Vec<bool>> = paths.iter().map(|p| vec![false; p.0.len()]).collect();
    for i in 0..paths.len() {
        for j in i..paths.len() {
            for a in 0..paths[i].0.len().saturating_sub(1) {
                for b in if i == j { a + 2 } else { 0 }..paths[j].0.len().saturating_sub(1) {
                    let (p, q) = (&paths[i].0, &paths[j].0);
                    if (i == j && paths[i].2 && a == 0 && b + 2 == q.len())
                        || !geom::segments_cross(p[a], p[a + 1], q[b], q[b + 1])
                    {
                        continue;
                    }
                    let Some((t, u)) = geom::crossing(p[a], p[a + 1], q[b], q[b + 1]) else { continue };
                    let at = p[a].lerp(p[a + 1], t);
                    for (path, k) in [(i, a + (t > 0.5) as usize), (j, b + (u > 0.5) as usize)] {
                        let last = paths[path].0.len() - 1;
                        // The ends of a line, and the corners of its edges, stay where they were drawn.
                        if !moved[path][k] && !paths[path].1.contains(&k) && k != last {
                            paths[path].0[k] = at;
                            moved[path][k] = true;
                        }
                    }
                }
            }
        }
    }
    for (line, starts, closed) in paths {
        if line.is_empty() {
            out.edges.extend(std::iter::repeat_n(Vec::new(), starts.len() - 1));
            continue;
        }
        let last = line.len() - 1;
        let mut index: Vec<u32> = Vec::with_capacity(line.len());
        for (k, &p) in line.iter().enumerate() {
            if closed && k == last {
                index.push(index[0]);
                continue;
            }
            let end = !closed && (k == 0 || k == last);
            let nearest = |list: &[Vec2]| {
                let far = |&(_, a): &(usize, f32), &(_, b): &(usize, f32)| a.total_cmp(&b);
                list.iter().map(|q| q.distance(p)).enumerate().min_by(far)
            };
            let (on_rim, far) = nearest(rim).expect("an outline has points");
            let (known, apart) = nearest(&out.points).unwrap_or((0, f32::INFINITY));
            if far < if end { 0.55 * h } else { 0.25 * h } || !geom::point_in_polygon(p, rim) {
                index.push(on_rim as u32);
            } else if apart < if end { 0.45 * h } else { 0.2 * h } {
                index.push((rim.len() + known) as u32);
            } else {
                index.push((rim.len() + out.points.len()) as u32);
                out.points.push(p);
            }
        }
        out.edges.extend(starts.windows(2).map(|w| index[w[0]..=w[1]].to_vec()));
        out.lines.push(line);
    }
    out
}

/// Meshes every pattern of a document, in document order.
pub fn mesh_document(doc: &Document) -> Result<Vec<PatternMesh>, MeshError> {
    let plan = plan_edges(doc);
    doc.patterns.iter().zip(&plan).map(|(p, cuts)| mesh_pattern(p, spacing_of(doc, p), cuts)).collect()
}

impl PatternMesh {
    /// The mesh points along a stretch of an edge that the mesh was cut for.
    pub fn stretch(&self, edge: usize, span: [f32; 2]) -> &[u32] {
        let mut at = 0;
        let (mut first, mut last) = (None, None);
        for &(from, to, n) in &self.cuts[edge] {
            if (from - span[0]).abs() < 1e-4 {
                first = Some(at);
            }
            at += n.max(1);
            if (to - span[1]).abs() < 1e-4 {
                last = Some(at);
            }
        }
        match (first, last) {
            (Some(a), Some(b)) if a < b => self.edges[edge].get(a..=b).unwrap_or(&[]),
            _ => &[],
        }
    }

    pub fn area(&self) -> f32 {
        self.triangles
            .iter()
            .map(|t| {
                let (a, b, c) =
                    (self.points[t[0] as usize], self.points[t[1] as usize], self.points[t[2] as usize]);
                0.5 * (b - a).cross(c - a)
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::doc::{rectangle_points, Inner, Placement, Point, Seam};

    pub(crate) fn add_pattern(doc: &mut Document, name: &str, outline: &[Vec2]) -> Id {
        let points = outline
            .iter()
            .map(|&p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
            .collect();
        let id = doc.new_id();
        let fabric = doc.fabrics[0].id;
        doc.patterns.push(Pattern {
            id,
            name: name.into(),
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric,
            placement: Placement::default(),
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: cc_core::doc::Cutting::default(),
            inner: Vec::new(),
        });
        id
    }

    fn check(mesh: &PatternMesh, pattern: &Pattern) {
        let area = pattern.area();
        assert!(
            (mesh.area() - area).abs() < area * 0.002,
            "mesh area {} against outline {area}",
            mesh.area()
        );
        // Every point belongs to some triangle.
        let mut used = vec![false; mesh.points.len()];
        for t in &mesh.triangles {
            for &i in t {
                used[i as usize] = true;
            }
        }
        assert!(used.iter().all(|&u| u), "a point is in no triangle");
        // No needle triangles: the smallest angle stays above twelve degrees.
        for t in &mesh.triangles {
            let p = [mesh.points[t[0] as usize], mesh.points[t[1] as usize], mesh.points[t[2] as usize]];
            for k in 0..3 {
                let u = (p[(k + 1) % 3] - p[k]).normalized();
                let v = (p[(k + 2) % 3] - p[k]).normalized();
                assert!(u.dot(v) < 0.978, "needle triangle at {:?}", p[k]);
            }
        }
    }

    #[test]
    fn a_rectangle_meshes_cleanly() {
        let mut doc = Document::new();
        add_pattern(&mut doc, "Panel", &rectangle_points(400.0, 600.0));
        let meshes = mesh_document(&doc).unwrap();
        check(&meshes[0], &doc.patterns[0]);
        let m = &meshes[0];
        assert_eq!(m.edges.len(), 4);
        assert_eq!(m.edges[0].len(), (400.0f32 / 18.0).round() as usize + 1);
        // Edges chain round the outline: each ends where the next starts, the last at point 0.
        for i in 0..4 {
            assert_eq!(m.edges[i].last(), m.edges[(i + 1) % 4].first());
        }
        assert_eq!(m.points[m.edges[1][0] as usize], v2(200.0, -300.0));
    }

    #[test]
    fn a_concave_curved_outline_meshes_cleanly() {
        let mut doc = Document::new();
        // An L with a curved inner corner and a scooped top: concave in two different ways.
        let outline = [
            v2(0.0, 0.0),
            v2(500.0, 0.0),
            v2(500.0, 200.0),
            v2(220.0, 200.0),
            v2(220.0, 600.0),
            v2(0.0, 600.0),
        ];
        add_pattern(&mut doc, "Ell", &outline);
        doc.patterns[0].points[2].curve = vec![v2(330.0, 230.0)];
        doc.patterns[0].points[4].curve = vec![v2(110.0, 540.0)];
        let meshes = mesh_document(&doc).unwrap();
        check(&meshes[0], &doc.patterns[0]);
        // Nothing reaches across the notch of the L.
        for t in &meshes[0].triangles {
            let c = (meshes[0].points[t[0] as usize]
                + meshes[0].points[t[1] as usize]
                + meshes[0].points[t[2] as usize])
                / 3.0;
            assert!(!(c.x > 240.0 && c.y > 260.0), "triangle outside the outline at {c:?}");
        }
    }

    #[test]
    fn sewn_edges_get_the_same_number_of_points() {
        let mut doc = Document::new();
        let a = add_pattern(&mut doc, "Long", &rectangle_points(300.0, 500.0));
        let b = add_pattern(&mut doc, "Short", &rectangle_points(300.0, 440.0));
        let (ea, eb) = (doc.patterns[0].points[1].id, doc.patterns[1].points[3].id);
        let id = doc.new_id();
        doc.seams.push(Seam::whole(
            id,
            EdgeRef { pattern: a, point: ea },
            EdgeRef { pattern: b, point: eb },
            false,
        ));
        let meshes = mesh_document(&doc).unwrap();
        assert_eq!(meshes[0].edges[1].len(), meshes[1].edges[3].len());
        assert_eq!(meshes[0].edges[1].len(), (470.0f32 / 18.0).round() as usize + 1);
        check(&meshes[0], &doc.patterns[0]);
        check(&meshes[1], &doc.patterns[1]);
    }

    #[test]
    fn seams_that_overlap_still_join_point_to_point() {
        let mut doc = Document::new();
        add_pattern(&mut doc, "Under", &rectangle_points(300.0, 500.0));
        add_pattern(&mut doc, "Over", &rectangle_points(300.0, 500.0));
        add_pattern(&mut doc, "Facing", &rectangle_points(100.0, 230.0));
        let edge = |doc: &Document, k: usize, i: usize| EdgeRef {
            pattern: doc.patterns[k].id,
            point: doc.patterns[k].points[i].id,
        };
        let (ea, eb, ec) = (edge(&doc, 0, 1), edge(&doc, 1, 1), edge(&doc, 2, 3));
        let sew = |doc: &mut Document, x: EdgeRef, sx: [f32; 2], y: EdgeRef, sy: [f32; 2], flip: bool| {
            let id = doc.new_id();
            doc.seams.push(Seam { span_a: sx, span_b: sy, ..Seam::whole(id, x, y, flip) });
        };
        // The second layer lies on the first, whole edge on whole edge, and a facing on half of both.
        sew(&mut doc, ea, [0.0, 1.0], eb, [0.0, 1.0], true);
        sew(&mut doc, ec, [0.0, 1.0], ea, [0.25, 0.75], false);
        let meshes = mesh_document(&doc).unwrap();
        let side = |k: usize, e: usize, s: [f32; 2]| meshes[k].stretch(e, s).len();
        assert_eq!(side(0, 1, [0.0, 1.0]), side(1, 1, [0.0, 1.0]));
        assert_eq!(side(2, 3, [0.0, 1.0]), side(0, 1, [0.25, 0.75]));
        // The facing's ends cut the second layer too, where they fall on it.
        assert!(side(1, 1, [0.25, 0.75]) == side(2, 3, [0.0, 1.0]));
        let cloth = crate::cloth::Cloth::from_meshes(&doc, &meshes);
        assert_eq!(cloth.seams().len(), side(0, 1, [0.0, 1.0]) + side(2, 3, [0.0, 1.0]));
        for m in &meshes {
            check(m, doc.pattern(m.pattern).unwrap());
        }
    }

    #[test]
    fn bad_outlines_and_absurd_sizes_are_refused_with_a_reason() {
        let mut doc = Document::new();
        add_pattern(&mut doc, "Bow", &[v2(0.0, 0.0), v2(100.0, 100.0), v2(100.0, 0.0), v2(0.0, 100.0)]);
        assert!(matches!(mesh_document(&doc), Err(MeshError::BadOutline { .. })));
        let mut doc = Document::new();
        add_pattern(&mut doc, "Tent", &rectangle_points(9000.0, 9000.0));
        doc.sim.particle_distance = 4.0;
        assert!(matches!(mesh_document(&doc), Err(MeshError::TooFine { .. })));
        let mut doc = Document::new();
        add_pattern(&mut doc, "Speck", &rectangle_points(3.0, 3.0));
        // Too small for lattice points, but its four corners still make two triangles.
        let meshes = mesh_document(&doc).unwrap();
        assert_eq!(meshes[0].triangles.len(), 2);
    }

    #[test]
    fn the_mesh_follows_the_lines_inside_and_leaves_holes_open() {
        let mut doc = Document::new();
        add_pattern(&mut doc, "Panel", &rectangle_points(400.0, 400.0));
        let mut line = |pts: &[Vec2], closed: bool| {
            let points = pts
                .iter()
                .map(|&p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
                .collect();
            Inner::new(doc.new_id(), points, closed)
        };
        let across = line(&[v2(-200.0, 13.0), v2(200.0, 27.0)], false);
        let down = line(&[v2(-120.0, 200.0), v2(-110.0, -120.0)], false);
        let hole = Inner {
            hole: true,
            ..line(&[v2(60.0, 60.0), v2(150.0, 60.0), v2(150.0, 150.0), v2(60.0, 150.0)], true)
        };
        let lost = line(&[v2(80.0, 100.0), v2(120.0, 100.0)], false);
        let guide = Inner { guide: true, ..line(&[v2(0.0, -150.0), v2(90.0, -90.0)], false) };
        doc.patterns[0].inner = vec![across, down, hole, lost, guide];
        assert!(doc.patterns[0].problems().is_empty());
        let m = &mesh_document(&doc).unwrap()[0];
        assert!((m.area() - (160_000.0 - 8_100.0)).abs() < 100.0, "area {}", m.area());
        let mut used = vec![false; m.points.len()];
        m.triangles.iter().flatten().for_each(|&i| used[i as usize] = true);
        assert!(used.iter().all(|&u| u));
        let side = |a: u32, b: u32| m.triangles.iter().filter(|t| t.contains(&a) && t.contains(&b)).count();
        // Slots: four of the outline, one, one, four of the hole, one lost, one that only guides.
        assert_eq!(m.edges.len(), 12);
        for (slot, around) in [(4, 2), (5, 2), (6, 1), (7, 1), (8, 1), (9, 1)] {
            assert!(m.edges[slot].len() > 4);
            for w in m.edges[slot].windows(2) {
                assert_eq!(side(w[0], w[1]), around, "edge {slot} between {w:?}");
            }
        }
        assert!(m.edges[10].is_empty() && m.edges[11].is_empty());
        // The two lines share a point where they cross, and both start on the outline.
        assert!(m.edges[4].iter().any(|i| m.edges[5].contains(i)));
        let rim: usize = m.edges[..4].iter().map(|e| e.len() - 1).sum();
        assert!((m.edges[4][0] as usize) < rim && (m.edges[5][0] as usize) < rim);
        doc.patterns[0].inner[2].points[0].p = v2(-300.0, 60.0);
        assert!(matches!(mesh_document(&doc), Err(MeshError::BadOutline { .. })));
    }

    #[test]
    fn meshing_is_deterministic() {
        let mut doc = Document::new();
        add_pattern(&mut doc, "Panel", &rectangle_points(333.0, 517.0));
        let a = mesh_document(&doc).unwrap();
        let b = mesh_document(&doc).unwrap();
        assert_eq!(a[0].points, b[0].points);
        assert_eq!(a[0].triangles, b[0].triangles);
    }
}
