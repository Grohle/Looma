//! Pictures of the project, and what a fabric is made of: the material and the maps of each side.

use super::{color, ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::textures::light;
use cc_core::artwork::{Image, MAX_IMAGES, MAX_TOTAL};
use cc_core::doc::{Id, Look, Side, Weave};
use cc_core::image::Pixels;
use cc_core::json::Json;
use cc_core::material::{Kind, Material, Recolor, Slot, Wash, SIZE};
use cc_core::math::v2;
use std::sync::Arc;

/// The sides of a fabric.
pub const SIDES: &[&str] = &["front", "back", "edge"];

/// How the parts of a set of maps are called at the end of their file names, by slot.
const ENDINGS: [(Slot, &[&str]); 6] = [
    (Slot::Color, &["base", "basecolor", "color", "colour", "col", "diffuse", "diff", "albedo", "alb"]),
    (Slot::Normal, &["normal", "normalmap", "nrm", "norm", "nor"]),
    (Slot::Roughness, &["roughness", "rough", "rgh"]),
    (Slot::Metalness, &["metalness", "metallic", "metal", "mtl"]),
    (Slot::Opacity, &["opacity", "opa", "alpha", "alp", "mask", "transparency"]),
    (Slot::Height, &["height", "heightmap", "displacement", "disp", "displace", "dis"]),
];

/// Which map a file is by the end of its name, as in `Denim_NRM.png`.
pub fn slot_of(name: &str) -> Option<Slot> {
    let stem = name.rsplit_once('.').map_or(name, |n| n.0);
    let (_, end) = stem.rsplit_once('_')?;
    let end = end.to_ascii_lowercase();
    ENDINGS.iter().find(|(_, names)| names.contains(&end.as_str())).map(|(s, _)| *s)
}

impl Session {
    pub(super) fn edit_looks(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "image.add" => self.image_add(a),
            "image.replace" => self.image_replace(a),
            "image.rename" => self.image_rename(a),
            "image.delete" => self.image_delete(a),
            "image.clean" => self.image_clean(),
            "fabric.set-material" => self.set_material(a),
            "fabric.set-map" => self.set_map(a),
            "fabric.set-maps" => self.set_maps(a),
            "fabric.set-texture" => self.set_texture(a),
            "fabric.set-side" => self.set_side(a),
            "fabric.swap-sides" => self.swap_sides(a),
            "fabric.generate-maps" => self.generate_maps(a),
            _ => return None,
        })
    }

    // ---- pictures ----------------------------------------------------------------------------

    /// Keeps a picture in the project, once: the same file again is the one that is there.
    pub(super) fn keep_image(&mut self, name: &str, data: Vec<u8>) -> Result<Id, CommandError> {
        if let Some(same) = self.doc.artwork.images.iter().find(|i| *i.data == *data) {
            return Ok(same.id);
        }
        let images = &self.doc.artwork.images;
        if images.len() >= MAX_IMAGES {
            return Err(refused(format!(
                "the project already has {MAX_IMAGES} pictures, which is all it can hold"
            )));
        }
        if images.iter().map(|i| i.data.len()).sum::<usize>() + data.len() > MAX_TOTAL {
            return Err(refused(format!("the pictures of a project may take {} MB in all", MAX_TOTAL >> 20)));
        }
        let data: Arc<[u8]> = data.into();
        let (image, pixels) = Image::of(0, name, data).map_err(refused)?;
        let id = self.doc.new_id();
        let image = Image { id, ..image };
        self.textures.remember(&image, pixels);
        self.doc.artwork.images.push(image);
        Ok(id)
    }

    /// Keeps a picture that was made here.
    pub(super) fn keep_pixels(&mut self, name: &str, p: &Pixels) -> Result<Id, CommandError> {
        let file = if p.has_alpha() {
            crate::png::encode(p.width, p.height, 4, &p.rgba)
        } else {
            crate::png::encode(p.width, p.height, 3, &crate::render::opaque(&p.rgba))
        };
        self.keep_image(name, file)
    }

    fn image_bytes(a: &Args<'_>) -> Result<Vec<u8>, CommandError> {
        cc_core::base64::decode(a.text("data")?.unwrap_or(""))
            .map_err(|e| CommandError::bad(format!("the picture's data is not base64: {e}")))
    }

    pub(super) fn need_image(&self, id: Id) -> Result<&Image, CommandError> {
        self.doc.artwork.image(id).ok_or_else(|| CommandError::not_found("picture", id))
    }

    fn image_add(&mut self, a: &Args<'_>) -> CommandResult {
        let name = a.text("name")?.unwrap_or("picture");
        let id = self.keep_image(name, Self::image_bytes(a)?)?;
        let image = self.need_image(id)?;
        Ok(Json::obj()
            .with("image", id.into())
            .with("width", image.width.into())
            .with("height", image.height.into())
            .with("size", super::pair(image.size_mm()))
            .with("slot", slot_of(&image.name).map_or(Json::Null, |s| Json::str(s.key()))))
    }

    /// Another file in the place of a picture, wherever it is shown.
    fn image_replace(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("image")?;
        let old = self.need_image(id)?.clone();
        let name = a.text("name")?.unwrap_or(&old.name).to_string();
        let (image, pixels) = Image::of(id, &name, Self::image_bytes(a)?.into()).map_err(refused)?;
        let others: usize = self.doc.artwork.images.iter().filter(|i| i.id != id).map(|i| i.data.len()).sum();
        if others + image.data.len() > MAX_TOTAL {
            return Err(refused(format!("the pictures of a project may take {} MB in all", MAX_TOTAL >> 20)));
        }
        self.textures.remember(&image, pixels);
        if let Some(to) = self.doc.artwork.images.iter_mut().find(|i| i.id == id) {
            *to = image;
        }
        ok()
    }

    fn image_rename(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("image")?;
        let name = cc_core::project::clean_name(a.text("name")?.unwrap_or(""));
        let image = self.doc.artwork.images.iter_mut().find(|i| i.id == id);
        image.ok_or_else(|| CommandError::not_found("picture", id))?.name = name;
        ok()
    }

    fn image_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("image")?;
        self.need_image(id)?;
        let shown = self.doc.artwork.is_used(id, &self.doc.fabrics)
            || self.doc.production.colorways.iter().flat_map(|c| &c.looks).any(|l| {
                l.look.iter().chain(l.sides.iter().flatten().map(|s| &s.look)).any(|k| k.material.uses(id))
            });
        if shown {
            return Err(refused("something still shows this picture; take it off there first"));
        }
        self.doc.artwork.images.retain(|i| i.id != id);
        ok()
    }

    /// Takes the pictures nothing shows out of the project.
    fn image_clean(&mut self) -> CommandResult {
        let before = self.doc.artwork.images.len();
        for id in self.doc.artwork.images.iter().map(|i| i.id).collect::<Vec<_>>() {
            let args = Json::obj().with("image", id.into());
            let spec = crate::registry::find("image.delete").expect("it is in the list");
            let _ = self.image_delete(&Args::new(spec, &args)?);
        }
        Ok(Json::obj().with("removed", (before - self.doc.artwork.images.len()).into()))
    }

    // ---- materials ---------------------------------------------------------------------------

    /// The look of the side a command names, which must have one of its own.
    pub(super) fn side_mut(&mut self, a: &Args<'_>) -> Result<(&mut [f32; 3], &mut Look), CommandError> {
        let side = SIDES.iter().position(|s| Some(*s) == a.choice("side").ok().flatten()).unwrap_or(0);
        let f = self.need_fabric(a)?;
        if side == 0 {
            return Ok((&mut f.color, &mut f.look));
        }
        let own = f.sides[side - 1].as_mut();
        let own =
            own.ok_or_else(|| refused("that side looks like the front; give it a look of its own first"))?;
        Ok((&mut own.color, &mut own.look))
    }

    fn set_material(&mut self, a: &Args<'_>) -> CommandResult {
        let (_, look) = self.side_mut(a)?;
        edit_material(&mut look.material, a, false)?;
        ok()
    }

    /// Puts a picture on a side of a fabric, as one of its maps, or takes it off.
    fn set_map(&mut self, a: &Args<'_>) -> CommandResult {
        let slot = a.choice("slot")?.and_then(Slot::from_key).unwrap_or(Slot::Color);
        let image = a.id("image")?;
        let size = image.map(|id| self.need_image(id).map(Image::size_mm)).transpose()?;
        let (color, look) = self.side_mut(a)?;
        let m = &mut look.material;
        let first = m.maps == [None; cc_core::material::SLOTS];
        let before = m.maps[slot as usize];
        m.maps[slot as usize] = image;
        if let Some(size) = size {
            if first || (slot == Slot::Color && before.is_none()) {
                m.size = size;
            }
            match slot {
                // On white the picture has its own colours.
                Slot::Color if before.is_none() => *color = [1.0; 3],
                Slot::Normal if m.relief == 0.0 => m.relief = 1.0,
                Slot::Roughness if before.is_none() => look.roughness = 1.0,
                Slot::Metalness if m.metalness == 0.0 => m.metalness = 1.0,
                Slot::Height if m.height == 0.0 => m.height = 0.3,
                _ => {}
            }
        }
        let fabric = a.need_id("fabric")?;
        if slot == Slot::Color && a.choice("side")?.is_none_or(|s| s == "front") {
            self.tell_roll(fabric);
        }
        ok()
    }

    /// Puts several pictures on a fabric at once, each as the map its name says.
    fn set_maps(&mut self, a: &Args<'_>) -> CommandResult {
        let images = a.ids("images", MAX_IMAGES)?;
        let fabric = a.need_id("fabric")?;
        let side = a.choice("side")?;
        let mut known = Vec::new();
        for id in images {
            let slot = slot_of(&self.need_image(id)?.name).unwrap_or(Slot::Color);
            if known.iter().any(|(s, _)| *s == slot) {
                return Err(refused(format!(
                    "two of the pictures are its {} map by their names",
                    slot.key()
                )));
            }
            known.push((slot, id));
        }
        // The colour says how large the set is.
        known.sort_by_key(|(s, _)| *s as usize);
        let spec = crate::registry::find("fabric.set-map").expect("it is in the list");
        for (slot, id) in &known {
            let mut args = Json::obj()
                .with("fabric", fabric.into())
                .with("slot", Json::str(slot.key()))
                .with("image", (*id).into());
            if let Some(side) = side {
                args.set("side", Json::str(side));
            }
            self.set_map(&Args::new(spec, &args)?)?;
        }
        Ok(Json::obj().with("maps", Json::Arr(known.iter().map(|(s, _)| Json::str(s.key())).collect())))
    }

    /// How large the pictures of a fabric are on the cloth, and how they lie.
    fn set_texture(&mut self, a: &Args<'_>) -> CommandResult {
        let fabric = a.need_id("fabric")?;
        let (_, look) = self.side_mut(a)?;
        edit_size(&mut look.material, a)?;
        edit_lay(&mut look.material, a)?;
        edit_mapping(&mut look.material, a)?;
        self.tell_roll(fabric);
        ok()
    }

    /// Gives the back or the cut edge a look of its own, changes it, or takes it away.
    fn set_side(&mut self, a: &Args<'_>) -> CommandResult {
        let side = a.choice("side")?.unwrap_or("back");
        let k = SIDES.iter().position(|s| *s == side).unwrap_or(1);
        let own = a.flag("own")?;
        let same = a.flag("same_color")?;
        let (color, weft) = (color(a, "color")?, color(a, "weft_color")?);
        let weave = a.choice("weave")?.and_then(Weave::from_key);
        let share = |n: &str| a.number(n, 0.0, 1.0);
        let (depth, fuzz, roughness) = (share("depth")?, share("fuzz")?, share("roughness")?);
        let f = self.need_fabric(a)?;
        if k == 0 {
            return Err(refused("the front is what the other sides look like"));
        }
        if own == Some(false) {
            f.sides[k - 1] = None;
            return ok();
        }
        let start = Side { color: f.color, same_color: false, look: f.look };
        let s = f.sides[k - 1].get_or_insert(start);
        s.same_color = same.unwrap_or(s.same_color);
        s.color = color.unwrap_or(s.color);
        s.look = Look {
            weave: weave.unwrap_or(s.look.weave),
            weft_color: weft.unwrap_or(s.look.weft_color),
            depth: depth.unwrap_or(s.look.depth),
            fuzz: fuzz.unwrap_or(s.look.fuzz),
            roughness: roughness.unwrap_or(s.look.roughness),
            ..s.look
        };
        ok()
    }

    fn swap_sides(&mut self, a: &Args<'_>) -> CommandResult {
        let f = self.need_fabric(a)?;
        let back = f.sides[0]
            .ok_or_else(|| refused("the back looks like the front: there is nothing to exchange"))?;
        f.sides[0] = Some(Side { color: f.color, same_color: false, look: f.look });
        f.color = if back.same_color { f.color } else { back.color };
        f.look = back.look;
        let id = f.id;
        self.tell_roll(id);
        ok()
    }

    /// Makes the other maps of a side from its colour picture.
    fn generate_maps(&mut self, a: &Args<'_>) -> CommandResult {
        let only = a.choice("slot")?.and_then(Slot::from_key);
        let m = self.side_mut(a)?.1.material;
        let of = m.map(Slot::Color).ok_or_else(|| refused("there is no colour picture to make them from"))?;
        let name = self.need_image(of)?.name.clone();
        let stem = name.rsplit_once('.').map_or(name.as_str(), |n| n.0).to_string();
        let stem = if slot_of(&name).is_some() {
            stem.rsplit_once('_').map_or(stem.as_str(), |n| n.0)
        } else {
            &stem
        };
        let art = &self.doc.artwork;
        let picture =
            self.textures.pixels(art, Some(of)).ok_or_else(|| refused("the picture cannot be read"))?;
        // Without one named: the three that say something about any cloth, and its holes if it has any.
        let wanted: Vec<Slot> = match only {
            Some(Slot::Color | Slot::Wash) => return Err(refused("that one is not made from the colours")),
            Some(slot) => vec![slot],
            None if picture.has_alpha() => vec![Slot::Normal, Slot::Roughness, Slot::Height, Slot::Opacity],
            None => vec![Slot::Normal, Slot::Roughness, Slot::Height],
        };
        let spec = crate::registry::find("fabric.set-map").expect("it is in the list");
        let mut made = Vec::new();
        for slot in wanted {
            let end = ENDINGS.iter().find(|e| e.0 == slot).map_or("map", |e| e.1[0]);
            let id = self.keep_pixels(&format!("{stem}_{end}.png"), &guess(&picture, slot))?;
            let mut args = Json::obj()
                .with("fabric", a.need_id("fabric")?.into())
                .with("slot", Json::str(slot.key()))
                .with("image", id.into());
            if let Some(side) = a.choice("side")? {
                args.set("side", Json::str(side));
            }
            self.set_map(&Args::new(spec, &args)?)?;
            made.push(Json::obj().with("slot", Json::str(slot.key())).with("image", id.into()));
        }
        Ok(Json::obj().with("maps", Json::Arr(made)))
    }
}

