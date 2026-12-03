//! The trims Looma comes with: rings, buckles and the like, made of rods so that they take any size.
//!
//! A shape lies in its own x and y, with z out of the cloth it would lie on. Millimetres.

use crate::trims::shapes::Solid;
use cc_core::math::{v3, Vec3};
use cc_core::meshio::TriMesh;
use std::f32::consts::{PI, TAU};

pub const SHAPES: &[&str] = &[
    "ring",
    "d-ring",
    "square-ring",
    "tri-glide",
    "buckle",
    "hook",
    "eyelet",
    "cord-lock",
    "bead",
    "toggle",
];

pub struct Made {
    pub name: &'static str,
    pub mesh: TriMesh,
    pub color: [f32; 3],
    pub shine: f32,
    /// Grams: of zinc for what is metal, of nylon for the rest.
    pub weight: f32,
}

/// The name each has in English, how wide it is by itself, and whether it is metal.
fn known(shape: &str) -> Option<(&'static str, f32, bool)> {
    Some(match shape {
        "ring" => ("Ring", 25.0, true),
        "d-ring" => ("D-ring", 30.0, true),
        "square-ring" => ("Square ring", 30.0, true),
        "tri-glide" => ("Strap slider", 34.0, true),
        "buckle" => ("Buckle", 40.0, true),
        "hook" => ("Hook", 18.0, true),
        "eyelet" => ("Eyelet", 12.0, true),
        "cord-lock" => ("Cord lock", 16.0, false),
        "bead" => ("Bead", 12.0, false),
        "toggle" => ("Toggle", 35.0, false),
        _ => return None,
    })
}

/// A rod along some points, all in the plane. A closed one comes back to its first point: a tube
/// is closed by repeating it.
fn rod(out: &mut Solid, points: &[Vec3], radius: f32, closed: bool) {
    let mut path: Vec<(Vec3, Vec3, f32)> = points.iter().map(|&p| (p, Vec3::Z, radius)).collect();
    if let (true, Some(&first)) = (closed, path.first()) {
        path.push(first);
    }
    out.tube(&path, 12, closed, !closed);
}

/// A solid of revolution about x: how far along, and how thick there.
fn turned(out: &mut Solid, profile: &[(f32, f32)]) {
    let path: Vec<(Vec3, Vec3, f32)> = profile.iter().map(|&(x, r)| (v3(x, 0.0, 0.0), Vec3::Z, r)).collect();
    out.tube(&path, 20, false, true);
}

fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32, steps: usize) -> Vec<Vec3> {
    (0..=steps)
        .map(|k| {
            let (s, c) = (from + (to - from) * k as f32 / steps as f32).sin_cos();
            v3(cx + r * c, cy + r * s, 0.0)
        })
        .collect()
}

/// A rectangle with round corners, all the way round.
fn frame(hw: f32, hh: f32, r: f32) -> Vec<Vec3> {
    let corners = [(1.0, 1.0, 0.0), (-1.0, 1.0, 0.5), (-1.0, -1.0, 1.0), (1.0, -1.0, 1.5)];
    let one = |(x, y, a): (f32, f32, f32)| arc(x * (hw - r), y * (hh - r), r, a * PI, (a + 0.5) * PI, 6);
    corners.into_iter().flat_map(one).collect()
}

