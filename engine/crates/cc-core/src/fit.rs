//! A smooth curve through a row of points that are nearly one: few handles instead of many points, as a
//! person would have drawn it. After Schneider, "An algorithm for automatically fitting digitized curves"
//! (1990), written anew.

use crate::geom;
use crate::math::Vec2;

/// Whether a row of points is a straight line but for `tolerance`.
pub fn is_straight(points: &[Vec2], tolerance: f32) -> bool {
    let (Some(&a), Some(&b)) = (points.first(), points.last()) else { return true };
    points.iter().all(|&p| geom::closest_on_segment(p, a, b).0.distance(p) <= tolerance)
}

/// The handles of a Bézier edge that passes within `tolerance` of all the points, from the first to the
/// last; none when a straight one does. At most `spans` spans, whatever the tolerance.
pub fn curve(points: &[Vec2], tolerance: f32, spans: usize) -> Vec<Vec2> {
    let mut row: Vec<Vec2> = points.to_vec();
    row.dedup_by(|a, b| a.distance(*b) < 1e-3);
    if row.len() < 3 || is_straight(&row, tolerance) {
        return Vec::new();
    }
    let reach = 0.12 * geom::polyline_length(&row);
    let start = leaving(&row, reach);
    let back: Vec<Vec2> = row.iter().rev().copied().collect();
    let end = leaving(&back, reach);
    let mut out = Vec::new();
    part(&row, start, end, tolerance, spans.max(1), &mut out);
    out
}

/// The direction a row of points leaves its first one, seen over some of its length.
fn leaving(row: &[Vec2], reach: f32) -> Vec2 {
    // A parabola through the start, so that a bend is not flattened into its chord.
    let (mut a, mut b, mut c) = (0.0f32, 0.0f32, 0.0f32);
    let (mut u, mut w) = (Vec2::ZERO, Vec2::ZERO);
    let mut walked = 0.0;
    for k in 1..row.len() {
        walked += row[k].distance(row[k - 1]);
        let (t, d) = (walked, row[k] - row[0]);
        a += t * t;
        b += t * t * t;
        c += t * t * t * t;
        u += d * t;
        w += d * (t * t);
        if walked > reach && k > 2 {
            break;
        }
    }
    let det = a * c - b * b;
    let chord = (row[row.len().min(2) - 1] - row[0]).normalized();
    if det.abs() < 1e-6 * a * c {
        return chord;
    }
    let d = ((u * c - w * b) / det).normalized();
    if d.dot(chord) > 0.3 {
        d
    } else {
        chord
    }
}

