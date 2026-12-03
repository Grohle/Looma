//! Points of measure: tapes laid on the flat pieces, what they read in every size and on the draped
//! garment, what they should read, and sums on them.

use super::{csv, ok, refused, text_file, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::formula;
use cc_core::doc::{limits, Document, Id};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2, Vec3};
use cc_core::production::{name_or, Anchor, Folder, Pom, Spot, Taken, MAX_POMS};
use cc_sim::cloth::Cloth;

pub const TAKEN: &[&str] = Taken::KEYS;

/// A size a table has a column for; 0 when the garment has none.
struct Column {
    size: Id,
    name: String,
    shown: Document,
}

impl Session {
    pub(super) fn edit_measures(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pom.add" => self.pom_add(a),
            "pom.trace" => self.pom_trace(a),
            "pom.add-formula" => self.pom_add_formula(a),
            "pom.update" => self.pom_update(a),
            "pom.set-point" => self.pom_set_point(a),
            "pom.add-point" => self.pom_add_point(a),
            "pom.reverse" => self.pom_reverse(a),
            "pom.want" => self.pom_want(a),
            "pom.move" => self.pom_move(a),
            "pom.delete" => self.pom_delete(a),
            "pom.add-folder" => self.pom_add_folder(a),
            "pom.rename-folder" => self.pom_rename_folder(a),
            "pom.delete-folder" => self.pom_delete_folder(a),
            _ => return None,
        })
    }

    pub(super) fn query_measures(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pom.table" => Ok(self.pom_table()),
            "pom.calculate" => self.pom_calculate(a),
            "export.measures" => text_file(self.measures_csv(), "csv"),
            _ => return None,
        })
    }

    // ---- laying tapes ------------------------------------------------------------------------

    /// The places a command names: on an edge (its start point, and how far along in `at`), or
    /// anywhere on the piece (no point, and the place itself in `at`).
    fn anchors(&self, a: &Args<'_>) -> Result<Vec<Anchor>, CommandError> {
        let patterns = a.ids("patterns", 200)?;
        let (points, at) = (a.ids("points", 200)?, a.points("at", 200)?.unwrap_or_default());
        if patterns.is_empty() || points.len() != patterns.len() || at.len() != patterns.len() {
            return Err(CommandError::bad(
                "each place needs its piece, its edge (0 for none) and where it is",
            ));
        }
        patterns.iter().zip(&points).zip(&at).map(|((&p, &e), &at)| self.anchor(p, e, at)).collect()
    }

    fn anchor(&self, pattern: Id, point: Id, at: Vec2) -> Result<Anchor, CommandError> {
        let piece = self.pattern(pattern)?;
        if point == 0 {
            if !geom::point_in_polygon(at, &piece.outline())
                && geom::distance_to_polygon(at, &piece.outline()) > 0.5
            {
                return Err(refused(format!("that place is not on {}", piece.name)));
            }
            return Ok(Anchor { pattern, at: Spot::Free(at) });
        }
        piece.edge_slot(point).ok_or_else(|| CommandError::not_found("point", point))?;
        if !(0.0..=1.0).contains(&at.x) {
            return Err(CommandError::bad("a place on an edge is a share of its length, from 0 to 1"));
        }
        Ok(Anchor { pattern, at: Spot::Edge { point, at: at.x } })
    }

    fn add_pom(
        &mut self,
        a: &Args<'_>,
        taken: Taken,
        runs: Vec<Vec<Anchor>>,
        formula: &str,
    ) -> CommandResult {
        if self.doc.production.poms.len() >= MAX_POMS {
            return Err(refused("the garment already has as many measures as it can hold"));
        }
        let folder = a.id("folder")?.unwrap_or(0);
        self.folder_known(folder)?;
        let id = self.doc.new_id();
        let name = format!("{} {}", self.language.name("Measure"), self.doc.production.poms.len() + 1);
        self.doc.production.poms.push(Pom {
            id,
            name: name_or(a.text("name")?, &name),
            folder,
            taken,
            runs,
            counted: true,
            on_cloth: true,
            plus: 0.0,
            minus: 0.0,
            wanted: Vec::new(),
            formula: formula.to_string(),
            listed: true,
        });
        Ok(Json::obj().with("pom", id.into()))
    }

    fn pom_add(&mut self, a: &Args<'_>) -> CommandResult {
        let run = self.anchors(a)?;
        if run.len() < 2 {
            return Err(CommandError::bad("a measure needs at least two places"));
        }
        if !run.windows(2).any(|w| w[0].pattern == w[1].pattern) {
            return Err(refused(
                "two places of one piece must follow each other: what lies between pieces is not measured",
            ));
        }
        let taken = a.choice("taken")?.and_then(Taken::from_key).unwrap_or_default();
        check_taken(taken, std::slice::from_ref(&run))?;
        self.add_pom(a, taken, vec![run], "")
    }

    /// Whole edges, one tape each, added up.
    fn pom_trace(&mut self, a: &Args<'_>) -> CommandResult {
        let (patterns, points) = (a.ids("patterns", 200)?, a.ids("points", 200)?);
        if patterns.is_empty() || patterns.len() != points.len() {
            return Err(CommandError::bad("each edge needs its piece and its start point"));
        }
        let mut runs = Vec::new();
        for (&pattern, &point) in patterns.iter().zip(&points) {
            if point == 0 {
                return Err(CommandError::bad("each edge needs its start point"));
            }
            let run =
                vec![self.anchor(pattern, point, v2(0.0, 0.0))?, self.anchor(pattern, point, v2(1.0, 0.0))?];
            if !runs.contains(&run) {
                runs.push(run);
            }
        }
        self.add_pom(a, Taken::Along, runs, "")
    }

    fn pom_add_formula(&mut self, a: &Args<'_>) -> CommandResult {
        let text: String = a.text("formula")?.unwrap_or("").trim().chars().take(400).collect();
        // It must come out now; what it names may go later, and then it says so.
        let shown = self.doc.clone();
        self.formula_value(&text, &shown, 0).map_err(CommandError::bad)?;
        let listed = a.flag("listed")?.unwrap_or(true);
        let made = self.add_pom(a, Taken::Straight, Vec::new(), &text)?;
        if let Some(p) = self.doc.production.poms.last_mut() {
            p.listed = listed;
        }
        Ok(made)
    }

    fn pom_mut(&mut self, a: &Args<'_>) -> Result<&mut Pom, CommandError> {
        let id = a.need_id("pom")?;
        let found = self.doc.production.poms.iter_mut().find(|p| p.id == id);
        found.ok_or_else(|| CommandError::not_found("measure", id))
    }

    fn pom_update(&mut self, a: &Args<'_>) -> CommandResult {
        let name = a.text("name")?;
        let taken = a.choice("taken")?.and_then(Taken::from_key);
        let flags = (a.flag("counted")?, a.flag("on_cloth")?, a.flag("listed")?);
        let (plus, minus) = (a.number("plus", 0.0, 1000.0)?, a.number("minus", 0.0, 1000.0)?);
        let pom = self.pom_mut(a)?;
        if let Some(taken) = taken {
            check_taken(taken, &pom.runs)?;
            pom.taken = taken;
        }
        pom.name = name_or(name, &pom.name);
        pom.counted = flags.0.unwrap_or(pom.counted);
        pom.on_cloth = flags.1.unwrap_or(pom.on_cloth);
        pom.listed = flags.2.unwrap_or(pom.listed);
        pom.plus = plus.unwrap_or(pom.plus);
        pom.minus = minus.unwrap_or(pom.minus);
        ok()
    }

    /// The place of a tape a command names: which tape, and which of its places, counted from 0.
    fn place_arg(&self, a: &Args<'_>) -> Result<(usize, usize), CommandError> {
        let run = a.integer("run", 0, 499)?.unwrap_or(0) as usize;
        Ok((run, a.integer("index", 0, 199)?.unwrap_or(0) as usize))
    }

    fn pom_set_point(&mut self, a: &Args<'_>) -> CommandResult {
        let (run, index) = self.place_arg(a)?;
        let c = limits::COORD;
        let at = v2(a.need_number("x", -c, c)?, a.number("y", -c, c)?.unwrap_or(0.0));
        let place = self.anchor(a.need_id("pattern")?, a.id("point")?.unwrap_or(0), at)?;
        let pom = self.pom_mut(a)?;
        let slot = pom.runs.get_mut(run).and_then(|r| r.get_mut(index));
        *slot.ok_or_else(|| CommandError::bad("the measure has no such place"))? = place;
        check_taken(pom.taken, &pom.runs.clone()).and_then(|()| {
            if pom.runs.iter().flatten().count() > 1 {
                ok()
            } else {
                Err(refused("no tape is left"))
            }
        })
    }

    fn pom_add_point(&mut self, a: &Args<'_>) -> CommandResult {
        let (run, index) = self.place_arg(a)?;
        let c = limits::COORD;
        let at = v2(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?);
        let pom = self.pom_mut(a)?;
        if pom.taken != Taken::Straight {
            return Err(refused("only a tape that goes from point to point takes more points"));
        }
        let ends = pom.runs.get(run).and_then(|r| Some((r.get(index)?.pattern, r.get(index + 1)?.pattern)));
        let (p, q) = ends.ok_or_else(|| CommandError::bad("the measure has no such stretch"))?;
        if p != q {
            return Err(refused("between two pieces there is nothing to measure"));
        }
        if pom.runs[run].len() >= 200 {
            return Err(refused("the tape already has as many points as it can hold"));
        }
        let place = self.anchor(p, 0, at)?;
        self.pom_mut(a)?.runs[run].insert(index + 1, place);
        ok()
    }

    /// Measures the rest of the outline instead, from the same two places.
    fn pom_reverse(&mut self, a: &Args<'_>) -> CommandResult {
        let pom = self.pom_mut(a)?;
        if pom.taken != Taken::Along {
            return Err(refused("only a measure along the outline has a direction"));
        }
        pom.runs.iter_mut().for_each(|r| r.reverse());
        pom.runs.reverse();
        ok()
    }

    /// What it should measure in a size.
    fn pom_want(&mut self, a: &Args<'_>) -> CommandResult {
        let size = a.id("size")?.unwrap_or(0);
        if size == 0 && !self.doc.production.groups.is_empty() {
            return Err(CommandError::bad("the garment has sizes: say which one"));
        }
        if size != 0 && self.doc.production.group_of(size).is_none() {
            return Err(CommandError::not_found("size", size));
        }
        let value = a.number("value", 0.0, 100_000.0)?;
        let pom = self.pom_mut(a)?;
        pom.wanted.retain(|w| w.0 != size);
        pom.wanted.extend(value.map(|v| (size, v)));
        ok()
    }

    // ---- folders -----------------------------------------------------------------------------

    fn folder_known(&self, id: Id) -> Result<(), CommandError> {
        if id == 0 || self.doc.production.folders.iter().any(|f| f.id == id) {
            Ok(())
        } else {
            Err(CommandError::not_found("folder", id))
        }
    }

    fn pom_move(&mut self, a: &Args<'_>) -> CommandResult {
        let folder = a.id("folder")?.unwrap_or(0);
        self.folder_known(folder)?;
        for id in a.ids("poms", MAX_POMS)? {
            let found = self.doc.production.poms.iter_mut().find(|p| p.id == id);
            found.ok_or_else(|| CommandError::not_found("measure", id))?.folder = folder;
        }
        ok()
    }

    fn pom_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.pom_mut(a)?.id;
        self.doc.production.poms.retain(|p| p.id != id);
        ok()
    }

    fn pom_add_folder(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.production.folders.len() >= 500 {
            return Err(refused("the garment already has as many folders as it can hold"));
        }
        let id = self.doc.new_id();
        let name = format!("{} {}", self.language.name("Folder"), self.doc.production.folders.len() + 1);
        self.doc.production.folders.push(Folder { id, name: name_or(a.text("name")?, &name) });
        Ok(Json::obj().with("folder", id.into()))
    }

    fn pom_rename_folder(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("folder")?;
        let found = self.doc.production.folders.iter_mut().find(|f| f.id == id);
        let folder = found.ok_or_else(|| CommandError::not_found("folder", id))?;
        folder.name = name_or(a.text("name")?, &folder.name);
        ok()
    }

    /// The measures in it move out of it, unless they are to go with it.
    fn pom_delete_folder(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("folder")?;
        self.folder_known(id)?;
        self.doc.production.folders.retain(|f| f.id != id);
        if a.flag("with_measures")?.unwrap_or(false) {
            self.doc.production.poms.retain(|p| p.folder != id);
        }
        ok()
    }

    // ---- reading -----------------------------------------------------------------------------

    fn columns(&self) -> Vec<Column> {
        let sizes = self.doc.production.groups.iter().flat_map(|g| &g.sizes);
        let out: Vec<Column> = sizes
            .map(|s| Column { size: s.id, name: s.name.clone(), shown: self.doc.in_sizes(&[s.id]) })
            .collect();
        if out.is_empty() {
            return vec![Column { size: 0, name: String::new(), shown: self.doc.clone() }];
        }
        out
    }

    fn formula_value(&self, text: &str, shown: &Document, depth: usize) -> Result<f64, String> {
        let value = |id: Id| {
            let pom = self.doc.production.poms.iter().find(|p| p.id == id)?;
            // A sum may name another one, but not itself for ever.
            if pom.formula.is_empty() {
                Some(self.doc.flat_measure(pom, shown) as f64)
            } else if depth < 8 {
                self.formula_value(&pom.formula, shown, depth + 1).ok()
            } else {
                None
            }
        };
        formula::eval(text, &value)
    }

    /// What a measure reads on the flat pieces; nothing when its sum does not come out.
    fn pom_value(&self, pom: &Pom, shown: &Document) -> Option<f32> {
        if pom.formula.is_empty() {
            Some(self.doc.flat_measure(pom, shown))
        } else {
            self.formula_value(&pom.formula, shown, 0).ok().map(|v| v as f32)
        }
    }

    /// What the tape reads on the garment as it hangs, in the size it is made in.
    fn pom_on_garment(&self, pom: &Pom) -> Option<f32> {
        let cloth = self.cloth.as_ref().filter(|c| c.time > 0.0)?;
        let tapes = self.doc.tape(pom, &self.doc.as_worn());
        if tapes.is_empty() {
            return None;
        }
        let mut total = 0.0;
        for (pattern, line) in tapes {
            let pieces = if pom.on_cloth {
                (geom::polyline_length(&line) / 6.0).ceil().clamp(1.0, 2000.0)
            } else {
                1.0
            };
            let along: Vec<Vec2> = if pom.on_cloth {
                geom::resample(&line, pieces as usize)
            } else {
                vec![line[0], line[line.len() - 1]]
            };
            let placed: Option<Vec<Vec3>> = along.iter().map(|&p| on_cloth(cloth, pattern, p)).collect();
            total += placed?.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
        }
        Some(total)
    }

    fn pom_table(&self) -> Json {
        let p = &self.doc.production;
        let columns = self.columns();
        let number = |v: Option<f32>| v.map_or(Json::Null, Json::f32);
        let rows: Vec<Json> = p
            .poms
            .iter()
            .map(|m| {
                let values: Vec<Option<f32>> = columns.iter().map(|c| self.pom_value(m, &c.shown)).collect();
                let wanted = |size: Id| m.wanted.iter().find(|w| w.0 == size).map(|w| w.1);
                let verdicts = columns.iter().zip(&values).map(|(c, v)| match (v, wanted(c.size)) {
                    (Some(v), Some(w)) => Json::Bool(within(*v, w, m)),
                    _ => Json::Null,
                });
                let tapes = self.doc.tape(m, &self.doc);
                // Across and up, when that is how it is taken.
                let parts = tapes.iter().fold(Vec2::ZERO, |sum, (_, l)| {
                    let d = l[l.len() - 1] - l[0];
                    sum + v2(d.x.abs(), d.y.abs())
                });
                let lines = tapes.iter().map(|(pattern, line)| {
                    let flat = line.iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]);
                    Json::obj().with("pattern", (*pattern).into()).with("line", Json::Arr(flat.collect()))
                });
                // Where the hand takes hold of the tape: every place it goes by, on its piece.
                let mut places = Vec::new();
                for (run, list) in m.runs.iter().enumerate() {
                    for (index, anchor) in list.iter().enumerate() {
                        let at = self.doc.pattern(anchor.pattern).and_then(|p| self.doc.spot(anchor, p));
                        let Some(at) = at else { continue };
                        let next = list.get(index + 1).is_some_and(|b| b.pattern == anchor.pattern);
                        places.push(
                            Json::obj()
                                .with("run", run.into())
                                .with("index", index.into())
                                .with("pattern", anchor.pattern.into())
                                .with("at", Json::Arr(vec![Json::f32(at.x), Json::f32(at.y)]))
                                .with("joined", next.into()),
                        );
                    }
                }
                let mut o = Json::obj()
                    .with("id", m.id.into())
                    .with("places", Json::Arr(places))
                    .with("values", Json::Arr(values.iter().map(|v| number(*v)).collect()))
                    .with("wanted", Json::Arr(columns.iter().map(|c| number(wanted(c.size))).collect()))
                    .with("right", Json::Arr(verdicts.collect()))
                    .with("garment", number(self.pom_on_garment(m)))
                    .with("lines", Json::Arr(lines.collect()));
                if m.taken == Taken::Xy {
                    o.set("x", parts.x.into());
                    o.set("y", parts.y.into());
                }
                o
            })
            .collect();
        let total = |folder: Id| {
            let of = |c: &Column| {
                let counted = p.poms.iter().filter(|m| m.folder == folder && m.counted && m.listed);
                Json::f32(counted.filter_map(|m| self.pom_value(m, &c.shown)).sum())
            };
            Json::obj()
                .with("folder", folder.into())
                .with("values", Json::Arr(columns.iter().map(of).collect()))
        };
        let totals = std::iter::once(0).chain(p.folders.iter().map(|f| f.id)).map(total);
        let heads = columns
            .iter()
            .map(|c| Json::obj().with("size", c.size.into()).with("name", Json::str(&c.name)))
            .collect();
        Json::obj()
            .with("columns", Json::Arr(heads))
            .with("rows", Json::Arr(rows))
            .with("totals", Json::Arr(totals.collect()))
    }

    fn pom_calculate(&mut self, a: &Args<'_>) -> CommandResult {
        let text = a.text("formula")?.unwrap_or("");
        let mut values = Vec::new();
        for c in self.columns() {
            let v = self.formula_value(text, &c.shown, 0).map_err(CommandError::bad)?;
            values.push(
                Json::obj()
                    .with("size", c.size.into())
                    .with("name", Json::str(&c.name))
                    .with("value", Json::num(v)),
            );
        }
        Ok(Json::obj().with("values", Json::Arr(values)))
    }

    /// One row per measure: what it reads and what it should, size by size, in millimetres.
    fn measures_csv(&self) -> String {
        let p = &self.doc.production;
        let columns = self.columns();
        let mut out = "folder,name,minus_mm,plus_mm".to_string();
        for c in &columns {
            let of = if c.size == 0 { String::new() } else { format!(" {}", c.name) };
            for what in ["measured_mm", "wanted_mm", "within"] {
                out.push(',');
                out.push_str(&csv(&format!("{what}{of}")));
            }
        }
        out.push_str(",on_garment_mm\r\n");
        let number = |v: Option<f32>| v.map_or(String::new(), |v| format!("{v:.1}"));
        for m in p.poms.iter().filter(|m| m.listed) {
            let folder = p.folders.iter().find(|f| f.id == m.folder).map_or("", |f| f.name.as_str());
            out.push_str(&format!("{},{},{:.1},{:.1}", csv(folder), csv(&m.name), m.minus, m.plus));
            for c in &columns {
                let value = self.pom_value(m, &c.shown);
                let wanted = m.wanted.iter().find(|w| w.0 == c.size).map(|w| w.1);
                let verdict = match (value, wanted) {
                    (Some(v), Some(w)) if within(v, w, m) => "yes",
                    (Some(_), Some(_)) => "no",
                    _ => "",
                };
                out.push_str(&format!(",{},{},{verdict}", number(value), number(wanted)));
            }
            out.push_str(&format!(",{}\r\n", number(self.pom_on_garment(m))));
        }
        out
    }
}

