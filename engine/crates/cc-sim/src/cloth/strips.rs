//! Binding and piping as cloth: a strip of their own fabric added to the garment's, sewn along the
//! edge they go on and simulated with it.
//!
//! A strip is cut in its own flat plane, its length along x and across it along y, with a column of
//! points for every point of the edge, so that the column's middle is sewn to that point. A binding
//! folds round the edge (or lies on one side of it) and its far rows are held on the piece as a button
//! is, by tacks to the corners of the triangle under them. A piping is a tube, its strip sewn to itself
//! along its length, round a cord that keeps it as wide as it is.

use super::{bend_compliance, stretch_compliance, stretch_resistance, Cloth, Link, Piece, Tied, CLOTH_GAP};
use crate::fasten;
use crate::mesh::PatternMesh;
use cc_core::doc::{Document, Fabric, Id};
use cc_core::geom;
use cc_core::math::{v2, Vec2, Vec3};
use cc_core::trims::{Cover, Run};
use std::f32::consts::TAU;

/// Points round a piping's tube.
const AROUND: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    /// Which side its far rows lie on: 1 over the piece, -1 under it, 0 both (folded round the edge).
    Binding { side: f32 },
    /// As wide as the tube is, in millimetres.
    Piping { radius: f32 },
}

/// Where a column of a strip is held: the edge point its middle is sewn to and, for a binding, the
/// place on the piece its far rows go to, as weights of the corners of the triangle there.
#[derive(Clone, Debug, PartialEq)]
struct Anchor {
    edge: u32,
    inset: Option<([u32; 3], [f32; 3])>,
}

/// One strip in the cloth.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Strip {
    pub id: Id,
    first: u32,
    /// Across the strip, millimetres for a binding, the angle round the tube for a piping.
    rows: Vec<f32>,
    anchors: Vec<Anchor>,
    shape: Shape,
    /// How far off the piece's middle a strip lying on it is, in millimetres.
    lift: f32,
}

impl Strip {
    /// The point of a row of a column.
    fn at(&self, column: usize, row: usize) -> usize {
        self.first as usize + column * self.rows.len() + row
    }

    fn points(&self) -> usize {
        self.anchors.len() * self.rows.len()
    }
}

/// Degrees between the strip's flat x and the warp, as a piece's grain is given: 0 is warp along y.
pub(crate) fn grain(doc: &Document, id: Id) -> Option<f32> {
    let t = &doc.trims;
    // A strip's length runs along x: cut along the warp, its grain is a quarter turn.
    let binding = t.bindings.iter().find(|b| b.id == id).map(|b| 90.0 - b.grain);
    // Piping is cut on the bias.
    binding.or_else(|| t.pipings.iter().any(|p| p.id == id).then_some(45.0))
}

/// What of the document becomes a strip.
struct Wanted {
    id: Id,
    run: Run,
    fabric: Id,
    shape: Shape,
    width: f32,
    /// Of its edge's length.
    share: f32,
    gap: f32,
    frozen: bool,
}

fn wanted(doc: &Document) -> Vec<Wanted> {
    let t = &doc.trims;
    let pipings = t.pipings.iter().filter(|p| p.active).map(|p| Wanted {
        id: p.id,
        run: p.run,
        fabric: p.fabric,
        shape: Shape::Piping { radius: p.width * 0.5 },
        width: p.width,
        share: 1.0,
        gap: 0.0,
        frozen: p.frozen,
    });
    let bindings = t.bindings.iter().filter(|b| b.active).map(|b| {
        let side = match b.cover {
            Cover::Both => 0.0,
            Cover::Over => 1.0,
            Cover::Under => -1.0,
        };
        Wanted {
            id: b.id,
            run: b.run,
            fabric: b.fabric,
            shape: Shape::Binding { side },
            width: b.width,
            share: b.length,
            gap: b.gap,
            frozen: b.frozen,
        }
    });
    pipings.chain(bindings).collect()
}