fn part(row: &[Vec2], start: Vec2, end: Vec2, tolerance: f32, spans: usize, out: &mut Vec<Vec2>) {
    let n = row.len();
    let (a, b) = (row[0], row[n - 1]);
    let long = geom::polyline_length(row).max(1e-6);
    let mut at: Vec<f32> = vec![0.0; n];
    for k in 1..n {
        at[k] = at[k - 1] + row[k].distance(row[k - 1]) / long;
    }
    let point = |h: [Vec2; 2], t: f32| {
        let s = 1.0 - t;
        a * (s * s * s) + h[0] * (3.0 * s * s * t) + h[1] * (3.0 * s * t * t) + b * (t * t * t)
    };
    let third = a.distance(b) / 3.0;
    let mut best = ([a + start * third, b + end * third], f32::INFINITY, n / 2);
    for _ in 0..8 {
        // How long the two handles are, by least squares.
        let (mut c, mut x) = ([[0.0f32; 2]; 2], [0.0f32; 2]);
        for k in 0..n {
            let (t, s) = (at[k], 1.0 - at[k]);
            let (u, v) = (start * (3.0 * s * s * t), end * (3.0 * s * t * t));
            let rest = row[k] - a * (s * s * s + 3.0 * s * s * t) - b * (t * t * t + 3.0 * s * t * t);
            c[0][0] += u.dot(u);
            c[0][1] += u.dot(v);
            c[1][1] += v.dot(v);
            x[0] += u.dot(rest);
            x[1] += v.dot(rest);
        }
        let det = c[0][0] * c[1][1] - c[0][1] * c[0][1];
        let (mut l, mut r) = (third, third);
        if det.abs() > 1e-9 {
            l = (x[0] * c[1][1] - x[1] * c[0][1]) / det;
            r = (c[0][0] * x[1] - c[0][1] * x[0]) / det;
        }
        if !(l > 0.02 * long && r > 0.02 * long && l < 1.5 * long && r < 1.5 * long) {
            (l, r) = (third, third);
        }
        let h = [a + start * l, b + end * r];
        let (off, where_) = (1..n - 1)
            .map(|k| (point(h, at[k]).distance(row[k]), k))
            .fold((0.0, n / 2), |m, o| if o.0 > m.0 { o } else { m });
        if off < best.1 {
            best = (h, off, where_);
        }
        if off <= tolerance {
            break;
        }
        // Each point's own place on the curve, a step of Newton's nearer.
        for k in 1..n - 1 {
            let (t, s) = (at[k], 1.0 - at[k]);
            let d = (h[0] - a) * (3.0 * s * s) + (h[1] - h[0]) * (6.0 * s * t) + (b - h[1]) * (3.0 * t * t);
            let e = (h[1] - h[0] * 2.0 + a) * (6.0 * s) + (b - h[1] * 2.0 + h[0]) * (6.0 * t);
            let gap = point(h, t) - row[k];
            let slope = d.dot(d) + gap.dot(e);
            if slope.abs() > 1e-6 {
                at[k] = (t - gap.dot(d) / slope).clamp(0.0, 1.0);
            }
        }
    }
    if best.1 <= tolerance || spans == 1 || n < 5 {
        out.extend(best.0);
        return;
    }
    let k = best.2.clamp(2, n - 3);
    let reach = 0.15 * long;
    let before: Vec<Vec2> = row[..=k].iter().rev().copied().collect();
    let d = (leaving(&row[k..], reach) - leaving(&before, reach)).normalized();
    let d = if d == Vec2::ZERO { (row[k + 1] - row[k - 1]).normalized() } else { d };
    part(&row[..=k], start, d * -1.0, tolerance, spans / 2, out);
    out.push(row[k]);
    part(&row[k..], d, end, tolerance, spans - spans / 2, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v2;

    #[test]
    fn a_quarter_of_a_circle_is_one_span() {
        let arc: Vec<Vec2> = (0..=30)
            .map(|k| {
                let (s, c) = (k as f32 / 30.0 * std::f32::consts::FRAC_PI_2).sin_cos();
                v2(100.0 * c, 100.0 * s)
            })
            .collect();
        let h = curve(&arc, 0.5, 8);
        assert_eq!(h.len(), 2, "{h:?}");
        let line = geom::bezier_polyline(arc[0], &h, arc[30]);
        assert!(line.iter().all(|p| (p.length() - 100.0).abs() < 0.6));
        assert!(curve(&[v2(0.0, 0.0), v2(5.0, 0.1), v2(10.0, 0.0)], 0.5, 8).is_empty());
    }

    #[test]
    fn a_wave_takes_several_spans_and_stays_close() {
        let wave: Vec<Vec2> = (0..=120).map(|k| v2(k as f32 * 4.0, 60.0 * (k as f32 * 0.1).sin())).collect();
        let h = curve(&wave, 0.6, 16);
        assert!(geom::are_controls(&h), "{}", h.len());
        assert!(h.len() > 2 && h.len() < 3 * 16);
        let line = geom::bezier_polyline(wave[0], &h, wave[120]);
        for p in &wave {
            assert!(geom::distance_to_polyline(*p, &line).0 < 1.0);
        }
    }
}