/// Along the outline means between places on it.
fn check_taken(taken: Taken, runs: &[Vec<Anchor>]) -> Result<(), CommandError> {
    let on_edge = |a: &Anchor| matches!(a.at, Spot::Edge { .. });
    if taken == Taken::Along && !runs.iter().flatten().all(on_edge) {
        return Err(refused("a measure along the outline starts and ends on it"));
    }
    Ok(())
}

/// Read to a tenth of a millimetre, as the tables show it.
fn within(value: f32, wanted: f32, m: &Pom) -> bool {
    let off = ((value - wanted) * 10.0).round() / 10.0;
    off >= -m.minus && off <= m.plus
}

/// Where a place of a piece is on the cloth, in the triangle of the mesh it falls in.
fn on_cloth(cloth: &Cloth, pattern: Id, at: Vec2) -> Option<Vec3> {
    let piece = cloth.pieces.iter().find(|p| p.pattern == pattern)?;
    let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
    let mut best: Option<(f32, [u32; 3], [f32; 3])> = None;
    for t in &cloth.triangles[range] {
        let [a, b, c] = t.map(|i| cloth.flat[i as usize]);
        let area = (b - a).cross(c - a);
        if area.abs() < 1e-6 {
            continue;
        }
        let w = [(b - at).cross(c - at) / area, (c - at).cross(a - at) / area, (a - at).cross(b - at) / area];
        let inside = w[0].min(w[1]).min(w[2]);
        if best.is_none_or(|x| inside > x.0) {
            best = Some((inside, *t, w));
        }
        if inside >= 0.0 {
            break;
        }
    }
    let (_, t, w) = best?;
    // On a curved edge the mesh cuts corners: a place just outside it takes the nearest triangle.
    let w = w.map(|x| x.max(0.0));
    let sum = w[0] + w[1] + w[2];
    Some(t.iter().zip(w).fold(Vec3::ZERO, |p, (&i, w)| p + cloth.point_mm(i) * (w / sum)))
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, text, Bench};
    use super::*;

    fn rows(b: &mut Bench) -> Vec<Json> {
        b.run("pom.table", "{}").get("rows").and_then(Json::as_array).unwrap().to_vec()
    }

    fn values(row: &Json, key: &str) -> Vec<f32> {
        row.get(key).and_then(Json::as_array).unwrap().iter().map(|v| v.as_f32().unwrap_or(-1.0)).collect()
    }

    #[test]
    fn tapes_read_straight_along_and_in_every_size() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(300.0, 400.0);
        let (q, qt) = b.piece(100.0, 50.0);
        let g = b.run("size-group.add", &format!(r#"{{"sizes":"S,M","base":"S","patterns":[{p}]}}"#));
        let m = g.get("sizes").and_then(Json::as_array).unwrap()[1].as_u32().unwrap();
        b.run("grade.set-steps", &format!(r#"{{"pattern":{p},"points":[{},{}],"x":30}}"#, pt[1], pt[2]));
        // From corner to corner, by way of the middle: 250 and 250, and wider in M.
        let diagonal = format!(
            r#"{{"name":"Diagonal","patterns":[{p},{p}],"points":[{},{}],"at":[[0,0],[0,0]]}}"#,
            pt[0], pt[2]
        );
        let d = id(&b.run("pom.add", &diagonal), "pom");
        assert_eq!(values(&rows(&mut b)[0], "values"), [500.0, 330f32.hypot(400.0)]);
        b.run("pom.add-point", &format!(r#"{{"pom":{d},"x":0,"y":-200}}"#));
        assert!((values(&rows(&mut b)[0], "values")[0] - (150.0 + 150f32.hypot(400.0))).abs() < 0.01);
        b.run("pom.set-point", &format!(r#"{{"pom":{d},"index":1,"pattern":{p},"x":150,"y":-200}}"#));
        assert!((values(&rows(&mut b)[0], "values")[0] - 700.0).abs() < 0.01);
        b.fails("pom.set-point", &format!(r#"{{"pom":{d},"index":1,"pattern":{p},"x":500,"y":0}}"#));
        // Along the outline, the way it runs and then the other way round.
        let along = format!(
            r#"{{"taken":"along","patterns":[{p},{p}],"points":[{},{}],"at":[[0.5,0],[0.25,0]]}}"#,
            pt[0], pt[1]
        );
        let l = id(&b.run("pom.add", &along), "pom");
        assert_eq!(values(&rows(&mut b)[1], "values")[0], 250.0);
        b.run("pom.reverse", &format!(r#"{{"pom":{l}}}"#));
        assert_eq!(values(&rows(&mut b)[1], "values")[0], 1150.0);
        b.fails("pom.add-point", &format!(r#"{{"pom":{l},"x":0,"y":0}}"#));
        b.fails("pom.reverse", &format!(r#"{{"pom":{d}}}"#));
        b.run("pom.update", &format!(r#"{{"pom":{l},"taken":"xy"}}"#));
        let xy = &rows(&mut b)[1];
        assert_eq!((num(xy, "x"), num(xy, "y")), (150.0, 100.0));
        // Edges of two pieces, added up; a step from one piece to another is not measured.
        let trace = format!(r#"{{"patterns":[{p},{q}],"points":[{},{}]}}"#, pt[1], qt[0]);
        b.run("pom.trace", &trace);
        assert_eq!(values(&rows(&mut b)[2], "values")[0], 500.0);
        let across = format!(
            r#"{{"patterns":[{p},{p},{q},{q}],"points":[{0},{1},{2},{3}],"at":[[0,0],[0,0],[0,0],[0,0]]}}"#,
            pt[0], pt[1], qt[1], qt[2]
        );
        let two = id(&b.run("pom.add", &across), "pom");
        assert_eq!(values(&rows(&mut b)[3], "values")[0], 350.0);
        b.fails("pom.add-point", &format!(r#"{{"pom":{two},"index":1,"x":0,"y":0}}"#));
        b.fails("pom.add", &format!(r#"{{"patterns":[{p},{q}],"points":[0,0],"at":[[0,0],[0,0]]}}"#));
        b.fails(
            "pom.add",
            &format!(r#"{{"taken":"along","patterns":[{p},{p}],"points":[0,0],"at":[[0,0],[9,9]]}}"#),
        );
        // A point put on the edge leaves the tape where it was, and turning the piece over too.
        b.run("pom.update", &format!(r#"{{"pom":{l},"taken":"along"}}"#));
        let before = values(&rows(&mut b)[1], "values")[0];
        b.run("point.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.3}}"#, pt[0]));
        b.run("pattern.flip", &format!(r#"{{"pattern":{p},"axis":"horizontal"}}"#));
        assert!((values(&rows(&mut b)[1], "values")[0] - before).abs() < 0.01);
        assert!((values(&rows(&mut b)[0], "values")[1] - (330.0 + 400.0)).abs() < 35.0);
        b.run("pattern.delete", &format!(r#"{{"pattern":{q}}}"#));
        assert_eq!(b.doc().production.poms.len(), 2);
        assert_eq!(b.doc().production.size_name(m), "M");
    }

    #[test]
    fn wanted_measures_have_a_tolerance_and_go_to_a_table() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(300.0, 400.0);
        let folder = id(&b.run("pom.add-folder", r#"{"name":"=Body"}"#), "folder");
        let w = id(
            &b.run(
                "pom.trace",
                &format!(
                    r#"{{"name":"Hem, \"front\"","folder":{folder},"patterns":[{p}],"points":[{}]}}"#,
                    pt[0]
                ),
            ),
            "pom",
        );
        let h = id(
            &b.run("pom.trace", &format!(r#"{{"name":"Side","patterns":[{p}],"points":[{}]}}"#, pt[1])),
            "pom",
        );
        b.run("pom.want", &format!(r#"{{"pom":{w},"value":304}}"#));
        b.run("pom.update", &format!(r#"{{"pom":{w},"minus":3,"plus":5}}"#));
        let right = |b: &mut Bench| rows(b)[0].get("right").and_then(Json::as_array).unwrap()[0].clone();
        assert_eq!(right(&mut b), Json::Bool(false));
        b.run("pom.update", &format!(r#"{{"pom":{w},"minus":4}}"#));
        assert_eq!(right(&mut b), Json::Bool(true));
        let sum = b.run("pom.add-formula", &format!(r##"{{"name":"Sum","formula":"2 * #{w} + #{h} / 4"}}"##));
        assert_eq!(values(&rows(&mut b)[2], "values"), [700.0]);
        let note = id(
            &b.run(
                "pom.add-formula",
                &format!(r##"{{"formula":"#{} - 1","listed":false}}"##, id(&sum, "pom")),
            ),
            "pom",
        );
        assert_eq!(values(&rows(&mut b)[3], "values"), [699.0]);
        let said = b.run("pom.calculate", &format!(r##"{{"formula":"(#{w} + 10) / 2"}}"##));
        assert_eq!(num(&said.get("values").and_then(Json::as_array).unwrap()[0], "value"), 155.0);
        b.fails("pom.add-formula", r##"{"formula":"#999 + 1"}"##);
        let out = b.run("export.measures", "{}");
        let lines: Vec<&str> = text(&out, "text").lines().collect();
        assert_eq!(
            lines[0],
            "folder,name,minus_mm,plus_mm,\"measured_mm\",\"wanted_mm\",\"within\",on_garment_mm"
        );
        // A cell that starts like a formula is kept as text, and quotes are doubled.
        assert_eq!(lines[1], "\"'=Body\",\"Hem, \"\"front\"\"\",4.0,5.0,300.0,304.0,yes,");
        assert_eq!(lines.len(), 4, "a note in the notepad is not listed");
        b.run("pom.update", &format!(r#"{{"pom":{note},"listed":true}}"#));
        // Totals by folder; a measure left out does not count.
        let total = |b: &mut Bench, k: usize| {
            values(&b.run("pom.table", "{}").get("totals").and_then(Json::as_array).unwrap()[k], "values")[0]
        };
        assert_eq!(total(&mut b, 1), 300.0);
        b.run("pom.move", &format!(r#"{{"poms":[{h}],"folder":{folder}}}"#));
        assert_eq!(total(&mut b, 1), 700.0);
        b.run("pom.update", &format!(r#"{{"pom":{h},"counted":false}}"#));
        assert_eq!(total(&mut b, 1), 300.0);
        b.run("pom.rename-folder", &format!(r#"{{"folder":{folder},"name":"Body"}}"#));
        b.run("pom.delete-folder", &format!(r#"{{"folder":{folder}}}"#));
        assert!(b.doc().production.poms.iter().all(|m| m.folder == 0) && b.doc().production.poms.len() == 4);
        b.run("pom.delete", &format!(r#"{{"pom":{w}}}"#));
        // The sum names something that is gone: it has no value, and says so by having none.
        assert_eq!(values(&rows(&mut b)[1], "values"), [-1.0]);
    }

    #[test]
    fn the_tape_is_also_read_on_the_draped_garment() {
        let mut b = Bench::new();
        b.run("sim.settings", r#"{"particle_distance":30}"#);
        b.run("block.add", r#"{"block":"skirt"}"#);
        let front = b.doc().patterns[0].clone();
        // The hem: straight in the pattern, curved round the legs on the body.
        let hem = (0..front.points.len()).find(|&i| front.points[i].p.y == front.bounds().0.y).unwrap();
        let made = b.run(
            "pom.trace",
            &format!(r#"{{"patterns":[{}],"points":[{}]}}"#, front.id, front.points[hem].id),
        );
        assert!(rows(&mut b)[0].get("garment").unwrap().is_null());
        b.run("sim.drape", r#"{"max_frames":240}"#);
        let flat = values(&rows(&mut b)[0], "values")[0];
        let worn = num(&rows(&mut b)[0], "garment");
        assert!((worn / flat - 1.0).abs() < 0.06, "{worn} on the garment, {flat} flat");
        b.run("pom.update", &format!(r#"{{"pom":{},"on_cloth":false}}"#, id(&made, "pom")));
        let straight = num(&rows(&mut b)[0], "garment");
        assert!(straight < worn * 0.97, "{straight} straight across, {worn} on the cloth");
    }
}
