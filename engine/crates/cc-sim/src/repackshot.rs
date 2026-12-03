//! Repackshot's cloth simulator (the `rt-cloth` crate) on a garment.
//!
//! The simulator does what it does in Repackshot: the membrane with its warp, weft and shear, the
//! bending, its stepping and the cloth against itself. Looma adds, through its hook, what a garment
//! has and a sheet does not: seams, pins, elastics, layers, the hand and the mannequin.
//!
//! There positions are millimetres with z up; here, metres with y up.

use crate::body::BodyGrid;
use crate::cloth::{Held, Link, Piece, Touch, FRAME};
use crate::contact::Contacts;
use crate::objects::Objects;
use cc_core::doc::{Document, Fabric, Measured};
use cc_core::math::{v3, Vec2, Vec3};
use rt_cloth::garment::Hook;
use rt_cloth::math::Vec3 as RtVec3;
use rt_cloth::phys::cloth::FLAG_SELF_COLLISION;
use rt_cloth::phys::world::STEP;
use rt_cloth::{Cloth, ClothParams, ClothPiece, ClothSpec};

/// Steps of the simulator in one frame of 1/60 s.
const STEPS: u32 = (FRAME / STEP + 0.5) as u32;
/// Nothing moves faster than this, metres per second.
const MAX_SPEED: f32 = 12.0;
/// What is lost at each step of 1/720 s in Looma's own simulator is lost over the same time here.
const SEWING_RATE: f32 = 720.0;
/// The speed kept per 1/720 s while sewing. Looma's own simulator keeps 0.6; here the seams pull
/// through a cloth that does not give, and with that much taken away they would never move it.
const SEWING_KEEP: f32 = 0.9;
/// How much of its friction the cloth keeps while it is sewn and settled on the body. This cloth is as firm as real cloth:
/// with all of it, pieces tight round the body would hold each other in place before their seams
/// meet, where hands would slide them.
const SEWING_GRIP: f32 = 0.05;

fn out(p: Vec3) -> RtVec3 {
    RtVec3::new(p.x * 1000.0, -p.z * 1000.0, p.y * 1000.0)
}

/// Gives the simulator's positions what the garment moved them. Only the difference is turned from one
/// unit to the other: rounding every point at every substep would push them all the same way.
fn write(pos: &[Vec3], x: &mut [RtVec3]) {
    for (p, q) in pos.iter().zip(x.iter_mut()) {
        let moved = *p - back(*q);
        if moved != Vec3::ZERO {
            *q += out(moved);
        }
    }
}

fn back(p: RtVec3) -> Vec3 {
    v3(p.x * 0.001, p.z * 0.001, -p.y * 0.001)
}

/// What a fabric known only by its 0 to 100 resistances measures, on the scale of the published
/// fabrics in Repackshot's table: stretch from 200 N/m (a swimsuit) to 20 000 (thick leather),
/// shear from 10 to 2000, bending from 0.1 µN·m (chiffon) to 2 mN·m (thick leather).
pub fn measured(fabric: &Fabric) -> Measured {
    fabric.measured.unwrap_or_else(|| {
        let on = |resistance: f32, low: f32, decades: f32| {
            10f32.powf(low + decades * resistance.clamp(0.0, 100.0) / 100.0)
        };
        Measured {
            stretch: on(0.5 * (fabric.stretch_weft + fabric.stretch_warp), 2.3, 2.0),
            shear: on(fabric.shear, 1.0, 2.3),
            bend: on(0.5 * (fabric.bend_weft + fabric.bend_warp), -7.0, 4.3),
            damping: 1.0,
        }
    })
}

/// The resistances that stand for a measured fabric in Looma's own simulator: `measured` undone.
/// Stretch, shear, bending.
pub fn resistances(m: &Measured) -> [f32; 3] {
    let of = |v: f32, low: f32, decades: f32| {
        ((v.max(1e-12).log10() - low) / decades * 100.0).clamp(0.0, 100.0).round()
    };
    [of(m.stretch, 2.3, 2.0), of(m.shear, 1.0, 2.3), of(m.bend, -7.0, 4.3)]
}

/// The mesh of the garment.
pub(crate) struct Parts<'a> {
    pub flat: &'a [Vec2],
    pub triangles: &'a [[u32; 3]],
    pub pieces: &'a [Piece],
    pub inv_mass: &'a [f32],
    pub contacts: &'a Contacts,
}

