//! Formats of other programs, written and read here from their public descriptions: glTF in its text
//! form, FBX, USD in its text form, vertex caches (PC2, MDD), and patterns drawn in PDF or Illustrator.
//! What the other modules already write (`mesh3d`, `export`, `pdf`, `sheet`) is used as it is.

pub mod gltf;
pub mod pdfin;

#[cfg(test)]
mod tests;
