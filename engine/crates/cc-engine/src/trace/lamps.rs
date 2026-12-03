//! What gives light in a render: lamps of several shapes, and the dome all round the room.
//!
//! A lamp of strength 1 lights a surface that faces it from a metre away with 1, whatever its size:
//! a larger one only makes softer shadows. 1 is what a thousand candelas give.

pub use cc_core::lightfiles::{DomePicture, Profile};
use cc_core::math::{v3, Frame, Vec3};
use rt_cloth::fmath;
use std::sync::Arc;

pub type Rgb = [f32; 3];
pub const PI: f32 = std::f32::consts::PI;

pub fn luminance(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

pub enum Shape {
    /// Half its width and half its height; it shines to one side, their cross product's.
    Rectangle(Vec3, Vec3),
    /// Its radius.
    Sphere(f32),
    /// Where it points, the cosines at which its cone ends and starts to fade, and how large it is.
    Spot(Vec3, f32, f32, f32),
    /// Where its light goes: parallel, the same everywhere.
    Sun(Vec3),
    /// A measured lamp: its frame (z is the axis) and what it gives in each direction.
    Profile(Frame, Arc<Profile>),
}

pub struct Lamp {
    /// Millimetres.
    pub at: Vec3,
    pub shape: Shape,
    /// Linear colour times strength.
    pub power: Rgb,
    /// Whether the camera sees the lamp itself.
    pub seen: bool,
}

/// Light that could reach a point from one direction.
#[derive(Clone, Copy, Debug)]
pub struct Incoming {
    pub direction: Vec3,
    pub distance: f32,
    pub radiance: Rgb,
    /// Per solid angle; 0 when only this direction can have it, and `radiance` is then irradiance.
    pub pdf: f32,
}

/// Two directions square to `n`.
pub fn square(n: Vec3) -> (Vec3, Vec3) {
    // Duff et al., "Building an Orthonormal Basis, Revisited", JCGT 6(1), 2017.
    let s = 1.0f32.copysign(n.z);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    (v3(1.0 + s * n.x * n.x * a, s * b, -s * n.x), v3(b, s + n.y * n.y * a, -n.y))
}

/// A point of a disc of radius 1.
pub fn disc((u, v): (f32, f32)) -> (f32, f32) {
    let r = u.sqrt();
    let (s, c) = fmath::sin_cos(2.0 * PI * v);
    (r * c, r * s)
}

impl Lamp {
    /// The radiance of the lamp's own surface.
    fn surface(&self) -> Rgb {
        let area = match &self.shape {
            Shape::Rectangle(a, b) => 4.0 * a.length() * b.length(),
            Shape::Sphere(r) => PI * r * r,
            _ => return [0.0; 3],
        };
        self.power.map(|p| p * 1e6 / area.max(1.0))
    }

    pub fn sample(&self, p: Vec3, uv: (f32, f32)) -> Option<Incoming> {
        let from_point = |at: Vec3, along: &dyn Fn(Vec3) -> f32| {
            let d = at - p;
            let distance = d.length().max(1.0);
            let direction = d / distance;
            let k = along(-direction) * 1e6 / (distance * distance);
            Incoming { direction, distance, radiance: self.power.map(|p| p * k), pdf: 0.0 }
        };
        let out = match &self.shape {
            Shape::Rectangle(a, b) => {
                let d = self.at + *a * (2.0 * uv.0 - 1.0) + *b * (2.0 * uv.1 - 1.0) - p;
                let distance = d.length().max(1.0);
                let direction = d / distance;
                let n = a.cross(*b);
                let area = 4.0 * n.length();
                let cos = -direction.dot(n) * 4.0 / area;
                if cos <= 1e-4 {
                    return None;
                }
                let pdf = distance * distance / (area * cos);
                Incoming { direction, distance, radiance: self.surface(), pdf }
            }
            Shape::Sphere(r) => {
                let d = self.at - p;
                let far = d.length();
                if far <= r * 1.001 {
                    return None;
                }
                let axis = d / far;
                let sin2 = r * r / (far * far);
                // 1 - cos without losing the digits of a small lamp far away.
                let open = sin2 / (1.0 + (1.0 - sin2).sqrt());
                let cos = 1.0 - uv.0 * open;
                let sin = (1.0 - cos * cos).max(0.0).sqrt();
                let (s, c) = fmath::sin_cos(2.0 * PI * uv.1);
                let (x, y) = square(axis);
                let direction = x * (sin * c) + y * (sin * s) + axis * cos;
                let b = far * cos;
                let distance = b - (b * b - (far * far - r * r)).max(0.0).sqrt();
                Incoming { direction, distance, radiance: self.surface(), pdf: 1.0 / (2.0 * PI * open) }
            }
            Shape::Spot(to, end, start, radius) => {
                let (x, y) = square(*to);
                let (a, b) = disc(uv);
                from_point(self.at + (x * a + y * b) * *radius, &|out| {
                    let t = ((out.dot(*to) - end) / (start - end).max(1e-4)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                })
            }
            Shape::Sun(to) => {
                // As wide as two suns: a shadow edge that is sharp without being a line.
                let (x, y) = square(*to);
                let (a, b) = disc(uv);
                let direction = (-*to + (x * a + y * b) * 0.009).normalized();
                Incoming { direction, distance: 1e9, radiance: self.power, pdf: 0.0 }
            }
            Shape::Profile(f, profile) => from_point(self.at, &|out| {
                candela(profile, v3(out.dot(f.x), out.dot(f.y), out.dot(f.z))) * 1e-3
            }),
        };
        (luminance(out.radiance) > 0.0).then_some(out)
    }

    /// Where a ray meets the lamp's own surface: how far, its radiance, and the chance `sample` had of
    /// taking that direction.
    pub fn meet(&self, origin: Vec3, direction: Vec3) -> Option<(f32, Rgb, f32)> {
        match &self.shape {
            Shape::Rectangle(a, b) => {
                let n = a.cross(*b);
                let cos = direction.dot(n);
                if cos >= 0.0 {
                    return None;
                }
                let t = (self.at - origin).dot(n) / cos;
                let on = origin + direction * t - self.at;
                let inside = on.dot(*a).abs() <= a.length_sq() && on.dot(*b).abs() <= b.length_sq();
                let area = 4.0 * n.length();
                (t > 0.0 && inside).then(|| (t, self.surface(), t * t / (area * (-cos * 4.0 / area))))
            }
            Shape::Sphere(r) => {
                let d = self.at - origin;
                let b = d.dot(direction);
                let c = d.length_sq() - r * r;
                if c <= 0.0 || b <= 0.0 || b * b < c {
                    return None;
                }
                let sin2 = r * r / d.length_sq();
                let open = sin2 / (1.0 + (1.0 - sin2).sqrt());
                Some((b - (b * b - c).sqrt(), self.surface(), 1.0 / (2.0 * PI * open)))
            }
            _ => None,
        }
    }
}

// ---- the dome -----------------------------------------------------------------------------------

/// The ready-made surroundings, drawn by `surroundings`: there is no picture behind any of them.
pub const DOMES: &[&str] = &["studio", "soft", "window", "daylight", "evening", "boutique"];

const WIDE: usize = 128;
const HIGH: usize = 64;

/// The light that comes from all round, as a picture of it: a row for each height, from straight up
/// to straight down, the middle of each row being the front of the room.
pub struct Dome {
    width: usize,
    height: usize,
    rgb: Vec<Rgb>,
    /// Running sums of how likely each row, and each place of a row, is.
    rows: Vec<f32>,
    cells: Vec<f32>,
    finite: Option<Finite>,
}

/// A dome that is not infinitely far (see `Light::finite`): millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finite {
    pub reach: f32,
    pub projection: f32,
    pub blend: f32,
}

/// A soft-edged rectangle of light on the dome: where its middle is (degrees round and up), half its
/// width and height, and how far (in degrees) it fades.
fn panel(yaw: f32, up: f32, at: (f32, f32), half: (f32, f32), fade: f32) -> f32 {
    let off = (yaw - at.0 + 540.0).rem_euclid(360.0) - 180.0;
    let edge = |d: f32, half: f32| ((half + fade - d.abs()) / fade).clamp(0.0, 1.0);
    let t = edge(off, half.0) * edge(up - at.1, half.1);
    t * t * (3.0 - 2.0 * t)
}

/// What is seen of a ready-made surrounding in a direction: degrees round from the front towards the
/// mannequin's left, and up from the horizon.
fn surroundings(kind: usize, yaw: f32, up: f32) -> Rgb {
    let mix = |a: Rgb, b: Rgb, t: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t.clamp(0.0, 1.0));
    let add = |a: Rgb, b: Rgb, t: f32| [0, 1, 2].map(|k| a[k] + b[k] * t);
    let high = (up / 90.0).clamp(0.0, 1.0);
    let white = [1.0; 3];
    match DOMES[kind.min(DOMES.len() - 1)] {
        "soft" => mix([0.62; 3], [1.0, 1.0, 1.0], up / 180.0 + 0.5),
        "window" => {
            let wall = mix([0.10, 0.095, 0.09], [0.16, 0.16, 0.165], up / 180.0 + 0.5);
            let pane = panel(yaw, up, (-78.0, 22.0), (30.0, 26.0), 6.0);
            let bars = 1.0 - 0.75 * panel(yaw, up, (-78.0, 22.0), (0.8, 60.0), 1.2);
            let back = panel(yaw, up, (105.0, 10.0), (34.0, 30.0), 25.0);
            add(add(wall, [0.93, 0.97, 1.06], 9.0 * pane * bars), [1.0, 0.97, 0.92], 0.35 * back)
        }
        "daylight" => {
            if up < 0.0 {
                return mix([0.42, 0.42, 0.42], [0.26, 0.26, 0.26], -up / 30.0);
            }
            let sky = mix([1.0, 1.04, 1.10], [0.40, 0.60, 1.05], high.sqrt());
            let sun = panel(yaw, up, (-38.0, 48.0), (5.0, 5.0), 9.0);
            add(sky, [1.0, 0.92, 0.78], 30.0 * sun)
        }
        "evening" => {
            let ground = [0.13, 0.11, 0.11];
            if up < 0.0 {
                return mix([0.34, 0.22, 0.17], ground, -up / 20.0);
            }
            let west = panel(yaw, 0.0, (-64.0, 0.0), (28.0, 1.0), 110.0);
            let sky = mix([1.25, 0.66, 0.36], [0.16, 0.22, 0.42], (up / 46.0).sqrt());
            let sky = mix(mix([0.34, 0.30, 0.42], [0.14, 0.19, 0.38], up / 50.0), sky, west);
            add(sky, [1.0, 0.56, 0.24], 24.0 * panel(yaw, up, (-64.0, 11.0), (5.0, 4.0), 9.0))
        }
        "boutique" => {
            let wall = mix([0.22, 0.20, 0.18], [0.12, 0.115, 0.11], (up / 60.0).abs());
            let mut c = wall;
            for k in 0..6 {
                let at = (k as f32 * 60.0 - 20.0, 58.0);
                c = add(c, [1.0, 0.90, 0.76], 26.0 * panel(yaw, up, at, (4.0, 2.5), 3.0));
            }
            add(c, [0.95, 0.97, 1.0], 2.6 * panel(yaw, up, (12.0, 14.0), (24.0, 17.0), 10.0))
        }
        // The low contrast of a studio: a grey room, and large soft boxes above and to the sides.
        _ => {
            let room = mix([0.40; 3], [0.62; 3], up / 180.0 + 0.5);
            let over = ((up - 52.0) / 22.0).clamp(0.0, 1.0);
            let c = add(room, white, 0.9 * over * over * (3.0 - 2.0 * over));
            let c = add(c, white, 1.9 * panel(yaw, up, (-52.0, 26.0), (17.0, 22.0), 9.0));
            let c = add(c, white, 0.75 * panel(yaw, up, (62.0, 18.0), (15.0, 26.0), 10.0));
            add(c, white, 1.1 * panel(yaw, up, (168.0, 34.0), (26.0, 12.0), 12.0))
        }
    }
}

