//! Pictures made ready to be drawn on cloth: from the images of the document and what a material says
//! about them, the sheets the shaders read. The fitting room, the pattern table, the engine's own
//! pictures and the exports all use these, so a desaturated or washed design is the same in all of them.
//!
//! A `Recipe` says what a sheet is made of, and its key names the result: two recipes with the same key
//! make the same pixels, in any session.

use cc_core::artwork::{Artwork, Image, Ink, Print, Repeat};
use cc_core::doc::Id;
use cc_core::image::{self, Pixels};
use cc_core::material::{Kind, Material, Recolor, Slot, Wash, WashBlend};
use std::fmt::Write as _;
use std::sync::Arc;

/// The longest side of a sheet that is made from several pictures.
const LARGEST: u32 = 2048;

/// A sheet and its smaller copies, each half the one before, for cloth seen from afar.
#[derive(Debug)]
pub struct Texture {
    pub levels: Vec<Pixels>,
}

impl Texture {
    pub fn new(whole: Pixels) -> Texture {
        let mut levels = vec![whole];
        while let Some(half) = halved(&levels[levels.len() - 1]) {
            levels.push(half);
        }
        Texture { levels }
    }

    /// The colour at a place (0 to 1 across and down, repeating), blended from the four pixels round it
    /// and, between two copies, from both. `level` is how many times smaller the picture is seen, in halves.
    pub fn sample(&self, u: f32, v: f32, level: f32) -> [f32; 4] {
        let last = self.levels.len() - 1;
        let level = level.clamp(0.0, last as f32);
        let (low, part) = (level as usize, level.fract());
        let near = blend(&self.levels[low], u, v);
        if part < 0.01 || low == last {
            return near;
        }
        let far = blend(&self.levels[low + 1], u, v);
        std::array::from_fn(|k| near[k] + (far[k] - near[k]) * part)
    }
}

fn blend(p: &Pixels, u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u.rem_euclid(1.0) * p.width as f32 - 0.5, v.rem_euclid(1.0) * p.height as f32 - 0.5);
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ix, iy) = (ix as i32, iy as i32);
    let corners = [p.at(ix, iy), p.at(ix + 1, iy), p.at(ix, iy + 1), p.at(ix + 1, iy + 1)];
    let weights = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    std::array::from_fn(|k| (0..4).map(|c| f32::from(corners[c][k]) * weights[c]).sum::<f32>() / 255.0)
}

fn halved(p: &Pixels) -> Option<Pixels> {
    if p.width <= 1 && p.height <= 1 {
        return None;
    }
    let (w, h) = ((p.width / 2).max(1), (p.height / 2).max(1));
    let mut out = Pixels::new(w, h, [0; 4]);
    for (i, to) in out.rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % w) as i32 * 2, (i as u32 / w) as i32 * 2);
        let from = [p.at(x, y), p.at(x + 1, y), p.at(x, y + 1), p.at(x + 1, y + 1)];
        for k in 0..4 {
            to[k] = (from.iter().map(|c| u32::from(c[k])).sum::<u32>() / 4) as u8;
        }
    }
    Some(out)
}

/// A picture no larger than this on any side, by halving it.
pub fn no_larger(mut p: Pixels, most: u32) -> Pixels {
    while p.width > most || p.height > most {
        match halved(&p) {
            Some(half) => p = half,
            None => break,
        }
    }
    p
}

/// What a sheet is made of.
#[derive(Clone, Debug, PartialEq)]
pub enum Recipe {
    /// Colour and opacity. The colour is only used where the picture's own is replaced.
    Color(Material, [f32; 3], Ink),
    /// Roughness in green and metalness in blue, as glTF has them.
    Surface(Material),
    /// The relief: a direction, x to the right, y up the picture, z out.
    Normal(Material),
    /// One repeat of a print, with what is between its images.
    Print(Box<Print>),
}

#[derive(Debug, Default)]
pub struct Store {
    /// What was decoded, with the file it was of: an id can come again after an undo.
    decoded: Vec<(Arc<[u8]>, Arc<Pixels>)>,
    /// What each file is called, which is asked again and again.
    hashes: Vec<(Arc<[u8]>, u64)>,
    made: Vec<(String, Arc<Texture>)>,
    /// What the last drawing asked for.
    recipes: Vec<(String, Recipe)>,
}

