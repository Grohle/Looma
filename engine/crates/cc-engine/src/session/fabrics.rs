//! What the garment is made of, to the eye: pictures, the materials of fabrics and their sides, how a
//! design lies on each piece, graphics, prints, and the sheet for textures. The data is
//! `cc_core::artwork` and `cc_core::material`.
//!
//! `worn` puts all of it together for one piece, ready to draw; the engine's own pictures use it as it is
//! and the interface gets it as data (`fabric.drawing`) with the sheets it names (`sheet`), so the table,
//! the fitting room and the pictures show the same.

mod colors;
mod compose;
mod export;
mod files;
mod graphics;
mod looks;
mod measured;
mod pieces;
mod relief;
mod roll;
mod seamless;
mod uv;

use super::seeing::Run;
use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::render::{Decal, Material, Sheet, Worn};
use crate::textures::{layout, Recipe};
use cc_core::artwork::{onto_fabric, Fill, Graphic, Ink, Tile};
use cc_core::doc::{EdgeRef, Fabric, Id, Look, Pattern, Seam};
use cc_core::geom;
use cc_core::image::Pixels;
use cc_core::json::Json;
use cc_core::material::{self, after, onto_picture, Affine, Kind, Slot};
use cc_core::math::{v2, Vec2};
use cc_core::project::{color_from_hex, color_to_hex};
use cc_core::trims::Face;

pub use colors::MODES as COLOR_MODES;
pub use compose::BLENDS;
pub use files::PARTS;
pub use graphics::ORDERS;
pub use looks::SIDES;
pub use pieces::AXES;
pub use seamless::{KINDS as SEAMLESS_KINDS, MAPS as SEAMLESS_MAPS};
pub use uv::TILES;

pub(super) fn ok() -> CommandResult {
    Ok(Json::obj())
}

pub(super) fn refused(why: impl Into<String>) -> CommandError {
    CommandError::refused(why.into())
}

/// A colour argument.
pub(super) fn color(a: &Args<'_>, name: &str) -> Result<Option<[f32; 3]>, CommandError> {
    let wrong = || CommandError::bad("the colour must look like #a1b2c3");
    a.text(name)?.map(|t| color_from_hex(t).ok_or_else(wrong)).transpose()
}

impl Session {
    pub(super) fn edit_fabrics(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let before = self.repeats();
        let out = self
            .edit_looks(id, a)
            .or_else(|| self.edit_shelf(id, a))
            .or_else(|| self.edit_on_pieces(id, a))
            .or_else(|| self.edit_graphics(id, a))
            .or_else(|| self.edit_uv(id, a))
            .or_else(|| self.edit_colors(id, a));
        // Whatever changed how a fabric's design repeats, a picture or a print, the roll repeats with it;
        // a repeat typed for the roll stays until then.
        if matches!(out, Some(Ok(_))) {
            for (fabric, now) in self.repeats() {
                if before.iter().all(|b| *b != (fabric, now)) {
                    self.tell_roll(fabric);
                }
            }
        }
        out
    }

    /// How often the design of each fabric repeats.
    fn repeats(&self) -> Vec<(Id, Vec2)> {
        self.doc.fabrics.iter().map(|f| (f.id, self.own_repeat(f))).collect()
    }

    /// How often a fabric's design repeats across and along, made up: its face's picture and the prints on
    /// its face together.
    pub(super) fn own_repeat(&self, f: &Fabric) -> Vec2 {
        let mut out = f.look.material.repeat();
        for p in self.doc.artwork.prints.iter().filter(|p| p.fabric == f.id && p.face != Face::Back) {
            let ((w, h), _) = layout(p);
            let one = material::lattice(v2(w, h), p.material.angle);
            out = v2(material::common_repeat(out.x, one.x), material::common_repeat(out.y, one.y));
        }
        out
    }

