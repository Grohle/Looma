//! 2D geometry for patterns: curves through points, polylines and polygons.

use crate::math::{v2, Vec2};

/// How many straight pieces a curved span between two neighbouring points is cut into before
/// anything measures or resamples it. Fine enough that the polyline's length is within 0.01 % of
/// the curve's for any curvature a pattern has.
const SPAN_STEPS: usize = 24;

/// The polyline of one outline edge: from `start` to `end`, passing through every point of
/// `through` in order, as a smooth curve (a centripetal Catmull-Rom spline, which never loops or
/// overshoots between unevenly spaced points). With no points in between it is the straight segment.
///
/// The result always starts exactly at `start` and ends exactly at `end`.
pub fn edge_polyline(start: Vec2, through: &[Vec2], end: Vec2) -> Vec<Vec2> {
    let Some(pts) = spline_points(start, through, end) else {
        return vec![start, end];
    };
    let n = pts.len();
    let mut out = Vec::with_capacity((n - 1) * SPAN_STEPS + 1);
    out.push(pts[0]);
    for i in 0..n - 1 {
        let [p0, p1, p2, p3] = neighbours(&pts, i);
        for s in 1..=SPAN_STEPS {
            let t = s as f32 / SPAN_STEPS as f32;
            out.push(if s == SPAN_STEPS { p2 } else { catmull_rom(p0, p1, p2, p3, t) });
        }
    }
    out
}

/// The points a spline edge really goes through; `None` when it is a straight segment.
fn spline_points(start: Vec2, through: &[Vec2], end: Vec2) -> Option<Vec<Vec2>> {
    if through.is_empty() {
        return None;
    }
    let mut pts = Vec::with_capacity(through.len() + 2);
    pts.push(start);
    for &p in through {
        // Coincident neighbours would give a zero-length knot interval; drop them.
        if pts.last().is_some_and(|&l: &Vec2| l.distance(p) > 1e-4) {
            pts.push(p);
        }
    }
    if pts.last().is_some_and(|&l| l.distance(end) > 1e-4) {
        pts.push(end);
    } else {
        *pts.last_mut().unwrap_or(&mut v2(0.0, 0.0)) = end;
    }
    (pts.len() >= 3).then_some(pts)
}

/// The span from point `i` to the next, with a point on either side of it.
fn neighbours(pts: &[Vec2], i: usize) -> [Vec2; 4] {
    let n = pts.len();
    // The curve has no neighbours beyond its ends: mirror the next point through the end.
    let p0 = if i == 0 { pts[0] * 2.0 - pts[1] } else { pts[i - 1] };
    let p3 = if i + 2 < n { pts[i + 2] } else { pts[n - 1] * 2.0 - pts[n - 2] };
    [p0, pts[i], pts[i + 1], p3]
}

/// The spline through `through` written as cubic Bézier spans: the same curve, as the control
/// points `bezier_polyline` takes. A straight edge has none.
pub fn spline_controls(start: Vec2, through: &[Vec2], end: Vec2) -> Vec<Vec2> {
    let Some(pts) = spline_points(start, through, end) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity((pts.len() - 1) * 3);
    for i in 0..pts.len() - 1 {
        let [p0, p1, p2, p3] = neighbours(&pts, i);
        let knot = |a: Vec2, b: Vec2| a.distance(b).sqrt().max(1e-4);
        let (d1, d2, d3) = (knot(p0, p1), knot(p1, p2), knot(p2, p3));
        let c1 = (p2 * (d1 * d1) - p0 * (d2 * d2) + p1 * (2.0 * d1 * d1 + 3.0 * d1 * d2 + d2 * d2))
            / (3.0 * d1 * (d1 + d2));
        let c2 = (p1 * (d3 * d3) - p3 * (d2 * d2) + p2 * (2.0 * d3 * d3 + 3.0 * d3 * d2 + d2 * d2))
            / (3.0 * d3 * (d3 + d2));
        if i > 0 {
            out.push(p1);
        }
        out.extend([c1, c2]);
    }
    out
}

/// Whether a list of control points describes cubic spans: two handles for the first, then a point
/// on the curve and two handles for each one more.
pub fn are_controls(controls: &[Vec2]) -> bool {
    controls.len() % 3 == 2
}

