//! The pen on the hanging garment: what is drawn on the cloth becomes lines of the pieces under it, cut
//! where they cross seams, and lines of the pieces are picked, changed and cut along on the cloth.

use super::super::drafting::split_path;
use super::super::{ray, Session};
use super::hang::Lie;
use super::{refused, triple};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, Id, Inner, Pattern, Point, Twin};
use cc_core::json::Json;
use cc_core::math::{v2, Vec2, Vec3};
use cc_core::{fit, geom};
use cc_sim::tape::{Skin, Spot};

/// What becomes of a line drawn on the cloth.
pub const BECOMES: &[&str] = &["baseline", "inner", "cut", "cut-sew"];
/// An end this near the outline (millimetres) is taken to be on it, unless another reach is asked for.
const ON_RIM: f32 = 7.0;
/// How far a line drawn over the waves of the cloth may be from what it is drawn as.
const LOOSE: f32 = 1.2;

/// The revision and the triangles they are of, and then each stretch: its piece and its two ends.
pub(super) type Guides = (u64, usize, Vec<(Id, [Spot; 2])>);

/// A stretch of line on one piece, in its own coordinates, with the handles of a Bézier edge.
#[derive(Clone, Debug)]
struct Bit {
    pattern: Id,
    from: Vec2,
    controls: Vec<Vec2>,
    to: Vec2,
}

/// A line on one piece: corners with the handles of the edge each starts, the last's unused when open.
#[derive(Clone, Debug)]
struct Drawn {
    pattern: Id,
    corners: Vec<(Vec2, Vec<Vec2>)>,
    closed: bool,
}

impl Drawn {
    fn polyline(&self) -> Vec<Vec2> {
        let n = self.corners.len();
        let mut out = vec![self.corners[0].0];
        for k in 0..if self.closed { n } else { n - 1 } {
            let (a, b) = (&self.corners[k], &self.corners[(k + 1) % n]);
            let line = if a.1.is_empty() { vec![a.0, b.0] } else { geom::bezier_polyline(a.0, &a.1, b.0) };
            out.extend_from_slice(&line[1..]);
        }
        out
    }

    fn placed(&self, pattern: Id, f: impl Fn(Vec2) -> Vec2) -> Drawn {
        let corners = self.corners.iter().map(|(p, c)| (f(*p), c.iter().map(|&q| f(q)).collect())).collect();
        Drawn { pattern, corners, closed: self.closed }
    }
}

/// What takes a piece onto its mirror image: first its y axis, then a turn and a move.
#[derive(Clone, Copy)]
struct Mirror {
    from: Vec2,
    to: Vec2,
    turn: Vec2,
}

impl Mirror {
    fn at(&self, q: Vec2) -> Vec2 {
        let d = v2(-(q.x - self.from.x), q.y - self.from.y);
        self.to + v2(d.x * self.turn.x - d.y * self.turn.y, d.x * self.turn.y + d.y * self.turn.x)
    }
}

fn middle(p: &[Vec2]) -> Vec2 {
    p.iter().fold(Vec2::ZERO, |s, &q| s + q) / p.len().max(1) as f32
}

/// How one piece is the mirror image of another, or of itself, if it is.
fn mirror_of(p: &Pattern, q: &Pattern) -> Option<Mirror> {
    let (a, b) = (p.outline(), q.outline());
    if (p.area() - q.area()).abs() > 0.01 * p.area() || (p.perimeter() - q.perimeter()).abs() > 4.0 {
        return None;
    }
    let even = |line: &[Vec2]| {
        let mut ring = line.to_vec();
        ring.push(line[0]);
        geom::resample(&ring, 240)[..240].to_vec()
    };
    let (a, b) = (even(&a), even(&b));
    let (from, to) = (middle(&a), middle(&b));
    let like = |turn: Vec2| {
        let m = Mirror { from, to, turn };
        let mut ring = b.clone();
        ring.push(b[0]);
        let far = |&x: &Vec2| geom::distance_to_polyline(m.at(x), &ring).0;
        a.iter().map(far).fold(0.0, f32::max)
    };
    // As it lies first; then with the furthest corner on each place as far from the middle.
    let mut turns = vec![v2(1.0, 0.0)];
    let far = |m: Vec2| move |x: &&Vec2, y: &&Vec2| x.distance(m).total_cmp(&y.distance(m));
    if let (Some(&x), Some(longest)) = (a.iter().max_by(far(from)), b.iter().max_by(far(to))) {
        let d = v2(-(x.x - from.x), x.y - from.y);
        for y in b.iter().filter(|y| (y.distance(to) - longest.distance(to)).abs() < 3.0) {
            let e = *y - to;
            let long = (d.length() * e.length()).max(1e-6);
            turns.push(v2(d.dot(e) / long, d.cross(e) / long));
        }
    }
    let best = turns.into_iter().map(|t| (like(t), t)).min_by(|x, y| x.0.total_cmp(&y.0))?;
    (best.0 < 2.0).then_some(Mirror { from, to, turn: best.1 })
}

