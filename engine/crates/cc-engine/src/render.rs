//! Pictures of the fitting room, drawn in software: no window and no GPU needed, so the command
//! line and the MCP server can show a garment anywhere. The image depends only on its inputs.
//!
//! The shading is the same, formula by formula, as the fitting room's in `ui/src/view3d.ts`.

use crate::textures::{chance, Texture};
use cc_core::material::{apply, Affine};
use cc_core::math::{v2, v3, Vec2, Vec3};
use std::sync::Arc;

/// A surface to draw. Positions are millimetres.
pub struct Surface<'a> {
    pub positions: &'a [Vec3],
    /// One per position, or empty to shade each triangle flat.
    pub normals: &'a [Vec3],
    pub triangles: &'a [[u32; 3]],
    pub paint: Paint<'a>,
    pub faces: Faces,
    /// How bright the side turned away from the outside is, next to the outside: 1 is the same.
    pub back: f32,
    /// Less than 1 is see-through.
    pub alpha: f32,
    /// Draws the triangles' edges.
    pub mesh: bool,
    /// Drawn as if this much further away (millimetres): cloth lies a little off the skin, and its
    /// triangles cut corners over curves; without it the skin shows through in specks.
    pub behind: f32,
}

impl<'a> Surface<'a> {
    /// An ordinary opaque surface of one colour.
    pub fn plain(
        positions: &'a [Vec3],
        normals: &'a [Vec3],
        triangles: &'a [[u32; 3]],
        color: [f32; 3],
    ) -> Surface<'a> {
        Surface {
            positions,
            normals,
            triangles,
            paint: Paint::Flat(color),
            faces: Faces::Outside,
            back: 1.0,
            alpha: 1.0,
            mesh: false,
            behind: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faces {
    Both,
    Outside,
    Inside,
}

pub enum Paint<'a> {
    /// One sRGB colour for the whole surface.
    Flat([f32; 3]),
    /// An sRGB colour for every point.
    Points(&'a [[f32; 3]]),
    /// What each run of triangles wears, sorted by first triangle, and where each point lies on its
    /// flat pattern.
    Fabrics(&'a [Worn], &'a [Vec2]),
}

/// How a run of triangles is dressed.
#[derive(Clone, Debug)]
pub struct Worn {
    pub first_triangle: u32,
    /// The face, the back and the cut edge.
    pub sides: [Material; 3],
    /// Triangles of the run from which, when the cloth is drawn with its thickness, the back and the edge
    /// start; past the end when it is a single sheet.
    pub parts: [u32; 2],
    /// Graphics and prints, from the lowest.
    pub decals: Vec<Decal>,
}

/// A picture lying on the cloth.
#[derive(Clone, Debug)]
pub struct Decal {
    pub material: Material,
    /// Which side it is on.
    pub back: bool,
    /// What is shown of the picture (left, top, right, bottom); beyond it, again across or down.
    pub frame: [f32; 4],
    pub tile: [bool; 2],
    /// Outside 0 to 1 but in the frame: 0 nothing, 1 the edge drawn out, 2 the picture again, 3 a colour.
    pub fill: u32,
    pub fill_color: [f32; 3],
    /// Millimetres off the cloth.
    pub lift: f32,
}

/// How a surface takes the light: `cc_core::material::Material` and the look of a fabric, ready to draw.
/// The fitting room's shader has the same numbers under the same names.
#[derive(Clone, Debug)]
pub struct Material {
    pub warp: [f32; 3],
    pub weft: [f32; 3],
    /// The weave by its place in `cc_core::doc::Weave::ALL`; the fabrics without threads are 0.
    pub weave: u32,
    pub threads_per_mm: f32,
    pub depth: f32,
    pub fuzz: f32,
    pub roughness: f32,
    /// By its place in `cc_core::material::Kind`.
    pub kind: u32,
    pub metalness: f32,
    pub reflection: f32,
    pub specular: [f32; 3],
    pub opacity: f32,
    pub emission: [f32; 3],
    pub colors: [[f32; 3]; 5],
    pub amounts: [f32; 4],
    /// From a place on the pattern to one on the pictures, and to one on the fabric.
    pub onto: Affine,
    pub fabric: Affine,
    /// Where the roughness and the relief lie, when that is not where the colour does: those of the cloth
    /// under a print.
    pub laid: Option<Affine>,
    /// Colour, roughness with metalness, and relief, each with its key for who keeps its own.
    pub sheets: [Option<Sheet>; 3],
}

#[derive(Clone, Debug)]
pub struct Sheet {
    pub key: String,
    /// Nothing when only the keys were asked for.
    pub texture: Option<Arc<Texture>>,
}

pub const STILL: Affine = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

impl Material {
    pub fn flat(color: [f32; 3]) -> Material {
        let usual = cc_core::material::Material::default();
        Material {
            warp: color,
            weft: color,
            weave: 0,
            threads_per_mm: 0.0,
            depth: 0.0,
            fuzz: 0.0,
            roughness: 1.0,
            kind: 0,
            metalness: 0.0,
            reflection: usual.reflection,
            specular: usual.specular,
            opacity: 1.0,
            emission: [0.0; 3],
            colors: usual.colors,
            amounts: usual.amounts,
            onto: STILL,
            fabric: STILL,
            laid: None,
            sheets: [None, None, None],
        }
    }

    /// Whether anything behind it may be seen.
    fn is_clear(&self) -> bool {
        let holes = self.sheets[0].as_ref().and_then(|s| s.texture.as_ref());
        self.opacity < 1.0 || self.kind == GLASS || holes.is_some_and(|t| t.levels[0].has_alpha())
    pub(crate) fn flat(color: [f32; 3]) -> Material {
        let (warp, weft) = (color, color);
        Material { warp, weft, weave: 0, threads_per_mm: 0.0, depth: 0.0, fuzz: 0.0, roughness: 1.0 }
    }
}

/// Lines over the room: pairs of points, each pair one line. A pair of equal points is a dot.
pub struct Lines<'a> {
    pub points: &'a [Vec3],
    pub color: [f32; 3],
    /// Pixels.
    pub width: f32,
    /// Seen through everything.
    pub over: bool,
}

/// Three lights and the light of the room itself. Directions are the camera's: to the right, up,
/// and away from the viewer; the fourth number is the strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lights {
    pub ambient: f32,
    pub key: [f32; 4],
    pub fill: [f32; 4],
    pub rim: [f32; 4],
}

impl Lights {
    pub const KEYS: &'static [&'static str] = &["studio", "soft", "side", "back", "even"];

