//! How surfaces take the light in a render.
//!
//! `cloth` is the one place where what a fabric looks like becomes a surface: whatever `Material` comes
//! to say of a fabric (a picture, a relief, a shine of its own) is read there and nowhere else.

use super::lamps::{disc, square, Rgb, PI};
use crate::render::{to_linear, warp_share, warp_up, Material};
use cc_core::math::{v3, Vec2, Vec3};
use rt_cloth::fmath;

/// A fabric, as a render needs to know it.
#[derive(Clone, Debug)]
pub struct Cloth {
    pub look: Material,
    /// Grams per square metre: thin cloth lets light through.
    pub weight: f32,
    /// What is left of it when the garment is shown see-through.
    pub alpha: f32,
}

/// Anything that is not cloth. Linear colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plain {
    pub color: Rgb,
    pub roughness: f32,
    pub metal: bool,
    /// Less than 1 is see-through.
    pub alpha: f32,
}

/// A surface at one point, towards whoever looks at it.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub n: Vec3,
    /// The triangle's own side that is looked at.
    pub flat: Vec3,
    /// Along the highlight's shorter way.
    pub along: Vec3,
    pub albedo: Rgb,
    /// The share of what it scatters that comes out at the other side.
    pub through: f32,
    /// The glow of loose fibres.
    pub fuzz: f32,
    pub shine: Rgb,
    /// Roughness of the highlight along and across.
    pub a: (f32, f32),
}

pub struct Bounce {
    pub direction: Vec3,
    /// What the light that comes this way is multiplied by.
    pub weight: Rgb,
    pub pdf: f32,
}

/// The share of light that goes straight between the threads.
pub fn sheer(c: &Cloth) -> f32 {
    let holes = if c.look.weave == 0 || c.weight > 120.0 { 0.0 } else { fmath::exp(-c.weight / 34.0) * 0.9 };
    1.0 - (1.0 - holes) * c.alpha
}

/// A fabric at a point of its pattern. `pixel` is how many millimetres of it a pixel covers, `warp` the
/// way its threads run there.
pub fn cloth(c: &Cloth, at: Vec2, pixel: f32, n: Vec3, flat: Vec3, warp: Vec3) -> Surface {
    let m = &c.look;
    let warp = (warp - n * warp.dot(n)).normalized();
    let warp = if warp.length_sq() < 0.5 { square(n).0 } else { warp };
    let weft = warp.cross(n);
    let color = m.warp.map(to_linear);
    let mut s = Surface {
        n,
        flat,
        along: warp,
        albedo: color,
        through: if c.weight < 320.0 { 0.45 * fmath::exp(-c.weight / 60.0) } else { 0.0 },
        fuzz: m.fuzz,
        shine: [0.04; 3],
        a: (0.0, 0.0),
    };
    let rough = (m.roughness * m.roughness).max(0.02);
    // Long floats of smooth threads shine across themselves.
    let stretch = match m.weave {
        4 => 0.75,
        2 | 3 => 0.3,
        _ => 0.0,
    };
    s.a = ((rough * (1.0 + stretch)).min(1.0), (rough * (1.0 - 0.6 * stretch)).max(0.02));
    if m.weave == 0 || m.threads_per_mm <= 0.0 {
        return s;
    }
    let other = m.weft.map(to_linear);
    let (tx, ty) = (at.x * m.threads_per_mm, at.y * m.threads_per_mm);
    // Fades out as a thread gets narrower than two pixels, so the weave never shimmers.
    let seen = (1.6 - 2.4 * pixel * m.threads_per_mm).clamp(0.0, 1.0);
    let share = warp_share(m.weave);
    // From afar only the threads' mean is left, in colour as in how much their relief shades.
    let mean = 1.0 - 0.12 * m.depth;
    for k in 0..3 {
        s.albedo[k] = (other[k] + (color[k] - other[k]) * share) * mean;
    }
    if seen <= 0.0 {
        return s;
    }
    // Each thread is a cylinder: where on it the point is, and which way it bends.
    let (up, across, side) = if m.weave == 6 {
        // The loops of a knit: columns of chevrons.
        let x = tx - tx.floor() - 0.5;
        let y = ty + x.abs() * 1.3;
        let lean = warp * 0.6 + weft * (0.8 * x.signum());
        (true, y - y.floor() - 0.5, lean.normalized())
    } else {
        let up = warp_up(tx.floor(), ty.floor(), m.weave);
        let across = if up { tx - tx.floor() - 0.5 } else { ty - ty.floor() - 0.5 };
        (up, across, if up { weft } else { warp })
    };
    let round = 1.0 - 4.0 * across * across;
    let near = if up { color } else { other };
    let relief = 1.0 + (0.62 + 0.5 * round - 1.0) * m.depth;
    s.albedo = [0, 1, 2].map(|k| s.albedo[k] + (near[k] * relief - s.albedo[k]) * seen);
    s.n = (n + side * (across * 1.8 * m.depth * seen)).normalized();
    s
}

