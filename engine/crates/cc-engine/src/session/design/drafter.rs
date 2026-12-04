//! Blocks drafted from measurements: the pieces a pattern maker starts from, each from a table of values
//! that is kept, so that another value drafts them again where they are.
//!
//! These are original drafts in the manner of flat pattern books, whose steps are nobody's: widths are
//! quarters of girths, darts take up what the girths differ by.

use super::super::Session;
use super::refused;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::design::{Drafted, MAX_BLOCKS};
use cc_core::doc::{Cutting, EdgeRef, Id, Inner, Pattern, Placement, Point, Seam};
use cc_core::figure::detail_index;
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, v3, Vec2};
use cc_core::production::{Graded, Rule, Size, SizeGroup, MAX_GROUPS, MAX_SIZES};
use cc_sim::body::Landmarks;
use std::collections::BTreeMap;

pub const BLOCKS: &[&str] = &["bodice", "sleeve", "skirt", "trousers", "collar", "waistband"];

const TITLES: [(&str, &str); 6] = [
    ("Bodice with darts", "Cuerpo con pinzas"),
    ("Set-in sleeve", "Manga montada"),
    ("Skirt with darts", "Falda con pinzas"),
    ("Trousers with darts", "Pantalón con pinzas"),
    ("Shirt collar", "Cuello camisero"),
    ("Waistband", "Cinturilla"),
];

/// Something a block is drafted from.
struct Value {
    key: &'static str,
    name: (&'static str, &'static str),
    limits: (f32, f32),
    /// The blocks that use it, by number.
    of: &'static [usize],
    /// Read on the mannequin; otherwise a choice of the person's.
    body: bool,
    /// When it is not given, or the body does not tell.
    start: f32,
}

const fn body(
    key: &'static str,
    en: &'static str,
    es: &'static str,
    limits: (f32, f32),
    of: &'static [usize],
    start: f32,
) -> Value {
    Value { key, name: (en, es), limits, of, body: true, start }
}

const fn own(
    key: &'static str,
    en: &'static str,
    es: &'static str,
    limits: (f32, f32),
    of: &'static [usize],
    start: f32,
) -> Value {
    Value { key, name: (en, es), limits, of, body: false, start }
}

const VALUES: &[Value] = &[
    body("bust", "Bust", "Pecho", (400.0, 1800.0), &[0, 1], 880.0),
    body("waist", "Waist", "Cintura", (350.0, 1800.0), &[0, 2, 3, 5], 700.0),
    body("hip", "Hip", "Cadera", (450.0, 1900.0), &[2, 3], 960.0),
    body("neck", "Neck", "Cuello", (200.0, 650.0), &[0, 4], 350.0),
    body("shoulders", "Shoulder to shoulder", "De hombro a hombro", (220.0, 650.0), &[0], 390.0),
    body("back", "Centre back neck to waist", "Talle espalda", (220.0, 620.0), &[0], 410.0),
    body("armhole-depth", "Nape to armpit level", "De la nuca a la sisa", (100.0, 350.0), &[0], 205.0),
    body("apex", "Apex to apex", "Entre ápices del pecho", (60.0, 400.0), &[0], 185.0),
    body(
        "front-longer",
        "Front longer than back",
        "Delantero más largo que espalda",
        (0.0, 120.0),
        &[0],
        30.0,
    ),
    body("armhole", "Armhole", "Contorno de sisa", (250.0, 900.0), &[1], 430.0),
    body("upper-arm", "Upper arm", "Brazo", (150.0, 650.0), &[1], 280.0),
    body("arm", "Arm length", "Largo de brazo", (100.0, 900.0), &[1], 580.0),
    body("wrist", "Wrist", "Muñeca", (100.0, 350.0), &[1], 160.0),
    body("hip-depth", "Waist to hip", "De la cintura a la cadera", (80.0, 400.0), &[2, 3], 200.0),
    body("rise", "Waist to crotch", "De la cintura al tiro", (150.0, 500.0), &[3], 270.0),
    body("inseam", "Inseam", "Entrepierna", (50.0, 1200.0), &[3], 780.0),
    body("thigh", "Thigh", "Muslo", (300.0, 1100.0), &[3], 560.0),
    body("knee", "Knee", "Rodilla", (200.0, 800.0), &[3], 380.0),
    own("length", "Length", "Largo", (80.0, 1500.0), &[2], 560.0),
    own(
        "sleeve-share",
        "Sleeve length, % of the arm",
        "Largo de manga, % del brazo",
        (12.0, 110.0),
        &[1],
        100.0,
    ),
    own("hem", "Width round the hem", "Contorno del bajo", (150.0, 1200.0), &[3], 400.0),
    own("ease", "Ease at the widest", "Holgura en lo más ancho", (-100.0, 400.0), &[0, 1, 2, 3], 60.0),
    own("waist-ease", "Ease at the waist", "Holgura en la cintura", (-50.0, 400.0), &[0, 2, 3, 5], 20.0),
    own("cap-ease", "Ease of the cap, %", "Embebido de la copa, %", (0.0, 15.0), &[1], 4.0),
    own("wrist-ease", "Ease at the wrist", "Holgura en la muñeca", (0.0, 300.0), &[1], 50.0),
    own("flare", "Flare at each side of the hem", "Vuelo a cada lado del bajo", (-80.0, 400.0), &[2], 20.0),
    own(
        "side-share",
        "Shaping at the side seam, %",
        "Entalle en el costado, %",
        (0.0, 100.0),
        &[0, 2, 3],
        40.0,
    ),
    own(
        "bust-dart",
        "Bust dart at the side (0 no, 1 yes)",
        "Pinza de pecho en el costado (0 no, 1 sí)",
        (0.0, 1.0),
        &[0],
        1.0,
    ),
    own(
        "darts",
        "Waist darts on each half (0 to 2)",
        "Pinzas de cintura por mitad (0 a 2)",
        (0.0, 2.0),
        &[0, 2, 3],
        1.0,
    ),
    own(
        "pair",
        "Left and right (0 only the left)",
        "Izquierda y derecha (0 solo la izquierda)",
        (0.0, 1.0),
        &[1],
        1.0,
    ),
    own(
        "join",
        "Sew to what it belongs to (0 no, 1 yes)",
        "Coser a lo que le corresponde (0 no, 1 sí)",
        (0.0, 1.0),
        &[1, 4, 5],
        1.0,
    ),
    own("stand", "Height of the stand", "Alto del pie", (10.0, 80.0), &[4], 30.0),
    own("fall", "Height of the fall", "Alto de la caída", (20.0, 150.0), &[4], 45.0),
    own("point", "Length of the point", "Largo de la punta", (0.0, 120.0), &[4], 25.0),
    own("height", "Finished height", "Alto terminado", (10.0, 200.0), &[5], 35.0),
    own("overlap", "Overlap", "Cruce", (0.0, 120.0), &[5], 30.0),
];

/// A piece being drafted: each corner with the points its edge passes through, and folds inside.
struct Piece {
    name: &'static str,
    corners: Vec<(Vec2, Vec<Vec2>)>,
    folds: Vec<[Vec2; 2]>,
    /// Where it starts round the body.
    place: Placement,
}

/// A stretch of an edge of a piece: piece, edge, from and to.
type Side = (usize, usize, f32, f32);

