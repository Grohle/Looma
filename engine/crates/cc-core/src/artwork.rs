//! Pictures and what is done with them: the document's images, where a fabric's design lies on each
//! piece, graphics placed on pieces, prints over a whole fabric, and how the pieces lie on one sheet for
//! textures (UV).
//!
//! An image is kept once, as the file it came in, and named by id wherever it is used. How a surface
//! looks with them is in `material`.

use crate::doc::{words, Fabric, Id, Pattern};
use crate::geom;
use crate::image::{self, Format};
use crate::json::Json;
use crate::material::{apply, onto_picture, Affine, Kind, Material, Slot};
use crate::math::{v2, Vec2};
use crate::project::{color_from_hex, color_to_hex, damaged, vec2_json, Obj, ProjectError};
use crate::trims::Face;
use std::sync::Arc;

pub const MAX_IMAGES: usize = 300;
/// Bytes of all the image files together.
pub const MAX_TOTAL: usize = 128 << 20;
pub const MAX_GRAPHICS: usize = 2_000;
pub const MAX_SWATCHES: usize = 5_000;

words!(
    /// What a graphic is made with.
    Technique { Print = "print", Embroidery = "embroidery", Logo = "logo", Wash = "wash" }
);
words!(
    /// How its ink lies: as it is, taking the fabric's own relief, cracked, worn off, or as a foil.
    Ink { Plain = "plain", Blend = "blend", Crack = "crack", Distress = "distress", Foil = "foil" }
);
words!(
    /// Copies of a graphic in a row, in a column or all over the piece.
    Tile { None = "none", Row = "row", Column = "column", All = "all" }
);
words!(
    /// What is in the part of a crop's frame that is outside the picture.
    Fill { Clear = "clear", Extend = "extend", Tile = "tile", Color = "color" }
);
words!(
    /// How the images of a print follow each other.
    Repeat { Block = "block", HalfDrop = "half-drop", Brick = "brick", Diamond = "diamond", Stripe = "stripe" }
);

/// A picture of the project, kept as its file.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub id: Id,
    pub name: String,
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub ppi: Option<[f32; 2]>,
    pub data: Arc<[u8]>,
}

impl Image {
    /// Reads a file and refuses it with a reason when it cannot be used.
    pub fn of(id: Id, name: &str, data: Arc<[u8]>) -> Result<(Image, image::Pixels), String> {
        let d = image::decode(&data)?;
        let (width, height) = (d.pixels.width, d.pixels.height);
        let name = crate::project::clean_name(name);
        Ok((Image { id, name, format: d.format, width, height, ppi: d.ppi, data }, d.pixels))
    }

    /// How large the picture is in millimetres: as its file says, or at 150 pixels an inch.
    pub fn size_mm(&self) -> Vec2 {
        let [x, y] = self.ppi.unwrap_or([150.0; 2]);
        let mm = |pixels: u32, ppi: f32| (pixels as f32 * 25.4 / ppi).clamp(1.0, 5000.0);
        v2(mm(self.width, x), mm(self.height, y))
    }
}

/// What a piece has of its own in how its fabric lies on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnPiece {
    pub pattern: Id,
    /// How far the fabric's design is moved, across and along the fabric.
    pub at: Vec2,
    /// Added to the fabric's thickness when it is drawn, and to the distance the cloth keeps.
    pub drawn: f32,
    pub collision: f32,
}

/// The artwork and what it is made of; what is on the garment points to one.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicStyle {
    pub id: Id,
    pub name: String,
    /// The maker's number for it.
    pub item: String,
    pub technique: Technique,
    pub ink: Ink,
    pub color: [f32; 3],
    pub roughness: f32,
    /// Its colour picture is the artwork and its `size` how large it is.
    pub material: Material,
    /// The size stays as it is.
    pub locked: bool,
    pub note: String,
    pub fields: Vec<(String, String)>,
}

