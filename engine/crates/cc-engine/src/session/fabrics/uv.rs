//! The sheet for textures (UV): where each piece lies on it, packing it, a picture of its lines, and what
//! the pieces wear baked into pictures laid out by it.

use super::{pair, refused, uv_affine, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::mesh3d::{Part, Picture};
use crate::render::Worn;
use crate::session::seeing::Run;
use cc_core::artwork::UvPlace;
use cc_core::doc::{limits, Id, Pattern};
use cc_core::geom;
use cc_core::image::Pixels;
use cc_core::json::Json;
use cc_core::material::{apply, Affine};
use cc_core::math::{v2, Vec2};

/// Which tiles a picture is of.
pub const TILES: &[&str] = &["first", "tile", "all"];
/// What can be baked.
pub const BAKED: &[&str] = &["color", "normal", "roughness", "metalness", "opacity"];

/// How far from the first tile a piece may be moved.
const FAR: f32 = 50.0;

fn inverse(m: &Affine) -> Affine {
    let det = m[0] * m[4] - m[1] * m[3];
    let (a, b, d, e) = (m[4] / det, -m[1] / det, -m[3] / det, m[0] / det);
    [a, b, -(a * m[2] + b * m[5]), d, e, -(d * m[2] + e * m[5])]
}

impl Session {
    pub(super) fn edit_uv(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "uv.move" => self.uv_move(a),
            "uv.fit" => self.uv_fit(a),
            "uv.reset" => self.uv_reset(),
            "uv.pack" => self.uv_pack(a),
            "uv.area" => self.uv_area(a),
            _ => return None,
        })
    }

    pub(super) fn query_uv(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "uv.layout" => self.uv_layout(),
            "uv.snapshot" => self.uv_snapshot(a),
            "uv.bake" => self.uv_bake(a),
            _ => return None,
        })
    }

    /// Every piece with where it is on the sheet.
    fn islands(&self) -> Vec<(Pattern, UvPlace, Vec<Vec2>)> {
        let art = &self.doc.artwork;
        let area = art.uv_box(&self.doc.patterns);
        let of = |p: &Pattern| {
            let place = art.uv_place(p, area);
            let m = uv_affine(&place);
            let line = p.outline().into_iter().map(|q| apply(&m, q)).collect();
            (p.clone(), place, line)
        };
        self.doc.patterns.iter().map(of).collect()
    }

    fn put_uv(&mut self, places: Vec<UvPlace>) -> Result<(), CommandError> {
        if places.iter().any(|p| p.at.x.abs() > FAR || p.at.y.abs() > FAR || !(1e-6..=1.0).contains(&p.scale))
        {
            return Err(refused("a piece would be too far away, too small or too large"));
        }
        let uv = &mut self.doc.artwork.uv;
        for p in places {
            uv.retain(|u| u.pattern != p.pattern);
            uv.push(p);
        }
        Ok(())
    }

    fn uv_layout(&mut self) -> CommandResult {
        let islands = self.islands();
        let mut over = Vec::new();
        for (i, a) in islands.iter().enumerate() {
            for b in &islands[..i] {
                if overlap(&a.2, &b.2) {
                    over.extend([a.0.id, b.0.id]);
                }
            }
        }
        over.sort_unstable();
        over.dedup();
        let [lo, hi] = self.doc.artwork.uv_box(&self.doc.patterns);
        let list = islands.iter().map(|(p, place, line)| {
            Json::obj()
                .with("pattern", p.id.into())
                .with("name", Json::str(&p.name))
                .with(
                    "outline",
                    Json::Arr(line.iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect()),
                )
                .with("to", Json::Arr(uv_affine(place).iter().map(|&v| Json::f32(v)).collect()))
                .with("moved", self.doc.artwork.uv.iter().any(|u| u.pattern == p.id).into())
        });
        Ok(Json::obj()
            .with("pieces", Json::Arr(list.collect()))
            .with("overlapping", Json::Arr(over.into_iter().map(Json::from).collect()))
            .with("area", Json::Arr(vec![pair(lo), pair(hi)]))
            .with("automatic", self.doc.artwork.uv_area.is_none().into()))
    }

    fn uv_move(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("patterns", limits::MAX_PATTERNS)?;
        let by = v2(a.number("du", -FAR, FAR)?.unwrap_or(0.0), a.number("dv", -FAR, FAR)?.unwrap_or(0.0));
        for id in &chosen {
            self.pattern(*id)?;
        }
        let moved = self.islands().into_iter().filter(|i| chosen.contains(&i.0.id));
        let places = moved.map(|(_, p, _)| UvPlace { at: p.at + by, ..p }).collect();
        self.put_uv(places)?;
        super::ok()
    }

    /// Scales and moves the whole layout until it fills the first tile.
    fn uv_fit(&mut self, a: &Args<'_>) -> CommandResult {
        let islands = self.islands();
        let all: Vec<Vec2> = islands.iter().flat_map(|i| i.2.iter().copied()).collect();
        if all.is_empty() {
            return Err(refused("there are no pieces"));
        }
        let (lo, hi) = geom::bounds(&all);
        let size = (hi.x - lo.x).max(hi.y - lo.y).max(1e-6);
        let margin = match (a.number("margin", 0.0, 0.45)?, a.number("margin_length", 0.0, 1000.0)?) {
            (Some(m), _) => m,
            // Millimetres are so much of the sheet once it is fitted: m = s l / size, with s = 1 - 2 m.
            (None, Some(l)) => {
                let per = islands[0].1.scale * l / size;
                per / (1.0 + 2.0 * per)
            }
            _ => 0.0,
        };
        let k = (1.0 - 2.0 * margin) / size;
        let centre = v2(0.5, 0.5) - (lo + hi) * 0.5 * k;
        let places =
            islands.iter().map(|(_, p, _)| UvPlace { at: p.at * k + centre, scale: p.scale * k, ..*p });
        self.put_uv(places.collect())?;
        super::ok()
    }

    fn uv_reset(&mut self) -> CommandResult {
        self.doc.artwork.uv.clear();
        self.doc.artwork.uv_area = None;
        super::ok()
    }

    /// Which part of the table is the first tile.
    fn uv_area(&mut self, a: &Args<'_>) -> CommandResult {
        if a.flag("automatic")?.unwrap_or(false) {
            self.doc.artwork.uv_area = None;
            return super::ok();
        }
        let [lo, hi] = self.doc.artwork.uv_box(&self.doc.patterns);
        let c = limits::COORD;
        let lo = v2(a.number("left", -c, c)?.unwrap_or(lo.x), a.number("bottom", -c, c)?.unwrap_or(lo.y));
        let size = a.number("size", 10.0, c)?.unwrap_or(hi.x - lo.x);
        let hi = lo + v2(size, size);
        if hi.x > c || hi.y > c {
            return Err(refused("the area would leave the table"));
        }
        self.doc.artwork.uv_area = Some([lo, hi]);
        super::ok()
    }

    /// Lays the pieces side by side in a tile, as large as they fit.
    fn uv_pack(&mut self, a: &Args<'_>) -> CommandResult {
        let padding = a.number("padding", 0.001, 0.999)?.unwrap_or(0.005);
        let fidelity = a.integer("fidelity", 1, 5)?.unwrap_or(3) as usize;
        let keep = a.flag("keep_scale")?.unwrap_or(true);
        let thorough = a.flag("thorough")?.unwrap_or(false);
        let tile = v2(
            a.number("tile_u", -20.0, 20.0)?.unwrap_or(0.0).floor(),
            a.number("tile_v", -20.0, 20.0)?.unwrap_or(0.0).floor(),
        );
        let pieces: Vec<Pattern> = self.doc.patterns.clone();
        if pieces.is_empty() {
            return Err(refused("there are no pieces"));
        }
        // Without keeping their sizes, every piece takes about as much of the sheet.
        let own = |p: &Pattern| if keep { 1.0 } else { 300.0 / p.area().max(1.0).sqrt() };
        let turns: &[f32] = if thorough { &[0.0, 90.0, 180.0, 270.0] } else { &[0.0, 90.0] };
        let cells = [48, 80, 128, 192, 288][fidelity - 1];
        let shapes: Vec<Vec<Vec<Vec2>>> = pieces
            .iter()
            .map(|p| {
                let line: Vec<Vec2> = p.outline().into_iter().map(|q| q * own(p)).collect();
                turns.iter().map(|t| line.iter().map(|q| q.rotated(t.to_radians())).collect()).collect()
            })
            .collect();
        let size = |line: &[Vec2]| {
            let (lo, hi) = geom::bounds(line);
            hi - lo
        };
        let mut orders: Vec<Vec<usize>> = Vec::new();
        let by = |f: &dyn Fn(usize) -> f32| {
            let mut order: Vec<usize> = (0..pieces.len()).collect();
            order.sort_by(|&i, &j| f(j).total_cmp(&f(i)));
            order
        };
        orders.push(by(&|i| geom::signed_area(&shapes[i][0]).abs()));
        if thorough {
            orders.push(by(&|i| size(&shapes[i][0]).y));
            orders.push(by(&|i| size(&shapes[i][0]).x));
            orders.push(by(&|i| size(&shapes[i][0]).x.max(size(&shapes[i][0]).y)));
        }
        let area: f32 = shapes.iter().map(|s| geom::signed_area(&s[0]).abs()).sum();
        let mut best: Option<(f32, Vec<(usize, Vec2)>)> = None;
        // The largest scale at which they all fit, halving the doubt each time.
        let (mut lo, mut hi) = (0.0, 1.0 / area.max(1.0).sqrt());
        for _ in 0..if thorough { 11 } else { 9 } {
            let k = (lo + hi) * 0.5;
            match orders.iter().find_map(|o| lay(&shapes, o, k, padding, cells)) {
                Some(found) => {
                    best = Some((k, found));
                    lo = k;
                }
                None => hi = k,
            }
        }
        let (k, found) =
            best.ok_or_else(|| refused("the pieces do not fit with so much room between them"))?;
        let places = pieces.iter().zip(found).map(|(p, (turn, at))| UvPlace {
            pattern: p.id,
            at: at + tile,
            scale: k * own(p),
            angle: turns[turn],
        });
        self.put_uv(places.collect())?;
        Ok(Json::obj().with("filled", (area * k * k).into()))
    }

    // ---- pictures of it ------------------------------------------------------------------------

    /// The tiles a picture is asked of, by their lower left corner.
    fn tiles(&self, a: &Args<'_>) -> Result<Vec<Vec2>, CommandError> {
        Ok(match a.choice("tiles")? {
            Some("tile") => vec![v2(
                a.number("tile_u", -FAR, FAR)?.unwrap_or(0.0).floor(),
                a.number("tile_v", -FAR, FAR)?.unwrap_or(0.0).floor(),
            )],
            Some("all") => {
                let mut out: Vec<(i32, i32)> = Vec::new();
                for (_, _, line) in self.islands() {
                    let (lo, hi) = geom::bounds(&line);
                    for u in lo.x.floor() as i32..=(hi.x - 1e-4).floor() as i32 {
                        for v in lo.y.floor() as i32..=(hi.y - 1e-4).floor() as i32 {
                            out.push((u, v));
                        }
                    }
                }
                out.sort_unstable();
                out.dedup();
                if out.len() > 64 {
                    return Err(refused("the pieces lie on more than 64 tiles"));
                }
                out.into_iter().map(|(u, v)| v2(u as f32, v as f32)).collect()
            }
            _ => vec![Vec2::ZERO],
        })
    }

    /// The mesh of the pieces on the sheet, as lines.
    fn uv_snapshot(&mut self, a: &Args<'_>) -> CommandResult {
        let size = a.integer("size", 64, 4096)?.unwrap_or(1024) as usize;
        let smooth = a.flag("smooth")?.unwrap_or(true);
        let color = super::color(a, "color")?.unwrap_or([0.0; 3]).map(|c| (c * 255.0).round() as u8);
        self.ensure_cloth()?;
        let places: Vec<(Id, Affine)> = self.islands().iter().map(|i| (i.0.id, uv_affine(&i.1))).collect();
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let mut sides: Vec<(Vec2, Vec2)> = Vec::new();
        for piece in &cloth.pieces {
            let Some((_, m)) = places.iter().find(|p| p.0 == piece.pattern) else { continue };
            let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
            let mut own: Vec<(u32, u32)> = cloth.triangles[range]
                .iter()
                .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
                .map(|(i, j)| (i.min(j), i.max(j)))
                .collect();
            own.sort_unstable();
            own.dedup();
            let at = |i: u32| apply(m, cloth.flat[i as usize]);
            sides.extend(own.into_iter().map(|(i, j)| (at(i), at(j))));
        }
        let mut files = Vec::new();
        for tile in self.tiles(a)? {
            let mut p = Pixels::new(size as u32, size as u32, [color[0], color[1], color[2], 0]);
            for (from, to) in &sides {
                let on = |q: Vec2| v2((q.x - tile.x) * size as f32, (1.0 - (q.y - tile.y)) * size as f32);
                stroke(&mut p, on(*from), on(*to), smooth);
            }
            files.push(file(&name("uv", tile), &p));
        }
        Ok(Json::obj().with("files", Json::Arr(files)))
    }

    fn uv_bake(&mut self, a: &Args<'_>) -> CommandResult {
        let size = a.integer("size", 64, 4096)?.unwrap_or(1024) as usize;
        let fill = if a.flag("endless")?.unwrap_or(false) {
            size
        } else {
            a.integer("fill", 0, 256)?.unwrap_or(8) as usize
        };
        let what: Vec<&str> =
            a.text("maps")?.unwrap_or("color").split([',', ' ']).filter(|w| !w.is_empty()).collect();
        if let Some(wrong) = what.iter().find(|w| !BAKED.contains(w)) {
            return Err(CommandError::bad(format!(
                "'{wrong}' cannot be baked; what can is {}",
                BAKED.join(", ")
            )));
        }
        let tiles = self.tiles(a)?;
        if tiles.len() * what.len() * size * size > 200_000_000 {
            return Err(refused("that is too much to bake at once; ask for fewer tiles or a smaller size"));
        }
        let mut files = Vec::new();
        for tile in tiles {
            for (map, p) in what.iter().zip(self.baked(&what, tile, size, fill)) {
                files.push(file(&name(map, tile), &p));
            }
        }
        Ok(Json::obj().with("files", Json::Arr(files)))
    }

    /// What the pieces wear, laid out on a tile: a picture for each map asked for.
    fn baked(&mut self, what: &[&str], tile: Vec2, size: usize, fill: usize) -> Vec<Pixels> {
        let blank = |w: &&str| match *w {
            "normal" => [128, 128, 255, 0],
            "color" => [255, 255, 255, 0],
            _ => [0, 0, 0, 0],
        };
        let mut out: Vec<Pixels> =
            what.iter().map(|w| Pixels::new(size as u32, size as u32, blank(w))).collect();
        self.textures.forget_asked();
        for (p, place, line) in self.islands() {
            let worn = self.worn(
                &Run {
                    pattern: p.id,
                    fabric: p.fabric,
                    first_triangle: 0,
                    triangles: 0,
                    parts: [u32::MAX; 2],
                },
                true,
            );
            let back = inverse(&uv_affine(&place));
            let line: Vec<Vec2> = line
                .iter()
                .map(|q| v2((q.x - tile.x) * size as f32, (1.0 - (q.y - tile.y)) * size as f32))
                .collect();
            let pixel = 1.0 / (place.scale * size as f32);
            let (lo, hi) = geom::bounds(&line);
            for y in lo.y.max(0.0) as usize..(hi.y.ceil().max(0.0) as usize).min(size) {
                for (x0, x1) in spans(&line, y as f32 + 0.5) {
                    for x in x0.round().max(0.0) as usize..(x1.round().max(0.0) as usize).min(size) {
                        let uv = v2(
                            (x as f32 + 0.5) / size as f32 + tile.x,
                            1.0 - (y as f32 + 0.5) / size as f32 + tile.y,
                        );
                        let s = worn.unlit(apply(&back, uv), pixel, place.angle);
                        for (map, to) in what.iter().zip(&mut out) {
                            let grey = |v: f32| [v, v, v].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                            let c = match *map {
                                "color" => s.color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8),
                                "normal" => {
                                    s.normal.map(|v| ((v + 1.0) * 127.5).round().clamp(0.0, 255.0) as u8)
                                }
                                "roughness" => grey(s.roughness),
                                "metalness" => grey(s.metalness),
                                _ => grey(s.opacity),
                            };
                            let i = (y * size + x) * 4;
                            to.rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                        }
                    }
                }
            }
        }
        for p in &mut out {
            spread(p, fill);
        }
        out
    }

    /// Makes the parts of an export use the sheet: every piece with its place on it, and one set of pictures.
    pub(super) fn onto_sheet(&mut self, parts: &mut Vec<Part>, size: usize) -> Vec<Picture> {
        parts.retain(|p| !p.printed);
        let islands = self.islands();
        let (pieces, flat) = {
            let cloth = self.cloth.as_ref().expect("there is cloth to export");
            (cloth.pieces.clone(), cloth.flat.clone())
        };
        for (piece, part) in pieces.iter().zip(parts.iter_mut()) {
            let Some((_, place, _)) = islands.iter().find(|i| i.0.id == piece.pattern) else { continue };
            let m = uv_affine(place);
            let own = &flat[piece.first_point as usize..(piece.first_point + piece.point_count) as usize];
            let uv = own.iter().map(|&q| apply(&m, q)).map(|q| v2(q.x, 1.0 - q.y));
            // Cloth with its thickness has its points twice.
            part.uv = uv.clone().chain(uv).take(part.positions.len()).collect();
            part.pictures = [Some(0), Some(1), Some(2)];
            (part.material, part.color) = ("Garment".into(), [1.0; 3]);
            (part.roughness, part.metalness, part.opacity) = (1.0, 1.0, 1.0);
            part.emission = [0.0; 3];
            part.clear = false;
        }
        let made =
            self.baked(&["color", "opacity", "roughness", "metalness", "normal"], Vec2::ZERO, size, 16);
        let [color, opacity, rough, metal, normal] =
            <[Pixels; 5]>::try_from(made).expect("five were asked for");
        let mut whole = color;
        let mut surface = Pixels::new(size as u32, size as u32, [255; 4]);
        let mut clear = false;
        for i in 0..size * size {
            // Outside the pieces nothing is seen, and cloth there must not look like a hole.
            let seen = if opacity.rgba[i * 4 + 3] == 0 { 255 } else { opacity.rgba[i * 4] };
            clear |= seen < 255;
            whole.rgba[i * 4 + 3] = seen;
            surface.rgba[i * 4 + 1] = rough.rgba[i * 4];
            surface.rgba[i * 4 + 2] = metal.rgba[i * 4];
        }
        parts.iter_mut().take(pieces.len()).for_each(|p| p.clear = clear);
        let sheets = [
            ("garment_color.png", whole, clear),
            ("garment_surface.png", surface, false),
            ("garment_normal.png", normal, false),
        ];
        sheets
            .into_iter()
            .map(|(name, p, clear)| Picture {
                key: String::new(),
                name: name.into(),
                png: if clear {
                    crate::png::encode(p.width, p.height, 4, &p.rgba)
                } else {
                    crate::png::encode(p.width, p.height, 3, &crate::render::opaque(&p.rgba))
                },
                size: [p.width, p.height],
                clear,
            })
            .collect()
    }
}