/// Bytes of pixels kept ready: less in a browser, which keeps its own copies and may be a phone's.
const KEPT: usize = if cfg!(target_arch = "wasm32") { 24 << 20 } else { 96 << 20 };

fn trim<T>(list: &mut Vec<T>, size: impl Fn(&T) -> usize) {
    // The newest are at the end.
    let mut total = 0;
    let keep = list.iter().rev().take_while(|x| {
        total += size(x);
        total <= KEPT
    });
    let keep = keep.count().max(1).min(list.len());
    list.drain(..list.len() - keep);
}

/// A short name for the contents of a file (FNV-1a).
fn hash(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

impl Store {
    pub fn remember(&mut self, image: &Image, pixels: Pixels) {
        self.decoded.push((image.data.clone(), Arc::new(pixels)));
        trim(&mut self.decoded, |d| d.1.rgba.len());
    }

    pub fn pixels(&mut self, art: &Artwork, id: Option<Id>) -> Option<Arc<Pixels>> {
        let image = art.image(id?)?;
        if let Some(at) = self.decoded.iter().position(|d| Arc::ptr_eq(&d.0, &image.data)) {
            let found = self.decoded.remove(at);
            self.decoded.push(found);
        } else {
            self.remember(image, image::decode(&image.data).ok()?.pixels);
        }
        self.decoded.last().map(|d| d.1.clone())
    }

    fn hash(&mut self, art: &Artwork, id: Option<Id>) -> Option<u64> {
        let image = art.image(id?)?;
        if let Some(known) = self.hashes.iter().find(|h| Arc::ptr_eq(&h.0, &image.data)) {
            return Some(known.1);
        }
        // Those of pictures that are gone would keep their files alive.
        self.hashes.retain(|h| art.images.iter().any(|i| Arc::ptr_eq(&h.0, &i.data)));
        self.hashes.push((image.data.clone(), hash(&image.data)));
        self.hashes.last().map(|h| h.1)
    }

    /// The name of what a recipe makes; nothing when the material has no such sheet.
    pub fn key(&mut self, art: &Artwork, recipe: &Recipe) -> Option<String> {
        let mut key = String::new();
        let mut add = |store: &mut Store, m: &Material, slot: Slot| {
            let _ = write!(key, "{:x}.", store.hash(art, m.map(slot)).unwrap_or(0));
        };
        match recipe {
            Recipe::Color(m, color, ink) => {
                if m.map(Slot::Color).or(m.map(Slot::Opacity)).is_none()
                    && !(m.clip > 0.0 && m.map(Slot::Height).is_some())
                {
                    return None;
                }
                for slot in [Slot::Color, Slot::Opacity, Slot::Wash] {
                    add(self, m, slot);
                }
                if m.clip > 0.0 {
                    add(self, m, Slot::Height);
                    let _ = write!(key, "{}.", m.clip);
                }
                let _ =
                    write!(key, "{}{:?}{:?}{:?}{}", m.by_alpha, m.recolor, m.wash, m.wash_blend, ink.key());
                if m.recolor == Recolor::Grey {
                    let _ = write!(key, "{:?}", m.shadow);
                }
                if m.recolor == Recolor::Switch {
                    let _ = write!(key, "{color:?}");
                }
                if m.kind == Kind::Denim && m.wash != Wash::Unwashed {
                    let _ = write!(key, "{:?}", m.amounts);
                }
            }
            Recipe::Surface(m) => {
                m.map(Slot::Roughness).or(m.map(Slot::Metalness))?;
                add(self, m, Slot::Roughness);
                add(self, m, Slot::Metalness);
                let _ = write!(key, "s{}{}", m.rough_map, m.rough_invert);
            }
            Recipe::Normal(m) => {
                let guessed = m.relief > 0.0 && m.map(Slot::Color).is_some();
                let raised = m.height > 0.0 && m.map(Slot::Height).is_some();
                if !raised && !guessed && (m.relief <= 0.0 || m.map(Slot::Normal).is_none()) {
                    return None;
                }
                for slot in [Slot::Normal, Slot::Height, Slot::Color] {
                    add(self, m, slot);
                }
                let _ = write!(key, "n{}/{}/{}x{}", m.relief, m.height, m.size.x, m.size.y);
            }
            Recipe::Print(p) => {
                let of = Recipe::Color(p.material, p.color, Ink::Plain);
                let inside = self.key(art, &of)?;
                let m = &p.material;
                let _ = write!(key, "p{inside}{}{:?}{}x{}", p.repeat.key(), p.space, m.size.x, m.size.y);
            }
        }
        Some(key)
    }

    /// Notes what a drawing needs and returns its key.
    pub fn ask(&mut self, art: &Artwork, recipe: Recipe) -> Option<String> {
        let key = self.key(art, &recipe)?;
        if !self.recipes.iter().any(|r| r.0 == key) {
            self.recipes.push((key.clone(), recipe));
        }
        Some(key)
    }

    pub fn forget_asked(&mut self) {
        self.recipes.clear();
    }

    /// The sheet of a key that was asked for, made now.
    pub fn sheet(&mut self, art: &Artwork, key: &str) -> Option<Pixels> {
        let recipe = self.recipes.iter().find(|r| r.0 == key)?.1.clone();
        self.make(art, &recipe)
    }

    /// The same with its smaller copies, kept for the next picture.
    pub fn texture(&mut self, art: &Artwork, key: &str) -> Option<Arc<Texture>> {
        if let Some(at) = self.made.iter().position(|m| m.0 == key) {
            let found = self.made.remove(at);
            self.made.push(found);
        } else {
            let made = Arc::new(Texture::new(self.sheet(art, key)?));
            self.made.push((key.to_string(), made));
            trim(&mut self.made, |m| m.1.levels[0].rgba.len() * 4 / 3);
        }
        self.made.last().map(|m| m.1.clone())
    }

    pub fn make(&mut self, art: &Artwork, recipe: &Recipe) -> Option<Pixels> {
        match recipe {
            Recipe::Color(m, color, ink) => self.color(art, m, *color, *ink),
            Recipe::Surface(m) => self.surface(art, m),
            Recipe::Normal(m) => self.normal(art, m),
            Recipe::Print(p) => self.print(art, p),
        }
    }

    fn color(&mut self, art: &Artwork, m: &Material, color: [f32; 3], ink: Ink) -> Option<Pixels> {
        let own = self.pixels(art, m.map(Slot::Color));
        let opacity = self.pixels(art, m.map(Slot::Opacity));
        let height = if m.clip > 0.0 { self.pixels(art, m.map(Slot::Height)) } else { None };
        let wash = self.pixels(art, m.map(Slot::Wash));
        let frame = own.as_ref().or(opacity.as_ref()).or(height.as_ref())?;
        let mut out = match &own {
            Some(p) => (**p).clone(),
            None => Pixels::new(frame.width, frame.height, [255; 4]),
        };
        match m.recolor {
            Recolor::None => {}
            Recolor::Grey => recolor(&mut out, |l, _| {
                let v = ((l - 0.5) * m.shadow[0] + 0.5) * m.shadow[1];
                [v; 3]
            }),
            // The picture's shades about their mean, in the new colour: what was average is that colour.
            Recolor::Switch => recolor(&mut out, |l, mean| color.map(|c| c * l / mean.max(0.02))),
        }
        if m.kind == Kind::Denim && m.wash != Wash::Unwashed {
            washed(&mut out, m, wash.as_deref());
        }
        let (w, h) = (out.width, out.height);
        let spot = |i: usize, p: &Pixels| spread(p, i as u32 % w, i as u32 / w, w, h);
        for (i, px) in out.rgba.chunks_exact_mut(4).enumerate() {
            if let Some(p) = &opacity {
                let q = spot(i, p);
                let v = if m.by_alpha { q[3] } else { light(q) };
                px[3] = (u32::from(px[3]) * u32::from(v) / 255) as u8;
            }
            if let Some(p) = &height {
                if f32::from(light(spot(i, p))) < m.clip * 255.0 {
                    px[3] = 0;
                }
            }
        }
        worn_ink(&mut out, ink);
        // See-through pixels take the colour beside them, or a dark rim would show round what is cut out.
        bleed(&mut out);
        Some(out)
    }

    fn surface(&mut self, art: &Artwork, m: &Material) -> Option<Pixels> {
        let rough = self.pixels(art, m.map(Slot::Roughness));
        let metal = self.pixels(art, m.map(Slot::Metalness));
        let frame = rough.as_ref().or(metal.as_ref())?;
        let mut out = Pixels::new(frame.width, frame.height, [255; 4]);
        let (w, h) = (out.width, out.height);
        for (i, px) in out.rgba.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            if let Some(p) = &rough {
                let v = f32::from(light(spread(p, x, y, w, h)));
                let v = if m.rough_invert { 255.0 - v } else { v };
                px[1] = (255.0 + (v - 255.0) * m.rough_map).clamp(0.0, 255.0) as u8;
            }
            if let Some(p) = &metal {
                px[2] = light(spread(p, x, y, w, h));
            }
        }
        Some(out)
    }

    fn normal(&mut self, art: &Artwork, m: &Material) -> Option<Pixels> {
        let given = if m.relief > 0.0 { self.pixels(art, m.map(Slot::Normal)) } else { None };
        let height = if m.height > 0.0 { self.pixels(art, m.map(Slot::Height)) } else { None };
        // With nothing else, light threads are taken for raised ones.
        let guess = if given.is_none() && height.is_none() && m.relief > 0.0 {
            self.pixels(art, m.map(Slot::Color))
        } else {
            None
        };
        let frame = given.as_ref().or(height.as_ref()).or(guess.as_ref())?;
        let (w, h) = (frame.width, frame.height);
        let mut out = Pixels::new(w, h, [128, 128, 255, 255]);
        for (i, px) in out.rgba.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let mut slope = [0.0f32; 2];
            if let Some(p) = &given {
                let n = spread(p, x, y, w, h).map(|v| f32::from(v) / 127.5 - 1.0);
                let z = n[2].max(0.1);
                slope = [n[0] / z * m.relief, n[1] / z * m.relief];
            }
            let mut rise = |p: &Pixels, by: [f32; 2]| {
                let (px, py) = ((x * p.width / w) as i32, (y * p.height / h) as i32);
                let at = |dx: i32, dy: i32| f32::from(light(p.at(px + dx, py + dy))) / 255.0;
                // Downhill to the right leans the surface to the right; rows run down, up is the other way.
                slope[0] += (at(-1, 0) - at(1, 0)) * by[0];
                slope[1] += (at(0, 1) - at(0, -1)) * by[1];
            };
            if let Some(p) = &height {
                // Millimetres up over millimetres along.
                let step = [m.size.x / p.width as f32, m.size.y / p.height as f32];
                rise(p, step.map(|s| m.height / (2.0 * s)));
            }
            if let Some(p) = &guess {
                rise(p, [m.relief * 2.0; 2]);
            }
            let length = (slope[0] * slope[0] + slope[1] * slope[1] + 1.0).sqrt();
            for (to, v) in px.iter_mut().zip([slope[0], slope[1], 1.0]) {
                *to = ((v / length + 1.0) * 127.5).round() as u8;
            }
        }
        Some(out)
    }

    /// One repeat of a print. How many images are in it depends on how they follow each other.
    fn print(&mut self, art: &Artwork, p: &Print) -> Option<Pixels> {
        let image = self.color(art, &p.material, p.color, Ink::Plain)?;
        let ((cw, ch), places) = layout(p);
        let size = p.material.size;
        // As fine as the image, if that is not too large.
        let fine = (image.width as f32 / size.x).min(LARGEST as f32 / cw.max(ch));
        let (w, h) = (((cw * fine) as u32).max(1), ((ch * fine) as u32).max(1));
        let mut out = Pixels::new(w, h, [image.rgba[0], image.rgba[1], image.rgba[2], 0]);
        for (i, px) in out.rgba.chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
            let (x, y) = (x / fine, y / fine);
            for (ox, oy) in &places {
                let (dx, dy) = ((x - ox).rem_euclid(cw), (y - oy).rem_euclid(ch));
                if dx < size.x && dy < size.y {
                    let at = |v: f32, of: f32, n: u32| (v / of * n as f32) as i32;
                    *<&mut [u8; 4]>::try_from(px).expect("four bytes") =
                        image.at(at(dx, size.x, image.width), at(dy, size.y, image.height));
                    break;
                }
            }
        }
        bleed(&mut out);
        Some(out)
    }
}

