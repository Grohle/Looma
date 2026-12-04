//! The mannequin: its body in a pose, the cloth it carries along when it moves, its joints, its finer
//! measurements, its skin, and the files poses, sizes and movements are kept in.
//!
//! The document says how the mannequin is asked to stand. How it stands now can be on its way there:
//! while a garment hangs on it the body moves a little at each step, and the cloth goes with it.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::poses;
use cc_core::doc::{limits, Avatar, Body, Document};
use cc_core::figure::{
    detail_index, details_json, joint_index, read_details, Beat, Figure, Hair, HairStyle, Motion, Pose,
    ShoeStyle, Shoes, Sizing, Skin, BEAT, DETAILS, DETAIL_COUNT, FRICTION, HEEL, JOINTS, JOINT_COUNT,
    MAX_BEATS, PLACE,
};
use cc_core::json::Json;
use cc_core::math::{v3, Vec3};
use cc_core::meshio::TriMesh;
use cc_core::project;
use cc_sim::accessories::{dress, Worn as Dress};
use cc_sim::body::{BodyGrid, Landmarks, Standing};
use cc_sim::pose::{reach, Reach};
use cc_sim::surface::Surface;
use std::sync::Arc;

pub const RANGES: &[&str] = &["part", "body"];
pub const PLACES: &[&str] = &["center", "ground"];
pub const HAIRS: &[&str] = &["none", "short", "bob", "bun"];
pub const SHOES: &[&str] = &["none", "low", "boots"];

/// Millimetres the skin moves at most in a frame on its way to a pose.
const PACE: f32 = 14.0;
/// Frames a change of pose takes, at least and at most.
const FRAMES: (f32, f32) = (16.0, 150.0);
/// While the body moves its grid is coarser than at rest, and made again at every second frame.
const COARSE: (f32, f32) = (14.0, 2.0);

/// The body as it is now: what is drawn and what the cloth rests on.
pub(super) struct BodyCache {
    pub standing: Standing,
    pub avatar: Avatar,
    pub pose: Pose,
    pub cell: f32,
    pub mesh: Surface,
    pub landmarks: Landmarks,
    /// How finely `grid` is of this very mesh. Drawing a body needs none: while a joint is turned by
    /// hand it is made only once the cloth asks.
    made: Made,
    pub grid: BodyGrid,
    /// Changes whenever the mesh does.
    pub stamp: u32,
    /// The hair and shoes over it, and what they were made from.
    pub worn: Vec<Dress>,
    /// The skin with the hair and shoes on it, which the cloth rests on when they are worn.
    collider: Option<Surface>,
    /// The surface as it is drawn, when it is divided to look smoother, and how many times.
    pub drawn: Option<Surface>,
    divide: u8,
    dressed: (Option<Hair>, Option<Shoes>),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Made {
    No,
    Coarsely,
    Finely,
}

/// A change from one pose to another.
struct Going {
    from: Pose,
    to: Pose,
    frame: u32,
    frames: u32,
    /// At an even pace, as one beat of a movement follows another.
    even: bool,
}

/// The body the cloth was last moved on: when it is no longer the one there is, the cloth goes with it.
struct Worn {
    stamp: u32,
    imported: bool,
    mesh: Surface,
}

impl Worn {
    fn of(body: &BodyCache) -> Worn {
        Worn { stamp: body.stamp, imported: body.avatar.custom.is_some(), mesh: body.mesh.clone() }
    }
}

/// What the body is doing, which is not part of the garment.
#[derive(Default)]
pub(super) struct Moving {
    now: Pose,
    going: Option<Going>,
    /// The beat of the movement being played.
    beat: Option<usize>,
    /// The garment's seams were shut when the mannequin began to move. They are sewn: one that a crease
    /// of the body holds a few millimetres open does not mean it is still being put together.
    pub sewn: bool,
    worn: Option<Worn>,
}

impl Moving {
    /// Where the mannequin is when it is not yet where the garment says.
    pub fn away(&self, doc: &Document) -> Option<Pose> {
        (self.now != doc.avatar.figure.pose).then(|| self.now.clone())
    }

    pub fn stands(&mut self, pose: Pose) {
        *self = Moving { now: pose, ..Moving::default() };
    }
}

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

fn no_joints() -> CommandError {
    refused("this mannequin was imported from a file and has no skeleton, so it cannot be posed; give it one (avatar.rig) or go back to the built-in one (avatar.builtin) to pose it")
}

fn joint_of(a: &Args<'_>) -> Result<usize, CommandError> {
    a.choice("joint")?.and_then(joint_index).ok_or_else(|| CommandError::bad("unknown joint"))
}

/// Joints written as a list: `left-ankle, right-ankle`.
fn joints_of(a: &Args<'_>, name: &str) -> Result<Vec<usize>, CommandError> {
    a.text(name)?
        .unwrap_or("")
        .split([',', ' '])
        .filter(|k| !k.is_empty())
        .map(|k| joint_index(k).ok_or_else(|| CommandError::bad(format!("'{k}' is not a joint"))))
        .collect()
}

fn triple(p: Vec3) -> Json {
    Json::Arr(vec![p.x.into(), p.y.into(), p.z.into()])
}

/// A file of ours that is not a project: what it is, its version and its content.
fn file_of(format: &str, extension: &str, content: Json) -> CommandResult {
    let text =
        Json::obj().with("format", Json::str(format)).with("schema", 1u32.into()).with(format, content);
    Ok(Json::obj().with("text", Json::str(text.to_pretty())).with("extension", Json::str(extension)))
}

fn read_file(text: &str, format: &str) -> Result<Json, CommandError> {
    let json = Json::parse(text).map_err(|e| refused(&format!("the file is not readable: {e}")))?;
    if json.get("format").and_then(Json::as_str) != Some(format) {
        return Err(refused(&format!("this is not a {format} file")));
    }
    if json.get("schema").and_then(Json::as_u32) != Some(1) {
        return Err(refused("the file was written by a newer version of Looma"));
    }
    json.get(format).cloned().ok_or_else(|| refused("the file is empty"))
}

const POSE_FILE: &str = "looma-pose";
const SIZE_FILE: &str = "looma-size";
const MOTION_FILE: &str = "looma-motion";

impl Session {
    // ---- the body ----------------------------------------------------------------------------

