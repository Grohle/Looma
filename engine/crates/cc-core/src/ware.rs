//! What an object brought into the fitting room is as hardware: a buckle, a ring, a cord lock.
//!
//! Objects of one family are the same article: they share their shape, size, weight and look, as
//! trims share a style. A group is several objects that move as one.

use crate::doc::{words, Document, Id, Pattern, Prop};
use crate::json::Json;
use crate::math::{v3, Vec2, Vec3};
use crate::project::{color_from_hex, color_to_hex};
use crate::trims::Reader;

words!(
    /// What the simulator does with an object that is not fastened flat on a piece.
    Motion { Free = "active", Still = "frozen", Off = "off" }
);

/// The most threads an object hangs by, and the most names its parts have.
pub const MAX_TIES: usize = 64;
pub const MAX_PARTS: usize = 64;

pub mod ranges {
    pub const WEIGHT: (f32, f32) = (0.0, 5000.0);
    pub const STRETCH: (f32, f32) = (0.01, 100.0);
    pub const GAP: (f32, f32) = (0.0, 20.0);
    pub const THREAD: (f32, f32) = (0.0, 500.0);
}

/// A thread from a point of an object to a point of a piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tie {
    pub id: Id,
    /// On the object, in its own coordinates, as its model has them.
    pub at: Vec3,
    pub pattern: Id,
    pub on: Vec2,
    pub thread: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ware {
    /// The article it is one of: the id of the first, or 0 when there is only it.
    pub family: Id,
    pub item: String,
    pub supplier: String,
    /// Grams.
    pub weight: f32,
    /// Besides its size factor, along each of its own axes.
    pub stretch: [f32; 3],
    /// Seen as in a mirror, left for right.
    pub mirrored: bool,
    /// 0 is chalk, 1 is polished.
    pub shine: f32,
    pub hidden: bool,
    pub motion: Motion,
    /// Whether the cloth rests on it when it is not fastened flat on a piece.
    pub solid: bool,
    /// What the cloth keeps from it, in millimetres.
    pub gap: f32,
    pub group: Option<Id>,
    /// What each part of its model is called, when someone has named them.
    pub parts: Vec<String>,
    pub ties: Vec<Tie>,
}

impl Default for Ware {
    /// As objects were before they were simulated: there, and nothing to the cloth.
    fn default() -> Ware {
        Ware {
            family: 0,
            item: String::new(),
            supplier: String::new(),
            weight: 0.0,
            stretch: [1.0; 3],
            mirrored: false,
            shine: 0.4,
            hidden: false,
            motion: Motion::Off,
            solid: true,
            gap: 1.0,
            group: None,
            parts: Vec::new(),
            ties: Vec::new(),
        }
    }
}

impl Prop {
    /// A point of its model at the size it has, before it is placed.
    pub fn sized(&self, p: Vec3) -> Vec3 {
        let [x, y, z] = self.ware.stretch.map(|s| s * self.scale);
        v3(if self.ware.mirrored { -p.x * x } else { p.x * x }, p.y * y, p.z * z)
    }

    /// Its triangles, turned when it is mirrored so that they still face out.
    pub fn faces(&self) -> Vec<[u32; 3]> {
        if self.ware.mirrored {
            self.mesh.triangles.iter().map(|t| [t[0], t[2], t[1]]).collect()
        } else {
            self.mesh.triangles.clone()
        }
    }

    /// The article it is one of.
    pub fn family(&self) -> Id {
        if self.ware.family == 0 {
            self.id
        } else {
            self.ware.family
        }
    }

    /// Takes from another of its family what all of them share.
    pub fn as_its_kin(&mut self, of: &Prop) {
        (self.name, self.color, self.scale) = (of.name.clone(), of.color, of.scale);
        self.mesh = of.mesh.clone();
        let (w, o) = (&mut self.ware, &of.ware);
        (w.item, w.supplier, w.parts) = (o.item.clone(), o.supplier.clone(), o.parts.clone());
        (w.weight, w.stretch, w.shine) = (o.weight, o.stretch, o.shine);
    }

