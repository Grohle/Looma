//! The final render: a path tracer.
//!
//! Light is followed backwards from the camera, through several bounces, to lamps with a size of their
//! own and to a dome all round. It runs on the processor and draws any rectangle of the picture for any
//! run of samples, so it can be given out in small steps and to several helpers. What a pixel gets
//! depends only on the scene, the pixel and the sample.
//!
//! The floor is not a thing in the room: it only keeps the shadow that falls on it, so that a garment
//! can be put on any background with its shadow.

pub mod bvh;
pub mod film;
pub mod lamps;
pub mod sampler;
pub mod shade;

use crate::render::Camera;
use bvh::{Bvh, Ray};
use cc_core::math::{v3, Vec2, Vec3};
use lamps::{disc, luminance, Dome, Incoming, Lamp, Rgb, PI};
use rt_cloth::fmath;
use sampler::Sampler;
use shade::{Cloth, Plain, Surface};

pub enum Stuff {
    /// Boxed: its look is large beside the others.
    Cloth(Box<Cloth>),
    Plain(Plain),
    /// Every point has its colour: a map.
    Painted,
}

impl Stuff {
    /// The share of light, and of looks, that goes straight through.
    fn open(&self) -> f32 {
        match self {
            Stuff::Cloth(c) => shade::sheer(c),
            Stuff::Plain(p) => 1.0 - p.alpha,
            Stuff::Painted => 0.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Point {
    pub at: Vec3,
    pub normal: Vec3,
    /// Where it lies on its pattern.
    pub flat: Vec2,
}

#[derive(Clone, Copy)]
pub struct Triangle {
    pub corners: [u32; 3],
    /// Its place in `Scene::parts`.
    pub part: u16,
    /// Bits 0 to 2: the side that starts at that corner is sewn.
    pub sewn: u8,
}

/// What the camera has besides a place: see `Stage`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    /// All that is seen from the camera, as a map of the world is.
    pub panorama: bool,
    /// Millimetres from the camera: nothing nearer or further is drawn.
    pub near: f32,
    pub far: f32,
    /// Radius of the opening and distance that is sharp, in millimetres; a radius of 0 is sharp everywhere.
    pub opening: f32,
    pub focus: f32,
    /// How much wider and higher things are drawn.
    pub stretch: (f32, f32),
}

impl Default for Lens {
    fn default() -> Lens {
        Lens { panorama: false, near: 1.0, far: 1e7, opening: 0.0, focus: 1000.0, stretch: (1.0, 1.0) }
    }
}

/// The part of a picture that is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The whole picture.
    pub width: u32,
    pub height: u32,
    /// The rectangle of it that is drawn.
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Frame {
    pub fn whole(width: u32, height: u32) -> Frame {
        Frame { width, height, x: 0, y: 0, w: width, h: height }
    }
}

pub struct Scene {
    pub points: Vec<Point>,
    pub triangles: Vec<Triangle>,
    pub parts: Vec<Stuff>,
    /// A colour for each point, for parts that are painted.
    pub paint: Vec<Rgb>,
    pub lamps: Vec<Lamp>,
    pub dome: Dome,
    pub camera: Camera,
    pub lens: Lens,
    pub frame: Frame,
    /// Whether the floor, at height 0, keeps the shadow of what stands on it.
    pub floor: bool,
    /// A point of a plane and the side of it that is taken away; and whether light goes through it too,
    /// or only the camera's look.
    pub cut: Option<(Vec3, Vec3, bool)>,
    /// Surfaces after the first that light is followed to.
    pub bounces: u32,
    /// Rays towards each lamp and the dome from what the camera sees.
    pub lights: u32,
    /// The most one ray may add: without it, a lamp found by chance leaves a white speck.
    pub brightest: f32,
    tree: Bvh,
}

/// Numbers `Scene::tile` gives for each pixel: colour (3), how much of it is something, the squares of
/// its brightness, the light on the floor's shadow, how much of it is floor, the squares of that light,
/// the surface's own colour (3), its direction (3), its distance and its part.
pub const CHANNELS: usize = 16;
/// The part of the floor; the others are theirs plus `FIRST`.
pub const FLOOR: f32 = 1.0;
pub const LAMP: f32 = 2.0;
pub const FIRST: f32 = 3.0;

/// A direction taken from the dome, with the light that comes along it to `from`: sampled by direction,
/// it is read where a finite dome is met.
fn from_dome(dome: &Dome, from: Vec3, mut l: Incoming) -> Incoming {
    l.radiance = dome.look_from(from, l.direction);
    l
}

/// How far from a surface the rays that leave it start, in millimetres.
const OFF: f32 = 0.03;
/// Surfaces that may be gone through (thin cloth, what a section hides) without counting.
const THROUGH: u32 = 64;

struct Met {
    t: f32,
    surface: Surface,
    at: Vec3,
    /// Where rays to the lamps start: on the smooth surface the triangles stand for.
    from: Vec3,
    part: f32,
}

#[derive(Default)]
struct Seen {
    color: Rgb,
    solid: bool,
    floor: Option<f32>,
    albedo: Rgb,
    normal: Vec3,
    distance: f32,
    part: f32,
}

impl Scene {
    /// Puts the triangles in order to be found. To be called once, when they are all there.
    pub fn prepare(&mut self) {
        let at = |i: u32| self.points[i as usize].at;
        let corners: Vec<[Vec3; 3]> = self.triangles.iter().map(|t| t.corners.map(at)).collect();
        self.tree = Bvh::new(&corners);
    }

    pub fn empty(camera: Camera, frame: Frame) -> Scene {
        Scene {
            points: Vec::new(),
            triangles: Vec::new(),
            parts: Vec::new(),
            paint: Vec::new(),
            lamps: Vec::new(),
            dome: Dome::new(&[]),
            camera,
            lens: Lens::default(),
            frame,
            floor: true,
            cut: None,
            bounces: 3,
            lights: 1,
            brightest: 20.0,
            tree: Bvh::default(),
        }
    }

    /// Adds a mesh as a new part, and gives its number.
    pub fn add(&mut self, stuff: Stuff, points: &[Point], triangles: &[[u32; 3]]) -> u16 {
        let (base, part) = (self.points.len() as u32, self.parts.len().min(60_000) as u16);
        self.parts.push(stuff);
        self.points.extend_from_slice(points);
        self.triangles.extend(triangles.iter().map(|t| Triangle {
            corners: t.map(|i| i + base),
            part,
            sewn: 0,
        }));
        part
    }

    fn hidden(&self, at: Vec3, camera: bool) -> bool {
        self.cut.is_some_and(|(through, away, all)| (camera || all) && (at - through).dot(away) > 0.0)
    }

    /// The camera's ray through a place of the picture (in pixels), and how far it goes.
    fn look(&self, x: f32, y: f32, lens: (f32, f32)) -> (Ray, f32) {
        let (c, l, f) = (&self.camera, &self.lens, &self.frame);
        let (eye, right, up, forward) = c.frame();
        let (w, h) = (f.width as f32, f.height as f32);
        if l.panorama {
            let (s, co) = fmath::sin_cos((x / w - 0.5) * 2.0 * PI);
            let (sv, cv) = fmath::sin_cos((0.5 - y / h) * PI);
            let d = forward * (co * cv) + right * (s * cv) + up * sv;
            return (Ray::new(eye + d * l.near, d), l.far - l.near);
        }
        let half = fmath::sin(c.fov.to_radians() * 0.5) / fmath::cos(c.fov.to_radians() * 0.5);
        let nx = (2.0 * x / w - 1.0) * half * w / h / l.stretch.0;
        let ny = (1.0 - 2.0 * y / h) * half / l.stretch.1;
        // The point of the sharp plane that is seen here, from any part of the opening.
        let (target, start) = if c.parallel {
            let on = eye + right * (nx * c.distance) + up * (ny * c.distance);
            (on + forward * l.focus, on)
        } else {
            (eye + (forward + right * nx + up * ny) * l.focus, eye)
        };
        let (a, b) = disc(lens);
        let start = start + (right * a + up * b) * l.opening;
        let d = (target - start).normalized();
        let cos = d.dot(forward).max(1e-3);
        (Ray::new(start + d * (l.near / cos), d), (l.far - l.near) / cos)
    }

    /// The share of light that gets from a point to a lamp.
    fn reaches(&self, from: Vec3, to: &Incoming) -> f32 {
        let ray = Ray::new(from, to.direction);
        let mut left = 1.0f32;
        self.tree.each(&ray, to.distance - 2.0 * OFF, |hit| {
            if self.hidden(ray.at(hit.t), false) {
                return false;
            }
            left *= self.parts[self.triangles[hit.triangle as usize].part as usize].open();
            left <= 0.0
        });
        left
    }

    /// The first surface a ray meets that is neither hidden nor gone through.
    fn meet(&self, mut ray: Ray, mut far: f32, camera: bool, s: &mut Sampler) -> Option<(Met, f32)> {
        let mut gone = 0.0f32;
        for _ in 0..THROUGH {
            let hit = self.tree.nearest(&ray, far)?;
            let t = &self.triangles[hit.triangle as usize];
            let at = ray.at(hit.t);
            let stuff = &self.parts[t.part as usize];
            let open = stuff.open();
            if self.hidden(at, camera) || (open > 0.0 && s.one() < open) {
                let step = hit.t + OFF;
                gone += step;
                far -= step;
                ray = Ray::new(ray.at(step), ray.direction);
                continue;
            }
            return Some((self.surface(&ray, hit, t, stuff, gone + hit.t, camera), gone + hit.t));
        }
        None
    }

    fn surface(&self, ray: &Ray, hit: bvh::Hit, t: &Triangle, stuff: &Stuff, far: f32, camera: bool) -> Met {
        let p = t.corners.map(|i| self.points[i as usize]);
        let w = [1.0 - hit.u - hit.v, hit.u, hit.v];
        let at = p[0].at * w[0] + p[1].at * w[1] + p[2].at * w[2];
        let (e1, e2) = (p[1].at - p[0].at, p[2].at - p[0].at);
        let mut side = e1.cross(e2).normalized();
        let mut n = (p[0].normal * w[0] + p[1].normal * w[1] + p[2].normal * w[2]).normalized();
        if n.length_sq() < 0.5 {
            n = side;
        }
        // The side that is looked at, whichever way the triangles were wound.
        if side.dot(ray.direction) > 0.0 {
            side = -side;
        }
        if n.dot(side) < 0.0 {
            n = -n;
        }
        // J. Hanika, "Hacking the Shadow Terminator", Ray Tracing Gems II, 2021: the triangles stand for
        // a smooth surface, and light is asked for from there.
        let lift: [Vec3; 3] = [0, 1, 2].map(|k| {
            let own = if p[k].normal.dot(side) < 0.0 { -p[k].normal } else { p[k].normal };
            own * -(at - p[k].at).dot(own).min(0.0)
        });
        let from = at + lift[0] * w[0] + lift[1] * w[1] + lift[2] * w[2] + side * OFF;
        let surface = match stuff {
            Stuff::Cloth(c) => {
                let (f1, f2) = (p[1].flat - p[0].flat, p[2].flat - p[0].flat);
                let det = f1.x * f2.y - f1.y * f2.x;
                // Which way in the room is up on the pattern.
                let warp = if det.abs() > 1e-9 { (e2 * f1.x - e1 * f2.x) / det } else { e1 };
                let flat = p[0].flat * w[0] + p[1].flat * w[1] + p[2].flat * w[2];
                let pixel = if camera { self.pixel(far) } else { 100.0 };
                let mut s = shade::cloth(c, flat, pixel, n, side, warp.normalized());
                if t.sewn != 0 {
                    groove(&mut s, t.sewn, w, &p, at, pixel);
                }
                s
            }
            Stuff::Plain(m) => shade::plain(m, n, side),
            Stuff::Painted => {
                let c = t.corners.map(|i| self.paint.get(i as usize).copied().unwrap_or([0.8; 3]));
                let mixed = [0, 1, 2].map(|k| c[0][k] * w[0] + c[1][k] * w[1] + c[2][k] * w[2]);
                let color = mixed.map(crate::render::to_linear);
                shade::plain(&Plain { color, roughness: 0.9, metal: false, alpha: 1.0 }, n, side)
            }
        };
        Met { t: far, surface, at, from, part: FIRST + f32::from(t.part) }
    }

    /// Millimetres a pixel covers at a distance.
    fn pixel(&self, far: f32) -> f32 {
        let half = fmath::sin(self.camera.fov.to_radians() * 0.5);
        let far = if self.camera.parallel { self.camera.distance } else { far };
        2.0 * far * half / self.frame.height as f32
    }

    /// Light that comes straight from the lamps and the dome to a surface. `rays` towards each of them, or
    /// with 0 one towards any of them.
    fn lit(&self, m: &Met, wo: Vec3, rays: u32, s: &mut Sampler) -> Rgb {
        let mut sum = [0.0f32; 3];
        let sources = self.lamps.len() + usize::from(!self.dome.is_dark());
        if sources == 0 {
            return sum;
        }
        let chosen = if rays == 0 { Some((s.one() * sources as f32) as usize) } else { None };
        let (rays, share) = (rays.max(1), if rays == 0 { sources as f32 } else { 1.0 / rays as f32 });
        for source in 0..sources {
            if chosen.is_some_and(|c| c != source) {
                continue;
            }
            for _ in 0..rays {
                let uv = s.two();
                let light = match self.lamps.get(source) {
                    Some(lamp) => lamp.sample(m.from, uv),
                    None => self.dome.sample(uv).map(|l| from_dome(&self.dome, m.from, l)),
                };
                let Some(light) = light else { continue };
                let (f, chance) = m.surface.eval(wo, light.direction);
                if luminance(f) <= 0.0 {
                    continue;
                }
                // Light that comes through the cloth arrives at its other side.
                let from = if light.direction.dot(m.surface.flat) > 0.0 {
                    m.from
                } else {
                    m.at - m.surface.flat * OFF
                };
                let reach = self.reaches(from, &light);
                if reach <= 0.0 {
                    continue;
                }
                let k = if light.pdf > 0.0 {
                    let own = light.pdf / share;
                    share * reach / light.pdf * (own * own) / (own * own + chance * chance)
                } else {
                    share * reach
                };
                add(&mut sum, [0, 1, 2].map(|i| f[i] * light.radiance[i] * k), self.brightest);
            }
        }
        sum
    }

    /// The share of the light a point of the floor would get that does reach it.
    fn shadow(&self, at: Vec3, s: &mut Sampler) -> f32 {
        let (mut all, mut left) = (0.0f32, 0.0f32);
        let from = v3(at.x, OFF, at.z);
        for source in 0..=self.lamps.len() {
            let uv = s.two();
            let light = match self.lamps.get(source) {
                Some(lamp) => lamp.sample(from, uv),
                None => self.dome.sample(uv).map(|l| from_dome(&self.dome, from, l)),
            };
            let Some(light) = light.filter(|l| l.direction.y > 0.0) else { continue };
            let k =
                light.direction.y * luminance(light.radiance) / if light.pdf > 0.0 { light.pdf } else { 1.0 };
            all += k;
            left += k * self.reaches(from, &light);
        }
        if all > 0.0 {
            left / all
        } else {
            1.0
        }
    }

    fn follow(&self, x: f32, y: f32, s: &mut Sampler) -> Seen {
        let lens = if self.lens.opening > 0.0 { s.two() } else { (0.0, 0.0) };
        let (mut ray, mut far) = self.look(x, y, lens);
        let mut seen = Seen::default();
        let mut left = [1.0f32; 3];
        // The chance the last surface had of sending the ray where it went.
        let mut chance = 0.0f32;
        for bounce in 0..=self.bounces {
            let camera = bounce == 0;
            let met = self.meet(ray, far, camera, s);
            let near = met.as_ref().map_or(far, |m| m.1);
            // A lamp in the way.
            let sources = (self.lamps.len() + usize::from(!self.dome.is_dark())) as f32;
            let rays = if bounce == 1 { self.lights as f32 } else { 1.0 / sources };
            let weigh = |pdf: f32| {
                let own = pdf * rays;
                chance * chance / (chance * chance + own * own)
            };
            let mut lamp: Option<(f32, Rgb, f32)> = None;
            for l in self.lamps.iter().filter(|l| l.seen || !camera) {
                if let Some(m) = l.meet(ray.origin, ray.direction) {
                    if m.0 < near && lamp.is_none_or(|b| m.0 < b.0) {
                        lamp = Some(m);
                    }
                }
            }
            if camera && self.floor && ray.direction.y < -1e-5 {
                let t = -ray.origin.y / ray.direction.y;
                if t > 0.0 && t < lamp.map_or(near, |l| l.0) {
                    seen.floor = Some(self.shadow(ray.at(t), s));
                    seen.part = FLOOR;
                    return seen;
                }
            }
            if let Some((t, radiance, pdf)) = lamp {
                let k = if camera { 1.0 } else { weigh(pdf) };
                add(&mut seen.color, [0, 1, 2].map(|i| left[i] * radiance[i] * k), self.brightest);
                if camera {
                    (seen.solid, seen.part, seen.distance) = (true, LAMP, t);
                    seen.albedo = [1.0; 3];
                }
                return seen;
            }
            let Some((m, _)) = met else {
                if !camera {
                    let radiance = self.dome.look_from(ray.origin, ray.direction);
                    let k = weigh(self.dome.pdf(ray.direction));
                    add(&mut seen.color, [0, 1, 2].map(|i| left[i] * radiance[i] * k), self.brightest);
                }
                return seen;
            };
            let wo = -ray.direction;
            if camera {
                let c = &m.surface;
                let gloss = luminance(c.shine);
                seen.solid = true;
                seen.albedo = c.albedo.map(|a| (a + gloss).min(1.0));
                (seen.normal, seen.distance, seen.part) = (c.n, m.t, m.part);
            }
            let direct = self.lit(&m, wo, if camera { self.lights } else { 0 }, s);
            add(&mut seen.color, [0, 1, 2].map(|i| left[i] * direct[i]), self.brightest);
            if bounce == self.bounces {
                break;
            }
            let Some(next) = m.surface.sample(wo, s.one(), s.two()) else { break };
            for (l, w) in left.iter_mut().zip(next.weight) {
                *l *= w;
            }
            // What is too faint to matter is dropped by chance, and what stays makes up for it.
            let most = left[0].max(left[1]).max(left[2]);
            if bounce > 0 {
                let keep = most.clamp(0.05, 0.95);
                if s.one() >= keep {
                    break;
                }
                left = left.map(|l| l / keep);
            }
            if !(most > 0.0 && most.is_finite()) {
                break;
            }
            chance = next.pdf;
            let side = if next.direction.dot(m.surface.flat) > 0.0 { OFF } else { -OFF };
            ray = Ray::new(m.at + m.surface.flat * side, next.direction);
            far = 1e8;
        }
        seen
    }

    /// Adds the samples `from..from + count` of every pixel of a rectangle (of `frame`'s part) and puts
    /// `CHANNELS` numbers for each pixel in `out`, row by row.
    pub fn tile(&self, (x0, y0, w, h): (u32, u32, u32, u32), from: u32, count: u32, out: &mut Vec<f32>) {
        out.clear();
        out.reserve((w * h) as usize * CHANNELS);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let (px, py) = (x + self.frame.x, y + self.frame.y);
                let mut p = [0.0f32; CHANNELS];
                for k in from..from + count {
                    let mut s = Sampler::new(px, py, k);
                    let (dx, dy) = s.two();
                    let seen = self.follow(px as f32 + dx, py as f32 + dy, &mut s);
                    if k == from {
                        p[15] = seen.part;
                    }
                    if let Some(lit) = seen.floor {
                        p[5] += lit;
                        p[6] += 1.0;
                        p[7] += lit * lit;
                    } else if seen.solid {
                        let c = seen.color.map(|c| if c.is_finite() { c } else { 0.0 });
                        let l = luminance(c);
                        for i in 0..3 {
                            p[i] += c[i];
                            p[8 + i] += seen.albedo[i];
                        }
                        p[3] += 1.0;
                        p[4] += l * l;
                        p[11] += seen.normal.x;
                        p[12] += seen.normal.y;
                        p[13] += seen.normal.z;
                        p[14] += seen.distance;
                    }
                }
                out.extend_from_slice(&p);
            }
        }
    }

