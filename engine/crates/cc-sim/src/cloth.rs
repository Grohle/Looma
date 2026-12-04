//! The cloth: particles joined by constraints, stepped forward in time.
//!
//! The solver is position based with compliant constraints and small steps: each frame is cut
//! into substeps, and in each one every constraint is satisfied once, in a fixed order. It is
//! deterministic: the same garment gives the same drape on every machine.
//!
//! Inside this module lengths are metres and masses kilograms; everything that enters or leaves
//! is millimetres, like the rest of the application.

mod strips;

pub(crate) use strips::grain as strip_grain;

use crate::body::BodyGrid;
use crate::contact::Contacts;
use crate::mesh::{mesh_document, MeshError, PatternMesh};
use crate::objects::Objects;
use crate::repackshot;
use crate::surface::Surface;
use cc_core::doc::{Document, EdgeRef, Fabric, Id, Solver, TackEnd, Taper};
use cc_core::geom;
use cc_core::math::{v3, Vec2, Vec3};
use cc_core::project::Drape;

/// Seconds of simulated time in one frame.
pub const FRAME: f32 = 1.0 / 60.0;
/// Seams pull their two sides together no faster than this, in metres per second, so pieces that
/// start far apart close smoothly instead of snapping.
const SEAM_SPEED: f32 = 2.5;
/// A seam whose two sides are within this distance (metres) is held shut outright: the speed
/// limit above is only for bringing distant pieces together.
const SEAM_HOLD: f32 = 0.012;
/// Fraction of the speed at which two linked points approach or separate that is lost at each
/// step: the cloth's own damping. It quietens the cloth without slowing its fall.
const LINK_DAMPING: f32 = 0.2;
/// Cloth touching the body and moving slower than this (metres per second) is brought to rest.
const REST_SPEED: f32 = 0.04;
/// While any seam is further apart than this (millimetres), the cloth is being sewn: gravity
/// waits, so the pieces come together around the body before they are let go.
const SEWN_GAP: f32 = 6.0;
/// Sewing never holds gravity back longer than this many seconds: a seam that cannot close
/// (pieces too small for the body) must not leave the garment floating for ever.
const SEWING_LIMIT: f32 = 4.0;
/// For this many seconds after its seams close a garment is being settled, as hands would: see
/// `repackshot`, the only simulator whose cloth needs it.
const EASING: f32 = 1.0;
/// Nothing moves faster than this, in metres per second: a safety net, never reached by cloth
/// that is simply falling or being sewn.
const MAX_SPEED: f32 = 12.0;
/// Room (millimetres) a layer is kept further from the body than the one below it.
const LAYER_GAP: f32 = 1.5;
/// Room (millimetres) between two cloths that touch, on top of their thickness.
pub(crate) const CLOTH_GAP: f32 = 1.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Link {
    pub a: u32,
    pub b: u32,
    pub rest: f32,
    pub compliance: f32,
    /// Shorter than its rest by more than this share, it has given way (a fold that buckled) and
    /// `buckled` is its compliance; infinite for a link that never does.
    pub buckle: f32,
    pub buckled: f32,
}

impl Link {
    pub(crate) fn new(a: u32, b: u32, rest: f32, compliance: f32) -> Link {
        Link { a, b, rest, compliance, buckle: f32::INFINITY, buckled: compliance }
    }
}

/// Two triangles that meet, `x0 x1 x2` and `x1 x0 x3`, and the angle they are to keep there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fold {
    x: [u32; 4],
    /// Radians from flat; negative folds towards the face.
    turn: f32,
    /// Radians squared per joule.
    compliance: f32,
    /// Across a seam: it waits for the seam to be shut.
    seam: bool,
}

/// How much a fold turns at most in one step: it folds as a hand would, it does not snap.
const FOLD_STEP: f32 = 0.02;

/// How much a fold of `length` metres gives, from its 0 to 100 strength: at 50 a pressed crease that
/// its flap's weight still opens a little, at 100 as good as rigid.
fn fold_compliance(strength: f32, length: f32) -> f32 {
    10f32.powf(4.0 - 5.0 * (strength.clamp(0.0, 100.0) / 100.0)) / length.max(1e-4)
}

/// The part of the cloth that came from one pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub pattern: Id,
    pub fabric: Id,
    pub first_point: u32,
    pub point_count: u32,
    pub first_triangle: u32,
    pub triangle_count: u32,
}

pub struct Cloth {
    /// Positions in metres.
    pos: Vec<Vec3>,
    prev: Vec<Vec3>,
    vel: Vec<Vec3>,
    inv_mass: Vec<f32>,
    /// Where each point sits on its flat pattern, in millimetres: its texture coordinate.
    pub flat: Vec<Vec2>,
    pub triangles: Vec<[u32; 3]>,
    pub pieces: Vec<Piece>,
    stretch: Vec<Link>,
    bend: Vec<Link>,
    /// Everything that acts on the cloth from outside it, whichever simulator moves it.
    held: Held,
    elastic: Vec<Link>,
    /// Tapes along edges: strong links that keep their stretch and resist folding. Looma's
    /// simulator only.
    tapes: Vec<Link>,
    /// Links across solidified pieces, from each point to others far from it, at the lengths they
    /// had when the piece was solidified: what keeps its shape from folding the other way. Looma's
    /// simulator only.
    kept: Vec<Link>,
    /// What each point's fabric loses to its own friction besides what all cloth does, as a share of how
    /// fast its neighbours move against it. Empty when none does.
    damping: Vec<f32>,
    contacts: Contacts,
    /// Imported objects the cloth rests on and that hang from it.
    pub(crate) objects: Objects,
    /// Points that carry more than their own cloth: a button, a buckle.
    laden: Vec<(u32, f32)>,
    /// The cloth as Repackshot's simulator has it, while that is the one in use.
    repackshot: Option<repackshot::Sheet>,
    /// Binding and piping sewn on as cloth, after the pieces.
    strips: Vec<strips::Strip>,
    /// Scratch space of the solver: one multiplier per link, reset at every step.
    lambda: Vec<f32>,
    /// Where every point was when the current frame began.
    frame_start: Vec<Vec3>,
    /// Seconds simulated since the cloth was built.
    pub time: f32,
    /// How fast the cloth moved over the last frame, in millimetres per second: the speed that
    /// 99 in 100 of its points were slower than.
    pub speed: f32,
}

/// How easily a link gives, from a 0 to 100 resistance: stretchy jersey near 0, canvas near 100.
/// The scale is logarithmic, like the feel of cloth in the hand.
/// How much less a strengthened piece gives than its fabric: next to nothing.
const STRENGTHENED: f32 = 1e-5;

fn stretch_compliance(resistance: f32) -> f32 {
    10f32.powf(-1.5 - 4.5 * (resistance.clamp(0.0, 100.0) / 100.0))
}

fn bend_compliance(resistance: f32) -> f32 {
    10f32.powf(2.0 - 4.0 * (resistance.clamp(0.0, 100.0) / 100.0))
}

/// How far a fold turns before it gives way at the lowest ratio that gives way at all: a right angle.
const BUCKLE_AT: f32 = std::f32::consts::FRAC_PI_2;

/// When a fold along a side whose threads lie `wx` across and `wy` along (squares of the direction) gives
/// way, and how soft it is then: the fabric's buckling ratio and the share of its bending left.
fn buckling(fabric: &Fabric, wx: f32, wy: f32, on_bias: f32, compliance: f32) -> (f32, f32) {
    let ratio = fabric
        .buckle_ratio_bias
        .map_or(fabric.buckle_ratio, |b| fabric.buckle_ratio + (b - fabric.buckle_ratio) * on_bias);
    if ratio <= 0.0 {
        return (f32::INFINITY, compliance);
    }
    // Folding along the warp bends the weft, and the reverse.
    let straight = fabric.buckle_weft * wy + fabric.buckle_warp * wx;
    let share = fabric.buckle_bias.map_or(straight, |b| straight + (b - straight) * on_bias);
    // A fold turned by an angle brings the far corners of its two triangles together by about
    // 1 - cos(angle / 2) of their distance.
    let angle = BUCKLE_AT * (1.0 - ratio.clamp(0.0, 100.0) / 100.0);
    (1.0 - (angle * 0.5).cos(), compliance / (share.clamp(0.0, 100.0) / 100.0).max(0.001))
}

/// Resistance of a link lying along `dir` on the flat pattern: weft across, warp along, and the
/// fabric's shear resistance for links on the bias.
fn stretch_resistance(fabric: &Fabric, dir: Vec2) -> f32 {
    let d = dir.normalized();
    let (wx, wy) = (d.x * d.x, d.y * d.y);
    let straight = fabric.stretch_weft * wx + fabric.stretch_warp * wy;
    let bias = 4.0 * wx * wy;
    straight + (fabric.shear.min(straight) - straight) * bias
}

/// What acts on the cloth from outside: the seams, the pins and a hand, and the body it rests on.
/// Both simulators go through it, so a garment is sewn and worn the same way in either.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held {
    pub seams: Vec<(u32, u32)>,
    pub folds: Vec<Fold>,
    /// Pinned points and where they are held, in metres.
    pub pins: Vec<(u32, Vec3)>,
    /// Points tied with a thread, what each is tied to and how long the thread is, in metres.
    pub tacks: Vec<(u32, Tied, f32)>,
    /// Which of them have come together: they hold whatever pulls on them, like a seam that is sewn.
    /// The others are still being drawn in, no faster than a seam closes.
    pub tied: Vec<bool>,
    /// The cloth held in a hand, if any: `(point, weight, offset from the hand)` for every point
    /// in the hand's grip, and where the hand is (metres).
    pub grip: Vec<(u32, f32, Vec3)>,
    pub hand: Vec3,
    pub friction: Vec<f32>,
    /// What each point adds to the distance kept from the body, metres.
    pub over: Vec<f32>,
    /// The floor of the room as the cloth meets it, in metres; none and the cloth falls through.
    pub floor: Option<f32>,
    /// The wind that blows while the cloth is simulated, as each controller has it.
    pub wind: Vec<Blow>,
    /// True while the seams are still closing and gravity is held back.
    pub sewing: bool,
    /// Seconds left in which a garment just sewn may still slide into place.
    pub easing: f32,
    /// What the body's skin makes of each fabric's friction, at rest and sliding.
    pub skin: [f32; 2],
}

/// What the other end of a tack holds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Tied {
    Point(u32),
    Place(Vec3),
}

/// One wind controller as the cloth feels it: everything in metres and seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Blow {
    /// Where it stands.
    pub at: Vec3,
    /// The one way a planar wind blows, of unit length.
    pub dir: Vec3,
    /// Whether it radiates from where it stands instead of blowing one way.
    pub spherical: bool,
    /// Acceleration at its own place, metres per second squared.
    pub strength: f32,
    /// 0 to 1: how fast it fades with distance.
    pub decay: f32,
    /// Seconds of the cycle it swells and drops over; 0 is steady.
    pub period: f32,
    /// 0 to 1: how erratic it is.
    pub wild: f32,
    /// Metres it reaches; none is the whole room.
    pub reach: Option<f32>,
}

/// A whole number turned into a share of one, the same on every machine.
fn share(seed: u32) -> f32 {
    let x = seed.wrapping_mul(2_654_435_761).rotate_left(13).wrapping_add(0x6D2B79F5);
    ((x >> 8) & 0xFF_FFFF) as f32 / ((1u32 << 24) - 1) as f32
}

/// The wind controllers of the document as the cloth feels them: millimetres to metres, degrees to a
/// direction, and the 0 to 100 of the room to an acceleration.
pub(crate) fn blows(winds: &[cc_core::wind::Wind]) -> Vec<Blow> {
    const HARDEST: f32 = 25.0;
    winds
        .iter()
        .filter(|w| w.on)
        .map(|w| {
            let (turn, tilt) = (w.turn.to_radians(), w.tilt.to_radians());
            Blow {
                at: w.at * 0.001,
                dir: v3(turn.sin() * tilt.cos(), tilt.sin(), turn.cos() * tilt.cos()),
                spherical: w.kind == cc_core::wind::WindKind::Spherical,
                strength: w.strength / 100.0 * HARDEST,
                decay: w.decay / 100.0,
                period: w.frequency,
                wild: w.turbulence / 100.0,
                reach: w.reach.map(|r| r * 0.001),
            }
        })
        .collect()
}

/// A point touching the body or the floor: the way out, and whether it has nowhere to go.
pub(crate) type Touch = Option<(Vec3, bool)>;

impl Held {
    /// Moves pinned points to their place: at once when near, no faster than a seam closes when far.
    pub fn hold_pins(&self, pos: &mut [Vec3], dt: f32) {
        for &(i, to) in &self.pins {
            let d = to - pos[i as usize];
            let far = d.length();
            let step = SEAM_SPEED * dt;
            pos[i as usize] = if far <= step { to } else { pos[i as usize] + d * (step / far) };
        }
    }

    /// Notes which tacks have come together.
    fn tie(&mut self, pos: &[Vec3]) {
        self.tied.resize(self.tacks.len(), false);
        for (tied, &(i, to, thread)) in self.tied.iter_mut().zip(&self.tacks) {
            let end = match to {
                Tied::Point(j) => pos[j as usize],
                Tied::Place(p) => p,
            };
            *tied |= pos[i as usize].distance(end) - thread <= SEAM_HOLD;
        }
    }

