//! How the fitting room is shown: styles, maps, what is hidden, background, lights, the section
//! plane, the camera and the saved views. It belongs to the session, never to the garment, and both
//! the interface and the engine's own pictures are drawn from it.

use crate::render::{Camera, Faces, Lights};
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::math::{v3, Vec3};
use cc_core::project::{clean_name, color_from_hex, color_to_hex};

pub const GARMENT: &[&str] = &["textured", "thick", "transparent", "plain", "mesh", "pieces"];
pub const MANNEQUIN: &[&str] = &["plain", "transparent", "mesh"];
pub const FACES: &[&str] = &["both", "outside", "inside"];
pub const MAPS: &[&str] = &["none", "strain", "stress", "pressure", "distance", "fit"];
pub const SCALES: &[&str] = &["garment", "fabric"];
pub const DIRECTIONS: &[&str] = &["all", "weft", "warp", "bias"];
pub const GRAPHS: &[&str] = &["smooth", "steps"];
pub const PALETTES: &[&str] = &["color", "grey"];
/// What can be shown or hidden, each a switch of `view.show`.
pub const SHOWN: &[&str] = &[
    "mannequin",
    "garment",
    "objects",
    "pins",
    "seams",
    "lines",
    "grid",
    "points",
    "volumes",
    "measures",
    "lengths",
    "legend",
    "navigator",
    "threads",
    "baselines",
    "thirds",
    "size",
    "speed",
    "table_seams",
    "table_mesh",
];
const MAX_VIEWS: usize = 200;
const MAX_HIDDEN: usize = 4_000;
/// Steps of a map's scale.
pub const STEPS: usize = 8;

/// From blue for nothing to red for the most: the scale of the map and its colours.
const SPECTRUM: [[f32; 3]; STEPS] = [
    of_255(41, 71, 217),
    of_255(28, 140, 230),
    of_255(26, 189, 184),
    of_255(51, 194, 92),
    of_255(158, 209, 46),
    of_255(245, 209, 36),
    of_255(242, 133, 31),
    of_255(219, 36, 31),
];

const fn of_255(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

pub fn palette(index: usize) -> [[f32; 3]; STEPS] {
    if index == 0 {
        return SPECTRUM;
    }
    std::array::from_fn(|k| [(242 - 30 * k) as f32 / 255.0; 3])
}

/// The classes of the fit map, from loose to unwearable: the share of the fabric's comfortable
/// stretch at which each starts.
pub const FIT: [f32; 3] = [0.5, 0.8, 1.0];

/// How a map of the cloth is drawn. Words are kept as their place in the lists above.
#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    pub kind: usize,
    pub scale: usize,
    pub direction: usize,
    pub graph: usize,
    pub palette: usize,
    /// The top of the scale for each kind, when the person set one.
    pub max: [Option<f32>; 6],
    pub colors: [[f32; 3]; STEPS],
}

/// The top of the scale when nobody set one: strain in per cent (100 is unstretched), stress in
/// kPa, pressure in kPa, distance in mm. The fit map has classes instead.
pub const TOPS: [f32; 6] = [0.0, 120.0, 100.0, 4.0, 25.0, 0.0];
/// What the person may set as the top of each.
pub const TOP_LIMITS: [(f32, f32); 6] =
    [(0.0, 0.0), (100.5, 400.0), (1.0, 10_000.0), (0.1, 200.0), (2.0, 25.0), (0.0, 0.0)];

impl Map {
    pub fn top(&self) -> f32 {
        self.max[self.kind].unwrap_or(TOPS[self.kind])
    }

    /// The colour at a share of the scale, 0 to 1.
    pub fn color(&self, share: f32) -> [f32; 3] {
        let x = if share.is_nan() { 0.0 } else { share.clamp(0.0, 1.0) };
        if self.graph == 1 {
            return self.colors[((x * STEPS as f32) as usize).min(STEPS - 1)];
        }
        let x = x * (STEPS - 1) as f32;
        let k = (x as usize).min(STEPS - 2);
        let t = x - k as f32;
        std::array::from_fn(|c| self.colors[k][c] + (self.colors[k + 1][c] - self.colors[k][c]) * t)
    }

