//! The timeline: recording the garment as it is simulated, playing it, and keys that move the camera,
//! the lights, the forces and what holds the cloth.
//!
//! Keys are named in a text: `camera/aim@10, light:3/strength@20`. Where the mannequin stands is recorded
//! with the cloth, frame by frame; its own movement is the mannequin's (`session/avatar.rs`).

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::look::{camera_json, read_camera};
use crate::render::Camera;
use crate::session::production::binary_file;
use crate::video::Video;
use cc_core::doc::{Document, Id};
use cc_core::json::Json;
use cc_core::math::{v3, Vec3};
use cc_core::project::clean_name;
use cc_core::recording::Recording;
use cc_core::stage::{
    keyable, properties, Key, Layer, Light, Marker, Property, Row, Slopes, Target, Way, MAX_FRAMES, MAX_KEYS,
    MAX_MARKERS, MAX_ROWS, SAME, STEEPEST,
};
use cc_sim::cloth::Cloth;

const CAMERA_FILE: &str = "looma-camera";

/// How the garment moved, and where in that it is being looked at. No part of the garment.
#[derive(Default)]
pub struct Film {
    pub recording: Option<Recording>,
    /// Steps until the next frame, while it is being recorded, counted in frames.
    running: Option<f32>,
    /// What was let go by keys when the cloth was last built, and the forces the garment has by itself.
    loose: Vec<(Target, i32)>,
    forces: Option<(f32, f32)>,
    /// The frame that is looked at; nothing when the garment is as it hangs.
    pub frame: Option<f32>,
    /// How it hung before it was looked at.
    rest: Option<cc_core::project::Drape>,
    /// Counts what is put on show, so that whoever draws knows.
    shown: u32,
    /// A clip copied, waiting to be pasted.
    pub(super) clipboard: Option<super::clips::Copied>,
}

impl Film {
    /// What a project brings.
    pub fn of(recording: Option<Recording>) -> Film {
        Film { recording, ..Film::default() }
    }
}

/// One of the places a text of keys names.
type Named = (Target, String, f32);

fn refused<T>(message: &str) -> Result<T, CommandError> {
    Err(CommandError::refused(message))
}

fn nothing() -> CommandResult {
    Ok(Json::obj())
}

fn target(a: &Args<'_>) -> Result<Target, CommandError> {
    let of = a.choice("of")?.unwrap_or("camera");
    Target::new(of, a.id("id")?).ok_or_else(|| CommandError::bad(format!("which {of}? 'id' is needed")))
}

fn named(a: &Args<'_>) -> Result<Vec<Named>, CommandError> {
    let text = a.text("keys")?.unwrap_or("");
    let wrong = |t: &str| CommandError::bad(format!("'{t}' does not name a key, as camera/aim@10 does"));
    let one = |t: &str| {
        let (place, frame) = t.split_once('@')?;
        let (of, property) = place.split_once('/')?;
        let (of, id) = match of.split_once(':') {
            Some((of, id)) => (of, Some(id.parse().ok()?)),
            None => (of, None),
        };
        Some((
            Target::new(of, id)?,
            property.to_string(),
            frame.parse().ok().filter(|f: &f32| f.is_finite())?,
        ))
    };
    let list = text.split(',').map(str::trim).filter(|t| !t.is_empty());
    let list: Vec<Named> = list.map(|t| one(t).ok_or_else(|| wrong(t))).collect::<Result<_, _>>()?;
    if list.is_empty() || list.len() > MAX_KEYS {
        return Err(CommandError::bad("'keys' must name at least one key"));
    }
    Ok(list)
}

impl Session {
    // ---- recording and playing -----------------------------------------------------------------

    /// What keys say of the forces and of what holds the cloth, while it is recorded.
    pub(in crate::session) fn before_step(&mut self) {
        if self.film.frame.is_some() && self.film.running.is_none() {
            // Simulating goes on from what is seen.
            (self.film.frame, self.film.rest) = (None, None);
        }
        if self.film.running.is_none() {
            return;
        }
        let Some(r) = &self.film.recording else { return };
        let frame = r.shots.len() as f32;
        let t = &self.doc.stage.timeline;
        let of = |p| t.at(Target::Simulation, p, frame).map(|v| v[0]);
        let (gravity, air) = (of("gravity"), of("air_damping"));
        self.film.forces = Some((self.doc.sim.gravity, self.doc.sim.air_damping));
        let holds = self.doc.pins.iter().map(|p| Target::Pin(p.id));
        let holds = holds.chain(self.doc.tacks.iter().map(|k| Target::Tack(k.id)));
        let loose: Vec<(Target, i32)> = holds
            .flat_map(|h| {
                let off = t.at(h, "on", frame).is_some_and(|v| v[0] < 0.5).then_some((h, -1));
                // Threads change by whole millimetres: each change builds the cloth's links again.
                [off, t.at(h, "thread", frame).map(|v| (h, v[0].round() as i32))]
            })
            .flatten()
            .collect();
        self.doc.sim.gravity = gravity.unwrap_or(self.doc.sim.gravity);
        self.doc.sim.air_damping = air.unwrap_or(self.doc.sim.air_damping);
        if loose != self.film.loose {
            self.rebuild_holding(&loose);
            self.film.loose = loose;
        }
    }

    fn rebuild_holding(&mut self, loose: &[(Target, i32)]) {
        let mut doc = self.doc.clone();
        let off = |t: Target| loose.contains(&(t, -1));
        doc.pins.retain(|p| !off(Target::Pin(p.id)));
        doc.tacks.retain(|k| !off(Target::Tack(k.id)));
        for k in &mut doc.tacks {
            if let Some(l) = loose.iter().find(|l| l.0 == Target::Tack(k.id) && l.1 >= 0) {
                k.thread = l.1 as f32;
            }
        }
        if let Some(old) = self.cloth.take() {
            let fresh = Cloth::build(&doc.as_worn()).ok().and_then(|mut c| c.adopt(&old).then_some(c));
            self.cloth = Some(fresh.unwrap_or(old));
        }
    }