    pub(super) fn query_fabrics(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "fabric.drawing" => self.drawing(a),
            "fabric.design" => self.design_of(a),
            "fabric.export-gltf" => self.fabric_export_gltf(a),
            "export.obj-set" => self.export_obj_set(a),
            _ => {
                return self
                    .query_shelf(id, a)
                    .or_else(|| self.query_roll(id, a))
                    .or_else(|| self.query_colors(id, a))
                    .or_else(|| self.query_seamless(id, a))
                    .or_else(|| self.query_compose(id, a))
                    .or_else(|| self.query_graphics(id, a))
                    .or_else(|| self.query_uv(id, a))
            }
        })
    }

    pub(super) fn need_fabric(&mut self, a: &Args<'_>) -> Result<&mut Fabric, CommandError> {
        let id = a.need_id("fabric")?;
        self.doc.fabric_mut(id).ok_or_else(|| CommandError::not_found("fabric", id))
    }

    // ---- what a piece wears ----------------------------------------------------------------------

    /// A sheet by its key: for the interface, which keeps its own copies.
    pub fn sheet(&mut self, key: &str) -> Option<Pixels> {
        self.textures.sheet(&self.doc.artwork, key)
    }

    fn sheets(&mut self, recipes: [Option<Recipe>; 3], textures: bool) -> [Option<Sheet>; 3] {
        recipes.map(|r| {
            let key = self.textures.ask(&self.doc.artwork, r?)?;
            let texture = if textures { self.textures.texture(&self.doc.artwork, &key) } else { None };
            Some(Sheet { key, texture })
        })
    }

    /// A material with the colour it has, laid by `onto` on a piece whose fabric lies by `fabric`.
    fn ready(
        &mut self,
        color: [f32; 3],
        look: &Look,
        ink: Ink,
        (fabric, onto): (Affine, Affine),
        textures: bool,
    ) -> Material {
        let m = look.material;
        let recipes = [Recipe::Color(m, color, ink), Recipe::Surface(m), Recipe::Normal(m)];
        let sheets = self.sheets(recipes.map(Some), textures);
        let mut colors = m.colors;
        if m.kind == Kind::Iridescent && m.amounts[0] != 0.0 {
            colors = colors.map(|c| turned(c, m.amounts[0]));
        }
        // A picture whose own colour was exchanged already has the new one.
        let own = m.recolor == material::Recolor::Switch && m.map(Slot::Color).is_some();
        Material {
            warp: if own { [1.0; 3] } else { color },
            weft: look.weft_color,
            weave: crate::render::weave_number(look.weave),
            threads_per_mm: look.threads_per_cm * 0.1,
            depth: look.depth,
            fuzz: look.fuzz,
            roughness: look.roughness,
            kind: m.kind as u32,
            metalness: m.metalness,
            reflection: m.reflection,
            specular: m.specular,
            opacity: m.opacity,
            emission: m.emission,
            colors,
            amounts: m.amounts,
            onto,
            fabric,
            laid: None,
            sheets,
        }
    }

    /// From a piece's coordinates to the pictures of a look of its fabric.
    fn lay(&self, p: &Pattern, m: &material::Material, fabric: &Affine) -> Affine {
        match m.unified {
            None => after(&m.to_picture(), fabric),
            Some([u, v]) => {
                let art = &self.doc.artwork;
                let place = art.uv_place(p, art.uv_box(&self.doc.patterns));
                after(&[1.0 / u, 0.0, 0.0, 0.0, -1.0 / v, 1.0], &uv_affine(&place))
            }
        }
    }

    /// How a run of triangles of the cloth is dressed. With `textures` the sheets are there to be read.
    pub(super) fn worn(&mut self, run: &Run, textures: bool) -> Worn {
        let fallback = Fabric::new(0, "");
        let fabric = self.doc.fabric(run.fabric).unwrap_or(&fallback).clone();
        let Some(piece) = self.doc.pattern(run.pattern).cloned() else {
            let flat = Material::flat(fabric.color);
            return Worn {
                first_triangle: run.first_triangle,
                sides: [flat.clone(), flat.clone(), flat],
                parts: run.parts,
                decals: Vec::new(),
            };
        };
        let on = onto_fabric(&piece, self.doc.artwork.piece(piece.id).at);
        let sides = [0, 1, 2].map(|k| {
            let (color, look) = fabric.side(k);
            let look = *look;
            let mut m =
                self.ready(color, &look, Ink::Plain, (on, self.lay(&piece, &look.material, &on)), textures);
            if fabric.sides == [None; 2] && k > 0 {
                m.sheets[0] = m.sheets[0].take();
            }
            m
        });
        let mut decals = self.printed(&piece, &fabric, &on, &sides, textures);
        decals.extend(self.placed(&piece, &on, &sides, textures));
        Worn { first_triangle: run.first_triangle, sides, parts: run.parts, decals }
    }

    /// The prints of a piece's fabric.
    fn printed(
        &mut self,
        piece: &Pattern,
        fabric: &Fabric,
        on: &Affine,
        sides: &[Material; 3],
        textures: bool,
    ) -> Vec<Decal> {
        let prints: Vec<_> =
            self.doc.artwork.prints.iter().filter(|p| p.fabric == fabric.id).cloned().collect();
        let mut out = Vec::new();
        for p in prints {
            let ((w, h), _) = layout(&p);
            let m = &p.material;
            let look = Look {
                material: *m,
                roughness: p.roughness,
                weave: cc_core::doc::Weave::Smooth,
                fuzz: 0.0,
                depth: 0.0,
                ..fabric.look
            };
            let onto = after(&onto_picture(v2(w, h), m.at + p.shift, m.angle, m.flip), on);
            let mut made = self.ready(p.color, &look, Ink::Plain, (*on, onto), false);
            made.sheets = self.sheets([Some(Recipe::Print(Box::new(p.clone()))), None, None], textures);
            if made.sheets[0].is_none() {
                continue;
            }
            for back in faces(p.face) {
                let mut made = made.clone();
                if p.blend {
                    take_cloth(&mut made, &sides[usize::from(back)]);
                }
                out.push(Decal {
                    material: made,
                    back,
                    frame: [0.0, 0.0, 1.0, 1.0],
                    tile: [true; 2],
                    fill: 0,
                    fill_color: [1.0; 3],
                    lift: 0.0,
                });
            }
        }
        let _ = piece;
        out
    }

    /// The graphics on a piece: its own, and those that come over its seams.
    fn placed(&mut self, piece: &Pattern, on: &Affine, sides: &[Material; 3], textures: bool) -> Vec<Decal> {
        let mut out = Vec::new();
        for (g, way) in self.graphics_on(piece.id) {
            let Some(style) = self.style_shown(&g).cloned() else { continue };
            let m = &style.material;
            let mut onto = after(&g.to_picture(m.size), &way);
            let look = Look {
                weave: cc_core::doc::Weave::Smooth,
                fuzz: 0.0,
                depth: 0.0,
                roughness: style.roughness,
                material: *m,
                ..Look::default()
            };
            let frame = g.frame();
            let outside = frame.iter().zip([0.0, 0.0, 1.0, 1.0]).any(|(f, w)| (f - w).abs() > 1e-4);
            for back in faces(g.face) {
                if back {
                    // Seen from behind, left and right change places.
                    (0..3).for_each(|k| onto[k] = -onto[k]);
                    onto[2] += 1.0;
                }
                let mut made = self.ready(style.color, &look, style.ink, (*on, onto), textures);
                if style.ink == Ink::Blend {
                    take_cloth(&mut made, &sides[usize::from(back)]);
                }
                if style.ink == Ink::Foil {
                    (made.kind, made.roughness) = (Kind::Metal as u32, 0.24);
                }
                out.push(Decal {
                    material: made,
                    back,
                    frame,
                    tile: [
                        matches!(g.tile, Tile::Row | Tile::All),
                        matches!(g.tile, Tile::Column | Tile::All),
                    ],
                    fill: if g.cropped && outside { g.fill as u32 } else { Fill::Clear as u32 },
                    fill_color: g.fill_color,
                    lift: g.lift,
                });
            }
        }
        out
    }

    /// The style a graphic shows: another one in the size the garment is worn in, if it has one for it.
    pub(super) fn style_shown(&self, g: &Graphic) -> Option<&cc_core::artwork::GraphicStyle> {
        let worn = &self.doc.production.worn;
        let of_size =
            g.per_size.iter().find(|(size, _)| worn.contains(size)).map(|(_, s)| *s).or_else(|| {
                // The size that is drawn is nowhere in `worn`.
                let graded = self.doc.production.graded(g.pattern)?;
                let group = self.doc.production.group(graded.group)?;
                let base = !group.sizes.iter().any(|s| worn.contains(&s.id));
                g.per_size.iter().find(|(size, _)| base && *size == group.base).map(|(_, s)| *s)
            });
        self.doc.artwork.style(of_size.unwrap_or(g.style))
    }

    /// Every graphic that shows on a piece, from the lowest, with how the piece's coordinates are the ones
    /// of the piece it was placed on.
    fn graphics_on(&self, pattern: Id) -> Vec<(Graphic, Affine)> {
        let still = crate::render::STILL;
        let mut out = Vec::new();
        for g in &self.doc.artwork.graphics {
            if g.pattern == pattern {
                out.push((g.clone(), still));
            } else if g.over && g.per_size.is_empty() && g.tile == Tile::None {
                let way = self.across_seams(g.pattern, 6).into_iter().find(|(p, _)| *p == pattern);
                let size = self.style_shown(g).map(|s| s.material.size);
                if let (Some((_, way)), Some(size)) = (way, size) {
                    let reach = self.doc.pattern(pattern).is_some_and(|p| touches(p, &way, &g.corners(size)));
                    if reach {
                        out.push((g.clone(), way));
                    }
                }
            }
        }
        out
    }

    /// The pieces sewn to one, and to those, with how their coordinates continue the first one's as if they
    /// were laid edge to edge.
    pub(super) fn across_seams(&self, from: Id, most: usize) -> Vec<(Id, Affine)> {
        let mut out: Vec<(Id, Affine)> = vec![(from, crate::render::STILL)];
        let mut next = 0;
        while next < out.len() && out.len() <= most {
            let (here, way) = out[next];
            for seam in &self.doc.seams {
                for first in [true, false] {
                    let (near, far) = if first { (seam.a, seam.b) } else { (seam.b, seam.a) };
                    if near.pattern != here || out.iter().any(|(p, _)| *p == far.pattern) {
                        continue;
                    }
                    if let Some(step) = self.beside(seam, first) {
                        out.push((far.pattern, after(&way, &step)));
                    }
                }
            }
            next += 1;
        }
        out.remove(0);
        out
    }

    /// How the coordinates of one side of a seam continue the other's when the two edges are laid on each
    /// other: from the far piece's to the near one's. Nothing when they are not of a length.
    pub(super) fn beside(&self, seam: &Seam, first: bool) -> Option<Affine> {
        let ends = |e: EdgeRef, span: [f32; 2]| -> Option<(Vec2, Vec2)> {
            let line = self.doc.edge_polyline(e)?;
            Some((geom::point_at(&line, span[0]), geom::point_at(&line, span[1])))
        };
        let (la, lb) = self.doc.seam_lengths(seam);
        if (la - lb).abs() > (0.03 * la.max(lb)).max(3.0) {
            return None;
        }
        let (a, b) = (ends(seam.a, seam.span_a)?, ends(seam.b, seam.span_b)?);
        let ((n0, n1), (f0, f1)) = if first { (a, b) } else { (b, a) };
        // Edges that face each other run opposite ways.
        let (f0, f1) = if seam.flip { (f0, f1) } else { (f1, f0) };
        let angle = |d: Vec2| d.y.atan2(d.x);
        if (n1 - n0).length() < 1.0 || (f1 - f0).length() < 1.0 {
            return None;
        }
        let (s, c) = (angle(n1 - n0) - angle(f1 - f0)).sin_cos();
        let (middle, to) = ((f0 + f1) * 0.5, (n0 + n1) * 0.5);
        Some([c, -s, to.x - (c * middle.x - s * middle.y), s, c, to.y - (s * middle.x + c * middle.y)])
    }

    // ---- for the interface -----------------------------------------------------------------------

    /// Everything that is drawn on cloth, as data, for every piece; with `colorway`, as it is in that one.
    fn drawing(&mut self, a: &Args<'_>) -> CommandResult {
        let before = match a.id("colorway")? {
            None => None,
            Some(id) => {
                let found = self.doc.production.colorways.iter().find(|c| c.id == id).cloned();
                let looks = found.ok_or_else(|| CommandError::not_found("colourway", id))?.looks;
                let before = self.doc.clone();
                self.dress(&looks);
                Some(before)
            }
        };
        self.textures.forget_asked();
        let runs: Vec<Run> = self
            .doc
            .patterns
            .iter()
            .map(|p| Run {
                pattern: p.id,
                fabric: p.fabric,
                first_triangle: 0,
                triangles: 0,
                parts: [u32::MAX; 2],
            })
            .collect();
        let mut pieces = Vec::new();
        for r in &runs {
            let w = self.worn(r, false);
            let decals = w.decals.iter().map(decal_json).collect();
            pieces.push(
                Json::obj()
                    .with("pattern", r.pattern.into())
                    .with("sides", Json::Arr(w.sides.iter().map(material_json).collect()))
                    .with("own", self.doc.fabric(r.fabric).is_some_and(|f| f.sides[0].is_some()).into())
                    .with("decals", Json::Arr(decals)),
            );
        }
        // For the lists: each fabric as a swatch, and each picture.
        let fabrics = self.doc.fabrics.clone();
        let mut swatches = Vec::new();
        for f in &fabrics {
            let still = crate::render::STILL;
            let onto = f.look.material.to_picture();
            let m = self.ready(f.color, &f.look, Ink::Plain, (still, onto), false);
            swatches.push(Json::obj().with("fabric", f.id.into()).with("material", material_json(&m)));
        }
        let mut images = Vec::new();
        for id in self.doc.artwork.images.iter().map(|i| i.id).collect::<Vec<_>>() {
            let mut m = material::Material::default();
            m.maps[0] = Some(id);
            let key = self.textures.ask(&self.doc.artwork, Recipe::Color(m, [1.0; 3], Ink::Plain));
            images.push(Json::obj().with("image", id.into()).with("key", key.map_or(Json::Null, Json::str)));
        }
        let mut styles = Vec::new();
        for s in self.doc.artwork.styles.clone() {
            let key = self.textures.ask(&self.doc.artwork, Recipe::Color(s.material, s.color, s.ink));
            styles
                .push(Json::obj().with("style", s.id.into()).with("key", key.map_or(Json::Null, Json::str)));
        }
        if let Some(before) = before {
            self.doc = before;
        }
        Ok(Json::obj()
            .with("pieces", Json::Arr(pieces))
            .with("fabrics", Json::Arr(swatches))
            .with("images", Json::Arr(images))
            .with("styles", Json::Arr(styles)))
    }

    /// The design of a fabric for who lays pieces on it: its picture, how large a repeat is on the roll, how
    /// it is turned, and where on each piece a repeat starts.
    ///
    /// The picture belongs on the roll with the lower left corner of a repeat at (0, 0); a piece laid by
    /// `marker` lies on the design when its `mark` falls on a corner of a repeat.
    fn design_of(&mut self, a: &Args<'_>) -> CommandResult {
        let fabric = self.need_fabric(a)?.clone();
        let m = fabric.look.material;
        let key = self.textures.ask(&self.doc.artwork, Recipe::Color(m, fabric.color, Ink::Plain));
        let roll = self.doc.production.roll(fabric.id);
        let larger = |percent: f32| {
            if self.doc.production.marker.shrink {
                1.0 / (1.0 - percent / 100.0)
            } else {
                1.0
            }
        };
        let grown = v2(larger(roll.shrink_weft), larger(roll.shrink_warp));
        let marks = self.doc.patterns.iter().filter(|p| p.fabric == fabric.id).map(|p| {
            let at = self.doc.artwork.design_mark(p, &fabric);
            Json::obj().with("pattern", p.id.into()).with("at", pair(at))
        });
        Ok(Json::obj()
            .with("key", key.map_or(Json::Null, Json::str))
            .with("color", Json::str(color_to_hex(fabric.color)))
            .with("size", pair(m.size))
            // What the fabric is larger on the roll than made up, across and along.
            .with("grown", pair(grown))
            .with("angle", m.angle.into())
            .with("flip", Json::Arr(m.flip.iter().map(|&f| f.into()).collect()))
            .with("repeat", pair(roll.repeat))
            .with("ownRepeat", pair(self.own_repeat(&fabric)))
            .with("marks", Json::Arr(marks.collect())))
    }

    /// After the picture of a fabric's face changed: the roll repeats as it does.
    pub(super) fn tell_roll(&mut self, fabric: Id) {
        let Some(f) = self.doc.fabric(fabric) else { return };
        let own = self.own_repeat(f);
        let mut roll = self.doc.production.roll(fabric);
        // On the roll the cloth is larger by what it will shrink.
        let larger = |percent: f32| {
            if self.doc.production.marker.shrink {
                1.0 / (1.0 - percent / 100.0)
            } else {
                1.0
            }
        };
        let repeat = v2(own.x * larger(roll.shrink_weft), own.y * larger(roll.shrink_warp));
        if roll.repeat != repeat && repeat.x <= 5_000.0 && repeat.y <= 5_000.0 {
            roll.repeat = repeat;
            let p = &mut self.doc.production;
            p.rolls.retain(|r| r.fabric != fabric);
            p.rolls.push(roll);
        }
    }
}

