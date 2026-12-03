//! Imported objects as the cloth meets them: rigid bodies it rests on, and that hang from it.
//!
//! Each body is a small grid of distances in its own axes, made when it is first needed, and moves as
//! a whole. Cloth is kept out of it at the mesh's points and, where the mesh is coarser than the
//! object, at points inside its triangles. Threads tie points of it to points of the cloth. Bodies do
//! not meet each other. A garment without objects pays nothing for any of this.

use crate::body::BodyGrid;
use crate::mesh::PatternMesh;
use crate::surface::{Landmarks, Surface};
use cc_core::doc::{Document, Id, Prop};
use cc_core::math::{v3, Frame, Vec2, Vec3};
use cc_core::meshio::TriMesh;
use cc_core::ware::Motion;
use std::sync::Arc;

/// Objects go no faster than this, in metres per second.
const FASTEST: f32 = 6.0;
/// How far, in metres, one step may push a point and an object apart.
const PUSH: f32 = 0.002;
/// A thread pulls in what is far from it no faster than a seam closes.
const DRAW: f32 = 2.5;
/// What is left of an object's speed after a second in the air: it swings, but comes to rest.
const AIR: f32 = 0.05;
/// Cloth slides on an object as on smooth metal.
const FRICTION: f32 = 0.3;

/// The inside of a body, as distances in its own axes.
#[derive(Clone, Debug)]
struct Shape {
    /// Cells of the grid's own unit to the metre.
    scale: f32,
    grid: BodyGrid,
}

/// A member as its grid was made: its model, size factor, stretch, mirroring and place in the body.
type MadeOf = (Arc<TriMesh>, f32, [f32; 3], bool, Frame);

/// Some objects that move as one.
#[derive(Clone, Debug)]
pub(crate) struct Body {
    /// Each object and where it is in the body's own axes, in millimetres.
    pub members: Vec<(Id, Frame)>,
    /// What its grid was made from, to be kept while it is the same.
    made_of: Vec<MadeOf>,
    solid: bool,
    gap: f32,
    moves: bool,
    /// The skin in the body's own axes, metres, and the radius that holds it all.
    points: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    radius: f32,
    shape: Option<Arc<Shape>>,
    /// Of its skin, those that are kept off the mannequin and the floor.
    corners: Vec<Vec3>,
    ties: Vec<Tie>,
    inv_mass: f32,
    inv_turn: Vec3,
    /// Where it was put.
    home: Frame,
    at: Frame,
    was: Frame,
    speed: Vec3,
    spin: Vec3,
    /// Cloth that could reach it in this frame: points of the mesh with their weights.
    near: Vec<([u32; 3], [f32; 3])>,
}