/// What is at a place of a piece, without any light on it. `turn` is how the piece is turned on the sheet.
pub(super) struct Bare {
    color: [f32; 3],
    opacity: f32,
    roughness: f32,
    metalness: f32,
    normal: [f32; 3],
}

impl Worn {
    fn unlit(&self, flat: Vec2, pixel: f32, turn: f32) -> Bare {
        let read = |m: &crate::render::Material, at: Vec2| {
            let under = m.laid.map_or(at, |l| apply(&l, flat));
            let sheet = |k: usize, at: Vec2, lay: &Affine| {
                let t = m.sheets[k].as_ref()?.texture.as_ref()?;
                let wide = lay[0].hypot(lay[3]) * t.levels[0].width as f32;
                Some(t.sample(at.x, at.y, (pixel * wide).max(1.0).log2()))
            };
            let lay = m.laid.as_ref().unwrap_or(&m.onto);
            let c = sheet(0, at, &m.onto).unwrap_or([1.0; 4]);
            let s = sheet(1, under, lay).unwrap_or([1.0; 4]);
            let n = sheet(2, under, lay).map_or([0.0, 0.0, 1.0], |n| [0, 1, 2].map(|k| n[k] * 2.0 - 1.0));
            // From the picture's right and up to the sheet's.
            let side = (lay[0] * lay[4] - lay[1] * lay[3]).signum();
            let (t, b) = (v2(lay[4], -lay[3]) * side, v2(lay[1], -lay[0]) * side);
            let lean = (t.normalized() * n[0] + b.normalized() * n[1]).rotated(turn.to_radians());
            Bare {
                color: [0, 1, 2].map(|k| m.warp[k] * c[k]),
                opacity: m.opacity * c[3],
                roughness: m.roughness * s[1],
                metalness: if m.kind == crate::render::METAL { s[2] } else { m.metalness * s[2] },
                normal: [lean.x, lean.y, n[2]],
            }
        };
        let m = &self.sides[0];
        let mut out = read(m, apply(&m.onto, flat));
        for d in self.decals.iter().filter(|d| !d.back) {
            let Some((at, fill)) = d.place(apply(&d.material.onto, flat)) else { continue };
            let mut over = read(&d.material, at);
            if fill {
                (over.color, over.opacity) = (d.fill_color, d.material.opacity);
            }
            let k = over.opacity;
            let mix = |a: f32, b: f32| a + (b - a) * k;
            out.color = [0, 1, 2].map(|i| mix(out.color[i], over.color[i]));
            out.normal = [0, 1, 2].map(|i| mix(out.normal[i], over.normal[i]));
            out.roughness = mix(out.roughness, over.roughness);
            out.metalness = mix(out.metalness, over.metalness);
            out.opacity = k + out.opacity * (1.0 - k);
        }
        out
    }
}

