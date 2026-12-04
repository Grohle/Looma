//! Trims on the flat pieces: the lines stitches follow.

use cc_core::doc::Pattern;
use cc_core::geom;
use cc_core::math::{v2, Vec2};
use cc_core::trims::{Corner, Run, StitchStyle, Topstitch};

/// A line at a distance beside a run, on its left or on its other side, its ends `extend`ed carried
/// to the outline however far it is.
pub fn band_line(p: &Pattern, run: &Run, other_side: bool, by: f32, extend: [bool; 2]) -> Vec<Vec2> {
    let mut lines = run.lines(p);
    let mut extend = extend;
    if other_side {
        lines = lines.iter().rev().map(|l| l.iter().rev().copied().collect()).collect();
        extend.swap(0, 1);
    }
    let mut out = inset_lines(p, lines, by, Corner::Curved, [false; 2]);
    if out.len() < 2 || run.closed(p) {
        return out;
    }
    let outline = p.outline();
    let (lo, hi) = geom::bounds(&outline);
    let reach = lo.distance(hi) + 10.0;
    if extend[0] {
        out.reverse();
        to_outline(&mut out, &outline, reach);
        out.reverse();
    }
    if extend[1] {
        to_outline(&mut out, &outline, reach);
    }
    out
}

/// The rows of a topstitch, each a line on its piece, outermost first.
pub fn stitch_rows(p: &Pattern, s: &Topstitch, style: &StitchStyle) -> Vec<Vec<Vec2>> {
    (0..style.rows)
        .map(|row| {
            let by = style.offset + row as f32 * style.gap;
            let lines = s.run.lines(p);
            if s.other_side {
                // Walked backwards, its left is the other side.
                let back = lines.iter().rev().map(|l| l.iter().rev().copied().collect()).collect();
                return inset_lines(p, back, by, s.corner, [s.extend[1], s.extend[0]]);
            }
            inset_lines(p, lines, by, s.corner, s.extend)
        })
        .filter(|l| l.len() > 1)
        .collect()
}

fn part_length(line: &[Vec2]) -> f32 {
    geom::polyline_length(line)
}

/// Where two segments cross, as shares of each.
fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)> {
    let (r, s) = (b - a, d - c);
    let det = r.cross(s);
    if det.abs() < 1e-9 {
        return None;
    }
    let (t, u) = ((c - a).cross(s) / det, (c - a).cross(r) / det);
    ((-1e-5..=1.0 + 1e-5).contains(&t) && (-1e-5..=1.0 + 1e-5).contains(&u)).then_some((t, u))
}

/// A run moved in by a distance. Where it turns a corner the two sides are cut where they cross or
/// taken on until they do; `Curved` rounds that. An end that is `extend`ed is brought to the outline.
pub fn inset(p: &Pattern, run: &Run, by: f32, corner: Corner, extend: [bool; 2]) -> Vec<Vec2> {
    inset_lines(p, run.lines(p), by, corner, extend)
}

fn inset_lines(p: &Pattern, lines: Vec<Vec<Vec2>>, by: f32, corner: Corner, extend: [bool; 2]) -> Vec<Vec2> {
    let sides: Vec<Vec<Vec2>> = lines.iter().map(|l| geom::offset_polyline(l, -by)).collect();
    let closed = sides.len() > 1
        && matches!((lines.first(), lines.last()), (Some(a), Some(b)) if a[0].distance(b[b.len() - 1]) < 1e-2);
    if sides.is_empty() {
        return Vec::new();
    }
    let mut sides = sides;
    let mut joints: Vec<(usize, f32)> = Vec::new();
    let mut out: Vec<Vec2> = Vec::new();
    if by > 0.0 {
        let n = sides.len();
        for k in 0..if closed { n } else { n - 1 } {
            let (i, j) = (k, (k + 1) % n);
            let (a, b) = meet(&sides[i], &sides[j], by);
            (sides[i], sides[j]) = (a, b);
        }
    }
    for side in &sides {
        match out.last() {
            Some(l) if l.distance(side[0]) < 1e-2 => {
                let turn = turn(out[out.len() - 2], side[0], side[1]);
                joints.push((out.len() - 1, turn));
                out.extend_from_slice(&side[1..]);
            }
            _ => out.extend_from_slice(side),
        }
    }
    if corner == Corner::Curved && by > 0.0 {
        let radius = by.max(3.0);
        for &(i, turn) in joints.iter().rev().filter(|j| j.1.abs() > 0.2) {
            round(&mut out, i, radius * (turn.abs() * 0.5).tan().clamp(0.2, 2.0));
        }
    }
    if !closed && by > 0.0 {
        let outline = p.outline();
        let reach = 3.0 * by + 20.0;
        if extend[0] {
            out.reverse();
            to_outline(&mut out, &outline, reach);
            out.reverse();
        }
        if extend[1] {
            to_outline(&mut out, &outline, reach);
        }
    }
    out.dedup_by(|a, b| a.distance(*b) < 1e-3);
    out
}

