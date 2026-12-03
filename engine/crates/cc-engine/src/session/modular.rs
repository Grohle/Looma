//! Garments put together from blocks. A structure is a set of boxes, each for one part of the garment,
//! whose sides are joined. Pieces are put in a box and tied to its sides; what is tied to two joined
//! sides is sewn together, so a block can be taken out and another of its kind put in its place.

use super::{files, Session};
use crate::blocks::{self, Block};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{Document, EdgeRef, Id};
use cc_core::gather::With;
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v3, Vec2, Vec3};
use cc_core::more::{clean_tag, on_table, BlockBox, Join, Modular, Side, Tie, KINDS, MAX_BOXES};
use cc_core::project;

/// What part of the garment a piece is, by its name.
fn kind_of(name: &str) -> (usize, String) {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let back = has(&["back", "espalda", "traser"]);
    let kind = if has(&["sleeve", "manga"]) {
        "sleeve"
    } else if has(&["collar", "cuello"]) {
        "collar"
    } else if has(&["cuff", "puño"]) {
        "cuff"
    } else if has(&["hood", "capucha"]) {
        "hood"
    } else if has(&["pocket", "bolsillo"]) {
        "pocket"
    } else if has(&["yoke", "canesú"]) {
        "yoke"
    } else if has(&["waistband", "cinturilla"]) {
        "waistband"
    } else if has(&["leg", "pernera", "pantalón"]) {
        if back {
            "back-leg"
        } else {
            "front-leg"
        }
    } else if has(&["skirt", "falda"]) {
        if back {
            "back-skirt"
        } else {
            "front-skirt"
        }
    } else if back {
        "back"
    } else if has(&["front", "delanter"]) {
        "front"
    } else {
        "other"
    };
    let side = if has(&["left", "izquierd"]) {
        "left"
    } else if has(&["right", "derech"]) {
        "right"
    } else {
        ""
    };
    (KINDS.iter().position(|k| *k == kind).unwrap_or(KINDS.len() - 1), side.to_string())
}

/// The structure some pieces already have: a box round each, its sides cut where its seams begin and end,
/// tied to the piece, and the sides joined as the pieces are sewn.
fn structure_of(doc: &Document, pieces: &[Id], new_id: &mut dyn FnMut() -> Id) -> Modular {
    let mut m = Modular::default();
    let mut sides: Vec<(Side, EdgeRef, [f32; 2])> = Vec::new();
    for p in doc.patterns.iter().filter(|p| pieces.contains(&p.id)) {
        let (kind, tag) = kind_of(&p.name);
        let id = new_id();
        let mut corners = Vec::new();
        for (i, point) in p.points.iter().enumerate() {
            let edge = EdgeRef { pattern: p.id, point: point.id };
            let line = p.edge_polyline(i);
            let mut cuts: Vec<f32> = vec![0.0, 1.0];
            for (e, s) in doc.seams.iter().flat_map(|s| s.sides()) {
                if e == edge {
                    cuts.extend(s);
                }
            }
            cuts.sort_by(f32::total_cmp);
            cuts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            for w in cuts.windows(2) {
                sides.push(((id, corners.len() as u32), edge, [w[0], w[1]]));
                corners.push(p.to_table(geom::point_at(&line, w[0])));
            }
        }
        // A box of two sides cannot be drawn; pieces have at least three corners.
        m.boxes.push(BlockBox { id, kind, tag, corners, placement: Some(p.placement), patterns: vec![p.id] });
    }
    // Two boxes with one name are told apart by a number.
    for k in 1..m.boxes.len() {
        let alike = |a: &BlockBox, b: &BlockBox| a.kind == b.kind && a.tag == b.tag;
        let mut n = 2;
        let own = m.boxes[k].tag.clone();
        while m.boxes[..k].iter().any(|b| alike(b, &m.boxes[k])) {
            m.boxes[k].tag = format!("{own} {n}").trim().to_string();
            n += 1;
        }
    }
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.015 && (a[1] - b[1]).abs() < 0.015;
    for s in &doc.seams {
        let [a, b] =
            s.sides().map(|(e, span)| sides.iter().find(|x| x.1 == e && near(x.2, span)).map(|x| x.0));
        let (Some(a), Some(b)) = (a, b) else { continue };
        if a == b || m.joins.iter().any(|j| [j.a, j.b].contains(&a) || [j.a, j.b].contains(&b)) {
            continue;
        }
        m.joins.push(Join { a, b, flip: s.flip });
        m.seams.push(s.id);
    }
    m.ties =
        sides.iter().map(|&(side, e, span)| Tie { side, edges: vec![(e, span)], turned: false }).collect();
    m
}

