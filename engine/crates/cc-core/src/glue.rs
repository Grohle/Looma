//! Glue: a piece (a pocket, a label, a reinforcement) bonded over an area to another it lies on, so that
//! in the simulation it follows that one's movement and shape.
//!
//! Where each point of the glued piece is bonded is where it lies over the base on the pattern table: a
//! piece moved or turned there takes its bond along. The bond can also be seen as in a mirror, across the
//! middle of its area, either way.

use crate::doc::{Id, Pattern};
use crate::geom;
use crate::json::Json;
use crate::math::{v2, Vec2};
use crate::trims::Reader;

pub mod ranges {
    pub const STRENGTH: (f32, f32) = (0.0, 100.0);
    pub const THICKNESS: (f32, f32) = (0.0, 10.0);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Glue {
    pub id: Id,
    pub name: String,
    /// The piece glued, and the one it is glued to.
    pub piece: Id,
    pub base: Id,
    /// The closed shape inside the glued piece that is the area glued; the whole piece when none.
    pub shape: Option<Id>,
    /// 0 to 100: how firmly the two hold together.
    pub strength: f32,
    /// What it adds between the two, in millimetres.
    pub thickness: f32,
    /// Seen in a mirror across its area's middle: left for right, top for bottom.
    pub flip: [bool; 2],
}

impl Glue {
    /// The area glued, as a closed line in the glued piece's own coordinates.
    pub fn area(&self, piece: &Pattern) -> Vec<Vec2> {
        let Some(shape) = self.shape else { return piece.outline() };
        let Some(line) = piece.inner.iter().find(|l| l.id == shape && l.closed) else { return Vec::new() };
        let mut out: Vec<Vec2> = Vec::new();
        for p in &line.points {
            let Some(edge) = piece.line_of(p.id) else { continue };
            let skip =
                usize::from(out.last().is_some_and(|l| edge.first().is_some_and(|f| l.distance(*f) < 1e-3)));
            out.extend_from_slice(&edge[skip..]);
        }
        out
    }

    /// Whether a point of the glued piece is in the area glued.
    pub fn holds(&self, piece: &Pattern, p: Vec2) -> bool {
        let area = self.area(piece);
        area.len() > 2 && (geom::point_in_polygon(p, &area) || geom::distance_to_polygon(p, &area) < 0.5)
    }

    /// Where a point of the glued piece is bonded, in the base's own coordinates.
    pub fn on_base(&self, piece: &Pattern, base: &Pattern, p: Vec2) -> Vec2 {
        let area = self.area(piece);
        let (lo, hi) = if area.is_empty() { (p, p) } else { geom::bounds(&area) };
        let middle = (lo + hi) * 0.5;
        let p = v2(
            if self.flip[0] { 2.0 * middle.x - p.x } else { p.x },
            if self.flip[1] { 2.0 * middle.y - p.y } else { p.y },
        );
        base.from_table(piece.to_table(p))
    }

    pub fn to_json(&self) -> Json {
        Json::obj()
            .with("id", self.id.into())
            .with("name", Json::str(&self.name))
            .with("piece", self.piece.into())
            .with("base", self.base.into())
            .with("shape", self.shape.map_or(Json::Null, Json::from))
            .with("strength", self.strength.into())
            .with("thickness", self.thickness.into())
            .with("flip", Json::Arr(vec![self.flip[0].into(), self.flip[1].into()]))
    }

    /// Reads one from a project file; it must name two pieces there are and, if any, a closed shape of
    /// the glued one.
    pub fn read(o: &Reader<'_>, patterns: &[Pattern]) -> Result<Glue, String> {
        let piece_id = o.id("piece")?;
        let Some(piece) = patterns.iter().find(|p| p.id == piece_id) else {
            return o.wrong("piece", "names a pattern that does not exist");
        };
        let base = o.id("base")?;
        if base == piece_id || !patterns.iter().any(|p| p.id == base) {
            return o.wrong("base", "names no other pattern there is");
        }
        let shape = match o.json.get("shape") {
            None | Some(Json::Null) => None,
            Some(_) => {
                let id = o.id("shape")?;
                if !piece.inner.iter().any(|l| l.id == id && l.closed) {
                    return o.wrong("shape", "names no closed shape of the glued pattern");
                }
                Some(id)
            }
        };
        let flip = match o.json.get("flip").map(Json::as_array) {
            None => [false; 2],
            Some(Some([a, b])) => [a.as_bool().unwrap_or(false), b.as_bool().unwrap_or(false)],
            Some(_) => return o.wrong("flip", "is not a pair of true or false"),
        };
        Ok(Glue {
            id: o.id("id")?,
            name: crate::project::clean_name(&o.text("name")),
            piece: piece_id,
            base,
            shape,
            strength: o.num("strength", ranges::STRENGTH, 80.0)?,
            thickness: o.num("thickness", ranges::THICKNESS, 0.0)?,
            flip,
        })
    }
}