    /// The colours of the fit map: nothing to say, tight, very tight, cannot be worn.
    pub fn fit_color(&self, class: usize) -> [f32; 3] {
        let color = [[0.96, 0.96, 0.95], [0.98, 0.85, 0.15], [0.96, 0.52, 0.10], [0.85, 0.10, 0.10]];
        let grey = [[0.96; 3], [0.70; 3], [0.42; 3], [0.10; 3]];
        if self.palette == 0 {
            color[class.min(3)]
        } else {
            grey[class.min(3)]
        }
    }
}

/// A plane that cuts the room in two and hides one side. It lies flat with its angles at zero, and
/// what is above it is hidden.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub on: bool,
    pub at: Vec3,
    /// Degrees about x, y and z.
    pub turn: Vec3,
    /// Whether the frame that marks it is drawn.
    pub frame: bool,
}

impl Section {
    /// Its two directions and the side that is hidden.
    pub fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let f = cc_core::math::Frame::from_euler_deg(Vec3::ZERO, self.turn.y, self.turn.x, self.turn.z);
        (f.x, f.z, f.y)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedView {
    pub id: Id,
    pub name: String,
    pub camera: Camera,
    /// The display as it was, when the view restores it too.
    pub display: Option<Json>,
    /// How far what is sharp is, in a final render of this view.
    pub focus: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub garment: usize,
    pub mannequin: usize,
    pub faces: usize,
    pub map: Map,
    /// In the order of `SHOWN`.
    pub shown: [bool; SHOWN.len()],
    pub shown: [bool; 15],
    pub hidden: Vec<Id>,
    /// Pieces shown alone, while something is: everything else steps aside.
    pub alone: Option<Vec<Id>>,
    /// Top and bottom of the background; none is the interface's own.
    pub background: Option<([f32; 3], [f32; 3])>,
    pub light: usize,
    pub strength: f32,
    pub section: Section,
    pub camera: Camera,
    pub views: Vec<SavedView>,
    /// The stretch a person set as a fabric's comfortable limit, as a share.
    pub limits: Vec<(Id, f32)>,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            garment: 0,
            mannequin: 0,
            faces: 0,
            map: Map {
                kind: 0,
                scale: 0,
                direction: 0,
                graph: 0,
                palette: 0,
                max: [None; 6],
                colors: SPECTRUM,
            },
            // What a new garment is seen with; the rest is there when it is asked for.
            shown: std::array::from_fn(|k| !matches!(k, 4 | 7 | 8 | 13..=17)),
            shown: [
                true, true, true, true, false, true, true, false, false, true, true, true, true, true, false,
            ],
            hidden: Vec::new(),
            alone: None,
            background: None,
            light: 0,
            strength: 1.0,
            section: Section { on: false, at: v3(0.0, 1000.0, 0.0), turn: Vec3::ZERO, frame: true },
            camera: Camera::default(),
            views: Vec::new(),
            limits: Vec::new(),
        }
    }
}

pub fn camera_json(c: &Camera) -> Json {
    Json::obj()
        .with("x", Json::f32(c.target.x))
        .with("y", Json::f32(c.target.y))
        .with("z", Json::f32(c.target.z))
        .with("yaw", Json::f32(c.yaw))
        .with("pitch", Json::f32(c.pitch))
        .with("distance", Json::f32(c.distance))
        .with("fov", Json::f32(c.fov))
        .with("parallel", c.parallel.into())
}

fn vec_json(v: Vec3) -> Json {
    Json::Arr(vec![Json::f32(v.x), Json::f32(v.y), Json::f32(v.z)])
}

fn light_json(l: &[f32; 4]) -> Json {
    Json::Arr(l.iter().map(|&v| Json::f32(v)).collect())
}