/// What surrounds the cloth during a frame.
pub(crate) struct World<'a> {
    pub held: &'a Held,
    pub elastic: &'a [Link],
    pub triangles: &'a [[u32; 3]],
    pub body: Option<&'a BodyGrid>,
    pub gravity: f32,
    pub air_damping: f32,
    pub gap: f32,
    /// Points that carry more than their cloth, and how much, in kilograms.
    pub laden: &'a [(u32, f32)],
}

/// The garment as Repackshot's simulator holds it.
pub(crate) struct Sheet {
    cloth: Cloth,
    /// Cloth against cloth is Looma's `contact`, not the simulator's own. Its own keeps the corners of
    /// the mesh half a side apart, as balls: pieces worn one on the other lie much closer than that
    /// and would be thrown off each other.
    close: bool,
}

impl Sheet {
    /// The garment as it is now, with its pieces' flat shapes as the shape the cloth wants.
    pub fn new(doc: &Document, parts: &Parts<'_>, pos: &[Vec3], vel: &[Vec3]) -> Sheet {
        let fallback = Fabric::new(0, "");
        let warp = |id| {
            let grain = doc.pattern(id).map_or(0.0, |p| p.cutting.grain).to_radians();
            RtVec3::new(-grain.sin(), grain.cos(), 0.0)
        };
        let mut piece_of = Vec::with_capacity(pos.len());
        let close = doc.sim.self_collision && parts.contacts.layered();
        let pieces = parts
            .pieces
            .iter()
            .enumerate()
            .map(|(k, piece)| {
                let fabric = doc.fabric(piece.fabric).unwrap_or(&fallback);
                let m = measured(fabric);
                let points = piece.first_point as usize..(piece.first_point + piece.point_count) as usize;
                let triangles =
                    piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
                piece_of.extend(std::iter::repeat_n(k as u32, piece.point_count as usize));
                ClothPiece {
                    positions: parts.flat[points].iter().map(|p| RtVec3::new(p.x, p.y, 0.0)).collect(),
                    indices: parts.triangles[triangles]
                        .iter()
                        .flatten()
                        .map(|i| i - piece.first_point)
                        .collect(),
                    pinned: Vec::new(),
                    params: ClothParams {
                        mass_per_area: fabric.weight.max(1.0) * 0.001,
                        stretch: m.stretch,
                        shear: m.shear,
                        bend: m.bend,
                        damping: m.damping + fabric.damping * 0.15,
                        thickness: fabric.thickness.max(1.0),
                        friction: fabric.friction,
                        // The warp runs along the pattern's y, unless the piece is cut at an angle.
                        warp: warp(piece.pattern),
                        flags: if doc.sim.self_collision && !close { FLAG_SELF_COLLISION } else { 0 },
                        ..ClothParams::default()
                    },
                }
            })
            .collect();
        let spec = ClothSpec { pieces, ..ClothSpec::default() };
        let sewn =
            if doc.sim.self_collision && !close { parts.contacts.sewn_pairs(&piece_of) } else { Vec::new() };
        let at: Vec<RtVec3> = pos.iter().map(|&p| out(p)).collect();
        let moving: Vec<RtVec3> = vel.iter().map(|&v| out(v)).collect();
        let mut cloth = Cloth::laid_out(&spec, &at, &moving, sewn);
        for (i, &w) in parts.inv_mass.iter().enumerate() {
            if w == 0.0 {
                cloth.set_inverse_mass(i, 0.0);
            }
        }
        Sheet { cloth, close }
    }