/// Where a row crosses a closed line, from where to where it is inside.
fn spans(line: &[Vec2], y: f32) -> Vec<(f32, f32)> {
    let n = line.len();
    let mut at: Vec<f32> = (0..n)
        .filter_map(|i| {
            let (a, b) = (line[i], line[(i + 1) % n]);
            ((a.y > y) != (b.y > y)).then(|| a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x))
        })
        .collect();
    at.sort_by(f32::total_cmp);
    at.chunks_exact(2).map(|c| (c[0], c[1])).collect()
}

/// Whether two outlines have any of the sheet in common. Touching is not.
fn overlap(a: &[Vec2], b: &[Vec2]) -> bool {
    let ((al, ah), (bl, bh)) = (geom::bounds(a), geom::bounds(b));
    if ah.x <= bl.x || bh.x <= al.x || ah.y <= bl.y || bh.y <= al.y {
        return false;
    }
    let crosses = |p: Vec2, q: Vec2, r: Vec2, s: Vec2| {
        let side = |a: Vec2, b: Vec2, c: Vec2| (b - a).cross(c - a);
        side(p, q, r) * side(p, q, s) < -1e-14 && side(r, s, p) * side(r, s, q) < -1e-14
    };
    let edges =
        |l: &[Vec2]| -> Vec<(Vec2, Vec2)> { (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).collect() };
    let (ea, eb) = (edges(a), edges(b));
    ea.iter().any(|e| eb.iter().any(|f| crosses(e.0, e.1, f.0, f.1)))
        || geom::point_in_polygon(a[0], b)
        || geom::point_in_polygon(b[0], a)
}