#[derive(Default)]
struct Draw {
    pieces: Vec<Piece>,
    seams: Vec<(Side, Side)>,
}

const WHOLE: (f32, f32) = (0.0, 1.0);

impl Draw {
    fn sew(&mut self, a: (usize, usize), b: (usize, usize)) {
        self.seams.push(((a.0, a.1, WHOLE.0, WHOLE.1), (b.0, b.1, WHOLE.0, WHOLE.1)));
    }
}

/// An outline drawn one corner after another, with darts let into its edges.
#[derive(Default)]
struct Pen {
    corners: Vec<(Vec2, Vec<Vec2>)>,
    /// Each dart by the edge of its first leg.
    darts: Vec<usize>,
}

impl Pen {
    fn to(&mut self, p: Vec2) -> &mut Self {
        self.corners.push((p, Vec::new()));
        self
    }

    /// The edge that leaves the last corner passes through these.
    fn through(&mut self, points: &[Vec2]) -> &mut Self {
        if let Some(c) = self.corners.last_mut() {
            c.1 = points.to_vec();
        }
        self
    }

    /// A dart of this width round a place of the way on, its tip given.
    fn dart(&mut self, a: Vec2, b: Vec2, tip: Vec2) -> &mut Self {
        self.darts.push(self.corners.len());
        self.to(a).to(tip).to(b)
    }

    fn edges(&self) -> usize {
        self.corners.len()
    }
}

fn mirror(q: Vec2) -> Vec2 {
    v2(-q.x, q.y)
}

/// The right half of a symmetric piece, from its middle below to its middle above, as the whole: the
/// right half and back down its image. Says which edge of the whole is the image of each.
fn doubled(half: &Pen) -> (Vec<(Vec2, Vec<Vec2>)>, Vec<usize>) {
    let n = half.corners.len();
    let mut out = half.corners[..n].to_vec();
    // The middle above and below are no corners: the edges on both sides of them are one.
    let last = out.pop().expect("a half has corners");
    let first = out[0].clone();
    // Edge into the top middle and its image.
    let k = out.len() - 1;
    let mut top = out[k].1.clone();
    top.push(last.0);
    top.extend(out[k].1.iter().rev().map(|&q| mirror(q)));
    out[k].1 = top;
    let mut images = vec![0usize; n];
    let m = k;
    // Corners k..=1 mirrored, walking back down.
    for j in (1..=k).rev() {
        let arriving: Vec<Vec2> =
            if j > 1 { out[j - 1].1.iter().rev().map(|&q| mirror(q)).collect() } else { Vec::new() };
        images[j - 1] = out.len();
        out.push((mirror(out[j].0), arriving));
    }
    images[m] = m;
    // The bottom edge: from the image of corner 1, through the middle, to corner 1.
    let mut low: Vec<Vec2> = first.1.iter().rev().map(|&q| mirror(q)).collect();
    low.push(first.0);
    low.extend(first.1);
    let end = out.len() - 1;
    out[end].1 = low;
    out.remove(0);
    // Every edge is one earlier now; the bottom one is the last.
    let names = (0..n).map(|j| if j == 0 { end - 1 } else { images[j].wrapping_sub(1) }).collect();
    (out, names)
}

fn straight_ends(c: &mut [(Vec2, Vec<Vec2>)]) {
    // A middle that lies on the straight line between its two sides is no point of a curve.
    let n = c.len();
    for i in 0..n {
        let (a, b) = (c[i].0, c[(i + 1) % n].0);
        if c[i].1.iter().all(|&q| geom::closest_on_segment(q, a, b).0.distance(q) < 0.05) {
            c[i].1.clear();
        }
    }
}

struct Values<'a>(&'a BTreeMap<&'static str, f32>);

impl Values<'_> {
    fn get(&self, key: &str) -> f32 {
        self.0.get(key).copied().unwrap_or(0.0)
    }

    fn on(&self, key: &str) -> bool {
        self.get(key) > 0.5
    }
}

fn round_body(lm: &Landmarks, y: f32, half: f32, back: bool) -> Placement {
    let z = if back { -(lm.back + 70.0) } else { lm.front + 55.0 };
    Placement {
        origin: v3(0.0, y, z),
        yaw: if back { 180.0 } else { 0.0 },
        pitch: 0.0,
        roll: 0.0,
        radius: half * 0.95,
    }
}

/// The half of a bodice or a skirt where it is taken in to the waist: widths of the darts and how far in
/// the side comes.
fn shaping(wide: f32, waist: f32, v: &Values<'_>, count: usize) -> (f32, f32) {
    let all = (wide - waist).max(0.0);
    let side =
        if count == 0 { all } else { (all * v.get("side-share") * 0.01).max(all - 60.0 * count as f32) };
    (side, if count == 0 { 0.0 } else { (all - side) / count as f32 })
}