/// A map guessed from the colours: light is taken for high, high for worn smooth, grey and light for metal.
fn guess(p: &Pixels, slot: Slot) -> Pixels {
    let (w, h) = (p.width as i32, p.height as i32);
    let at = |x: i32, y: i32| f32::from(light(p.at(x, y))) / 255.0;
    let (mut lo, mut hi) = (1.0f32, 0.0f32);
    for px in p.rgba.chunks_exact(4) {
        let l = f32::from(light([px[0], px[1], px[2], 0])) / 255.0;
        (lo, hi) = (lo.min(l), hi.max(l));
    }
    let level = |l: f32| if hi - lo > 0.02 { (l - lo) / (hi - lo) } else { 0.5 };
    let soft = |x: i32, y: i32| {
        (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))).map(|(i, j)| at(x + i, y + j)).sum::<f32>() / 9.0
    };
    let mut out = Pixels::new(p.width, p.height, [0, 0, 0, 255]);
    for (i, px) in out.rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let grey = |v: f32| [(v.clamp(0.0, 1.0) * 255.0).round() as u8; 3];
        let c = p.at(x, y);
        let rgb = match slot {
            Slot::Normal => {
                let s =
                    [soft(x - 1, y) - soft(x + 1, y), soft(x, (y + 1) % h) - soft(x, y - 1)].map(|v| v * 2.5);
                let l = (s[0] * s[0] + s[1] * s[1] + 1.0).sqrt();
                [s[0] / l, s[1] / l, 1.0 / l].map(|v| ((v + 1.0) * 127.5).round() as u8)
            }
            Slot::Height => grey(level(soft(x, y))),
            Slot::Roughness => grey(0.95 - 0.35 * level(at(x, y))),
            Slot::Metalness => {
                let (a, b) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
                let strong = f32::from(b - a) / f32::from(b.max(1));
                grey((level(at(x, y)) - 0.5) * 2.0 * (1.0 - strong))
            }
            _ => grey(f32::from(c[3]) / 255.0),
        };
        px[..3].copy_from_slice(&rgb);
    }
    out
}