    /// How the mannequin stands now, to be recorded; the same when it is not yet where the garment says.
    pub(super) fn standing_pose(&mut self) -> Pose {
        self.ensure_shape().pose.clone()
    }

    pub(super) fn away_pose(&self) -> Option<Pose> {
        self.moving.away(&self.doc)
    }

    /// Puts the mannequin in a pose at once, without the garment going along.
    pub(super) fn stand(&mut self, pose: Pose) {
        let sewn = self.moving.sewn;
        self.moving.stands(pose);
        self.moving.sewn = sewn;
    }

    /// Whether the mannequin has joints: the built-in one, or one from a file that was given a skeleton.
    pub(super) fn has_skeleton(&self) -> bool {
        self.doc.avatar.custom.is_none() || self.doc.avatar.figure.rig.is_some()
    }

    pub(super) fn hangs(&self) -> bool {
        self.cloth.as_ref().is_some_and(|c| c.time > 0.0)
    }

    /// Whether the seams let the garment be called at rest.
    pub(super) fn seams_rest(&self) -> bool {
        self.moving.sewn || self.cloth.as_ref().is_some_and(|c| c.seam_gap().1 < 4.0)
    }

    /// Whether the mannequin is on its way to a pose, or playing a movement.
    pub fn body_moves(&self) -> bool {
        self.moving.beat.is_some() || (self.hangs() && self.moving.away(&self.doc).is_some())
    }

    /// The body in the pose it has now, to draw or to read: its grid may not be made.
    pub(super) fn ensure_shape(&mut self) -> &BodyCache {
        self.moving.sewn &= self.hangs();
        if !self.body_moves() {
            // Nothing hangs on it: it is where it is asked to be, at once.
            self.moving.now = self.doc.avatar.figure.pose.clone();
            self.moving.going = None;
        }
        self.set_body();
        self.body.as_ref().expect("the body was just built")
    }

    /// The body with the grid the cloth rests on.
    pub(super) fn ensure_body(&mut self) -> &BodyCache {
        self.ensure_shape();
        let wanted = if self.moving.going.is_some() { Made::Coarsely } else { Made::Finely };
        let cell = self.body_cell;
        let body = self.body.as_mut().expect("the body was just built");
        if body.made < wanted {
            let skin = body.collider.as_ref().unwrap_or(&body.mesh);
            body.grid = match wanted {
                Made::Finely => BodyGrid::from_surface(skin, body.landmarks, cell),
                _ => BodyGrid::with_band(skin, body.landmarks, cell.max(COARSE.0), COARSE.1),
            };
            body.made = wanted;
        }
        body
    }

    /// Makes the body in the pose it has now, unless it already is.
    fn set_body(&mut self) {
        let avatar = &self.doc.avatar;
        let dressed = (avatar.figure.hair, avatar.figure.shoes);
        let mut old = self.body.take();
        if let Some(b) = &mut old {
            if b.avatar.same_body(avatar)
                && b.pose == self.moving.now
                && b.cell == self.body_cell
                && b.divide == avatar.figure.divide
            {
                if b.dressed != dressed {
                    let d = dress(
                        &b.standing.surface,
                        &b.standing.landmarks,
                        &b.mesh,
                        dressed.0.as_ref(),
                        dressed.1.as_ref(),
                    );
                    (b.worn, b.collider) = (d.worn, d.collider);
                    b.dressed = dressed;
                    // What the cloth rests on changed: its grid is made again.
                    b.made = Made::No;
                }
                self.body = old;
                return;
            }
        }
        let stamp = old.as_ref().map_or(0, |b| b.stamp).wrapping_add(1);
        let standing = match old {
            Some(b) if b.avatar.same_body(avatar) => b.standing,
            _ => Standing::build(avatar),
        };
        let pose = self.moving.now.clone();
        let (mesh, landmarks) = standing.posed(&pose);
        let d = dress(&standing.surface, &standing.landmarks, &mesh, dressed.0.as_ref(), dressed.1.as_ref());
        let divide = avatar.figure.divide;
        let drawn = (divide > 0).then(|| cc_sim::subdivide::smoother(&mesh, divide));
        self.body = Some(BodyCache {
            worn: d.worn,
            collider: d.collider,
            drawn,
            divide,
            dressed,
            standing,
            avatar: avatar.clone(),
            pose,
            cell: self.body_cell,
            mesh,
            landmarks,
            made: Made::No,
            grid: BodyGrid::empty(landmarks),
            stamp,
        });
    }

    /// The hair and the shoes the mannequin wears, as it stands now, drawn and exported with the objects
    /// of the room under the id 0, which no object has.
    pub(super) fn worn_surfaces(&self) -> Vec<(cc_core::doc::Id, [f32; 3], Surface)> {
        let Some(body) = self.body.as_ref().filter(|_| self.doc.avatar.visible) else { return Vec::new() };
        body.worn.iter().map(|w| (0, w.color, w.surface.clone())).collect()
    }

    /// The body as it is drawn: divided to look smoother when the mannequin asks for it.
    pub fn drawn_body(&mut self) -> &Surface {
        let body = self.ensure_shape();
        body.drawn.as_ref().unwrap_or(&body.mesh)
    }

    pub fn body_mesh(&mut self) -> &Surface {
        &self.ensure_shape().mesh
    }

    /// A number that changes when the body's mesh does.
    pub fn body_stamp(&mut self) -> u32 {
        self.ensure_shape().stamp
    }

    /// Where the parts of the body are as it stands now: for putting things round it.
    pub fn landmarks(&mut self) -> Landmarks {
        self.ensure_shape().landmarks
    }

    /// The same of the body standing by itself: for drafting to its measures.
    pub fn standing_landmarks(&mut self) -> Landmarks {
        self.ensure_shape().standing.landmarks
    }

