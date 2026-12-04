//! Hair and shoes of simple shapes of Looma's own: shells laid over the skin of the head and the feet,
//! a bun, and a heel block. Which points of the skin they lie over is decided on the body standing by
//! itself; they are then made over the same points of the body as it is posed, so they go with it.

use crate::surface::{Landmarks, Surface};
use cc_core::figure::{Hair, HairStyle, ShoeStyle, Shoes};
use cc_core::math::{v3, Vec3};

/// What is worn, each with its colour.
#[derive(Clone)]
pub struct Worn {
    pub kind: &'static str,
    pub color: [f32; 3],
    pub surface: Surface,
}

/// A shell over the points of the skin chosen, each lifted along its normal by what `lift` says; with
/// a band round its edge down to the skin, so nothing is seen through.
fn shell(skin: &Surface, chosen: &[bool], lift: &dyn Fn(usize) -> f32) -> Surface {
    let mut index = vec![u32::MAX; skin.positions.len()];
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    let mut put = |i: usize, positions: &mut Vec<Vec3>| {
        if index[i] == u32::MAX {
            index[i] = positions.len() as u32;
            positions.push(skin.positions[i] + skin.normals[i] * lift(i));
        }
        index[i]
    };
    let mut edges: Vec<(u32, u32)> = Vec::new();
    for t in &skin.triangles {
        if t.iter().all(|&i| chosen[i as usize]) {
            let a = t.map(|i| put(i as usize, &mut positions));
            triangles.push(a);
            for k in 0..3 {
                edges.push((t[k], t[(k + 1) % 3]));
            }
        }
    }
    // An edge of the shell is one only one of its triangles has: the other way round it is not there.
    let mut sorted = edges.clone();
    sorted.sort_unstable();
    let has = |e: (u32, u32)| sorted.binary_search(&e).is_ok();
    for &(a, b) in &edges {
        if !has((b, a)) {
            let (ia, ib) = (index[a as usize], index[b as usize]);
            let (sa, sb) = (positions.len() as u32, positions.len() as u32 + 1);
            positions.push(skin.positions[a as usize]);
            positions.push(skin.positions[b as usize]);
            triangles.push([ib, ia, sa]);
            triangles.push([ib, sa, sb]);
        }
    }
    let mut s = Surface { positions, normals: Vec::new(), triangles };
    s.update_normals();
    s
}

/// A ball, for a bun.
fn ball(centre: Vec3, radius: Vec3) -> Surface {
    let (rings, around) = (10usize, 16usize);
    let mut positions = vec![centre + v3(0.0, radius.y, 0.0)];
    for r in 1..rings {
        let a = std::f32::consts::PI * r as f32 / rings as f32;
        let (s, c) = rt_cloth::fmath::sin_cos(a);
        for k in 0..around {
            let b = std::f32::consts::TAU * k as f32 / around as f32;
            let (sb, cb) = rt_cloth::fmath::sin_cos(b);
            positions.push(centre + v3(radius.x * s * cb, radius.y * c, radius.z * s * sb));
        }
    }
    positions.push(centre - v3(0.0, radius.y, 0.0));
    let last = positions.len() as u32 - 1;
    let at = |r: usize, k: usize| (1 + (r - 1) * around + k % around) as u32;
    let mut triangles = Vec::new();
    for k in 0..around {
        triangles.push([0, at(1, k + 1), at(1, k)]);
        triangles.push([last, at(rings - 1, k), at(rings - 1, k + 1)]);
    }
    for r in 1..rings - 1 {
        for k in 0..around {
            triangles.push([at(r, k), at(r, k + 1), at(r + 1, k + 1)]);
            triangles.push([at(r, k), at(r + 1, k + 1), at(r + 1, k)]);
        }
    }
    Surface::new(positions, triangles)
}

/// A box standing on the floor, for a heel.
fn block(lo: Vec3, hi: Vec3) -> Surface {
    let p = |x: f32, y: f32, z: f32| v3(x, y, z);
    let positions = vec![
        p(lo.x, lo.y, lo.z),
        p(hi.x, lo.y, lo.z),
        p(hi.x, lo.y, hi.z),
        p(lo.x, lo.y, hi.z),
        p(lo.x, hi.y, lo.z),
        p(hi.x, hi.y, lo.z),
        p(hi.x, hi.y, hi.z),
        p(lo.x, hi.y, hi.z),
    ];
    let quads = [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]];
    let triangles = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
    Surface::new(positions, triangles)
}

/// The head of the body standing by itself: how high a point is on it (0 at the side of the neck, 1 at
/// the crown) and how far forward (-1 at the back, 1 at the face).
fn head<'a>(standing: &'a Surface, l: &Landmarks) -> impl Fn(usize) -> (f32, f32) + 'a {
    let top = l.height;
    let tall = (top - l.neck_y).max(1.0);
    let on: Vec<Vec3> = standing.positions.iter().copied().filter(|p| p.y > l.neck_y + tall * 0.3).collect();
    let (lo, hi) = on.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
    let (middle, half) = ((lo + hi) * 0.5, ((hi - lo) * 0.5).max(1.0));
    let neck = l.neck_y;
    move |i| {
        let p = standing.positions[i];
        ((p.y - neck) / tall, (p.z - middle) / half)
    }
}

