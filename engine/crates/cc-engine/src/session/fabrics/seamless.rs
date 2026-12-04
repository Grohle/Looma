//! The texture generator: a part of a photograph or scan of a fabric made into a picture that repeats
//! without a seam. In the automatic way the brightness of creases is evened out, the size of the repeat is
//! looked for round the part that was chosen, and the edges are blended into each other; by hand the part is
//! taken as it is. A normal map can be made from the result too.

use super::{refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::image::Pixels;
use cc_core::json::Json;

/// What the generator expects the fabric to be.
pub const KINDS: &[&str] = &["plain", "repeat", "random"];
/// What it gives.
pub const MAPS: &[&str] = &["color", "normal"];
/// The largest part it works on, in pixels on a side.
const LARGEST: u32 = 2048;

fn light(p: [f32; 3]) -> f32 {
    0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]
}

/// A picture as numbers 0 to 1, three a pixel.
struct Image {
    w: usize,
    h: usize,
    rgb: Vec<[f32; 3]>,
}

impl Image {
    fn of(p: &Pixels) -> Image {
        let rgb = p.rgba.chunks_exact(4).map(|c| [0, 1, 2].map(|k| f32::from(c[k]) / 255.0)).collect();
        Image { w: p.width as usize, h: p.height as usize, rgb }
    }
    fn at(&self, x: i64, y: i64) -> [f32; 3] {
        let (x, y) = (x.clamp(0, self.w as i64 - 1) as usize, y.clamp(0, self.h as i64 - 1) as usize);
        self.rgb[y * self.w + x]
    }
    fn pixels(&self) -> Pixels {
        let mut out = Pixels::new(self.w as u32, self.h as u32, [0, 0, 0, 255]);
        for (o, c) in out.rgba.chunks_exact_mut(4).zip(&self.rgb) {
            for k in 0..3 {
                o[k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        out
    }
}

/// How light a picture is round each pixel, as the mean of a square `r` pixels from it.
fn blurred_light(img: &Image, r: usize) -> Vec<f32> {
    let (w, h) = (img.w, img.h);
    let lights: Vec<f32> = img.rgb.iter().map(|&c| light(c)).collect();
    // Sums over rows, then over columns.
    let mut rows = vec![0.0f32; w * h];
    for y in 0..h {
        let mut acc = 0.0;
        let mut prefix = vec![0.0f32; w + 1];
        for x in 0..w {
            acc += lights[y * w + x];
            prefix[x + 1] = acc;
        }
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r + 1).min(w));
            rows[y * w + x] = (prefix[b] - prefix[a]) / (b - a) as f32;
        }
    }
    let mut out = vec![0.0f32; w * h];
    for x in 0..w {
        let mut prefix = vec![0.0f32; h + 1];
        for y in 0..h {
            prefix[y + 1] = prefix[y] + rows[y * w + x];
        }
        for y in 0..h {
            let (a, b) = (y.saturating_sub(r), (y + r + 1).min(h));
            out[y * w + x] = (prefix[b] - prefix[a]) / (b - a) as f32;
        }
    }
    out
}

/// How unlike a part of the picture is from the same part `shift` pixels along: the mean squared
/// difference of their light.
fn unlike(img: &Image, (x0, y0, w, h): (i64, i64, i64, i64), shift: (i64, i64)) -> f32 {
    let mut sum = 0.0f32;
    let mut n = 0.0f32;
    let step = ((w * h) as f32 / 40_000.0).sqrt().max(1.0) as i64;
    let mut y = y0;
    while y < y0 + h {
        let mut x = x0;
        while x < x0 + w {
            let d = light(img.at(x, y)) - light(img.at(x + shift.0, y + shift.1));
            sum += d * d;
            n += 1.0;
            x += step;
        }
        y += step;
    }
    sum / n.max(1.0)
}