    /// The ready-made lightings, by their place in `KEYS`.
    pub fn preset(index: usize) -> Lights {
        let l = |ambient, key, fill, rim| Lights { ambient, key, fill, rim };
        match index {
            1 => l(0.55, [-0.3, 0.8, -0.6, 0.35], [0.7, 0.2, -0.6, 0.20], [0.0, 0.5, 0.85, 0.12]),
            2 => l(0.14, [-1.0, 0.3, -0.2, 0.90], [0.9, 0.1, -0.4, 0.10], [0.0, 0.5, 0.85, 0.30]),
            3 => l(0.26, [0.3, 0.9, 0.35, 0.60], [0.6, 0.1, -0.8, 0.18], [0.0, 0.4, 0.9, 1.40]),
            4 => l(0.92, [0.0, 0.0, -1.0, 0.08], [0.0, 0.0, -1.0, 0.0], [0.0, 0.0, 1.0, 0.0]),
            _ => l(0.30, [-0.55, 0.65, -0.75, 0.62], [0.8, 0.15, -0.55, 0.22], [0.0, 0.5, 0.85, 0.25]),
        }
    }

    /// Every light stronger or weaker by the same factor.
    pub fn times(mut self, f: f32) -> Lights {
        self.ambient *= f;
        for light in [&mut self.key, &mut self.fill, &mut self.rim] {
            light[3] *= f;
        }
        self
    }
}

/// A camera that orbits a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: Vec3,
    /// Degrees round the vertical axis: 0 looks at the front, 90 at the avatar's left side.
    pub yaw: f32,
    /// Degrees above the horizon.
    pub pitch: f32,
    /// Millimetres from the target.
    pub distance: f32,
    /// Vertical field of view in degrees.
    pub fov: f32,
    /// Without perspective: things keep their size however far they are.
    pub parallel: bool,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera {
            target: v3(0.0, 950.0, 0.0),
            yaw: 28.0,
            pitch: 8.0,
            distance: 4200.0,
            fov: 28.0,
            parallel: false,
        }
    }
}

impl Camera {
    /// A camera that frames a box from the given direction with a little margin.
    pub fn framing(lo: Vec3, hi: Vec3, yaw: f32, pitch: f32, aspect: f32) -> Camera {
        Camera { yaw, pitch, ..Camera::default() }.framed(lo, hi, aspect)
    }

    /// The same direction and lens, looking at the whole of a box.
    pub fn framed(self, lo: Vec3, hi: Vec3, aspect: f32) -> Camera {
        let radius = ((hi - lo).length() * 0.5).max(20.0);
        let half = (self.fov * 0.5).to_radians();
        // Fit the bounding sphere in the narrower of the two directions.
        let fit = half.tan().min(half.tan() * aspect).atan();
        Camera { target: (lo + hi) * 0.5, distance: radius / fit.sin() * 1.04, ..self }
    }

    /// Where the camera is, and its right, up and forward.
    pub fn frame(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        let eye = self.target + v3(sy * cp, sp, cy * cp) * self.distance;
        // Worked out from the angles, so that looking straight down is no special case.
        let forward = -v3(sy * cp, sp, cy * cp);
        let right = v3(cy, 0.0, -sy);
        (eye, right, right.cross(forward), forward)
    }

    /// Where a point of the room falls on a picture of this size, in pixels, and how far it is.
    pub fn project(&self, p: Vec3, width: f32, height: f32) -> (f32, f32, f32) {
        let (eye, right, up, forward) = self.frame();
        let focal = height * 0.5 / (self.fov.to_radians() * 0.5).tan();
        let d = p - eye;
        let z = d.dot(forward);
        let by = focal / if self.parallel { self.distance } else { z };
        (width * 0.5 + d.dot(right) * by, height * 0.5 - d.dot(up) * by, z)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOptions {
    pub width: u32,
    pub height: u32,
    /// sRGB background, top and bottom of a vertical gradient; without one the picture is
    /// see-through where nothing is drawn.
    pub background: Option<([f32; 3], [f32; 3])>,
    pub lights: Lights,
    /// A point of a plane and the side of it that is not drawn.
    pub section: Option<(Vec3, Vec3)>,
}

/// The background of pictures when nobody chose another.
pub const STUDIO: ([f32; 3], [f32; 3]) = ([0.93, 0.93, 0.93], [0.80, 0.80, 0.80]);

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            width: 900,
            height: 1200,
            background: Some(STUDIO),
            lights: Lights::preset(0),
            section: None,
        }
    }
}

pub(crate) fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Which thread is on top at a crossing of the weave: 1 the warp, 0 the weft.
pub(crate) fn warp_up(x: f32, y: f32, weave: u32) -> bool {
    let m = |v: f32, by: f32| v.rem_euclid(by);
    match weave {
        1 | 5 => m(x + y, 2.0) < 0.5,
        2 => m(x + y, 4.0) < 1.5,
        3 => m(x + y, 4.0) < 2.5,
        4 => m(x + y * 3.0, 8.0) >= 0.5,
        _ => true,
    }
}

/// The share of the surface the warp covers, for cloth too far away to see its threads.
pub(crate) fn warp_share(weave: u32) -> f32 {
    match weave {
        3 | 6 => 0.75,
        4 => 0.875,
        _ => 0.5,
    }
}

/// The number the shader gives a weave: those without threads are smooth.
pub fn weave_number(weave: cc_core::doc::Weave) -> u32 {
    match weave {
        cc_core::doc::Weave::Felt => 0,
        w => w as u32,
    }
}