    /// Frames a change of pose takes, at the pace the cloth follows well.
    fn frames_between(&self, from: &Pose, to: &Pose) -> f32 {
        let Some(b) = &self.body else { return FRAMES.0 };
        let (a, b) = (b.standing.posed(from).0, b.standing.posed(to).0);
        let furthest =
            a.positions.iter().zip(&b.positions).map(|(p, q)| p.distance(*q)).fold(0.0f32, f32::max);
        // At its middle an eased change goes half as fast again as on average.
        (furthest * 1.5 / PACE).clamp(FRAMES.0, FRAMES.1)
    }

    /// Moves the body by one frame, if it is going anywhere, and the cloth with it.
    pub(super) fn move_body(&mut self) {
        self.ensure_body();
        if self.body_moves() {
            self.moving.sewn = self.hangs() && self.seams_rest();
            self.go_on();
        }
        let (Some(cloth), Some(body)) = (self.cloth.as_mut(), self.body.as_ref()) else { return };
        match &mut self.moving.worn {
            Some(worn) if worn.stamp == body.stamp => {}
            Some(worn) => {
                if cloth.time > 0.0 && worn.imported == body.avatar.custom.is_some() {
                    cloth.carry(&worn.mesh, &body.mesh);
                }
                *worn = Worn::of(body);
                self.hold_ties();
            }
            None => self.moving.worn = Some(Worn::of(body)),
        }
    }

    fn go_on(&mut self) {
        let motion = self.doc.avatar.figure.motion.as_ref();
        let beat = self.moving.beat.and_then(|k| motion.and_then(|m| m.beats.get(k)));
        let target = beat.map_or(&self.doc.avatar.figure.pose, |b| &b.pose).clone();
        let asked = beat.map(|b| b.seconds * 60.0);
        if self.moving.going.as_ref().is_none_or(|g| g.to != target) {
            let from = self.moving.now.clone();
            let plain = self.frames_between(&from, &target);
            // Into a movement at the pace the cloth follows; inside it, at its own.
            let first = self.moving.going.is_none();
            let frames = match asked {
                Some(asked) if first => asked.max(plain),
                Some(asked) => asked,
                None => plain,
            };
            let frames = frames.round().max(1.0) as u32;
            self.moving.going = Some(Going { from, to: target, frame: 0, frames, even: asked.is_some() });
        }
        let Some(going) = self.moving.going.as_mut() else { return };
        going.frame += 1;
        let arrived = going.frame >= going.frames;
        if arrived {
            self.moving.now = going.to.clone();
        } else if going.frame.is_multiple_of(2) {
            let t = going.frame as f32 / going.frames as f32;
            let t = if going.even { t } else { t * t * (3.0 - 2.0 * t) };
            self.moving.now = going.from.toward(&going.to, t);
        } else {
            return;
        }
        if arrived {
            let beats = motion.map_or(0, |m| m.beats.len());
            let again = motion.is_some_and(|m| m.loops);
            self.moving.beat = match self.moving.beat {
                Some(k) if k + 1 < beats => Some(k + 1),
                Some(_) if again && beats > 1 => Some(0),
                _ => None,
            };
            if !self.body_moves() {
                self.moving.going = None;
            }
        }
        self.ensure_body();
    }

    /// After an edit of the pose: the pieces placed round the body go with the limb each is round.
    fn pieces_follow(&mut self, before: &Pose) {
        let after = self.doc.avatar.figure.pose.clone();
        if *before == after || self.doc.patterns.is_empty() {
            return;
        }
        self.ensure_shape();
        let Some(body) = &self.body else { return };
        let (Some(from), Some(to)) = (body.standing.stance(before), body.standing.stance(&after)) else {
            return;
        };
        for p in &mut self.doc.patterns {
            p.placement = body.standing.carry_placement(&from, &to, &p.placement);
        }
    }

    /// Takes pieces placed on the body standing by itself to where it stands.
    pub(super) fn pieces_to_pose(&mut self, ids: &[cc_core::doc::Id]) {
        let pose = self.doc.avatar.figure.pose.clone();
        if pose.is_standing() {
            return;
        }
        self.ensure_shape();
        let Some(body) = &self.body else { return };
        let (Some(from), Some(to)) = (body.standing.stance(&Pose::default()), body.standing.stance(&pose))
        else {
            return;
        };
        for p in self.doc.patterns.iter_mut().filter(|p| ids.contains(&p.id)) {
            p.placement = body.standing.carry_placement(&from, &to, &p.placement);
        }
    }

    // ---- edits -------------------------------------------------------------------------------

    pub(super) fn edit_avatar(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let result = match id {
            "avatar.pose"
            | "avatar.joint"
            | "avatar.reach"
            | "avatar.move"
            | "avatar.move-to"
            | "avatar.flip-pose"
            | "avatar.reset-joints"
            | "avatar.load-pose" => {
                if !self.has_skeleton() {
                    return Some(Err(no_joints()));
                }
                let before = self.doc.avatar.figure.pose.clone();
                let result = self.edit_pose(id, a);
                if result.is_ok() {
                    // A pose of its own says nothing of shoes: on heels the feet stay on them.
                    let whole = matches!(
                        id,
                        "avatar.pose" | "avatar.load-pose" | "avatar.reset-joints" | "avatar.flip-pose"
                    );
                    if whole && self.doc.avatar.figure.shoes.is_some_and(|z| z.raised) {
                        self.put_on_heels(true);
                    }
                    self.pieces_follow(&before);
                }
                result
            }
            "avatar.heels" => {
                if !self.has_skeleton() {
                    return Some(Err(no_joints()));
                }
                let before = self.doc.avatar.figure.pose.clone();
                let result = self.change_heels(a);
                if result.is_ok() {
                    self.pieces_follow(&before);
                }
                result
            }
            "avatar.hair" => self.set_hair(a),
            "avatar.shoes" => self.set_shoes(a),
            "avatar.keep-pose" => self.keep_pose(a),
            "avatar.forget-pose" => {
                a.text("name").and_then(|name| self.forget_pose(&project::clean_name(name.unwrap_or(""))))
            }
            "avatar.detail" => self.set_detail(a),
            "avatar.reset-size" => self.reset_size(),
            "avatar.load-size" => self.load_size(a),
            "avatar.surface" => self.set_surface(a),
            "avatar.motion" => self.choose_motion(a),
            "avatar.add-beat" => self.add_beat(a),
            "avatar.remove-beat" => self.remove_beat(a),
            "avatar.load-motion" => self.load_motion(a),
            "avatar.rig" => self.rig_body(a),
            _ => return self.edit_sizing(id, a),
        };
        Some(result)
    }

