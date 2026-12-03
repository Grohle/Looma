//! Repackshot's cloth simulator, for Looma.
//!
//! Everything but [`garment`] is copied from Repackshot by `tools/sync-repackshot.py` (same owner,
//! same licence; `ORIGIN` names the commit) and is not edited here. [`garment`] is Looma's: the
//! hook through which a sewn garment adds its seams, its mannequin and the hand that holds it.

#[rustfmt::skip]
#[allow(clippy::all)]
pub mod fmath;
#[rustfmt::skip]
#[allow(clippy::all)]
pub mod math;
#[rustfmt::skip]
#[allow(clippy::all)]
pub mod noise;
#[rustfmt::skip]
#[allow(clippy::all)]
pub mod rng;

/// The files of Repackshot's `rt-phys` that cloth needs.
#[allow(clippy::all)]
pub mod phys {
    #[rustfmt::skip]
    pub mod bvh;
    #[rustfmt::skip]
    pub mod cloth;
    #[rustfmt::skip]
    pub mod collide;
    #[rustfmt::skip]
    pub mod hull;
    #[rustfmt::skip]
    pub mod math;
    #[rustfmt::skip]
    pub mod scene;
    #[rustfmt::skip]
    pub mod shape;
    #[rustfmt::skip]
    pub mod world;
}

pub mod garment;

pub use phys::cloth::{Cloth, ClothParams, ClothPiece, ClothSpec};
