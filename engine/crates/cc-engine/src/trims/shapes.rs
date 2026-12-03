//! Solids: buttons, snaps, the parts of a zipper, and the tubes thread and piping are made of.
//!
//! A shape is made lying on the cloth: z goes out of it, x along the pattern's x.

use super::skin::Spot;
use cc_core::math::{v2, v3, Frame, Vec2, Vec3};
use cc_core::trims::{ButtonShape, ButtonStyle, SnapStyle, Teeth, Thread, ZipStyle};
use cc_sim::delaunay;
use cc_sim::surface::Surface;
use std::f32::consts::TAU;

/// A mesh being put together.
#[derive(Clone, Debug, Default)]
pub struct Solid {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

impl Solid {
    /// Adds points and triangles as one smooth face: it shares no normal with what is there.
    fn face(&mut self, positions: Vec<Vec3>, triangles: &[[u32; 3]]) {
        let base = self.positions.len() as u32;
        let mut part = Surface { positions, normals: Vec::new(), triangles: triangles.to_vec() };
        part.update_normals();
        self.positions.extend(part.positions);
        self.normals.extend(part.normals);
        self.triangles.extend(triangles.iter().map(|t| t.map(|i| i + base)));
    }

    /// Adds another, set in a frame and grown.
    pub fn put(&mut self, other: &Solid, at: &Frame, scale: f32) {
        let base = self.positions.len() as u32;
        self.positions.extend(other.positions.iter().map(|&p| at.apply(p * scale)));
        self.normals.extend(other.normals.iter().map(|&n| at.rotate(n)));
        self.triangles.extend(other.triangles.iter().map(|t| t.map(|i| i + base)));
    }

    pub fn surface(self) -> Surface {
        Surface { positions: self.positions, normals: self.normals, triangles: self.triangles }
    }

