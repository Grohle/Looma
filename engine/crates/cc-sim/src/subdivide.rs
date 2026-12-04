//! A smoother surface for the eye: every triangle in four, the new points on the edges and the old ones
//! moved towards their neighbours by Loop's weights. Only what is drawn is made so; the cloth rests on
//! the surface as it was.

use crate::surface::Surface;
use cc_core::math::Vec3;
use std::collections::BTreeMap;

fn once(s: &Surface) -> Surface {
    let n = s.positions.len();
    // Each edge: its new point, and the corners across it.
    let mut edges: BTreeMap<(u32, u32), (u32, Vec<u32>)> = BTreeMap::new();
    for t in &s.triangles {
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            edges.entry((a.min(b), a.max(b))).or_insert((0, Vec::new())).1.push(c);
        }
    }
    let mut positions = s.positions.clone();
    let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut rim = vec![false; n];
    for (&(a, b), (index, across)) in edges.iter_mut() {
        let (pa, pb) = (s.positions[a as usize], s.positions[b as usize]);
        let p = if across.len() == 2 {
            (pa + pb) * 0.375 + (s.positions[across[0] as usize] + s.positions[across[1] as usize]) * 0.125
        } else {
            rim[a as usize] = true;
            rim[b as usize] = true;
            (pa + pb) * 0.5
        };
        *index = positions.len() as u32;
        positions.push(p);
        neighbours[a as usize].push(b);
        neighbours[b as usize].push(a);
    }
    for (i, around) in neighbours.iter().enumerate() {
        if rim[i] || around.len() < 3 {
            continue;
        }
        let k = around.len() as f32;
        let beta = if around.len() > 3 { 3.0 / (8.0 * k) } else { 3.0 / 16.0 };
        let sum = around.iter().fold(Vec3::ZERO, |acc, &j| acc + s.positions[j as usize]);
        positions[i] = s.positions[i] * (1.0 - k * beta) + sum * beta;
    }
    let mid = |a: u32, b: u32| edges[&(a.min(b), a.max(b))].0;
    let mut triangles = Vec::with_capacity(s.triangles.len() * 4);
    for t in &s.triangles {
        let [a, b, c] = *t;
        let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
        triangles.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
    }
    let mut out = Surface { positions, normals: Vec::new(), triangles };
    out.update_normals();
    out
}

/// The surface divided `levels` times.
pub fn smoother(s: &Surface, levels: u8) -> Surface {
    let mut out = s.clone();
    for _ in 0..levels {
        out = once(&out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::v3;

    #[test]
    fn a_cube_divided_rounds_towards_a_ball_and_stays_closed() {
        let p = |x: f32, y: f32, z: f32| v3(x, y, z);
        let positions = vec![
            p(-1.0, -1.0, -1.0),
            p(1.0, -1.0, -1.0),
            p(1.0, 1.0, -1.0),
            p(-1.0, 1.0, -1.0),
            p(-1.0, -1.0, 1.0),
            p(1.0, -1.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(-1.0, 1.0, 1.0),
        ];
        let quads = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
        let triangles = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        let cube = Surface::new(positions, triangles);
        let round = smoother(&cube, 2);
        assert_eq!(round.triangles.len(), 12 * 16);
        let radii: Vec<f32> = round.positions.iter().map(|p| p.length()).collect();
        let (lo, hi) = radii.iter().fold((f32::MAX, 0.0f32), |(lo, hi), &r| (lo.min(r), hi.max(r)));
        // A cube's corners are 1.73 out and its faces 1; divided, the points come much nearer each other.
        assert!(hi / lo < 1.35, "from {lo} to {hi}");
        // Closed: every edge has two triangles.
        let mut edges = std::collections::BTreeMap::new();
        for t in &round.triangles {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        assert!(edges.values().all(|&c| c == 2));
        assert_eq!(smoother(&cube, 0).positions, cube.positions);
    }
}
