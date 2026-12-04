//! The garment document: everything a project file holds.
//!
//! Lengths are millimetres, angles are degrees. A pattern's outline lives in the pattern's own
//! coordinates (x to the right, y up, seen from the outside of the garment) and is placed twice:
//! on the pattern table (`position`, `rotation`) and in the fitting room (`placement`).

use crate::figure::Figure;
use crate::geom;
use crate::math::{v2, v3, Frame, Vec2, Vec3};
use crate::meshio::TriMesh;
use std::sync::Arc;

/// Identifier of a pattern, point, seam or fabric. Unique within a document, never reused.
pub type Id = u32;

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub name: String,
    pub unit: Unit,
    pub patterns: Vec<Pattern>,
    pub seams: Vec<Seam>,
    pub fabrics: Vec<Fabric>,
    /// Objects made elsewhere and brought in: buttons, zipper pulls, buckles.
    pub props: Vec<Prop>,
    /// Points of the cloth held where they are in the room.
    pub pins: Vec<Pin>,
    /// Elastics sewn along edges.
    pub elastics: Vec<Elastic>,
    pub tacks: Vec<Tack>,
    /// Pairs of pieces that are edited as one.
    pub twins: Vec<Twin>,
    pub trims: crate::trims::Trims,
    /// Painted edges, seam taping, bonded interlining, solidified pieces. See `details`.
    pub details: crate::details::Details,
    pub production: crate::production::Production,
    pub more: crate::more::More,
    /// Pictures, graphics and how the designs of the fabrics lie. See `artwork`.
    pub artwork: crate::artwork::Artwork,
    pub stage: crate::stage::Stage,
    /// The wind that blows on the cloth while it is simulated, one controller at a time.
    pub wind: Vec<crate::wind::Wind>,
    /// What is drawn in three dimensions, how pieces start there, and drafts.
    pub design: crate::design::Design,
    pub avatar: Avatar,
    pub sim: SimSettings,
    /// The next identifier `new_id` hands out.
    pub next_id: Id,
}

/// Two pieces of the same shape, or each the other's mirror image, kept so: what is done to one is
/// done to the other. Their points correspond in order: see `Twin::image`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Twin {
    pub a: Id,
    pub b: Id,
    pub mirrored: bool,
    /// Their seams are kept alike too.
    pub sewing: bool,
}

impl Twin {
    /// The other of the two.
    pub fn other(&self, id: Id) -> Option<Id> {
        match id {
            _ if id == self.a => Some(self.b),
            _ if id == self.b => Some(self.a),
            _ => None,
        }
    }

    /// Where the point `i` of a path of `n` is on the twin's. A shape mirrored runs the other way,
    /// from the same first point; a line keeps its order.
    pub fn image(&self, i: usize, n: usize, closed: bool) -> usize {
        if self.mirrored && closed {
            (n - i) % n
        } else {
            i
        }
    }
}

/// The unit lengths are shown and typed in. The document itself is always millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Mm,
    Cm,
    Inch,
}

impl Unit {
    pub fn key(self) -> &'static str {
        match self {
            Unit::Mm => "mm",
            Unit::Cm => "cm",
            Unit::Inch => "in",
        }
    }

    pub fn from_key(key: &str) -> Option<Unit> {
        match key {
            "mm" => Some(Unit::Mm),
            "cm" => Some(Unit::Cm),
            "in" => Some(Unit::Inch),
            _ => None,
        }
    }

    /// Millimetres in one of this unit.
    pub fn mm(self) -> f32 {
        match self {
            Unit::Mm => 1.0,
            Unit::Cm => 10.0,
            Unit::Inch => 25.4,
        }
    }
}

/// One piece of the garment: a closed outline cut from one fabric.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub id: Id,
    pub name: String,
    /// The outline's corner points, counter-clockwise. Edge `i` runs from point `i` to point
    /// `i + 1` (the last edge closes back to the first point).
    pub points: Vec<Point>,
    /// Where the pattern's origin lies on the pattern table.
    pub position: Vec2,
    /// Rotation on the pattern table, counter-clockwise.
    pub rotation: f32,
    pub fabric: Id,
    pub placement: Placement,
    /// Distance between cloth particles for this pattern; `None` uses the document's default.
    pub particle_distance: Option<f32>,
    /// Which garment layer the piece belongs to: a piece of a higher layer stays outside the ones
    /// below it. Pieces of the same layer only keep out of each other.
    pub layer: i32,
    /// A frozen piece does not move when the garment is draped; the others still rest on it.
    pub frozen: bool,
    pub cutting: Cutting,
    /// Lines and shapes drawn inside the piece.
    pub inner: Vec<Inner>,
}

/// A line or a shape inside a piece: to fold along, to sew to, to cut along, or a hole. Its points
/// are like the outline's, and an edge of it is named, like the outline's, by the point it starts at.
#[derive(Clone, Debug, PartialEq)]
pub struct Inner {
    pub id: Id,
    pub points: Vec<Point>,
    /// A shape comes back to its first point; a line ends at its last, which starts no edge.
    pub closed: bool,
    /// The cloth inside the shape is cut away.
    pub hole: bool,
    /// The angle between the cloth on its two sides, at the back: 180 is flat, less folds away from the
    /// face (a hem), more folds towards it.
    pub fold: f32,
    /// How firmly it keeps that angle, 0 to 100.
    pub fold_strength: f32,
    pub taper: Taper,
    pub locked: bool,
    /// Only drawn: the cloth does not know of it.
    pub guide: bool,
}

impl Inner {
    pub fn new(id: Id, points: Vec<Point>, closed: bool) -> Inner {
        Inner {
            id,
            points,
            closed,
            hole: false,
            fold: 180.0,
            fold_strength: 50.0,
            taper: Taper::Uniform,
            locked: false,
            guide: false,
        }
    }

    /// How many edges it has.
    pub fn edge_count(&self) -> usize {
        if self.closed {
            self.points.len()
        } else {
            self.points.len().saturating_sub(1)
        }
    }

    pub fn edge_polyline(&self, i: usize) -> Vec<Vec2> {
        polyline_between(&self.points[i], &self.points[(i + 1) % self.points.len()])
    }

    /// Makes a shape run counter-clockwise, like an outline. Returns `(old, new)` pairs: the edge that
    /// started at point `old` now starts at `new`, the other way. Empty when nothing changed.
    pub fn make_counter_clockwise(&mut self) -> Vec<(Id, Id)> {
        if !self.closed || geom::signed_area(&self.polyline()) >= 0.0 {
            return Vec::new();
        }
        let n = self.points.len();
        let renamed = (0..n).map(|i| (self.points[i].id, self.points[(i + 1) % n].id)).collect();
        reverse(&mut self.points, true);
        renamed
    }

    /// The whole of it, the first point not repeated at the end of a shape.
    pub fn polyline(&self) -> Vec<Vec2> {
        let mut out = Vec::new();
        for i in 0..self.edge_count() {
            let line = self.edge_polyline(i);
            out.extend_from_slice(&line[..line.len() - 1]);
        }
        if !self.closed {
            out.extend(self.points.last().map(|p| p.p));
        }
        out
    }
}