    /// Rings of points joined one to the next. `round` closes each on itself.
    fn loft(&mut self, rings: &[Vec<Vec3>], round: bool) {
        let m = rings.first().map_or(0, Vec::len) as u32;
        if m < 2 {
            return;
        }
        let mut triangles = Vec::new();
        for r in 0..rings.len() as u32 - 1 {
            for k in 0..if round { m } else { m - 1 } {
                let next = (k + 1) % m;
                let (a, b, c, d) = (r * m + k, r * m + next, (r + 1) * m + next, (r + 1) * m + k);
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
        self.face(rings.iter().flatten().copied().collect(), &triangles);
    }

    /// A cloth of rows of points, each as long as the others.
    pub fn sheet(&mut self, rows: &[Vec<Vec3>]) {
        self.loft(rows, false);
    }

    /// A polygon seen from where its points run counter-clockwise.
    fn lid(&mut self, rim: &[Vec3]) {
        let n = rim.len() as u32;
        let middle = rim.iter().fold(Vec3::ZERO, |s, &p| s + p) / n as f32;
        let mut points = rim.to_vec();
        points.push(middle);
        let triangles: Vec<[u32; 3]> = (0..n).map(|k| [k, (k + 1) % n, n]).collect();
        self.face(points, &triangles);
    }

    /// Turned on a lathe about z: the profile's points are radius and height, and it is seen from the
    /// right of the way they run.
    fn lathe(&mut self, profile: &[(f32, f32)], sides: usize) {
        for w in profile.windows(2) {
            // Each stretch on its own, so that edges are sharp.
            let ring = |(r, z): (f32, f32)| -> Vec<Vec3> {
                (0..sides)
                    .map(|k| {
                        let (s, c) = (k as f32 / sides as f32 * TAU).sin_cos();
                        v3(r * c, r * s, z)
                    })
                    .collect()
            };
            self.loft(&[ring(w[0]), ring(w[1])], true);
        }
    }

    /// A box with its middle at a point.
    fn block(&mut self, middle: Vec3, size: Vec3) {
        let h = size * 0.5;
        let at = |x: f32, y: f32, z: f32| middle + v3(x * h.x, y * h.y, z * h.z);
        let sides: [[Vec3; 4]; 6] = [
            [at(-1., -1., 1.), at(1., -1., 1.), at(1., 1., 1.), at(-1., 1., 1.)],
            [at(1., -1., -1.), at(-1., -1., -1.), at(-1., 1., -1.), at(1., 1., -1.)],
            [at(1., -1., 1.), at(1., -1., -1.), at(1., 1., -1.), at(1., 1., 1.)],
            [at(-1., -1., -1.), at(-1., -1., 1.), at(-1., 1., 1.), at(-1., 1., -1.)],
            [at(-1., 1., 1.), at(1., 1., 1.), at(1., 1., -1.), at(-1., 1., -1.)],
            [at(-1., -1., -1.), at(1., -1., -1.), at(1., -1., 1.), at(-1., -1., 1.)],
        ];
        for s in sides {
            self.face(s.to_vec(), &[[0, 1, 2], [0, 2, 3]]);
        }
    }

    /// A tube through points, each with a direction across the tube and its radius there.
    pub fn tube(&mut self, path: &[(Vec3, Vec3, f32)], sides: usize, closed: bool, capped: bool) {
        let n = path.len();
        if n < 2 {
            return;
        }
        let mut rings: Vec<Vec<Vec3>> = Vec::with_capacity(n + 1);
        for i in 0..n {
            let (p, normal, radius) = path[i];
            let before = if i > 0 {
                path[i - 1].0
            } else if closed {
                path[n - 2].0
            } else {
                p
            };
            let after = if i + 1 < n {
                path[i + 1].0
            } else if closed {
                path[1].0
            } else {
                p
            };
            let ahead = (after - before).normalized();
            let side = normal.cross(ahead);
            let side =
                if side.length() > 1e-3 { side.normalized() } else { ahead.cross(Vec3::Y).normalized() };
            let up = ahead.cross(side);
            rings.push(
                (0..sides)
                    .map(|k| {
                        let (s, c) = (k as f32 / sides as f32 * TAU).sin_cos();
                        p + (side * c + up * s) * radius
                    })
                    .collect(),
            );
        }
        self.loft(&rings, true);
        if capped && !closed {
            let last = rings.pop().unwrap_or_default();
            let mut first = rings.swap_remove(0);
            first.reverse();
            self.lid(&first);
            self.lid(&last);
        }
    }
}

/// A button lying on z = 0, and the thread that holds it.
pub struct ButtonShapes {
    pub body: Solid,
    pub thread: Solid,
}

/// How far from the middle a button's outline is, in a direction.
fn outline(s: &ButtonStyle, angle: f32) -> f32 {
    let r = s.width * 0.5;
    // Rounder or squarer: the sum of two powers.
    let (power, across) = match s.shape {
        ButtonShape::Square => (6.0, r),
        ButtonShape::Toggle => (2.6, (s.thickness * 0.75).clamp(r * 0.15, r)),
        _ => return r,
    };
    let (y, x) = angle.sin_cos();
    ((x.abs() / r).powf(power) + (y.abs() / across).powf(power)).powf(-1.0 / power)
}

/// How high the face is, from the middle (0) to the outline (1).
fn height(s: &ButtonStyle, t: f32) -> f32 {
    let h = match s.shape {
        ButtonShape::Flat | ButtonShape::Square => 1.0 - 0.12 * t.powi(6),
        ButtonShape::Rimmed => match t {
            t if t < 0.62 => 0.66,
            t if t < 0.74 => 0.66 + 0.34 * (t - 0.62) / 0.12,
            t => 1.0 - 0.3 * ((t - 0.74) / 0.26).powi(3),
        },
        ButtonShape::Dome => 0.25 + 0.75 * (1.0 - 0.97 * t * t).sqrt(),
        ButtonShape::Toggle => 0.3 + 0.7 * (1.0 - 0.97 * t * t).sqrt(),
    };
    s.thickness * h
}

/// Where the thread goes through.
fn holes(s: &ButtonStyle) -> (Vec<Vec2>, f32) {
    let r = s.width * 0.5;
    let radius = (r * 0.11).clamp(0.4, 2.0);
    let apart = match s.shape {
        ButtonShape::Toggle => (s.thickness * 0.75).clamp(r * 0.15, r) * 0.4,
        _ => r * 0.22,
    }
    .max(radius * 1.35);
    let places = match s.holes {
        0 => Vec::new(),
        2 => vec![v2(-apart * 1.25, 0.0), v2(apart * 1.25, 0.0)],
        _ => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| v2(x, y) * apart).to_vec(),
    };
    // A toggle is too narrow for four.
    if s.shape == ButtonShape::Toggle && s.holes == 4 {
        return (vec![v2(-r * 0.3, 0.0), v2(r * 0.3, 0.0)], radius);
    }
    (places, radius)
}

/// `lift` is how much thread there is between the button and the cloth.
pub fn button(s: &ButtonStyle, lift: f32) -> ButtonShapes {
    const SIDES: usize = 44;
    const HOLE: usize = 12;
    let (places, radius) = holes(s);
    let mut points: Vec<Vec2> = Vec::new();
    let mut level: Vec<f32> = Vec::new();
    let rim = 0.96;
    for (t, sides) in [(rim, SIDES), (0.88, SIDES), (0.74, 36), (0.62, 32), (0.46, 24), (0.28, 14), (0.0, 1)]
    {
        for k in 0..sides {
            let a = (k as f32 + if sides == SIDES { 0.0 } else { 0.5 }) / sides as f32 * TAU;
            let p = v2(a.cos(), a.sin()) * (outline(s, a) * t);
            if t == rim || places.iter().all(|h| h.distance(p) > radius * 1.6) {
                points.push(p);
                level.push(t);
            }
        }
    }
    let first_hole = points.len();
    for h in &places {
        for k in 0..HOLE {
            let a = k as f32 / HOLE as f32 * TAU;
            let p = *h + v2(a.cos(), a.sin()) * radius;
            level.push(p.length() / outline(s, p.y.atan2(p.x)));
            points.push(p);
        }
    }
    let faces: Vec<[u32; 3]> = delaunay::triangulate(&points)
        .into_iter()
        .filter(|t| {
            let [a, b, c] = t.map(|i| points[i as usize]);
            let middle = (a + b + c) / 3.0;
            places.iter().all(|h| h.distance(middle) > radius * 0.9)
        })
        .collect();
    let mut body = Solid::default();
    let top: Vec<Vec3> = points.iter().zip(&level).map(|(p, &t)| v3(p.x, p.y, height(s, t))).collect();
    let bottom: Vec<Vec3> = points.iter().map(|p| v3(p.x, p.y, 0.0)).collect();
    let under: Vec<[u32; 3]> = faces.iter().map(|t| [t[0], t[2], t[1]]).collect();
    body.face(top, &faces);
    body.face(bottom, &under);
    let edge = height(s, rim);
    let ring = |t: f32, z: f32| -> Vec<Vec3> {
        (0..SIDES)
            .map(|k| {
                let a = k as f32 / SIDES as f32 * TAU;
                let r = outline(s, a) * t;
                v3(r * a.cos(), r * a.sin(), z)
            })
            .collect()
    };
    body.loft(&[ring(rim, 0.0), ring(1.0, edge * 0.25), ring(1.0, edge * 0.75), ring(rim, edge)], true);
    for (h, _) in places.iter().enumerate() {
        let circle = |z: &dyn Fn(usize) -> f32| -> Vec<Vec3> {
            (0..HOLE)
                .rev()
                .map(|k| {
                    let i = first_hole + h * HOLE + k;
                    v3(points[i].x, points[i].y, z(i))
                })
                .collect()
        };
        body.loft(&[circle(&|_| 0.0), circle(&|i| height(s, level[i]))], true);
    }

    let mut thread = Solid::default();
    let pairs: &[(usize, usize)] = match (places.len(), s.thread) {
        (0, _) => &[],
        (2, _) => &[(0, 1)],
        (_, Thread::Cross) => &[(0, 2), (1, 3)],
        (_, Thread::Parallel) => &[(0, 1), (3, 2)],
        (_, Thread::Square) => &[(0, 1), (1, 2), (2, 3), (3, 0)],
    };
    let r = radius * 0.62;
    for (k, &(a, b)) in pairs.iter().enumerate() {
        // Up one hole, across the face and down the other; where two cross one goes over.
        let top = height(s, 0.2).max(height(s, 0.0))
            + r * if k == 1 && s.thread == Thread::Cross { 1.7 } else { 0.7 };
        let (a, b) = (places[a], places[b]);
        let mut path = vec![(v3(a.x, a.y, 0.0), r)];
        for t in [0.0f32, 0.12, 0.35, 0.65, 0.88, 1.0] {
            let p = a.lerp(b, t);
            let dip = if t == 0.0 || t == 1.0 { r * 1.2 } else { 0.0 };
            path.push((v3(p.x, p.y, top - dip), r));
        }
        path.push((v3(b.x, b.y, 0.0), r));
        let side = (b - a).normalized().perp();
        let path: Vec<(Vec3, Vec3, f32)> =
            path.into_iter().map(|(p, r)| (p, v3(side.x, side.y, 0.0), r)).collect();
        thread.tube(&path, 6, false, false);
    }
    if lift > 0.05 {
        let neck = if places.is_empty() { s.width * 0.1 } else { places[0].length() + radius };
        thread.lathe(&[(neck, -lift), (neck * 0.75, -lift * 0.5), (neck, 0.0)], 12);
    }
    ButtonShapes { body, thread }
}

/// The two parts of one half of a snap: what is on its own side of the cloth and what is behind it.
pub fn snap(s: &SnapStyle, stud: bool, lift: f32) -> Solid {
    let r = s.width * 0.5;
    let gap = 0.3 + lift.max(0.0);
    let mut out = Solid::default();
    if stud {
        // The stud that goes into the socket, and the post's plate behind.
        out.lathe(
            &[
                (r * 0.8, gap),
                (r * 0.8, gap + 0.5),
                (r * 0.38, gap + 0.7),
                (r * 0.3, gap + r * 0.28),
                (r * 0.38, gap + r * 0.42),
                (r * 0.25, gap + r * 0.56),
                (0.0, gap + r * 0.58),
            ],
            28,
        );
        out.lathe(&[(0.0, -gap - 0.7), (r * 0.75, -gap - 0.6), (r * 0.75, -gap)], 28);
    } else {
        // The socket, a ring with a well, and the cap seen from the other side.
        out.lathe(
            &[
                (r * 0.85, gap),
                (r * 0.85, gap + 0.6),
                (r * 0.7, gap + r * 0.36),
                (r * 0.48, gap + r * 0.36),
                (r * 0.42, gap + 0.4),
                (0.0, gap + 0.3),
            ],
            28,
        );
        out.lathe(
            &[(0.0, -gap - r * 0.3), (r * 0.6, -gap - r * 0.26), (r * 0.92, -gap - r * 0.14), (r, -gap)],
            32,
        );
    }
    out
}

/// One tooth, at the edge of its half: x runs out from the cloth, y along the zipper.
pub fn tooth(z: &ZipStyle) -> Solid {
    let (g, mut out) = (z.gauge, Solid::default());
    match z.teeth {
        Teeth::Plastic => {
            out.block(v3(0.0, 0.0, 0.0), v3(g * 0.5, g * 0.30, g * 0.42));
            out.block(v3(g * 0.32, 0.0, 0.0), v3(g * 0.2, g * 0.22, g * 0.34));
        }
        Teeth::Metal => {
            out.block(v3(0.0, 0.0, 0.0), v3(g * 0.55, g * 0.20, g * 0.5));
            out.block(v3(g * 0.33, 0.0, 0.0), v3(g * 0.14, g * 0.14, g * 0.3));
        }
        Teeth::Nylon => {
            // One turn of the coil.
            let turn: Vec<(Vec3, Vec3, f32)> = (0..=8)
                .map(|k| {
                    let a = k as f32 / 8.0 * TAU;
                    let p =
                        v3(g * 0.1 + g * 0.3 * a.cos(), g * 0.2 * (k as f32 / 8.0 - 0.5), g * 0.18 * a.sin());
                    (p, v3(0.0, 1.0, 0.0), g * 0.07)
                })
                .collect();
            out.tube(&turn, 5, false, false);
        }
    }
    out
}

/// From one tooth of a half to the next.
pub fn tooth_pitch(z: &ZipStyle) -> f32 {
    match z.teeth {
        Teeth::Nylon => z.gauge * 0.28,
        _ => z.gauge * 0.52,
    }
}

/// The slider with its puller hanging towards -y, and a stopper. y runs the way the zipper closes.
pub fn slider(z: &ZipStyle) -> Solid {
    let (g, mut out) = (z.gauge * z.slider, Solid::default());
    out.block(v3(0.0, 0.0, g * 0.45), v3(g * 1.5, g * 1.7, g * 0.22));
    out.block(v3(0.0, 0.0, -g * 0.45), v3(g * 1.5, g * 1.7, g * 0.22));
    out.block(v3(0.0, g * 0.55, 0.0), v3(g * 0.3, g * 0.5, g * 0.8));
    for side in [-1.0, 1.0] {
        out.block(v3(side * g * 0.7, -g * 0.2, 0.0), v3(g * 0.14, g * 1.1, g * 0.9));
    }
    // The bridge the puller hangs from.
    let bridge: Vec<(Vec3, Vec3, f32)> = [(-0.5, 0.5), (-0.4, 0.85), (0.0, 1.0), (0.4, 0.85), (0.5, 0.5)]
        .iter()
        .map(|&(y, h)| (v3(0.0, y * g, h * g), v3(1.0, 0.0, 0.0), g * 0.12))
        .collect();
    out.tube(&bridge, 6, false, false);
    out
}

/// The tab that hangs from the slider's bridge, in the slider's own frame.
pub fn puller(z: &ZipStyle) -> Solid {
    let (g, p, mut out) = (z.gauge * z.slider, z.gauge * z.puller, Solid::default());
    out.block(v3(0.0, -p * 1.6, g * 0.78), v3(p * 0.75, p * 3.0, p * 0.2));
    out
}

pub fn stopper(z: &ZipStyle) -> Solid {
    let (g, mut out) = (z.gauge * z.stopper, Solid::default());
    out.block(Vec3::ZERO, v3(g * 0.7, g * 0.6, g * 0.55));
    out
}

/// The frame of something lying on the cloth at a place, turned in its plane; on the inside of the
/// cloth it faces the other way.
pub fn lying(spot: &Spot, angle: f32, back: bool, lift: f32) -> Frame {
    let z = if back { -spot.n } else { spot.n };
    let along = spot.toward(v2(1.0, 0.0).rotated(angle.to_radians()));
    let x = (along - z * along.dot(z)).normalized();
    let x = if x.length() > 0.5 { x } else { z.cross(Vec3::Y).normalized() };
    Frame { origin: spot.p + z * lift, x, y: z.cross(x), z }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The volume a closed mesh holds; only right when every face looks out.
    fn volume(s: &Solid) -> f32 {
        s.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| s.positions[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    fn size(s: &Solid) -> Vec3 {
        let (lo, hi) = Surface { positions: s.positions.clone(), ..Surface::default() }.bounds();
        hi - lo
    }

    #[test]
    fn a_button_has_its_measures_and_its_holes() {
        for shape in [ButtonShape::Flat, ButtonShape::Rimmed, ButtonShape::Dome, ButtonShape::Square] {
            for holes_ in [0, 2, 4] {
                let s = ButtonStyle {
                    shape,
                    holes: holes_,
                    width: 18.0,
                    thickness: 4.0,
                    ..ButtonStyle::new(1, "x")
                };
                let b = button(&s, 0.0);
                let d = size(&b.body);
                assert!((d.x - 18.0).abs() < 0.1 && (d.y - 18.0).abs() < 0.1, "{shape:?} {d:?}");
                assert!(d.z <= 4.0 + 1e-3 && d.z > 3.6, "{shape:?} {d:?}");
                // It is shut: the volume is a disc's or less, and each hole takes its own out.
                let solid = volume(&button(&ButtonStyle { holes: 0, ..s.clone() }, 0.0).body);
                assert!(solid > 300.0 && solid < 18.0 * 18.0 * 4.0, "{shape:?} {solid}");
                let (places, r) = holes(&s);
                let taken = solid - volume(&b.body);
                let wanted = places.len() as f32 * std::f32::consts::PI * r * r * height(&s, 0.3);
                assert!((taken - wanted).abs() < 0.25 * wanted + 1.0, "{shape:?} {holes_}: {taken} {wanted}");
                assert_eq!(b.thread.triangles.is_empty(), holes_ == 0);
            }
        }
    }

    #[test]
    fn a_toggle_is_long_and_threads_cross_as_they_are_told() {
        let s = ButtonStyle {
            shape: ButtonShape::Toggle,
            width: 40.0,
            thickness: 10.0,
            ..ButtonStyle::new(1, "x")
        };
        let d = size(&button(&s, 0.0).body);
        assert!((d.x - 40.0).abs() < 0.2 && d.y < 16.0, "{d:?}");
        let count =
            |thread| button(&ButtonStyle { thread, ..ButtonStyle::new(1, "x") }, 0.0).thread.triangles.len();
        assert_eq!(count(Thread::Cross), count(Thread::Parallel));
        assert_eq!(count(Thread::Square), 2 * count(Thread::Cross));
        // A longer thread reaches down to the cloth.
        let deep = button(&ButtonStyle::new(1, "x"), 3.0);
        let low = deep.thread.positions.iter().map(|p| p.z).fold(0.0, f32::min);
        assert!((low + 3.0).abs() < 1e-3);
    }

    #[test]
    fn snaps_and_zipper_parts_are_to_size() {
        let s = SnapStyle { width: 14.0, ..SnapStyle::new(1, "x") };
        assert!((size(&snap(&s, false, 0.0)).x - 14.0).abs() < 0.1);
        assert!(size(&snap(&s, true, 0.0)).x < 12.0);
        for teeth in [Teeth::Plastic, Teeth::Metal, Teeth::Nylon] {
            let z = ZipStyle { teeth, gauge: 8.0, ..ZipStyle::new(1, "x") };
            let d = size(&tooth(&z));
            assert!(d.x > 4.0 && d.x < 8.0 && d.y < tooth_pitch(&z) * 1.6, "{teeth:?} {d:?}");
        }
        let z = ZipStyle::new(1, "x");
        assert!(size(&slider(&z)).x > z.gauge * 1.4);
    }
}