    fn pose_json(&self) -> CommandResult {
        Ok(Json::obj().with("pose", self.doc.avatar.figure.pose.to_json()))
    }

    fn edit_pose(&mut self, id: &str, a: &Args<'_>) -> CommandResult {
        let mut pose = self.doc.avatar.figure.pose.clone();
        match id {
            "avatar.pose" => {
                let (key, saved) = (a.choice("pose")?, a.text("saved")?);
                let mut new = match (key, saved) {
                    (Some(key), None) => {
                        poses::preset(key).ok_or_else(|| CommandError::bad("unknown pose"))?
                    }
                    (None, Some(name)) => {
                        let name = project::clean_name(name);
                        let found = self.doc.avatar.figure.poses.iter().find(|p| p.name == name);
                        found
                            .ok_or_else(|| {
                                CommandError::new("not-found", format!("no pose is kept as '{name}'"))
                            })?
                            .pose
                            .clone()
                    }
                    _ => return Err(CommandError::bad("give a pose, or the name of a saved one")),
                };
                // A pose says how the mannequin stands, not where.
                if key.is_some() {
                    new.at = pose.at;
                }
                pose = new;
            }
            "avatar.joint" => {
                let joint = joint_of(a)?;
                let by = a.flag("by")?.unwrap_or(false);
                let mut turn = pose.turns[joint];
                for (k, name) in ["bend", "side", "twist"].into_iter().enumerate() {
                    if let Some(v) = a.number(name, -720.0, 720.0)? {
                        if JOINTS[joint].limits[k].0 == JOINTS[joint].limits[k].1 && v != 0.0 {
                            return Err(refused(&format!(
                                "the {} joint does not turn that way",
                                JOINTS[joint].key
                            )));
                        }
                        turn[k] = if by { turn[k] + v } else { v };
                    }
                }
                pose.set(joint, turn);
                if a.flag("symmetric")?.unwrap_or(false) {
                    // The same numbers on the other side are the mirror image.
                    pose.set(JOINTS[joint].mirror, turn);
                }
            }
            "avatar.reach" => pose = self.reached(a, &pose)?,
            "avatar.move" => {
                let by = a.flag("by")?.unwrap_or(false);
                let give = |name: &str, now: f32, lo: f32, hi: f32| -> Result<f32, CommandError> {
                    let v = a.number(name, -2.0 * hi, 2.0 * hi)?;
                    Ok(v.map_or(now, |v| if by { now + v } else { v }).clamp(lo, hi))
                };
                pose.at = v3(
                    give("x", pose.at.x, -PLACE, PLACE)?,
                    give("y", pose.at.y, 0.0, PLACE)?,
                    give("z", pose.at.z, -PLACE, PLACE)?,
                );
                let [bend, side, twist] = pose.turns[0];
                pose.set(0, [bend, side, give("turn", twist, -180.0, 180.0)?]);
            }
            "avatar.move-to" => match a.choice("place")? {
                Some("ground") => pose.at.y = 0.0,
                _ => pose.at = v3(0.0, pose.at.y, 0.0),
            },
            "avatar.flip-pose" => {
                let at = pose.at;
                pose = pose.mirrored();
                pose.at = at;
            }
            "avatar.reset-joints" => match a.choice("joint")?.and_then(joint_index) {
                Some(joint) => {
                    pose.set(joint, [0.0; 3]);
                    if a.flag("symmetric")?.unwrap_or(false) {
                        pose.set(JOINTS[joint].mirror, [0.0; 3]);
                    }
                }
                None => pose = Pose { at: pose.at, ..Pose::default() },
            },
            _ => {
                let json = read_file(a.text("text")?.unwrap_or(""), POSE_FILE)?;
                let read = Pose::read(&json, "pose").map_err(|e| refused(&e.to_string()))?;
                if a.flag("hands")?.unwrap_or(false) {
                    pose.take_hands(&read);
                } else {
                    pose = read;
                }
            }
        }
        // A pose opened from a file can also be kept as a key of the movement.
        let keyframe = id == "avatar.load-pose" && a.flag("keyframe")?.unwrap_or(false);
        if keyframe {
            self.room_for_keyframe()?;
        }
        // Turning a joint or bringing one to a place always takes the garment along.
        let alone = !matches!(id, "avatar.joint" | "avatar.reach") && a.flag("garment")? == Some(false);
        self.doc.avatar.figure.pose = pose;
        if keyframe {
            self.keep_keyframe();
        }
        if alone {
            // The garment stays where it is: the mannequin is there at once.
            let there = self.doc.avatar.figure.pose.clone();
            self.moving.stands(there);
        }
        self.pose_json()
    }

    /// The time of the frame being looked at, in seconds from the start of the movement.
    fn keyframe_seconds(&self) -> f32 {
        let fps = self.doc.stage.timeline.fps.clamp(1.0, 240.0);
        self.film.frame.unwrap_or(0.0).max(0.0) / fps
    }

    /// The key of the movement already at that time, if there is one. A key's seconds are those
    /// taken to reach it from the one before, so its time is the sum of them up to it.
    fn keyframe_slot(&self) -> Option<usize> {
        let now = self.keyframe_seconds();
        let motion = self.doc.avatar.figure.motion.as_ref()?;
        let mut end = 0.0;
        motion.beats.iter().position(|b| {
            end += b.seconds;
            (end - now).abs() <= BEAT.0
        })
    }

    /// Refuses before the pose changes when the movement has no room for another key.
    fn room_for_keyframe(&self) -> Result<(), CommandError> {
        if self.keyframe_slot().is_none() {
            let full = self.doc.avatar.figure.motion.as_ref().is_some_and(|m| m.beats.len() >= MAX_BEATS);
            if full {
                return Err(refused("the movement already has as many keys as it can hold"));
            }
        }
        Ok(())
    }