/// Makes a path run the other way, keeping every edge's shape: what was the edge from one point to
/// the next is now the edge from the next to the one.
pub fn reverse(points: &mut Vec<Point>, closed: bool) {
    let n = points.len();
    let old = std::mem::take(points);
    for k in 0..n {
        // A closed path keeps its first point first; an open one starts at what was its end.
        let i = if closed { (n - k) % n } else { n - 1 - k };
        let starts = closed || i > 0;
        let before = &old[(i + n - 1) % n];
        let mut curve = if starts { before.curve.clone() } else { Vec::new() };
        curve.reverse();
        points.push(Point { id: old[i].id, p: old[i].p, curve, bezier: starts && before.bezier });
    }
}

fn polyline_between(a: &Point, b: &Point) -> Vec<Vec2> {
    if a.bezier {
        geom::bezier_polyline(a.p, &a.curve, b.p)
    } else {
        geom::edge_polyline(a.p, &a.curve, b.p)
    }
}

/// What a piece carries for the cutting table and the sewing room: it does not change its shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Cutting {
    /// A locked piece cannot be picked or changed on the table.
    pub locked: bool,
    /// Degrees from the pattern's y to the fabric's warp, counter-clockwise.
    pub grain: f32,
    /// Times the piece is cut.
    pub count: u32,
    pub role: Role,
    pub stage: Stage,
    pub notches: Vec<Notch>,
    pub notes: Vec<Note>,
    /// The seam allowances, by the edge they were put on.
    pub allowances: Vec<Allowance>,
    /// Production marks on an edge: cut on the fold, straight grain and the like.
    pub symbols: Vec<Symbol>,
}

impl Default for Cutting {
    fn default() -> Cutting {
        Cutting {
            locked: false,
            grain: 0.0,
            count: 1,
            role: Role::Main,
            stage: Stage::Drafting,
            notches: Vec::new(),
            notes: Vec::new(),
            allowances: Vec::new(),
            symbols: Vec::new(),
        }
    }
}

/// A small enum with the words it is written as.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $key:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),* }

        impl $name {
            pub const KEYS: &'static [&'static str] = &[$($key),*];

            pub fn key(self) -> &'static str {
                match self { $($name::$variant => $key),* }
            }

            pub fn from_key(key: &str) -> Option<$name> {
                match key { $($key => Some($name::$variant),)* _ => None }
            }
        }
    };
}

pub(crate) use words;

words!(
    /// Whether a fold is the same all along its line or fades to flat towards one end.
    Taper { Uniform = "uniform", Start = "start", End = "end" }
);
words!(
    /// What a piece is for.
    Role { Main = "main", Lining = "lining", Interlining = "interlining", Trim = "trim", Template = "template" }
);
words!(
    /// How far a piece's development is.
    Stage { Drafting = "drafting", Checked = "checked", Final = "final" }
);
words!(
    /// The mark a notch makes.
    NotchShape { Slit = "slit", Wedge = "wedge", Tee = "tee", Box = "box" }
);
words!(
    /// Which way a notch at a corner points: midway between the two edges, or leaning to one.
    NotchDirection { Center = "center", First = "first", Second = "second" }
);
words!(
    /// How a notch is drawn across a seam allowance.
    NotchPlacement {
        Point = "point",
        Seamline = "seamline",
        PointPerpendicular = "point-perpendicular",
        AllowancePerpendicular = "allowance-perpendicular"
    }
);
words!(
    /// How the seam allowance turns a corner.
    AllowanceCorner { Extension = "extension", Perpendicular = "perpendicular" }
);
words!(
    /// What a production symbol on an edge says.
    SymbolLine { PlaceOnFold = "place-on-fold", Grain = "grain" }
);

/// A mark on an edge that helps two pieces meet.
#[derive(Clone, Debug, PartialEq)]
pub struct Notch {
    pub id: Id,
    /// The edge, by the point it starts at, and the place along it as a share of its length.
    pub point: Id,
    pub at: f32,
    pub shape: NotchShape,
    pub length: f32,
    /// Degrees from square to the edge.
    pub angle: f32,
    pub name: String,
    /// Drawn to the other side of the edge.
    pub flip: bool,
    /// At a corner: midway between the two edges, or leaning to one.
    pub direction: NotchDirection,
    /// Where the mark is drawn when the edge carries a seam allowance.
    pub placement: NotchPlacement,
    /// The points of a wedge cut in the outline that this notch replaced, from the edge's start
    /// to its end. Empty unless it was flattened.
    pub wedge: Vec<Vec2>,
}

impl Notch {
    /// A plain notch, as the tool first puts it down.
    pub fn new(id: Id, point: Id, at: f32, shape: NotchShape, length: f32) -> Notch {
        Notch {
            id,
            point,
            at,
            shape,
            length,
            angle: 0.0,
            name: String::new(),
            flip: false,
            direction: NotchDirection::Center,
            placement: NotchPlacement::Point,
            wedge: Vec::new(),
        }
    }
}

/// A seam allowance: how far outside an edge it lies and how it turns the corner at that edge's
/// start point.
#[derive(Clone, Debug, PartialEq)]
pub struct Allowance {
    pub point: Id,
    pub width: f32,
    pub corner: AllowanceCorner,
}

/// A production instruction drawn on an edge, such as "place on fold".
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub id: Id,
    /// The edge, by the point it starts at, and the place along it.
    pub point: Id,
    pub at: f32,
    pub line: SymbolLine,
    pub name: String,
    /// Drawn to the other side of an inner line.
    pub flip: bool,
}

/// A text written on a piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: Id,
    pub text: String,
    pub at: Vec2,
    pub angle: f32,
}

/// Holds one point of a piece still, like a pin in a dress form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub id: Id,
    pub pattern: Id,
    /// The point of the piece, in the pattern's own coordinates.
    pub at: Vec2,
    /// Where in the room it is held.
    pub to: Vec3,
}

/// An elastic along an edge: it draws the edge in to a share of its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elastic {
    pub id: Id,
    pub edge: EdgeRef,
    /// Length it wants to have, as a share of the edge's: 0.7 gathers the edge by 30 %.
    pub ratio: f32,
    /// How hard it pulls, 0 to 100.
    pub strength: f32,
}

/// A corner of an outline, and the shape of the edge that leaves it.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub id: Id,
    pub p: Vec2,
    /// Points the edge from this corner to the next one passes through, in order, as a smooth
    /// curve. Empty for a straight edge.
    pub curve: Vec<Vec2>,
    /// True when `curve` holds the handles of a Bézier edge, as the pen draws them, instead of
    /// points the edge passes through: two handles, then, for each further span, a point on the
    /// curve and two more. Read backwards they are the same edge run the other way.
    pub bezier: bool,
}

impl Point {
    /// The edge that leaves the point for `end`, as Bézier handles. Empty when it is straight.
    pub fn controls_to(&self, end: Vec2) -> Vec<Vec2> {
        if self.bezier {
            self.curve.clone()
        } else {
            geom::spline_controls(self.p, &self.curve, end)
        }
    }
}

/// Where a pattern starts in the fitting room before the cloth is simulated.
///
/// The flat pattern is first bent around a vertical cylinder (when `radius` is not zero), then
/// turned by yaw, pitch and roll, then moved to `origin`. Its outside faces its own +z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub origin: Vec3,
    /// Turn about the vertical axis; 0 faces the viewer (a front piece), 180 faces away (a back piece).
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// Radius of the cylinder the pattern is wrapped around, its axis along the pattern's y and
    /// behind the pattern. Zero keeps it flat.
    pub radius: f32,
}

