//! Buttons, buttonholes, stitches, piping, binding and zippers: what is put on a garment.
//!
//! How a trim looks is a style; what is on the garment points to one, so editing a style changes
//! everything that uses it. Every kind has a default style, number 0, which is always there.
//!
//! What goes along an outline, or along a line inside a piece, is a `Run`: from a place on one edge,
//! the way the edges run, to a place on another. It names edges by the point they start at, like
//! everything else in a document.

use crate::doc::{limits, words, EdgeRef, Fabric, Id, Pattern};
use crate::geom;
use crate::json::Json;
use crate::math::{v2, Vec2};
use crate::project::{clean_name, color_from_hex, color_to_hex};

/// The most trims of one kind, and styles of one kind, a garment may have.
pub const MAX_TRIMS: usize = 2_000;
pub const MAX_STYLES: usize = 500;

words!(
    /// The kinds of style.
    StyleKind { Button = "button", Hole = "buttonhole", Snap = "snap", Stitch = "topstitch", Zip = "zipper", Pucker = "puckering" }
);
words!(
    /// What a fastener is. A button goes with a hole and a stud with a socket.
    Part { Button = "button", Hole = "buttonhole", Stud = "stud", Socket = "socket" }
);
words!(
    ButtonShape { Flat = "flat", Rimmed = "rimmed", Dome = "dome", Square = "square", Toggle = "toggle" }
);
words!(
    /// How the thread crosses four holes. Two holes have one way only.
    Thread { Cross = "cross", Parallel = "parallel", Square = "square" }
);
words!(
    HoleShape { Straight = "straight", Rounded = "rounded", Keyhole = "keyhole" }
);
words!(
    StitchKind { Run = "run", Zigzag = "zigzag", Overlock = "overlock", Bars = "bars" }
);
words!(
    /// The fabric a puckering imitates: each wrinkles its own way.
    PuckerLook { Cotton = "cotton", Denim = "denim", Leather = "leather", Nylon = "nylon", Polyester = "polyester" }
);
words!(
    /// Which side of its line a puckering is on: the side a topstitch would be, the other, or both.
    Sides { One = "one", Other = "other", Both = "both" }
);

/// How a puckering looks: a band of wrinkles beside a line.
#[derive(Clone, Debug, PartialEq)]
pub struct PuckerStyle {
    pub id: Id,
    pub name: String,
    pub look: PuckerLook,
    /// Across the band, in millimetres.
    pub width: f32,
    /// Wrinkles in every 100 mm along it.
    pub density: f32,
    /// How high the wrinkles stand, in millimetres.
    pub intensity: f32,
    pub face: Face,
}

impl PuckerStyle {
    pub fn new(id: Id, name: &str) -> PuckerStyle {
        let mut s = PuckerStyle {
            id,
            name: name.into(),
            look: PuckerLook::Cotton,
            width: 0.0,
            density: 0.0,
            intensity: 0.0,
            face: Face::Both,
        };
        s.wear(PuckerLook::Cotton);
        s
    }

    /// The width, density and height of wrinkle each fabric has by itself.
    pub fn wear(&mut self, look: PuckerLook) {
        (self.width, self.density, self.intensity) = match look {
            PuckerLook::Cotton => (10.0, 14.0, 0.8),
            PuckerLook::Denim => (14.0, 9.0, 1.4),
            PuckerLook::Leather => (12.0, 6.0, 1.6),
            PuckerLook::Nylon => (8.0, 20.0, 0.6),
            PuckerLook::Polyester => (9.0, 17.0, 0.7),
        };
        self.look = look;
    }
}

/// Puckering along part of an outline or of a line inside a piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Pucker {
    pub id: Id,
    pub name: String,
    pub run: Run,
    pub style: Id,
    /// Whether its start and its end are brought to the outline.
    pub extend: [bool; 2],
    /// From the line to the band.
    pub offset: f32,
    /// The offset is to the far side of the band, its width within it.
    pub within: bool,
    /// How far off the cloth.
    pub lift: f32,
    pub sides: Sides,
}
words!(
    Face { Front = "front", Back = "back", Both = "both" }
);
words!(
    Corner { Square = "square", Curved = "curved" }
);
words!(
    /// Which side of the piece a binding lies on.
    Cover { Under = "under", Over = "over", Both = "both" }
);
words!(
    Teeth { Plastic = "plastic", Nylon = "nylon", Metal = "metal" }
);

impl Part {
    /// What it fastens to.
    pub fn partner(self) -> Part {
        match self {
            Part::Button => Part::Hole,
            Part::Hole => Part::Button,
            Part::Stud => Part::Socket,
            Part::Socket => Part::Stud,
        }
    }

    /// Whether it is the one of the two that names the other.
    pub fn leads(self) -> bool {
        matches!(self, Part::Button | Part::Stud)
    }

