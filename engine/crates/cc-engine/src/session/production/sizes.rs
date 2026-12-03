//! Grading: groups of sizes, how far each corner moves in each of them, and wearing one.

use super::{ids, ok, refused, Session};
use crate::blocks::{self, Block};
use crate::command::{Args, CommandError, CommandResult};
use crate::{formula, sizes};
use cc_core::doc::{limits, Avatar, Body, Document, Id, Pattern};
use cc_core::geom;
use cc_core::grade;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::production::{
    name_or, Axes, BodySize, Graded, NotchMode, NotchRule, Pair, Rule, Size, SizeGroup, Stack, StackOn,
    MAX_GROUPS, MAX_SIZES,
};

pub const AXES: &[&str] = Axes::KEYS;
pub const COUNTED: &[&str] = &["distance", "offset"];
pub const STACKS: &[&str] = StackOn::KEYS;
pub const NOTCH_MODES: &[&str] = NotchMode::KEYS;
pub const MIRRORS: &[&str] = &["none", "x", "y", "xy"];

/// The lengths of one table cell must stay on the table.
const REACH: f32 = 2_000.0;

/// The sizes from the base outwards on one side of it: each with the one next to it towards the base.
fn steps(group: &SizeGroup) -> Vec<(usize, usize)> {
    let base = group.index(group.base).unwrap_or(0);
    let up = (base + 1..group.sizes.len()).map(|i| (i, i - 1));
    up.chain((0..base).rev().map(|i| (i, i + 1))).collect()
}

/// Where a corner is in each size of its group, in order.
fn places(rule: &Rule, group: &SizeGroup) -> Vec<Vec2> {
    group.sizes.iter().map(|s| rule.at(s.id)).collect()
}

fn place(rule: &mut Rule, group: &SizeGroup, at: &[Vec2]) -> Result<(), CommandError> {
    if at.iter().any(|p| !p.is_finite() || p.x.abs() > REACH || p.y.abs() > REACH) {
        return Err(refused("a point cannot move more than two metres between sizes"));
    }
    for (s, p) in group.sizes.iter().zip(at) {
        if s.id != group.base {
            rule.set(s.id, *p);
        }
    }
    Ok(())
}