impl Default for Placement {
    fn default() -> Self {
        Placement { origin: v3(0.0, 1000.0, 300.0), yaw: 0.0, pitch: 0.0, roll: 0.0, radius: 0.0 }
    }
}

impl Placement {
    pub fn frame(&self) -> Frame {
        Frame::from_euler_deg(self.origin, self.yaw, self.pitch, self.roll)
    }

    /// The room position of the pattern-local point `p`.
    pub fn apply(&self, p: Vec2) -> Vec3 {
        let local = if self.radius.abs() > 1.0 {
            let a = p.x / self.radius;
            v3(self.radius * a.sin(), p.y, self.radius * (a.cos() - 1.0))
        } else {
            v3(p.x, p.y, 0.0)
        };
        self.frame().apply(local)
    }
}

/// One side of a seam: an edge of a pattern, named by the corner point it starts at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeRef {
    pub pattern: Id,
    pub point: Id,
}

/// Two stretches of edge sewn together. A seam of several stretches to several is one of these per
/// pair, sharing a `group`.
#[derive(Clone, Debug, PartialEq)]
pub struct Seam {
    pub id: Id,
    pub a: EdgeRef,
    pub b: EdgeRef,
    /// The stretch of each edge that is sewn, as shares of the edge's length, start before end.
    pub span_a: [f32; 2],
    pub span_b: [f32; 2],
    /// Seams made in one go and edited together: the id of the first.
    pub group: Option<Id>,
    /// An inactive seam is kept but not sewn.
    pub active: bool,
    /// What share of its length the seam is drawn to when sewn (1: as it is), and how hard, 0 to 100.
    pub tension: f32,
    pub tension_strength: f32,
    /// The angle the two sides keep (180 is flat, less folds away from the face) and how firmly, 0 to
    /// 100; at 0 the seam folds as it likes.
    pub fold: f32,
    pub fold_strength: f32,
    /// Outlines run counter-clockwise, so two edges that face each other run in opposite
    /// directions and are sewn start to end. `flip` sews them start to start instead.
    pub flip: bool,
}

impl Seam {
    /// The whole of one edge to the whole of another.
    pub fn whole(id: Id, a: EdgeRef, b: EdgeRef, flip: bool) -> Seam {
        Seam {
            id,
            a,
            b,
            span_a: [0.0, 1.0],
            span_b: [0.0, 1.0],
            group: None,
            active: true,
            tension: 1.0,
            tension_strength: 50.0,
            fold: 180.0,
            fold_strength: 0.0,
            flip,
        }
    }

    /// Both sides: the edge and its stretch.
    pub fn sides(&self) -> [(EdgeRef, [f32; 2]); 2] {
        [(self.a, self.span_a), (self.b, self.span_b)]
    }

    /// Whether the seam uses any of a stretch of an edge. Touching ends are not sharing.
    pub fn uses(&self, edge: EdgeRef, span: [f32; 2]) -> bool {
        self.sides().iter().any(|(e, s)| *e == edge && s[0] < span[1] - 1e-4 && span[0] < s[1] - 1e-4)
    }

    /// Cuts the seam at share `u` of its first side (or of its second), giving what the two parts
    /// join. The second part keeps no id of its own.
    fn cut(&self, first: bool, u: f32) -> [Seam; 2] {
        let mix = |s: [f32; 2], t: f32| s[0] + (s[1] - s[0]) * t;
        let parts = |s: [f32; 2], t: f32| [[s[0], mix(s, t)], [mix(s, t), s[1]]];
        // Walking along one side the other is met backwards, unless the seam is flipped.
        let v = if self.flip { u } else { 1.0 - u };
        let (mut head, mut tail) = (self.clone(), self.clone());
        let (near, far) = (
            parts(if first { self.span_a } else { self.span_b }, u),
            parts(if first { self.span_b } else { self.span_a }, v),
        );
        let far = if self.flip { far } else { [far[1], far[0]] };
        for (seam, k) in [(&mut head, 0), (&mut tail, 1)] {
            (seam.span_a, seam.span_b) = if first { (near[k], far[k]) } else { (far[k], near[k]) };
        }
        [head, tail]
    }
}

/// Ties a point of the cloth to another, or to a place in the room, with a thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tack {
    pub id: Id,
    pub pattern: Id,
    pub at: Vec2,
    pub to: TackEnd,
    /// How far apart the two ends may be.
    pub thread: f32,
    /// A line tack runs along a stretch of an edge instead of holding one point; `at` and `to` are
    /// then where its two lines start.
    pub line: Option<TackLine>,
}

/// The lines of a line tack: a stretch of an edge (or of a line inside the piece) of its own piece,
/// tied along to a stretch of an edge of another, or to the skin from `to` to `end`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TackLine {
    pub edge: EdgeRef,
    pub span: [f32; 2],
    pub to_edge: Option<(EdgeRef, [f32; 2])>,
    /// Where the line on the mannequin ends, in the room.
    pub end: Vec3,
    /// The second line is walked from its end: the tack is crossed.
    pub reversed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TackEnd {
    Cloth { pattern: Id, at: Vec2 },
    Room(Vec3),
}

/// A cloth: how it looks and how it behaves when simulated.
///
/// The five resistances run from 0 (none) to 100 (as stiff as cloth gets); weft is across the
/// pattern's x, warp along its y.
#[derive(Clone, Debug, PartialEq)]
pub struct Fabric {
    pub id: Id,
    pub name: String,
    /// sRGB, each channel 0 to 1.
    pub color: [f32; 3],
    /// Weight in grams per square metre.
    pub weight: f32,
    pub thickness: f32,
    pub stretch_weft: f32,
    pub stretch_warp: f32,
    pub shear: f32,
    pub bend_weft: f32,
    pub bend_warp: f32,
    /// 0 slides freely over the body, 1 grips it.
    pub friction: f32,
    pub look: Look,
    /// What the back and the cut edge look like, when it is not like the face.
    pub sides: [Option<Side>; 2],
    pub info: FabricInfo,
    /// Its folder in the list of fabrics.
    pub folder: Option<Id>,
    /// Resistance to bending on the bias; none is what the two directions of the threads give.
    pub bend_bias: Option<f32>,
    /// How much of its own movement the cloth loses to friction between its threads, 0 to 100.
    pub damping: f32,
    /// How readily it gives way and folds once it is bent, 0 (never) to 100 (at once); the bias may have
    /// its own.
    pub buckle_ratio: f32,
    pub buckle_ratio_bias: Option<f32>,
    /// What share of its resistance to bending is left where it has given way, 0 to 100, across, along
    /// and on the bias (none: what the two directions give).
    pub buckle_weft: f32,
    pub buckle_warp: f32,
    pub buckle_bias: Option<f32>,
    /// Measured behaviour, when the fabric comes from a table of measured ones. Repackshot's
    /// simulator uses it as it is; changing a resistance by hand drops it.
    pub measured: Option<Measured>,
}

/// How the threads of a fabric cross, or that it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weave {
    /// No threads: leather, rubber, film.
    Smooth,
    Plain,
    Twill,
    /// The 3/1 twill of denim.
    Twill31,
    Satin,
    Canvas,
    Knit,
    Felt,
}