/// Drawn at this many times the size and averaged down: edges come out smooth.
const SS: usize = 2;
/// Rows of the final picture worked on at a time, so that a large picture needs little memory.
const BAND: usize = 128;
/// How far in front of the surfaces lines are drawn, as a share of their distance.
const LIFT: f32 = 0.0015;

/// Kinds of material, by their place in `cc_core::material::Kind`.
const SATIN: u32 = 2;
const VELVET: u32 = 3;
const LEATHER: u32 = 4;
pub const METAL: u32 = 5;
pub const GLASS: u32 = 7;
const IRIDESCENT: u32 = 9;
const GLITTER: u32 = 10;
const TOON: u32 = 11;
/// How much of the room each kind mirrors.
const MIRROR: [f32; 12] = [0.0, 0.5, 0.3, 0.0, 0.4, 1.0, 0.9, 1.0, 0.0, 0.9, 0.35, 0.0];

struct Shader<'a> {
    lights: &'a Lights,
    key: Vec3,
    fill: Vec3,
    rim: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
}

/// A place on a surface.
struct Spot {
    flat: Vec2,
    /// How many millimetres of it a pixel covers.
    pixel: f32,
    normal: Vec3,
    /// How the room changes along the pattern's x and y.
    along: [Vec3; 2],
    tone: f32,
}