/// How far a line turns at a point, in radians: to the left is positive.
fn turn(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    let (u, v) = (b - a, c - b);
    u.cross(v).atan2(u.dot(v))
}

/// Two lines moved in, one after the other round a corner, made to meet.
fn meet(a: &[Vec2], b: &[Vec2], by: f32) -> (Vec<Vec2>, Vec<Vec2>) {
    for i in (0..a.len() - 1).rev() {
        for j in 0..b.len() - 1 {
            if let Some((t, _)) = crossing(a[i], a[i + 1], b[j], b[j + 1]) {
                let x = a[i].lerp(a[i + 1], t.clamp(0.0, 1.0));
                let mut first = a[..=i].to_vec();
                first.push(x);
                let mut second = vec![x];
                second.extend_from_slice(&b[j + 1..]);
                return (first, second);
            }
        }
    }
    let (mut first, mut second) = (a.to_vec(), b.to_vec());
    let (end, start) = (a[a.len() - 1], b[0]);
    if end.distance(start) < 1e-3 {
        return (first, second);
    }
    let (u, v) = ((end - a[a.len() - 2]).normalized(), (b[1] - start).normalized());
    let cross = u.cross(v);
    let t = if cross.abs() > 0.05 { (start - end).cross(v) / cross } else { -1.0 };
    let x = if t > 0.0 && t < 4.0 * by { end + u * t } else { (end + start) * 0.5 };
    first.push(x);
    second.insert(0, x);
    (first, second)
}

/// Takes the corner at point `i` off a line, from `reach` before it to `reach` after.
fn round(line: &mut Vec<Vec2>, i: usize, reach: f32) {
    if i == 0 || i + 1 >= line.len() {
        return;
    }
    let (before, after) = (part_length(&line[..=i]), part_length(&line[i..]));
    let total = before + after;
    let reach = reach.min(before * 0.45).min(after * 0.45);
    if reach < 0.1 {
        return;
    }
    let (from, to) = ((before - reach) / total, (before + reach) / total);
    let corner = line[i];
    let (head, tail) = (geom::part(line, 0.0, from), geom::part(line, to, 1.0));
    let (a, b) = (head[head.len() - 1], tail[0]);
    *line = head;
    for k in 1..8 {
        let t = k as f32 / 8.0;
        line.push(a.lerp(corner, t).lerp(corner.lerp(b, t), t));
    }
    line.extend(tail);
}

/// Brings the end of a line to the outline: cut back to where it left the piece, or taken on to where
/// it would. One that meets nothing near is left as it is.
fn to_outline(line: &mut Vec<Vec2>, outline: &[Vec2], reach: f32) {
    let n = line.len();
    let end = line[n - 1];
    if geom::distance_to_polygon(end, outline) < 0.02 {
        return;
    }
    let ahead = (end - line[n - 2]).normalized();
    let mut longer = line.clone();
    longer.push(end + ahead * reach);
    // From somewhere surely inside: the end itself if it is, or as far back as it takes.
    let sides = || outline.iter().zip(outline.iter().cycle().skip(1));
    let inside = |p: Vec2| geom::point_in_polygon(p, outline);
    let Some(start) = (0..n).rev().find(|&i| inside(line[i])) else { return };
    let mut walked = 0;
    for i in start..longer.len() - 1 {
        let cut = sides()
            .filter_map(|(&c, &d)| crossing(longer[i], longer[i + 1], c, d))
            .map(|(t, _)| t)
            .filter(|t| *t > 1e-4)
            .min_by(f32::total_cmp);
        walked += 1;
        if let Some(t) = cut {
            let x = longer[i].lerp(longer[i + 1], t);
            line.truncate(start + walked);
            line.push(x);
            return;
        }
    }
}