fn cubic(p: [Vec2; 4], t: f32) -> Vec2 {
    let u = 1.0 - t;
    p[0] * (u * u * u) + p[1] * (3.0 * u * u * t) + p[2] * (3.0 * u * t * t) + p[3] * (t * t * t)
}

/// The spans of a Bézier edge, each as its two ends and the handles between them.
fn spans(start: Vec2, controls: &[Vec2], end: Vec2) -> Vec<[Vec2; 4]> {
    let mut all = Vec::with_capacity(controls.len() + 2);
    all.push(start);
    all.extend_from_slice(controls);
    all.push(end);
    (0..all.len() / 3).map(|k| [all[3 * k], all[3 * k + 1], all[3 * k + 2], all[3 * k + 3]]).collect()
}

/// The polyline of an edge drawn with handles, as the pen draws them. See `are_controls`.
pub fn bezier_polyline(start: Vec2, controls: &[Vec2], end: Vec2) -> Vec<Vec2> {
    if !are_controls(controls) {
        return vec![start, end];
    }
    let mut out = vec![start];
    for span in spans(start, controls, end) {
        for s in 1..=SPAN_STEPS {
            out.push(if s == SPAN_STEPS { span[3] } else { cubic(span, s as f32 / SPAN_STEPS as f32) });
        }
    }
    out
}

/// Cuts a Bézier edge in two at `at` (a share of its length) without changing its shape: the
/// controls of the first part, the point of the cut, the controls of the second.
pub fn split_bezier(start: Vec2, controls: &[Vec2], end: Vec2, at: f32) -> (Vec<Vec2>, Vec2, Vec<Vec2>) {
    let line = bezier_polyline(start, controls, end);
    let target = polyline_length(&line) * at.clamp(0.0, 1.0);
    // Which piece of the polyline the cut falls in gives the span and the parameter in it.
    let (mut walked, mut piece, mut part) = (0.0, line.len() - 2, 1.0);
    for (i, w) in line.windows(2).enumerate() {
        let length = w[0].distance(w[1]);
        if walked + length >= target && length > 0.0 {
            (piece, part) = (i, (target - walked) / length);
            break;
        }
        walked += length;
    }
    let k = piece / SPAN_STEPS;
    let t = ((piece % SPAN_STEPS) as f32 + part) / SPAN_STEPS as f32;
    let span = spans(start, controls, end)[k];
    let mix = |a: Vec2, b: Vec2| a * (1.0 - t) + b * t;
    let (a, b, c) = (mix(span[0], span[1]), mix(span[1], span[2]), mix(span[2], span[3]));
    let (d, e) = (mix(a, b), mix(b, c));
    let mut first = controls[..3 * k].to_vec();
    first.extend([a, d]);
    let mut second = vec![e, c];
    second.extend_from_slice(&controls[3 * k + 2..]);
    (first, mix(d, e), second)
}

/// A point of the centripetal Catmull-Rom span between `p1` and `p2`, at `t` in `[0, 1]`.
fn catmull_rom(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    // Knot intervals are the square roots of the chord lengths (alpha = 0.5).
    let knot = |a: Vec2, b: Vec2| a.distance(b).sqrt().max(1e-4);
    let t0 = 0.0;
    let t1 = t0 + knot(p0, p1);
    let t2 = t1 + knot(p1, p2);
    let t3 = t2 + knot(p2, p3);
    let u = t1 + (t2 - t1) * t;
    let a1 = p0 * ((t1 - u) / (t1 - t0)) + p1 * ((u - t0) / (t1 - t0));
    let a2 = p1 * ((t2 - u) / (t2 - t1)) + p2 * ((u - t1) / (t2 - t1));
    let a3 = p2 * ((t3 - u) / (t3 - t2)) + p3 * ((u - t2) / (t3 - t2));
    let b1 = a1 * ((t2 - u) / (t2 - t0)) + a2 * ((u - t0) / (t2 - t0));
    let b2 = a2 * ((t3 - u) / (t3 - t1)) + a3 * ((u - t1) / (t3 - t1));
    b1 * ((t2 - u) / (t2 - t1)) + b2 * ((u - t1) / (t2 - t1))
}