fn smooth(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

impl Shader<'_> {
    /// The colours of a sheet at a place on its picture.
    fn read(m: &Material, sheet: usize, at: Vec2, pixel: f32) -> Option<[f32; 4]> {
        let t = m.sheets[sheet].as_ref()?.texture.as_ref()?;
        let whole = &t.levels[0];
        let wide = (m.onto[0] * whole.width as f32).hypot(m.onto[3] * whole.height as f32);
        let high = (m.onto[1] * whole.width as f32).hypot(m.onto[4] * whole.height as f32);
        Some(t.sample(at.x, at.y, (pixel * wide.max(high)).max(1.0).log2()))
    }

    /// The room as a surface mirrors it: lighter above, and a window where the key and the fill are.
    fn room(&self, r: Vec3, rough: f32) -> f32 {
        let sky = 0.16 + 0.55 * smooth(-0.5, 0.9, r.dot(self.up));
        let window = |d: Vec3, strength: f32| strength * smooth(0.86 - 0.6 * rough, 0.96, r.dot(d));
        let sharp =
            sky + window(self.key, 2.4 * self.lights.key[3]) + window(self.fill, 2.0 * self.lights.fill[3]);
        sharp + (0.45 - sharp) * rough * 0.6
    }

    /// Linear colour and opacity of a place on a surface. `on` is where it is on the material's pictures.
    fn shade(&self, m: &Material, on: Vec2, s: &Spot) -> [f32; 4] {
        let warp = m.warp.map(to_linear);
        let (mut cloth, mut relief, mut alpha) = (warp, 1.0, m.opacity);
        let mut painted = false;
        if let Some(c) = Self::read(m, 0, on, s.pixel) {
            cloth = [0, 1, 2].map(|k| warp[k] * to_linear(c[k]));
            alpha *= c[3];
            painted = true;
        }
        let on_fabric = apply(&m.fabric, s.flat);
        let (under, lay) = match &m.laid {
            Some(a) => (apply(a, s.flat), a),
            None => (on, &m.onto),
        };
        if m.weave > 0 {
            let weft = if painted { cloth } else { m.weft.map(to_linear) };
            let (tx, ty) = (on_fabric.x * m.threads_per_mm, on_fabric.y * m.threads_per_mm);
            let up = warp_up(tx.floor(), ty.floor(), m.weave);
            // Each thread is a cylinder: bright along its middle, dark where it dives under the next.
            let across = if up { tx - tx.floor() - 0.5 } else { ty - ty.floor() - 0.5 };
            let round = 1.0 - 4.0 * across * across;
            let share = warp_share(m.weave);
            // Fades out as a thread gets narrower than two pixels, so the weave never shimmers.
            let seen = (1.6 - 2.4 * s.pixel * m.threads_per_mm).clamp(0.0, 1.0);
            for k in 0..3 {
                let far = weft[k] + (cloth[k] - weft[k]) * share;
                let near = if up { cloth[k] } else { weft[k] };
                cloth[k] = far + (near - far) * seen;
            }
            relief = 1.0 + (0.55 + 0.6 * round - 1.0) * seen * m.depth;
        }
        if m.kind == LEATHER && m.sheets[2].is_none() {
            relief *= grain(on_fabric * 1.1, s.pixel * 1.1);
        }
        let (mut rough, mut metal) = (m.roughness, m.metalness);
        if m.kind == METAL {
            metal = 1.0;
        }
        if let Some(c) = Self::read(m, 1, under, s.pixel) {
            (rough, metal) = (rough * c[1], metal * c[2]);
        }
        // Shade the side that is looked at, whichever way the normals were wound.
        let mut n = s.normal;
        if n.dot(self.forward) > 0.0 {
            n = -n;
        }
        // Along the picture and up it, on the surface.
        if let Some(c) = Self::read(m, 2, under, s.pixel) {
            let way = |x: f32, y: f32| (s.along[0] * x + s.along[1] * y).normalized();
            let side = (lay[0] * lay[4] - lay[1] * lay[3]).signum();
            let t = way(lay[4] * side, -lay[3] * side);
            let b = way(lay[1] * side, -lay[0] * side);
            let c = [0, 1, 2].map(|k| c[k] * 2.0 - 1.0);
            n = (t * c[0] + b * c[1] + n * c[2].max(0.05)).normalized();
        }
        let l = self.lights;
        let lit = l.ambient + l.key[3] * n.dot(self.key).max(0.0) + l.fill[3] * n.dot(self.fill).max(0.0);
        let grazing = (1.0 + n.dot(self.forward)).clamp(0.0, 1.0);
        let edge = grazing.powi(3) * l.rim[3] * n.dot(self.rim).max(0.0);
        let shine = 1.0 - rough;
        let half = (self.key - self.forward).normalized();
        let mut glint = if shine > 0.0 {
            n.dot(half).max(0.0).powf(6.0 + 84.0 * shine * shine) * shine * shine * 0.55
        } else {
            0.0
        };
        let haze = grazing.powf(2.5) * m.fuzz * 0.35;
        let specular = m.specular.map(to_linear);
        let gain = m.reflection * 2.0;
        match m.kind {
            SATIN => {
                // Threads that all lie one way throw the light in a band across them.
                let warp_way = s.along[0] * -m.fabric[1] + s.along[1] * m.fabric[0];
                let t = (warp_way - n * warp_way.dot(n)).normalized();
                let across = (1.0 - t.dot(half).powi(2)).max(0.0).sqrt();
                glint = glint * 0.4
                    + across.powf(12.0 + 70.0 * shine * shine)
                        * n.dot(self.key).max(0.0).sqrt()
                        * (0.10 + 0.5 * shine);
            }
            VELVET => {
                // The pile swallows the light that comes straight in and glows at the sides.
                let body = 0.42 + 0.9 * grazing.powf(1.5);
                cloth = cloth.map(|c| c * body);
            }
            IRIDESCENT => {
                let t = (1.0 - grazing).clamp(0.0, 0.9999) * 4.0;
                let k = t as usize;
                let own = mix3(m.colors[k].map(to_linear), m.colors[k + 1].map(to_linear), t.fract());
                cloth = mix3(cloth, own, m.amounts[1]);
            }
            TOON => {
                let soft = (1.0 - m.amounts[0]) * 0.5 + 0.005;
                let edge = 0.5 + 0.5 * m.amounts[1];
                let day = smooth(edge - soft, edge + soft, n.dot(self.key) * 0.5 + 0.5);
                let shade = m.colors[0].map(to_linear);
                let rim = (grazing + m.amounts[3]).clamp(0.0, 1.0).powf(m.amounts[2]);
                let c = [0, 1, 2].map(|k| {
                    cloth[k] * (shade[k] + (1.0 - shade[k]) * day) * 0.95
                        + m.colors[1].map(to_linear)[k] * rim
                        + to_linear(m.emission[k])
                });
                return [c[0].min(1.0), c[1].min(1.0), c[2].min(1.0), alpha];
            }
            _ => {}
        }
        let mirror = MIRROR[m.kind as usize].max(metal).max((gain - 1.0).max(0.0) * 0.6);
        let mut out = [0, 1, 2].map(|k| {
            let body = cloth[k] * (lit * relief * s.tone + haze) * (1.0 - 0.85 * metal);
            body + edge + glint * s.tone * gain * specular[k]
        });
        if mirror > 0.0 {
            let r = self.forward - n * (2.0 * n.dot(self.forward));
            let room = self.room(r, rough) * (0.6 + 0.4 * relief);
            let rising = grazing.powi(5) * (1.0 - 0.7 * rough);
            for k in 0..3 {
                let straight = 0.05 * gain + (cloth[k] * (0.6 + 0.4 * gain) - 0.05 * gain) * metal;
                let much = (straight + (1.0 - straight) * rising) * specular[k];
                out[k] += room * much * mirror * s.tone;
            }
        }
        if m.kind == GLITTER {
            let grid = on_fabric * (0.35 + m.amounts[0] * 0.02);
            let (x, y) = (grid.x.floor() as i32, grid.y.floor() as i32);
            let lean = [chance(x, y) - 0.5, chance(x + 91, y - 17) - 0.5];
            let there = (grid.x.fract().abs() - 0.5).hypot(grid.y.fract().abs() - 0.5) < 0.36;
            let flake = (n + self.right * lean[0] + self.up * lean[1]).normalized();
            let flash = smooth(0.955, 0.985, flake.dot(half)) * 1.6 + 0.12;
            let seen = (1.5 - s.pixel * (0.35 + m.amounts[0] * 0.02)).clamp(0.15, 1.0);
            if there {
                for (k, to) in out.iter_mut().enumerate().take(3) {
                    let own = 1.0 + (chance(x + 7 * k as i32, y + 311) - 0.5) * 2.0 * m.amounts[1];
                    *to += to_linear(m.colors[0][k]) * own * flash * seen;
                }
            }
        }
        if m.kind == GLASS {
            alpha *= (m.amounts[0] + 0.08 + grazing.powi(3) + glint).min(1.0);
        } else if alpha < 1.0 && m.opacity < 1.0 {
            // Seen at a slant there is more of it to look through.
            alpha = 1.0 - (1.0 - alpha).powf(1.0 / (1.0 - grazing).max(0.2));
        }
        for (v, e) in out.iter_mut().zip(m.emission) {
            *v = (*v + to_linear(e)).min(1.0);
        }
        [out[0], out[1], out[2], alpha]
    }

    /// The colour with the graphics and the prints that lie there.
    fn dressed(&self, w: &Worn, side: usize, s: &Spot) -> [f32; 4] {
        let m = &w.sides[side];
        let mut c = self.shade(m, apply(&m.onto, s.flat), s);
        for d in w.decals.iter().filter(|d| side < 2 && d.back == (side == 1)) {
            // Off the cloth, it is seen from the side moved on it.
            let toward = v2(s.along[0].dot(self.forward), s.along[1].dot(self.forward));
            let off = toward * (d.lift / s.normal.dot(self.forward).abs().max(0.2));
            if let Some((at, fill)) = d.place(apply(&d.material.onto, s.flat - off)) {
                let mut over = if fill {
                    let plain = Material {
                        warp: d.fill_color,
                        sheets: [None, d.material.sheets[1].clone(), d.material.sheets[2].clone()],
                        ..d.material.clone()
                    };
                    self.shade(&plain, at, s)
                } else {
                    self.shade(&d.material, at, s)
                };
                // A printed picture is seen on cloth that may itself be clear.
                let seen = over[3] + c[3] * (1.0 - over[3]);
                if seen > 1e-4 {
                    for k in 0..3 {
                        let mixed = to_srgb(over[k]) * over[3] + to_srgb(c[k]) * c[3] * (1.0 - over[3]);
                        over[k] = to_linear(mixed / seen);
                    }
                }
                c = [over[0], over[1], over[2], seen];
            }
        }
        c
    }
}

