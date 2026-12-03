//! The garment as a final render needs it: every surface of the room with how it takes the light, its
//! lamps and its camera.

use super::Session;
use crate::look::MANNEQUIN;
use crate::render::Camera;
use crate::trace::bvh::{Bvh, Ray};
use crate::trace::lamps::{lumens, Dome, Finite, Lamp, Shape, Source, DOMES};
use crate::trace::shade::{Cloth as Fabric3d, Plain};
use crate::trace::{Frame, Lens, Point, Scene, Stuff};
use cc_core::math::{v3, Frame as Axes, Vec3};
use cc_core::stage::{Light, LightKind, Studio};
use cc_sim::surface::Surface;
use std::collections::{BTreeMap, BTreeSet};

/// The film behind the lens is as high as a 35 mm picture lying down: what an f-number needs to say how
/// wide the opening is.
const FILM: f32 = 24.0;

/// Where a light points.
pub fn pointing(l: &Light) -> Vec3 {
    let ((s, c), (sv, cv)) = (l.turn.to_radians().sin_cos(), l.tilt.to_radians().sin_cos());
    v3(s * cv, sv, c * cv)
}

/// A light's own directions: across, up and where it points.
pub fn axes(l: &Light) -> Axes {
    let z = pointing(l);
    let (s, c) = l.turn.to_radians().sin_cos();
    let x = v3(c, 0.0, -s);
    Axes { origin: l.at, x, y: z.cross(x), z }
}

impl Session {
    fn lamps(&self, lights: &[Light]) -> (Vec<Lamp>, Dome) {
        let (mut lamps, mut domes) = (Vec::new(), Vec::new());
        let mut finite: Option<Finite> = None;
        for l in lights.iter().filter(|l| l.on) {
            let color = l.color.map(crate::render::to_linear);
            let mut power = color.map(|c| c * l.strength);
            let f = axes(l);
            let shape = match l.kind {
                LightKind::Rectangle => Shape::Rectangle(f.x * (l.width * 0.5), f.y * (l.height * 0.5)),
                LightKind::Sphere => Shape::Sphere(l.radius),
                LightKind::Spot => {
                    let half = l.cone * 0.5;
                    let end = (half + l.penumbra).min(89.0);
                    Shape::Spot(f.z, end.to_radians().cos(), half.min(end).to_radians().cos(), l.soft)
                }
                LightKind::Directional => Shape::Sun(f.z),
                LightKind::Ies => {
                    let Some(p) = &l.profile else { continue };
                    let own = lumens(&p.1);
                    let k = l.lumens.map_or(1.0, |asked| asked / own.max(1e-3));
                    power = color.map(|c| c * k);
                    Shape::Profile(f, std::sync::Arc::new(p.1.clone()))
                }
                LightKind::Dome => {
                    let source = match &l.picture {
                        Some(p) => Source::Picture(p),
                        None => Source::Ready(l.surroundings.min(DOMES.len() - 1)),
                    };
                    domes.push((source, l.turn, power));
                    if l.finite && finite.is_none() {
                        finite = Some(Finite { reach: l.reach, projection: l.projection, blend: l.blend });
                    }
                    continue;
                }
            };
            lamps.push(Lamp { at: l.at, shape, power, seen: l.seen });
        }
        // The domes are one picture: the first finite one says how far it is.
        (lamps, Dome::new(&domes).with_finite(finite))
    }

    /// The whole room ready to be rendered by `camera`, with what is sharp `focus` millimetres away.
    pub fn trace_scene(&mut self, camera: Camera, frame: Frame, focus: Option<f32>) -> Scene {
        let studio = self.doc.stage.studio.clone();
        let mut scene = Scene::empty(camera, frame);
        scene.lens = lens(&studio, &camera, focus);
        (scene.lamps, scene.dome) = self.lamps(&self.lighting());
        (scene.lights, scene.bounces) =
            ([1, 1, 2, 4][studio.light_quality], [2, 4, 6, 10][studio.material_quality]);
        scene.brightest = [1e9, 5.0, 20.0, 50.0, studio.cap_value][studio.cap];
        scene.floor = studio.shadow;
        let section = self.seeing.look.section;
        scene.cut = section.on.then(|| (section.at, section.axes().2, studio.section_light));

        let _ = self.ensure_cloth();
        self.add_cloth(&mut scene, studio.smooth.round() as u32);
        let cloth_triangles = scene.triangles.len();
        let dressed = self.cloth.is_some() && self.seeing.look.alone.is_none();
        if dressed {
            for t in self.trim_parts(true) {
                // Chalk to polish; what shines like metal is metal.
                let metal = t.shine > 0.75;
                let roughness = if metal { 1.05 - t.shine } else { 0.95 - 0.7 * t.shine };
                let color = t.color.map(crate::render::to_linear);
                let stuff =
                    Stuff::Plain(Plain { color, roughness: roughness.clamp(0.1, 1.0), metal, alpha: 1.0 });
                add_surface(&mut scene, stuff, &t.surface);
            }
        }
        if self.seeing.look.shows("objects") && self.seeing.look.alone.is_none() {
            for (_, color, surface) in self.prop_surfaces() {
                let color = color.map(crate::render::to_linear);
                let stuff = Stuff::Plain(Plain { color, roughness: 0.45, metal: false, alpha: 1.0 });
                add_surface(&mut scene, stuff, &surface);
            }
        }
        if self.body_shown() {
            let alpha = self.seeing.look.body_alpha();
            debug_assert!(MANNEQUIN.len() == 3);
            let color = self.mannequin_color().map(crate::render::to_linear);
            self.ensure_body();
            let body = &self.body.as_ref().expect("the body was just built").mesh;
            let corners: Vec<[Vec3; 3]> = scene.triangles[..cloth_triangles]
                .iter()
                .map(|t| t.corners.map(|i| scene.points[i as usize].at))
                .collect();
            let under = tucked(body, &Bvh::new(&corners));
            let skin = Stuff::Plain(Plain { color, roughness: 0.45, metal: false, alpha });
            add_surface(&mut scene, skin, &under);
        }
        scene.prepare();
        scene
    }