/// How large one repeat of a print is, and where the images lie in it, x to the right and y down.
pub fn layout(p: &Print) -> ((f32, f32), Vec<(f32, f32)>) {
    let (w, h) = (p.material.size.x + p.space.x.max(0.0), p.material.size.y + p.space.y.max(0.0));
    match p.repeat {
        Repeat::Block => ((w, h), vec![(0.0, 0.0)]),
        Repeat::HalfDrop => ((2.0 * w, h), vec![(0.0, 0.0), (w, 0.5 * h)]),
        Repeat::Brick => ((w, 2.0 * h), vec![(0.0, 0.0), (0.5 * w, h)]),
        Repeat::Diamond => ((2.0 * w, 2.0 * h), vec![(0.0, 0.0), (w, h)]),
        Repeat::Stripe => ((2.0 * w, p.material.size.y), vec![(0.0, 0.0)]),
    }
}

/// How light a colour looks.
pub fn light(p: [u8; 4]) -> u8 {
    ((u32::from(p[0]) * 54 + u32::from(p[1]) * 183 + u32::from(p[2]) * 19) >> 8) as u8
}

/// The pixel of a picture that lies where `x, y` does on one of `w` by `h`.
fn spread(p: &Pixels, x: u32, y: u32, w: u32, h: u32) -> [u8; 4] {
    if (p.width, p.height) == (w, h) {
        return p.at(x as i32, y as i32);
    }
    let to = |v: u32, of: u32, n: u32| ((2 * v + 1) as u64 * u64::from(n) / (2 * of) as u64) as i32;
    p.at(to(x, w, p.width), to(y, h, p.height))
}