    /// The parts of its model that do not touch: for each, its first point. Points that share a place
    /// are one.
    pub fn part_count(&self) -> usize {
        let mut order: Vec<u32> = (0..self.mesh.positions.len() as u32).collect();
        let key = |i: u32| {
            let p = self.mesh.positions[i as usize];
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
        };
        order.sort_unstable_by_key(|&i| (key(i), i));
        let mut top: Vec<u32> = (0..self.mesh.positions.len() as u32).collect();
        fn root(top: &mut [u32], mut i: u32) -> u32 {
            while top[i as usize] != i {
                top[i as usize] = top[top[i as usize] as usize];
                i = top[i as usize];
            }
            i
        }
        let mut join = |a: u32, b: u32| {
            let (a, b) = (root(&mut top, a), root(&mut top, b));
            top[a.max(b) as usize] = a.min(b);
        };
        order.windows(2).filter(|w| key(w[0]) == key(w[1])).for_each(|w| join(w[0], w[1]));
        for t in &self.mesh.triangles {
            join(t[0], t[1]);
            join(t[0], t[2]);
        }
        let mut used: Vec<u32> = self.mesh.triangles.iter().map(|t| root(&mut top, t[0])).collect();
        used.sort_unstable();
        used.dedup();
        used.len()
    }
}

impl Document {
    /// After any change: threads to pieces that are gone go, and a group or a family of one is none.
    pub fn settle_wares(&mut self) {
        let patterns = &self.patterns;
        for p in self.props.iter_mut() {
            p.ware.ties.retain(|t| patterns.iter().any(|q| q.id == t.pattern));
        }
        let groups: Vec<Id> = self.props.iter().filter_map(|p| p.ware.group).collect();
        let families: Vec<Id> = self.props.iter().map(Prop::family).collect();
        for p in self.props.iter_mut() {
            p.ware.group = p.ware.group.filter(|g| groups.iter().filter(|o| *o == g).count() > 1);
            if families.iter().filter(|f| **f == p.family()).count() < 2 {
                p.ware.family = 0;
            }
        }
    }

    /// Those that move with an object: all of its group, or only it.
    pub fn moves_with(&self, id: Id) -> Vec<Id> {
        match self.prop(id).and_then(|p| p.ware.group) {
            Some(g) => self.props.iter().filter(|p| p.ware.group == Some(g)).map(|p| p.id).collect(),
            None => vec![id],
        }
    }
}

impl Ware {
    pub fn to_json(&self) -> Json {
        let ties = self.ties.iter().map(|t| {
            Json::obj()
                .with("id", t.id.into())
                .with("at", Json::Arr([t.at.x, t.at.y, t.at.z].map(Json::f32).to_vec()))
                .with("pattern", t.pattern.into())
                .with("on", Json::Arr([t.on.x, t.on.y].map(Json::f32).to_vec()))
                .with("thread", t.thread.into())
        });
        Json::obj()
            .with("family", self.family.into())
            .with("item", Json::str(&self.item))
            .with("supplier", Json::str(&self.supplier))
            .with("weight", self.weight.into())
            .with("stretch", Json::Arr(self.stretch.map(Json::f32).to_vec()))
            .with("mirrored", self.mirrored.into())
            .with("shine", self.shine.into())
            .with("hidden", self.hidden.into())
            .with("motion", Json::str(self.motion.key()))
            .with("solid", self.solid.into())
            .with("gap", self.gap.into())
            .with("group", self.group.map_or(Json::Null, Json::from))
            .with("parts", Json::Arr(self.parts.iter().map(Json::str).collect()))
            .with("ties", Json::Arr(ties.collect()))
    }

    /// Reads it from a project file. `ids` receives the identifiers used.
    pub fn read(json: &Json, path: &str, patterns: &[Pattern], ids: &mut Vec<Id>) -> Result<Ware, String> {
        let o = Reader::new(json, path)?;
        let d = Ware::default();
        let mut ties = Vec::new();
        for t in o.list("ties", MAX_TIES)? {
            let pattern = t.id("pattern")?;
            if !patterns.iter().any(|p| p.id == pattern) {
                return t.wrong("pattern", "names a pattern that does not exist");
            }
            let [x, y, z] = t.numbers("at")?;
            let [u, v] = t.numbers("on")?;
            let id = t.id("id")?;
            ids.push(id);
            ties.push(Tie {
                id,
                at: v3(x, y, z),
                pattern,
                on: crate::math::v2(u, v),
                thread: t.num("thread", ranges::THREAD, 0.0)?,
            });
        }
        let parts = match o.json.get("parts") {
            None => Vec::new(),
            Some(list) => match list.as_array() {
                Some(l) if l.len() <= MAX_PARTS => {
                    l.iter().map(|p| plain(p.as_str().unwrap_or(""))).collect()
                }
                _ => return o.wrong("parts", "is not a list of names"),
            },
        };
        Ok(Ware {
            family: match o.json.get("family").map_or(Some(0), Json::as_u32) {
                Some(f) => f,
                None => return o.wrong("family", "is not an identifier"),
            },
            item: o.text("item"),
            supplier: o.text("supplier"),
            weight: o.num("weight", ranges::WEIGHT, d.weight)?,
            stretch: match o.json.get("stretch") {
                None => d.stretch,
                Some(_) => {
                    let s: [f32; 3] = o.numbers("stretch")?;
                    if s.iter().any(|v| *v < ranges::STRETCH.0 || *v > ranges::STRETCH.1) {
                        return o.wrong("stretch", "has a factor that is out of range");
                    }
                    s
                }
            },
            mirrored: o.flag("mirrored", d.mirrored)?,
            shine: o.num("shine", (0.0, 1.0), d.shine)?,
            hidden: o.flag("hidden", d.hidden)?,
            motion: o.word("motion", Motion::from_key, d.motion)?,
            solid: o.flag("solid", d.solid)?,
            gap: o.num("gap", ranges::GAP, d.gap)?,
            group: match o.json.get("group") {
                None | Some(Json::Null) => None,
                Some(_) => Some(o.id("group")?),
            },
            parts,
            ties,
        })
    }
}