    /// Keeps the pose now in place as a key of the movement at the frame being looked at: the key
    /// already there is the only one replaced; a new one splits the time between its neighbours.
    fn keep_keyframe(&mut self) {
        let now = self.keyframe_seconds();
        let slot = self.keyframe_slot();
        let pose = self.doc.avatar.figure.pose.clone();
        let name = self.language.name("Movement");
        let motion = self
            .doc
            .avatar
            .figure
            .motion
            .get_or_insert_with(|| Motion { name: name.into(), ..Motion::default() });
        if let Some(k) = slot {
            motion.beats[k].pose = pose;
            return;
        }
        let mut end = 0.0;
        for k in 0..motion.beats.len() {
            let next = end + motion.beats[k].seconds;
            if now < next {
                let first = (now - end).clamp(BEAT.0, BEAT.1);
                motion.beats[k].seconds = (next - end - first).clamp(BEAT.0, BEAT.1);
                motion.beats.insert(k, Beat { pose, seconds: first });
                return;
            }
            end = next;
        }
        motion.beats.push(Beat { pose, seconds: (now - end).clamp(BEAT.0, BEAT.1) });
    }

    /// The pose in which a joint is where it was asked to be.
    fn reached(&mut self, a: &Args<'_>, pose: &Pose) -> Result<Pose, CommandError> {
        let joint = joint_of(a)?;
        let c = limits::COORD;
        let to = v3(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?, a.need_number("z", -c, c)?);
        let whole = a.choice("range")? == Some("body");
        let (stiff, still) = (joints_of(a, "hold")?, joints_of(a, "still")?);
        self.ensure_shape();
        let standing = &self.body.as_ref().expect("the body was just built").standing;
        let (Some(skeleton), Some(stance)) = (standing.skeleton(), standing.stance(pose)) else {
            return Err(no_joints());
        };
        let here = |j: usize| skeleton.handles(pose, &stance, j).0;
        let loose = skeleton.stance(pose);
        let lift = v3(0.0, here(joint).y - skeleton.handles(pose, &loose, joint).0.y, 0.0);
        let mut pose = pose.clone();
        let mut goals: Vec<(usize, Vec3)> = Vec::new();
        // What the hips do the whole body does; with the feet kept still, the knees give.
        let mut down = Vec3::ZERO;
        if joint == 0 {
            let by = to - here(0);
            pose.at = v3(
                (pose.at.x + by.x).clamp(-PLACE, PLACE),
                if whole { pose.at.y } else { (pose.at.y + by.y).clamp(0.0, PLACE) },
                (pose.at.z + by.z).clamp(-PLACE, PLACE),
            );
            if whole {
                down = v3(0.0, by.y, 0.0);
                for foot in [16, 29].into_iter().filter(|f| !still.contains(f)) {
                    goals.push((foot, here(foot) - lift - down));
                }
            }
        } else {
            goals.push((joint, to - lift));
        }
        goals.extend(still.iter().filter(|&&s| s != joint && s != 0).map(|&s| (s, here(s) - lift - down)));
        if goals.is_empty() {
            return Ok(pose);
        }
        Ok(reach(&skeleton, &pose, &goals, Reach { stiff: &stiff, whole }))
    }

    fn keep_pose(&mut self, a: &Args<'_>) -> CommandResult {
        let pose = self.doc.avatar.figure.pose.clone();
        if !self.doc.avatar.figure.keep_pose(a.text("name")?.unwrap_or(""), pose) {
            return Err(refused("the garment already keeps as many poses as it can hold"));
        }
        Ok(Json::obj())
    }

    fn forget_pose(&mut self, name: &str) -> CommandResult {
        let poses = &mut self.doc.avatar.figure.poses;
        let before = poses.len();
        poses.retain(|p| p.name != name);
        if poses.len() == before {
            return Err(CommandError::new("not-found", format!("no pose is kept as '{name}'")));
        }
        Ok(Json::obj())
    }

    /// Gives a body brought from a file the built-in skeleton, standing as it came.
    fn rig_body(&mut self, a: &Args<'_>) -> CommandResult {
        let Some(mesh) = self.doc.avatar.custom.clone() else {
            return Err(refused(
                "the built-in mannequin has its skeleton already; this is for a body brought from a file",
            ));
        };
        if self.doc.avatar.figure.rig.is_some() {
            return Err(refused("this body has been given a skeleton already"));
        }
        let body = match a.choice("body")? {
            Some(key) => Body::from_key(key).ok_or_else(|| CommandError::bad("female or male"))?,
            None => self.doc.avatar.body,
        };
        let skin = Surface::new(mesh.positions.clone(), mesh.triangles.clone());
        // Its own skeleton, when it brought one and its roles are given, unless asked otherwise.
        let figure = &self.doc.avatar.figure;
        let ready = cc_core::figure::REQUIRED.iter().all(|&r| figure.mapping[r].is_some());
        let own = match (a.flag("own")?, &figure.bones) {
            (Some(true), None) => return Err(refused("this body brought no skeleton of its own")),
            (Some(true), Some(_)) if !ready => {
                return Err(refused("not every role of its skeleton is played yet: the hips, shoulders, elbows, wrists, hip joints, knees and ankles"))
            }
            (Some(false), _) | (None, None) => None,
            (_, Some(bones)) => ready.then(|| bones.clone()),
        };
        let rigged = match &own {
            Some(bones) => cc_sim::rigging::rig_own(&skin, body, bones, &figure.mapping),
            None => cc_sim::rigging::rig(&skin, body),
        }
        .map_err(|e| refused(&format!("no skeleton fits this body: {e}")))?;
        let av = &mut self.doc.avatar;
        av.body = body;
        av.custom = Some(Arc::new(TriMesh { positions: rigged.rest, triangles: skin.triangles }));
        av.figure.rig = Some(Arc::new(rigged.rigging));
        av.figure.pose = rigged.pose.clone();
        av.figure.registered = Some(rigged.pose.clone());
        // It stands as it came at once: nothing moved.
        self.moving.stands(rigged.pose);
        self.pose_json()
    }

    // ---- measurements ------------------------------------------------------------------------

