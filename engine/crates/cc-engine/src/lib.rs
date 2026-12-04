//! Looma engine: the session, every command, garment blocks, exports and the snapshot
//! renderer. The interface, the command line and the MCP server are thin shells over this crate.

pub mod blocks;
pub mod catalog;
pub mod command;
pub mod details;
pub mod dwg;
pub mod export;
pub mod formats;
pub mod formula;
pub mod hardware;
pub mod import;
pub mod look;
pub mod materials;
pub mod mesh3d;
pub mod names;
pub mod nest;
pub mod patternin;
pub mod pdf;
pub mod png;
pub mod poses;
pub mod registry;
pub mod render;
pub mod repackshot;
pub mod script;
pub mod session;
pub mod sheet;
pub mod sizes;
pub mod textures;
pub mod trace;
pub mod trims;
pub mod video;

pub use cc_core::json::Json;
pub use command::{CommandError, CommandResult, CommandSpec};
pub use session::Session;

/// Version of the application.
pub const VERSION: &str = cc_core::VERSION;