    /// The colour the mannequin is drawn in, sRGB.
    fn mannequin_color(&self) -> [f32; 3] {
        [0.80; 3]
    }

    /// The cloth as it is shown, sewn together along its seams and smoother than its mesh.
    fn add_cloth(&mut self, scene: &mut Scene, smooth: u32) {
        // Cloth has two sides here whether or not it is drawn with its thickness.
        let style = self.seeing.look.garment;
        if crate::look::GARMENT[style] == "thick" {
            self.seeing.look.garment = 0;
        }
        let dressed = self.drawn_cloth();
        self.seeing.look.garment = style;
        let (Some(d), Some(cloth)) = (dressed, self.cloth.as_ref()) else { return };
        let mut points: Vec<Point> = (0..d.positions.len())
            .map(|i| Point { at: d.positions[i], normal: d.normals[i], flat: d.flat[i] })
            .collect();
        let mut paint: Vec<[f32; 3]> = d.colors.clone();

        // Points that are sewn become one place with one normal, unless the cloth is folded there.
        let mut root: Vec<u32> = (0..points.len() as u32).collect();
        fn find(root: &mut [u32], mut i: u32) -> u32 {
            while root[i as usize] != i {
                root[i as usize] = root[root[i as usize] as usize];
                i = root[i as usize];
            }
            i
        }
        let n = points.len() as u32;
        for &(a, b) in cloth.seams().iter().filter(|s| s.0 < n && s.1 < n) {
            let (p, q) = (&points[a as usize], &points[b as usize]);
            if p.at.distance(q.at) < 6.0 && p.normal.dot(q.normal) > 0.1 {
                let (a, b) = (find(&mut root, a), find(&mut root, b));
                root[a.max(b) as usize] = a.min(b);
            }
        }
        let mut sums: BTreeMap<u32, (Vec3, Vec3, f32)> = BTreeMap::new();
        for i in 0..n {
            let r = find(&mut root, i);
            let s = sums.entry(r).or_insert((Vec3::ZERO, Vec3::ZERO, 0.0));
            let p = &points[i as usize];
            *s = (s.0 + p.at, s.1 + p.normal, s.2 + 1.0);
        }
        for i in 0..n {
            let (at, normal, count) = sums[&find(&mut root, i)];
            if count > 1.0 {
                points[i as usize].at = at / count;
                points[i as usize].normal = normal.normalized();
            }
        }
        // The sides of triangles that lie along a seam.
        let mut sewn: BTreeSet<(u32, u32)> = BTreeSet::new();
        for w in cloth.seams().windows(2) {
            for (i, j) in [(w[0].0, w[1].0), (w[0].1, w[1].1)] {
                sewn.insert((i.min(j), i.max(j)));
            }
        }

        let mut triangles: Vec<([u32; 3], u8)> = d
            .triangles
            .iter()
            .map(|t| {
                let along = |k: usize| sewn.contains(&(t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])));
                (*t, (0..3).filter(|&k| along(k)).fold(0, |m, k| m | 1 << k))
            })
            .collect();
        let mut each = 1;
        for _ in 0..smooth {
            // A garment of a great many triangles is smooth already.
            if triangles.len() > 250_000 {
                break;
            }
            triangles = smoother(&mut points, &mut paint, &triangles);
            each *= 4;
        }
        let base = scene.points.len() as u32;
        scene.points.extend_from_slice(&points);
        if !paint.is_empty() {
            scene.paint.resize(base as usize, [0.8; 3]);
            scene.paint.extend_from_slice(&paint);
        }
        let alpha = self.seeing.look.cloth_alpha();
        let fallback = cc_core::doc::Fabric::new(0, "");
        for r in &d.runs {
            let f = self.doc.fabric(r.fabric).unwrap_or(&fallback);
            let part = scene.parts.len().min(60_000) as u16;
            scene.parts.push(if paint.is_empty() {
                Stuff::Cloth(Box::new(Fabric3d { look: woven(f), weight: f.weight, alpha }))
            } else {
                Stuff::Painted
            });
            let range = r.first_triangle as usize * each..(r.first_triangle + r.triangles) as usize * each;
            scene.triangles.extend(triangles[range].iter().map(|(t, sewn)| crate::trace::Triangle {
                corners: t.map(|i| i + base),
                part,
                sewn: *sewn,
            }));
        }
    }
}