/// The light and dark of the pores of leather, fading when they are too small to see.
fn grain(p: Vec2, pixel: f32) -> f32 {
    let (ix, iy) = (p.x.floor() as i32, p.y.floor() as i32);
    let (mut first, mut second) = (9.0f32, 9.0f32);
    for (dx, dy) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
        let (cx, cy) = (ix + dx, iy + dy);
        let d = (cx as f32 + chance(cx, cy) - p.x).hypot(cy as f32 + chance(cx + 71, cy - 37) - p.y);
        if d < first {
            (first, second) = (d, first);
        } else {
            second = second.min(d);
        }
    }
    let seen = (1.4 - 1.6 * pixel).clamp(0.0, 1.0);
    1.0 - 0.45 * seen * (1.0 - smooth(0.0, 0.28, second - first))
}

impl Decal {
    /// Where on the picture a place is, and whether it is in the part that is filled with a colour.
    /// Nothing outside what is shown.
    pub fn place(&self, mut p: Vec2) -> Option<(Vec2, bool)> {
        let [l, t, r, b] = self.frame;
        let again =
            |v: f32, lo: f32, hi: f32, on: bool| if on { lo + (v - lo).rem_euclid(hi - lo) } else { v };
        p = v2(again(p.x, l, r, self.tile[0]), again(p.y, t, b, self.tile[1]));
        if p.x < l || p.x > r || p.y < t || p.y > b {
            return None;
        }
        let inside = (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y);
        match self.fill {
            _ if inside => Some((p, false)),
            1 => Some((v2(p.x.clamp(0.001, 0.999), p.y.clamp(0.001, 0.999)), false)),
            2 => Some((p, false)),
            3 => Some((p, true)),
            _ => None,
        }
    }
}

/// When a surface is drawn: what hides what is behind it first, then what is see-through, the far side
/// before the near one.
#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Whole,
    Behind,
    Before,
}

fn passes(surfaces: &[Surface<'_>]) -> Vec<(usize, Pass)> {
    let clear = |s: &Surface<'_>| match &s.paint {
        Paint::Fabrics(runs, _) => runs.iter().any(|r| r.sides.iter().any(Material::is_clear)),
        _ => false,
    };
    let all = || surfaces.iter().enumerate();
    let mut out: Vec<(usize, Pass)> =
        all().filter(|(_, s)| s.alpha == 1.0).map(|(i, _)| (i, Pass::Whole)).collect();
    for (i, s) in all() {
        if clear(s) {
            out.extend([(i, Pass::Behind), (i, Pass::Before)]);
        } else if s.alpha < 1.0 {
            out.push((i, Pass::Whole));
        }
    }
    out
}

/// How the room changes along the flat pattern's x and y on a triangle.
fn directions(p: [Vec3; 3], flat: [Vec2; 3]) -> [Vec3; 2] {
    let (e, f) = (p[1] - p[0], p[2] - p[0]);
    let (a, b) = (flat[1] - flat[0], flat[2] - flat[0]);
    let det = a.x * b.y - a.y * b.x;
    if det.abs() < 1e-9 {
        return [Vec3::ZERO; 2];
    }
    [(e * b.y - f * a.y) * (1.0 / det), (f * a.x - e * b.x) * (1.0 / det)]
}