impl Weave {
    pub const KEYS: &'static [&'static str] =
        &["smooth", "plain", "twill", "twill31", "satin", "canvas", "knit", "felt"];
    const ALL: [Weave; 8] = [
        Weave::Smooth,
        Weave::Plain,
        Weave::Twill,
        Weave::Twill31,
        Weave::Satin,
        Weave::Canvas,
        Weave::Knit,
        Weave::Felt,
    ];

    pub fn key(self) -> &'static str {
        Weave::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Weave> {
        Weave::ALL.into_iter().find(|w| w.key() == key)
    }
}

/// How a fabric looks, in the terms of Repackshot's materials, so that a garment keeps its look
/// from one application to the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub weave: Weave,
    /// Colour of the crossing threads; the fabric's own colour is that of the warp. sRGB.
    pub weft_color: [f32; 3],
    pub threads_per_cm: f32,
    /// How deep the weave is, 0 to 1.
    pub depth: f32,
    /// The soft glow of loose fibres at grazing angles, 0 to 1.
    pub fuzz: f32,
    /// 0 is a mirror, 1 is chalk.
    pub roughness: f32,
    /// What it is made of and its pictures. See `material`.
    pub material: crate::material::Material,
}

/// A side of a fabric that does not look like its face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub color: [f32; 3],
    /// Its colour follows the face's.
    pub same_color: bool,
    pub look: Look,
}

/// What is written about a fabric.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FabricInfo {
    /// The maker's number for it.
    pub item: String,
    /// What it is made of, what it is for.
    pub classification: String,
    pub supplier: String,
    pub owner: String,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            weave: Weave::Plain,
            weft_color: [196.0 / 255.0, 196.0 / 255.0, 191.0 / 255.0],
            threads_per_cm: 40.0,
            depth: 0.35,
            fuzz: 0.35,
            roughness: 0.75,
            material: Default::default(),
        }
    }
}

/// A fabric's behaviour in physical units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    /// Stiffness against stretching along the threads, N/m.
    pub stretch: f32,
    /// Stiffness against shearing, N/m per radian.
    pub shear: f32,
    /// Bending rigidity, N·m.
    pub bend: f32,
    /// Loss of motion, 1/s.
    pub damping: f32,
}

impl Fabric {
    pub fn new(id: Id, name: &str) -> Fabric {
        Fabric {
            id,
            name: name.to_string(),
            // Colours are stored as #rrggbb, so every channel is a whole number of 255ths.
            color: [209.0 / 255.0, 209.0 / 255.0, 204.0 / 255.0],
            weight: 150.0,
            thickness: 0.4,
            stretch_weft: 70.0,
            stretch_warp: 75.0,
            shear: 50.0,
            bend_weft: 20.0,
            bend_warp: 20.0,
            friction: 0.4,
            look: Look::default(),
            sides: [None; 2],
            info: FabricInfo::default(),
            folder: None,
            bend_bias: None,
            damping: 0.0,
            buckle_ratio: 0.0,
            buckle_ratio_bias: None,
            buckle_weft: 50.0,
            buckle_warp: 50.0,
            buckle_bias: None,
            measured: None,
        }
    }

    /// Every look it has: of its face, and of the sides that have their own.
    pub fn looks(&self) -> impl Iterator<Item = &Look> {
        std::iter::once(&self.look).chain(self.sides.iter().flatten().map(|s| &s.look))
    }

    pub fn looks_mut(&mut self) -> impl Iterator<Item = &mut Look> {
        std::iter::once(&mut self.look).chain(self.sides.iter_mut().flatten().map(|s| &mut s.look))
    }

    /// The colour and the look of a side: 0 is the face, 1 the back, 2 the cut edge.
    pub fn side(&self, side: usize) -> ([f32; 3], &Look) {
        match side.checked_sub(1).and_then(|k| self.sides.get(k)).and_then(Option::as_ref) {
            Some(s) => (if s.same_color { self.color } else { s.color }, &s.look),
            None => (self.color, &self.look),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Female,
    Male,
}

impl Body {
    pub fn key(self) -> &'static str {
        match self {
            Body::Female => "female",
            Body::Male => "male",
        }
    }

    pub fn from_key(key: &str) -> Option<Body> {
        match key {
            "female" => Some(Body::Female),
            "male" => Some(Body::Male),
            _ => None,
        }
    }
}

/// The mannequin the garment is fitted on, described by its measurements.
///
/// These are the measurements a tape reads on the finished body: the mannequin is shaped until
/// they hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Avatar {
    pub body: Body,
    pub height: f32,
    /// Fullest chest girth.
    pub bust: f32,
    /// Narrowest girth of the torso.
    pub waist: f32,
    /// Fullest girth of the seat.
    pub hip: f32,
    /// Crotch to floor.
    pub inseam: f32,
    pub visible: bool,
    /// A body brought in from a file, standing on the floor in millimetres. When there is one it
    /// is the mannequin, and the measurements above are what a tape read on it.
    pub custom: Option<Arc<TriMesh>>,
    /// How it stands, its finer measurements, its skin, and the poses kept with the garment.
    pub figure: Figure,
}

/// An object brought in from a 3D file and placed in the fitting room, on its own or fastened
/// to a point of a piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub id: Id,
    pub name: String,
    /// The object's shape, in millimetres, around its own origin. Shared, not copied, by the
    /// undo history.
    pub mesh: Arc<TriMesh>,
    /// sRGB, each channel 0 to 1.
    pub color: [f32; 3],
    /// Where its origin is in the room when it is not fastened to a piece.
    pub origin: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub scale: f32,
    pub attach: Option<Attach>,
    /// What it is as hardware, and to the cloth.
    pub ware: crate::ware::Ware,
}

/// Fastens a prop to a point of a piece: it then follows the cloth there, lying flat on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attach {
    pub pattern: Id,
    /// The point of the piece, in the pattern's own coordinates.
    pub at: Vec2,
    /// How far above the cloth the prop's origin sits.
    pub lift: f32,
}

impl Avatar {
    pub fn preset(body: Body) -> Avatar {
        match body {
            Body::Female => Avatar {
                body,
                height: 1680.0,
                bust: 880.0,
                waist: 700.0,
                hip: 960.0,
                inseam: 780.0,
                visible: true,
                custom: None,
                figure: Figure::default(),
            },
            Body::Male => Avatar {
                body,
                height: 1780.0,
                bust: 1000.0,
                waist: 860.0,
                hip: 1000.0,
                inseam: 820.0,
                visible: true,
                custom: None,
                figure: Figure::default(),
            },
        }
    }

    /// Whether two mannequins have the same body, however each of them stands.
    pub fn same_body(&self, o: &Avatar) -> bool {
        (self.body, self.height, self.bust, self.waist, self.hip, self.inseam)
            == (o.body, o.height, o.bust, o.waist, o.hip, o.inseam)
            && self.figure.details == o.figure.details
            && self.custom == o.custom
            && self.figure.rig == o.figure.rig
    }
}

/// Which simulator moves the cloth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Solver {
    /// Looma's own: quick, made for sewing.
    #[default]
    Looma,
    /// Repackshot's: slower, with bending and shear in measured units.
    Repackshot,
}

