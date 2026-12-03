//! What a project carries besides the garment itself: the sheet that describes it, its earlier
//! states, the guidelines of the table, and how it is put together from blocks.

use crate::doc::{limits, EdgeRef, Id, Pattern, Placement};
use crate::json::Json;
use crate::math::Vec2;
use crate::project::{
    clean_name, damaged, placement_json, read_placement, read_vec2, vec2_json, Obj, ProjectError,
};
use std::sync::Arc;

/// What a row of the sheet can be about.
pub const CATEGORIES: &[&str] = &[
    "style-number",
    "name",
    "description",
    "fabric",
    "colorway",
    "size",
    "category",
    "memo",
    "size-memo",
    "price",
    "size-chart",
];
/// The rows a new garment starts with: the first six.
const FIRST: usize = 6;
pub const MAX_ROWS: usize = 100;
pub const MAX_TEXT: usize = 4_000;
pub const MAX_STATES: usize = 60;
pub const MAX_GUIDES: usize = 500;
pub const MAX_BOXES: usize = 200;
/// What part of a garment a block is.
pub const KINDS: &[&str] = &[
    "front",
    "back",
    "sleeve",
    "collar",
    "cuff",
    "hood",
    "pocket",
    "yoke",
    "waistband",
    "front-skirt",
    "back-skirt",
    "front-leg",
    "back-leg",
    "placket",
    "lining",
    "other",
];

/// One row of the sheet that describes the garment.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Its place in `CATEGORIES`.
    pub category: usize,
    pub text: String,
}

/// The garment as it was at some moment.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub id: Id,
    pub name: String,
    /// A whole project file, without states of its own.
    pub text: Arc<str>,
    /// A PNG in base64, or nothing.
    pub picture: Arc<str>,
}

/// A line of the table that only helps to place things.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub id: Id,
    pub at: Vec2,
    /// Degrees: 0 lies along x, 90 along y.
    pub angle: f32,
    pub locked: bool,
}

/// A place of the structure: the outline that stands for a part of the garment.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockBox {
    pub id: Id,
    pub kind: usize,
    /// Tells two boxes of one kind apart, such as left and right.
    pub tag: String,
    /// On the table. Its sides run from each corner to the next.
    pub corners: Vec<Vec2>,
    /// Where pieces put in it stand round the mannequin.
    pub placement: Option<Placement>,
    pub patterns: Vec<Id>,
}

/// A side of a box, by its number.
pub type Side = (Id, u32);

/// Two sides that are sewn to each other, whatever pieces are there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Join {
    pub a: Side,
    pub b: Side,
    pub flip: bool,
}

