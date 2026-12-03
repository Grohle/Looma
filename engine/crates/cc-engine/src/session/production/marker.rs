//! The marker: every piece of every size and garment laid on its fabric, how much of it that takes,
//! and moving pieces by hand.

use super::{ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::nest::{self, Effort, Fabric, Item, Nest, Spot};
use cc_core::doc::{limits, Id, Pattern, Role};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::production::{Bolt, Fold, GrainWays, Lay, MirrorCut, Motif, OnFold, Placed, Roll, MAX_PLACED};

/// See `Session::lies`.
const FAR_SIDE: f32 = 1000.0;

pub const ROLL_FOLDS: &[&str] = Fold::KEYS;
pub const WAYS: &[&str] = GrainWays::KEYS;
pub const LAYS: &[&str] = Lay::KEYS;
pub const MOTIFS: &[&str] = Motif::KEYS;
pub const FOLDS: &[&str] = OnFold::KEYS;
pub const MODES: &[&str] = &["all", "pending", "improve"];

/// Two hundred metres: the longest a marker gets.
const LONGEST: f32 = 200_000.0;

/// What a fabric must give: a piece, its size, the garment it is for and whether it is turned over.
#[derive(Clone, Copy, PartialEq)]
struct Wanted {
    pattern: Id,
    size: Id,
    copy: u32,
    flipped: bool,
}

/// What a fabric's marker comes to.
pub struct Laid {
    pub fabric: Id,
    pub roll: Roll,
    /// Every bolt there is, how much of it is taken and by how many pieces.
    pub bolts: Vec<(Bolt, f32, usize)>,
    pub length: f32,
    /// Square millimetres of fabric that go.
    pub area: f32,
    /// Square millimetres of the pieces, and of the fabric they take.
    pub pieces: f32,
    pub placed: usize,
    pub wanted: usize,
}

impl Laid {
    pub fn efficiency(&self) -> f32 {
        if self.area > 0.0 {
            self.pieces / self.area
        } else {
            0.0
        }
    }
}

impl Session {
    pub(super) fn edit_marker(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "marker.settings" => self.marker_settings(a),
            "marker.set-amount" => self.marker_set_amount(a),
            "marker.nest" => self.marker_nest(a),
            "marker.reset" => self.marker_reset(a),
            "marker.place" => self.marker_place(a),
            "marker.align" => self.marker_align(a),
            "marker.add" => self.marker_add(a),
            "marker.remove" => self.marker_remove(a),
            "marker.lock" => self.marker_lock(a),
            _ => return None,
        })
    }

    pub(super) fn query_marker(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "marker.report" => Ok(self.marker_report()),
            "marker.measure" => self.marker_measure(a),
            _ => return None,
        })
    }

    fn marker_settings(&mut self, a: &Args<'_>) -> CommandResult {
        let mut m = self.doc.production.marker.clone();
        m.ways = a.choice("ways")?.and_then(GrainWays::from_key).unwrap_or(m.ways);
        m.lean = a.number("lean", 0.0, 45.0)?.unwrap_or(m.lean);
        let all = a.number("buffer", 0.0, 200.0)?;
        for (slot, name) in
            m.buffer.iter_mut().zip(["buffer_left", "buffer_right", "buffer_top", "buffer_bottom"])
        {
            *slot = a.number(name, 0.0, 200.0)?.or(all).unwrap_or(*slot);
        }
        m.max_length = a.number("max_length", 0.0, LONGEST)?.unwrap_or(m.max_length);
        m.bundle = a.flag("bundle")?.unwrap_or(m.bundle);
        m.by_size = a.flag("by_size")?.unwrap_or(m.by_size);
        m.costing = a.flag("costing")?.unwrap_or(m.costing);
        m.sewing_line = a.flag("sewing_line")?.unwrap_or(m.sewing_line);
        m.shrink = a.flag("shrink")?.unwrap_or(m.shrink);
        m.across = a.flag("across")?.unwrap_or(m.across);
        m.garments = a.integer("garments", 1, 1000)?.map_or(m.garments, |n| n as u32);
        self.doc.production.marker = m;
        ok()
    }

    /// How many garments of a size the marker is for.
    fn marker_set_amount(&mut self, a: &Args<'_>) -> CommandResult {
        let size = a.need_id("size")?;
        self.doc.production.group_of(size).ok_or_else(|| CommandError::not_found("size", size))?;
        let count = a.integer("count", 0, 1000)?.unwrap_or(0) as u32;
        let amounts = &mut self.doc.production.marker.amounts;
        amounts.retain(|x| x.0 != size);
        if count > 0 {
            amounts.push((size, count));
        }
        ok()
    }

    // ---- what must be cut --------------------------------------------------------------------

    /// How many garments the marker is for.
    pub(super) fn garments(&self) -> u32 {
        let p = &self.doc.production;
        let of = |g: &cc_core::production::SizeGroup| {
            p.marker.amounts.iter().filter(|(s, _)| g.index(*s).is_some()).map(|x| x.1).sum::<u32>()
        };
        match p.groups.iter().map(of).max().unwrap_or(0) {
            0 => p.marker.garments,
            n => n,
        }
    }

    /// Every piece to cut from a fabric.
    fn wanted(&self, fabric: Id) -> Vec<Wanted> {
        let p = &self.doc.production;
        let garments = self.garments();
        let hands = if p.roll(fabric).doubled() { self.hands(fabric) } else { Vec::new() };
        let mut out = Vec::new();
        for piece in
            self.doc.patterns.iter().filter(|q| q.fabric == fabric && q.cutting.role != Role::Template)
        {
            let group = p.graded(piece.id).and_then(|g| p.group(g.group));
            let mut sizes: Vec<(Id, u32)> = match group {
                Some(g) => p.marker.amounts.iter().filter(|(s, _)| g.index(*s).is_some()).copied().collect(),
                None => Vec::new(),
            };
            if sizes.is_empty() {
                sizes.push((group.map_or(0, |g| g.base), garments));
            }
            let mirror = p.piece(piece.id).mirror;
            if p.roll(fabric).doubled() {
                // Doubled, every cut comes out twice but those on the fold, which open into one.
                let alone = self.lies_on_fold(piece.id);
                if hands.iter().any(|h| h.1 == piece.id) {
                    continue;
                }
                let pairs = !alone && !hands.iter().any(|h| h.0 == piece.id) && self.comes_in_pairs(piece);
                for (size, count) in sizes {
                    let cuts = count * piece.cutting.count;
                    let lays = if pairs { cuts.div_ceil(2) } else { cuts };
                    out.extend((0..lays).map(|copy| Wanted {
                        pattern: piece.id,
                        size,
                        copy,
                        flipped: false,
                    }));
                }
                continue;
            }
            for (size, count) in sizes {
                for copy in 0..count {
                    for k in 0..piece.cutting.count {
                        // The second of a pair is the other hand.
                        out.push(Wanted {
                            pattern: piece.id,
                            size,
                            copy,
                            flipped: k % 2 == 1 && mirror != MirrorCut::None,
                        });
                    }
                }
            }
        }
        out
    }

    /// A piece in the size it is cut in.
    pub(super) fn cut_shape(&self, pattern: Id, size: Id) -> Option<Pattern> {
        let piece = self.doc.pattern(pattern)?;
        let g = self.doc.production.graded(pattern);
        let group = g.and_then(|g| self.doc.production.group(g.group));
        Some(self.as_cut(match (g, group) {
            (Some(g), Some(group)) if size != 0 && size != group.base => {
                cc_core::grade::in_size(piece, g, size)
            }
            _ => piece.clone(),
        }))
    }

    /// How a piece's own coordinates fall on the fabric: turned over or not, its grain along the
    /// fabric, larger by what will shrink, then turned and moved.
    pub(super) fn onto_fabric(&self, piece: &Pattern, x: &Placed) -> impl Fn(Vec2) -> Vec2 {
        let p = &self.doc.production;
        let mirror = if x.flipped { p.piece(piece.id).mirror } else { MirrorCut::None };
        let roll = p.roll(x.fabric);
        let larger = |percent: f32| if p.marker.shrink { 1.0 / (1.0 - percent / 100.0) } else { 1.0 };
        let (wider, longer) = (larger(roll.shrink_weft), larger(roll.shrink_warp));
        let grain = piece.cutting.grain.to_radians();
        let (turn, at) = (x.turn.to_radians(), x.at);
        // On the fold a piece lies head up or head down, at one side or the other, and never turns off it.
        let far = x.flipped;
        let (on_fold, down) = (self.lies_on_fold(piece.id), (x.turn - 180.0).abs() < 0.01);
        move |q| {
            if on_fold {
                let side = if far { -1.0 } else { 1.0 };
                return v2(q.x * wider * side, if down { -q.y } else { q.y } * longer) + at;
            }
            // Turned over, the grain leans the other way.
            let (q, grain) = match mirror {
                MirrorCut::None => (q, grain),
                MirrorCut::Horizontal => (v2(-q.x, q.y), -grain),
                MirrorCut::Vertical => (v2(q.x, -q.y), -grain),
            };
            let q = q.rotated(-grain);
            v2(q.x * wider, q.y * longer).rotated(turn) + at
        }
    }

    /// The outline a piece takes up on the fabric.
    pub(super) fn taken(&self, piece: &Pattern, x: &Placed) -> Vec<Vec2> {
        let line = if self.doc.production.marker.sewing_line { piece.outline() } else { piece.cut_line() };
        line.into_iter().map(self.onto_fabric(piece, x)).collect()
    }

    fn fabrics_arg(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        Ok(match a.id("fabric")? {
            Some(id) => {
                self.doc.fabric(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
                vec![id]
            }
            None => self.doc.fabrics.iter().map(|f| f.id).collect(),
        })
    }

    // ---- laying ------------------------------------------------------------------------------

    /// The ways a piece may lie on its fabric, in degrees from its grain. Its own rule goes before the
    /// fabric's, and the straightest way comes first.
    pub(super) fn turns(&self, pattern: Id, fabric: Id) -> Vec<f32> {
        let p = &self.doc.production;
        let info = p.piece(pattern);
        if self.lies_on_fold(pattern) {
            let ways = p.roll(fabric).ways.unwrap_or(p.marker.ways);
            let one = info.lay == Lay::One || (info.lay == Lay::Fabric && ways == GrainWays::One);
            let mut own = if one { vec![0.0] } else { vec![0.0, 180.0] };
            if p.roll(fabric).fold == Fold::Both {
                own.extend(own.clone().iter().map(|t| t + FAR_SIDE));
            }
            return own;
        }
        let of = |w: GrainWays| match w {
            GrainWays::One => vec![0.0],
            GrainWays::Two => vec![0.0, 180.0],
            GrainWays::Four => vec![0.0, 180.0, 90.0, 270.0],
        };
        let own = match info.lay {
            Lay::Fabric => of(p.roll(fabric).ways.unwrap_or(p.marker.ways)),
            Lay::One => of(GrainWays::One),
            Lay::Two => of(GrainWays::Two),
            Lay::Four => of(GrainWays::Four),
            Lay::Bias => vec![45.0, 225.0, 135.0, 315.0],
            Lay::Free => (0..8).map(|k| k as f32 * 45.0).collect(),
        };
        own.into_iter().map(|t| (t + info.lay_turn).rem_euclid(360.0)).collect()
    }

    fn placed_as(w: &Wanted, fabric: Id, at: Vec2, turn: f32) -> Placed {
        Placed {
            id: 0,
            fabric,
            pattern: w.pattern,
            size: w.size,
            copy: w.copy,
            flipped: w.flipped,
            at,
            turn,
            locked: false,
            bolt: 0,
        }
    }

    /// The bolts of a fabric that pieces are laid on, in the order they are used up: what is left of
    /// others first, and its own roll, which is bolt 0, last.
    pub(super) fn bolts(&self, fabric: Id) -> Vec<Bolt> {
        let p = &self.doc.production;
        let roll = p.roll(fabric);
        let mut out: Vec<Bolt> = p.bolts.iter().filter(|b| b.fabric == fabric && b.used).cloned().collect();
        // Doubled, only a rectangle can be laid.
        out.retain(|b| !roll.doubled() || b.shape.is_empty());
        out.sort_by_key(|b| b.shape.is_empty());
        if !roll.idle || out.is_empty() {
            out.push(self.bolt(fabric, 0));
        }
        out
    }

    /// One of them; the fabric's own roll for 0 or one that is gone.
    pub(super) fn bolt(&self, fabric: Id, id: Id) -> Bolt {
        let p = &self.doc.production;
        let roll = p.roll(fabric);
        p.bolts.iter().find(|b| b.id == id && id != 0).cloned().unwrap_or(Bolt {
            id: 0,
            fabric,
            name: String::new(),
            width: roll.width,
            length: roll.length,
            shape: Vec::new(),
            used: !roll.idle,
        })
    }

    /// Where across a bolt pieces can lie: off its selvedges, and from the fold when it is doubled.
    pub(super) fn usable(&self, bolt: &Bolt) -> (f32, f32) {
        let roll = self.doc.production.roll(bolt.fabric);
        match (roll.fold, bolt.shape.is_empty()) {
            (_, false) => (0.0, bolt.width),
            (Fold::One, _) => (0.0, (bolt.width * 0.5 - roll.selvedge).max(10.0)),
            (Fold::Both, _) => (0.0, (bolt.width * 0.5).max(10.0)),
            _ => (roll.selvedge, (bolt.width - roll.selvedge).max(roll.selvedge + 10.0)),
        }
    }

    /// How often the design repeats for a piece that has to match it, and where on the piece it does:
    /// its lower left corner, as it is drawn.
    pub(super) fn design(&self, piece: &Pattern, x: &Placed) -> (Vec2, Vec2) {
        let repeat = self.doc.production.roll(x.fabric).repeat;
        let motif = self.doc.production.piece(piece.id).motif;
        let on = |yes: bool, v: f32| if yes { v } else { 0.0 };
        // Across, a piece on the fold is already where it has to be.
        let repeat = v2(
            on(matches!(motif, Motif::Across | Motif::Both) && !self.lies_on_fold(piece.id), repeat.x),
            on(matches!(motif, Motif::Along | Motif::Both), repeat.y),
        );
        (repeat, self.onto_fabric(piece, x)(piece.bounds().0))
    }

    /// What is still to be laid on a fabric.
    fn pending(&self, fabric: Id) -> Vec<Wanted> {
        let mut laid: Vec<Wanted> = self
            .doc
            .production
            .marker
            .placed
            .iter()
            .filter(|x| x.fabric == fabric)
            .map(|x| self.stands_for(x))
            .collect();
        let mut out = self.wanted(fabric);
        out.retain(|w| match laid.iter().position(|l| l == w) {
            Some(i) => {
                laid.swap_remove(i);
                false
            }
            None => true,
        });
        out
    }

    /// The pieces as the nest takes them, with the angle of each of their ways.
    fn items(&self, bolt: &Bolt, wanted: &[Wanted]) -> Result<(Vec<Item>, Vec<Vec<f32>>), CommandError> {
        let fabric = bolt.fabric;
        let m = &self.doc.production.marker;
        let mut kinds: Vec<(Id, Id, bool, usize)> = Vec::new();
        let mut sizes: Vec<Id> = Vec::new();
        let mut items = Vec::new();
        let mut angles: Vec<Vec<f32>> = Vec::new();
        for w in wanted {
            let run = sizes.iter().position(|s| *s == w.size).unwrap_or_else(|| {
                sizes.push(w.size);
                sizes.len() - 1
            });
            let on_fold = self.lies_on_fold(w.pattern);
            let on_line = self.lies_on_line(w.pattern);
            let turns = self.turns(w.pattern, fabric);
            // With one direction to a bundle, each garment lies one way or the other, whole.
            let bundled = m.bundle
                && !on_fold
                && !on_line
                && self.doc.production.piece(w.pattern).lay == Lay::Fabric
                && turns.contains(&180.0);
            let hand = if bundled { 1 + (w.copy as usize + run) % 2 } else { 0 };
            let kind = (w.pattern, w.size, w.flipped, hand);
            let known = kinds.iter().position(|k| *k == kind);
            let shape = known.unwrap_or(kinds.len());
            let mut item =
                Item { shape, run: if m.by_size { run } else { 0 }, at_edge: on_fold, ..Item::default() };
            let piece = self
                .cut_shape(w.pattern, w.size)
                .ok_or_else(|| CommandError::not_found("pattern", w.pattern))?;
            item.repeat = self.design(&piece, &Self::placed_as(w, fabric, Vec2::ZERO, 0.0)).0;
            if known.is_none() {
                kinds.push(kind);
                if on_line {
                    let x = Self::placed_as(w, fabric, Vec2::ZERO, 0.0);
                    let mut own = Vec::new();
                    for (turn, on, _) in self.ways_on_lines(&piece, &x, bolt.id) {
                        let x = Placed { turn, ..x };
                        item.ways.push(self.taken(&piece, &x));
                        item.marks.push(self.design(&piece, &x).1);
                        item.on.push(on);
                        own.push(turn);
                    }
                    angles.push(own);
                    items.push(item);
                    continue;
                }
                let own = if hand > 0 { vec![(hand - 1) as f32 * 180.0] } else { turns };
                // A piece on the design lies straight; others may lean from their grain.
                let lean = self.doc.production.piece(w.pattern).lean.unwrap_or(m.lean);
                let leans: &[f32] = if lean > 0.0 && item.repeat == Vec2::ZERO && !on_fold {
                    &[0.0, 1.0, -1.0]
                } else {
                    &[0.0]
                };
                let ways: Vec<f32> =
                    leans.iter().flat_map(|l| own.iter().map(move |t| t + l * lean)).take(8).collect();
                for &turn in &ways {
                    let x = self.laid_as(w, fabric, Vec2::ZERO, turn);
                    item.far.push(on_fold && turn >= FAR_SIDE);
                    item.ways.push(self.taken(&piece, &x));
                    item.marks.push(self.design(&piece, &x).1);
                }
                angles.push(ways);
            }
            items.push(item);
        }
        Ok((items, angles))
    }

    /// Where the two selvedges meet, with both of them folded to the middle: no piece lies across it.
    pub(super) fn wall(&self, bolt: &Bolt) -> Option<(f32, f32)> {
        let roll = self.doc.production.roll(bolt.fabric);
        let middle = bolt.width * 0.25;
        (roll.fold == Fold::Both && bolt.shape.is_empty())
            .then_some((middle - roll.selvedge, middle + roll.selvedge))
    }

    /// The angle by which a nest knows how a piece lies: one on the fold at the far side is a thousand
    /// degrees further.
    fn lies(&self, x: &Placed) -> f32 {
        let far = x.flipped && self.lies_on_fold(x.pattern);
        x.turn + if far { FAR_SIDE } else { 0.0 }
    }

    fn laid_as(&self, w: &Wanted, fabric: Id, at: Vec2, angle: f32) -> Placed {
        let far = angle >= FAR_SIDE;
        let x = Self::placed_as(w, fabric, at, if far { angle - FAR_SIDE } else { angle });
        Placed { flipped: w.flipped || far, ..x }
    }

    /// Which of the wanted pieces a laid one is: on the fold, whichever side it lies at.
    fn stands_for(&self, x: &Placed) -> Wanted {
        let flipped = x.flipped && !self.lies_on_fold(x.pattern);
        Wanted { pattern: x.pattern, size: x.size, copy: x.copy, flipped }
    }

    /// Lays pieces on a bolt, round those that stay on it, and says which did not fit. With `improve`,
    /// on from where each lies now.
    fn lay_on(
        &self,
        bolt: &Bolt,
        wanted: &[Wanted],
        kept: &[Placed],
        improve: Option<(&[Placed], u32)>,
    ) -> Result<(Vec<Placed>, Vec<Wanted>), CommandError> {
        let m = &self.doc.production.marker;
        let (fabric, (edge, end)) = (bolt.fabric, self.usable(bolt));
        let (mut items, angles) = self.items(bolt, wanted)?;
        items.iter_mut().flat_map(|i| i.marks.iter_mut()).for_each(|k| k.x += edge);
        items.iter_mut().flat_map(|i| i.on.iter_mut()).for_each(|k| k.0.x -= edge);
        // The bolt from where pieces can lie, and what stays on it, seen from there.
        let from = |line: Vec<Vec2>| line.into_iter().map(|q| q - v2(edge, 0.0)).collect::<Vec<_>>();
        let mut fixed = Vec::new();
        for x in kept {
            let Some(piece) = self.cut_shape(x.pattern, x.size) else { continue };
            fixed.push(from(self.taken(&piece, x)));
        }
        let most = [bolt.length, m.max_length].into_iter().filter(|l| *l > 0.0).fold(LONGEST, f32::min);
        let rough = m.costing;
        let cloth = Fabric {
            width: end - edge,
            wall: self.wall(bolt),
            max_length: most,
            buffer: m.buffer,
            // What the grid loses between pieces is closed afterwards.
            cell: if rough || wanted.len() + kept.len() > 200 { 10.0 } else { 6.0 },
        };
        let within = (!bolt.shape.is_empty()).then(|| from(bolt.shape.clone()));
        let now = |before: &[Placed]| {
            // Where each lies now, the pieces of one kind in any order.
            let mut free = before.to_vec();
            let place = |(w, item): (&Wanted, &Item)| {
                let same = |x: &Placed| *w == self.stands_for(x);
                let i = free.iter().position(same)?;
                let x = free.swap_remove(i);
                let piece = self.cut_shape(x.pattern, x.size)?;
                let lies = self.lies(&x);
                let on = self.lies_on_line(x.pattern).then(|| self.ways_on_lines(&piece, &x, x.bolt));
                let way = match on {
                    // On which of the folds, too.
                    Some(ways) => {
                        ways.iter().position(|(t, _, f)| (t - lies).abs() < 0.01 && self.is_on(&piece, &x, f))
                    }
                    None => angles[item.shape].iter().position(|t| (t - lies).abs() < 0.01),
                };
                Some((geom::bounds(&self.taken(&piece, &x)).0, way.unwrap_or(0)))
            };
            wanted.iter().zip(&items).map(place).collect::<Vec<_>>()
        };
        let many = wanted.len() > 1_000;
        let lay = |cell: f32| {
            let cloth = Fabric { cell, ..cloth };
            let nest = Nest::new(&items, &cloth, &fixed, within.as_deref());
            let mut spots = match improve {
                Some((before, round)) => {
                    let tries = if cell < 5.0 { 180 } else { 800 };
                    nest.improve(&now(before), (tries / wanted.len().max(12)).max(2), round)
                }
                None => nest.lay(if rough || many { Effort::Rough } else { Effort::Close }),
            };
            if !rough && wanted.len() <= 400 {
                nest.settle(&mut spots);
            }
            (nest.length(&spots), spots)
        };
        // A fine grid loses less where pieces only just fit; a coarse one sees more.
        let fine = !rough && wanted.len() <= 120;
        let spots = match improve {
            Some((_, round)) if fine && round.is_multiple_of(3) => lay(3.0).1,
            Some(_) => lay(cloth.cell).1,
            None => {
                let (length, spots) = lay(cloth.cell);
                let left = |s: &[Option<Spot>]| s.iter().filter(|s| s.is_none()).count();
                match fine.then(|| lay(3.0)) {
                    Some((l, other)) if (left(&other), l) < (left(&spots), length) => other,
                    _ => spots,
                }
            }
        };
        let (mut laid, mut rest) = (Vec::new(), Vec::new());
        for ((w, item), spot) in wanted.iter().zip(&items).zip(&spots) {
            match *spot {
                Some(Spot { way, by }) => laid.push(Placed {
                    bolt: bolt.id,
                    ..self.laid_as(w, fabric, by + v2(edge, 0.0), angles[item.shape][way])
                }),
                None => rest.push(*w),
            }
        }
        Ok((laid, rest))
    }

    fn marker_nest(&mut self, a: &Args<'_>) -> CommandResult {
        let mode = a.choice("mode")?.unwrap_or("all");
        let round = a.integer("round", 0, 1_000_000)?.unwrap_or(0) as u32;
        let (pattern, size) = (a.id("pattern")?, a.id("size")?);
        let mut left_out = 0;
        for fabric in self.fabrics_arg(a)? {
            let here = |x: &Placed| x.fabric == fabric;
            let stays = |x: &Placed| x.locked || mode == "pending";
            let placed = self.doc.production.marker.placed.clone();
            let kept: Vec<Placed> = placed.iter().filter(|x| here(x) && stays(x)).copied().collect();
            if mode == "improve" {
                // Each bolt by itself, and only for less of it.
                for bolt in self.laid_bolts(fabric) {
                    let on = |x: &&Placed| here(x) && x.bolt == bolt.id;
                    let before: Vec<Placed> =
                        placed.iter().filter(on).filter(|x| !stays(x)).copied().collect();
                    let fixed: Vec<Placed> = kept.iter().filter(on).copied().collect();
                    let wanted: Vec<Wanted> = before.iter().map(|x| self.stands_for(x)).collect();
                    if wanted.is_empty() {
                        continue;
                    }
                    let (mut laid, rest) = self.lay_on(&bolt, &wanted, &fixed, Some((&before, round)))?;
                    let end = |list: &[Placed]| {
                        let tops = list.iter().filter_map(|x| {
                            let piece = self.cut_shape(x.pattern, x.size)?;
                            Some(geom::bounds(&self.taken(&piece, x)).1.y)
                        });
                        tops.fold(0.0, f32::max)
                    };
                    if !rest.is_empty() || end(&laid) > end(&before) - 0.05 {
                        continue;
                    }
                    laid.iter_mut().for_each(|x| x.id = self.doc.new_id());
                    let gone: Vec<Id> = before.iter().map(|x| x.id).collect();
                    let all = &mut self.doc.production.marker.placed;
                    all.retain(|x| !gone.contains(&x.id));
                    all.extend(laid);
                }
                left_out += self.pending(fabric).len();
                continue;
            }
            // Pieces that go again are wanted again; those that stay are not.
            self.doc.production.marker.placed.retain(|x| x.fabric != fabric || kept.contains(x));
            let mut wanted = self.pending(fabric);
            wanted.retain(|w| pattern.is_none_or(|p| p == w.pattern) && size.is_none_or(|s| s == w.size));
            if wanted.len() + kept.len() > MAX_PLACED {
                return Err(refused(format!("a marker cannot hold more than {MAX_PLACED} pieces")));
            }
            for bolt in self.bolts(fabric) {
                if wanted.is_empty() {
                    break;
                }
                let fixed: Vec<Placed> = kept.iter().filter(|x| x.bolt == bolt.id).copied().collect();
                let (mut laid, rest) = self.lay_on(&bolt, &wanted, &fixed, None)?;
                laid.iter_mut().for_each(|x| x.id = self.doc.new_id());
                self.doc.production.marker.placed.extend(laid);
                wanted = rest;
            }
            left_out += wanted.len();
        }
        if self.doc.production.marker.placed.len() > MAX_PLACED {
            return Err(refused(format!("a marker cannot hold more than {MAX_PLACED} pieces")));
        }
        let laid = self.laid_json();
        Ok(Json::obj().with("leftOut", left_out.into()).with("fabrics", laid))
    }

    /// The bolts pieces are laid on or have been: those in use, and any other with something on it.
    fn laid_bolts(&self, fabric: Id) -> Vec<Bolt> {
        let mut out = self.bolts(fabric);
        for x in self.doc.production.marker.placed.iter().filter(|x| x.fabric == fabric) {
            if !out.iter().any(|b| b.id == x.bolt) {
                out.push(self.bolt(fabric, x.bolt));
            }
        }
        out
    }

    /// Puts one of the pieces still to be laid where the hand leaves it.
    fn marker_add(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        let fabric = self.pattern(pattern)?.fabric;
        let size = a.id("size")?;
        let w = self
            .pending(fabric)
            .into_iter()
            .find(|w| w.pattern == pattern && size.is_none_or(|s| s == w.size))
            .ok_or_else(|| refused("every one of those is laid already".to_string()))?;
        if self.doc.production.marker.placed.len() >= MAX_PLACED {
            return Err(refused(format!("a marker cannot hold more than {MAX_PLACED} pieces")));
        }
        let piece =
            self.cut_shape(w.pattern, w.size).ok_or_else(|| CommandError::not_found("pattern", pattern))?;
        let turn = self.turns(pattern, fabric)[0];
        let mut x = Self::placed_as(&w, fabric, Vec2::ZERO, turn);
        let (lo, hi) = geom::bounds(&self.taken(&piece, &x));
        x.at = v2(a.need_number("x", -LONGEST, LONGEST)?, a.need_number("y", -LONGEST, LONGEST)?)
            - (lo + hi) * 0.5;
        x.id = self.doc.new_id();
        if let Some(bolt) = a.id("bolt")?.filter(|b| *b != 0) {
            x.bolt = self.own_bolt(fabric, bolt)?;
        }
        self.keep_on_fabric(&piece, &mut x, Vec2::ZERO);
        self.doc.production.marker.placed.push(x);
        Ok(Json::obj().with("piece", x.id.into()))
    }

    /// A bolt of a fabric that is there.
    pub(super) fn own_bolt(&self, fabric: Id, bolt: Id) -> Result<Id, CommandError> {
        let there = self.doc.production.bolts.iter().any(|b| b.id == bolt && b.fabric == fabric);
        if bolt == 0 || there {
            Ok(bolt)
        } else {
            Err(CommandError::not_found("bolt of that fabric", bolt))
        }
    }

    fn marker_remove(&mut self, a: &Args<'_>) -> CommandResult {
        let pieces = a.ids("pieces", MAX_PLACED)?;
        let fabric = a.id("fabric")?;
        if pieces.is_empty() && fabric.is_none() {
            return Err(CommandError::bad("say which pieces, or which fabric to clear"));
        }
        let before = self.doc.production.marker.placed.len();
        self.doc.production.marker.placed.retain(|x| match fabric {
            Some(f) => x.fabric != f || x.locked,
            None => !pieces.contains(&x.id),
        });
        Ok(Json::obj().with("removed", (before - self.doc.production.marker.placed.len()).into()))
    }

    fn marker_lock(&mut self, a: &Args<'_>) -> CommandResult {
        let pieces = a.ids("pieces", MAX_PLACED)?;
        let locked = a.flag("locked")?.unwrap_or(true);
        for id in pieces {
            let mut x = self.placed_arg(id)?;
            x.locked = locked;
            self.put_back(x);
        }
        ok()
    }

    /// Brings a piece within the width of the fabric and, where it has to match, onto the design.
    fn keep_on_fabric(&self, piece: &Pattern, x: &mut Placed, room: Vec2) {
        if self.lies_on_line(x.pattern) && self.onto_line(piece, x, room.x.max(room.y)) {
            return;
        }
        let bolt = self.bolt(x.fabric, x.bolt);
        let (mut left, mut right) = self.usable(&bolt);
        let (lo, hi) = geom::bounds(&self.taken(piece, x));
        x.at.y += (room.y - lo.y).max(0.0);
        let far = self.wall(&bolt).is_some_and(|w| lo.x + hi.x > w.0 + w.1);
        if let Some((a, b)) = self.wall(&bolt) {
            // With both selvedges at the middle, on one side of them or the other.
            (left, right) = if far { (b, right) } else { (left, a) };
        }
        if self.lies_on_fold(x.pattern) {
            // Its edge never leaves the fold.
            x.flipped = far;
            let (lo, hi) = geom::bounds(&self.taken(piece, x));
            x.at.x += if far { right - hi.x } else { left - lo.x };
        } else {
            x.at.x += (left + room.x - lo.x).max(0.0) - (hi.x + room.x - right).max(0.0);
        }
        let (repeat, mark) = self.design(piece, x);
        let to = |v: f32, r: f32| if r > 0.0 { (v / r).round() * r - v } else { 0.0 };
        x.at += v2(to(mark.x, repeat.x), to(mark.y, repeat.y));
        let (lo, hi) = geom::bounds(&self.taken(piece, x));
        let back = |v: f32, r: f32| if r > 0.0 { (v / r).ceil() * r } else { v };
        x.at.y += back((-lo.y).max(0.0), repeat.y);
        x.at.x += back((left - lo.x).max(0.0), repeat.x) - back((hi.x - right).max(0.0), repeat.x);
    }

    /// The pieces in rows, in the order of the garment, each on its grain.
    fn marker_reset(&mut self, a: &Args<'_>) -> CommandResult {
        for fabric in self.fabrics_arg(a)? {
            let (left, right) = self.usable(&self.bolt(fabric, 0));
            let right = self.wall(&self.bolt(fabric, 0)).map_or(right, |w| w.0);
            let mut wanted = self.wanted(fabric);
            // What lies on a fold that is drawn waits for the nest, or for the hand.
            wanted.retain(|w| !self.lies_on_line(w.pattern));
            if wanted.len() > MAX_PLACED {
                return Err(refused(format!("a marker cannot hold more than {MAX_PLACED} pieces")));
            }
            self.doc.production.marker.placed.retain(|p| p.fabric != fabric);
            let (mut corner, mut tall) = (Vec2::ZERO, 0.0f32);
            let gap = 10.0;
            for w in wanted {
                let Some(piece) = self.cut_shape(w.pattern, w.size) else { continue };
                let turn = self.turns(w.pattern, fabric)[0];
                let mut x = Self::placed_as(&w, fabric, Vec2::ZERO, turn);
                x.id = self.doc.new_id();
                let (lo, hi) = geom::bounds(&self.taken(&piece, &x));
                let on_fold = self.lies_on_fold(w.pattern);
                if corner.x > 0.0 && (on_fold || corner.x + hi.x - lo.x > right - left) {
                    corner = v2(0.0, corner.y + tall + gap);
                    tall = 0.0;
                }
                x.at = corner + v2(left, 0.0) - lo;
                corner.x += hi.x - lo.x + gap;
                tall = tall.max(hi.y - lo.y);
                if corner.y + tall > LONGEST {
                    return Err(refused("the pieces take more than two hundred metres of fabric"));
                }
                self.doc.production.marker.placed.push(x);
            }
        }
        if self.doc.production.marker.placed.len() > MAX_PLACED {
            return Err(refused(format!("a marker cannot hold more than {MAX_PLACED} pieces")));
        }
        ok()
    }

    fn placed_arg(&self, id: Id) -> Result<Placed, CommandError> {
        let found = self.doc.production.marker.placed.iter().find(|p| p.id == id).copied();
        found.ok_or_else(|| CommandError::not_found("piece on the marker", id))
    }

    fn put_back(&mut self, x: Placed) {
        self.doc.production.marker.placed.iter_mut().filter(|p| p.id == x.id).for_each(|p| *p = x);
    }

    /// Moves a piece on its fabric. With `solid` it cannot lie on another or leave the fabric.
    fn marker_place(&mut self, a: &Args<'_>) -> CommandResult {
        let mut x = self.placed_arg(a.need_id("piece")?)?;
        let far = LONGEST;
        let (px, py) = (a.number("x", -far, far)?, a.number("y", -far, far)?);
        let by = v2(a.number("dx", -far, far)?.unwrap_or(0.0), a.number("dy", -far, far)?.unwrap_or(0.0));
        let mut turn = a.number("turn", -360.0, 360.0)?.map(|t| t.rem_euclid(360.0));
        if a.flag("next_way")?.unwrap_or(false) {
            // The next of the ways it may lie.
            let ways = if self.lies_on_line(x.pattern) {
                vec![x.turn, (x.turn + 180.0).rem_euclid(360.0)]
            } else {
                self.turns(x.pattern, x.fabric)
            };
            let lies = self.lies(&x);
            let now = ways.iter().position(|t| (t - lies).abs() < 0.01);
            let next = ways[now.map_or(0, |i| (i + 1) % ways.len())];
            // Which side it is at is where the hand puts it.
            turn = Some(if next >= FAR_SIDE { next - FAR_SIDE } else { next });
        }
        let piece =
            self.cut_shape(x.pattern, x.size).ok_or_else(|| CommandError::not_found("pattern", x.pattern))?;
        // Turned about its middle, as it would be by hand.
        let middle = |s: &Session, x: &Placed| {
            let (lo, hi) = geom::bounds(&s.taken(&piece, x));
            (lo + hi) * 0.5
        };
        if let Some(turn) = turn {
            let before = middle(self, &x);
            x.turn = turn;
            x.at += before - middle(self, &x);
        }
        x.at = v2(px.unwrap_or(x.at.x), py.unwrap_or(x.at.y)) + by;
        if let Some(bolt) = a.id("bolt")? {
            x.bolt = self.own_bolt(x.fabric, bolt)?;
        }
        // Wherever it goes, it stays within the width of the fabric.
        let solid = a.flag("solid")?.unwrap_or(false);
        let [left, right, top, bottom] = self.doc.production.marker.buffer;
        self.keep_on_fabric(&piece, &mut x, if solid { v2(left.max(right), bottom) } else { Vec2::ZERO });
        if solid {
            let own = self.taken(&piece, &x);
            let (lo, hi) = geom::bounds(&own);
            let bolt = self.bolt(x.fabric, x.bolt);
            if self.wall(&bolt).is_some_and(|w| lo.x < w.1 - 0.1 && hi.x > w.0 + 0.1) {
                return Err(refused(format!("{} is too wide for one side of the fold", piece.name)));
            }
            let moved = |by: Vec2| own.iter().map(|&p| p + by).collect::<Vec<_>>();
            // Its margins and its neighbour's: the outline moved by them each way must stay clear.
            let (w, h) = (left + right, top + bottom);
            let mut tries = vec![own.clone()];
            if w > 0.0 || h > 0.0 {
                tries.extend(
                    [
                        v2(w, 0.0),
                        v2(-w, 0.0),
                        v2(0.0, h),
                        v2(0.0, -h),
                        v2(w, h),
                        v2(-w, h),
                        v2(w, -h),
                        v2(-w, -h),
                    ]
                    .map(moved),
                );
            }
            let shape = &bolt.shape;
            if !shape.is_empty() && !own.iter().all(|&q| geom::point_in_polygon(q, shape)) {
                return Err(refused(format!("{} would lie off the fabric", piece.name)));
            }
            let there = |p: &&Placed| (p.fabric, p.bolt) == (x.fabric, x.bolt) && p.id != x.id;
            for other in self.doc.production.marker.placed.iter().filter(there) {
                let Some(q) = self.cut_shape(other.pattern, other.size) else { continue };
                let there = self.taken(&q, other);
                if tries.iter().any(|t| nest::overlap(t, &there)) {
                    return Err(refused(format!("{} would lie on {}", piece.name, q.name)));
                }
            }
        }
        self.put_back(x);
        ok()
    }

    fn marker_align(&mut self, a: &Args<'_>) -> CommandResult {
        let pieces = a.ids("pieces", MAX_PLACED)?;
        if pieces.len() < 2 {
            return Err(CommandError::bad("at least two pieces are needed"));
        }
        let mut all = Vec::new();
        for id in pieces {
            let x = self.placed_arg(id)?;
            let piece = self
                .cut_shape(x.pattern, x.size)
                .ok_or_else(|| CommandError::not_found("pattern", x.pattern))?;
            let bounds = geom::bounds(&self.taken(&piece, &x));
            all.push((x, bounds, piece));
        }
        if all.iter().any(|(x, ..)| (x.fabric, x.bolt) != (all[0].0.fabric, all[0].0.bolt)) {
            return Err(refused("the pieces lie on different fabrics"));
        }
        let (lo, hi) = all.iter().fold(all[0].1, |(lo, hi), (_, b, _)| (lo.min(b.0), hi.max(b.1)));
        for (mut x, (a0, a1), piece) in all {
            let by = match a.choice("to")?.unwrap_or("left") {
                "left" => v2(lo.x - a0.x, 0.0),
                "right" => v2(hi.x - a1.x, 0.0),
                "center" => v2((lo.x + hi.x - a0.x - a1.x) * 0.5, 0.0),
                "top" => v2(0.0, hi.y - a1.y),
                "bottom" => v2(0.0, lo.y - a0.y),
                _ => v2(0.0, (lo.y + hi.y - a0.y - a1.y) * 0.5),
            };
            x.at += by;
            self.keep_on_fabric(&piece, &mut x, Vec2::ZERO);
            self.put_back(x);
        }
        ok()
    }

    // ---- reading -----------------------------------------------------------------------------

    /// What each fabric's marker comes to.
    pub(super) fn laid(&self) -> Vec<Laid> {
        let top = self.doc.production.marker.buffer[2];
        let of = |fabric: Id| {
            let roll = self.doc.production.roll(fabric);
            let mut bolts: Vec<(Bolt, f32, usize)> =
                self.laid_bolts(fabric).into_iter().map(|b| (b, 0.0, 0)).collect();
            let mut laid = Laid {
                fabric,
                bolts: Vec::new(),
                length: 0.0,
                area: 0.0,
                pieces: 0.0,
                placed: 0,
                wanted: self.wanted(fabric).len(),
                roll,
            };
            for x in self.doc.production.marker.placed.iter().filter(|p| p.fabric == fabric) {
                let Some(piece) = self.cut_shape(x.pattern, x.size) else { continue };
                let line = self.taken(&piece, x);
                if let Some(b) = bolts.iter_mut().find(|b| b.0.id == x.bolt) {
                    b.1 = b.1.max(geom::bounds(&line).1.y + top);
                    b.2 += 1;
                }
                // Doubled, what is cut comes out of both plies.
                let plies = if laid.roll.doubled() { 2.0 } else { 1.0 };
                laid.pieces += geom::signed_area(&line).abs() * plies;
                laid.placed += 1;
            }
            for (b, length, _) in bolts.iter().filter(|b| b.2 > 0) {
                laid.length += length;
                // Of a remnant all of it goes.
                laid.area +=
                    if b.shape.is_empty() { b.width * length } else { geom::signed_area(&b.shape).abs() };
            }
            laid.bolts = bolts;
            laid
        };
        self.doc.fabrics.iter().map(|f| of(f.id)).collect()
    }

    fn laid_json(&self) -> Json {
        let flat = |s: &[Vec2]| Json::Arr(s.iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect());
        let bolt = |(b, length, placed): &(Bolt, f32, usize)| {
            let (from, to) = self.usable(b);
            Json::obj()
                .with("bolt", b.id.into())
                .with("name", Json::str(&b.name))
                .with("width", b.width.into())
                .with("available", b.length.into())
                .with("length", (*length).into())
                .with("from", from.into())
                .with("to", to.into())
                .with(
                    "wall",
                    self.wall(b).map_or(Json::Null, |w| Json::Arr(vec![Json::f32(w.0), Json::f32(w.1)])),
                )
                .with("placed", (*placed).into())
                .with("shape", flat(&b.shape))
        };
        let of = |l: Laid| {
            Json::obj()
                .with("fabric", l.fabric.into())
                .with("width", l.roll.width.into())
                .with("length", l.length.into())
                .with("layers", l.roll.layers.into())
                .with("fold", Json::str(l.roll.fold.key()))
                .with("available", l.roll.length.into())
                .with("pieces", l.pieces.into())
                .with("remnant", (l.area - l.pieces).max(0.0).into())
                .with("efficiency", l.efficiency().into())
                .with("placed", l.placed.into())
                .with("wanted", l.wanted.into())
                .with("bolts", Json::Arr(l.bolts.iter().map(bolt).collect()))
        };
        Json::Arr(self.laid().into_iter().map(of).collect())
    }

    fn marker_report(&self) -> Json {
        let m = &self.doc.production.marker;
        let mut lines: Vec<(Id, (Id, Id), Vec<Vec2>)> = Vec::new();
        let mut pieces = Vec::new();
        for x in &m.placed {
            let Some(piece) = self.cut_shape(x.pattern, x.size) else { continue };
            let line = self.taken(&piece, x);
            let flat = line.iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect();
            // Where it is sewn, when that is not where it is cut.
            let sew = if piece.cutting.allowances.is_empty() || m.sewing_line {
                Vec::new()
            } else {
                let onto = self.onto_fabric(&piece, x);
                piece.outline().into_iter().map(onto).flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect()
            };
            // Where it is folded, when that is a line that is drawn.
            let folds = self.folds(x.fabric, x.bolt);
            let folded = self.lies_on_line(x.pattern) && folds.iter().any(|f| self.is_on(&piece, x, f));
            let middle = folded.then(|| self.middle_of(&piece, x)).map_or(Json::Null, |(a, b)| {
                Json::Arr([a.x, a.y, b.x, b.y].into_iter().map(Json::f32).collect())
            });
            pieces.push(
                Json::obj()
                    .with("id", x.id.into())
                    .with("middle", middle)
                    .with("fabric", x.fabric.into())
                    .with("name", Json::str(&piece.name))
                    .with("size", Json::str(self.doc.production.size_name(x.size)))
                    .with("pattern", x.pattern.into())
                    .with("copy", x.copy.into())
                    .with("turn", x.turn.into())
                    .with("locked", x.locked.into())
                    .with("bolt", x.bolt.into())
                    .with("onFold", self.lies_on_fold(x.pattern).into())
                    .with("ways", self.turns(x.pattern, x.fabric).len().into())
                    .with("outline", Json::Arr(flat))
                    .with("sew", Json::Arr(sew)),
            );
            lines.push((x.id, (x.fabric, x.bolt), line));
        }
        let mut over = std::collections::BTreeSet::new();
        for (i, (a, fabric, line)) in lines.iter().enumerate() {
            for (b, other, there) in &lines[i + 1..] {
                if fabric == other && nest::overlap(line, there) {
                    over.extend([*a, *b]);
                }
            }
        }
        Json::obj()
            .with("fabrics", self.laid_json())
            .with("rows", self.marker_rows())
            .with("pieces", Json::Arr(pieces))
            .with("overlapping", super::ids(over))
            .with("garments", self.garments().into())
    }

    /// What there is to lay: each piece in each size, how many are laid, and how it may lie.
    fn marker_rows(&self) -> Json {
        let mut rows: Vec<(Wanted, Id, usize, usize)> = Vec::new();
        for f in &self.doc.fabrics {
            for w in self.wanted(f.id) {
                let same = rows.iter_mut().find(|r| (r.0.pattern, r.0.size) == (w.pattern, w.size));
                match same {
                    Some(r) => r.2 += 1,
                    None => rows.push((w, f.id, 1, 0)),
                }
            }
        }
        for x in &self.doc.production.marker.placed {
            if let Some(r) = rows.iter_mut().find(|r| (r.0.pattern, r.0.size) == (x.pattern, x.size)) {
                r.3 += 1;
            }
        }
        let row = |(w, fabric, wanted, placed): (Wanted, Id, usize, usize)| {
            let piece = self.cut_shape(w.pattern, w.size)?;
            let info = self.doc.production.piece(w.pattern);
            let doubled = self.doc.production.roll(fabric).doubled();
            let on_fold = self.lies_on_fold(w.pattern);
            let drawn = self.doc.pattern(w.pattern)?;
            let hands = if doubled { self.hands(fabric) } else { Vec::new() };
            let hand = hands.iter().find(|h| h.0 == w.pattern).and_then(|h| self.doc.pattern(h.1));
            let pairs = doubled && hand.is_none() && self.comes_in_pairs(drawn);
            let turn = self.turns(w.pattern, fabric)[0];
            let first = Wanted { flipped: false, ..w };
            let line = self.taken(&piece, &Self::placed_as(&first, fabric, Vec2::ZERO, turn));
            let (lo, hi) = geom::bounds(&line);
            let flat = line.iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect();
            // Folds are drawn, and none of them runs as its grain asks for.
            let x = Self::placed_as(&first, fabric, Vec2::ZERO, 0.0);
            let no_fold = self.lies_on_line(w.pattern)
                && self.bolts(fabric).iter().all(|b| self.ways_on_lines(&piece, &x, b.id).is_empty());
            Some(
                Json::obj()
                    .with("pattern", w.pattern.into())
                    .with("size", w.size.into())
                    .with("sizeName", Json::str(self.doc.production.size_name(w.size)))
                    .with("name", Json::str(&piece.name))
                    .with("fabric", fabric.into())
                    .with("wanted", wanted.into())
                    .with("placed", placed.min(wanted).into())
                    .with("width", (hi.x - lo.x).into())
                    .with("height", (hi.y - lo.y).into())
                    .with("lay", Json::str(info.lay.key()))
                    .with("layTurn", info.lay_turn.into())
                    .with("lean", info.lean.map_or(Json::Null, Json::from))
                    .with("motif", Json::str(info.motif.key()))
                    .with("onFold", Json::str(info.on_fold.key()))
                    .with("pairs", (doubled && !on_fold && (pairs || hand.is_some())).into())
                    .with("with", hand.map_or(Json::Null, |h| Json::str(&h.name)))
                    .with("wasted", (doubled && !on_fold && !pairs && hand.is_none()).into())
                    .with("noFold", no_fold.into())
                    .with("outline", Json::Arr(flat)),
            )
        };
        Json::Arr(rows.into_iter().filter_map(row).collect())
    }

    fn marker_measure(&mut self, a: &Args<'_>) -> CommandResult {
        let c = limits::COORD * 20.0;
        let n = |name: &str| a.need_number(name, -c, c);
        let d = v2(n("to_x")? - n("from_x")?, n("to_y")? - n("from_y")?);
        Ok(Json::obj()
            .with("distance", d.length().into())
            .with("across", d.x.abs().into())
            .with("along", d.y.abs().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, Bench};
    use super::*;

    fn list(json: &Json, key: &str) -> Vec<Json> {
        json.get(key).and_then(Json::as_array).unwrap().to_vec()
    }

    #[test]
    fn rectangles_take_the_fabric_they_should() {
        let mut b = Bench::new();
        let (p, _) = b.piece(350.0, 500.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1410}}"#));
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"count":8}}"#));
        let laid = b.run("marker.nest", "{}");
        let f = &list(&laid, "fabrics")[0];
        assert_eq!((num(f, "placed"), num(f, "wanted"), num(&laid, "leftOut")), (8.0, 8.0, 0.0));
        // Four across in two rows of 500, but for a cell between neighbours.
        assert!((1000.0..1010.0).contains(&num(f, "length")), "{f:?}");
        assert!(num(f, "efficiency") > 0.98);
        assert!((num(f, "pieces") - 8.0 * 175_000.0).abs() < 10.0);
        assert!((num(f, "pieces") + num(f, "remnant") - 1410.0 * num(f, "length")).abs() < 10.0);
        // Seam allowances are cut too, unless the sewing line is what is nested.
        b.run("edge.set-allowance", &format!(r#"{{"pattern":{p},"width":10}}"#));
        let f = list(&b.run("marker.nest", "{}"), "fabrics")[0].clone();
        assert!((num(&f, "pieces") - 8.0 * 370.0 * 520.0).abs() < 50.0);
        b.run("marker.settings", r#"{"sewing_line":true}"#);
        let f = list(&b.run("marker.nest", "{}"), "fabrics")[0].clone();
        assert!((num(&f, "pieces") - 8.0 * 175_000.0).abs() < 10.0);
        // Cut larger by what will shrink: 5 % along the fabric.
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"shrink_warp":5}}"#));
        b.run("marker.settings", r#"{"shrink":true}"#);
        let f = list(&b.run("marker.nest", "{}"), "fabrics")[0].clone();
        assert!((num(&f, "pieces") - 8.0 * 350.0 * 500.0 / 0.95).abs() < 50.0);
        // A limit on the length leaves pieces out, and says how many.
        b.run("marker.settings", r#"{"shrink":false,"max_length":600,"costing":true}"#);
        assert_eq!(num(&b.run("marker.nest", "{}"), "leftOut"), 4.0);
    }

    #[test]
    fn every_size_and_garment_is_laid_and_stays_on_its_grain() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(300.0, 400.0);
        let (q, _) = b.piece(100.0, 100.0);
        let g = b.run("size-group.add", &format!(r#"{{"sizes":"S,M","base":"S","patterns":[{p}]}}"#));
        let sizes: Vec<u32> = list(&g, "sizes").iter().map(|s| s.as_u32().unwrap()).collect();
        b.run("grade.set-steps", &format!(r#"{{"pattern":{p},"points":[{},{}],"x":20}}"#, pt[1], pt[2]));
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"count":2,"grain":90}}"#));
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"mirror":"horizontal"}}"#));
        b.run("marker.set-amount", &format!(r#"{{"size":{},"count":2}}"#, sizes[0]));
        b.run("marker.set-amount", &format!(r#"{{"size":{},"count":3}}"#, sizes[1]));
        b.fails("marker.set-amount", r#"{"size":9999,"count":1}"#);
        b.run("marker.nest", "{}");
        let report = b.run("marker.report", "{}");
        assert_eq!((num(&report, "garments"), list(&report, "pieces").len()), (5.0, 15));
        assert!(list(&report, "overlapping").is_empty());
        let placed = b.doc().production.marker.placed.clone();
        assert_eq!(placed.iter().filter(|x| x.pattern == p && x.size == sizes[1] && x.flipped).count(), 3);
        for piece in
            list(&report, "pieces").iter().filter(|x| x.get("name") == list(&report, "pieces")[0].get("name"))
        {
            let flat: Vec<f32> = list(piece, "outline").iter().map(|v| v.as_f32().unwrap()).collect();
            let line: Vec<Vec2> = flat.chunks(2).map(|c| v2(c[0], c[1])).collect();
            let (lo, hi) = geom::bounds(&line);
            // The grain runs across the piece: what is 400 tall on the table is 400 wide on the fabric.
            assert!(((hi.x - lo.x) - 400.0).abs() < 0.1, "{:?}", hi - lo);
        }
        // Sizes one after another, and garments that lie one way each.
        b.run("marker.settings", r#"{"by_size":true,"bundle":true}"#);
        b.run("marker.nest", "{}");
        let ends = |b: &Bench, size: u32, of: fn(f32, f32) -> f32, from: f32| {
            let it = b.doc().production.marker.placed.iter().filter(|x| x.size == size);
            it.map(|x| x.at.y).fold(from, of)
        };
        assert!(ends(&b, sizes[1], f32::min, 1e9) > ends(&b, sizes[0], f32::max, 0.0));
        for x in &b.doc().production.marker.placed {
            let same =
                b.doc().production.marker.placed.iter().filter(|y| (y.size, y.copy) == (x.size, x.copy));
            assert!(same.clone().all(|y| y.turn == x.turn || y.size == 0), "a bundle lies two ways");
        }
        // One way only.
        b.run("marker.settings", r#"{"bundle":false,"by_size":false,"ways":"1-way"}"#);
        b.run("marker.nest", "{}");
        assert!(b.doc().production.marker.placed.iter().all(|x| x.turn == 0.0));
        b.run("pattern.delete", &format!(r#"{{"pattern":{q}}}"#));
        assert_eq!(b.doc().production.marker.placed.len(), 10);
    }

    #[test]
    fn pieces_are_moved_by_hand_and_solid_ones_do_not_overlap() {
        let mut b = Bench::new();
        b.piece(200.0, 100.0);
        b.piece(200.0, 100.0);
        b.run("marker.reset", "{}");
        let ids: Vec<u32> = b.doc().production.marker.placed.iter().map(|x| x.id).collect();
        let at = |b: &Bench, i: usize| b.doc().production.marker.placed[i].at;
        assert_eq!((at(&b, 0), at(&b, 1)), (v2(100.0, 50.0), v2(310.0, 50.0)));
        let solid = format!(r#"{{"piece":{},"dx":-50,"solid":true}}"#, ids[1]);
        assert!(b.fails("marker.place", &solid).contains("would lie on"));
        b.run("marker.place", &format!(r#"{{"piece":{},"dx":-10,"solid":true}}"#, ids[1]));
        b.run("marker.settings", r#"{"buffer":5}"#);
        b.fails("marker.place", &format!(r#"{{"piece":{},"dx":5,"solid":true}}"#, ids[1]));
        b.run("marker.place", &format!(r#"{{"piece":{},"dx":11,"solid":true}}"#, ids[1]));
        // It cannot leave the fabric: the place it is put at gives way.
        b.run("marker.place", &format!(r#"{{"piece":{},"x":-500,"y":-30}}"#, ids[0]));
        assert_eq!(at(&b, 0), v2(100.0, 50.0));
        b.run("marker.place", &format!(r#"{{"piece":{},"x":320,"y":60,"turn":90}}"#, ids[0]));
        assert_eq!(list(&b.run("marker.report", "{}"), "overlapping").len(), 2);
        b.run("marker.align", &format!(r#"{{"pieces":[{},{}],"to":"top"}}"#, ids[0], ids[1]));
        let top = |b: &mut Bench, i: usize| {
            let flat = list(&list(&b.run("marker.report", "{}"), "pieces")[i], "outline");
            flat.iter().skip(1).step_by(2).map(|v| v.as_f32().unwrap()).fold(0.0, f32::max)
        };
        assert!((top(&mut b, 0) - top(&mut b, 1)).abs() < 1e-3);
        b.fails("marker.align", &format!(r#"{{"pieces":[{}],"to":"top"}}"#, ids[0]));
        let far = b.run("marker.measure", r#"{"from_x":0,"from_y":0,"to_x":30,"to_y":40}"#);
        assert_eq!(num(&far, "distance"), 50.0);
        // Cut from another fabric, a piece leaves this one's marker.
        let other = id(&b.run("fabric.add", "{}"), "fabric");
        let first = b.doc().patterns[0].id;
        b.run("pattern.set-fabric", &format!(r#"{{"pattern":{first},"fabric":{other}}}"#));
        assert_eq!(b.doc().production.marker.placed.len(), 1);
        let laid = b.run("marker.nest", &format!(r#"{{"fabric":{other}}}"#));
        assert_eq!(b.doc().production.marker.placed.len(), 2);
        assert_eq!(num(&list(&laid, "fabrics")[1], "placed"), 1.0);
    }

    #[test]
    fn pieces_wait_to_be_laid_and_stay_where_they_are_fixed() {
        let mut b = Bench::new();
        let (p, _) = b.piece(300.0, 400.0);
        let (q, _) = b.piece(100.0, 150.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("marker.settings", r#"{"garments":3}"#);
        let rows = |b: &mut Bench| {
            let r = b.run("marker.report", "{}");
            list(&r, "rows").iter().map(|r| (num(r, "wanted"), num(r, "placed"))).collect::<Vec<_>>()
        };
        assert_eq!(rows(&mut b), [(3.0, 0.0), (3.0, 0.0)]);
        // One by hand, fixed; then the rest round it.
        let x = id(&b.run("marker.add", &format!(r#"{{"pattern":{p},"x":700,"y":250}}"#)), "piece");
        b.run("marker.lock", &format!(r#"{{"pieces":[{x}]}}"#));
        let at =
            |b: &Bench, x: u32| b.doc().production.marker.placed.iter().find(|y| y.id == x).map(|y| y.at);
        assert_eq!(at(&b, x), Some(v2(700.0, 250.0)));
        b.run("marker.nest", &format!(r#"{{"fabric":{fabric}}}"#));
        assert_eq!((rows(&mut b), at(&b, x)), (vec![(3.0, 3.0), (3.0, 3.0)], Some(v2(700.0, 250.0))));
        assert!(list(&b.run("marker.report", "{}"), "overlapping").is_empty());
        b.fails("marker.add", &format!(r#"{{"pattern":{p},"x":0,"y":0}}"#));
        // One taken off goes back to wait, and only it is laid again.
        let before = b.doc().production.marker.placed.clone();
        let off = before.iter().find(|y| y.pattern == q).unwrap().id;
        b.run("marker.remove", &format!(r#"{{"pieces":[{off}]}}"#));
        assert_eq!(rows(&mut b)[1], (3.0, 2.0));
        b.run("marker.nest", r#"{"mode":"pending"}"#);
        let after = &b.doc().production.marker.placed;
        assert!(before.iter().filter(|y| y.id != off).all(|y| after.contains(y)) && after.len() == 6);
        // Improving never takes more fabric, nor moves what is fixed.
        let length = |b: &mut Bench| num(&list(&b.run("marker.report", "{}"), "fabrics")[0], "length");
        let was = length(&mut b);
        for round in 0..4 {
            b.run("marker.nest", &format!(r#"{{"mode":"improve","round":{round}}}"#));
        }
        assert!(length(&mut b) <= was + 0.01 && at(&b, x) == Some(v2(700.0, 250.0)));
        b.run("marker.remove", &format!(r#"{{"fabric":{fabric}}}"#));
        assert_eq!(b.doc().production.marker.placed.len(), 1);
    }

    #[test]
    fn each_piece_follows_its_own_direction_and_the_design() {
        let mut b = Bench::new();
        let (p, _) = b.piece(300.0, 400.0);
        let (q, _) = b.piece(200.0, 80.0);
        let (r, _) = b.piece(120.0, 260.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("marker.settings", r#"{"garments":4}"#);
        b.run(
            "fabric.set-roll",
            &format!(r#"{{"fabric":{fabric},"ways":"1-way","selvedge":15,"repeat_along":90,"repeat_across":50,"layers":5}}"#),
        );
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{q}],"lay":"bias"}}"#));
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{r}],"lay":"2-way","lay_turn":90}}"#));
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"motif":"both"}}"#));
        b.run("marker.nest", "{}");
        let report = b.run("marker.report", "{}");
        assert!(list(&report, "overlapping").is_empty());
        assert_eq!(num(&list(&report, "fabrics")[0], "layers"), 5.0);
        let placed = b.doc().production.marker.placed.clone();
        assert_eq!(placed.len(), 12);
        for x in &placed {
            let wanted: &[f32] = match x.pattern {
                id if id == p => &[0.0],
                id if id == q => &[45.0, 135.0, 225.0, 315.0],
                _ => &[90.0, 270.0],
            };
            assert!(wanted.contains(&x.turn), "{x:?}");
            if x.pattern == p {
                // Its lower left corner on the same place of the design, every time.
                let corner = x.at - v2(150.0, 200.0);
                let off = |v: f32, r: f32| v.rem_euclid(r).min(r - v.rem_euclid(r));
                assert!(off(corner.x, 50.0) < 0.03 && off(corner.y, 90.0) < 0.03, "{corner:?}");
            }
        }
        for piece in list(&report, "pieces") {
            let flat: Vec<f32> = list(&piece, "outline").iter().map(|v| v.as_f32().unwrap()).collect();
            assert!(flat.iter().step_by(2).all(|x| (14.99..=1385.01).contains(x)));
        }
        // By hand too: it goes to the nearest place on the design, and turns only as it may.
        let x = placed.iter().find(|x| x.pattern == p).unwrap().id;
        b.run("marker.place", &format!(r#"{{"piece":{x},"dx":31,"dy":1000,"next_way":true}}"#));
        let y = *b.doc().production.marker.placed.iter().find(|y| y.id == x).unwrap();
        assert!(((y.at.y - 200.0) / 90.0 - ((y.at.y - 200.0) / 90.0).round()).abs() < 0.001 && y.turn == 0.0);
        // What there is of the fabric is all that is used.
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"length":500}}"#));
        assert!(num(&b.run("marker.nest", "{}"), "leftOut") > 0.0);
        b.fails("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":50,"selvedge":20}}"#));
    }

    #[test]
    fn a_piece_leans_by_its_own_measure_and_shows_where_it_is_sewn() {
        let mut b = Bench::new();
        let (p, _) = b.piece(300.0, 900.0);
        let (q, _) = b.piece(300.0, 900.0);
        b.run("marker.settings", r#"{"garments":6,"lean":0}"#);
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"lean":4}}"#));
        b.run("edge.set-allowance", &format!(r#"{{"pattern":{q},"width":10}}"#));
        b.run("marker.nest", "{}");
        let straight = |t: f32| (t % 180.0).abs() < 0.01;
        for x in &b.doc().production.marker.placed {
            let off = (x.turn % 180.0).min(180.0 - x.turn % 180.0);
            assert!(if x.pattern == p {
                straight(x.turn) || (off - 4.0).abs() < 0.01
            } else {
                straight(x.turn)
            });
        }
        let report = b.run("marker.report", "{}");
        for piece in list(&report, "pieces") {
            let sewn = list(&piece, "sew").len();
            assert_eq!(sewn > 0, num(&piece, "pattern") as u32 == q);
        }
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"lean":-1}}"#));
        assert_eq!(b.doc().production.piece(p).lean, None);
    }
}