/// Where a shape may go: its turn, the cell of its corner, its origin there, and the cells of each row it
/// takes.
type Spot = (usize, usize, usize, Vec2, Vec<Vec<usize>>);

/// Lays shapes scaled by `k` in a square, cell by cell: each at the lowest place it fits, then the leftmost.
/// For each shape, in their own order, which of its turns and where its origin is.
fn lay(
    shapes: &[Vec<Vec<Vec2>>],
    order: &[usize],
    k: f32,
    padding: f32,
    cells: usize,
) -> Option<Vec<(usize, Vec2)>> {
    let cell = 1.0 / cells as f32;
    let room = (padding / cell).ceil() as usize;
    let mut taken = vec![false; cells * cells];
    let mut out = vec![(0, Vec2::ZERO); shapes.len()];
    for &i in order {
        let mut best: Option<Spot> = None;
        for (turn, line) in shapes[i].iter().enumerate() {
            let line: Vec<Vec2> = line.iter().map(|q| *q * k).collect();
            let (lo, hi) = geom::bounds(&line);
            let (w, h) = (((hi.x - lo.x) / cell).ceil() as usize, ((hi.y - lo.y) / cell).ceil() as usize);
            if w + 2 * room > cells || h + 2 * room > cells || w == 0 || h == 0 {
                continue;
            }
            // Every cell the shape touches: what three rows through it cross, with what lies between.
            let rows: Vec<Vec<usize>> = (0..h)
                .map(|y| {
                    let mut row = vec![false; w];
                    for part in [0.02, 0.5, 0.98] {
                        for (x0, x1) in spans(&line, lo.y + (y as f32 + part) * cell) {
                            let from = ((x0 - lo.x) / cell).floor().max(0.0) as usize;
                            let to = (((x1 - lo.x) / cell).floor() as usize).min(w - 1);
                            row[from..=to].fill(true);
                        }
                    }
                    (0..w).filter(|&x| row[x]).collect()
                })
                .collect();
            let fits = |x: usize, y: usize| {
                rows.iter()
                    .enumerate()
                    .all(|(dy, row)| row.iter().all(|dx| !taken[(y + dy) * cells + x + dx]))
            };
            let place = (room..=cells - room - h)
                .flat_map(|y| (room..=cells - room - w).map(move |x| (x, y)))
                .find(|&(x, y)| fits(x, y));
            if let Some((x, y)) = place {
                if best.as_ref().is_none_or(|b| (y + h, x) < (b.2 + b.4.len(), b.1)) {
                    best = Some((turn, x, y, v2(x as f32 * cell, y as f32 * cell) - lo, rows));
                }
            }
        }
        let (turn, x, y, at, rows) = best?;
        for (dy, row) in rows.iter().enumerate() {
            for dx in row {
                // With the room round it.
                for ry in (y + dy).saturating_sub(room)..=(y + dy + room).min(cells - 1) {
                    let from = (x + dx).saturating_sub(room);
                    taken[ry * cells + from..=ry * cells + (x + dx + room).min(cells - 1)].fill(true);
                }
            }
        }
        out[i] = (turn, at);
    }
    Some(out)
}