impl Session {
    /// Runs a command of the garment inside another one: no history of its own.
    pub(super) fn nested(&mut self, id: &str, args: &Json) -> CommandResult {
        let spec = crate::registry::find(id)
            .ok_or_else(|| CommandError::new("unknown-command", format!("there is no command '{id}'")))?;
        self.edit(spec, &Args::new(spec, args)?)
    }

    fn find_box(&self, id: Id) -> Result<&BlockBox, CommandError> {
        self.doc.more.modular.find(id).ok_or_else(|| CommandError::not_found("box", id))
    }

    /// A side by its number as a person counts them, from 1.
    fn side(&self, a: &Args<'_>, of: &str, side: &str) -> Result<Side, CommandError> {
        let b = self.find_box(a.need_id(of)?)?;
        match a.integer(side, 1, 1000)? {
            Some(n) if n as usize <= b.corners.len() => Ok((b.id, n as u32 - 1)),
            _ => Err(CommandError::refused(format!("that box has {} sides", b.corners.len()))),
        }
    }

    fn room_for_boxes(&self, more: usize) -> Result<(), CommandError> {
        if self.doc.more.modular.boxes.len() + more > MAX_BOXES {
            return Err(CommandError::refused("the structure would have more boxes than it can"));
        }
        Ok(())
    }

