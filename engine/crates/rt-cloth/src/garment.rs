//! What a sewn garment adds to the simulator at each substep.
//!
//! The simulator knows sheets, gravity and things to collide with. A garment also has seams, a
//! mannequin given as a distance field, pins and a hand: all of it comes in through [`Hook`], so
//! the simulator itself stays Repackshot's.

use crate::math::Vec3;
use crate::phys::cloth::{Cloth, ClothSpec};
use crate::phys::world::GRAVITY;

/// Called in every substep of `h` seconds. Positions are millimetres with z up, `w` is the inverse
/// mass of each particle (0: it does not move).
pub trait Hook {
    /// Acceleration, mm/s².
    fn gravity(&self) -> Vec3 {
        Vec3::new(0.0, 0.0, -GRAVITY)
    }
    /// With the cloth's own constraints, in each iteration.
    fn constraints(&mut self, _x: &mut [Vec3], _w: &[f32], _h: f32) {}
    /// After the simulator's collisions; `prev` is where the substep began.
    fn collide(&mut self, _x: &mut [Vec3], _prev: &[Vec3], _w: &[f32], _h: f32) {}
    /// After velocities were taken from the positions.
    fn velocities(&mut self, _v: &mut [Vec3], _w: &[f32], _h: f32) {}
}

/// The simulator as Repackshot runs it.
pub struct NoHook;

impl Hook for NoHook {}

impl Cloth {
    /// A cloth whose shape at rest is `spec` (the pieces laid flat, apart from each other) and
    /// which is at `positions` now, moving at `velocities`: one per particle. `sewn` are pairs of
    /// particles that belong together, which must not push each other away.
    ///
    /// Only for a spec whose vertices are all different points (none welds with another).
    pub fn laid_out(
        spec: &ClothSpec,
        positions: &[Vec3],
        velocities: &[Vec3],
        mut sewn: Vec<(u32, u32)>,
    ) -> Cloth {
        let mut cloth = Cloth::new(spec);
        assert_eq!(cloth.particle_count(), positions.len(), "two vertices of the spec are one point");
        assert_eq!(cloth.particle_count(), velocities.len());
        for pair in &mut sewn {
            *pair = (pair.0.min(pair.1), pair.0.max(pair.1));
        }
        sewn.sort_unstable();
        sewn.dedup();
        cloth.sewn = sewn;
        cloth.x.copy_from_slice(positions);
        cloth.prev = positions.to_vec();
        cloth.v = velocities.to_vec();
        cloth
    }

    /// One step of `phys::world::STEP` seconds with a garment's hook.
    pub fn step_with(&mut self, hook: &mut dyn Hook) {
        self.step_hooked(None, hook);
    }

    pub fn state(&self) -> (&[Vec3], &[Vec3]) {
        (&self.x, &self.v)
    }

    /// Puts particles where they are told, still.
    pub fn place(&mut self, positions: &[Vec3], velocities: &[Vec3]) {
        self.x.copy_from_slice(positions);
        self.prev.copy_from_slice(positions);
        self.v.copy_from_slice(velocities);
    }

    /// Makes a particle immovable (`0`) or gives it its inverse mass back.
    pub fn set_inverse_mass(&mut self, particle: usize, w: f32) {
        self.w[particle] = w;
    }

    pub fn inverse_mass(&self, particle: usize) -> f32 {
        self.w[particle]
    }
}