/// The weights of a point in a triangle of a flat mesh.
fn weights(mesh: &PatternMesh, t: [u32; 3], q: Vec2) -> [f32; 3] {
    let [a, b, c] = t.map(|i| mesh.points[i as usize]);
    let area = (b - a).cross(c - a);
    if area.abs() < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let (u, v) = ((b - q).cross(c - q) / area, (c - q).cross(a - q) / area);
    [u, v, 1.0 - u - v]
}

/// Adds every active binding and piping to the cloth being built, after the pieces: points, links,
/// the seams that sew them on and the tacks that hold them. `layer` and `half` are the pieces' own
/// for the contacts, and grow with them.
pub(super) fn add(
    cloth: &mut Cloth,
    doc: &Document,
    meshes: &[PatternMesh],
    layer: &mut Vec<i32>,
    half: &mut Vec<f32>,
) {
    let fallback = Fabric::new(0, "");
    // The bend links of each strip: they keep the shape it is laid in, folded or rolled, not the flat one.
    let mut pressed: Vec<std::ops::Range<usize>> = Vec::new();
    for Wanted { id, run, fabric: fabric_id, shape, width, share, gap, frozen } in wanted(doc) {
        let Some(pi) = doc.patterns.iter().position(|p| p.id == run.pattern) else { continue };
        let (pattern, mesh) = (&doc.patterns[pi], &meshes[pi]);
        let edge_first = cloth.pieces[pi].first_point;
        let edge = fasten::along(mesh, pattern, &run, false);
        if edge.len() < 2 {
            continue;
        }
        let fabric = doc.fabric(fabric_id).unwrap_or(&fallback);
        let piece_thickness = doc.fabric(pattern.fabric).map_or(0.4, |f| f.thickness);
        let lift = 0.5 * (piece_thickness + fabric.thickness) + CLOTH_GAP + gap;
        let rows: Vec<f32> = match shape {
            Shape::Binding { side } if side.abs() < 0.5 => {
                vec![-width, -width * 0.5, 0.0, width * 0.5, width]
            }
            Shape::Binding { .. } => vec![0.0, width * 0.5, width],
            // Round the tube and back to where it began, which is sewn to it.
            Shape::Piping { .. } => (0..=AROUND).map(|k| TAU * k as f32 / AROUND as f32).collect(),
        };
        let along_at = |k: usize| {
            let (before, after) = (edge[k.saturating_sub(1)].0, edge[(k + 1).min(edge.len() - 1)].0);
            (mesh.points[after as usize] - mesh.points[before as usize]).normalized()
        };
        // Into the piece: an outline walked forwards has it on its left. Asked once, in the middle of
        // the run, where no other edge is near enough to be mistaken for it.
        let mid = edge.len() / 2;
        let probe = mesh.points[edge[mid].0 as usize] + along_at(mid).perp() * 0.5;
        let left = geom::point_in_polygon(probe, &pattern.outline());
        // Each column's point on the flat piece and the way into the piece there.
        let mut ways: Vec<(Vec2, Vec2)> = Vec::with_capacity(edge.len());
        let anchors: Vec<Anchor> = (0..edge.len())
            .map(|k| {
                let (i, _) = edge[k];
                let here = mesh.points[i as usize];
                let inward = if left { along_at(k).perp() } else { -along_at(k).perp() };
                ways.push((here, inward));
                // A place a little way in, which says where "in" is in the room.
                let q = here + inward * width.max(mesh.spacing * 0.75);
                let inset =
                    fasten::triangle_at(mesh, q).map(|t| (t.map(|c| c + edge_first), weights(mesh, t, q)));
                Anchor { edge: i + edge_first, inset }
            })
            .collect();
        // Flat: x along it, cut as long as its share of the edge; y across it, or round the tube.
        let across = |row: f32| match shape {
            Shape::Piping { radius } => row * radius,
            // Cut as wide as it lies: from the fold, on the edge, it climbs off the piece to its first row,
            // and from there it lies flat.
            Shape::Binding { .. } => {
                let (first, rest) = (row.abs().min(width * 0.5), (row.abs() - width * 0.5).max(0.0));
                row.signum() * (first.hypot(lift) + rest) * f32::from(row != 0.0)
            }
        };
        let first = cloth.pos.len() as u32;
        let flat: Vec<Vec2> =
            edge.iter().flat_map(|&(_, s)| rows.iter().map(move |&r| v2(s * share, across(r)))).collect();
        let n = rows.len() as u32;
        let mut triangles = Vec::new();
        for c in 0..edge.len() as u32 - 1 {
            for r in 0..n - 1 {
                let (a, b) = (c * n + r, (c + 1) * n + r);
                triangles.push([a, b, b + 1]);
                triangles.push([a, b + 1, a + 1]);
            }
        }
        let first_triangle = cloth.triangles.len() as u32;
        let mut mass = vec![0.0f32; flat.len()];
        let density = fabric.weight.max(1.0) * 0.001;
        for t in &triangles {
            let [a, b, c] = t.map(|i| flat[i as usize]);
            let area = 0.5 * (b - a).cross(c - a).abs() * 1.0e-6;
            t.iter().for_each(|&i| mass[i as usize] += density * area / 3.0);
            cloth.triangles.push(t.map(|i| i + first));
        }
        let grain = grain(doc, id).unwrap_or(45.0);
        let bent_from = cloth.bend.len();
        links(cloth, first, &flat, &triangles, fabric, grain);
        pressed.push(bent_from..cloth.bend.len());
        for (k, &p) in flat.iter().enumerate() {
            cloth.pos.push(Vec3::ZERO);
            cloth.flat.push(p);
            cloth.held.friction.push(fabric.friction.clamp(0.0, 1.0));
            cloth.held.over.push((pattern.layer.max(0) as f32 * super::LAYER_GAP + gap) * 0.001);
            layer.push(pattern.layer);
            half.push(0.5 * (fabric.thickness + CLOTH_GAP) * 0.001);
            let m = mass[k];
            cloth.inv_mass.push(if m > 0.0 && !frozen { 1.0 / m } else { 0.0 });
        }
        if share != 1.0 {
            // Cut shorter or longer than its edge, it gathers the edge or lets it out, as an elastic does:
            // the edge's own length stops counting there.
            let pairs: Vec<(u32, u32)> = edge
                .windows(2)
                .map(|w| (w[0].0 + edge_first, w[1].0 + edge_first))
                .filter(|(a, b)| a != b)
                .collect();
            let strength = stretch_resistance(fabric, v2(1.0, 0.0).rotated(-grain.to_radians()));
            for &(a, b) in &pairs {
                cloth.draw_in(a, b, share, strength);
            }
            let gathered: std::collections::BTreeSet<(u32, u32)> =
                pairs.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
            cloth.stretch.retain(|l| !gathered.contains(&(l.a.min(l.b), l.a.max(l.b))));
        }
        let strip = Strip { id, first, rows, anchors, shape: shape.clone(), lift };
        // Its middle is sewn to the edge; a binding's far rows are held on the piece.
        let middle = strip.rows.iter().position(|&r| r == 0.0).unwrap_or(0);
        for (c, anchor) in strip.anchors.iter().enumerate() {
            cloth.held.seams.push((strip.at(c, middle) as u32, anchor.edge));
            let (here, inward) = ways[c];
            // The corners of the triangle a place of the piece is in, with how far each is from it.
            let held_at = |q: Vec2| -> Vec<(u32, f32)> {
                let t = fasten::triangle_at(mesh, q).unwrap_or([anchor.edge - edge_first; 3]);
                t.iter().map(|&k| (k + edge_first, mesh.points[k as usize].distance(q))).collect()
            };
            match shape {
                Shape::Piping { radius } => {
                    // The tube closed along its length, and its cord, which keeps it round.
                    cloth.held.seams.push((strip.at(c, AROUND) as u32, strip.at(c, 0) as u32));
                    for r in 0..AROUND / 2 {
                        let (a, b) = (strip.at(c, r) as u32, strip.at(c, r + AROUND / 2) as u32);
                        let rest = 2.0 * radius * 0.001;
                        cloth.stretch.push(Link { a, b, rest, compliance: stretch_compliance(100.0) });
                    }
                    // Its flange, sewn into the seam, keeps the cord out beyond the edge: the far side of
                    // the tube stays as far from the piece's points as it would be in the piece's plane.
                    let far = strip.at(c, AROUND / 2) as u32;
                    let beyond = here - inward * (2.0 * radius);
                    let inside = here + inward * width.max(mesh.spacing * 0.75);
                    for (corner, _) in held_at(inside) {
                        let rest = mesh.points[(corner - edge_first) as usize].distance(beyond) * 0.001;
                        cloth.stretch.push(Link {
                            a: far,
                            b: corner,
                            rest,
                            compliance: stretch_compliance(100.0),
                        });
                    }
                }
                Shape::Binding { .. } => {
                    // Every row but the fold is stitched and pressed down on the piece, as far in as it is.
                    for r in (0..strip.rows.len()).filter(|&r| strip.rows[r] != 0.0) {
                        let q = here + inward * strip.rows[r].abs();
                        for (corner, apart) in held_at(q) {
                            // As far as that corner is from where the row lies, and as far off the piece as
                            // the two thicknesses and the gap: no further (a tack), and no nearer (a link).
                            let apart = apart.hypot(lift) * 0.001;
                            let point = strip.at(c, r) as u32;
                            cloth.held.tacks.push((point, Tied::Point(corner), apart));
                            let compliance = stretch_compliance(60.0);
                            cloth.stretch.push(Link { a: point, b: corner, rest: apart, compliance });
                        }
                    }
                }
            }
        }
        cloth.pieces.push(Piece {
            pattern: id,
            fabric: fabric_id,
            first_point: first,
            point_count: strip.points() as u32,
            first_triangle,
            triangle_count: triangles.len() as u32,
        });
        cloth.strips.push(strip);
    }
    let all = cloth.strips.clone();
    for strip in &all {
        place(cloth, strip);
    }
    for range in pressed {
        for k in range {
            let Link { a, b, .. } = cloth.bend[k];
            cloth.bend[k].rest = cloth.pos[a as usize].distance(cloth.pos[b as usize]);
        }
    }
}