fn bodice(v: &Values<'_>, lm: &Landmarks) -> Draw {
    let mut out = Draw::default();
    let (long, depth) = (v.get("back"), v.get("armhole-depth").min(v.get("back") - 60.0));
    let (bust, waist) =
        ((v.get("bust") + v.get("ease")) * 0.25, (v.get("waist") + v.get("waist-ease")) * 0.25);
    let tip = v.get("shoulders") * 0.5;
    let count = v.get("darts").round() as usize;
    let more = if v.on("bust-dart") { v.get("front-longer") } else { 0.0 };
    let pit = long - depth;
    let mut sides = Vec::new();
    for front in [false, true] {
        // The neck sits higher at the back; its girth is half round the neck and half across it.
        let wide = (v.get("neck") * 0.185).min(tip - 40.0);
        let high = long + 18.0;
        let low = if front { high - v.get("neck") * 0.215 } else { long };
        let shoulder = v2(tip, high - (tip - wide) * 0.36);
        let quarter = bust + if front { 6.0 } else { -6.0 };
        let (side, dart) = shaping(quarter, waist + if front { 6.0 } else { -6.0 }, v, count);
        let base = if front { -more } else { 0.0 };
        let apex = v2((v.get("apex") * 0.5).min(quarter * 0.7), pit - 18.0);
        let mut pen = Pen::default();
        pen.to(v2(0.0, base));
        // Darts of the waist point to the apex in front and to the shoulder blade behind.
        for k in 0..count {
            let x =
                if front { apex.x } else { quarter * 0.45 } + k as f32 * (dart * 0.5 + quarter * 0.2 + 8.0);
            let x = x.min(quarter - side - dart * 0.5 - 12.0);
            let top = if front { apex.y - 22.0 - k as f32 * 25.0 } else { pit - 8.0 - k as f32 * 40.0 };
            pen.dart(v2(x - dart * 0.5, base), v2(x + dart * 0.5, base), v2(x, top));
        }
        let hip = v2(quarter - side, base);
        let arm = v2(quarter, pit);
        pen.to(hip);
        let mut parts = vec![pen.edges() - 1];
        if front && more > 1.0 {
            // The bust dart in the side seam: what the front is longer by.
            let share = |t: f32| hip.lerp(arm, t);
            let total = hip.distance(arm);
            let upper = ((total - 55.0) / total).clamp(0.2, 0.95);
            let lower = (upper - more / total).max(0.05);
            // Trued: the longer, lower leg stops short of the side, to be as long as the upper one.
            let (b, tip) = (share(upper), v2(apex.x + 25.0, apex.y));
            let a = tip + (share(lower) - tip).normalized() * tip.distance(b);
            pen.dart(a, b, tip);
            parts.push(pen.edges() - 1);
        }
        pen.to(arm);
        let across = tip - if front { 16.0 } else { 7.0 };
        let deep = shoulder.y - arm.y;
        pen.through(&[
            v2(across + (quarter - across) * 0.34, arm.y + 0.1 * deep),
            v2(across + 1.0, arm.y + 0.36 * deep),
            v2(across + (tip - across) * 0.35, arm.y + 0.7 * deep),
        ]);
        pen.to(shoulder);
        let neck = v2(wide, high);
        pen.to(neck);
        pen.through(&if front {
            vec![v2(wide * 0.86, low + (high - low) * 0.36), v2(wide * 0.45, low + (high - low) * 0.05)]
        } else {
            vec![v2(wide * 0.6, low + 3.0)]
        });
        pen.to(v2(0.0, low));
        let edges = pen.edges();
        let (mut corners, image) = doubled(&pen);
        straight_ends(&mut corners);
        let (lo, hi) = geom::bounds(&corners.iter().map(|c| c.0).collect::<Vec<_>>());
        let mid = (lo + hi) * 0.5;
        corners.iter_mut().for_each(|c| {
            c.0 -= mid;
            c.1.iter_mut().for_each(|q| *q -= mid);
        });
        let at = out.pieces.len();
        let y = lm.waist_y + mid.y + if front { more * 0.5 } else { 0.0 };
        let name = if front { "Bodice front" } else { "Bodice back" };
        out.pieces.push(Piece {
            name,
            corners,
            folds: Vec::new(),
            place: round_body(lm, y, quarter, !front),
        });
        // Edges of the right half, and their images: `e - 1` is where an edge went when the first left.
        let own = |e: usize| e - 1;
        for &d in &pen.darts {
            out.sew((at, own(d)), (at, own(d + 1)));
            out.sew((at, image[d + 1]), (at, image[d]));
        }
        sides.push((at, parts, edges, image));
    }
    // Round the side: the back's is one edge, the front's is two when there is a dart in it.
    let (back, front) = (&sides[0], &sides[1]);
    let length = |p: usize, e: usize| {
        let c = &out.pieces[p].corners;
        geom::polyline_length(&geom::edge_polyline(c[e].0, &c[e].1, c[(e + 1) % c.len()].0))
    };
    let mut seams = Vec::new();
    for right in [true, false] {
        let edge = |s: &(usize, Vec<usize>, usize, Vec<usize>), e: usize| if right { e - 1 } else { s.3[e] };
        let other = |s: &(usize, Vec<usize>, usize, Vec<usize>), e: usize| if right { s.3[e] } else { e - 1 };
        let long: Vec<f32> = front.1.iter().map(|&e| length(front.0, edge(front, e))).collect();
        let total: f32 = long.iter().sum();
        let mut from = 0.0;
        let behind = other(back, back.1[0]);
        for (&e, l) in front.1.iter().zip(&long) {
            let to = from + l / total;
            // The front's right side runs up; the back's left side, seen from outside, runs down.
            let span = if right { (1.0 - to, 1.0 - from) } else { (from, to) };
            seams.push((
                (front.0, edge(front, e), 0.0, 1.0),
                (back.0, behind, span.0.max(0.0), span.1.min(1.0)),
            ));
            from = to;
        }
        let (f, b) = (front.2 - 3, back.2 - 3);
        seams.push(((front.0, edge(front, f), 0.0, 1.0), (back.0, other(back, b), 0.0, 1.0)));
    }
    out.seams.extend(seams);
    out
}

/// The edges of a drafted bodice's armholes: front right, front left, back right, back left as drawn.
fn armholes(doc: &cc_core::doc::Document, b: &Drafted) -> Option<[EdgeRef; 4]> {
    let mut out = Vec::new();
    for &id in b.patterns.iter().rev() {
        let p = doc.pattern(id)?;
        let n = p.points.len();
        // The armhole is the edge below the shoulder tip on each side: the two longest curved ones but the
        // neck, which crosses the middle.
        let mut curved: Vec<usize> = (0..n)
            .filter(|&i| {
                !p.points[i].curve.is_empty()
                    && p.points[i].p.x.signum() == p.points[(i + 1) % n].p.x.signum()
            })
            .collect();
        curved.sort_by(|&x, &y| {
            let long = |i: usize| geom::polyline_length(&p.edge_polyline(i));
            long(y).total_cmp(&long(x))
        });
        curved.truncate(2);
        curved.sort_by(|&x, &y| p.points[y].p.x.total_cmp(&p.points[x].p.x));
        let [right, left] = curved[..] else { return None };
        out.extend([right, left].map(|i| EdgeRef { pattern: id, point: p.points[i].id }));
    }
    out.try_into().ok()
}

fn sleeve(v: &Values<'_>, lm: &Landmarks) -> Draw {
    let mut out = Draw::default();
    let half_cap = v.get("armhole") * 0.5 * (1.0 + v.get("cap-ease") * 0.01) / 1.035;
    let bicep = ((v.get("upper-arm") + v.get("ease")) * 0.5).min(half_cap * 0.95);
    let cap = (half_cap * half_cap - bicep * bicep).max(900.0).sqrt();
    let total = (v.get("arm") * v.get("sleeve-share") * 0.01).max(cap + 25.0);
    let under = total - cap;
    let wrist = (v.get("wrist") + v.get("wrist-ease")) * 0.5;
    // Narrower the further down the arm it goes.
    let cuff = bicep + (wrist - bicep) * ((under - 20.0) / (v.get("arm") - cap).max(60.0)).clamp(0.0, 1.0);
    let base = -total * 0.5;
    let right =
        vec![v2(bicep * 0.63, base + under + cap * 0.36), v2(bicep * 0.26, base + under + cap * 0.88)];
    let left: Vec<Vec2> = right.iter().rev().map(|&q| mirror(q)).collect();
    let corners = vec![
        (v2(-cuff, base), vec![]),
        (v2(cuff, base), vec![]),
        (v2(bicep, base + under), right),
        (v2(0.0, base + total), left),
        (v2(-bicep, base + under), vec![]),
    ];
    let radius = bicep / std::f32::consts::PI * 1.25;
    for side in [1.0f32, -1.0].into_iter().take(if v.on("pair") { 2 } else { 1 }) {
        let dir = v3(lm.arm_dir.x * side, lm.arm_dir.y, lm.arm_dir.z);
        let shoulder = v3(lm.shoulder.x * side, lm.shoulder.y, lm.shoulder.z);
        let up = cc_core::math::Vec3::Y;
        let outwards = (up - dir * up.dot(dir)).normalized();
        let origin = shoulder + dir * (0.006 * lm.height + total * 0.5) + outwards * radius;
        let place = crate::blocks::placement_from_axes(origin, -dir, outwards, radius);
        let name = if side > 0.0 { "Left sleeve" } else { "Right sleeve" };
        let at = out.pieces.len();
        out.pieces.push(Piece { name, corners: corners.clone(), folds: Vec::new(), place });
        out.sew((at, 1), (at, 4));
    }
    out
}

