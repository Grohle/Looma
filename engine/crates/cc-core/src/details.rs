//! The finished details of a garment: painted edges, seam taping, bonded interlining, pieces that
//! hold their draped shape, and edges drawn as two layers joined.
//!
//! What is put on an edge is a `Run` (see `trims`): a place on an edge, the way the edges run, to a
//! place on another. Paint sits on outlines only; a tape may also follow a line inside a piece.
//! Everything here hangs from `Document` and is kept in step with the pieces after every edit, as
//! `Trims` is.

use crate::doc::{limits, words, Id, Pattern};
use crate::geom;
use crate::json::Json;
use crate::math::Vec2;
use crate::project::{clean_name, color_to_hex};
use crate::trims::{Reader, Run};

/// The most paints, tapes and bonds a garment may have, and styles of paint.
pub const MAX_DETAILS: usize = 2_000;
pub const MAX_PAINT_STYLES: usize = 500;

words!(
    /// What the paint itself is made of: how it takes the light.
    PaintMaterial { Matte = "matte", Leather = "leather", Gloss = "gloss" }
);
words!(
    /// How far a tape continues past an end of its run.
    TapeEnd { None = "none", Outline = "outline", Tape = "tape" }
);
words!(
    /// The kinds of interlining and reinforcement that can be fused on. `Custom` is what was edited
    /// by hand: its values are then whatever they were left at.
    BondPreset {
        Common = "common",
        Lapel = "lapel",
        Nonwoven = "nonwoven",
        NonwovenSmall = "nonwoven-small",
        PocketBone = "pocket-bone",
        Undercollar = "undercollar",
        Custom = "custom"
    }
);
words!(
    /// The tapes a garment is reinforced with.
    TapePreset { Narrow = "narrow", Plain = "plain", Wide = "wide", Heavy = "heavy" }
);

/// The ranges values must stay within, shared by the file reader and the commands.
pub mod ranges {
    pub const PAINT_THICKNESS: (f32, f32) = (0.2, 10.0);
    /// 0 is a square-edged bead, 1 fully round.
    pub const PAINT_ROUNDNESS: (f32, f32) = (0.0, 1.0);
    pub const TAPE_WIDTH: (f32, f32) = (2.0, 60.0);
    /// Grams per square metre of the bonded layer.
    pub const BOND_WEIGHT: (f32, f32) = (0.0, 500.0);
    /// Resistance the bonded layer adds to the fabric's own, 0 to 100.
    pub const BOND_STRETCH: (f32, f32) = (0.0, 100.0);
    pub const BOND_BEND: (f32, f32) = (0.0, 100.0);
    pub const SOLIDIFY_STRENGTH: (f32, f32) = (0.0, 100.0);
}

/// What a paint is finished like. A paint on an edge points to one, so editing a style changes
/// every edge that uses it. Style 0 is always there.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintStyle {
    pub id: Id,
    pub name: String,
    /// sRGB.
    pub color: [f32; 3],
    pub material: PaintMaterial,
}

impl PaintStyle {
    pub fn new(id: Id, name: &str) -> PaintStyle {
        PaintStyle {
            id,
            name: name.into(),
            // Edge paint as the leather trade finishes it: a dark, dull bead.
            color: [38.0 / 255.0, 30.0 / 255.0, 24.0 / 255.0],
            material: PaintMaterial::Matte,
        }
    }

    /// 0 is chalk, 1 is polished.
    pub fn shine(&self) -> f32 {
        match self.material {
            PaintMaterial::Matte => 0.1,
            PaintMaterial::Leather => 0.25,
            PaintMaterial::Gloss => 0.7,
        }
    }

    pub fn to_json(&self) -> Json {
        Json::obj()
            .with("id", self.id.into())
            .with("name", Json::str(&self.name))
            .with("color", Json::str(color_to_hex(self.color)))
            .with("material", Json::str(self.material.key()))
    }

    /// Reads a style from an object of the file, for a style of its own: a file of one style, or
    /// the whole project.
    pub fn read(o: &Reader<'_>, id: Id) -> Result<PaintStyle, String> {
        let d = PaintStyle::new(id, &clean_name(&o.text("name")));
        Ok(PaintStyle {
            color: o.color("color", d.color)?,
            material: o.word("material", PaintMaterial::from_key, d.material)?,
            ..d
        })
    }
}

