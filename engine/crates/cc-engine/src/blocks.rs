//! Garment blocks: complete starting garments drafted from the mannequin's measurements, with
//! their seams sewn and their pieces already arranged around the body.
//!
//! These are original drafts, simple on purpose: a block is where a design starts, not where it
//! ends. Every piece is drawn as seen from the outside of the garment.

use cc_core::doc::{Document, EdgeRef, Fabric, Id, Pattern, Placement, Point, Seam};
use cc_core::geom;
use cc_core::math::{v2, v3, Frame, Vec2, Vec3};
use cc_sim::body::Landmarks;

/// One corner of an outline being drafted, and the curve points on the way to the next corner.
type Corner = (Vec2, Vec<Vec2>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    TShirt,
    Skirt,
    Dress,
    Trousers,
}

impl Block {
    pub const ALL: [Block; 4] = [Block::TShirt, Block::Skirt, Block::Dress, Block::Trousers];

    pub fn key(self) -> &'static str {
        match self {
            Block::TShirt => "t-shirt",
            Block::Skirt => "skirt",
            Block::Dress => "dress",
            Block::Trousers => "trousers",
        }
    }

    pub fn from_key(key: &str) -> Option<Block> {
        Block::ALL.into_iter().find(|b| b.key() == key)
    }

    /// English and Spanish names.
    pub fn name(self) -> (&'static str, &'static str) {
        match self {
            Block::TShirt => ("T-shirt", "Camiseta"),
            Block::Skirt => ("Skirt", "Falda"),
            Block::Dress => ("Dress", "Vestido"),
            Block::Trousers => ("Trousers", "Pantalón"),
        }
    }
}

/// What a block added to the document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Added {
    pub patterns: Vec<Id>,
    pub seams: Vec<Id>,
}

struct Draft<'a> {
    doc: &'a mut Document,
    fabric: Id,
    added: Added,
}

impl Draft<'_> {
    /// Adds a pattern whose outline is given around the origin, counter-clockwise. Returns its id
    /// and the ids of its corner points, which name its edges.
    fn pattern(
        &mut self,
        name: &str,
        corners: &[Corner],
        table: Vec2,
        placement: Placement,
    ) -> (Id, Vec<Id>) {
        let points: Vec<Point> = corners
            .iter()
            .map(|(p, curve)| Point { id: self.doc.new_id(), p: *p, curve: curve.clone(), bezier: false })
            .collect();
        let ids = points.iter().map(|p| p.id).collect();
        let id = self.doc.new_id();
        self.doc.patterns.push(Pattern {
            id,
            name: name.to_string(),
            points,
            position: table,
            rotation: 0.0,
            fabric: self.fabric,
            placement,
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: cc_core::doc::Cutting::default(),
            inner: Vec::new(),
        });
        self.added.patterns.push(id);
        (id, ids)
    }

    fn sew(&mut self, a: (Id, Id), b: (Id, Id)) {
        let id = self.doc.new_id();
        self.doc.seams.push(Seam::whole(
            id,
            EdgeRef { pattern: a.0, point: a.1 },
            EdgeRef { pattern: b.0, point: b.1 },
            false,
        ));
        self.added.seams.push(id);
    }
}

/// A placement whose axes are given: `y` is where the pattern's up points, `z` its outside.
pub(crate) fn placement_from_axes(origin: Vec3, y: Vec3, z: Vec3, radius: f32) -> Placement {
    let y = y.normalized();
    let z = (z - y * z.dot(y)).normalized();
    let frame = Frame { origin, x: y.cross(z), y, z };
    let (yaw, pitch, roll) = frame.euler_deg();
    Placement { origin, yaw, pitch, roll, radius }
}

/// The curve points of an edge mirrored left to right, in the order the mirrored edge runs.
fn mirrored(curve: &[Vec2]) -> Vec<Vec2> {
    curve.iter().rev().map(|p| v2(-p.x, p.y)).collect()
}