pub fn polyline_length(pts: &[Vec2]) -> f32 {
    pts.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// A line moved sideways by `distance`, to the right of the way it runs (outwards, for an outline
/// that runs counter-clockwise).
pub fn offset_polyline(pts: &[Vec2], distance: f32) -> Vec<Vec2> {
    if distance == 0.0 || pts.len() < 2 {
        return pts.to_vec();
    }
    let side = |a: Vec2, b: Vec2| {
        let d = (b - a).normalized();
        v2(d.y, -d.x)
    };
    (0..pts.len())
        .map(|i| {
            let before = if i > 0 { side(pts[i - 1], pts[i]) } else { side(pts[0], pts[1]) };
            let after = if i + 1 < pts.len() { side(pts[i], pts[i + 1]) } else { before };
            let n = (before + after).normalized();
            // Where the line turns the offset is a little longer, so its sides stay at the distance.
            pts[i] + n * (distance / n.dot(before).max(0.5))
        })
        .collect()
}

/// The part of a polyline between two shares of its length, ends included.
pub fn part(pts: &[Vec2], from: f32, to: f32) -> Vec<Vec2> {
    let total = polyline_length(pts);
    let (start, end) = (total * from, total * to);
    let mut out = vec![if from <= 0.0 { pts[0] } else { point_at(pts, from) }];
    let mut walked = 0.0;
    for w in pts.windows(2) {
        walked += w[0].distance(w[1]);
        if walked > start + 1e-3 && walked < end - 1e-3 {
            out.push(w[1]);
        }
    }
    out.push(if to >= 1.0 { pts[pts.len() - 1] } else { point_at(pts, to) });
    out
}

/// `n + 1` points evenly spaced by arc length along the polyline, ends included exactly.
pub fn resample(pts: &[Vec2], n: usize) -> Vec<Vec2> {
    let n = n.max(1);
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else {
        return Vec::new();
    };
    let total = polyline_length(pts);
    let mut out = Vec::with_capacity(n + 1);
    out.push(first);
    if total <= 1e-9 {
        out.resize(n + 1, first);
        return out;
    }
    let mut seg = 0usize;
    let mut seg_start = 0.0f32; // arc length at pts[seg]
    for k in 1..n {
        let target = total * k as f32 / n as f32;
        loop {
            let len = pts[seg].distance(pts[seg + 1]);
            if seg_start + len >= target || seg + 2 >= pts.len() {
                let t = if len > 1e-12 { ((target - seg_start) / len).clamp(0.0, 1.0) } else { 0.0 };
                out.push(pts[seg].lerp(pts[seg + 1], t));
                break;
            }
            seg_start += len;
            seg += 1;
        }
    }
    out.push(last);
    out
}

/// The point at arc-length fraction `t` (0 at the start, 1 at the end) of the polyline.
pub fn point_at(pts: &[Vec2], t: f32) -> Vec2 {
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else {
        return Vec2::ZERO;
    };
    let total = polyline_length(pts);
    if total <= 1e-9 || t <= 0.0 {
        return first;
    }
    if t >= 1.0 {
        return last;
    }
    let target = total * t;
    let mut acc = 0.0;
    for w in pts.windows(2) {
        let len = w[0].distance(w[1]);
        if acc + len >= target && len > 1e-12 {
            return w[0].lerp(w[1], (target - acc) / len);
        }
        acc += len;
    }
    last
}

/// Signed area of a closed polygon: positive when its points run counter-clockwise.
pub fn signed_area(poly: &[Vec2]) -> f32 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    // Summed in f64: a pattern is metres wide and the terms are products of millimetres.
    let mut sum = 0.0f64;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        sum += a.x as f64 * b.y as f64 - b.x as f64 * a.y as f64;
    }
    (sum * 0.5) as f32
}

