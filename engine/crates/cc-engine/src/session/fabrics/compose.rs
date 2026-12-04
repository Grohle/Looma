//! The texture editor's picture: layers of the project's pictures stacked on a canvas, each placed, turned,
//! flipped, repeated, recoloured and blended over what is under it. The layers live in the interface while
//! the editor is open; the engine makes the picture from them each time, and finds the colours of a picture
//! for the colour switch.

use super::{refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::image::Pixels;
use cc_core::json::Json;
use cc_core::project::{color_from_hex, color_to_hex};

/// How a layer is put over what is under it.
pub const BLENDS: &[&str] = &["normal", "multiply", "screen", "overlay", "darken", "lighten"];
/// The largest canvas, in pixels on a side, and the most layers.
const LARGEST: u32 = 4096;
const MAX_LAYERS: usize = 64;

/// One layer as the interface sends it.
struct Layer {
    image: u32,
    /// Its middle on the canvas and its size, in pixels; degrees counter-clockwise.
    at: [f32; 2],
    size: [f32; 2],
    angle: f32,
    flip: [bool; 2],
    blend: usize,
    /// Laid over its own colours; white leaves them.
    tint: [f32; 3],
    opacity: f32,
    /// Its own colours taken away, leaving their light.
    grey: bool,
    /// Copies of it across and down, this far apart, each row moved this much against the one before.
    repeat: Option<([f32; 2], [f32; 2])>,
    /// Over the edges of the canvas and back in from the other side, so that the canvas repeats.
    wrap: bool,
    /// Colours exchanged: from, to.
    swaps: Vec<([f32; 3], [f32; 3])>,
}

fn color_of(json: Option<&Json>, what: &str) -> Result<Option<[f32; 3]>, CommandError> {
    match json {
        None | Some(Json::Null) => Ok(None),
        Some(c) => c
            .as_str()
            .and_then(color_from_hex)
            .map(Some)
            .ok_or_else(|| CommandError::bad(format!("{what} must look like #a1b2c3"))),
    }
}

fn read_layer(j: &Json, k: usize) -> Result<Layer, CommandError> {
    let bad = |what: &str| CommandError::bad(format!("layer {}: {what}", k + 1));
    let num = |key: &str, lo: f32, hi: f32, base: f32| -> Result<f32, CommandError> {
        match j.get(key) {
            None | Some(Json::Null) => Ok(base),
            Some(v) => v
                .as_f32()
                .filter(|v| (lo..=hi).contains(v))
                .ok_or_else(|| bad(&format!("{key} is out of range ({lo} to {hi})"))),
        }
    };
    let pair = |key: &str, lo: f32, hi: f32, base: [f32; 2]| -> Result<[f32; 2], CommandError> {
        match j.get(key).and_then(Json::as_array) {
            None => Ok(base),
            Some([a, b]) => match (a.as_f32(), b.as_f32()) {
                (Some(a), Some(b)) if (lo..=hi).contains(&a) && (lo..=hi).contains(&b) => Ok([a, b]),
                _ => Err(bad(&format!("{key} is out of range ({lo} to {hi})"))),
            },
            Some(_) => Err(bad(&format!("{key} is not two numbers"))),
        }
    };
    let flag = |key: &str| j.get(key).and_then(Json::as_bool).unwrap_or(false);
    let image = j.get("image").and_then(Json::as_u32).ok_or_else(|| bad("its picture is missing"))?;
    let blend = match j.get("blend").and_then(Json::as_str) {
        None => 0,
        Some(b) => BLENDS
            .iter()
            .position(|x| *x == b)
            .ok_or_else(|| bad(&format!("'{b}' is no blend; they are {}", BLENDS.join(", "))))?,
    };
    let c = 1.0e5;
    let repeat = if flag("repeat") {
        Some((pair("space", 0.0, c, [0.0, 0.0])?, pair("offset", -c, c, [0.0, 0.0])?))
    } else {
        None
    };
    let mut swaps = Vec::new();
    if let Some(list) = j.get("swaps").and_then(Json::as_array) {
        for s in list.iter().take(16) {
            let from = color_of(s.get("from"), "a colour to change")?
                .ok_or_else(|| bad("a swap has no colour to change"))?;
            let to = color_of(s.get("to"), "a new colour")?.ok_or_else(|| bad("a swap has no new colour"))?;
            swaps.push((from, to));
        }
    }
    Ok(Layer {
        image,
        at: pair("at", -c, c, [0.0, 0.0])?,
        size: pair("size", 1.0, c, [256.0, 256.0])?,
        angle: num("angle", -3600.0, 3600.0, 0.0)?,
        flip: [flag("flip_x"), flag("flip_y")],
        blend,
        tint: color_of(j.get("color"), "its colour")?.unwrap_or([1.0; 3]),
        opacity: num("opacity", 0.0, 1.0, 1.0)?,
        grey: flag("grey"),
        repeat,
        wrap: flag("wrap"),
        swaps,
    })
}

/// Colour 0 to 1 and opacity of a picture at a place (0 to 1 across and down), blended from four pixels.
fn sample(p: &Pixels, u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u * p.width as f32 - 0.5, v * p.height as f32 - 0.5);
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ix, iy) = (ix as i32, iy as i32);
    let at = |dx: i32, dy: i32| {
        let (cx, cy) = ((ix + dx).clamp(0, p.width as i32 - 1), (iy + dy).clamp(0, p.height as i32 - 1));
        p.at(cx, cy).map(|c| f32::from(c) / 255.0)
    };
    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    std::array::from_fn(|k| {
        (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy
    })
}

