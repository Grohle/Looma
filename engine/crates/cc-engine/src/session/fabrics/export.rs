//! The garment for other programs with everything it is dressed in: its pictures laid on it, and graphics
//! and prints as sheets a hair above the cloth. Fabrics alone too, out to glTF and in.

use super::{refused, text_fields, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::mesh3d::{self, Part, Picture};
use crate::render::Material;
use crate::session::seeing::Run;
use cc_core::doc::{Fabric, Id};
use cc_core::json::Json;
use cc_core::material::{apply, Affine, Slot};
use cc_core::math::{v2, v3, Vec2, Vec3};
use cc_sim::surface::Surface;

/// Between the cloth and what is printed on it, and between one print and the next, in millimetres.
const ABOVE: f32 = 0.15;

/// The pictures that were needed so far.
#[derive(Default)]
struct Album(Vec<Picture>);

impl Session {
    fn picture(&mut self, album: &mut Album, m: &Material, sheet: usize) -> Option<usize> {
        let key = &m.sheets[sheet].as_ref()?.key;
        if let Some(at) = album.0.iter().position(|p| p.key == *key) {
            return Some(at);
        }
        let p = self.textures.sheet(&self.doc.artwork, key)?;
        let clear = p.has_alpha();
        let png = if clear {
            crate::png::encode(p.width, p.height, 4, &p.rgba)
        } else {
            crate::png::encode(p.width, p.height, 3, &crate::render::opaque(&p.rgba))
        };
        let name = format!("picture{}.png", album.0.len() + 1);
        album.0.push(Picture { key: key.clone(), name, png, size: [p.width, p.height], clear });
        Some(album.0.len() - 1)
    }

    fn give(&mut self, album: &mut Album, part: &mut Part, m: &Material) {
        part.pictures = [0, 1, 2].map(|k| self.picture(album, m, k));
        part.clear = part.pictures[0].is_some_and(|i| album.0[i].clear);
        part.color = m.warp;
        part.roughness = m.roughness;
        part.metalness = if m.kind == crate::render::METAL { 1.0 } else { m.metalness };
        // Glass keeps back little; other programs know it by its opacity.
        part.opacity =
            if m.kind == crate::render::GLASS { m.opacity * (0.1 + 0.9 * m.amounts[0]) } else { m.opacity };
        part.emission = m.emission;
    }

    /// Everything there is to write, as `mesh3d::parts`, dressed. Without `textures`, only with its colours.
    pub(in crate::session) fn dressed_parts(
        &mut self,
        body: Option<&Surface>,
        thick: bool,
        textures: bool,
    ) -> Result<(Vec<Part>, Vec<Picture>), CommandError> {
        let props = self.prop_surfaces();
        let cloth = self.cloth.as_ref().ok_or_else(|| refused("there is nothing to export"))?;
        let mut parts = mesh3d::parts(&self.doc, cloth, body, &props, false);
        let flat = cloth.flat.clone();
        let pieces = cloth.pieces.clone();
        let mut album = Album::default();
        let mut over = Vec::new();
        for (piece, part) in pieces.iter().zip(parts.iter_mut()) {
            let run = Run {
                pattern: piece.pattern,
                fabric: piece.fabric,
                first_triangle: 0,
                triangles: 0,
                parts: [u32::MAX; 2],
            };
            let thickness = self.doc.fabric(piece.fabric).map_or(0.4, |f| f.thickness);
            let on = &flat[piece.first_point as usize..(piece.first_point + piece.point_count) as usize];
            if textures {
                let worn = self.worn(&run, false);
                let m = &worn.sides[0];
                self.give(&mut album, part, m);
                if part.pictures != [None; 3] {
                    part.uv = on.iter().map(|&p| apply(&m.onto, p)).collect();
                }
                let (mut front, mut back) = (0.0, 0.0);
                for (k, d) in worn.decals.iter().enumerate() {
                    let height = if d.back { &mut back } else { &mut front };
                    *height += ABOVE;
                    let half = if thick { thickness * 0.5 } else { 0.0 };
                    let lift = (*height + d.lift + half) * if d.back { -1.0 } else { 1.0 };
                    let free = [d.tile[0], d.tile[1]];
                    let mut sheet = laid(part, on, &d.material.onto, d.frame, free, lift);
                    if sheet.triangles.is_empty() {
                        continue;
                    }
                    if d.back {
                        sheet.triangles.iter_mut().for_each(|t| t.swap(1, 2));
                        sheet.normals.iter_mut().for_each(|n| *n = -*n);
                    }
                    let name = format!("{} {}", part.name, k + 1);
                    (sheet.name, sheet.material) = (name.clone(), name);
                    self.give(&mut album, &mut sheet, &d.material);
                    sheet.printed = true;
                    over.push(sheet);
                }
            }
            if thick {
                mesh3d::thicken(part, thickness);
            }
        }
        let at = pieces.len();
        parts.splice(at..at, over);
        Ok((parts, album.0))
    }

    /// The garment as an OBJ file with its materials and pictures.
    pub(super) fn export_obj_set(&mut self, a: &Args<'_>) -> CommandResult {
        self.ensure_cloth()?;
        let body =
            if a.flag("avatar")?.unwrap_or(false) { Some(self.ensure_body().mesh.clone()) } else { None };
        let (mut parts, mut pictures) =
            self.dressed_parts(body.as_ref(), a.flag("thick")?.unwrap_or(false), true)?;
        // Only the pieces asked for, with what is printed on them.
        let only = a.ids("patterns", 2000)?;
        if !only.is_empty() {
            parts.retain(|p| p.pattern.is_none_or(|id| only.contains(&id)));
            if !parts.iter().any(|p| p.cloth) {
                return Err(refused("none of those pieces is in the cloth"));
            }
        }
        if a.flag("one_sheet")?.unwrap_or(false) {
            let size = a.integer("size", 256, 4096)?.unwrap_or(2048) as usize;
            pictures = self.onto_sheet(&mut parts, size);
        }
        let files = mesh3d::obj_set("garment", &parts, &pictures).into_iter().map(|(name, data)| {
            Json::obj().with("name", Json::str(name)).with("data", Json::str(cc_core::base64::encode(&data)))
        });
        Ok(Json::obj().with("files", Json::Arr(files.collect())))
    }

    // ---- fabrics alone ---------------------------------------------------------------------------

    /// A fabric, or all of them, as glTF: a square of each with its material, and how it behaves beside it.
    pub(super) fn fabric_export_gltf(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen: Vec<Fabric> = match a.id("fabric")? {
            Some(_) => vec![self.need_fabric(a)?.clone()],
            None => self.doc.fabrics.clone(),
        };
        let mut album = Album::default();
        let (mut parts, mut extras) = (Vec::new(), Vec::new());
        self.textures.forget_asked();
        for (k, f) in chosen.iter().enumerate() {
            let size = f.look.material.size;
            let (w, h) = (size.x * 0.5, size.y * 0.5);
            let still = crate::render::STILL;
            let onto = f.look.material.to_picture();
            let m = self.ready(f.color, &f.look, cc_core::artwork::Ink::Plain, (still, onto), false);
            let x = k as f32 * (size.x + 100.0);
            let mut part = Part {
                name: f.name.clone(),
                positions: [(-w, -h), (w, -h), (w, h), (-w, h)].map(|(a, b)| v3(x + a, b, 0.0)).to_vec(),
                normals: vec![v3(0.0, 0.0, 1.0); 4],
                uv: [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)].map(|(u, v)| v2(u, v)).to_vec(),
                triangles: vec![[0, 1, 2], [0, 2, 3]],
                color: f.color,
                roughness: f.look.roughness,
                // Two fabrics alike are still two.
                material: format!("{} {}", f.name, f.id),
                cloth: true,
                pattern: None,
                printed: false,
                metalness: 0.0,
                opacity: 1.0,
                emission: [0.0; 3],
                pictures: [None; 3],
                clear: false,
            };
            self.give(&mut album, &mut part, &m);
            parts.push(part);
            let own = cc_core::project::fabric_json(&Fabric { folder: None, ..f.clone() });
            extras.push(Json::obj().with("looma", own));
        }
        let title = if chosen.len() == 1 { chosen[0].name.as_str() } else { "Fabrics" };
        let bytes = mesh3d::glb_with(title, &parts, &album.0, &extras);
        Ok(Json::obj()
            .with("data", Json::str(cc_core::base64::encode(&bytes)))
            .with("extension", Json::str("glb")))
    }

    /// The materials of a glTF file as fabrics: their colours and maps and, when they were fabrics of Looma,
    /// how they behave.
    pub(super) fn fabric_import_gltf(&mut self, a: &Args<'_>) -> CommandResult {
        let bytes = cc_core::base64::decode(a.text("data")?.unwrap_or(""))
            .map_err(|e| CommandError::bad(format!("the file's data is not base64: {e}")))?;
        let wrong = |why: &str| refused(format!("the glTF file cannot be read: {why}"));
        let (json, bin) = chunks(&bytes).ok_or_else(|| wrong("it is damaged"))?;
        let root = Json::parse(json).map_err(|e| wrong(&e.to_string()))?;
        let list = |key: &str| root.get(key).and_then(Json::as_array).unwrap_or(&[]);
        let materials = list("materials");
        if materials.is_empty() {
            return Err(wrong("it has no materials"));
        }
        if materials.len() > 200 {
            return Err(wrong("it has more than 200 materials"));
        }
        let folder = a.id("folder")?;
        if let Some(id) = folder.filter(|id| !self.doc.artwork.folders.iter().any(|f| f.id == *id)) {
            return Err(CommandError::not_found("folder", id));
        }
        // The file of an image, by the texture that names it.
        let file = |texture: &Json| -> Option<(String, Vec<u8>)> {
            let index = |j: &Json, key: &str| j.get(key).and_then(Json::as_u32).map(|i| i as usize);
            let source = index(list("textures").get(index(texture, "index")?)?, "source")?;
            let image = list("images").get(source)?;
            let name = image.get("name").and_then(Json::as_str).unwrap_or("picture").to_string();
            if let Some(uri) = image.get("uri").and_then(Json::as_str) {
                let (_, data) = uri.split_once(";base64,")?;
                return Some((name, cc_core::base64::decode(data).ok()?));
            }
            let view = list("bufferViews").get(index(image, "bufferView")?)?;
            let from = index(view, "byteOffset").unwrap_or(0);
            Some((name, bin.get(from..from.checked_add(index(view, "byteLength")?)?)?.to_vec()))
        };
        let mut made = Vec::new();
        for m in materials {
            let id = self.doc.new_id();
            let title = m.get("name").and_then(Json::as_str).unwrap_or("Fabric");
            let own = m.get("extras").and_then(|e| e.get("looma"));
            // Its pictures are those of the file: the ids inside are of another project.
            let mut f = own
                .and_then(|o| {
                    let mut o = o.clone();
                    for key in ["material", "back", "edge"] {
                        o.set(key, Json::Null);
                    }
                    cc_core::project::read_fabrics(&Json::obj().with("fabrics", Json::Arr(vec![o]))).ok()
                })
                .and_then(|(mut list, _)| list.pop())
                .unwrap_or_else(|| Fabric::new(0, &cc_core::project::clean_name(title)));
            (f.id, f.folder) = (id, folder);
            let none = Json::obj();
            let pbr = m.get("pbrMetallicRoughness").unwrap_or(&none);
            let share = |j: &Json, key: &str| j.get(key).and_then(Json::as_f32).map(|v| v.clamp(0.0, 1.0));
            if let Some(c) = pbr.get("baseColorFactor").and_then(Json::as_array).filter(|c| c.len() == 4) {
                let c: Vec<f32> = c.iter().map(|v| v.as_f32().unwrap_or(1.0).clamp(0.0, 1.0)).collect();
                let srgb =
                    |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                f.color = [0, 1, 2].map(|k| (srgb(c[k]) * 255.0).round() / 255.0);
                f.look.material.opacity = c[3];
            } else if own.is_none() {
                f.color = [1.0; 3];
            }
            if own.is_none() {
                (f.look.weave, f.look.depth, f.look.fuzz) = (cc_core::doc::Weave::Smooth, 0.0, 0.0);
            }
            f.look.roughness = share(pbr, "roughnessFactor").unwrap_or(1.0);
            let metal = share(pbr, "metallicFactor").unwrap_or(1.0);
            f.look.material.metalness = metal;
            let place = |s: &mut Session,
                         f: &mut Fabric,
                         t: Option<&Json>,
                         slots: &[Slot]|
             -> Result<(), CommandError> {
                let Some((name, data)) = t.and_then(&file) else { return Ok(()) };
                let image = s.keep_image(&name, data)?;
                for slot in slots {
                    f.look.material.maps[*slot as usize] = Some(image);
                }
                Ok(())
            };
            place(self, &mut f, pbr.get("baseColorTexture"), &[Slot::Color])?;
            place(self, &mut f, m.get("normalTexture"), &[Slot::Normal])?;
            if f.look.material.map(Slot::Normal).is_some() {
                let scale = m.get("normalTexture").and_then(|n| n.get("scale")).and_then(Json::as_f32);
                f.look.material.relief = scale.unwrap_or(1.0).clamp(0.0, 4.0);
            }
            // One picture has both, in green and in blue: each becomes a map of its own.
            if let Some((name, data)) = pbr.get("metallicRoughnessTexture").and_then(&file) {
                let both = cc_core::image::decode(&data).map_err(refused)?.pixels;
                for (slot, k, word) in [(Slot::Roughness, 1, "roughness"), (Slot::Metalness, 2, "metalness")]
                {
                    if slot == Slot::Metalness && metal == 0.0 {
                        continue;
                    }
                    let mut one = both.clone();
                    one.rgba
                        .chunks_exact_mut(4)
                        .for_each(|p| *p.first_chunk_mut::<4>().expect("four") = [p[k], p[k], p[k], 255]);
                    let image = self.keep_pixels(&format!("{name}_{word}.png"), &one)?;
                    f.look.material.maps[slot as usize] = Some(image);
                }
            }
            let picture =
                f.look.material.maps.iter().flatten().next().and_then(|i| self.doc.artwork.image(*i));
            if let Some(i) = picture {
                f.look.material.size = own.and_then(size_of).unwrap_or(i.size_mm());
            }
            self.doc.fabrics.push(f);
            self.tell_roll(id);
            made.push(id);
        }
        Ok(Json::obj().with("fabrics", Json::Arr(made.into_iter().map(|i: Id| i.into()).collect())))
    }
}

