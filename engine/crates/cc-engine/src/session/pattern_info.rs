//! What a pattern piece carries besides its outline: annotations, notches with their shape and
//! placement, production symbols, and the corner style of a seam allowance. The wedge notches cut
//! into an outline can be flattened into a straight edge with a notch, and rebuilt from it.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, AllowanceCorner, Id, Notch, NotchShape, Pattern, Symbol, SymbolLine};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

/// The place of a note in the document: its pattern and its position there.
fn note_slot(doc: &cc_core::doc::Document, id: Id) -> Option<(usize, usize)> {
    doc.patterns
        .iter()
        .enumerate()
        .find_map(|(i, p)| p.cutting.notes.iter().position(|n| n.id == id).map(|j| (i, j)))
}

/// The place of a symbol in the document: its pattern and its position there.
fn symbol_slot(doc: &cc_core::doc::Document, id: Id) -> Option<(usize, usize)> {
    doc.patterns
        .iter()
        .enumerate()
        .find_map(|(i, p)| p.cutting.symbols.iter().position(|s| s.id == id).map(|j| (i, j)))
}

impl Session {
    pub(super) fn edit_pattern_info(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "note.duplicate" => self.note_duplicate(a),
            "note.move" => self.note_move(a),
            "notch.add-at-point" => self.notch_at_point(a),
            "notch.add-point" => self.notch_add_point(a),
            "notch.flat-auto" => self.notch_flat_auto(a),
            "notch.flat-selected" => self.notch_flat_selected(a),
            "notch.restore-wedge" => self.notch_restore_wedge(a),
            "symbol.add" => self.symbol_add(a),
            "symbol.update" => self.symbol_update(a),
            "symbol.delete" => self.symbol_delete(a),
            "allowance.set" => self.allowance_set(a),
            _ => return None,
        })
    }

    pub(super) fn query_pattern_info(&self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "notch.pick" => self.notch_pick(a),
            "symbol.pick" => self.symbol_pick(a),
            _ => return None,
        })
    }

    // ---- annotations -------------------------------------------------------------------------

    fn note_duplicate(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("note")?;
        let (pi, ni) = note_slot(&self.doc, id).ok_or_else(|| CommandError::not_found("note", id))?;
        let c = limits::COORD;
        let x = a.number("x", -c, c)?;
        let y = a.number("y", -c, c)?;
        let mut note = self.doc.patterns[pi].cutting.notes[ni].clone();
        note.at = match (x, y) {
            (None, None) => note.at + v2(10.0, -10.0),
            (x, y) => v2(x.unwrap_or(note.at.x), y.unwrap_or(note.at.y)),
        };
        if note.at.x.abs() > c || note.at.y.abs() > c {
            return Err(refused("the copy would lie beyond the pattern's own coordinates"));
        }
        let new_id = self.doc.new_id();
        note.id = new_id;
        self.doc.patterns[pi].cutting.notes.push(note);
        Ok(Json::obj().with("note", new_id.into()))
    }

    fn note_move(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("note")?;
        let dx = a.need_number("dx", -limits::COORD, limits::COORD)?;
        let dy = a.need_number("dy", -limits::COORD, limits::COORD)?;
        let (pi, ni) = note_slot(&self.doc, id).ok_or_else(|| CommandError::not_found("note", id))?;
        let at = self.doc.patterns[pi].cutting.notes[ni].at + v2(dx, dy);
        if at.x.abs() > limits::COORD || at.y.abs() > limits::COORD {
            return Err(refused("the note would lie beyond the pattern's own coordinates"));
        }
        self.doc.patterns[pi].cutting.notes[ni].at = at;
        Ok(Json::obj().with("at", Json::Arr(vec![at.x.into(), at.y.into()])))
    }

    // ---- notches -----------------------------------------------------------------------------

    fn notch_at_point(&mut self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let point = a.need_id("point")?;
        let shape = a.choice("shape")?.and_then(NotchShape::from_key).unwrap_or(NotchShape::Slit);
        let length = a.number("length", 0.5, 100.0)?.unwrap_or(5.0);
        let id = self.doc.new_id();
        let p = self.pattern_mut(pid)?;
        p.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?;
        if p.cutting.notches.len() >= limits::MAX_POINTS {
            return Err(refused("the piece already has as many notches as it can hold"));
        }
        p.cutting.notches.push(Notch::new(id, point, 0.0, shape, length));
        Ok(Json::obj().with("notch", id.into()))
    }

    fn notch_add_point(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("notch")?;
        let (pid, point, at) = self
            .doc
            .patterns
            .iter()
            .find_map(|p| p.cutting.notches.iter().find(|n| n.id == id).map(|n| (p.id, n.point, n.at)))
            .ok_or_else(|| CommandError::not_found("notch", id))?;
        if at <= 0.001 || at >= 0.999 {
            return Err(refused("the notch is at a corner: there is no room for a point beside it"));
        }
        let made = self.split_edge(cc_core::doc::EdgeRef { pattern: pid, point }, at)?;
        Ok(Json::obj().with("point", made.into()).with("notch", id.into()))
    }

    fn notch_pick(&self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let x = a.need_number("x", -limits::COORD, limits::COORD)?;
        let y = a.need_number("y", -limits::COORD, limits::COORD)?;
        let reach = a.number("reach", 0.1, 200.0)?.unwrap_or(6.0);
        let p = self.pattern(pid)?;
        let q = v2(x, y);
        let mut best: Option<(f32, Id)> = None;
        for n in &p.cutting.notches {
            let Some(i) = p.point_index(n.point) else { continue };
            let at = geom::point_at(&p.edge_polyline(i), n.at);
            let d = at.distance(q);
            if d <= reach && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, n.id));
            }
        }
        Ok(match best {
            Some((_, id)) => Json::obj().with("notch", id.into()),
            None => Json::Null,
        })
    }

    /// The outline points of a run that looks like a wedge cut into the piece: a short chord, a
    /// short path out and back, and every interior point inside the chord's side.
    fn wedge_run(p: &Pattern, start: usize, len: usize) -> Option<Vec<Vec2>> {
        let n = p.points.len();
        let end = start.checked_add(len)?;
        if start == 0 || end >= n {
            return None;
        }
        let a = p.points[start - 1].p;
        let b = p.points[end].p;
        let chord = a.distance(b);
        if !(2.0..=20.0).contains(&chord) {
            return None;
        }
        let interior: Vec<Vec2> = (start..end).map(|k| p.points[k].p).collect();
        let mut path = a.distance(interior[0]);
        for pair in interior.windows(2) {
            path += pair[0].distance(pair[1]);
        }
        path += interior[interior.len() - 1].distance(b);
        if path > 2.5 * chord {
            return None;
        }
        let d = b - a;
        let mut deepest = 0.0f32;
        for q in &interior {
            if d.x * (q.y - a.y) - d.y * (q.x - a.x) <= 0.05 {
                return None;
            }
            deepest = deepest.max(geom::distance_to_polyline(*q, &[a, b]).0);
        }
        (0.5..=10.0).contains(&deepest).then_some(interior)
    }

    /// Removes the points of a run and puts a straight edge with a standard notch in their place,
    /// keeping the removed outline on the notch so it can be rebuilt.
    fn flatten_run(&mut self, pid: Id, start: usize, len: usize) -> Result<(Id, usize), CommandError> {
        let id = self.doc.next_id;
        self.doc.next_id += 1;
        let p = self.pattern_mut(pid)?;
        let n = p.points.len();
        if n < 4 || start == 0 || len == 0 || start + len >= n {
            return Err(refused("a wedge needs points between two others of the outline"));
        }
        let wedge: Vec<Vec2> = (start..start + len).map(|k| p.points[k].p).collect();
        let on = p.points[start - 1].id;
        p.points.drain(start..start + len);
        p.cutting.notches.push(Notch { wedge, ..Notch::new(id, on, 0.5, NotchShape::Slit, 5.0) });
        Ok((id, len))
    }

    fn notch_flat_auto(&mut self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        self.pattern(pid)?;
        let mut made = Vec::new();
        let mut i = 1usize;
        loop {
            let p = self.pattern(pid)?;
            if i + 1 >= p.points.len() {
                break;
            }
            let mut found = None;
            for len in 1..=3 {
                if i + len >= p.points.len() {
                    break;
                }
                if let Some(wedge) = Self::wedge_run(p, i, len) {
                    found = Some((len, wedge));
                    break;
                }
            }
            match found {
                Some((len, _)) => {
                    let (notch, _) = self.flatten_run(pid, i, len)?;
                    made.push(Json::from(notch));
                }
                None => i += 1,
            }
        }
        self.check_pattern(pid)?;
        Ok(Json::obj().with("notches", Json::Arr(made)))
    }

    fn notch_flat_selected(&mut self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let ids = a.ids("points", limits::MAX_POINTS)?;
        if ids.is_empty() {
            return Err(CommandError::bad("choose at least one point between two others"));
        }
        let p = self.pattern(pid)?;
        let mut at = Vec::new();
        for id in &ids {
            at.push(p.point_index(*id).ok_or_else(|| CommandError::not_found("point", *id))?);
        }
        at.sort_unstable();
        at.dedup();
        if at[0] == 0 || *at.last().expect("not empty") + 1 >= p.points.len() {
            return Err(refused("a wedge lies between two points of the outline, not at its first or last"));
        }
        if at.windows(2).any(|w| w[1] != w[0] + 1) {
            return Err(refused("the points of one wedge follow each other on the outline"));
        }
        let (start, len) = (at[0], at.len());
        if p.points.len() - len < 3 {
            return Err(refused("that would leave fewer than three points on the outline"));
        }
        let (notch, _) = self.flatten_run(pid, start, len)?;
        self.check_pattern(pid)?;
        Ok(Json::obj().with("notch", notch.into()).with("pointsRemoved", len.into()))
    }

    fn notch_restore_wedge(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("notch")?;
        let (pid, point, wedge) = self
            .doc
            .patterns
            .iter()
            .find_map(|p| {
                p.cutting.notches.iter().find(|n| n.id == id).map(|n| (p.id, n.point, n.wedge.clone()))
            })
            .ok_or_else(|| CommandError::not_found("notch", id))?;
        if wedge.is_empty() {
            return Err(refused("this notch was not made by flattening a wedge"));
        }
        let first = {
            let p = self.pattern(pid)?;
            p.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?
        };
        let mut ids = Vec::with_capacity(wedge.len());
        for _ in &wedge {
            ids.push(self.doc.new_id());
        }
        let p = self.pattern_mut(pid)?;
        if p.points.len() + wedge.len() > limits::MAX_POINTS {
            return Err(refused("the outline already has as many points as it can hold"));
        }
        let points: Vec<cc_core::doc::Point> = wedge
            .iter()
            .zip(ids.iter())
            .map(|(&p, &id)| cc_core::doc::Point { id, p, curve: Vec::new(), bezier: false })
            .collect();
        p.points.splice(first + 1..first + 1, points);
        p.cutting.notches.retain(|n| n.id != id);
        self.check_pattern(pid)?;
        Ok(Json::obj().with("points", wedge.len().into()))
    }

    // ---- pattern symbols ---------------------------------------------------------------------

    fn symbol_add(&mut self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let point = a.need_id("point")?;
        let at = a.number("at", 0.0, 1.0)?.unwrap_or(0.5);
        let line = a.choice("line")?.and_then(SymbolLine::from_key).unwrap_or(SymbolLine::PlaceOnFold);
        let name = a.text("name")?.map(|t| t.chars().take(120).collect::<String>()).unwrap_or_default();
        let flip = a.flag("flip")?.unwrap_or(false);
        let id = self.doc.new_id();
        let p = self.pattern_mut(pid)?;
        p.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?;
        if p.cutting.symbols.len() >= limits::MAX_POINTS {
            return Err(refused("the piece already has as many symbols as it can hold"));
        }
        p.cutting.symbols.push(Symbol { id, point, at, line, name, flip });
        Ok(Json::obj().with("symbol", id.into()))
    }

    fn symbol_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("symbol")?;
        let at = a.number("at", 0.0, 1.0)?;
        let line = a.choice("line")?.and_then(SymbolLine::from_key);
        let name = a.text("name")?.map(|t| t.chars().take(120).collect::<String>());
        let flip = a.flag("flip")?;
        let (pi, si) = symbol_slot(&self.doc, id).ok_or_else(|| CommandError::not_found("symbol", id))?;
        let s = &mut self.doc.patterns[pi].cutting.symbols[si];
        s.at = at.unwrap_or(s.at);
        s.line = line.unwrap_or(s.line);
        s.flip = flip.unwrap_or(s.flip);
        if let Some(name) = name {
            s.name = name;
        }
        Ok(Json::obj())
    }

    fn symbol_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("symbol")?;
        let (pi, _) = symbol_slot(&self.doc, id).ok_or_else(|| CommandError::not_found("symbol", id))?;
        self.doc.patterns[pi].cutting.symbols.retain(|s| s.id != id);
        Ok(Json::obj())
    }

    fn symbol_pick(&self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let x = a.need_number("x", -limits::COORD, limits::COORD)?;
        let y = a.need_number("y", -limits::COORD, limits::COORD)?;
        let reach = a.number("reach", 0.1, 200.0)?.unwrap_or(8.0);
        let p = self.pattern(pid)?;
        let q = v2(x, y);
        let mut best: Option<(f32, Id)> = None;
        for s in &p.cutting.symbols {
            let Some(i) = p.point_index(s.point) else { continue };
            let at = geom::point_at(&p.edge_polyline(i), s.at);
            let d = at.distance(q);
            if d <= reach && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, s.id));
            }
        }
        Ok(match best {
            Some((_, id)) => Json::obj().with("symbol", id.into()),
            None => Json::Null,
        })
    }

    // ---- seam allowances ---------------------------------------------------------------------

    fn allowance_set(&mut self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let only = a.id("point")?;
        let width = a.number("width", 0.0, 200.0)?;
        let corner = a.choice("corner")?.and_then(AllowanceCorner::from_key);
        if width.is_none() && corner.is_none() {
            return Err(CommandError::bad("give a width, a corner, or both"));
        }
        let p = self.pattern_mut(pid)?;
        if let Some(point) = only {
            p.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?;
        }
        let edges: Vec<Id> =
            p.points.iter().map(|q| q.id).filter(|id| only.is_none_or(|o| o == *id)).collect();
        let mut changed = 0usize;
        for edge in edges {
            let found = p.cutting.allowances.iter().position(|x| x.point == edge);
            match (found, width) {
                (_, Some(0.0)) => {
                    if found.is_some() {
                        p.cutting.allowances.retain(|x| x.point != edge);
                        changed += 1;
                    }
                }
                (Some(i), Some(w)) => {
                    p.cutting.allowances[i].width = w;
                    if let Some(c) = corner {
                        p.cutting.allowances[i].corner = c;
                    }
                    changed += 1;
                }
                (Some(i), None) => {
                    if let Some(c) = corner {
                        p.cutting.allowances[i].corner = c;
                        changed += 1;
                    }
                }
                (None, Some(w)) if w > 0.0 => {
                    p.cutting.allowances.push(cc_core::doc::Allowance {
                        point: edge,
                        width: w,
                        corner: corner.unwrap_or(AllowanceCorner::Extension),
                    });
                    changed += 1;
                }
                (None, _) => {
                    return Err(refused("that edge has no seam allowance to give a corner to"));
                }
            }
        }
        Ok(Json::obj().with("changed", changed.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::doc::{NotchDirection, NotchPlacement};

    struct Table(Session);

    impl Table {
        fn new() -> Table {
            let mut s = Session::new();
            s.body_cell = 30.0;
            Table(s)
        }

        fn run(&mut self, id: &str, args: &str) -> Json {
            let args = Json::parse(args).unwrap();
            let out = self.0.execute(id, &args).unwrap_or_else(|e| panic!("{id} {args:?}: {e}"));
            let text = self.0.project_text();
            assert_eq!(&cc_core::project::read(&text).unwrap(), self.0.doc(), "after {id}");
            out
        }

        fn fails(&mut self, id: &str, args: &str) {
            let before = self.0.doc().clone();
            assert!(self.0.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} should fail");
            assert_eq!(self.0.doc(), &before, "{id} failed and left something");
        }

        /// A rectangle; its id and its points: bottom left, bottom right, top right, top left.
        fn piece(&mut self, w: f32, h: f32) -> (Id, Vec<Id>) {
            self.run("pattern.add-rectangle", &format!(r#"{{"width":{w},"height":{h},"x":0,"y":0}}"#));
            let p = self.0.doc().patterns.last().unwrap();
            (p.id, p.points.iter().map(|q| q.id).collect())
        }

        fn at(&self, id: Id) -> &cc_core::doc::Pattern {
            self.0.doc().pattern(id).unwrap()
        }
    }

    #[test]
    fn annotations_are_copied_and_moved_on_the_piece() {
        let mut t = Table::new();
        let (a, _) = t.piece(200.0, 100.0);
        let made =
            t.run("note.add", &format!(r#"{{"pattern":{a},"text":"Cut two","x":20,"y":30,"angle":15}}"#));
        let note = made.get("note").and_then(Json::as_u32).unwrap();
        let copy = t.run("note.duplicate", &format!(r#"{{"note":{note}}}"#));
        let copy = copy.get("note").and_then(Json::as_u32).unwrap();
        assert_ne!(copy, note);
        let p = t.at(a);
        assert_eq!(p.cutting.notes.len(), 2);
        assert_eq!((p.cutting.notes[1].text.as_str(), p.cutting.notes[1].angle), ("Cut two", 15.0));
        assert_eq!(p.cutting.notes[1].at, v2(30.0, 20.0));
        t.run("note.move", &format!(r#"{{"note":{copy},"dx":-10,"dy":5}}"#));
        assert_eq!(t.at(a).cutting.notes[1].at, v2(20.0, 25.0));
        t.run("note.duplicate", &format!(r#"{{"note":{note},"x":-40,"y":12}}"#));
        assert_eq!(t.at(a).cutting.notes[2].at, v2(-40.0, 12.0));
        t.fails("note.move", &format!(r#"{{"note":{copy},"dx":20000,"dy":0}}"#));
        t.fails("note.duplicate", r#"{"note":9999}"#);
    }

    #[test]
    fn a_notch_can_be_put_on_a_point_and_given_a_point() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 100.0);
        let made = t.run("notch.add-at-point", &format!(r#"{{"pattern":{a},"point":{}}}"#, pa[1]));
        let notch = made.get("notch").and_then(Json::as_u32).unwrap();
        let p = t.at(a);
        assert_eq!((p.cutting.notches[0].point, p.cutting.notches[0].at), (pa[1], 0.0));
        // The point goes in where the notch is, some way along the same edge.
        t.run("notch.update", &format!(r#"{{"notch":{notch},"at":0.4}}"#));
        let made = t.run("notch.add-point", &format!(r#"{{"notch":{notch}}}"#));
        let point = made.get("point").and_then(Json::as_u32).unwrap();
        let p = t.at(a);
        assert_eq!(p.points.len(), 5);
        let n = &p.cutting.notches[0];
        assert_eq!((n.point, n.at), (point, 0.0));
        let i = p.point_index(point).unwrap();
        assert!((p.points[i].p.y - -10.0).abs() < 0.01 && p.points[i].p.x == 100.0, "{:?}", p.points[i].p);
        t.fails("notch.add-point", &format!(r#"{{"notch":{notch}}}"#));
    }

    #[test]
    fn notches_keep_their_shape_side_and_place_in_the_allowance() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 100.0);
        let made = t.run("notch.add-at-point", &format!(r#"{{"pattern":{a},"point":{}}}"#, pa[0]));
        let notch = made.get("notch").and_then(Json::as_u32).unwrap();
        t.run(
            "notch.update",
            &format!(
                r#"{{"notch":{notch},"at":0.3,"shape":"tee","length":7,"angle":12,"name":"CF","flip":true,"direction":"second","placement":"allowance-perpendicular"}}"#
            ),
        );
        let n = &t.at(a).cutting.notches[0];
        assert_eq!((n.shape, n.length, n.angle), (NotchShape::Tee, 7.0, 12.0));
        assert_eq!(
            (n.name.as_str(), n.flip, n.direction, n.placement),
            ("CF", true, NotchDirection::Second, NotchPlacement::AllowancePerpendicular)
        );
        t.run("notch.update", &format!(r#"{{"notch":{notch},"direction":"center"}}"#));
        assert_eq!(t.at(a).cutting.notches[0].direction, NotchDirection::Center);
        t.fails("notch.update", &format!(r#"{{"notch":{notch},"placement":"nowhere"}}"#));
    }

    #[test]
    fn a_wedge_cut_is_flattened_and_built_again() {
        let mut t = Table::new();
        // An outline with a small V cut into its bottom edge.
        let made = t.run(
            "pattern.add-polygon",
            r#"{"points":[[0,0],[80,0],[90,6],[100,0],[200,0],[200,100],[0,100]]}"#,
        );
        let a = made.get("pattern").and_then(Json::as_u32).unwrap();
        let before = t.at(a).area();
        let out = t.run("notch.flat-auto", &format!(r#"{{"pattern":{a}}}"#));
        let notches: Vec<u32> =
            out.get("notches").and_then(Json::as_array).unwrap().iter().filter_map(Json::as_u32).collect();
        assert_eq!(notches.len(), 1);
        let p = t.at(a);
        assert_eq!(p.points.len(), 6, "the V's point is gone");
        assert!((p.area() - (before + 60.0)).abs() < 1.0, "{} against {before}", p.area());
        let n = &p.cutting.notches[0];
        assert_eq!(n.wedge.len(), 1);
        assert_eq!(n.at, 0.5);
        // The straight edge it left is the 20 mm chord, with its notch at the middle.
        let i = p.point_index(n.point).unwrap();
        assert!((geom::polyline_length(&p.edge_polyline(i)) - 20.0).abs() < 0.01);
        t.run("notch.restore-wedge", &format!(r#"{{"notch":{}}}"#, n.id));
        let p = t.at(a);
        assert_eq!(p.points.len(), 7);
        assert!(p.cutting.notches.is_empty());
        assert!((p.area() - before).abs() < 1.0);
        t.fails("notch.restore-wedge", r#"{"notch":9999}"#);
    }

    #[test]
    fn selected_wedge_points_are_flattened_together() {
        let mut t = Table::new();
        let made = t.run(
            "pattern.add-polygon",
            r#"{"points":[[0,0],[60,0],[70,6],[80,6],[90,0],[200,0],[200,100],[0,100]]}"#,
        );
        let a = made.get("pattern").and_then(Json::as_u32).unwrap();
        let p = t.at(a);
        let ids: Vec<Id> = p.points.iter().map(|q| q.id).collect();
        let chosen = format!(r#"[{},{}]"#, ids[2], ids[3]);
        let out = t.run("notch.flat-selected", &format!(r#"{{"pattern":{a},"points":{chosen}}}"#));
        assert_eq!(out.get("pointsRemoved").and_then(Json::as_u32), Some(2));
        let p = t.at(a);
        assert_eq!(p.points.len(), 6);
        assert_eq!(p.cutting.notches[0].wedge.len(), 2);
        t.fails("notch.flat-selected", &format!(r#"{{"pattern":{a},"points":[{}]}}"#, ids[0]));
        t.fails("notch.flat-selected", &format!(r#"{{"pattern":{a},"points":[]}}"#));
    }

    #[test]
    fn symbols_mark_an_edge_and_take_their_properties() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 100.0);
        let made = t.run(
            "symbol.add",
            &format!(
                r#"{{"pattern":{a},"point":{},"at":0.25,"line":"place-on-fold","name":"Fold line"}}"#,
                pa[0]
            ),
        );
        let symbol = made.get("symbol").and_then(Json::as_u32).unwrap();
        let s = &t.at(a).cutting.symbols[0];
        assert_eq!(
            (s.point, s.at, s.line, s.name.as_str()),
            (pa[0], 0.25, SymbolLine::PlaceOnFold, "Fold line")
        );
        t.run(
            "symbol.update",
            &format!(r#"{{"symbol":{symbol},"line":"grain","name":"Grain","at":0.6,"flip":true}}"#),
        );
        let s = &t.at(a).cutting.symbols[0];
        assert_eq!((s.at, s.line, s.name.as_str(), s.flip), (0.6, SymbolLine::Grain, "Grain", true));
        t.run("symbol.delete", &format!(r#"{{"symbol":{symbol}}}"#));
        assert!(t.at(a).cutting.symbols.is_empty());
        t.fails("symbol.delete", &format!(r#"{{"symbol":{symbol}}}"#));
    }

    #[test]
    fn a_seam_allowance_can_turn_a_corner_squarely() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 100.0);
        t.run("edge.set-allowance", &format!(r#"{{"pattern":{a},"width":10}}"#));
        let extended = t.at(a).cut_line();
        assert!((geom::signed_area(&extended) - 220.0 * 120.0).abs() < 0.5);
        let out = t.run(
            "allowance.set",
            &format!(r#"{{"pattern":{a},"point":{},"corner":"perpendicular"}}"#, pa[1]),
        );
        assert_eq!(out.get("changed").and_then(Json::as_u32), Some(1));
        let square = t.at(a).cut_line();
        assert!(square.len() > extended.len(), "the corner steps instead of mitring");
        assert!((geom::signed_area(&square) - 220.0 * 120.0).abs() < 60.0);
        // Putting the allowance back gives the mitred line again.
        t.run("allowance.set", &format!(r#"{{"pattern":{a},"point":{},"corner":"extension"}}"#, pa[1]));
        assert_eq!(t.at(a).cut_line(), extended);
        t.fails("allowance.set", &format!(r#"{{"pattern":{a},"point":9999,"corner":"perpendicular"}}"#));
        t.fails("allowance.set", &format!(r#"{{"pattern":{a}}}"#));
    }

    #[test]
    fn the_pick_commands_find_a_notch_and_a_symbol() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 100.0);
        let made = t.run("notch.add-at-point", &format!(r#"{{"pattern":{a},"point":{}}}"#, pa[0]));
        let notch = made.get("notch").and_then(Json::as_u32).unwrap();
        let out = t.run("notch.pick", &format!(r#"{{"pattern":{a},"x":-100,"y":-50,"reach":2}}"#));
        assert_eq!(out.get("notch").and_then(Json::as_u32), Some(notch));
        let out = t.run("notch.pick", &format!(r#"{{"pattern":{a},"x":0,"y":-50,"reach":2}}"#));
        assert_eq!(out, Json::Null);
        let made = t.run("symbol.add", &format!(r#"{{"pattern":{a},"point":{},"at":0.5}}"#, pa[0]));
        let symbol = made.get("symbol").and_then(Json::as_u32).unwrap();
        let out = t.run("symbol.pick", &format!(r#"{{"pattern":{a},"x":0,"y":-50,"reach":2}}"#));
        assert_eq!(out.get("symbol").and_then(Json::as_u32), Some(symbol));
    }
}