    pub fn pull_seams(&self, pos: &mut [Vec3], inv_mass: &[f32], dt: f32) {
        for (k, &(i, to, thread)) in self.tacks.iter().enumerate() {
            let i = i as usize;
            let (end, w_end) = match to {
                Tied::Point(j) => (pos[j as usize], inv_mass[j as usize]),
                Tied::Place(p) => (p, 0.0),
            };
            let d = end - pos[i];
            let (len, w) = (d.length(), inv_mass[i] + w_end);
            if len <= thread || len < 1e-9 || w == 0.0 {
                continue;
            }
            let most = if self.tied.get(k) == Some(&true) { f32::INFINITY } else { SEAM_SPEED * dt };
            let pull = d * ((len - thread).min(most) / len);
            pos[i] += pull * (inv_mass[i] / w);
            if let Tied::Point(j) = to {
                pos[j as usize] -= pull * (w_end / w);
            }
        }
        let seam_step = SEAM_SPEED * dt;
        for &(a, b) in &self.seams {
            let (a, b) = (a as usize, b as usize);
            let (wa, wb) = (inv_mass[a], inv_mass[b]);
            let w = wa + wb;
            if w == 0.0 {
                continue;
            }
            let d = pos[b] - pos[a];
            let len = d.length();
            if len < 1e-9 {
                continue;
            }
            // Once the garment is sewn its seams hold whatever pulls on them; only while the pieces
            // are still being brought together is the approach limited.
            let pull = if !self.sewing || len <= SEAM_HOLD { d } else { d * (seam_step.min(len) / len) };
            pos[a] += pull * (wa / w);
            pos[b] -= pull * (wb / w);
        }
    }

    /// Turns the cloth about its folds towards the angles they ask for.
    pub fn fold(&self, pos: &mut [Vec3], inv_mass: &[f32], dt: f32) {
        use rt_cloth::math::Vec3 as Rt;
        for f in self.folds.iter().filter(|f| !(f.seam && self.sewing)) {
            let x = f.x.map(|i| pos[i as usize]);
            let [a, b, c, d] = x.map(|p| Rt::new(p.x, p.y, p.z));
            let (theta, g) = rt_cloth::phys::cloth::dihedral(a, b, c, d);
            let g = g.map(|g| v3(g.x, g.y, g.z));
            // Doubled over, the angle jumps from one end of its range to the other.
            let mut off = theta - f.turn;
            if off > std::f32::consts::PI {
                off -= std::f32::consts::TAU;
            } else if off < -std::f32::consts::PI {
                off += std::f32::consts::TAU;
            }
            let w = f.x.map(|i| inv_mass[i as usize]);
            let sum: f32 = w.iter().zip(&g).map(|(w, g)| w * g.length_sq()).sum();
            let push = off / (sum + f.compliance / (dt * dt));
            let turned = push * sum;
            if !turned.is_finite() || turned == 0.0 {
                continue;
            }
            let push = push * (FOLD_STEP / turned.abs()).min(1.0);
            for k in 0..4 {
                pos[f.x[k] as usize] -= g[k] * (push * w[k]);
            }
        }
    }

    /// The hand: held cloth is drawn towards where the hand has it.
    pub fn pull_hand(&self, pos: &mut [Vec3], inv_mass: &[f32], firmness: f32) {
        for &(i, weight, offset) in &self.grip {
            let i = i as usize;
            if inv_mass[i] == 0.0 {
                continue;
            }
            let want = self.hand + offset;
            let now = pos[i];
            pos[i] = now + (want - now) * (firmness * weight);
        }
    }

    /// The wind at a point of the cloth, as the acceleration it gives it. Point `i` at `at`, when the
    /// room's clock says `t`: the same wind at the same time always pushes the same way.
    pub fn blowing(&self, i: usize, at: Vec3, t: f32) -> Vec3 {
        let mut sum = Vec3::ZERO;
        for w in &self.wind {
            let way = at - w.at;
            let far = way.length();
            if let Some(reach) = w.reach {
                if far > reach {
                    continue;
                }
            }
            // Spherical wind radiates from where the controller stands; planar blows one way from
            // wherever it is.
            let dir = if w.spherical {
                if far < 1e-6 {
                    continue;
                }
                way / far
            } else {
                w.dir
            };
            // At decay 0 it goes straight on; the higher the decay, the sooner it bends down in an
            // arc, as a stream of air sinks when it slows.
            let dir = if w.decay > 0.0 { (dir - Vec3::Y * (w.decay * far)).normalized() } else { dir };
            // How much is left of it this far out: at decay 0 it never weakens, and it fades ever
            // faster the higher the decay.
            let fade = 1.0 / (1.0 + w.decay * far * far);
            let mut strength = w.strength * fade;
            if w.period > 0.0 {
                // The cycle it swells and drops over, in time with the room's own clock.
                strength *= 0.5 + 0.5 * (std::f32::consts::TAU * t / w.period).sin();
            }
            if w.wild > 0.0 {
                // Erratic, and never the same twice, but the same every time it is run again.
                let frame = (t * 60.0).round() as u32;
                let n = share(i as u32 ^ frame.wrapping_mul(0x9E37_79B1));
                strength *= 1.0 + w.wild * (2.0 * n - 1.0);
            }
            sum += dir * strength.max(0.0);
        }
        sum
    }

    /// Keeps the points out of the body and the floor, with dry friction (its usual self times
    /// `grip`), and no faster than `max_move`.
    #[allow(clippy::too_many_arguments)]
    pub fn touch(
        &self,
        pos: &mut [Vec3],
        prev: &[Vec3],
        inv_mass: &[f32],
        body: Option<&BodyGrid>,
        gap: f32,
        grip: f32,
        max_move: f32,
        touches: &mut Vec<Touch>,
    ) {
        touches.clear();
        touches.resize(pos.len(), None);
        for i in 0..pos.len() {
            if inv_mass[i] == 0.0 {
                continue;
            }
            let gap = gap + self.over[i];
            let mut p = pos[i];
            // What pushed the point out, and how far: the direction and depth of contact.
            let mut touching: Option<(Vec3, f32)> = None;
            // True where the body leaves the point no room: a crease such as the armpit, where
            // moving away from one surface only brings it closer to another.
            let mut pinched = false;
            let mut skin = [1.0, 1.0];
            if let Some(body) = body {
                let mm = p * 1000.0;
                let d = body.distance(mm) * 0.001;
                if d < gap {
                    skin = self.skin;
                    let n = body.normal(mm);
                    let moved = p + n * (gap - d);
                    let after = body.distance(moved * 1000.0) * 0.001;
                    if after > d {
                        p = moved;
                        touching = Some((n, gap - d));
                        pinched = after < gap * 0.8;
                    } else {
                        // Pushing it out does not help: leave it where it is, held.
                        touching = Some((n, 0.0));
                        pinched = true;
                    }
                }
            }
            if let Some(least) = self.floor.map(|floor| floor + gap) {
                if p.y < least {
                    skin = [1.0, 1.0];
                    touching = Some((Vec3::Y, least - p.y));
                    p.y = least;
                }
            }
            if let Some((n, depth)) = touching {
                // Dry friction: the surface holds the point against sliding by up to the
                // friction coefficient times how hard it is pressed in. Less sliding than
                // that and the point sticks; more and it slides, slowed.
                let moved = p - prev[i];
                let slide = moved - n * moved.dot(n);
                let len = slide.length();
                let hold = self.friction[i] * grip * depth;
                if len <= hold * skin[0] {
                    p -= slide;
                } else if len > 0.0 {
                    p -= slide * (hold * skin[1] / len).min(1.0);
                }
                touches[i] = Some((n, pinched));
            }
            let moved = p - prev[i];
            let dist = moved.length();
            if dist > max_move {
                p = prev[i] + moved * (max_move / dist);
            }
            pos[i] = p;
        }
    }

    /// What touching does to the speed of the points.
    pub fn calm(&self, vel: &mut [Vec3], touches: &[Touch], keep: f32) {
        for (v, touch) in vel.iter_mut().zip(touches) {
            let Some((n, pinched)) = *touch else { continue };
            // A point on the body does not keep any speed into it.
            let into = v.dot(n);
            if into < 0.0 {
                *v -= n * into;
            }
            // Nor does it creep: below a slow crawl, cloth resting on the body stays put,
            // as cloth on skin does. Without this the garment never quite comes to rest.
            if v.length_sq() < REST_SPEED * REST_SPEED {
                *v *= keep;
            }
            if pinched {
                // Cloth caught in a crease is held by it; letting it keep the speed of being
                // pushed to and fro would make it tremble for ever.
                *v = Vec3::ZERO;
            }
        }
    }

    /// The two points of a shut seam are one point of the garment: they move together, with the
    /// speed of their shared momentum.
    pub fn share_speed(&self, vel: &mut [Vec3], inv_mass: &[f32]) {
        if self.sewing {
            return;
        }
        for &(a, b) in &self.seams {
            let (a, b) = (a as usize, b as usize);
            let (wa, wb) = (inv_mass[a], inv_mass[b]);
            if wa == 0.0 || wb == 0.0 {
                continue;
            }
            let shared = (vel[a] * wb + vel[b] * wa) / (wa + wb);
            vel[a] = shared;
            vel[b] = shared;
        }
    }
}

impl Cloth {
    /// Meshes every pattern of the document and places it where its `placement` says.
    pub fn build(doc: &Document) -> Result<Cloth, MeshError> {
        let meshes = mesh_document(doc)?;
        Ok(Cloth::from_meshes(doc, &meshes))
    }