/// A thread from a triangle of the cloth to a place of the body, in metres.
#[derive(Clone, Debug)]
struct Tie {
    on: [u32; 3],
    weights: [f32; 3],
    at: Vec3,
    thread: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Objects {
    pub bodies: Vec<Body>,
    /// Points that touch an object and the way out of it, in this step.
    touching: Vec<(u32, Vec3, Vec3)>,
}

/// The way a body's own directions run in the room, and back.
fn into(f: &Frame, d: Vec3) -> Vec3 {
    v3(d.dot(f.x), d.dot(f.y), d.dot(f.z))
}

/// Turns axes by a small rotation, keeping them square.
fn turned(f: &Frame, by: Vec3) -> Frame {
    let x = (f.x + by.cross(f.x)).normalized();
    let y = f.y + by.cross(f.y);
    let y = (y - x * y.dot(x)).normalized();
    Frame { origin: f.origin, x, y, z: x.cross(y) }
}

/// Where a prop was put, in millimetres.
pub fn own_frame(p: &Prop) -> Frame {
    Frame::from_euler_deg(p.origin, p.yaw, p.pitch, p.roll)
}

impl Body {
    fn new(members: &[&Prop]) -> Option<Body> {
        let mut room: Vec<Vec3> = Vec::new();
        let mut triangles: Vec<[u32; 3]> = Vec::new();
        for p in members {
            let (first, f) = (room.len() as u32, own_frame(p));
            room.extend(p.mesh.positions.iter().map(|&q| f.apply(p.sized(q))));
            triangles.extend(p.faces().iter().map(|t| t.map(|i| i + first)));
        }
        let (lo, hi) = room.iter().fold((*room.first()?, *room.first()?), |(lo, hi), p| {
            (v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z)), v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z)))
        });
        let first = members.first()?;
        let axes = own_frame(first);
        let home = Frame { origin: (lo + hi) * 0.5, ..axes };
        let points: Vec<Vec3> = room.iter().map(|&p| into(&home, p - home.origin) * 0.001).collect();
        let most = |f: fn(&Vec3) -> f32| points.iter().map(|p| f(p).abs()).fold(0.0, f32::max);
        let half = v3(most(|p| p.x), most(|p| p.y), most(|p| p.z));
        let radius = points.iter().map(|p| p.length()).fold(0.0, f32::max);
        let moves = members.iter().all(|p| p.ware.motion == Motion::Free);
        // No lighter than a paper clip, which is already little beside the cloth. One that hangs by
        // threads is as light as that: the cloth its threads hold carries its weight (see `loads`), for
        // no thread of a solver holds what weighs a thousand times the points it is tied to.
        let hangs = members.iter().any(|p| !p.ware.ties.is_empty());
        let kg = members.iter().map(|p| p.ware.weight).sum::<f32>() * 0.001;
        let kg = kg.clamp(0.0005, if hangs { 0.002 } else { f32::INFINITY });
        let turn = |a: f32, b: f32| 3.0 / (kg * (a * a + b * b).max(4.0e-6));
        let every = points.len().div_ceil(160).max(1);
        let frame = |p: &Prop| {
            let f = own_frame(p);
            let d = |v| into(&home, v);
            Frame { origin: into(&home, f.origin - home.origin), x: d(f.x), y: d(f.y), z: d(f.z) }
        };
        let made = |p: &&Prop| (p.mesh.clone(), p.scale, p.ware.stretch, p.ware.mirrored, frame(p));
        let metres = Frame { origin: home.origin * 0.001, ..home };
        Some(Body {
            members: members.iter().map(|p| (p.id, frame(p))).collect(),
            made_of: members.iter().map(made).collect(),
            solid: members.iter().any(|p| p.ware.solid),
            gap: members.iter().map(|p| p.ware.gap).fold(0.0, f32::max) * 0.001,
            moves,
            corners: points.iter().step_by(every).copied().collect(),
            points,
            triangles,
            radius,
            shape: None,
            ties: Vec::new(),
            inv_mass: if moves { 1.0 / kg } else { 0.0 },
            inv_turn: if moves {
                v3(turn(half.y, half.z), turn(half.x, half.z), turn(half.x, half.y))
            } else {
                Vec3::ZERO
            },
            home: metres,
            at: metres,
            was: metres,
            speed: Vec3::ZERO,
            spin: Vec3::ZERO,
            near: Vec::new(),
        })
    }

    /// Where one of its objects is now, in millimetres.
    fn member(&self, own: &Frame) -> Frame {
        let f = Frame { origin: self.at.origin * 1000.0, ..self.at };
        Frame { origin: f.apply(own.origin), x: f.rotate(own.x), y: f.rotate(own.y), z: f.rotate(own.z) }
    }

    /// Puts it where one of its objects is said to be.
    fn place(&mut self, own: &Frame, now: Frame) {
        // The body's axes as the object sees them.
        let seen = |v: Vec3| into(own, v);
        let axis = |v: Vec3| now.rotate(seen(v));
        let (x, y, z) = (axis(Vec3::X), axis(Vec3::Y), axis(Vec3::Z));
        let turn = Frame { origin: Vec3::ZERO, x, y, z };
        let origin = (now.origin - turn.rotate(own.origin)) * 0.001;
        self.at = Frame { origin, x, y, z };
        self.was = self.at;
    }

    fn shape(&mut self) -> Arc<Shape> {
        if let Some(s) = &self.shape {
            return s.clone();
        }
        // A fortieth of its size, but no finer than a mesh of cloth could ever feel.
        let cell = (self.radius * 2.0 / 40.0).clamp(0.0006, 0.02);
        let scale = 4.0 / cell;
        let surface = Surface::new(self.points.iter().map(|&p| p * scale).collect(), self.triangles.clone());
        let shape = Arc::new(Shape { scale, grid: BodyGrid::from_surface(&surface, NOWHERE, 4.0) });
        self.shape = Some(shape.clone());
        shape
    }

    /// How easily it gives at a place (from its middle, in the room) along a direction.
    fn ease(&self, r: Vec3, n: Vec3) -> f32 {
        let t = into(&self.at, r.cross(n));
        self.inv_mass
            + t.x * t.x * self.inv_turn.x
            + t.y * t.y * self.inv_turn.y
            + t.z * t.z * self.inv_turn.z
    }

    /// An impulse at a place of it, which moves and turns it at once.
    fn push(&mut self, r: Vec3, impulse: Vec3) {
        self.at.origin += impulse * self.inv_mass;
        let t = into(&self.at, r.cross(impulse));
        let t = v3(t.x * self.inv_turn.x, t.y * self.inv_turn.y, t.z * self.inv_turn.z);
        let by = self.at.rotate(t);
        let turn = by.length();
        self.at = turned(&self.at, if turn > 0.2 { by * (0.2 / turn) } else { by });
    }

    /// How a place of it, in its own axes, moved in this step.
    fn moved(&self, local: Vec3) -> Vec3 {
        (self.at.origin + self.at.rotate(local)) - (self.was.origin + self.was.rotate(local))
    }
}

