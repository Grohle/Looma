//! The wind of the fitting room: controllers that blow on the cloth while it is simulated. Each is
//! a scene object of the project with a place of its own, a way it blows and how far it reaches;
//! several may stand in one room. Nothing hangs from a piece, so nothing else needs to know of them.

use crate::doc::{limits, Id};
use crate::json::Json;
use crate::math::{v3, Vec3};
use crate::project::{damaged, Obj, ProjectError};

/// As many as a room can hold; a handful is plenty for any garment.
pub const MAX_WINDS: usize = 8;
pub const KINDS: &[&str] = &["spherical", "planar"];
/// Seconds a gust cycle may take; 0 is a steady wind.
pub const FREQUENCY: (f32, f32) = (0.0, 600.0);
/// Millimetres a bounded wind may reach.
pub const REACH: (f32, f32) = (50.0, 100_000.0);

/// Whether the wind radiates from where the controller stands, or blows one way from wherever it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindKind {
    Spherical,
    Planar,
}

impl WindKind {
    pub const ALL: [WindKind; 2] = [WindKind::Spherical, WindKind::Planar];

    pub fn key(self) -> &'static str {
        KINDS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<WindKind> {
        WindKind::ALL.into_iter().find(|k| k.key() == key)
    }
}

/// One controller. Lengths are millimetres, angles degrees, as everywhere at the edges of the engine.
#[derive(Clone, Debug, PartialEq)]
pub struct Wind {
    pub id: Id,
    pub name: String,
    pub kind: WindKind,
    /// Whether it blows.
    pub on: bool,
    /// Where it stands. A spherical wind blows outwards from here.
    pub at: Vec3,
    /// The one way a planar wind blows: round from the front towards the mannequin's left, and up.
    pub turn: f32,
    pub tilt: f32,
    /// How hard it blows, 0 to 100.
    pub strength: f32,
    /// How much it loses along its way, 0 to 100: at 0 it never weakens, at 100 it dies on the spot.
    pub decay: f32,
    /// Seconds of the cycle over which it swells and drops; 0 is steady.
    pub frequency: f32,
    /// How erratic it is, 0 to 100: gusts and lulls that never repeat.
    pub turbulence: f32,
    /// How far it reaches, in millimetres; none is the whole room.
    pub reach: Option<f32>,
}

impl Wind {
    pub fn new(id: Id, name: &str) -> Wind {
        Wind {
            id,
            name: name.to_string(),
            kind: WindKind::Spherical,
            on: true,
            // Out of the way, beside and above the mannequin's shoulder, blowing inwards.
            at: v3(900.0, 1600.0, 400.0),
            turn: 55.0,
            tilt: -5.0,
            strength: 30.0,
            decay: 10.0,
            frequency: 0.0,
            turbulence: 0.0,
            reach: None,
        }
    }