pub fn plain(p: &Plain, n: Vec3, flat: Vec3) -> Surface {
    let a = (p.roughness * p.roughness).max(0.002);
    let (albedo, shine) = if p.metal { ([0.0; 3], p.color) } else { (p.color, [0.045; 3]) };
    Surface { n, flat, along: square(n).0, albedo, through: 0.0, fuzz: 0.0, shine, a: (a, a) }
}

fn schlick(f0: Rgb, cos: f32) -> Rgb {
    let c = (1.0 - cos).clamp(0.0, 1.0);
    let c5 = c * c * c * c * c;
    f0.map(|f| f + (1.0 - f) * c5)
}

impl Surface {
    fn local(&self, w: Vec3) -> Vec3 {
        v3(w.dot(self.along), w.dot(self.n.cross(self.along)), w.dot(self.n))
    }

    fn room(&self, w: Vec3) -> Vec3 {
        self.along * w.x + self.n.cross(self.along) * w.y + self.n * w.z
    }

    /// How likely the highlight is chosen over the rest of the surface.
    fn gloss(&self, cos: f32) -> f32 {
        let f = schlick(self.shine, cos);
        let (s, d) = (f[0] + f[1] + f[2], self.albedo[0] + self.albedo[1] + self.albedo[2]);
        if d <= 0.0 {
            return 1.0;
        }
        (s / (s + d)).clamp(0.1, 0.9)
    }

    fn lambda(&self, w: Vec3) -> f32 {
        let (x, y) = (w.x * self.a.0, w.y * self.a.1);
        0.5 * ((1.0 + (x * x + y * y) / (w.z * w.z).max(1e-12)).sqrt() - 1.0)
    }

    fn facets(&self, h: Vec3) -> f32 {
        let (x, y) = (h.x / self.a.0, h.y / self.a.1);
        let d = x * x + y * y + h.z * h.z;
        1.0 / (PI * self.a.0 * self.a.1 * d * d)
    }

    /// What it sends from `wi` towards `wo`, times the cosine at `wi`, and the chance `sample` has of
    /// taking `wi`.
    pub fn eval(&self, wo: Vec3, wi: Vec3) -> (Rgb, f32) {
        let (o, i) = (self.local(wo), self.local(wi));
        let oz = o.z.max(0.02);
        let gloss = self.gloss(oz);
        let out = wi.dot(self.flat) > 0.0;
        if !out || i.z <= 0.0 {
            // Only what comes through the cloth.
            if out || i.z >= 0.0 || self.through <= 0.0 {
                return ([0.0; 3], 0.0);
            }
            let k = -i.z * self.through / PI;
            return (self.albedo.map(|a| a.sqrt() * a * k), (1.0 - gloss) * k);
        }
        let h = (v3(o.x, o.y, oz) + i).normalized();
        let cos = i.dot(h).clamp(0.0, 1.0);
        let f = schlick(self.shine, cos);
        let o = v3(o.x, o.y, oz);
        let d = self.facets(h);
        let lo = self.lambda(o);
        let spec = d / (4.0 * oz * (1.0 + lo + self.lambda(i)));
        let pdf_spec = d / (4.0 * oz * (1.0 + lo));
        // The fibres: Estevez and Kulla's distribution, with Ashikhmin's visibility.
        let mut haze = 0.0;
        if self.fuzz > 0.0 {
            let sin2 = (1.0 - h.z * h.z).max(0.0);
            // Roughness 0.4: (2 + 1/a) sin^(1/a) / 2π.
            let d = 4.5 * sin2 * fmath::powf(sin2, 0.25) / (2.0 * PI);
            haze = d / (4.0 * (i.z + oz - i.z * oz)) * self.fuzz * 0.55;
        }
        let keep = (1.0 - self.through) * (1.0 - 0.22 * self.fuzz) / PI;
        let c = [0, 1, 2].map(|k| {
            let diffuse = self.albedo[k] * (1.0 - f[k]) * keep;
            let fibre = haze * (0.35 + 0.65 * self.albedo[k].sqrt());
            (diffuse + fibre) * i.z + f[k] * spec
        });
        (c, gloss * pdf_spec + (1.0 - gloss) * (1.0 - self.through) * i.z / PI)
    }

