//! Commands on the lights and the studio, and final renders made in one go.

use super::{lighting, Session, LIGHTINGS};
use crate::command::{Args, CommandError, CommandResult};
use crate::png;
use crate::render::Camera;
use crate::trace::film::{Develop, Film};
use crate::trace::lamps::DOMES;
use crate::trace::Frame;
use crate::video::jpeg;
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::lightfiles::{DomePicture, Profile};
use cc_core::math::v3;
use cc_core::project::{clean_name, color_from_hex};
use cc_core::stage::{Light, LightKind, Stage, Studio, MAX_LIGHTS};
use std::sync::Arc;

pub const FORMATS: &[&str] = &["png", "jpg"];
/// The files lights and settings of a render are kept in.
const LIGHTS_FILE: &str = "looma-lights";
const STUDIO_FILE: &str = "looma-render";

fn color(a: &Args<'_>, name: &str) -> Result<Option<[f32; 3]>, CommandError> {
    let Some(hex) = a.text(name)? else { return Ok(None) };
    let c = color_from_hex(hex);
    c.map(Some).ok_or_else(|| CommandError::bad(format!("'{name}' must be a colour such as #a1b2c3")))
}

fn bytes(a: &Args<'_>, name: &str) -> Result<Option<Vec<u8>>, CommandError> {
    let Some(text) = a.text(name)? else { return Ok(None) };
    let data = cc_core::base64::decode(text);
    data.map(Some).map_err(|_| CommandError::bad(format!("'{name}' must be a file's bytes in base64")))
}

fn settings_file(format: &str, extension: &str, key: &str, content: Json) -> CommandResult {
    let text = Json::obj().with("format", Json::str(format)).with("schema", 1u32.into()).with(key, content);
    Ok(Json::obj().with("text", Json::str(text.to_pretty())).with("extension", Json::str(extension)))
}

fn read_settings(a: &Args<'_>, format: &str, key: &str) -> Result<Json, CommandError> {
    let json = Json::parse(a.text("text")?.unwrap_or(""))
        .map_err(|e| CommandError::refused(format!("the file is not JSON: {e}")))?;
    let known = json.get("format").and_then(Json::as_str) == Some(format)
        && json.get("schema").and_then(Json::as_u32) == Some(1);
    match json.get(key) {
        Some(content) if known => Ok(content.clone()),
        _ => Err(CommandError::refused(format!("that is not a {format} file this version reads"))),
    }
}

impl Session {
    /// The lights as the garment's own, so that they can be changed: the default ones become its.
    fn own_lights(&mut self) -> &mut Vec<Light> {
        if self.doc.stage.lights.is_empty() && !self.doc.stage.dark {
            self.doc.stage.lights = lighting(LIGHTINGS[0]);
        }
        &mut self.doc.stage.lights
    }

    fn set_light(l: &mut Light, a: &Args<'_>) -> Result<(), CommandError> {
        if let Some(name) = a.text("name")? {
            l.name = clean_name(name);
        }
        for (key, flag) in
            [("on", &mut l.on), ("shown", &mut l.shown), ("seen", &mut l.seen), ("finite", &mut l.finite)]
        {
            *flag = a.flag(key)?.unwrap_or(*flag);
        }
        l.color = color(a, "color")?.unwrap_or(l.color);
        for (key, v, lo, hi) in l.numbers() {
            *v = a.number(key, lo, hi)?.unwrap_or(*v);
        }
        if let Some(word) = a.choice("surroundings")? {
            l.surroundings = DOMES.iter().position(|d| *d == word).unwrap_or(0);
            l.picture = None;
        }
        if let Some(file) = bytes(a, "picture")? {
            if l.kind != LightKind::Dome {
                return Err(CommandError::refused("only a dome light takes a picture of the surroundings"));
            }
            l.picture = Some(Arc::new(DomePicture::read(&file).map_err(CommandError::refused)?));
        }
        if let Some(file) = bytes(a, "profile")? {
            if l.kind != LightKind::Ies {
                return Err(CommandError::refused("only an IES light takes an IES file"));
            }
            let text = String::from_utf8_lossy(&file).into_owned();
            let profile = Profile::parse(&text).map_err(CommandError::refused)?;
            l.profile = Some(Arc::new((text, profile)));
        }
        if a.flag("own_lumens")? == Some(true) {
            l.lumens = None;
        }
        l.lumens = a.number("lumens", 0.0, 1e7)?.or(l.lumens);
        if l.finite && l.kind != LightKind::Dome {
            return Err(CommandError::refused("only a dome light can be finite"));
        }
        Ok(())
    }