/// A graphic on a piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Graphic {
    pub id: Id,
    pub style: Id,
    pub pattern: Id,
    /// Its middle, in the pattern's own coordinates, and how far it is turned.
    pub at: Vec2,
    pub angle: f32,
    pub flip: [bool; 2],
    pub face: Face,
    pub tile: Tile,
    /// Away from the cloth, in millimetres.
    pub lift: f32,
    pub locked: bool,
    /// Goes on over the seams of the piece.
    pub over: bool,
    /// The part of the picture that is shown, as shares of it from its top left: less than 0 and more
    /// than 1 are outside it. `cropped` switches it on.
    pub crop: [f32; 4],
    pub cropped: bool,
    pub fill: Fill,
    pub fill_color: [f32; 3],
    /// Graphics that are moved together.
    pub group: Option<Id>,
    /// Keeps its place and size in its group.
    pub pinned: bool,
    /// Another style in some sizes of the piece.
    pub per_size: Vec<(Id, Id)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: Id,
    pub name: String,
    /// Its members stay where they are to each other.
    pub locked: bool,
}

/// An image over a whole fabric, again and again.
#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    pub id: Id,
    pub fabric: Id,
    pub name: String,
    pub face: Face,
    pub repeat: Repeat,
    /// Between images, and how far each row or column is moved against the one before.
    pub space: Vec2,
    pub shift: Vec2,
    pub color: [f32; 3],
    pub roughness: f32,
    pub material: Material,
    /// Takes the fabric's own relief and shine.
    pub blend: bool,
}

/// Where a piece lies on the sheet for textures: where its origin is, 0 to 1 for the first sheet with v
/// up, how much of it a millimetre is, and how far it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvPlace {
    pub pattern: Id,
    pub at: Vec2,
    pub scale: f32,
    pub angle: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub name: String,
    pub color: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: Id,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Artwork {
    pub images: Vec<Image>,
    /// Of the list of fabrics; `Fabric::folder` names one.
    pub folders: Vec<Folder>,
    pub pieces: Vec<OnPiece>,
    pub styles: Vec<GraphicStyle>,
    /// From the one that lies lowest.
    pub graphics: Vec<Graphic>,
    pub groups: Vec<Group>,
    pub prints: Vec<Print>,
    /// Pieces that were moved on the sheet for textures; the others lie as on the table.
    pub uv: Vec<UvPlace>,
    /// The part of the table that is the first sheet, by its lower left and upper right corners; none is
    /// the box round all the pieces.
    pub uv_area: Option<[Vec2; 2]>,
    pub palette: Vec<Swatch>,
}

impl OnPiece {
    pub fn new(pattern: Id) -> OnPiece {
        OnPiece { pattern, at: Vec2::ZERO, drawn: 0.0, collision: 0.0 }
    }
}

impl GraphicStyle {
    pub fn new(id: Id, image: &Image) -> GraphicStyle {
        let mut material = Material { size: image.size_mm(), kind: Kind::Matte, ..Material::default() };
        material.maps[Slot::Color as usize] = Some(image.id);
        GraphicStyle {
            id,
            name: image.name.rsplit_once('.').map_or(image.name.as_str(), |n| n.0).to_string(),
            item: String::new(),
            technique: Technique::Print,
            ink: Ink::Plain,
            color: [1.0; 3],
            roughness: 0.7,
            material,
            locked: false,
            note: String::new(),
            fields: Vec::new(),
        }
    }
}

impl Graphic {
    pub fn new(id: Id, style: Id, pattern: Id, at: Vec2) -> Graphic {
        Graphic {
            id,
            style,
            pattern,
            at,
            angle: 0.0,
            flip: [false; 2],
            face: Face::Front,
            tile: Tile::None,
            lift: 0.0,
            locked: false,
            over: false,
            crop: [0.0, 0.0, 1.0, 1.0],
            cropped: false,
            fill: Fill::Clear,
            fill_color: [1.0; 3],
            group: None,
            pinned: false,
            per_size: Vec::new(),
        }
    }