/// What the commands for fabrics, graphics and prints share. For the last two, which are `flat`, `height` is
/// the picture's own.
pub(super) fn edit_material(m: &mut Material, a: &Args<'_>, flat: bool) -> Result<(), CommandError> {
    if let Some(kind) = a.choice("kind")?.and_then(Kind::from_key).filter(|k| *k != m.kind) {
        m.kind = kind;
        (m.colors, m.amounts) = kind.usual();
    }
    let share =
        |n: &str, old: f32| -> Result<f32, CommandError> { Ok(a.number(n, 0.0, 1.0)?.unwrap_or(old)) };
    m.metalness = share("metalness", m.metalness)?;
    m.reflection = share("reflection", m.reflection)?;
    m.opacity = share("opacity", m.opacity)?;
    m.clip = share("clip", m.clip)?;
    m.specular = color(a, "specular")?.unwrap_or(m.specular);
    m.emission = color(a, "emission")?.unwrap_or(m.emission);
    m.relief = a.number("relief", 0.0, 4.0)?.unwrap_or(m.relief);
    if !flat {
        m.height = a.number("height", 0.0, 50.0)?.unwrap_or(m.height);
    }
    m.rough_map = a.number("rough_map", 0.0, 2.0)?.unwrap_or(m.rough_map);
    m.rough_invert = a.flag("rough_invert")?.unwrap_or(m.rough_invert);
    m.by_alpha = a.flag("by_alpha")?.unwrap_or(m.by_alpha);
    m.recolor = a.choice("recolor")?.and_then(Recolor::from_key).unwrap_or(m.recolor);
    m.shadow = [
        a.number("shadow_intensity", 0.0, 4.0)?.unwrap_or(m.shadow[0]),
        a.number("shadow_brightness", 0.0, 4.0)?.unwrap_or(m.shadow[1]),
    ];
    m.wash = a.choice("wash")?.and_then(Wash::from_key).unwrap_or(m.wash);
    m.wash_blend =
        a.choice("wash_blend")?.and_then(cc_core::material::WashBlend::from_key).unwrap_or(m.wash_blend);
    for (k, &(name, lo, hi, _)) in m.kind.amounts().iter().enumerate() {
        m.amounts[k] = a.number(name, lo, hi)?.unwrap_or(m.amounts[k]);
    }
    for (k, to) in m.colors.iter_mut().enumerate() {
        *to = color(a, ["color_one", "color_two", "color_three", "color_four", "color_five"][k])?
            .unwrap_or(*to);
    }
    Ok(())
}

