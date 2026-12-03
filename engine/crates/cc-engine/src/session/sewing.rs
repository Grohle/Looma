//! Commands on seams and tacks beyond sewing one whole edge to another.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, EdgeRef, Id, Seam, Tack, TackEnd};
use cc_core::json::Json;
use cc_core::math::v2;

/// The shortest stretch that can be sewn, as a share of its edge.
pub(super) const SHORTEST: f32 = 0.005;

type Stretch = (EdgeRef, [f32; 2]);

impl Session {
    /// A stretch of an edge from a command's arguments: shares of the edge, the whole by default.
    pub(super) fn span(a: &Args<'_>, from: &str, to: &str) -> Result<[f32; 2], CommandError> {
        let (from, to) = (a.number(from, 0.0, 1.0)?.unwrap_or(0.0), a.number(to, 0.0, 1.0)?.unwrap_or(1.0));
        let span = [from.min(to), from.max(to)];
        if span[1] - span[0] < SHORTEST {
            return Err(CommandError::refused("the stretch is too short to sew"));
        }
        Ok(span)
    }

    pub(super) fn known_edge(&self, e: EdgeRef) -> Result<(), CommandError> {
        let p = self.pattern(e.pattern)?;
        p.edge_slot(e.point).ok_or_else(|| CommandError::not_found("point", e.point))?;
        if p.inner.iter().any(|l| l.guide && l.points.iter().any(|q| q.id == e.point)) {
            return Err(CommandError::refused("a guide is only drawn: make it a line to sew to it"));
        }
        Ok(())
    }

    /// Refuses a seam between two stretches already sewn to each other, or a stretch sewn to itself.
    pub(super) fn add_seam(&mut self, seam: Seam) -> Result<Id, CommandError> {
        for (e, _) in seam.sides() {
            self.known_edge(e)?;
        }
        // A stretch may be sewn to more than one other (a third layer, the folds of a pleat), but two
        // stretches are sewn to each other once.
        let [x, y] = seam.sides();
        let twice = |s: &&Seam| (s.uses(x.0, x.1) && s.uses(y.0, y.1)) && x.0 != y.0;
        if let Some(other) = self.doc.seams.iter().find(twice) {
            return Err(CommandError::refused(format!(
                "these two stretches are sewn to each other already (seam {})",
                other.id
            )));
        }
        if seam.a == seam.b && seam.span_a[0] < seam.span_b[1] && seam.span_b[0] < seam.span_a[1] {
            return Err(CommandError::refused("a stretch of an edge cannot be sewn to itself"));
        }
        let id = seam.id;
        self.doc.seams.push(seam);
        Ok(id)
    }

    pub(super) fn stretches(&self, a: &Args<'_>, side: &str) -> Result<Vec<Stretch>, CommandError> {
        let patterns = a.ids(&format!("patterns_{side}"), 64)?;
        let points = a.ids(&format!("points_{side}"), 64)?;
        let spans = a.points(&format!("spans_{side}"), 64)?.unwrap_or_default();
        if patterns.is_empty()
            || patterns.len() != points.len()
            || (!spans.is_empty() && spans.len() != points.len())
        {
            return Err(CommandError::bad(
                "each side needs a list of patterns and one of points, of the same length",
            ));
        }
        patterns
            .iter()
            .zip(&points)
            .enumerate()
            .map(|(i, (&pattern, &point))| {
                let edge = EdgeRef { pattern, point };
                self.known_edge(edge)?;
                let s = spans.get(i).map_or([0.0, 1.0], |s| [s.x.min(s.y).max(0.0), s.x.max(s.y).min(1.0)]);
                if s[1] - s[0] < SHORTEST {
                    return Err(CommandError::refused("a stretch is too short to sew"));
                }
                Ok((edge, s))
            })
            .collect()
    }

