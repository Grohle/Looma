//! Looma simulation: pattern meshing, the mannequin and the cloth solver.
//!
//! Like `cc-core`, nothing here touches the operating system, and every result is deterministic.

pub mod accessories;
pub mod body;
pub mod cloth;
pub mod contact;
pub mod delaunay;
pub mod fasten;
pub mod flatten;
pub mod human;
pub mod maps;
pub mod mesh;
pub mod objects;
pub mod pose;
pub mod repackshot;
pub mod rigging;
pub mod subdivide;
pub mod surface;
pub mod tape;
