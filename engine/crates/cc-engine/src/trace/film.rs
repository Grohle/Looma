//! The film of a render: it gathers what the tiles give, says how noisy it still is, and is developed
//! into a picture as often as one likes while it goes on.
//!
//! The filter that takes the noise away is ported from Repackshot's `rt-post/src/denoise.rs`, same owner
//! and licence: an edge-avoiding à-trous wavelet (Dammertz et al., HPG 2010) led by each pixel's own
//! variance (Schied et al., HPG 2017), which never mixes two parts. Here it also clears the shadow on the
//! floor, which is another kind of light.

use super::lamps::{luminance, Rgb};
use super::{CHANNELS, FIRST, FLOOR, LAMP};
use crate::render::{to_linear, to_srgb};
use rt_cloth::fmath;

/// How light becomes colour.
pub const CURVES: &[&str] = &["natural", "hsv-exponential", "reinhard"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Develop {
    /// The light is multiplied by this.
    pub exposure: f32,
    /// 0 is as it comes; from -1 to 1.
    pub contrast: f32,
    /// Its place in `CURVES`.
    pub curve: usize,
    /// For Reinhard's: 1 only multiplies, 0 never reaches white.
    pub burn: f32,
    /// sRGB, at the top and at the bottom; without it the picture is see-through.
    pub background: Option<(Rgb, Rgb)>,
    /// How much of the noise is taken away, 0 to 1.
    pub clean: f32,
    /// How dark the shadow on the floor is, 0 to 1.
    pub shadow: f32,
}

impl Default for Develop {
    fn default() -> Develop {
        let background = Some(crate::render::STUDIO);
        Develop { exposure: 1.0, contrast: 0.0, curve: 0, burn: 0.5, background, clean: 1.0, shadow: 0.85 }
    }
}

#[derive(Clone, Copy, Default)]
struct Pixel {
    /// Colour, how much of it is something, the squares of its brightness.
    color: Rgb,
    solid: f32,
    squares: f32,
    /// The light on the floor, how much of it is floor, its squares.
    lit: f32,
    floor: f32,
    lit_squares: f32,
}

#[derive(Clone, Copy, Default)]
struct Guide {
    distance: f32,
    part: u16,
    albedo: [u8; 3],
    normal: [i8; 3],
}

pub struct Film {
    pub width: usize,
    pub height: usize,
    pixels: Vec<Pixel>,
    guides: Vec<Guide>,
    /// Samples each pixel has.
    counts: Vec<u32>,
}

const KERNEL: [f32; 5] = [1.0 / 16.0, 0.25, 0.375, 0.25, 1.0 / 16.0];
const LEVELS: usize = 5;
/// Rows the filter needs to know on each side of those it clears.
const HALO: usize = (2 << LEVELS) + 8;
/// Rows developed at a time, so that a large picture needs little more memory than its film.
const BAND: usize = 192;
/// A pixel this many times brighter than everything round it is a speck.
const SPECK: f32 = 4.0;

/// exp(-x), near enough and without a call.
fn fall(x: f32) -> f32 {
    let t = (1.0 - x * (1.0 / 16.0)).max(0.0);
    let t = t * t * t * t;
    t * t * t * t
}

/// What the filter looks at in a pixel.
#[derive(Clone, Copy, Default)]
struct Look {
    light: Rgb,
    variance: f32,
    part: u16,
    normal: Rgb,
    distance: f32,
    /// How the distance changes to the right and down.
    slope: [f32; 2],
    albedo: Rgb,
}

impl Look {
    /// How alike two pixels' surfaces are, 0 to 1 (as the exponent of `fall`, and the normals' factor).
    fn alike(&self, o: &Look, dx: f32, dy: f32) -> (f32, f32) {
        let dot =
            (self.normal[0] * o.normal[0] + self.normal[1] * o.normal[1] + self.normal[2] * o.normal[2])
                .clamp(0.0, 1.0);
        let n = (0..6).fold(dot, |v, _| v * v);
        let expected = (self.slope[0] * dx + self.slope[1] * dy).abs();
        let depth = (self.distance - o.distance).abs() / (expected + 1e-3 * self.distance + 1e-6);
        let color: f32 = (0..3).map(|k| (self.albedo[k] - o.albedo[k]).abs()).sum();
        (depth + color * 10.0, n)
    }
}

impl Film {
    pub fn new(width: u32, height: u32) -> Film {
        let n = width as usize * height as usize;
        Film {
            width: width as usize,
            height: height as usize,
            pixels: vec![Pixel::default(); n],
            guides: vec![Guide::default(); n],
            counts: vec![0; n],
        }
    }

    /// Takes what `Scene::tile` gave for a rectangle. The samples of a pixel must come in their order.
    pub fn add(&mut self, (x0, y0, w, h): (u32, u32, u32, u32), count: u32, tile: &[f32]) -> bool {
        let fits = (x0 + w) as usize <= self.width && (y0 + h) as usize <= self.height;
        if !fits || tile.len() != (w * h) as usize * CHANNELS || count == 0 {
            return false;
        }
        for (i, t) in tile.chunks_exact(CHANNELS).enumerate() {
            let (x, y) = (x0 as usize + i % w as usize, y0 as usize + i / w as usize);
            let at = y * self.width + x;
            if self.counts[at] == 0 {
                let solid = t[3].max(1.0);
                let byte = |v: f32| (v / solid * 255.0 + 0.5) as u8;
                let turn = |v: f32| (v / solid * 127.0).round() as i8;
                self.guides[at] = Guide {
                    distance: t[14] / solid,
                    part: t[15] as u16,
                    albedo: [byte(t[8]), byte(t[9]), byte(t[10])],
                    normal: [turn(t[11]), turn(t[12]), turn(t[13])],
                };
            }
            let p = &mut self.pixels[at];
            (0..3).for_each(|k| p.color[k] += t[k]);
            p.solid += t[3];
            p.squares += t[4];
            p.lit += t[5];
            p.floor += t[6];
            p.lit_squares += t[7];
            self.counts[at] += count;
        }
        true
    }

    /// The mean of what a rectangle's pixels may still be off by, next to how bright they are.
    pub fn noise(&self, (x0, y0, w, h): (u32, u32, u32, u32)) -> f32 {
        let mut sum = 0.0f32;
        for y in y0 as usize..((y0 + h) as usize).min(self.height) {
            for x in x0 as usize..((x0 + w) as usize).min(self.width) {
                let at = y * self.width + x;
                let (p, n) = (&self.pixels[at], self.counts[at] as f32);
                if n < 2.0 {
                    return 1.0;
                }
                let off = |sum: f32, squares: f32| {
                    let mean = sum / n;
                    let variance = (squares / n - mean * mean).max(0.0) / (n - 1.0);
                    variance.sqrt() / (mean + 0.1)
                };
                sum += off(luminance(p.color), p.squares) + off(p.lit, p.lit_squares);
            }
        }
        sum / (w * h).max(1) as f32
    }

    /// What the filter knows of some rows.
    fn looks(&self, from: usize, to: usize) -> Vec<Look> {
        let w = self.width;
        let mut out: Vec<Look> = (from * w..to * w)
            .map(|at| {
                let (p, g, n) = (&self.pixels[at], &self.guides[at], self.counts[at].max(1) as f32);
                let mean_variance = |mean: f32, squares: f32| {
                    if n < 2.0 {
                        return 1.0;
                    }
                    (squares / n - mean * mean).max(0.0) / (n - 1.0)
                };
                if p.floor > p.solid {
                    let lit = p.lit / p.floor;
                    let variance = mean_variance(p.lit / n, p.lit_squares);
                    let part = FLOOR as u16;
                    return Look {
                        light: [lit; 3],
                        variance,
                        part,
                        normal: [0.0, 1.0, 0.0],
                        albedo: [1.0; 3],
                        ..Look::default()
                    };
                }
                if p.solid <= 0.0 || f32::from(g.part) < FIRST {
                    let light = p.color.map(|c| c / p.solid.max(1.0));
                    return Look {
                        light,
                        part: if p.solid > 0.0 { LAMP as u16 } else { 0 },
                        albedo: [1.0; 3],
                        ..Look::default()
                    };
                }
                let albedo = g.albedo.map(|a| (f32::from(a) / 255.0).max(0.01));
                let light = [0, 1, 2].map(|k| p.color[k] / p.solid / albedo[k]);
                let own = luminance(albedo) * p.solid / n;
                let variance = mean_variance(luminance(p.color) / n, p.squares) / (own * own);
                let normal = g.normal.map(|v| f32::from(v) / 127.0);
                Look { light, variance, part: g.part, normal, distance: g.distance, slope: [0.0; 2], albedo }
            })
            .collect();
        let h = to - from;
        for y in 0..h {
            for x in 0..w {
                let at = y * w + x;
                let here = out[at];
                if f32::from(here.part) < FIRST {
                    continue;
                }
                let slope = |a: Option<usize>, b: Option<usize>| {
                    let z = |q: Option<usize>| {
                        q.map(|q| out[q]).filter(|q| q.part == here.part).map(|q| q.distance)
                    };
                    match (z(a), z(b)) {
                        (Some(a), Some(b)) => 0.5 * (b - a),
                        (Some(a), None) => here.distance - a,
                        (None, Some(b)) => b - here.distance,
                        _ => 0.0,
                    }
                };
                let across = slope((x > 0).then(|| at - 1), (x + 1 < w).then_some(at + 1));
                let down = slope((y > 0).then(|| at.wrapping_sub(w)), (y + 1 < h).then_some(at + w));
                out[at].slope = [across, down];
            }
        }
        out
    }

    fn neighbours(
        &self,
        x: usize,
        y: usize,
        h: usize,
        radius: usize,
        step: usize,
    ) -> impl Iterator<Item = (usize, i32, i32)> {
        let (w, r) = (self.width as i32, radius as i32);
        let (x, y, h, step) = (x as i32, y as i32, h as i32, step as i32);
        (-r..=r).flat_map(move |j| (-r..=r).map(move |i| (i, j))).filter_map(move |(i, j)| {
            let (qx, qy) = (x + i * step, y + j * step);
            (qx >= 0 && qy >= 0 && qx < w && qy < h).then_some(((qy * w + qx) as usize, i, j))
        })
    }

    /// The light of some rows without its noise.
    fn clear(&self, from: usize, to: usize) -> Vec<Rgb> {
        let w = self.width;
        let (lo, hi) = (from.saturating_sub(HALO), (to + HALO).min(self.height));
        let h = hi - lo;
        let mut looks = self.looks(lo, hi);
        let filtered = |l: &Look| l.part == FLOOR as u16 || f32::from(l.part) >= FIRST;
        // Specks first: the filter would keep them as they are.
        let before: Vec<f32> = looks.iter().map(|l| luminance(l.light)).collect();
        for y in 0..h {
            for x in 0..w {
                let at = y * w + x;
                let part = looks[at].part;
                if !filtered(&looks[at]) || before[at] < 0.05 {
                    continue;
                }
                let (mut most, mut variance, mut count) = (0.0f32, 0.0f32, 0);
                for (q, _, _) in self.neighbours(x, y, h, 1, 1) {
                    if q != at && looks[q].part == part {
                        most = most.max(before[q]);
                        variance = variance.max(looks[q].variance);
                        count += 1;
                    }
                }
                let limit = SPECK * most + 0.05;
                if count >= 3 && before[at] > limit {
                    looks[at].light = looks[at].light.map(|c| c * limit / before[at]);
                    looks[at].variance = variance;
                }
            }
        }
        let mut light: Vec<Rgb> = looks.iter().map(|l| l.light).collect();
        let mut variance: Vec<f32> = looks.iter().map(|l| l.variance).collect();
        let (mut next_light, mut next_variance) = (light.clone(), variance.clone());
        for level in 0..LEVELS {
            let step = 1usize << level;
            let lum: Vec<f32> = light.iter().map(|&l| luminance(l)).collect();
            for y in 0..h {
                for x in 0..w {
                    let at = y * w + x;
                    let here = &looks[at];
                    if !filtered(here) {
                        continue;
                    }
                    let (mut sw, mut sv) = (0.0f32, 0.0f32);
                    for (q, i, j) in self.neighbours(x, y, h, 1, 1) {
                        if looks[q].part == here.part {
                            let k = [0.25, 0.5, 0.25][(i + 1) as usize] * [0.25, 0.5, 0.25][(j + 1) as usize];
                            sw += k;
                            sv += k * variance[q];
                        }
                    }
                    let tight = 1.0 / (4.0 * (sv / sw + 1e-10).sqrt());
                    let (mut weights, mut spread, mut sum) = (0.0f32, 0.0f32, [0.0f32; 3]);
                    for (q, i, j) in self.neighbours(x, y, h, 2, step) {
                        let there = &looks[q];
                        if there.part != here.part {
                            continue;
                        }
                        let (dx, dy) = ((i * step as i32) as f32, (j * step as i32) as f32);
                        let (off, n) = if q == at { (0.0, 1.0) } else { here.alike(there, dx, dy) };
                        let k = KERNEL[(i + 2) as usize] * KERNEL[(j + 2) as usize] * n;
                        if k < 1e-5 {
                            continue;
                        }
                        let k = k * fall((lum[at] - lum[q]).abs() * tight + off);
                        weights += k;
                        spread += k * k * variance[q];
                        (0..3).for_each(|c| sum[c] += k * light[q][c]);
                    }
                    next_light[at] = sum.map(|s| s / weights);
                    next_variance[at] = spread / (weights * weights);
                }
            }
            std::mem::swap(&mut light, &mut next_light);
            std::mem::swap(&mut variance, &mut next_variance);
        }
        light[(from - lo) * w..(to - lo) * w].to_vec()
    }

    /// The picture as it is now: RGBA, rows from the top.
    pub fn develop(&self, o: &Develop) -> Vec<u8> {
        let w = self.width;
        let mut out = Vec::with_capacity(w * self.height * 4);
        for top in (0..self.height).step_by(BAND) {
            let end = (top + BAND).min(self.height);
            let clean = if o.clean > 0.0 { self.clear(top, end) } else { Vec::new() };
            for y in top..end {
                let t = y as f32 / (self.height.max(2) - 1) as f32;
                let under = o.background.map(|(a, b)| [0, 1, 2].map(|k| to_linear(a[k] + (b[k] - a[k]) * t)));
                for x in 0..w {
                    let at = y * w + x;
                    let (p, n) = (&self.pixels[at], self.counts[at].max(1) as f32);
                    let mut color = p.color.map(|c| c / p.solid.max(1e-6));
                    let mut lit = if p.floor > 0.0 { p.lit / p.floor } else { 1.0 };
                    if let Some(c) = clean.get((y - top) * w + x) {
                        let mix = |a: f32, b: f32| a + (b - a) * o.clean;
                        if p.floor > p.solid {
                            lit = mix(lit, c[0]);
                        } else if f32::from(self.guides[at].part) >= FIRST {
                            let g = self.guides[at].albedo.map(|a| (f32::from(a) / 255.0).max(0.01));
                            color = [0, 1, 2].map(|k| mix(color[k], c[k] * g[k]));
                        }
                    }
                    let solid = p.solid / n;
                    let dark = p.floor / n * (1.0 - lit).clamp(0.0, 1.0) * o.shadow;
                    let shown = o.curve(color.map(|c| c * o.exposure));
                    let (mixed, alpha) = match under {
                        Some(b) => ([0, 1, 2].map(|k| shown[k] * solid + b[k] * (1.0 - solid - dark)), 1.0),
                        None => {
                            let alpha = solid + dark;
                            (shown.map(|c| c * solid / alpha.max(1e-6)), alpha)
                        }
                    };
                    out.extend(mixed.map(|c| (to_srgb(c) * 255.0 + 0.5) as u8));
                    out.push((alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                }
            }
        }
        out
    }
}

impl Develop {
    /// Light as a screen can show it, still linear.
    fn curve(&self, c: Rgb) -> Rgb {
        let c = match CURVES[self.curve.min(CURVES.len() - 1)] {
            "hsv-exponential" => {
                let most = c[0].max(c[1]).max(c[2]);
                let k = if most > 1e-6 { (1.0 - fmath::exp(-most)) / most } else { 1.0 };
                c.map(|v| v * k)
            }
            "reinhard" => c.map(|v| v * self.burn + v / (1.0 + v) * (1.0 - self.burn)),
            // As it is up to three quarters, so that a fabric keeps its colour; what is brighter bends
            // towards white together.
            _ => {
                let most = c[0].max(c[1]).max(c[2]);
                if most <= 0.75 {
                    c
                } else {
                    let over = (most - 0.75) / 0.25;
                    let bent = 0.75 + 0.25 * (1.0 - fmath::exp(-over));
                    let pale = (1.0 - 0.75 / most) * 0.35;
                    c.map(|v| {
                        let v = v * bent / most;
                        v + (bent - v) * pale
                    })
                }
            }
        };
        if self.contrast == 0.0 {
            return c;
        }
        // About the middle grey, as the eye sees it.
        let k = fmath::exp2(self.contrast);
        c.map(|v| to_linear((0.5 + (to_srgb(v) - 0.5) * k).clamp(0.0, 1.0)))
    }
}