/// A body needs landmarks; an object has none that mean anything.
const NOWHERE: Landmarks = Landmarks::NONE;

/// The triangle of a piece's mesh a point is in, or is nearest to, and its share of each corner.
pub(crate) fn weights_at(mesh: &PatternMesh, at: Vec2) -> Option<([u32; 3], [f32; 3])> {
    let shares = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| mesh.points[i as usize]);
        let area = (b - a).cross(c - a).max(1e-6);
        [(b - at).cross(c - at) / area, (c - at).cross(a - at) / area, (a - at).cross(b - at) / area]
    };
    let least = |t: &[u32; 3]| shares(t).into_iter().fold(f32::INFINITY, f32::min);
    let t = mesh.triangles.iter().max_by(|s, t| least(s).total_cmp(&least(t)))?;
    let w = shares(t).map(|w| w.clamp(0.0, 1.0));
    let sum = w.iter().sum::<f32>().max(1e-6);
    Some((*t, w.map(|w| w / sum)))
}

/// What objects weigh on a piece they lie fastened on or hang from: for each point of its mesh,
/// kilograms more.
pub fn loads(doc: &Document, pattern: Id, mesh: &PatternMesh) -> Vec<(u32, f32)> {
    let mut out = Vec::new();
    let mut put = |at: Vec2, reach: f32, grams: f32| {
        let reach = reach.max(1.2 * mesh.spacing);
        let near: Vec<u32> =
            (0..mesh.points.len() as u32).filter(|&i| mesh.points[i as usize].distance(at) < reach).collect();
        let share = grams * 0.001 / near.len().max(1) as f32;
        out.extend(near.into_iter().map(|i| (i, share)));
    };
    for p in doc.props.iter().filter(|p| p.ware.weight > 0.0 && p.ware.motion != Motion::Off) {
        // Spread over as much cloth as the object covers, and over no less than a hand's two fingers,
        // or the solver would have a few threads carry what many do.
        match p.attach {
            Some(a) if a.pattern == pattern => {
                let size = p.mesh.positions.iter().map(|&q| p.sized(q)).map(|q| q.x.hypot(q.y));
                put(a.at, size.fold(30.0, f32::max), p.ware.weight);
            }
            None if p.ware.motion == Motion::Free => {
                let share = p.ware.weight / p.ware.ties.len().max(1) as f32;
                p.ware.ties.iter().filter(|t| t.pattern == pattern).for_each(|t| put(t.on, 30.0, share));
            }
            _ => {}
        }
    }
    out
}

