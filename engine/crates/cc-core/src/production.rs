//! Colourways, sizes, measures and what the garment needs to be made.
//!
//! Everything here names things of the document by their ids and never holds their shape (kept
//! versions of a piece aside): `settle` runs after every edit and drops what hangs from something
//! that is gone, so nothing here can point nowhere.

use crate::doc::{limits, Body, Document, Fabric, Id, Look, Pattern, Prop, Side};
use crate::json::Json;
use crate::math::{v2, Vec2};
use crate::project::{
    clean_name, color_from_hex, color_to_hex, damaged, pattern_json, read_pattern, vec2_json, Obj,
    ProjectError,
};
use std::collections::BTreeSet;

/// Most of each thing a project may hold.
pub const MAX_COLORWAYS: usize = 60;
pub const MAX_SIZES: usize = 60;
pub const MAX_GROUPS: usize = 40;
pub const MAX_POMS: usize = 2_000;
pub const MAX_VERSIONS: usize = 500;
/// Bolts and remnants a garment keeps, and the corners of one.
pub const MAX_BOLTS: usize = 2_000;
pub const MAX_FOLDS: usize = 50;
pub const MAX_SHAPE: usize = 4_000;
pub const MAX_PLACED: usize = 5_000;

/// A small enum with the words it is written as.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($(#[$first:meta])* $variant:ident = $key:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name { $($(#[$first])* $variant),* }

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