impl Dome {
    /// The sum of several surroundings, each turned by its own degrees and coloured.
    pub fn new(parts: &[(Source<'_>, f32, Rgb)]) -> Dome {
        let real = parts.iter().any(|p| matches!(p.0, Source::Picture(_)));
        let (width, height) = if real { (256, 128) } else { (WIDE, HIGH) };
        let mut rgb = vec![[0.0; 3]; width * height];
        for (y, row) in rgb.chunks_exact_mut(width).enumerate() {
            let up = 90.0 - (y as f32 + 0.5) * 180.0 / height as f32;
            for (x, c) in row.iter_mut().enumerate() {
                let yaw = (x as f32 + 0.5) * 360.0 / width as f32 - 180.0;
                for (source, turn, tint) in parts {
                    let at = yaw - turn;
                    let seen = match source {
                        Source::Ready(kind) => surroundings(*kind, at, up),
                        Source::Picture(p) => p.look(at, up).map(|c| c.min(1e6)),
                    };
                    for k in 0..3 {
                        c[k] += seen[k] * tint[k];
                    }
                }
            }
        }
        let (mut rows, mut cells) = (Vec::with_capacity(height), Vec::with_capacity(rgb.len()));
        let mut all = 0.0f32;
        for (y, row) in rgb.chunks_exact(width).enumerate() {
            // Cells near the poles are smaller.
            let size = fmath::sin((y as f32 + 0.5) / height as f32 * PI);
            let mut sum = 0.0f32;
            for c in row {
                sum += luminance(*c);
                cells.push(sum);
            }
            all += sum * size;
            rows.push(all);
        }
        Dome { width, height, rgb, rows, cells, finite: None }
    }

    /// The same surroundings, at a distance or not.
    pub fn with_finite(mut self, finite: Option<Finite>) -> Dome {
        self.finite = finite;
        self
    }

    /// The direction of the picture that light leaving `from` along `d` comes from. Infinitely far, the
    /// same; a finite dome is met by the ray on its sphere, or, going down, on the floor, and is read from
    /// its projection centre towards that point, the two blended near the horizon.
    pub fn seen_from(&self, from: Vec3, d: Vec3) -> Vec3 {
        let Some(f) = self.finite else { return d };
        let r = f.reach;
        // The point stays inside the sphere: there is one meeting ahead.
        let b = from.dot(d);
        let c = from.length_sq() - r * r;
        let t = (-b + (b * b - c).max(0.0).sqrt()).max(0.0);
        let on_sphere = from + d * t;
        let met = if d.y < 0.0 && from.y > 0.0 {
            let on_floor = from + d * (-from.y / d.y).min(t);
            // Down to the horizon the floor gives way to the sphere over the blend's band.
            let band = f.blend * 0.5;
            let k = if band > 0.0 { ((d.y + band) / band).clamp(0.0, 1.0) } else { 0.0 };
            let k = k * k * (3.0 - 2.0 * k);
            on_floor + (on_sphere - on_floor) * k
        } else {
            on_sphere
        };
        let seen = met - v3(0.0, f.projection, 0.0);
        if seen.length_sq() > 1e-6 {
            seen.normalized()
        } else {
            d
        }
    }

    /// The light from `d` that reaches `from`.
    pub fn look_from(&self, from: Vec3, d: Vec3) -> Rgb {
        self.look(self.seen_from(from, d))
    }

    pub fn is_dark(&self) -> bool {
        self.rows.last().is_none_or(|&s| s <= 0.0)
    }

    /// Degrees across and down, as shares of the picture.
    fn place(d: Vec3) -> (f32, f32) {
        let u = fmath::atan2(d.x, d.z) / (2.0 * PI) + 0.5;
        (u, fmath::acos(d.y.clamp(-1.0, 1.0)) / PI)
    }

    pub fn look(&self, d: Vec3) -> Rgb {
        let (u, v) = Dome::place(d);
        let (x, y) = (u * self.width as f32 - 0.5, v * self.height as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |x: f32, y: f32| {
            let x = x.rem_euclid(self.width as f32) as usize % self.width;
            self.rgb[(y.max(0.0) as usize).min(self.height - 1) * self.width + x]
        };
        let (a, b) = (at(x0, y0), at(x0 + 1.0, y0));
        let (c, d) = (at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
        [0, 1, 2].map(|k| {
            let (top, low) = (a[k] + (b[k] - a[k]) * fx, c[k] + (d[k] - c[k]) * fx);
            top + (low - top) * fy
        })
    }

    /// The chance `sample` has of taking a direction, per solid angle.
    pub fn pdf(&self, d: Vec3) -> f32 {
        let (u, v) = Dome::place(d);
        let x = ((u * self.width as f32) as usize).min(self.width - 1);
        let y = ((v * self.height as f32) as usize).min(self.height - 1);
        self.pdf_of(x, y)
    }

    fn pdf_of(&self, x: usize, y: usize) -> f32 {
        let all = self.rows[self.height - 1];
        if all <= 0.0 {
            return 0.0;
        }
        let here = luminance(self.rgb[y * self.width + x]);
        here * (self.width * self.height) as f32 / (all * 2.0 * PI * PI)
    }

    pub fn sample(&self, (u, v): (f32, f32)) -> Option<Incoming> {
        let all = *self.rows.last()?;
        if all <= 0.0 {
            return None;
        }
        let find = |sums: &[f32], at: f32| {
            let i = sums.partition_point(|&s| s <= at).min(sums.len() - 1);
            let from = if i == 0 { 0.0 } else { sums[i - 1] };
            (i, ((at - from) / (sums[i] - from).max(1e-20)).clamp(0.0, 0.999_99))
        };
        let (y, fy) = find(&self.rows, v * all);
        let row = &self.cells[y * self.width..(y + 1) * self.width];
        let (x, fx) = find(row, u * row[self.width - 1]);
        let (s, c) = fmath::sin_cos(((x as f32 + fx) / self.width as f32 - 0.5) * 2.0 * PI);
        let (sv, cv) = fmath::sin_cos((y as f32 + fy) / self.height as f32 * PI);
        let direction = v3(sv * s, cv, sv * c);
        let pdf = self.pdf_of(x, y);
        (pdf > 0.0).then(|| Incoming { direction, distance: 1e9, radiance: self.look(direction), pdf })
    }
}

pub enum Source<'a> {
    Ready(usize),
    Picture(&'a DomePicture),
}

/// Candelas a measured lamp gives in a direction of its own frame: z is its axis.
fn candela(p: &Profile, d: Vec3) -> f32 {
    let gamma = fmath::atan2((d.x * d.x + d.y * d.y).sqrt(), d.z).to_degrees();
    p.at(gamma, fmath::atan2(d.x, d.y).to_degrees())
}

/// All the light a measured lamp gives, in lumens, read from the same table as the render's.
pub fn lumens(p: &Profile) -> f32 {
    let ring = |gamma: f32| (0..72).map(|k| p.at(gamma, k as f32 * 5.0 + 2.5)).sum::<f32>() / 72.0;
    (0..180)
        .map(|g| ring(g as f32 + 0.5) * fmath::sin((g as f32 + 0.5).to_radians()) * 2.0 * PI * PI / 180.0)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::super::sampler::Sampler;
    use super::*;

    fn white(shape: Shape, at: Vec3) -> Lamp {
        Lamp { at, shape, power: [1.0; 3], seen: true }
    }

    /// The light a lamp gives to a point that faces along `n`, worked out by sampling.
    fn irradiance(lamp: &Lamp, p: Vec3, n: Vec3) -> f32 {
        let count = 4096;
        (0..count)
            .filter_map(|i| lamp.sample(p, Sampler::new(1, 2, i).two()))
            .map(|s| s.radiance[0] * s.direction.dot(n).max(0.0) / if s.pdf > 0.0 { s.pdf } else { 1.0 })
            .sum::<f32>()
            / count as f32
    }

    #[test]
    fn a_lamp_of_strength_one_gives_one_from_a_metre_away() {
        let up = v3(0.0, 1000.0, 0.0);
        let small = Shape::Rectangle(v3(20.0, 0.0, 0.0), v3(0.0, 0.0, 20.0));
        for (name, shape) in [
            ("rectangle", small),
            ("sphere", Shape::Sphere(30.0)),
            ("spot", Shape::Spot(-Vec3::Y, 0.7, 0.8, 5.0)),
            ("sun", Shape::Sun(-Vec3::Y)),
        ] {
            let e = irradiance(&white(shape, up), Vec3::ZERO, Vec3::Y);
            assert!((e - 1.0).abs() < 0.01, "{name}: {e}");
        }
        // Twice as far, a quarter of it; the back of a rectangle gives none.
        let far = white(Shape::Sphere(30.0), up * 2.0);
        assert!((irradiance(&far, Vec3::ZERO, Vec3::Y) - 0.25).abs() < 0.003);
        let away = white(Shape::Rectangle(v3(0.0, 0.0, 20.0), v3(20.0, 0.0, 0.0)), up);
        assert_eq!(irradiance(&away, Vec3::ZERO, Vec3::Y), 0.0);
    }

    #[test]
    fn a_lamp_that_is_met_says_the_same_as_one_that_is_sampled() {
        for shape in [Shape::Rectangle(v3(300.0, 0.0, 0.0), v3(0.0, 0.0, 200.0)), Shape::Sphere(250.0)] {
            let lamp = white(shape, v3(100.0, 900.0, -50.0));
            for i in 0..64 {
                let s = lamp.sample(Vec3::ZERO, Sampler::new(3, 3, i).two()).unwrap();
                let (t, radiance, pdf) =
                    lamp.meet(Vec3::ZERO, s.direction).expect("a sampled direction meets it");
                assert!((t - s.distance).abs() < 0.5, "{t} {}", s.distance);
                assert!((pdf / s.pdf - 1.0).abs() < 0.01 && radiance == s.radiance);
            }
            assert!(lamp.meet(Vec3::ZERO, -Vec3::Y).is_none());
        }
    }

    #[test]
    fn the_dome_is_sampled_as_bright_as_it_is() {
        for (kind, name) in DOMES.iter().enumerate() {
            let dome = Dome::new(&[(Source::Ready(kind), 0.0, [1.0; 3])]);
            let n = 16_384;
            let even: f32 = (0..n)
                .map(|i| {
                    let (u, v) = Sampler::new(0, 0, i).two();
                    let y = 1.0 - 2.0 * u;
                    let (s, c) = fmath::sin_cos(2.0 * PI * v);
                    let r = (1.0 - y * y).sqrt();
                    luminance(dome.look(v3(r * s, y, r * c))) * 4.0 * PI
                })
                .sum::<f32>()
                / n as f32;
            let own = (0..n)
                .filter_map(|i| dome.sample(Sampler::new(9, 0, i).two()))
                .map(|s| {
                    assert!((dome.pdf(s.direction) / s.pdf - 1.0).abs() < 0.2 || s.direction.y.abs() > 0.99);
                    luminance(s.radiance) / s.pdf
                })
                .sum::<f32>()
                / n as f32;
            assert!((own / even - 1.0).abs() < 0.04, "{name}: {own} {even}");
        }
        assert!(Dome::new(&[]).is_dark() && Dome::new(&[]).sample((0.5, 0.5)).is_none());
    }

    #[test]
    fn a_turned_dome_is_the_same_dome_turned() {
        let at = |turn: f32, yaw: f32| {
            let dome = Dome::new(&[(Source::Ready(2), turn, [1.0; 3])]);
            let (s, c) = fmath::sin_cos(yaw.to_radians());
            luminance(dome.look(v3(s * 0.94, 0.34, c * 0.94)))
        };
        assert!(at(0.0, -70.0) > 4.0 && at(0.0, 20.0) < 1.0);
        assert!(at(90.0, 20.0) > 4.0 && at(90.0, -70.0) < 1.0);
    }

    #[test]
    fn a_measured_lamp_gives_the_light_its_table_holds() {
        let p = Profile::parse("TILT=NONE\n1 1000 2 3 1 1 2 0 0 0\n1 1 10\n0 45 90\n0\n500 250 0\n").unwrap();
        // 2π ∫ 1000 (1 - γ / 90°) sin γ dγ = 2π 1000 (1 - 2/π).
        assert!((lumens(&p) / (2000.0 * PI * (1.0 - 2.0 / PI)) - 1.0).abs() < 0.001, "{}", lumens(&p));
        let frame = Frame { origin: Vec3::ZERO, x: Vec3::X, y: Vec3::Z, z: -Vec3::Y };
        let lamp = white(Shape::Profile(frame, Arc::new(p)), v3(0.0, 1000.0, 0.0));
        assert!((irradiance(&lamp, Vec3::ZERO, Vec3::Y) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_finite_dome_is_read_where_the_ray_meets_it() {
        let dome = Dome::new(&[(Source::Ready(0), 0.0, [1.0; 3])]);
        let up = v3(0.0, 1.0, 0.0);
        // Infinitely far, every direction is itself.
        assert_eq!(dome.seen_from(v3(0.0, 1000.0, 0.0), v3(1.0, 0.0, 0.0)), v3(1.0, 0.0, 0.0));
        let dome = dome.with_finite(Some(Finite { reach: 2000.0, projection: 1700.0, blend: 0.0 }));
        // Straight up from under the centre, still up; level from below the centre, met lower down.
        assert!((dome.seen_from(v3(0.0, 1000.0, 0.0), up) - up).length() < 1e-5);
        let level = dome.seen_from(v3(0.0, 1000.0, 0.0), v3(1.0, 0.0, 0.0));
        let met = v3(3.0f32.sqrt() * 1000.0, 1000.0 - 1700.0, 0.0).normalized();
        assert!((level - met).length() < 1e-4, "{level:?}");
        // Going down it meets the floor: straight down is still straight down from above the point.
        let down = dome.seen_from(v3(0.0, 1000.0, 0.0), v3(0.0, -1.0, 0.0));
        assert!((down - v3(0.0, -1.0, 0.0)).length() < 1e-5);
        let slant = dome.seen_from(v3(0.0, 1000.0, 0.0), v3(1.0, -1.0, 0.0).normalized());
        assert!((slant - v3(1000.0, -1700.0, 0.0).normalized()).length() < 1e-4, "{slant:?}");
    }
}