/// Points along a line every so many millimetres or a little less, its corners among them, and for
/// each the way in from it, as long as keeps a line moved that way at its distance.
pub fn stations(line: &[Vec2], every: f32, closed: bool) -> Vec<(Vec2, Vec2)> {
    let mut points: Vec<Vec2> = Vec::new();
    // Stretches of a curve shorter than the step are gathered; a real corner is always kept.
    let mut from = 0;
    for i in 1..line.len() {
        let corner = i + 1 < line.len() && turn(line[i - 1], line[i], line[i + 1]).abs() > 0.35;
        if corner || i + 1 == line.len() {
            let part = &line[from..=i];
            let n = (part_length(part) / every).ceil().max(1.0) as usize;
            let cut = geom::resample(part, n);
            points.extend_from_slice(&cut[usize::from(!points.is_empty())..]);
            from = i;
        }
    }
    let n = points.len();
    let left = |a: Vec2, b: Vec2| (b - a).normalized().perp();
    (0..n)
        .map(|i| {
            let before = match (i, closed) {
                (0, true) => Some(left(points[n - 2], points[0])),
                (0, false) => None,
                _ => Some(left(points[i - 1], points[i])),
            };
            let after = match (i + 1 == n, closed) {
                (true, true) => Some(left(points[0], points[1])),
                (true, false) => None,
                _ => Some(left(points[i], points[i + 1])),
            };
            let (a, b) = (before.or(after).unwrap_or(v2(0.0, 1.0)), after.or(before).unwrap_or(v2(0.0, 1.0)));
            let m = (a + b).normalized();
            (points[i], m * (1.0 / m.dot(a).max(0.5)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::doc::{Cutting, Placement, Point};

    fn piece(corners: &[(f32, f32)]) -> Pattern {
        let points = corners.iter().enumerate().map(|(i, &(x, y))| Point {
            id: i as u32 + 1,
            p: v2(x, y),
            curve: Vec::new(),
            bezier: false,
        });
        Pattern {
            id: 100,
            name: "Piece".into(),
            points: points.collect(),
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric: 1,
            placement: Placement::default(),
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: Cutting::default(),
            inner: Vec::new(),
        }
    }

    #[test]
    fn a_line_round_a_corner_is_cut_where_it_meets_itself() {
        let p = piece(&[(0.0, 0.0), (100.0, 0.0), (100.0, 80.0), (0.0, 80.0)]);
        // The bottom and the right side, 10 mm in: from the left side to the top one.
        let run = Run { pattern: 100, from: 1, from_at: 0.0, to: 2, to_at: 1.0 };
        let line = inset(&p, &run, 10.0, Corner::Square, [false; 2]);
        assert!((geom::polyline_length(&line) - (90.0 + 70.0)).abs() < 0.01, "{line:?}");
        assert!(line.iter().any(|q| q.distance(v2(90.0, 10.0)) < 0.01));
        // All the way round: the rectangle 10 mm smaller all about.
        let all = Run { pattern: 100, from: 1, from_at: 0.0, to: 4, to_at: 1.0 };
        assert!(all.closed(&p));
        let line = inset(&p, &all, 10.0, Corner::Square, [true; 2]);
        assert!((geom::polyline_length(&line) - 2.0 * (80.0 + 60.0)).abs() < 0.01, "{line:?}");
        // Rounded, it is shorter and stays inside.
        let soft = inset(&p, &run, 10.0, Corner::Curved, [false; 2]);
        let length = geom::polyline_length(&soft);
        assert!(length < 159.0 && length > 150.0, "{length}");
        assert!(soft.iter().all(|q| q.x < 90.01 && q.y > 9.99));
    }

    #[test]
    fn an_end_is_brought_to_the_outline() {
        // A trapezoid: 45 degrees on the left, so a line 10 mm up stops short there by 10 mm of what
        // the outline gives it, and on the right overshoots by as much.
        let p = piece(&[(0.0, 0.0), (100.0, 0.0), (80.0, 20.0), (-20.0, 20.0)]);
        let run = Run::edge(100, 1);
        let bare = inset(&p, &run, 10.0, Corner::Square, [false; 2]);
        assert!(bare[0].distance(v2(0.0, 10.0)) < 0.01 && bare[1].distance(v2(100.0, 10.0)) < 0.01);
        let met = inset(&p, &run, 10.0, Corner::Square, [true; 2]);
        assert!(met[0].distance(v2(-10.0, 10.0)) < 0.01, "{met:?}");
        assert!(met[met.len() - 1].distance(v2(90.0, 10.0)) < 0.01, "{met:?}");
    }

    #[test]
    fn stations_keep_corners_and_point_in() {
        let line = [v2(0.0, 0.0), v2(50.0, 0.0), v2(50.0, 30.0)];
        let s = stations(&line, 10.0, false);
        assert_eq!(s.len(), 9);
        assert!(s.iter().any(|(p, _)| p.distance(v2(50.0, 0.0)) < 1e-3));
        // Moved in by 5 the corner goes to where both sides are 5 away.
        let (p, d) = s[5];
        assert!((p + d * 5.0).distance(v2(45.0, 5.0)) < 0.01, "{p:?} {d:?}");
    }
}