impl Solver {
    pub const KEYS: &'static [&'static str] = &["looma", "repackshot"];

    pub fn key(self) -> &'static str {
        Solver::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Solver> {
        [Solver::Looma, Solver::Repackshot].into_iter().find(|s| s.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimSettings {
    pub solver: Solver,
    /// Whether the cloth keeps out of itself.
    pub self_collision: bool,
    /// Default distance between cloth particles. Smaller drapes finer and simulates slower.
    pub particle_distance: f32,
    /// Downward acceleration in metres per second squared.
    pub gravity: f32,
    /// Solver passes per frame of 1/60 s. More passes make cloth and seams stiffer.
    pub substeps: u32,
    /// Distance the cloth is kept from the body.
    pub collision_gap: f32,
    /// Fraction of speed the cloth loses per second to the air, 0 to 1.
    pub air_damping: f32,
    /// Whether the floor stops the cloth, and how high the floor is, in millimetres.
    pub ground: bool,
    pub ground_height: f32,
    /// Pieces made much stiffer for a while, whatever their fabric, so that they fold where their
    /// lines say and come apart when they lie tangled.
    pub strengthened: Vec<Id>,
    /// Pieces left out of the simulation, and the seams that were switched off with them.
    pub held_out: Vec<Id>,
    pub muted: Vec<Id>,
}

impl Default for SimSettings {
    fn default() -> Self {
        SimSettings {
            solver: Solver::Looma,
            self_collision: true,
            particle_distance: 18.0,
            gravity: 9.81,
            substeps: 12,
            collision_gap: 3.0,
            air_damping: 0.35,
            ground: true,
            ground_height: 0.0,
            strengthened: Vec::new(),
            held_out: Vec::new(),
            muted: Vec::new(),
        }
    }
}

/// Limits a value read from a file or typed by a person must stay within.
pub mod limits {
    pub const PARTICLE_DISTANCE: (f32, f32) = (4.0, 80.0);
    pub const SUBSTEPS: (u32, u32) = (1, 64);
    pub const GRAVITY: (f32, f32) = (-30.0, 30.0);
    pub const LAYER: (i32, i32) = (-20, 20);
    pub const ELASTIC_RATIO: (f32, f32) = (0.2, 1.0);
    pub const MAX_PINS: usize = 2_000;
    pub const THREADS: (f32, f32) = (1.0, 200.0);
    pub const COLLISION_GAP: (f32, f32) = (0.5, 20.0);
    /// How high or low the floor of the room may be, in millimetres.
    pub const GROUND_HEIGHT: (f32, f32) = (-2000.0, 2000.0);
    pub const FABRIC_WEIGHT: (f32, f32) = (10.0, 2000.0);
    pub const FABRIC_THICKNESS: (f32, f32) = (0.05, 20.0);
    /// A pattern coordinate, in millimetres: ten metres either way.
    pub const COORD: f32 = 10_000.0;
    pub const MAX_PATTERNS: usize = 2_000;
    pub const MAX_POINTS: usize = 2_000;
    pub const MAX_CURVE_POINTS: usize = 64;
    pub const HEIGHT: (f32, f32) = (1200.0, 2200.0);
    pub const GIRTH: (f32, f32) = (300.0, 2000.0);
}

impl Default for Document {
    fn default() -> Self {
        Document::new()
    }
}

impl Document {
    /// An empty garment on the default mannequin, with one fabric ready to cut from.
    pub fn new() -> Document {
        let mut doc = Document {
            name: "Untitled".to_string(),
            unit: Unit::Cm,
            patterns: Vec::new(),
            seams: Vec::new(),
            fabrics: Vec::new(),
            props: Vec::new(),
            pins: Vec::new(),
            elastics: Vec::new(),
            tacks: Vec::new(),
            twins: Vec::new(),
            trims: Default::default(),
            details: Default::default(),
            production: Default::default(),
            more: Default::default(),
            artwork: Default::default(),
            stage: Default::default(),
            wind: Default::default(),
            design: Default::default(),
            avatar: Avatar::preset(Body::Female),
            sim: SimSettings::default(),
            next_id: 1,
        };
        let id = doc.new_id();
        doc.fabrics.push(Fabric::new(id, "Cotton"));
        doc
    }

    pub fn new_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn pattern(&self, id: Id) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    pub fn pattern_mut(&mut self, id: Id) -> Option<&mut Pattern> {
        self.patterns.iter_mut().find(|p| p.id == id)
    }

    pub fn fabric(&self, id: Id) -> Option<&Fabric> {
        self.fabrics.iter().find(|f| f.id == id)
    }

    pub fn fabric_mut(&mut self, id: Id) -> Option<&mut Fabric> {
        self.fabrics.iter_mut().find(|f| f.id == id)
    }

    pub fn prop(&self, id: Id) -> Option<&Prop> {
        self.props.iter().find(|p| p.id == id)
    }

    pub fn prop_mut(&mut self, id: Id) -> Option<&mut Prop> {
        self.props.iter_mut().find(|p| p.id == id)
    }

    pub fn seam(&self, id: Id) -> Option<&Seam> {
        self.seams.iter().find(|s| s.id == id)
    }

    /// The seam an edge takes part in, if any. An edge is sewn at most once.
    pub fn seam_of(&self, edge: EdgeRef) -> Option<&Seam> {
        self.seams.iter().find(|s| s.a == edge || s.b == edge)
    }

    /// The polyline of an edge in its pattern's own coordinates.
    pub fn edge_polyline(&self, edge: EdgeRef) -> Option<Vec<Vec2>> {
        self.pattern(edge.pattern)?.line_of(edge.point)
    }

    /// The first seam that uses any of a stretch of an edge.
    pub fn seam_on(&self, edge: EdgeRef, span: [f32; 2]) -> Option<&Seam> {
        self.seams.iter().find(|s| s.uses(edge, span))
    }

    /// A seam and those made with it.
    pub fn seam_group(&self, id: Id) -> Vec<Id> {
        let Some(group) = self.seam(id).and_then(|s| s.group) else {
            return vec![id];
        };
        self.seams.iter().filter(|s| s.group == Some(group)).map(|s| s.id).collect()
    }

    /// Length of the sewn stretch of each side of a seam.
    pub fn seam_lengths(&self, seam: &Seam) -> (f32, f32) {
        let of = |(e, s): (EdgeRef, [f32; 2])| self.edge_length(e).unwrap_or(0.0) * (s[1] - s[0]);
        let [a, b] = seam.sides();
        (of(a), of(b))
    }

    /// Gives a copy of a pattern, and everything on it that has one, identifiers of its own.
    pub fn renew_ids(&mut self, p: &mut Pattern) {
        let original = p.id;
        p.id = self.new_id();
        let mut renamed = Vec::new();
        for point in p.points.iter_mut().chain(p.inner.iter_mut().flat_map(|l| l.points.iter_mut())) {
            let new = self.new_id();
            renamed.push((point.id, new));
            point.id = new;
        }
        let next = &mut self.next_id;
        let mut fresh = || {
            *next += 1;
            *next - 1
        };
        self.trims.copy_piece(original, p.id, &renamed, &mut fresh);
        self.details.copy_piece(original, p.id, &renamed, &mut fresh);
        self.artwork.copy_piece(original, p.id, &mut fresh);
        let now = |old: Id| renamed.iter().find(|(o, _)| *o == old).map_or(old, |(_, n)| *n);
        let mut names = renamed.clone();
        for l in &mut p.inner {
            let new = self.new_id();
            names.push((std::mem::replace(&mut l.id, new), new));
        }
        self.design.copied(original, p.id, &names);
        for n in &mut p.cutting.notches {
            (n.id, n.point) = (self.new_id(), now(n.point));
        }
        for s in &mut p.cutting.symbols {
            (s.id, s.point) = (self.new_id(), now(s.point));
        }
        p.cutting.notes.iter_mut().for_each(|n| n.id = self.new_id());
        p.cutting.allowances.iter_mut().for_each(|a| a.point = now(a.point));
        self.production.copied(original, p.id, &renamed);
    }

    /// Keeps the seams of an edge where they are when the edge is cut in two at share `at`: the part
    /// after the cut is now the edge that starts at `new`. A seam across the cut becomes two.
    pub fn split_seams(&mut self, edge: EdgeRef, at: f32, new: Id) {
        self.trims.split(edge.pattern, edge.point, at, new);
        self.details.split(edge.pattern, edge.point, at, new);
        self.more.modular.split(edge, at, new);
        let after = EdgeRef { pattern: edge.pattern, point: new };
        let mut waiting = std::mem::take(&mut self.seams);
        waiting.reverse();
        while let Some(mut seam) = waiting.pop() {
            let across = [(true, seam.a, seam.span_a), (false, seam.b, seam.span_b)]
                .into_iter()
                .find(|(_, e, s)| *e == edge && s[0] < at - 1e-4 && s[1] > at + 1e-4);
            if let Some((first, _, span)) = across {
                let [mut head, mut tail] = seam.cut(first, (at - span[0]) / (span[1] - span[0]));
                let group = seam.group.unwrap_or(seam.id);
                tail.id = self.new_id();
                // A seam that comes from the structure is still its own when it is two.
                if self.more.modular.seams.contains(&head.id) {
                    self.more.modular.seams.push(tail.id);
                }
                (head.group, tail.group) = (Some(group), Some(group));
                waiting.push(tail);
                waiting.push(head);
                continue;
            }
            for (e, s) in [(&mut seam.a, &mut seam.span_a), (&mut seam.b, &mut seam.span_b)] {
                if *e != edge {
                    continue;
                }
                if s[0] >= at - 1e-4 {
                    *e = after;
                    *s = s.map(|v| ((v - at) / (1.0 - at)).clamp(0.0, 1.0));
                } else {
                    *s = s.map(|v| (v / at).clamp(0.0, 1.0));
                }
            }
            self.seams.push(seam);
        }
    }

    /// After part of a pattern became another: hands over what lies on it. `edges` are the points whose
    /// edges moved, `there` tells the places that did.
    pub fn hand_over(
        &mut self,
        from: Id,
        to: Id,
        edges: &std::collections::BTreeSet<Id>,
        there: impl Fn(Vec2) -> bool,
    ) {
        let moved = |e: &mut EdgeRef| {
            if e.pattern == from && edges.contains(&e.point) {
                e.pattern = to;
            }
        };
        self.seams.iter_mut().for_each(|s| [&mut s.a, &mut s.b].into_iter().for_each(moved));
        self.elastics.iter_mut().for_each(|e| moved(&mut e.edge));
        for line in self.tacks.iter_mut().filter_map(|t| t.line.as_mut()) {
            moved(&mut line.edge);
            if let Some((e, _)) = line.to_edge.as_mut() {
                moved(e);
            }
        }
        self.trims.hand_over(from, to, edges, &there);
        self.details.hand_over(from, to, edges);
        self.more.modular.hand_over(from, to, edges);
        let place = |pattern: &mut Id, at: Vec2| {
            if *pattern == from && there(at) {
                *pattern = to;
            }
        };
        self.pins.iter_mut().for_each(|p| place(&mut p.pattern, p.at));
        for t in &mut self.tacks {
            place(&mut t.pattern, t.at);
            if let TackEnd::Cloth { pattern, at } = &mut t.to {
                place(pattern, *at);
            }
        }
        self.props.iter_mut().filter_map(|p| p.attach.as_mut()).for_each(|a| place(&mut a.pattern, a.at));
        self.props.iter_mut().flat_map(|p| &mut p.ware.ties).for_each(|t| place(&mut t.pattern, t.on));
        let next = &mut self.next_id;
        self.artwork.hand_over(from, to, &there, &mut || {
            *next += 1;
            *next - 1
        });
        self.production.hand_over(from, to, edges, there);
        let lines = self.pattern(to).map_or(Default::default(), |p| p.inner.iter().map(|l| l.id).collect());
        self.design.hand_over(from, to, edges, &lines);
    }

    pub fn edge_length(&self, edge: EdgeRef) -> Option<f32> {
        self.edge_polyline(edge).map(|l| geom::polyline_length(&l))
    }

    /// Removes seams whose edges no longer exist, and the pins and elastics of what is gone.
    /// Returns how many seams were removed.
    pub fn drop_dangling_seams(&mut self) -> usize {
        let before = self.seams.len();
        let alive = |doc: &Document, e: EdgeRef| {
            doc.pattern(e.pattern).is_some_and(|p| p.edge_slot(e.point).is_some())
        };
        let keep: Vec<bool> = self.seams.iter().map(|s| alive(self, s.a) && alive(self, s.b)).collect();
        let mut it = keep.into_iter();
        self.seams.retain(|_| it.next().unwrap_or(false));
        for p in &mut self.patterns {
            p.drop_dangling_marks();
        }
        // A line tack goes with the edges it runs along.
        let keep: Vec<bool> = self
            .tacks
            .iter()
            .map(|t| {
                t.line.is_none_or(|l| alive(self, l.edge) && l.to_edge.is_none_or(|(e, _)| alive(self, e)))
            })
            .collect();
        let mut it = keep.into_iter();
        self.tacks.retain(|_| it.next().unwrap_or(false));
        let keep: Vec<bool> = self.elastics.iter().map(|e| alive(self, e.edge)).collect();
        let mut it = keep.into_iter();
        self.elastics.retain(|_| it.next().unwrap_or(false));
        let patterns = &self.patterns;
        let there = |id: Id| patterns.iter().any(|p| p.id == id);
        self.twins.retain(|t| there(t.a) && there(t.b));
        self.pins.retain(|pin| there(pin.pattern));
        let seams: Vec<Id> = self.seams.iter().map(|s| s.id).collect();
        self.sim.strengthened.retain(|&id| there(id));
        self.sim.held_out.retain(|&id| there(id));
        self.sim.muted.retain(|id| seams.contains(id));
        self.tacks.retain(|t| {
            there(t.pattern) && !matches!(t.to, TackEnd::Cloth { pattern, .. } if !there(pattern))
        });
        self.settle_trims();
        before - self.seams.len()
    }

    /// Keeps the trims in step with the pieces and the fabrics. See `Trims::settle`.
    pub fn settle_trims(&mut self) {
        self.trims.settle(&self.patterns, &self.fabrics);
        self.details.settle(&self.patterns);
        self.settle_wares();
        self.artwork.settle(&self.patterns, &self.fabrics);
        let imported = self.avatar.custom.as_ref().map_or(0, |m| m.triangles.len() as u32);
        self.design.settle(&self.patterns, imported);
    }
}

impl Pattern {
    pub fn point_index(&self, id: Id) -> Option<usize> {
        self.points.iter().position(|p| p.id == id)
    }

    /// The polyline of edge `i` (from point `i` to the next), in the pattern's own coordinates.
    pub fn edge_polyline(&self, i: usize) -> Vec<Vec2> {
        let n = self.points.len();
        let a = &self.points[i % n];
        let b = &self.points[(i + 1) % n];
        polyline_between(a, b)
    }

    /// Every edge that can be named, with the point it starts at: the outline's in order, then those
    /// of the lines inside.
    pub fn all_edges(&self) -> Vec<(Id, Vec<Vec2>)> {
        let outline = (0..self.points.len()).map(|i| (self.points[i].id, self.edge_polyline(i)));
        let inner = self
            .inner
            .iter()
            .flat_map(|l| (0..l.edge_count()).map(move |i| (l.points[i].id, l.edge_polyline(i))));
        outline.chain(inner).collect()
    }

    /// Where an edge is in `all_edges`.
    pub fn edge_slot(&self, point: Id) -> Option<usize> {
        if let Some(i) = self.point_index(point) {
            return Some(i);
        }
        let mut slot = self.points.len();
        for l in &self.inner {
            if let Some(i) = l.points[..l.edge_count()].iter().position(|p| p.id == point) {
                return Some(slot + i);
            }
            slot += l.edge_count();
        }
        None
    }

    /// The polyline of any edge, the outline's or of a line inside.
    pub fn line_of(&self, point: Id) -> Option<Vec<Vec2>> {
        if let Some(i) = self.point_index(point) {
            return Some(self.edge_polyline(i));
        }
        self.inner.iter().find_map(|l| {
            let i = l.points[..l.edge_count()].iter().position(|p| p.id == point)?;
            Some(l.edge_polyline(i))
        })
    }

    /// The points among which one is (the outline's, or those of a line inside), its place there, and
    /// whether the last of them joins the first.
    pub fn path_mut(&mut self, point: Id) -> Option<(&mut Vec<Point>, usize, bool)> {
        if let Some(i) = self.points.iter().position(|p| p.id == point) {
            return Some((&mut self.points, i, true));
        }
        self.inner.iter_mut().find_map(|l| {
            let i = l.points.iter().position(|p| p.id == point)?;
            Some((&mut l.points, i, l.closed))
        })
    }

    /// Does something to every place drawn on the piece but its outline: handles, marks, notes.
    pub fn move_inner(&mut self, f: impl Fn(Vec2) -> Vec2) {
        for p in self.inner.iter_mut().flat_map(|l| l.points.iter_mut()) {
            p.p = f(p.p);
            p.curve.iter_mut().for_each(|c| *c = f(*c));
        }
        for n in &mut self.cutting.notes {
            n.at = f(n.at);
        }
    }

    /// Edge `i` as Bézier handles, whichever way it is stored. Empty for a straight edge.
    pub fn edge_controls(&self, i: usize) -> Vec<Vec2> {
        let n = self.points.len();
        self.points[i % n].controls_to(self.points[(i + 1) % n].p)
    }

    /// The whole outline as one closed polygon (the first point is not repeated at the end).
    pub fn outline(&self) -> Vec<Vec2> {
        let mut out = Vec::new();
        for i in 0..self.points.len() {
            let line = self.edge_polyline(i);
            out.extend_from_slice(&line[..line.len() - 1]);
        }
        out
    }

    /// Area in square millimetres.
    pub fn area(&self) -> f32 {
        geom::signed_area(&self.outline()).abs()
    }

    pub fn perimeter(&self) -> f32 {
        (0..self.points.len()).map(|i| geom::polyline_length(&self.edge_polyline(i))).sum()
    }

    /// The box around the outline, in the pattern's own coordinates.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        geom::bounds(&self.outline())
    }

    /// A point of the pattern's own coordinates, on the pattern table.
    pub fn to_table(&self, p: Vec2) -> Vec2 {
        p.rotated(self.rotation.to_radians()) + self.position
    }

    /// A point of the pattern table, in the pattern's own coordinates.
    pub fn from_table(&self, p: Vec2) -> Vec2 {
        (p - self.position).rotated(-self.rotation.to_radians())
    }

    /// Keeps the notches, symbols and seam allowance of an edge where they are when it is cut at
    /// share `at`: the part after the cut is now the edge that starts at `new`.
    pub fn split_marks(&mut self, edge: Id, at: f32, new: Id) {
        for n in self.cutting.notches.iter_mut().filter(|n| n.point == edge) {
            if n.at >= at {
                n.point = new;
                n.at = ((n.at - at) / (1.0 - at)).clamp(0.0, 1.0);
            } else {
                n.at /= at;
            }
        }
        for s in self.cutting.symbols.iter_mut().filter(|s| s.point == edge) {
            if s.at >= at {
                s.point = new;
                s.at = ((s.at - at) / (1.0 - at)).clamp(0.0, 1.0);
            } else {
                s.at /= at;
            }
        }
        if let Some(found) = self.cutting.allowances.iter().find(|a| a.point == edge) {
            let mut copy = found.clone();
            copy.point = new;
            self.cutting.allowances.push(copy);
        }
    }

    /// Drops the notches, symbols and allowances of edges that are gone.
    pub fn drop_dangling_marks(&mut self) {
        let points: Vec<Id> = self.points.iter().map(|p| p.id).collect();
        self.cutting.notches.retain(|n| points.contains(&n.point));
        self.cutting.symbols.retain(|s| points.contains(&s.point));
        self.cutting.allowances.retain(|a| points.contains(&a.point));
    }

    /// The edge's seam allowance, if it has one.
    pub fn allowance(&self, point: Id) -> Option<f32> {
        self.cutting.allowances.iter().find(|a| a.point == point).map(|a| a.width)
    }

    /// The edge's seam allowance with its corner, if it has one.
    pub fn allowance_at(&self, point: Id) -> Option<&Allowance> {
        self.cutting.allowances.iter().find(|a| a.point == point)
    }

    /// The line the piece is cut along: the outline moved out by each edge's allowance. Without any
    /// it is the outline.
    pub fn cut_line(&self) -> Vec<Vec2> {
        let n = self.points.len();
        let mut out: Vec<Vec2> = Vec::new();
        // Each edge moved out on its own; corners are where neighbours' ends meet, extended.
        let moved: Vec<Vec<Vec2>> = (0..n)
            .map(|i| {
                geom::offset_polyline(
                    &self.edge_polyline(i),
                    self.allowance(self.points[i].id).unwrap_or(0.0),
                )
            })
            .collect();
        for i in 0..n {
            let (before, here) = (&moved[(i + n - 1) % n], &moved[i]);
            let (a, b) = (before[before.len() - 1], here[0]);
            let corner = self.allowance_at(self.points[i].id).map(|x| x.corner);
            if a.distance(b) > 0.01 {
                let along = |p: Vec2, q: Vec2| (p - q).normalized();
                let (u, v) = (along(a, before[before.len() - 2]), along(b, here[1]));
                let cross = u.cross(v);
                let reach = self
                    .allowance(self.points[i].id)
                    .unwrap_or(0.0)
                    .max(self.allowance(self.points[(i + n - 1) % n].id).unwrap_or(0.0));
                let t = if cross.abs() > 0.05 { (b - a).cross(v) / cross } else { f32::INFINITY };
                // A perpendicular corner steps straight from one allowance edge to the next; an
                // extension meets where the two move out. A mitre no longer than three widths is
                // taken; a sharper one is cut across.
                if corner == Some(AllowanceCorner::Perpendicular) {
                    out.extend([a, b]);
                } else if t.abs() <= 3.0 * reach {
                    out.push(a + u * t);
                } else {
                    out.extend([a, b]);
                }
                out.extend_from_slice(&here[1..here.len() - 1]);
            } else {
                out.extend_from_slice(&here[..here.len() - 1]);
            }
        }
        out
    }

    /// Makes the outline run counter-clockwise, keeping every edge's shape. Seams name edges by
    /// their start point, so after a reversal each edge is named by what was its end point; the
    /// caller remaps seams with the returned flag (true when the order was reversed).
    pub fn make_counter_clockwise(&mut self) -> bool {
        if geom::signed_area(&self.outline()) >= 0.0 {
            return false;
        }
        reverse(&mut self.points, true);
        true
    }

    /// The problems that stop this outline from being cut and simulated, in plain words.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.points.len() < 3 {
            out.push("the outline needs at least three points".to_string());
            return out;
        }
        let outline = self.outline();
        if outline.iter().any(|p| !p.is_finite()) {
            out.push("the outline has a point that is not a number".to_string());
            return out;
        }
        if geom::signed_area(&outline).abs() < 1.0 {
            out.push("the outline encloses no area".to_string());
        }
        if outline.len() <= 2_000 && geom::self_intersects(&outline) {
            out.push("the outline crosses itself".to_string());
        }
        for hole in self.inner.iter().filter(|l| l.hole) {
            let line = hole.polyline();
            let n = line.len();
            let outside = line.iter().any(|&q| !geom::point_in_polygon(q, &outline));
            let across = (0..n).any(|i| {
                (0..outline.len()).any(|j| {
                    let next = outline[(j + 1) % outline.len()];
                    geom::segments_cross(line[i], line[(i + 1) % n], outline[j], next)
                })
            });
            if outside || across {
                out.push("a hole has to stay inside the piece".to_string());
            } else if geom::self_intersects(&line) {
                out.push("a hole crosses itself".to_string());
            }
        }
        out
    }
}