/// A short text without control characters.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(120).collect()
}

/// An object's model and what its family shares, as a file of its own. Its place is not in it.
pub fn file_json(p: &Prop) -> Json {
    let flat = |v: Vec3| [v.x, v.y, v.z];
    let mut ware = p.ware.clone();
    (ware.family, ware.group, ware.ties, ware.hidden) = (0, None, Vec::new(), false);
    Json::obj()
        .with("format", Json::str(FILE))
        .with("version", 1u32.into())
        .with("name", Json::str(&p.name))
        .with("color", Json::str(color_to_hex(p.color)))
        .with("scale", p.scale.into())
        .with("ware", ware.to_json())
        .with(
            "positions",
            Json::Arr(p.mesh.positions.iter().flat_map(|&v| flat(v)).map(Json::f32).collect()),
        )
        .with("triangles", Json::Arr(p.mesh.triangles.iter().flatten().map(|&i| i.into()).collect()))
}

/// What says that a file holds a trim.
pub const FILE: &str = "looma-trim";

/// What a trim file holds: name, colour, size, what it is as hardware, and its model's numbers.
pub struct Filed {
    pub name: String,
    pub color: [f32; 3],
    pub scale: f32,
    pub ware: Ware,
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

pub fn read_file(json: &Json) -> Result<Filed, String> {
    if json.get("format").and_then(Json::as_str) != Some(FILE) {
        return Err("this is not a file with a trim".into());
    }
    if json.get("version").and_then(Json::as_u32).is_none_or(|v| v > 1) {
        return Err("this trim was saved by a newer version of Looma".into());
    }
    let o = Reader::new(json, "trim")?;
    let far = 1.0e6;
    let numbers = |key: &str| json.get(key).and_then(Json::as_array).unwrap_or(&[]);
    let (p, t) = (numbers("positions"), numbers("triangles"));
    if p.is_empty() || t.is_empty() || p.len() % 3 != 0 || t.len() % 3 != 0 {
        return Err("trim.positions and trim.triangles are not those of a model".into());
    }
    if p.len() > 3_000_000 || t.len() > 6_000_000 {
        return Err("the trim has too many points".into());
    }
    let mut positions = Vec::with_capacity(p.len() / 3);
    for c in p.chunks_exact(3) {
        let at = |i: usize| c[i].as_f32().filter(|v| v.is_finite() && v.abs() <= far);
        match (at(0), at(1), at(2)) {
            (Some(x), Some(y), Some(z)) => positions.push(v3(x, y, z)),
            _ => return Err("trim.positions has something that is not a number".into()),
        }
    }
    let mut triangles = Vec::with_capacity(t.len() / 3);
    for c in t.chunks_exact(3) {
        let at = |i: usize| c[i].as_u32().filter(|&v| (v as usize) < positions.len());
        match (at(0), at(1), at(2)) {
            (Some(a), Some(b), Some(c)) => triangles.push([a, b, c]),
            _ => return Err("trim.triangles names a point that does not exist".into()),
        }
    }
    let color = json.get("color").and_then(Json::as_str).and_then(color_from_hex);
    Ok(Filed {
        name: crate::project::clean_name(&o.text("name")),
        color: color.ok_or("trim.color is not a colour like #a1b2c3")?,
        scale: o.num("scale", (0.01, 100.0), 1.0)?,
        ware: match json.get("ware") {
            Some(w) => {
                let w = Ware::read(w, "trim.ware", &[], &mut Vec::new())?;
                Ware { family: 0, group: None, ties: Vec::new(), ..w }
            }
            None => Ware::default(),
        },
        positions,
        triangles,
    })
}