/// The repeat near `guess` pixels along one direction: the shift for which the picture is most like itself.
fn period(img: &Image, area: (i64, i64, i64, i64), guess: i64, across: bool) -> i64 {
    let span = (guess / 8).max(2);
    let fits = |s: i64| {
        if across {
            area.0 + area.2 + s <= img.w as i64
        } else {
            area.1 + area.3 + s <= img.h as i64
        }
    };
    if !fits(guess - span) {
        return guess;
    }
    let mut best = (f32::INFINITY, guess);
    for s in (guess - span).max(4)..=guess + span {
        if !fits(s) {
            continue;
        }
        let shift = if across { (s, 0) } else { (0, s) };
        let e = unlike(img, area, shift);
        if e < best.0 - 1e-6 {
            best = (e, s);
        }
    }
    best.1
}

impl Session {
    pub(super) fn query_seamless(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        (id == "image.seamless").then(|| self.seamless(a))
    }

    fn seamless(&mut self, a: &Args<'_>) -> CommandResult {
        let image = a.need_id("image")?;
        self.need_image(image)?;
        let source = self
            .textures
            .pixels(&self.doc.artwork, Some(image))
            .ok_or_else(|| refused("the picture cannot be read"))?;
        let img = Image::of(&source);
        let (sw, sh) = (img.w as i64, img.h as i64);
        let x = a.integer("x", 0, sw - 1)?.unwrap_or(0);
        let y = a.integer("y", 0, sh - 1)?.unwrap_or(0);
        let w = a.integer("width", 4, sw)?.unwrap_or(sw).min(sw - x);
        let h = a.integer("height", 4, sh)?.unwrap_or(sh).min(sh - y);
        if w < 4 || h < 4 {
            return Err(refused("the part is too small"));
        }
        if w as u32 > LARGEST || h as u32 > LARGEST {
            return Err(refused(format!("the part may be {LARGEST} pixels on a side at most")));
        }
        let auto = a.choice("mode")?.unwrap_or("auto") == "auto";
        let kind = a.choice("kind")?.unwrap_or("repeat");
        let equalize = if auto { a.number("equalize", 0.0, 1.0)?.unwrap_or(0.5) } else { 0.0 };
        let smooth = if auto { a.number("smooth", 0.0, 1.0)?.unwrap_or(0.3) } else { 0.0 };
        let maps: Vec<&str> =
            a.text("maps")?.unwrap_or("color").split([',', ' ']).filter(|m| !m.is_empty()).collect();
        if let Some(wrong) = maps.iter().find(|m| !MAPS.contains(m)) {
            return Err(CommandError::bad(format!(
                "'{wrong}' is not a map it makes; they are {}",
                MAPS.join(", ")
            )));
        }
        // The repeat, looked for round the part chosen.
        let (pw, ph) = if auto && kind == "repeat" {
            (period(&img, (x, y, w, h), w, true), period(&img, (x, y, w, h), h, false))
        } else {
            (w, h)
        };
        // Brightness evened out against the light of the whole photograph round each point.
        let mean = img.rgb.iter().map(|&c| light(c)).sum::<f32>() / img.rgb.len() as f32;
        // Wider than a repeat, so that the design itself is kept; a plain fabric has none.
        let radius = if kind == "plain" { (pw.min(ph) / 4).max(4) } else { pw.max(ph) };
        let blur = if equalize > 0.0 { blurred_light(&img, radius as usize) } else { Vec::new() };
        let take = |px: i64, py: i64| -> [f32; 3] {
            let c = img.at(px, py);
            if blur.is_empty() {
                return c;
            }
            let (cx, cy) = (px.clamp(0, sw - 1) as usize, py.clamp(0, sh - 1) as usize);
            let k = 1.0 + (mean / blur[cy * img.w + cx].max(0.02) - 1.0) * equalize;
            c.map(|v| v * k)
        };
        let (pw, ph) = (pw as usize, ph as usize);
        let mut out = Image { w: pw, h: ph, rgb: vec![[0.0; 3]; pw * ph] };
        // Near its edges the repeat is blended with the photograph a repeat further on, half and half at the
        // edge itself: so the last column leads into the first as the cloth does. With `smooth` at nothing it is
        // taken as it is.
        let band = smooth * 0.5;
        let share = |t: f32| -> (f32, i64) {
            if band <= 0.0 {
                return (0.0, 0);
            }
            // How much of the next repeat, and which way it is.
            let (d, way) = if t < 0.5 { (t, 1) } else { (1.0 - t, -1) };
            let k = (1.0 - d / band).clamp(0.0, 1.0);
            (0.5 * k * k * (3.0 - 2.0 * k), way)
        };
        for oy in 0..ph {
            let (ay, wy) = share((oy as f32 + 0.5) / ph as f32);
            for ox in 0..pw {
                let (ax, wx) = share((ox as f32 + 0.5) / pw as f32);
                let (sx, sy) = (x + ox as i64, y + oy as i64);
                let (nx, ny) = (sx + wx * pw as i64, sy + wy * ph as i64);
                let parts = [
                    ((1.0 - ax) * (1.0 - ay), take(sx, sy)),
                    (ax * (1.0 - ay), take(nx, sy)),
                    ((1.0 - ax) * ay, take(sx, ny)),
                    (ax * ay, take(nx, ny)),
                ];
                out.rgb[oy * pw + ox] =
                    [0, 1, 2].map(|k| parts.iter().filter(|p| p.0 > 0.0).map(|p| p.0 * p.1[k]).sum::<f32>());
            }
        }
        let colour = out.pixels();
        let mut files = Vec::new();
        for m in &maps {
            let p = if *m == "normal" { normal_of(&out) } else { colour.clone() };
            let png = crate::png::encode(p.width, p.height, 4, &p.rgba);
            files.push(
                Json::obj().with("map", Json::str(*m)).with("data", Json::str(cc_core::base64::encode(&png))),
            );
        }
        Ok(Json::obj()
            .with("files", Json::Arr(files))
            .with("width", (pw as u32).into())
            .with("height", (ph as u32).into()))
    }
}