/// Stretch links along every side of the strip's triangles and bend links across those two share,
/// as a piece of its fabric has them.
fn links(cloth: &mut Cloth, first: u32, flat: &[Vec2], triangles: &[[u32; 3]], fabric: &Fabric, grain: f32) {
    let mut sides: Vec<(u32, u32, u32)> = Vec::with_capacity(triangles.len() * 3);
    for t in triangles {
        for k in 0..3 {
            let (a, b, far) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            sides.push((a.min(b), a.max(b), far));
        }
    }
    sides.sort_unstable();
    let mut i = 0;
    while i < sides.len() {
        let (a, b, far) = sides[i];
        let along = flat[b as usize] - flat[a as usize];
        let threads = along.rotated(-grain.to_radians());
        cloth.stretch.push(Link {
            a: a + first,
            b: b + first,
            rest: along.length() * 0.001,
            compliance: stretch_compliance(stretch_resistance(fabric, threads)),
        });
        if i + 1 < sides.len() && sides[i + 1].0 == a && sides[i + 1].1 == b {
            let other = sides[i + 1].2;
            let d = threads.normalized();
            let resistance = fabric.bend_weft * d.y * d.y + fabric.bend_warp * d.x * d.x;
            cloth.bend.push(Link {
                a: far + first,
                b: other + first,
                rest: flat[far as usize].distance(flat[other as usize]) * 0.001,
                compliance: bend_compliance(resistance),
            });
            i += 1;
        }
        i += 1;
    }
}