    /// One frame of 1/60 s; leaves the result in `pos` and `vel`.
    pub fn frame(
        &mut self,
        world: &World<'_>,
        contacts: &mut Contacts,
        objects: &mut Objects,
        pos: &mut [Vec3],
        vel: &mut [Vec3],
    ) {
        contacts.gather(pos, vel, world.triangles, FRAME, true);
    pub fn frame(&mut self, world: &World<'_>, contacts: &mut Contacts, pos: &mut [Vec3], vel: &mut [Vec3]) {
        contacts.gather(pos, vel, world.triangles, FRAME, !self.close);
        let mut garment = Garment {
            world,
            contacts,
            objects,
            begun: false,
            pos: vec![Vec3::ZERO; pos.len()],
            prev: vec![Vec3::ZERO; pos.len()],
            vel: vec![Vec3::ZERO; pos.len()],
            eased: vec![Vec3::ZERO; pos.len()],
            touches: Vec::new(),
        };
        for _ in 0..STEPS {
            self.cloth.step_with(&mut garment);
        }
        let (x, v) = self.cloth.state();
        for i in 0..pos.len() {
            pos[i] = back(x[i]);
            vel[i] = back(v[i]);
        }
    }
}

struct Garment<'a> {
    world: &'a World<'a>,
    contacts: &'a Contacts,
    objects: &'a mut Objects,
    /// Whether the step's first pass is over: there are two.
    begun: bool,
    pos: Vec<Vec3>,
    prev: Vec<Vec3>,
    vel: Vec<Vec3>,
    /// How far each point was moved in this step without that being motion.
    eased: Vec<Vec3>,
    touches: Vec<Touch>,
}

impl Hook for Garment<'_> {
    fn gravity(&self) -> RtVec3 {
        let g = if self.world.held.sewing { 0.0 } else { self.world.gravity };
        out(v3(0.0, -g, 0.0))
    }

    fn constraints(&mut self, x: &mut [RtVec3], w: &[f32], h: f32) {
        for (p, q) in self.pos.iter_mut().zip(x.iter()) {
            *p = back(*q);
        }
        if !self.begun {
            self.begun = true;
            self.objects.advance(back(self.gravity()), h);
        }
        let held = self.world.held;
        // Called in each of the two iterations of a substep: half the way each time.
        held.hold_pins(&mut self.pos, 0.5 * h);
        for l in self.world.elastic {
            let (a, b) = (l.a as usize, l.b as usize);
            let d = self.pos[b] - self.pos[a];
            let length = d.length();
            let sum = w[a] + w[b] + l.compliance / (h * h);
            if length > 1e-9 && sum > 0.0 {
                let push = d * ((length - l.rest) / (length * sum));
                self.pos[a] += push * w[a];
                self.pos[b] -= push * w[b];
            }
        }
        held.fold(&mut self.pos, w, h);
        held.pull_seams(&mut self.pos, w, h);
        self.objects.tie(&mut self.pos, w, h);
        held.pull_hand(&mut self.pos, w, 0.12);
        write(&self.pos, x);
    }

    fn collide(&mut self, x: &mut [RtVec3], prev: &[RtVec3], w: &[f32], h: f32) {
        for i in 0..x.len() {
            self.pos[i] = back(x[i]);
            self.prev[i] = back(prev[i]);
        }
        self.contacts.solve(&mut self.pos, &self.prev, w, self.world.triangles);
        self.objects.touch(&mut self.pos, &self.prev, w);
        self.objects.stand(self.world.body);
        self.eased.fill(Vec3::ZERO);
        self.contacts.solve(&mut self.pos, &self.prev, &mut self.eased, w, self.world.triangles, h);
        self.world.held.touch(
            &mut self.pos,
            &self.prev,
            w,
            self.world.body,
            self.world.gap,
            if self.world.held.sewing || self.world.held.easing > 0.0 { SEWING_GRIP } else { 1.0 },
            MAX_SPEED * h,
            &mut self.touches,
        );
        write(&self.pos, x);
    }

    fn velocities(&mut self, v: &mut [RtVec3], w: &[f32], h: f32) {
        for ((p, q), e) in self.vel.iter_mut().zip(v.iter()).zip(&self.eased) {
            *p = back(*q) - *e / h;
        }
        // What buttons and buckles weigh is a pull, not mass: this simulator holds badly together what
        // weighs many times the points round it.
        if !self.world.held.sewing {
            for &(i, kg) in self.world.laden {
                self.vel[i as usize].y -= self.world.gravity * kg * w[i as usize] * h;
            }
        }
        let held = self.world.held;
        held.calm(&mut self.vel, &self.touches, 0.5f32.powf(h * SEWING_RATE));
        self.objects.settle(&mut self.vel, h);
        self.begun = false;
        held.share_speed(&mut self.vel, w);
        let keep = if held.sewing {
            SEWING_KEEP.powf(h * SEWING_RATE)
        } else {
            (1.0 - self.world.air_damping.clamp(0.0, 1.0)).powf(h)
        };
        for (p, q) in self.vel.iter().zip(v.iter_mut()) {
            *q = out(*p * keep);
        }
    }
}