    /// From a place on the pattern to a place on the picture, of which `frame` is what is shown.
    pub fn to_picture(&self, size: Vec2) -> Affine {
        let corner = self.at - (size * 0.5).rotated(self.angle.to_radians());
        onto_picture(size, corner, self.angle, self.flip)
    }

    /// The part of the picture that is shown: left, top, right and bottom.
    pub fn frame(&self) -> [f32; 4] {
        if self.cropped {
            self.crop
        } else {
            [0.0, 0.0, 1.0, 1.0]
        }
    }

    /// The corners of what is shown, on the pattern, round from the lower left.
    pub fn corners(&self, size: Vec2) -> [Vec2; 4] {
        let [l, t, r, b] = self.frame();
        [v2(l, b), v2(r, b), v2(r, t), v2(l, t)].map(|q| {
            let turn = |on: bool, v: f32| if on { 1.0 - v } else { v };
            let q = v2(turn(self.flip[0], q.x) - 0.5, 0.5 - turn(self.flip[1], q.y));
            self.at + v2(q.x * size.x, q.y * size.y).rotated(self.angle.to_radians())
        })
    }
}

/// From a piece's own coordinates to its fabric's, x across and y along the warp, with what the piece has
/// of its own.
pub fn onto_fabric(p: &Pattern, own: Vec2) -> Affine {
    let (s, c) = (-p.cutting.grain.to_radians()).sin_cos();
    [c, -s, -own.x, s, c, -own.y]
}

impl Artwork {
    pub fn image(&self, id: Id) -> Option<&Image> {
        self.images.iter().find(|i| i.id == id)
    }

    pub fn style(&self, id: Id) -> Option<&GraphicStyle> {
        self.styles.iter().find(|s| s.id == id)
    }

    pub fn graphic(&self, id: Id) -> Option<&Graphic> {
        self.graphics.iter().find(|g| g.id == id)
    }

    pub fn piece(&self, pattern: Id) -> OnPiece {
        self.pieces.iter().find(|p| p.pattern == pattern).copied().unwrap_or(OnPiece::new(pattern))
    }

    pub fn piece_mut(&mut self, pattern: Id) -> &mut OnPiece {
        let at = self.pieces.iter().position(|p| p.pattern == pattern).unwrap_or_else(|| {
            self.pieces.push(OnPiece::new(pattern));
            self.pieces.len() - 1
        });
        &mut self.pieces[at]
    }

    /// The place on a piece, in its own coordinates, where the design of its fabric starts a repeat (the
    /// lower left corner of its picture): two pieces whose marks lie a whole number of repeats apart on the
    /// roll are cut as they are drawn.
    pub fn design_mark(&self, p: &Pattern, fabric: &Fabric) -> Vec2 {
        let on = self.piece(p.id).at + fabric.look.material.at;
        on.rotated(p.cutting.grain.to_radians())
    }

    /// Whether anything in the garment shows an image.
    pub fn is_used(&self, image: Id, fabrics: &[Fabric]) -> bool {
        fabrics.iter().flat_map(Fabric::looks).any(|l| l.material.uses(image))
            || self.styles.iter().any(|s| s.material.uses(image))
            || self.prints.iter().any(|p| p.material.uses(image))
    }

    /// Drops what names something that is gone.
    pub fn settle(&mut self, patterns: &[Pattern], fabrics: &[Fabric]) {
        let there = |id: Id| patterns.iter().any(|p| p.id == id);
        self.pieces.retain(|p| there(p.pattern) && *p != OnPiece::new(p.pattern));
        self.uv.retain(|p| there(p.pattern));
        self.prints.retain(|p| fabrics.iter().any(|f| f.id == p.fabric));
        let styles: Vec<Id> = self.styles.iter().map(|s| s.id).collect();
        self.graphics.retain(|g| there(g.pattern) && styles.contains(&g.style));
        self.graphics.iter_mut().for_each(|g| g.per_size.retain(|(_, s)| styles.contains(s)));
        let graphics = &self.graphics;
        self.groups.retain(|g| graphics.iter().any(|x| x.group == Some(g.id)));
        let groups = &self.groups;
        for g in &mut self.graphics {
            g.group = g.group.filter(|id| groups.iter().any(|x| x.id == *id));
        }
    }