    pub fn from_meshes(doc: &Document, meshes: &[PatternMesh]) -> Cloth {
        let mut cloth = Cloth {
            pos: Vec::new(),
            prev: Vec::new(),
            vel: Vec::new(),
            inv_mass: Vec::new(),
            flat: Vec::new(),
            triangles: Vec::new(),
            pieces: Vec::new(),
            stretch: Vec::new(),
            bend: Vec::new(),
            held: Held { skin: [1.0, 1.0], ..Held::default() },
            elastic: Vec::new(),
            tapes: Vec::new(),
            kept: Vec::new(),
            damping: Vec::new(),
            contacts: Contacts::default(),
            objects: Objects::default(),
            laden: Vec::new(),
            repackshot: None,
            strips: Vec::new(),
            lambda: Vec::new(),
            frame_start: Vec::new(),
            time: 0.0,
            speed: 0.0,
        };
        let (mut layer, mut half) = (Vec::new(), Vec::new());
        let fallback = Fabric::new(0, "");
        for (pattern, mesh) in doc.patterns.iter().zip(meshes) {
            let fabric = doc.fabric(pattern.fabric).unwrap_or(&fallback);
            let first = cloth.pos.len() as u32;
            let first_triangle = cloth.triangles.len() as u32;
            if doc.fabrics.iter().any(|f| f.damping > 0.0) {
                let own = 0.5 * (fabric.damping * 0.01).powi(2);
                cloth.damping.resize(first as usize + mesh.points.len(), own);
            }
            let added = doc.artwork.piece(pattern.id).collision;
            let start = doc.start(pattern);
            for &p in &mesh.points {
                cloth.pos.push(start.at(p) * 0.001);
                cloth.flat.push(p);
                cloth.held.friction.push(fabric.friction.clamp(0.0, 1.0));
                cloth.held.over.push(pattern.layer.max(0) as f32 * LAYER_GAP * 0.001);
                layer.push(pattern.layer);
                half.push(0.5 * (fabric.thickness + added + CLOTH_GAP) * 0.001);
            }
            // Each point carries a third of the weight of every triangle around it.
            let mut mass = vec![0.0f32; mesh.points.len()];
            let density = fabric.weight.max(1.0) * 0.001; // kilograms per square metre
                                                          // Bonded interlining, whole-piece or by shape: what each point's links gain in
                                                          // resistance, and the grams per square metre a triangle of it weighs.
            let whole = doc.details.bond_of(pattern.id).cloned();
            let shapes: Vec<(cc_core::details::Bond, Vec<Vec2>)> = doc
                .details
                .shape_bonds(pattern.id)
                .filter_map(|b| {
                    let line = pattern.inner.iter().find(|l| Some(l.id) == b.shape).map(|l| l.polyline())?;
                    Some((b.clone(), line))
                })
                .collect();
            let extra = |p: Vec2| -> Option<(f32, f32)> {
                if let Some(b) = &whole {
                    return Some((b.stretch, b.bend));
                }
                shapes
                    .iter()
                    .find(|(_, line)| geom::point_in_polygon(p, line))
                    .map(|(b, _)| (b.stretch, b.bend))
            };
            let bonded: Vec<Option<(f32, f32)>> = mesh.points.iter().map(|&p| extra(p)).collect();
            let bond_weight = |t: usize| -> f32 {
                let [a, b, c] = mesh.triangles[t].map(|i| mesh.points[i as usize]);
                let mid = (a + b + c) / 3.0;
                if let Some(b) = &whole {
                    return b.weight;
                }
                shapes
                    .iter()
                    .find(|(_, line)| geom::point_in_polygon(mid, line))
                    .map_or(0.0, |(b, _)| b.weight)
            };
            for (t, tri) in mesh.triangles.iter().enumerate() {
                let (a, b, c) = (
                    mesh.points[tri[0] as usize],
                    mesh.points[tri[1] as usize],
                    mesh.points[tri[2] as usize],
                );
                let area_m2 = 0.5 * (b - a).cross(c - a).abs() * 1.0e-6;
                let together = density + bond_weight(t) * 0.001;
                for &i in tri {
                    mass[i as usize] += together * area_m2 / 3.0;
                }
                cloth.triangles.push([tri[0] + first, tri[1] + first, tri[2] + first]);
            }
            let objects = crate::objects::loads(doc, pattern.id, mesh);
            let zips = crate::fasten::zip_loads(doc, pattern, mesh);
            for (i, kg) in
                crate::fasten::loads(&doc.trims, pattern.id, mesh).into_iter().chain(objects).chain(zips)
            {
                mass[i as usize] += kg;
                cloth.laden.push((i + first, kg));
            }
            cloth
                .inv_mass
                .extend(mass.iter().map(|&m| if m > 0.0 && !pattern.frozen { 1.0 / m } else { 0.0 }));

            // Links: one along every triangle side, and one across every side shared by two
            // triangles (between their far corners), which resists folding along that side.
            // A piece strengthened for a while gives next to nothing.
            let stiffer = if doc.sim.strengthened.contains(&pattern.id) { STRENGTHENED } else { 1.0 };
            let mut sides: Vec<(u32, u32, u32)> = Vec::with_capacity(mesh.triangles.len() * 3);
            for t in &mesh.triangles {
                for k in 0..3 {
                    let (a, b, far) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                    sides.push((a.min(b), a.max(b), far));
                }
            }
            sides.sort_unstable();
            // What a link gains from the bonded layer its ends lie in: the lesser of the two, so a
            // link on the edge of a bonded shape gives half.
            let gained = |a: u32, b: u32| -> (f32, f32) {
                match (bonded[a as usize], bonded[b as usize]) {
                    (Some(x), Some(y)) => (x.0.min(y.0), x.1.min(y.1)),
                    _ => (0.0, 0.0),
                }
            };
            let mut i = 0;
            while i < sides.len() {
                let (a, b, far) = sides[i];
                let along = mesh.points[b as usize] - mesh.points[a as usize];
                // Along the threads, not along the paper.
                let threads = along.rotated(-pattern.cutting.grain.to_radians());
                let (extra, _) = gained(a, b);
                cloth.stretch.push(Link {
                    a: a + first,
                    b: b + first,
                    rest: along.length() * 0.001,
                    compliance: stretch_compliance(stretch_resistance(fabric, threads) + extra) * stiffer,
                });
                cloth.stretch.push(Link::new(
                    a + first,
                    b + first,
                    along.length() * 0.001,
                    stretch_compliance(stretch_resistance(fabric, threads)) * stiffer,
                ));
                if i + 1 < sides.len() && sides[i + 1].0 == a && sides[i + 1].1 == b {
                    let other = sides[i + 1].2;
                    let d = threads.normalized();
                    // Folding along a side that runs with the warp bends the weft, and the reverse.
                    let straight = fabric.bend_weft * d.y * d.y + fabric.bend_warp * d.x * d.x;
                    let on_bias = 4.0 * d.x * d.x * d.y * d.y;
                    let resistance =
                        fabric.bend_bias.map_or(straight, |bias| straight + (bias - straight) * on_bias);
                    let (_, extra) = gained(far, other);
                    cloth.bend.push(Link {
                        a: far + first,
                        b: other + first,
                        rest: mesh.points[far as usize].distance(mesh.points[other as usize]) * 0.001,
                        compliance: bend_compliance(resistance + extra) * stiffer,
                    });
                    let mut link = Link::new(
                        far + first,
                        other + first,
                        mesh.points[far as usize].distance(mesh.points[other as usize]) * 0.001,
                        bend_compliance(resistance) * stiffer,
                    );
                    (link.buckle, link.buckled) =
                        buckling(fabric, d.x * d.x, d.y * d.y, on_bias, link.compliance);
                    cloth.bend.push(link);
                    i += 1;
                }
                i += 1;
            }
            cloth.pieces.push(Piece {
                pattern: pattern.id,
                fabric: pattern.fabric,
                first_point: first,
                point_count: mesh.points.len() as u32,
                first_triangle,
                triangle_count: mesh.triangles.len() as u32,
            });
        }

        let firsts: Vec<u32> = cloth.pieces.iter().map(|p| p.first_point).collect();
        let side = |e: EdgeRef, span: [f32; 2]| -> Option<Vec<u32>> {
            let pi = doc.patterns.iter().position(|p| p.id == e.pattern)?;
            let ei = doc.patterns[pi].edge_slot(e.point)?;
            let first = firsts[pi];
            Some(meshes[pi].stretch(ei, span).iter().map(|&i| i + first).collect())
        };
        // Seams that keep an angle: their two sides and how firmly.
        let mut creases: Vec<(Vec<u32>, Vec<u32>, f32, f32)> = Vec::new();
        for seam in doc.seams.iter().filter(|s| s.active) {
            let (Some(a), Some(mut b)) = (side(seam.a, seam.span_a), side(seam.b, seam.span_b)) else {
                continue;
            };
            if a.len() != b.len() {
                continue;
            }
            if !seam.flip {
                b.reverse();
            }
            for (&i, &j) in a.iter().zip(&b) {
                if i != j {
                    cloth.held.seams.push((i, j));
                }
            }
            if seam.fold_strength > 0.0 {
                creases.push((a.clone(), b.clone(), seam.fold, seam.fold_strength));
            }
            if seam.tension != 1.0 && seam.tension_strength > 0.0 {
                for pair in a.windows(2).chain(b.windows(2)) {
                    cloth.draw_in(pair[0], pair[1], seam.tension, seam.tension_strength);
                }
            }
        }
        cloth.add_folds(doc, meshes, &creases);
        for (tack, line) in doc.tacks.iter().filter_map(|t| Some((t, t.line?))) {
            // A line tack holds its two lines point to point, a point every particle distance.
            let Some(from) = doc.edge_polyline(line.edge).map(|l| geom::part(&l, line.span[0], line.span[1]))
            else {
                continue;
            };
            let to = line
                .to_edge
                .and_then(|(e, s)| Some((e.pattern, geom::part(&doc.edge_polyline(e)?, s[0], s[1]))));
            let step = doc.sim.particle_distance.max(1.0);
            let count = (geom::polyline_length(&from) / step).ceil().clamp(1.0, 400.0) as usize;
            for k in 0..=count {
                let u = k as f32 / count as f32;
                let v = if line.reversed { 1.0 - u } else { u };
                let Some(i) = cloth.nearest(tack.pattern, geom::point_at(&from, u)) else { continue };
                let tied = match (&to, tack.to) {
                    (Some((pattern, l)), _) => match cloth.nearest(*pattern, geom::point_at(l, v)) {
                        Some(j) if j != i => Tied::Point(j),
                        _ => continue,
                    },
                    (None, TackEnd::Room(p)) => Tied::Place((p + (line.end - p) * v) * 0.001),
                    (None, TackEnd::Cloth { .. }) => continue,
                };
                cloth.held.tacks.push((i, tied, tack.thread * 0.001));
            }
        }
        for tack in doc.tacks.iter().filter(|t| t.line.is_none()) {
            let near = |pattern: Id, at: Vec2| cloth.nearest(pattern, at);
            let Some(from) = near(tack.pattern, tack.at) else { continue };
            let to = match tack.to {
                TackEnd::Room(p) => Tied::Place(p * 0.001),
                TackEnd::Cloth { pattern, at } => match near(pattern, at) {
                    Some(i) if i != from => Tied::Point(i),
                    _ => continue,
                },
            };
            cloth.held.tacks.push((from, to, tack.thread * 0.001));
        }
        for elastic in &doc.elastics {
            // The elastic follows the whole edge, whatever seams cut it.
            let Some(pi) = doc.patterns.iter().position(|p| p.id == elastic.edge.pattern) else { continue };
            let Some(ei) = doc.patterns[pi].edge_slot(elastic.edge.point) else { continue };
            let first = cloth.pieces[pi].first_point;
            for pair in meshes[pi].edges[ei].windows(2) {
                cloth.draw_in(pair[0] + first, pair[1] + first, elastic.ratio, elastic.strength);
            }
        }
        // Where there is an elastic the cloth along the edge gathers: its own length stops counting.
        let drawn: std::collections::BTreeSet<(u32, u32)> =
            cloth.elastic.iter().map(|l| (l.a.min(l.b), l.a.max(l.b))).collect();
        cloth.stretch.retain(|l| !drawn.contains(&(l.a.min(l.b), l.a.max(l.b))));
        // Tapes: the edge keeps the length it was drawn with, and resists folding along itself.
        for tape in &doc.details.tapes {
            let run = doc.details.tape_run(tape, &doc.patterns);
            let Some(pi) = doc.patterns.iter().position(|p| p.id == run.pattern) else { continue };
            let Some(p) = doc.patterns.get(pi) else { continue };
            let first = cloth.pieces[pi].first_point;
            let stiff = tape.stiffness();
            let mut laid: Vec<u32> = Vec::new();
            for (edge, span) in run.stretches(p).unwrap_or_default() {
                let Some(ei) = p.edge_slot(edge) else { continue };
                let Some(line) = p.line_of(edge) else { continue };
                let within = |i: &u32| {
                    let share = share_on_line(&line, meshes[pi].points[*i as usize]);
                    share >= span[0] - 1e-4 && share <= span[1] + 1e-4
                };
                laid.extend(meshes[pi].edges[ei].iter().filter(|i| within(i)).map(|&i| i + first));
            }
            let flat = |a: u32, b: u32| cloth.flat[a as usize].distance(cloth.flat[b as usize]) * 0.001;
            for pair in laid.windows(2) {
                if pair[0] == pair[1] {
                    continue;
                }
                cloth.tapes.push(Link {
                    a: pair[0],
                    b: pair[1],
                    rest: flat(pair[0], pair[1]),
                    compliance: stretch_compliance(stiff),
                });
            }
            // A link across each pair of neighbours holds the edge straight.
            for pair in laid.windows(3) {
                cloth.tapes.push(Link {
                    a: pair[0],
                    b: pair[2],
                    rest: flat(pair[0], pair[2]),
                    compliance: bend_compliance(stiff),
                });
            }
            // The tape keeps the length itself: the edge's own link steps aside.
            let held: std::collections::BTreeSet<(u32, u32)> =
                laid.windows(2).map(|w| (w[0].min(w[1]), w[0].max(w[1]))).collect();
            cloth.stretch.retain(|l| !held.contains(&(l.a.min(l.b), l.a.max(l.b))));
        }
        // Binding and piping, as strips of their own fabric sewn on.
        strips::add(&mut cloth, doc, meshes, &mut layer, &mut half);
        // Under a frozen trim the cloth stays where it is.
        for i in crate::fasten::frozen(doc, meshes, &firsts) {
            cloth.inv_mass[i as usize] = 0.0;
        }
        for pin in &doc.pins {
            if let Some(i) = cloth.nearest(pin.pattern, pin.at) {
                cloth.inv_mass[i as usize] = 0.0;
                cloth.held.pins.push((i, pin.to * 0.001));
            }
        }
        // Points tied close together are, like sewn ones, not to be pushed apart.
        let tied = cloth.held.tacks.iter().filter_map(|&(i, to, thread)| match to {
            Tied::Point(j) if thread < 0.005 => Some((i, j)),
            _ => None,
        });
        let joined: Vec<(u32, u32)> = cloth.held.seams.iter().copied().chain(tied).collect();
        cloth.contacts = Contacts::new(cloth.pos.len(), &cloth.triangles, &joined, layer, half);
        cloth.contacts.fastened = crate::fasten::together(doc, meshes, &firsts);
        // Cloths buttoned together still lie one on the other, so theirs are added only now.
        for (i, j, thread) in crate::fasten::ropes(doc, meshes, &firsts) {
            cloth.held.tacks.push((i, Tied::Point(j), thread));
        }
        cloth.objects = Objects::new(doc, meshes, &firsts);
        cloth.prev = cloth.pos.clone();
        cloth.vel = vec![Vec3::ZERO; cloth.pos.len()];
        cloth.held.sewing = cloth.seam_gap().1 > SEWN_GAP;
        cloth
    }

