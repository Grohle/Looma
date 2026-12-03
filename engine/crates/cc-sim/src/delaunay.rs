//! Delaunay triangulation of points in the plane, and the repair that makes a triangulation
//! respect a given edge. Arithmetic is `f64`: the inputs are `f32` millimetres, so every product
//! the predicates need is exact enough to keep their signs consistent.

use cc_core::geom::segments_cross;
use cc_core::math::Vec2;

/// A triangle as three indices into the point list, counter-clockwise.
pub type Tri = [u32; 3];

#[derive(Clone, Copy)]
struct Open {
    v: [u32; 3],
    cx: f64,
    cy: f64,
    r2: f64,
}

fn circumcircle(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> Option<(f64, f64, f64)> {
    let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if d.abs() < 1e-12 {
        return None;
    }
    let a2 = a.0 * a.0 + a.1 * a.1;
    let b2 = b.0 * b.0 + b.1 * b.1;
    let c2 = c.0 * c.0 + c.1 * c.1;
    let cx = (a2 * (b.1 - c.1) + b2 * (c.1 - a.1) + c2 * (a.1 - b.1)) / d;
    let cy = (a2 * (c.0 - b.0) + b2 * (a.0 - c.0) + c2 * (b.0 - a.0)) / d;
    let r2 = (a.0 - cx).powi(2) + (a.1 - cy).powi(2);
    Some((cx, cy, r2))
}

fn orient(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// The Delaunay triangulation of `points` (the triangles of their convex hull), each triangle
/// counter-clockwise. Fewer than three points, or points all on one line, give no triangles.
///
/// Points are inserted from left to right, so a triangle whose circumcircle lies wholly to the
/// left of the point being inserted is finished and never looked at again.
pub fn triangulate(points: &[Vec2]) -> Vec<Tri> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let mut p: Vec<(f64, f64)> = points.iter().map(|q| (q.x as f64, q.y as f64)).collect();
    let (mut lo, mut hi) = (p[0], p[0]);
    for q in &p {
        lo = (lo.0.min(q.0), lo.1.min(q.1));
        hi = (hi.0.max(q.0), hi.1.max(q.1));
    }
    let span = (hi.0 - lo.0).max(hi.1 - lo.1).max(1e-6);
    let mid = ((lo.0 + hi.0) * 0.5, (lo.1 + hi.1) * 0.5);
    // A triangle that contains every point with room to spare. Its three corners are extra
    // points n, n+1 and n+2, removed at the end.
    let big = span * 20.0;
    p.push((mid.0 - 2.0 * big, mid.1 - big));
    p.push((mid.0 + 2.0 * big, mid.1 - big));
    p.push((mid.0, mid.1 + 2.0 * big));

    let mut order: Vec<u32> = (0..n as u32).collect();
    order.sort_by(|&a, &b| {
        let (pa, pb) = (p[a as usize], p[b as usize]);
        pa.0.total_cmp(&pb.0).then(pa.1.total_cmp(&pb.1)).then(a.cmp(&b))
    });

    let make = |p: &[(f64, f64)], v: [u32; 3]| -> Option<Open> {
        let (a, b, c) = (p[v[0] as usize], p[v[1] as usize], p[v[2] as usize]);
        let (cx, cy, r2) = circumcircle(a, b, c)?;
        Some(Open { v, cx, cy, r2 })
    };

    let mut open: Vec<Open> = Vec::with_capacity(64);
    let mut done: Vec<[u32; 3]> = Vec::with_capacity(n * 2);
    if let Some(t) = make(&p, [n as u32, n as u32 + 1, n as u32 + 2]) {
        open.push(t);
    }
    let mut edges: Vec<(u32, u32)> = Vec::with_capacity(64);
    let mut previous: Option<(f64, f64)> = None;
    for &i in &order {
        let q = p[i as usize];
        // A second point at the same place would make triangles of no area.
        if previous == Some(q) {
            continue;
        }
        previous = Some(q);
        edges.clear();
        let mut k = 0;
        while k < open.len() {
            let t = open[k];
            let dx = q.0 - t.cx;
            if dx > 0.0 && dx * dx > t.r2 {
                done.push(t.v);
                open.swap_remove(k);
                continue;
            }
            let dy = q.1 - t.cy;
            if dx * dx + dy * dy < t.r2 {
                edges.push((t.v[0], t.v[1]));
                edges.push((t.v[1], t.v[2]));
                edges.push((t.v[2], t.v[0]));
                open.swap_remove(k);
                continue;
            }
            k += 1;
        }
        // An edge shared by two removed triangles is inside the hole; the rest are its rim.
        for a in 0..edges.len() {
            let (ea, eb) = edges[a];
            if ea == u32::MAX {
                continue;
            }
            let mut shared = false;
            for other in edges[a + 1..].iter_mut() {
                if *other == (eb, ea) || *other == (ea, eb) {
                    other.0 = u32::MAX;
                    shared = true;
                }
            }
            if shared {
                continue;
            }
            if let Some(t) = make(&p, [ea, eb, i]) {
                open.push(t);
            }
        }
    }
    done.extend(open.iter().map(|t| t.v));

    let mut out = Vec::with_capacity(done.len());
    for v in done {
        if v.iter().any(|&i| i as usize >= n) {
            continue;
        }
        let o = orient(p[v[0] as usize], p[v[1] as usize], p[v[2] as usize]);
        if o > 0.0 {
            out.push(v);
        } else if o < 0.0 {
            out.push([v[0], v[2], v[1]]);
        }
    }
    out
}

/// Makes the triangulation contain the edge `a`-`b`: the triangles it cuts through are removed
/// and the hole is filled again on each side of the edge. Returns false, leaving the triangles
/// untouched, when that cannot be done (another point lies on the edge, or the hole is not simple).
pub fn force_edge(tris: &mut Vec<Tri>, points: &[Vec2], a: u32, b: u32) -> bool {
    if a == b {
        return true;
    }
    let (pa, pb) = (points[a as usize], points[b as usize]);
    let has_edge =
        |t: &Tri| (0..3).any(|k| (t[k] == a && t[(k + 1) % 3] == b) || (t[k] == b && t[(k + 1) % 3] == a));
    if tris.iter().any(has_edge) {
        return true;
    }
    let cut = |t: &Tri| {
        (0..3).any(|k| {
            let (u, v) = (t[k], t[(k + 1) % 3]);
            u != a
                && u != b
                && v != a
                && v != b
                && segments_cross(pa, pb, points[u as usize], points[v as usize])
        })
    };
    let removed: Vec<Tri> = tris.iter().copied().filter(cut).collect();
    if removed.is_empty() {
        return false;
    }
    // Rim of the hole: directed edges of the removed triangles whose reverse is not also removed.
    let mut rim: Vec<(u32, u32)> = Vec::new();
    for t in &removed {
        for k in 0..3 {
            let e = (t[k], t[(k + 1) % 3]);
            let twin = removed.iter().any(|o| (0..3).any(|j| (o[j], o[(j + 1) % 3]) == (e.1, e.0)));
            if !twin {
                rim.push(e);
            }
        }
    }
    let walk = |from: u32, to: u32| -> Option<Vec<u32>> {
        let mut chain = vec![from];
        let mut at = from;
        for _ in 0..=rim.len() {
            if at == to {
                return Some(chain);
            }
            // A simple hole has exactly one rim edge leaving each of its points.
            let mut next = rim.iter().filter(|e| e.0 == at);
            let e = next.next()?;
            if next.next().is_some() {
                return None;
            }
            at = e.1;
            chain.push(at);
        }
        None
    };
    let (Some(left), Some(right)) = (walk(a, b), walk(b, a)) else {
        return false;
    };
    let mut filled = Vec::new();
    if !ear_clip(&left, points, &mut filled) || !ear_clip(&right, points, &mut filled) {
        return false;
    }
    tris.retain(|t| !cut(t));
    tris.extend(filled);
    true
}

/// Triangulates a simple counter-clockwise polygon given as point indices. Appends to `out`.
fn ear_clip(poly: &[u32], points: &[Vec2], out: &mut Vec<Tri>) -> bool {
    let at = |i: u32| (points[i as usize].x as f64, points[i as usize].y as f64);
    let mut ring: Vec<u32> = poly.to_vec();
    let start = out.len();
    while ring.len() > 3 {
        let m = ring.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
            let (pa, pb, pc) = (at(ia), at(ib), at(ic));
            if orient(pa, pb, pc) <= 0.0 {
                continue;
            }
            let blocked = ring.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let q = at(j);
                orient(pa, pb, q) >= 0.0 && orient(pb, pc, q) >= 0.0 && orient(pc, pa, q) >= 0.0
            });
            if !blocked {
                out.push([ia, ib, ic]);
                ring.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            out.truncate(start);
            return false;
        }
    }
    if ring.len() == 3 {
        if orient(at(ring[0]), at(ring[1]), at(ring[2])) <= 0.0 {
            out.truncate(start);
            return false;
        }
        out.push([ring[0], ring[1], ring[2]]);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::v2;

    fn area(points: &[Vec2], tris: &[Tri]) -> f64 {
        tris.iter()
            .map(|t| {
                let p = |i: u32| (points[i as usize].x as f64, points[i as usize].y as f64);
                0.5 * orient(p(t[0]), p(t[1]), p(t[2]))
            })
            .sum()
    }

    /// A small deterministic generator, so tests need no randomness from outside.
    fn scatter(n: usize, seed: u32) -> Vec<Vec2> {
        let mut s = seed;
        let mut next = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 8) as f32 / (1u32 << 24) as f32
        };
        (0..n).map(|_| v2(next() * 1000.0, next() * 600.0)).collect()
    }

    fn assert_delaunay(points: &[Vec2], tris: &[Tri]) {
        for t in tris {
            let p = |i: u32| (points[i as usize].x as f64, points[i as usize].y as f64);
            assert!(orient(p(t[0]), p(t[1]), p(t[2])) > 0.0, "clockwise or flat triangle");
            let (cx, cy, r2) = circumcircle(p(t[0]), p(t[1]), p(t[2])).unwrap();
            for (i, q) in points.iter().enumerate() {
                if t.contains(&(i as u32)) {
                    continue;
                }
                let d2 = (q.x as f64 - cx).powi(2) + (q.y as f64 - cy).powi(2);
                assert!(d2 >= r2 * (1.0 - 1e-9), "point {i} inside a circumcircle");
            }
        }
    }

    #[test]
    fn square_gives_two_triangles() {
        let pts = [v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0), v2(0.0, 10.0)];
        let tris = triangulate(&pts);
        assert_eq!(tris.len(), 2);
        assert!((area(&pts, &tris) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn scattered_points_are_delaunay_and_cover_the_hull() {
        let pts = scatter(400, 7);
        let tris = triangulate(&pts);
        assert_delaunay(&pts, &tris);
        // Euler: a triangulation of n points with h on the hull has 2n - 2 - h triangles.
        assert!(tris.len() > 2 * 400 - 2 - 60 && tris.len() < 2 * 400 - 2);
    }

    #[test]
    fn grids_and_duplicates_do_not_break_it() {
        let mut pts = Vec::new();
        for y in 0..12 {
            for x in 0..15 {
                pts.push(v2(x as f32 * 10.0, y as f32 * 10.0));
            }
        }
        pts.push(v2(30.0, 30.0)); // a duplicate
        let tris = triangulate(&pts);
        assert!((area(&pts, &tris) - 140.0 * 110.0).abs() < 1e-6, "area {}", area(&pts, &tris));
        assert!(tris.iter().all(|t| !t.contains(&(pts.len() as u32 - 1)) || !t.contains(&(3 * 15 + 3))));
    }

    #[test]
    fn degenerate_inputs_give_nothing() {
        assert!(triangulate(&[]).is_empty());
        assert!(triangulate(&[v2(0.0, 0.0), v2(1.0, 1.0)]).is_empty());
        assert!(triangulate(&[v2(0.0, 0.0), v2(1.0, 1.0), v2(2.0, 2.0), v2(5.0, 5.0)]).is_empty());
    }

    #[test]
    fn forcing_an_edge_keeps_the_area_and_adds_the_edge() {
        let pts = scatter(200, 99);
        let mut tris = triangulate(&pts);
        let before = area(&pts, &tris);
        // The two points furthest apart in x: the edge between them crosses many triangles.
        let (mut a, mut b) = (0u32, 0u32);
        for (i, p) in pts.iter().enumerate() {
            if p.x < pts[a as usize].x {
                a = i as u32;
            }
            if p.x > pts[b as usize].x {
                b = i as u32;
            }
        }
        let forced = force_edge(&mut tris, &pts, a, b);
        if forced {
            assert!(tris.iter().any(|t| t.contains(&a) && t.contains(&b)));
            assert!((area(&pts, &tris) - before).abs() < 1e-3);
            for t in &tris {
                let (p, q, r) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
                assert!((q - p).cross(r - p) > 0.0);
            }
        } else {
            assert!((area(&pts, &tris) - before).abs() < 1e-9, "a refusal must leave the triangles alone");
        }
        assert!(forced, "nothing lies exactly on this edge, so it can be forced");
    }
}