/// A rectangle outline centred on the origin, counter-clockwise from the bottom-left corner.
pub fn rectangle_points(width: f32, height: f32) -> Vec<Vec2> {
    let (w, h) = (width * 0.5, height * 0.5);
    vec![v2(-w, -h), v2(w, -h), v2(w, h), v2(-w, h)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(doc: &mut Document) -> Pattern {
        let pts = rectangle_points(100.0, 200.0);
        let points = pts
            .into_iter()
            .map(|p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
            .collect();
        let fabric = doc.fabrics[0].id;
        Pattern {
            id: doc.new_id(),
            name: "Square".into(),
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric,
            placement: Placement::default(),
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: crate::doc::Cutting::default(),
            inner: Vec::new(),
        }
    }

    #[test]
    fn measures_of_a_rectangle() {
        let mut doc = Document::new();
        let p = square(&mut doc);
        assert_eq!(p.area(), 20_000.0);
        assert_eq!(p.perimeter(), 600.0);
        assert_eq!(p.bounds(), (v2(-50.0, -100.0), v2(50.0, 100.0)));
        assert!(p.problems().is_empty());
    }

    #[test]
    fn table_transform_round_trips() {
        let mut doc = Document::new();
        let mut p = square(&mut doc);
        p.position = v2(300.0, -40.0);
        p.rotation = 30.0;
        let q = p.to_table(v2(12.0, 34.0));
        assert!((p.from_table(q) - v2(12.0, 34.0)).length() < 1e-3);
    }

    #[test]
    fn reversing_keeps_the_shape_of_every_edge() {
        let mut doc = Document::new();
        let mut p = square(&mut doc);
        p.points[0].curve = vec![v2(0.0, -130.0)];
        let before = p.outline();
        // The same shape, written clockwise: the curved edge is the one that closes the outline.
        let mut cw = square(&mut doc);
        cw.points = vec![
            Point { id: 1, p: v2(-50.0, -100.0), curve: vec![], bezier: false },
            Point { id: 2, p: v2(-50.0, 100.0), curve: vec![], bezier: false },
            Point { id: 3, p: v2(50.0, 100.0), curve: vec![], bezier: false },
            Point { id: 4, p: v2(50.0, -100.0), curve: vec![v2(0.0, -130.0)], bezier: false },
        ];
        assert!(geom::signed_area(&cw.outline()) < 0.0);
        assert!(cw.make_counter_clockwise());
        assert!(geom::signed_area(&cw.outline()) > 0.0);
        assert!((cw.area() - geom::signed_area(&before).abs()).abs() < 1.0);
        // The curved edge still runs between the two bottom corners.
        let curved = cw.points.iter().position(|p| !p.curve.is_empty()).unwrap();
        let a = cw.points[curved].p;
        let b = cw.points[(curved + 1) % 4].p;
        assert_eq!((a.y, b.y), (-100.0, -100.0));
        assert!(!cw.make_counter_clockwise());
    }

    #[test]
    fn placement_bends_sides_backwards() {
        let flat = Placement { origin: v3(0.0, 1000.0, 200.0), ..Placement::default() };
        assert_eq!(flat.apply(v2(100.0, 50.0)), v3(100.0, 1050.0, 200.0));
        let bent = Placement { radius: 150.0, ..flat };
        let centre = bent.apply(v2(0.0, 0.0));
        let side = bent.apply(v2(150.0 * std::f32::consts::FRAC_PI_2, 0.0));
        assert!((centre - v3(0.0, 1000.0, 200.0)).length() < 1e-3);
        // A quarter of the way round the cylinder: level with its axis, one radius to the side.
        assert!((side - v3(150.0, 1000.0, 50.0)).length() < 1e-2, "{side:?}");
        // A back piece faces away and its sides wrap forwards.
        let back = Placement { yaw: 180.0, origin: v3(0.0, 1000.0, -200.0), radius: 150.0, ..flat };
        let side = back.apply(v2(150.0 * std::f32::consts::FRAC_PI_2, 0.0));
        assert!((side - v3(-150.0, 1000.0, -50.0)).length() < 1e-2, "{side:?}");
    }

    #[test]
    fn dangling_seams_are_dropped() {
        let mut doc = Document::new();
        let a = square(&mut doc);
        let b = square(&mut doc);
        let seam = Seam::whole(
            doc.new_id(),
            EdgeRef { pattern: a.id, point: a.points[1].id },
            EdgeRef { pattern: b.id, point: b.points[3].id },
            false,
        );
        doc.patterns.push(a);
        doc.patterns.push(b);
        doc.seams.push(seam);
        assert_eq!(doc.drop_dangling_seams(), 0);
        doc.patterns.pop();
        assert_eq!(doc.drop_dangling_seams(), 1);
        assert!(doc.seams.is_empty());
    }
}