    /// After each step: keeps a frame when its time has come.
    pub(in crate::session) fn record_step(&mut self) {
        if let Some((gravity, air)) = self.film.forces.take() {
            (self.doc.sim.gravity, self.doc.sim.air_damping) = (gravity, air);
        }
        let Some(left) = self.film.running else { return };
        let fps = self.film.recording.as_ref().map_or(30.0, |r| r.fps);
        let left = left - fps / 60.0;
        if left > 1e-4 {
            self.film.running = Some(left);
            return;
        }
        self.film.running = Some(left + 1.0);
        self.keep_frame();
    }

    fn keep_frame(&mut self) {
        let pose = self.standing_pose();
        let Some(cloth) = &self.cloth else { return };
        let length = self.doc.stage.timeline.length;
        let Some(r) = &mut self.film.recording else { return };
        if r.shots.len() as f32 > length || !r.push(&cloth.positions_mm(), &pose) {
            self.stop_recording();
        }
    }

    fn stop_recording(&mut self) {
        self.film.running = None;
        if !self.film.loose.is_empty() {
            self.film.loose.clear();
            self.rebuild_holding(&[]);
        }
    }

    fn record(&mut self, on: bool) -> CommandResult {
        if !on {
            self.stop_recording();
            return Ok(self.film_json());
        }
        self.leave_film();
        self.ensure_cloth()?;
        let drape = self.cloth.as_ref().expect("the cloth was just built").drape();
        // A frame for each step at most.
        let fps = self.doc.stage.timeline.fps.min(60.0);
        self.film.recording = Some(Recording::new(fps, drape.triangles, drape.checksum));
        self.film.running = Some(1.0);
        self.keep_frame();
        Ok(self.film_json())
    }

    /// Whether the recording is of the cloth as it is cut now.
    fn film_fits(&mut self) -> bool {
        let Some(r) = &self.film.recording else { return false };
        let (triangles, checksum) = (r.triangles, r.checksum);
        self.ensure_cloth().is_ok_and(|c| {
            let d = c.drape();
            (d.triangles, d.checksum) == (triangles, checksum)
        })
    }

    /// Puts everything where it is at a frame: the cloth, the mannequin and the camera. The lights are read
    /// by `lighting`.
    fn put_frame(&mut self, frame: f32) -> CommandResult {
        let frame = frame.clamp(0.0, self.doc.stage.timeline.length);
        if self.film.running.is_some() {
            return refused("the garment is being recorded; stop it first");
        }
        if self.film.recording.is_some() {
            if !self.film_fits() {
                return refused("the recording is of the garment as it was cut before; record it again");
            }
            let r = self.film.recording.as_ref().expect("it was just looked at");
            // Frames of the timeline are of its own speed.
            let at = frame * r.fps / self.doc.stage.timeline.fps;
            let (positions, pose) = r.at(at).expect("a recording has frames");
            let (triangles, checksum) = (r.triangles, r.checksum);
            let standing = self.standing_pose();
            let cloth = self.cloth.as_mut().expect("it fits");
            if self.film.frame.is_none() && cloth.time > 0.0 {
                self.film.rest = Some(cc_core::project::Drape { pose: Some(standing), ..cloth.drape() });
            }
            let drape = cc_core::project::Drape {
                triangles,
                checksum,
                positions,
                pose: None,
                sewn: true,
                objects: Vec::new(),
            };
            cloth.hang(&drape);
            self.stand(pose);
        }
        self.film.frame = Some(frame);
        self.film.shown = self.film.shown.wrapping_add(1);
        if let Some(camera) = self.camera_at(frame) {
            self.seeing.look.camera = camera;
        }
        Ok(self.film_json().with("camera", camera_json(&self.seeing.look.camera)))
    }

    /// Back to the garment as it hung.
    fn leave_film(&mut self) {
        if self.film.frame.take().is_none() {
            return;
        }
        if let (Some(rest), Some(cloth)) = (self.film.rest.take(), self.cloth.as_mut()) {
            if cloth.hang(&rest) {
                self.stand(rest.pose.unwrap_or_default());
            }
        }
        self.film.shown = self.film.shown.wrapping_add(1);
    }

    pub(in crate::session) fn film_json(&self) -> Json {
        let r = self.film.recording.as_ref();
        Json::obj()
            .with("frames", r.map_or(0, |r| r.shots.len()).into())
            .with("fps", r.map_or(0.0, |r| r.fps).into())
            .with("bytes", r.map_or(0, Recording::bytes).into())
            .with("recording", self.film.running.is_some().into())
            .with("frame", self.film.frame.map_or(Json::Null, Json::f32))
            .with("shown", self.film.shown.into())
    }

    /// The camera the keys say there is at a frame.
    pub fn camera_at(&self, frame: f32) -> Option<Camera> {
        let t = &self.doc.stage.timeline;
        let of = |p| t.at(Target::Camera, p, frame);
        let (aim, orbit, distance, fov) = (of("aim"), of("orbit"), of("distance"), of("fov"));
        if aim.is_none() && orbit.is_none() && distance.is_none() && fov.is_none() {
            return None;
        }
        let mut c = self.seeing.look.camera;
        c.target = aim.map_or(c.target, |v| v3(v[0], v[1], v[2]));
        (c.yaw, c.pitch) = orbit.map_or((c.yaw, c.pitch), |v| (v[0], v[1].clamp(-90.0, 90.0)));
        c.distance = distance.map_or(c.distance, |v| v[0].clamp(50.0, 50_000.0));
        c.fov = fov.map_or(c.fov, |v| v[0].clamp(5.0, 100.0));
        Some(c)
    }

    /// What the keys change of the lights at the frame that is looked at.
    pub(super) fn light_keys(&self, lights: &mut [Light]) {
        let Some(frame) = self.film.frame else { return };
        let t = &self.doc.stage.timeline;
        for l in lights {
            let Some(row) = t.row(Target::Light(l.id)).filter(|r| r.on) else { continue };
            for layer in row.layers.iter().filter(|l| l.on) {
                let Some(v) = layer.at(frame) else { continue };
                put_light(l, &layer.property, v);
            }
        }
    }