    /// Sews a row of stretches to another row. Both rows are walked from end to end and cut where
    /// either has a joint, in proportion to their lengths, so every part joins one stretch to one.
    pub(super) fn add_seam_row(
        &mut self,
        a: &[Stretch],
        b: &[Stretch],
        flip: bool,
    ) -> Result<Vec<Id>, CommandError> {
        let joints = |row: &[Stretch]| -> Vec<f32> {
            let lengths: Vec<f32> =
                row.iter().map(|(e, s)| self.doc.edge_length(*e).unwrap_or(0.0) * (s[1] - s[0])).collect();
            let total: f32 = lengths.iter().sum::<f32>().max(1e-6);
            let mut walked = 0.0;
            let mut out = vec![0.0];
            for l in lengths {
                walked += l;
                out.push((walked / total).min(1.0));
            }
            *out.last_mut().expect("there is a first joint") = 1.0;
            out
        };
        let (ja, jb) = (joints(a), joints(b));
        let mut cuts: Vec<f32> = ja.iter().chain(&jb).copied().collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < SHORTEST);
        // The part of a row between two cuts, on the stretch it falls in. A stretch walked backwards
        // is met end first.
        let part = |row: &[Stretch], j: &[f32], from: f32, to: f32, back: bool| -> Stretch {
            let middle = 0.5 * (from + to);
            let k = (0..row.len()).find(|&k| middle < j[k + 1]).unwrap_or(row.len() - 1);
            let share = |t: f32| ((t - j[k]) / (j[k + 1] - j[k]).max(1e-6)).clamp(0.0, 1.0);
            let (u, v) = if back { (1.0 - share(to), 1.0 - share(from)) } else { (share(from), share(to)) };
            let (edge, s) = row[k];
            (edge, [s[0] + (s[1] - s[0]) * u, s[0] + (s[1] - s[0]) * v])
        };
        let mut made = Vec::new();
        for w in cuts.windows(2) {
            let (ea, sa) = part(a, &ja, w[0], w[1], false);
            let (eb, sb) = part(b, &jb, w[0], w[1], !flip);
            let id = self.doc.new_id();
            let group = Some(made.first().copied().unwrap_or(id));
            made.push(self.add_seam(Seam {
                span_a: sa,
                span_b: sb,
                group,
                ..Seam::whole(id, ea, eb, flip)
            })?);
        }
        if made.len() == 1 {
            self.doc.seams.last_mut().expect("a seam was just added").group = None;
        }
        Ok(made)
    }

    pub(super) fn edit_sewing(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "seam.add" => self.seam_add(a),
            "seam.add-row" => self.seam_add_row(a),
            "seam.delete" | "seam.flip" | "seam.update" | "seam.unlink" => self.seam_change(id, a),
            "seam.move" => self.seam_move(a),
            "seam.add-point" => self.seam_add_point(a),
            "tack.add" => self.tack_add(a),
            "tack.update" => self.tack_update(a),
            "tack.delete" => self.tack_delete(a),
            _ => return None,
        })
    }

    fn seam_add(&mut self, a: &Args<'_>) -> CommandResult {
        let ea = EdgeRef { pattern: a.need_id("pattern_a")?, point: a.need_id("point_a")? };
        let eb = EdgeRef { pattern: a.need_id("pattern_b")?, point: a.need_id("point_b")? };
        let id = self.doc.new_id();
        let seam = Seam {
            span_a: Self::span(a, "from_a", "to_a")?,
            span_b: Self::span(a, "from_b", "to_b")?,
            ..Seam::whole(id, ea, eb, a.flag("flip")?.unwrap_or(false))
        };
        let (la, lb) = self.doc.seam_lengths(&seam);
        self.add_seam(seam)?;
        Ok(Json::obj().with("seam", id.into()).with("lengthA", la.into()).with("lengthB", lb.into()))
    }

    fn seam_add_row(&mut self, a: &Args<'_>) -> CommandResult {
        let (row_a, row_b) = (self.stretches(a, "a")?, self.stretches(a, "b")?);
        let made = self.add_seam_row(&row_a, &row_b, a.flag("flip")?.unwrap_or(false))?;
        Ok(Json::obj()
            .with("seam", made[0].into())
            .with("seams", Json::Arr(made.iter().map(|&i| i.into()).collect())))
    }

    /// What is done to a seam is done to all of its group.
    fn seam_change(&mut self, command: &str, a: &Args<'_>) -> CommandResult {
        let mut group = Vec::new();
        for id in [a.need_id("seam")?].into_iter().chain(if command == "seam.unlink" {
            vec![]
        } else {
            a.ids("also", 10_000)?
        }) {
            self.doc.seam(id).ok_or_else(|| CommandError::not_found("seam", id))?;
            group.extend(self.doc.seam_group(id));
        }
        if command == "seam.delete" {
            self.doc.seams.retain(|s| !group.contains(&s.id));
            return Ok(Json::obj().with("removed", group.len().into()));
        }
        let update = command == "seam.update";
        let given = |name: &str, lo: f32, hi: f32| if update { a.number(name, lo, hi) } else { Ok(None) };
        let active = if update { a.flag("active")? } else { None };
        let tension = given("tension", 0.2, 2.0)?;
        let strength = given("strength", 0.0, 100.0)?;
        let (fold, fold_strength) = (given("fold", 0.0, 360.0)?, given("fold_strength", 0.0, 100.0)?);
        for s in self.doc.seams.iter_mut().filter(|s| group.contains(&s.id)) {
            match command {
                "seam.flip" => s.flip = !s.flip,
                "seam.unlink" => s.group = None,
                _ => {
                    s.active = active.unwrap_or(s.active);
                    s.tension = tension.unwrap_or(s.tension);
                    s.tension_strength = strength.unwrap_or(s.tension_strength);
                    // An angle asked for without a strength is to be seen.
                    if fold.is_some() && s.fold_strength == 0.0 {
                        s.fold_strength = 50.0;
                    }
                    s.fold = fold.unwrap_or(s.fold);
                    s.fold_strength = fold_strength.unwrap_or(s.fold_strength);
                }
            }
        }
        Ok(Json::obj())
    }

    /// Hiding and showing seams, and whether the sewing tool is in hand: how the garment is looked at.
    pub(super) fn session_sewing(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "seam.show" => self.seam_show(a),
            "view.sewing" => a.flag("on").map(|on| {
                self.seeing.sewing = on.unwrap_or(true);
                Json::obj()
            }),
            _ => return None,
        })
    }

    fn seam_show(&mut self, a: &Args<'_>) -> CommandResult {
        let shown = a.flag("shown")?.unwrap_or(true);
        let mut ids = a.ids("seams", 10_000)?;
        for &id in &ids {
            self.doc.seam(id).ok_or_else(|| CommandError::not_found("seam", id))?;
        }
        if ids.is_empty() {
            ids = self.doc.seams.iter().map(|s| s.id).collect();
        }
        // The parts of one seam are hidden together.
        let all: Vec<Id> = ids.iter().flat_map(|&id| self.doc.seam_group(id)).collect();
        let doc = &self.doc;
        let hidden = &mut self.seeing.hidden_seams;
        hidden.retain(|h| doc.seam(*h).is_some() && !all.contains(h));
        if !shown {
            hidden.extend(all);
            hidden.sort_unstable();
            hidden.dedup();
        }
        Ok(Json::obj().with("hidden", hidden.len().into()))
    }

    pub(super) fn query_sewing(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "seam.check" => self.seam_check(a),
            "seam.choose" => self.seam_choose(a),
            _ => return None,
        })
    }

    /// The seams whose two sides differ by more than a length, or by more than a share of the longer.
    /// The parts of one seam of several edges are judged together.
    fn seam_check(&mut self, a: &Args<'_>) -> CommandResult {
        let (length, ratio) = (a.number("length", 0.0, 5000.0)?, a.number("ratio", 0.0, 1.0)?);
        let length = if length.is_none() && ratio.is_none() { Some(5.0) } else { length };
        let doc = self.doc.as_worn();
        let mut sums: Vec<(Id, f32, f32)> = Vec::new();
        for s in &doc.seams {
            let (la, lb) = doc.seam_lengths(s);
            let key = s.group.unwrap_or(s.id);
            match sums.iter_mut().find(|x| x.0 == key) {
                Some(x) => (x.1, x.2) = (x.1 + la, x.2 + lb),
                None => sums.push((key, la, lb)),
            }
        }
        let uneven = |la: f32, lb: f32| {
            let off = (la - lb).abs();
            length.is_some_and(|most| off > most) || ratio.is_some_and(|most| off > most * la.max(lb))
        };
        let found = doc.seams.iter().filter_map(|s| {
            let &(_, la, lb) = sums.iter().find(|x| x.0 == s.group.unwrap_or(s.id))?;
            let seam = Json::obj().with("seam", s.id.into());
            uneven(la, lb).then(|| seam.with("lengthA", la.into()).with("lengthB", lb.into()))
        });
        Ok(Json::obj().with("seams", Json::Arr(found.collect())))
    }

    /// The seams that share something with one.
    fn seam_choose(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("seam")?;
        let one = self.doc.seam(id).ok_or_else(|| CommandError::not_found("seam", id))?.clone();
        let how = a.choice("how")?.unwrap_or("fold");
        let fabrics = |s: &Seam| {
            let mut f = [s.a, s.b].map(|e| self.doc.pattern(e.pattern).map_or(0, |p| p.fabric));
            f.sort_unstable();
            f
        };
        let same = |s: &&Seam| match how {
            "fold-strength" => s.fold_strength == one.fold_strength,
            "tension" => (s.tension, s.tension_strength) == (one.tension, one.tension_strength),
            "active" => s.active == one.active,
            "fabrics" => fabrics(s) == fabrics(&one),
            _ => s.fold == one.fold,
        };
        let ids = self.doc.seams.iter().filter(same).map(|s| s.id.into()).collect();
        Ok(Json::obj().with("seams", Json::Arr(ids)))
    }

    fn seam_move(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("seam")?;
        let index = self
            .doc
            .seams
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| CommandError::not_found("seam", id))?;
        let first = a.choice("side")?.unwrap_or("a") == "a";
        let mut seam = self.doc.seams.remove(index);
        let old = if first { seam.span_a } else { seam.span_b };
        let span =
            [a.number("from", 0.0, 1.0)?.unwrap_or(old[0]), a.number("to", 0.0, 1.0)?.unwrap_or(old[1])];
        let span = [span[0].min(span[1]), span[0].max(span[1])];
        if span[1] - span[0] < SHORTEST {
            return Err(CommandError::refused("the stretch is too short to sew"));
        }
        *(if first { &mut seam.span_a } else { &mut seam.span_b }) = span;
        self.add_seam(seam)?;
        // Back where it was in the list: its number is how people know it.
        let seam = self.doc.seams.pop().expect("the seam was just added");
        self.doc.seams.insert(index, seam);
        Ok(Json::obj())
    }

    fn seam_add_point(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("seam")?;
        let seam = self.doc.seam(id).ok_or_else(|| CommandError::not_found("seam", id))?.clone();
        let (edge, span) = seam.sides()[usize::from(a.choice("side")?.unwrap_or("a") == "b")];
        let at = span[usize::from(a.choice("end")?.unwrap_or("start") == "end")];
        if !(0.001..=0.999).contains(&at) {
            return Err(CommandError::refused(
                "the seam starts or ends at a corner: there is a point already",
            ));
        }
        let point = self.split_edge(edge, at)?;
        Ok(Json::obj().with("point", point.into()))
    }

    fn tack_end(
        &mut self,
        a: &Args<'_>,
        pattern: Id,
        at: cc_core::math::Vec2,
    ) -> Result<TackEnd, CommandError> {
        let c = limits::COORD;
        if let Some(to) = a.id("to_pattern")? {
            self.pattern(to)?;
            let at = v2(a.number("to_x", -c, c)?.unwrap_or(0.0), a.number("to_y", -c, c)?.unwrap_or(0.0));
            return Ok(TackEnd::Cloth { pattern: to, at });
        }
        // The mannequin's skin nearest to where the cloth is now.
        let placed = self.doc.start(self.pattern(pattern)?).at(at);
        let from = self.cloth.as_ref().and_then(|cloth| cloth.point_at(pattern, at)).unwrap_or(placed);
        let from = self.cloth_now(pattern, at)?;
        self.skin_near(from).map(TackEnd::Room)
    }

    /// Where a point of a piece is now: on the cloth, or before it is draped where the piece is arranged.
    pub(super) fn cloth_now(
        &self,
        pattern: Id,
        at: cc_core::math::Vec2,
    ) -> Result<cc_core::math::Vec3, CommandError> {
        let placed = self.pattern(pattern)?.placement.apply(at);
        Ok(self.cloth.as_ref().and_then(|cloth| cloth.point_at(pattern, at)).unwrap_or(placed))
    }

    /// The mannequin's skin nearest to a place of the room.
    pub(super) fn skin_near(
        &mut self,
        from: cc_core::math::Vec3,
    ) -> Result<cc_core::math::Vec3, CommandError> {
        // Looked for on the mesh: the grid of distances ends a little way off the body.
        let skin = &self.ensure_body().mesh.positions;
        let nearest = skin.iter().min_by(|p, q| p.distance(from).total_cmp(&q.distance(from)));
        nearest.copied().ok_or_else(|| CommandError::refused("there is no mannequin"))
    }

    fn tack_add(&mut self, a: &Args<'_>) -> CommandResult {
        let (pattern, c) = (a.need_id("pattern")?, limits::COORD);
        self.pattern(pattern)?;
        if self.doc.tacks.len() >= limits::MAX_PINS {
            return Err(CommandError::refused("the garment already has as many tacks as it can hold"));
        }
        let at = v2(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?);
        let to = self.tack_end(a, pattern, at)?;
        let id = self.doc.new_id();
        let thread = a.number("thread", 0.0, 1000.0)?.unwrap_or(0.0);
        self.doc.tacks.push(Tack { id, pattern, at, to, thread, line: None });
        Ok(Json::obj().with("tack", id.into()))
    }

    fn tack_update(&mut self, a: &Args<'_>) -> CommandResult {
        let (id, c) = (a.need_id("tack")?, limits::COORD);
        let old =
            *self.doc.tacks.iter().find(|t| t.id == id).ok_or_else(|| CommandError::not_found("tack", id))?;
        let at = v2(a.number("x", -c, c)?.unwrap_or(old.at.x), a.number("y", -c, c)?.unwrap_or(old.at.y));
        let to = if a.has("to_pattern") { self.tack_end(a, old.pattern, at)? } else { old.to };
        let thread = a.number("thread", 0.0, 1000.0)?.unwrap_or(old.thread);
        let tack = self.doc.tacks.iter_mut().find(|t| t.id == id).expect("it was just found");
        *tack = Tack { at, to, thread, ..old };
        Ok(Json::obj())
    }

    fn tack_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("tack")?;
        let before = self.doc.tacks.len();
        self.doc.tacks.retain(|t| t.id != id);
        if self.doc.tacks.len() == before {
            return Err(CommandError::not_found("tack", id));
        }
        Ok(Json::obj())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        let text = s.project_text();
        assert_eq!(&cc_core::project::read(&text).unwrap(), s.doc(), "after {id}");
        out
    }

    /// Rectangles facing the front, at `x` in the room and each a little nearer the viewer than the
    /// one before (two sheets in one place have no way to be apart); their ids and points.
    fn table(sizes: &[(f32, f32, f32)]) -> (Session, Vec<(Id, Vec<Id>)>) {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":25,"gravity":0}"#);
        let mut out = Vec::new();
        for (k, &(w, h, x)) in sizes.iter().enumerate() {
            run(&mut s, "pattern.add-rectangle", &format!(r#"{{"width":{w},"height":{h}}}"#));
            let p = s.doc().patterns.last().unwrap();
            let (id, points) = (p.id, p.points.iter().map(|q| q.id).collect());
            run(
                &mut s,
                "pattern.place",
                &format!(r#"{{"pattern":{id},"x":{x},"y":1100,"z":{}}}"#, 700 + 60 * k),
            );
            out.push((id, points));
        }
        (s, out)
    }

    #[test]
    fn stretches_of_one_edge_take_different_seams() {
        let (mut s, t) = table(&[(200.0, 400.0, 0.0), (100.0, 200.0, 220.0), (100.0, 200.0, 220.0)]);
        let seam = |k: usize, from: f32, to: f32| {
            format!(
                r#"{{"pattern_a":{},"point_a":{},"from_a":{from},"to_a":{to},"pattern_b":{},"point_b":{}}}"#,
                t[0].0, t[0].1[1], t[k].0, t[k].1[3]
            )
        };
        // Each in front of the stretch it goes to.
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{},"y":1000}}"#, t[1].0));
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{},"y":1200}}"#, t[2].0));
        run(&mut s, "seam.add", &seam(1, 0.0, 0.5));
        let before = s.doc().clone();
        assert!(s.execute("seam.add", &Json::parse(&seam(1, 0.2, 0.4)).unwrap()).is_err(), "sewn already");
        assert_eq!(*s.doc(), before);
        run(&mut s, "seam.add", &seam(2, 0.5, 1.0));
        run(&mut s, "sim.step", r#"{"frames":240}"#);
        let cloth = s.cloth().unwrap();
        assert!(cloth.seam_gap().1 < 1.0, "{:?}", cloth.seam_gap());
        // The first small piece hangs on the lower half and the second on the upper.
        let height = |k: usize| cloth.point_at(t[k].0, v2(-50.0, 0.0)).unwrap().y;
        assert!(height(1) + 150.0 < height(2), "{} {}", height(1), height(2));
    }

    #[test]
    fn a_row_is_sewn_to_one_edge_and_edited_as_one() {
        let (mut s, t) = table(&[(200.0, 400.0, 0.0), (100.0, 150.0, 220.0), (100.0, 250.0, 220.0)]);
        // The left edges of the two small pieces, the lower first, to the right edge of the big one.
        let row = format!(
            r#"{{"patterns_a":[{}],"points_a":[{}],"patterns_b":[{},{}],"points_b":[{},{}]}}"#,
            t[0].0, t[0].1[1], t[1].0, t[2].0, t[1].1[3], t[2].1[3]
        );
        let made = run(&mut s, "seam.add-row", &row);
        let id = made.get("seam").and_then(Json::as_u32).unwrap();
        let spans: Vec<[f32; 2]> = s.doc().seams.iter().map(|x| x.span_a).collect();
        assert!(
            spans.len() == 2 && (spans[0][1] - 0.375).abs() < 1e-3 && spans[1][0] == spans[0][1],
            "{spans:?}"
        );
        run(&mut s, "sim.step", r#"{"frames":240}"#);
        assert!(s.cloth().unwrap().seam_gap().1 < 1.0);
        run(&mut s, "seam.update", &format!(r#"{{"seam":{id},"active":false}}"#));
        assert!(s.doc().seams.iter().all(|x| !x.active));
        assert!(
            s.cloth().is_some_and(|c| c.time > 1.0),
            "switching a seam off leaves the cloth where it hangs"
        );
        assert_eq!(s.cloth().unwrap().seam_gap().1, 0.0);
        run(&mut s, "edit.undo", "{}");
        run(&mut s, "seam.unlink", &format!(r#"{{"seam":{id}}}"#));
        run(&mut s, "seam.flip", &format!(r#"{{"seam":{id}}}"#));
        assert_eq!(s.doc().seams.iter().filter(|x| x.flip).count(), 1);
        run(&mut s, "seam.delete", &format!(r#"{{"seam":{id}}}"#));
        assert_eq!(s.doc().seams.len(), 1);
    }

    #[test]
    fn uneven_seams_are_found_and_seams_alike_are_chosen_and_changed_together() {
        let (mut s, t) = table(&[
            (200.0, 300.0, 0.0),
            (200.0, 292.0, 250.0),
            (200.0, 300.0, 500.0),
            (200.0, 300.0, 750.0),
        ]);
        let mut ids = Vec::new();
        for k in 0..3 {
            let args = format!(
                r#"{{"pattern_a":{},"point_a":{},"pattern_b":{},"point_b":{}}}"#,
                t[k].0,
                t[k].1[1],
                t[k + 1].0,
                t[k + 1].1[3]
            );
            ids.push(run(&mut s, "seam.add", &args).get("seam").and_then(Json::as_u32).unwrap());
        }
        let list = |out: Json, key: &str| -> Vec<Id> {
            let all = out.get("seams").and_then(Json::as_array).unwrap();
            all.iter()
                .map(|x| if key.is_empty() { x } else { x.get(key).unwrap() }.as_u32().unwrap())
                .collect()
        };
        // 300 to 292: 8 mm, 2.7 %.
        assert_eq!(list(run(&mut s, "seam.check", "{}"), "seam"), ids[..2]);
        assert!(list(run(&mut s, "seam.check", r#"{"length":10}"#), "seam").is_empty());
        assert_eq!(list(run(&mut s, "seam.check", r#"{"length":10,"ratio":0.02}"#), "seam"), ids[..2]);
        assert!(list(run(&mut s, "seam.check", r#"{"ratio":0.03}"#), "seam").is_empty());
        // Two are folded together; the third is left out of those alike.
        let two = format!(r#"{{"seam":{},"also":[{}],"fold":90,"fold_strength":70}}"#, ids[0], ids[2]);
        run(&mut s, "seam.update", &two);
        let alike = |s: &mut Session, how: &str| {
            let out = run(s, "seam.choose", &format!(r#"{{"seam":{},"how":"{how}"}}"#, ids[0]));
            list(out, "")
        };
        assert_eq!(alike(&mut s, "fold"), [ids[0], ids[2]]);
        assert_eq!(alike(&mut s, "fold-strength"), [ids[0], ids[2]]);
        assert_eq!(alike(&mut s, "tension").len(), 3);
        let before = s.doc().clone();
        assert!(s
            .execute("seam.flip", &Json::parse(&format!(r#"{{"seam":{},"also":[9999]}}"#, ids[0])).unwrap())
            .is_err());
        assert_eq!(*s.doc(), before);
        run(&mut s, "seam.delete", &format!(r#"{{"seam":{},"also":[{}]}}"#, ids[0], ids[2]));
        assert_eq!(s.doc().seams.len(), 1);
    }

    #[test]
    fn hidden_seams_are_not_drawn_until_they_are_shown() {
        let (mut s, t) = table(&[(200.0, 300.0, 0.0), (200.0, 300.0, 250.0)]);
        let sew = |k: usize, l: usize| {
            format!(
                r#"{{"pattern_a":{},"point_a":{},"pattern_b":{},"point_b":{}}}"#,
                t[0].0, t[0].1[k], t[1].0, t[1].1[l]
            )
        };
        let a = run(&mut s, "seam.add", &sew(1, 3)).get("seam").and_then(Json::as_u32).unwrap();
        run(&mut s, "seam.add", &sew(0, 0));
        run(&mut s, "view.show", r#"{"seams":true}"#);
        s.ensure_cloth().unwrap();
        // Millimetres of seam that are drawn, both sides of each.
        let drawn = |s: &mut Session, kind: &str| -> f32 {
            let lines = s.room_lines();
            let Some((_, points)) = lines.iter().find(|l| l.0 == kind) else { return 0.0 };
            points.chunks(2).map(|w| w[0].distance(w[1])).sum()
        };
        assert!((drawn(&mut s, "seams") - 1000.0).abs() < 5.0, "{}", drawn(&mut s, "seams"));
        run(&mut s, "seam.show", &format!(r#"{{"seams":[{a}],"shown":false}}"#));
        assert!((drawn(&mut s, "seams") - 400.0).abs() < 5.0);
        let state = s.state();
        let hidden = state.get("view").and_then(|v| v.get("hiddenSeams")).and_then(Json::as_array).unwrap();
        assert_eq!(hidden.len(), 1);
        run(&mut s, "seam.show", r#"{"shown":false}"#);
        assert_eq!(drawn(&mut s, "seams"), 0.0);
        run(&mut s, "seam.show", "{}");
        assert!((drawn(&mut s, "seams") - 1000.0).abs() < 5.0);
        assert_eq!(drawn(&mut s, "edges"), 0.0);
        run(&mut s, "view.sewing", "{}");
        assert!((drawn(&mut s, "edges") - 2000.0).abs() < 5.0);
    }

    #[test]
    fn seam_ends_move_and_get_their_points() {
        let (mut s, t) = table(&[(200.0, 400.0, 0.0), (100.0, 200.0, 220.0)]);
        let args = format!(
            r#"{{"pattern_a":{},"point_a":{},"from_a":0.25,"to_a":0.75,"pattern_b":{},"point_b":{}}}"#,
            t[0].0, t[0].1[1], t[1].0, t[1].1[3]
        );
        let id = run(&mut s, "seam.add", &args).get("seam").and_then(Json::as_u32).unwrap();
        run(&mut s, "seam.move", &format!(r#"{{"seam":{id},"side":"a","to":0.5}}"#));
        assert_eq!(s.doc().seams[0].span_a, [0.25, 0.5]);
        run(&mut s, "seam.add-point", &format!(r#"{{"seam":{id},"side":"a","end":"start"}}"#));
        let (doc, p) = (s.doc(), &s.doc().patterns[0]);
        assert_eq!(p.points.len(), 5);
        assert!((p.points[2].p.y + 100.0).abs() < 0.01);
        // The seam is still from 100 to 200 mm up, now on the edge that starts at the new point.
        assert_eq!(doc.seams[0].a.point, p.points[2].id);
        assert!((doc.seams[0].span_a[0]).abs() < 1e-4 && (doc.seams[0].span_a[1] - 1.0 / 3.0).abs() < 1e-3);
    }

    #[test]
    fn tension_draws_a_seam_in() {
        let length = |tension: f32| {
            let (mut s, t) = table(&[(200.0, 300.0, 0.0), (200.0, 300.0, 220.0)]);
            let args = format!(
                r#"{{"pattern_a":{},"point_a":{},"pattern_b":{},"point_b":{}}}"#,
                t[0].0, t[0].1[1], t[1].0, t[1].1[3]
            );
            let id = run(&mut s, "seam.add", &args).get("seam").and_then(Json::as_u32).unwrap();
            run(&mut s, "seam.update", &format!(r#"{{"seam":{id},"tension":{tension},"strength":90}}"#));
            run(&mut s, "sim.step", r#"{"frames":300}"#);
            let at = |y: f32| s.cloth().unwrap().point_at(t[0].0, v2(100.0, y)).unwrap();
            at(-150.0).distance(at(150.0))
        };
        let (plain, drawn) = (length(1.0), length(0.7));
        assert!((plain - 300.0).abs() < 8.0 && drawn < plain - 25.0, "{plain} {drawn}");
    }

    #[test]
    fn tacks_hold_cloth_to_cloth_and_to_the_mannequin() {
        let (mut s, t) = table(&[(200.0, 300.0, 0.0), (200.0, 300.0, 400.0)]);
        let args = format!(
            r#"{{"pattern":{},"x":100,"y":0,"to_pattern":{},"to_x":-100,"to_y":0,"thread":40}}"#,
            t[0].0, t[1].0
        );
        let tack = run(&mut s, "tack.add", &args).get("tack").and_then(Json::as_u32).unwrap();
        run(&mut s, "sim.step", r#"{"frames":240}"#);
        let apart = |s: &Session| {
            let c = s.cloth().unwrap();
            c.point_at(t[0].0, v2(100.0, 0.0)).unwrap().distance(c.point_at(t[1].0, v2(-100.0, 0.0)).unwrap())
        };
        assert!((apart(&s) - 40.0).abs() < 6.0, "{}", apart(&s));
        run(&mut s, "tack.update", &format!(r#"{{"tack":{tack},"thread":0}}"#));
        run(&mut s, "sim.step", r#"{"frames":240}"#);
        assert!(apart(&s) < 3.0, "{}", apart(&s));
        run(&mut s, "tack.delete", &format!(r#"{{"tack":{tack}}}"#));
        run(&mut s, "tack.add", &format!(r#"{{"pattern":{},"x":0,"y":0}}"#, t[0].0));
        let TackEnd::Room(skin) = s.doc().tacks[0].to else { panic!("it goes to the mannequin") };
        // Measured with a finer grid than the one the other tests make do with.
        s.body_cell = 8.0;
        let off = s.ensure_body().grid.distance(skin);
        assert!(off.abs() < 5.0, "the tack ends {off} mm off the skin");
    }
}