    /// The folds along the lines inside the pieces and along the seams that have one.
    fn add_folds(
        &mut self,
        doc: &Document,
        meshes: &[PatternMesh],
        creases: &[(Vec<u32>, Vec<u32>, f32, f32)],
    ) {
        let folded = |l: &&cc_core::doc::Inner| !l.guide && l.fold != 180.0 && l.fold_strength > 0.0;
        if creases.is_empty() && !doc.patterns.iter().any(|p| p.inner.iter().any(|l| folded(&l))) {
            return;
        }
        // The far corner of the triangle to the left of each side.
        let mut left = std::collections::BTreeMap::new();
        for t in &self.triangles {
            for k in 0..3 {
                left.insert((t[k], t[(k + 1) % 3]), t[(k + 2) % 3]);
            }
        }
        let add = |cloth: &mut Cloth, x: [u32; 4], angle: f32, strength: f32, seam: bool| {
            let length = cloth.flat[x[0] as usize].distance(cloth.flat[x[1] as usize]) * 0.001;
            // Doubled flat against itself would be the one angle without a side.
            let turn = (180.0 - angle.clamp(2.0, 358.0)).to_radians();
            let compliance = fold_compliance(strength, length);
            cloth.held.folds.push(Fold { x, turn, compliance, seam });
            // The cloth no longer wants to be flat there.
            let far = (x[2].min(x[3]), x[2].max(x[3]));
            cloth.bend.retain(|l| (l.a.min(l.b), l.a.max(l.b)) != far);
        };
        for (pi, pattern) in doc.patterns.iter().enumerate() {
            let first = self.pieces[pi].first_point;
            let mut slot = pattern.points.len();
            for line in &pattern.inner {
                let edges = &meshes[pi].edges[slot..slot + line.edge_count()];
                slot += line.edge_count();
                if !folded(&line) {
                    continue;
                }
                let sides: Vec<(u32, u32)> =
                    edges.iter().flat_map(|e| e.windows(2)).map(|w| (w[0] + first, w[1] + first)).collect();
                for (k, &(a, b)) in sides.iter().enumerate() {
                    let (Some(&c), Some(&d)) = (left.get(&(a, b)), left.get(&(b, a))) else { continue };
                    let along = (k as f32 + 0.5) / sides.len() as f32;
                    let share = match line.taper {
                        Taper::Uniform => 1.0,
                        Taper::Start => 1.0 - along,
                        Taper::End => along,
                    };
                    let angle = 180.0 + (line.fold - 180.0) * share;
                    // Strengthened, a piece keeps its folds harder.
                    let strength = if doc.sim.strengthened.contains(&pattern.id) {
                        (line.fold_strength * 2.0).min(100.0)
                    } else {
                        line.fold_strength
                    };
                    add(self, [a, b, c, d], angle, strength, false);
                }
            }
        }
        for (a, b, angle, strength) in creases {
            for (u, v) in a.windows(2).zip(b.windows(2)) {
                // The side of each piece that has cloth, only, so it is a seam between two edges.
                let rim = |s: &[u32]| match (left.get(&(s[0], s[1])), left.get(&(s[1], s[0]))) {
                    (Some(&far), None) => Some((far, false)),
                    (None, Some(&far)) => Some((far, true)),
                    _ => None,
                };
                let (Some((c, back)), Some((d, _))) = (rim(u), rim(v)) else { continue };
                let (x0, x1) = if back { (u[1], u[0]) } else { (u[0], u[1]) };
                add(self, [x0, x1, c, d], *angle, *strength, true);
            }
        }
    }

    pub fn point_count(&self) -> usize {
        self.pos.len()
    }

    /// The pairs of points the seams join, stretch after stretch.
    pub fn seams(&self) -> &[(u32, u32)] {
        &self.held.seams
    }

    /// Positions in millimetres.
    pub fn positions_mm(&self) -> Vec<Vec3> {
        self.pos.iter().map(|&p| p * 1000.0).collect()
    }

    /// Where a point of the mesh is, in millimetres.
    pub fn point_mm(&self, i: u32) -> Vec3 {
        self.pos[i as usize] * 1000.0
    }

    /// Positions in millimetres as a flat `x, y, z` list, for handing to a renderer.
    pub fn write_positions_mm(&self, out: &mut Vec<f32>) {
        out.clear();
        out.reserve(self.pos.len() * 3);
        for p in &self.pos {
            out.extend_from_slice(&[p.x * 1000.0, p.y * 1000.0, p.z * 1000.0]);
        }
    }