/// Whether `p` lies inside the closed polygon (points on the boundary may fall either way).
pub fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    let mut inside = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// The closest point to `p` on the segment `a`-`b`, and its position `t` in `[0, 1]` along it.
pub fn closest_on_segment(p: Vec2, a: Vec2, b: Vec2) -> (Vec2, f32) {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq <= 1e-12 {
        return (a, 0.0);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    (a + ab * t, t)
}

/// Distance from `p` to the nearest point of an open polyline, and the arc-length fraction there.
pub fn distance_to_polyline(p: Vec2, pts: &[Vec2]) -> (f32, f32) {
    let total = polyline_length(pts);
    let mut best = (f32::INFINITY, 0.0);
    let mut acc = 0.0;
    for w in pts.windows(2) {
        let len = w[0].distance(w[1]);
        let (q, t) = closest_on_segment(p, w[0], w[1]);
        let d = p.distance(q);
        if d < best.0 {
            best = (d, if total > 1e-9 { (acc + len * t) / total } else { 0.0 });
        }
        acc += len;
    }
    best
}

/// Distance from `p` to the boundary of a closed polygon.
pub fn distance_to_polygon(p: Vec2, poly: &[Vec2]) -> f32 {
    let n = poly.len();
    let mut best = f32::INFINITY;
    for i in 0..n {
        let (q, _) = closest_on_segment(p, poly[i], poly[(i + 1) % n]);
        best = best.min(p.distance(q));
    }
    best
}

/// Smallest axis-aligned box around the points: `(min, max)`. Empty input gives a zero box.
pub fn bounds(pts: &[Vec2]) -> (Vec2, Vec2) {
    let Some(&first) = pts.first() else {
        return (Vec2::ZERO, Vec2::ZERO);
    };
    pts.iter().fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)))
}

/// Whether the open segments `a`-`b` and `c`-`d` cross at a point interior to both.
pub fn segments_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let o = |p: Vec2, q: Vec2, r: Vec2| {
        (q.x as f64 - p.x as f64) * (r.y as f64 - p.y as f64)
            - (q.y as f64 - p.y as f64) * (r.x as f64 - p.x as f64)
    };
    let d1 = o(a, b, c);
    let d2 = o(a, b, d);
    let d3 = o(c, d, a);
    let d4 = o(c, d, b);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Where the segments `a`-`b` and `c`-`d` meet, as shares of each, ends included.