    /// How far from the camera the nearest thing is at a place of the picture (shares of its size), and
    /// where in the room.
    pub fn pick(&self, x: f32, y: f32) -> Option<(f32, Vec3)> {
        let sharp = (0.0, 0.0);
        let (ray, far) = self.look(x * self.frame.width as f32, y * self.frame.height as f32, sharp);
        let (m, _) = self.meet(ray, far, true, &mut Sampler::new(0, 0, 0))?;
        let (eye, _, _, forward) = self.camera.frame();
        Some(((m.at - eye).dot(forward), m.at))
    }
}

/// Adds light, no more than `most` at once.
fn add(sum: &mut Rgb, light: Rgb, most: f32) {
    let l = luminance(light);
    let k = if l > most { most / l } else { 1.0 };
    if l.is_finite() {
        (0..3).for_each(|i| sum[i] += light[i] * k);
    }
}

/// Cloth that is sewn turns in at the seam: a valley a millimetre or two wide, darker at its bottom. From
/// afar it is as wide as a pixel and fainter in proportion, so that it stays a line and never a row of dots.
fn groove(s: &mut Surface, sewn: u8, w: [f32; 3], p: &[Point; 3], at: Vec3, pixel: f32) {
    const WIDE: f32 = 1.5;
    let wide = WIDE.max(pixel * 1.2);
    let deep = WIDE / wide;
    for k in 0..3 {
        if sewn >> k & 1 == 0 {
            continue;
        }
        let (a, b, c) = (p[k].at, p[(k + 1) % 3].at, p[(k + 2) % 3].at);
        let edge = (b - a).normalized();
        let into = c - a - edge * (c - a).dot(edge);
        let far = w[(k + 2) % 3] * into.length();
        if far < wide {
            let t = (1.0 - far / wide) * deep;
            let inward = (a + edge * (at - a).dot(edge) - at).normalized();
            s.n = (s.n + inward * (0.9 * t)).normalized();
            s.albedo = s.albedo.map(|c| c * (1.0 - 0.45 * t));
        }
    }
}

#[cfg(test)]
mod tests;