    fn no_measures(&self) -> Result<(), CommandError> {
        match self.doc.avatar.custom {
            None => Ok(()),
            Some(_) => Err(refused(
                "this mannequin was imported from a file, so its measurements are what they are; go back to the built-in one (avatar.builtin) to change them",
            )),
        }
    }

    fn set_detail(&mut self, a: &Args<'_>) -> CommandResult {
        self.no_measures()?;
        let k = a
            .choice("measure")?
            .and_then(detail_index)
            .ok_or_else(|| CommandError::bad("unknown measurement"))?;
        let d = &DETAILS[k];
        let value = a.number("value", d.limits.0, d.limits.1)?;
        self.ask_detail(k, value);
        self.ensure_shape();
        Ok(Json::obj().with("measurements", self.measurements_json()))
    }

    fn reset_size(&mut self) -> CommandResult {
        let av = &self.doc.avatar;
        // The cups are a list one sets up, not a size: they stay.
        let sizing = Sizing { cups: av.figure.sizing.cups.clone(), ..Sizing::default() };
        let figure = Figure { details: [None; DETAIL_COUNT], sizing, ..av.figure.without_file() };
        self.doc.avatar = Avatar { visible: av.visible, figure, ..Avatar::preset(av.body) };
        Ok(Json::obj().with("avatar", project::avatar_json(&self.doc.avatar)))
    }

    fn load_size(&mut self, a: &Args<'_>) -> CommandResult {
        let json = read_file(a.text("text")?.unwrap_or(""), SIZE_FILE)?;
        let body = json.get("body").and_then(Json::as_str).and_then(Body::from_key);
        let body = body.ok_or_else(|| refused("size.body is not female or male"))?;
        let number = |key: &str, (lo, hi): (f32, f32)| match json.get(key).and_then(Json::as_f32) {
            Some(v) if v >= lo && v <= hi => Ok(v),
            _ => Err(refused(&format!("size.{key} is not between {lo} and {hi}"))),
        };
        let details = match json.get("details") {
            Some(d) => read_details(d, "size.details").map_err(|e| refused(&e.to_string()))?,
            None => [None; DETAIL_COUNT],
        };
        let av = &self.doc.avatar;
        // A file from before sizing was kept in it leaves the mannequin's as it is.
        let sizing = match json.get("sizing") {
            Some(z) => Sizing::read(z, "size.sizing").map_err(|e| refused(&e.to_string()))?,
            None => av.figure.sizing.clone(),
        };
        self.doc.avatar = Avatar {
            body,
            height: number("height", limits::HEIGHT)?,
            bust: number("bust", limits::GIRTH)?,
            waist: number("waist", limits::GIRTH)?,
            hip: number("hip", limits::GIRTH)?,
            inseam: number("inseam", (400.0, 1200.0))?,
            visible: av.visible,
            custom: None,
            figure: Figure { details, sizing, ..av.figure.without_file() },
        };
        Ok(Json::obj().with("avatar", project::avatar_json(&self.doc.avatar)))
    }

    /// Every measurement and shape: what was asked, what the tape reads, and how far each goes.
    fn measurements_json(&mut self) -> Json {
        let body = self.doc.avatar.body;
        let asked = self.doc.avatar.figure.details;
        let standing = &self.ensure_shape().standing;
        let (l, tapes) = (standing.landmarks, standing.tapes(body));
        let av = &self.doc.avatar;
        let editable = av.custom.is_none();
        let item = |key: &str, title: (&str, &str), length: bool, limits: (f32, f32)| {
            Json::obj()
                .with("key", Json::str(key))
                .with("title", Json::obj().with("en", Json::str(title.0)).with("es", Json::str(title.1)))
                .with("length", length.into())
                .with("least", limits.0.into())
                .with("most", limits.1.into())
        };
        let main = [
            ("height", ("Height", "Estatura"), limits::HEIGHT, av.height, l.height),
            ("bust", ("Bust", "Pecho"), limits::GIRTH, av.bust, l.bust_girth),
            ("waist", ("Waist", "Cintura"), limits::GIRTH, av.waist, l.waist_girth),
            ("hip", ("Hip", "Cadera"), limits::GIRTH, av.hip, l.hip_girth),
            ("inseam", ("Inseam", "Entrepierna"), (400.0, 1200.0), av.inseam, l.crotch_y),
        ];
        let mut list: Vec<Json> = main
            .into_iter()
            .map(|(key, title, limits, asked, read)| {
                item(key, title, true, limits)
                    .with("main", true.into())
                    .with("asked", if editable { asked.into() } else { Json::Null })
                    .with("reads", read.into())
            })
            .collect();
        for (k, d) in DETAILS.iter().enumerate() {
            let mut o = item(d.key, d.title, d.length, d.limits).with("main", false.into());
            o.set("asked", asked[k].filter(|_| editable).map_or(Json::Null, Json::from));
            match &tapes {
                Some(t) if d.length => o.set("reads", t[k].into()),
                _ => o.set("reads", Json::Null),
            }
            list.push(o);
        }
        Json::obj()
            .with("editable", editable.into())
            .with("list", Json::Arr(list))
            .with("sizing", self.sizing_json())
    }

    // ---- skin --------------------------------------------------------------------------------

    fn set_surface(&mut self, a: &Args<'_>) -> CommandResult {
        let skin = self.doc.avatar.figure.skin;
        let color = match a.text("color")? {
            None => skin.color,
            Some("") => None,
            Some(text) => Some(
                project::color_from_hex(text)
                    .ok_or_else(|| CommandError::bad("the colour must look like #a1b2c3"))?,
            ),
        };
        self.doc.avatar.figure.skin = Skin {
            hold: a.number("friction_rest", FRICTION.0, FRICTION.1)?.unwrap_or(skin.hold),
            slide: a.number("friction_sliding", FRICTION.0, FRICTION.1)?.unwrap_or(skin.slide),
            color,
        };
        if let Some(gap) = a.number("offset", limits::COLLISION_GAP.0, limits::COLLISION_GAP.1)? {
            self.doc.sim.collision_gap = gap;
        }
        if let Some(solid) = a.flag("solid")? {
            self.doc.avatar.figure.solid = solid;
        }
        if let Some(divide) = a.integer("divide", 0, cc_core::figure::MAX_DIVIDE as i64)? {
            self.doc.avatar.figure.divide = divide as u8;
        }
        Ok(Json::obj())
    }

