//! The design of a fabric as it lies on the roll: its face's picture and the prints on its face, over a
//! rectangle of cloth in millimetres, for the view that lays pieces on the roll to draw under them.
//!
//! On the roll x is across and y along, as in `Roll`. The design lies as `fabric.design` says: a corner of a
//! repeat is at (0, 0), and the cloth is larger by what it will shrink when the marker allows for it.

use super::{layout, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::textures::Recipe;
use cc_core::artwork::Ink;
use cc_core::image::Pixels;
use cc_core::json::Json;
use cc_core::material::{after, apply, onto_picture, Affine, Recolor, Slot};
use cc_core::math::{v2, Vec2};
use cc_core::trims::Face;
use std::sync::Arc;

/// The most pixels a picture of the roll may have.
const MOST: usize = 16 << 20;

/// A picture laid over the cloth: from the cloth to the picture, its colour, and how far it is from being
/// seen pixel for pixel.
struct Layer {
    texture: Arc<crate::textures::Texture>,
    onto: Affine,
    color: [f32; 3],
    level: f32,
}

impl Layer {
    fn at(&self, q: Vec2) -> [f32; 4] {
        let uv = apply(&self.onto, q);
        let c = self.texture.sample(uv.x, uv.y, self.level);
        [c[0] * self.color[0], c[1] * self.color[1], c[2] * self.color[2], c[3]]
    }
}

impl Session {
    pub(super) fn query_roll(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "fabric.roll-picture" => self.roll_picture(a),
            _ => return None,
        })
    }

    /// A PNG of the rectangle from (`x`, `y`) that is `width` across and `length` along, `size` pixels on
    /// its longer side; its top row is the far end along the roll.
    fn roll_picture(&mut self, a: &Args<'_>) -> CommandResult {
        let fabric = self.need_fabric(a)?.clone();
        let x = a.number("x", -1.0e6, 1.0e6)?.unwrap_or(0.0);
        let y = a.number("y", -1.0e6, 1.0e6)?.unwrap_or(0.0);
        let width = a.need_number("width", 1.0, 1.0e5)?;
        let length = a.need_number("length", 1.0, 1.0e6)?;
        let size = a.integer("size", 8, 8192)?.unwrap_or(1024) as f32;
        let mm = width.max(length) / size;
        let (w, h) = ((width / mm).round().max(1.0) as usize, (length / mm).round().max(1.0) as usize);
        if w * h > MOST {
            return Err(CommandError::bad("that picture would be too large; ask for fewer pixels"));
        }
        let design = self.design_of(a)?;
        let pair = |key: &str| {
            let list = design.get(key).and_then(Json::as_array);
            let n = |k: usize| list.and_then(|l| l.get(k)).and_then(Json::as_f32).unwrap_or(1.0);
            v2(n(0), n(1))
        };
        let grown = pair("grown");
        // From the roll to the cloth made up: the roll's (0, 0) is the corner of the face's picture.
        let m = fabric.look.material;
        let to_cloth: Affine = [1.0 / grown.x, 0.0, m.at.x, 0.0, 1.0 / grown.y, m.at.y];
        let then = |onto: Affine| after(&onto, &to_cloth);
        let mut layers = Vec::new();
        // Laid once over the sheet for textures, the face's picture has no place on the roll.
        if m.map(Slot::Color).is_some() && m.unified.is_none() {
            // A picture whose own colour was exchanged already has the new one.
            let tint = if m.recolor == Recolor::Switch { [1.0; 3] } else { fabric.color };
            let recipe = Recipe::Color(m, fabric.color, Ink::Plain);
            layers.extend(self.layer(recipe, then(m.to_picture()), tint, m.size, mm));
        }
        let face = layers.len();
        let prints: Vec<_> = self
            .doc
            .artwork
            .prints
            .iter()
            .filter(|p| p.fabric == fabric.id && p.face != Face::Back)
            .cloned()
            .collect();
        for p in prints {
            let ((pw, ph), _) = layout(&p);
            let pm = &p.material;
            let onto = then(onto_picture(v2(pw, ph), pm.at + p.shift, pm.angle, pm.flip));
            let color = p.color;
            layers.extend(self.layer(Recipe::Print(Box::new(p)), onto, color, v2(pw, ph), mm));
        }
        let mut picture = Pixels::new(w as u32, h as u32, [0, 0, 0, 255]);
        for j in 0..h {
            let along = y + length - (j as f32 + 0.5) * length / h as f32;
            for i in 0..w {
                let q = v2(x + (i as f32 + 0.5) * width / w as f32, along);
                let mut c = fabric.color;
                for (k, layer) in layers.iter().enumerate() {
                    let s = layer.at(q);
                    // The face is the cloth itself; a print lies on it where it is not clear.
                    let over = if k < face { 1.0 } else { s[3] };
                    c = [0, 1, 2].map(|n| c[n] + (s[n] - c[n]) * over);
                }
                let at = (j * w + i) * 4;
                for (to, v) in picture.rgba[at..at + 3].iter_mut().zip(c) {
                    *to = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        }
        let png = crate::png::encode(picture.width, picture.height, 4, &picture.rgba);
        Ok(Json::obj()
            .with("data", Json::str(cc_core::base64::encode(&png)))
            .with("width", (w as u32).into())
            .with("height", (h as u32).into())
            // Across and along: a pixel is square but for rounding.
            .with("mmPerPixel", Json::Arr(vec![(width / w as f32).into(), (length / h as f32).into()]))
            .with("repeat", design.get("repeat").cloned().unwrap_or(Json::Null)))
    }

    /// A picture of the document ready to be laid over the cloth, if it has one.
    fn layer(
        &mut self,
        recipe: Recipe,
        onto: Affine,
        color: [f32; 3],
        repeat: Vec2,
        mm: f32,
    ) -> Option<Layer> {
        let key = self.textures.ask(&self.doc.artwork, recipe)?;
        let texture = self.textures.texture(&self.doc.artwork, &key)?;
        let pixels = &texture.levels[0];
        // How many of its pixels fall in one of ours.
        let seen =
            (pixels.width as f32 / repeat.x.max(0.01)).max(pixels.height as f32 / repeat.y.max(0.01)) * mm;
        Some(Layer { texture, onto, color, level: seen.max(1.0).log2() })
    }
}
