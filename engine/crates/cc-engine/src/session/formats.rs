//! The formats of other programs (`crate::formats`): the garment for them, and what is read from them.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::formats;
use cc_core::json::Json;

impl Session {
    /// The garment, and the mannequin when asked, as other programs want them.
    fn scene_parts(
        &mut self,
        a: &Args<'_>,
        textures: bool,
    ) -> Result<(Vec<crate::mesh3d::Part>, Vec<crate::mesh3d::Picture>), CommandError> {
        self.ensure_cloth()?;
        let body =
            if a.flag("avatar")?.unwrap_or(false) { Some(self.ensure_body().mesh.clone()) } else { None };
        self.dressed_parts(body.as_ref(), a.flag("thick")?.unwrap_or(false), textures)
    }

    /// A file, or the file with the pictures that go beside it.
    fn files(main: (String, Vec<u8>), pictures: &[crate::mesh3d::Picture], extension: &str) -> CommandResult {
        let file = |name: &str, data: &[u8]| {
            Json::obj().with("name", Json::str(name)).with("data", Json::str(cc_core::base64::encode(data)))
        };
        if pictures.is_empty() {
            return Ok(Json::obj()
                .with("data", Json::str(cc_core::base64::encode(&main.1)))
                .with("extension", Json::str(extension)));
        }
        let mut all = vec![file(&main.0, &main.1)];
        all.extend(pictures.iter().map(|p| file(&p.name, &p.png)));
        Ok(Json::obj().with("files", Json::Arr(all)).with("extension", Json::str(extension)))
    }

    /// The recorded movement as a mesh and a vertex cache, or as one OBJ for each frame.
    fn export_animation(&mut self, a: &Args<'_>) -> CommandResult {
        let how = a.choice("format")?.unwrap_or("pc2");
        let refused = |m: &str| CommandError::refused(m);
        let fits = {
            let Some(r) = &self.film.recording else {
                return Err(refused("there is no recording: record the garment moving first"));
            };
            let (triangles, checksum) = (r.triangles, r.checksum);
            self.ensure_cloth().is_ok_and(|c| {
                let d = c.drape();
                (d.triangles, d.checksum) == (triangles, checksum)
            })
        };
        if !fits {
            return Err(refused("the recording is of the garment as it was cut before; record it again"));
        }
        let r = self.film.recording.as_ref().expect("it was just looked at");
        let frames: Vec<Vec<cc_core::math::Vec3>> =
            (0..r.shots.len()).filter_map(|k| r.at(k as f32).map(|f| f.0)).collect();
        let fps = r.fps;
        let cloth = self.cloth.as_ref().expect("it fits");
        let pieces: Vec<(String, std::ops::Range<usize>)> = cloth
            .pieces
            .iter()
            .map(|p| {
                let name = self.doc.pattern(p.pattern).map_or("piece".to_string(), |x| x.name.clone());
                (name, p.first_triangle as usize..(p.first_triangle + p.triangle_count) as usize)
            })
            .collect();
        let file = |name: String, data: Vec<u8>| {
            Json::obj().with("name", Json::str(name)).with("data", Json::str(cc_core::base64::encode(&data)))
        };
        let mesh = |k: usize| formats::cache::obj(&frames[k], &pieces, &cloth.triangles).into_bytes();
        let files: Vec<Json> = match how {
            "obj-sequence" => {
                (0..frames.len()).map(|k| file(format!("garment_{:04}.obj", k + 1), mesh(k))).collect()
            }
            "mdd" => vec![
                file("garment.obj".into(), mesh(0)),
                file("garment.mdd".into(), formats::cache::mdd(&frames, fps)),
            ],
            _ => vec![
                file("garment.obj".into(), mesh(0)),
                file("garment.pc2".into(), formats::cache::pc2(&frames)),
            ],
        };
        Ok(Json::obj()
            .with("files", Json::Arr(files))
            .with("extension", Json::str("zip"))
            .with("frames", frames.len().into()))
    }

    pub(super) fn query_formats(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "export.fbx" => (|| {
                let (parts, pictures) = self.scene_parts(a, true)?;
                let readable = a.flag("text")?.unwrap_or(false);
                let bytes = formats::fbx::write(&self.doc.name, &parts, &pictures, readable);
                Self::files(("garment.fbx".into(), bytes), &pictures, "fbx")
            })(),
            "export.usd" => (|| {
                let (parts, pictures) = self.scene_parts(a, true)?;
                let text = formats::usd::write(&self.doc.name, &parts, &pictures);
                Self::files(("garment.usda".into(), text.into_bytes()), &pictures, "usda")
            })(),
            "export.animation" => self.export_animation(a),
            _ => return None,
        })
    }
}