/// A normal map from the light of a repeating picture: light is raised.
fn normal_of(img: &Image) -> Pixels {
    let (w, h) = (img.w as i64, img.h as i64);
    let l = |x: i64, y: i64| light(img.rgb[(y.rem_euclid(h) * w + x.rem_euclid(w)) as usize]);
    let mut out = Pixels::new(w as u32, h as u32, [128, 128, 255, 255]);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = ((l(x - 1, y) - l(x + 1, y)) * 2.0, (l(x, y + 1) - l(x, y - 1)) * 2.0);
            let n = (dx * dx + dy * dy + 1.0).sqrt();
            let i = ((y * w + x) * 4) as usize;
            out.rgba[i] = ((dx / n * 0.5 + 0.5) * 255.0).round() as u8;
            out.rgba[i + 1] = ((dy / n * 0.5 + 0.5) * 255.0).round() as u8;
            out.rgba[i + 2] = ((1.0 / n * 0.5 + 0.5) * 255.0).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::super::production::bench::{id, num, Bench};
    use super::*;

    /// Stripes every 37 pixels across and 23 down, under light that grows from left to right.
    fn photo() -> String {
        let (w, h) = (200u32, 160u32);
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let pattern = 0.5
                    + 0.25 * (x * std::f32::consts::TAU / 37.0).sin()
                    + 0.2 * (y * std::f32::consts::TAU / 23.0).cos();
                let lit = 0.55 + 0.45 * x / w as f32;
                let v = (pattern * lit * 255.0).clamp(0.0, 255.0) as u8;
                [v, v, v, 255]
            })
            .collect();
        cc_core::base64::encode(&crate::png::encode(w, h, 4, &rgba))
    }

    fn decoded(out: &Json) -> Pixels {
        let f = &out.get("files").and_then(Json::as_array).unwrap()[0];
        let bytes = cc_core::base64::decode(f.get("data").and_then(Json::as_str).unwrap()).unwrap();
        cc_core::image::decode(&bytes).unwrap().pixels
    }

    /// How far apart the light of a picture is across its seams (right edge against left, bottom against top),
    /// against how far apart neighbours are inside it: about 1 is no seam.
    fn seam(p: &Pixels) -> f32 {
        edge(p, true) / edge(p, false)
    }

    fn edge(p: &Pixels, wrap: bool) -> f32 {
        let l = |x: i32, y: i32| {
            let c = p.at(x, y);
            (f32::from(c[0]) + f32::from(c[1]) + f32::from(c[2])) / 3.0
        };
        let (w, h) = (p.width as i32, p.height as i32);
        let (x0, y0) = if wrap { (w - 1, h - 1) } else { (w / 2 - 1, h / 2 - 1) };
        let across: f32 = (0..h).map(|y| (l(x0, y) - l(x0 + 1, y)).abs()).sum::<f32>() / h as f32;
        let down: f32 = (0..w).map(|x| (l(x, y0) - l(x, y0 + 1)).abs()).sum::<f32>() / w as f32;
        across + down
    }

    #[test]
    fn a_part_of_a_photograph_becomes_a_picture_that_repeats_without_a_seam() {
        let mut b = Bench::new();
        let image =
            id(&b.run("image.add", &format!(r#"{{"data":"{}","name":"photo.png"}}"#, photo())), "image");
        let ask = |b: &mut Bench, more: &str| {
            b.run(
                "image.seamless",
                &format!(r#"{{"image":{image},"x":40,"y":30,"width":40,"height":26{more}}}"#),
            )
        };
        // By hand, the part as it is: its seams show.
        let manual = ask(&mut b, r#","mode":"manual""#);
        assert_eq!((num(&manual, "width"), num(&manual, "height")), (40.0, 26.0));
        let raw = seam(&decoded(&manual));
        // Looked for round the part, the repeat is the stripes' own: 37 by 23.
        let auto = ask(&mut b, r#","kind":"repeat","smooth":0,"equalize":0"#);
        assert_eq!((num(&auto, "width"), num(&auto, "height")), (37.0, 23.0));
        let found = seam(&decoded(&auto));
        // Blended at the edges it joins even where the light changed.
        let smooth = seam(&decoded(&ask(&mut b, r#","kind":"plain","smooth":0.6,"equalize":0"#)));
        assert!(raw > 2.0 && found < 1.5 && smooth < 1.5, "{raw} {found} {smooth}");
        // Evened out, the light that grows across the photograph is mostly gone from the repeat.
        let side = |p: &Pixels, x0: u32| {
            let mut sum = 0.0;
            for y in 0..p.height {
                for x in x0..x0 + 8 {
                    sum += f32::from(p.at(x as i32, y as i32)[0]);
                }
            }
            sum / (8 * p.height) as f32
        };
        let wide = |b: &mut Bench, e: f32| {
            let out = b.run("image.seamless", &format!(r#"{{"image":{image},"x":0,"y":0,"width":185,"height":46,"kind":"plain","smooth":0,"equalize":{e}}}"#));
            let p = decoded(&out);
            (side(&p, 148) + side(&p, 111) - side(&p, 0) - side(&p, 37)).abs()
        };
        let (before, after) = (wide(&mut b, 0.0), wide(&mut b, 1.0));
        assert!(after < before * 0.5, "{before} {after}");
        // A normal map comes with it when asked: flat is (128, 128, 255) and stripes lean it.
        let both = ask(&mut b, r#","maps":"color,normal""#);
        let files = both.get("files").and_then(Json::as_array).unwrap();
        assert_eq!(files.len(), 2);
        let n = cc_core::image::decode(
            &cc_core::base64::decode(files[1].get("data").and_then(Json::as_str).unwrap()).unwrap(),
        )
        .unwrap()
        .pixels;
        assert!(
            n.rgba.chunks_exact(4).any(|c| c[0].abs_diff(128) > 10)
                && n.rgba.chunks_exact(4).all(|c| c[2] >= 128)
        );
        // Refused: too small, outside, a map it does not make. Nothing changes: it is a question.
        assert!(b
            .fails("image.seamless", &format!(r#"{{"image":{image},"x":0,"y":0,"width":2,"height":2}}"#))
            .contains("width"));
        assert!(b.fails("image.seamless", &format!(r#"{{"image":{image},"x":500}}"#)).contains("x"));
        assert!(b
            .fails("image.seamless", &format!(r#"{{"image":{image},"maps":"opacity"}}"#))
            .contains("opacity"));
    }
}