/// Reads fields of a settings object; a missing one keeps what there is, a wrong one is an error
/// that names it.
struct Reader<'a>(&'a Json);

impl Reader<'_> {
    fn number(&self, name: &str, lo: f32, hi: f32, into: &mut f32) -> Result<(), String> {
        match self.0.get(name) {
            None | Some(Json::Null) => Ok(()),
            Some(v) => match v.as_f32() {
                Some(n) if n.is_finite() && (lo..=hi).contains(&n) => {
                    *into = n;
                    Ok(())
                }
                _ => Err(format!("'{name}' must be a number from {lo} to {hi}")),
            },
        }
    }

    fn word(&self, name: &str, words: &[&str], into: &mut usize) -> Result<(), String> {
        match self.0.get(name) {
            None | Some(Json::Null) => Ok(()),
            Some(v) => match v.as_str().and_then(|s| words.iter().position(|w| *w == s)) {
                Some(k) => {
                    *into = k;
                    Ok(())
                }
                None => Err(format!("'{name}' must be one of: {}", words.join(", "))),
            },
        }
    }

    fn flag(&self, name: &str, into: &mut bool) -> Result<(), String> {
        match self.0.get(name) {
            None | Some(Json::Null) => Ok(()),
            Some(v) => {
                *into = v.as_bool().ok_or_else(|| format!("'{name}' must be true or false"))?;
                Ok(())
            }
        }
    }

    fn color(&self, name: &str) -> Result<[f32; 3], String> {
        let text = self.0.get(name).and_then(Json::as_str);
        text.and_then(color_from_hex).ok_or_else(|| format!("'{name}' must be a colour such as #a1b2c3"))
    }

    fn vector(&self, name: &str, limit: f32, into: &mut Vec3) -> Result<(), String> {
        let Some(v) = self.0.get(name) else { return Ok(()) };
        let n: Vec<f32> = v.as_array().unwrap_or(&[]).iter().filter_map(Json::as_f32).collect();
        match n[..] {
            [x, y, z] if [x, y, z].iter().all(|n| n.is_finite() && n.abs() <= limit) => {
                *into = v3(x, y, z);
                Ok(())
            }
            _ => Err(format!("'{name}' must be three numbers within {limit}")),
        }
    }
}

pub const DISTANCE: (f32, f32) = (50.0, 50_000.0);
pub const FOV: (f32, f32) = (5.0, 100.0);
pub const ROOM: f32 = 20_000.0;

pub fn read_camera(json: &Json, start: Camera) -> Result<Camera, String> {
    let (mut c, r) = (start, Reader(json));
    r.number("x", -ROOM, ROOM, &mut c.target.x)?;
    r.number("y", -ROOM, ROOM, &mut c.target.y)?;
    r.number("z", -ROOM, ROOM, &mut c.target.z)?;
    r.number("yaw", -36_000.0, 36_000.0, &mut c.yaw)?;
    r.number("pitch", -90.0, 90.0, &mut c.pitch)?;
    r.number("distance", DISTANCE.0, DISTANCE.1, &mut c.distance)?;
    r.number("fov", FOV.0, FOV.1, &mut c.fov)?;
    r.flag("parallel", &mut c.parallel)?;
    Ok(c)
}

impl Look {
    pub fn shows(&self, what: &str) -> bool {
        SHOWN.iter().position(|w| *w == what).is_some_and(|k| self.shown[k])
    }

    /// Whether a piece is drawn.
    pub fn shows_piece(&self, pattern: Id) -> bool {
        match &self.alone {
            Some(only) => only.contains(&pattern),
            None => self.shows("garment") && !self.hidden.contains(&pattern),
        }
    }

    pub fn lights(&self) -> Lights {
        Lights::preset(self.light).times(self.strength)
    }

    /// Which sides of the cloth's triangles are drawn. A thick cloth is closed: its triangles are
    /// left out instead, and all that remain face out.
    pub fn cloth_faces(&self) -> Faces {
        match self.faces {
            _ if GARMENT[self.garment] == "thick" => Faces::Outside,
            1 => Faces::Outside,
            2 => Faces::Inside,
            _ => Faces::Both,
        }
    }