    // ---- hair and shoes ------------------------------------------------------------------------

    fn color_of(a: &Args<'_>, now: Option<[f32; 3]>, fallback: &str) -> Result<[f32; 3], CommandError> {
        match a.text("color")? {
            None | Some("") => Ok(now.or_else(|| project::color_from_hex(fallback)).unwrap_or([0.5; 3])),
            Some(text) => project::color_from_hex(text)
                .ok_or_else(|| CommandError::bad("the colour must look like #a1b2c3")),
        }
    }

    fn set_hair(&mut self, a: &Args<'_>) -> CommandResult {
        let now = self.doc.avatar.figure.hair;
        let style = match a.choice("style")? {
            Some("none") => None,
            Some(key) => Some(HairStyle::from_key(key).ok_or_else(|| CommandError::bad("unknown hair"))?),
            None => Some(now.map_or(HairStyle::Short, |h| h.style)),
        };
        let color = Self::color_of(a, now.map(|h| h.color), "#3b291c")?;
        self.doc.avatar.figure.hair = style.map(|style| Hair { style, color });
        self.ensure_shape();
        Ok(Json::obj())
    }

    fn set_shoes(&mut self, a: &Args<'_>) -> CommandResult {
        let now = self.doc.avatar.figure.shoes;
        let style = match a.choice("style")? {
            Some("none") => None,
            Some(key) => Some(ShoeStyle::from_key(key).ok_or_else(|| CommandError::bad("unknown shoes"))?),
            None => Some(now.map_or(ShoeStyle::Low, |z| z.style)),
        };
        let color = Self::color_of(a, now.map(|z| z.color), "#1f1f1f")?;
        let heel = a.number("heel", HEEL.0, HEEL.1)?.unwrap_or(now.map_or(0.0, |z| z.heel));
        let raised = now.is_some_and(|z| z.raised) && style.is_some();
        let before = self.doc.avatar.figure.pose.clone();
        self.doc.avatar.figure.shoes = style.map(|style| Shoes { style, heel, color, raised });
        // Barefoot, or on a heel of another height, the feet stand as they now can.
        if now.is_some_and(|z| z.raised) && self.has_skeleton() {
            self.put_on_heels(raised);
            self.pieces_follow(&before);
        }
        self.ensure_shape();
        Ok(Json::obj())
    }

    fn change_heels(&mut self, a: &Args<'_>) -> CommandResult {
        let Some(shoes) = self.doc.avatar.figure.shoes else {
            return Err(refused("the mannequin wears no shoes: give it some (avatar.shoes) with a heel"));
        };
        let raised = a.flag("raised")?.unwrap_or(!shoes.raised);
        if raised && shoes.heel <= 0.0 {
            return Err(refused("these shoes have no heel to stand on: give them one (avatar.shoes heel)"));
        }
        self.doc.avatar.figure.shoes = Some(Shoes { raised, ..shoes });
        self.put_on_heels(raised);
        self.pose_json()
    }

    /// Stands the feet on the heels of the shoes, or flat: the ankles point the feet down until the
    /// heels are as high as the shoes' are, and the toes stay on the floor. The body is lifted with them.
    fn put_on_heels(&mut self, raised: bool) {
        let heel = self.doc.avatar.figure.shoes.map_or(0.0, |z| z.heel);
        let angle = if raised && heel > 0.0 {
            self.ensure_shape();
            let standing = &self.body.as_ref().expect("the body was just built").standing;
            let (rig, joints) = (standing.rig(), standing.joints.as_ref());
            let reach = joints.map_or(150.0, |j| {
                let (ankle, ball) = (j[rig.place("foot.L")], j[rig.place("toes.L")]);
                // From under the heel, which is behind the ankle, to the ball of the foot.
                (ball.z - ankle.z).abs() * 1.3
            });
            cc_sim::accessories::heel_angle(heel, reach)
        } else {
            0.0
        };
        let pose = &mut self.doc.avatar.figure.pose;
        for (ankle, toes) in [(16, 17), (29, 30)] {
            let [_, side, twist] = pose.turns[ankle];
            pose.set(ankle, [-angle, side, twist]);
            let [_, side, twist] = pose.turns[toes];
            pose.set(toes, [angle, side, twist]);
        }
    }

    // ---- movements ---------------------------------------------------------------------------

    fn choose_motion(&mut self, a: &Args<'_>) -> CommandResult {
        if !self.has_skeleton() {
            return Err(no_joints());
        }
        let motion = match a.choice("motion")? {
            Some(key) => Some(poses::motion(key).ok_or_else(|| CommandError::bad("unknown movement"))?),
            None => None,
        };
        self.doc.avatar.figure.motion = motion;
        self.moving.beat = None;
        Ok(Json::obj())
    }

    fn add_beat(&mut self, a: &Args<'_>) -> CommandResult {
        if !self.has_skeleton() {
            return Err(no_joints());
        }
        let seconds = a.number("seconds", BEAT.0, BEAT.1)?.unwrap_or(1.0);
        let loops = a.flag("loops")?;
        let figure = &mut self.doc.avatar.figure;
        let pose = figure.pose.clone();
        let name = self.language.name("Movement");
        let motion = figure.motion.get_or_insert_with(|| Motion { name: name.into(), ..Motion::default() });
        if motion.beats.len() >= MAX_BEATS {
            return Err(refused("the movement already has as many poses as it can hold"));
        }
        motion.beats.push(Beat { pose, seconds });
        motion.loops = loops.unwrap_or(motion.loops);
        Ok(Json::obj().with("beats", motion.beats.len().into()))
    }

    fn remove_beat(&mut self, a: &Args<'_>) -> CommandResult {
        let figure = &mut self.doc.avatar.figure;
        let Some(motion) = figure.motion.as_mut() else {
            return Err(refused("there is no movement"));
        };
        let k = a.integer("beat", 1, MAX_BEATS as i64)?.unwrap_or(motion.beats.len() as i64) as usize;
        if k > motion.beats.len() {
            return Err(CommandError::bad(format!("the movement has {} poses", motion.beats.len())));
        }
        motion.beats.remove(k - 1);
        if motion.beats.is_empty() {
            figure.motion = None;
        }
        self.moving.beat = None;
        Ok(Json::obj())
    }