/// A painted finish along a stretch of a pattern outline, as leather goods are finished.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgePaint {
    pub id: Id,
    pub name: String,
    /// An outline only: paint cannot sit on a line inside a piece.
    pub run: Run,
    pub style: Id,
    /// How far the paint stands out beyond the edge, in millimetres.
    pub thickness: f32,
    /// How round the bead is, 0 square to 1 round.
    pub roundness: f32,
    /// Some when this paint is one of several layers sewn together that read as one painted edge:
    /// the id of the paint that was kept. The lead carries its own id, never another's.
    pub merged: Option<Id>,
}

impl EdgePaint {
    /// The paint this one is merged into, or itself.
    pub fn lead(&self) -> Id {
        self.merged.unwrap_or(self.id)
    }
}

/// A tape laid along a stretch of edge so it does not droop under gravity.
#[derive(Clone, Debug, PartialEq)]
pub struct SeamTape {
    pub id: Id,
    pub run: Run,
    /// Across the tape, in millimetres.
    pub width: f32,
    pub preset: TapePreset,
    /// How far the tape runs past its start and its end.
    pub extend: [TapeEnd; 2],
}

impl SeamTape {
    /// The stiffness the preset gives it, 0 to 100.
    pub fn stiffness(&self) -> f32 {
        match self.preset {
            TapePreset::Narrow => 60.0,
            TapePreset::Plain => 70.0,
            TapePreset::Wide => 80.0,
            TapePreset::Heavy => 90.0,
        }
    }
}

/// What a preset makes of the bonded layer: its areal weight in grams per square metre, and the
/// resistance it adds to the fabric's own, 0 to 100. A zero leaves the fabric as it is.
pub fn bond_preset(preset: BondPreset) -> (f32, f32, f32) {
    match preset {
        // Fusible (Common): tricot interfacing, 47 gsm.
        BondPreset::Common => (47.0, 20.0, 45.0),
        // Fusible (Lapel): wefted interfacing, 30 gsm.
        BondPreset::Lapel => (30.0, 15.0, 60.0),
        // Fusible (Nonwoven): fibre web, 40 gsm.
        BondPreset::Nonwoven => (40.0, 25.0, 35.0),
        // Fusible (Nonwoven, small parts): a stronger fibre web, 32 gsm.
        BondPreset::NonwovenSmall => (32.0, 35.0, 50.0),
        // Reinforcement (pocket bone): fibre web without fuse, 40 gsm.
        BondPreset::PocketBone => (40.0, 55.0, 70.0),
        // Reinforcement (undercollar): hair cloth, 180 gsm.
        BondPreset::Undercollar => (180.0, 40.0, 90.0),
        // What was edited by hand: whatever it was left at.
        BondPreset::Custom => (0.0, 0.0, 0.0),
    }
}

/// Interlining fused onto a whole piece, or onto a closed shape inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bond {
    pub pattern: Id,
    /// A closed shape inside the piece, by its id; `None` fuses onto the whole piece.
    pub shape: Option<Id>,
    pub preset: BondPreset,
    /// Grams per square metre of the bonded layer.
    pub weight: f32,
    /// Resistance added to the fabric's own, 0 to 100.
    pub stretch: f32,
    pub bend: f32,
}

impl Bond {
    /// Takes the values of a preset.
    pub fn take_preset(&mut self, preset: BondPreset) {
        self.preset = preset;
        let (weight, stretch, bend) = bond_preset(preset);
        (self.weight, self.stretch, self.bend) = (weight, stretch, bend);
    }
}

/// A piece that keeps the draped shape it had when this was set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solidify {
    pub pattern: Id,
    /// How firmly the shape is kept, 0 to 100.
    pub strength: f32,
}

/// What a document holds of all this.
#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    pub paint_styles: Vec<PaintStyle>,
    pub paints: Vec<EdgePaint>,
    pub tapes: Vec<SeamTape>,
    pub bonds: Vec<Bond>,
    pub solidify: Vec<Solidify>,
    /// Pieces whose cut edge is drawn as if two layers were joined face to face.
    pub doubled: Vec<Id>,
}

impl Default for Details {
    fn default() -> Details {
        Details {
            paint_styles: vec![PaintStyle::new(0, "Default Edge Paint")],
            paints: Vec::new(),
            tapes: Vec::new(),
            bonds: Vec::new(),
            solidify: Vec::new(),
            doubled: Vec::new(),
        }
    }
}