fn blend(mode: usize, under: f32, over: f32) -> f32 {
    match mode {
        1 => under * over,
        2 => 1.0 - (1.0 - under) * (1.0 - over),
        3 if under < 0.5 => 2.0 * under * over,
        3 => 1.0 - 2.0 * (1.0 - under) * (1.0 - over),
        4 => under.min(over),
        5 => under.max(over),
        _ => over,
    }
}

fn light(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

impl Session {
    pub(super) fn query_compose(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "texture.compose" => self.compose(a),
            "texture.colors" => self.picture_colors(a),
            _ => return None,
        })
    }

    fn compose(&mut self, a: &Args<'_>) -> CommandResult {
        let w = a.integer("width", 1, i64::from(LARGEST))?.unwrap_or(1024) as u32;
        let h = a.integer("height", 1, i64::from(LARGEST))?.unwrap_or(1024) as u32;
        let background = super::color(a, "background")?;
        let list = Json::parse(a.text("layers")?.unwrap_or("[]"))
            .map_err(|e| CommandError::bad(format!("the layers are not JSON ({e})")))?;
        let list = list.as_array().ok_or_else(|| CommandError::bad("the layers must be a list"))?;
        if list.len() > MAX_LAYERS {
            return Err(refused(format!("a texture holds at most {MAX_LAYERS} layers")));
        }
        let layers: Vec<Layer> =
            list.iter().enumerate().map(|(k, j)| read_layer(j, k)).collect::<Result<_, _>>()?;
        let mut pictures = Vec::with_capacity(layers.len());
        for l in &layers {
            self.need_image(l.image)?;
            pictures.push(
                self.textures
                    .pixels(&self.doc.artwork, Some(l.image))
                    .ok_or_else(|| refused("a picture cannot be read"))?,
            );
        }
        // Straight colour and opacity, 0 to 1.
        let mut canvas: Vec<[f32; 4]> = match background {
            Some(c) => vec![[c[0], c[1], c[2], 1.0]; (w * h) as usize],
            None => vec![[0.0; 4]; (w * h) as usize],
        };
        for (l, pic) in layers.iter().zip(&pictures) {
            let (s, c) = (-l.angle).to_radians().sin_cos();
            let cell = l.repeat.map(|(space, _)| [l.size[0] + space[0], l.size[1] + space[1]]);
            for py in 0..h {
                for px in 0..w {
                    let (mut x, mut y) = (px as f32 + 0.5 - l.at[0], py as f32 + 0.5 - l.at[1]);
                    if l.wrap {
                        // The nearest copy of this point across the canvas's own repeat.
                        x = (x + w as f32 * 0.5).rem_euclid(w as f32) - w as f32 * 0.5;
                        y = (y + h as f32 * 0.5).rem_euclid(h as f32) - h as f32 * 0.5;
                    }
                    // Into the layer, which turns about its middle; rows run down.
                    let (mut u, mut v) = (x * c + y * s, -x * s + y * c);
                    if let (Some(cell), Some((_, offset))) = (cell, l.repeat) {
                        let row = ((v + l.size[1] * 0.5) / cell[1]).floor();
                        u -= offset[0] * row;
                        let col = ((u + l.size[0] * 0.5) / cell[0]).floor();
                        v -= offset[1] * col;
                        u = (u + l.size[0] * 0.5).rem_euclid(cell[0]) - l.size[0] * 0.5;
                        v = (v + l.size[1] * 0.5).rem_euclid(cell[1]) - l.size[1] * 0.5;
                    }
                    let (mut fu, mut fv) = (u / l.size[0] + 0.5, v / l.size[1] + 0.5);
                    if !(0.0..1.0).contains(&fu) || !(0.0..1.0).contains(&fv) {
                        continue;
                    }
                    if l.flip[0] {
                        fu = 1.0 - fu;
                    }
                    if l.flip[1] {
                        fv = 1.0 - fv;
                    }
                    let p = sample(pic, fu, fv);
                    let mut col = [p[0], p[1], p[2]];
                    if !l.swaps.is_empty() {
                        // The nearest of the colours chosen to change, moved to its new one with its shading.
                        let near = l
                            .swaps
                            .iter()
                            .map(|(from, to)| {
                                ((0..3).map(|k| (col[k] - from[k]).powi(2)).sum::<f32>(), from, to)
                            })
                            .min_by(|a, b| a.0.total_cmp(&b.0));
                        if let Some((d, from, to)) = near {
                            if d < 0.06 {
                                col = std::array::from_fn(|k| (col[k] + to[k] - from[k]).clamp(0.0, 1.0));
                            }
                        }
                    }
                    if l.grey {
                        col = [light(col); 3];
                    }
                    let col: [f32; 3] = std::array::from_fn(|k| col[k] * l.tint[k]);
                    let alpha = p[3] * l.opacity;
                    if alpha <= 0.0 {
                        continue;
                    }
                    let under = &mut canvas[(py * w + px) as usize];
                    let mixed: [f32; 3] = std::array::from_fn(|k| blend(l.blend, under[k], col[k]));
                    // Where nothing is under it, it is itself.
                    let top: [f32; 3] =
                        std::array::from_fn(|k| mixed[k] * under[3] + col[k] * (1.0 - under[3]));
                    let out_a = alpha + under[3] * (1.0 - alpha);
                    for k in 0..3 {
                        under[k] = (top[k] * alpha + under[k] * under[3] * (1.0 - alpha)) / out_a.max(1e-6);
                    }
                    under[3] = out_a;
                }
            }
        }
        let mut out = Pixels::new(w, h, [0; 4]);
        for (o, c) in out.rgba.chunks_exact_mut(4).zip(&canvas) {
            for k in 0..4 {
                o[k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        let png = crate::png::encode(w, h, 4, &out.rgba);
        Ok(Json::obj()
            .with("data", Json::str(cc_core::base64::encode(&png)))
            .with("width", w.into())
            .with("height", h.into()))
    }

    /// The main colours of a picture, the most common first: what its colour switch offers to change.
    fn picture_colors(&mut self, a: &Args<'_>) -> CommandResult {
        let image = a.need_id("image")?;
        self.need_image(image)?;
        let count = a.integer("count", 1, 12)?.unwrap_or(4) as usize;
        let p = self
            .textures
            .pixels(&self.doc.artwork, Some(image))
            .ok_or_else(|| refused("the picture cannot be read"))?;
        // A few thousand of its pixels, those that are not see-through.
        let step = ((p.width as usize * p.height as usize) / 4000).max(1);
        let points: Vec<[f32; 3]> = p
            .rgba
            .chunks_exact(4)
            .step_by(step)
            .filter(|c| c[3] > 128)
            .map(|c| [0, 1, 2].map(|k| f32::from(c[k]) / 255.0))
            .collect();
        if points.is_empty() {
            return Ok(Json::obj().with("colors", Json::Arr(Vec::new())));
        }
        // Started from the light of the picture spread evenly, then moved to the middle of what is nearest.
        let mut sorted = points.clone();
        sorted.sort_by(|a, b| light(*a).total_cmp(&light(*b)));
        let mut centres: Vec<[f32; 3]> =
            (0..count).map(|k| sorted[(k * 2 + 1) * (sorted.len() - 1) / (2 * count)]).collect();
        let mut members = vec![0usize; count];
        for _ in 0..12 {
            let mut sum = vec![[0.0f32; 3]; count];
            members = vec![0; count];
            for p in &points {
                let k = (0..count)
                    .min_by(|&a, &b| {
                        let d = |c: &[f32; 3]| (0..3).map(|i| (p[i] - c[i]).powi(2)).sum::<f32>();
                        d(&centres[a]).total_cmp(&d(&centres[b]))
                    })
                    .unwrap_or(0);
                (0..3).for_each(|i| sum[k][i] += p[i]);
                members[k] += 1;
            }
            for k in 0..count {
                if members[k] > 0 {
                    centres[k] = sum[k].map(|v| v / members[k] as f32);
                }
            }
        }
        let mut found: Vec<([f32; 3], usize)> =
            centres.into_iter().zip(members).filter(|c| c.1 > 0).collect();
        found.sort_by(|a, b| b.1.cmp(&a.1));
        found.dedup_by(|a, b| color_to_hex(a.0) == color_to_hex(b.0));
        Ok(Json::obj()
            .with("colors", Json::Arr(found.iter().map(|c| Json::str(color_to_hex(c.0))).collect())))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::production::bench::{id, Bench};
    use super::*;

    /// A picture of two colours: red on the left half, blue on the right.
    fn halves() -> String {
        let rgba: Vec<u8> = (0..16 * 16)
            .flat_map(|i| if i % 16 < 8 { [200, 20, 20, 255] } else { [20, 20, 200, 255] })
            .collect();
        cc_core::base64::encode(&crate::png::encode(16, 16, 4, &rgba))
    }

    fn pixel(out: &Json, x: i32, y: i32) -> [u8; 4] {
        let bytes = cc_core::base64::decode(out.get("data").and_then(Json::as_str).unwrap()).unwrap();
        cc_core::image::decode(&bytes).unwrap().pixels.at(x, y)
    }

    #[test]
    fn layers_are_placed_repeated_recoloured_and_blended() {
        let mut b = Bench::new();
        let img = id(&b.run("image.add", &format!(r#"{{"data":"{}","name":"h.png"}}"#, halves())), "image");
        let compose = |b: &mut Bench, layers: &str| {
            let layers = layers.replace('"', "\\\"");
            b.run(
                "texture.compose",
                &format!(r##"{{"width":64,"height":32,"background":"#ffffff","layers":"{layers}"}}"##),
            )
        };
        // One layer, 32 by 32 in the middle of the left half: red on its left, blue on its right, white beyond.
        let one = compose(&mut b, &format!(r#"[{{"image":{img},"at":[16,16],"size":[32,32]}}]"#));
        assert_eq!(
            [pixel(&one, 4, 16), pixel(&one, 28, 16), pixel(&one, 48, 16)],
            [[200, 20, 20, 255], [20, 20, 200, 255], [255; 4]]
        );
        // Flipped across, the halves change sides.
        let flipped =
            compose(&mut b, &format!(r#"[{{"image":{img},"at":[16,16],"size":[32,32],"flip_x":true}}]"#));
        assert_eq!(pixel(&flipped, 4, 16), [20, 20, 200, 255]);
        // Repeated every 32 pixels, the right half of the canvas has it too.
        let rep =
            compose(&mut b, &format!(r#"[{{"image":{img},"at":[16,16],"size":[32,32],"repeat":true}}]"#));
        assert_eq!(pixel(&rep, 36, 16), [200, 20, 20, 255]);
        // Red changed to green keeps blue; with no colour of its own and a tint it is light times the tint.
        let swapped = compose(
            &mut b,
            &format!(
                r##"[{{"image":{img},"at":[16,16],"size":[32,32],"swaps":[{{"from":"#c81414","to":"#14c814"}}]}}]"##
            ),
        );
        assert_eq!(
            [pixel(&swapped, 4, 16), pixel(&swapped, 28, 16)],
            [[20, 200, 20, 255], [20, 20, 200, 255]]
        );
        // Multiplied at half opacity over a second layer: what is under shows through.
        let two = compose(
            &mut b,
            &format!(
                r#"[{{"image":{img},"at":[32,16],"size":[64,32],"grey":true}},{{"image":{img},"at":[32,16],"size":[64,32],"blend":"multiply","opacity":0.5}}]"#
            ),
        );
        let grey: f32 = (0.299 * 200.0 + 0.587 * 20.0 + 0.114 * 20.0) / 255.0;
        let want = ((grey * (200.0 / 255.0) * 0.5 + grey * 0.5) * 255.0).round() as u8;
        assert!(pixel(&two, 4, 16)[0].abs_diff(want) <= 1, "{:?} {want}", pixel(&two, 4, 16));
        // Without a background the rest is clear.
        let clear = b.run("texture.compose", r#"{"width":8,"height":8,"layers":"[]"}"#);
        assert_eq!(pixel(&clear, 3, 3)[3], 0);
        // The colours of the picture, the most common first; and refusals.
        let colors = b.run("texture.colors", &format!(r#"{{"image":{img},"count":2}}"#));
        let list: Vec<&str> =
            colors.get("colors").and_then(Json::as_array).unwrap().iter().filter_map(Json::as_str).collect();
        assert!(list.len() == 2 && list.contains(&"#c81414") && list.contains(&"#1414c8"), "{list:?}");
        assert!(b
            .fails("texture.compose", &format!(r#"{{"layers":"[{{\"image\":{img},\"blend\":\"glow\"}}]"}}"#))
            .contains("blend"));
        assert!(b.fails("texture.compose", r#"{"layers":"[{\"image\":999}]"}"#).contains("999"));
    }
}