    /// The numbers a controller may be given, with their limits.
    pub fn numbers(&mut self) -> [(&'static str, &mut f32, f32, f32); 8] {
        [
            ("x", &mut self.at.x, -limits::COORD, limits::COORD),
            ("y", &mut self.at.y, -limits::COORD, limits::COORD),
            ("z", &mut self.at.z, -limits::COORD, limits::COORD),
            ("turn", &mut self.turn, -360.0, 360.0),
            ("tilt", &mut self.tilt, -90.0, 90.0),
            ("strength", &mut self.strength, 0.0, 100.0),
            ("decay", &mut self.decay, 0.0, 100.0),
            ("frequency", &mut self.frequency, FREQUENCY.0, FREQUENCY.1),
        ]
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj()
            .with("id", self.id.into())
            .with("name", Json::str(&self.name))
            .with("kind", Json::str(self.kind.key()))
            .with("on", self.on.into())
            .with("turbulence", self.turbulence.into())
            .with("reach", self.reach.map_or(Json::Null, Json::f32));
        let mut copy = self.clone();
        for (key, v, _, _) in copy.numbers() {
            o.set(key, (*v).into());
        }
        o
    }

    fn read(o: &Obj<'_>) -> Result<Wind, ProjectError> {
        let kind = o.req("kind")?.as_str().and_then(WindKind::from_key);
        let kind = kind.ok_or_else(|| damaged(&o.at("kind"), "is not a kind of wind"))?;
        let mut w = Wind::new(o.id("id")?, &o.text("name")?);
        w.on = o.flag_or("on", true)?;
        for (key, v, lo, hi) in w.numbers() {
            *v = o.num_or(key, lo, hi, *v)?;
        }
        w.kind = kind;
        w.turbulence = o.num_or("turbulence", 0.0, 100.0, 0.0)?;
        w.reach = match o.json.get("reach") {
            None | Some(Json::Null) => None,
            Some(_) => Some(o.num("reach", REACH.0, REACH.1)?),
        };
        Ok(w)
    }
}

/// An id no controller has.
pub fn new_id(winds: &[Wind]) -> Id {
    winds.iter().map(|w| w.id).max().unwrap_or(0) + 1
}

/// The room's wind as the interface and the file see it.
pub fn to_json(winds: &[Wind]) -> Json {
    Json::Arr(winds.iter().map(|w| w.to_json()).collect())
}

/// The wind of a project, checked: at most `MAX_WINDS`, none twice, every number in range.
pub fn read(json: Option<&Json>, path: &str) -> Result<Vec<Wind>, ProjectError> {
    let Some(json) = json else { return Ok(Vec::new()) };
    let list = json.as_array().filter(|l| l.len() <= MAX_WINDS);
    let list = list.ok_or_else(|| damaged(path, &format!("is not a list of at most {MAX_WINDS} winds")))?;
    let mut winds: Vec<Wind> = Vec::new();
    for (i, w) in list.iter().enumerate() {
        let read = Wind::read(&Obj::new(w, format!("{path}[{i}]"))?)?;
        if winds.iter().any(|w| w.id == read.id) {
            return Err(damaged(&format!("{path}[{i}]"), "is there twice"));
        }
        winds.push(read);
    }
    Ok(winds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Wind> {
        let mut a = Wind::new(1, "North wind");
        a.kind = WindKind::Planar;
        a.at = v3(-1200.0, 400.0, 0.0);
        a.turn = 90.0;
        a.tilt = 0.0;
        a.strength = 45.5;
        a.decay = 20.0;
        a.frequency = 6.0;
        a.turbulence = 30.0;
        a.reach = Some(2500.0);
        vec![a, Wind::new(2, "Draught")]
    }

    #[test]
    fn a_round_trip_keeps_every_field() {
        let winds = sample();
        let read = read(Some(&to_json(&winds)), "garment.wind").unwrap();
        assert_eq!(winds, read);
    }

    #[test]
    fn a_missing_reach_is_the_whole_room() {
        let winds = sample();
        let json = to_json(&winds);
        assert_eq!(json.as_array().unwrap()[1].get("reach"), Some(&Json::Null));
        assert_eq!(read(Some(&json), "garment.wind").unwrap()[1].reach, None);
    }

    #[test]
    fn a_wrong_number_or_twice_the_same_id_is_refused() {
        let winds = sample();
        let broken = |change: u32| {
            let mut list = to_json(&winds).as_array().unwrap().to_vec();
            match change {
                0 => list[0].set("strength", 101.0.into()),
                _ => list[1].set("id", 1u32.into()),
            }
            Json::Arr(list)
        };
        assert!(read(Some(&broken(0)), "garment.wind").is_err());
        assert!(read(Some(&broken(1)), "garment.wind").is_err());
        // And more controllers than the room can hold.
        let one = to_json(&winds).as_array().unwrap()[0].clone();
        let many = Json::Arr((0..MAX_WINDS + 1).map(|_| one.clone()).collect());
        assert!(read(Some(&many), "garment.wind").is_err());
    }
}