impl Objects {
    /// The objects of a garment that its cloth meets or that move by themselves.
    pub fn new(doc: &Document, meshes: &[PatternMesh], firsts: &[u32]) -> Objects {
        let mut bodies = Vec::new();
        let simulated = |p: &&Prop| p.attach.is_none() && p.ware.motion != Motion::Off;
        for p in doc.props.iter().filter(simulated) {
            let kin: Vec<&Prop> = match p.ware.group {
                None => vec![p],
                Some(g) => doc.props.iter().filter(|q| q.ware.group == Some(g)).filter(simulated).collect(),
            };
            // A group is made once, by its first.
            if kin[0].id != p.id || p.mesh.positions.is_empty() {
                continue;
            }
            let Some(mut body) = Body::new(&kin) else { continue };
            for (p, (_, own)) in kin.iter().zip(&body.members) {
                for t in &p.ware.ties {
                    let Some(i) = doc.patterns.iter().position(|q| q.id == t.pattern) else { continue };
                    let Some((on, weights)) = weights_at(&meshes[i], t.on) else { continue };
                    let at = own.apply(p.sized(t.at)) * 0.001;
                    let on = on.map(|k| k + firsts[i]);
                    body.ties.push(Tie { on, weights, at, thread: t.thread * 0.001 });
                }
            }
            bodies.push(body);
        }
        Objects { bodies, touching: Vec::new() }
    }

    /// Goes on from where the same bodies were; those that were put elsewhere start from there.
    pub fn adopt(&mut self, old: &Objects) {
        for b in &mut self.bodies {
            let Some(o) = old.bodies.iter().find(|o| o.made_of == b.made_of) else { continue };
            b.shape = o.shape.clone();
            if o.home == b.home && o.members == b.members {
                (b.at, b.was, b.speed, b.spin) = (o.at, o.was, o.speed, o.spin);
            }
        }
    }

    /// Where an object is now, in millimetres, if it is one of these.
    pub fn frame(&self, prop: Id) -> Option<Frame> {
        self.bodies.iter().find_map(|b| b.members.iter().find(|m| m.0 == prop).map(|m| b.member(&m.1)))
    }

    /// Those that are not where they were put.
    pub fn moved(&self) -> Vec<(Id, Vec3, [f32; 3])> {
        let away = self.bodies.iter().filter(|b| b.moves && b.at != b.home);
        away.flat_map(|b| b.members.iter().map(|m| (m.0, b.member(&m.1))))
            .map(|(id, f)| {
                let (yaw, pitch, roll) = f.euler_deg();
                (id, f.origin, [yaw, pitch, roll])
            })
            .collect()
    }

    pub fn put(&mut self, places: &[(Id, Vec3, [f32; 3])]) {
        for b in self.bodies.iter_mut().filter(|b| b.moves) {
            let Some((id, own)) = b.members.first().copied() else { continue };
            if let Some((_, p, t)) = places.iter().find(|o| o.0 == id) {
                b.place(&own, Frame::from_euler_deg(*p, t[0], t[1], t[2]));
            }
        }
    }

    pub fn is_sound(&self) -> bool {
        self.bodies.iter().all(|b| b.at.origin.is_finite() && b.at.x.is_finite() && b.at.y.is_finite())
    }