/// Where the next block goes on the pattern table: to the right of everything already there.
fn table_start(doc: &Document) -> f32 {
    doc.patterns
        .iter()
        .map(|p| {
            let (_, hi) = p.bounds();
            p.position.x + hi.x.abs().max(hi.y.abs())
        })
        .fold(0.0f32, f32::max)
        + if doc.patterns.is_empty() { 0.0 } else { 120.0 }
}

/// The fabric new pieces are cut from: the one named, or the document's first.
fn fabric_for(doc: &mut Document, fabric: Option<Id>) -> Id {
    if let Some(id) = fabric.filter(|&id| doc.fabric(id).is_some()) {
        return id;
    }
    if let Some(f) = doc.fabrics.first() {
        return f.id;
    }
    let id = doc.new_id();
    doc.fabrics.push(Fabric::new(id, "Cotton"));
    id
}

/// How far in front of and behind the body's axis flat pieces start, clear of bust and seat.
fn clearances(lm: &Landmarks) -> (f32, f32) {
    (lm.front + 55.0, lm.back + 70.0)
}

/// Adds a block to the document.
pub fn add_block(doc: &mut Document, lm: &Landmarks, block: Block, fabric: Option<Id>) -> Added {
    let fabric = fabric_for(doc, fabric);
    let mut draft = Draft { doc, fabric, added: Added::default() };
    match block {
        Block::TShirt => tshirt(&mut draft, lm),
        Block::Skirt => skirt(&mut draft, lm),
        Block::Dress => dress(&mut draft, lm),
        Block::Trousers => trousers(&mut draft, lm),
    }
    draft.added
}

/// A bodice panel (front or back) and the placement of its origin. Shared by the T-shirt and the dress.
struct Bodice {
    corners: Vec<Corner>,
    /// Height of the panel and the world height of its hem.
    height: f32,
    half_width: f32,
}

/// Corner order: hem left, hem right, underarm right, shoulder tip right, neck right, neck left,
/// shoulder tip left, underarm left. Edges: 0 hem, 1 side right, 2 armhole right, 3 shoulder
/// right, 4 neck, 5 shoulder left, 6 armhole left, 7 side left.
fn bodice(lm: &Landmarks, front: bool, hem_world: f32, half_hem: f32, sleeveless: bool) -> Bodice {
    let h = lm.height;
    let top_world = lm.neck_y - 0.003 * h;
    let height = top_world - hem_world;
    let chest = lm.bust.x.max(lm.hip.x * 0.92);
    // A quarter of the chest girth plus ease, measured flat.
    let girth = geom::ellipse_circumference(lm.bust.x, lm.bust.y) + 2.0 * lm.bust.y * 0.35;
    let w = (girth * 0.25 + if sleeveless { 18.0 } else { 34.0 }).max(chest + 20.0);
    let neck_w = lm.neck_radius * 1.35 + if sleeveless { 34.0 } else { 22.0 };
    let neck_d = if front { 0.05 * h } else { 0.012 * h } + if sleeveless && front { 0.02 * h } else { 0.0 };
    let tip_x = if sleeveless { lm.shoulder.x - 0.028 * h } else { lm.shoulder.x + 0.012 * h };
    let drop = if sleeveless { 0.024 * h } else { 0.03 * h };
    let underarm = (lm.armpit_y - if sleeveless { 0.022 * h } else { 0.035 * h }) - hem_world;
    let tip_y = height - drop;
    let depth = tip_y - underarm;
    let scoop = if front { [tip_x - 6.0, tip_x - 11.0] } else { [tip_x + 2.0, tip_x - 3.0] };
    let armhole =
        vec![v2(scoop[0] + (w - tip_x) * 0.22, underarm + 0.2 * depth), v2(scoop[1], underarm + 0.6 * depth)];
    let neck = vec![
        v2(neck_w * 0.72, height - neck_d * 0.78),
        v2(0.0, height - neck_d),
        v2(-neck_w * 0.72, height - neck_d * 0.78),
    ];
    let mid = v2(0.0, height * 0.5);
    let c = |x: f32, y: f32| v2(x, y) - mid;
    let shift = |curve: &[Vec2]| curve.iter().map(|&p| p - mid).collect::<Vec<_>>();
    let corners = vec![
        (c(-half_hem, 0.0), vec![]),
        (c(half_hem, 0.0), vec![]),
        (c(w, underarm), shift(&armhole)),
        (c(tip_x, tip_y), vec![]),
        (c(neck_w, height), shift(&neck)),
        (c(-neck_w, height), vec![]),
        (c(-tip_x, tip_y), shift(&mirrored(&armhole))),
        (c(-w, underarm), vec![]),
    ];
    Bodice { corners, height, half_width: w.max(half_hem) }
}