fn skirt(v: &Values<'_>, lm: &Landmarks) -> Draw {
    let mut out = Draw::default();
    let (long, drop) = (v.get("length"), v.get("hip-depth"));
    let hip = (v.get("hip") + v.get("ease")) * 0.25;
    let count = v.get("darts").round() as usize;
    let waist = (v.get("waist") + v.get("waist-ease")) * 0.25;
    let mut images = Vec::new();
    for front in [true, false] {
        let quarter = hip + if front { 6.0 } else { -6.0 };
        let (side, dart) = shaping(quarter, waist + if front { 6.0 } else { -6.0 }, v, count);
        let deep = if front { 0.48 } else { 0.68 } * drop;
        let top = v2(quarter - side, 10.0);
        let hem = v2(quarter + v.get("flare") * ((long - drop) / long.max(1.0)).max(0.2), -long);
        // The middle of the hem and of the waist lie a little lower than the sides.
        let mut pen = Pen::default();
        pen.to(v2(0.0, -long));
        pen.to(hem);
        if long > drop + 20.0 {
            pen.through(&[v2(quarter, -drop), v2(quarter - side * 0.3, -drop * 0.45)]);
        }
        pen.to(top);
        for k in (0..count).rev() {
            let x = (quarter - side) * (k as f32 + 1.0) / (count as f32 + 1.0);
            let y = |x: f32| 10.0 * (x / top.x).powi(2);
            let tip = v2(x, y(x) - deep + k as f32 * 15.0);
            pen.dart(v2(x + dart * 0.5, y(x + dart * 0.5)), v2(x - dart * 0.5, y(x - dart * 0.5)), tip);
        }
        pen.to(v2(0.0, 0.0));
        let (mut corners, image) = doubled(&pen);
        straight_ends(&mut corners);
        let mid = v2(0.0, -long * 0.5);
        corners.iter_mut().for_each(|c| {
            c.0 -= mid;
            c.1.iter_mut().for_each(|q| *q -= mid);
        });
        let at = out.pieces.len();
        let place = round_body(lm, lm.waist_y - long * 0.5, hem.x.max(quarter), !front);
        let name = if front { "Skirt front" } else { "Skirt back" };
        out.pieces.push(Piece { name, corners, folds: Vec::new(), place });
        for &d in &pen.darts {
            out.sew((at, d - 1), (at, d));
            out.sew((at, image[d + 1]), (at, image[d]));
        }
        images.push(image);
    }
    // Side to side: the front's right edge, seen from outside, meets the back's left one.
    out.sew((0, 0), (1, images[1][1]));
    out.sew((0, images[0][1]), (1, 0));
    out
}

fn trousers(v: &Values<'_>, lm: &Landmarks) -> Draw {
    let mut out = Draw::default();
    let (rise, inseam) = (v.get("rise") + 15.0, v.get("inseam"));
    let long = rise + inseam;
    let quarter = (v.get("hip") + v.get("ease")) * 0.25;
    let waist = (v.get("waist") + v.get("waist-ease")) * 0.25;
    let count = v.get("darts").round() as usize;
    let thigh = v.get("thigh") + v.get("ease") * 0.7 + 30.0;
    let mut pieces = Vec::new();
    for front in [true, false] {
        // What the fork takes of the thigh: a third in front and two behind.
        let fork = ((thigh - 2.0 * quarter * 0.93).max(60.0)) * if front { 0.3 } else { 0.7 };
        let wide = quarter + if front { -6.0 } else { 6.0 };
        let in_front = if front { count.min(1) } else { count };
        let (side, dart) = shaping(wide, waist + if front { -6.0 } else { 6.0 }, v, in_front);
        let lean = if front { 4.0 } else { 16.0 };
        let crease = (wide - fork) * 0.5;
        let half = |girth: f32| girth * 0.25 + if front { -8.0 } else { 8.0 };
        let hem = half(v.get("hem"));
        let knee = half((v.get("knee") + 50.0).max(v.get("hem")));
        let knee_y = -(rise + inseam * 0.46);
        let top = v2(wide - side, 8.0);
        let centre = v2(lean, if front { -6.0 } else { 18.0 });
        let mut pen = Pen::default();
        pen.to(v2(crease - hem, -long)).to(v2(crease + hem, -long));
        pen.through(&[v2(crease + knee, knee_y), v2(wide + 2.0, -v.get("hip-depth").min(rise - 40.0))]);
        pen.to(top);
        for k in (0..in_front).rev() {
            let t = (k as f32 + 1.0) / (in_front as f32 + 1.0);
            let at = centre.lerp(top, t);
            let d = (top - centre).normalized();
            let tip = at - d.perp() * (if front { 90.0 } else { 120.0 });
            pen.dart(at + d * (dart * 0.5), at - d * (dart * 0.5), tip);
        }
        pen.to(centre);
        pen.through(&[v2(lean * 0.2, -rise * 0.6), v2(-fork * 0.3, -rise * 0.93)]);
        let crotch = v2(-fork, -rise);
        pen.to(crotch);
        pen.through(&[v2(crease - knee, knee_y)]);
        pieces.push((pen, crease, wide + fork));
    }
    for (index, &(front, side)) in
        [(true, 1.0f32), (true, -1.0), (false, 1.0), (false, -1.0)].iter().enumerate()
    {
        let (pen, crease, wide) = &pieces[usize::from(!front)];
        let flip = front == (side < 0.0);
        let mid = v2(*crease, -long * 0.5);
        let n = pen.corners.len();
        let corners = if flip {
            (0..n)
                .map(|k| {
                    let arriving = &pen.corners[(2 * n - k - 1) % n];
                    let through = arriving.1.iter().rev().map(|&q| mirror(q - mid)).collect();
                    (mirror(pen.corners[(n - k) % n].0 - mid), through)
                })
                .collect()
        } else {
            pen.corners.iter().map(|(p, c)| (*p - mid, c.iter().map(|&q| q - mid).collect())).collect()
        };
        let radius = wide / std::f32::consts::PI * 1.08;
        let x = side * lm.leg_top.x.max(*crease * 0.8);
        let z = if front { radius + 12.0 } else { -radius - 12.0 };
        let place = Placement {
            origin: v3(x, lm.waist_y - long * 0.5, z),
            yaw: if front { 0.0 } else { 180.0 },
            pitch: 0.0,
            roll: 0.0,
            radius,
        };
        let name = ["Left front leg", "Right front leg", "Left back leg", "Right back leg"][index];
        out.pieces.push(Piece { name, corners, folds: Vec::new(), place });
    }
    // Edges by the corner they start at: 0 hem, 1 outside, then the waist, the last two the centre and the
    // inside of the leg. In a mirrored piece an edge starts at what was its end.
    let edge = |p: usize, e: usize| {
        let n = pieces[usize::from(p > 1)].0.corners.len();
        if p == 1 || p == 2 {
            (p, (n - (e + 1) % n) % n)
        } else {
            (p, e)
        }
    };
    let count = |p: usize| pieces[usize::from(p > 1)].0.corners.len();
    let mut pairs = vec![
        (edge(0, 1), edge(2, 1)),
        (edge(1, 1), edge(3, 1)),
        (edge(0, count(0) - 1), edge(2, count(2) - 1)),
        (edge(1, count(1) - 1), edge(3, count(3) - 1)),
        (edge(0, count(0) - 2), edge(1, count(1) - 2)),
        (edge(2, count(2) - 2), edge(3, count(3) - 2)),
    ];
    for p in 0..4 {
        for &d in &pieces[usize::from(p > 1)].0.darts {
            pairs.push((edge(p, d), edge(p, d + 1)));
        }
    }
    for (a, b) in pairs {
        out.sew(a, b);
    }
    out
}