/// Renders the surfaces to an RGBA image, `width * height * 4` bytes, rows from the top. Opaque
/// surfaces come first; see-through ones are drawn over them in the order given.
pub fn render(
    surfaces: &[Surface<'_>],
    lines: &[Lines<'_>],
    camera: &Camera,
    options: &RenderOptions,
) -> Vec<u8> {
    let (ow, oh) = (options.width.clamp(16, 8192) as usize, options.height.clamp(16, 8192) as usize);
    let (w, h) = (ow * SS, oh * SS);
    let (eye, right, up, forward) = camera.frame();
    let focal = (h as f32 * 0.5) / (camera.fov.to_radians() * 0.5).tan();
    let near = if camera.parallel { -camera.distance * 4.0 } else { camera.distance * 0.02 };
    let to_room = |l: &[f32; 4]| (right * l[0] + up * l[1] + forward * l[2]).normalized();
    let shader = Shader {
        lights: &options.lights,
        key: to_room(&options.lights.key),
        fill: to_room(&options.lights.fill),
        rim: to_room(&options.lights.rim),
        right,
        up,
        forward,
    };
    let project = |p: Vec3| -> (f32, f32, f32) {
        let d = p - eye;
        let z = d.dot(forward);
        let by = focal / if camera.parallel { camera.distance } else { z };
        (w as f32 * 0.5 + d.dot(right) * by, h as f32 * 0.5 - d.dot(up) * by, z)
    };
    let projected: Vec<Vec<(f32, f32, f32)>> =
        surfaces.iter().map(|s| s.positions.iter().map(|&p| project(p)).collect()).collect();
    let order = passes(surfaces);

    let mut out = Vec::with_capacity(ow * oh * 4);
    let rows = BAND * SS;
    let mut depth = vec![0.0f32; w * rows];
    let mut color = vec![[0.0f32; 4]; w * rows];
    for top in (0..h).step_by(rows) {
        let rows = rows.min(h - top);
        depth.fill(f32::INFINITY);
        for y in 0..rows {
            let t = (top + y) as f32 / (h - 1) as f32;
            let c = match options.background {
                Some((a, b)) => {
                    let c = [0, 1, 2].map(|k| to_linear(a[k] + (b[k] - a[k]) * t));
                    [c[0], c[1], c[2], 1.0]
                }
                None => [0.0; 4],
            };
            color[y * w..(y + 1) * w].fill(c);
        }
        for &(si, pass) in &order {
            let s = &surfaces[si];
            let mut run = 0usize;
            for (ti, t) in s.triangles.iter().enumerate() {
                let i = t.map(|i| i as usize);
                let v = i.map(|i| projected[si][i]);
                let (y_lo, y_hi) = (v[0].1.min(v[1].1).min(v[2].1), v[0].1.max(v[1].1).max(v[2].1));
                let in_band = y_hi >= top as f32 && y_lo <= (top + rows) as f32;
                if !in_band || v.iter().any(|q| q.2 < near || q.2.is_nan() || q.2.is_infinite()) {
                    continue;
                }
                let area = (v[1].0 - v[0].0) * (v[2].1 - v[0].1) - (v[1].1 - v[0].1) * (v[2].0 - v[0].0);
                if area.abs() < 1e-6 || area.is_nan() {
                    continue;
                }
                let p = i.map(|i| s.positions[i]);
                let face = (p[1] - p[0]).cross(p[2] - p[0]).normalized();
                // Rows run down the picture, so an outside that faces the viewer turns clockwise.
                let facing = area < 0.0;
                if (facing && s.faces == Faces::Inside) || (!facing && s.faces == Faces::Outside) {
                    continue;
                }
                if (pass == Pass::Behind && facing) || (pass == Pass::Before && !facing) {
                    continue;
                }
                let mut plain = Material::flat([0.0; 3]);
                let mut worn: Option<(&Worn, usize)> = None;
                let mut along = [Vec3::ZERO; 2];
                match &s.paint {
                    Paint::Flat(c) => plain = Material::flat(*c),
                    Paint::Points(_) => {}
                    Paint::Fabrics(runs, at) => {
                        while run + 1 < runs.len() && runs[run + 1].first_triangle as usize <= ti {
                            run += 1;
                        }
                        let Some(r) = runs.get(run) else { continue };
                        let k = ti as u32 - r.first_triangle.min(ti as u32);
                        let sheet = (k >= r.parts[0]) as usize + (k >= r.parts[1]) as usize;
                        worn = Some((r, if r.parts[0] == u32::MAX && !facing { 1 } else { sheet }));
                        along = directions(p, i.map(|i| at[i]));
                    }
                }
                let n = if s.normals.is_empty() { [face; 3] } else { i.map(|i| s.normals[i]) };
                let tone = if facing { 1.0 } else { s.back };
                let x0 = v[0].0.min(v[1].0).min(v[2].0).floor().max(0.0) as usize;
                let x1 = v[0].0.max(v[1].0).max(v[2].0).ceil().min((w - 1) as f32);
                let y0 = y_lo.floor().max(top as f32) as usize;
                let y1 = y_hi.ceil().min((top + rows - 1) as f32);
                if x1 < 0.0 || y1 < 0.0 {
                    continue;
                }
                let inv = 1.0 / area;
                let weigh = if camera.parallel { [1.0; 3] } else { v.map(|q| 1.0 / q.2) };
                for py in y0..=y1 as usize {
                    for px in x0..=x1 as usize {
                        let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                        let b0 = ((v[1].0 - fx) * (v[2].1 - fy) - (v[1].1 - fy) * (v[2].0 - fx)) * inv;
                        let b1 = ((v[2].0 - fx) * (v[0].1 - fy) - (v[2].1 - fy) * (v[0].0 - fx)) * inv;
                        let b2 = 1.0 - b0 - b1;
                        if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                            continue;
                        }
                        // Perspective-correct weights.
                        let c = [b0 * weigh[0], b1 * weigh[1], b2 * weigh[2]];
                        let sum = 1.0 / (c[0] + c[1] + c[2]);
                        let c = c.map(|c| c * sum);
                        let z = v[0].2 * c[0] + v[1].2 * c[1] + v[2].2 * c[2] + s.behind;
                        let at = (py - top) * w + px;
                        if z >= depth[at] {
                            continue;
                        }
                        if let Some((through, away)) = options.section {
                            if (p[0] * c[0] + p[1] * c[1] + p[2] * c[2] - through).dot(away) > 0.0 {
                                continue;
                            }
                        }
                        let normal = (n[0] * c[0] + n[1] * c[1] + n[2] * c[2]).normalized();
                        let pixel = if camera.parallel { camera.distance } else { z } / focal * SS as f32;
                        let mut spot = Spot { flat: Vec2::ZERO, pixel, normal, along, tone };
                        let lit = match (&s.paint, worn) {
                            (Paint::Fabrics(_, at), Some((w, side))) => {
                                spot.flat = at[i[0]] * c[0] + at[i[1]] * c[1] + at[i[2]] * c[2];
                                shader.dressed(w, side, &spot)
                            }
                            (Paint::Points(colors), _) => {
                                let q = i.map(|i| colors[i]);
                                plain.warp =
                                    [0, 1, 2].map(|k| q[0][k] * c[0] + q[1][k] * c[1] + q[2][k] * c[2]);
                                shader.shade(&plain, Vec2::ZERO, &spot)
                            }
                            _ => shader.shade(&plain, Vec2::ZERO, &spot),
                        };
                        // What is not quite see-through is drawn with what hides what is behind it.
                        let whole = lit[3] > 0.995;
                        if lit[3] < 0.004 || (pass == Pass::Whole && !whole && s.alpha == 1.0) {
                            continue;
                        }
                        if matches!(pass, Pass::Behind | Pass::Before) && whole && s.alpha == 1.0 {
                            continue;
                        }
                        let mut alpha = s.alpha * if whole { 1.0 } else { lit[3] };
                        let mut lit = [lit[0], lit[1], lit[2]];
                        if s.mesh && b0.min(b1).min(b2) * area.abs().sqrt() < 0.9 {
                            lit = lit.map(|x| x * 0.25);
                            alpha = 1.0;
                        }
                        if alpha < 1.0 {
                            // Mixed as screens mix colours, not as light does.
                            let under = color[at];
                            let seen = alpha + under[3] * (1.0 - alpha);
                            for k in 0..3 {
                                let below = to_srgb(under[k] / under[3].max(1e-6)) * under[3] * (1.0 - alpha);
                                let mixed = (to_srgb(lit[k]) * alpha + below) / seen;
                                color[at][k] = to_linear(mixed) * seen;
                            }
                            color[at][3] = seen;
                        } else {
                            depth[at] = z;
                            color[at] = [lit[0], lit[1], lit[2], 1.0];
                        }
                    }
                }
            }
        }
        for l in lines {
            let c = l.color.map(to_linear);
            let radius = (l.width * SS as f32 * 0.5).max(0.5);
            for pair in l.points.chunks_exact(2) {
                if let Some((through, away)) = options.section.filter(|_| !l.over) {
                    if (pair[0].lerp(pair[1], 0.5) - through).dot(away) > 0.0 {
                        continue;
                    }
                }
                let (a, b) = (project(pair[0]), project(pair[1]));
                if !(a.2 > near && b.2 > near) {
                    continue;
                }
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len2 = (dx * dx + dy * dy).max(1e-9);
                let y0 = (a.1.min(b.1) - radius).floor().max(top as f32) as usize;
                let y1 = (a.1.max(b.1) + radius).ceil().min((top + rows - 1) as f32);
                let x0 = (a.0.min(b.0) - radius).floor().max(0.0) as usize;
                let x1 = (a.0.max(b.0) + radius).ceil().min((w - 1) as f32);
                if x1 < 0.0 || y1 < 0.0 {
                    continue;
                }
                for py in y0..=y1 as usize {
                    for px in x0..=x1 as usize {
                        let (fx, fy) = (px as f32 + 0.5 - a.0, py as f32 + 0.5 - a.1);
                        let t = ((fx * dx + fy * dy) / len2).clamp(0.0, 1.0);
                        if (fx - dx * t).hypot(fy - dy * t) > radius {
                            continue;
                        }
                        let at = (py - top) * w + px;
                        let z = (a.2 + (b.2 - a.2) * t) * (1.0 - LIFT);
                        if l.over || z < depth[at] {
                            color[at] = [c[0], c[1], c[2], 1.0];
                        }
                    }
                }
            }
        }
        for y in 0..rows / SS {
            for x in 0..ow {
                let mut acc = [0.0f32; 4];
                for sy in 0..SS {
                    for sx in 0..SS {
                        let c = color[(y * SS + sy) * w + x * SS + sx];
                        for k in 0..4 {
                            acc[k] += c[k];
                        }
                    }
                }
                let alpha = acc[3] / (SS * SS) as f32;
                for a in &acc[..3] {
                    out.push((to_srgb(a / acc[3].max(1e-6)) * 255.0 + 0.5) as u8);
                }
                out.push((alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        }
    }
    out
}

/// The same picture without its transparency channel.
pub fn opaque(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect()
}

// ---- writing on a picture -----------------------------------------------------------------------

/// Letters five dots wide and seven high, a byte a row, for the numbers of scales and measures.
const LETTERS: &[(char, [u8; 7])] = &[
    ('0', [14, 17, 19, 21, 25, 17, 14]),
    ('1', [4, 12, 4, 4, 4, 4, 14]),
    ('2', [14, 17, 1, 2, 4, 8, 31]),
    ('3', [31, 2, 4, 2, 1, 17, 14]),
    ('4', [2, 6, 10, 18, 31, 2, 2]),
    ('5', [31, 16, 30, 1, 1, 17, 14]),
    ('6', [6, 8, 16, 30, 17, 17, 14]),
    ('7', [31, 1, 2, 4, 8, 8, 8]),
    ('8', [14, 17, 17, 14, 17, 17, 14]),
    ('9', [14, 17, 17, 15, 1, 2, 12]),
    ('.', [0, 0, 0, 0, 0, 12, 12]),
    (',', [0, 0, 0, 0, 12, 4, 8]),
    ('-', [0, 0, 0, 31, 0, 0, 0]),
    ('+', [0, 4, 4, 31, 4, 4, 0]),
    ('%', [24, 25, 2, 4, 8, 19, 3]),
    ('/', [0, 1, 2, 4, 8, 16, 0]),
    ('>', [8, 4, 2, 1, 2, 4, 8]),
    ('"', [10, 10, 10, 0, 0, 0, 0]),
    ('k', [16, 16, 18, 20, 24, 20, 18]),
    ('P', [30, 17, 17, 30, 16, 16, 16]),
    ('a', [0, 0, 14, 1, 15, 17, 15]),
    ('m', [0, 0, 26, 21, 21, 21, 21]),
    ('c', [0, 0, 14, 16, 16, 17, 14]),
    ('i', [4, 0, 12, 4, 4, 4, 14]),
    ('n', [0, 0, 22, 25, 17, 17, 17]),
    ('N', [17, 17, 25, 21, 19, 17, 17]),
];

/// Writes a line of text on an RGBA picture, its top left corner at `(x, y)`, each dot `size`
/// pixels. Letters it does not have are left blank.
pub fn write(pixels: &mut [u8], width: usize, (x, y): (i32, i32), size: i32, color: [u8; 3], text: &str) {
    for (n, c) in text.chars().enumerate() {
        let Some((_, rows)) = LETTERS.iter().find(|l| l.0 == c) else { continue };
        for (r, bits) in rows.iter().enumerate() {
            for dot in 0..5 {
                if bits >> (4 - dot) & 1 == 1 {
                    let at = (x + (n as i32 * 6 + dot) * size, y + r as i32 * size);
                    rectangle(pixels, width, at, (size, size), color);
                }
            }
        }
    }
}

/// How wide and high `write` makes a text.
pub fn text_size(text: &str, size: i32) -> (i32, i32) {
    ((text.chars().count() as i32 * 6 - 1).max(0) * size, 7 * size)
}

pub fn rectangle(pixels: &mut [u8], width: usize, (x, y): (i32, i32), (w, h): (i32, i32), color: [u8; 3]) {
    let rows = (pixels.len() / 4 / width.max(1)) as i32;
    for py in y.max(0)..(y + h).min(rows) {
        for px in x.max(0)..(x + w).min(width as i32) {
            let at = (py as usize * width + px as usize) * 4;
            pixels[at..at + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIANGLE: [Vec3; 3] = [v3(-500.0, -500.0, 0.0), v3(500.0, -500.0, 0.0), v3(0.0, 600.0, 0.0)];

    fn camera() -> Camera {
        Camera { target: Vec3::ZERO, yaw: 0.0, pitch: 0.0, distance: 3000.0, fov: 30.0, parallel: false }
    }

    fn small() -> RenderOptions {
        RenderOptions { width: 64, height: 64, ..RenderOptions::default() }
    }

    fn at(image: &[u8], x: usize, y: usize) -> [u8; 4] {
        image[(y * 64 + x) * 4..][..4].try_into().unwrap()
    }

    fn red() -> Surface<'static> {
        Surface::plain(&TRIANGLE, &[], &[[0, 1, 2]], [1.0, 0.0, 0.0])
    }

    #[test]
    fn a_triangle_covers_the_middle_and_not_the_corners() {
        let img = render(&[red()], &[], &camera(), &small());
        assert_eq!(img.len(), 64 * 64 * 4);
        let centre = at(&img, 32, 36);
        assert!(centre[0] > 100 && centre[1] < 60 && centre[2] < 60, "centre is {centre:?}");
        let corner = at(&img, 1, 1);
        assert!(corner[0] == corner[1] && corner[1] == corner[2], "the background is grey, got {corner:?}");
        // Seen from behind, a one-sided surface is not there; its inside alone is.
        let behind = Camera { yaw: 180.0, ..camera() };
        let c = at(&render(&[red()], &[], &behind, &small()), 32, 36);
        assert_eq!(c[0], c[1], "culled from behind");
        let inside = Surface { faces: Faces::Inside, ..red() };
        let c = at(&render(&[inside], &[], &behind, &small()), 32, 36);
        assert!(c[0] > c[1] + 40);
    }

    #[test]
    fn a_large_picture_is_the_same_picture() {
        // Taller than a band: no seam between the bands, and the same place drawn.
        let big = render(&[red()], &[], &camera(), &RenderOptions { width: 320, height: 320, ..small() });
        for y in 1..320 {
            let row = |y: usize| &big[(y * 320 + 160) * 4..][..3];
            let jump = (0..3).map(|k| row(y)[k].abs_diff(row(y - 1)[k])).max().unwrap();
            let inside = (110..240).contains(&y);
            assert!(!inside || jump <= 2, "a step of {jump} at row {y}");
        }
    }

    #[test]
    fn without_a_background_the_rest_is_see_through() {
        let img = render(&[red()], &[], &camera(), &RenderOptions { background: None, ..small() });
        assert_eq!(at(&img, 1, 1)[3], 0);
        assert_eq!(at(&img, 32, 36)[3], 255);
        let glass = Surface { alpha: 0.5, ..red() };
        let img = render(&[glass], &[], &camera(), &RenderOptions { background: None, ..small() });
        assert!((126..=129).contains(&at(&img, 32, 36)[3]), "{:?}", at(&img, 32, 36));
    }

    #[test]
    fn a_section_takes_away_one_side_and_lines_are_hidden_by_what_is_in_front() {
        // Cut at x = 0: what is on the side of +x is not drawn.
        let cut = RenderOptions { section: Some((Vec3::ZERO, Vec3::X)), ..small() };
        let img = render(&[red()], &[], &camera(), &cut);
        assert!(at(&img, 28, 36)[0] > at(&img, 28, 36)[1] + 40);
        assert_eq!(at(&img, 36, 36)[0], at(&img, 36, 36)[1]);
        let behind = [v3(-900.0, 0.0, -50.0), v3(900.0, 0.0, -50.0)];
        let line = |over| Lines { points: &behind, color: [0.0, 0.0, 0.0], width: 3.0, over };
        let hidden = render(&[red()], &[line(false)], &camera(), &small());
        assert!(at(&hidden, 32, 32)[0] > 100, "the surface is in front");
        assert!(at(&hidden, 5, 32)[0] < 60, "beside it the line is seen: {:?}", at(&hidden, 5, 32));
        let over = render(&[red()], &[line(true)], &camera(), &small());
        assert!(at(&over, 32, 32)[0] < 60);
    }

    #[test]
    fn without_perspective_things_keep_their_size() {
        let far: Vec<Vec3> = TRIANGLE.iter().map(|p| *p - v3(0.0, 0.0, 2500.0)).collect();
        let count = |parallel, points: &[Vec3]| {
            let s = Surface::plain(points, &[], &[[0, 1, 2]], [1.0, 0.0, 0.0]);
            let img = render(&[s], &[], &Camera { parallel, ..camera() }, &small());
            img.chunks_exact(4).filter(|p| p[0] > p[1].saturating_add(40)).count()
        };
        assert_eq!(count(true, &far), count(true, &TRIANGLE));
        assert!(count(false, &far) * 2 < count(false, &TRIANGLE));
        // At the target both cameras show the same size.
        assert!(count(true, &TRIANGLE).abs_diff(count(false, &TRIANGLE)) < 12);
    }

    #[test]
    fn framing_keeps_the_box_in_view() {
        let (lo, hi) = (v3(-300.0, 0.0, -150.0), v3(300.0, 1700.0, 150.0));
        for cam in [
            Camera::framing(lo, hi, 30.0, 10.0, 0.75),
            Camera { pitch: 90.0, parallel: true, ..Camera::default() }.framed(lo, hi, 0.75),
        ] {
            for corner in 0..8 {
                let pick = |bit: u32, a: f32, b: f32| if corner & bit == 0 { a } else { b };
                let p = v3(pick(1, lo.x, hi.x), pick(2, lo.y, hi.y), pick(4, lo.z, hi.z));
                let (x, y, _) = cam.project(p, 750.0, 1000.0);
                assert!((0.0..750.0).contains(&x) && (0.0..1000.0).contains(&y), "a corner at {x} {y}");
            }
        }
    }

    #[test]
    fn text_is_written_in_its_place() {
        let mut img = vec![255u8; 64 * 64 * 4];
        write(&mut img, 64, (10, 20), 2, [0, 0, 0], "1");
        let dark = |x: usize, y: usize| at(&img, x, y)[0] == 0;
        // The stem of the 1: third dot across, every row.
        assert!((0..7).all(|r| dark(10 + 4, 20 + r * 2)));
        assert!(!dark(10, 20) && !dark(9, 32) && !dark(21, 20));
        assert_eq!(text_size("12.5", 2), (46, 14));
        write(&mut img, 64, (60, 60), 4, [0, 0, 0], "8"); // off the edge: nothing breaks
    }
}
