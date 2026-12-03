//! How the draped cloth is strained, what that takes in force, and how it presses on the body.
//!
//! Everything is read off the cloth as it hangs: each triangle is compared with its flat shape, in
//! the directions of its threads. Forces are what the fabric's stiffness gives for that strain
//! (`fibres`), whichever simulator moved the cloth, so they are an estimate: as good as the
//! fabric's numbers, and they need a cloth at rest.

use crate::body::BodyGrid;
use crate::cloth::Cloth;
use crate::repackshot::measured;
use cc_core::doc::{Document, Fabric};
use cc_core::math::{Vec2, Vec3};

/// The pull, in newtons per metre of width, that a person still finds comfortable: what a fabric
/// stretches under it is the limit the fit is judged by. Two newtons per centimetre.
pub const COMFORT: f32 = 200.0;
/// No fabric is judged by a limit below or above these, as shares of its length.
pub const LIMITS: (f32, f32) = (0.02, 1.0);
/// Cloth this much further from the body than the simulator keeps it (millimetres) still touches it.
const TOUCHING: f32 = 3.0;

/// Stiffness of a fabric in N/m: across, along and against shearing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fibres {
    pub weft: f32,
    pub warp: f32,
    pub shear: f32,
}

impl Fibres {
    /// Stiffness when pulled at 45 degrees to the threads.
    pub fn bias(&self) -> f32 {
        4.0 / (1.0 / self.weft + 1.0 / self.warp + 1.0 / self.shear)
    }

    /// How far the fabric stretches under `COMFORT`: across, along, on the bias.
    pub fn limits(&self) -> [f32; 3] {
        [self.weft, self.warp, self.bias()].map(|k| (COMFORT / k.max(1e-3)).clamp(LIMITS.0, LIMITS.1))
    }
}

/// The measured stiffness where the fabric has one, and otherwise what its 0 to 100 resistances
/// stand for on the same scale, each direction by its own.
pub fn fibres(fabric: &Fabric) -> Fibres {
    let m = measured(fabric);
    if fabric.measured.is_some() {
        return Fibres { weft: m.stretch, warp: m.stretch, shear: m.shear };
    }
    let alone = |r: f32| measured(&Fabric { stretch_weft: r, stretch_warp: r, ..fabric.clone() }).stretch;
    Fibres { weft: alone(fabric.stretch_weft), warp: alone(fabric.stretch_warp), shear: m.shear }
}

/// How one piece of cloth is strained. Stretches are shares of the flat length: 0.05 is 5 % longer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strain {
    pub weft: f32,
    pub warp: f32,
    /// The larger of the two diagonals.
    pub bias: f32,
}

impl Strain {
    /// How close each direction is to its limit: 1 is at it.
    pub fn force(&self, limits: [f32; 3]) -> [f32; 3] {
        [self.weft / limits[0], self.warp / limits[1], self.bias / limits[2]]
    }

    fn add(&mut self, o: Strain, w: f32) {
        self.weft += o.weft * w;
        self.warp += o.warp * w;
        self.bias += o.bias * w;
    }
}

/// The images of the weft and warp directions in a triangle, as they are now.
fn threads(flat: [Vec2; 3], now: [Vec3; 3], warp: Vec2) -> Option<(Vec3, Vec3, f32)> {
    let (e1, e2) = (flat[1] - flat[0], flat[2] - flat[0]);
    let det = e1.cross(e2);
    if det.abs() < 1e-6 {
        return None;
    }
    let (d1, d2) = (now[1] - now[0], now[2] - now[0]);
    let image = |d: Vec2| {
        let (u, v) = (d.cross(e2) / det, e1.cross(d) / det);
        d1 * u + d2 * v
    };
    let weft = Vec2 { x: warp.y, y: -warp.x };
    Some((image(weft), image(warp), det.abs() * 0.5))
}

/// Per point of the cloth.
#[derive(Clone, Debug, Default)]
pub struct Maps {
    pub strain: Vec<Strain>,
    /// Tension along the weft and the warp, N/m. Slack cloth has none.
    pub tension: Vec<Vec2>,
    /// What the cloth presses on the body with, kPa; nothing where they do not touch.
    pub pressure: Vec<f32>,
    /// Millimetres to the body, when there is one. Beyond `reach` it is `reach`.
    pub distance: Vec<f32>,
    /// Area of cloth each point stands for, in square millimetres of the flat pattern.
    pub area: Vec<f32>,
}

/// The furthest from the body that the distance is known, millimetres.
pub fn reach(body: &BodyGrid) -> f32 {
    body.cell * 2.5
}