fn collar(v: &Values<'_>, lm: &Landmarks) -> Draw {
    let mut out = Draw::default();
    let half = v.get("neck") * 0.5;
    let (stand, fall) = (v.get("stand"), v.get("fall").max(v.get("stand") + 5.0));
    let mut pen = Pen::default();
    // The neck edge rises a little towards the front, so that the collar hugs the neck.
    pen.to(v2(0.0, 0.0)).through(&[v2(half * 0.55, 1.0)]).to(v2(half, 12.0));
    pen.to(v2(half + v.get("point"), stand + fall + 6.0));
    pen.through(&[v2(half * 0.5, stand + fall)]).to(v2(0.0, stand + fall));
    let (mut corners, _) = doubled(&pen);
    straight_ends(&mut corners);
    let mid = v2(0.0, (stand + fall) * 0.5);
    corners.iter_mut().for_each(|c| {
        c.0 -= mid;
        c.1.iter_mut().for_each(|q| *q -= mid);
    });
    let fold = [v2(-half - 1.0, stand + 8.0) - mid, v2(half + 1.0, stand + 8.0) - mid];
    let radius = (lm.neck_radius + 18.0).max(v.get("neck") / std::f32::consts::TAU * 1.12);
    let place = Placement {
        origin: v3(0.0, lm.neck_y + mid.y, lm.shoulder.z - radius),
        yaw: 180.0,
        pitch: 0.0,
        roll: 0.0,
        radius,
    };
    out.pieces.push(Piece { name: "Collar", corners, folds: vec![fold], place });
    out
}

fn waistband(v: &Values<'_>, lm: &Landmarks) -> Draw {
    let mut out = Draw::default();
    let (long, high) = (v.get("waist") + v.get("waist-ease") + v.get("overlap"), v.get("height"));
    let corners =
        cc_core::doc::rectangle_points(long, 2.0 * high).into_iter().map(|p| (p, Vec::new())).collect();
    let fold = [v2(-long * 0.5, 0.0), v2(long * 0.5, 0.0)];
    let radius = long / std::f32::consts::TAU * 1.06;
    let place =
        Placement { origin: v3(0.0, lm.waist_y + high, radius), yaw: 0.0, pitch: 0.0, roll: 0.0, radius };
    out.pieces.push(Piece { name: "Waistband", corners, folds: vec![fold], place });
    out
}

fn drawn(block: usize, values: &BTreeMap<&'static str, f32>, lm: &Landmarks) -> Draw {
    let v = Values(values);
    match block {
        0 => bodice(&v, lm),
        1 => sleeve(&v, lm),
        2 => skirt(&v, lm),
        3 => trousers(&v, lm),
        4 => collar(&v, lm),
        _ => waistband(&v, lm),
    }
}

