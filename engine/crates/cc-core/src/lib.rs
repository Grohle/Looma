//! Looma foundation: maths, JSON, 2D geometry, the garment document and its file format.
//!
//! Nothing here touches the operating system: the same code runs natively and as WebAssembly.

pub mod artwork;
pub mod base64;
pub mod design;
pub mod details;
pub mod doc;
pub mod fbx;
pub mod figure;
pub mod fit;
pub mod gather;
pub mod geom;
pub mod glue;
pub mod grade;
pub mod image;
pub mod inflate;
pub mod json;
pub mod lacing;
pub mod lightfiles;
pub mod material;
pub mod math;
pub mod meshio;
pub mod more;
pub mod production;
pub mod project;
pub mod recording;
pub mod region;
pub mod stage;
pub mod swatches;
pub mod trims;
pub mod volume;
pub mod ware;
pub mod wind;

/// Version of the application, the same for every crate of the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