/// Front and back placements for a panel of the given half width whose centre is at `centre_y`.
fn front_back(lm: &Landmarks, centre_y: f32, half_width: f32) -> (Placement, Placement) {
    let (front_z, back_z) = clearances(lm);
    let radius = half_width * 0.95;
    (
        Placement { origin: v3(0.0, centre_y, front_z), yaw: 0.0, pitch: 0.0, roll: 0.0, radius },
        Placement { origin: v3(0.0, centre_y, -back_z), yaw: 180.0, pitch: 0.0, roll: 0.0, radius },
    )
}

fn tshirt(d: &mut Draft<'_>, lm: &Landmarks) {
    let h = lm.height;
    let hem_world = lm.hip_y - 0.006 * h;
    let hem_half = (geom::ellipse_circumference(lm.hip.x, lm.hip.y) * 0.25 + 30.0).max(lm.hip.x + 25.0);
    let front = bodice(lm, true, hem_world, hem_half, false);
    let back = bodice(lm, false, hem_world, hem_half, false);
    let x0 = table_start(d.doc);
    let w = front.half_width;
    let centre_y = hem_world + front.height * 0.5;
    let (pf, pb) = front_back(lm, centre_y, w);
    let (fid, f) = d.pattern("Front", &front.corners, v2(x0 + w, 0.0), pf);
    let (bid, b) = d.pattern("Back", &back.corners, v2(x0 + 3.0 * w + 80.0, 0.0), pb);
    // Side seams and shoulders. Seen from outside, the wearer's left is on the front's right
    // and on the back's left.
    d.sew((fid, f[1]), (bid, b[7]));
    d.sew((fid, f[7]), (bid, b[1]));
    d.sew((fid, f[3]), (bid, b[5]));
    d.sew((fid, f[5]), (bid, b[3]));

    // Sleeves: as wide as the upper arm with ease, their cap as long as the armhole it is sewn to.
    let pattern = |d: &Draft<'_>, id: Id| d.doc.pattern(id).cloned();
    let armhole_len = |d: &Draft<'_>, id: Id, edge: usize| {
        pattern(d, id).map_or(200.0, |p| geom::polyline_length(&p.edge_polyline(edge)))
    };
    let around = armhole_len(d, fid, 2) + armhole_len(d, bid, 6);
    let half_cap = around * 0.5 / 1.035;
    let bicep = (std::f32::consts::PI * lm.upper_arm_radius * 1.38).min(half_cap * 0.93);
    let cap = (half_cap * half_cap - bicep * bicep).max(900.0).sqrt();
    let under = 0.22 * lm.arm_length;
    let cuff = bicep * 0.92;
    let total = under + cap;
    let base = -total * 0.5;
    let cap_right =
        vec![v2(bicep * 0.63, base + under + cap * 0.36), v2(bicep * 0.26, base + under + cap * 0.88)];
    let sleeve: Vec<Corner> = vec![
        (v2(-cuff, base), vec![]),
        (v2(cuff, base), vec![]),
        (v2(bicep, base + under), cap_right.clone()),
        (v2(0.0, base + total), mirrored(&cap_right)),
        (v2(-bicep, base + under), vec![]),
    ];
    let radius = bicep / std::f32::consts::PI * 1.25;
    for side in [1.0f32, -1.0] {
        let dir = v3(lm.arm_dir.x * side, lm.arm_dir.y, lm.arm_dir.z);
        let shoulder = v3(lm.shoulder.x * side, lm.shoulder.y, lm.shoulder.z);
        // The sleeve's centre line runs along the top of the arm; its outside faces up and away.
        let out = (Vec3::Y - dir * Vec3::Y.dot(dir)).normalized();
        let origin = shoulder + dir * (0.006 * h + total * 0.5) + out * radius;
        let placement = placement_from_axes(origin, -dir, out, radius);
        let name = if side > 0.0 { "Left sleeve" } else { "Right sleeve" };
        let table = v2(x0 + 4.0 * w + 160.0 + if side > 0.0 { bicep } else { 3.0 * bicep + 80.0 }, 0.0);
        let (sid, s) = d.pattern(name, &sleeve, table, placement);
        d.sew((sid, s[1]), (sid, s[4]));
        if side > 0.0 {
            // Left sleeve: its right half (seen from outside) lies towards the back.
            d.sew((sid, s[3]), (fid, f[2]));
            d.sew((sid, s[2]), (bid, b[6]));
        } else {
            d.sew((sid, s[2]), (fid, f[6]));
            d.sew((sid, s[3]), (bid, b[2]));
        }
    }
}

