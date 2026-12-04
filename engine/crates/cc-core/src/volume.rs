//! Volume: what a set of pieces encloses as they hang, in litres, for bags and the like. Measured once
//! into a mesh of its own that stays as it was when the pieces move on, as a snapshot does.

use crate::doc::Id;
use crate::json::Json;
use crate::math::{v3, Vec3};
use crate::trims::Reader;

pub mod ranges {
    /// How much the measurement mesh may be grown or shrunk about its middle.
    pub const SCALE: (f32, f32) = (0.5, 1.5);
    pub const LITRES: (f32, f32) = (0.0, 10_000.0);
    pub const TOLERANCE: (f32, f32) = (0.0, 10_000.0);
}

/// The most points and triangles a measurement mesh keeps.
pub const MAX_POINTS: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub id: Id,
    pub name: String,
    /// The pieces measured.
    pub patterns: Vec<Id>,
    /// The measurement mesh as measured, millimetres: closed, its faces turned out.
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    /// What it holds at its own size.
    pub litres: f32,
    /// Grown or shrunk about its middle.
    pub scale: f32,
    /// What it is meant to hold, and by how much it may miss, in litres or as a share of the target.
    pub target: Option<f32>,
    pub tolerance: f32,
    pub percent: bool,
}

impl Volume {
    /// The middle the mesh is grown about.
    pub fn middle(&self) -> Vec3 {
        let n = self.positions.len().max(1) as f32;
        self.positions.iter().fold(Vec3::ZERO, |s, &p| s + p) * (1.0 / n)
    }

    /// The mesh as it is drawn: at its scale.
    pub fn shown(&self) -> Vec<Vec3> {
        let m = self.middle();
        self.positions.iter().map(|&p| m + (p - m) * self.scale).collect()
    }

    /// What it holds now, at its scale.
    pub fn now(&self) -> f32 {
        self.litres * self.scale.powi(3)
    }

    /// Whether it holds what it is meant to, within its tolerance; nothing to say without a target.
    pub fn within(&self) -> Option<bool> {
        let target = self.target?;
        let room = if self.percent { target * self.tolerance / 100.0 } else { self.tolerance };
        Some((self.now() - target).abs() <= room + 1e-6)
    }

    pub fn to_json(&self) -> Json {
        let flat = self.positions.iter().flat_map(|p| [p.x, p.y, p.z]).map(Json::f32).collect();
        Json::obj()
            .with("id", self.id.into())
            .with("name", Json::str(&self.name))
            .with("patterns", Json::Arr(self.patterns.iter().map(|&p| p.into()).collect()))
            .with("positions", Json::Arr(flat))
            .with("triangles", Json::Arr(self.triangles.iter().flatten().map(|&i| i.into()).collect()))
            .with("litres", self.litres.into())
            .with("now", self.now().into())
            .with("scale", self.scale.into())
            .with("target", self.target.map_or(Json::Null, Json::f32))
            .with("tolerance", self.tolerance.into())
            .with("percent", self.percent.into())
            .with("within", self.within().map_or(Json::Null, Json::from))
    }

    /// Reads one from a project file: numbers finite, the mesh within bounds, its triangles naming its
    /// points. The pieces it names need not be there any more: it is a snapshot.
    pub fn read(o: &Reader<'_>) -> Result<Volume, String> {
        let numbers = |key: &str| -> Result<Vec<f32>, String> {
            let Some(list) = o.json.get(key).and_then(Json::as_array) else {
                return o.wrong(key, "is not a list");
            };
            if list.len() > MAX_POINTS * 3 {
                return o.wrong(key, "is too long");
            }
            list.iter()
                .map(|v| v.as_f64().map(|x| x as f32).filter(|x| x.is_finite() && x.abs() < 1e6))
                .collect::<Option<Vec<f32>>>()
                .map_or_else(|| o.wrong(key, "holds something that is not a number in range"), Ok)
        };
        let flat = numbers("positions")?;
        if flat.len() % 3 != 0 {
            return o.wrong("positions", "is not in threes");
        }
        let positions: Vec<Vec3> = flat.chunks(3).map(|c| v3(c[0], c[1], c[2])).collect();
        let corners = numbers("triangles")?;
        if corners.len() % 3 != 0
            || corners.iter().any(|&i| i < 0.0 || i.fract() != 0.0 || i as usize >= positions.len())
        {
            return o.wrong("triangles", "names points the mesh does not have");
        }
        let triangles = corners.chunks(3).map(|c| [c[0] as u32, c[1] as u32, c[2] as u32]).collect();
        let patterns = match o.json.get("patterns").and_then(Json::as_array) {
            Some(list) if list.len() <= 2_000 => list.iter().filter_map(Json::as_u32).collect(),
            _ => return o.wrong("patterns", "is not a list of pieces"),
        };
        let target = match o.json.get("target") {
            None | Some(Json::Null) => None,
            Some(_) => Some(o.num("target", ranges::LITRES, 0.0)?),
        };
        Ok(Volume {
            id: o.id("id")?,
            name: crate::project::clean_name(&o.text("name")),
            patterns,
            positions,
            triangles,
            litres: o.num("litres", ranges::LITRES, 0.0)?,
            scale: o.num("scale", ranges::SCALE, 1.0)?,
            target,
            tolerance: o.num("tolerance", ranges::TOLERANCE, 0.0)?,
            percent: o.flag("percent", false)?,
        })
    }
}