words!(
    /// How a measure is taken from its points.
    Taken { #[default] Straight = "straight", Along = "along", Xy = "xy" }
);
words!(
    /// Where a notch goes when its edge has another length in another size.
    NotchMode { #[default] Ratio = "ratio", Fixed = "fixed", FixedStart = "fixed-start" }
);
words!(
    /// Which way a piece may lie on the fabric.
    GrainWays { One = "1-way", #[default] Two = "2-way", Four = "4-way" }
);
words!(
    /// Which way one piece may lie: as its fabric says, or a rule of its own. On the bias it lies 45
    /// degrees from its grain; free, any of eight ways.
    Lay {
        #[default] Fabric = "fabric", One = "1-way", Two = "2-way", Four = "4-way", Bias = "bias",
        Free = "free",
    }
);
words!(
    /// In which directions a piece has to fall on the same place of the fabric's design.
    Motif { #[default] None = "none", Along = "along", Across = "across", Both = "both" }
);
words!(
    /// How a fabric is laid: open, doubled with one fold along it, or with both its selvedges folded to
    /// the middle, which leaves a fold at either side.
    Fold { #[default] Open = "open", One = "one", Both = "both" }
);
words!(
    /// Whether a piece is cut on the fold of doubled fabric: not, a whole piece by its middle, or a half
    /// whose edge lies on the fold.
    OnFold { #[default] No = "no", Middle = "middle", Edge = "edge" }
);
words!(
    /// How the repeated cuts of a piece are turned over.
    MirrorCut { #[default] None = "none", Horizontal = "horizontal", Vertical = "vertical" }
);
words!(
    /// What a material is bought by.
    Unit { #[default] Metre = "m", SquareMetre = "m2", Kilogram = "kg", Piece = "piece" }
);
words!(
    /// What the nested sizes of a piece are lined up on.
    StackOn {
        #[default] Point = "point", Segment = "segment", Left = "left", Right = "right", Top = "top",
        Bottom = "bottom", Center = "center",
    }
);
words!(
    /// In which directions they are lined up.
    Axes { #[default] Both = "xy", X = "x", Y = "y" }
);

/// One set of colours and looks for the whole garment.
#[derive(Clone, Debug, PartialEq)]
pub struct Colorway {
    pub id: Id,
    pub name: String,
    pub looks: Vec<ItemLook>,
}

/// How a fabric looks in a colourway, or an object or a style of trim, which have colours only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemLook {
    pub item: Id,
    pub color: [f32; 3],
    pub look: Option<Look>,
    /// The sides of a fabric that have a look of their own.
    pub sides: [Option<Side>; 2],
    /// The other colours of a trim. See `trims::StyleItem`.
    pub more: [Option<[f32; 3]>; 2],
}

/// A run of sizes graded from one of them.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeGroup {
    pub id: Id,
    pub name: String,
    pub show: bool,
    pub base: Id,
    /// The size that dragging and the arrow keys change.
    pub edited: Id,
    pub sizes: Vec<Size>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Size {
    pub id: Id,
    pub name: String,
    pub show: bool,
}

impl SizeGroup {
    pub fn index(&self, size: Id) -> Option<usize> {
        self.sizes.iter().position(|s| s.id == size)
    }
}

/// How a piece grows from size to size.
#[derive(Clone, Debug, PartialEq)]
pub struct Graded {
    pub pattern: Id,
    pub group: Id,
    /// Corners with a rule of their own. The others go along with their neighbours.
    pub rules: Vec<Rule>,
    pub notches: Vec<NotchRule>,
    pub stack: Option<Stack>,
}

/// How far a corner is, in each size, from where it is in the base size.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub point: Id,
    pub moves: Vec<(Id, Vec2)>,
}

impl Rule {
    pub fn at(&self, size: Id) -> Vec2 {
        self.moves.iter().find(|(s, _)| *s == size).map_or(Vec2::ZERO, |m| m.1)
    }

    /// Nothing is kept for a size where the corner does not move.
    pub fn set(&mut self, size: Id, to: Vec2) {
        self.moves.retain(|(s, _)| *s != size);
        if to != Vec2::ZERO {
            self.moves.push((size, to));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NotchRule {
    pub notch: Id,
    pub mode: NotchMode,
    pub reverse: bool,
    /// With `FixedStart`: millimetres along the edge, for each size.
    pub moves: Vec<(Id, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    pub on: StackOn,
    pub axes: Axes,
    pub point: Id,
    pub to: Id,
}

/// Sizes of different groups that go together, and the mannequin they are for.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub id: Id,
    /// A group and its size.
    pub sizes: Vec<(Id, Id)>,
    pub body: Option<BodySize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodySize {
    pub label: String,
    pub body: Body,
    pub height: f32,
    pub bust: f32,
    pub waist: f32,
    pub hip: f32,
    pub inseam: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: Id,
    pub name: String,
}

/// A point of measure: where the tape goes, how long it should be and how far it may be off.
#[derive(Clone, Debug, PartialEq)]
pub struct Pom {
    pub id: Id,
    pub name: String,
    /// 0 when it is in none.
    pub folder: Id,
    pub taken: Taken,
    /// Stretches of tape. What lies between one and the next is not measured.
    pub runs: Vec<Vec<Anchor>>,
    /// Whether it counts in the total of its folder.
    pub counted: bool,
    /// On the draped garment, whether the tape lies on the cloth or goes straight across.
    pub on_cloth: bool,
    pub plus: f32,
    pub minus: f32,
    /// What it should measure, by size (0 for a garment without sizes).
    pub wanted: Vec<(Id, f32)>,
    /// A sum on other measures (`#12 + 2 * #13`) instead of a tape.
    pub formula: String,
    /// A calculation that is only in the notepad is not listed among the measures.
    pub listed: bool,
}

/// A place on a piece: on an edge, where it follows the edge, or anywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub pattern: Id,
    pub at: Spot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Edge { point: Id, at: f32 },
    Free(Vec2),
}

/// What the table of pieces says of a piece beyond what cutting needs.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceInfo {
    pub pattern: Id,
    pub number: String,
    pub description: String,
    pub mirror: MirrorCut,
    pub lay: Lay,
    /// Degrees added to the ways it may lie.
    pub lay_turn: f32,
    /// Degrees it may lean from its grain, when not what the marker says for all.
    pub lean: Option<f32>,
    /// Two pieces that match lie alike on the design: their lower left corners fall on the same place
    /// of it.
    pub motif: Motif,
    pub on_fold: OnFold,
    /// The edge that lies on the fold, when one does.
    pub fold_edge: Id,
}

/// A piece as it was when a person kept it.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub id: Id,
    pub name: String,
    pub pattern: Pattern,
}

/// A fabric as it comes off the roll.
#[derive(Clone, Debug, PartialEq)]
pub struct Roll {
    pub fabric: Id,
    pub width: f32,
    /// Per cent the cloth shrinks across and along once it is made up.
    pub shrink_weft: f32,
    pub shrink_warp: f32,
    pub description: String,
    /// Which way pieces lie on it, when it is not as the marker says for all.
    pub ways: Option<GrainWays>,
    /// What cannot be used at either edge.
    pub selvedge: f32,
    /// How much there is; 0 for as much as it takes.
    pub length: f32,
    /// Plies cut at once.
    pub layers: u32,
    /// How often its design repeats across and along; 0 where it does not.
    pub repeat: Vec2,
    /// Doubled, its width is half, and what is cut comes out twice.
    pub fold: Fold,
    /// Only its other bolts are used.
    pub idle: bool,
}

/// Another length of a fabric: a second roll, or what was left over from one.
#[derive(Clone, Debug, PartialEq)]
pub struct Bolt {
    pub id: Id,
    pub fabric: Id,
    pub name: String,
    pub width: f32,
    /// How much there is; 0 for as much as it takes.
    pub length: f32,
    /// What is left of it, when it is not the whole rectangle; counter-clockwise from its own corner.
    pub shape: Vec<Vec2>,
    /// Whether pieces are laid on it.
    pub used: bool,
}

/// A line drawn on open fabric by which it is folded: what is cut on the fold lies with its middle on
/// it. It goes on to the edges of the fabric, whatever was drawn of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoldLine {
    pub id: Id,
    pub fabric: Id,
    /// The bolt it is on; 0 for the fabric's own roll.
    pub bolt: Id,
    pub from: Vec2,
    pub to: Vec2,
}

impl FoldLine {
    /// Which way it runs: up the fabric, or to the right when it goes straight across.
    pub fn along(&self) -> Vec2 {
        let d = (self.to - self.from).normalized();
        if d.y < -1e-4 || (d.y.abs() <= 1e-4 && d.x < 0.0) {
            d * -1.0
        } else {
            d
        }
    }

    /// How far a place is from it, to its left.
    pub fn off(&self, q: Vec2) -> f32 {
        self.along().cross(q - self.from)
    }
}

/// A part of a fabric that no piece takes, before it is decided whether it is kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Remnant {
    pub id: Id,
    pub fabric: Id,
    /// The bolt it is on; 0 for the fabric's own roll.
    pub bolt: Id,
    pub name: String,
    pub shape: Vec<Vec2>,
}

impl Roll {
    pub fn doubled(&self) -> bool {
        self.fold != Fold::Open
    }

    pub fn new(fabric: Id) -> Roll {
        Roll {
            fabric,
            width: 1400.0,
            shrink_weft: 0.0,
            shrink_warp: 0.0,
            description: String::new(),
            ways: None,
            selvedge: 0.0,
            length: 0.0,
            layers: 1,
            repeat: Vec2::ZERO,
            fold: Fold::Open,
            idle: false,
        }
    }
}

/// How pieces are laid on the fabric, and where they lie.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub ways: GrainWays,
    /// Degrees a piece may lean from its grain.
    pub lean: f32,
    /// Room kept round each piece: left, right, top, bottom.
    pub buffer: [f32; 4],
    /// Most length of fabric to fill; 0 for as much as it takes.
    pub max_length: f32,
    /// All the pieces of a garment lie the same way.
    pub bundle: bool,
    /// The sizes lie one after another instead of mixed.
    pub by_size: bool,
    /// Quick and rough instead of close.
    pub costing: bool,
    /// Nest the sewing line instead of the cutting line.
    pub sewing_line: bool,
    /// Cut larger by what the fabric will shrink.
    pub shrink: bool,
    /// The fabric's length runs across the screen.
    pub across: bool,
    /// Garments of each size; the base size once when there is none.
    pub amounts: Vec<(Id, u32)>,
    /// Garments, when no amounts of sizes say how many.
    pub garments: u32,
    pub placed: Vec<Placed>,
}

impl Default for Marker {
    fn default() -> Marker {
        Marker {
            ways: GrainWays::Two,
            lean: 0.0,
            buffer: [0.0; 4],
            max_length: 0.0,
            bundle: false,
            by_size: false,
            costing: false,
            sewing_line: false,
            shrink: false,
            across: true,
            amounts: Vec::new(),
            garments: 1,
            placed: Vec::new(),
        }
    }
}

/// A piece lying on a fabric.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub id: Id,
    pub fabric: Id,
    pub pattern: Id,
    /// 0 for the piece as it is drawn.
    pub size: Id,
    /// Which garment of its size it belongs to.
    pub copy: u32,
    pub flipped: bool,
    /// Where the pattern's origin lies: x across the fabric, y along it.
    pub at: Vec2,
    /// Degrees from lying on its grain.
    pub turn: f32,
    /// Nesting leaves it where it is.
    pub locked: bool,
    /// The bolt it lies on; 0 for the fabric's own roll.
    pub bolt: Id,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    pub item: Id,
    pub unit: Unit,
    pub price: f32,
}

/// What a document holds of it. It is written in the project file only when something is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Production {
    pub colorways: Vec<Colorway>,
    /// The one worn; 0 when there are none. Its looks are always those of the fabrics.
    pub colorway: Id,
    /// Items that look the same in every colourway.
    pub linked: Vec<Id>,
    pub groups: Vec<SizeGroup>,
    pub graded: Vec<Graded>,
    /// The sizes the garment is made in on the mannequin, one per group at most; the base where none is.
    pub worn: Vec<Id>,
    pub pairs: Vec<Pair>,
    pub folders: Vec<Folder>,
    pub poms: Vec<Pom>,
    pub pieces: Vec<PieceInfo>,
    pub versions: Vec<Version>,
    pub rolls: Vec<Roll>,
    pub bolts: Vec<Bolt>,
    pub remnants: Vec<Remnant>,
    pub folds: Vec<FoldLine>,
    pub marker: Marker,
    pub costs: Vec<Cost>,
}

impl Production {
    pub fn group(&self, id: Id) -> Option<&SizeGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// The group a size belongs to.
    pub fn group_of(&self, size: Id) -> Option<&SizeGroup> {
        self.groups.iter().find(|g| g.index(size).is_some())
    }

    pub fn size_name(&self, size: Id) -> &str {
        self.groups.iter().flat_map(|g| &g.sizes).find(|s| s.id == size).map_or("", |s| s.name.as_str())
    }

    pub fn graded(&self, pattern: Id) -> Option<&Graded> {
        self.graded.iter().find(|g| g.pattern == pattern)
    }

    pub fn graded_mut(&mut self, pattern: Id) -> Option<&mut Graded> {
        self.graded.iter_mut().find(|g| g.pattern == pattern)
    }

    pub fn roll(&self, fabric: Id) -> Roll {
        self.rolls.iter().find(|r| r.fabric == fabric).cloned().unwrap_or_else(|| Roll::new(fabric))
    }

    pub fn piece(&self, pattern: Id) -> PieceInfo {
        self.pieces.iter().find(|p| p.pattern == pattern).cloned().unwrap_or(PieceInfo {
            pattern,
            number: String::new(),
            description: String::new(),
            mirror: MirrorCut::None,
            lay: Lay::Fabric,
            lay_turn: 0.0,
            lean: None,
            motif: Motif::None,
            on_fold: OnFold::No,
            fold_edge: 0,
        })
    }

    /// Keeps the measures that end on an edge where they are when the edge is cut at share `at`.
    pub fn split_edge(&mut self, pattern: Id, edge: Id, at: f32, new: Id) {
        for anchor in self.poms.iter_mut().flat_map(|p| p.runs.iter_mut().flatten()) {
            if let Spot::Edge { point, at: u } = &mut anchor.at {
                if anchor.pattern == pattern && *point == edge {
                    if *u >= at {
                        (*point, *u) = (new, ((*u - at) / (1.0 - at)).clamp(0.0, 1.0));
                    } else {
                        *u /= at;
                    }
                }
            }
        }
    }

    /// Follows a piece turned over on itself. `renamed` says by which point each edge is now named.
    pub fn mirrored(&mut self, pattern: Id, horizontal: bool, renamed: &[(Id, Id)]) {
        let m = |q: Vec2| if horizontal { v2(-q.x, q.y) } else { v2(q.x, -q.y) };
        for rule in self.graded.iter_mut().filter(|g| g.pattern == pattern).flat_map(|g| g.rules.iter_mut()) {
            rule.moves.iter_mut().for_each(|(_, d)| *d = m(*d));
        }
        for pom in self.poms.iter_mut() {
            for run in pom.runs.iter_mut() {
                let mut turned = !run.is_empty();
                for anchor in run.iter_mut() {
                    if anchor.pattern != pattern {
                        turned = false;
                        continue;
                    }
                    match &mut anchor.at {
                        Spot::Free(q) => *q = m(*q),
                        // An edge of an open line inside keeps its name and its direction.
                        Spot::Edge { point, at } => match renamed.iter().find(|(old, _)| old == point) {
                            Some(&(_, new)) => (*point, *at) = (new, 1.0 - *at),
                            None => turned = false,
                        },
                    }
                }
                // The outline now runs the other way: the same tape is walked from its other end.
                if pom.taken == Taken::Along && turned {
                    run.reverse();
                }
            }
        }
    }

    /// Gives a copy of a piece the sizes of the original. `points` pairs the old ids with the new.
    pub fn copied(&mut self, from: Id, to: Id, points: &[(Id, Id)]) {
        let now = |old: Id| points.iter().find(|(o, _)| *o == old).map(|p| p.1);
        if let Some(mut g) = self.graded(from).cloned() {
            g.pattern = to;
            g.rules.retain_mut(|r| now(r.point).map(|p| r.point = p).is_some());
            g.notches.clear();
            g.stack = None;
            self.graded.push(g);
        }
        if let Some(mut info) = self.pieces.iter().find(|p| p.pattern == from).cloned() {
            info.pattern = to;
            self.pieces.push(info);
        }
    }

    /// Follows a piece cut in two, as `Document::hand_over` does: the new one has the sizes of the
    /// old, and takes the rules of its corners and the ends of tapes that are on it now.
    pub fn hand_over(&mut self, from: Id, to: Id, edges: &BTreeSet<Id>, there: impl Fn(Vec2) -> bool) {
        if let Some(mut g) = self.graded(from).cloned() {
            g.pattern = to;
            g.rules.retain(|r| edges.contains(&r.point));
            g.stack = None;
            self.graded.push(g);
        }
        if let Some(mut info) = self.pieces.iter().find(|p| p.pattern == from).cloned() {
            (info.pattern, info.number) = (to, String::new());
            self.pieces.push(info);
        }
        for anchor in self.poms.iter_mut().flat_map(|p| p.runs.iter_mut().flatten()) {
            let goes = match anchor.at {
                Spot::Edge { point, .. } => edges.contains(&point),
                Spot::Free(q) => there(q),
            };
            if anchor.pattern == from && goes {
                anchor.pattern = to;
            }
        }
    }
}

/// Keeps what follows an item in step with the garment as it is now.
fn keep<T, F: Fn(&T) -> bool>(list: &mut Vec<T>, alive: F) {
    list.retain(|x| alive(x));
}

impl Document {
    /// Runs after every edit: what hangs from something that is gone goes, and the colourway worn
    /// takes the looks the garment has.
    pub fn settle(&mut self) {
        self.settle_trims();
        let mut more = std::mem::take(&mut self.more);
        more.settle(&self.patterns, &|id| self.seam(id).is_some());
        self.more = more;
        self.settle_stage();
        let mut p = std::mem::take(&mut self.production);
        if p == Production::default() {
            return;
        }
        let doc = &*self;
        // ---- colourways
        let live: Vec<ItemLook> = doc
            .fabrics
            .iter()
            .map(|f| ItemLook {
                item: f.id,
                color: f.color,
                look: Some(f.look),
                sides: f.sides,
                more: [None; 2],
            })
            .chain(doc.props.iter().map(|o| ItemLook {
                item: o.id,
                color: o.color,
                look: None,
                sides: [None; 2],
                more: [None; 2],
            }))
            .chain(doc.trims.style_items().into_iter().map(|s| ItemLook {
                item: s.item,
                color: s.color,
                look: None,
                sides: [None; 2],
                more: s.more,
            }))
            .chain(doc.artwork.styles.iter().map(|s| ItemLook {
                item: s.id,
                color: s.color,
                look: None,
                sides: [None; 2],
                more: [None; 2],
            }))
            .collect();
        if p.colorways.is_empty() {
            p.colorway = 0;
            p.linked.clear();
        } else if !p.colorways.iter().any(|c| c.id == p.colorway) {
            p.colorway = p.colorways[0].id;
        }
        let known = |item: Id| live.iter().find(|l| l.item == item);
        keep(&mut p.linked, |i| known(*i).is_some());
        let first = p.colorways.first().cloned();
        for look in &live {
            // Something new comes to every colourway alike, linked until it is told otherwise.
            let new = first.as_ref().is_some_and(|c| !c.looks.iter().any(|l| l.item == look.item));
            if new {
                p.linked.push(look.item);
            }
        }
        p.linked.sort_unstable();
        p.linked.dedup();
        for c in &mut p.colorways {
            let current = c.id == p.colorway;
            c.looks = live
                .iter()
                .map(|now| match c.looks.iter().find(|l| l.item == now.item) {
                    Some(own) if !current && !p.linked.contains(&now.item) => *own,
                    _ => *now,
                })
                .collect();
        }
        // ---- sizes
        let pattern = |id: Id| doc.patterns.iter().find(|q| q.id == id);
        keep(&mut p.graded, |g| pattern(g.pattern).is_some() && p.groups.iter().any(|x| x.id == g.group));
        for g in &mut p.graded {
            let Some(group) = p.groups.iter().find(|x| x.id == g.group) else { continue };
            let Some(piece) = pattern(g.pattern) else { continue };
            let point = |id: Id| piece.point_index(id).is_some();
            keep(&mut g.rules, |r| point(r.point));
            let moves = |s: Id| s != group.base && group.index(s).is_some();
            g.rules.iter_mut().for_each(|r| r.moves.retain(|m| moves(m.0)));
            keep(&mut g.notches, |n| piece.cutting.notches.iter().any(|x| x.id == n.notch));
            g.notches.iter_mut().for_each(|n| n.moves.retain(|m| moves(m.0)));
            let on_points = |s: &Stack| match s.on {
                StackOn::Point => point(s.point),
                StackOn::Segment => point(s.point) && point(s.to),
                _ => true,
            };
            g.stack = g.stack.filter(on_points);
        }
        let groups = &p.groups;
        let size = |id: Id| groups.iter().any(|g| g.index(id).is_some());
        p.worn.retain(|s| groups.iter().any(|g| g.index(*s).is_some() && g.base != *s));
        for pair in &mut p.pairs {
            pair.sizes.retain(|(g, s)| groups.iter().any(|x| x.id == *g && x.index(*s).is_some()));
            for g in groups.iter().filter(|g| !g.sizes.is_empty()) {
                if !pair.sizes.iter().any(|(x, _)| *x == g.id) {
                    pair.sizes.push((g.id, g.base));
                }
            }
        }
        // ---- measures
        keep(&mut p.poms, |m| {
            m.runs.iter().flatten().all(|a| {
                pattern(a.pattern).is_some_and(|q| match a.at {
                    Spot::Edge { point, .. } => q.edge_slot(point).is_some(),
                    Spot::Free(_) => true,
                })
            })
        });
        let folders: Vec<Id> = p.folders.iter().map(|f| f.id).collect();
        for m in &mut p.poms {
            if !folders.contains(&m.folder) {
                m.folder = 0;
            }
            m.wanted.retain(|(s, _)| *s == 0 || size(*s));
        }
        // ---- pieces, fabrics, costs
        keep(&mut p.pieces, |x| pattern(x.pattern).is_some());
        keep(&mut p.versions, |x| pattern(x.pattern.id).is_some());
        keep(&mut p.rolls, |r| doc.fabric(r.fabric).is_some());
        keep(&mut p.bolts, |r| doc.fabric(r.fabric).is_some());
        let bolts: Vec<Id> = p.bolts.iter().map(|b| b.id).chain([0]).collect();
        keep(&mut p.remnants, |r| doc.fabric(r.fabric).is_some() && bolts.contains(&r.bolt));
        keep(&mut p.folds, |r| doc.fabric(r.fabric).is_some() && bolts.contains(&r.bolt));
        keep(&mut p.marker.placed, |x| bolts.contains(&x.bolt));
        for q in p.pieces.iter_mut().filter(|q| q.on_fold == OnFold::Edge) {
            if doc.pattern(q.pattern).is_none_or(|x| x.point_index(q.fold_edge).is_none()) {
                (q.on_fold, q.fold_edge) = (OnFold::No, 0);
            }
        }
        p.marker.amounts.retain(|(s, _)| size(*s));
        let placed = |x: &Placed| {
            // A piece cut from another fabric now does not lie on the old one.
            pattern(x.pattern).is_some_and(|q| q.fabric == x.fabric) && (x.size == 0 || size(x.size))
        };
        keep(&mut p.marker.placed, placed);
        let along = doc.trims.pipings.iter().map(|x| x.id).chain(doc.trims.bindings.iter().map(|x| x.id));
        let along: Vec<Id> = along.chain(doc.elastics.iter().map(|e| e.id)).collect();
        keep(&mut p.costs, |c| known(c.item).is_some() || along.contains(&c.item));
        self.production = p;
    }
}

// ---- the project file ---------------------------------------------------------------------------

fn pairs_json<T: Copy>(list: &[(Id, T)], value: impl Fn(T) -> Json) -> Json {
    Json::Arr(list.iter().map(|&(id, v)| Json::Arr(vec![id.into(), value(v)])).collect())
}

fn look_json(l: &ItemLook) -> Json {
    let mut o = Json::obj().with("item", l.item.into()).with("color", Json::str(color_to_hex(l.color)));
    if let Some(k) = l.look {
        o = crate::project::sides_json(crate::project::look_json(o, &k), &l.sides);
    }
    if l.more != [None; 2] {
        let color = |c: Option<[f32; 3]>| c.map_or(Json::Null, |c| Json::str(color_to_hex(c)));
        o.set("more", Json::Arr(l.more.iter().map(|&c| color(c)).collect()));
    }
    o
}

fn anchor_json(a: &Anchor) -> Json {
    let o = Json::obj().with("pattern", a.pattern.into());
    match a.at {
        Spot::Edge { point, at } => o.with("point", point.into()).with("at", at.into()),
        Spot::Free(p) => o.with("p", vec2_json(p)),
    }
}

impl Production {
    pub fn to_json(&self) -> Json {
        let mut out = Json::obj();
        let mut list = |key: &str, items: Vec<Json>| {
            if !items.is_empty() {
                out.set(key, Json::Arr(items));
            }
        };
        let named = |id: Id, name: &str| Json::obj().with("id", id.into()).with("name", Json::str(name));
        list(
            "colorways",
            self.colorways
                .iter()
                .map(|c| {
                    named(c.id, &c.name).with("looks", Json::Arr(c.looks.iter().map(look_json).collect()))
                })
                .collect(),
        );
        list("linked", self.linked.iter().map(|&i| i.into()).collect());
        list(
            "sizeGroups",
            self.groups
                .iter()
                .map(|g| {
                    let sizes = g.sizes.iter().map(|s| named(s.id, &s.name).with("show", s.show.into()));
                    named(g.id, &g.name)
                        .with("show", g.show.into())
                        .with("base", g.base.into())
                        .with("edited", g.edited.into())
                        .with("sizes", Json::Arr(sizes.collect()))
                })
                .collect(),
        );
        list(
            "graded",
            self.graded
                .iter()
                .map(|g| {
                    let rules = g.rules.iter().map(|r| {
                        Json::obj()
                            .with("point", r.point.into())
                            .with("moves", pairs_json(&r.moves, vec2_json))
                    });
                    let notches = g.notches.iter().map(|n| {
                        Json::obj()
                            .with("notch", n.notch.into())
                            .with("mode", Json::str(n.mode.key()))
                            .with("reverse", n.reverse.into())
                            .with("moves", pairs_json(&n.moves, Json::f32))
                    });
                    let mut o = Json::obj()
                        .with("pattern", g.pattern.into())
                        .with("group", g.group.into())
                        .with("rules", Json::Arr(rules.collect()))
                        .with("notches", Json::Arr(notches.collect()));
                    if let Some(s) = g.stack {
                        let stack = Json::obj()
                            .with("on", Json::str(s.on.key()))
                            .with("axes", Json::str(s.axes.key()))
                            .with("point", s.point.into())
                            .with("to", s.to.into());
                        o.set("stack", stack);
                    }
                    o
                })
                .collect(),
        );
        list("worn", self.worn.iter().map(|&i| i.into()).collect());
        list(
            "pairs",
            self.pairs
                .iter()
                .map(|p| {
                    let o =
                        Json::obj().with("id", p.id.into()).with("sizes", pairs_json(&p.sizes, Json::from));
                    match &p.body {
                        None => o,
                        Some(b) => o.with(
                            "body",
                            Json::obj()
                                .with("label", Json::str(&b.label))
                                .with("body", Json::str(b.body.key()))
                                .with("height", b.height.into())
                                .with("bust", b.bust.into())
                                .with("waist", b.waist.into())
                                .with("hip", b.hip.into())
                                .with("inseam", b.inseam.into()),
                        ),
                    }
                })
                .collect(),
        );
        list("folders", self.folders.iter().map(|f| named(f.id, &f.name)).collect());
        list(
            "measures",
            self.poms
                .iter()
                .map(|m| {
                    let runs = m.runs.iter().map(|r| Json::Arr(r.iter().map(anchor_json).collect()));
                    named(m.id, &m.name)
                        .with("folder", m.folder.into())
                        .with("taken", Json::str(m.taken.key()))
                        .with("runs", Json::Arr(runs.collect()))
                        .with("counted", m.counted.into())
                        .with("onCloth", m.on_cloth.into())
                        .with("plus", m.plus.into())
                        .with("minus", m.minus.into())
                        .with("wanted", pairs_json(&m.wanted, Json::f32))
                        .with("formula", Json::str(&m.formula))
                        .with("listed", m.listed.into())
                })
                .collect(),
        );
        list(
            "pieces",
            self.pieces
                .iter()
                .map(|p| {
                    Json::obj()
                        .with("pattern", p.pattern.into())
                        .with("number", Json::str(&p.number))
                        .with("description", Json::str(&p.description))
                        .with("mirror", Json::str(p.mirror.key()))
                        .with("lay", Json::str(p.lay.key()))
                        .with("layTurn", p.lay_turn.into())
                        .with("lean", p.lean.map_or(Json::Null, Json::from))
                        .with("motif", Json::str(p.motif.key()))
                        .with("onFold", Json::str(p.on_fold.key()))
                        .with("foldEdge", p.fold_edge.into())
                })
                .collect(),
        );
        list(
            "versions",
            self.versions
                .iter()
                .map(|v| named(v.id, &v.name).with("pattern", pattern_json(&v.pattern)))
                .collect(),
        );
        list(
            "rolls",
            self.rolls
                .iter()
                .map(|r| {
                    Json::obj()
                        .with("fabric", r.fabric.into())
                        .with("width", r.width.into())
                        .with("shrinkWeft", r.shrink_weft.into())
                        .with("shrinkWarp", r.shrink_warp.into())
                        .with("description", Json::str(&r.description))
                        .with("ways", r.ways.map_or(Json::Null, |w| Json::str(w.key())))
                        .with("selvedge", r.selvedge.into())
                        .with("length", r.length.into())
                        .with("layers", r.layers.into())
                        .with("repeat", vec2_json(r.repeat))
                        .with("fold", Json::str(r.fold.key()))
                        .with("idle", r.idle.into())
                })
                .collect(),
        );
        let outline = |s: &[Vec2]| Json::Arr(s.iter().map(|&p| vec2_json(p)).collect());
        list(
            "bolts",
            self.bolts
                .iter()
                .map(|b| {
                    named(b.id, &b.name)
                        .with("fabric", b.fabric.into())
                        .with("width", b.width.into())
                        .with("length", b.length.into())
                        .with("shape", outline(&b.shape))
                        .with("used", b.used.into())
                })
                .collect(),
        );
        list(
            "remnants",
            self.remnants
                .iter()
                .map(|r| {
                    named(r.id, &r.name)
                        .with("fabric", r.fabric.into())
                        .with("bolt", r.bolt.into())
                        .with("shape", outline(&r.shape))
                })
                .collect(),
        );
        list(
            "folds",
            self.folds
                .iter()
                .map(|f| {
                    Json::obj()
                        .with("id", f.id.into())
                        .with("fabric", f.fabric.into())
                        .with("bolt", f.bolt.into())
                        .with("from", vec2_json(f.from))
                        .with("to", vec2_json(f.to))
                })
                .collect(),
        );
        list(
            "costs",
            self.costs
                .iter()
                .map(|c| {
                    Json::obj()
                        .with("item", c.item.into())
                        .with("unit", Json::str(c.unit.key()))
                        .with("price", c.price.into())
                })
                .collect(),
        );
        if self.colorway != 0 {
            out.set("colorway", self.colorway.into());
        }
        if self.marker != Marker::default() {
            out.set("marker", self.marker.to_json());
        }
        out
    }

    /// Reads it from a project file, trusting nothing. `ids` receives every identifier used, so that
    /// the document can refuse one used twice.
    pub fn read(
        json: &Json,
        ids: &mut Vec<Id>,
        patterns: &[Pattern],
        fabrics: &[Fabric],
        props: &[Prop],
        trims: &crate::trims::Trims,
        artwork: &crate::artwork::Artwork,
    ) -> Result<Production, ProjectError> {
        let root = Obj::new(json, "garment.production")?;
        let mut out = Production::default();
        let items = |key: &str, max: usize| -> Result<Vec<Obj<'_>>, ProjectError> {
            match root.json.get(key) {
                None => Ok(Vec::new()),
                Some(_) => root
                    .list(key, max)?
                    .iter()
                    .enumerate()
                    .map(|(i, x)| Obj::new(x, format!("{}.{key}[{i}]", root.path)))
                    .collect(),
            }
        };
        let pattern = |o: &Obj<'_>| -> Result<&Pattern, ProjectError> {
            let id = o.id("pattern")?;
            patterns
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| damaged(&o.at("pattern"), "names a pattern that does not exist"))
        };
        let words = |o: &Obj<'_>, key: &str, max: usize| -> String {
            o.json.get(key).and_then(Json::as_str).unwrap_or("").chars().take(max).collect()
        };
        let images: Vec<Id> = artwork.images.iter().map(|i| i.id).collect();
        let styles: Vec<Id> =
            trims.style_items().iter().map(|s| s.item).chain(artwork.styles.iter().map(|s| s.id)).collect();
        // ---- colourways
        for o in items("colorways", MAX_COLORWAYS)? {
            let mut looks: Vec<ItemLook> = Vec::new();
            for (i, l) in o.list("looks", 20_000)?.iter().enumerate() {
                let l = Obj::new(l, format!("{}.looks[{i}]", o.path))?;
                let item = l.id("item")?;
                let fabric = fabrics.iter().find(|f| f.id == item);
                if fabric.is_none() && !props.iter().any(|p| p.id == item) && !styles.contains(&item) {
                    return Err(damaged(&l.at("item"), "names nothing in the garment"));
                }
                if looks.iter().any(|x| x.item == item) {
                    return Err(damaged(&l.at("item"), "is given twice"));
                }
                let color = |key: &str| {
                    color_from_hex(&words(&l, key, 9))
                        .ok_or_else(|| damaged(&l.at(key), "is not a colour like #a1b2c3"))
                };
                let look = match fabric {
                    None => None,
                    Some(_) => Some(crate::project::read_look(&l, &images)?),
                };
                let other =
                    |k: usize| match l.json.get("more").and_then(Json::as_array).and_then(|m| m.get(k)) {
                        None | Some(Json::Null) => Ok(None),
                        Some(c) => {
                            c.as_str().and_then(color_from_hex).map(Some).ok_or_else(|| {
                                damaged(&l.at("more"), "is not a pair of colours like #a1b2c3")
                            })
                        }
                    };
                let more = [other(0)?, other(1)?];
                let sides = if look.is_some() { crate::project::read_sides(&l, &images)? } else { [None; 2] };
                looks.push(ItemLook { item, color: color("color")?, look, sides, more });
            }
            let id = o.id("id")?;
            ids.push(id);
            out.colorways.push(Colorway { id, name: o.text("name")?, looks });
        }
        let id_list = |key: &str| -> Result<Vec<Id>, ProjectError> {
            let wrong = || damaged(&root.at(key), "is not a list of identifiers");
            match root.json.get(key) {
                None => Ok(Vec::new()),
                Some(_) => root.list(key, 20_000)?.iter().map(|i| i.as_u32().ok_or_else(wrong)).collect(),
            }
        };
        out.linked = id_list("linked")?;
        out.linked.sort_unstable();
        out.linked.dedup();
        let known = |i: &Id| {
            fabrics.iter().any(|f| f.id == *i) || props.iter().any(|p| p.id == *i) || styles.contains(i)
        };
        if !out.linked.iter().all(known) {
            return Err(damaged(&root.at("linked"), "names nothing in the garment"));
        }
        out.colorway = root.json.get("colorway").and_then(Json::as_u32).unwrap_or(0);
        if out.colorway != 0 && !out.colorways.iter().any(|c| c.id == out.colorway) {
            return Err(damaged(&root.at("colorway"), "names a colourway that does not exist"));
        }
        // ---- sizes
        for o in items("sizeGroups", MAX_GROUPS)? {
            let mut sizes = Vec::new();
            for (i, s) in o.list("sizes", MAX_SIZES)?.iter().enumerate() {
                let s = Obj::new(s, format!("{}.sizes[{i}]", o.path))?;
                let size = Size { id: s.id("id")?, name: s.text("name")?, show: s.flag_or("show", true)? };
                ids.push(size.id);
                sizes.push(size);
            }
            let group = SizeGroup {
                id: o.id("id")?,
                name: o.text("name")?,
                show: o.flag_or("show", true)?,
                base: o.id("base")?,
                edited: o.id("edited")?,
                sizes,
            };
            if group.index(group.base).is_none() || group.index(group.edited).is_none() {
                return Err(damaged(&o.at("base"), "names a size that is not in the group"));
            }
            ids.push(group.id);
            out.groups.push(group);
        }
        let c = limits::COORD;
        for o in items("graded", limits::MAX_PATTERNS)? {
            let piece = pattern(&o)?;
            let id = o.id("group")?;
            let group = out
                .groups
                .iter()
                .find(|g| g.id == id)
                .ok_or_else(|| damaged(&o.at("group"), "names a size group that does not exist"))?;
            if out.graded.iter().any(|g| g.pattern == piece.id) {
                return Err(damaged(&o.at("pattern"), "is graded twice"));
            }
            let moved = |at: &Obj<'_>| -> Result<Vec<(Id, Json)>, ProjectError> {
                let mut list: Vec<(Id, Json)> = Vec::new();
                for m in at.list("moves", MAX_SIZES)? {
                    match m.as_array() {
                        Some([size, v]) => match size.as_u32() {
                            Some(s)
                                if s != group.base
                                    && group.index(s).is_some()
                                    && !list.iter().any(|x| x.0 == s) =>
                            {
                                list.push((s, v.clone()));
                            }
                            _ => return Err(damaged(&at.at("moves"), "names a size that cannot be graded")),
                        },
                        _ => return Err(damaged(&at.at("moves"), "is not a list of sizes and moves")),
                    }
                }
                Ok(list)
            };
            let mut g =
                Graded { pattern: piece.id, group: id, rules: Vec::new(), notches: Vec::new(), stack: None };
            for (i, r) in o.list("rules", limits::MAX_POINTS)?.iter().enumerate() {
                let r = Obj::new(r, format!("{}.rules[{i}]", o.path))?;
                let point = r.id("point")?;
                if piece.point_index(point).is_none() || g.rules.iter().any(|x| x.point == point) {
                    return Err(damaged(&r.at("point"), "is not a point with one rule"));
                }
                let mut moves = Vec::new();
                for (s, v) in moved(&r)? {
                    moves.push((s, crate::project::read_vec2(&v, &r.at("moves"))?));
                }
                g.rules.push(Rule { point, moves });
            }
            for (i, n) in o.list("notches", limits::MAX_POINTS)?.iter().enumerate() {
                let n = Obj::new(n, format!("{}.notches[{i}]", o.path))?;
                let notch = n.id("notch")?;
                if !piece.cutting.notches.iter().any(|x| x.id == notch)
                    || g.notches.iter().any(|x| x.notch == notch)
                {
                    return Err(damaged(&n.at("notch"), "is not a notch with one rule"));
                }
                let mut moves = Vec::new();
                for (s, v) in moved(&n)? {
                    match v.as_f32() {
                        Some(v) if v.is_finite() && v.abs() <= c => moves.push((s, v)),
                        _ => return Err(damaged(&n.at("moves"), "is out of range")),
                    }
                }
                let mode = NotchMode::from_key(&words(&n, "mode", 20)).unwrap_or_default();
                g.notches.push(NotchRule { notch, mode, reverse: n.flag_or("reverse", false)?, moves });
            }
            if let Some(s) = o.json.get("stack") {
                let s = Obj::new(s, o.at("stack"))?;
                let id = |key: &str| s.json.get(key).and_then(Json::as_u32).unwrap_or(0);
                let stack = Stack {
                    on: StackOn::from_key(&words(&s, "on", 20))
                        .ok_or_else(|| damaged(&s.at("on"), "is not something to stack on"))?,
                    axes: Axes::from_key(&words(&s, "axes", 20)).unwrap_or_default(),
                    point: id("point"),
                    to: id("to"),
                };
                let there = |id: Id| piece.point_index(id).is_some();
                if (matches!(stack.on, StackOn::Point | StackOn::Segment) && !there(stack.point))
                    || (stack.on == StackOn::Segment && !there(stack.to))
                {
                    return Err(damaged(&s.path, "names a point that does not exist"));
                }
                g.stack = Some(stack);
            }
            out.graded.push(g);
        }
        out.worn = id_list("worn")?;
        for (i, s) in out.worn.iter().enumerate() {
            let Some(group) = out.group_of(*s) else {
                return Err(damaged(&root.at("worn"), "names a size that does not exist"));
            };
            if group.base == *s || out.worn[..i].iter().any(|t| group.index(*t).is_some()) {
                return Err(damaged(&root.at("worn"), "wears two sizes of a group, or its base"));
            }
        }
        for o in items("pairs", 1_000)? {
            let mut sizes: Vec<(Id, Id)> = Vec::new();
            for s in o.list("sizes", MAX_GROUPS)? {
                let pair = s.as_array().and_then(|a| match a {
                    [g, s] => Some((g.as_u32()?, s.as_u32()?)),
                    _ => None,
                });
                match pair {
                    Some((g, s))
                        if out.group(g).is_some_and(|x| x.index(s).is_some())
                            && !sizes.iter().any(|x| x.0 == g) =>
                    {
                        sizes.push((g, s));
                    }
                    _ => return Err(damaged(&o.at("sizes"), "names a size that does not exist")),
                }
            }
            let body = match o.json.get("body") {
                None | Some(Json::Null) => None,
                Some(b) => {
                    let b = Obj::new(b, o.at("body"))?;
                    let girth = |key: &str| b.num(key, limits::GIRTH.0, limits::GIRTH.1);
                    Some(BodySize {
                        label: b.text("label")?,
                        body: Body::from_key(&words(&b, "body", 10))
                            .ok_or_else(|| damaged(&b.at("body"), "is not female or male"))?,
                        height: b.num("height", limits::HEIGHT.0, limits::HEIGHT.1)?,
                        bust: girth("bust")?,
                        waist: girth("waist")?,
                        hip: girth("hip")?,
                        inseam: b.num("inseam", 400.0, 1200.0)?,
                    })
                }
            };
            let id = o.id("id")?;
            ids.push(id);
            out.pairs.push(Pair { id, sizes, body });
        }
        // ---- measures
        for o in items("folders", 500)? {
            let folder = Folder { id: o.id("id")?, name: o.text("name")? };
            ids.push(folder.id);
            out.folders.push(folder);
        }
        for o in items("measures", MAX_POMS)? {
            let mut runs = Vec::new();
            let list = o.list("runs", 500)?;
            for (i, r) in list.iter().enumerate() {
                let path = format!("{}.runs[{i}]", o.path);
                let r = r.as_array().filter(|r| (2..=200).contains(&r.len()));
                let r = r.ok_or_else(|| damaged(&path, "is not a tape of two points or more"))?;
                let mut run = Vec::new();
                for (k, a) in r.iter().enumerate() {
                    let a = Obj::new(a, format!("{path}[{k}]"))?;
                    let piece = pattern(&a)?;
                    let at = if a.json.get("point").is_some() {
                        let point = a.id("point")?;
                        if piece.edge_slot(point).is_none() {
                            return Err(damaged(&a.at("point"), "names an edge that does not exist"));
                        }
                        Spot::Edge { point, at: a.num("at", 0.0, 1.0)? }
                    } else {
                        Spot::Free(a.vec2("p")?)
                    };
                    run.push(Anchor { pattern: piece.id, at });
                }
                runs.push(run);
            }
            let folder = o.json.get("folder").and_then(Json::as_u32).unwrap_or(0);
            if folder != 0 && !out.folders.iter().any(|f| f.id == folder) {
                return Err(damaged(&o.at("folder"), "names a folder that does not exist"));
            }
            let formula = words(&o, "formula", 400);
            if runs.is_empty() == formula.is_empty() {
                return Err(damaged(&o.path, "is neither a tape nor a calculation"));
            }
            let mut wanted: Vec<(Id, f32)> = Vec::new();
            for w in o.list("wanted", 2_000)? {
                let w = w.as_array().and_then(|a| match a {
                    [s, v] => Some((s.as_u32()?, v.as_f32()?)),
                    _ => None,
                });
                match w {
                    Some((s, v))
                        if (s == 0 || out.group_of(s).is_some())
                            && (0.0..=100_000.0).contains(&v)
                            && !wanted.iter().any(|x| x.0 == s) =>
                    {
                        wanted.push((s, v));
                    }
                    _ => return Err(damaged(&o.at("wanted"), "is not a measure of a size")),
                }
            }
            let pom = Pom {
                id: o.id("id")?,
                name: o.text("name")?,
                folder,
                taken: Taken::from_key(&words(&o, "taken", 20)).unwrap_or_default(),
                runs,
                counted: o.flag_or("counted", true)?,
                on_cloth: o.flag_or("onCloth", true)?,
                plus: o.num_or("plus", 0.0, 1000.0, 0.0)?,
                minus: o.num_or("minus", 0.0, 1000.0, 0.0)?,
                wanted,
                formula,
                listed: o.flag_or("listed", true)?,
            };
            ids.push(pom.id);
            out.poms.push(pom);
        }
        // ---- pieces and what was kept of them
        for o in items("pieces", limits::MAX_PATTERNS)? {
            let piece = pattern(&o)?.id;
            if out.pieces.iter().any(|p| p.pattern == piece) {
                return Err(damaged(&o.at("pattern"), "is described twice"));
            }
            out.pieces.push(PieceInfo {
                pattern: piece,
                number: words(&o, "number", 60),
                description: words(&o, "description", 2000),
                mirror: MirrorCut::from_key(&words(&o, "mirror", 20)).unwrap_or_default(),
                lay: Lay::from_key(&words(&o, "lay", 20)).unwrap_or_default(),
                lay_turn: o.num_or("layTurn", -360.0, 360.0, 0.0)?,
                lean: match o.json.get("lean") {
                    None | Some(Json::Null) => None,
                    Some(_) => Some(o.num("lean", 0.0, 45.0)?),
                },
                motif: Motif::from_key(&words(&o, "motif", 20)).unwrap_or_default(),
                on_fold: OnFold::from_key(&words(&o, "onFold", 20)).unwrap_or_default(),
                fold_edge: o.json.get("foldEdge").and_then(Json::as_u32).unwrap_or(0),
            });
        }
        let mut kept: BTreeSet<(Id, Id)> = BTreeSet::new();
        for o in items("versions", MAX_VERSIONS)? {
            let old = read_pattern(&o.child("pattern")?)?;
            let live = patterns
                .iter()
                .find(|p| p.id == old.id)
                .ok_or_else(|| damaged(&o.at("pattern"), "is a version of a pattern that does not exist"))?;
            let now: BTreeSet<Id> = own_ids(live).collect();
            let mut seen = BTreeSet::new();
            for id in own_ids(&old) {
                if !seen.insert(id) {
                    return Err(damaged(&o.at("pattern"), "uses the same identifier twice"));
                }
                // An id the piece no longer has is still its own: nobody else may use it.
                if !now.contains(&id) && kept.insert((live.id, id)) {
                    ids.push(id);
                }
            }
            let id = o.id("id")?;
            ids.push(id);
            out.versions.push(Version { id, name: o.text("name")?, pattern: old });
        }
        // ---- fabrics on the roll, the marker and what things cost
        for o in items("rolls", 10_000)? {
            let fabric = o.id("fabric")?;
            if !fabrics.iter().any(|f| f.id == fabric) || out.rolls.iter().any(|r| r.fabric == fabric) {
                return Err(damaged(&o.at("fabric"), "is not a fabric with one roll"));
            }
            out.rolls.push(Roll {
                fabric,
                width: o.num("width", 50.0, 10_000.0)?,
                shrink_weft: o.num_or("shrinkWeft", -50.0, 50.0, 0.0)?,
                shrink_warp: o.num_or("shrinkWarp", -50.0, 50.0, 0.0)?,
                description: words(&o, "description", 2000),
                ways: GrainWays::from_key(&words(&o, "ways", 20)),
                selvedge: o.num_or("selvedge", 0.0, 500.0, 0.0)?,
                length: o.num_or("length", 0.0, 1.0e6, 0.0)?,
                layers: o.num_or("layers", 1.0, 1000.0, 1.0)? as u32,
                repeat: match o.json.get("repeat") {
                    None | Some(Json::Null) => Vec2::ZERO,
                    Some(_) => Some(o.vec2("repeat")?)
                        .filter(|r| (0.0..=5_000.0).contains(&r.x) && (0.0..=5_000.0).contains(&r.y))
                        .ok_or_else(|| damaged(&o.at("repeat"), "is out of range (0 to 5000)"))?,
                },
                fold: match o.json.get("fold") {
                    // As it was written when a fabric had one fold at most.
                    Some(Json::Bool(true)) => Fold::One,
                    _ => Fold::from_key(&words(&o, "fold", 20)).unwrap_or_default(),
                },
                idle: o.flag_or("idle", false)?,
            });
        }
        let shape = |o: &Obj<'_>| -> Result<Vec<Vec2>, ProjectError> {
            let list = o.list("shape", MAX_SHAPE)?;
            let point = |p: &Json| match p.as_array() {
                Some([x, y]) => Some(v2(x.as_f32()?, y.as_f32()?)),
                _ => None,
            };
            let out: Option<Vec<Vec2>> = list.iter().map(point).collect();
            // A roll is longer than the pattern table is wide.
            out.filter(|s| {
                s.iter().all(|p| p.x.abs() <= 1.0e5 && p.y.abs() <= 1.0e6) && s.len() != 1 && s.len() != 2
            })
            .ok_or_else(|| damaged(&o.at("shape"), "is not an outline"))
        };
        for o in items("bolts", MAX_BOLTS)? {
            let fabric = o.id("fabric")?;
            if !fabrics.iter().any(|f| f.id == fabric) {
                return Err(damaged(&o.at("fabric"), "is not a fabric of the garment"));
            }
            let bolt = Bolt {
                id: o.id("id")?,
                fabric,
                name: o.text("name")?,
                width: o.num("width", 20.0, 10_000.0)?,
                length: o.num_or("length", 0.0, 1.0e6, 0.0)?,
                shape: shape(&o)?,
                used: o.flag_or("used", true)?,
            };
            ids.push(bolt.id);
            out.bolts.push(bolt);
        }
        for o in items("remnants", MAX_BOLTS)? {
            let r = Remnant {
                id: o.id("id")?,
                fabric: o.id("fabric")?,
                bolt: o.json.get("bolt").and_then(Json::as_u32).unwrap_or(0),
                name: o.text("name")?,
                shape: shape(&o)?,
            };
            let known = r.bolt == 0 || out.bolts.iter().any(|b| b.id == r.bolt && b.fabric == r.fabric);
            if !fabrics.iter().any(|f| f.id == r.fabric) || !known || r.shape.is_empty() {
                return Err(damaged(&o.path, "is not left over from a fabric of the garment"));
            }
            ids.push(r.id);
            out.remnants.push(r);
        }
        for o in items("folds", MAX_FOLDS)? {
            let end = |key: &str| {
                let at = |q: &[Json]| Some(v2(q.first()?.as_f32()?, q.get(1)?.as_f32()?));
                let q = o.req(key)?.as_array().filter(|q| q.len() == 2).and_then(at);
                // A roll is longer than the pattern table is wide.
                q.filter(|q| q.x.abs() <= 1.0e6 && q.y.abs() <= 1.0e6)
                    .ok_or_else(|| damaged(&o.at(key), "is not a place on a fabric"))
            };
            let f = FoldLine {
                id: o.id("id")?,
                fabric: o.id("fabric")?,
                bolt: o.json.get("bolt").and_then(Json::as_u32).unwrap_or(0),
                from: end("from")?,
                to: end("to")?,
            };
            let known = f.bolt == 0 || out.bolts.iter().any(|b| b.id == f.bolt && b.fabric == f.fabric);
            if !fabrics.iter().any(|x| x.id == f.fabric) || !known || f.from.distance(f.to) < 1.0 {
                return Err(damaged(&o.path, "is not a fold of a fabric of the garment"));
            }
            ids.push(f.id);
            out.folds.push(f);
        }
        if let Some(m) = root.json.get("marker") {
            out.marker = Marker::read(&Obj::new(m, root.at("marker"))?, ids, patterns, &out)?;
        }
        for o in items("costs", 20_000)? {
            let item = o.id("item")?;
            if !(ids.contains(&item) || styles.contains(&item)) || out.costs.iter().any(|c| c.item == item) {
                return Err(damaged(&o.at("item"), "is not a material with one price"));
            }
            out.costs.push(Cost {
                item,
                unit: Unit::from_key(&words(&o, "unit", 10))
                    .ok_or_else(|| damaged(&o.at("unit"), "is not a unit"))?,
                price: o.num("price", 0.0, 1.0e7)?,
            });
        }
        Ok(out)
    }
}