fn skirt(d: &mut Draft<'_>, lm: &Landmarks) {
    let h = lm.height;
    let length = 0.3 * h;
    let waist_world = lm.waist_y + 0.004 * h;
    // The waist is cut to lie on the body with a finger of ease; the hips below hold the skirt up.
    let waist_half = geom::ellipse_circumference(lm.waist.x, lm.waist.y) * 0.25 * 1.03;
    let hip_half = geom::ellipse_circumference(lm.hip.x, lm.hip.y) * 0.25 + 22.0;
    let hem_half = hip_half + length * 0.16;
    let hip_drop = waist_world - lm.hip_y;
    let mid = v2(0.0, -length * 0.5);
    let c = |x: f32, y: f32| v2(x, y) - mid;
    // Corner order: hem left, hem right, waist right, waist left. The sides curve out over the hip.
    let corners: Vec<Corner> = vec![
        (c(-hem_half, -length), vec![]),
        (c(hem_half, -length), vec![c(hip_half + 3.0, -hip_drop)]),
        (c(waist_half, 0.0), vec![c(0.0, -0.006 * h)]),
        (c(-waist_half, 0.0), vec![c(-hip_half - 3.0, -hip_drop)]),
    ];
    let x0 = table_start(d.doc);
    let centre_y = waist_world - length * 0.5;
    let (pf, pb) = front_back(lm, centre_y, hem_half);
    let (fid, f) = d.pattern("Skirt front", &corners, v2(x0 + hem_half, 0.0), pf);
    let (bid, b) = d.pattern("Skirt back", &corners, v2(x0 + 3.0 * hem_half + 80.0, 0.0), pb);
    d.sew((fid, f[1]), (bid, b[3]));
    d.sew((fid, f[3]), (bid, b[1]));
}

fn dress(d: &mut Draft<'_>, lm: &Landmarks) {
    let h = lm.height;
    let hem_world = lm.crotch_y - 0.11 * h;
    let hip_half = geom::ellipse_circumference(lm.hip.x, lm.hip.y) * 0.25 + 30.0;
    let hem_half = hip_half + (lm.hip_y - hem_world) * 0.2;
    let front = bodice(lm, true, hem_world, hem_half, true);
    let back = bodice(lm, false, hem_world, hem_half, true);
    let x0 = table_start(d.doc);
    let w = front.half_width;
    let centre_y = hem_world + front.height * 0.5;
    let (pf, pb) = front_back(lm, centre_y, w);
    let (fid, f) = d.pattern("Dress front", &front.corners, v2(x0 + w, 0.0), pf);
    let (bid, b) = d.pattern("Dress back", &back.corners, v2(x0 + 3.0 * w + 80.0, 0.0), pb);
    d.sew((fid, f[1]), (bid, b[7]));
    d.sew((fid, f[7]), (bid, b[1]));
    d.sew((fid, f[3]), (bid, b[5]));
    d.sew((fid, f[5]), (bid, b[3]));
}