    /// A piece was copied.
    pub fn copy_piece(&mut self, from: Id, to: Id, new_id: &mut dyn FnMut() -> Id) {
        if let Some(p) = self.pieces.iter().find(|p| p.pattern == from).copied() {
            self.pieces.push(OnPiece { pattern: to, ..p });
        }
        let made: Vec<Graphic> = self
            .graphics
            .iter()
            .filter(|g| g.pattern == from)
            .map(|g| Graphic { id: new_id(), pattern: to, group: None, ..g.clone() })
            .collect();
        self.graphics.extend(made);
    }

    /// Part of a piece became another, in the same coordinates: a graphic that lies on both stays on both.
    pub fn hand_over(
        &mut self,
        from: Id,
        to: Id,
        there: &dyn Fn(Vec2) -> bool,
        new_id: &mut dyn FnMut() -> Id,
    ) {
        if let Some(p) = self.pieces.iter().find(|p| p.pattern == from).copied() {
            self.pieces.retain(|p| p.pattern != to);
            self.pieces.push(OnPiece { pattern: to, ..p });
        }
        let mut made = Vec::new();
        for g in self.graphics.iter_mut().filter(|g| g.pattern == from) {
            let size = self.styles.iter().find(|s| s.id == g.style).map_or(Vec2::ZERO, |s| s.material.size);
            let [a, b, c, d] = g.corners(size);
            let spots = (0..=8).flat_map(|i| (0..=8).map(move |j| (i as f32 / 8.0, j as f32 / 8.0)));
            let over = spots.filter(|&(u, v)| there(a.lerp(b, u).lerp(d.lerp(c, u), v))).count();
            if over >= 80 {
                g.pattern = to;
            } else if over > 0 {
                made.push(Graphic { id: new_id(), pattern: to, group: None, ..g.clone() });
            }
        }
        self.graphics.extend(made);
    }

    /// A piece was mirrored; its grain leans the other way already.
    pub fn mirror(&mut self, pattern: Id, horizontal: bool) {
        let turn = |p: Vec2| if horizontal { v2(-p.x, p.y) } else { v2(p.x, -p.y) };
        for p in self.pieces.iter_mut().filter(|p| p.pattern == pattern) {
            p.at = turn(p.at);
        }
        for g in self.graphics.iter_mut().filter(|g| g.pattern == pattern) {
            (g.at, g.angle) = (turn(g.at), -g.angle);
        }
    }

    pub fn scale(&mut self, pattern: Id, fx: f32, fy: f32) {
        for g in self.graphics.iter_mut().filter(|g| g.pattern == pattern) {
            g.at = v2(g.at.x * fx, g.at.y * fy);
        }
    }

    /// Two pieces became one: what is on the second goes to the first, `place`d and turned.
    pub fn join(&mut self, from: Id, to: Id, place: &dyn Fn(Vec2) -> Vec2, angle: f32) {
        for g in self.graphics.iter_mut().filter(|g| g.pattern == from) {
            (g.pattern, g.at, g.angle) = (to, place(g.at), (g.angle + angle).rem_euclid(360.0));
        }
    }

    // ---- the sheet for textures ----------------------------------------------------------------