/// The edges of the pieces that lie along a side of their box, one after another.
#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    pub side: Side,
    pub edges: Vec<(EdgeRef, [f32; 2])>,
    /// The piece was turned over: it meets the side the other way round.
    pub turned: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modular {
    /// What pieces of one family have in common: the fit they were drawn for.
    pub style: String,
    pub boxes: Vec<BlockBox>,
    pub joins: Vec<Join>,
    pub ties: Vec<Tie>,
    /// Seams that come from the joins.
    pub seams: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct More {
    pub rows: Vec<Row>,
    /// Show the sheet when the garment is opened.
    pub show: bool,
    pub states: Vec<State>,
    pub guides: Vec<Guide>,
    pub modular: Modular,
}

impl Default for More {
    fn default() -> More {
        let rows = (0..FIRST).map(|category| Row { category, text: String::new() }).collect();
        More { rows, show: false, states: Vec::new(), guides: Vec::new(), modular: Modular::default() }
    }
}

/// Text of several lines, without control characters and no longer than it may be.
pub fn clean_text(s: &str) -> String {
    s.replace("\r\n", "\n").chars().filter(|c| *c == '\n' || !c.is_control()).take(MAX_TEXT).collect()
}

impl Modular {
    pub fn find(&self, id: Id) -> Option<&BlockBox> {
        self.boxes.iter().find(|b| b.id == id)
    }

    /// The box a piece is in.
    pub fn of(&self, pattern: Id) -> Option<&BlockBox> {
        self.boxes.iter().find(|b| b.patterns.contains(&pattern))
    }

    pub fn tie(&self, side: Side) -> Option<&Tie> {
        self.ties.iter().find(|t| t.side == side)
    }

    /// Whether an edge is tied to a side already.
    pub fn tied(&self, edge: EdgeRef) -> Option<Side> {
        self.ties.iter().find(|t| t.edges.iter().any(|e| e.0 == edge)).map(|t| t.side)
    }

    /// An edge was cut in two at a share of its length; the part after the cut starts at `new`.
    pub fn split(&mut self, edge: EdgeRef, at: f32, new: Id) {
        for t in &mut self.ties {
            let Some(k) = t.edges.iter().position(|e| e.0 == edge) else { continue };
            let [from, to] = t.edges[k].1;
            let after = EdgeRef { point: new, ..edge };
            let head = (from < at - 1e-4).then(|| (edge, [from / at, (to / at).min(1.0)]));
            let rest = |v: f32| ((v - at) / (1.0 - at)).clamp(0.0, 1.0);
            let tail = (to > at + 1e-4).then(|| (after, [rest(from), rest(to)]));
            t.edges.splice(k..=k, head.into_iter().chain(tail));
        }
    }

    /// Part of a piece became another, which stays in the same place.
    pub fn hand_over(&mut self, from: Id, to: Id, edges: &std::collections::BTreeSet<Id>) {
        for b in self.boxes.iter_mut().filter(|b| b.patterns.contains(&from) && !b.patterns.contains(&to)) {
            b.patterns.push(to);
        }
        for (e, _) in self.ties.iter_mut().flat_map(|t| t.edges.iter_mut()) {
            if e.pattern == from && edges.contains(&e.point) {
                e.pattern = to;
            }
        }
    }

    /// A piece was turned over on itself; `renamed` says by which point each edge is now named.
    pub fn mirrored(&mut self, pattern: Id, renamed: &[(Id, Id)]) {
        for t in &mut self.ties {
            if t.edges.first().is_none_or(|e| e.0.pattern != pattern) {
                continue;
            }
            for (e, span) in t.edges.iter_mut().filter(|e| e.0.pattern == pattern) {
                if let Some(&(_, new)) = renamed.iter().find(|(old, _)| *old == e.point) {
                    e.point = new;
                    *span = [1.0 - span[1], 1.0 - span[0]];
                }
            }
            t.edges.reverse();
            t.turned = !t.turned;
        }
    }

    fn settle(&mut self, patterns: &[Pattern], seams: &dyn Fn(Id) -> bool) {
        let alive = |e: EdgeRef| patterns.iter().any(|p| p.id == e.pattern && p.edge_slot(e.point).is_some());
        let mut taken: Vec<Id> = Vec::new();
        for b in &mut self.boxes {
            b.patterns.retain(|&id| {
                let keep = patterns.iter().any(|p| p.id == id) && !taken.contains(&id);
                taken.push(id);
                keep
            });
        }
        let boxes = &self.boxes;
        let there = |(id, n): Side| boxes.iter().any(|b| b.id == id && (n as usize) < b.corners.len());
        let inside = |(id, _): Side, p: Id| boxes.iter().any(|b| b.id == id && b.patterns.contains(&p));
        self.joins.retain(|j| there(j.a) && there(j.b));
        for t in &mut self.ties {
            t.edges.retain(|(e, _)| alive(*e) && inside(t.side, e.pattern));
        }
        self.ties.retain(|t| there(t.side) && !t.edges.is_empty());
        self.seams.retain(|&s| seams(s));
    }

    fn to_json(&self) -> Json {
        let side = |(id, n): Side| Json::Arr(vec![id.into(), n.into()]);
        let boxes = self
            .boxes
            .iter()
            .map(|b| {
                let json = Json::obj()
                    .with("id", b.id.into())
                    .with("kind", Json::str(KINDS[b.kind]))
                    .with("tag", Json::str(&b.tag))
                    .with("corners", Json::Arr(b.corners.iter().map(|&c| vec2_json(c)).collect()))
                    .with("patterns", Json::Arr(b.patterns.iter().map(|&p| p.into()).collect()));
                match &b.placement {
                    Some(p) => json.with("placement", placement_json(p)),
                    None => json,
                }
            })
            .collect();
        let joins = self
            .joins
            .iter()
            .map(|j| Json::obj().with("a", side(j.a)).with("b", side(j.b)).with("flip", j.flip.into()))
            .collect();
        let ties = self
            .ties
            .iter()
            .map(|t| {
                let edges = t.edges.iter().map(|(e, s)| {
                    Json::obj()
                        .with("pattern", e.pattern.into())
                        .with("point", e.point.into())
                        .with("span", Json::Arr(vec![Json::f32(s[0]), Json::f32(s[1])]))
                });
                Json::obj()
                    .with("side", side(t.side))
                    .with("edges", Json::Arr(edges.collect()))
                    .with("turned", t.turned.into())
            })
            .collect();
        Json::obj()
            .with("style", Json::str(&self.style))
            .with("boxes", Json::Arr(boxes))
            .with("joins", Json::Arr(joins))
            .with("ties", Json::Arr(ties))
            .with("seams", Json::Arr(self.seams.iter().map(|&s| s.into()).collect()))
    }

    fn read(
        o: &Obj<'_>,
        ids: &mut Vec<Id>,
        patterns: &[Pattern],
        seams: &[Id],
    ) -> Result<Modular, ProjectError> {
        let mut out = Modular { style: text_of(o, "style", 120)?, ..Modular::default() };
        for (i, b) in o.list("boxes", MAX_BOXES)?.iter().enumerate() {
            let o = Obj::new(b, format!("{}[{i}]", o.at("boxes")))?;
            let corners = o.list("corners", 200)?;
            let corners: Vec<Vec2> =
                corners.iter().map(|c| read_vec2(c, &o.at("corners"))).collect::<Result<_, _>>()?;
            if corners.len() < 3 {
                return Err(damaged(&o.at("corners"), "has fewer than three corners"));
            }
            let mut inside = Vec::new();
            for p in o.list("patterns", 500)? {
                let id = p.as_u32().filter(|id| patterns.iter().any(|p| p.id == *id));
                let id =
                    id.ok_or_else(|| damaged(&o.at("patterns"), "names a pattern that does not exist"))?;
                if inside.contains(&id) || out.of(id).is_some() {
                    return Err(damaged(&o.at("patterns"), "puts a pattern in two places"));
                }
                inside.push(id);
            }
            let made = BlockBox {
                id: o.id("id")?,
                kind: word(&o, "kind", KINDS)?,
                tag: text_of(&o, "tag", 120)?,
                corners,
                placement: match o.json.get("placement") {
                    None | Some(Json::Null) => None,
                    Some(p) => Some(read_placement(&Obj::new(p, o.at("placement"))?)?),
                },
                patterns: inside,
            };
            ids.push(made.id);
            out.boxes.push(made);
        }
        let boxes = out.boxes.clone();
        let side = |json: Option<&Json>, path: String| -> Result<Side, ProjectError> {
            let side = match json.and_then(Json::as_array) {
                Some([a, b]) => a.as_u32().zip(b.as_u32()),
                _ => None,
            };
            side.filter(|s| boxes.iter().any(|b| b.id == s.0 && (s.1 as usize) < b.corners.len()))
                .ok_or_else(|| damaged(&path, "is not a side of a box"))
        };
        for (i, j) in o.list("joins", 2_000)?.iter().enumerate() {
            let o = Obj::new(j, format!("{}[{i}]", o.at("joins")))?;
            let join = Join {
                a: side(o.json.get("a"), o.at("a"))?,
                b: side(o.json.get("b"), o.at("b"))?,
                flip: o.flag_or("flip", false)?,
            };
            if join.a == join.b
                || out.joins.iter().any(|k| [k.a, k.b].contains(&join.a) || [k.a, k.b].contains(&join.b))
            {
                return Err(damaged(&o.path, "joins a side twice"));
            }
            out.joins.push(join);
        }
        for (i, t) in o.list("ties", 2_000)?.iter().enumerate() {
            let o = Obj::new(t, format!("{}[{i}]", o.at("ties")))?;
            let mut tie = Tie {
                side: side(o.json.get("side"), o.at("side"))?,
                edges: Vec::new(),
                turned: o.flag_or("turned", false)?,
            };
            let inside = &boxes.iter().find(|b| b.id == tie.side.0).expect("the side was found").patterns;
            for e in o.list("edges", 64)? {
                let e = Obj::new(e, o.at("edges"))?;
                let edge = EdgeRef { pattern: e.id("pattern")?, point: e.id("point")? };
                let known = inside.contains(&edge.pattern)
                    && patterns.iter().any(|p| p.id == edge.pattern && p.edge_slot(edge.point).is_some());
                if !known || out.tied(edge).is_some() || tie.edges.iter().any(|x| x.0 == edge) {
                    return Err(damaged(&o.path, "names an edge that is not there or is tied twice"));
                }
                let span = match e.json.get("span").and_then(Json::as_array) {
                    Some([a, b]) => a.as_f32().zip(b.as_f32()),
                    _ => None,
                };
                let span = span.filter(|(a, b)| *a >= 0.0 && *b <= 1.0 && a < b);
                let (a, b) = span.ok_or_else(|| damaged(&e.at("span"), "is not a stretch of the edge"))?;
                tie.edges.push((edge, [a, b]));
            }
            if tie.edges.is_empty() || out.tie(tie.side).is_some() {
                return Err(damaged(&o.path, "ties nothing, or a side twice"));
            }
            out.ties.push(tie);
        }
        for s in o.list("seams", 100_000)? {
            let id = s.as_u32().filter(|s| seams.contains(s) && !out.seams.contains(s));
            out.seams.push(id.ok_or_else(|| damaged(&o.at("seams"), "names a seam that does not exist"))?);
        }
        Ok(out)
    }
}

fn word(o: &Obj<'_>, key: &str, words: &[&str]) -> Result<usize, ProjectError> {
    let found = o.req(key)?.as_str().and_then(|w| words.iter().position(|x| *x == w));
    found.ok_or_else(|| damaged(&o.at(key), "is not a known word"))
}

/// A text that may be missing or empty.
fn text_of(o: &Obj<'_>, key: &str, most: usize) -> Result<String, ProjectError> {
    match o.json.get(key) {
        None | Some(Json::Null) => Ok(String::new()),
        Some(v) => {
            let text = v.as_str().ok_or_else(|| damaged(&o.at(key), "is not text"))?;
            Ok(clean_text(text).chars().take(most).collect())
        }
    }
}

impl More {
    pub fn settle(&mut self, patterns: &[Pattern], seams: &dyn Fn(Id) -> bool) {
        self.modular.settle(patterns, seams);
    }

    fn rest(&self, states: Vec<Json>) -> Json {
        let rows = self.rows.iter().map(|r| {
            Json::obj().with("category", Json::str(CATEGORIES[r.category])).with("text", Json::str(&r.text))
        });
        let guides = self.guides.iter().map(|g| {
            Json::obj()
                .with("id", g.id.into())
                .with("at", vec2_json(g.at))
                .with("angle", Json::f32(g.angle))
                .with("locked", g.locked.into())
        });
        Json::obj()
            .with("rows", Json::Arr(rows.collect()))
            .with("showSheet", self.show.into())
            .with("states", Json::Arr(states))
            .with("guides", Json::Arr(guides.collect()))
            .with("modular", self.modular.to_json())
    }

    /// For the interface: the states by name only, without what they hold.
    pub fn to_json(&self) -> Json {
        let name = |s: &State| Json::obj().with("id", s.id.into()).with("name", Json::str(&s.name));
        self.rest(self.states.iter().map(name).collect())
    }

    /// For the file: everything.
    pub fn stored_json(&self) -> Json {
        let state = |s: &State| {
            Json::obj()
                .with("id", s.id.into())
                .with("name", Json::str(&s.name))
                .with("text", Json::str(&*s.text))
                .with("picture", Json::str(&*s.picture))
        };
        self.rest(self.states.iter().map(state).collect())
    }

    pub(crate) fn read(
        json: &Json,
        ids: &mut Vec<Id>,
        patterns: &[Pattern],
        seams: &[Id],
    ) -> Result<More, ProjectError> {
        let o = Obj::new(json, "garment.more")?;
        let mut out = More { rows: Vec::new(), show: o.flag_or("showSheet", false)?, ..More::default() };
        for (i, r) in o.list("rows", MAX_ROWS)?.iter().enumerate() {
            let r = Obj::new(r, format!("{}[{i}]", o.at("rows")))?;
            out.rows.push(Row {
                category: word(&r, "category", CATEGORIES)?,
                text: text_of(&r, "text", MAX_TEXT)?,
            });
        }
        for (i, s) in o.list("states", MAX_STATES)?.iter().enumerate() {
            let s = Obj::new(s, format!("{}[{i}]", o.at("states")))?;
            let text = |key: &str| -> Result<Arc<str>, ProjectError> {
                Ok(s.req(key)?.as_str().ok_or_else(|| damaged(&s.at(key), "is not text"))?.into())
            };
            // What a state holds is read, and refused if it is wrong, when the state is opened.
            let state = State {
                id: s.id("id")?,
                name: s.text("name")?,
                text: text("text")?,
                picture: text("picture")?,
            };
            ids.push(state.id);
            out.states.push(state);
        }
        for (i, g) in o.list("guides", MAX_GUIDES)?.iter().enumerate() {
            let g = Obj::new(g, format!("{}[{i}]", o.at("guides")))?;
            let guide = Guide {
                id: g.id("id")?,
                at: g.vec2("at")?,
                angle: g.num("angle", -360.0, 360.0)?,
                locked: g.flag_or("locked", false)?,
            };
            ids.push(guide.id);
            out.guides.push(guide);
        }
        out.modular = Modular::read(&o.child("modular")?, ids, patterns, seams)?;
        Ok(out)
    }
}

/// A guide is refused beyond the table, like everything else on it.
pub fn on_table(p: Vec2) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.x.abs() <= limits::COORD && p.y.abs() <= limits::COORD
}

/// A tag as stored: one line, and it may be empty.
pub fn clean_tag(s: &str) -> String {
    if s.trim().is_empty() {
        String::new()
    } else {
        clean_name(s)
    }
}