    /// A direction the light may have come from, in proportion to how much it would matter.
    pub fn sample(&self, wo: Vec3, choice: f32, uv: (f32, f32)) -> Option<Bounce> {
        let o = self.local(wo);
        let o = v3(o.x, o.y, o.z.max(0.02));
        let gloss = self.gloss(o.z);
        let i = if choice < gloss {
            // E. Heitz, "Sampling the GGX Distribution of Visible Normals", JCGT 7(4), 2018.
            let v = v3(o.x * self.a.0, o.y * self.a.1, o.z).normalized();
            let t1 = if v.z > 0.999_9 { Vec3::X } else { v3(-v.y, v.x, 0.0).normalized() };
            let t2 = v.cross(t1);
            let (p1, p2) = disc(uv);
            let s = 0.5 * (1.0 + v.z);
            let p2 = (1.0 - s) * (1.0 - p1 * p1).max(0.0).sqrt() + s * p2;
            let n = t1 * p1 + t2 * p2 + v * (1.0 - p1 * p1 - p2 * p2).max(0.0).sqrt();
            let h = v3(n.x * self.a.0, n.y * self.a.1, n.z.max(1e-6)).normalized();
            h * (2.0 * o.dot(h)) - o
        } else {
            let (x, y) = disc(uv);
            let z = (1.0 - x * x - y * y).max(0.0).sqrt().max(1e-4);
            // The number that chose is used again to choose the side.
            let again = (choice - gloss) / (1.0 - gloss);
            v3(x, y, if again < self.through { -z } else { z })
        };
        let direction = self.room(i).normalized();
        let (f, pdf) = self.eval(wo, direction);
        (pdf > 1e-6).then(|| Bounce { direction, weight: f.map(|f| f / pdf), pdf })
    }
}

#[cfg(test)]
mod tests {
    use super::super::sampler::Sampler;
    use super::*;

    fn surfaces() -> Vec<(&'static str, Surface)> {
        let white = Plain { color: [1.0; 3], roughness: 0.5, metal: false, alpha: 1.0 };
        let p = |roughness, metal| plain(&Plain { roughness, metal, ..white }, Vec3::Z, Vec3::Z);
        let look = || Material {
            weave: 4,
            threads_per_mm: 5.0,
            depth: 0.3,
            fuzz: 0.6,
            roughness: 0.4,
            ..Material::flat([1.0; 3])
        };
        let c = |weight, pixel| {
            let c = Cloth { look: look(), weight, alpha: 1.0 };
            cloth(&c, Vec2::ZERO, pixel, Vec3::Z, Vec3::Z, Vec3::Y)
        };
        vec![
            ("matt", p(0.9, false)),
            ("polished", p(0.2, false)),
            ("metal", p(0.35, true)),
            ("satin", c(300.0, 9.0)),
            ("thin satin", c(50.0, 9.0)),
            ("satin from near", c(90.0, 0.01)),
        ]
    }

    #[test]
    fn nothing_gives_back_more_light_than_it_gets() {
        for (name, s) in surfaces() {
            for wo in [v3(0.0, 0.0, 1.0), v3(0.6, 0.0, 0.8), v3(0.0, 0.9, 0.435)] {
                let n = 8192;
                let mut sum = 0.0;
                for k in 0..n {
                    let mut r = Sampler::new(1, 1, k);
                    sum += s.sample(wo, r.one(), r.two()).map_or(0.0, |b| b.weight[1]);
                }
                let given = sum / n as f32;
                assert!((0.55..1.06).contains(&given), "{name} from {wo:?} gives {given}");
            }
        }
    }

    #[test]
    fn directions_are_as_likely_as_they_say() {
        for (name, s) in surfaces() {
            let wo = v3(0.5, 0.3, 0.81).normalized();
            // Over every direction the chances add up to one (what falls under the surface is lost).
            let n = 60_000;
            let mut sum = 0.0;
            for k in 0..n {
                let (u, v) = Sampler::new(2, 1, k).two();
                let z = 1.0 - 2.0 * u;
                let r = (1.0 - z * z).sqrt();
                let (sin, cos) = fmath::sin_cos(2.0 * PI * v);
                sum += s.eval(wo, v3(r * cos, r * sin, z)).1 * 4.0 * PI;
            }
            let all = sum / n as f32;
            assert!((0.9..1.03).contains(&all), "{name}: {all}");
        }
    }

    #[test]
    fn thin_cloth_lets_light_through_and_thick_does_not() {
        let c =
            |weight| Cloth { look: Material { weave: 1, ..Material::flat([0.8; 3]) }, weight, alpha: 1.0 };
        assert!(sheer(&c(40.0)) > 0.2 && sheer(&c(40.0)) < 0.4);
        assert!(sheer(&c(150.0)) == 0.0 && (sheer(&Cloth { alpha: 0.45, ..c(150.0) }) - 0.55).abs() < 1e-6);
        let at = |weight| {
            cloth(&c(weight), Vec2::ZERO, 9.0, Vec3::Z, Vec3::Z, Vec3::Y).eval(Vec3::Z, -Vec3::Z).0[0]
        };
        assert!(at(40.0) > 0.03 && at(40.0) > 2.0 * at(160.0) && at(400.0) == 0.0);
    }
}