    // ---- keys ----------------------------------------------------------------------------------

    /// The value a property has now, wherever it comes from.
    fn value_now(&self, target: Target, property: &str) -> Option<[f32; 3]> {
        let one = |v: f32| Some([v, 0.0, 0.0]);
        let flag = |v: bool| one(f32::from(u8::from(v)));
        match (target, property) {
            (Target::Camera, p) => {
                let c = &self.seeing.look.camera;
                match p {
                    "aim" => Some([c.target.x, c.target.y, c.target.z]),
                    "orbit" => Some([c.yaw, c.pitch, 0.0]),
                    "distance" => one(c.distance),
                    _ => one(c.fov),
                }
            }
            (Target::Simulation, "gravity") => one(self.doc.sim.gravity),
            (Target::Simulation, _) => one(self.doc.sim.air_damping),
            (Target::Pin(_), _) => flag(true),
            (Target::Tack(_), "on") => flag(true),
            (Target::Tack(id), _) => one(self.doc.tacks.iter().find(|t| t.id == id)?.thread),
            (Target::Light(id), p) => {
                let l = self.doc.stage.lights.iter().find(|l| l.id == id)?;
                match p {
                    "on" => flag(l.on),
                    "color" => Some(l.color),
                    "place" => Some([l.at.x, l.at.y, l.at.z]),
                    "pointing" => Some([l.turn, l.tilt, 0.0]),
                    "lumens" => {
                        let own = l.profile.as_ref().map(|p| crate::trace::lamps::lumens(&p.1));
                        one(l.lumens.or(own).unwrap_or(0.0))
                    }
                    p => l.clone().numbers().into_iter().find(|n| n.0 == p).and_then(|n| one(*n.1)),
                }
            }
        }
    }