/// Lays a strip on its piece as the piece is now: still, sewn to its edge, round it or on its side.
pub(super) fn place(cloth: &mut Cloth, strip: &Strip) {
    let normals = cloth.normals();
    for (c, anchor) in strip.anchors.iter().enumerate() {
        let p = cloth.pos[anchor.edge as usize];
        let n = normals[anchor.edge as usize];
        // Into the piece, in the room: towards where the far rows are held, or across the normal.
        let inward = anchor
            .inset
            .map(|(corners, w)| {
                (0..3).fold(Vec3::ZERO, |sum, k| sum + cloth.pos[corners[k] as usize] * w[k]) - p
            })
            .filter(|d| d.length() > 1e-6)
            .map(|d| (d - n * d.dot(n)).normalized());
        let inward = inward.unwrap_or_else(|| {
            // Away from the next point of the edge, turned about the normal.
            let next = strip.anchors.get(c + 1).or(strip.anchors.get(c.wrapping_sub(1))).map(|a| a.edge);
            let along = next.map_or(Vec3::X, |e| cloth.pos[e as usize] - p);
            n.cross(along).normalized()
        });
        let lift = strip.lift * 0.001;
        for (r, &row) in strip.rows.iter().enumerate() {
            let at = match strip.shape {
                Shape::Binding { side } => {
                    let (s, a) = if side == 0.0 { (row.signum(), row.abs()) } else { (side, row) };
                    // The fold lies on the edge, the rest off the piece.
                    if row == 0.0 {
                        p
                    } else {
                        p + inward * (a * 0.001) + n * (s * lift)
                    }
                }
                Shape::Piping { radius } => {
                    // Round a cord just beyond the edge, starting at the edge.
                    let r = radius * 0.001;
                    let centre = p - inward * r;
                    let (sin, cos) = row.sin_cos();
                    centre + inward * (r * cos) + n * (r * sin)
                }
            };
            let i = strip.at(c, r);
            cloth.pos[i] = at;
            if let Some(q) = cloth.prev.get_mut(i) {
                *q = at;
            }
            if let Some(v) = cloth.vel.get_mut(i) {
                *v = Vec3::ZERO;
            }
        }
    }
}