    pub fn cloth_alpha(&self) -> f32 {
        if GARMENT[self.garment] == "transparent" {
            0.45
        } else {
            1.0
        }
    }

    pub fn body_alpha(&self) -> f32 {
        if MANNEQUIN[self.mannequin] == "transparent" {
            0.35
        } else {
            1.0
        }
    }

    /// How bright the back of the cloth is: darker, so that the two sides are told apart, unless the
    /// cloth is drawn with its thickness.
    pub fn back(&self) -> f32 {
        if GARMENT[self.garment] == "thick" || self.map.kind > 0 {
            1.0
        } else {
            0.72
        }
    }

    /// The part a saved view may restore.
    pub fn display_json(&self) -> Json {
        let map = &self.map;
        let ids = |l: &[Id]| Json::Arr(l.iter().map(|&i| i.into()).collect());
        let colors = |c: &[[f32; 3]]| Json::Arr(c.iter().map(|&c| Json::str(color_to_hex(c))).collect());
        let mut shown = Json::obj();
        for (what, on) in SHOWN.iter().zip(self.shown) {
            shown.set(what, on.into());
        }
        let s = &self.section;
        Json::obj()
            .with("garment", Json::str(GARMENT[self.garment]))
            .with("mannequin", Json::str(MANNEQUIN[self.mannequin]))
            .with("faces", Json::str(FACES[self.faces]))
            .with(
                "map",
                Json::obj()
                    .with("kind", Json::str(MAPS[map.kind]))
                    .with("scale", Json::str(SCALES[map.scale]))
                    .with("direction", Json::str(DIRECTIONS[map.direction]))
                    .with("graph", Json::str(GRAPHS[map.graph]))
                    .with("palette", Json::str(PALETTES[map.palette]))
                    .with("max", Json::Arr(map.max.iter().map(|m| m.map_or(Json::Null, Json::f32)).collect()))
                    .with("colors", colors(&map.colors)),
            )
            .with("show", shown)
            .with("hidden", ids(&self.hidden))
            .with(
                "background",
                self.background.map_or(Json::Null, |(top, bottom)| {
                    Json::obj()
                        .with("top", Json::str(color_to_hex(top)))
                        .with("bottom", Json::str(color_to_hex(bottom)))
                }),
            )
            .with("light", Json::str(Lights::KEYS[self.light]))
            .with("strength", Json::f32(self.strength))
            .with(
                "section",
                Json::obj()
                    .with("on", s.on.into())
                    .with("at", vec_json(s.at))
                    .with("turn", vec_json(s.turn))
                    .with("frame", s.frame.into()),
            )
    }

    /// Everything, as the interface and the settings file have it.
    pub fn to_json(&self) -> Json {
        let views = self
            .views
            .iter()
            .map(|v| {
                let view = Json::obj()
                    .with("id", v.id.into())
                    .with("name", Json::str(&v.name))
                    .with("camera", camera_json(&v.camera));
                let view = match v.focus {
                    Some(f) => view.with("focus", f.into()),
                    None => view,
                };
                match &v.display {
                    Some(d) => view.with("display", d.clone()),
                    None => view,
                }
            })
            .collect();
        self.display_json().with("camera", camera_json(&self.camera)).with("views", Json::Arr(views))
    }

    /// What the interface needs to draw the same, worked out here so that it is decided once.
    pub fn drawing_json(&self) -> Json {
        let l = self.lights();
        let (u, v, away) = self.section.axes();
        Json::obj()
            .with("clothAlpha", Json::f32(self.cloth_alpha()))
            .with("bodyAlpha", Json::f32(self.body_alpha()))
            .with("back", Json::f32(self.back()))
            .with(
                "faces",
                Json::str(match self.cloth_faces() {
                    Faces::Both => "both",
                    Faces::Outside => "outside",
                    Faces::Inside => "inside",
                }),
            )
            .with("ambient", Json::f32(l.ambient))
            .with("key", light_json(&l.key))
            .with("fill", light_json(&l.fill))
            .with("rim", light_json(&l.rim))
            .with("sectionAxes", Json::Arr(vec![vec_json(u), vec_json(v), vec_json(away)]))
    }