impl Session {
    pub(super) fn edit_blocks(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "block.draft" => self.block_draft(a),
            "block.redraft" => self.block_redraft(a),
            "block.forget" => self.block_forget(a),
            "block.grade" => self.block_grade(a),
            _ => return None,
        })
    }

    pub(super) fn query_blocks(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "block.values" => self.block_values(a),
            _ => return None,
        })
    }

    /// What the tape says of each value on the mannequin there is.
    fn on_body(&mut self) -> BTreeMap<&'static str, f32> {
        let body = self.doc.avatar.body;
        let cache = self.ensure_shape();
        let lm = cache.standing.landmarks;
        let tapes = cache.standing.tapes(body);
        let detail = |key: &str| tapes.as_ref().zip(detail_index(key)).map(|(t, k)| t[k]);
        let mut out: BTreeMap<&'static str, f32> = BTreeMap::new();
        let back = detail("back-waist").unwrap_or(lm.neck_y - lm.waist_y);
        let mut put = |key: &'static str, v: f32| {
            let spec = VALUES.iter().find(|x| x.key == key);
            if let Some(s) = spec.filter(|_| v.is_finite()) {
                out.insert(key, v.clamp(s.limits.0, s.limits.1));
            }
        };
        put("bust", lm.bust_girth);
        put("waist", lm.waist_girth);
        put("hip", lm.hip_girth);
        put("back", back);
        // The pit of the arm as a tape at the back sees it, with a finger to spare.
        put(
            "armhole-depth",
            back - (lm.armpit_y - lm.waist_y) * back / (lm.neck_y - lm.waist_y).max(1.0) + 18.0,
        );
        put("neck", detail("neck").unwrap_or(lm.neck_radius * 6.4));
        put("shoulders", detail("shoulders").unwrap_or(2.05 * lm.shoulder.x));
        put("apex", detail("apex").unwrap_or(0.2 * lm.bust_girth));
        // The further the bust stands out, the more the front has to go round.
        put(
            "front-longer",
            (lm.bust_girth - detail("under-bust").unwrap_or(0.86 * lm.bust_girth)).max(0.0) * 0.28,
        );
        put("upper-arm", detail("upper-arm").unwrap_or(std::f32::consts::TAU * lm.upper_arm_radius));
        put("wrist", detail("wrist").unwrap_or(std::f32::consts::TAU * lm.wrist_radius));
        put("arm", detail("arm-upper").zip(detail("arm-lower")).map_or(lm.arm_length, |(a, b)| a + b));
        put("hip-depth", detail("waist-hip").unwrap_or(lm.waist_y - lm.hip_y));
        put("rise", lm.waist_y - lm.crotch_y);
        // To the ankle bone and a little above, where trousers end: not to the floor.
        put("inseam", lm.crotch_y - lm.ankle.y - 0.03 * lm.height);
        put("thigh", detail("thigh").unwrap_or(std::f32::consts::TAU * lm.thigh_radius));
        put("knee", detail("knee").unwrap_or(4.3 * lm.thigh_radius));
        let around = self
            .last_bodice()
            .map(|(_, e)| e.iter().map(|&e| self.doc.edge_length(e).unwrap_or(0.0)).sum::<f32>() * 0.5);
        let guess = out.get("bust").copied().unwrap_or(880.0) * 0.49;
        out.insert("armhole", around.unwrap_or(guess).clamp(250.0, 900.0));
        out
    }

    fn last_bodice(&self) -> Option<(Id, [EdgeRef; 4])> {
        let b = self.doc.design.blocks.iter().rev().find(|b| b.block == "bodice")?;
        Some((b.id, armholes(&self.doc, b)?))
    }

    /// The values a block is drafted from: those given, then those it had, then the body's, then its own.
    fn values_for(
        &mut self,
        block: usize,
        text: &str,
        had: Option<&Drafted>,
        body: bool,
    ) -> Result<BTreeMap<&'static str, f32>, CommandError> {
        let given = listed(text)?;
        let of_body = self.on_body();
        let mut out = BTreeMap::new();
        for s in VALUES.iter().filter(|s| s.of.contains(&block)) {
            let kept = had.and_then(|d| d.values.iter().find(|v| v.0 == s.key)).map(|v| v.1);
            let kept = kept.filter(|_| !(body && s.body));
            let v = given.iter().find(|g| g.0 == s.key).map(|g| g.1);
            let v = v.or(kept).or(of_body.get(s.key).copied().filter(|_| s.body)).unwrap_or(s.start);
            if !(v >= s.limits.0 && v <= s.limits.1) {
                return Err(CommandError::bad(format!(
                    "{} has to be from {} to {}",
                    s.key, s.limits.0, s.limits.1
                )));
            }
            out.insert(s.key, v);
        }
        if let Some((k, _)) = given.iter().find(|g| !out.contains_key(g.0.as_str())) {
            let known: Vec<&str> = out.keys().copied().collect();
            return Err(CommandError::bad(format!(
                "the block has no value '{k}' (it has: {})",
                known.join(", ")
            )));
        }
        Ok(out)
    }

    fn block_index(a: &Args<'_>) -> Result<usize, CommandError> {
        let key = a.choice("block")?.unwrap_or("");
        BLOCKS.iter().position(|b| *b == key).ok_or_else(|| CommandError::bad("unknown block"))
    }

    fn outline_of(&mut self, piece: &Piece) -> Vec<Point> {
        piece
            .corners
            .iter()
            .map(|(p, through)| Point { id: self.doc.new_id(), p: *p, curve: through.clone(), bezier: false })
            .collect()
    }

    /// Where the pieces of a block go on the table, one beside another.
    fn push_drafted(&mut self, draw: &Draw, fabric: Id) -> Result<Vec<Id>, CommandError> {
        let mut ids = Vec::new();
        for piece in &draw.pieces {
            let points = self.outline_of(piece);
            let x = self.next_free_x();
            let (lo, _) = geom::bounds(&piece.corners.iter().map(|c| c.0).collect::<Vec<_>>());
            let id = self.doc.new_id();
            let name = self.language.name(piece.name).to_string();
            let name =
                if self.doc.patterns.iter().any(|p| p.name == name) { self.next_name(&name) } else { name };
            let mut p = Pattern {
                id,
                name,
                points,
                position: v2(x - lo.x + 20.0, 0.0),
                rotation: 0.0,
                fabric,
                placement: piece.place,
                particle_distance: None,
                layer: 0,
                frozen: false,
                cutting: Cutting::default(),
                inner: Vec::new(),
            };
            for f in &piece.folds {
                let points = f.map(|p| Point { id: self.doc.new_id(), p, curve: Vec::new(), bezier: false });
                let mut line = Inner::new(self.doc.new_id(), points.to_vec(), false);
                // Pressed over: a collar's fall and a band's inside lie against what is behind.
                line.fold = if piece.name == "Collar" { 350.0 } else { 10.0 };
                line.fold_strength = 70.0;
                p.inner.push(line);
            }
            self.doc.patterns.push(p);
            self.check_pattern(id).map_err(|e| {
                refused(&format!("with those values the block cannot be drawn ({})", e.message))
            })?;
            ids.push(id);
        }
        Ok(ids)
    }

    fn sew_drafted(&mut self, draw: &Draw, ids: &[Id]) {
        for &(a, b) in &draw.seams {
            let side = |s: Side| {
                let p = self.doc.pattern(ids[s.0])?;
                Some((EdgeRef { pattern: p.id, point: p.points.get(s.1)?.id }, [s.2, s.3]))
            };
            let (Some((ea, span_a)), Some((eb, span_b))) = (side(a), side(b)) else { continue };
            let id = self.doc.new_id();
            self.doc.seams.push(Seam { span_a, span_b, ..Seam::whole(id, ea, eb, false) });
        }
    }

    /// Sleeves to the armholes, a collar to the neck and a band to the waist of what was drafted before.
    fn join_drafted(&mut self, block: usize, ids: &[Id]) -> usize {
        let before = self.doc.seams.len();
        let point = |s: &Session, p: Id, e: usize| {
            s.doc.pattern(p).and_then(|q| q.points.get(e)).map(|q| EdgeRef { pattern: p, point: q.id })
        };
        let mut pairs: Vec<(EdgeRef, EdgeRef)> = Vec::new();
        if block == 1 {
            if let Some((_, [fr, fl, br, bl])) = self.last_bodice() {
                for (k, &s) in ids.iter().enumerate() {
                    let (Some(right), Some(left)) = (point(self, s, 2), point(self, s, 3)) else { continue };
                    // The left sleeve's right half, seen from outside, goes to the back.
                    pairs.extend(if k == 0 { [(left, fr), (right, bl)] } else { [(right, fl), (left, br)] });
                }
            }
        }
        for (e, f) in pairs {
            let free = |x: EdgeRef| self.doc.seam_on(x, [0.0, 1.0]).is_none();
            if free(e) && free(f) {
                let id = self.doc.new_id();
                self.doc.seams.push(Seam::whole(id, e, f, false));
            }
        }
        if block == 4 || block == 5 {
            self.join_round(block, ids[0]);
        }
        self.doc.seams.len() - before
    }

    /// Sews the lower edge of a collar or a band to the open edges it goes round, in the order a person
    /// walks round them from the middle of the front.
    fn join_round(&mut self, block: usize, band: Id) {
        let from = if block == 4 { &["bodice"][..] } else { &["skirt", "trousers"][..] };
        let Some(b) = self.doc.design.blocks.iter().rev().find(|b| from.contains(&b.block.as_str())).cloned()
        else {
            return;
        };
        let mut open: Vec<(f32, EdgeRef, f32)> = Vec::new();
        for &id in &b.patterns {
            let Some(p) = self.doc.pattern(id) else { continue };
            let (lo, hi) = p.bounds();
            let n = p.points.len();
            for i in 0..n {
                let e = EdgeRef { pattern: id, point: p.points[i].id };
                let line = p.edge_polyline(i);
                let mid = geom::point_at(&line, 0.5);
                // Above, not sewn, and running to the left, as the top of an outline does.
                let top = mid.y > hi.y - 0.35 * (hi.y - lo.y) && line[line.len() - 1].x < line[0].x;
                if !top
                    || self.doc.seam_on(e, [0.0, 1.0]).is_some()
                    || (block == 4 && p.points[i].curve.is_empty())
                {
                    continue;
                }
                // How far round the body from the front, to the mannequin's left.
                let at = self.doc.start(p).at(mid);
                let round = at.x.atan2(at.z).to_degrees().rem_euclid(360.0);
                open.push((round, e, geom::polyline_length(&line)));
            }
        }
        let total: f32 = open.iter().map(|o| o.2).sum();
        let Some(p) = self.doc.pattern(band) else { return };
        let n = p.points.len();
        let low = (0..n).min_by(|&x, &y| {
            let mid = |i: usize| geom::point_at(&p.edge_polyline(i), 0.5).y;
            mid(x).total_cmp(&mid(y))
        });
        let Some(i) = low else { return };
        let edge = EdgeRef { pattern: band, point: p.points[i].id };
        let long = geom::polyline_length(&p.edge_polyline(i));
        if total < 1.0 || total > 1.6 * long || total < 0.5 * long {
            return;
        }
        // The band's lower edge runs to the wearer's left in front and on round; the edges above run back.
        // A collar opens in front, so it starts there; a band starts there too, its overlap left over.
        open.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The edge across the front is met twice, half at the start and half at the end.
        let mut parts: Vec<(EdgeRef, f32, f32, f32)> = Vec::new();
        let mut last = Vec::new();
        for &(round, e, l) in &open {
            let front = !(1.0..=359.0).contains(&round);
            if front && l > 60.0 {
                parts.insert(0, (e, 0.0, 0.5, l * 0.5));
                last.push((e, 0.5, 1.0, l * 0.5));
            } else {
                parts.push((e, 0.0, 1.0, l));
            }
        }
        parts.extend(last);
        let used = if block == 5 { (total / long).min(1.0) } else { 1.0 };
        let mut at = 0.0;
        for (e, from, to, l) in parts {
            let next = (at + used * l / total).min(1.0);
            let id = self.doc.new_id();
            // Seen from outside the front's right half goes to the wearer's left: the first part walked.
            let seam = Seam { span_a: [at, next], span_b: [from, to], ..Seam::whole(id, edge, e, false) };
            self.doc.seams.push(seam);
            at = next;
        }
    }

    fn block_draft(&mut self, a: &Args<'_>) -> CommandResult {
        let block = Session::block_index(a)?;
        if self.doc.design.blocks.len() >= MAX_BLOCKS {
            return Err(refused("the garment already has as many drafted blocks as it can hold"));
        }
        let fabric = match a.id("fabric")? {
            Some(f) => self.doc.fabric(f).ok_or_else(|| CommandError::not_found("fabric", f))?.id,
            None => self.doc.fabrics.first().ok_or_else(|| refused("the garment has no fabric"))?.id,
        };
        let values = self.values_for(block, a.text("values")?.unwrap_or(""), None, true)?;
        let lm = self.standing_landmarks();
        let draw = drawn(block, &values, &lm);
        let ids = self.push_drafted(&draw, fabric)?;
        self.sew_drafted(&draw, &ids);
        let joined =
            if values.get("join").is_some_and(|j| *j > 0.5) { self.join_drafted(block, &ids) } else { 0 };
        self.pieces_to_pose(&ids);
        let id = self.doc.new_id();
        let values = values.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        self.doc.design.blocks.push(Drafted {
            id,
            block: BLOCKS[block].to_string(),
            values,
            patterns: ids.clone(),
        });
        Ok(Json::obj()
            .with("drafted", id.into())
            .with("patterns", Json::Arr(ids.iter().map(|&i| i.into()).collect()))
            .with("joined", joined.into()))
    }

    fn drafted(&self, id: Id) -> Result<Drafted, CommandError> {
        let found = self.doc.design.blocks.iter().find(|b| b.id == id);
        found.cloned().ok_or_else(|| CommandError::not_found("drafted block", id))
    }

    /// Whether the pieces of a block are still as they were drafted.
    fn as_drafted(&mut self, d: &Drafted) -> bool {
        let Some(block) = BLOCKS.iter().position(|b| *b == d.block) else { return false };
        let lm = self.standing_landmarks();
        let Ok(values) = self.values_for(block, "", Some(d), false) else { return false };
        let draw = drawn(block, &values, &lm);
        draw.pieces.len() == d.patterns.len()
            && draw.pieces.iter().zip(&d.patterns).all(|(piece, &id)| {
                self.doc.pattern(id).is_some_and(|p| {
                    p.points.len() == piece.corners.len()
                        && p.points.iter().zip(&piece.corners).all(|(q, c)| {
                            !q.bezier
                                && q.p.distance(c.0) < 0.05
                                && q.curve.len() == c.1.len()
                                && q.curve.iter().zip(&c.1).all(|(x, y)| x.distance(*y) < 0.05)
                        })
                })
            })
    }

    /// Grades a drafted block: each size is drafted from its own values, and every corner of the pieces is
    /// given how far it is in that size from where it is now, in a size group of its own.
    fn block_grade(&mut self, a: &Args<'_>) -> CommandResult {
        let d = self.drafted(a.need_id("drafted")?)?;
        let block = BLOCKS
            .iter()
            .position(|b| *b == d.block)
            .ok_or_else(|| refused("this version does not know the block"))?;
        if !a.flag("force")?.unwrap_or(false) && !self.as_drafted(&d) {
            return Err(refused("its pieces were changed by hand since they were drafted: grade them all the same with force, or draft them again first"));
        }
        let base = self.values_for(block, "", Some(&d), false)?;
        let table = sizes_listed(a.text("sizes")?.unwrap_or(""))?;
        if table.iter().filter(|s| s.1.is_none()).count() != 1 {
            return Err(CommandError::bad(
                "one size, and only one, is the block as drafted: give its name alone",
            ));
        }
        if self.doc.production.groups.len() >= MAX_GROUPS {
            return Err(refused("the garment already has as many size groups as it can hold"));
        }
        let lm = self.standing_landmarks();
        let now = drawn(block, &base, &lm);
        let group = self.doc.new_id();
        let mut sizes = Vec::new();
        let mut rules: Vec<Vec<Rule>> = d
            .patterns
            .iter()
            .map(|&id| {
                self.doc.pattern(id).map_or(Vec::new(), |p| {
                    p.points.iter().map(|q| Rule { point: q.id, moves: Vec::new() }).collect()
                })
            })
            .collect();
        let mut base_id = 0;
        for (name, values) in &table {
            let id = self.doc.new_id();
            sizes.push(Size { id, name: name.clone(), show: true });
            let Some(values) = values else {
                base_id = id;
                continue;
            };
            // Each value in full, or by how much it differs from the block as drafted.
            let text: Vec<String> = values
                .iter()
                .map(|(k, by, v)| {
                    format!("{k}={}", if *by { base.get(k.as_str()).copied().unwrap_or(0.0) + v } else { *v })
                })
                .collect();
            let these = self.values_for(block, &text.join(","), Some(&d), false)?;
            let draw = drawn(block, &these, &lm);
            let alike = draw.pieces.len() == now.pieces.len()
                && draw.pieces.iter().zip(&now.pieces).all(|(x, y)| x.corners.len() == y.corners.len());
            if !alike {
                return Err(refused(&format!(
                    "in {name} the block has other corners: give it the same darts and options"
                )));
            }
            for ((piece, was), own) in draw.pieces.iter().zip(&now.pieces).zip(&mut rules) {
                for ((c, w), rule) in piece.corners.iter().zip(&was.corners).zip(own.iter_mut()) {
                    rule.set(id, c.0 - w.0);
                }
            }
        }
        let title = TITLES[block].0.to_string();
        self.doc.production.groups.push(SizeGroup {
            id: group,
            name: title,
            show: true,
            base: base_id,
            edited: base_id,
            sizes: sizes.clone(),
        });
        self.doc.production.graded.retain(|g| !d.patterns.contains(&g.pattern));
        for (&pattern, rules) in d.patterns.iter().zip(rules) {
            let rules = rules.into_iter().filter(|r| !r.moves.is_empty()).collect();
            self.doc.production.graded.push(Graded {
                pattern,
                group,
                rules,
                notches: Vec::new(),
                stack: None,
            });
        }
        Ok(Json::obj()
            .with("group", group.into())
            .with("sizes", Json::Arr(sizes.iter().map(|s| s.id.into()).collect())))
    }

    /// Drafts a block again with other values: the same pieces, or new ones beside them.
    fn block_redraft(&mut self, a: &Args<'_>) -> CommandResult {
        let d = self.drafted(a.need_id("drafted")?)?;
        let block = BLOCKS
            .iter()
            .position(|b| *b == d.block)
            .ok_or_else(|| refused("this version does not know the block"))?;
        let (force, body) = (a.flag("force")?.unwrap_or(false), a.flag("body")?.unwrap_or(false));
        let values = self.values_for(block, a.text("values")?.unwrap_or(""), Some(&d), body)?;
        let lm = self.standing_landmarks();
        let draw = drawn(block, &values, &lm);
        let text: Vec<(String, f32)> = values.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        if a.flag("new")?.unwrap_or(false) {
            let fabric = self.pattern(d.patterns[0])?.fabric;
            let ids = self.push_drafted(&draw, fabric)?;
            self.sew_drafted(&draw, &ids);
            self.pieces_to_pose(&ids);
            let id = self.doc.new_id();
            self.doc.design.blocks.push(Drafted { id, block: d.block, values: text, patterns: ids.clone() });
            return Ok(Json::obj()
                .with("drafted", id.into())
                .with("patterns", Json::Arr(ids.iter().map(|&i| i.into()).collect())));
        }
        if !force && !self.as_drafted(&d) {
            return Err(refused("its pieces were changed by hand since they were drafted: drafting them again would lose that; do it all the same with force, or draft them as new"));
        }
        if draw.pieces.len() != d.patterns.len() {
            return Err(refused("with those values the block has another number of pieces: draft it as new"));
        }
        let mut same = true;
        for (piece, &id) in draw.pieces.iter().zip(&d.patterns) {
            let alike = self.pattern(id)?.points.len() == piece.corners.len();
            same &= alike;
            let mut points = self.outline_of(piece);
            let p = self.pattern_mut(id)?;
            if alike {
                // Every corner keeps its name, and with it its seams, notches and grading.
                points.iter_mut().zip(&p.points).for_each(|(new, old)| new.id = old.id);
            }
            p.points = points;
            for (l, f) in p.inner.iter_mut().filter(|l| !l.closed && l.points.len() == 2).zip(&piece.folds) {
                (l.points[0].p, l.points[1].p) = (f[0], f[1]);
            }
            self.doc.design.set_form(id, None);
            self.check_pattern(id).map_err(|e| {
                refused(&format!("with those values the block cannot be drawn ({})", e.message))
            })?;
        }
        if !same {
            // Other darts, other edges: what was sewn along those that are gone is sewn as drafted.
            let own = |e: EdgeRef| d.patterns.contains(&e.pattern);
            self.doc.seams.retain(|s| !(own(s.a) && own(s.b)));
            self.doc.drop_dangling_seams();
            self.sew_drafted(&draw, &d.patterns);
        }
        if let Some(b) = self.doc.design.blocks.iter_mut().find(|b| b.id == d.id) {
            b.values = text;
        }
        Ok(Json::obj()
            .with("drafted", d.id.into())
            .with("patterns", Json::Arr(d.patterns.iter().map(|&i| i.into()).collect())))
    }

    fn block_forget(&mut self, a: &Args<'_>) -> CommandResult {
        let d = self.drafted(a.need_id("drafted")?)?;
        self.doc.design.blocks.retain(|b| b.id != d.id);
        Ok(Json::obj())
    }

    /// The table of values of a block, or of one already drafted.
    fn block_values(&mut self, a: &Args<'_>) -> CommandResult {
        let had = match a.id("drafted")? {
            Some(id) => Some(self.drafted(id)?),
            None => None,
        };
        let block = match &had {
            Some(d) => BLOCKS
                .iter()
                .position(|b| *b == d.block)
                .ok_or_else(|| refused("this version does not know the block"))?,
            None => Session::block_index(a)?,
        };
        let values = self.values_for(block, "", had.as_ref(), false)?;
        let of_body = self.on_body();
        let untouched = had.as_ref().is_none_or(|d| self.as_drafted(d));
        let rows = VALUES.iter().filter(|s| s.of.contains(&block)).map(|s| {
            let o = Json::obj()
                .with("key", Json::str(s.key))
                .with("name", Json::obj().with("en", Json::str(s.name.0)).with("es", Json::str(s.name.1)))
                .with("value", values[s.key].into())
                .with("min", s.limits.0.into())
                .with("max", s.limits.1.into())
                .with(
                    "length",
                    (!matches!(
                        s.key,
                        "sleeve-share" | "cap-ease" | "side-share" | "bust-dart" | "darts" | "pair" | "join"
                    ))
                    .into(),
                );
            match of_body.get(s.key).filter(|_| s.body) {
                Some(v) => o.with("body", (*v).into()),
                None => o,
            }
        });
        Ok(Json::obj()
            .with("block", Json::str(BLOCKS[block]))
            .with(
                "title",
                Json::obj().with("en", Json::str(TITLES[block].0)).with("es", Json::str(TITLES[block].1)),
            )
            .with("asDrafted", untouched.into())
            .with("values", Json::Arr(rows.collect())))
    }
}