pub fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)> {
    let (r, s) = (b - a, d - c);
    let den = r.cross(s) as f64;
    if den.abs() < 1e-9 {
        return None;
    }
    let t = ((c - a).cross(s) as f64 / den) as f32;
    let u = ((c - a).cross(r) as f64 / den) as f32;
    let within = -1e-5..=1.0 + 1e-5;
    (within.contains(&t) && within.contains(&u)).then(|| (t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
}

/// Whether a closed polygon crosses itself anywhere.
pub fn self_intersects(poly: &[Vec2]) -> bool {
    let n = poly.len();
    for i in 0..n {
        for j in i + 1..n {
            // Neighbouring sides share a point and cannot cross properly.
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            if segments_cross(poly[i], poly[(i + 1) % n], poly[j], poly[(j + 1) % n]) {
                return true;
            }
        }
    }
    false
}

/// Circumference of an ellipse with half-axes `a` and `b` (Ramanujan's second approximation,
/// accurate to a few parts per million for any body cross-section).
pub fn ellipse_circumference(a: f32, b: f32) -> f32 {
    let h = ((a - b) / (a + b)).powi(2);
    std::f32::consts::PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_edge_is_two_points() {
        assert_eq!(edge_polyline(v2(0.0, 0.0), &[], v2(10.0, 0.0)), vec![v2(0.0, 0.0), v2(10.0, 0.0)]);
    }

    #[test]
    fn curve_passes_through_its_points_and_ends() {
        let through = [v2(30.0, 20.0), v2(70.0, 20.0)];
        let line = edge_polyline(v2(0.0, 0.0), &through, v2(100.0, 0.0));
        assert_eq!(line[0], v2(0.0, 0.0));
        assert_eq!(*line.last().unwrap(), v2(100.0, 0.0));
        for p in through {
            assert!(line.iter().any(|q| q.distance(p) < 1e-3), "curve misses {p:?}");
        }
        // Smooth: no turn between neighbouring pieces sharper than a few degrees.
        for w in line.windows(3) {
            let a = (w[1] - w[0]).normalized();
            let b = (w[2] - w[1]).normalized();
            assert!(a.dot(b) > 0.98, "kink at {:?}", w[1]);
        }
    }

    #[test]
    fn curve_through_collinear_points_is_the_straight_line() {
        let line = edge_polyline(v2(0.0, 0.0), &[v2(25.0, 0.0), v2(60.0, 0.0)], v2(100.0, 0.0));
        assert!((polyline_length(&line) - 100.0).abs() < 1e-3);
        assert!(line.iter().all(|p| p.y.abs() < 1e-4));
    }

    #[test]
    fn duplicate_curve_points_do_not_break_it() {
        let line = edge_polyline(v2(0.0, 0.0), &[v2(50.0, 10.0), v2(50.0, 10.0)], v2(100.0, 0.0));
        assert!(line.iter().all(|p| p.is_finite()));
        let line = edge_polyline(v2(0.0, 0.0), &[v2(0.0, 0.0), v2(100.0, 0.0)], v2(100.0, 0.0));
        assert!(line.iter().all(|p| p.is_finite()));
    }

    #[test]
    fn resample_is_even_and_keeps_ends() {
        let line = [v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 30.0)];
        let r = resample(&line, 8);
        assert_eq!(r.len(), 9);
        assert_eq!(r[0], line[0]);
        assert_eq!(r[8], line[2]);
        assert!((r[2] - v2(10.0, 0.0)).length() < 1e-4);
        assert!((r[5] - v2(10.0, 15.0)).length() < 1e-4);
        assert_eq!(point_at(&line, 0.25), v2(10.0, 0.0));
    }

    #[test]
    fn area_sign_and_containment() {
        let square = [v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0), v2(0.0, 10.0)];
        assert_eq!(signed_area(&square), 100.0);
        let mut rev = square;
        rev.reverse();
        assert_eq!(signed_area(&rev), -100.0);
        assert!(point_in_polygon(v2(5.0, 5.0), &square));
        assert!(!point_in_polygon(v2(15.0, 5.0), &square));
        assert!((distance_to_polygon(v2(5.0, 2.0), &square) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn bow_tie_intersects_itself() {
        let bow = [v2(0.0, 0.0), v2(10.0, 10.0), v2(10.0, 0.0), v2(0.0, 10.0)];
        assert!(self_intersects(&bow));
        let square = [v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0), v2(0.0, 10.0)];
        assert!(!self_intersects(&square));
    }

    #[test]
    fn ellipse_circumference_matches_a_circle() {
        let c = ellipse_circumference(100.0, 100.0);
        assert!((c - 2.0 * std::f32::consts::PI * 100.0).abs() < 1e-2);
    }

    #[test]
    fn a_spline_written_as_beziers_is_the_same_curve() {
        let (a, b) = (v2(0.0, 0.0), v2(300.0, 40.0));
        let through = [v2(60.0, 90.0), v2(110.0, 100.0), v2(250.0, -30.0)];
        let spline = edge_polyline(a, &through, b);
        let controls = spline_controls(a, &through, b);
        assert!(are_controls(&controls));
        for p in bezier_polyline(a, &controls, b) {
            let (far, _) = distance_to_polyline(p, &spline);
            assert!(far < 0.15, "{p:?} is {far} mm off the spline");
        }
        assert!(spline_controls(a, &[], b).is_empty());
    }

    #[test]
    fn cutting_a_bezier_keeps_its_shape() {
        let (a, b) = (v2(0.0, 0.0), v2(200.0, 0.0));
        let controls = [v2(0.0, 80.0), v2(60.0, 120.0), v2(100.0, 60.0), v2(140.0, 0.0), v2(180.0, -90.0)];
        let whole = bezier_polyline(a, &controls, b);
        // The curve itself strays up to 0.16 mm from its own polyline here: no cut can do better.
        for at in [0.1, 0.5, 0.83] {
            let (first, cut, second) = split_bezier(a, &controls, b, at);
            assert!(are_controls(&first) && are_controls(&second));
            let (left, right) = (bezier_polyline(a, &first, cut), bezier_polyline(cut, &second, b));
            for p in left.iter().chain(&right) {
                let far = distance_to_polyline(*p, &whole).0;
                assert!(far < 0.165, "cut at {at}: {p:?} is {far} mm off");
            }
            let share = polyline_length(&left) / (polyline_length(&left) + polyline_length(&right));
            assert!((share - at).abs() < 0.01, "cut at {share}, asked for {at}");
        }
    }
}