    /// Takes over the display settings there are in `json`. On an error nothing has changed.
    pub fn read_display(&mut self, json: &Json) -> Result<(), String> {
        if json.as_object().is_none() {
            return Err("the settings must be an object".to_string());
        }
        let (mut next, r) = (self.clone(), Reader(json));
        r.word("garment", GARMENT, &mut next.garment)?;
        r.word("mannequin", MANNEQUIN, &mut next.mannequin)?;
        r.word("faces", FACES, &mut next.faces)?;
        r.word("light", Lights::KEYS, &mut next.light)?;
        r.number("strength", 0.0, 4.0, &mut next.strength)?;
        if let Some(m) = json.get("map") {
            let r = Reader(m);
            r.word("kind", MAPS, &mut next.map.kind)?;
            r.word("scale", SCALES, &mut next.map.scale)?;
            r.word("direction", DIRECTIONS, &mut next.map.direction)?;
            r.word("graph", GRAPHS, &mut next.map.graph)?;
            r.word("palette", PALETTES, &mut next.map.palette)?;
            if let Some(max) = m.get("max") {
                let list = max.as_array().filter(|l| l.len() == 6).ok_or("'max' must have six places")?;
                for (k, v) in list.iter().enumerate() {
                    let (lo, hi) = TOP_LIMITS[k];
                    next.map.max[k] =
                        match v {
                            Json::Null => None,
                            v => Some(v.as_f32().filter(|n| (lo..=hi).contains(n)).ok_or(format!(
                                "the top of the {} scale must be from {lo} to {hi}",
                                MAPS[k]
                            ))?),
                        };
                }
            }
            if let Some(colors) = m.get("colors") {
                let list: Vec<[f32; 3]> = colors
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(Json::as_str)
                    .filter_map(color_from_hex)
                    .collect();
                next.map.colors =
                    list.try_into().map_err(|_| "'colors' must be eight colours".to_string())?;
            }
        }
        if let Some(s) = json.get("show") {
            for (k, what) in SHOWN.iter().enumerate() {
                Reader(s).flag(what, &mut next.shown[k])?;
            }
        }
        if let Some(h) = json.get("hidden") {
            let list = h.as_array().filter(|l| l.len() <= MAX_HIDDEN).ok_or("'hidden' must be a list")?;
            next.hidden = list
                .iter()
                .map(|i| i.as_u32().ok_or("'hidden' must be a list of identifiers"))
                .collect::<Result<_, _>>()?;
        }
        match json.get("background") {
            None => {}
            Some(Json::Null) => next.background = None,
            Some(b) => next.background = Some((Reader(b).color("top")?, Reader(b).color("bottom")?)),
        }
        if let Some(s) = json.get("section") {
            let r = Reader(s);
            r.flag("on", &mut next.section.on)?;
            r.flag("frame", &mut next.section.frame)?;
            r.vector("at", ROOM, &mut next.section.at)?;
            r.vector("turn", 3600.0, &mut next.section.turn)?;
        }
        *self = next;
        Ok(())
    }