/// The identifiers inside a piece, without its own.
fn own_ids(p: &Pattern) -> impl Iterator<Item = Id> + '_ {
    let marks = p.cutting.notches.iter().map(|n| n.id).chain(p.cutting.notes.iter().map(|n| n.id));
    let inner = p.inner.iter().flat_map(|l| l.points.iter().map(|q| q.id).chain([l.id]));
    p.points.iter().map(|q| q.id).chain(marks).chain(inner)
}

impl Marker {
    fn to_json(&self) -> Json {
        let placed = self.placed.iter().map(|p| {
            Json::obj()
                .with("id", p.id.into())
                .with("fabric", p.fabric.into())
                .with("pattern", p.pattern.into())
                .with("size", p.size.into())
                .with("copy", p.copy.into())
                .with("flipped", p.flipped.into())
                .with("at", vec2_json(p.at))
                .with("turn", p.turn.into())
                .with("locked", p.locked.into())
                .with("bolt", p.bolt.into())
        });
        Json::obj()
            .with("ways", Json::str(self.ways.key()))
            .with("lean", self.lean.into())
            .with("buffer", Json::Arr(self.buffer.iter().map(|&b| Json::f32(b)).collect()))
            .with("maxLength", self.max_length.into())
            .with("bundle", self.bundle.into())
            .with("bySize", self.by_size.into())
            .with("costing", self.costing.into())
            .with("sewingLine", self.sewing_line.into())
            .with("shrink", self.shrink.into())
            .with("across", self.across.into())
            .with("garments", self.garments.into())
            .with("amounts", pairs_json(&self.amounts, Json::from))
            .with("placed", Json::Arr(placed.collect()))
    }