    fn load_motion(&mut self, a: &Args<'_>) -> CommandResult {
        if !self.has_skeleton() {
            return Err(no_joints());
        }
        let json = read_file(a.text("text")?.unwrap_or(""), MOTION_FILE)?;
        let motion = Motion::read(&json, "motion").map_err(|e| refused(&e.to_string()))?;
        // The mannequin goes to where the movement starts, and the garment with it.
        let before = self.doc.avatar.figure.pose.clone();
        self.doc.avatar.figure.pose = motion.beats[0].pose.clone();
        self.doc.avatar.figure.motion = Some(motion);
        self.moving.beat = None;
        self.pieces_follow(&before);
        self.pose_json()
    }

    /// Commands that move the mannequin without changing the garment.
    pub(super) fn session_avatar(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        (id == "avatar.play").then(|| {
            let on = a.flag("on")?.unwrap_or(true);
            if on && !self.has_skeleton() {
                return Err(no_joints());
            }
            if on && self.doc.avatar.figure.motion.is_none() {
                return Err(refused("there is no movement to play: choose one with avatar.motion, or make one with avatar.add-beat"));
            }
            self.moving.beat = on.then_some(0);
            self.moving.going = None;
            Ok(self.moving_json())
        })
    }

    /// What the mannequin is doing, for the interface.
    pub(super) fn moving_json(&self) -> Json {
        Json::obj()
            .with("moves", self.body_moves().into())
            .with("plays", self.moving.beat.is_some().into())
            .with("beat", self.moving.beat.map_or(Json::Null, |b| (b + 1).into()))
    }

    // ---- reading -----------------------------------------------------------------------------

    pub(super) fn query_avatar(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let result = match id {
            "avatar.joints" => self.joints_json(),
            "avatar.poses" => Ok(self.poses_json()),
            "avatar.measurements" => Ok(self.measurements_json()),
            "avatar.save-pose" => a.flag("hands").and_then(|hands| {
                let mut pose = Pose::default();
                if hands.unwrap_or(false) {
                    pose.take_hands(&self.doc.avatar.figure.pose);
                } else {
                    pose = self.doc.avatar.figure.pose.clone();
                }
                file_of(POSE_FILE, "lpose", pose.to_json())
            }),
            "avatar.save-size" => {
                let av = &self.doc.avatar;
                let size = Json::obj()
                    .with("body", Json::str(av.body.key()))
                    .with("height", av.height.into())
                    .with("bust", av.bust.into())
                    .with("waist", av.waist.into())
                    .with("hip", av.hip.into())
                    .with("inseam", av.inseam.into())
                    .with("details", details_json(&av.figure.details))
                    .with("sizing", av.figure.sizing.to_json());
                self.no_measures().and_then(|()| file_of(SIZE_FILE, "lsize", size))
            }
            "avatar.save-motion" => match &self.doc.avatar.figure.motion {
                Some(motion) => file_of(MOTION_FILE, "lmotion", motion.to_json()),
                None => Err(refused("there is no movement to save")),
            },
            _ => return self.query_table(id),
        };
        Some(result)
    }

    fn joints_json(&mut self) -> CommandResult {
        self.ensure_shape();
        let body = self.body.as_ref().expect("the body was just built");
        let (Some(skeleton), Some(stance)) = (body.standing.skeleton(), body.standing.stance(&body.pose))
        else {
            return Err(no_joints());
        };
        let asked = &self.doc.avatar.figure.pose;
        let joints = (0..JOINT_COUNT)
            .map(|j| {
                let joint = &JOINTS[j];
                let (at, axes) = skeleton.handles(&body.pose, &stance, j);
                let pairs = |v: (f32, f32)| Json::Arr(vec![v.0.into(), v.1.into()]);
                Json::obj()
                    .with("key", Json::str(joint.key))
                    .with(
                        "title",
                        Json::obj().with("en", Json::str(joint.title.0)).with("es", Json::str(joint.title.1)),
                    )
                    .with("parent", if j == 0 { Json::Null } else { Json::str(JOINTS[joint.parent].key) })
                    .with("mirror", Json::str(JOINTS[joint.mirror].key))
                    .with("at", triple(at))
                    .with("axes", Json::Arr(axes.into_iter().map(triple).collect()))
                    .with("turn", Json::Arr(asked.turns[j].iter().map(|&v| v.into()).collect()))
                    .with("limits", Json::Arr(joint.limits.into_iter().map(pairs).collect()))
            })
            .collect();
        Ok(Json::obj().with("joints", Json::Arr(joints)).with("at", triple(asked.at)))
    }

    fn poses_json(&self) -> Json {
        let named = |key: &str, title: (&str, &str)| {
            Json::obj()
                .with("key", Json::str(key))
                .with("title", Json::obj().with("en", Json::str(title.0)).with("es", Json::str(title.1)))
        };
        let figure = &self.doc.avatar.figure;
        let motions = poses::MOTIONS.iter().zip(poses::MOTION_TITLES);
        let mut o = Json::obj()
            .with("poses", Json::Arr(poses::titles().map(|(key, title)| named(key, title)).collect()))
            .with("saved", Json::Arr(figure.poses.iter().map(|p| Json::str(&p.name)).collect()))
            .with("motions", Json::Arr(motions.map(|(key, title)| named(key, *title)).collect()));
        if let Some(m) = &figure.motion {
            let seconds: f32 = m.beats.iter().map(|b| b.seconds).sum();
            let about = Json::obj()
                .with("name", Json::str(&m.name))
                .with("beats", m.beats.len().into())
                .with("seconds", seconds.into())
                .with("loops", m.loops.into());
            o.set("motion", about);
        }
        o
    }
}

pub mod sizing;
#[cfg(test)]
mod sizing_tests;
pub mod skins;
#[cfg(test)]
mod skins_tests;
pub mod table;
#[cfg(test)]
mod tests;