/// The colours of a hue turned by some degrees, keeping how light and how strong they are.
fn turned(c: [f32; 3], degrees: f32) -> [f32; 3] {
    let (s, k) = degrees.to_radians().sin_cos();
    let third = (1.0 - k) / 3.0;
    let root = s * (1.0f32 / 3.0).sqrt();
    let m = [k + third, third - root, third + root];
    [0, 1, 2].map(|i| (c[i] * m[0] + c[(i + 1) % 3] * m[1] + c[(i + 2) % 3] * m[2]).clamp(0.0, 1.0))
}

/// Two numbers of a list.
fn text_fields(json: &Json) -> Option<[f32; 2]> {
    let list = json.as_array()?;
    let [a, b] = list else { return None };
    Some([a.as_f32().filter(|v| *v > 0.0)?, b.as_f32().filter(|v| *v > 0.0)?])
}

/// Gives ink the relief and the shine of the cloth it is on.
fn take_cloth(m: &mut Material, cloth: &Material) {
    m.roughness = cloth.roughness;
    (m.kind, m.amounts) = (cloth.kind, cloth.amounts);
    (m.weave, m.threads_per_mm, m.depth, m.fuzz) =
        (cloth.weave, cloth.threads_per_mm, cloth.depth, cloth.fuzz);
    m.metalness = cloth.metalness;
    m.laid = Some(cloth.laid.unwrap_or(cloth.onto));
    m.sheets[1] = cloth.sheets[1].clone();
    m.sheets[2] = cloth.sheets[2].clone();
}