    pub(super) fn edit_lights(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "light.add" => self.light_add(a),
            "light.update" => (|| {
                let id = a.need_id("light")?;
                let found = self.own_lights().iter_mut().find(|l| l.id == id);
                Session::set_light(found.ok_or_else(|| CommandError::not_found("light", id))?, a)?;
                Ok(Json::obj())
            })(),
            "light.delete" => (|| {
                let ids = a.ids("lights", MAX_LIGHTS)?;
                let lights = self.own_lights();
                if let Some(&id) = ids.iter().find(|&&id| lights.iter().all(|l| l.id != id)) {
                    return Err(CommandError::not_found("light", id));
                }
                lights.retain(|l| !ids.contains(&l.id));
                self.doc.stage.dark = self.doc.stage.lights.is_empty();
                Ok(Json::obj())
            })(),
            "light.show-all" => {
                self.own_lights().iter_mut().for_each(|l| l.shown = true);
                Ok(Json::obj())
            }
            "light.preset" => (|| {
                let key = a.choice("preset")?.unwrap_or(LIGHTINGS[0]);
                self.doc.stage.lights = lighting(key);
                self.doc.stage.dark = false;
                Ok(Json::obj().with("lights", self.doc.stage.lights.len().into()))
            })(),
            "light.load" => (|| {
                let json = read_settings(a, LIGHTS_FILE, "lights")?;
                let lights = Stage::read_lights(&json, "lights", DOMES.len() - 1);
                self.doc.stage.lights = lights.map_err(|e| CommandError::refused(e.to_string()))?;
                self.doc.stage.dark = self.doc.stage.lights.is_empty();
                Ok(Json::obj().with("lights", self.doc.stage.lights.len().into()))
            })(),
            "render.settings" => self.render_settings(a),
            "render.load-settings" => (|| {
                let json = read_settings(a, STUDIO_FILE, "render")?;
                self.doc.stage.studio =
                    Studio::read(&json, "render").map_err(|e| CommandError::refused(e.to_string()))?;
                Ok(Json::obj())
            })(),
            "render.focus" => (|| {
                let aspect = a.number("aspect", 0.05, 20.0)?;
                let s = &self.doc.stage.studio;
                let width = aspect.map_or(s.width, |r| s.height * r).clamp(16.0, 60_000.0) as u32;
                let frame = Frame::whole(width, s.height as u32);
                let scene = self.trace_scene(self.seeing.look.camera, frame, None);
                let (x, y) = (a.need_number("x", 0.0, 1.0)?, a.need_number("y", 0.0, 1.0)?);
                let Some((far, at)) = scene.pick(x, y) else {
                    return Err(CommandError::refused("there is nothing there to focus on"));
                };
                (self.doc.stage.studio.focus, self.doc.stage.studio.blur) =
                    (far.clamp(10.0, 100_000.0), true);
                let o = Json::obj().with("focus", far.into()).with("x", at.x.into());
                Ok(o.with("y", at.y.into()).with("z", at.z.into()))
            })(),
            _ => return None,
        })
    }

    fn light_add(&mut self, a: &Args<'_>) -> CommandResult {
        let kind = a.choice("kind")?.and_then(LightKind::from_key);
        let kind = kind.ok_or_else(|| CommandError::bad("unknown kind of light"))?;
        self.own_lights();
        if self.doc.stage.lights.len() >= MAX_LIGHTS {
            return Err(CommandError::refused("the garment already has as many lights as it can hold"));
        }
        let name = match kind {
            LightKind::Rectangle => ("Rectangle light", "Luz rectangular"),
            LightKind::Sphere => ("Sphere light", "Luz esférica"),
            LightKind::Spot => ("Spot", "Foco"),
            LightKind::Directional => ("Directional light", "Luz direccional"),
            LightKind::Ies => ("Measured light", "Luz medida"),
            LightKind::Dome => ("Dome", "Cúpula"),
        };
        let mut l = Light::new(self.doc.stage.new_id(), self.language.pick(name.0, name.1), kind);
        if kind != LightKind::Dome {
            // Where a photographer would put it: beside the camera, above, looking at the chest.
            let (yaw, to) = ((self.seeing.look.camera.yaw - 40.0).to_radians(), v3(0.0, 1150.0, 0.0));
            l.at = to + v3(yaw.sin() * 1900.0, 1000.0, yaw.cos() * 1900.0);
            l.turn = (yaw.to_degrees() + 180.0).rem_euclid(360.0);
            l.tilt = -(1000.0f32 / 1900.0).atan().to_degrees();
            l.strength = if kind == LightKind::Directional { 1.0 } else { 5.0 };
        } else {
            (l.turn, l.tilt) = (0.0, 0.0);
        }
        Session::set_light(&mut l, a)?;
        if kind == LightKind::Ies && l.profile.is_none() {
            return Err(CommandError::bad("a measured light needs its IES file in 'profile'"));
        }
        let id = l.id;
        self.doc.stage.lights.push(l);
        self.doc.stage.dark = false;
        Ok(Json::obj().with("light", id.into()))
    }

    fn render_settings(&mut self, a: &Args<'_>) -> CommandResult {
        let mut s = self.doc.stage.studio.clone();
        let (numbers, flags, words, colors) = s.parts();
        for (key, v, lo, hi) in numbers {
            *v = a.number(key, lo, hi)?.unwrap_or(*v);
        }
        for (key, v) in flags {
            *v = a.flag(key)?.unwrap_or(*v);
        }
        for (key, v, list) in words {
            *v = a.choice(key)?.and_then(|w| list.iter().position(|l| *l == w)).unwrap_or(*v);
        }
        for (key, v) in colors {
            *v = color(a, key)?.unwrap_or(*v);
        }
        (s.width, s.height) = (s.width.round(), s.height.round());
        if let Some(problem) = s.problem() {
            return Err(CommandError::refused(problem));
        }
        self.doc.stage.studio = s;
        Ok(Json::obj())
    }

    pub(super) fn query_lights(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "light.save" => {
                let all = Stage { lights: self.lighting(), ..Stage::default() }.to_json(true);
                settings_file(
                    LIGHTS_FILE,
                    "llights",
                    "lights",
                    all.get("lights").cloned().unwrap_or(Json::Null),
                )
            }
            "render.save-settings" => {
                settings_file(STUDIO_FILE, "lrender", "render", self.doc.stage.studio.to_json())
            }
            "render.picture" => self.render_picture(a),
            _ => return None,
        })
    }

    /// How the film of a render becomes a picture.
    pub fn developing(&self) -> Develop {
        let s = &self.doc.stage.studio;
        let open = 8.0 / s.f_number;
        Develop {
            exposure: s.iso / 100.0 * 60.0 / s.shutter * open * open * 2f32.powf(s.exposure),
            contrast: s.contrast,
            curve: s.curve,
            burn: s.burn,
            background: (!s.clear).then_some((s.top, s.bottom)),
            clean: s.clean,
            shadow: s.shadow_strength,
        }
    }

    /// A whole render in this thread and, where there are others, with their help.
    pub fn render_now(&mut self, camera: Camera, frame: Frame, focus: Option<f32>, samples: u32) -> Vec<u8> {
        let scene = self.trace_scene(camera, frame, focus);
        let mut film = Film::new(frame.w, frame.h);
        const ROWS: u32 = 16;
        let strips: Vec<u32> = (0..frame.h).step_by(ROWS as usize).collect();
        let draw = |y: u32| {
            let tile = (0, y, frame.w, ROWS.min(frame.h - y));
            let mut out = Vec::new();
            scene.tile(tile, 0, samples, &mut out);
            (tile, out)
        };
        #[cfg(target_arch = "wasm32")]
        let drawn: Vec<_> = strips.into_iter().map(draw).collect();
        #[cfg(not(target_arch = "wasm32"))]
        let drawn = {
            let helpers = std::thread::available_parallelism().map_or(1, usize::from).min(16);
            let next = std::sync::atomic::AtomicUsize::new(0);
            let (strips, next, draw) = (&strips, &next, &draw);
            std::thread::scope(|scope| {
                let work = move || {
                    let mut own = Vec::new();
                    while let Some(&y) = strips.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        own.push(draw(y));
                    }
                    own
                };
                let all: Vec<_> = (0..helpers).map(|_| scope.spawn(work)).collect();
                all.into_iter().flat_map(|h| h.join().expect("a helper drew its strips")).collect::<Vec<_>>()
            })
        };
        for (tile, out) in &drawn {
            film.add(*tile, samples, out);
        }
        film.develop(&self.developing())
    }

    /// Puts a colourway's looks on while something is made, without it being an edit.
    pub(super) fn dressed_in<T>(
        &mut self,
        colorway: Option<Id>,
        make: impl FnOnce(&mut Session) -> T,
    ) -> Result<T, CommandError> {
        let Some(id) = colorway else { return Ok(make(self)) };
        let before = self.doc.clone();
        if let Err(e) = self.wear_colorway(id) {
            self.doc = before;
            return Err(e);
        }
        let made = make(self);
        self.doc = before;
        Ok(made)
    }

    fn render_picture(&mut self, a: &Args<'_>) -> CommandResult {
        let s = self.doc.stage.studio.clone();
        let samples = a.integer("samples", 1, 4096)?.unwrap_or(16) as u32;
        let (w, h) = (s.width as u32, s.height as u32);
        let mut frame = Frame::whole(w, h);
        let part = |name, or: f32| a.number(name, 0.0, 1.0).map(|v| v.unwrap_or(or));
        let (x0, y0, x1, y1) =
            (part("left", 0.0)?, part("upper", 0.0)?, part("right", 1.0)?, part("lower", 1.0)?);
        if x1 <= x0 || y1 <= y0 {
            return Err(CommandError::bad(
                "the region must have its right side after its left and its lower after its upper",
            ));
        }
        (frame.x, frame.y) = ((x0 * w as f32) as u32, (y0 * h as f32) as u32);
        frame.w = ((x1 * w as f32).round() as u32).min(w).saturating_sub(frame.x).max(1);
        frame.h = ((y1 * h as f32).round() as u32).min(h).saturating_sub(frame.y).max(1);
        let jpg = a.choice("format")? == Some("jpg");
        if jpg && s.clear {
            return Err(CommandError::refused("a JPG cannot be see-through; ask for a PNG or a background"));
        }
        let views: Vec<(String, Camera, Option<f32>)> = a
            .ids("views", 200)?
            .into_iter()
            .map(|id| {
                let v = self.seeing.look.views.iter().find(|v| v.id == id);
                v.map(|v| (v.name.clone(), v.camera, v.focus))
                    .ok_or_else(|| CommandError::not_found("saved view", id))
            })
            .collect::<Result<_, _>>()?;
        let views =
            if views.is_empty() { vec![("render".into(), self.seeing.look.camera, None)] } else { views };
        let all = self.doc.production.colorways.iter().map(|c| c.id);
        let ways: Vec<Option<Id>> = match a.flag("all_colorways")? {
            Some(true) => all.map(Some).collect(),
            _ => a.ids("colorways", 200)?.into_iter().map(Some).collect(),
        };
        let ways = if ways.is_empty() { vec![None] } else { ways };
        if (views.len() * ways.len()) as u64 * u64::from(frame.w * frame.h) * u64::from(samples)
            > 20_000_000_000
        {
            return Err(CommandError::refused(
                "that is too much for one go; ask for fewer pictures or samples",
            ));
        }
        let mut files = Vec::new();
        for way in ways {
            let named = self
                .doc
                .production
                .colorways
                .iter()
                .find(|c| Some(c.id) == way)
                .map(|c| format!(" {}", c.name));
            for (name, camera, focus) in &views {
                let pixels = self.dressed_in(way, |s| s.render_now(*camera, frame, *focus, samples))?;
                let (data, extension) = picture_file(&pixels, (frame.w, frame.h), s.clear, jpg, s.ppi);
                let name: String = format!("{:02} {name}{}", files.len() + 1, named.as_deref().unwrap_or(""))
                    .chars()
                    .map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' })
                    .collect();
                let data = Json::str(cc_core::base64::encode(&data));
                files.push(
                    Json::obj().with("name", Json::str(format!("{name}.{extension}"))).with("data", data),
                );
            }
        }
        Ok(Json::obj().with("files", Json::Arr(files)))
    }
}

/// A picture of RGBA pixels as the file a person asked for.
pub fn picture_file(
    rgba: &[u8],
    (w, h): (u32, u32),
    clear: bool,
    jpg: bool,
    ppi: f32,
) -> (Vec<u8>, &'static str) {
    if jpg {
        return (jpeg(w, h, rgba, 92), "jpg");
    }
    let png =
        if clear { png::encode(w, h, 4, rgba) } else { png::encode(w, h, 3, &crate::render::opaque(rgba)) };
    (crate::session::seeing::with_ppi(png, (ppi >= 10.0).then_some(ppi)), "png")
}