/// How large a picture is on the cloth.
pub(super) fn edit_size(m: &mut Material, a: &Args<'_>) -> Result<(), CommandError> {
    let old = m.size;
    let scale = a.number("scale", 0.01, 100.0)?.unwrap_or(1.0);
    let (w, h) = (a.number("width", SIZE.0, SIZE.1)?, a.number("height", SIZE.0, SIZE.1)?);
    // One of the two alone takes the other along, unless told not to.
    let keep = a.flag("keep_ratio")?.unwrap_or(true);
    let size = match (w, h) {
        (Some(w), None) if keep => v2(w, old.y * w / old.x),
        (None, Some(h)) if keep => v2(old.x * h / old.y, h),
        _ => v2(w.unwrap_or(old.x), h.unwrap_or(old.y)),
    } * scale;
    m.size = v2(size.x.clamp(SIZE.0, SIZE.1), size.y.clamp(SIZE.0, SIZE.1));
    Ok(())
}

/// How it lies.
pub(super) fn edit_lay(m: &mut Material, a: &Args<'_>) -> Result<(), CommandError> {
    let turn = a.number("angle", -3600.0, 3600.0)?.unwrap_or(m.angle)
        + a.number("turn", -3600.0, 3600.0)?.unwrap_or(0.0);
    m.angle = turn.rem_euclid(360.0);
    m.at =
        v2(a.number("x", -1.0e4, 1.0e4)?.unwrap_or(m.at.x), a.number("y", -1.0e4, 1.0e4)?.unwrap_or(m.at.y));
    m.flip = [a.flag("flip_horizontal")?.unwrap_or(m.flip[0]), a.flag("flip_vertical")?.unwrap_or(m.flip[1])];
    Ok(())
}

fn edit_mapping(m: &mut Material, a: &Args<'_>) -> Result<(), CommandError> {
    if a.choice("mapping")? == Some("repeat") {
        m.unified = None;
    } else if a.choice("mapping")? == Some("unified") || m.unified.is_some() {
        let old = m.unified.unwrap_or([1.0; 2]);
        let part =
            |n: &str, old: f32| -> Result<f32, CommandError> { Ok(a.number(n, 0.01, 1.0)?.unwrap_or(old)) };
        m.unified = Some([part("repeat_u", old[0])?, part("repeat_v", old[1])?]);
    }
    Ok(())
}