impl Session {
    pub(super) fn edit_on_garment(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "draw.on-garment" => self.draw_on_garment(a),
            "line.to-mirror" => self.line_to_mirror(a),
            "edge.add-curve-point" => self.add_curve_point(a),
            _ => return None,
        })
    }

    pub(super) fn query_on_garment(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "draw.pick" => self.draw_pick(a),
            "draw.preview" => self.draw_preview(a),
            "draw.line" => self.drawn_line(a),
            "draw.outline" => self.drawn_outline(a),
            _ => return None,
        })
    }

    // ---- from the room to the pieces ----------------------------------------------------------

    /// Where a spot of the cloth's mesh is: its piece, and the place on it.
    fn on_piece(&self, spot: Spot) -> Option<(Id, Vec2)> {
        let cloth = self.cloth.as_ref()?;
        let corners = *cloth.triangles.get(spot.triangle as usize)?;
        let at = (0..3).fold(Vec2::ZERO, |q, c| q + cloth.flat[corners[c] as usize] * spot.weights[c]);
        let piece = cloth
            .pieces
            .iter()
            .find(|p| (p.first_triangle..p.first_triangle + p.triangle_count).contains(&spot.triangle))?;
        Some((piece.pattern, at))
    }

    fn rim_of(&self, pattern: Id) -> Vec<Vec2> {
        let mut ring = self.doc.pattern(pattern).map_or(Vec::new(), |p| p.outline());
        ring.extend(ring.first().copied());
        ring
    }

    /// A place of a piece, on its outline if it is nearly there.
    fn to_rim(&self, pattern: Id, q: Vec2, reach: f32) -> Vec2 {
        let ring = self.rim_of(pattern);
        let (far, share) = geom::distance_to_polyline(q, &ring);
        if far > reach {
            return q;
        }
        // A corner takes what is as good as on it.
        let corner = self.doc.pattern(pattern).and_then(|p| {
            let near = |x: &&Point, y: &&Point| x.p.distance(q).total_cmp(&y.p.distance(q));
            p.points.iter().min_by(near).map(|c| c.p)
        });
        match corner.filter(|c| c.distance(q) < reach) {
            Some(c) => c,
            None => geom::point_at(&ring, share),
        }
    }

    /// Dots on the cloth one after another, as stretches on each piece they pass over.
    fn bits_through(&self, dots: &[(Id, Vec2)], out: &mut Vec<Bit>) {
        let mut k = 0;
        while k < dots.len() {
            let pattern = dots[k].0;
            let end = (k..dots.len()).find(|&j| dots[j].0 != pattern).unwrap_or(dots.len());
            let mut line: Vec<Vec2> = dots[k..end].iter().map(|d| d.1).collect();
            // Where it comes from another piece, or goes to one, it reaches the outline.
            if k > 0 {
                let q = self.to_rim(pattern, line[0], 40.0);
                line.insert(0, q);
            }
            if end < dots.len() {
                let q = self.to_rim(pattern, line[line.len() - 1], 40.0);
                line.push(q);
            }
            line.dedup_by(|a, b| a.distance(*b) < 0.05);
            if let (true, Some(&from), Some(&to)) = (line.len() > 1, line.first(), line.last()) {
                out.push(Bit { pattern, from, controls: fit::curve(&line, LOOSE, 8), to });
            }
            k = end;
        }
    }

    /// The straight way from one place of the cloth to another, over the seams between them.
    fn way_over(&self, skin: &Skin, from: Spot, to: Spot, out: &mut Vec<Bit>) -> Result<(), CommandError> {
        let way = skin.path(from, to).ok_or_else(|| {
            refused("there is no way over the cloth between two of the points: sew the pieces and drape them first")
        })?;
        let mut dots: Vec<(Id, Vec2)> = Vec::new();
        for w in way.windows(2).filter(|w| w[0].distance(w[1]) > 1e-3) {
            let Some(spot) = skin.nearest((w[0] + w[1]) * 0.5) else { continue };
            for p in w {
                dots.extend(self.on_piece(skin.spot(spot.triangle as usize, *p)));
            }
        }
        self.bits_through(&dots, out);
        Ok(())
    }

    /// What a command asks to be drawn, as lines of the pieces.
    fn drawn_args(&mut self, a: &Args<'_>) -> Result<Vec<Drawn>, CommandError> {
        let places = a.places("places", limits::MAX_POINTS)?;
        let curves = a.ids("curves", limits::MAX_POINTS)?;
        let closed = a.flag("closed")?.unwrap_or(false);
        let seen = a.flag("seen")?.unwrap_or(false);
        let reach = a.number("reach", 0.0, 60.0)?.unwrap_or(ON_RIM);
        let n = places.len();
        if n < if closed { 3 } else { 2 } {
            return Err(CommandError::bad("a line takes two places at least, and a shape three"));
        }
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let loose = Skin { points: cloth.positions_mm(), triangles: cloth.triangles.clone() };
        let spot = |p: &Vec3| loose.nearest(*p).ok_or_else(|| refused("there is no cloth there"));
        let spots: Vec<Spot> = places.iter().map(spot).collect::<Result<_, _>>()?;
        let on: Vec<(Id, Vec2)> = spots
            .iter()
            .map(|s| self.on_piece(*s).ok_or_else(|| refused("there is no cloth there")))
            .collect::<Result<_, _>>()?;
        let open_end = |k: usize| !closed && (k == 0 || k + 1 == n);
        let at: Vec<Vec2> = (0..n)
            .map(|k| if open_end(k) { self.to_rim(on[k].0, on[k].1, reach) } else { on[k].1 })
            .collect();
        let round = |k: usize| curves.contains(&(k as u32)) && !open_end(k);
        // From corner to corner; a shape without one begins at its first point.
        let first = (0..n).find(|&k| !round(k)).unwrap_or(0);
        let total = if closed { n } else { n - 1 };
        let welded = Skin::of_cloth(cloth);
        let mut bits: Vec<Bit> = Vec::new();
        let mut k = 0;
        while k < total {
            let from = (first + k) % n;
            let long = (1..=total - k).find(|&j| !round((from + j) % n)).unwrap_or(total - k);
            let stops: Vec<usize> = (0..=long).map(|j| (from + j) % n).collect();
            k += long;
            let (s, e) = (stops[0], stops[long]);
            if seen {
                self.as_seen(&places, &stops, &mut bits)?;
            } else if stops.iter().all(|&j| on[j].0 == on[s].0) {
                let through: Vec<Vec2> = stops[1..long].iter().map(|&j| at[j]).collect();
                let controls =
                    if long > 1 { geom::spline_controls(at[s], &through, at[e]) } else { Vec::new() };
                bits.push(Bit { pattern: on[s].0, from: at[s], controls, to: at[e] });
            } else if long == 1 {
                self.way_over(&welded, spots[s], spots[e], &mut bits)?;
            } else {
                // A smooth line in the room, laid on the cloth.
                let mut dots = Vec::new();
                for w in 0..long {
                    let p = |j: usize| places[stops[j.min(long)]];
                    let (a0, a1) = (p(w), p(w + 1));
                    let before = if w == 0 { a0 * 2.0 - a1 } else { p(w - 1) };
                    let after = if w + 2 > long { a1 * 2.0 - a0 } else { p(w + 2) };
                    let parts = (a0.distance(a1) / 9.0).ceil().clamp(2.0, 60.0) as usize;
                    for i in 0..parts + usize::from(w + 1 == long) {
                        let t = i as f32 / parts as f32;
                        let (t2, t3) = (t * t, t * t * t);
                        let q = (a0 * 2.0
                            + (a1 - before) * t
                            + (before * 2.0 - a0 * 5.0 + a1 * 4.0 - after) * t2
                            + (a0 * 3.0 - before - a1 * 3.0 + after) * t3)
                            * 0.5;
                        dots.extend(loose.nearest(q).and_then(|s| self.on_piece(s)));
                    }
                }
                self.bits_through(&dots, &mut bits);
            }
        }
        let lines = self.join_bits(bits);
        if lines.is_empty() {
            return Err(refused("the line is too short"));
        }
        if a.flag("symmetric")?.unwrap_or(false) {
            return Ok(self.both_sides(lines));
        }
        Ok(lines)
    }

    /// A line that is straight, or smooth, for the camera, and falls on the cloth that is seen under it.
    fn as_seen(&self, places: &[Vec3], stops: &[usize], out: &mut Vec<Bit>) -> Result<(), CommandError> {
        let camera = &self.seeing.look.camera;
        let parallel = camera.parallel;
        let (eye, _, _, forward) = camera.frame();
        let mut dots = Vec::new();
        for w in stops.windows(2) {
            let (a, b) = (places[w[0]], places[w[1]]);
            let parts = (a.distance(b) / 6.0).ceil().clamp(2.0, 400.0) as usize;
            for k in 0..=parts {
                let p = a.lerp(b, k as f32 / parts as f32);
                let (from, way) = if parallel { (p - forward * 5_000.0, forward) } else { (eye, p - eye) };
                if let Some((_, hit, piece)) = self.pick_shown(from, way) {
                    let pattern = self.cloth.as_ref().map(|c| c.pieces[piece].pattern);
                    let Some(lie) = self.cloth.as_ref().zip(pattern) else { continue };
                    let spot = nearest_on(lie.0, lie.1, hit);
                    dots.extend(spot.and_then(|s| self.on_piece(s)));
                }
            }
        }
        if dots.len() < 2 {
            return Err(refused("there is no cloth under the line as it is seen"));
        }
        self.bits_through(&dots, out);
        Ok(())
    }

    /// Stretches that follow one another on a piece, as one line.
    fn join_bits(&self, bits: Vec<Bit>) -> Vec<Drawn> {
        let mut out: Vec<Drawn> = Vec::new();
        for b in bits {
            let long = if b.controls.is_empty() {
                b.from.distance(b.to)
            } else {
                geom::polyline_length(&geom::bezier_polyline(b.from, &b.controls, b.to))
            };
            if long < 0.5 {
                continue;
            }
            if let Some(line) = out.last_mut().filter(|l| l.pattern == b.pattern) {
                let last = line.corners.len() - 1;
                if line.corners[last].0.distance(b.from) < 0.5 {
                    line.corners[last].1 = b.controls;
                    line.corners.push((b.to, Vec::new()));
                    continue;
                }
            }
            let corners = vec![(b.from, b.controls), (b.to, Vec::new())];
            out.push(Drawn { pattern: b.pattern, corners, closed: false });
        }
        // Round again on the piece it began on.
        if out.len() > 1 {
            let (first, last) = (&out[0], &out[out.len() - 1]);
            let meets = last.corners[last.corners.len() - 1].0.distance(first.corners[0].0) < 0.5;
            if first.pattern == last.pattern && meets {
                let head = out.remove(0);
                if let Some(tail) = out.last_mut() {
                    tail.corners.pop();
                    tail.corners.extend(head.corners);
                }
            }
        }
        for l in &mut out {
            let n = l.corners.len();
            if n > 3 && l.corners[0].0.distance(l.corners[n - 1].0) < 0.5 {
                l.corners.pop();
                l.closed = true;
            } else if n == 3 && l.corners[0].0.distance(l.corners[2].0) < 0.5 {
                // There and back again: two arcs are a shape once each has a corner more.
                l.corners.pop();
                l.closed = true;
                let mut points: Vec<Point> = l
                    .corners
                    .iter()
                    .map(|(p, c)| Point { id: 0, p: *p, curve: c.clone(), bezier: !c.is_empty() })
                    .collect();
                split_path(&mut points, 0, 0.5, 0);
                l.corners = points.into_iter().map(|p| (p.p, p.curve)).collect();
            } else if n == 2 && l.corners[0].0.distance(l.corners[1].0) < 0.5 && !l.corners[0].1.is_empty() {
                l.corners.pop();
                l.closed = true;
                let (p, c) = l.corners[0].clone();
                let mut points = vec![Point { id: 0, p, curve: c, bezier: true }];
                split_path(&mut points, 0, 0.5, 0);
                split_path(&mut points, 0, 0.5, 0);
                l.corners = points.into_iter().map(|p| (p.p, p.curve)).collect();
            }
        }
        out
    }

    /// Lines with their mirror images: on the piece itself when it is symmetric, or on the piece that is
    /// its mirror image. Linked pieces take care of themselves.
    fn both_sides(&self, lines: Vec<Drawn>) -> Vec<Drawn> {
        let mut out = lines.clone();
        for l in &lines {
            let Some(p) = self.doc.pattern(l.pattern) else { continue };
            if self.doc.twins.iter().any(|t| t.mirrored && t.other(p.id).is_some()) {
                continue;
            }
            let other = self.doc.patterns.iter().filter(|q| q.id != p.id);
            let found = mirror_of(p, p)
                .map(|m| (p.id, m))
                .or_else(|| other.filter_map(|q| Some((q.id, mirror_of(p, q)?))).next());
            let Some((to, m)) = found else { continue };
            let image = l.placed(to, |q| m.at(q));
            let (a, b) = (l.corners[0].0, l.corners[l.corners.len() - 1].0);
            let on_axis = |q: Vec2| to == p.id && m.at(q).distance(q) < 8.0;
            if l.closed && to == p.id && middle(&l.polyline()).distance(middle(&image.polyline())) < 4.0 {
                continue;
            }
            if l.closed || !(on_axis(a) || on_axis(b)) {
                out.push(image);
                continue;
            }
            // It reaches the middle: the two halves are one line.
            let back = |d: &Drawn| {
                let mut points: Vec<Point> = d
                    .corners
                    .iter()
                    .map(|(p, c)| Point { id: 0, p: *p, curve: c.clone(), bezier: !c.is_empty() })
                    .collect();
                cc_core::doc::reverse(&mut points, false);
                points.into_iter().map(|p| (p.p, p.curve)).collect::<Vec<_>>()
            };
            let mut whole = if on_axis(b) { l.corners.clone() } else { back(l) };
            let mut rest = if on_axis(b) { back(&image) } else { image.corners.clone() };
            let last = whole.len() - 1;
            let mid = (whole[last].0 + rest[0].0) * 0.5;
            let shift = [mid - whole[last].0, mid - rest[0].0];
            if let Some(h) = last.checked_sub(1).and_then(|k| whole[k].1.last_mut()) {
                *h += shift[0];
            }
            if let Some(h) = rest[0].1.first_mut() {
                *h += shift[1];
            }
            whole[last] = (mid, std::mem::take(&mut rest[0].1));
            whole.extend(rest.into_iter().skip(1));
            let n = whole.len();
            let round = n > 3 && whole[0].0.distance(whole[n - 1].0) < 8.0;
            if round {
                whole.pop();
            }
            let joined = Drawn { pattern: l.pattern, corners: whole, closed: round };
            if let Some(x) = out.iter_mut().find(|x| x.pattern == l.pattern && x.corners[0].0 == a) {
                *x = joined;
            }
        }
        out
    }

    /// Lines drawn on two linked pieces at once are all put on one of them, and the other follows.
    fn on_one_of_two(&self, lines: Vec<Drawn>) -> Vec<Drawn> {
        let mut out: Vec<Drawn> = Vec::new();
        for l in lines {
            let drawn = |id: Id| out.iter().any(|x| x.pattern == id);
            let twin = self.doc.twins.iter().find_map(|t| Some((t, t.other(l.pattern)?)));
            match twin.filter(|(_, other)| !drawn(l.pattern) && drawn(*other)) {
                None => out.push(l),
                Some((t, other)) => {
                    let image = l.placed(other, |q| if t.mirrored { v2(-q.x, q.y) } else { q });
                    let near = |a: &Drawn| {
                        let line = a.polyline();
                        let far = |&q: &Vec2| geom::distance_to_polyline(q, &line).0;
                        a.pattern == other && image.polyline().iter().map(far).fold(0.0, f32::max) < 8.0
                    };
                    if !out.iter().any(near) {
                        out.push(image);
                    }
                }
            }
        }
        out
    }

    fn draw_on_garment(&mut self, a: &Args<'_>) -> CommandResult {
        let lines = self.drawn_args(a)?;
        let becomes = a.choice("becomes")?.unwrap_or("baseline");
        let mut made = Vec::new();
        for l in self.on_one_of_two(lines) {
            let id = self.push_line(l.pattern, l.corners, l.closed)?;
            self.line_mut(id)?.guide = becomes == "baseline";
            made.push(id);
        }
        let mut pieces = Vec::new();
        if becomes.starts_with("cut") {
            for &id in &made {
                // Cut by a line before it, it may be in parts; what is left of it is cut too.
                if self.line_at(id).is_ok() {
                    let cut = self.cut_along(id, becomes == "cut-sew", true)?;
                    pieces.extend(cut.get("other").cloned());
                }
            }
        }
        let lines = made.iter().map(|&l| l.into()).collect();
        Ok(Json::obj().with("lines", Json::Arr(lines)).with("pieces", Json::Arr(pieces)))
    }

    fn draw_preview(&mut self, a: &Args<'_>) -> CommandResult {
        let lines = self.drawn_args(a)?;
        let Some(cloth) = self.cloth.as_ref() else { return Err(refused("there is no cloth")) };
        let mut length = 0.0;
        let mut out = Vec::new();
        for l in &lines {
            let line = l.polyline();
            length += geom::polyline_length(&line);
            let Some(lie) = Lie::of(cloth, &[l.pattern]) else { continue };
            out.push(path_json(&lie, &line));
        }
        Ok(Json::obj().with("length", length.into()).with("paths", Json::Arr(out)))
    }

    // ---- changing ----------------------------------------------------------------------------

    /// Cuts along a line. With `both`, the piece linked to it is cut along its own copy of the line, and
    /// the parts are linked again.
    pub(in crate::session) fn cut_along(&mut self, line: Id, sew: bool, both: bool) -> CommandResult {
        let (pattern, i) = self.line_at(line)?;
        let twin: Option<(Twin, Id)> =
            self.doc.twins.iter().find_map(|t| Some((*t, t.other(pattern)?))).filter(|_| both);
        let image = twin.and_then(|(_, other)| Some(self.doc.pattern(other)?.inner.get(i)?.id));
        let others: Vec<Twin> = self.doc.twins.clone();
        let mut done = self.cut_line(line, sew)?;
        let (Some((t, other)), Some(image)) = (twin, image) else { return Ok(done) };
        self.doc.twins = others.into_iter().filter(|x| x.other(pattern).is_none()).collect();
        let second = self.cut_line(image, sew)?;
        let part = |j: &Json| j.get("other").and_then(Json::as_u32);
        let (Some(a2), Some(b2)) = (part(&done), part(&second)) else { return Ok(done) };
        let mut linked = 0;
        for (x, y) in [(pattern, other), (a2, b2), (pattern, b2), (a2, other)] {
            if linked < 2 && self.link_pieces(x, y, t.mirrored, t.sewing).is_ok() {
                linked += 1;
            }
        }
        done.set("twins", Json::Arr(vec![other.into(), b2.into()]));
        done.set("linked", (linked == 2).into());
        Ok(done)
    }

    /// Copies a line onto the piece that is the mirror image of its own, or onto the other half of it.
    fn line_to_mirror(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("line")?;
        let (pattern, i) = self.line_at(id)?;
        if self.doc.twins.iter().any(|t| t.other(pattern).is_some()) {
            return Err(refused("the piece is linked to its mirror image: the line is already on it"));
        }
        let p = self.pattern(pattern)?.clone();
        let l = &p.inner[i];
        let n = l.points.len();
        let corners = (0..n)
            .map(|k| {
                let more = k < l.edge_count();
                (
                    l.points[k].p,
                    if more { l.points[k].controls_to(l.points[(k + 1) % n].p) } else { Vec::new() },
                )
            })
            .collect();
        let drawn = Drawn { pattern, corners, closed: l.closed };
        let other = self.doc.patterns.iter().filter(|q| q.id != pattern);
        let found = other
            .filter_map(|q| Some((q.id, mirror_of(&p, q)?)))
            .next()
            .or_else(|| mirror_of(&p, &p).map(|m| (pattern, m)));
        let (to, m) =
            found.ok_or_else(|| refused("no piece is the mirror image of that one, nor is it symmetric"))?;
        let image = drawn.placed(to, |q| m.at(q));
        let made = self.push_line(to, image.corners, image.closed)?;
        let like = l.clone();
        let copy = self.line_mut(made)?;
        *copy = Inner { id: copy.id, points: std::mem::take(&mut copy.points), ..like };
        self.check_pattern(to)?;
        Ok(Json::obj().with("line", made.into()).with("pattern", to.into()))
    }

    /// Puts a point on an edge for it to pass through, without a corner.
    fn add_curve_point(&mut self, a: &Args<'_>) -> CommandResult {
        let at = a.number("at", 0.01, 0.99)?.unwrap_or(0.5);
        let (pattern, point) = (a.need_id("pattern")?, a.need_id("point")?);
        let c = limits::COORD;
        let to = match (a.number("x", -c, c)?, a.number("y", -c, c)?) {
            (Some(x), Some(y)) => Some(v2(x, y)),
            _ => None,
        };
        let (path, i) = self.edge_path_mut(pattern, point)?;
        let end = path[(i + 1) % path.len()].p;
        let p = &mut path[i];
        if p.curve.len() + 3 > limits::MAX_CURVE_POINTS {
            return Err(refused("the edge already has as many curve points as it can hold"));
        }
        if p.bezier {
            let (first, q, second) = geom::split_bezier(p.p, &p.curve, end, at);
            p.curve = first;
            p.curve.push(q);
            p.curve.extend(second);
            if let Some(to) = to {
                let k = p.curve.iter().position(|x| *x == q).expect("it was just put there");
                let by = to - q;
                p.curve[k - 1..=k + 1].iter_mut().for_each(|x| *x += by);
            }
        } else {
            let line = geom::edge_polyline(p.p, &p.curve, end);
            let place = |q: Vec2| geom::distance_to_polyline(q, &line).1;
            let k = p.curve.iter().filter(|q| place(**q) < at).count();
            p.curve.insert(k, to.unwrap_or(geom::point_at(&line, at)));
        }
        self.check_pattern(pattern)?;
        Ok(Json::obj())
    }

    // ---- picking -----------------------------------------------------------------------------

    /// What is on the cloth under a ray: the place, the edge near it, and the line, its edge and its point.
    fn draw_pick(&mut self, a: &Args<'_>) -> CommandResult {
        let (origin, direction) = ray(a)?;
        self.ensure_cloth()?;
        let Some((_, hit, piece)) = self.pick_shown(origin, direction) else {
            return Ok(Json::obj().with("hit", false.into()));
        };
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let pattern = cloth.pieces[piece].pattern;
        let spot = nearest_on(cloth, pattern, hit).ok_or_else(|| refused("there is no cloth there"))?;
        let (_, at) = self.on_piece(spot).ok_or_else(|| refused("there is no cloth there"))?;
        let p = self.pattern(pattern)?;
        let mut out = Json::obj()
            .with("hit", true.into())
            .with("pattern", pattern.into())
            .with("x", at.x.into())
            .with("y", at.y.into())
            .with("at", triple(hit));
        let nearest = |edges: Vec<(Id, Vec<Vec2>)>| {
            let far = edges.into_iter().map(|(point, line)| (geom::distance_to_polyline(at, &line), point));
            far.min_by(|x, y| x.0 .0.total_cmp(&y.0 .0))
        };
        let edge_json = |((off, share), point): ((f32, f32), Id)| {
            Json::obj().with("point", point.into()).with("at", share.into()).with("off", off.into())
        };
        if let Some(edge) =
            nearest((0..p.points.len()).map(|i| (p.points[i].id, p.edge_polyline(i))).collect())
        {
            out.set("edge", edge_json(edge));
        }
        let lines = p.inner.iter().filter_map(|l| {
            let edges = (0..l.edge_count()).map(|i| (l.points[i].id, l.edge_polyline(i))).collect();
            Some((nearest(edges)?, l))
        });
        if let Some((edge, l)) = lines.min_by(|x, y| x.0 .0 .0.total_cmp(&y.0 .0 .0)) {
            let end = l.points.iter().map(|q| (q.p.distance(at), q.id)).min_by(|x, y| x.0.total_cmp(&y.0));
            let mut o = edge_json(edge).with("line", l.id.into());
            if let Some((off, id)) = end {
                o.set("near", Json::obj().with("point", id.into()).with("off", off.into()));
            }
            out.set("line", o);
        }
        Ok(out)
    }

    /// A line of a piece as it lies on the cloth: its way, its points and its length.
    fn drawn_line(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("line")?;
        let (pattern, i) = self.line_at(id)?;
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let lie = Lie::of(cloth, &[pattern]).ok_or_else(|| refused("the piece has no cloth"))?;
        let l = &self.pattern(pattern)?.inner[i];
        let edges = (0..l.edge_count()).map(|k| {
            let line = l.edge_polyline(k);
            path_json(&lie, &line)
                .with("point", l.points[k].id.into())
                .with("length", geom::polyline_length(&line).into())
        });
        let point = |id: Id, q: Vec2, curve: bool| {
            Json::obj()
                .with("point", id.into())
                .with("at", triple(lie.at(q).0))
                .with("x", q.x.into())
                .with("y", q.y.into())
                .with("curve", curve.into())
        };
        // The corners, and the points an edge passes through without one, by the corner it starts at.
        let mut points: Vec<Json> = l.points.iter().map(|p| point(p.id, p.p, false)).collect();
        for p in l.points.iter().take(l.edge_count()).filter(|p| !p.bezier) {
            points.extend(p.curve.iter().map(|&q| point(p.id, q, true)));
        }
        Ok(Json::obj()
            .with("pattern", pattern.into())
            .with("length", geom::polyline_length(&l.polyline()).into())
            .with("edges", Json::Arr(edges.collect()))
            .with("points", Json::Arr(points)))
    }

    /// The outline of a piece as it lies on the cloth: each edge's way and the corners.
    fn drawn_outline(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        self.pattern(pattern)?;
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let lie = Lie::of(cloth, &[pattern]).ok_or_else(|| refused("the piece has no cloth"))?;
        let p = self.pattern(pattern)?;
        let edges = (0..p.points.len())
            .map(|i| path_json(&lie, &p.edge_polyline(i)).with("point", p.points[i].id.into()));
        let corners =
            p.points.iter().map(|q| Json::obj().with("point", q.id.into()).with("at", triple(lie.at(q.p).0)));
        Ok(Json::obj()
            .with("pattern", pattern.into())
            .with("edges", Json::Arr(edges.collect()))
            .with("points", Json::Arr(corners.collect())))
    }

    /// The baselines, where they lie on the cloth, as pairs of points.
    pub(in crate::session) fn guide_lines(&mut self) -> Vec<Vec3> {
        let Some(cloth) = &self.cloth else { return Vec::new() };
        let made_of = (self.revision, cloth.triangles.len());
        if self.design.guides.as_ref().is_none_or(|g| (g.0, g.1) != made_of) {
            let mut found = Vec::new();
            for p in &self.doc.as_worn().patterns {
                let mut guides = p.inner.iter().filter(|l| l.guide).peekable();
                if guides.peek().is_none() {
                    continue;
                }
                let Some(lie) = Lie::of(cloth, &[p.id]) else { continue };
                for l in guides {
                    let mut line = l.polyline();
                    if l.closed {
                        line.extend(line.first().copied());
                    }
                    let parts = (geom::polyline_length(&line) / 8.0).ceil().clamp(1.0, 800.0) as usize;
                    let spots: Vec<Spot> =
                        geom::resample(&line, parts).into_iter().map(|q| lie.spot(q)).collect();
                    found.extend(spots.windows(2).map(|w| (p.id, [w[0], w[1]])));
                }
            }
            self.design.guides = Some((made_of.0, made_of.1, found));
        }
        let Some((_, _, lines)) = &self.design.guides else { return Vec::new() };
        if lines.is_empty() {
            return Vec::new();
        }
        let (pos, normals) = (cloth.positions_mm(), cloth.normals());
        let at = |s: &Spot| {
            let corners = cloth.triangles[s.triangle as usize];
            (0..3).fold(Vec3::ZERO, |p, c| {
                let i = corners[c] as usize;
                p + (pos[i] + normals[i] * 0.9) * s.weights[c]
            })
        };
        let shown = lines.iter().filter(|l| self.seeing.look.shows_piece(l.0));
        shown.flat_map(|(_, ends)| [at(&ends[0]), at(&ends[1])]).collect()
    }
}

/// The spot of one piece's cloth nearest to a place of the room.
fn nearest_on(cloth: &cc_sim::cloth::Cloth, pattern: Id, p: Vec3) -> Option<Spot> {
    let piece = cloth.pieces.iter().find(|q| q.pattern == pattern)?;
    let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
    let skin = Skin { points: cloth.positions_mm(), triangles: cloth.triangles[range].to_vec() };
    let spot = skin.nearest(p)?;
    Some(Spot { triangle: spot.triangle + piece.first_triangle, ..spot })
}

fn path_json(lie: &Lie<'_>, line: &[Vec2]) -> Json {
    let parts = (geom::polyline_length(line) / 10.0).ceil().clamp(1.0, 600.0) as usize;
    let flat = geom::resample(line, parts).into_iter().map(|q| lie.at(q).0);
    Json::obj().with(
        "path",
        Json::Arr(flat.flat_map(|p| [Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)]).collect()),
    )
}