pub fn lens(s: &Studio, camera: &Camera, focus: Option<f32>) -> Lens {
    let focal = FILM * 0.5 / (camera.fov.to_radians() * 0.5).tan();
    Lens {
        panorama: s.panorama,
        near: s.near,
        far: s.far,
        opening: if s.blur && !s.panorama { focal / (2.0 * s.f_number) } else { 0.0 },
        focus: focus.unwrap_or(s.focus),
        stretch: (s.stretch_x, s.stretch_y),
    }
}

fn add_surface(scene: &mut Scene, stuff: Stuff, s: &Surface) {
    let points: Vec<Point> = s
        .positions
        .iter()
        .enumerate()
        .map(|(i, &at)| Point {
            at,
            normal: s.normals.get(i).copied().unwrap_or(Vec3::ZERO),
            ..Point::default()
        })
        .collect();
    scene.add(stuff, &points, &s.triangles);
}

/// Cuts every triangle in four, its new points on the curved surface the corners' normals tell of
/// (T. Boubekeur and M. Alexa, "Phong Tessellation", 2008). The four keep the order of the one.
fn smoother(
    points: &mut Vec<Point>,
    paint: &mut Vec<[f32; 3]>,
    triangles: &[([u32; 3], u8)],
) -> Vec<([u32; 3], u8)> {
    let mut middles: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut out = Vec::with_capacity(triangles.len() * 4);
    for (t, sewn) in triangles {
        let m: [u32; 3] = std::array::from_fn(|k| {
            let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
            *middles.entry((a, b)).or_insert_with(|| {
                let (p, q) = (points[a as usize], points[b as usize]);
                let at = (p.at + q.at) * 0.5;
                let onto = |o: &Point| at - o.normal * (at - o.at).dot(o.normal);
                points.push(Point {
                    at: at + ((onto(&p) + onto(&q)) * 0.5 - at) * 0.75,
                    normal: (p.normal + q.normal).normalized(),
                    flat: (p.flat + q.flat) * 0.5,
                });
                if !paint.is_empty() {
                    let (c, d) = (paint[a as usize], paint[b as usize]);
                    paint.push([0, 1, 2].map(|k| (c[k] + d[k]) * 0.5));
                }
                points.len() as u32 - 1
            })
        });
        let on = |k: usize| sewn >> k & 1;
        out.push(([t[0], m[0], m[2]], on(0) | on(2) << 2));
        out.push(([m[0], t[1], m[1]], on(0) | on(1) << 1));
        out.push(([m[2], m[1], t[2]], on(1) << 1 | on(2) << 2));
        out.push(([m[0], m[1], m[2]], 0));
    }
    out
}

/// The body with its skin a little further in wherever cloth lies on it. Cloth rests a few millimetres
/// off the skin and its triangles cut corners over curves: without this the skin would show through in
/// specks wherever the cloth is tight.
fn tucked(body: &Surface, cloth: &Bvh) -> Surface {
    const BACK: f32 = 12.0;
    const NEAR: f32 = 25.0;
    const FAR: f32 = 45.0;
    let mut push: Vec<f32> = body
        .positions
        .iter()
        .zip(&body.normals)
        .map(|(&p, &n)| {
            let Some(hit) = cloth.nearest(&Ray::new(p - n * BACK, n), BACK + FAR) else { return 0.0 };
            let gap = hit.t - BACK;
            (5.5 - gap).max(3.0) * ((FAR - gap) / (FAR - NEAR)).clamp(0.0, 1.0)
        })
        .collect();
    for _ in 0..2 {
        // Even, so that the skin has no steps; never less than a place needs.
        let mut sums = vec![(0.0f32, 0.0f32); push.len()];
        for t in &body.triangles {
            for k in 0..3 {
                let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                sums[a] = (sums[a].0 + push[b], sums[a].1 + 1.0);
                sums[b] = (sums[b].0 + push[a], sums[b].1 + 1.0);
            }
        }
        for (p, (sum, count)) in push.iter_mut().zip(sums) {
            *p = p.max(sum / f32::max(count, 1.0));
        }
    }
    let positions =
        body.positions.iter().zip(&body.normals).zip(&push).map(|((&p, &n), &d)| p - n * d).collect();
    Surface::new(positions, body.triangles.clone())
}

/// How a fabric takes the light in a final render: its colours and weave. Its pictures are not traced.
fn woven(f: &cc_core::doc::Fabric) -> crate::render::Material {
    let look = &f.look;
    crate::render::Material {
        weft: look.weft_color,
        weave: crate::render::weave_number(look.weave),
        threads_per_mm: look.threads_per_cm * 0.1,
        depth: look.depth,
        fuzz: look.fuzz,
        roughness: look.roughness,
        ..crate::render::Material::flat(f.color)
    }
}