    fn property(&self, target: Target, name: &str) -> Result<&'static Property, CommandError> {
        let known = keyable(&self.doc, target);
        if known.is_empty() {
            return refused("there is no such thing in the garment to animate");
        }
        known.iter().copied().find(|p| p.key == name).ok_or_else(|| {
            let names: Vec<&str> = known.iter().map(|p| p.key).collect();
            CommandError::bad(format!("'{name}' cannot be animated there; these can: {}", names.join(", ")))
        })
    }

    fn row_mut(&mut self, target: Target) -> Result<&mut Row, CommandError> {
        let t = &mut self.doc.stage.timeline;
        if let Some(i) = t.rows.iter().position(|r| r.target == target) {
            return Ok(&mut t.rows[i]);
        }
        if t.rows.len() >= MAX_ROWS {
            return refused("the timeline already has as many rows as it can hold");
        }
        t.rows.push(Row { target, on: true, layers: Vec::new(), clips: Vec::new() });
        Ok(t.rows.last_mut().expect("it was just added"))
    }

    pub(super) fn layer_mut(&mut self, target: Target, name: &str) -> Result<&mut Layer, CommandError> {
        self.property(target, name)?;
        let row = self.row_mut(target)?;
        if let Some(i) = row.layers.iter().position(|l| l.property == name) {
            return Ok(&mut row.layers[i]);
        }
        row.layers.push(Layer { property: name.to_string(), on: true, keys: Vec::new() });
        Ok(row.layers.last_mut().expect("it was just added"))
    }

    fn put_key(
        &mut self,
        target: Target,
        name: &str,
        frame: f32,
        value: Option<[f32; 3]>,
        way: Option<Way>,
    ) -> Result<(), CommandError> {
        if self.doc.stage.timeline.keys().count() >= MAX_KEYS {
            return refused("the timeline already has as many keys as it can hold");
        }
        let property = self.property(target, name)?;
        let mut value = match value {
            Some(v) => v,
            None => {
                self.value_now(target, name).ok_or_else(|| CommandError::refused("that has no value now"))?
            }
        };
        let layer = self.layer_mut(target, name)?;
        if name == "orbit" {
            // The short way round from the key before; a longer one is typed.
            if let Some(b) = layer.keys.iter().rev().find(|k| k.frame < frame) {
                value[0] = b.value[0] + (value[0] - b.value[0] + 180.0).rem_euclid(360.0) - 180.0;
            }
        }
        if let Some(v) =
            value[..property.parts.len()].iter().find(|v| !(property.lo..=property.hi).contains(*v))
        {
            return Err(CommandError::bad(format!(
                "{v} is out of range: '{name}' goes from {} to {}",
                property.lo, property.hi
            )));
        }
        let old = layer.index(frame).map(|i| (layer.keys[i].way, layer.keys[i].slopes));
        // Switches jump; the rest goes smoothly. A key written again keeps its handles.
        let usual = if name == "on" { Way::Constant } else { Way::Cubic };
        let slopes = old.and_then(|o| o.1);
        layer.put(Key { frame, value, way: way.or(old.map(|o| o.0)).unwrap_or(usual), slopes });
        let t = &mut self.doc.stage.timeline;
        t.length = t.length.max(frame.ceil());
        Ok(())
    }

    /// Takes the keys a text names out of their layers.
    fn take_keys(&mut self, list: &[Named]) -> Result<Vec<(Target, String, Key)>, CommandError> {
        let mut out = Vec::new();
        for (target, name, frame) in list {
            let row = self.doc.stage.timeline.rows.iter_mut().find(|r| r.target == *target);
            let layer = row.and_then(|r| r.layers.iter_mut().find(|l| l.property == *name));
            let Some((layer, i)) = layer.and_then(|l| l.index(*frame).map(|i| (l, i))) else {
                return refused(&format!("there is no key of {name} on frame {frame}"));
            };
            out.push((*target, name.clone(), layer.keys.remove(i)));
        }
        Ok(out)
    }

    fn retime(&mut self, list: Vec<(Target, String, Key)>, to: impl Fn(f32) -> f32) -> CommandResult {
        for (target, name, key) in list {
            let frame = to(key.frame);
            if !(0.0..=MAX_FRAMES).contains(&frame) {
                return refused("a key would leave the timeline");
            }
            self.layer_mut(target, &name)?.put(Key { frame, ..key });
            let t = &mut self.doc.stage.timeline;
            t.length = t.length.max(frame.ceil());
        }
        nothing()
    }

    pub(super) fn edit_timeline(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "timeline.settings" => self.timeline_settings(a),
            "timeline.warp" => (|| {
                let k = 1.0 / a.need_number("speed", 0.05, 20.0)?;
                self.warp(k)?;
                if let Some(r) = &mut self.film.recording {
                    r.fps = (r.fps / k).clamp(1.0, 240.0);
                }
                nothing()
            })(),
            "timeline.add-row" => (|| {
                let t = target(a)?;
                if let Target::Light(id) = t {
                    // A light of the default lighting becomes the garment's own to be animated.
                    if self.doc.stage.lights.is_empty() && self.lighting().iter().any(|l| l.id == id) {
                        self.doc.stage.lights = self.lighting();
                    }
                }
                let known = properties(&self.doc, t);
                let only = a.text("property")?;
                if known.is_empty() {
                    return refused("there is no such thing in the garment to animate");
                }
                for p in known.iter().filter(|p| only.is_none_or(|o| o == p.key)) {
                    self.layer_mut(t, p.key)?;
                }
                match only {
                    Some(o) => self.property(t, o).map(|_| Json::obj()),
                    None => nothing(),
                }
            })(),
            "timeline.add-all" => (|| {
                self.doc.stage.lights = self.lighting();
                let lights: Vec<Target> = self.doc.stage.lights.iter().map(|l| Target::Light(l.id)).collect();
                let pins = self.doc.pins.iter().map(|p| Target::Pin(p.id));
                let tacks = self.doc.tacks.iter().map(|t| Target::Tack(t.id));
                let all: Vec<Target> = [Target::Camera, Target::Simulation]
                    .into_iter()
                    .chain(lights)
                    .chain(pins)
                    .chain(tacks)
                    .collect();
                for t in all {
                    for p in keyable(&self.doc, t) {
                        self.layer_mut(t, p.key)?;
                    }
                }
                nothing()
            })(),
            "timeline.update-row" => (|| {
                let (t, on) = (target(a)?, a.flag("on")?.unwrap_or(true));
                let row = self.doc.stage.timeline.rows.iter_mut().find(|r| r.target == t);
                let Some(row) = row else { return refused("the timeline has no such row") };
                match a.text("property")? {
                    None => row.on = on,
                    Some(p) => match row.layers.iter_mut().find(|l| l.property == p) {
                        Some(l) => l.on = on,
                        None => return refused("that row has no such layer"),
                    },
                }
                nothing()
            })(),
            "timeline.remove-row" => (|| {
                let (t, only) = (target(a)?, a.text("property")?);
                let rows = &mut self.doc.stage.timeline.rows;
                let Some(i) = rows.iter().position(|r| r.target == t) else {
                    return refused("the timeline has no such row");
                };
                match only {
                    None => drop(rows.remove(i)),
                    Some(p) if rows[i].layers.iter().any(|l| l.property == p) => {
                        rows[i].layers.retain(|l| l.property != p);
                    }
                    Some(_) => return refused("that row has no such layer"),
                }
                nothing()
            })(),
            "timeline.key" => (|| {
                let frame = a.need_number("frame", 0.0, MAX_FRAMES)?;
                let way = a.choice("way")?.and_then(Way::from_key);
                if a.flag("all")? == Some(true) {
                    let rows = self.doc.stage.timeline.rows.iter();
                    let all: Vec<(Target, String)> =
                        rows.flat_map(|r| r.layers.iter().map(|l| (r.target, l.property.clone()))).collect();
                    if all.is_empty() {
                        return refused("the timeline has no layers to key");
                    }
                    for (t, p) in all {
                        self.put_key(t, &p, frame, None, way)?;
                    }
                    return nothing();
                }
                let t = target(a)?;
                let mut value = [0.0; 3];
                let mut given = false;
                for (v, name) in value.iter_mut().zip(["a", "b", "c"]) {
                    if let Some(x) = a.number(name, -1e8, 1e8)? {
                        (*v, given) = (x, true);
                    }
                }
                let only = a.text("property")?;
                if properties(&self.doc, t).is_empty() {
                    return refused("there is no such thing in the garment to animate");
                }
                let Some(p) = only else {
                    if given {
                        return Err(CommandError::bad("a value needs its 'property'"));
                    }
                    for p in keyable(&self.doc, t) {
                        self.put_key(t, p.key, frame, None, way)?;
                    }
                    return nothing();
                };
                self.put_key(t, p, frame, given.then_some(value), way).map(|()| Json::obj())
            })(),
            "timeline.delete-keys" => named(a).and_then(|l| self.take_keys(&l)).map(|_| Json::obj()),
            "timeline.move-keys" => (|| {
                let (list, copy) = (named(a)?, a.flag("copy")?.unwrap_or(false));
                let first = list.iter().map(|k| k.2).fold(f32::INFINITY, f32::min);
                let by = match a.number("to", 0.0, MAX_FRAMES)? {
                    Some(to) => to - first,
                    None => a.number("by", -MAX_FRAMES, MAX_FRAMES)?.unwrap_or(0.0),
                };
                let mut taken = self.take_keys(&list)?;
                // On the graph a key moves in value too: one part of it.
                if let Some(dv) = a.number("value", -1e7, 1e7)? {
                    let part = a.number("part", 0.0, 2.0)?.unwrap_or(0.0) as usize;
                    for (t, p, k) in &mut taken {
                        let property = self.property(*t, p)?;
                        let v = k.value[part.min(property.parts.len() - 1)] + dv;
                        if !(property.lo..=property.hi).contains(&v) {
                            return Err(CommandError::bad(format!(
                                "{v} is out of range: '{p}' goes from {} to {}",
                                property.lo, property.hi
                            )));
                        }
                        k.value[part.min(property.parts.len() - 1)] = v;
                    }
                }
                if copy {
                    for (t, p, k) in &taken {
                        self.layer_mut(*t, p)?.put(*k);
                    }
                }
                self.retime(taken, |f| f + by)
            })(),
            "timeline.scale-keys" => (|| {
                let list = named(a)?;
                let (pivot, k) =
                    (a.need_number("pivot", 0.0, MAX_FRAMES)?, a.need_number("factor", 0.001, 1000.0)?);
                let (lo, hi) =
                    list.iter().fold((f32::INFINITY, 0.0f32), |(l, h), x| (l.min(x.2), h.max(x.2)));
                if hi - lo <= SAME {
                    return refused("scaling needs keys on two frames at least");
                }
                let mut frames: Vec<f32> = list.iter().map(|x| x.2).collect();
                frames.sort_by(f32::total_cmp);
                if frames.windows(2).any(|w| w[1] - w[0] > SAME && (w[1] - w[0]) * k < 0.1) {
                    return refused("the keys would fall on each other");
                }
                let taken = self.take_keys(&list)?;
                self.retime(taken, |f| pivot + (f - pivot) * k)
            })(),
            "timeline.tangent" => (|| {
                let part = a.number("part", 0.0, 2.0)?.unwrap_or(0.0) as usize;
                let (into, out) =
                    (a.number("in", -STEEPEST, STEEPEST)?, a.number("out", -STEEPEST, STEEPEST)?);
                let (broken, reset) = (a.flag("broken")?, a.flag("reset")?.unwrap_or(false));
                let list = named(a)?;
                // The handles as they are now, worked out ones included, before any key is taken out.
                let mut now = Vec::new();
                for (t, p, f) in &list {
                    let row = self.doc.stage.timeline.row(*t);
                    let layer = row.and_then(|r| r.layers.iter().find(|l| l.property == *p));
                    let found =
                        layer.and_then(|l| l.index(*f).map(|j| (l.slope(j, true), l.slope(j, false))));
                    now.push(found.ok_or_else(|| {
                        CommandError::refused(format!("there is no key of {p} on frame {f}"))
                    })?);
                }
                for ((t, p, mut k), (was_in, was_out)) in self.take_keys(&list)?.into_iter().zip(now) {
                    k.slopes = if reset {
                        None
                    } else {
                        let mut h = k.slopes.unwrap_or(Slopes { into: was_in, out: was_out, broken: false });
                        if let Some(b) = broken {
                            if h.broken && !b {
                                // Joined again: both take the middle way.
                                h.into = std::array::from_fn(|i| (h.into[i] + h.out[i]) * 0.5);
                                h.out = h.into;
                            }
                            h.broken = b;
                        }
                        let i = part.min(2);
                        if let Some(v) = into {
                            h.into[i] = v;
                            if !h.broken {
                                h.out[i] = v;
                            }
                        }
                        if let Some(v) = out {
                            h.out[i] = v;
                            if !h.broken {
                                h.into[i] = v;
                            }
                        }
                        Some(h)
                    };
                    self.layer_mut(t, &p)?.put(k);
                }
                nothing()
            })(),
            "timeline.key-way" => (|| {
                let way = a
                    .choice("way")?
                    .and_then(Way::from_key)
                    .ok_or_else(|| CommandError::bad("unknown way"))?;
                for (t, p, mut k) in self.take_keys(&named(a)?)? {
                    k.way = way;
                    self.layer_mut(t, &p)?.put(k);
                }
                nothing()
            })(),
            "timeline.bake" | "timeline.whole-frames" => (|| {
                let (t, only) = (target(a)?, a.text("property")?);
                let room = MAX_KEYS - self.doc.stage.timeline.keys().count().min(MAX_KEYS);
                let Some(row) = self.doc.stage.timeline.rows.iter_mut().find(|r| r.target == t) else {
                    return refused("the timeline has no such row");
                };
                let mut made = 0;
                for l in row.layers.iter_mut().filter(|l| only.is_none_or(|o| o == l.property)) {
                    let new = if id == "timeline.bake" { baked(l) } else { whole(l) };
                    made += new.len();
                    l.keys = new;
                }
                if made > room + MAX_KEYS / 2 {
                    return refused("that would make more keys than the timeline can hold");
                }
                Ok(Json::obj().with("keys", made.into()))
            })(),
            "timeline.mark" => (|| {
                let t = &self.doc.stage.timeline;
                if t.markers.len() >= MAX_MARKERS {
                    return refused("the timeline already has as many marks as it can hold");
                }
                let (id, n) = (self.doc.stage.new_id(), t.markers.len() + 1);
                let name = a.text("name")?.filter(|n| !n.trim().is_empty()).map(clean_name);
                let name = name.unwrap_or_else(|| format!("{} {n}", self.language.pick("Mark", "Marca")));
                let frame = a.need_number("frame", 0.0, MAX_FRAMES)?.round();
                self.doc.stage.timeline.markers.push(Marker { id, name, frame });
                Ok(Json::obj().with("mark", id.into()))
            })(),
            "timeline.change-mark" => (|| {
                let id = a.need_id("mark")?;
                let name = a.text("name")?.map(clean_name);
                let frame = a.number("frame", 0.0, MAX_FRAMES)?.map(f32::round);
                let m = self.doc.stage.timeline.markers.iter_mut().find(|m| m.id == id);
                let m = m.ok_or_else(|| CommandError::not_found("mark", id))?;
                m.name = name.unwrap_or_else(|| m.name.clone());
                m.frame = frame.unwrap_or(m.frame);
                nothing()
            })(),
            "timeline.copy-marks" => (|| {
                let ids = a.ids("marks", MAX_MARKERS)?;
                let to = a.need_number("frame", 0.0, MAX_FRAMES)?.round();
                let markers = &self.doc.stage.timeline.markers;
                let found: Vec<Marker> = markers.iter().filter(|m| ids.contains(&m.id)).cloned().collect();
                if found.is_empty() || found.len() != ids.len() || markers.len() + ids.len() > MAX_MARKERS {
                    return refused("those marks are not all there, or there is no room for more");
                }
                let first = found.iter().map(|m| m.frame).fold(f32::INFINITY, f32::min);
                for m in found {
                    let frame = (m.frame - first + to).min(MAX_FRAMES);
                    let id = self.doc.stage.new_id();
                    self.doc.stage.timeline.markers.push(Marker { id, frame, ..m });
                }
                nothing()
            })(),
            "timeline.delete-marks" => (|| {
                let ids = a.ids("marks", MAX_MARKERS)?;
                let before = self.doc.stage.timeline.markers.len();
                self.doc.stage.timeline.markers.retain(|m| !ids.contains(&m.id));
                if self.doc.stage.timeline.markers.len() + ids.len() != before {
                    return refused("one of those marks does not exist");
                }
                nothing()
            })(),
            "timeline.import-camera" => (|| {
                let text = a.text("file")?.ok_or_else(|| CommandError::bad("'file' is needed"))?;
                let file = cc_core::base64::decode(text)
                    .map_err(|_| CommandError::bad("'file' must be a file's bytes in base64"))?;
                let read = self.read_camera_gltf(&file)?;
                // Loaded as a clip, it is named after its file.
                if let Some(name) = a.text("clip")?.filter(|n| !n.trim().is_empty()) {
                    self.wrap_in_clip(Target::Camera, name)?;
                }
                Ok(read)
            })(),
            "timeline.load-camera" => (|| {
                let json = Json::parse(a.text("text")?.unwrap_or(""))
                    .map_err(|e| CommandError::refused(format!("the file is not JSON: {e}")))?;
                let known = json.get("format").and_then(Json::as_str) == Some(CAMERA_FILE);
                let keys =
                    json.get("keys").and_then(Json::as_array).filter(|k| known && k.len() <= MAX_KEYS / 4);
                let keys =
                    keys.ok_or_else(|| CommandError::refused("that is not a camera movement of Looma's"))?;
                self.doc.stage.timeline.rows.retain(|r| r.target != Target::Camera);
                for k in keys {
                    let frame =
                        k.get("frame").and_then(Json::as_f32).filter(|f| (0.0..=MAX_FRAMES).contains(f));
                    let frame =
                        frame.ok_or_else(|| CommandError::refused("a key of the file has no frame"))?;
                    let c = read_camera(k, Camera::default()).map_err(CommandError::refused)?;
                    let way = k.get("way").and_then(Json::as_str).and_then(Way::from_key);
                    let t = c.target;
                    for (p, v) in [
                        ("aim", [t.x, t.y, t.z]),
                        ("orbit", [c.yaw, c.pitch, 0.0]),
                        ("distance", [c.distance, 0.0, 0.0]),
                        ("fov", [c.fov, 0.0, 0.0]),
                    ] {
                        self.layer_mut(Target::Camera, p)?.put(Key {
                            frame,
                            value: v,
                            way: way.unwrap_or(Way::Cubic),
                            slopes: None,
                        });
                    }
                    let t = &mut self.doc.stage.timeline;
                    t.length = t.length.max(frame.ceil());
                }
                if let Some(name) = a.text("clip")?.filter(|n| !n.trim().is_empty()) {
                    self.wrap_in_clip(Target::Camera, name)?;
                }
                Ok(Json::obj().with("keys", keys.len().into()))
            })(),
            _ => return None,
        })
    }

    /// Every key and mark at `k` times its frame.
    fn warp(&mut self, k: f32) -> Result<(), CommandError> {
        let t = &mut self.doc.stage.timeline;
        let last = t.keys().map(|k| k.frame).chain([t.length]).fold(0.0f32, f32::max);
        if last * k > MAX_FRAMES {
            return refused("the timeline would be longer than it can be");
        }
        for l in t.rows.iter_mut().flat_map(|r| &mut r.layers) {
            l.keys.iter_mut().for_each(|key| key.frame *= k);
        }
        t.markers.iter_mut().for_each(|m| m.frame = (m.frame * k).round());
        t.length = (t.length * k).round().max(1.0);
        (t.start, t.end) = ((t.start * k).round().min(t.length), (t.end * k).round().min(t.length));
        Ok(())
    }

    fn timeline_settings(&mut self, a: &Args<'_>) -> CommandResult {
        let fps = a.number("fps", 1.0, 240.0)?;
        let length = a.number("length", 1.0, MAX_FRAMES)?.map(f32::round);
        if let Some(fps) = fps {
            let k = fps / self.doc.stage.timeline.fps;
            self.warp(k)?;
            self.doc.stage.timeline.fps = fps;
        }
        let t = &mut self.doc.stage.timeline;
        t.length = length.unwrap_or(t.length);
        let start = a.number("start", 0.0, MAX_FRAMES)?.map_or(t.start, f32::round);
        let end = a.number("end", 0.0, MAX_FRAMES)?.map_or(t.end, f32::round);
        if a.flag("fit")? == Some(true) {
            let of: Vec<Target> =
                if a.has("of") { vec![target(a)?] } else { t.rows.iter().map(|r| r.target).collect() };
            let keys = t
                .rows
                .iter()
                .filter(|r| of.contains(&r.target))
                .flat_map(|r| &r.layers)
                .flat_map(|l| &l.keys);
            let (lo, hi) = keys.fold((f32::INFINITY, -1.0f32), |(l, h), k| (l.min(k.frame), h.max(k.frame)));
            if hi < 0.0 {
                return refused("there are no keys to fit to");
            }
            (t.start, t.end) = (lo.floor(), hi.ceil().min(t.length));
            return nothing();
        }
        if length.is_some() && !a.has("end") && !a.has("start") {
            (t.start, t.end) = (start.min(t.length), end.min(t.length));
            return nothing();
        }
        if start > end || end > t.length {
            return refused("what is played must start before it ends, inside the timeline");
        }
        (t.start, t.end) = (start, end);
        nothing()
    }

    pub(in crate::session) fn session_timeline(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        if let Some(done) = self.session_clips(id, a) {
            return Some(done);
        }
        Some(match id {
            "timeline.record" => a.flag("on").and_then(|on| self.record(on.unwrap_or(true))),
            "timeline.seek" => a.need_number("frame", 0.0, MAX_FRAMES).and_then(|f| self.put_frame(f)),
            "timeline.leave" => {
                self.leave_film();
                Ok(self.film_json())
            }
            "timeline.trim" => (|| {
                let (from, to) =
                    (a.need_number("from", 0.0, MAX_FRAMES)?, a.need_number("to", 0.0, MAX_FRAMES)?);
                self.leave_film();
                let fps = self.doc.stage.timeline.fps;
                let Some(r) = self.film.recording.as_mut().filter(|_| self.film.running.is_none()) else {
                    return refused("there is no recording to trim");
                };
                let [i, j] = [from, to].map(|f| (f * r.fps / fps).round() as usize);
                if i >= j || i >= r.shots.len() {
                    return refused("there would be nothing left of the recording");
                }
                r.shots.truncate(j + 1);
                r.shots.drain(..i);
                Ok(self.film_json())
            })(),
            "timeline.erase" => {
                self.leave_film();
                self.stop_recording();
                self.film.recording = None;
                Ok(self.film_json())
            }
            _ => return None,
        })
    }

    pub(super) fn query_timeline(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "timeline.list" => Ok(self.timeline_list()),
            "timeline.film" => Ok(self.film_json()),
            "timeline.curve" => (|| {
                let (t, p) = (
                    target(a)?,
                    a.text("property")?.ok_or_else(|| CommandError::bad("'property' is needed"))?,
                );
                let property = self.property(t, p)?;
                let row = self.doc.stage.timeline.row(t);
                let layer = row.and_then(|r| r.layers.iter().find(|l| l.property == p));
                let layer = layer.ok_or_else(|| CommandError::refused("that layer has no keys"))?;
                let (from, to) =
                    (a.need_number("from", 0.0, MAX_FRAMES)?, a.need_number("to", 0.0, MAX_FRAMES)?);
                let count = a.number("count", 2.0, 4000.0)?.unwrap_or(200.0) as usize;
                let parts = property.parts.len();
                let nums = |v: &[f32]| Json::Arr(v[..parts].iter().map(|&x| Json::f32(x)).collect());
                let values = (0..count).map(|i| {
                    let f = from + (to - from) * i as f32 / (count - 1) as f32;
                    nums(&layer.at(f).unwrap_or([0.0; 3]))
                });
                let keys = layer.keys.iter().enumerate().map(|(j, k)| {
                    Json::obj()
                        .with("frame", Json::f32(k.frame))
                        .with("way", Json::str(k.way.key()))
                        .with("value", nums(&k.value))
                        .with("in", nums(&layer.slope(j, true)))
                        .with("out", nums(&layer.slope(j, false)))
                        .with("own", k.slopes.is_some().into())
                        .with("broken", k.slopes.is_some_and(|s| s.broken).into())
                });
                Ok(Json::obj()
                    .with("values", Json::Arr(values.collect()))
                    .with("keys", Json::Arr(keys.collect())))
            })(),
            "timeline.save-camera" => {
                let t = &self.doc.stage.timeline;
                let row = t.row(Target::Camera);
                let mut frames: Vec<(f32, Way)> = row
                    .iter()
                    .flat_map(|r| &r.layers)
                    .flat_map(|l| &l.keys)
                    .map(|k| (k.frame, k.way))
                    .collect();
                frames.sort_by(|a, b| a.0.total_cmp(&b.0));
                frames.dedup_by(|a, b| (a.0 - b.0).abs() <= SAME);
                if frames.is_empty() {
                    return Some(refused("the camera has no keys to save"));
                }
                let keys = frames.into_iter().filter_map(|(f, way)| {
                    let c = camera_json(&self.camera_at(f)?);
                    Some(c.with("frame", f.into()).with("way", Json::str(way.key())))
                });
                let text = Json::obj().with("format", Json::str(CAMERA_FILE)).with("schema", 1u32.into());
                let text = text.with("keys", Json::Arr(keys.collect())).to_pretty();
                Ok(Json::obj().with("text", Json::str(text)).with("extension", Json::str("lcamera")))
            }
            "timeline.path" => {
                let t = &self.doc.stage.timeline;
                let row = t.row(Target::Camera);
                let frames = row.iter().flat_map(|r| &r.layers).flat_map(|l| &l.keys);
                let (lo, hi) =
                    frames.fold((f32::INFINITY, -1.0f32), |(l, h), k| (l.min(k.frame), h.max(k.frame)));
                let eye = |f: f32| self.camera_at(f).map(|c| c.frame().0);
                let count = ((hi - lo).max(0.0) as usize).min(600);
                let path: Vec<Vec3> = (0..=count)
                    .filter_map(|i| eye(lo + (hi - lo) * i as f32 / count.max(1) as f32))
                    .filter(|_| hi >= 0.0)
                    .collect();
                let list =
                    path.iter().flat_map(|p| [Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)]).collect();
                Ok(Json::obj().with("path", Json::Arr(list)))
            }
            "timeline.video" => self.timeline_video(a),
            "timeline.export-camera" => self.camera_gltf(),
            _ => return None,
        })
    }

    /// What can be animated, with what each has now: for whoever shows or keys it.
    fn timeline_list(&self) -> Json {
        let lights = self.lighting();
        let mut doc = Document { patterns: Vec::new(), ..self.doc.clone() };
        doc.stage.lights.clone_from(&lights);
        let all = [Target::Camera, Target::Simulation]
            .into_iter()
            .chain(lights.iter().map(|l| Target::Light(l.id)))
            .chain(doc.pins.iter().map(|p| Target::Pin(p.id)))
            .chain(doc.tacks.iter().map(|t| Target::Tack(t.id)));
        let rows = all.map(|t| {
            let (of, id) = t.parts();
            let name = lights.iter().find(|l| t == Target::Light(l.id)).map_or("", |l| &l.name);
            let list = keyable(&doc, t).into_iter().map(|p| {
                let frame = self.film.frame;
                let now = frame.and_then(|f| self.doc.stage.timeline.at(t, p.key, f));
                let now = now.or_else(|| self.value_now(t, p.key)).unwrap_or_default();
                let words = |l: &[&str]| Json::Arr(l.iter().map(|w| Json::str(*w)).collect());
                Json::obj()
                    .with("property", Json::str(p.key))
                    .with("parts", words(p.parts))
                    .with("unit", Json::str(["length", "angle", "number", "bool", "color"][p.unit as usize]))
                    .with("lo", p.lo.into())
                    .with("hi", p.hi.into())
                    .with("value", Json::Arr(now[..p.parts.len()].iter().map(|&v| Json::f32(v)).collect()))
            });
            let o = Json::obj().with("of", Json::str(of)).with("name", Json::str(name));
            o.with("id", id.map_or(Json::Null, Id::into)).with("properties", Json::Arr(list.collect()))
        });
        Json::obj().with("targets", Json::Arr(rows.collect()))
    }

    /// A film of the timeline, or of a turn round the garment, as the fitting room draws it or rendered.
    fn timeline_video(&mut self, a: &Args<'_>) -> CommandResult {
        let t = self.doc.stage.timeline.clone();
        let turn = a.flag("turn")?.unwrap_or(false);
        if !turn && self.film.recording.is_none() && t.keys().next().is_none() {
            return refused("there is nothing on the timeline to film: record the garment or add keys");
        }
        let (w, h) = (
            a.integer("width", 16, 2048)?.unwrap_or(480) as u32,
            a.integer("height", 16, 2048)?.unwrap_or(640) as u32,
        );
        let samples = a.integer("samples", 1, 1024)?.map(|n| n as u32);
        let fps = a.number("fps", 0.1, 120.0)?.unwrap_or(if turn { 24.0 } else { t.fps });
        let frames = match a.integer("count", 2, 3600)? {
            Some(n) if turn => n as u32,
            _ if turn => 72,
            _ => ((t.end - t.start) * fps / t.fps).floor() as u32 + 1,
        };
        let cost = u64::from(frames) * u64::from(w * h) * u64::from(samples.unwrap_or(4));
        if cost > 30_000_000_000 {
            return refused("that is too much for one go; make it smaller, shorter or with fewer samples");
        }
        let way = if a.choice("direction")? == Some("clockwise") { 1.0 } else { -1.0 };
        let mut video =
            Video::new(a.choice("format")?.unwrap_or("avi"), w, h, fps).map_err(CommandError::refused)?;
        let start = self.seeing.look.camera;
        let was = self.film.frame;
        let mut go = || -> Result<(), CommandError> {
            for k in 0..frames {
                let mut camera = start;
                if turn {
                    camera.yaw = start.yaw + way * 360.0 * k as f32 / frames as f32;
                } else {
                    self.put_frame((t.start + k as f32 * t.fps / fps).min(t.end))?;
                    camera = self.seeing.look.camera;
                }
                let frame = crate::trace::Frame::whole(w, h);
                let pixels = match samples {
                    Some(n) => self.render_now(camera, frame, None, n),
                    None => self.room_picture(&camera, w, h),
                };
                video.push(&pixels).map_err(CommandError::refused)?;
            }
            Ok(())
        };
        let done = go();
        if !turn {
            match was {
                Some(f) => drop(self.put_frame(f)),
                None => self.leave_film(),
            }
        }
        self.seeing.look.camera = start;
        done?;
        let count = video.frames();
        let (bytes, extension) = video.finish().map_err(CommandError::refused)?;
        binary_file(&bytes, extension).map(|o| o.with("frames", count.into()))
    }
}