/// Where the segment `ab` crosses `cd`, as a share of `ab`.
fn crossing_share(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<f32> {
    let (r, s) = (b - a, d - c);
    let det = r.cross(s);
    if det.abs() < 1e-9 {
        return None;
    }
    let (t, u) = ((c - a).cross(s) / det, (c - a).cross(r) / det);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

impl Details {
    pub fn paint_style(&self, id: Id) -> &PaintStyle {
        self.paint_styles.iter().find(|s| s.id == id).unwrap_or(&self.paint_styles[0])
    }

    /// The bond fused onto a whole piece.
    pub fn bond_of(&self, pattern: Id) -> Option<&Bond> {
        self.bonds.iter().find(|b| b.pattern == pattern && b.shape.is_none())
    }

    /// The bonds on the shapes inside a piece.
    pub fn shape_bonds(&self, pattern: Id) -> impl Iterator<Item = &Bond> {
        self.bonds.iter().filter(move |b| b.pattern == pattern && b.shape.is_some())
    }

    pub fn solidify_of(&self, pattern: Id) -> Option<Solidify> {
        self.solidify.iter().copied().find(|s| s.pattern == pattern)
    }

    pub fn doubled(&self, pattern: Id) -> bool {
        self.doubled.contains(&pattern)
    }

    /// How many edges use a paint style.
    pub fn uses_paint_style(&self, id: Id) -> usize {
        self.paints.iter().filter(|p| p.style == id).count()
    }

    /// The run a tape is actually laid along, once its ends are extended. `To Outline` runs the
    /// tape on from an end to the end of the edge that end is on: the corner of the outline, or the
    /// end of the line inside the piece. `To Tape` runs it on to the nearest place the edge it ends
    /// on crosses another tape of the same piece.
    pub fn tape_run(&self, tape: &SeamTape, patterns: &[Pattern]) -> Run {
        let Some(p) = patterns.iter().find(|p| p.id == tape.run.pattern) else { return tape.run };
        let mut run = tape.run;
        let others: Vec<Vec<Vec2>> = self
            .tapes
            .iter()
            .filter(|t| t.id != tape.id && t.run.pattern == tape.run.pattern)
            .map(|t| t.run.line(p))
            .collect();
        for end in 0..2 {
            match tape.extend[end] {
                TapeEnd::None => {}
                TapeEnd::Outline => {
                    if end == 0 {
                        run.from_at = 0.0;
                    } else {
                        run.to_at = 1.0;
                    }
                }
                TapeEnd::Tape => {
                    // The places along the edge the end is on where another tape crosses it.
                    let point = if end == 0 { run.from } else { run.to };
                    let Some(edge) = p.line_of(point) else { continue };
                    let total = geom::polyline_length(&edge).max(1e-3);
                    let mut crossings: Vec<f32> = Vec::new();
                    for (i, s) in edge.windows(2).enumerate() {
                        let walked = geom::polyline_length(&edge[..=i]);
                        for o in others.iter().flat_map(|l| l.windows(2)) {
                            if let Some(t) = crossing_share(s[0], s[1], o[0], o[1]) {
                                crossings.push((walked + t * geom::polyline_length(s)) / total);
                            }
                        }
                    }
                    let now = if end == 0 { run.from_at } else { run.to_at };
                    let nearer = |a: f32, b: f32| if end == 0 { a.max(b) } else { a.min(b) };
                    if let Some(at) = crossings
                        .iter()
                        .filter(|&&at| if end == 0 { at < now - 1e-4 } else { at > now + 1e-4 })
                        .copied()
                        .reduce(nearer)
                    {
                        if end == 0 {
                            run.from_at = at;
                        } else {
                            run.to_at = at;
                        }
                    }
                }
            }
        }
        run.tidy(p)
    }

    // ---- keeping in step with the pieces ------------------------------------------------------

    /// After any change to the pieces: what lay on something that is gone goes too, and nothing
    /// names what is not there.
    pub fn settle(&mut self, patterns: &[Pattern]) {
        let piece = |id: Id| patterns.iter().find(|p| p.id == id);
        let alive = |r: &Run| piece(r.pattern).is_some_and(|p| !r.lines(p).is_empty());
        self.paints
            .retain(|x| alive(&x.run) && !x.run.inner(piece(x.run.pattern).expect("alive just found it")));
        self.tapes.retain(|x| alive(&x.run));
        self.bonds.retain(|b| {
            piece(b.pattern)
                .is_some_and(|p| b.shape.is_none_or(|l| p.inner.iter().any(|i| i.id == l && i.closed)))
        });
        self.solidify.retain(|s| piece(s.pattern).is_some());
        self.doubled.retain(|&id| piece(id).is_some());
        // A merged group that lost its lead is a set of paints again.
        let kept: Vec<Id> = self.paints.iter().filter(|p| p.merged == Some(p.id)).map(|p| p.id).collect();
        for p in self.paints.iter_mut() {
            if p.merged.is_some_and(|m| m != p.id && !kept.contains(&m)) {
                p.merged = None;
            }
        }
        let styles: Vec<Id> = self.paint_styles.iter().map(|s| s.id).collect();
        for p in self.paints.iter_mut() {
            if !styles.contains(&p.style) {
                p.style = 0;
            }
        }
    }

    /// The runs that follow the pieces: paint and tape.
    fn runs(&mut self) -> impl Iterator<Item = &mut Run> {
        self.paints.iter_mut().map(|p| &mut p.run).chain(self.tapes.iter_mut().map(|t| &mut t.run))
    }

    /// An edge was cut in two at a share of its length; the part after the cut starts at `new`.
    pub fn split(&mut self, pattern: Id, edge: Id, at: f32, new: Id) {
        self.runs().filter(|r| r.pattern == pattern).for_each(|r| r.split(edge, at, new));
    }

    /// A piece was mirrored; `renamed` says what each edge is called now.
    pub fn mirror(&mut self, pattern: Id, renamed: &[(Id, Id)]) {
        for r in self.runs().filter(|r| r.pattern == pattern) {
            r.mirror(renamed);
        }
    }

    /// Part of a pattern became another: what lies on the edges that moved goes with it. See
    /// `Document::hand_over`.
    pub fn hand_over(&mut self, from: Id, to: Id, edges: &std::collections::BTreeSet<Id>) {
        for r in self.runs().filter(|r| r.pattern == from && edges.contains(&r.from)) {
            r.pattern = to;
        }
    }

    /// Two pieces became one along an edge of each: the second's details move to the first, and
    /// what ran along the joint goes. See `Trims::join`.
    pub fn join(&mut self, a: crate::doc::EdgeRef, b: crate::doc::EdgeRef, next: Id) {
        let whole = |r: &Run| {
            let on = |e: crate::doc::EdgeRef| r.pattern == e.pattern && r.from == e.point && r.to == e.point;
            !on(a) && !on(b)
        };
        self.paints.retain(|x| whole(&x.run));
        self.tapes.retain(|x| whole(&x.run));
        let now = |id: Id| if id == next { a.point } else { id };
        for r in self.runs().filter(|r| r.pattern == b.pattern) {
            (r.pattern, r.from, r.to) = (a.pattern, now(r.from), now(r.to));
        }
    }

    /// Puts on a copy of a piece what its original has; `points` says what each of its points is
    /// called in the copy.
    pub fn copy_piece(&mut self, from: Id, to: Id, points: &[(Id, Id)], new_id: &mut dyn FnMut() -> Id) {
        let now = |old: Id| points.iter().find(|(o, _)| *o == old).map_or(old, |(_, n)| *n);
        let run = |r: &Run| Run { pattern: to, from: now(r.from), to: now(r.to), ..*r };
        let made: Vec<EdgePaint> = self
            .paints
            .iter()
            .filter(|x| x.run.pattern == from)
            .map(|x| {
                let mut c = x.clone();
                (c.id, c.run) = (new_id(), run(&x.run));
                // The copy is a paint of its own; a merged group does not come along with it.
                c.merged = None;
                c
            })
            .collect();
        self.paints.extend(made);
        let made: Vec<SeamTape> = self
            .tapes
            .iter()
            .filter(|x| x.run.pattern == from)
            .map(|x| {
                let mut c = x.clone();
                (c.id, c.run) = (new_id(), run(&x.run));
                c
            })
            .collect();
        self.tapes.extend(made);
        let moved: Vec<Bond> = self
            .bonds
            .iter()
            .filter(|b| b.pattern == from)
            .map(|b| Bond { pattern: to, shape: b.shape.map(now), ..b.clone() })
            .collect();
        self.bonds.extend(moved);
        if let Some(&s) = self.solidify.iter().find(|s| s.pattern == from) {
            self.solidify.push(Solidify { pattern: to, ..s });
        }
        if self.doubled.contains(&from) {
            self.doubled.push(to);
        }
    }

    /// What of this the cloth feels: when it changes, the cloth is tied anew.
    pub fn felt(&self) -> impl PartialEq + '_ {
        let bonds: Vec<_> =
            self.bonds.iter().map(|b| (b.pattern, b.shape, (b.weight, b.stretch, b.bend))).collect();
        let tapes: Vec<_> =
            self.tapes.iter().map(|t| (t.id, t.run, (t.width, t.preset, t.stiffness()), t.extend)).collect();
        let solidify: Vec<Solidify> = self.solidify.to_vec();
        (bonds, tapes, solidify)
    }
}

// ---- the project file -------------------------------------------------------------------------

fn run_json(run: Run) -> Json {
    Json::obj()
        .with("pattern", run.pattern.into())
        .with("from", run.from.into())
        .with("fromAt", run.from_at.into())
        .with("to", run.to.into())
        .with("toAt", run.to_at.into())
}

impl Details {
    pub fn to_json(&self) -> Json {
        let paints = self.paints.iter().map(|p| {
            Json::obj()
                .with("id", p.id.into())
                .with("name", Json::str(&p.name))
                .with("run", run_json(p.run))
                .with("style", p.style.into())
                .with("thickness", p.thickness.into())
                .with("roundness", p.roundness.into())
                .with("merged", p.merged.map_or(Json::Null, Json::from))
        });
        let tapes = self.tapes.iter().map(|t| {
            Json::obj()
                .with("id", t.id.into())
                .with("run", run_json(t.run))
                .with("width", t.width.into())
                .with("preset", Json::str(t.preset.key()))
                .with("extend", Json::Arr(t.extend.map(|e| Json::str(e.key())).to_vec()))
        });
        let bonds = self.bonds.iter().map(|b| {
            Json::obj()
                .with("pattern", b.pattern.into())
                .with("shape", b.shape.map_or(Json::Null, Json::from))
                .with("preset", Json::str(b.preset.key()))
                .with("weight", b.weight.into())
                .with("stretch", b.stretch.into())
                .with("bend", b.bend.into())
        });
        let solidify = self
            .solidify
            .iter()
            .map(|s| Json::obj().with("pattern", s.pattern.into()).with("strength", s.strength.into()));
        Json::obj()
            .with("paintStyles", Json::Arr(self.paint_styles.iter().map(|s| s.to_json()).collect()))
            .with("paints", Json::Arr(paints.collect()))
            .with("tapes", Json::Arr(tapes.collect()))
            .with("bonds", Json::Arr(bonds.collect()))
            .with("solidify", Json::Arr(solidify.collect()))
            .with("doubled", Json::Arr(self.doubled.iter().map(|&d| d.into()).collect()))
    }

    /// Reads it from a project file, trusting nothing. `ids` receives every identifier used.
    pub fn read(json: &Json, patterns: &[Pattern], ids: &mut Vec<Id>) -> Result<Details, String> {
        let g = Reader::new(json, "details")?;
        let mut d = Details::default();
        let mut styles = Vec::new();
        for o in g.list("paintStyles", MAX_PAINT_STYLES)? {
            let id = o.json.get("id").and_then(Json::as_u32);
            let Some(id) = id else { return o.wrong("id", "is not a style's number") };
            if id == 0 && styles.iter().any(|s: &PaintStyle| s.id == 0) {
                return o.wrong("id", "is the default style a second time");
            }
            if id > 0 {
                ids.push(id);
            }
            styles.push(PaintStyle::read(&o, id)?);
        }
        if let Some(i) = styles.iter().position(|s| s.id == 0) {
            d.paint_styles[0] = styles.remove(i);
        }
        d.paint_styles.extend(styles);
        let style = |d: &Details, o: &Reader<'_>| -> Result<Id, String> {
            match o.json.get("style").map_or(Some(0), Json::as_u32) {
                Some(id) if d.paint_styles.iter().any(|s| s.id == id) => Ok(id),
                _ => o.wrong("style", "names a style that does not exist"),
            }
        };
        for o in g.list("paints", MAX_DETAILS)? {
            let run = read_run(&o, patterns, "run")?;
            let piece = patterns.iter().find(|p| p.id == run.pattern).expect("read_run found it");
            if run.inner(piece) {
                return o.wrong("run", "is inside the piece: paint sits on outlines only");
            }
            d.paints.push(EdgePaint {
                id: o.id("id")?,
                name: clean_name(&o.text("name")),
                run,
                style: style(&d, &o)?,
                thickness: o.num("thickness", ranges::PAINT_THICKNESS, 1.0)?,
                roundness: o.num("roundness", ranges::PAINT_ROUNDNESS, 1.0)?,
                merged: match o.json.get("merged") {
                    None | Some(Json::Null) => None,
                    Some(_) => Some(o.id("merged")?),
                },
            });
        }
        let mut named: Vec<Id> = Vec::new();
        for p in &d.paints {
            ids.push(p.id);
            if let Some(m) = p.merged.filter(|m| *m != p.id) {
                named.push(m);
            }
        }
        for m in named {
            if !d.paints.iter().any(|p| p.id == m && p.merged == Some(m)) {
                return Err(format!("details.paints name the paint {m} as merged, which is not there"));
            }
        }
        for o in g.list("tapes", MAX_DETAILS)? {
            let extend = match o.json.get("extend").map(Json::as_array) {
                None => [TapeEnd::None; 2],
                Some(Some([a, b])) => [
                    a.as_str().and_then(TapeEnd::from_key).unwrap_or(TapeEnd::None),
                    b.as_str().and_then(TapeEnd::from_key).unwrap_or(TapeEnd::None),
                ],
                Some(_) => return o.wrong("extend", "is not a pair of words"),
            };
            d.tapes.push(SeamTape {
                id: o.id("id")?,
                run: read_run(&o, patterns, "run")?,
                width: o.num("width", ranges::TAPE_WIDTH, 15.0)?,
                preset: o.word("preset", TapePreset::from_key, TapePreset::Plain)?,
                extend,
            });
        }
        ids.extend(d.tapes.iter().map(|t| t.id));
        for o in g.list("bonds", MAX_DETAILS)? {
            let pattern = o.id("pattern")?;
            let Some(piece) = patterns.iter().find(|p| p.id == pattern) else {
                return o.wrong("pattern", "names a pattern that does not exist");
            };
            let shape = match o.json.get("shape") {
                None | Some(Json::Null) => None,
                Some(_) => {
                    let id = o.id("shape")?;
                    if !piece.inner.iter().any(|l| l.id == id && l.closed) {
                        return o.wrong("shape", "names no closed shape of the piece");
                    }
                    Some(id)
                }
            };
            let preset = o.word("preset", BondPreset::from_key, BondPreset::Custom)?;
            let (weight, stretch, bend) = bond_preset(preset);
            d.bonds.push(Bond {
                pattern,
                shape,
                preset,
                weight: o.num("weight", ranges::BOND_WEIGHT, weight)?,
                stretch: o.num("stretch", ranges::BOND_STRETCH, stretch)?,
                bend: o.num("bend", ranges::BOND_BEND, bend)?,
            });
        }
        for o in g.list("solidify", MAX_DETAILS)? {
            let pattern = o.id("pattern")?;
            if !patterns.iter().any(|p| p.id == pattern) {
                return o.wrong("pattern", "names a pattern that does not exist");
            }
            d.solidify
                .push(Solidify { pattern, strength: o.num("strength", ranges::SOLIDIFY_STRENGTH, 50.0)? });
        }
        if let Some(list) = g.json.get("doubled").and_then(Json::as_array) {
            if list.len() > limits::MAX_PATTERNS {
                return g.wrong("doubled", "has more pieces than a garment can have");
            }
            for v in list {
                let id = match v.as_u32() {
                    Some(id) => id,
                    None => return g.wrong("doubled", "is not a list of identifiers"),
                };
                if !patterns.iter().any(|p| p.id == id) {
                    return g.wrong("doubled", "names a pattern that does not exist");
                }
                d.doubled.push(id);
            }
        }
        Ok(d)
    }
}