/// Gives every pixel a colour from how light it is and how light the picture is on average.
fn recolor(p: &mut Pixels, f: impl Fn(f32, f32) -> [f32; 3]) {
    let (mut sum, mut seen) = (0.0f64, 0.0f64);
    for px in p.rgba.chunks_exact(4).filter(|px| px[3] > 8) {
        sum += f64::from(light([px[0], px[1], px[2], 0]));
        seen += 1.0;
    }
    let mean = (sum / seen.max(1.0) / 255.0) as f32;
    for px in p.rgba.chunks_exact_mut(4) {
        let c = f(f32::from(light([px[0], px[1], px[2], 0])) / 255.0, mean);
        for k in 0..3 {
            px[k] = (c[k] * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// A number from 0 to 1 for a place on a grid, the same everywhere.
pub fn chance(x: i32, y: i32) -> f32 {
    let h = (x as u32).wrapping_mul(374_761_393).wrapping_add((y as u32).wrapping_mul(668_265_263));
    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65_535.0
}

/// Smooth chance that comes back after `n` cells, for pictures that repeat. `u` and `v` go from 0 to 1.
fn cloudy(u: f32, v: f32, n: i32, seed: i32) -> f32 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for octave in 0..4 {
        let n = n << octave;
        let (x, y) = (u * n as f32, v * n as f32);
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let soft = |t: f32| t * t * (3.0 - 2.0 * t);
        let (fx, fy) = (soft(x.fract()), soft(y.fract()));
        let at = |dx: i32, dy: i32| {
            chance((ix + dx).rem_euclid(n) + seed * 977, (iy + dy).rem_euclid(n) + octave * 613)
        };
        let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
        let low = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
        let w = 0.5f32.powi(octave);
        sum += (top + (low - top) * fy) * w;
        weight += w;
    }
    sum / weight
}

/// The indigo a wash takes out: how much, how unevenly, and how large the patches are.
fn washed(p: &mut Pixels, m: &Material, map: Option<&Pixels>) {
    let [cycle, soak, strength, _] = m.amounts;
    // Fading, blotches, their sharpness, cells across.
    let (fade, blotch, sharp, cells) = match m.wash {
        Wash::Unwashed => return,
        Wash::Rinse => (0.10, 0.03, 1.0, 8),
        Wash::Enzyme => (0.30, 0.10, 1.0, 10),
        Wash::Stone => (0.38, 0.45, 1.6, 14),
        Wash::Acid => (0.45, 0.95, 4.0, 6),
        Wash::Bleach => (0.85, 0.20, 1.0, 5),
        Wash::Ozone => (0.42, 0.0, 1.0, 4),
        Wash::Custom => (0.6, 0.0, 1.0, 4),
    };
    // The longer it is washed the more goes; what soaks in deeper has softer borders.
    let (fade, sharp) = (fade * (0.4 + 1.2 * cycle), sharp * (1.5 - soak));
    let (w, h) = (p.width, p.height);
    for i in 0..(w * h) as usize {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let noise = cloudy(x as f32 / w as f32, y as f32 / h as f32, cells, 1);
        let patch = ((noise - 0.5) * 3.0 * sharp + 0.5).clamp(0.0, 1.0);
        let shown = map.map_or(1.0, |q| f32::from(light(spread(q, x, y, w, h))) / 255.0);
        let amount = (fade * (1.0 - blotch + 2.0 * blotch * patch) * shown * strength * 1.4).clamp(0.0, 0.95);
        let px = &mut p.rgba[i * 4..i * 4 + 3];
        // Towards the undyed yarn, with a little of its own shade left.
        let l = f32::from(light([px[0], px[1], px[2], 0]));
        for (v, pale) in px.iter_mut().zip([226.0, 231.0, 236.0]) {
            let (b, s) = (f32::from(*v) / 255.0, pale * (0.82 + 0.18 * l / 255.0) / 255.0);
            // What the wash makes of this yarn, laid as the blend says, as far as the wash goes.
            let washed = match m.wash_blend {
                WashBlend::Normal => s,
                WashBlend::Screen => 1.0 - (1.0 - b) * (1.0 - s),
                WashBlend::Overlay if b < 0.5 => 2.0 * b * s,
                WashBlend::Overlay => 1.0 - 2.0 * (1.0 - b) * (1.0 - s),
                WashBlend::SoftLight => (1.0 - 2.0 * s) * b * b + 2.0 * s * b,
            };
            *v = ((b + (washed - b) * amount) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

/// What time does to the ink of a graphic.
fn worn_ink(p: &mut Pixels, ink: Ink) {
    if !matches!(ink, Ink::Crack | Ink::Distress) {
        return;
    }
    let (w, h) = (p.width, p.height);
    let side = w.max(h) as f32;
    for i in 0..(w * h) as usize {
        let (u, v) = ((i as u32 % w) as f32 / side, (i as u32 / w) as f32 / side);
        let keep = if ink == Ink::Distress {
            ((cloudy(u, v, 24, 3) - 0.40) * 12.0).clamp(0.0, 1.0)
        } else {
            // Cracks run where two of many scattered points are equally near.
            let (x, y) = (u * 26.0, v * 26.0);
            let (ix, iy) = (x.floor() as i32, y.floor() as i32);
            let (mut first, mut second) = (9.0f32, 9.0f32);
            for (dx, dy) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
                let (cx, cy) = (ix + dx, iy + dy);
                let d = (cx as f32 + chance(cx, cy) - x).hypot(cy as f32 + chance(cx + 71, cy - 37) - y);
                if d < first {
                    (first, second) = (d, first);
                } else {
                    second = second.min(d);
                }
            }
            ((second - first) * 12.0 - 0.35).clamp(0.0, 1.0)
        };
        let alpha = &mut p.rgba[i * 4 + 3];
        *alpha = (f32::from(*alpha) * keep) as u8;
    }
}

/// Gives pixels nobody sees the colour of the ones beside them, a few pixels out.
fn bleed(p: &mut Pixels) {
    if !p.has_alpha() {
        return;
    }
    let (w, h) = (p.width as i32, p.height as i32);
    let mut known: Vec<bool> = p.rgba.chunks_exact(4).map(|px| px[3] > 0).collect();
    for _ in 0..4 {
        let mut found = Vec::new();
        for (i, _) in known.iter().enumerate().filter(|(_, k)| !**k) {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .map(|(dx, dy)| ((x + dx).rem_euclid(w), (y + dy).rem_euclid(h)));
            if let Some((nx, ny)) = beside.into_iter().find(|(nx, ny)| known[(ny * w + nx) as usize]) {
                found.push((i, p.at(nx, ny)));
            }
        }
        for (i, c) in found {
            p.rgba[i * 4..i * 4 + 3].copy_from_slice(&c[..3]);
            known[i] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::v2;

    /// A picture's width, height and the colour of each pixel.
    type Painted<'a> = (u32, u32, &'a dyn Fn(u32, u32) -> [u8; 4]);

    /// An artwork with pictures made of these colours, and their ids.
    fn art(pictures: &[Painted<'_>]) -> Artwork {
        let mut a = Artwork::default();
        for (k, (w, h, f)) in pictures.iter().enumerate() {
            let rgba: Vec<u8> = (0..w * h).flat_map(|i| f(i % w, i / w)).collect();
            let file = crate::png::encode(*w, *h, 4, &rgba);
            a.images.push(Image::of(k as Id + 1, "p", file.into()).unwrap().0);
        }
        a
    }

    fn with(slots: &[(Slot, Id)]) -> Material {
        let mut m = Material::default();
        slots.iter().for_each(|(s, id)| m.maps[*s as usize] = Some(*id));
        m
    }

    #[test]
    fn colour_takes_its_opacity_and_its_new_colours() {
        let stripes = |x: u32, _: u32| if x < 4 { [200, 40, 40, 255] } else { [60, 60, 200, 255] };
        let holes = |_: u32, y: u32| if y < 4 { [0, 0, 0, 255] } else { [255, 255, 255, 255] };
        let a = art(&[(8, 8, &stripes), (4, 8, &holes)]);
        let mut s = Store::default();
        let mut m = with(&[(Slot::Color, 1), (Slot::Opacity, 2)]);
        let make = |s: &mut Store, m: &Material, c| s.make(&a, &Recipe::Color(*m, c, Ink::Plain)).unwrap();
        let p = make(&mut s, &m, [1.0; 3]);
        assert_eq!((p.at(1, 6), p.at(1, 1)[3]), ([200, 40, 40, 255], 0));
        m.maps[Slot::Opacity as usize] = None;
        m.recolor = Recolor::Grey;
        let p = make(&mut s, &m, [1.0; 3]);
        assert!(p.at(1, 1)[0] == p.at(1, 1)[2] && p.at(1, 1)[0] > 60);
        // Switched to green, the average of the picture is that green.
        m.recolor = Recolor::Switch;
        let p = make(&mut s, &m, [0.1, 0.5, 0.2]);
        let mean = p.rgba.chunks_exact(4).map(|c| f32::from(c[1])).sum::<f32>() / 64.0;
        assert!((mean - 127.5).abs() < 3.0, "{mean}");
        assert_ne!(
            s.key(&a, &Recipe::Color(m, [1.0; 3], Ink::Plain)),
            s.key(&a, &Recipe::Color(m, [0.0; 3], Ink::Plain))
        );
        assert_eq!(s.key(&a, &Recipe::Color(with(&[]), [1.0; 3], Ink::Plain)), None);
    }

    #[test]
    fn relief_leans_the_way_the_heights_fall() {
        // A ridge in the middle: to its right the cloth falls to the right.
        let ridge = |x: u32, _: u32| [[0, 120, 240, 240, 120, 0, 0, 0][x as usize]; 4].map(|v: u8| v.max(1));
        let a = art(&[(8, 4, &ridge)]);
        let mut s = Store::default();
        let m = Material { height: 1.0, size: v2(8.0, 4.0), ..with(&[(Slot::Height, 1)]) };
        let p = s.make(&a, &Recipe::Normal(m)).unwrap();
        // From 240 to 0 over two millimetres: a slope of 0.47 for a height of one.
        let n = p.at(4, 1).map(|v| f32::from(v) / 127.5 - 1.0);
        assert!((n[0] / n[2] - 0.47).abs() < 0.02 && n[1].abs() < 0.01, "{n:?}");
        assert!(p.at(1, 1)[0] < 100);
        assert!(s.key(&a, &Recipe::Normal(Material { height: 0.0, ..m })).is_none());
    }

    #[test]
    fn roughness_and_metal_share_a_sheet_and_prints_make_their_repeat() {
        let ramp = |x: u32, _: u32| [x as u8 * 60, x as u8 * 60, x as u8 * 60, 255];
        let red = |_: u32, _: u32| [255, 0, 0, 255];
        let a = art(&[(4, 4, &ramp), (2, 2, &red)]);
        let mut s = Store::default();
        let m = Material { rough_invert: true, ..with(&[(Slot::Roughness, 1), (Slot::Metalness, 1)]) };
        let p = s.make(&a, &Recipe::Surface(m)).unwrap();
        assert_eq!(p.at(3, 0), [255, 75, 180, 255]);
        let mut print = Print {
            id: 9,
            fabric: 1,
            name: "p".into(),
            face: cc_core::trims::Face::Front,
            repeat: Repeat::HalfDrop,
            space: v2(10.0, 10.0),
            shift: v2(0.0, 0.0),
            color: [1.0; 3],
            roughness: 0.7,
            material: Material { size: v2(10.0, 10.0), ..with(&[(Slot::Color, 2)]) },
            blend: false,
        };
        // Two columns of 20 by 20, the second half a step down: a quarter of it is red.
        assert_eq!(layout(&print), ((40.0, 20.0), vec![(0.0, 0.0), (20.0, 10.0)]));
        let p = s.make(&a, &Recipe::Print(Box::new(print.clone()))).unwrap();
        assert_eq!((p.width, p.height), (8, 4));
        assert_eq!([p.at(0, 0)[3], p.at(4, 0)[3], p.at(4, 2)[3], p.at(2, 0)[3]], [255, 0, 255, 0]);
        print.repeat = Repeat::Block;
        assert_eq!(layout(&print).0, (20.0, 20.0));
    }

    #[test]
    fn washing_fades_indigo_and_ink_wears_off() {
        let a = art(&[(64, 64, &|_, _| [40, 55, 110, 255])]);
        let mut s = Store::default();
        let (colors, amounts) = Kind::Denim.usual();
        let mut m = Material { kind: Kind::Denim, colors, amounts, ..with(&[(Slot::Color, 1)]) };
        let mut look = |wash| {
            m.wash = wash;
            let p = s.make(&a, &Recipe::Color(m, [1.0; 3], Ink::Plain)).unwrap();
            let all: Vec<f32> = p.rgba.chunks_exact(4).map(|c| f32::from(c[0])).collect();
            let mean = all.iter().sum::<f32>() / all.len() as f32;
            (mean, (all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / all.len() as f32).sqrt())
        };
        let (raw, rinse, stone, acid, bleach) = (
            look(Wash::Unwashed),
            look(Wash::Rinse),
            look(Wash::Stone),
            look(Wash::Acid),
            look(Wash::Bleach),
        );
        assert_eq!(raw, (40.0, 0.0));
        assert!(rinse.0 > 45.0 && rinse.0 < stone.0 && stone.0 < bleach.0 && bleach.0 > 150.0);
        assert!(acid.1 > 2.0 * stone.1 && stone.1 > 4.0 * rinse.1, "{rinse:?} {stone:?} {acid:?}");
        for (ink, low, high) in [(Ink::Crack, 0.5, 0.95), (Ink::Distress, 0.4, 0.97), (Ink::Plain, 1.0, 1.0)]
        {
            let p = s.make(&a, &Recipe::Color(with(&[(Slot::Color, 1)]), [1.0; 3], ink)).unwrap();
            let left = p.rgba.chunks_exact(4).map(|c| f32::from(c[3])).sum::<f32>() / (64.0 * 64.0 * 255.0);
            assert!((low..=high).contains(&left), "{ink:?} {left}");
        }
    }
}