    /// One normal per point, averaged from the triangles around it and pointing to the outside
    /// of the garment.
    pub fn normals(&self) -> Vec<Vec3> {
        let mut n = vec![Vec3::ZERO; self.pos.len()];
        for t in &self.triangles {
            let (a, b, c) = (self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]);
            let face = (b - a).cross(c - a);
            for &i in t {
                n[i as usize] += face;
            }
        }
        n.iter().map(|v| v.normalized()).collect()
    }

    /// How far apart the two sides of the seams still are, in millimetres: `(mean, largest)`.
    pub fn seam_gap(&self) -> (f32, f32) {
        if self.held.seams.is_empty() {
            return (0.0, 0.0);
        }
        let (mut sum, mut max) = (0.0f32, 0.0f32);
        for &(a, b) in &self.held.seams {
            let d = self.pos[a as usize].distance(self.pos[b as usize]) * 1000.0;
            sum += d;
            max = max.max(d);
        }
        (sum / self.held.seams.len() as f32, max)
    }

    /// Mean stretch of the links, as a fraction of their rest length (0.02 means 2 % longer).
    pub fn mean_strain(&self) -> f32 {
        if self.stretch.is_empty() {
            return 0.0;
        }
        let sum: f32 = self
            .stretch
            .iter()
            .map(|l| (self.pos[l.a as usize].distance(self.pos[l.b as usize]) - l.rest) / l.rest.max(1e-6))
            .sum();
        sum / self.stretch.len() as f32
    }

    /// Where a ray first meets the cloth: the nearest point of the mesh to the hit, the hit
    /// itself (millimetres) and which piece was hit. The ray is `origin + t * direction`.
    pub fn pick(&self, origin_mm: Vec3, direction: Vec3) -> Option<(u32, Vec3, usize)> {
        self.pick_among(origin_mm, direction, |_| true)
    }

    /// The same, looking through the pieces that are not wanted.
    pub fn pick_among(
        &self,
        origin_mm: Vec3,
        direction: Vec3,
        wanted: impl Fn(&Piece) -> bool,
    ) -> Option<(u32, Vec3, usize)> {
        let (o, d) = (origin_mm * 0.001, direction.normalized());
        let mut best: Option<(f32, usize)> = None;
        let wanted = self.pieces.iter().filter(|p| wanted(p)).flat_map(|p| {
            let first = p.first_triangle as usize;
            first..first + p.triangle_count as usize
        });
        for (index, t) in wanted.map(|i| (i, &self.triangles[i])) {
            let (a, b, c) = (self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]);
            // The ray meets the triangle's plane at `o + d * along`, inside it when the two
            // weights below are positive and sum to less than one.
            let (e1, e2) = (b - a, c - a);
            let h = d.cross(e2);
            let det = e1.dot(h);
            if det.abs() < 1e-12 {
                continue;
            }
            let s = o - a;
            let u = s.dot(h) / det;
            let q = s.cross(e1);
            let v = d.dot(q) / det;
            let along = e2.dot(q) / det;
            if u >= 0.0
                && v >= 0.0
                && u + v <= 1.0
                && along > 1e-6
                && best.is_none_or(|(nearest, _)| along < nearest)
            {
                best = Some((along, index));
            }
        }
        let (along, index) = best?;
        let hit = o + d * along;
        let t = self.triangles[index];
        let point = *t.iter().min_by(|&&i, &&j| {
            self.pos[i as usize].distance(hit).total_cmp(&self.pos[j as usize].distance(hit))
        })?;
        let piece = self.pieces.iter().position(|p| {
            (index as u32) >= p.first_triangle && (index as u32) < p.first_triangle + p.triangle_count
        })?;
        Some((point, hit * 1000.0, piece))
    }

    /// The point of the mesh nearest to a point of a piece.
    fn nearest(&self, pattern: Id, at: Vec2) -> Option<u32> {
        let piece = self.pieces.iter().find(|p| p.pattern == pattern)?;
        (piece.first_point..piece.first_point + piece.point_count).min_by(|&i, &j| {
            let far = |k: u32| self.flat[k as usize].distance(at);
            far(i).total_cmp(&far(j))
        })
    }

    /// Where in the room (millimetres) the cloth is at a point of a piece: the nearest point of the
    /// mesh to it.
    pub fn point_at(&self, pattern: Id, at: Vec2) -> Option<Vec3> {
        self.nearest(pattern, at).map(|i| self.pos[i as usize] * 1000.0)
    }

    /// Puts every point of a piece somewhere else, at rest, and leaves the others where they hang.
    /// `to` gets where the point is on its pattern and in the room, and answers with a place of the
    /// room; both are millimetres.
    pub fn put(&mut self, pattern: Id, to: impl Fn(Vec2, Vec3) -> Vec3) -> bool {
        let Some(piece) = self.pieces.iter().find(|p| p.pattern == pattern) else { return false };
        for i in piece.first_point as usize..(piece.first_point + piece.point_count) as usize {
            let place = to(self.flat[i], self.pos[i] * 1000.0) * 0.001;
            (self.pos[i], self.prev[i], self.vel[i]) = (place, place, Vec3::ZERO);
        }
        self.held.tied.clear();
        self.repackshot = None;
        self.held.sewing = self.seam_gap().1 > SEWN_GAP;
        true
    }

    /// Holds points of the mesh at places of the room (millimetres), as pins do; asked again, elsewhere.
    pub fn hold(&mut self, points: &[(u32, Vec3)]) {
        for &(i, to) in points {
            self.inv_mass[i as usize] = 0.0;
            match self.held.pins.iter_mut().find(|p| p.0 == i) {
                Some(pin) => pin.1 = to * 0.001,
                None => self.held.pins.push((i, to * 0.001)),
            }
        }
        self.repackshot = None;
    }

    /// Draws the cloth between two neighbouring points to a share of its length.
    fn draw_in(&mut self, a: u32, b: u32, ratio: f32, strength: f32) {
        let flat = self.flat[a as usize].distance(self.flat[b as usize]) * 0.001;
        self.elastic.push(Link::new(a, b, flat * ratio, stretch_compliance(strength)));
    }

    /// Takes hold of the cloth around a point, as a hand would: the point and its neighbours
    /// within `radius_mm` follow the hand, the nearer the more firmly.
    pub fn grab(&mut self, point: u32, radius_mm: f32) {
        let Some(&centre) = self.pos.get(point as usize) else {
            return;
        };
        let radius = (radius_mm * 0.001).max(1e-4);
        self.held.hand = centre;
        self.held.grip = self
            .pos
            .iter()
            .enumerate()
            .filter_map(|(i, &p)| {
                let d = p.distance(centre);
                (d < radius && self.inv_mass[i] > 0.0).then(|| (i as u32, 1.0 - d / radius, p - centre))
            })
            .collect();
    }

    /// Moves the hand that holds the cloth (millimetres).
    pub fn drag(&mut self, hand_mm: Vec3) {
        if !self.held.grip.is_empty() && hand_mm.is_finite() {
            self.held.hand = hand_mm * 0.001;
        }
    }

    pub fn release(&mut self) {
        self.held.grip.clear();
    }

    pub fn is_held(&self) -> bool {
        !self.held.grip.is_empty()
    }

    /// True while the seams are still closing and gravity is held back.
    pub fn is_sewing(&self) -> bool {
        self.held.sewing
    }

    /// Where an imported object that is simulated is now, in millimetres.
    pub fn object_frame(&self, prop: Id) -> Option<cc_core::math::Frame> {
        self.objects.frame(prop)
    }

    /// Advances the cloth by one frame (1/60 s), with the simulator the document asks for.
    pub fn step(&mut self, doc: &Document, body: Option<&BodyGrid>) {
        if self.held.sewing && (self.time > SEWING_LIMIT || self.seam_gap().1 <= SEWN_GAP) {
            self.held.sewing = false;
            self.held.easing = EASING;
        }
        self.held.easing = (self.held.easing - FRAME).max(0.0);
        self.held.skin = [doc.avatar.figure.skin.hold, doc.avatar.figure.skin.slide];
        // The floor the cloth stops on, and the wind that blows on it while it moves.
        self.held.floor = doc.sim.ground.then_some(doc.sim.ground_height * 0.001);
        self.held.wind = blows(&doc.wind);
        self.held.tie(&self.pos);
        self.frame_start.clone_from(&self.pos);
        match doc.sim.solver {
            Solver::Looma => {
                self.repackshot = None;
                self.step_looma(doc, body);
            }
            Solver::Repackshot => self.step_repackshot(doc, body),
        }
        self.time += FRAME;
        // How fast the cloth is moving, judged over the whole frame and ignoring the fastest
        // hundredth of its points: a garment is at rest when it looks at rest, even if a point
        // or two still tremble where constraints disagree.
        let mut moved: Vec<f32> =
            self.pos.iter().zip(&self.frame_start).map(|(p, q)| p.distance(*q)).collect();
        self.speed = if moved.is_empty() {
            0.0
        } else {
            let k = (moved.len() * 99 / 100).min(moved.len() - 1);
            let (_, nth, _) = moved.select_nth_unstable_by(k, f32::total_cmp);
            *nth / FRAME * 1000.0
        };
    }

    fn step_repackshot(&mut self, doc: &Document, body: Option<&BodyGrid>) {
        let mut sheet = self
            .repackshot
            .take()
            .unwrap_or_else(|| repackshot::Sheet::new(doc, &self.parts(), &self.pos, &self.vel));
        let world = repackshot::World {
            held: &self.held,
            elastic: &self.elastic,
            triangles: &self.triangles,
            body,
            gravity: doc.sim.gravity,
            air_damping: doc.sim.air_damping,
            gap: doc.sim.collision_gap * 0.001,
            laden: &self.laden,
        };
        // That simulator takes the wind as it finds the cloth at the start of the frame.
        if !self.held.wind.is_empty() {
            let t = self.time;
            for i in 0..self.pos.len() {
                if self.inv_mass[i] != 0.0 {
                    self.vel[i] += self.held.blowing(i, self.pos[i], t) * FRAME;
                }
            }
        }
        self.objects.gather(&self.pos, &self.triangles);
        sheet.frame(&world, &mut self.contacts, &mut self.objects, &mut self.pos, &mut self.vel);
        self.prev.clone_from(&self.pos);
        self.repackshot = Some(sheet);
    }

    /// The mesh as another simulator needs it.
    fn parts(&self) -> repackshot::Parts<'_> {
        repackshot::Parts {
            flat: &self.flat,
            triangles: &self.triangles,
            pieces: &self.pieces,
            inv_mass: &self.inv_mass,
            contacts: &self.contacts,
        }
    }

    fn step_looma(&mut self, doc: &Document, body: Option<&BodyGrid>) {
        let substeps = doc.sim.substeps.clamp(1, 64);
        let dt = FRAME / substeps as f32;
        let sewing = self.held.sewing;
        let gravity = if sewing { Vec3::ZERO } else { v3(0.0, -doc.sim.gravity, 0.0) };
        // What is left of a point's speed after one substep. In still air that is nearly all of
        // it; while sewing, the pieces are drawn together slowly, not thrown, so most of their
        // momentum is taken away at every step and they follow the seams without overshooting.
        let keep = if sewing { 0.6 } else { (1.0 - doc.sim.air_damping.clamp(0.0, 1.0)).powf(dt) };
        let gap = doc.sim.collision_gap * 0.001;
        let inv_dt2 = 1.0 / (dt * dt);
        let max_move = MAX_SPEED * dt;
        if doc.sim.self_collision {
            self.contacts.gather(&self.pos, &self.vel, &self.triangles, FRAME, false);
        }
        self.objects.gather(&self.pos, &self.triangles);
        let mut touches: Vec<Touch> = Vec::new();
        let mut eased = vec![Vec3::ZERO; self.pos.len()];
        let wind = !self.held.wind.is_empty();
        let clock = self.time;
        for _ in 0..substeps {
            self.objects.advance(gravity, dt);
            for i in 0..self.pos.len() {
                self.prev[i] = self.pos[i];
                if self.inv_mass[i] == 0.0 {
                    continue;
                }
                let blow = if wind { self.held.blowing(i, self.pos[i], clock) } else { Vec3::ZERO };
                self.vel[i] = (self.vel[i] + (gravity + blow) * dt) * keep;
                self.pos[i] += self.vel[i] * dt;
            }
            self.held.hold_pins(&mut self.pos, dt);
            // Stretch is solved twice, once in each direction along the list, so a pull at one end
            // of the cloth is felt at the other within the step whichever way the links are stored.
            self.lambda.clear();
            self.lambda.resize(
                self.stretch
                    .len()
                    .max(self.bend.len())
                    .max(self.elastic.len())
                    .max(self.tapes.len())
                    .max(self.kept.len()),
                0.0,
            );
            solve_links(&mut self.pos, &self.inv_mass, &self.stretch, &mut self.lambda, inv_dt2, false);
            solve_links(&mut self.pos, &self.inv_mass, &self.stretch, &mut self.lambda, inv_dt2, true);
            self.lambda.fill(0.0);
            solve_links(&mut self.pos, &self.inv_mass, &self.bend, &mut self.lambda, inv_dt2, false);
            self.lambda.fill(0.0);
            solve_links(&mut self.pos, &self.inv_mass, &self.elastic, &mut self.lambda, inv_dt2, false);
            self.lambda.fill(0.0);
            // Both ways along, as stretch is, for a tape holds the length of all of its edge at once.
            solve_links(&mut self.pos, &self.inv_mass, &self.tapes, &mut self.lambda, inv_dt2, false);
            solve_links(&mut self.pos, &self.inv_mass, &self.tapes, &mut self.lambda, inv_dt2, true);
            self.lambda.fill(0.0);
            solve_links(&mut self.pos, &self.inv_mass, &self.kept, &mut self.lambda, inv_dt2, false);
            self.held.fold(&mut self.pos, &self.inv_mass, dt);
            self.held.pull_seams(&mut self.pos, &self.inv_mass, dt);
            self.objects.tie(&mut self.pos, &self.inv_mass, dt);
            // The hand comes before the body, so cloth can be pulled over the body but never
            // through it.
            self.held.pull_hand(&mut self.pos, &self.inv_mass, 0.5);
            if doc.sim.self_collision {
                eased.fill(Vec3::ZERO);
                let (prev, w) = (&self.prev, &self.inv_mass);
                self.contacts.solve(&mut self.pos, prev, &mut eased, w, &self.triangles, dt);
                // Put right is not moved: the step is as if it had begun there.
                for (p, e) in self.prev.iter_mut().zip(&eased) {
                    *p += *e;
                }
            }
            self.objects.touch(&mut self.pos, &self.prev, &self.inv_mass);
            self.objects.stand(body);
            self.held.touch(
                &mut self.pos,
                &self.prev,
                &self.inv_mass,
                body,
                gap,
                1.0,
                max_move,
                &mut touches,
            );
            for i in 0..self.pos.len() {
                if self.inv_mass[i] != 0.0 {
                    self.vel[i] = (self.pos[i] - self.prev[i]) / dt;
                }
            }
            self.held.calm(&mut self.vel, &touches, 0.5);
            self.objects.settle(&mut self.vel, dt);
            for l in &self.stretch {
                let (a, b) = (l.a as usize, l.b as usize);
                let (wa, wb) = (self.inv_mass[a], self.inv_mass[b]);
                let w = wa + wb;
                if w == 0.0 {
                    continue;
                }
                let d = self.pos[b] - self.pos[a];
                let len = d.length();
                let n = if len > 1e-9 { d / len } else { continue };
                let closing = (self.vel[b] - self.vel[a]).dot(n) * LINK_DAMPING;
                self.vel[a] += n * (closing * wa / w);
                self.vel[b] -= n * (closing * wb / w);
                if let Some(own) = self.damping.get(a).filter(|d| **d > 0.0) {
                    let apart = (self.vel[b] - self.vel[a]) * *own;
                    self.vel[a] += apart * (wa / w);
                    self.vel[b] -= apart * (wb / w);
                }
            }
            self.held.share_speed(&mut self.vel, &self.inv_mass);
        }
    }

    /// How the cloth hangs, to be stored with the project.
    pub fn drape(&self) -> Drape {
        Drape {
            triangles: self.triangles.len() as u32,
            checksum: self.checksum(),
            positions: self.positions_mm(),
            pose: None,
            sewn: false,
            objects: self.objects.moved(),
        }
    }

    /// Hangs the cloth as it was stored. Returns whether the drape was of this very mesh; if not,
    /// nothing changes.
    pub fn hang(&mut self, drape: &Drape) -> bool {
        if drape.positions.len() != self.pos.len()
            || drape.triangles as usize != self.triangles.len()
            || drape.checksum != self.checksum()
        {
            return false;
        }
        for (p, q) in self.pos.iter_mut().zip(&drape.positions) {
            *p = *q * 0.001;
        }
        self.objects.put(&drape.objects);
        self.freeze();
        self.held.sewing = !drape.sewn && self.seam_gap().1 > SEWN_GAP;
        // It has been simulated: it is not the cloth as it was arranged.
        self.time = FRAME;
        true
    }

    /// FNV-1a over the triangles.
    fn checksum(&self) -> u32 {
        self.triangles
            .iter()
            .flatten()
            .flat_map(|i| i.to_le_bytes())
            .fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
    }

    /// Steps until the cloth is nearly still or `max_frames` have passed. Returns the frames run.
    pub fn settle(&mut self, doc: &Document, body: Option<&BodyGrid>, max_frames: u32) -> u32 {
        let mut calm = 0;
        for frame in 1..=max_frames {
            self.step(doc, body);
            calm = if self.speed < 12.0 { calm + 1 } else { 0 };
            if calm >= 20 {
                return frame;
            }
        }
        max_frames
    }

    /// Takes over the positions and motion of `old`, when it is the same mesh: used when only
    /// the fabrics changed, so the cloth keeps hanging where it was. Returns whether it did.
    pub fn adopt(&mut self, old: &Cloth) -> bool {
        if old.pos.len() == self.pos.len() && old.triangles == self.triangles {
            self.pos.clone_from(&old.pos);
            self.prev.clone_from(&old.prev);
            self.vel.clone_from(&old.vel);
        } else {
            // Strips added, taken away or cut anew: every piece that is still the same keeps its place,
            // and what is new is laid on the pieces as they are now.
            let mut any = false;
            for p in &self.pieces {
                let Some(q) =
                    old.pieces.iter().find(|q| q.pattern == p.pattern && q.point_count == p.point_count)
                else {
                    continue;
                };
                let (to, from) = (p.first_point as usize, q.first_point as usize);
                let n = p.point_count as usize;
                self.pos[to..to + n].copy_from_slice(&old.pos[from..from + n]);
                self.prev[to..to + n].copy_from_slice(&old.prev[from..from + n]);
                self.vel[to..to + n].copy_from_slice(&old.vel[from..from + n]);
                any = true;
            }
            if !any {
                return false;
            }
            let fresh: Vec<strips::Strip> = self
                .strips
                .iter()
                .filter(|s| !old.strips.iter().any(|o| strips::alike(o, s)))
                .cloned()
                .collect();
            for s in &fresh {
                strips::place(self, s);
            }
        }
        self.held.sewing = old.held.sewing;
        self.repackshot = None;
        self.objects.adopt(&old.objects);
        self.time = old.time;
        self.speed = old.speed;
        true
    }

    /// Lays binding and piping again on their pieces as they are now, still: those named, or all of
    /// them. Says how many.
    pub fn lay_strips(&mut self, ids: &[Id]) -> usize {
        let chosen: Vec<strips::Strip> =
            self.strips.iter().filter(|s| ids.is_empty() || ids.contains(&s.id)).cloned().collect();
        for s in &chosen {
            strips::place(self, s);
        }
        self.repackshot = None;
        chosen.len()
    }

    /// Which binding and piping are strips of this cloth.
    pub fn strip_ids(&self) -> Vec<Id> {
        self.strips.iter().map(|s| s.id).collect()
    }

    /// How many links the tapes of the garment add. Looma's simulator only.
    pub fn tape_links(&self) -> usize {
        self.tapes.len()
    }

    /// Gives a piece the shape it has now: the length each of its links is at becomes the length it
    /// keeps, links from each of its points to three others across the piece hold the shape from
    /// folding the other way, and how little all of them give falls with `strength` (0 to 100).
    /// Returns whether the piece is of this cloth. Looma's simulator only.
    pub fn solidify(&mut self, pattern: Id, strength: f32) -> bool {
        let Some(piece) = self.pieces.iter().find(|p| p.pattern == pattern) else {
            return false;
        };
        let (first, count) = (piece.first_point, piece.point_count);
        let strength = strength.clamp(0.0, 100.0);
        let give = 10f32.powf(-5.0 * strength / 100.0);
        let within = |i: u32| (first..first + count).contains(&i);
        let now = &self.pos;
        let redo = |links: &mut Vec<Link>| {
            for l in links.iter_mut().filter(|l| within(l.a) && within(l.b)) {
                l.rest = now[l.a as usize].distance(now[l.b as usize]);
                l.compliance *= give;
            }
        };
        redo(&mut self.stretch);
        redo(&mut self.bend);
        // Across the piece: to the points a third, a fifth and a seventh of the way on in its order,
        // which lie far apart and not on one line, whatever the shape.
        self.kept.retain(|l| !within(l.a));
        if count > 3 {
            let compliance = stretch_compliance(strength);
            for k in 0..count {
                for stride in [count / 3, count / 5 + 1, count / 7 + 2] {
                    let (a, b) = (first + k, first + (k + stride) % count);
                    if a != b {
                        let rest = now[a as usize].distance(now[b as usize]);
                        self.kept.push(Link { a, b, rest, compliance });
                    }
                }
            }
        }
        self.repackshot = None;
        true
    }

    /// Takes the cloth along with a body that has moved or changed its shape, as skin carries what lies
    /// on it: each point goes where the skin it faces went, the less the further it is from it. Its own
    /// speed stays. Both bodies are the same mesh.
    pub fn carry(&mut self, from: &Surface, to: &Surface) {
        /// Cloth this near (millimetres) goes all the way with the skin; beyond `FAR` not at all.
        const NEAR: f32 = 35.0;
        const FAR: f32 = 150.0;
        const CELL: f32 = 50.0;
        if from.positions.len() != to.positions.len() || from.positions.is_empty() {
            return;
        }
        // The skin's points by the cell of a grid they are in.
        let (lo, hi) = from.bounds();
        let n = [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z].map(|s| (s / CELL) as usize + 1);
        let cell = |p: Vec3| {
            let q = (p - lo) / CELL;
            [q.x.floor() as i32, q.y.floor() as i32, q.z.floor() as i32]
        };
        let slot = |c: [i32; 3]| c[0] as usize + n[0] * (c[1] as usize + n[1] * c[2] as usize);
        let mut first = vec![0u32; n[0] * n[1] * n[2] + 1];
        let of: Vec<usize> = from.positions.iter().map(|&p| slot(cell(p))).collect();
        of.iter().for_each(|&c| first[c + 1] += 1);
        (1..first.len()).for_each(|c| first[c] += first[c - 1]);
        let mut next = first.clone();
        let mut sorted = vec![0u32; of.len()];
        for (i, &c) in of.iter().enumerate() {
            sorted[next[c] as usize] = i as u32;
            next[c] += 1;
        }
        let normals = self.normals();
        for (p, out) in self.pos.iter_mut().zip(&normals) {
            let mm = *p * 1000.0;
            let c = cell(mm);
            // Skin that faces the way the cloth does: the inside of a sleeve belongs to the arm, however
            // near the side of the trunk is.
            let mut best: Option<(f32, usize)> = None;
            for reach in [1i32, 3] {
                for z in (c[2] - reach).max(0)..=(c[2] + reach).min(n[2] as i32 - 1) {
                    for y in (c[1] - reach).max(0)..=(c[1] + reach).min(n[1] as i32 - 1) {
                        for x in (c[0] - reach).max(0)..=(c[0] + reach).min(n[0] as i32 - 1) {
                            let s = slot([x, y, z]);
                            for &i in &sorted[first[s] as usize..first[s + 1] as usize] {
                                let i = i as usize;
                                let d = from.positions[i].distance(mm);
                                if best.is_none_or(|b| d < b.0) && from.normals[i].dot(*out) > 0.1 {
                                    best = Some((d, i));
                                }
                            }
                        }
                    }
                }
                if best.is_some_and(|b| b.0 <= reach as f32 * CELL) {
                    break;
                }
            }
            let Some((d, i)) = best.filter(|b| b.0 < FAR) else { continue };
            let height = (mm - from.positions[i]).dot(from.normals[i]);
            let moved = to.positions[i] - from.positions[i]
                + (to.normals[i] - from.normals[i]) * height.clamp(-NEAR, NEAR);
            *p += moved * (0.001 * ((FAR - d) / (FAR - NEAR)).min(1.0));
        }
        self.prev.clone_from(&self.pos);
        self.repackshot = None;
    }

    /// Stops all motion without moving anything.
    pub fn freeze(&mut self) {
        for v in self.vel.iter_mut() {
            *v = Vec3::ZERO;
        }
        self.prev.clone_from(&self.pos);
        self.repackshot = None;
        self.speed = 0.0;
    }

    /// Whether every position is a real number: false means the simulation blew up.
    pub fn is_sound(&self) -> bool {
        self.objects.is_sound() && self.pos.iter().all(|p| p.is_finite())
    }
}