fn trousers(d: &mut Draft<'_>, lm: &Landmarks) {
    let h = lm.height;
    let waist_world = lm.waist_y - 0.012 * h;
    let hem_world = lm.ankle.y + 0.03 * h;
    let rise = waist_world - (lm.crotch_y - 0.012 * h);
    let length = waist_world - hem_world;
    let hip_q = geom::ellipse_circumference(lm.hip.x, lm.hip.y) * 0.25 + 18.0;
    let waist_q = geom::ellipse_circumference(lm.waist.x, lm.waist.y) * 0.25 * 1.03;
    let hem_half = lm.thigh_radius * 1.25;
    let knee_half = lm.thigh_radius * 1.45;
    let knee_y = -(waist_world - 0.285 * h);
    let x0 = table_start(d.doc);
    let mut pieces: Vec<(Id, Vec<Id>)> = Vec::new();
    // Four leg panels: front and back of each leg. Each is drawn for the wearer's left leg (as
    // seen from outside) and mirrored for the right. Corner order of a left-front panel: hem
    // inside, hem outside, waist outside, waist centre, crotch point.
    for (index, (front, side)) in
        [(true, 1.0f32), (true, -1.0), (false, 1.0), (false, -1.0)].into_iter().enumerate()
    {
        let ext = if front { hip_q * 0.24 } else { hip_q * 0.46 };
        let centre_x = lm.leg_top.x.max(hem_half * 0.9);
        // x measured from the garment's centre line towards the wearer's left.
        let waist_centre = v2(if front { 6.0 } else { 14.0 }, if front { -8.0 } else { 12.0 });
        let waist_out = v2(waist_centre.x + waist_q, 0.0);
        let crotch = v2(-ext, -rise);
        let hip_out = v2(hip_q, -(waist_world - lm.hip_y));
        let outline: Vec<Corner> = vec![
            (v2(centre_x - hem_half, -length), vec![]),
            (v2(centre_x + hem_half, -length), vec![v2(centre_x + knee_half, knee_y), hip_out]),
            (waist_out, vec![]),
            (waist_centre, vec![v2(0.0, -rise * 0.55), v2(-ext * 0.35, -rise * 0.9)]),
            (crotch, vec![v2(centre_x - knee_half, knee_y)]),
        ];
        // A front panel of the left leg has the garment's left on its right; everything else is
        // a mirror image of it, so that every piece is drawn from the outside.
        let flip = (front && side < 0.0) || (!front && side > 0.0);
        // Each panel is drawn around its own leg's centre line, so that it can be wrapped
        // around that leg: its two long edges then meet the other panel's at the inside and the
        // outside of the leg.
        let mid = v2(centre_x, -length * 0.5);
        let corners: Vec<Corner> = if flip {
            let n = outline.len();
            (0..n)
                .map(|k| {
                    // Mirroring reverses the order of travel: walk the corners backwards and give
                    // each the (reversed) curve of the edge that used to arrive at it.
                    let src = &outline[(n - k) % n];
                    let arriving = &outline[(2 * n - k - 1) % n];
                    let p = src.0 - mid;
                    (
                        v2(-p.x, p.y),
                        arriving.1.iter().rev().map(|q| v2(-(q.x - mid.x), q.y - mid.y)).collect(),
                    )
                })
                .collect()
        } else {
            outline.iter().map(|(p, c)| (*p - mid, c.iter().map(|&q| q - mid).collect())).collect()
        };
        // Half a turn round the leg at the panel's widest, with a little room.
        let width = hip_q + ext;
        let radius = width / std::f32::consts::PI * 1.08;
        let leg_x = side * centre_x;
        let placement = if front {
            Placement {
                origin: v3(leg_x, waist_world + mid.y, radius + 12.0),
                yaw: 0.0,
                pitch: 0.0,
                roll: 0.0,
                radius,
            }
        } else {
            Placement {
                origin: v3(leg_x, waist_world + mid.y, -radius - 12.0),
                yaw: 180.0,
                pitch: 0.0,
                roll: 0.0,
                radius,
            }
        };
        let name = format!(
            "{} {}",
            if side > 0.0 { "Left" } else { "Right" },
            if front { "front leg" } else { "back leg" }
        );
        let table = v2(x0 + hip_q + index as f32 * (2.0 * hip_q + 140.0), 0.0);
        pieces.push(d.pattern(&name, &corners, table, placement));
    }
    // Edge names by the corner each starts at. Unmirrored: 0 hem, 1 outseam, 2 waist, 3 crotch
    // curve, 4 inseam. Mirrored panels run the other way: 0 inseam, 1 crotch curve, 2 waist,
    // 3 outseam, 4 hem... expressed through `edge`.
    let edge = |piece: usize, name: usize| -> (Id, Id) {
        let (id, pts) = &pieces[piece];
        let mirrored = piece == 1 || piece == 2;
        let n = pts.len();
        // In a mirrored panel, the edge that was `name` (corner name -> name+1) now starts at
        // the corner that was name+1.
        let start = if mirrored { (n - (name + 1) % n) % n } else { name };
        (*id, pts[start])
    };
    let (lf, rf, lb, rb) = (0, 1, 2, 3);
    d.sew(edge(lf, 1), edge(lb, 1)); // left outseam
    d.sew(edge(rf, 1), edge(rb, 1));
    d.sew(edge(lf, 4), edge(lb, 4)); // left inseam
    d.sew(edge(rf, 4), edge(rb, 4));
    d.sew(edge(lf, 3), edge(rf, 3)); // front crotch
    d.sew(edge(lb, 3), edge(rb, 3)); // back crotch
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::doc::{Avatar, Body};
    use cc_sim::mesh::mesh_document;

    fn landmarks(body: Body) -> Landmarks {
        cc_sim::human::build(&Avatar::preset(body)).1
    }

    #[test]
    fn every_block_is_a_valid_garment() {
        for body in [Body::Female, Body::Male] {
            let lm = landmarks(body);
            for block in Block::ALL {
                let mut doc = Document::new();
                let added = add_block(&mut doc, &lm, block, None);
                assert!(!added.patterns.is_empty() && !added.seams.is_empty(), "{block:?}");
                for p in &doc.patterns {
                    assert!(p.problems().is_empty(), "{block:?} {}: {:?}", p.name, p.problems());
                    assert!(geom::signed_area(&p.outline()) > 0.0, "{block:?} {} runs clockwise", p.name);
                }
                // It survives a save and reopen, which checks every reference and rule.
                let text = cc_core::project::write(&doc);
                assert_eq!(cc_core::project::read(&text).as_ref(), Ok(&doc), "{block:?}");
                mesh_document(&doc).unwrap_or_else(|e| panic!("{block:?} does not mesh: {e}"));
            }
        }
    }

    #[test]
    fn sewn_edges_are_about_the_same_length() {
        let lm = landmarks(Body::Female);
        for block in Block::ALL {
            let mut doc = Document::new();
            add_block(&mut doc, &lm, block, None);
            for s in &doc.seams {
                let (a, b) = (doc.edge_length(s.a).unwrap(), doc.edge_length(s.b).unwrap());
                let ratio = a.max(b) / a.min(b);
                assert!(ratio < 1.12, "{block:?}: a seam joins {a} mm to {b} mm");
            }
        }
    }

    #[test]
    fn a_second_block_lands_beside_the_first() {
        let lm = landmarks(Body::Female);
        let mut doc = Document::new();
        add_block(&mut doc, &lm, Block::TShirt, None);
        let right_edge = doc.patterns.iter().map(|p| p.position.x + p.bounds().1.x).fold(0.0, f32::max);
        let added = add_block(&mut doc, &lm, Block::Skirt, None);
        let first = doc.pattern(added.patterns[0]).unwrap();
        assert!(
            first.position.x + first.bounds().0.x > right_edge,
            "the skirt overlaps the shirt on the table"
        );
    }
}