/// From a piece's coordinates to the sheet for textures, v up.
pub(super) fn uv_affine(u: &cc_core::artwork::UvPlace) -> Affine {
    let (s, c) = u.angle.to_radians().sin_cos();
    [c * u.scale, -s * u.scale, u.at.x, s * u.scale, c * u.scale, u.at.y]
}

fn faces(face: Face) -> Vec<bool> {
    match face {
        Face::Front => vec![false],
        Face::Back => vec![true],
        Face::Both => vec![false, true],
    }
}

/// Whether what lies between four corners can be on a piece whose coordinates lead there by `way`.
fn touches(p: &Pattern, way: &Affine, corners: &[Vec2; 4]) -> bool {
    let there: Vec<Vec2> = p.outline().into_iter().map(|q| material::apply(way, q)).collect();
    let ((a, b), (c, d)) = (geom::bounds(&there), geom::bounds(corners));
    a.x < d.x && c.x < b.x && a.y < d.y && c.y < b.y
}

pub(super) fn pair(p: Vec2) -> Json {
    Json::Arr(vec![Json::f32(p.x), Json::f32(p.y)])
}

fn numbers(v: &[f32]) -> Json {
    Json::Arr(v.iter().map(|&x| Json::f32(x)).collect())
}

fn material_json(m: &Material) -> Json {
    let hex = |c: [f32; 3]| Json::str(color_to_hex(c));
    let key = |k: usize| m.sheets[k].as_ref().map_or(Json::Null, |s| Json::str(&s.key));
    Json::obj()
        .with("warp", hex(m.warp))
        .with("weft", hex(m.weft))
        .with("weave", m.weave.into())
        .with("threads", m.threads_per_mm.into())
        .with("depth", m.depth.into())
        .with("fuzz", m.fuzz.into())
        .with("roughness", m.roughness.into())
        .with("kind", m.kind.into())
        .with("metalness", m.metalness.into())
        .with("reflection", m.reflection.into())
        .with("specular", hex(m.specular))
        .with("opacity", m.opacity.into())
        .with("emission", hex(m.emission))
        .with("colors", Json::Arr(m.colors.iter().map(|&c| hex(c)).collect()))
        .with("amounts", numbers(&m.amounts))
        .with("onto", numbers(&m.onto))
        .with("fabric", numbers(&m.fabric))
        .with("laid", m.laid.map_or(Json::Null, |l| numbers(&l)))
        .with("color", key(0))
        .with("surface", key(1))
        .with("normal", key(2))
}

fn decal_json(d: &Decal) -> Json {
    Json::obj()
        .with("material", material_json(&d.material))
        .with("back", d.back.into())
        .with("frame", numbers(&d.frame))
        .with("tile", Json::Arr(d.tile.iter().map(|&t| t.into()).collect()))
        .with("fill", d.fill.into())
        .with("fillColor", Json::str(color_to_hex(d.fill_color)))
        .with("lift", d.lift.into())
}

#[cfg(test)]
mod tests;