/// Where a point of a polyline's plane lies along it, as a share of its length.
fn share_on_line(line: &[Vec2], p: Vec2) -> f32 {
    let total = geom::polyline_length(line);
    let mut walked = 0.0;
    let mut best = (f32::INFINITY, 0.0);
    for s in line.windows(2) {
        let (close, t) = geom::closest_on_segment(p, s[0], s[1]);
        let d = close.distance(p);
        if d < best.0 {
            best = (d, walked + t * s[0].distance(s[1]));
        }
        walked += s[0].distance(s[1]);
    }
    best.1 / total.max(1e-3)
}

/// One pass over the links, in list order or backwards. `lambda` carries each link's accumulated
/// multiplier through the passes of one step, which is what makes a link's softness independent
/// of how many passes are run (extended position-based dynamics).
fn solve_links(
    pos: &mut [Vec3],
    inv_mass: &[f32],
    links: &[Link],
    lambda: &mut [f32],
    inv_dt2: f32,
    backwards: bool,
) {
    let n = links.len();
    for k in 0..n {
        let i = if backwards { n - 1 - k } else { k };
        let l = &links[i];
        let (a, b) = (l.a as usize, l.b as usize);
        let (wa, wb) = (inv_mass[a], inv_mass[b]);
        let w = wa + wb;
        if w == 0.0 {
            continue;
        }
        let d = pos[b] - pos[a];
        let len = d.length();
        if len < 1e-9 {
            continue;
        }
        let compliance = if len < l.rest * (1.0 - l.buckle) { l.buckled } else { l.compliance };
        let soft = compliance * inv_dt2;
        let step = (-(len - l.rest) - soft * lambda[i]) / (w + soft);
        lambda[i] += step;
        let push = d * (step / len);
        pos[a] -= push * wa;
        pos[b] += push * wb;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::doc::{rectangle_points, Avatar, Body, Pattern, Placement, Point, Seam};

    fn add(doc: &mut Document, name: &str, w: f32, h: f32, placement: Placement) -> Id {
        let points = rectangle_points(w, h)
            .into_iter()
            .map(|p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
            .collect();
        let id = doc.new_id();
        let fabric = doc.fabrics[0].id;
        doc.patterns.push(Pattern {
            id,
            name: name.into(),
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric,
            placement,
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: cc_core::doc::Cutting::default(),
            inner: Vec::new(),
        });
        id
    }

    #[test]
    fn a_sheet_falls_and_rests_on_the_floor() {
        let mut doc = Document::new();
        doc.sim.particle_distance = 30.0;
        // Lying flat, half a metre up.
        add(
            &mut doc,
            "Sheet",
            300.0,
            300.0,
            Placement { origin: v3(0.0, 500.0, 0.0), yaw: 0.0, pitch: -90.0, roll: 0.0, radius: 0.0 },
        );
        let mut cloth = Cloth::build(&doc).unwrap();
        let start = cloth.positions_mm();
        assert!(start.iter().all(|p| (p.y - 500.0).abs() < 1e-2), "the sheet starts level");
        // After a tenth of a second it has fallen about g t^2 / 2 = 49 mm, less a little air drag.
        for _ in 0..6 {
            cloth.step(&doc, None);
        }
        let fallen = 500.0 - cloth.positions_mm()[0].y;
        assert!((40.0..52.0).contains(&fallen), "fell {fallen} mm in 0.1 s");
        let frames = cloth.settle(&doc, None, 600);
        assert!(frames < 600, "the sheet never came to rest");
        assert!(cloth.is_sound());
        for p in cloth.positions_mm() {
            assert!((p.y - doc.sim.collision_gap).abs() < 1.0, "a point rests at {} mm", p.y);
        }
        assert!(cloth.mean_strain().abs() < 0.01);
    }

    #[test]
    fn a_seam_closes_and_the_cloth_keeps_its_size() {
        let mut doc = Document::new();
        doc.sim.particle_distance = 25.0;
        doc.sim.gravity = 0.0;
        let a = add(
            &mut doc,
            "Left",
            200.0,
            300.0,
            Placement { origin: v3(-150.0, 1000.0, 0.0), ..Placement::default() },
        );
        let b = add(
            &mut doc,
            "Right",
            200.0,
            300.0,
            Placement { origin: v3(150.0, 1000.0, 0.0), ..Placement::default() },
        );
        // Right edge of the left piece to the left edge of the right piece: they face each other.
        let (ea, eb) = (doc.patterns[0].points[1].id, doc.patterns[1].points[3].id);
        let id = doc.new_id();
        doc.seams.push(Seam::whole(
            id,
            EdgeRef { pattern: a, point: ea },
            EdgeRef { pattern: b, point: eb },
            false,
        ));
        let mut cloth = Cloth::build(&doc).unwrap();
        assert!((cloth.seam_gap().0 - 100.0).abs() < 1e-2, "the pieces start 100 mm apart");
        for _ in 0..240 {
            cloth.step(&doc, None);
        }
        let (mean, max) = cloth.seam_gap();
        assert!(max < 0.5, "seam still open: mean {mean} mm, largest {max} mm");
        assert!(cloth.mean_strain().abs() < 0.005, "strain {}", cloth.mean_strain());
        // Sewn the right way round: the joined cloth is flat, not twisted into a bow.
        let p = cloth.positions_mm();
        let spread = p.iter().map(|q| q.z.abs()).fold(0.0, f32::max);
        assert!(spread < 5.0, "the pieces left their plane by {spread} mm");
    }

    #[test]
    fn cloth_drapes_over_the_body_without_going_through_it() {
        let mut doc = Document::new();
        doc.avatar = Avatar::preset(Body::Female);
        doc.sim.particle_distance = 28.0;
        // A handkerchief dropped flat onto the crown of the head.
        add(
            &mut doc,
            "Kerchief",
            420.0,
            420.0,
            Placement { origin: v3(0.0, 1720.0, 20.0), yaw: 0.0, pitch: -90.0, roll: 0.0, radius: 0.0 },
        );
        let body = crate::body::BodyModel::build(&doc.avatar, 14.0).grid;
        let mut cloth = Cloth::build(&doc).unwrap();
        for _ in 0..150 {
            cloth.step(&doc, Some(&body));
        }
        assert!(cloth.is_sound());
        let p = cloth.positions_mm();
        let lowest = p.iter().map(|q| q.y).fold(f32::INFINITY, f32::min);
        let highest = p.iter().map(|q| q.y).fold(0.0, f32::max);
        assert!(
            (1675.0..1700.0).contains(&highest),
            "the cloth should rest on the crown at 1680 (highest point {highest})"
        );
        assert!(lowest < 1560.0, "the cloth did not hang down (lowest point {lowest})");
        let deepest = p.iter().map(|&q| body.distance(q)).fold(f32::INFINITY, f32::min);
        assert!(deepest > -4.0, "a point is {} mm inside the body", -deepest);
    }

    #[test]
    fn cloth_is_picked_by_a_ray_and_follows_the_hand() {
        let mut doc = Document::new();
        doc.sim.particle_distance = 30.0;
        doc.sim.gravity = 0.0;
        // A sheet facing the viewer, a metre up.
        add(
            &mut doc,
            "Sheet",
            300.0,
            300.0,
            Placement { origin: v3(0.0, 1000.0, 0.0), ..Placement::default() },
        );
        let mut cloth = Cloth::build(&doc).unwrap();
        // A ray from in front, aimed a little right of its middle.
        let (point, hit, piece) =
            cloth.pick(v3(40.0, 1010.0, 2000.0), v3(0.0, 0.0, -1.0)).expect("the ray meets the sheet");
        assert_eq!(piece, 0);
        assert!((hit - v3(40.0, 1010.0, 0.0)).length() < 1e-2, "{hit:?}");
        assert!(cloth.positions_mm()[point as usize].distance(hit) < 30.0);
        assert!(
            cloth.pick(v3(400.0, 1010.0, 2000.0), v3(0.0, 0.0, -1.0)).is_none(),
            "a ray beside the sheet misses it"
        );
        assert!(
            cloth.pick(v3(40.0, 1010.0, 2000.0), v3(0.0, 0.0, 1.0)).is_none(),
            "a ray pointing away misses it"
        );
        // Held and pulled towards the viewer, the point comes along and brings the sheet with it.
        let start = cloth.positions_mm()[point as usize];
        cloth.grab(point, 60.0);
        assert!(cloth.is_held());
        cloth.drag(start + v3(0.0, 0.0, 200.0));
        for _ in 0..90 {
            cloth.step(&doc, None);
        }
        let p = cloth.positions_mm();
        assert!(
            (p[point as usize].z - 200.0).abs() < 15.0,
            "the held point is at z = {}",
            p[point as usize].z
        );
        let nearest = p.iter().map(|q| q.z).fold(f32::INFINITY, f32::min);
        assert!(nearest > 80.0, "the far corner stayed behind at z = {nearest}");
        assert!(
            cloth.mean_strain().abs() < 0.03,
            "pulling must not stretch the sheet: {}",
            cloth.mean_strain()
        );
        cloth.release();
        assert!(!cloth.is_held());
    }

    #[test]
    fn the_same_garment_drapes_the_same_way_twice() {
        let mut doc = Document::new();
        doc.sim.particle_distance = 40.0;
        add(
            &mut doc,
            "Sheet",
            300.0,
            200.0,
            Placement { origin: v3(0.0, 300.0, 0.0), yaw: 20.0, pitch: -60.0, roll: 5.0, radius: 0.0 },
        );
        let run = || {
            let mut cloth = Cloth::build(&doc).unwrap();
            for _ in 0..90 {
                cloth.step(&doc, None);
            }
            cloth.positions_mm()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn softer_fabric_stretches_more_under_its_own_weight() {
        let hang = |stretch: f32| {
            let mut doc = Document::new();
            doc.sim.particle_distance = 25.0;
            doc.fabrics[0].stretch_weft = stretch;
            doc.fabrics[0].stretch_warp = stretch;
            doc.fabrics[0].shear = stretch;
            doc.fabrics[0].weight = 400.0;
            add(
                &mut doc,
                "Strip",
                100.0,
                600.0,
                Placement { origin: v3(0.0, 1000.0, 0.0), ..Placement::default() },
            );
            let mut cloth = Cloth::build(&doc).unwrap();
            // Pin the top row: points at the very top of the strip get infinite mass.
            for i in 0..cloth.point_count() {
                if cloth.flat[i].y > 299.0 {
                    cloth.inv_mass[i] = 0.0;
                }
            }
            for _ in 0..300 {
                cloth.step(&doc, None);
            }
            1300.0 - cloth.positions_mm().iter().map(|p| p.y).fold(f32::INFINITY, f32::min)
        };
        let (stiff, soft) = (hang(95.0), hang(5.0));
        assert!((stiff - 600.0).abs() < 10.0, "stiff cloth hangs {stiff} mm long");
        assert!(soft > stiff + 8.0, "soft cloth ({soft} mm) should hang longer than stiff ({stiff} mm)");
    }

    /// A strip held by one end, lying level at first; how far its free end is down after so many frames, and
    /// the fastest the end moved in the last of them (millimetres per second).
    fn shelf(edit: impl Fn(&mut Document), held: f32, frames: u32) -> (f32, f32) {
        let mut doc = Document::new();
        doc.sim.particle_distance = 20.0;
        doc.sim.air_damping = 0.0;
        let at = level(1000.0);
        add(&mut doc, "Strip", 100.0, 400.0, at);
        edit(&mut doc);
        let mut cloth = Cloth::build(&doc).unwrap();
        for i in 0..cloth.point_count() {
            if cloth.flat[i].y > held {
                cloth.inv_mass[i] = 0.0;
            }
        }
        let mut fast = 0.0f32;
        for frame in 0..frames {
            cloth.step(&doc, None);
            if frame + 30 > frames {
                fast = fast.max(cloth.speed);
            }
        }
        (1000.0 - cloth.positions_mm().iter().map(|p| p.y).fold(f32::INFINITY, f32::min), fast)
    }

    #[test]
    fn a_fabric_bends_on_the_bias_as_it_is_told_and_loses_its_swing_to_itself() {
        // Cut on the bias, stiff threads do not help when the bias itself is soft.
        let down = |bias: Option<f32>, grain: f32| {
            let edit = |d: &mut Document| {
                (d.fabrics[0].bend_weft, d.fabrics[0].bend_warp, d.fabrics[0].bend_bias) =
                    (100.0, 100.0, bias);
                d.fabrics[0].weight = 30.0;
                d.fabrics[0].damping = 60.0;
                d.patterns[0].cutting.grain = grain;
            };
            shelf(edit, -100.0, 240).0
        };
        let (as_threads, soft) = (down(None, 45.0), down(Some(0.0), 45.0));
        assert!(soft > as_threads * 1.1, "{as_threads} {soft}");
        // Along the threads there are still links on the bias, but most of it holds.
        assert!(down(Some(0.0), 0.0) < soft, "{soft}");
        let swing = |damping: f32| shelf(|d| d.fabrics[0].damping = damping, 170.0, 240).1;
        let (free, held) = (swing(0.0), swing(100.0));
        assert!(held < free * 0.7, "{free} {held}");
    }

    #[test]
    fn a_fold_that_buckles_gives_way() {
        // A stiff strip held at one end; how far down its free end hangs.
        let down = |ratio: f32, share: f32, bias: Option<f32>, grain: f32| {
            let edit = |d: &mut Document| {
                let f = &mut d.fabrics[0];
                (f.bend_weft, f.bend_warp, f.weight, f.damping) = (80.0, 80.0, 30.0, 60.0);
                (f.buckle_ratio, f.buckle_weft, f.buckle_warp, f.buckle_ratio_bias) =
                    (ratio, share, share, bias);
                d.patterns[0].cutting.grain = grain;
            };
            shelf(edit, -170.0, 240).0
        };
        let stiff = down(0.0, 50.0, None, 0.0);
        // Giving way at once to a twentieth of its stiffness, it hangs much lower.
        let soft = down(100.0, 5.0, None, 0.0);
        assert!(soft > stiff * 1.15, "{stiff} {soft}");
        // All of its stiffness kept where it gives way is no buckling at all.
        assert!((down(100.0, 100.0, None, 0.0) - stiff).abs() < stiff * 0.02);
        // Giving way later, it gives way less.
        let later = down(90.0, 5.0, None, 0.0);
        assert!(later > stiff && later < soft, "{stiff} {later} {soft}");
        // A ratio of its own on the bias: cut on the bias, the strip keeps its fold when the bias does not buckle.
        let biased = down(100.0, 5.0, Some(0.0), 45.0);
        assert!(biased < down(100.0, 5.0, None, 45.0) * 0.95, "{biased}");
    }

    fn level(height: f32) -> Placement {
        Placement { origin: v3(0.0, height, 0.0), yaw: 0.0, pitch: -90.0, roll: 0.0, radius: 0.0 }
    }

    #[test]
    fn two_sheets_stack_instead_of_falling_through_each_other() {
        for solver in [Solver::Looma, Solver::Repackshot] {
            let height = |self_collision: bool| {
                let mut doc = Document::new();
                doc.sim.particle_distance = 25.0;
                doc.sim.solver = solver;
                doc.sim.self_collision = self_collision;
                add(&mut doc, "Under", 300.0, 300.0, level(30.0));
                add(&mut doc, "Over", 200.0, 200.0, level(80.0));
                let mut cloth = Cloth::build(&doc).unwrap();
                for _ in 0..240 {
                    cloth.step(&doc, None);
                }
                assert!(cloth.is_sound());
                let over = cloth.pieces[1].clone();
                let p = cloth.positions_mm();
                let on = &p[over.first_point as usize..(over.first_point + over.point_count) as usize];
                on.iter().map(|q| q.y).sum::<f32>() / on.len() as f32 - doc.sim.collision_gap
            };
            let (kept, lost) = (height(true), height(false));
            assert!(kept > 1.0, "{solver:?}: the upper sheet rests {kept} mm above the lower one's height");
            assert!(lost < 0.5, "{solver:?}: without collision they are one: {lost} mm");
        }
    }

    #[test]
    fn a_higher_layer_ends_up_outside() {
        for solver in [Solver::Looma, Solver::Repackshot] {
            let mut doc = Document::new();
            doc.sim.particle_distance = 25.0;
            doc.sim.solver = solver;
            doc.sim.gravity = 0.0;
            // Two sheets facing up, the one that should be outside starting 8 mm below the other.
            add(&mut doc, "Inner", 200.0, 200.0, level(500.0));
            add(&mut doc, "Outer", 200.0, 200.0, level(492.0));
            doc.patterns[1].layer = 1;
            let mut cloth = Cloth::build(&doc).unwrap();
            for _ in 0..120 {
                cloth.step(&doc, None);
            }
            let p = cloth.positions_mm();
            let mean = |k: usize| {
                let r = cloth.pieces[k].first_point as usize
                    ..(cloth.pieces[k].first_point + cloth.pieces[k].point_count) as usize;
                p[r.clone()].iter().map(|q| q.y).sum::<f32>() / r.len() as f32
            };
            assert!(mean(1) > mean(0) + 0.8, "{solver:?}: outer at {} and inner at {}", mean(1), mean(0));
        }
    }

    /// Two sheets of 300 and 200 mm without gravity, the second on layer 1 and `apart` mm in front of
    /// the first. The fastest any point went (mm/s), after that many frames, and the cloth.
    fn layers_that_touch(solver: Solver, apart: f32, frames: u32) -> (f32, Cloth) {
        let mut doc = Document::new();
        doc.sim.solver = solver;
        doc.sim.gravity = 0.0;
        add(&mut doc, "Inner", 300.0, 300.0, level(500.0));
        add(&mut doc, "Outer", 200.0, 200.0, level(500.0 + apart));
        doc.patterns[1].layer = 1;
        let mut cloth = Cloth::build(&doc).unwrap();
        let mut fastest = 0.0f32;
        let mut was = cloth.positions_mm();
        for _ in 0..frames {
            cloth.step(&doc, None);
            let now = cloth.positions_mm();
            fastest = now.iter().zip(&was).map(|(p, q)| p.distance(*q) / FRAME).fold(fastest, f32::max);
            was = now;
        }
        (fastest, cloth)
    }

    #[test]
    fn layers_that_touch_are_put_right_not_thrown() {
        for solver in [Solver::Looma, Solver::Repackshot] {
            // Nearly touching, in the same place, and each on the other's wrong side.
            for (apart, bound) in [(0.5, 120.0), (0.0, 150.0), (-2.0, 300.0), (-8.0, 700.0)] {
                let (fastest, cloth) = layers_that_touch(solver, apart, 90);
                let p = cloth.positions_mm();
                assert!(fastest < bound, "{solver:?}, {apart} mm apart: {fastest} mm/s");
                // Every point of the outer one that is over the inner is outside it.
                let normals = cloth.normals();
                let (inner, outer) = (&cloth.pieces[0], &cloth.pieces[1]);
                for i in outer.first_point as usize..(outer.first_point + outer.point_count) as usize {
                    let near = (inner.first_point as usize..inner.point_count as usize)
                        .min_by(|&a, &b| p[a].distance(p[i]).total_cmp(&p[b].distance(p[i])))
                        .unwrap();
                    let off = (p[i] - p[near]).dot(normals[near]);
                    assert!(off > -1.0, "{solver:?}, {apart} mm apart: a point {off} mm inside");
                }
            }
        }
    }

    #[test]
    fn cloth_that_nothing_pulls_stays_where_it_is() {
        // Rounding from one unit to the other at every substep used to carry it off.
        for solver in [Solver::Looma, Solver::Repackshot] {
            let mut doc = Document::new();
            doc.sim.solver = solver;
            doc.sim.gravity = 0.0;
            add(&mut doc, "Sheet", 200.0, 200.0, level(500.0));
            let mut cloth = Cloth::build(&doc).unwrap();
            let start = cloth.positions_mm();
            (0..240).for_each(|_| cloth.step(&doc, None));
            let off =
                cloth.positions_mm().iter().zip(&start).map(|(p, q)| p.distance(*q)).fold(0.0, f32::max);
            assert!(off < 1.0, "{solver:?}: it went {off} mm");
        }
    }

    #[test]
    fn a_pocket_hangs_from_its_tacks_on_either_side() {
        for solver in [Solver::Looma, Solver::Repackshot] {
            for (apart, spacing) in [(2.0, 18.0), (-4.0, 18.0), (2.0, 12.0), (-4.0, 12.0)] {
                let mut doc = Document::new();
                doc.sim.solver = solver;
                doc.sim.particle_distance = spacing;
                let at = |z: f32| Placement { origin: v3(0.0, 1000.0, z), ..Placement::default() };
                let panel = add(&mut doc, "Panel", 240.0, 260.0, at(0.0));
                let pocket = add(&mut doc, "Pocket", 150.0, 150.0, at(apart));
                doc.patterns[1].layer = 1;
                for x in [-120.0f32, -60.0, 0.0, 60.0, 120.0] {
                    let id = doc.new_id();
                    let (at, to) = (cc_core::math::v2(x, 130.0), v3(x, 1130.0, 0.0));
                    doc.pins.push(cc_core::doc::Pin { id, pattern: panel, at, to });
                }
                for x in [-75.0f32, 0.0, 75.0] {
                    let (id, at) = (doc.new_id(), cc_core::math::v2(x, 75.0));
                    let to = TackEnd::Cloth { pattern: panel, at };
                    doc.tacks.push(cc_core::doc::Tack {
                        id,
                        pattern: pocket,
                        at,
                        to,
                        thread: 0.0,
                        line: None,
                    });
                }
                let mut cloth = Cloth::build(&doc).unwrap();
                (0..75).for_each(|_| cloth.step(&doc, None));
                let of = |id| cloth.point_at(id, cc_core::math::v2(0.0, 75.0)).unwrap();
                let apart_now = of(pocket).distance(of(panel));
                assert!(apart_now < 20.0, "{solver:?} {apart} {spacing}: {apart_now} mm from its tack");
            }
        }
    }

    #[test]
    fn repackshots_simulator_sews_and_hangs_a_garment_too() {
        let mut doc = Document::new();
        doc.sim.particle_distance = 30.0;
        doc.sim.gravity = 0.0;
        doc.sim.solver = Solver::Repackshot;
        let at = |x: f32| Placement { origin: v3(x, 1000.0, 0.0), ..Placement::default() };
        let a = add(&mut doc, "Left", 200.0, 300.0, at(-150.0));
        let b = add(&mut doc, "Right", 200.0, 300.0, at(150.0));
        let (ea, eb) = (doc.patterns[0].points[1].id, doc.patterns[1].points[3].id);
        let id = doc.new_id();
        let edge = |pattern, point| EdgeRef { pattern, point };
        doc.seams.push(Seam::whole(id, edge(a, ea), edge(b, eb), false));
        let mut cloth = Cloth::build(&doc).unwrap();
        for _ in 0..240 {
            cloth.step(&doc, None);
        }
        assert!(!cloth.is_sewing());
        let (mean, max) = cloth.seam_gap();
        assert!(max < 1.0, "seam still open: mean {mean} mm, largest {max} mm");
        assert!(cloth.mean_strain().abs() < 0.01, "strain {}", cloth.mean_strain());
    }

    #[test]
    fn a_pin_holds_and_a_frozen_piece_stays() {
        for solver in [Solver::Looma, Solver::Repackshot] {
            let mut doc = Document::new();
            doc.sim.particle_distance = 25.0;
            doc.sim.solver = solver;
            let at = |x: f32| Placement { origin: v3(x, 1000.0, 0.0), ..Placement::default() };
            let held = add(&mut doc, "Held", 200.0, 200.0, at(0.0));
            add(&mut doc, "Frozen", 200.0, 200.0, at(500.0));
            doc.patterns[1].frozen = true;
            let id = doc.new_id();
            doc.pins.push(cc_core::doc::Pin {
                id,
                pattern: held,
                at: cc_core::math::v2(-100.0, 100.0),
                to: v3(-100.0, 1200.0, 0.0),
            });
            let mut cloth = Cloth::build(&doc).unwrap();
            let start = cloth.positions_mm();
            for _ in 0..120 {
                cloth.step(&doc, None);
            }
            let p = cloth.positions_mm();
            let frozen = cloth.pieces[1].first_point as usize;
            assert!(p[frozen..].iter().zip(&start[frozen..]).all(|(a, b)| a.distance(*b) < 0.01));
            let top = p[..frozen].iter().map(|q| q.y).fold(0.0, f32::max);
            assert!((top - 1200.0).abs() < 1.0, "{solver:?}: the pinned corner is at {top} mm");
            let lowest = p[..frozen].iter().map(|q| q.y).fold(f32::INFINITY, f32::min);
            assert!(lowest > 850.0, "{solver:?}: the rest hangs from the pin, its lowest at {lowest} mm");
        }
    }

    fn out_of(p: Vec3) -> rt_cloth::math::Vec3 {
        rt_cloth::math::Vec3::new(p.x, p.y, p.z)
    }

    #[test]
    fn cloth_folds_along_its_lines_and_seams_to_the_side_asked() {
        for solver in [Solver::Looma, Solver::Repackshot] {
            for (fold, toward) in [(90.0, -1.0f32), (270.0, 1.0)] {
                for sewn in [false, true] {
                    let mut doc = Document::new();
                    doc.sim.particle_distance = 20.0;
                    doc.sim.solver = solver;
                    doc.sim.gravity = 0.0;
                    let at = |x: f32| Placement { origin: v3(x, 1000.0, 0.0), ..Placement::default() };
                    if sewn {
                        let a = add(&mut doc, "Left", 100.0, 200.0, at(-51.0));
                        let b = add(&mut doc, "Right", 100.0, 200.0, at(51.0));
                        let edge = |doc: &Document, i: usize, pattern| EdgeRef {
                            pattern,
                            point: doc.patterns[i].points[if i == 0 { 1 } else { 3 }].id,
                        };
                        let (ea, eb, id) = (edge(&doc, 0, a), edge(&doc, 1, b), doc.new_id());
                        doc.seams.push(Seam { fold, fold_strength: 80.0, ..Seam::whole(id, ea, eb, false) });
                    } else {
                        add(&mut doc, "Sheet", 200.0, 200.0, at(0.0));
                        let mut point = |y: f32| Point {
                            id: doc.new_id(),
                            p: cc_core::math::v2(0.0, y),
                            curve: Vec::new(),
                            bezier: false,
                        };
                        let points = vec![point(-100.0), point(100.0)];
                        let line = cc_core::doc::Inner::new(doc.new_id(), points, false);
                        doc.patterns[0].inner =
                            vec![cc_core::doc::Inner { fold, fold_strength: 80.0, ..line }];
                    }
                    let mut cloth = Cloth::build(&doc).unwrap();
                    assert!(!cloth.held.folds.is_empty());
                    for _ in 0..240 {
                        cloth.step(&doc, None);
                    }
                    let p = cloth.positions_mm();
                    // The creases themselves keep the angle exactly; the flaps, soft, about it.
                    for f in &cloth.held.folds {
                        let x = f.x.map(|i| out_of(p[i as usize]));
                        let theta = rt_cloth::phys::cloth::dihedral(x[0], x[1], x[2], x[3]).0.to_degrees();
                        assert!((theta - (180.0 - fold)).abs() < 8.0, "{solver:?} sewn {sewn}: {theta}");
                    }
                    let table = |i: usize| {
                        cloth.flat[i].x
                            + if sewn && i as u32 >= cloth.pieces[0].point_count {
                                50.0
                            } else if sewn {
                                -50.0
                            } else {
                                0.0
                            }
                    };
                    let mean = |want: f32| {
                        let on: Vec<Vec3> =
                            (0..p.len()).filter(|&i| (table(i) - want).abs() < 1.0).map(|i| p[i]).collect();
                        on.iter().fold(Vec3::ZERO, |s, &q| s + q) * (1.0 / on.len() as f32)
                    };
                    let (l, m, r) = (mean(-100.0), mean(0.0), mean(100.0));
                    let angle =
                        (l - m).normalized().dot((r - m).normalized()).clamp(-1.0, 1.0).acos().to_degrees();
                    assert!((angle - 90.0).abs() < 35.0, "{solver:?} sewn {sewn}: folded to {angle}");
                    assert!(((l + r) * 0.5 - m).z * toward > 40.0, "{solver:?} sewn {sewn}: the wrong side");
                }
            }
        }
    }

    #[test]
    fn an_elastic_draws_its_edge_in() {
        for solver in [Solver::Looma, Solver::Repackshot] {
            let mut doc = Document::new();
            doc.sim.particle_distance = 20.0;
            doc.sim.solver = solver;
            doc.sim.gravity = 0.0;
            // Curved, as it is worn: a perfectly flat sheet in empty space has no side to gather to.
            let at = Placement { origin: v3(0.0, 1000.0, 0.0), radius: 80.0, ..Placement::default() };
            let pattern = add(&mut doc, "Cuff", 300.0, 200.0, at);
            let point = doc.patterns[0].points[0].id;
            let id = doc.new_id();
            let edge = EdgeRef { pattern, point };
            doc.elastics.push(cc_core::doc::Elastic { id, edge, ratio: 0.6, strength: 80.0 });
            let mut cloth = Cloth::build(&doc).unwrap();
            for _ in 0..180 {
                cloth.step(&doc, None);
            }
            let length: f32 = cloth
                .elastic
                .iter()
                .map(|l| cloth.pos[l.a as usize].distance(cloth.pos[l.b as usize]) * 1000.0)
                .sum();
            assert!((170.0..260.0).contains(&length), "{solver:?}: the 300 mm edge is {length} mm long");
        }
    }

    #[test]
    fn a_stored_drape_hangs_again_exactly_and_only_on_its_own_mesh() {
        let mut doc = Document::new();
        doc.sim.particle_distance = 30.0;
        add(&mut doc, "Sheet", 300.0, 200.0, level(200.0));
        let mut cloth = Cloth::build(&doc).unwrap();
        for _ in 0..40 {
            cloth.step(&doc, None);
        }
        let drape = cloth.drape();
        let mut again = Cloth::build(&doc).unwrap();
        assert!(again.hang(&drape));
        for (a, b) in again.positions_mm().iter().zip(&drape.positions) {
            assert!(a.distance(*b) < 1e-3);
        }
        doc.sim.particle_distance = 40.0;
        assert!(!Cloth::build(&doc).unwrap().hang(&drape));
    }

    /// The weight of the cloth, in grams.
    fn grams(cloth: &Cloth) -> f32 {
        cloth.inv_mass.iter().filter(|&&w| w > 0.0).map(|w| 1000.0 / w).sum()
    }

    /// A strip of soft, heavy cloth hung by its top edge, with something done to it: how long it hangs
    /// after three seconds, in millimetres.
    fn hung(edit: impl Fn(&mut Document)) -> f32 {
        let cloth = hanging(edit);
        1300.0 - cloth.positions_mm().iter().map(|p| p.y).fold(f32::INFINITY, f32::min)
    }

    fn hanging(edit: impl Fn(&mut Document)) -> Cloth {
        let mut doc = Document::new();
        doc.sim.particle_distance = 25.0;
        let f = &mut doc.fabrics[0];
        (f.stretch_weft, f.stretch_warp, f.shear, f.weight) = (5.0, 5.0, 5.0, 400.0);
        add(
            &mut doc,
            "Strip",
            100.0,
            600.0,
            Placement { origin: v3(0.0, 1000.0, 0.0), ..Placement::default() },
        );
        edit(&mut doc);
        let mut cloth = Cloth::build(&doc).unwrap();
        for i in 0..cloth.point_count() {
            if cloth.flat[i].y > 299.0 {
                cloth.inv_mass[i] = 0.0;
            }
        }
        for _ in 0..180 {
            cloth.step(&doc, None);
        }
        cloth
    }

    fn bond(d: &mut Document, shape: Option<Id>, preset: cc_core::details::BondPreset) {
        let mut b = cc_core::details::Bond {
            pattern: d.patterns[0].id,
            shape,
            preset,
            weight: 0.0,
            stretch: 0.0,
            bend: 0.0,
        };
        b.take_preset(preset);
        d.details.bonds.push(b);
    }

    #[test]
    fn a_bonded_piece_weighs_its_interlining_and_stretches_and_bends_less() {
        use cc_core::details::BondPreset;
        let built = |edit: &dyn Fn(&mut Document)| {
            let mut doc = Document::new();
            doc.sim.particle_distance = 20.0;
            add(&mut doc, "Strip", 100.0, 400.0, level(1000.0));
            edit(&mut doc);
            Cloth::build(&doc).unwrap()
        };
        // The common fusible weighs 47 g/m²: on a strip of 100 by 400 mm, 1.88 g more.
        let plain = built(&|_| ());
        let whole = built(&|d| bond(d, None, BondPreset::Common));
        let more = grams(&whole) - grams(&plain);
        assert!((more - 1.88).abs() < 0.02, "the interlining weighs {more} g");
        // Every link of it resists more: the fusible adds 20 to stretching and 45 to bending.
        let stiffer = |a: &[Link], b: &[Link], by: f32| {
            a.iter().zip(b).all(|(x, y)| (x.a, x.b) == (y.a, y.b) && y.compliance < x.compliance * by)
        };
        assert!(stiffer(&plain.stretch, &whole.stretch, 0.4) && stiffer(&plain.bend, &whole.bend, 0.05));
        // A soft cloth hanging by its top stretches under its weight; bonded, much less, though it
        // weighs more.
        let (free, bonded) = (hung(|_| ()), hung(|d| bond(d, None, BondPreset::PocketBone)));
        assert!(free > 610.0 && bonded < free - 8.0, "bonded, it hangs {bonded} mm; without, {free} mm");
        // On a closed shape inside the piece, only what lies inside it: a square of 60 mm, 0.17 g.
        let square = built(&|d| {
            let pts = rectangle_points(60.0, 60.0)
                .into_iter()
                .map(|p| Point { id: d.new_id(), p, curve: Vec::new(), bezier: false })
                .collect();
            let id = d.new_id();
            d.patterns[0].inner.push(cc_core::doc::Inner::new(id, pts, true));
            bond(d, Some(id), BondPreset::Common);
        });
        let more = grams(&square) - grams(&plain);
        assert!((0.12..0.22).contains(&more), "the bonded square weighs {more} g");
    }

    #[test]
    fn a_taped_edge_keeps_its_length_under_the_weight() {
        // Tape on both long sides of the strip, the edges that run down from where it is held.
        let taped = |d: &mut Document| {
            let pattern = d.patterns[0].id;
            for k in [1, 3] {
                let run = cc_core::trims::Run::edge(pattern, d.patterns[0].points[k].id);
                let id = d.new_id();
                d.details.tapes.push(cc_core::details::SeamTape {
                    id,
                    run,
                    width: 15.0,
                    preset: cc_core::details::TapePreset::Heavy,
                    extend: [cc_core::details::TapeEnd::None; 2],
                });
            }
        };
        let mut doc = Document::new();
        doc.sim.particle_distance = 25.0;
        add(&mut doc, "Strip", 100.0, 600.0, level(1000.0));
        taped(&mut doc);
        let cloth = Cloth::build(&doc).unwrap();
        // Two edges of 600 mm in steps of 25: a link for each step and one across each two.
        assert!((88..100).contains(&cloth.tape_links()), "{} links", cloth.tape_links());
        // Hung, the soft cloth stretches; its taped sides keep the length they were cut to, and so the
        // strip hangs shorter.
        let (free, held) = (hanging(|_| ()), hanging(taped));
        let sides = |c: &Cloth| -> f32 {
            let along = held.tapes.iter().filter(|l| l.rest < 0.03);
            along.map(|l| c.pos[l.a as usize].distance(c.pos[l.b as usize]) * 1000.0).sum()
        };
        let (loose, firm) = (sides(&free), sides(&held));
        assert!(loose > 1215.0, "untaped, the two sides are {loose} mm long");
        assert!(
            firm < 1215.0 && firm < loose - 15.0,
            "taped, the two sides are {firm} mm long; untaped, {loose}"
        );
        let low = |c: &Cloth| 1300.0 - c.positions_mm().iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        assert!(low(&held) < low(&free) - 5.0, "taped, it hangs {}; without, {}", low(&held), low(&free));
    }

    #[test]
    fn a_solidified_piece_keeps_the_shape_it_had() {
        // A strip held by one end droops; then gravity turns upwards. Free, it swings up; solidified, it
        // keeps the droop it had.
        let flipped = |strength: Option<f32>| {
            let mut doc = Document::new();
            doc.sim.particle_distance = 20.0;
            doc.fabrics[0].damping = 60.0;
            let pattern = add(&mut doc, "Strip", 100.0, 200.0, level(1000.0));
            let mut cloth = Cloth::build(&doc).unwrap();
            for i in 0..cloth.point_count() {
                if cloth.flat[i].y > 70.0 {
                    cloth.inv_mass[i] = 0.0;
                }
            }
            for _ in 0..240 {
                cloth.step(&doc, None);
            }
            let low = |c: &Cloth| c.positions_mm().iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
            let drooped = 1000.0 - low(&cloth);
            assert!(drooped > 100.0, "the strip droops only {drooped} mm");
            if let Some(strength) = strength {
                assert!(cloth.solidify(pattern, strength));
            }
            doc.sim.gravity = -doc.sim.gravity;
            for _ in 0..240 {
                cloth.step(&doc, None);
            }
            assert!(cloth.is_sound());
            (drooped, 1000.0 - low(&cloth))
        };
        let (before, free) = flipped(None);
        assert!(free < before * 0.3, "free, the strip still hangs {free} mm down ({before} before)");
        let (before, firm) = flipped(Some(100.0));
        assert!(
            (firm - before).abs() < before * 0.05,
            "solidified, it hangs {firm} mm down ({before} before)"
        );
        let (_, loose) = flipped(Some(0.0));
        assert!(loose < firm, "a weaker hold keeps less of it: {loose} against {firm}");
        let mut doc = Document::new();
        add(&mut doc, "Sheet", 100.0, 100.0, level(1000.0));
        assert!(!Cloth::build(&doc).unwrap().solidify(999, 50.0), "no such piece");
    }
}