    /// Takes over a whole settings object: the display, the camera and the saved views. On an error
    /// nothing has changed.
    pub fn read(&mut self, json: &Json) -> Result<(), String> {
        let mut next = self.clone();
        next.read_display(json)?;
        if let Some(c) = json.get("camera") {
            next.camera = read_camera(c, next.camera)?;
        }
        if let Some(views) = json.get("views") {
            let list = views
                .as_array()
                .filter(|l| l.len() <= MAX_VIEWS)
                .ok_or(format!("'views' must be a list of at most {MAX_VIEWS}"))?;
            next.views.clear();
            for v in list {
                let name = v.get("name").and_then(Json::as_str).ok_or("a saved view has no name")?;
                let camera = v.get("camera").ok_or("a saved view has no camera")?;
                let display = v.get("display").filter(|d| !d.is_null()).cloned();
                if let Some(d) = &display {
                    Look::default().read_display(d)?;
                }
                let camera = read_camera(camera, Camera::default())?;
                let mut focus = f32::NAN;
                Reader(v).number("focus", 10.0, 100_000.0, &mut focus)?;
                next.add_view(name, camera, display)?;
                if let Some(v) = next.views.last_mut() {
                    v.focus = (!focus.is_nan()).then_some(focus);
                }
            }
        }
        *self = next;
        Ok(())
    }

    pub fn add_view(&mut self, name: &str, camera: Camera, display: Option<Json>) -> Result<Id, String> {
        if self.views.len() >= MAX_VIEWS {
            return Err(format!("there are already {MAX_VIEWS} saved views"));
        }
        let id = self.views.iter().map(|v| v.id).max().unwrap_or(0) + 1;
        self.views.push(SavedView { id, name: clean_name(name), camera, display, focus: None });
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_wrong_ones_change_nothing() {
        let mut look = Look { garment: 1, ..Look::default() };
        look.map.kind = 2;
        look.map.max[2] = Some(50.0);
        look.hidden = vec![3, 9];
        look.background = Some(([0.0, 0.2, 0.4], [1.0, 1.0, 1.0]));
        look.section.turn = v3(90.0, 0.0, 15.0);
        look.camera.parallel = true;
        let display = Some(look.display_json());
        look.add_view("Left shoulder", Camera { yaw: 71.5, ..Camera::default() }, display).unwrap();
        let mut back = Look::default();
        back.read(&Json::parse(&look.to_json().to_compact()).unwrap()).unwrap();
        assert_eq!(back, look);
        for wrong in [
            r#"{"garment":"velvet"}"#,
            r#"{"strength":9}"#,
            r##"{"background":{"top":"#000000"}}"##,
            r#"{"hidden":["a"]}"#,
            r#"{"section":{"at":[0,1]}}"#,
            r#"{"garment":"mesh","camera":{"pitch":120}}"#,
            r#"{"map":{"max":[null,50,null,null,null,null]}}"#,
            r##"{"map":{"colors":["#000000"]}}"##,
            r#"{"views":[{"name":"x"}]}"#,
            r#"[]"#,
        ] {
            let before = back.clone();
            assert!(back.read(&Json::parse(wrong).unwrap()).is_err(), "{wrong}");
            assert_eq!(back, before, "{wrong} changed something");
        }
    }

    #[test]
    fn the_scale_goes_from_its_first_colour_to_its_last() {
        let mut map = Look::default().map;
        assert_eq!(map.color(0.0), SPECTRUM[0]);
        let same = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
        assert!(same(map.color(1.0), SPECTRUM[7]));
        assert!(same(map.color(7.0), SPECTRUM[7]));
        assert_eq!(map.color(f32::NAN), SPECTRUM[0]);
        let mid = map.color(0.5);
        assert!((mid[0] - (SPECTRUM[3][0] + SPECTRUM[4][0]) * 0.5).abs() < 1e-5);
        map.graph = 1;
        assert_eq!(map.color(0.5), SPECTRUM[4]);
        assert_eq!(map.color(0.49), SPECTRUM[3]);
        assert!(palette(1).iter().all(|c| c[0] == c[1] && c[1] == c[2]));
    }

    #[test]
    fn a_flat_section_hides_what_is_above_it() {
        let mut s = Look::default().section;
        assert!((s.axes().2 - Vec3::Y).length() < 1e-6);
        s.turn = v3(90.0, 0.0, 0.0);
        assert!((s.axes().2 - Vec3::Z).length() < 1e-5, "{:?}", s.axes().2);
    }
}