/// Whether two strips are cut alike, so that one can take the other's place.
pub(super) fn alike(a: &Strip, b: &Strip) -> bool {
    a.id == b.id && a.rows == b.rows && a.anchors == b.anchors && a.first == b.first
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::doc::{rectangle_points, Cutting, Pattern, Placement, Point};
    use cc_core::trims::Binding;

    /// A rectangle with a binding on its bottom edge, cut at an angle to the warp.
    fn bound(grain: f32) -> (Document, Cloth) {
        let mut doc = Document::new();
        doc.sim.particle_distance = 20.0;
        let fabric = doc.fabrics[0].id;
        let points: Vec<Point> = rectangle_points(200.0, 300.0)
            .into_iter()
            .map(|p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
            .collect();
        let (edge, id) = (points[0].id, doc.new_id());
        let placement = Placement { origin: cc_core::math::v3(0.0, 1100.0, 700.0), ..Placement::default() };
        doc.patterns.push(Pattern {
            id,
            name: "Piece".into(),
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric,
            placement,
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: Cutting::default(),
            inner: Vec::new(),
        });
        doc.trims.bindings.push(Binding {
            id: 99,
            name: String::new(),
            run: Run::edge(id, edge),
            cover: Cover::Both,
            width: 10.0,
            fabric,
            fineness: 5.0,
            stitch: None,
            active: true,
            frozen: false,
            length: 1.0,
            grain,
            gap: 0.0,
        });
        let cloth = Cloth::build(&doc).unwrap();
        (doc, cloth)
    }

    /// How hard the strip's links along its length are to stretch: the least compliant of them.
    fn along(cloth: &Cloth) -> f32 {
        let s = &cloth.strips[0];
        let n = s.rows.len() as u32;
        let lengthwise = |l: &&Link| l.a >= s.first && l.b >= s.first && (l.b - l.a) == n;
        cloth.stretch.iter().filter(lengthwise).map(|l| l.compliance).fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn a_strip_cut_along_the_warp_stretches_less_along_its_length_than_one_on_the_bias() {
        let ((doc, warp), (_, bias)) = (bound(0.0), bound(45.0));
        assert!(along(&warp) < along(&bias) * 0.5, "{} {}", along(&warp), along(&bias));
        // Repackshot's simulator has the warp along its length too, a quarter turn from a piece's.
        assert_eq!(grain(&doc, 99), Some(90.0));
        assert_eq!(warp.pieces.last().map(|p| p.pattern), Some(99));
    }
}