/// A run read from an object of the file: it has to lie on one path of the piece.
fn read_run(o: &Reader<'_>, patterns: &[Pattern], key: &str) -> Result<Run, String> {
    let r = Reader::new(o.json.get(key).unwrap_or(&Json::Null), &format!("{}.{key}", o.path))?;
    let share = (0.0, 1.0);
    let run = Run {
        pattern: r.id("pattern")?,
        from: r.id("from")?,
        from_at: r.num("fromAt", share, 0.0)?,
        to: r.id("to")?,
        to_at: r.num("toAt", share, 1.0)?,
    };
    let piece = patterns.iter().find(|p| p.id == run.pattern);
    match piece {
        Some(p) if !run.lines(p).is_empty() => Ok(run),
        _ => Err(format!("{}.{key} names a part of an outline that does not exist", o.path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Cutting, Document, Inner, Placement, Point};
    use crate::math::{v2, Vec2};

    /// A rectangle piece with ids of its own.
    fn piece(doc: &mut Document, w: f32, h: f32) -> Pattern {
        let (hw, hh) = (w * 0.5, h * 0.5);
        let pts = [v2(-hw, -hh), v2(hw, -hh), v2(hw, hh), v2(-hw, hh)];
        let points = pts
            .into_iter()
            .map(|p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
            .collect();
        Pattern {
            id: doc.new_id(),
            name: "Piece".into(),
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric: doc.fabrics[0].id,
            placement: Placement::default(),
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: Cutting::default(),
            inner: Vec::new(),
        }
    }

    #[test]
    fn a_tape_runs_on_to_the_end_of_its_edge_and_to_another_tape() {
        let mut doc = Document::new();
        let mut p = piece(&mut doc, 200.0, 100.0);
        // A line that reaches the bottom edge of the piece.
        let (a, b) = (doc.new_id(), doc.new_id());
        p.inner.push(Inner::new(
            doc.new_id(),
            vec![
                Point { id: a, p: v2(0.0, 20.0), curve: Vec::new(), bezier: false },
                Point { id: b, p: v2(0.0, -50.0), curve: Vec::new(), bezier: false },
            ],
            false,
        ));
        let pattern = p.id;
        let bottom = p.points[0].id;
        doc.patterns.push(p);
        let mut d = Details::default();
        // A tape along a stretch of the line, extended to the outline: the whole line.
        d.tapes.push(SeamTape {
            id: 1,
            run: Run { pattern, from: a, from_at: 0.2, to: a, to_at: 1.0 },
            width: 15.0,
            preset: TapePreset::Plain,
            extend: [TapeEnd::Outline, TapeEnd::None],
        });
        assert_eq!(
            d.tape_run(&d.tapes[0], &doc.patterns),
            Run { pattern, from: a, from_at: 0.0, to: a, to_at: 1.0 }
        );
        // Along the outline, To Outline takes the edge the run lies on whole.
        d.tapes[0].run = Run { pattern, from: bottom, from_at: 0.3, to: bottom, to_at: 0.8 };
        d.tapes[0].extend = [TapeEnd::Outline; 2];
        assert_eq!(
            d.tape_run(&d.tapes[0], &doc.patterns),
            Run { pattern, from: bottom, from_at: 0.0, to: bottom, to_at: 1.0 }
        );
        // To Tape runs on to where another tape of the piece crosses that edge: the line meets the
        // bottom edge at x = 0, half way along it.
        d.tapes.push(SeamTape {
            id: 2,
            run: Run { pattern, from: a, from_at: 0.0, to: a, to_at: 1.0 },
            width: 15.0,
            preset: TapePreset::Plain,
            extend: [TapeEnd::None; 2],
        });
        d.tapes[0].extend = [TapeEnd::Tape, TapeEnd::None];
        d.tapes[0].run = Run { pattern, from: bottom, from_at: 0.6, to: bottom, to_at: 0.9 };
        let run = d.tape_run(&d.tapes[0], &doc.patterns);
        assert!((run.from_at - 0.5).abs() < 1e-3, "the tape ran back to {run:?}");
        assert!((run.to_at - 0.9).abs() < 1e-3);
        // And a tape that stops short of the outline runs on from its end to the tape there.
        d.tapes[1].run = Run { pattern, from: a, from_at: 0.0, to: a, to_at: 0.7 };
        d.tapes[1].extend = [TapeEnd::None, TapeEnd::Tape];
        d.tapes[0].run = Run { pattern, from: bottom, from_at: 0.4, to: bottom, to_at: 0.8 };
        let run = d.tape_run(&d.tapes[1], &doc.patterns);
        assert!((run.to_at - 1.0).abs() < 1e-3, "the line's tape ran on to {run:?}");
    }

    #[test]
    fn what_hangs_on_a_piece_goes_when_it_does() {
        let mut doc = Document::new();
        let p = piece(&mut doc, 200.0, 100.0);
        let (pattern, point) = (p.id, p.points[1].id);
        doc.patterns.push(p);
        let mut d = Details::default();
        d.paints.push(EdgePaint {
            id: 1,
            name: "Hem".into(),
            run: Run::edge(pattern, point),
            style: 0,
            thickness: 1.0,
            roundness: 1.0,
            merged: None,
        });
        d.bonds.push(Bond {
            pattern,
            shape: None,
            preset: BondPreset::Common,
            weight: 47.0,
            stretch: 20.0,
            bend: 45.0,
        });
        d.doubled.push(pattern);
        d.settle(&doc.patterns);
        assert_eq!(d.paints.len(), 1);
        doc.patterns.clear();
        d.settle(&doc.patterns);
        assert!(d.paints.is_empty() && d.bonds.is_empty() && d.doubled.is_empty());
    }

    #[test]
    fn a_merged_group_without_its_lead_comes_apart() {
        let mut doc = Document::new();
        let p = piece(&mut doc, 200.0, 100.0);
        let (pattern, point) = (p.id, p.points[1].id);
        doc.patterns.push(p);
        let mut d = Details::default();
        for id in 1..=2 {
            d.paints.push(EdgePaint {
                id,
                name: "Edge".into(),
                run: Run::edge(pattern, point),
                style: 0,
                thickness: 1.0,
                roundness: 1.0,
                merged: Some(1),
            });
        }
        d.settle(&doc.patterns);
        assert!(d.paints.iter().all(|p| p.merged == Some(1)));
        d.paints.retain(|p| p.id != 1);
        d.settle(&doc.patterns);
        assert!(d.paints.iter().all(|p| p.merged.is_none()), "the group came apart");
    }

    #[test]
    fn the_file_round_trips_and_refuses_what_cannot_be() {
        let mut doc = Document::new();
        let mut p = piece(&mut doc, 200.0, 100.0);
        let (pattern, point) = (p.id, p.points[1].id);
        let inner = Inner::new(
            doc.new_id(),
            vec![
                Point { id: doc.new_id(), p: v2(-30.0, -20.0), curve: Vec::new(), bezier: false },
                Point { id: doc.new_id(), p: v2(30.0, -20.0), curve: Vec::new(), bezier: false },
                Point { id: doc.new_id(), p: v2(30.0, 20.0), curve: Vec::new(), bezier: false },
                Point { id: doc.new_id(), p: v2(-30.0, 20.0), curve: Vec::new(), bezier: false },
            ],
            true,
        );
        let (shape, first) = (inner.id, inner.points[0].id);
        p.inner.push(inner);
        doc.patterns.push(p);
        let mut d = Details::default();
        d.paint_styles.push(PaintStyle {
            id: 7,
            name: "Black".into(),
            color: [0.0; 3],
            material: PaintMaterial::Gloss,
        });
        d.paints.push(EdgePaint {
            id: 9,
            name: "Edge".into(),
            run: Run { pattern, from: point, from_at: 0.1, to: point, to_at: 0.9 },
            style: 7,
            thickness: 2.0,
            roundness: 0.5,
            merged: None,
        });
        d.tapes.push(SeamTape {
            id: 11,
            run: Run { pattern, from: first, from_at: 0.0, to: first, to_at: 1.0 },
            width: 20.0,
            preset: TapePreset::Heavy,
            extend: [TapeEnd::Tape, TapeEnd::Outline],
        });
        d.bonds.push(Bond {
            pattern,
            shape: Some(shape),
            preset: BondPreset::Undercollar,
            weight: 180.0,
            stretch: 40.0,
            bend: 90.0,
        });
        d.solidify.push(Solidify { pattern, strength: 80.0 });
        d.doubled.push(pattern);
        let text = d.to_json().to_pretty();
        let back = Details::read(&Json::parse(&text).unwrap(), &doc.patterns, &mut Vec::new()).unwrap();
        assert_eq!(back, d);

        // A paint on a line inside the piece, a bond on an open line, a doubled piece that is not
        // there: each refused with its place.
        let mut one = Details::default();
        one.paints.push(EdgePaint {
            id: 12,
            name: "Wrong".into(),
            run: Run { pattern, from: first, from_at: 0.0, to: first, to_at: 1.0 },
            style: 0,
            thickness: 1.0,
            roundness: 1.0,
            merged: None,
        });
        let said =
            Details::read(&Json::parse(&one.to_json().to_pretty()).unwrap(), &doc.patterns, &mut Vec::new());
        let wrong = said.is_err();
        assert!(wrong && said.unwrap_err().contains("outlines only"));
        let mut two = Details::default();
        two.bonds.push(Bond {
            pattern,
            shape: Some(first + 999),
            preset: BondPreset::Common,
            weight: 47.0,
            stretch: 20.0,
            bend: 45.0,
        });
        let said =
            Details::read(&Json::parse(&two.to_json().to_pretty()).unwrap(), &doc.patterns, &mut Vec::new());
        let wrong = said.is_err();
        assert!(wrong && said.unwrap_err().contains("names no closed shape"));
    }
}