/// How large the pictures of a fabric of Looma were.
fn size_of(fabric: &Json) -> Option<Vec2> {
    let [w, h] = text_fields(fabric.get("material")?.get("size")?)?;
    Some(v2(w, h))
}

/// The JSON and the bytes of a glTF file, binary or not.
fn chunks(bytes: &[u8]) -> Option<(&str, &[u8])> {
    if !bytes.starts_with(b"glTF") {
        return Some((std::str::from_utf8(bytes).ok()?, &[]));
    }
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
    let json = bytes.get(20..20usize.checked_add(word(12)?)?)?;
    let at = 20 + word(12)?;
    let bin = match word(at) {
        Some(length) => bytes.get(at + 8..(at + 8).checked_add(length)?)?,
        None => &[],
    };
    Some((std::str::from_utf8(json).ok()?, bin))
}

/// The part of a piece that is under a picture, cut along its frame, off the cloth by `lift`.
fn laid(part: &Part, flat: &[Vec2], onto: &Affine, frame: [f32; 4], free: [bool; 2], lift: f32) -> Part {
    #[derive(Clone, Copy)]
    struct Corner {
        p: Vec3,
        n: Vec3,
        uv: Vec2,
    }
    let mix = |a: Corner, b: Corner, t: f32| Corner {
        p: a.p.lerp(b.p, t),
        n: a.n.lerp(b.n, t),
        uv: a.uv.lerp(b.uv, t),
    };
    let mut out = Part {
        name: String::new(),
        positions: Vec::new(),
        normals: Vec::new(),
        uv: Vec::new(),
        triangles: Vec::new(),
        color: part.color,
        roughness: part.roughness,
        material: String::new(),
        cloth: true,
        pattern: part.pattern,
        printed: true,
        metalness: 0.0,
        opacity: 1.0,
        emission: [0.0; 3],
        pictures: [None; 3],
        clear: false,
    };
    let [l, t, r, b] = frame;
    for tri in &part.triangles {
        let mut shape: Vec<Corner> = tri
            .iter()
            .map(|&i| {
                let i = i as usize;
                let n = part.normals[i];
                Corner { p: part.positions[i] + n * lift, n, uv: apply(onto, flat[i]) }
            })
            .collect();
        // How far inside each side of the frame a place is.
        let sides: [(bool, &dyn Fn(Vec2) -> f32); 4] = [
            (free[0], &|q| q.x - l),
            (free[0], &|q| r - q.x),
            (free[1], &|q| q.y - t),
            (free[1], &|q| b - q.y),
        ];
        for (_, inside) in sides.iter().filter(|s| !s.0) {
            let whole = std::mem::take(&mut shape);
            for (k, &c) in whole.iter().enumerate() {
                let next = whole[(k + 1) % whole.len()];
                let (d, e) = (inside(c.uv), inside(next.uv));
                if d >= 0.0 {
                    shape.push(c);
                }
                if (d >= 0.0) != (e >= 0.0) {
                    shape.push(mix(c, next, d / (d - e)));
                }
            }
        }
        if shape.len() < 3 {
            continue;
        }
        let first = out.positions.len() as u32;
        for c in &shape {
            out.positions.push(c.p);
            out.normals.push(c.n);
            out.uv.push(c.uv);
        }
        out.triangles.extend((1..shape.len() as u32 - 1).map(|k| [first, first + k, first + k + 1]));
    }
    out
}