pub fn make(shape: &str, width: Option<f32>) -> Option<Made> {
    let (name, own, metal) = known(shape)?;
    let w = width.unwrap_or(own);
    let (half, r) = (w * 0.5, (w * 0.055).max(0.5));
    let mut s = Solid::default();
    match shape {
        "ring" => {
            let mut p = arc(0.0, 0.0, half - r, 0.0, TAU, 48);
            p.pop();
            rod(&mut s, &p, r, true);
        }
        "d-ring" => {
            let mut p = arc(0.0, 0.0, half - r, 0.0, PI, 28);
            p.extend((1..12).map(|k| v3((half - r) * (k as f32 / 6.0 - 1.0), 0.0, 0.0)));
            rod(&mut s, &p, r, true);
        }
        "square-ring" => rod(&mut s, &frame(half - r, half * 0.6, 2.0 * r), r, true),
        "tri-glide" => {
            rod(&mut s, &frame(half - r, half * 0.7, 2.0 * r), r, true);
            rod(&mut s, &[v3(r - half, 0.0, 0.0), v3(half - r, 0.0, 0.0)], r, false);
        }
        "buckle" => {
            let hh = half * 0.8;
            rod(&mut s, &frame(half - r, hh, 2.5 * r), r, true);
            rod(&mut s, &[v3(0.0, r - hh, 0.0), v3(0.0, hh - r, 0.0)], r * 0.8, false);
            // Its tongue, from the bar over the frame.
            let tongue = [v3(0.0, 0.0, r), v3(half * 0.5, 0.0, 1.4 * r), v3(half, 0.0, 1.9 * r)];
            rod(&mut s, &tongue, r * 0.7, false);
        }
        "hook" => {
            let hook = half - r;
            let mut p = vec![v3(hook, half * 2.2, 0.0), v3(hook, half * 1.1, 0.0)];
            p.extend(arc(0.0, 0.0, hook, 0.0, -1.25 * PI, 24));
            rod(&mut s, &p, r, false);
            let mut eye = arc(hook, half * 2.2 + half * 0.5, half * 0.5, 0.0, TAU, 24);
            eye.pop();
            rod(&mut s, &eye, r, true);
        }
        "eyelet" => {
            for (k, high) in [(0.5, 0.5), (0.5, -0.5), (0.36, 0.0)] {
                let mut p = arc(0.0, 0.0, w * k - 0.1 * w, 0.0, TAU, 32);
                p.pop();
                p.iter_mut().for_each(|p| p.z = high * 0.12 * w);
                rod(&mut s, &p, 0.1 * w, true);
            }
        }
        "cord-lock" => {
            turned(
                &mut s,
                &[(-half, 0.3 * w), (-0.4 * w, 0.42 * w), (0.3 * w, 0.42 * w), (half * 0.8, 0.34 * w)],
            );
            turned(&mut s, &[(half * 0.7, 0.22 * w), (0.8 * w, 0.22 * w), (0.86 * w, 0.16 * w)]);
        }
        "bead" => {
            let ball: Vec<(f32, f32)> = (1..16)
                .map(|k| (PI * k as f32 / 16.0).sin_cos())
                .map(|(s, c)| (-half * c, half * s))
                .collect();
            turned(&mut s, &ball);
        }
        _ => {
            let thick = w * 0.14;
            let round = |x: f32| (x, thick * (1.0 - (x / (half * 1.08)).powi(2)).max(0.0).sqrt());
            turned(&mut s, &(0..=16).map(|k| round(half * (k as f32 / 8.0 - 1.0))).collect::<Vec<_>>());
        }
    }
    let surface = s.surface();
    let volume: f32 = surface
        .triangles
        .iter()
        .map(|t| t.map(|i| surface.positions[i as usize]))
        .map(|[a, b, c]| a.dot(b.cross(c)) / 6.0)
        .sum();
    Some(Made {
        name,
        mesh: TriMesh { positions: surface.positions, triangles: surface.triangles },
        // Whole steps of 255, or it would come back from a file as another colour.
        color: [if metal { 184.0 } else { 41.0 } / 255.0; 3],
        shine: if metal { 0.85 } else { 0.35 },
        // Cubic millimetres, and milligrams in each.
        weight: (volume.abs() * 0.001 * if metal { 6.6 } else { 1.14 } * 10.0).round() / 10.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_sim::surface::Surface;
    use cc_sim::tape::Skin;

    fn area(m: &TriMesh) -> f32 {
        let corner = |t: &[u32; 3]| t.map(|i| m.positions[i as usize]);
        m.triangles.iter().map(corner).map(|[a, b, c]| 0.5 * (b - a).cross(c - a).length()).sum()
    }

    #[test]
    fn closed_rods_go_all_the_way_round() {
        // A ring of 25 mm: a torus whose skin is 4 pi^2 R r, less what twelve sides round a rod lose.
        let ring = make("ring", None).unwrap().mesh;
        let (r, big) = (25.0 * 0.055, 12.5 - 25.0 * 0.055);
        let whole = 4.0 * PI * PI * big * r * (PI / 12.0).sin() / (PI / 12.0);
        assert!((area(&ring) / whole - 1.0).abs() < 0.005, "{} of {whole} mm2", area(&ring));
        // Every frame has its right-hand bar, which is where its rod comes back to where it began.
        for shape in ["square-ring", "tri-glide", "buckle"] {
            let m = make(shape, Some(40.0)).unwrap().mesh;
            let skin = Skin::of_body(&Surface::new(m.positions, m.triangles));
            // The rod's middle line runs 20 - 2.2 mm from the middle; a ray down through it, above where a
            // buckle's tongue rests, meets it.
            let met = skin.hit(v3(17.8, 8.0, 50.0), v3(0.0, 0.0, -1.0));
            assert!(met.is_some_and(|(_, p, _)| (p.z - 2.2).abs() < 0.2), "{shape} has no bar on its right");
        }
    }
}