    fn read(
        o: &Obj<'_>,
        ids: &mut Vec<Id>,
        patterns: &[Pattern],
        of: &Production,
    ) -> Result<Marker, ProjectError> {
        let known = |s: Id| of.group_of(s).is_some();
        let mut m = Marker {
            ways: o.json.get("ways").and_then(Json::as_str).and_then(GrainWays::from_key).unwrap_or_default(),
            lean: o.num_or("lean", 0.0, 45.0, 0.0)?,
            max_length: o.num_or("maxLength", 0.0, 1.0e6, 0.0)?,
            bundle: o.flag_or("bundle", false)?,
            by_size: o.flag_or("bySize", false)?,
            costing: o.flag_or("costing", false)?,
            sewing_line: o.flag_or("sewingLine", false)?,
            shrink: o.flag_or("shrink", false)?,
            across: o.flag_or("across", true)?,
            garments: o.num_or("garments", 1.0, 1000.0, 1.0)? as u32,
            ..Marker::default()
        };
        let buffer = o.list("buffer", 4)?;
        for (slot, b) in m.buffer.iter_mut().zip(buffer) {
            *slot = b
                .as_f32()
                .filter(|b| (0.0..=200.0).contains(b))
                .ok_or_else(|| damaged(&o.at("buffer"), "is out of range (0 to 200)"))?;
        }
        for a in o.list("amounts", 2_000)? {
            match a.as_array() {
                Some([s, n]) => match (s.as_u32(), n.as_u32()) {
                    (Some(s), Some(n)) if known(s) && n <= 1000 && !m.amounts.iter().any(|x| x.0 == s) => {
                        m.amounts.push((s, n));
                    }
                    _ => return Err(damaged(&o.at("amounts"), "is not a number of garments of a size")),
                },
                _ => return Err(damaged(&o.at("amounts"), "is not a list of sizes and amounts")),
            }
        }
        for (i, p) in o.list("placed", MAX_PLACED)?.iter().enumerate() {
            let p = Obj::new(p, format!("{}.placed[{i}]", o.path))?;
            let at = match p.req("at")?.as_array() {
                Some([x, y]) => v2(x.as_f32().unwrap_or(f32::NAN), y.as_f32().unwrap_or(f32::NAN)),
                _ => v2(f32::NAN, f32::NAN),
            };
            // A roll is longer than the pattern table is wide.
            if !(at.x.abs() <= 1.0e5 && at.y.abs() <= 1.0e6) {
                return Err(damaged(&p.at("at"), "is not a place on the fabric"));
            }
            let placed = Placed {
                id: p.id("id")?,
                fabric: p.id("fabric")?,
                pattern: p.id("pattern")?,
                size: p.json.get("size").and_then(Json::as_u32).unwrap_or(0),
                copy: p.num_or("copy", 0.0, 1.0e6, 0.0)? as u32,
                flipped: p.flag_or("flipped", false)?,
                at,
                turn: p.num_or("turn", -360.0, 360.0, 0.0)?,
                locked: p.flag_or("locked", false)?,
                bolt: p.json.get("bolt").and_then(Json::as_u32).unwrap_or(0),
            };
            if placed.bolt != 0 && !of.bolts.iter().any(|b| b.id == placed.bolt && b.fabric == placed.fabric)
            {
                return Err(damaged(&p.at("bolt"), "is not a bolt of the piece's fabric"));
            }
            let piece = patterns.iter().find(|q| q.id == placed.pattern);
            if piece.is_none_or(|q| q.fabric != placed.fabric) || (placed.size != 0 && !known(placed.size)) {
                return Err(damaged(&p.path, "places a piece that is not in the garment"));
            }
            ids.push(placed.id);
            m.placed.push(placed);
        }
        Ok(m)
    }
}

/// A name for something new: what was given, or this one.
pub fn name_or(given: Option<&str>, otherwise: &str) -> String {
    clean_name(given.filter(|n| !n.trim().is_empty()).unwrap_or(otherwise))
}