/// Reads the maps off a cloth.
pub fn read(doc: &Document, cloth: &Cloth, body: Option<&BodyGrid>) -> Maps {
    let now = cloth.positions_mm();
    let n = now.len();
    let mut maps = Maps {
        strain: vec![Strain::default(); n],
        tension: vec![Vec2::ZERO; n],
        pressure: vec![0.0; n],
        distance: Vec::new(),
        area: vec![0.0; n],
    };
    // The pull of the cloth on each of its points, newtons, and the area it covers as it is now.
    let mut pull = vec![Vec3::ZERO; n];
    let mut area_now = vec![0.0f32; n];
    let mut gap = vec![doc.sim.collision_gap + TOUCHING; n];
    let fallback = Fabric::new(0, "");
    for piece in &cloth.pieces {
        let fabric = doc.fabric(piece.fabric).unwrap_or(&fallback);
        let k = fibres(fabric);
        let pattern = doc.pattern(piece.pattern);
        let grain = pattern.map_or(0.0, |p| p.cutting.grain).to_radians();
        let warp = Vec2 { x: -grain.sin(), y: grain.cos() };
        let weight = fabric.weight * 1e-9 * doc.sim.gravity; // newtons per square millimetre
        let over = pattern.map_or(0, |p| p.layer.max(0)) as f32 * 1.5;
        for g in &mut gap[piece.first_point as usize..(piece.first_point + piece.point_count) as usize] {
            *g += over;
        }
        let triangles = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
        for t in &cloth.triangles[triangles] {
            let i = t.map(|i| i as usize);
            let flat = i.map(|i| cloth.flat[i]);
            let Some((u, v, area)) = threads(flat, i.map(|i| now[i]), warp) else { continue };
            let (lu, lv) = (u.length().max(1e-6), v.length().max(1e-6));
            let half = std::f32::consts::FRAC_1_SQRT_2;
            let now_area = 0.5 * (now[i[1]] - now[i[0]]).cross(now[i[2]] - now[i[0]]).length();
            let strain = Strain {
                weft: lu - 1.0,
                warp: lv - 1.0,
                bias: ((u + v) * half).length().max(((u - v) * half).length()) - 1.0,
            };
            let (tu, tv) = (k.weft * strain.weft.max(0.0), k.warp * strain.warp.max(0.0));
            // Sheared cloth resists too; loose cloth only folds.
            let shear = if tu + tv > 0.0 { k.shear * u.dot(v) / (lu * lv) } else { 0.0 };
            // What each direction of thread carries, and through it what each corner feels.
            let (pu, pv) = (u * (tu / lu) + v * (shear / lv), v * (tv / lv) + u * (shear / lu));
            let weft = Vec2 { x: warp.y, y: -warp.x };
            let det = (flat[1] - flat[0]).cross(flat[2] - flat[0]);
            for c in 0..3 {
                let side = flat[(c + 2) % 3] - flat[(c + 1) % 3];
                // Gradient of the corner's weight over the flat triangle, per millimetre.
                let slope = side.perp() / det;
                let share = area / 3.0;
                // N/m times mm² per mm is a thousandth of a newton.
                pull[i[c]] -= (pu * slope.dot(weft) + pv * slope.dot(warp)) * (area * 1e-3);
                pull[i[c]].y -= weight * share;
                maps.area[i[c]] += share;
                area_now[i[c]] += now_area / 3.0;
                maps.strain[i[c]].add(strain, share);
                maps.tension[i[c]] += Vec2 { x: tu, y: tv } * share;
            }
        }
    }
    for i in 0..n {
        let w = 1.0 / maps.area[i].max(1e-6);
        let sum = std::mem::take(&mut maps.strain[i]);
        maps.strain[i].add(sum, w);
        maps.tension[i] *= w;
    }
    let Some(body) = body else { return maps };
    let far = reach(body);
    maps.distance = now.iter().map(|&p| body.distance(p).clamp(-far, far)).collect();
    // Two sewn points are one: they carry each other's pull.
    let mut area = area_now;
    for &(a, b) in cloth.seams() {
        let (a, b) = (a as usize, b as usize);
        let (force, shared) = (pull[a] + pull[b], area[a] + area[b]);
        (pull[a], pull[b], area[a], area[b]) = (force, force, shared, shared);
    }
    // At rest the body pushes back exactly as hard as the cloth is pulled into it.
    let mut push: Vec<f32> = (0..n).map(|i| -pull[i].dot(body.normal(now[i]))).map(|p| p.max(-1e3)).collect();
    // The mesh is irregular and one point's balance is rough: each is read together with its
    // neighbours, twice.
    for _ in 0..2 {
        let (mut p, mut a) = (push.clone(), area.clone());
        for t in &cloth.triangles {
            for c in 0..3 {
                let (i, j) = (t[c] as usize, t[(c + 1) % 3] as usize);
                p[i] += 0.5 * push[j];
                a[i] += 0.5 * area[j];
                p[j] += 0.5 * push[i];
                a[j] += 0.5 * area[i];
            }
        }
        (push, area) = (p, a);
    }
    for i in 0..n {
        if maps.distance[i] <= gap[i] {
            // Newtons per square millimetre are megapascals.
            maps.pressure[i] = (push[i] / area[i].max(1e-6) * 1000.0).max(0.0);
        }
    }
    maps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::{Landmarks, Surface};
    use cc_core::doc::{rectangle_points, Pattern, Placement, Point};
    use cc_core::math::v3;

    /// A strip of cloth wrapped right round an upright cylinder, stretched by a share of its length.
    fn strip(stretch: f32, radius: f32) -> (Document, Cloth) {
        let mut doc = Document::new();
        doc.sim.particle_distance = 12.0;
        doc.sim.gravity = 0.0;
        doc.fabrics[0].measured =
            Some(cc_core::doc::Measured { stretch: 1000.0, shear: 100.0, bend: 1e-5, damping: 1.0 });
        let width = std::f32::consts::TAU * radius / (1.0 + stretch);
        let points = rectangle_points(width, 200.0)
            .into_iter()
            .map(|p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
            .collect();
        let (id, fabric) = (doc.new_id(), doc.fabrics[0].id);
        doc.patterns.push(Pattern {
            id,
            name: "Strip".into(),
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric,
            placement: Placement { origin: v3(0.0, 500.0, radius), ..Placement::default() },
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: cc_core::doc::Cutting::default(),
            inner: Vec::new(),
        });
        let mut cloth = Cloth::build(&doc).unwrap();
        let wrapped = cloth
            .flat
            .iter()
            .map(|p| {
                let a = p.x * (1.0 + stretch) / radius;
                v3(radius * a.sin(), 500.0 + p.y, radius * a.cos())
            })
            .collect();
        let drape = cc_core::project::Drape { positions: wrapped, ..cloth.drape() };
        assert!(cloth.hang(&drape));
        (doc, cloth)
    }

    fn cylinder(radius: f32) -> BodyGrid {
        let (sides, mut positions, mut triangles) = (96u32, Vec::new(), Vec::new());
        for y in [0.0, 1000.0] {
            for k in 0..sides {
                let a = k as f32 / sides as f32 * std::f32::consts::TAU;
                positions.push(v3(radius * a.sin(), y, radius * a.cos()));
            }
        }
        positions.extend([v3(0.0, 0.0, 0.0), v3(0.0, 1000.0, 0.0)]);
        for k in 0..sides {
            let l = (k + 1) % sides;
            triangles.extend([[k, l, sides + l], [k, sides + l, sides + k]]);
            triangles.extend([[2 * sides, l, k], [2 * sides + 1, sides + k, sides + l]]);
        }
        let landmarks: Landmarks = crate::human::fallback_landmarks(1000.0);
        BodyGrid::from_surface(&Surface::new(positions, triangles), landmarks, 10.0)
    }

    #[test]
    fn a_band_round_a_cylinder_gives_its_strain_its_tension_and_laplace_s_pressure() {
        // 10 % longer at 1000 N/m is a tension of 100 N/m; round 100 mm that is 1 kPa.
        let (doc, cloth) = strip(0.10, 100.0);
        let maps = read(&doc, &cloth, Some(&cylinder(99.0)));
        let middle: Vec<usize> = (0..cloth.flat.len())
            .filter(|&i| cloth.flat[i].y.abs() < 60.0 && cloth.flat[i].x.abs() < 200.0)
            .collect();
        assert!(middle.len() > 100);
        for &i in &middle {
            assert!((maps.strain[i].weft - 0.10).abs() < 0.004, "weft {}", maps.strain[i].weft);
            assert!(maps.strain[i].warp.abs() < 0.001, "warp {}", maps.strain[i].warp);
            assert!((maps.strain[i].bias - 0.051).abs() < 0.004, "bias {}", maps.strain[i].bias);
            assert!((maps.tension[i].x - 100.0).abs() < 4.0 && maps.tension[i].y < 1.0);
            assert!((maps.distance[i] - 1.0).abs() < 0.6, "distance {}", maps.distance[i]);
            assert!((maps.pressure[i] - 1.0).abs() < 0.2, "pressure {}", maps.pressure[i]);
        }
        let mean = middle.iter().map(|&i| maps.pressure[i]).sum::<f32>() / middle.len() as f32;
        assert!((mean - 1.0).abs() < 0.03, "mean pressure {mean} kPa");
        // Away from the body there is nothing to press on.
        let off = read(&doc, &cloth, Some(&cylinder(88.0)));
        assert!(off.pressure.iter().all(|&p| p == 0.0));
        assert!((off.distance[middle[0]] - 12.0).abs() < 0.8);
    }

    #[test]
    fn unstretched_cloth_has_no_strain_and_stiffness_follows_the_fabric() {
        let (doc, cloth) = strip(0.0, 120.0);
        let maps = read(&doc, &cloth, None);
        assert!(maps.strain.iter().all(|s| s.weft.abs() < 0.004 && s.warp.abs() < 0.001));
        assert!((maps.area.iter().sum::<f32>() - std::f32::consts::TAU * 120.0 * 200.0).abs() < 200.0);
        let mut f = Fabric::new(1, "");
        f.stretch_weft = 0.0;
        f.stretch_warp = 100.0;
        let k = fibres(&f);
        assert!((k.weft - 200.0).abs() < 2.0 && (k.warp - 20_000.0).abs() < 200.0, "{k:?}");
        let [weft, warp, bias] = k.limits();
        assert!((weft - 1.0).abs() < 0.02 && warp == LIMITS.0 && bias > warp, "{weft} {warp} {bias}");
    }
}