/// The hair and the shoes, over the posed body. `standing` is the same body by itself, whose points
/// `posed` has in the same order.
pub fn dress(
    standing: &Surface,
    l: &Landmarks,
    posed: &Surface,
    hair: Option<&Hair>,
    shoes: Option<&Shoes>,
) -> Dressed {
    let mut out = Vec::new();
    let n = standing.positions.len();
    if posed.positions.len() != n {
        return Dressed { worn: out, collider: None };
    }
    // How far the skin the cloth rests on is raised, point by point, and the heels it may meet.
    let mut raise = vec![0.0f32; n];
    let mut heels: Vec<Surface> = Vec::new();
    if let Some(hair) = hair {
        let at = head(standing, l);
        // The hairline is high at the forehead and goes down behind the ears to the nape.
        let bob = hair.style == HairStyle::Bob;
        let chosen: Vec<bool> = (0..n)
            .map(|i| {
                let (up, ahead) = at(i);
                let line = if ahead > 0.25 {
                    0.62 + 0.3 * ahead
                } else if bob {
                    0.22
                } else {
                    0.42 + 0.275 * ((ahead + 1.0) / 1.25).clamp(0.0, 1.0)
                };
                up > line && up < 1.2
            })
            .collect();
        let thick = match hair.style {
            HairStyle::Bob => 14.0,
            _ => 7.0,
        };
        let lift = |i: usize| thick + 6.0 * at(i).0.clamp(0.0, 1.0);
        for i in (0..n).filter(|&i| chosen[i]) {
            raise[i] = lift(i);
        }
        out.push(Worn { kind: "hair", color: hair.color, surface: shell(posed, &chosen, &lift) });
        if hair.style == HairStyle::Bun {
            // At the back of the crown, over the points of the skin there.
            let back: Vec<usize> =
                (0..n).filter(|&i| chosen[i] && at(i).1 < -0.6 && at(i).0 > 0.6 && at(i).0 < 0.85).collect();
            if !back.is_empty() {
                let k = back.len() as f32;
                let spot = back.iter().map(|&i| posed.positions[i]).fold(Vec3::ZERO, |s, p| s + p) / k;
                let out_of =
                    back.iter().map(|&i| posed.normals[i]).fold(Vec3::ZERO, |s, p| s + p).normalized();
                let r = (l.height - l.neck_y) * 0.17;
                out.push(Worn {
                    kind: "hair",
                    color: hair.color,
                    surface: ball(spot + out_of * (r * 0.8), v3(r, r * 0.9, r)),
                });
            }
        }
    }
    if let Some(shoes) = shoes {
        let cut = match shoes.style {
            ShoeStyle::Low => l.ankle.y * 0.85,
            ShoeStyle::Boots => l.height * 0.27,
        };
        let chosen: Vec<bool> = standing.positions.iter().map(|p| p.y < cut).collect();
        // The sole is the skin that faces down: it stays where the foot stands.
        let lift = |i: usize| if standing.normals[i].y < -0.5 { 0.5 } else { 4.0 };
        for i in (0..n).filter(|&i| chosen[i]) {
            raise[i] = lift(i);
        }
        out.push(Worn { kind: "shoes", color: shoes.color, surface: shell(posed, &chosen, &lift) });
        // A heel under each foot: from the floor to the lowest point of the heel of the foot.
        if shoes.heel > 0.0 {
            for side in [1.0f32, -1.0] {
                let heel: Vec<usize> = (0..n)
                    .filter(|&i| {
                        let p = standing.positions[i];
                        p.y < l.ankle.y * 0.6 && p.x * side > 0.0 && p.z < l.ankle.z - 10.0
                    })
                    .collect();
                let Some(&lowest) =
                    heel.iter().min_by(|&&a, &&b| posed.positions[a].y.total_cmp(&posed.positions[b].y))
                else {
                    continue;
                };
                let p = posed.positions[lowest];
                if p.y > 5.0 {
                    let (w, d) = (24.0, 26.0);
                    out.push(Worn {
                        kind: "shoes",
                        color: shoes.color,
                        surface: block(v3(p.x - w, 0.0, p.z - d * 0.6), v3(p.x + w, p.y + 2.0, p.z + d)),
                    });
                    // What the cloth meets stops short of the foot: two solids that overlapped would
                    // confuse which side of the skin is inside.
                    heels.push(block(v3(p.x - w, 0.0, p.z - d * 0.6), v3(p.x + w, p.y - 1.0, p.z + d)));
                }
            }
        }
    }
    let collider = (raise.iter().any(|&r| r > 0.0) || !heels.is_empty()).then(|| {
        let mut positions: Vec<Vec3> =
            posed.positions.iter().zip(&posed.normals).zip(&raise).map(|((&p, &n), &r)| p + n * r).collect();
        let mut triangles = posed.triangles.clone();
        for h in &heels {
            let base = positions.len() as u32;
            positions.extend(&h.positions);
            triangles.extend(h.triangles.iter().map(|t| t.map(|i| i + base)));
        }
        let mut s = Surface { positions, normals: Vec::new(), triangles };
        s.update_normals();
        s
    });
    Dressed { worn: out, collider }
}

/// What is worn, and the skin the cloth rests on with it: the hair and the shoes over the head and the
/// feet, and the heels. A bun is drawn but not rested on.
pub struct Dressed {
    pub worn: Vec<Worn>,
    pub collider: Option<Surface>,
}

/// Degrees the foot turns down for its heel to stand `heel` high, the ball of the foot `reach` ahead.
pub fn heel_angle(heel: f32, reach: f32) -> f32 {
    rt_cloth::fmath::asin((heel / reach.max(1.0)).clamp(0.0, 0.95)) / rt_cloth::fmath::DEG_TO_RAD
}