impl Session {
    pub(super) fn edit_sizes(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "size-group.add" => self.size_group_add(a),
            "size-group.update" => self.size_group_update(a),
            "size-group.delete" => self.size_group_delete(a),
            "size-group.assign" => self.size_group_assign(a),
            "size-group.unassign" => self.size_group_unassign(a),
            "size-group.set-base" => self.size_group_set_base(a),
            "size.add" => self.size_add(a),
            "size.update" => self.size_update(a),
            "size.delete" => self.size_delete(a),
            "grade.set" => self.grade_set(a),
            "grade.set-steps" => self.grade_set_steps(a),
            "grade.move" => self.grade_move(a),
            "grade.paste" => self.grade_paste(a),
            "grade.flip" => self.grade_flip(a),
            "grade.point" => self.grade_point(a),
            "grade.notch" => self.grade_notch(a),
            "grade.stack" => self.grade_stack(a),
            "grade.wear" => self.grade_wear(a),
            "grade.from-standard" => self.grade_from_standard(a),
            "size-pair.add" => self.pair_add(a),
            "size-pair.update" => self.pair_update(a),
            "size-pair.set-body" => self.pair_set_body(a),
            "size-pair.delete" => self.pair_delete(a),
            _ => return None,
        })
    }

    pub(super) fn query_sizes(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "grade.nest" => self.grade_nest(a),
            _ => return None,
        })
    }

    // ---- helpers -----------------------------------------------------------------------------

    fn group_arg(&self, a: &Args<'_>) -> Result<SizeGroup, CommandError> {
        let id = a.need_id("group")?;
        self.doc.production.group(id).cloned().ok_or_else(|| CommandError::not_found("size group", id))
    }

    fn group_mut(&mut self, id: Id) -> Result<&mut SizeGroup, CommandError> {
        let found = self.doc.production.groups.iter_mut().find(|g| g.id == id);
        found.ok_or_else(|| CommandError::not_found("size group", id))
    }

    fn put_group(&mut self, group: SizeGroup) -> Result<(), CommandError> {
        let id = group.id;
        *self.group_mut(id)? = group;
        Ok(())
    }

    fn size_arg(&self, a: &Args<'_>) -> Result<(SizeGroup, usize), CommandError> {
        let id = a.need_id("size")?;
        let group = self.doc.production.group_of(id).cloned();
        let group = group.ok_or_else(|| CommandError::not_found("size", id))?;
        let i = group.index(id).unwrap_or(0);
        Ok((group, i))
    }

    /// The graded piece a command names and its group, or why it has none.
    fn graded_piece(&self, id: Id) -> Result<(Graded, SizeGroup), CommandError> {
        let piece = self.pattern(id)?;
        let none = || refused(format!("{} has no sizes: assign it a size group first", piece.name));
        let g = self.doc.production.graded(id).cloned().ok_or_else(none)?;
        let group = self.doc.production.group(g.group).cloned().ok_or_else(none)?;
        Ok((g, group))
    }

    /// The same, with the corners named. Each has a rule of its own from then on, which starts
    /// where the corner was going.
    fn graded_points(&self, a: &Args<'_>) -> Result<(Graded, SizeGroup, Vec<Id>), CommandError> {
        let id = a.need_id("pattern")?;
        let (mut g, group) = self.graded_piece(id)?;
        let piece = self.pattern(id)?;
        let points = a.ids("points", limits::MAX_POINTS)?;
        if points.is_empty() {
            return Err(CommandError::bad("at least one point is needed"));
        }
        let before = g.clone();
        for &point in &points {
            let i = piece.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?;
            if g.rules.iter().any(|r| r.point == point) {
                continue;
            }
            let mut rule = Rule { point, moves: Vec::new() };
            for s in group.sizes.iter().filter(|s| s.id != group.base) {
                rule.set(s.id, grade::corner_moves(piece, &before, s.id)[i]);
            }
            g.rules.push(rule);
        }
        Ok((g, group, points))
    }

    /// Keeps a piece's rules, unless they turn it inside out in some size.
    fn keep_graded(&mut self, g: Graded) -> CommandResult {
        let piece = self.pattern(g.pattern)?;
        if let Some(group) = self.doc.production.group(g.group) {
            for s in group.sizes.iter().filter(|s| s.id != group.base) {
                let shape = grade::in_size(piece, &g, s.id);
                let problem = shape.problems().into_iter().next();
                if problem.is_some() || geom::signed_area(&shape.outline()) <= 0.0 {
                    let why = problem.unwrap_or_else(|| "the outline would turn inside out".to_string());
                    return Err(refused(format!("{} in size {}: {why}", piece.name, s.name)));
                }
            }
        }
        let alike = self.twins_graded(&g);
        for g in std::iter::once(g).chain(alike) {
            match self.doc.production.graded_mut(g.pattern) {
                Some(slot) => *slot = g,
                None => self.doc.production.graded.push(g),
            }
        }
        ok()
    }

    /// The same rules on the pieces linked to this one that have its sizes, mirrored where they are.
    /// Their notches and how they are looked at stay their own.
    fn twins_graded(&self, g: &Graded) -> Vec<Graded> {
        let Some(piece) = self.doc.pattern(g.pattern) else { return Vec::new() };
        let mut out: Vec<Graded> = vec![g.clone()];
        let mut k = 0;
        while k < out.len() {
            let from = out[k].clone();
            k += 1;
            for twin in &self.doc.twins {
                let Some(other) = twin.other(from.pattern) else { continue };
                let own = self.doc.production.graded(other).filter(|o| o.group == g.group);
                let pair = self.doc.pattern(from.pattern).zip(self.doc.pattern(other));
                let (Some(own), Some((p, q))) = (own, pair) else { continue };
                let n = piece.points.len();
                if out.iter().any(|x| x.pattern == other) || p.points.len() != n || q.points.len() != n {
                    continue;
                }
                let image = |r: &Rule| {
                    let i = p.point_index(r.point)?;
                    let mut r = Rule { point: q.points[twin.image(i, n, true)].id, moves: r.moves.clone() };
                    if twin.mirrored {
                        r.moves.iter_mut().for_each(|m| m.1.x = -m.1.x);
                    }
                    Some(r)
                };
                out.push(Graded { rules: from.rules.iter().filter_map(image).collect(), ..own.clone() });
            }
        }
        out.remove(0);
        out
    }

    fn size_name_free(group: &SizeGroup) -> String {
        (1..).map(|n| n.to_string()).find(|n| group.sizes.iter().all(|s| s.name != *n)).unwrap_or_default()
    }

    // ---- groups and sizes --------------------------------------------------------------------

    fn size_group_add(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.production.groups.len() >= MAX_GROUPS {
            return Err(refused("the garment already has as many size groups as it can hold"));
        }
        let labels: Vec<&str> =
            a.text("sizes")?.unwrap_or("M").split(',').map(str::trim).filter(|l| !l.is_empty()).collect();
        if labels.is_empty() || labels.len() > MAX_SIZES {
            return Err(CommandError::bad(format!("a group has from one to {MAX_SIZES} sizes")));
        }
        let patterns = a.ids("patterns", limits::MAX_PATTERNS)?;
        let id = self.doc.new_id();
        let sizes: Vec<Size> = labels
            .iter()
            .map(|l| Size { id: self.doc.new_id(), name: name_or(Some(l), "M"), show: true })
            .collect();
        let base = match a.text("base")? {
            None => sizes[0].id,
            Some(name) => {
                let found = sizes.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim()));
                found.ok_or_else(|| CommandError::bad(format!("'{name}' is not one of the sizes")))?.id
            }
        };
        let name = format!("{} {}", self.language.name("Sizes"), self.doc.production.groups.len() + 1);
        let name = name_or(a.text("name")?, &name);
        let made = ids(sizes.iter().map(|s| s.id));
        self.doc.production.groups.push(SizeGroup { id, name, show: true, base, edited: base, sizes });
        self.assign(id, &patterns)?;
        Ok(Json::obj().with("group", id.into()).with("sizes", made))
    }

    fn size_group_update(&mut self, a: &Args<'_>) -> CommandResult {
        let mut group = self.group_arg(a)?;
        if let Some(name) = a.text("name")? {
            group.name = name_or(Some(name), &group.name);
        }
        group.show = a.flag("show")?.unwrap_or(group.show);
        if let Some(size) = a.id("edited")? {
            group.index(size).ok_or_else(|| CommandError::not_found("size in the group", size))?;
            group.edited = size;
        }
        self.put_group(group)?;
        ok()
    }

    fn size_group_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.group_arg(a)?.id;
        self.doc.production.groups.retain(|g| g.id != id);
        ok()
    }

    /// Every corner starts as one with a rule, which says it does not move.
    fn assign(&mut self, group: Id, patterns: &[Id]) -> Result<(), CommandError> {
        for &id in patterns {
            let rules = self.pattern(id)?.points.iter().map(|p| Rule { point: p.id, moves: Vec::new() });
            let g = Graded { pattern: id, group, rules: rules.collect(), notches: Vec::new(), stack: None };
            self.doc.production.graded.retain(|g| g.pattern != id || g.group == group);
            if self.doc.production.graded(id).is_none() {
                self.doc.production.graded.push(g);
            }
        }
        Ok(())
    }

    fn size_group_assign(&mut self, a: &Args<'_>) -> CommandResult {
        let group = self.group_arg(a)?.id;
        self.assign(group, &a.ids("patterns", limits::MAX_PATTERNS)?)?;
        ok()
    }

    fn size_group_unassign(&mut self, a: &Args<'_>) -> CommandResult {
        let patterns = a.ids("patterns", limits::MAX_PATTERNS)?;
        for &id in &patterns {
            self.pattern(id)?;
        }
        self.doc.production.graded.retain(|g| !patterns.contains(&g.pattern));
        ok()
    }

    /// Makes another size the one the pieces are drawn in. Every size keeps its shape.
    fn size_group_set_base(&mut self, a: &Args<'_>) -> CommandResult {
        let (group, i) = self.size_arg(a)?;
        let size = group.sizes[i].id;
        let drawn = self.doc.in_sizes(&[size]);
        for g in self.doc.production.graded.iter_mut().filter(|g| g.group == group.id) {
            for rule in &mut g.rules {
                let new = rule.at(size);
                let old: Vec<(Id, Vec2)> = group.sizes.iter().map(|s| (s.id, rule.at(s.id) - new)).collect();
                rule.moves.clear();
                old.into_iter().filter(|(s, _)| *s != size).for_each(|(s, d)| rule.set(s, d));
            }
            for n in &mut g.notches {
                // The notch is where that size had it: its distances are counted from there.
                let new = n.moves.iter().find(|(s, _)| *s == size).map_or(0.0, |m| m.1);
                let at = |s: Id| n.moves.iter().find(|m| m.0 == s).map_or(0.0, |m| m.1) - new;
                n.moves = group
                    .sizes
                    .iter()
                    .map(|s| (s.id, at(s.id)))
                    .filter(|m| m.0 != size && m.1 != 0.0)
                    .collect();
            }
        }
        let production = self.doc.production.clone();
        self.doc = Document { production, ..drawn };
        self.group_mut(group.id)?.base = size;
        ok()
    }

    fn size_add(&mut self, a: &Args<'_>) -> CommandResult {
        let mut group = self.group_arg(a)?;
        if group.sizes.len() >= MAX_SIZES {
            return Err(refused("the group already has as many sizes as it can hold"));
        }
        let at = match a.id("before")? {
            None => group.sizes.len(),
            Some(s) => group.index(s).ok_or_else(|| CommandError::not_found("size in the group", s))?,
        };
        let id = self.doc.new_id();
        let name = name_or(a.text("name")?, &Self::size_name_free(&group));
        group.sizes.insert(at, Size { id, name, show: true });
        // A size between two others starts half way; one at an end, a step further on.
        let n = group.sizes.len();
        for g in self.doc.production.graded.iter_mut().filter(|g| g.group == group.id) {
            for rule in &mut g.rules {
                let of = |i: usize| rule.at(group.sizes[i].id);
                let to = match at {
                    _ if n < 3 => Vec2::ZERO,
                    0 => of(1) * 2.0 - of(2),
                    i if i == n - 1 => of(n - 2) * 2.0 - of(n - 3),
                    i => (of(i - 1) + of(i + 1)) * 0.5,
                };
                rule.set(id, to);
            }
        }
        let group_id = group.id;
        self.put_group(group)?;
        let pieces: Vec<Graded> =
            self.doc.production.graded.iter().filter(|g| g.group == group_id).cloned().collect();
        for g in pieces {
            self.keep_graded(g)?;
        }
        Ok(Json::obj().with("size", id.into()))
    }

    fn size_update(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut group, i) = self.size_arg(a)?;
        if let Some(name) = a.text("name")? {
            group.sizes[i].name = name_or(Some(name), &group.sizes[i].name);
        }
        group.sizes[i].show = a.flag("show")?.unwrap_or(group.sizes[i].show);
        self.put_group(group)?;
        ok()
    }

    fn size_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut group, i) = self.size_arg(a)?;
        if group.sizes[i].id == group.base {
            return Err(refused("the base size cannot be removed: make another one the base first"));
        }
        let gone = group.sizes.remove(i).id;
        if group.edited == gone {
            group.edited = group.base;
        }
        self.put_group(group)?;
        ok()
    }

    // ---- rules -------------------------------------------------------------------------------

    /// Writes a value, or a sum on the value there is, in cells of the table of a point's sizes.
    fn grade_set(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut g, group, points) = self.graded_points(a)?;
        let sizes = a.ids("sizes", MAX_SIZES)?;
        let text = a.text("value")?.unwrap_or("");
        let axes = a.choice("axes")?.and_then(Axes::from_key).unwrap_or_default();
        let offset = a.choice("as")? == Some("offset");
        let keep = a.flag("keep_steps")?.unwrap_or(false);
        for &s in &sizes {
            let i = group.index(s).ok_or_else(|| CommandError::not_found("size in the group", s))?;
            if group.sizes[i].id == group.base {
                return Err(refused("the base size does not move: the others are counted from it"));
            }
        }
        if sizes.is_empty() {
            return Err(CommandError::bad("at least one size is needed"));
        }
        let cell = |now: f32| formula::cell(text, now as f64).map(|v| v as f32).map_err(CommandError::bad);
        for rule in g.rules.iter_mut().filter(|r| points.contains(&r.point)) {
            let old = places(rule, &group);
            let mut new = old.clone();
            // From the base outwards, so that a step that changes carries on to the sizes after it.
            let mut shift = vec![Vec2::ZERO; new.len()];
            for (i, before) in steps(&group) {
                let from = if offset { new[before] } else { Vec2::ZERO };
                let was = if offset { old[i] - old[before] } else { old[i] };
                if sizes.contains(&group.sizes[i].id) {
                    let mut to = was;
                    if axes != Axes::Y {
                        to.x = cell(was.x)?;
                    }
                    if axes != Axes::X {
                        to.y = cell(was.y)?;
                    }
                    new[i] = from + to;
                    shift[i] = new[i] - old[i];
                } else if offset {
                    new[i] = from + was;
                } else if keep {
                    shift[i] = shift[before];
                    new[i] = old[i] + shift[i];
                }
            }
            place(rule, &group, &new)?;
        }
        self.keep_graded(g)
    }

    /// The same step between each size and the next.
    fn grade_set_steps(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut g, group, points) = self.graded_points(a)?;
        let (x, y) = (a.number("x", -REACH, REACH)?, a.number("y", -REACH, REACH)?);
        let base = group.index(group.base).unwrap_or(0) as f32;
        for rule in g.rules.iter_mut().filter(|r| points.contains(&r.point)) {
            let mut at = places(rule, &group);
            for (i, p) in at.iter_mut().enumerate() {
                let steps = i as f32 - base;
                *p = v2(x.map_or(p.x, |x| x * steps), y.map_or(p.y, |y| y * steps));
            }
            place(rule, &group, &at)?;
        }
        self.keep_graded(g)
    }

    /// Moves points in the size being edited, as a drag or the arrow keys do.
    fn grade_move(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut g, group, points) = self.graded_points(a)?;
        let size = a.id("size")?.unwrap_or(group.edited);
        let i = group.index(size).ok_or_else(|| CommandError::not_found("size in the group", size))?;
        if size == group.base {
            return Err(refused("choose the size to edit first: the base size does not move"));
        }
        let by =
            v2(a.number("dx", -REACH, REACH)?.unwrap_or(0.0), a.number("dy", -REACH, REACH)?.unwrap_or(0.0));
        let base = group.index(group.base).unwrap_or(0);
        let keep = a.flag("keep_steps")?.unwrap_or(false);
        for rule in g.rules.iter_mut().filter(|r| points.contains(&r.point)) {
            let mut at = places(rule, &group);
            for (k, p) in at.iter_mut().enumerate() {
                let beyond = if i > base { k > i } else { k < i };
                if k == i || (keep && beyond) {
                    *p += by;
                }
            }
            place(rule, &group, &at)?;
        }
        self.keep_graded(g)
    }

    /// Gives points the rule of another one, of this piece or of another.
    fn grade_paste(&mut self, a: &Args<'_>) -> CommandResult {
        let (from, point) = (a.need_id("from_pattern")?, a.need_id("from_point")?);
        let (source, source_group) = self.graded_piece(from)?;
        let copied = source.rules.iter().find(|r| r.point == point);
        let copied = copied.ok_or_else(|| refused("that point has no rule of its own to copy"))?.clone();
        let (mut g, group, points) = self.graded_points(a)?;
        let axes = a.choice("axes")?.and_then(Axes::from_key).unwrap_or_default();
        let mirror = a.choice("mirror")?.unwrap_or("none");
        let turn =
            v2(if mirror.contains('x') { -1.0 } else { 1.0 }, if mirror.contains('y') { -1.0 } else { 1.0 });
        let base = |g: &SizeGroup| g.index(g.base).unwrap_or(0) as i64;
        for rule in g.rules.iter_mut().filter(|r| points.contains(&r.point)) {
            let mut at = places(rule, &group);
            for (i, p) in at.iter_mut().enumerate() {
                // Sizes of another group answer to these by their distance from the base.
                let k = i as i64 - base(&group) + base(&source_group);
                let Some(s) = usize::try_from(k).ok().and_then(|k| source_group.sizes.get(k)) else {
                    continue;
                };
                let d = copied.at(s.id);
                let d = v2(d.x * turn.x, d.y * turn.y);
                *p = v2(if axes == Axes::Y { p.x } else { d.x }, if axes == Axes::X { p.y } else { d.y });
            }
            place(rule, &group, &at)?;
        }
        self.keep_graded(g)
    }

    fn grade_flip(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut g, group, points) = self.graded_points(a)?;
        let across = a.choice("axis")? != Some("vertical");
        for rule in g.rules.iter_mut().filter(|r| points.contains(&r.point)) {
            let at: Vec<Vec2> = places(rule, &group)
                .into_iter()
                .map(|d| if across { v2(-d.x, d.y) } else { v2(d.x, -d.y) })
                .collect();
            place(rule, &group, &at)?;
        }
        self.keep_graded(g)
    }

    /// A corner with a rule of its own, or one that goes along with its neighbours.
    fn grade_point(&mut self, a: &Args<'_>) -> CommandResult {
        let own = a.flag("own_rule")?.unwrap_or(false);
        let (mut g, _, points) = self.graded_points(a)?;
        if !own {
            g.rules.retain(|r| !points.contains(&r.point));
        }
        self.keep_graded(g)
    }

    fn grade_notch(&mut self, a: &Args<'_>) -> CommandResult {
        let notch = a.need_id("notch")?;
        let piece = self.doc.patterns.iter().find(|p| p.cutting.notches.iter().any(|n| n.id == notch));
        let piece = piece.ok_or_else(|| CommandError::not_found("notch", notch))?.id;
        let (mut g, group) = self.graded_piece(piece)?;
        if !g.notches.iter().any(|n| n.notch == notch) {
            g.notches.push(NotchRule { notch, mode: NotchMode::Ratio, reverse: false, moves: Vec::new() });
        }
        let mode = a.choice("mode")?.and_then(NotchMode::from_key);
        let (reverse, size) = (a.flag("reverse")?, a.id("size")?);
        let distance = a.number("distance", -REACH, REACH)?;
        for n in g.notches.iter_mut().filter(|n| n.notch == notch) {
            n.mode = mode.unwrap_or(n.mode);
            n.reverse = reverse.unwrap_or(n.reverse);
            let Some(distance) = distance else { continue };
            let size = size.ok_or_else(|| CommandError::bad("the distance needs its size"))?;
            if size == group.base || group.index(size).is_none() {
                return Err(refused("the distance is of a size of the group that is not the base"));
            }
            if n.mode != NotchMode::FixedStart {
                return Err(refused("a distance by size needs the mode fixed-start"));
            }
            n.moves.retain(|m| m.0 != size);
            if distance != 0.0 {
                n.moves.push((size, distance));
            }
        }
        g.notches.retain(|n| n.mode != NotchMode::Ratio || n.reverse || !n.moves.is_empty());
        self.keep_graded(g)
    }

    /// What the nested sizes are lined up on while they are looked at. No size changes.
    fn grade_stack(&mut self, a: &Args<'_>) -> CommandResult {
        let (mut g, _) = self.graded_piece(a.need_id("pattern")?)?;
        let piece = self.pattern(g.pattern)?;
        g.stack = match a.choice("on")?.and_then(StackOn::from_key) {
            None => None,
            Some(on) => {
                let axes = a.choice("axes")?.and_then(Axes::from_key).unwrap_or_default();
                let mut stack = Stack { on, axes, point: 0, to: 0 };
                if matches!(on, StackOn::Point | StackOn::Segment) {
                    let point = a.id("point")?.ok_or_else(|| CommandError::bad("which point?"))?;
                    let i =
                        piece.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?;
                    // A line between two points, or the edge that starts at the first.
                    let to = a.id("to_point")?.unwrap_or(piece.points[(i + 1) % piece.points.len()].id);
                    piece.point_index(to).ok_or_else(|| CommandError::not_found("point", to))?;
                    (stack.point, stack.to) = (point, to);
                }
                Some(stack)
            }
        };
        self.keep_graded(g)
    }

    // ---- wearing sizes -----------------------------------------------------------------------

    /// Makes the garment on the mannequin in these sizes; none is the base. The pieces on the table
    /// stay as they are drawn.
    fn grade_wear(&mut self, a: &Args<'_>) -> CommandResult {
        let mut sizes = a.ids("sizes", MAX_GROUPS)?;
        if let Some(id) = a.id("pair")? {
            let pair = self.doc.production.pairs.iter().find(|p| p.id == id).cloned();
            let pair = pair.ok_or_else(|| CommandError::not_found("pair of sizes", id))?;
            sizes = pair.sizes.iter().map(|s| s.1).collect();
            if let Some(b) = pair.body {
                let visible = self.doc.avatar.visible;
                self.doc.avatar = Avatar {
                    body: b.body,
                    height: b.height,
                    bust: b.bust,
                    waist: b.waist,
                    hip: b.hip,
                    inseam: b.inseam,
                    visible,
                    custom: None,
                    figure: self.doc.avatar.figure.for_another_size(),
                };
            }
        }
        let mut worn: Vec<Id> = Vec::new();
        for s in sizes {
            let group = self.doc.production.group_of(s).ok_or_else(|| CommandError::not_found("size", s))?;
            if worn.iter().any(|w| group.index(*w).is_some()) {
                return Err(CommandError::bad(format!("two sizes of {} cannot be worn at once", group.name)));
            }
            if s != group.base {
                worn.push(s);
            }
        }
        self.doc.production.worn = worn;
        ok()
    }

    // ---- sizes that go together --------------------------------------------------------------

    fn pair_mut(&mut self, a: &Args<'_>) -> Result<&mut Pair, CommandError> {
        let id = a.need_id("pair")?;
        let found = self.doc.production.pairs.iter_mut().find(|p| p.id == id);
        found.ok_or_else(|| CommandError::not_found("pair of sizes", id))
    }

    fn pair_add(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.production.groups.is_empty() {
            return Err(refused("the garment has no size groups yet"));
        }
        if self.doc.production.pairs.len() >= 1_000 {
            return Err(refused("the garment already has as many pairs of sizes as it can hold"));
        }
        let mut pair = Pair { id: self.doc.new_id(), sizes: Vec::new(), body: None };
        for s in a.ids("sizes", MAX_GROUPS)? {
            let group = self.doc.production.group_of(s).ok_or_else(|| CommandError::not_found("size", s))?;
            pair.sizes.retain(|x| x.0 != group.id);
            pair.sizes.push((group.id, s));
        }
        let id = pair.id;
        self.doc.production.pairs.push(pair);
        Ok(Json::obj().with("pair", id.into()))
    }

    fn pair_update(&mut self, a: &Args<'_>) -> CommandResult {
        let (group, i) = self.size_arg(a)?;
        let pair = self.pair_mut(a)?;
        pair.sizes.retain(|x| x.0 != group.id);
        pair.sizes.push((group.id, group.sizes[i].id));
        ok()
    }

    /// The mannequin a pair of sizes is for: a size of a standard, the one there is now, or none.
    fn pair_set_body(&mut self, a: &Args<'_>) -> CommandResult {
        let av = &self.doc.avatar;
        let body = match (a.text("standard")?, a.text("body_size")?) {
            (Some(standard), Some(size)) => {
                let m = with_size(av, standard, size)?;
                Some(body_size(size.trim(), &m))
            }
            (None, None) if a.flag("current")?.unwrap_or(false) => {
                if av.custom.is_some() {
                    return Err(refused("an imported mannequin cannot be kept with a size"));
                }
                Some(body_size(&format!("{:.0}-{:.0}-{:.0}", av.bust, av.waist, av.hip), av))
            }
            (None, None) => None,
            _ => return Err(CommandError::bad("a size of a standard needs both its names")),
        };
        self.pair_mut(a)?.body = body;
        ok()
    }

    fn pair_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.pair_mut(a)?.id;
        self.doc.production.pairs.retain(|p| p.id != id);
        ok()
    }

    // ---- the sizes of a standard -------------------------------------------------------------

    /// Grades a garment that is still a block as it was drafted: the block is drafted again on the
    /// body of each size of the standard, and each corner moves by the difference. On anything else
    /// body measurements say nothing of how a piece should grow, so it is refused.
    fn grade_from_standard(&mut self, a: &Args<'_>) -> CommandResult {
        let standard = a.text("standard")?.unwrap_or("").to_string();
        let base = a.text("base")?.unwrap_or("").trim().to_string();
        if self.doc.avatar.custom.is_some() {
            return Err(refused("an imported mannequin has one size only: use the built-in one"));
        }
        sizes::find(&standard, &base).map_err(CommandError::bad)?;
        let all = sizes::labels(&standard);
        let labels: Vec<String> = match a.text("sizes")? {
            None => all,
            Some(text) => {
                let asked: Vec<&str> = text.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
                for label in &asked {
                    sizes::find(&standard, label).map_err(CommandError::bad)?;
                }
                // In the order of the standard, with the base among them.
                let wanted = |l: &String| {
                    asked.iter().any(|t| t.eq_ignore_ascii_case(l)) || l.eq_ignore_ascii_case(&base)
                };
                all.into_iter().filter(wanted).collect()
            }
        };
        if labels.len() < 2 || labels.len() > MAX_SIZES {
            return Err(CommandError::bad("choose at least two sizes of the standard"));
        }
        let lm = self.standing_landmarks();
        let (block, pieces) = Block::ALL
            .into_iter()
            .find_map(|b| same_as_drafted(&self.doc, &draft(b, &lm)).map(|pieces| (b, pieces)))
            .ok_or_else(|| {
                refused("only a block as it was drafted on this mannequin can be graded by body measurements: its pieces have been changed, or the mannequin has")
            })?;
        let mut drafts = Vec::new();
        let mut bodies = Vec::new();
        for label in &labels {
            let body = with_size(&self.doc.avatar, &standard, label)?;
            drafts.push(draft(block, &cc_sim::human::build(&body).1));
            bodies.push(body_size(label, &body));
        }
        let middle = labels.iter().position(|l| l.eq_ignore_ascii_case(&base)).unwrap_or(0);
        if self.doc.production.groups.len() >= MAX_GROUPS
            || self.doc.production.pairs.len() + labels.len() > 1_000
        {
            return Err(refused("the garment already has as many size groups as it can hold"));
        }
        let group = self.doc.new_id();
        let made: Vec<Size> = labels
            .iter()
            .map(|l| Size { id: self.doc.new_id(), name: name_or(Some(l), "M"), show: true })
            .collect();
        let base = made[middle].id;
        let name = format!("{} {standard}", self.language.name("Sizes"));
        let sizes = made.clone();
        self.doc.production.groups.push(SizeGroup { id: group, name, show: true, base, edited: base, sizes });
        for (id, k) in pieces {
            let mut g = Graded { pattern: id, group, rules: Vec::new(), notches: Vec::new(), stack: None };
            let piece = self.pattern(id)?;
            for (i, point) in piece.points.iter().enumerate() {
                let mut rule = Rule { point: point.id, moves: Vec::new() };
                for (s, d) in made.iter().zip(&drafts).filter(|(s, _)| s.id != base) {
                    // To a hundredth of a millimetre: no pattern is cut closer.
                    let by = d[k].points[i].p - drafts[middle][k].points[i].p;
                    rule.set(s.id, v2((by.x * 100.0).round() / 100.0, (by.y * 100.0).round() / 100.0));
                }
                g.rules.push(rule);
            }
            self.doc.production.graded.retain(|x| x.pattern != id);
            self.keep_graded(g)?;
        }
        for (s, body) in made.iter().zip(bodies) {
            let id = self.doc.new_id();
            self.doc.production.pairs.push(Pair { id, sizes: vec![(group, s.id)], body: Some(body) });
        }
        Ok(Json::obj()
            .with("group", group.into())
            .with("block", Json::str(block.key()))
            .with("sizes", ids(made.iter().map(|s| s.id))))
    }

    // ---- looking -----------------------------------------------------------------------------

    /// The outlines of every size shown, in each piece's own coordinates, and the lengths of their
    /// edges: what the table draws nested.
    fn grade_nest(&mut self, _a: &Args<'_>) -> CommandResult {
        let p = &self.doc.production;
        let flat =
            |list: &[Vec2]| Json::Arr(list.iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect());
        let mut out = Vec::new();
        for g in &p.graded {
            let (Some(piece), Some(group)) = (self.doc.pattern(g.pattern), p.group(g.group)) else {
                continue;
            };
            let sizes = group.sizes.iter().map(|s| {
                let shape = if s.id == group.base { piece.clone() } else { grade::in_size(piece, g, s.id) };
                let lengths: Vec<Json> = (0..shape.points.len())
                    .map(|i| Json::f32(geom::polyline_length(&shape.edge_polyline(i))))
                    .collect();
                let placed = |list: Vec<Vec2>| match &g.stack {
                    Some(stack) => {
                        let onto = grade::stacked(piece, &shape, stack);
                        list.into_iter().map(onto).collect()
                    }
                    None => list,
                };
                let corners = placed(shape.points.iter().map(|q| q.p).collect());
                Json::obj()
                    .with("size", s.id.into())
                    .with("name", Json::str(&s.name))
                    .with("base", (s.id == group.base).into())
                    .with("shown", (group.show && s.show).into())
                    .with("outline", flat(&placed(shape.outline())))
                    .with("corners", flat(&corners))
                    .with("lengths", Json::Arr(lengths))
                    .with("area", shape.area().into())
            });
            out.push(
                Json::obj()
                    .with("pattern", g.pattern.into())
                    .with("group", g.group.into())
                    .with("sizes", Json::Arr(sizes.collect())),
            );
        }
        Ok(Json::obj().with("pieces", Json::Arr(out)))
    }
}