    /// The part of the table that is the first sheet: a square, with a little room round the pieces.
    pub fn uv_box(&self, patterns: &[Pattern]) -> [Vec2; 2] {
        if let Some(area) = self.uv_area {
            return area;
        }
        let all: Vec<Vec2> =
            patterns.iter().flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q))).collect();
        if all.is_empty() {
            return [Vec2::ZERO, v2(1000.0, 1000.0)];
        }
        let (lo, hi) = geom::bounds(&all);
        let side = (hi.x - lo.x).max(hi.y - lo.y).max(1.0) * 1.02;
        let lo = (lo + hi) * 0.5 - v2(side, side) * 0.5;
        [lo, lo + v2(side, side)]
    }

    /// From a piece's own coordinates to the sheet, v up.
    pub fn uv_place(&self, p: &Pattern, [lo, hi]: [Vec2; 2]) -> UvPlace {
        self.uv.iter().find(|u| u.pattern == p.id).copied().unwrap_or_else(|| {
            let scale = 1.0 / (hi.x - lo.x).max(1.0);
            UvPlace { pattern: p.id, at: (p.position - lo) * scale, scale, angle: p.rotation }
        })
    }

    // ---- the file ------------------------------------------------------------------------------

    /// With `data` the images' files too, as a project keeps them.
    pub fn to_json(&self, data: bool) -> Json {
        let mut out = Json::obj();
        let mut list = |key: &str, items: Vec<Json>| {
            if !items.is_empty() {
                out.set(key, Json::Arr(items));
            }
        };
        let hex = |c: [f32; 3]| Json::str(color_to_hex(c));
        let pair = |p: [bool; 2]| Json::Arr(p.iter().map(|&v| v.into()).collect());
        let images = self.images.iter().map(|i| {
            let mut o = Json::obj().with("id", i.id.into()).with("name", Json::str(&i.name));
            if data {
                o.set("file", Json::str(crate::base64::encode(&i.data)));
            } else {
                o.set("width", i.width.into());
                o.set("height", i.height.into());
                o.set("bytes", i.data.len().into());
                o.set("size", vec2_json(i.size_mm()));
            }
            o
        });
        list("images", images.collect());
        let named = |id: Id, name: &str| Json::obj().with("id", id.into()).with("name", Json::str(name));
        list("folders", self.folders.iter().map(|f| named(f.id, &f.name)).collect());
        let pieces = self.pieces.iter().map(|p| {
            Json::obj()
                .with("pattern", p.pattern.into())
                .with("at", vec2_json(p.at))
                .with("drawn", p.drawn.into())
                .with("collision", p.collision.into())
        });
        list("pieces", pieces.collect());
        let styles = self.styles.iter().map(|s| {
            let fields = s.fields.iter().map(|(k, v)| Json::Arr(vec![Json::str(k), Json::str(v)]));
            named(s.id, &s.name)
                .with("item", Json::str(&s.item))
                .with("technique", Json::str(s.technique.key()))
                .with("ink", Json::str(s.ink.key()))
                .with("color", hex(s.color))
                .with("roughness", s.roughness.into())
                .with("material", s.material.to_json())
                .with("locked", s.locked.into())
                .with("note", Json::str(&s.note))
                .with("fields", Json::Arr(fields.collect()))
        });
        list("styles", styles.collect());
        let graphics = self.graphics.iter().map(|g| {
            let sizes = g.per_size.iter().map(|&(a, b)| Json::Arr(vec![a.into(), b.into()]));
            Json::obj()
                .with("id", g.id.into())
                .with("style", g.style.into())
                .with("pattern", g.pattern.into())
                .with("at", vec2_json(g.at))
                .with("angle", g.angle.into())
                .with("flip", pair(g.flip))
                .with("face", Json::str(g.face.key()))
                .with("tile", Json::str(g.tile.key()))
                .with("lift", g.lift.into())
                .with("locked", g.locked.into())
                .with("over", g.over.into())
                .with("crop", Json::Arr(g.crop.iter().map(|&v| Json::f32(v)).collect()))
                .with("cropped", g.cropped.into())
                .with("fill", Json::str(g.fill.key()))
                .with("fillColor", hex(g.fill_color))
                .with("group", g.group.map_or(Json::Null, Json::from))
                .with("pinned", g.pinned.into())
                .with("perSize", Json::Arr(sizes.collect()))
        });
        list("graphics", graphics.collect());
        list(
            "groups",
            self.groups.iter().map(|g| named(g.id, &g.name).with("locked", g.locked.into())).collect(),
        );
        let prints = self.prints.iter().map(|p| {
            named(p.id, &p.name)
                .with("fabric", p.fabric.into())
                .with("face", Json::str(p.face.key()))
                .with("repeat", Json::str(p.repeat.key()))
                .with("space", vec2_json(p.space))
                .with("shift", vec2_json(p.shift))
                .with("color", hex(p.color))
                .with("roughness", p.roughness.into())
                .with("material", p.material.to_json())
                .with("blend", p.blend.into())
        });
        list("prints", prints.collect());
        let uv = self.uv.iter().map(|u| {
            Json::obj()
                .with("pattern", u.pattern.into())
                .with("at", vec2_json(u.at))
                .with("scale", u.scale.into())
                .with("angle", u.angle.into())
        });
        list("uv", uv.collect());
        list("uvArea", self.uv_area.iter().flatten().map(|p| vec2_json(*p)).collect());
        let swatches = self.palette.iter().map(|s| Json::Arr(vec![Json::str(&s.name), hex(s.color)]));
        list("palette", swatches.collect());
        out
    }

    /// The images and the folders, which are read before the fabrics that name them.
    pub fn read_images(json: &Json, ids: &mut Vec<Id>) -> Result<Artwork, ProjectError> {
        let root = Obj::new(json, "garment.artwork")?;
        let mut out = Artwork::default();
        let mut total = 0;
        for o in items(&root, "images", MAX_IMAGES)? {
            let text = o.req("file")?.as_str().ok_or_else(|| damaged(&o.at("file"), "is not text"))?;
            let bytes = crate::base64::decode(text)
                .map_err(|e| damaged(&o.at("file"), &format!("is not base64 ({e})")))?;
            total += bytes.len();
            if total > MAX_TOTAL {
                return Err(damaged(&root.at("images"), &format!("take more than {} MB", MAX_TOTAL >> 20)));
            }
            let image = Image::of(o.id("id")?, &o.text("name")?, bytes.into());
            let (image, _) = image.map_err(|e| damaged(&o.at("file"), &format!("is not a picture: {e}")))?;
            ids.push(image.id);
            out.images.push(image);
        }
        for o in items(&root, "folders", 1_000)? {
            out.folders.push(Folder { id: o.id("id")?, name: o.text("name")? });
            ids.push(out.folders[out.folders.len() - 1].id);
        }
        Ok(out)
    }

    /// The rest, once there are pieces and fabrics to name.
    pub fn read(
        &mut self,
        json: &Json,
        patterns: &[Pattern],
        fabrics: &[Fabric],
        ids: &mut Vec<Id>,
    ) -> Result<(), ProjectError> {
        let root = Obj::new(json, "garment.artwork")?;
        let images: Vec<Id> = self.images.iter().map(|i| i.id).collect();
        let pattern = |o: &Obj<'_>| {
            let id = o.id("pattern")?;
            let known = patterns.iter().any(|p| p.id == id);
            known
                .then_some(id)
                .ok_or_else(|| damaged(&o.at("pattern"), "names a pattern that does not exist"))
        };
        let color = |o: &Obj<'_>, key: &str| match o.json.get(key) {
            None => Ok([1.0; 3]),
            Some(c) => c
                .as_str()
                .and_then(color_from_hex)
                .ok_or_else(|| damaged(&o.at(key), "is not a colour like #a1b2c3")),
        };
        let word = |o: &Obj<'_>, key: &str| o.json.get(key).and_then(Json::as_str).unwrap_or("").to_string();
        let words = |o: &Obj<'_>, key: &str, most: usize| word(o, key).chars().take(most).collect::<String>();
        let flip = |o: &Obj<'_>| {
            let f = o.json.get("flip").and_then(Json::as_array).unwrap_or(&[]);
            [0, 1].map(|k| f.get(k).and_then(Json::as_bool).unwrap_or(false))
        };
        let material = |o: &Obj<'_>| Material::read(o.json.get("material"), o.at("material"), &images);
        let mut new = |o: &Obj<'_>| -> Result<Id, ProjectError> {
            ids.push(o.id("id")?);
            o.id("id")
        };
        for o in items(&root, "pieces", crate::doc::limits::MAX_PATTERNS)? {
            let pattern = pattern(&o)?;
            if self.pieces.iter().any(|p| p.pattern == pattern) {
                return Err(damaged(&o.at("pattern"), "is given twice"));
            }
            self.pieces.push(OnPiece {
                pattern,
                at: o.vec2("at")?,
                drawn: o.num_or("drawn", 0.0, 50.0, 0.0)?,
                collision: o.num_or("collision", 0.0, 50.0, 0.0)?,
            });
        }
        for o in items(&root, "styles", MAX_GRAPHICS)? {
            let mut fields = Vec::new();
            for f in o.json.get("fields").and_then(Json::as_array).unwrap_or(&[]).iter().take(50) {
                let part =
                    |k: usize| f.as_array().and_then(|f| f.get(k)).and_then(Json::as_str).unwrap_or("");
                fields.push((part(0).chars().take(120).collect(), part(1).chars().take(500).collect()));
            }
            self.styles.push(GraphicStyle {
                id: new(&o)?,
                name: o.text("name")?,
                item: words(&o, "item", 120),
                technique: Technique::from_key(&word(&o, "technique")).unwrap_or(Technique::Print),
                ink: Ink::from_key(&word(&o, "ink")).unwrap_or(Ink::Plain),
                color: color(&o, "color")?,
                roughness: o.num_or("roughness", 0.0, 1.0, 0.7)?,
                material: material(&o)?,
                locked: o.flag_or("locked", false)?,
                note: words(&o, "note", 2000),
                fields,
            });
        }
        for o in items(&root, "groups", MAX_GRAPHICS)? {
            self.groups.push(Group {
                id: new(&o)?,
                name: o.text("name")?,
                locked: o.flag_or("locked", false)?,
            });
        }
        let style = |id: Id| self.styles.iter().any(|s| s.id == id);
        for o in items(&root, "graphics", MAX_GRAPHICS)? {
            let wrong = |key: &str, what: &str| damaged(&o.at(key), what);
            let group = o.json.get("group").and_then(Json::as_u32);
            if group.is_some_and(|id| !self.groups.iter().any(|g| g.id == id)) {
                return Err(wrong("group", "names a group that does not exist"));
            }
            let crop: Vec<f32> = match o.json.get("crop") {
                None => vec![0.0, 0.0, 1.0, 1.0],
                Some(c) => c.as_array().unwrap_or(&[]).iter().filter_map(Json::as_f32).collect(),
            };
            let crop = <[f32; 4]>::try_from(crop).ok().filter(|c| is_frame(*c));
            let mut per_size = Vec::new();
            for pair in o.json.get("perSize").and_then(Json::as_array).unwrap_or(&[]) {
                match pair
                    .as_array()
                    .map(|p| p.iter().filter_map(Json::as_u32).collect::<Vec<_>>())
                    .as_deref()
                {
                    Some(&[size, of]) if style(of) => per_size.push((size, of)),
                    _ => return Err(wrong("perSize", "names a graphic that does not exist")),
                }
            }
            let g = Graphic {
                style: Some(o.id("style")?)
                    .filter(|id| style(*id))
                    .ok_or_else(|| wrong("style", "names a graphic that does not exist"))?,
                angle: o.num_or("angle", -360.0, 360.0, 0.0)?,
                flip: flip(&o),
                face: Face::from_key(&word(&o, "face")).unwrap_or(Face::Front),
                tile: Tile::from_key(&word(&o, "tile")).unwrap_or(Tile::None),
                lift: o.num_or("lift", 0.0, 20.0, 0.0)?,
                locked: o.flag_or("locked", false)?,
                over: o.flag_or("over", false)?,
                crop: crop.ok_or_else(|| wrong("crop", "is not a frame"))?,
                cropped: o.flag_or("cropped", false)?,
                fill: Fill::from_key(&word(&o, "fill")).unwrap_or(Fill::Clear),
                fill_color: color(&o, "fillColor")?,
                group,
                pinned: o.flag_or("pinned", false)?,
                per_size,
                ..Graphic::new(new(&o)?, 0, pattern(&o)?, o.vec2("at")?)
            };
            self.graphics.push(g);
        }
        for o in items(&root, "prints", 1_000)? {
            let fabric = o.id("fabric")?;
            if !fabrics.iter().any(|f| f.id == fabric) {
                return Err(damaged(&o.at("fabric"), "names a fabric that does not exist"));
            }
            self.prints.push(Print {
                id: new(&o)?,
                fabric,
                name: o.text("name")?,
                face: Face::from_key(&word(&o, "face")).unwrap_or(Face::Front),
                repeat: Repeat::from_key(&word(&o, "repeat")).unwrap_or(Repeat::Block),
                space: o.vec2("space")?,
                shift: o.vec2("shift")?,
                color: color(&o, "color")?,
                roughness: o.num_or("roughness", 0.0, 1.0, 0.7)?,
                material: material(&o)?,
                blend: o.flag_or("blend", false)?,
            });
        }
        for o in items(&root, "uv", crate::doc::limits::MAX_PATTERNS)? {
            self.uv.push(UvPlace {
                pattern: pattern(&o)?,
                at: o.vec2("at")?,
                scale: o.num("scale", 1.0e-6, 1.0)?,
                angle: o.num_or("angle", -360.0, 360.0, 0.0)?,
            });
        }
        if root.json.get("uvArea").is_some() {
            let wrong = || damaged(&root.at("uvArea"), "is not two corners");
            let area = root.list("uvArea", 2)?;
            let corner =
                |k: usize| crate::project::read_vec2(area.get(k).ok_or_else(wrong)?, &root.at("uvArea"));
            let (lo, hi) = (corner(0)?, corner(1)?);
            if hi.x - lo.x < 1.0 || hi.y - lo.y < 1.0 {
                return Err(wrong());
            }
            self.uv_area = Some([lo, hi]);
        }
        if root.json.get("palette").is_some() {
            for s in root.list("palette", MAX_SWATCHES)? {
                let part = |k: usize| s.as_array().and_then(|s| s.get(k)).and_then(Json::as_str);
                let color = part(1).and_then(color_from_hex);
                let color = color
                    .ok_or_else(|| damaged(&root.at("palette"), "has something that is not a colour"))?;
                self.palette.push(Swatch { name: crate::project::clean_name(part(0).unwrap_or("")), color });
            }
        }
        Ok(())
    }
}

/// Whether four numbers are a crop's frame: left, top, right and bottom, not further than five pictures out.
pub fn is_frame([l, t, r, b]: [f32; 4]) -> bool {
    [l, t, r, b].iter().all(|v| (-5.0..=6.0).contains(v)) && r - l >= 0.005 && b - t >= 0.005
}

fn items<'a>(root: &Obj<'a>, key: &str, max: usize) -> Result<Vec<Obj<'a>>, ProjectError> {
    match root.json.get(key) {
        None => Ok(Vec::new()),
        Some(_) => root
            .list(key, max)?
            .iter()
            .enumerate()
            .map(|(i, x)| Obj::new(x, format!("{}.{key}[{i}]", root.path)))
            .collect(),
    }
}

/// Whether a place on a picture is in a frame.
pub fn shown(m: &Affine, frame: [f32; 4], p: Vec2) -> bool {
    let q = apply(m, p);
    q.x >= frame[0] && q.x <= frame[2] && q.y >= frame[1] && q.y <= frame[3]
}