/// A size table written as `S: bust=840, waist=+20; M; L: bust=960`: each size by its name, with its values
/// in full or, with a sign, by how much they differ from the block as drafted; the one without values is
/// the block as it is.
type SizeRow = (String, Option<Vec<(String, bool, f32)>>);

fn sizes_listed(text: &str) -> Result<Vec<SizeRow>, CommandError> {
    let rows: Vec<&str> = text.split([';', '\n']).map(str::trim).filter(|t| !t.is_empty()).collect();
    if rows.len() < 2 || rows.len() > MAX_SIZES {
        return Err(CommandError::bad(format!("give from 2 to {MAX_SIZES} sizes")));
    }
    let mut out: Vec<SizeRow> = Vec::new();
    for row in rows {
        let (name, values) = match row.split_once(':') {
            Some((n, v)) => (n.trim(), Some(v)),
            None => (row, None),
        };
        let name = cc_core::project::clean_name(name);
        if name.is_empty() || out.iter().any(|o| o.0 == name) {
            return Err(CommandError::bad(format!("'{row}' needs a name of its own")));
        }
        let values = match values {
            None => None,
            Some(v) => Some(
                v.split(',')
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(|t| {
                        let wrong = || {
                            CommandError::bad(format!("'{t}' is not a value written as bust=900 or bust=+40"))
                        };
                        let (k, v) = t.split_once('=').ok_or_else(wrong)?;
                        let v = v.trim();
                        let by = v.starts_with('+') || v.starts_with('-');
                        let n: f32 = v.parse().map_err(|_| wrong())?;
                        if !n.is_finite() {
                            return Err(wrong());
                        }
                        Ok((k.trim().replace('_', "-"), by, n))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        };
        out.push((name, values));
    }
    Ok(out)
}

/// Values written as a list: `bust=900, waist=700`.
fn listed(text: &str) -> Result<Vec<(String, f32)>, CommandError> {
    text.split([',', ';', '\n'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            let wrong = || CommandError::bad(format!("'{t}' is not a value written as bust=900"));
            let (k, v) = t.split_once('=').ok_or_else(wrong)?;
            let v: f32 = v.trim().parse().map_err(|_| wrong())?;
            if !v.is_finite() {
                return Err(wrong());
            }
            Ok((k.trim().replace('_', "-"), v))
        })
        .collect()
}