    /// Finds the cloth each could meet in the frame that comes.
    pub fn gather(&mut self, pos: &[Vec3], triangles: &[[u32; 3]]) {
        for b in self.bodies.iter_mut() {
            b.near.clear();
            if !b.solid {
                continue;
            }
            b.shape();
            let reach = b.radius + b.gap + 0.03;
            // No finer than the object's own thickness needs.
            let pitch = (b.radius * 0.35).clamp(0.003, 0.02);
            let c = b.at.origin;
            for (i, p) in pos.iter().enumerate() {
                if p.distance(c) < reach {
                    let i = i as u32;
                    b.near.push(([i; 3], [1.0, 0.0, 0.0]));
                }
            }
            for t in triangles {
                let [p, q, r] = t.map(|i| pos[i as usize]);
                let side = p.distance(q).max(q.distance(r)).max(r.distance(p));
                if side <= pitch || ((p + q + r) / 3.0).distance(c) > reach + side {
                    continue;
                }
                let n = ((side / pitch).ceil() as u32).min(8);
                for i in 0..=n {
                    for j in 0..=n - i {
                        let k = n - i - j;
                        // Its corners are there already.
                        if i != n && j != n && k != n {
                            b.near.push((*t, [i, j, k].map(|v| v as f32 / n as f32)));
                        }
                    }
                }
            }
        }
    }

    /// The objects go on by themselves for a step.
    pub fn advance(&mut self, gravity: Vec3, dt: f32) {
        let keep = AIR.powf(dt);
        for b in self.bodies.iter_mut() {
            b.was = b.at;
            if !b.moves {
                continue;
            }
            b.speed = (b.speed + gravity * dt) * keep;
            b.spin *= keep;
            b.at.origin += b.speed * dt;
            b.at = turned(&b.at, b.spin * dt);
        }
    }

    /// Their threads, pulled taut.
    pub fn tie(&mut self, pos: &mut [Vec3], inv_mass: &[f32], dt: f32) {
        for b in self.bodies.iter_mut() {
            for k in 0..b.ties.len() {
                let t = b.ties[k].clone();
                let r = b.at.rotate(t.at);
                let on = blend(pos, &t.on, &t.weights);
                let d = (b.at.origin + r) - on;
                let length = d.length();
                if length <= t.thread || length < 1e-7 {
                    continue;
                }
                let n = d / length;
                let cloth = given(inv_mass, &t.on, &t.weights);
                let w = cloth + b.ease(r, n);
                if w <= 0.0 {
                    continue;
                }
                let pull = (length - t.thread).min(DRAW * dt) / w;
                shift(pos, inv_mass, &t.on, &t.weights, n * pull);
                b.push(r, n * -pull);
            }
        }
    }

    /// Keeps cloth and objects apart, with dry friction.
    pub fn touch(&mut self, pos: &mut [Vec3], prev: &[Vec3], inv_mass: &[f32]) {
        self.touching.clear();
        for b in self.bodies.iter_mut().filter(|b| b.solid) {
            let Some(shape) = b.shape.clone() else { continue };
            for k in 0..b.near.len() {
                let (on, w) = b.near[k];
                let p = blend(pos, &on, &w);
                let local = into(&b.at, p - b.at.origin);
                if local.length() > b.radius + b.gap {
                    continue;
                }
                let d = shape.grid.distance(local * shape.scale) / shape.scale;
                if d >= b.gap {
                    continue;
                }
                let n = b.at.rotate(shape.grid.normal(local * shape.scale));
                let r = p - b.at.origin;
                let sum = given(inv_mass, &on, &w) + b.ease(r, n);
                if sum <= 0.0 {
                    continue;
                }
                let push = (b.gap - d).min(PUSH);
                shift(pos, inv_mass, &on, &w, n * (push / sum));
                b.push(r, n * (-push / sum));
                // What slides is held back by as much as it is pressed.
                let slide = (blend(pos, &on, &w) - blend(prev, &on, &w)) - b.moved(local);
                let slide = slide - n * slide.dot(n);
                let length = slide.length();
                if length > 1e-9 {
                    let t = slide / length;
                    let sum = given(inv_mass, &on, &w) + b.ease(r, t);
                    let hold = length.min(FRICTION * push) / sum.max(1e-9);
                    shift(pos, inv_mass, &on, &w, t * -hold);
                    b.push(r, t * hold);
                }
                if w[0] == 1.0 {
                    self.touching.push((on[0], n, b.moved(local)));
                }
            }
        }
    }