/// The mannequin with the measurements a standard gives for a size; what it does not give stays.
fn with_size(av: &Avatar, standard: &str, size: &str) -> Result<Avatar, CommandError> {
    let s = sizes::find(standard, size).map_err(CommandError::bad)?;
    Ok(Avatar {
        body: Body::from_key(&s.body).unwrap_or(av.body),
        height: s.height.unwrap_or(av.height),
        bust: s.bust.unwrap_or(av.bust),
        waist: s.waist.unwrap_or(av.waist),
        hip: s.hip.unwrap_or(av.hip),
        inseam: s.inseam.unwrap_or(av.inseam),
        visible: av.visible,
        custom: None,
        figure: av.figure.for_another_size(),
    })
}

fn body_size(label: &str, av: &Avatar) -> BodySize {
    BodySize {
        label: name_or(Some(label), "M"),
        body: av.body,
        height: av.height,
        bust: av.bust,
        waist: av.waist,
        hip: av.hip,
        inseam: av.inseam,
    }
}

/// The pieces of a block on a body.
fn draft(block: Block, lm: &cc_sim::body::Landmarks) -> Vec<Pattern> {
    let mut doc = Document::new();
    blocks::add_block(&mut doc, lm, block, None);
    doc.patterns
}

/// The garment's pieces that are those of a draft, corner by corner, each with its place in it.
fn same_as_drafted(doc: &Document, drafted: &[Pattern]) -> Option<Vec<(Id, usize)>> {
    let same = |p: &Pattern, q: &Pattern| {
        p.points.len() == q.points.len()
            && p.points.iter().zip(&q.points).all(|(a, b)| a.p.distance(b.p) < 1.0)
    };
    let mut out: Vec<(Id, usize)> = Vec::new();
    for (k, d) in drafted.iter().enumerate() {
        let found = doc.patterns.iter().find(|p| same(p, d) && !out.iter().any(|(id, _)| *id == p.id))?;
        out.push((found.id, k));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, Bench};
    use super::*;

    /// A 200 x 300 piece in S, M and L, drawn in M.
    fn graded() -> (Bench, Id, Vec<Id>, Id, Vec<Id>) {
        let mut b = Bench::new();
        let (p, points) = b.piece(200.0, 300.0);
        let made = b.run("size-group.add", &format!(r#"{{"sizes":"S, M, L","base":"M","patterns":[{p}]}}"#));
        let sizes = made.get("sizes").and_then(Json::as_array).unwrap();
        let sizes = sizes.iter().map(|s| s.as_u32().unwrap()).collect();
        (b, p, points, id(&made, "group"), sizes)
    }

    fn width(b: &Bench, p: Id, size: Id) -> (f32, f32) {
        let (lo, hi) = b.doc().in_sizes(&[size]).pattern(p).unwrap().bounds();
        (hi.x - lo.x, hi.y - lo.y)
    }

    #[test]
    fn cells_take_values_sums_and_steps() {
        let (mut b, p, pt, group, s) = graded();
        assert_eq!(width(&b, p, s[2]), (200.0, 300.0));
        let right = format!(r#""pattern":{p},"points":[{},{}]"#, pt[1], pt[2]);
        b.run("grade.set", &format!(r#"{{{right},"sizes":[{}],"axes":"x","value":"10+2"}}"#, s[2]));
        assert_eq!(width(&b, p, s[2]), (212.0, 300.0));
        b.run("grade.set", &format!(r#"{{{right},"sizes":[{},{}],"axes":"x","value":"*2"}}"#, s[0], s[2]));
        assert_eq!((width(&b, p, s[0]).0, width(&b, p, s[2]).0), (200.0, 224.0));
        b.run("grade.set-steps", &format!(r#"{{{right},"x":15}}"#));
        assert_eq!((width(&b, p, s[0]).0, width(&b, p, s[2]).0), (185.0, 215.0));
        // Another size at the end goes on by the same step, and one in the middle goes half way.
        let xl = id(&b.run("size.add", &format!(r#"{{"group":{group},"name":"XL"}}"#)), "size");
        assert_eq!(width(&b, p, xl).0, 230.0);
        let ml = id(&b.run("size.add", &format!(r#"{{"group":{group},"before":{}}}"#, s[2])), "size");
        assert_eq!((width(&b, p, ml).0, b.doc().production.size_name(ml)), (207.5, "1"));
        // A step that changes carries the sizes after it along; a distance does only when asked.
        b.run(
            "grade.set",
            &format!(r#"{{{right},"sizes":[{}],"axes":"x","value":"17.5","as":"offset"}}"#, s[2]),
        );
        assert_eq!((width(&b, p, ml).0, width(&b, p, s[2]).0, width(&b, p, xl).0), (207.5, 225.0, 240.0));
        b.run("grade.set", &format!(r#"{{{right},"sizes":[{}],"axes":"x","value":"20"}}"#, s[2]));
        assert_eq!((width(&b, p, s[2]).0, width(&b, p, xl).0), (220.0, 240.0));
        b.run(
            "grade.set",
            &format!(r#"{{{right},"sizes":[{}],"axes":"x","value":"30","keep_steps":true}}"#, s[2]),
        );
        assert_eq!((width(&b, p, s[2]).0, width(&b, p, xl).0), (230.0, 250.0));
        let base = format!(r#"{{{right},"sizes":[{}],"value":"5"}}"#, s[1]);
        assert!(b.fails("grade.set", &base).contains("base"));
        b.fails("grade.set", &format!(r#"{{{right},"sizes":[{}],"value":"5+"}}"#, s[0]));
        let inside_out = format!(r#"{{{right},"sizes":[{}],"axes":"x","value":"-400"}}"#, s[0]);
        assert!(b.fails("grade.set", &inside_out).contains("size S"));
        // The base size changes and every size keeps its shape.
        b.run("size-group.set-base", &format!(r#"{{"size":{}}}"#, s[2]));
        let (lo, hi) = b.pattern(p).bounds();
        assert_eq!(hi.x - lo.x, 230.0);
        assert_eq!((width(&b, p, s[0]).0, width(&b, p, s[1]).0, width(&b, p, xl).0), (185.0, 200.0, 250.0));
        b.fails("size.delete", &format!(r#"{{"size":{}}}"#, s[2]));
        b.run("size.delete", &format!(r#"{{"size":{xl}}}"#));
        assert!(b.doc().production.graded[0].rules.iter().all(|r| r.at(xl) == Vec2::ZERO));
        b.run("size.update", &format!(r#"{{"size":{},"name":"Large","show":false}}"#, s[2]));
        b.run(
            "size-group.update",
            &format!(r#"{{"group":{group},"name":"Tops","show":false,"edited":{}}}"#, s[0]),
        );
        assert_eq!(b.doc().production.groups[0].name, "Tops");
        b.run("size-group.delete", &format!(r#"{{"group":{group}}}"#));
        assert!(b.doc().production.graded.is_empty());
    }

    #[test]
    fn rules_are_moved_copied_mirrored_and_follow_the_piece() {
        let (mut b, p, pt, group, s) = graded();
        let at = |b: &Bench, i: usize, size: Id| b.doc().in_sizes(&[size]).pattern(p).unwrap().points[i].p;
        let right = format!(r#""pattern":{p},"points":[{}]"#, pt[2]);
        assert!(b.fails("grade.move", &format!(r#"{{{right},"dx":4}}"#)).contains("size to edit"));
        b.run("size-group.update", &format!(r#"{{"group":{group},"edited":{}}}"#, s[2]));
        for _ in 0..2 {
            b.run("grade.move", &format!(r#"{{{right},"dx":4,"dy":1,"gesture":"g"}}"#));
        }
        assert_eq!(at(&b, 2, s[2]), v2(108.0, 152.0));
        let from = format!(r#""from_pattern":{p},"from_point":{}"#, pt[2]);
        b.run("grade.paste", &format!(r#"{{{from},"pattern":{p},"points":[{}],"mirror":"x"}}"#, pt[3]));
        assert_eq!(at(&b, 3, s[2]), v2(-108.0, 152.0));
        b.run("grade.paste", &format!(r#"{{{from},"pattern":{p},"points":[{}],"axes":"x"}}"#, pt[1]));
        assert_eq!(at(&b, 1, s[2]), v2(108.0, -150.0));
        b.run("grade.flip", &format!(r#"{{"pattern":{p},"points":[{}],"axis":"horizontal"}}"#, pt[1]));
        assert_eq!(at(&b, 1, s[2]), v2(92.0, -150.0));
        // A corner without a rule goes along: between what its neighbours do.
        b.run("grade.point", &format!(r#"{{"pattern":{p},"points":[{}],"own_rule":false}}"#, pt[2]));
        let there = at(&b, 2, s[2]);
        // The neighbours move by (-8, 0) and (-8, 2); it is three fifths of the way from one to the other.
        assert!((there - v2(92.0, 151.2)).length() < 1e-3, "{there:?}");
        b.run("grade.point", &format!(r#"{{"pattern":{p},"points":[{}],"own_rule":true}}"#, pt[2]));
        assert!(at(&b, 2, s[2]).distance(there) < 1e-3);
        // Turned over, the piece grows to the other side; a copy has the same sizes.
        let before = width(&b, p, s[2]);
        b.run("pattern.flip", &format!(r#"{{"pattern":{p},"axis":"horizontal"}}"#));
        assert!((width(&b, p, s[2]).0 - before.0).abs() < 1e-3);
        let copy = id(&b.run("pattern.duplicate", &format!(r#"{{"pattern":{p},"mirror":true}}"#)), "pattern");
        assert!((width(&b, copy, s[2]).0 - before.0).abs() < 1e-3);
        // A point put on an edge follows it, and the rules of a point removed go with it.
        b.run("point.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, pt[1]));
        let gone = b.pattern(p).points[0].id;
        b.run("point.delete", &format!(r#"{{"pattern":{p},"point":{gone}}}"#));
        assert!(b.doc().production.graded(p).unwrap().rules.iter().all(|r| r.point != gone));
        b.run("size-group.unassign", &format!(r#"{{"patterns":[{p}]}}"#));
        assert!(b.fails("grade.set-steps", &format!(r#"{{{right},"x":1}}"#)).contains("size group"));
        b.run("size-group.assign", &format!(r#"{{"group":{group},"patterns":[{p}]}}"#));
        assert_eq!(b.doc().production.graded(p).unwrap().rules.len(), b.pattern(p).points.len());
        b.run("pattern.delete", &format!(r#"{{"pattern":{p}}}"#));
        assert!(b.doc().production.graded(p).is_none());
    }

    #[test]
    fn linked_pieces_grow_alike() {
        let (mut b, p, pt, _, s) = graded();
        let twin =
            id(&b.run("pattern.clone-linked", &format!(r#"{{"pattern":{p},"mirror":true}}"#)), "pattern");
        let right = format!(r#"{{"pattern":{p},"points":[{},{}],"x":20,"y":5}}"#, pt[1], pt[2]);
        b.run("grade.set-steps", &right);
        let large = |b: &Bench, id: Id| b.doc().in_sizes(&[s[2]]).pattern(id).unwrap().bounds();
        assert_eq!((large(&b, p).0.x, large(&b, p).1.x), (-100.0, 120.0));
        assert_eq!((large(&b, twin).0.x, large(&b, twin).1.x), (-120.0, 100.0));
        assert_eq!(large(&b, twin).1.y, large(&b, p).1.y);
    }

    #[test]
    fn lines_inside_grow_with_the_piece_and_cutting_it_keeps_the_sizes() {
        let (mut b, p, pt, _, s) = graded();
        let top = format!(r#""pattern":{p},"points":[{},{}]"#, pt[2], pt[3]);
        b.run("grade.set-steps", &format!(r#"{{{top},"y":40}}"#));
        let made = b.run("line.add", &format!(r#"{{"pattern":{p},"points":[[-100,75],[100,75]]}}"#));
        let line = id(&made, "line");
        let large = |b: &Bench, id: Id| b.doc().in_sizes(&[s[2]]).pattern(id).unwrap().clone();
        // Three quarters of the way up, it goes up three quarters of what the top does.
        let l = &large(&b, p).inner[0];
        assert!((l.points[0].p - v2(-100.0, 105.0)).length() < 0.02, "{:?}", l.points[0].p);
        // A tape up the right side, which the cut parts in two.
        let side = format!(
            r#"{{"taken":"along","patterns":[{p},{p}],"points":[{0},{0}],"at":[[0.8,0],[1,0]]}}"#,
            pt[1]
        );
        b.run("pom.add", &side);
        let cut = b.run("line.cut", &format!(r#"{{"line":{line}}}"#));
        let other = id(&cut, "other");
        let (one, two) = (large(&b, p), large(&b, other));
        let height = |q: &Pattern| q.bounds().1.y - q.bounds().0.y;
        assert!((height(&one) + height(&two) - 340.0).abs() < 0.05, "{} and {}", height(&one), height(&two));
        assert!((height(&one).max(height(&two)) - 255.0).abs() < 0.05);
        let pom = &b.doc().production.poms[0];
        assert!(pom.runs[0].iter().all(|a| a.pattern == pom.runs[0][0].pattern));
        assert!((b.doc().flat_measure(pom, b.doc()) - 60.0).abs() < 0.05);
        // A copy keeps its sizes too.
        let copy = id(&b.run("pattern.duplicate", &format!(r#"{{"pattern":{other}}}"#)), "pattern");
        assert!((height(&large(&b, copy)) - height(&two)).abs() < 0.01);
    }

    #[test]
    fn notches_keep_their_share_their_distance_or_one_of_their_own() {
        let (mut b, p, pt, _, s) = graded();
        // The right side grows by 40 at its top in L.
        let top = format!(r#""pattern":{p},"points":[{},{}]"#, pt[2], pt[3]);
        b.run("grade.set-steps", &format!(r#"{{{top},"y":40}}"#));
        b.run("notch.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.5}}"#, pt[1]));
        let notch = b.pattern(p).cutting.notches[0].id;
        let up = |b: &Bench, size: Id| {
            let q = b.doc().in_sizes(&[size]);
            let q = q.pattern(p).unwrap();
            geom::point_at(&q.edge_polyline(1), q.cutting.notches[0].at).y + 150.0
        };
        assert!((up(&b, s[2]) - 170.0).abs() < 0.01);
        b.run("grade.notch", &format!(r#"{{"notch":{notch},"mode":"fixed"}}"#));
        assert!((up(&b, s[2]) - 150.0).abs() < 0.01 && (up(&b, s[0]) - 150.0).abs() < 0.01);
        b.fails("grade.notch", &format!(r#"{{"notch":{notch},"size":{},"distance":12}}"#, s[2]));
        b.run(
            "grade.notch",
            &format!(r#"{{"notch":{notch},"mode":"fixed-start","size":{},"distance":12}}"#, s[2]),
        );
        assert!((up(&b, s[2]) - 162.0).abs() < 0.01, "{}", up(&b, s[2]));
        b.run("grade.notch", &format!(r#"{{"notch":{notch},"reverse":true}}"#));
        assert!((up(&b, s[2]) - 138.0).abs() < 0.01);
        b.fails("grade.notch", &format!(r#"{{"notch":{notch},"size":{},"distance":12}}"#, s[1]));
        b.run("notch.delete", &format!(r#"{{"notch":{notch}}}"#));
        assert!(b.doc().production.graded[0].notches.is_empty());
    }

    #[test]
    fn nested_sizes_are_lined_up_and_measured() {
        let (mut b, p, pt, _, s) = graded();
        let right = format!(r#""pattern":{p},"points":[{},{}]"#, pt[1], pt[2]);
        b.run("grade.set-steps", &format!(r#"{{{right},"x":20}}"#));
        let corner = |b: &mut Bench, size: usize, i: usize| {
            let nest = b.run("grade.nest", "{}");
            let sizes =
                nest.get("pieces").and_then(Json::as_array).unwrap()[0].get("sizes").cloned().unwrap();
            let c = sizes.as_array().unwrap()[size].get("corners").cloned().unwrap();
            let c = c.as_array().unwrap();
            v2(c[2 * i].as_f32().unwrap(), c[2 * i + 1].as_f32().unwrap())
        };
        assert_eq!(corner(&mut b, 2, 1).x, 120.0);
        b.run("grade.stack", &format!(r#"{{"pattern":{p},"on":"point","point":{},"axes":"x"}}"#, pt[1]));
        assert_eq!((corner(&mut b, 2, 1).x, corner(&mut b, 2, 0).x), (100.0, -120.0));
        b.run("grade.stack", &format!(r#"{{"pattern":{p},"on":"center"}}"#));
        assert_eq!((corner(&mut b, 2, 1).x, corner(&mut b, 2, 0).x), (110.0, -110.0));
        // On a line that leans, the sizes turn until the line is one.
        b.run(
            "grade.set",
            &format!(r#"{{"pattern":{p},"points":[{}],"sizes":[{}],"value":"30"}}"#, pt[2], s[2]),
        );
        b.run("grade.stack", &format!(r#"{{"pattern":{p},"on":"segment","point":{}}}"#, pt[1]));
        assert!(
            (corner(&mut b, 2, 2).x - 100.0).abs() < 1e-3
                && (corner(&mut b, 2, 1) - v2(100.0, -150.0)).length() < 1e-3
        );
        // Looking does not change the sizes themselves.
        assert_eq!(b.doc().in_sizes(&[s[2]]).pattern(p).unwrap().points[1].p, v2(120.0, -150.0));
        b.fails("grade.stack", &format!(r#"{{"pattern":{p},"on":"point"}}"#));
        b.run("grade.stack", &format!(r#"{{"pattern":{p}}}"#));
        assert_eq!(corner(&mut b, 2, 1).x, 120.0);
        let nest = b.run("grade.nest", "{}");
        let size = nest.get("pieces").and_then(Json::as_array).unwrap()[0].get("sizes").cloned().unwrap();
        let first = size.as_array().unwrap()[0].get("lengths").and_then(Json::as_array).unwrap()[0].as_f32();
        assert_eq!(first, Some(180.0));
    }

    #[test]
    fn the_garment_is_made_in_the_size_worn() {
        let mut b = Bench::new();
        b.run("sim.settings", r#"{"particle_distance":40}"#);
        b.run("avatar.size", r#"{"standard":"en-13402-women","size":"88"}"#);
        b.run("block.add", r#"{"block":"skirt"}"#);
        let made =
            b.run("grade.from-standard", r#"{"standard":"en-13402-women","base":"88","sizes":"80, 96"}"#);
        assert_eq!(made.get("block").and_then(Json::as_str), Some("skirt"));
        let sizes: Vec<Id> =
            made.get("sizes").and_then(Json::as_array).unwrap().iter().map(|s| s.as_u32().unwrap()).collect();
        assert_eq!((sizes.len(), b.doc().production.pairs.len()), (3, 3));
        let front = b.doc().patterns[0].id;
        let (small, large) = (width(&b, front, sizes[0]).0, width(&b, front, sizes[2]).0);
        // The hip of 96 is 80 mm more than that of 88: the front takes about half of it.
        let (lo, hi) = b.pattern(front).bounds();
        let grown = large - (hi.x - lo.x);
        assert!((30.0..52.0).contains(&grown) && small < hi.x - lo.x, "{grown}");
        let span = |b: &mut Bench| {
            b.0.ensure_cloth().unwrap();
            let c = b.0.cloth().unwrap();
            let piece = &c.pieces[0];
            let flat = &c.flat[piece.first_point as usize..(piece.first_point + piece.point_count) as usize];
            let (lo, hi) = geom::bounds(flat);
            hi.x - lo.x
        };
        let drawn = span(&mut b);
        let pair = b.doc().production.pairs[2].id;
        b.run("grade.wear", &format!(r#"{{"pair":{pair}}}"#));
        assert!(b.0.cloth().is_none(), "another size is another cloth");
        assert!((span(&mut b) - large).abs() < 0.5 && (drawn - large).abs() > 20.0);
        assert_eq!((b.doc().avatar.bust, b.doc().avatar.hip), (960.0, 1040.0));
        b.run("sim.drape", r#"{"max_frames":200}"#);
        // The pieces on the table are still those drawn, and saving keeps how the size hangs.
        assert_eq!(b.pattern(front).bounds(), (lo, hi));
        let text = b.0.project_text();
        let mut again = Session::new();
        again.load(&text).unwrap();
        assert!(again.cloth().is_some_and(|c| c.time > 0.0));
        b.run("grade.wear", "{}");
        assert!((span(&mut b) - drawn).abs() < 0.5);
        b.fails("grade.wear", &format!(r#"{{"sizes":[{},{}]}}"#, sizes[0], sizes[2]));
        // A piece that was changed is not the block any more.
        let point = b.pattern(front).points[0].id;
        b.run("point.move", &format!(r#"{{"pattern":{front},"point":{point},"dx":-30}}"#));
        let again = b.fails("grade.from-standard", r#"{"standard":"en-13402-women","base":"88"}"#);
        assert!(again.contains("as it was drafted"), "{again}");
    }

    #[test]
    fn sizes_of_two_groups_go_together() {
        let (mut b, p, _, group, s) = graded();
        let (q, _) = b.piece(100.0, 100.0);
        let other =
            b.run("size-group.add", &format!(r#"{{"name":"Skirts","sizes":"1,2","patterns":[{q}]}}"#));
        let two = other.get("sizes").and_then(Json::as_array).unwrap()[1].as_u32().unwrap();
        let pair = id(&b.run("size-pair.add", &format!(r#"{{"sizes":[{}]}}"#, s[2])), "pair");
        assert_eq!(b.doc().production.pairs[0].sizes.len(), 2);
        b.run("size-pair.update", &format!(r#"{{"pair":{pair},"size":{two}}}"#));
        b.run(
            "size-pair.set-body",
            &format!(r#"{{"pair":{pair},"standard":"en-13402-women","body_size":"96"}}"#),
        );
        b.run("grade.wear", &format!(r#"{{"pair":{pair}}}"#));
        assert_eq!((b.doc().production.worn.clone(), b.doc().avatar.bust), (vec![s[2], two], 960.0));
        b.fails(
            "size-pair.set-body",
            &format!(r#"{{"pair":{pair},"standard":"en-13402-women","body_size":"7"}}"#),
        );
        b.run("size-pair.set-body", &format!(r#"{{"pair":{pair},"current":true}}"#));
        b.run("size-pair.set-body", &format!(r#"{{"pair":{pair}}}"#));
        assert_eq!(b.doc().production.pairs[0].body, None);
        b.run("size-group.delete", &format!(r#"{{"group":{group}}}"#));
        assert_eq!(
            (b.doc().production.worn.clone(), b.doc().production.pairs[0].sizes.len()),
            (vec![two], 1)
        );
        b.run("size-pair.delete", &format!(r#"{{"pair":{pair}}}"#));
        assert_eq!(num(&Json::obj().with("w", 200.0.into()), "w"), width(&b, p, s[2]).0);
    }
}
