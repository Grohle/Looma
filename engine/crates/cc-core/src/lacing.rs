//! Lacing: a cord through holes of the pieces, in the order they were picked. The cord is a piece of its
//! own, an ordinary one: it is cut, sewn to nothing and draped like any other, and starts laid along the
//! way it goes through the holes.

use crate::doc::{Id, Pattern};
use crate::json::Json;
use crate::trims::Reader;

pub mod ranges {
    /// How far the cord arcs away from the cloth between two holes, as a share of the way between them.
    pub const CURVATURE: (f32, f32) = (0.0, 100.0);
    /// How wide the cord is cut, millimetres.
    pub const WIDTH: (f32, f32) = (2.0, 30.0);
    /// How much cord is left past the first hole and the last.
    pub const TAIL: (f32, f32) = (0.0, 1000.0);
}

/// The most holes one cord goes through.
pub const MAX_HOLES: usize = 200;

/// A hole the cord goes through, and whether it goes through it the other way round from the one the
/// holes take in turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    pub pattern: Id,
    pub line: Id,
    pub reversed: bool,
    /// How far along the cord it passes through, as a share of the cord's length.
    pub at: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lacing {
    pub id: Id,
    pub name: String,
    /// The cord: a piece of the garment.
    pub piece: Id,
    pub holes: Vec<Hole>,
    pub curvature: f32,
    pub width: f32,
    pub tail: f32,
}

impl Hole {
    /// Whether a piece has this hole: a closed line of it that cuts its cloth away.
    pub fn on(&self, p: &Pattern) -> bool {
        p.id == self.pattern && p.inner.iter().any(|l| l.id == self.line && l.closed && l.hole)
    }
}

impl Lacing {
    /// Which way the cord goes through a hole: from the back of the cloth to its face, or the other way.
    /// The first goes up from the back and the rest take turns, unless one was turned round.
    pub fn up(&self, k: usize) -> bool {
        k.is_multiple_of(2) != self.holes.get(k).is_some_and(|h| h.reversed)
    }

    pub fn to_json(&self) -> Json {
        let hole = |h: &Hole| {
            Json::obj()
                .with("pattern", h.pattern.into())
                .with("line", h.line.into())
                .with("reversed", h.reversed.into())
                .with("at", h.at.into())
        };
        Json::obj()
            .with("id", self.id.into())
            .with("name", Json::str(&self.name))
            .with("piece", self.piece.into())
            .with("holes", Json::Arr(self.holes.iter().map(hole).collect()))
            .with("curvature", self.curvature.into())
            .with("width", self.width.into())
            .with("tail", self.tail.into())
    }

    /// Reads one from a project file: its cord a piece there is, and at least two holes that are.
    pub fn read(o: &Reader<'_>, patterns: &[Pattern]) -> Result<Lacing, String> {
        let piece = o.id("piece")?;
        if !patterns.iter().any(|p| p.id == piece) {
            return o.wrong("piece", "names a pattern that does not exist");
        }
        let Some(list) = o.json.get("holes").and_then(Json::as_array) else {
            return o.wrong("holes", "is not a list");
        };
        if !(2..=MAX_HOLES).contains(&list.len()) {
            return o.wrong("holes", "does not hold two to two hundred holes");
        }
        let mut holes = Vec::new();
        for h in list {
            let id = |key: &str| h.get(key).and_then(Json::as_u32);
            let (Some(pattern), Some(line)) = (id("pattern"), id("line")) else {
                return o.wrong("holes", "holds one that does not say its piece and its line");
            };
            let reversed = h.get("reversed").and_then(Json::as_bool).unwrap_or(false);
            let Some(at) =
                h.get("at").and_then(Json::as_f64).map(|x| x as f32).filter(|x| (0.0..=1.0).contains(x))
            else {
                return o.wrong("holes", "holds one that does not say where along the cord it is");
            };
            let hole = Hole { pattern, line, reversed, at };
            if !patterns.iter().any(|p| hole.on(p)) {
                return o.wrong("holes", "names a hole there is not");
            }
            holes.push(hole);
        }
        Ok(Lacing {
            id: o.id("id")?,
            name: crate::project::clean_name(&o.text("name")),
            piece,
            holes,
            curvature: o.num("curvature", ranges::CURVATURE, 30.0)?,
            width: o.num("width", ranges::WIDTH, 5.0)?,
            tail: o.num("tail", ranges::TAIL, 150.0)?,
        })
    }
}