    /// Keeps the objects out of the mannequin and above the floor.
    pub fn stand(&mut self, body: Option<&BodyGrid>) {
        for b in self.bodies.iter_mut().filter(|b| b.moves) {
            // All the places that touch push at once, so that one set down flat stays flat.
            for _ in 0..4 {
                let mut pushes: Vec<(Vec3, Vec3)> = Vec::new();
                for &local in &b.corners {
                    let r = b.at.rotate(local);
                    let p = b.at.origin + r;
                    let mut against = (p.y < 0.0).then_some((Vec3::Y, -p.y));
                    if let Some(body) = body {
                        let d = body.distance(p * 1000.0) * 0.001;
                        if d < 0.001 {
                            against = Some((body.normal(p * 1000.0), 0.001 - d));
                        }
                    }
                    let Some((n, depth)) = against else { continue };
                    let push = depth.min(PUSH);
                    let mut impulse = n * (push / b.ease(r, n));
                    let slide = b.moved(local);
                    let slide = slide - n * slide.dot(n);
                    let length = slide.length();
                    if length > 1e-9 {
                        let t = slide / length;
                        impulse -= t * (length.min(2.0 * FRICTION * push) / b.ease(r, t).max(1e-9));
                    }
                    pushes.push((r, impulse));
                }
                let share = 1.0 / pushes.len().max(1) as f32;
                for (r, impulse) in pushes {
                    b.push(r, impulse * share);
                }
            }
        }
    }

    /// What the step did to their speed, and to that of the cloth on them.
    pub fn settle(&mut self, vel: &mut [Vec3], dt: f32) {
        for b in self.bodies.iter_mut().filter(|b| b.moves) {
            let speed = (b.at.origin - b.was.origin) / dt;
            b.speed = if speed.length() > FASTEST { speed.normalized() * FASTEST } else { speed };
            let turn = b.was.x.cross(b.at.x) + b.was.y.cross(b.at.y) + b.was.z.cross(b.at.z);
            let spin = turn * (0.5 / dt);
            b.spin = if spin.length() > 60.0 { spin.normalized() * 60.0 } else { spin };
            // At a crawl it stops, as things do.
            if b.speed.length() + b.spin.length() * b.radius < 0.004 {
                b.speed *= 0.5;
                b.spin *= 0.5;
            }
        }
        for &(i, n, moved) in &self.touching {
            let (v, with) = (&mut vel[i as usize], moved / dt);
            let into = (*v - with).dot(n);
            if into < 0.0 {
                *v -= n * into;
            }
            if (*v - with).length_sq() < 0.0016 {
                *v = with + (*v - with) * 0.5;
            }
        }
    }
}

fn blend(x: &[Vec3], on: &[u32; 3], w: &[f32; 3]) -> Vec3 {
    if w[0] == 1.0 {
        return x[on[0] as usize];
    }
    x[on[0] as usize] * w[0] + x[on[1] as usize] * w[1] + x[on[2] as usize] * w[2]
}

/// How easily a place of the cloth gives.
fn given(inv_mass: &[f32], on: &[u32; 3], w: &[f32; 3]) -> f32 {
    (0..3).map(|k| inv_mass[on[k] as usize] * w[k] * w[k]).sum()
}

fn shift(pos: &mut [Vec3], inv_mass: &[f32], on: &[u32; 3], w: &[f32; 3], impulse: Vec3) {
    for k in 0..3 {
        if w[k] > 0.0 {
            let i = on[k] as usize;
            pos[i] += impulse * (inv_mass[i] * w[k]);
        }
    }
}

#[cfg(test)]
mod tests;