    /// The structure of one of Looma's garments, drafted to the mannequin, with nothing in it.
    fn template(&mut self, a: &Args<'_>) -> CommandResult {
        let block = a.choice("block")?.and_then(Block::from_key);
        let block = block.ok_or_else(|| CommandError::bad("unknown block"))?;
        let lm = self.standing_landmarks();
        let mut draft = Document { avatar: self.doc.avatar.clone(), ..Document::new() };
        blocks::add_block(&mut draft, &lm, block, None);
        let pieces: Vec<Id> = draft.patterns.iter().map(|p| p.id).collect();
        self.room_for_boxes(pieces.len())?;
        let mut m = structure_of(&draft, &pieces, &mut || self.doc.new_id());
        // To the right of what is on the table, or where it is told.
        let all = |points: Vec<Vec2>| (!points.is_empty()).then(|| geom::bounds(&points));
        let there = self.doc.patterns.iter().flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q)));
        let there = there.chain(self.doc.more.modular.boxes.iter().flat_map(|b| b.corners.iter().copied()));
        let there = all(there.collect());
        let own = all(m.boxes.iter().flat_map(|b| b.corners.iter().copied()).collect());
        let beside = there.zip(own).map_or(0.0, |((_, hi), (lo, _))| hi.x - lo.x + 80.0);
        let c = 10_000.0;
        let by = Vec2 { x: a.number("x", -c, c)?.unwrap_or(beside), y: a.number("y", -c, c)?.unwrap_or(0.0) };
        for b in &mut m.boxes {
            b.patterns.clear();
            b.corners.iter_mut().for_each(|q| *q += by);
            if !b.corners.iter().all(|q| on_table(*q)) {
                return Err(CommandError::refused(
                    "there is no room for it on the table; say where with x and y",
                ));
            }
        }
        let made: Vec<Json> = m.boxes.iter().map(|b| b.id.into()).collect();
        let now = &mut self.doc.more.modular;
        if now.style.is_empty() {
            now.style = self.language.pick(block.name().0, block.name().1).to_string();
        }
        now.boxes.extend(m.boxes);
        now.joins.extend(m.joins);
        Ok(Json::obj().with("boxes", Json::Arr(made)))
    }

    /// Makes a structure of the garment as it is sewn: every piece without a box gets one.
    fn structure(&mut self, a: &Args<'_>) -> CommandResult {
        let m = &self.doc.more.modular;
        let pieces: Vec<Id> =
            self.doc.patterns.iter().map(|p| p.id).filter(|&id| m.of(id).is_none()).collect();
        if pieces.is_empty() {
            return Err(CommandError::refused("there is no piece without a box"));
        }
        self.room_for_boxes(pieces.len())?;
        let mut next = self.doc.next_id;
        let made = structure_of(&self.doc, &pieces, &mut || {
            next += 1;
            next - 1
        });
        self.doc.next_id = next;
        let m = &mut self.doc.more.modular;
        if let Some(style) = a.text("style")? {
            m.style = clean_tag(style);
        } else if m.style.is_empty() {
            m.style = self.doc.name.clone();
        }
        let boxes = made.boxes.iter().map(|b| b.id.into()).collect();
        let joins = made.joins.len();
        m.boxes.extend(made.boxes);
        m.joins.extend(made.joins);
        m.ties.extend(made.ties);
        m.seams.extend(made.seams);
        Ok(Json::obj().with("boxes", Json::Arr(boxes)).with("joins", joins.into()))
    }

    fn edit_box(&mut self, id: &str, a: &Args<'_>) -> CommandResult {
        let kind = a.choice("kind")?.and_then(|k| KINDS.iter().position(|x| *x == k));
        let tag = a.text("tag")?.map(clean_tag);
        if id == "box.add" {
            self.room_for_boxes(1)?;
            let corners = a.points("corners", 200)?.unwrap_or_default();
            if corners.len() < 3
                || geom::signed_area(&corners).abs() < 100.0
                || geom::self_intersects(&corners)
            {
                return Err(CommandError::refused("a box needs at least three corners round an area"));
            }
            // The sides run like the edges of pieces do.
            let corners =
                if geom::signed_area(&corners) < 0.0 { corners.into_iter().rev().collect() } else { corners };
            let id = self.doc.new_id();
            let (kind, tag) = (kind.unwrap_or(KINDS.len() - 1), tag.unwrap_or_default());
            let made = BlockBox { id, kind, tag, corners, placement: None, patterns: Vec::new() };
            self.doc.more.modular.boxes.push(made);
            return Ok(Json::obj().with("box", id.into()));
        }
        let wanted = a.need_id("box")?;
        let c = 10_000.0;
        let by = Vec2 { x: a.number("dx", -c, c)?.unwrap_or(0.0), y: a.number("dy", -c, c)?.unwrap_or(0.0) };
        self.find_box(wanted)?;
        let m = &mut self.doc.more.modular;
        let k = m.boxes.iter().position(|b| b.id == wanted).expect("it was just found");
        let b = &mut m.boxes[k];
        (b.kind, b.tag) = (kind.unwrap_or(b.kind), tag.unwrap_or_else(|| b.tag.clone()));
        b.corners.iter_mut().for_each(|q| *q += by);
        if !b.corners.iter().all(|q| on_table(*q)) {
            return Err(CommandError::refused("that is beyond the table"));
        }
        let moved = b.patterns.clone();
        for p in self.doc.patterns.iter_mut().filter(|p| moved.contains(&p.id)) {
            p.position += by;
        }
        Ok(Json::obj())
    }

    fn join_boxes(&mut self, a: &Args<'_>) -> CommandResult {
        let (one, other) = (self.side(a, "box_a", "side_a")?, self.side(a, "box_b", "side_b")?);
        if one == other {
            return Err(CommandError::refused("a side cannot be joined to itself"));
        }
        let m = &mut self.doc.more.modular;
        if m.joins.iter().any(|j| [j.a, j.b].iter().any(|s| *s == one || *s == other)) {
            return Err(CommandError::refused("one of those sides is already joined"));
        }
        m.joins.push(Join { a: one, b: other, flip: a.flag("flip")?.unwrap_or(false) });
        Ok(Json::obj())
    }

    /// Puts pieces in a box: on the table over it, round the mannequin where its pieces go, and tied to
    /// its sides when the corners of the one piece and of the box correspond.
    fn place_in(&mut self, a: &Args<'_>) -> CommandResult {
        let target = self.find_box(a.need_id("box")?)?.clone();
        let ids = a.ids("patterns", 200)?;
        if ids.is_empty() {
            return Err(CommandError::refused("which pieces go in the box?"));
        }
        let mut outlines = Vec::new();
        for &id in &ids {
            let p = self.pattern(id)?;
            outlines.extend(p.outline().into_iter().map(|q| p.to_table(q)));
        }
        let middle = |(lo, hi): (Vec2, Vec2)| (lo + hi) * 0.5;
        let (own, its) = (middle(geom::bounds(&outlines)), middle(geom::bounds(&target.corners)));
        for &id in &ids {
            let p = self.pattern_mut(id)?;
            p.position = p.position + its - own;
            let Some(place) = target.placement else { continue };
            // Each piece keeps its way from the middle of the box, round the volume when there is one.
            let d = p.position - its;
            let f = place.frame();
            p.placement = place;
            if place.radius.abs() > 1.0 {
                p.placement.yaw += (d.x / place.radius).to_degrees();
                p.placement.origin += f.y * d.y;
            } else {
                p.placement.origin = p.placement.origin + f.x * d.x + f.y * d.y;
            }
        }
        let m = &mut self.doc.more.modular;
        for b in &mut m.boxes {
            b.patterns.retain(|p| !ids.contains(p));
            if b.id == target.id {
                b.patterns.extend(&ids);
            }
        }
        for t in &mut m.ties {
            t.edges.retain(|e| !ids.contains(&e.0.pattern));
        }
        m.ties.retain(|t| !t.edges.is_empty());
        let tied = if a.flag("tie")?.unwrap_or(true) && ids.len() == 1 {
            self.tie_corners(target.id, ids[0])?
        } else {
            0
        };
        Ok(Json::obj().with("tied", tied.into()))
    }

    /// Ties the sides of a box to the edges of its only piece between the corners nearest to the box's.
    fn tie_corners(&mut self, box_id: Id, pattern: Id) -> Result<usize, CommandError> {
        let (b, p) = (self.find_box(box_id)?.clone(), self.pattern(pattern)?.clone());
        if b.patterns.len() != 1 {
            return Ok(0);
        }
        let corners: Vec<Vec2> = p.points.iter().map(|q| p.to_table(q.p)).collect();
        let n = corners.len();
        if n < b.corners.len() {
            return Ok(0);
        }
        let nearest =
            |q: Vec2| (0..n).min_by(|&i, &j| corners[i].distance(q).total_cmp(&corners[j].distance(q)));
        let mut at: Vec<usize> = b.corners.iter().filter_map(|&q| nearest(q)).collect();
        let round = |at: &[usize]| {
            let steps = (0..at.len()).map(|k| (at[(k + 1) % at.len()] + n - at[k]) % n);
            steps.clone().all(|s| s > 0) && steps.sum::<usize>() == n
        };
        if !round(&at) {
            if n != b.corners.len() {
                return Ok(0);
            }
            // As many corners as the box: the turn that brings them nearest.
            let cost =
                |turn: usize| -> f32 { (0..n).map(|k| corners[(k + turn) % n].distance(b.corners[k])).sum() };
            let best = (0..n).min_by(|&x, &y| cost(x).total_cmp(&cost(y))).unwrap_or(0);
            at = (0..n).map(|k| (k + best) % n).collect();
        }
        let m = &mut self.doc.more.modular;
        m.ties.retain(|t| t.side.0 != box_id);
        for k in 0..at.len() {
            let steps = (at[(k + 1) % at.len()] + n - at[k]) % n;
            let steps = if steps == 0 { n } else { steps };
            let edges = (0..steps)
                .map(|s| (EdgeRef { pattern, point: p.points[(at[k] + s) % n].id }, [0.0, 1.0]))
                .collect();
            m.ties.push(Tie { side: (box_id, k as u32), edges, turned: false });
        }
        Ok(at.len())
    }

    fn tie(&mut self, a: &Args<'_>) -> CommandResult {
        let side = self.side(a, "box", "side")?;
        let (patterns, points) = (a.ids("patterns", 64)?, a.ids("points", 64)?);
        let spans = a.points("spans", 64)?.unwrap_or_default();
        if patterns.is_empty() || patterns.len() != points.len() {
            return Err(CommandError::bad("give the patterns and, for each, the point its edge starts at"));
        }
        let mut edges: Vec<(EdgeRef, [f32; 2])> = Vec::new();
        for (k, (&pattern, &point)) in patterns.iter().zip(&points).enumerate() {
            let edge = EdgeRef { pattern, point };
            let p = self.pattern(pattern)?;
            p.edge_slot(point).ok_or_else(|| CommandError::not_found("edge at point", point))?;
            let span = spans.get(k).map_or([0.0, 1.0], |s| [s.x.min(s.y).max(0.0), s.x.max(s.y).min(1.0)]);
            if span[1] - span[0] < 0.005 || edges.iter().any(|e| e.0 == edge) {
                return Err(CommandError::refused("an edge is too short or is there twice"));
            }
            edges.push((edge, span));
        }
        let m = &mut self.doc.more.modular;
        // A piece tied to a side of a box is in that box.
        for (e, _) in &edges {
            match m.of(e.pattern).map(|b| b.id) {
                Some(id) if id == side.0 => {}
                Some(_) => return Err(CommandError::refused("that piece is in another box")),
                None => {
                    m.boxes.iter_mut().filter(|b| b.id == side.0).for_each(|b| b.patterns.push(e.pattern))
                }
            }
        }
        m.ties.retain(|t| t.side != side);
        for t in &mut m.ties {
            t.edges.retain(|x| !edges.iter().any(|e| e.0 == x.0));
        }
        m.ties.retain(|t| !t.edges.is_empty());
        m.ties.push(Tie { side, edges, turned: false });
        Ok(Json::obj())
    }

    /// Sews what is tied to joined sides, in place of what was sewn that way before.
    fn sew_structure(&mut self) -> Result<Json, CommandError> {
        let m = self.doc.more.modular.clone();
        self.doc.seams.retain(|s| !m.seams.contains(&s.id));
        let (mut made, mut open, mut taken) = (Vec::new(), 0u32, 0u32);
        for j in &m.joins {
            let (Some(a), Some(b)) = (m.tie(j.a), m.tie(j.b)) else {
                open += 1;
                continue;
            };
            if a.edges.iter().chain(&b.edges).any(|(e, s)| self.doc.seam_on(*e, *s).is_some()) {
                taken += 1;
                continue;
            }
            let flip = j.flip ^ a.turned ^ b.turned;
            // Outlines run the same way, so edges that face each other are met from opposite ends.
            let mut other = b.edges.clone();
            if !flip {
                other.reverse();
            }
            made.extend(self.add_seam_row(&a.edges, &other, flip)?);
        }
        let count = made.len();
        self.doc.more.modular.seams = made;
        Ok(Json::obj().with("seams", count.into()).with("open", open.into()).with("taken", taken.into()))
    }

    /// Takes out the pieces of a box and puts in those of another block.
    pub(super) fn put_block(&mut self, text: &str, into: Option<Id>, anyway: bool) -> CommandResult {
        let doc = files::read(text)?;
        let from = &doc.more.modular;
        let full: Vec<&BlockBox> = from.boxes.iter().filter(|b| !b.patterns.is_empty()).collect();
        if full.is_empty() {
            return Err(CommandError::refused(
                "that file has no block: save one from a garment with a structure",
            ));
        }
        if into.is_some() && full.len() > 1 {
            return Err(CommandError::refused(
                "that file has several blocks: leave the box out and each goes to its own",
            ));
        }
        let here = &self.doc.more.modular.style;
        if self.desk.library.prevent
            && !anyway
            && !here.is_empty()
            && !from.style.is_empty()
            && *here != from.style
        {
            return Err(CommandError::refused(format!(
                "the block is of the style '{}' and the garment of '{here}': they may not fit each other (say anyway to put it in)",
                from.style
            )));
        }
        let mut put = Vec::new();
        for b in full {
            let target = match into {
                Some(id) => self.find_box(id)?.clone(),
                None => {
                    let same = |t: &&BlockBox| t.kind == b.kind && t.tag == b.tag;
                    let found = self.doc.more.modular.boxes.iter().find(same).cloned();
                    found.ok_or_else(|| {
                        CommandError::refused(format!(
                            "the garment has no place for '{} {}'",
                            KINDS[b.kind], b.tag
                        ))
                    })?
                }
            };
            let part = doc.part(&b.patterns, &[], With { blocks: false, ..With::ALL });
            let middle = |l: &[Vec2]| {
                let (lo, hi) = geom::bounds(l);
                (lo + hi) * 0.5
            };
            self.doc.patterns.retain(|p| !target.patterns.contains(&p.id));
            self.doc.drop_dangling_seams();
            let by = self.doc.next_id;
            let (patterns, _) = self
                .doc
                .take_in(&part, middle(&target.corners) - middle(&b.corners), v3(0.0, 0.0, 0.0))
                .map_err(CommandError::refused)?;
            let m = &mut self.doc.more.modular;
            m.ties.retain(|t| t.side.0 != target.id);
            for t in
                from.ties.iter().filter(|t| t.side.0 == b.id && (t.side.1 as usize) < target.corners.len())
            {
                let edges = t
                    .edges
                    .iter()
                    .map(|(e, s)| (EdgeRef { pattern: e.pattern + by, point: e.point + by }, *s));
                m.ties.push(Tie { side: (target.id, t.side.1), edges: edges.collect(), turned: t.turned });
            }
            for t in m.boxes.iter_mut().filter(|t| t.id == target.id) {
                t.patterns = patterns.clone();
            }
            put.extend(patterns);
        }
        self.doc.settle();
        // As a file would be: nothing gets in this way that a project could not hold.
        files::read(&project::write(&self.doc))?;
        let sewn = self.sew_structure()?;
        Ok(sewn.with("patterns", Json::Arr(put.into_iter().map(Json::from).collect())))
    }

    /// Works on one block: the pieces of every other are frozen. Again, or without a box, all are free.
    fn edit_block(&mut self, a: &Args<'_>) -> CommandResult {
        let inside = match a.id("box")? {
            Some(id) => self.find_box(id)?.patterns.clone(),
            None => Vec::new(),
        };
        let alone = |p: &cc_core::doc::Pattern| p.frozen != inside.contains(&p.id);
        let free = inside.is_empty() || self.doc.patterns.iter().all(alone);
        for p in &mut self.doc.patterns {
            p.frozen = !free && !inside.contains(&p.id);
        }
        Ok(Json::obj().with("editing", (!free).into()))
    }

    /// A block as a project file of its own, or, without a box, the structure with nothing in it.
    pub(super) fn block_text(
        &self,
        id: Option<Id>,
        name: Option<&str>,
    ) -> Result<(String, String), CommandError> {
        let m = &self.doc.more.modular;
        let (patterns, own) = match id {
            Some(id) => {
                let b = self.find_box(id)?;
                if b.patterns.is_empty() {
                    return Err(CommandError::refused("that box is empty"));
                }
                (b.patterns.clone(), format!("{} {}", KINDS[b.kind], b.tag))
            }
            None if m.boxes.is_empty() => return Err(CommandError::refused("the garment has no structure")),
            None => (Vec::new(), m.style.clone()),
        };
        let mut doc = self.doc.part(&patterns, &[], With::ALL);
        doc.name = project::clean_name(name.filter(|n| !n.trim().is_empty()).unwrap_or(&own));
        Ok((project::write(&doc), doc.name))
    }

    pub(super) fn open_structure(&mut self, text: &str) -> CommandResult {
        let doc = files::read(text)?;
        if doc.more.modular.boxes.is_empty() {
            return Err(CommandError::refused("there is no structure in that file"));
        }
        self.room_for_boxes(doc.more.modular.boxes.len())?;
        let empty = doc.part(&[], &[], With::ALL);
        let had = self.doc.more.modular.boxes.len();
        self.doc.take_in(&empty, Vec2::ZERO, Vec3::ZERO).map_err(CommandError::refused)?;
        let made = self.doc.more.modular.boxes[had..].iter().map(|b| b.id.into()).collect();
        Ok(Json::obj().with("boxes", Json::Arr(made)))
    }

    pub(super) fn edit_modular(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "module.template" => self.template(a),
            "module.from-garment" => self.structure(a),
            "box.add" | "box.update" => self.edit_box(id, a),
            "box.delete" => (|| {
                let id = a.need_id("box")?;
                self.find_box(id)?;
                self.doc.more.modular.boxes.retain(|b| b.id != id);
                Ok(Json::obj())
            })(),
            "box.join" => self.join_boxes(a),
            "box.unjoin" => (|| {
                let side = self.side(a, "box", "side")?;
                let m = &mut self.doc.more.modular;
                let before = m.joins.len();
                m.joins.retain(|j| j.a != side && j.b != side);
                if m.joins.len() == before {
                    return Err(CommandError::refused("that side is not joined"));
                }
                Ok(Json::obj())
            })(),
            "module.place" => self.place_in(a),
            "module.take-out" => (|| {
                let ids = a.ids("patterns", 200)?;
                self.doc.more.modular.boxes.iter_mut().for_each(|b| b.patterns.retain(|p| !ids.contains(p)));
                Ok(Json::obj())
            })(),
            "module.tie" => self.tie(a),
            "module.untie" => (|| {
                let side = self.side(a, "box", "side")?;
                self.doc.more.modular.ties.retain(|t| t.side != side);
                Ok(Json::obj())
            })(),
            "module.sew" => self.sew_structure(),
            "module.edit" => self.edit_block(a),
            "module.style" => a.text("style").map(|s| {
                self.doc.more.modular.style = clean_tag(s.unwrap_or(""));
                Json::obj()
            }),
            "module.put" => (|| {
                let text = a.text("text")?.unwrap_or("");
                self.put_block(text, a.id("box")?, a.flag("anyway")?.unwrap_or(false))
            })(),
            "module.open-structure" => a.text("text").and_then(|t| self.open_structure(t.unwrap_or(""))),
            _ => return None,
        })
    }
}