/// Draws a line a pixel wide.
fn stroke(p: &mut Pixels, a: Vec2, b: Vec2, smooth: bool) {
    let (w, h) = (p.width as i32, p.height as i32);
    let steps = ((b - a).length() * if smooth { 1.0 } else { 1.5 }).ceil().clamp(1.0, 20_000.0) as i32;
    let d = b - a;
    let length = d.length().max(1e-6);
    for i in 0..=steps {
        let q = a + d * (i as f32 / steps as f32);
        let (x, y) = (q.x.floor() as i32, q.y.floor() as i32);
        let reach = i32::from(smooth);
        for (px, py) in (-reach..=reach).flat_map(|i| (-reach..=reach).map(move |j| (x + i, y + j))) {
            if px < 0 || py < 0 || px >= w || py >= h {
                continue;
            }
            let c = v2(px as f32 + 0.5, py as f32 + 0.5) - a;
            let off = if smooth { (c.cross(d) / length).abs() } else { 0.0 };
            let alpha = &mut p.rgba[((py * w + px) * 4 + 3) as usize];
            *alpha = (*alpha).max(((1.2 - off).clamp(0.0, 1.0) * 255.0) as u8);
        }
    }
}

/// Carries the colours of the pieces on into what is beside them, so many pixels; what is left is see-through.
fn spread(p: &mut Pixels, most: usize) {
    let (w, h) = (p.width as usize, p.height as usize);
    let mut front: Vec<usize> = (0..w * h).filter(|i| p.rgba[i * 4 + 3] > 0).collect();
    for _ in 0..most {
        let mut next = Vec::new();
        for i in front {
            let (x, y) = (i % w, i / w);
            let beside = [
                (x > 0, i.wrapping_sub(1)),
                (x + 1 < w, i + 1),
                (y > 0, i.wrapping_sub(w)),
                (y + 1 < h, i + w),
            ];
            for (there, j) in beside {
                if there && p.rgba[j * 4 + 3] == 0 {
                    p.rgba.copy_within(i * 4..i * 4 + 4, j * 4);
                    next.push(j);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        front = next;
    }
}

fn name(what: &str, tile: Vec2) -> String {
    if tile == Vec2::ZERO {
        format!("{what}.png")
    } else {
        format!("{what}_{}_{}.png", tile.x, tile.y)
    }
}

fn file(name: &str, p: &Pixels) -> Json {
    let png = crate::png::encode(p.width, p.height, 4, &p.rgba);
    Json::obj().with("name", Json::str(name)).with("data", Json::str(cc_core::base64::encode(&png)))
}