    pub fn style_kind(self) -> StyleKind {
        match self {
            Part::Button => StyleKind::Button,
            Part::Hole => StyleKind::Hole,
            Part::Stud | Part::Socket => StyleKind::Snap,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ButtonStyle {
    pub id: Id,
    pub name: String,
    /// The maker's number for it.
    pub item: String,
    pub shape: ButtonShape,
    pub width: f32,
    pub thickness: f32,
    /// Holes for the thread: 4, 2, or 0 for a shank behind.
    pub holes: u32,
    pub thread: Thread,
    pub color: [f32; 3],
    /// 0 is chalk, 1 is polished.
    pub shine: f32,
    /// The thread's own colour; none shares the button's.
    pub thread_color: Option<[f32; 3]>,
    /// Grams.
    pub weight: f32,
    /// Whether a change of width is passed on to the buttonholes its buttons are fastened to.
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HoleStyle {
    pub id: Id,
    pub name: String,
    pub shape: HoleShape,
    /// Length of the slit.
    pub size: f32,
    /// How far the stitching reaches on each side of it.
    pub band: f32,
    pub color: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct SnapStyle {
    pub id: Id,
    pub name: String,
    pub item: String,
    /// Across the cap; the other parts follow in proportion.
    pub width: f32,
    /// Left between stud and socket when fastened.
    pub spacing: f32,
    pub color: [f32; 3],
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StitchStyle {
    pub id: Id,
    pub name: String,
    pub kind: StitchKind,
    /// Length of a stitch and what is left between two (negative: they overlap).
    pub length: f32,
    pub space: f32,
    /// Thickness of the thread.
    pub thread: f32,
    /// Across the stitch, for the kinds that have a width.
    pub width: f32,
    pub rows: u32,
    /// Between rows.
    pub gap: f32,
    /// From the line it follows.
    pub offset: f32,
    pub color: [f32; 3],
    pub face: Face,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ZipStyle {
    pub id: Id,
    pub name: String,
    pub item: String,
    pub supplier: String,
    pub teeth: Teeth,
    /// Across the closed chain, in millimetres: what the trade calls number 3, 5, 8 or 10.
    pub gauge: f32,
    /// One half of the tape, from the edge of the cloth in.
    pub tape: f32,
    /// Sizes of the parts, as shares of what the gauge asks for.
    pub slider: f32,
    pub puller: f32,
    pub stopper: f32,
    pub color: [f32; 3],
    pub tape_color: [f32; 3],
    pub pull_color: [f32; 3],
    /// Grams of the slider, of the puller and of each stopper, which the cloth carries.
    pub weights: [f32; 3],
    /// What each part is called: tape, teeth, slider, puller and stoppers.
    pub parts: [String; 5],
}

const fn grey(v: u8) -> [f32; 3] {
    let c = v as f32 / 255.0;
    [c, c, c]
}

impl ButtonStyle {
    pub fn new(id: Id, name: &str) -> ButtonStyle {
        ButtonStyle {
            id,
            name: name.into(),
            item: String::new(),
            shape: ButtonShape::Flat,
            width: 15.0,
            thickness: 3.0,
            holes: 4,
            thread: Thread::Cross,
            color: grey(240),
            shine: 0.6,
            thread_color: Some(grey(210)),
            weight: 0.6,
            link: false,
        }
    }
}

impl HoleStyle {
    pub fn new(id: Id, name: &str) -> HoleStyle {
        HoleStyle {
            id,
            name: name.into(),
            shape: HoleShape::Straight,
            size: 17.0,
            band: 2.0,
            color: grey(210),
        }
    }
}

impl SnapStyle {
    pub fn new(id: Id, name: &str) -> SnapStyle {
        SnapStyle {
            id,
            name: name.into(),
            item: String::new(),
            width: 12.0,
            spacing: 0.0,
            color: grey(190),
            weight: 1.0,
        }
    }
}

impl StitchStyle {
    pub fn new(id: Id, name: &str) -> StitchStyle {
        StitchStyle {
            id,
            name: name.into(),
            kind: StitchKind::Run,
            length: 2.3,
            space: 0.5,
            thread: 0.4,
            width: 4.0,
            rows: 1,
            gap: 6.0,
            offset: 5.0,
            color: grey(235),
            face: Face::Both,
        }
    }

    /// One of the ready-made looks put on it; its name and colour stay.
    pub fn preset(&mut self, key: &str) -> bool {
        let Some(p) = StitchStyle::presets().into_iter().find(|p| p.0 == key) else { return false };
        (self.kind, self.length, self.space, self.width, self.offset, self.rows) =
            (p.1, p.2, p.3, p.4, p.5, 1);
        true
    }

    /// The ready-made look it has, or none once anything of it was changed.
    pub fn preset_key(&self) -> Option<&'static str> {
        StitchStyle::presets()
            .into_iter()
            .find(|p| {
                (p.1, p.2, p.3, p.4, p.5, 1)
                    == (self.kind, self.length, self.space, self.width, self.offset, self.rows)
            })
            .map(|p| p.0)
    }

    /// Key, kind, length, space, width and offset.
    #[allow(clippy::type_complexity)]
    fn presets() -> [(&'static str, StitchKind, f32, f32, f32, f32); 7] {
        [
            ("single", StitchKind::Run, 2.3, 0.5, 4.0, 5.0),
            ("offset-0", StitchKind::Run, 2.3, 0.5, 4.0, 0.0),
            ("pick", StitchKind::Run, 1.0, 5.0, 4.0, 3.0),
            ("zigzag", StitchKind::Zigzag, 1.5, 0.0, 3.0, 2.0),
            ("overlock", StitchKind::Overlock, 2.0, 0.0, 5.0, 0.0),
            ("buttonhole", StitchKind::Bars, 0.5, 0.0, 2.0, 1.0),
            ("bar-tack", StitchKind::Zigzag, 0.4, 0.0, 1.5, 2.0),
        ]
    }
}

pub const STITCH_PRESETS: &[&str] =
    &["single", "offset-0", "pick", "zigzag", "overlock", "buttonhole", "bar-tack"];

impl ZipStyle {
    pub fn new(id: Id, name: &str) -> ZipStyle {
        ZipStyle {
            id,
            name: name.into(),
            item: String::new(),
            supplier: String::new(),
            teeth: Teeth::Plastic,
            gauge: 5.0,
            tape: 14.0,
            slider: 1.0,
            puller: 1.0,
            stopper: 1.0,
            color: grey(60),
            tape_color: grey(40),
            pull_color: grey(170),
            weights: [0.0; 3],
            parts: Default::default(),
        }
    }
}

/// A fastener's place in a row that follows an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InRow {
    /// Those made together: the id of the first.
    pub group: Id,
    /// The edge, by the point it starts at, and the place along it as a share of its length.
    pub point: Id,
    pub share: f32,
    /// How far in from it.
    pub inset: f32,
}

/// A button, a buttonhole, or half a snap, on a piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fastener {
    pub id: Id,
    pub part: Part,
    pub pattern: Id,
    /// In the pattern's own coordinates. One in a row is kept in step with its edge.
    pub at: Vec2,
    pub style: Id,
    pub angle: f32,
    /// On the inside of the cloth.
    pub back: bool,
    /// How far off the cloth: a button's thread, a buttonhole's or a snap's offset.
    pub lift: f32,
    /// Buttonholes: where along the slit its button is held, 0 to 1.
    pub bind: f32,
    /// One that is off is not fastened and weighs nothing.
    pub active: bool,
    /// The cloth under one that is frozen stays where it is while the rest moves.
    pub frozen: bool,
    /// What a button or a stud is fastened to.
    pub to: Option<Id>,
    pub row: Option<InRow>,
}

/// Part of an outline or of a line inside a piece, walked from a place on one edge to a place on
/// another. Where the path is closed and it ends where it starts, it goes all the way round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub pattern: Id,
    pub from: Id,
    pub from_at: f32,
    pub to: Id,
    pub to_at: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Topstitch {
    pub id: Id,
    pub run: Run,
    pub style: Id,
    /// How far above the cloth it is drawn, besides its own thickness.
    pub lift: f32,
    pub corner: Corner,
    /// Whether its start and its end are brought to the outline.
    pub extend: [bool; 2],
    /// Along a line inside a piece: on its other side. Along an outline it is always on the inside.
    pub other_side: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piping {
    pub id: Id,
    pub name: String,
    pub item: String,
    pub run: Run,
    pub width: f32,
    pub fabric: Id,
    /// Length of its mesh's pieces.
    pub fineness: f32,
    /// Whether its two ends are closed.
    pub capped: bool,
    pub hidden: bool,
    /// Active, it is a tube of its fabric in the cloth, simulated with the garment; off, it is only
    /// drawn along its edge.
    pub active: bool,
    /// Frozen, it stays where it is while the rest moves.
    pub frozen: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub id: Id,
    pub name: String,
    pub run: Run,
    pub cover: Cover,
    pub width: f32,
    pub fabric: Id,
    pub fineness: f32,
    /// The style of the stitch that holds it down, if it shows.
    pub stitch: Option<Id>,
    /// Active, it is a strip of its fabric in the cloth, simulated with the garment; off, it is only
    /// drawn along its edge.
    pub active: bool,
    pub frozen: bool,
    /// How long the strip is cut for its edge: under 1 it draws the edge in.
    pub length: f32,
    /// How the strip is cut: degrees between its length and the warp, 45 on the bias.
    pub grain: f32,
    /// What the cloth keeps from it besides its thickness, in millimetres.
    pub gap: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Zipper {
    pub id: Id,
    pub a: Run,
    pub b: Run,
    pub style: Id,
    /// Two outlines meet running opposite ways, so the second half is walked backwards unless this.
    pub flip: bool,
    /// Where the slider is: 0 open, 1 closed.
    pub slider: f32,
    /// Closes from the other end.
    pub reverse: bool,
    /// The second half keeps the slider when it is open.
    pub other_side: bool,
    pub active: bool,
    /// The cloth along a frozen one stays where it is while the rest moves.
    pub frozen: bool,
    /// Its slider, its puller and its stoppers, each not shown.
    pub hide: [bool; 3],
}

/// What a document holds of all this.
#[derive(Clone, Debug, PartialEq)]
pub struct Trims {
    pub button_styles: Vec<ButtonStyle>,
    pub hole_styles: Vec<HoleStyle>,
    pub snap_styles: Vec<SnapStyle>,
    pub stitch_styles: Vec<StitchStyle>,
    pub zip_styles: Vec<ZipStyle>,
    pub pucker_styles: Vec<PuckerStyle>,
    pub fasteners: Vec<Fastener>,
    pub stitches: Vec<Topstitch>,
    pub pipings: Vec<Piping>,
    pub bindings: Vec<Binding>,
    pub zippers: Vec<Zipper>,
    pub puckers: Vec<Pucker>,
    /// Pieces glued over an area to others. See `glue.rs`.
    pub glues: Vec<crate::glue::Glue>,
    /// What sets of pieces enclose, measured. See `volume.rs`.
    pub volumes: Vec<crate::volume::Volume>,
    /// Cords through holes, each a piece of its own. See `lacing.rs`.
    pub lacings: Vec<crate::lacing::Lacing>,
    /// Kinds not shown: buttons in the fitting room, piping in it, topstitches on the table.
    pub hide_buttons: bool,
    pub hide_piping: bool,
    pub hide_stitches: bool,
    pub hide_puckers: bool,
}

impl Default for Trims {
    fn default() -> Trims {
        Trims {
            button_styles: vec![ButtonStyle::new(0, "Default Button")],
            hole_styles: vec![HoleStyle::new(0, "Default Buttonhole")],
            snap_styles: vec![SnapStyle::new(0, "Default Snap")],
            stitch_styles: vec![StitchStyle::new(0, "Default Topstitch")],
            zip_styles: vec![ZipStyle::new(0, "Default Zipper")],
            pucker_styles: vec![PuckerStyle::new(0, "Default Puckering")],
            fasteners: Vec::new(),
            stitches: Vec::new(),
            pipings: Vec::new(),
            bindings: Vec::new(),
            zippers: Vec::new(),
            puckers: Vec::new(),
            glues: Vec::new(),
            volumes: Vec::new(),
            lacings: Vec::new(),
            hide_buttons: false,
            hide_piping: false,
            hide_stitches: false,
            hide_puckers: false,
        }
    }
}

/// The ranges sizes must stay within, shared by the file reader and the commands.
pub mod ranges {
    pub const BUTTON_WIDTH: (f32, f32) = (3.0, 100.0);
    pub const BUTTON_THICKNESS: (f32, f32) = (0.5, 40.0);
    pub const WEIGHT: (f32, f32) = (0.0, 200.0);
    pub const HOLE_SIZE: (f32, f32) = (3.0, 100.0);
    pub const HOLE_BAND: (f32, f32) = (0.5, 10.0);
    pub const SNAP_WIDTH: (f32, f32) = (4.0, 40.0);
    pub const SPACING: (f32, f32) = (0.0, 10.0);
    pub const STITCH_LENGTH: (f32, f32) = (0.3, 50.0);
    pub const STITCH_SPACE: (f32, f32) = (-20.0, 100.0);
    pub const STITCH_THREAD: (f32, f32) = (0.05, 5.0);
    pub const STITCH_WIDTH: (f32, f32) = (0.5, 30.0);
    pub const PUCKER_WIDTH: (f32, f32) = (2.0, 60.0);
    pub const PUCKER_DENSITY: (f32, f32) = (2.0, 60.0);
    pub const PUCKER_INTENSITY: (f32, f32) = (0.05, 5.0);
    pub const ROWS: (f32, f32) = (1.0, 10.0);
    pub const ROW_GAP: (f32, f32) = (0.2, 100.0);
    pub const OFFSET: (f32, f32) = (0.0, 200.0);
    pub const LIFT: (f32, f32) = (-5.0, 50.0);
    pub const GAUGE: (f32, f32) = (2.0, 15.0);
    pub const TAPE: (f32, f32) = (5.0, 50.0);
    pub const PART_SIZE: (f32, f32) = (0.3, 3.0);
    pub const PIPING_WIDTH: (f32, f32) = (0.5, 30.0);
    pub const BINDING_WIDTH: (f32, f32) = (1.0, 50.0);
    pub const FINENESS: (f32, f32) = (1.0, 50.0);
    /// A binding strip's length as a share of its edge's.
    pub const STRIP_LENGTH: (f32, f32) = (0.5, 2.0);
    pub const STRIP_GAP: (f32, f32) = (0.0, 10.0);
    /// From the start of one stitch to the start of the next: no less, or there is no end to them.
    pub const SHORTEST_PITCH: f32 = 0.3;
}

impl Run {
    /// The whole of one edge.
    pub fn edge(pattern: Id, point: Id) -> Run {
        Run { pattern, from: point, from_at: 0.0, to: point, to_at: 1.0 }
    }

    /// The edges of the path a point starts one of, in order, and whether the last joins the first.
    fn path(pattern: &Pattern, point: Id) -> Option<(Vec<Id>, bool)> {
        if pattern.point_index(point).is_some() {
            return Some((pattern.points.iter().map(|p| p.id).collect(), true));
        }
        pattern.inner.iter().find_map(|l| {
            let edges: Vec<Id> = l.points[..l.edge_count()].iter().map(|p| p.id).collect();
            edges.contains(&point).then_some((edges, l.closed))
        })
    }

    /// Its ends with a place at a corner always said as the start of a run and the end of one are.
    pub fn tidy(mut self, pattern: &Pattern) -> Run {
        // The edge after one on its path, or the one before it; none past the end of an open line.
        let beside = |point: Id, after: bool| {
            let (edges, closed) = Run::path(pattern, point)?;
            let (i, n) = (edges.iter().position(|e| *e == point)?, edges.len());
            let last = if after { i + 1 == n } else { i == 0 };
            (closed || !last).then(|| edges[if after { i + 1 } else { i + n - 1 } % n])
        };
        if self.from_at >= 1.0 {
            if let Some(point) = beside(self.from, true) {
                (self.from, self.from_at) = (point, 0.0);
            }
        }
        if self.to_at <= 0.0 {
            if let Some(point) = beside(self.to, false) {
                (self.to, self.to_at) = (point, 1.0);
            }
        }
        self
    }

    /// The edges it covers, each with its stretch, in order; `None` when an end is not there, or when
    /// the two are not on one path.
    pub fn stretches(&self, pattern: &Pattern) -> Option<Vec<(Id, [f32; 2])>> {
        let (edges, closed) = Run::path(pattern, self.from)?;
        let n = edges.len();
        let of = |point: Id| edges.iter().position(|e| *e == point);
        let (i, j) = (of(self.from)?, of(self.to)?);
        if i == j && self.from_at < self.to_at {
            return Some(vec![(edges[i], [self.from_at, self.to_at])]);
        }
        if !closed && i >= j {
            return None;
        }
        let mut out = vec![(edges[i], [self.from_at, 1.0])];
        let mut k = (i + 1) % n;
        while k != j {
            out.push((edges[k], [0.0, 1.0]));
            k = (k + 1) % n;
        }
        out.push((edges[j], [0.0, self.to_at]));
        out.retain(|(_, s)| s[1] - s[0] > 1e-5);
        Some(out)
    }

    /// Whether it goes along a line inside the piece.
    pub fn inner(&self, pattern: &Pattern) -> bool {
        pattern.point_index(self.from).is_none()
    }

    /// The line it follows, each edge apart: where two meet there is a corner.
    pub fn lines(&self, pattern: &Pattern) -> Vec<Vec<Vec2>> {
        self.stretches(pattern)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(e, s)| Some(geom::part(&pattern.line_of(e)?, s[0], s[1])))
            .filter(|l| geom::polyline_length(l) > 1e-3)
            .collect()
    }

    /// The same as one line.
    pub fn line(&self, pattern: &Pattern) -> Vec<Vec2> {
        let mut out: Vec<Vec2> = Vec::new();
        for l in self.lines(pattern) {
            out.extend_from_slice(&l[usize::from(!out.is_empty())..]);
        }
        out
    }

    /// Whether it ends where it starts.
    pub fn closed(&self, pattern: &Pattern) -> bool {
        let line = self.line(pattern);
        matches!((line.first(), line.last()), (Some(a), Some(b)) if line.len() > 3 && a.distance(*b) < 1e-2)
    }

    pub fn length(&self, pattern: &Pattern) -> f32 {
        self.lines(pattern).iter().map(|l| geom::polyline_length(l)).sum()
    }

    /// The edge was cut in two at share `at`; the part after it starts at `new`.
    pub(crate) fn split(&mut self, edge: Id, at: f32, new: Id) {
        let after = |v: f32| ((v - at) / (1.0 - at)).clamp(0.0, 1.0);
        if self.from == edge {
            if self.from_at >= at - 1e-5 {
                (self.from, self.from_at) = (new, after(self.from_at));
            } else {
                self.from_at = (self.from_at / at).clamp(0.0, 1.0);
            }
        }
        if self.to == edge {
            if self.to_at > at + 1e-5 {
                (self.to, self.to_at) = (new, after(self.to_at));
            } else {
                self.to_at = (self.to_at / at).clamp(0.0, 1.0);
            }
        }
    }

    /// The piece was mirrored: edges that were renamed run the other way now. Returns whether they were:
    /// an open line inside keeps its names and its way, and what was on its left is on its right.
    pub(crate) fn mirror(&mut self, renamed: &[(Id, Id)]) -> bool {
        let now = |old: Id| renamed.iter().find(|(o, _)| *o == old).map(|(_, n)| *n);
        let (Some(from), Some(to)) = (now(self.to), now(self.from)) else { return false };
        (self.from_at, self.to_at) = (1.0 - self.to_at, 1.0 - self.from_at);
        (self.from, self.to) = (from, to);
        true
    }
}

/// The thickness in millimetres of a thread given as the trade numbers it: `tex`, `tkt`, `nm`, `den`.
/// Taken as spun polyester, which fills six tenths of its round.
pub fn thread_thickness(number: f32, unit: &str) -> f32 {
    let tex = match unit {
        "tkt" => 3000.0 / number.max(1e-3),
        "nm" => 1000.0 / number.max(1e-3),
        "den" => number / 9.0,
        "tex" => number,
        _ => return number,
    };
    // A kilometre of it weighs `tex` grams, and a cubic millimetre of thread 0.6 times 1.38 mg.
    (4.0 * tex * 1.0e-3 / (std::f32::consts::PI * 0.6 * 1.38)).sqrt()
}

pub const THREAD_UNITS: &[&str] = &["mm", "tex", "tkt", "nm", "den"];

/// What the default style of each kind is called where things are named by an identifier of their own
/// (a colourway, a price): its number, 0, is every kind's. No document gets this far.
const DEFAULT_ITEMS: Id = Id::MAX - 16;

/// What a style is called where things are named by an identifier of their own.
pub fn style_item(kind: StyleKind, style: Id) -> Id {
    if style == 0 {
        DEFAULT_ITEMS + kind as Id
    } else {
        style
    }
}

/// A style as production sees it: something with a name, colours and a price.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleItem {
    pub item: Id,
    pub kind: StyleKind,
    pub style: Id,
    pub name: String,
    /// The maker's number for it, where it has one.
    pub number: String,
    pub color: [f32; 3],
    /// Its other colours: a button's thread; a zipper's tape and slider.
    pub more: [Option<[f32; 3]>; 2],
}

/// What the simulation feels of a zipper in use: its halves, how they run, where the slider is, its
/// gauge and what its hardware weighs.
type HeldZip = (Run, Run, [bool; 2], f32, (f32, [f32; 3]));

impl Trims {
    /// The styles the garment uses, each kind in its order.
    pub fn style_items(&self) -> Vec<StyleItem> {
        let mut out = Vec::new();
        let mut add = |kind: StyleKind, style: Id, name: &str, number: &str, color, more| {
            if self.uses(kind, style) > 0 {
                let item = style_item(kind, style);
                let (name, number) = (name.to_string(), number.to_string());
                out.push(StyleItem { item, kind, style, name, number, color, more });
            }
        };
        for s in &self.button_styles {
            add(StyleKind::Button, s.id, &s.name, &s.item, s.color, [s.thread_color, None]);
        }
        for s in &self.hole_styles {
            add(StyleKind::Hole, s.id, &s.name, "", s.color, [None; 2]);
        }
        for s in &self.snap_styles {
            add(StyleKind::Snap, s.id, &s.name, &s.item, s.color, [None; 2]);
        }
        for s in &self.stitch_styles {
            add(StyleKind::Stitch, s.id, &s.name, "", s.color, [None; 2]);
        }
        for s in &self.zip_styles {
            let more = [Some(s.tape_color), Some(s.pull_color)];
            add(StyleKind::Zip, s.id, &s.name, &s.item, s.color, more);
        }
        out
    }

    /// Gives a style, named as `StyleItem` does, its colours.
    pub fn paint(&mut self, item: Id, color: [f32; 3], more: [Option<[f32; 3]>; 2]) {
        let Some(s) = self.style_items().into_iter().find(|s| s.item == item) else { return };
        macro_rules! find {
            ($list:ident) => {
                self.$list.iter_mut().filter(|x| x.id == s.style)
            };
        }
        match s.kind {
            StyleKind::Button => {
                find!(button_styles).for_each(|x| (x.color, x.thread_color) = (color, more[0]))
            }
            StyleKind::Hole => find!(hole_styles).for_each(|x| x.color = color),
            StyleKind::Snap => find!(snap_styles).for_each(|x| x.color = color),
            StyleKind::Stitch => find!(stitch_styles).for_each(|x| x.color = color),
            StyleKind::Zip => find!(zip_styles).for_each(|x| {
                x.color = color;
                x.tape_color = more[0].unwrap_or(x.tape_color);
                x.pull_color = more[1].unwrap_or(x.pull_color);
            }),
            // Puckering takes the colour of the cloth it is on.
            StyleKind::Pucker => {}
        }
    }

    pub fn button_style(&self, id: Id) -> &ButtonStyle {
        self.button_styles.iter().find(|s| s.id == id).unwrap_or(&self.button_styles[0])
    }

    pub fn hole_style(&self, id: Id) -> &HoleStyle {
        self.hole_styles.iter().find(|s| s.id == id).unwrap_or(&self.hole_styles[0])
    }

    pub fn snap_style(&self, id: Id) -> &SnapStyle {
        self.snap_styles.iter().find(|s| s.id == id).unwrap_or(&self.snap_styles[0])
    }

    pub fn stitch_style(&self, id: Id) -> &StitchStyle {
        self.stitch_styles.iter().find(|s| s.id == id).unwrap_or(&self.stitch_styles[0])
    }

    pub fn pucker_style(&self, id: Id) -> &PuckerStyle {
        self.pucker_styles.iter().find(|s| s.id == id).unwrap_or(&self.pucker_styles[0])
    }

    pub fn zip_style(&self, id: Id) -> &ZipStyle {
        self.zip_styles.iter().find(|s| s.id == id).unwrap_or(&self.zip_styles[0])
    }

    pub fn fastener(&self, id: Id) -> Option<&Fastener> {
        self.fasteners.iter().find(|f| f.id == id)
    }

    pub fn fastener_mut(&mut self, id: Id) -> Option<&mut Fastener> {
        self.fasteners.iter_mut().find(|f| f.id == id)
    }

    /// The button fastened to a buttonhole, or the stud to a socket.
    pub fn fastened_by(&self, id: Id) -> Option<&Fastener> {
        self.fasteners.iter().find(|f| f.to == Some(id))
    }

    /// Those held together: a button and its buttonhole, a stud and its socket, both switched on.
    pub fn fastenings(&self) -> impl Iterator<Item = (&Fastener, &Fastener)> {
        self.fasteners.iter().filter_map(|f| {
            let to = self.fastener(f.to?)?;
            (f.active && to.active).then_some((f, to))
        })
    }

    /// Where a fastener takes hold of its piece: for a buttonhole, the place along its slit.
    pub fn hold_point(&self, f: &Fastener) -> Vec2 {
        if f.part != Part::Hole {
            return f.at;
        }
        let along = (f.bind - 0.5) * self.hole_style(f.style).size;
        f.at + v2(along, 0.0).rotated(f.angle.to_radians())
    }

    /// All of it that the cloth feels: what is closed, and what weighs on it where.
    pub fn holds(&self) -> impl PartialEq + '_ {
        let weighs: Vec<(Id, Vec2, f32)> = self
            .fasteners
            .iter()
            .filter(|f| f.active && f.part != Part::Hole)
            .map(|f| {
                let button = f.part == Part::Button;
                let grams =
                    if button { self.button_style(f.style).weight } else { self.snap_style(f.style).weight };
                (f.pattern, f.at, grams)
            })
            .collect();
        let closed: Vec<(Id, Vec2, Id, Vec2)> =
            self.fastenings().map(|(f, to)| (f.pattern, f.at, to.pattern, self.hold_point(to))).collect();
        let zips: Vec<HeldZip> = self
            .zippers
            .iter()
            .filter(|z| z.active)
            .map(|z| {
                (
                    z.a,
                    z.b,
                    [z.flip, z.reverse],
                    z.slider,
                    (self.zip_style(z.style).gauge, self.zip_style(z.style).weights),
                )
            })
            .collect();
        let frozen: Vec<(Id, Vec2)> =
            self.fasteners.iter().filter(|f| f.frozen).map(|f| (f.pattern, f.at)).collect();
        let still: Vec<(Run, Run)> = self.zippers.iter().filter(|z| z.frozen).map(|z| (z.a, z.b)).collect();
        (weighs, closed, zips, frozen, still)
    }

    /// The ids of all the styles of a kind, in their order.
    pub fn style_ids(&self, kind: StyleKind) -> Vec<Id> {
        match kind {
            StyleKind::Button => self.button_styles.iter().map(|s| s.id).collect(),
            StyleKind::Hole => self.hole_styles.iter().map(|s| s.id).collect(),
            StyleKind::Snap => self.snap_styles.iter().map(|s| s.id).collect(),
            StyleKind::Stitch => self.stitch_styles.iter().map(|s| s.id).collect(),
            StyleKind::Zip => self.zip_styles.iter().map(|s| s.id).collect(),
            StyleKind::Pucker => self.pucker_styles.iter().map(|s| s.id).collect(),
        }
    }

    /// How many things on the garment use a style.
    pub fn uses(&self, kind: StyleKind, id: Id) -> usize {
        match kind {
            StyleKind::Stitch => {
                self.stitches.iter().filter(|s| s.style == id).count()
                    + self.bindings.iter().filter(|b| b.stitch == Some(id)).count()
            }
            StyleKind::Zip => self.zippers.iter().filter(|z| z.style == id).count(),
            StyleKind::Pucker => self.puckers.iter().filter(|x| x.style == id).count(),
            _ => self.fasteners.iter().filter(|f| f.part.style_kind() == kind && f.style == id).count(),
        }
    }

    // ---- keeping in step with the pieces ------------------------------------------------------

    pub(crate) fn runs(&mut self) -> impl Iterator<Item = &mut Run> {
        let halves = self.zippers.iter_mut().flat_map(|z| [&mut z.a, &mut z.b]);
        self.stitches
            .iter_mut()
            .map(|s| &mut s.run)
            .chain(self.pipings.iter_mut().map(|p| &mut p.run))
            .chain(self.bindings.iter_mut().map(|b| &mut b.run))
            .chain(self.puckers.iter_mut().map(|x| &mut x.run))
            .chain(halves)
    }

    /// After any change to the pieces or the fabrics: what lay on something that is gone goes too,
    /// rows follow their edge, and nothing names what is not there.
    pub fn settle(&mut self, patterns: &[Pattern], fabrics: &[Fabric]) {
        let piece = |id: Id| patterns.iter().find(|p| p.id == id);
        let alive = |r: &Run| piece(r.pattern).is_some_and(|p| !r.lines(p).is_empty());
        self.stitches.retain(|s| alive(&s.run));
        self.pipings.retain(|p| alive(&p.run));
        self.bindings.retain(|b| alive(&b.run));
        self.puckers.retain(|x| alive(&x.run));
        // A glue goes with either of its pieces, or with the shape that was its area.
        self.glues.retain(|g| {
            piece(g.base).is_some()
                && piece(g.piece)
                    .is_some_and(|p| g.shape.is_none_or(|s| p.inner.iter().any(|l| l.id == s && l.closed)))
        });
        self.zippers.retain(|z| alive(&z.a) && alive(&z.b));
        // A lacing goes with its cord; a hole that is gone is left out, and with fewer than two the cord
        // goes through nothing.
        for l in self.lacings.iter_mut() {
            l.holes.retain(|h| piece(h.pattern).is_some_and(|p| h.on(p)));
        }
        self.lacings.retain(|l| piece(l.piece).is_some() && l.holes.len() > 1);
        self.fasteners.retain(|f| piece(f.pattern).is_some());
        for f in self.fasteners.iter_mut() {
            let Some(row) = f.row else { continue };
            match piece(f.pattern).and_then(|p| row_point(p, &row)) {
                Some(at) => f.at = at,
                None => f.row = None,
            }
        }
        let there: Vec<(Id, Part)> = self.fasteners.iter().map(|f| (f.id, f.part)).collect();
        for f in self.fasteners.iter_mut() {
            f.to = f.to.filter(|to| there.contains(&(*to, f.part.partner())));
        }
        let first = fabrics.first().map_or(0, |f| f.id);
        let cloth = self.pipings.iter_mut().map(|p| &mut p.fabric);
        for fabric in cloth.chain(self.bindings.iter_mut().map(|b| &mut b.fabric)) {
            if !fabrics.iter().any(|f| f.id == *fabric) {
                *fabric = first;
            }
        }
    }

    /// An edge was cut in two at a share of its length; the part after the cut starts at `new`.
    pub fn split(&mut self, pattern: Id, edge: Id, at: f32, new: Id) {
        self.runs().filter(|r| r.pattern == pattern).for_each(|r| r.split(edge, at, new));
        for f in self.fasteners.iter_mut().filter(|f| f.pattern == pattern) {
            if let Some(row) = f.row.as_mut().filter(|r| r.point == edge) {
                if row.share >= at {
                    (row.point, row.share) = (new, ((row.share - at) / (1.0 - at)).clamp(0.0, 1.0));
                } else {
                    row.share /= at;
                }
            }
        }
    }

    /// A piece was mirrored; `renamed` says what each edge is called now.
    pub fn mirror(&mut self, pattern: Id, horizontal: bool, renamed: &[(Id, Id)]) {
        let now = |old: Id| renamed.iter().find(|(o, _)| *o == old).map(|(_, n)| *n);
        for s in self.stitches.iter_mut().filter(|s| s.run.pattern == pattern) {
            if s.run.mirror(renamed) {
                s.extend.swap(0, 1);
            } else {
                s.other_side = !s.other_side;
            }
        }
        for p in self.pipings.iter_mut().filter(|p| p.run.pattern == pattern) {
            p.run.mirror(renamed);
        }
        for x in self.puckers.iter_mut().filter(|x| x.run.pattern == pattern) {
            if x.run.mirror(renamed) {
                x.extend.swap(0, 1);
            } else {
                // An open line inside keeps its way, so what was on its left is on its right.
                x.sides = match x.sides {
                    Sides::One => Sides::Other,
                    Sides::Other => Sides::One,
                    Sides::Both => Sides::Both,
                };
            }
        }
        for b in self.bindings.iter_mut().filter(|b| b.run.pattern == pattern) {
            b.run.mirror(renamed);
        }
        for z in self.zippers.iter_mut() {
            // Each half that now runs the other way is walked from its other end, or the zipper would
            // join other points than before.
            let turned = [&mut z.a, &mut z.b].map(|r| r.pattern == pattern && r.mirror(renamed));
            z.flip ^= turned[0] != turned[1];
            z.reverse ^= turned[0];
        }
        for f in self.fasteners.iter_mut().filter(|f| f.pattern == pattern) {
            f.at = if horizontal { v2(-f.at.x, f.at.y) } else { v2(f.at.x, -f.at.y) };
            // The slit's two ends change places with the sides of the piece.
            (f.angle, f.bind) = (-f.angle, if horizontal { 1.0 - f.bind } else { f.bind });
            if let Some(row) = f.row.as_mut() {
                match now(row.point) {
                    Some(point) => (row.point, row.share) = (point, 1.0 - row.share),
                    None => row.inset = -row.inset,
                }
            }
        }
    }

    /// Part of a pattern became another: what lies on the edges that moved, or at the places that did,
    /// goes with it. See `Document::hand_over`.
    pub fn hand_over(
        &mut self,
        from: Id,
        to: Id,
        edges: &std::collections::BTreeSet<Id>,
        there: &dyn Fn(Vec2) -> bool,
    ) {
        for r in self.runs().filter(|r| r.pattern == from && edges.contains(&r.from)) {
            r.pattern = to;
        }
        for f in self.fasteners.iter_mut().filter(|f| f.pattern == from) {
            if f.row.map_or_else(|| there(f.at), |r| edges.contains(&r.point)) {
                f.pattern = to;
            }
        }
    }

    /// Cuts in two, at some corners of a piece, whatever goes round them: the piece is about to be cut
    /// there. A zipper is left whole.
    pub fn break_at(&mut self, p: &Pattern, corners: &[Id], new_id: &mut dyn FnMut() -> Id) {
        let parts = |run: &Run| -> Vec<Run> {
            let mut out: Vec<Run> = Vec::new();
            for (edge, span) in run.stretches(p).unwrap_or_default() {
                match out.last_mut() {
                    Some(last) if !corners.contains(&edge) => (last.to, last.to_at) = (edge, span[1]),
                    _ => out.push(Run { from: edge, from_at: span[0], to: edge, to_at: span[1], ..*run }),
                }
            }
            out
        };
        macro_rules! cut {
            ($list:ident) => {
                let mut more = Vec::new();
                for x in self.$list.iter_mut().filter(|x| x.run.pattern == p.id) {
                    let mut runs = parts(&x.run).into_iter();
                    let Some(first) = runs.next() else { continue };
                    for run in runs {
                        let mut c = x.clone();
                        (c.id, c.run) = (new_id(), run);
                        more.push(c);
                    }
                    x.run = first;
                }
                self.$list.extend(more);
            };
        }
        cut!(stitches);
        cut!(pipings);
        cut!(bindings);
        cut!(puckers);
    }

    pub fn scale(&mut self, pattern: Id, fx: f32, fy: f32) {
        for f in self.fasteners.iter_mut().filter(|f| f.pattern == pattern) {
            f.at = v2(f.at.x * fx, f.at.y * fy);
        }
    }

    /// Two pieces became one along an edge of each: the second's trims move to the first, `place`d and
    /// turned by `angle` degrees; its edge `next` is now called what the first's joint was. What ran
    /// along the joint goes with it.
    pub fn join(&mut self, (a, b): (EdgeRef, EdgeRef), next: Id, place: &dyn Fn(Vec2) -> Vec2, angle: f32) {
        let whole = |r: &Run| {
            let on = |e: EdgeRef| r.pattern == e.pattern && r.from == e.point && r.to == e.point;
            !on(a) && !on(b)
        };
        self.stitches.retain(|s| whole(&s.run));
        self.pipings.retain(|p| whole(&p.run));
        self.bindings.retain(|x| whole(&x.run));
        self.puckers.retain(|x| whole(&x.run));
        self.zippers.retain(|z| whole(&z.a) && whole(&z.b));
        for f in self.fasteners.iter_mut() {
            f.row = f.row.filter(|r| r.point != a.point && r.point != b.point);
        }
        let now = |id: Id| if id == next { a.point } else { id };
        for r in self.runs().filter(|r| r.pattern == b.pattern) {
            (r.pattern, r.from, r.to) = (a.pattern, now(r.from), now(r.to));
        }
        for f in self.fasteners.iter_mut().filter(|f| f.pattern == b.pattern) {
            (f.pattern, f.at, f.angle) = (a.pattern, place(f.at), f.angle + angle);
            if let Some(row) = f.row.as_mut() {
                row.point = now(row.point);
            }
        }
    }

    /// Puts on a copy of a piece what its original has; `points` says what each of its points is
    /// called in the copy. Zippers join two pieces, so they are not copied, nor is what is fastened.
    pub fn copy_piece(&mut self, from: Id, to: Id, points: &[(Id, Id)], new_id: &mut dyn FnMut() -> Id) {
        let now = |old: Id| points.iter().find(|(o, _)| *o == old).map_or(old, |(_, n)| *n);
        let run = |r: &Run| Run { pattern: to, from: now(r.from), to: now(r.to), ..*r };
        let mut groups: Vec<(Id, Id)> = Vec::new();
        let mut made = Vec::new();
        for f in self.fasteners.iter().filter(|f| f.pattern == from) {
            let id = new_id();
            let row = f.row.map(|r| {
                let group = match groups.iter().find(|g| g.0 == r.group) {
                    Some(g) => g.1,
                    None => {
                        groups.push((r.group, id));
                        id
                    }
                };
                InRow { group, point: now(r.point), ..r }
            });
            made.push(Fastener { id, pattern: to, to: None, row, ..*f });
        }
        self.fasteners.extend(made);
        macro_rules! copy {
            ($list:ident) => {
                let made: Vec<_> = self
                    .$list
                    .iter()
                    .filter(|x| x.run.pattern == from)
                    .map(|x| {
                        let mut c = x.clone();
                        (c.id, c.run) = (new_id(), run(&x.run));
                        c
                    })
                    .collect();
                self.$list.extend(made);
            };
        }
        copy!(stitches);
        copy!(pipings);
        copy!(bindings);
        copy!(puckers);
    }
}

/// Where a fastener of a row is, or `None` when its edge is gone.
pub fn row_point(p: &Pattern, row: &InRow) -> Option<Vec2> {
    let line = p.line_of(row.point)?;
    let (here, along) = geom_at(&line, row.share);
    // Outlines run counter-clockwise: the inside is to the left.
    Some(here + along.perp() * row.inset)
}

/// A point of a line at a share of its length, and the way the line runs there.
pub fn geom_at(line: &[Vec2], share: f32) -> (Vec2, Vec2) {
    let d = 0.5 / geom::polyline_length(line).max(1.0);
    let along = geom::point_at(line, (share + d).min(1.0)) - geom::point_at(line, (share - d).max(0.0));
    (geom::point_at(line, share), along.normalized())
}

// ---- the project file -------------------------------------------------------------------------

fn color_json(c: [f32; 3]) -> Json {
    Json::str(color_to_hex(c))
}

impl Run {
    fn to_json(self) -> Json {
        Json::obj()
            .with("pattern", self.pattern.into())
            .with("from", self.from.into())
            .with("fromAt", self.from_at.into())
            .with("to", self.to.into())
            .with("toAt", self.to_at.into())
    }
}

/// Reads one object of the file, remembering where it is for what it says when it is wrong.
pub struct Reader<'a> {
    pub(crate) json: &'a Json,
    pub(crate) path: String,
}

impl<'a> Reader<'a> {
    pub fn new(json: &'a Json, path: &str) -> Result<Reader<'a>, String> {
        match json {
            Json::Obj(_) => Ok(Reader { json, path: path.to_string() }),
            _ => Err(format!("{path} is not an object")),
        }
    }

    pub(crate) fn wrong<T>(&self, key: &str, what: &str) -> Result<T, String> {
        Err(format!("{}.{key} {what}", self.path))
    }

    /// A number that has to be within a range, or a default when it is not said.
    pub(crate) fn num(&self, key: &str, (lo, hi): (f32, f32), default: f32) -> Result<f32, String> {
        match self.json.get(key) {
            None => Ok(default),
            Some(v) => match v.as_f32() {
                Some(n) if n.is_finite() && n >= lo && n <= hi => Ok(n),
                _ => self.wrong(key, &format!("is not a number from {lo} to {hi}")),
            },
        }
    }

    pub(crate) fn id(&self, key: &str) -> Result<Id, String> {
        match self.json.get(key).and_then(Json::as_u32) {
            Some(v) if v > 0 => Ok(v),
            _ => self.wrong(key, "is not an identifier"),
        }
    }

    pub(crate) fn flag(&self, key: &str, default: bool) -> Result<bool, String> {
        match self.json.get(key) {
            None => Ok(default),
            Some(v) => match v.as_bool() {
                Some(b) => Ok(b),
                None => self.wrong(key, "is not true or false"),
            },
        }
    }

    pub(crate) fn text(&self, key: &str) -> String {
        let text = self.json.get(key).and_then(Json::as_str).unwrap_or("");
        text.chars().filter(|c| !c.is_control()).take(120).collect()
    }

    pub(crate) fn color(&self, key: &str, default: [f32; 3]) -> Result<[f32; 3], String> {
        match self.json.get(key) {
            None => Ok(default),
            Some(v) => match v.as_str().and_then(color_from_hex) {
                Some(c) => Ok(c),
                None => self.wrong(key, "is not a colour like #a1b2c3"),
            },
        }
    }

    pub(crate) fn word<T>(&self, key: &str, from: fn(&str) -> Option<T>, default: T) -> Result<T, String> {
        match self.json.get(key) {
            None => Ok(default),
            Some(v) => match v.as_str().and_then(from) {
                Some(w) => Ok(w),
                None => self.wrong(key, "is not one of the words it may be"),
            },
        }
    }

    pub(crate) fn list(&self, key: &str, most: usize) -> Result<Vec<Reader<'a>>, String> {
        let Some(v) = self.json.get(key) else { return Ok(Vec::new()) };
        match v.as_array() {
            Some(list) if list.len() <= most => list
                .iter()
                .enumerate()
                .map(|(i, j)| Reader::new(j, &format!("{}.{key}[{i}]", self.path)))
                .collect(),
            Some(_) => self.wrong(key, &format!("has more than {most} items")),
            None => self.wrong(key, "is not a list"),
        }
    }

    /// So many numbers, none further than anything of a garment can be.
    pub(crate) fn numbers<const N: usize>(&self, key: &str) -> Result<[f32; N], String> {
        let mut out = [0.0; N];
        match self.json.get(key).and_then(Json::as_array) {
            Some(list) if list.len() == N => {
                for (slot, v) in out.iter_mut().zip(list) {
                    match v.as_f32().filter(|n| n.is_finite() && n.abs() <= limits::COORD) {
                        Some(n) => *slot = n,
                        None => return self.wrong(key, "has something that is not a number in range"),
                    }
                }
                Ok(out)
            }
            _ => self.wrong(key, &format!("is not {N} numbers")),
        }
    }

    fn run(&self, key: &str, patterns: &[Pattern]) -> Result<Run, String> {
        let o = Reader::new(self.json.get(key).unwrap_or(&Json::Null), &format!("{}.{key}", self.path))?;
        let share = (0.0, 1.0);
        let run = Run {
            pattern: o.id("pattern")?,
            from: o.id("from")?,
            from_at: o.num("fromAt", share, 0.0)?,
            to: o.id("to")?,
            to_at: o.num("toAt", share, 1.0)?,
        };
        let piece = patterns.iter().find(|p| p.id == run.pattern);
        match piece {
            Some(p) if !run.lines(p).is_empty() => Ok(run),
            _ => Err(format!("{} names a part of an outline that does not exist", o.path)),
        }
    }
}

/// One kind of style, to and from the file. The same is used to keep a style in a file of its own.
macro_rules! style_io {
    ($style:ident, |$s:ident| $write:expr, |$o:ident, $d:ident| { $($field:ident: $read:expr),* $(,)? }) => {
        impl $style {
            pub fn to_json(&self) -> Json {
                let $s = self;
                Json::obj().with("id", $s.id.into()).with("name", Json::str(&$s.name)).pipe($write)
            }

            /// Reads everything but the id, which is the caller's to give.
            pub fn read($o: &Reader<'_>, id: Id) -> Result<$style, String> {
                let $d = $style::new(id, &clean_name(&$o.text("name")));
                Ok($style { $($field: $read,)* ..$d })
            }
        }
    };
}

trait Pipe {
    fn pipe(self, f: impl FnOnce(Json) -> Json) -> Json;
}

impl Pipe for Json {
    fn pipe(self, f: impl FnOnce(Json) -> Json) -> Json {
        f(self)
    }
}

style_io!(
    ButtonStyle,
    |s| |j: Json| j
        .with("item", Json::str(&s.item))
        .with("shape", Json::str(s.shape.key()))
        .with("width", s.width.into())
        .with("thickness", s.thickness.into())
        .with("holes", s.holes.into())
        .with("thread", Json::str(s.thread.key()))
        .with("color", color_json(s.color))
        .with("shine", s.shine.into())
        .with("threadColor", s.thread_color.map_or(Json::Null, color_json))
        .with("weight", s.weight.into())
        .with("link", s.link.into()),
    |o, d| {
        item: o.text("item"),
        shape: o.word("shape", ButtonShape::from_key, d.shape)?,
        width: o.num("width", ranges::BUTTON_WIDTH, d.width)?,
        thickness: o.num("thickness", ranges::BUTTON_THICKNESS, d.thickness)?,
        holes: match o.num("holes", (0.0, 4.0), 4.0)? { h if h >= 3.0 => 4, h if h >= 1.0 => 2, _ => 0 },
        thread: o.word("thread", Thread::from_key, d.thread)?,
        color: o.color("color", d.color)?,
        shine: o.num("shine", (0.0, 1.0), d.shine)?,
        thread_color: match o.json.get("threadColor") {
            Some(Json::Null) | None => None,
            Some(_) => Some(o.color("threadColor", d.color)?),
        },
        weight: o.num("weight", ranges::WEIGHT, d.weight)?,
        link: o.flag("link", d.link)?,
    }
);

style_io!(
    HoleStyle,
    |s| |j: Json| j
        .with("shape", Json::str(s.shape.key()))
        .with("size", s.size.into())
        .with("band", s.band.into())
        .with("color", color_json(s.color)),
    |o, d| {
        shape: o.word("shape", HoleShape::from_key, d.shape)?,
        size: o.num("size", ranges::HOLE_SIZE, d.size)?,
        band: o.num("band", ranges::HOLE_BAND, d.band)?,
        color: o.color("color", d.color)?,
    }
);

style_io!(
    SnapStyle,
    |s| |j: Json| j
        .with("item", Json::str(&s.item))
        .with("width", s.width.into())
        .with("spacing", s.spacing.into())
        .with("color", color_json(s.color))
        .with("weight", s.weight.into()),
    |o, d| {
        item: o.text("item"),
        width: o.num("width", ranges::SNAP_WIDTH, d.width)?,
        spacing: o.num("spacing", ranges::SPACING, d.spacing)?,
        color: o.color("color", d.color)?,
        weight: o.num("weight", ranges::WEIGHT, d.weight)?,
    }
);

style_io!(
    StitchStyle,
    |s| |j: Json| j
        .with("kind", Json::str(s.kind.key()))
        .with("preset", s.preset_key().map_or(Json::Null, Json::str))
        .with("length", s.length.into())
        .with("space", s.space.into())
        .with("thread", s.thread.into())
        .with("width", s.width.into())
        .with("rows", s.rows.into())
        .with("gap", s.gap.into())
        .with("offset", s.offset.into())
        .with("color", color_json(s.color))
        .with("face", Json::str(s.face.key())),
    |o, d| {
        kind: o.word("kind", StitchKind::from_key, d.kind)?,
        length: o.num("length", ranges::STITCH_LENGTH, d.length)?,
        space: {
            let least = ranges::SHORTEST_PITCH - o.num("length", ranges::STITCH_LENGTH, d.length)?;
            o.num("space", (least.max(ranges::STITCH_SPACE.0), ranges::STITCH_SPACE.1), d.space)?
        },
        thread: o.num("thread", ranges::STITCH_THREAD, d.thread)?,
        width: o.num("width", ranges::STITCH_WIDTH, d.width)?,
        rows: o.num("rows", ranges::ROWS, d.rows as f32)?.round() as u32,
        gap: o.num("gap", ranges::ROW_GAP, d.gap)?,
        offset: o.num("offset", ranges::OFFSET, d.offset)?,
        color: o.color("color", d.color)?,
        face: o.word("face", Face::from_key, d.face)?,
    }
);

style_io!(
    ZipStyle,
    |s| |j: Json| j
        .with("item", Json::str(&s.item))
        .with("supplier", Json::str(&s.supplier))
        .with("teeth", Json::str(s.teeth.key()))
        .with("gauge", s.gauge.into())
        .with("tape", s.tape.into())
        .with("slider", s.slider.into())
        .with("puller", s.puller.into())
        .with("stopper", s.stopper.into())
        .with("color", color_json(s.color))
        .with("tapeColor", color_json(s.tape_color))
        .with("pullColor", color_json(s.pull_color))
        .with("weights", Json::Arr(s.weights.map(Json::from).to_vec()))
        .with("parts", Json::Arr(s.parts.iter().map(Json::str).collect())),
    |o, d| {
        item: o.text("item"),
        supplier: o.text("supplier"),
        teeth: o.word("teeth", Teeth::from_key, d.teeth)?,
        gauge: o.num("gauge", ranges::GAUGE, d.gauge)?,
        tape: o.num("tape", ranges::TAPE, d.tape)?,
        slider: o.num("slider", ranges::PART_SIZE, d.slider)?,
        puller: o.num("puller", ranges::PART_SIZE, d.puller)?,
        stopper: o.num("stopper", ranges::PART_SIZE, d.stopper)?,
        color: o.color("color", d.color)?,
        tape_color: o.color("tapeColor", d.tape_color)?,
        pull_color: o.color("pullColor", d.pull_color)?,
        weights: match o.json.get("weights") {
            None => d.weights,
            Some(Json::Arr(list)) if list.len() == 3 => {
                let mut w = [0.0; 3];
                for (k, v) in list.iter().enumerate() {
                    match v.as_f32() {
                        Some(g) if g.is_finite() && (ranges::WEIGHT.0..=ranges::WEIGHT.1).contains(&g) => w[k] = g,
                        _ => return o.wrong("weights", "are not three weights in grams"),
                    }
                }
                w
            }
            Some(_) => return o.wrong("weights", "are not three weights in grams"),
        },
        parts: match o.json.get("parts") {
            None => d.parts.clone(),
            Some(Json::Arr(list)) if list.len() == 5 && list.iter().all(|v| v.as_str().is_some()) => {
                std::array::from_fn(|k| crate::ware::plain(list[k].as_str().unwrap_or("")))
            }
            Some(_) => return o.wrong("parts", "are not five names"),
        },
    }
);

style_io!(
    PuckerStyle,
    |s| |j: Json| j
        .with("look", Json::str(s.look.key()))
        .with("width", s.width.into())
        .with("density", s.density.into())
        .with("intensity", s.intensity.into())
        .with("face", Json::str(s.face.key())),
    |o, d| {
        look: o.word("look", PuckerLook::from_key, d.look)?,
        width: o.num("width", ranges::PUCKER_WIDTH, d.width)?,
        density: o.num("density", ranges::PUCKER_DENSITY, d.density)?,
        intensity: o.num("intensity", ranges::PUCKER_INTENSITY, d.intensity)?,
        face: o.word("face", Face::from_key, d.face)?,
    }
);

fn fastener_json(f: &Fastener) -> Json {
    Json::obj()
        .with("id", f.id.into())
        .with("part", Json::str(f.part.key()))
        .with("pattern", f.pattern.into())
        .with("at", Json::Arr(vec![Json::f32(f.at.x), Json::f32(f.at.y)]))
        .with("style", f.style.into())
        .with("angle", f.angle.into())
        .with("back", f.back.into())
        .with("lift", f.lift.into())
        .with("bind", f.bind.into())
        .with("active", f.active.into())
        .with("frozen", f.frozen.into())
        .with("fastenedTo", f.to.map_or(Json::Null, Json::from))
        .with(
            "row",
            f.row.map_or(Json::Null, |r| {
                Json::obj()
                    .with("group", r.group.into())
                    .with("point", r.point.into())
                    .with("share", r.share.into())
                    .with("inset", r.inset.into())
            }),
        )
}

impl Trims {
    pub fn to_json(&self) -> Json {
        macro_rules! all {
            ($list:ident, $f:expr) => {
                Json::Arr(self.$list.iter().map($f).collect())
            };
        }
        let flags = |e: [bool; 2]| Json::Arr(vec![e[0].into(), e[1].into()]);
        Json::obj()
            .with("buttonStyles", all!(button_styles, ButtonStyle::to_json))
            .with("buttonholeStyles", all!(hole_styles, HoleStyle::to_json))
            .with("snapStyles", all!(snap_styles, SnapStyle::to_json))
            .with("topstitchStyles", all!(stitch_styles, StitchStyle::to_json))
            .with("zipperStyles", all!(zip_styles, ZipStyle::to_json))
            .with("puckeringStyles", all!(pucker_styles, PuckerStyle::to_json))
            .with("fasteners", all!(fasteners, fastener_json))
            .with(
                "topstitches",
                all!(stitches, |s| Json::obj()
                    .with("id", s.id.into())
                    .with("run", s.run.to_json())
                    .with("style", s.style.into())
                    .with("lift", s.lift.into())
                    .with("corner", Json::str(s.corner.key()))
                    .with("extend", flags(s.extend))
                    .with("otherSide", s.other_side.into())),
            )
            .with(
                "pipings",
                all!(pipings, |p| Json::obj()
                    .with("id", p.id.into())
                    .with("name", Json::str(&p.name))
                    .with("item", Json::str(&p.item))
                    .with("run", p.run.to_json())
                    .with("width", p.width.into())
                    .with("fabric", p.fabric.into())
                    .with("fineness", p.fineness.into())
                    .with("capped", p.capped.into())
                    .with("hidden", p.hidden.into())
                    .with("active", p.active.into())
                    .with("frozen", p.frozen.into())),
            )
            .with(
                "bindings",
                all!(bindings, |b| Json::obj()
                    .with("id", b.id.into())
                    .with("name", Json::str(&b.name))
                    .with("run", b.run.to_json())
                    .with("cover", Json::str(b.cover.key()))
                    .with("width", b.width.into())
                    .with("fabric", b.fabric.into())
                    .with("fineness", b.fineness.into())
                    .with("topstitch", b.stitch.map_or(Json::Null, Json::from))
                    .with("active", b.active.into())
                    .with("frozen", b.frozen.into())
                    .with("length", b.length.into())
                    .with("grain", b.grain.into())
                    .with("gap", b.gap.into())),
            )
            .with(
                "zippers",
                all!(zippers, |z| Json::obj()
                    .with("id", z.id.into())
                    .with("a", z.a.to_json())
                    .with("b", z.b.to_json())
                    .with("style", z.style.into())
                    .with("flip", z.flip.into())
                    .with("slider", z.slider.into())
                    .with("reverse", z.reverse.into())
                    .with("otherSide", z.other_side.into())
                    .with("active", z.active.into())
                    .with("frozen", z.frozen.into())
                    .with("hide", Json::Arr(z.hide.map(Json::from).to_vec()))),
            )
            .with("hideButtons", self.hide_buttons.into())
            .with("hidePiping", self.hide_piping.into())
            .with("hideTopstitches", self.hide_stitches.into())
            .with("hidePuckering", self.hide_puckers.into())
            .with("glues", all!(glues, crate::glue::Glue::to_json))
            .with("volumes", all!(volumes, crate::volume::Volume::to_json))
            .with("lacings", all!(lacings, crate::lacing::Lacing::to_json))
            .with(
                "puckering",
                all!(puckers, |x| Json::obj()
                    .with("id", x.id.into())
                    .with("name", Json::str(&x.name))
                    .with("run", x.run.to_json())
                    .with("style", x.style.into())
                    .with("extend", flags(x.extend))
                    .with("offset", x.offset.into())
                    .with("within", x.within.into())
                    .with("lift", x.lift.into())
                    .with("sides", Json::str(x.sides.key()))),
            )
    }

    /// Reads it from a project file, trusting nothing. `ids` receives every identifier used, so that
    /// the document can refuse one used twice.
    pub fn read(
        json: &Json,
        patterns: &[Pattern],
        fabrics: &[Fabric],
        ids: &mut Vec<Id>,
    ) -> Result<Trims, String> {
        let g = Reader::new(json, "trims")?;
        let mut t = Trims::default();
        macro_rules! styles {
            ($list:ident, $key:literal, $style:ident) => {
                let mut read = Vec::new();
                for o in g.list($key, MAX_STYLES)? {
                    let id = o.json.get("id").and_then(Json::as_u32);
                    let Some(id) = id else { return o.wrong("id", "is not a style's number") };
                    if id == 0 && read.iter().any(|s: &$style| s.id == 0) {
                        return o.wrong("id", "is the default style a second time");
                    }
                    if id > 0 {
                        ids.push(id);
                    }
                    read.push($style::read(&o, id)?);
                }
                if let Some(i) = read.iter().position(|s| s.id == 0) {
                    t.$list[0] = read.remove(i);
                }
                t.$list.extend(read);
            };
        }
        styles!(button_styles, "buttonStyles", ButtonStyle);
        styles!(hole_styles, "buttonholeStyles", HoleStyle);
        styles!(snap_styles, "snapStyles", SnapStyle);
        styles!(stitch_styles, "topstitchStyles", StitchStyle);
        styles!(zip_styles, "zipperStyles", ZipStyle);
        styles!(pucker_styles, "puckeringStyles", PuckerStyle);
        let style = |t: &Trims, o: &Reader<'_>, key: &str, kind: StyleKind| -> Result<Id, String> {
            match o.json.get(key).map_or(Some(0), Json::as_u32) {
                Some(id) if t.style_ids(kind).contains(&id) => Ok(id),
                _ => o.wrong(key, "names a style that does not exist"),
            }
        };
        for o in g.list("fasteners", MAX_TRIMS)? {
            let Some(part) = o.json.get("part").and_then(Json::as_str).and_then(Part::from_key) else {
                return o.wrong("part", "is not a kind of fastener");
            };
            let pattern = o.id("pattern")?;
            let Some(piece) = patterns.iter().find(|p| p.id == pattern) else {
                return o.wrong("pattern", "names a pattern that does not exist");
            };
            let far = |v: &Json| v.as_f32().filter(|n| n.is_finite() && n.abs() <= limits::COORD);
            let at = match o.json.get("at").and_then(Json::as_array) {
                Some([x, y]) => far(x).zip(far(y)),
                _ => None,
            };
            let Some((x, y)) = at else { return o.wrong("at", "is not a point of the piece") };
            let row = match o.json.get("row") {
                None | Some(Json::Null) => None,
                Some(r) => {
                    let r = Reader::new(r, &format!("{}.row", o.path))?;
                    let row = InRow {
                        group: r.id("group")?,
                        point: r.id("point")?,
                        share: r.num("share", (0.0, 1.0), 0.0)?,
                        inset: r.num("inset", (-1000.0, 1000.0), 0.0)?,
                    };
                    if piece.edge_slot(row.point).is_none() {
                        return r.wrong("point", "names an edge that does not exist");
                    }
                    Some(row)
                }
            };
            let f = Fastener {
                id: o.id("id")?,
                part,
                pattern,
                at: v2(x, y),
                style: style(&t, &o, "style", part.style_kind())?,
                angle: o.num("angle", (-3600.0, 3600.0), 0.0)?,
                back: o.flag("back", false)?,
                lift: o.num("lift", ranges::LIFT, 0.0)?,
                bind: o.num("bind", (0.0, 1.0), 0.5)?,
                active: o.flag("active", true)?,
                frozen: o.flag("frozen", false)?,
                to: match o.json.get("fastenedTo") {
                    None | Some(Json::Null) => None,
                    Some(_) => Some(o.id("fastenedTo")?),
                },
                row,
            };
            ids.push(f.id);
            t.fasteners.push(f);
        }
        for (i, f) in t.fasteners.iter().enumerate() {
            let Some(to) = f.to else { continue };
            let fits = t.fastener(to).is_some_and(|o| f.part.leads() && o.part == f.part.partner());
            if !fits || t.fasteners[..i].iter().any(|o| o.to == Some(to)) {
                return Err(format!("trims.fasteners[{i}].fastenedTo is nothing it can be fastened to"));
            }
        }
        for o in g.list("topstitches", MAX_TRIMS)? {
            let extend = match o.json.get("extend").map(Json::as_array) {
                None => [true; 2],
                Some(Some([a, b])) => [a.as_bool().unwrap_or(true), b.as_bool().unwrap_or(true)],
                Some(_) => return o.wrong("extend", "is not a pair of true or false"),
            };
            t.stitches.push(Topstitch {
                id: o.id("id")?,
                run: o.run("run", patterns)?,
                style: style(&t, &o, "style", StyleKind::Stitch)?,
                lift: o.num("lift", ranges::LIFT, 0.0)?,
                corner: o.word("corner", Corner::from_key, Corner::Square)?,
                extend,
                other_side: o.flag("otherSide", false)?,
            });
        }
        let fabric = |o: &Reader<'_>| -> Result<Id, String> {
            let id = o.id("fabric")?;
            if fabrics.iter().any(|f| f.id == id) {
                Ok(id)
            } else {
                o.wrong("fabric", "names a fabric that does not exist")
            }
        };
        for o in g.list("pipings", MAX_TRIMS)? {
            t.pipings.push(Piping {
                id: o.id("id")?,
                name: clean_name(&o.text("name")),
                item: o.text("item"),
                run: o.run("run", patterns)?,
                width: o.num("width", ranges::PIPING_WIDTH, 3.0)?,
                fabric: fabric(&o)?,
                fineness: o.num("fineness", ranges::FINENESS, 5.0)?,
                capped: o.flag("capped", true)?,
                hidden: o.flag("hidden", false)?,
                active: o.flag("active", true)?,
                frozen: o.flag("frozen", false)?,
            });
        }
        for o in g.list("bindings", MAX_TRIMS)? {
            t.bindings.push(Binding {
                id: o.id("id")?,
                name: clean_name(&o.text("name")),
                run: o.run("run", patterns)?,
                cover: o.word("cover", Cover::from_key, Cover::Both)?,
                width: o.num("width", ranges::BINDING_WIDTH, 8.0)?,
                fabric: fabric(&o)?,
                fineness: o.num("fineness", ranges::FINENESS, 5.0)?,
                stitch: match o.json.get("topstitch") {
                    None | Some(Json::Null) => None,
                    Some(_) => Some(style(&t, &o, "topstitch", StyleKind::Stitch)?),
                },
                active: o.flag("active", true)?,
                frozen: o.flag("frozen", false)?,
                length: o.num("length", ranges::STRIP_LENGTH, 1.0)?,
                grain: o.num("grain", (-90.0, 90.0), 45.0)?,
                gap: o.num("gap", ranges::STRIP_GAP, 0.0)?,
            });
        }
        for o in g.list("zippers", MAX_TRIMS)? {
            t.zippers.push(Zipper {
                id: o.id("id")?,
                a: o.run("a", patterns)?,
                b: o.run("b", patterns)?,
                style: style(&t, &o, "style", StyleKind::Zip)?,
                flip: o.flag("flip", false)?,
                slider: o.num("slider", (0.0, 1.0), 1.0)?,
                reverse: o.flag("reverse", false)?,
                other_side: o.flag("otherSide", false)?,
                active: o.flag("active", true)?,
                frozen: o.flag("frozen", false)?,
                hide: match o.json.get("hide") {
                    None => [false; 3],
                    Some(Json::Arr(list))
                        if list.len() == 3 && list.iter().all(|v| v.as_bool().is_some()) =>
                    {
                        [0, 1, 2].map(|k| list[k].as_bool().unwrap_or(false))
                    }
                    Some(_) => return o.wrong("hide", "is not three true or false"),
                },
            });
        }
        ids.extend(t.stitches.iter().map(|s| s.id));
        ids.extend(t.pipings.iter().map(|p| p.id));
        ids.extend(t.bindings.iter().map(|b| b.id));
        ids.extend(t.zippers.iter().map(|z| z.id));
        t.hide_buttons = g.flag("hideButtons", false)?;
        t.hide_piping = g.flag("hidePiping", false)?;
        t.hide_stitches = g.flag("hideTopstitches", false)?;
        t.hide_puckers = g.flag("hidePuckering", false)?;
        for o in g.list("puckering", MAX_TRIMS)? {
            let extend = match o.json.get("extend").map(Json::as_array) {
                None => [false; 2],
                Some(Some([a, b])) => [a.as_bool().unwrap_or(false), b.as_bool().unwrap_or(false)],
                Some(_) => return o.wrong("extend", "is not a pair of true or false"),
            };
            t.puckers.push(Pucker {
                id: o.id("id")?,
                name: clean_name(&o.text("name")),
                run: o.run("run", patterns)?,
                style: style(&t, &o, "style", StyleKind::Pucker)?,
                extend,
                offset: o.num("offset", ranges::OFFSET, 0.0)?,
                within: o.flag("within", false)?,
                lift: o.num("lift", ranges::LIFT, 0.0)?,
                sides: o.word("sides", Sides::from_key, Sides::One)?,
            });
        }
        ids.extend(t.puckers.iter().map(|x| x.id));
        for o in g.list("glues", MAX_TRIMS)? {
            t.glues.push(crate::glue::Glue::read(&o, patterns)?);
        }
        ids.extend(t.glues.iter().map(|x| x.id));
        for o in g.list("volumes", 500)? {
            t.volumes.push(crate::volume::Volume::read(&o)?);
        }
        ids.extend(t.volumes.iter().map(|x| x.id));
        for o in g.list("lacings", MAX_TRIMS)? {
            t.lacings.push(crate::lacing::Lacing::read(&o, patterns)?);
        }
        ids.extend(t.lacings.iter().map(|x| x.id));
        Ok(t)
    }
}