fn put_light(l: &mut Light, property: &str, v: [f32; 3]) {
    match property {
        "on" => l.on = v[0] >= 0.5,
        "color" => l.color = v.map(|c| c.clamp(0.0, 1.0)),
        "place" => l.at = v3(v[0], v[1], v[2]),
        "pointing" => (l.turn, l.tilt) = (v[0], v[1].clamp(-90.0, 90.0)),
        "lumens" => l.lumens = Some(v[0].max(0.0)),
        p => {
            if let Some((_, n, lo, hi)) = l.numbers().into_iter().find(|n| n.0 == p) {
                *n = v[0].clamp(lo, hi);
            }
        }
    }
}

/// A key on every whole frame between a layer's first and last; those that were there keep their way.
fn baked(l: &Layer) -> Vec<Key> {
    let (Some(a), Some(b)) = (l.keys.first(), l.keys.last()) else { return Vec::new() };
    if l.keys.len() < 2 {
        return l.keys.clone();
    }
    (a.frame.ceil() as i64..=b.frame.floor() as i64)
        .map(|f| f as f32)
        .filter_map(|frame| match l.index(frame) {
            Some(i) => Some(Key { frame, ..l.keys[i] }),
            None => l.at(frame).map(|value| Key { frame, value, way: Way::Linear, slopes: None }),
        })
        .collect()
}

/// Every key that is between two frames on the nearer one, unless another is there or is nearer to it.
fn whole(l: &Layer) -> Vec<Key> {
    let off = |k: &Key| (k.frame - k.frame.round()).abs();
    let mut out: Vec<Key> = Vec::new();
    for k in &l.keys {
        let moved = Key { frame: k.frame.round(), ..*k };
        match out.last_mut().filter(|o| o.frame == moved.frame) {
            Some(last) => {
                let before = l.keys.iter().filter(|x| x.frame.round() == moved.frame && x.frame < k.frame);
                if before.map(off).fold(f32::INFINITY, f32::min) > off(k) + 1e-4 {
                    *last = moved;
                }
            }
            None => out.push(moved),
        }
    }
    out
}
