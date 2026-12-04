//! How the pattern table is shown and helps: what is drawn, in what style, the grid, the rulers and the
//! guidelines. The look belongs to the session and is kept by the interface; guidelines are part of the
//! garment.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::registry::UNITS;
use cc_core::doc::{Id, Pattern};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::more::{on_table, Guide, MAX_GUIDES};

pub const STYLES: &[&str] = &["translucent", "fabric", "plain", "pieces", "empty"];
/// What can be shown or hidden on the table, each a switch of `table.show`, and whether it starts on.
pub const SHOWN: &[&str] = &[
    "names",
    "grain",
    "allowances",
    "notes",
    "sewing",
    "lines",
    "baselines",
    "lengths",
    "angles",
    "sizes",
    "size_names",
    "size_colors",
    "measures",
    "guides",
    "rulers",
    "grid",
    "linked",
    "reference",
    "modular",
    "seam_rows",
];
const ON: [bool; 20] = [
    true, true, true, true, true, true, true, false, false, true, true, false, false, true, false, true,
    true, true, true, false,
];
pub const NOTCHES: &[&str] = &["actual", "fixed"];
pub const LOCKS: &[&str] = &["outlines", "lines", "baselines", "guides"];

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub style: usize,
    pub shown: [bool; 20],
    /// Millimetres between the lines of the grid, and whether they get further apart as one moves away.
    pub step: f32,
    pub adapt: bool,
    /// What the pointer is drawn to: the grid, the points of other pieces, the points and lines of the
    /// piece being worked on.
    pub snap_grid: bool,
    /// The pointer is drawn to the points and the lines of the pieces while shapes and seams are drawn.
    pub snap_pattern: bool,
    /// Temporary guides through nearby points while drawing and moving, and what is drawn follows them.
    pub smart_guide: bool,
    /// The table moves by itself when something is drawn or dragged to its edge.
    pub pan: bool,
    /// The rulers' own unit; none is the garment's.
    pub unit: Option<usize>,
    /// Where the rulers count from.
    pub origin: Vec2,
    pub notches: usize,
    /// Pixels of the labels of lengths and angles.
    pub font: f32,
    /// The outline each changed piece had before, for the ghost of it.
    pub before: Vec<(Id, Vec<Vec2>)>,
    /// Which part of the table is to be shown, and how many times that was asked.
    pub frame: (u32, Option<(Vec2, Vec2)>),
}

impl Default for Table {
    fn default() -> Table {
        Table {
            style: 0,
            shown: ON,
            step: 10.0,
            adapt: true,
            snap_grid: false,
            snap_pattern: true,
            smart_guide: true,
            pan: true,
            unit: None,
            origin: Vec2::ZERO,
            notches: 0,
            font: 11.0,
            before: Vec::new(),
            frame: (0, None),
        }
    }
}

impl Table {
    pub fn to_json(&self) -> Json {
        let mut shown = Json::obj();
        for (what, on) in SHOWN.iter().zip(self.shown) {
            shown.set(what, on.into());
        }
        let points =
            |l: &[Vec2]| Json::Arr(l.iter().flat_map(|p| [Json::f32(p.x), Json::f32(p.y)]).collect());
        let before = self
            .before
            .iter()
            .map(|(id, line)| Json::obj().with("pattern", (*id).into()).with("outline", points(line)));
        let frame = Json::obj()
            .with("asked", self.frame.0.into())
            .with("box", self.frame.1.map_or(Json::Null, |(lo, hi)| points(&[lo, hi])));
        Json::obj()
            .with("style", Json::str(STYLES[self.style]))
            .with("show", shown)
            .with("grid", Json::f32(self.step))
            .with("adapt", self.adapt.into())
            .with("snap_grid", self.snap_grid.into())
            .with("snap_pattern", self.snap_pattern.into())
            .with("smart_guide", self.smart_guide.into())
            .with("pan", self.pan.into())
            .with("ruler_unit", self.unit.map_or(Json::Null, |u| Json::str(UNITS[u])))
            .with("origin", points(&[self.origin]))
            .with("notches", Json::str(NOTCHES[self.notches]))
            .with("font", Json::f32(self.font))
            .with("before", Json::Arr(before.collect()))
            .with("frame", frame)
    }

    /// Remembers how pieces were before their outline changed, the first time it does.
    pub fn remember(&mut self, before: &[Pattern], now: &[Pattern]) {
        for p in before {
            let changed = now.iter().any(|q| q.id == p.id && q.points != p.points);
            if changed && !self.before.iter().any(|b| b.0 == p.id) {
                self.before.push((p.id, p.outline()));
            }
        }
        self.before.retain(|b| now.iter().any(|p| p.id == b.0));
    }
}

impl Session {
    fn table_settings(&mut self, a: &Args<'_>) -> CommandResult {
        let mut t = if a.flag("reset")?.unwrap_or(false) {
            Table { before: self.desk.table.before.clone(), frame: self.desk.table.frame, ..Table::default() }
        } else {
            self.desk.table.clone()
        };
        t.step = a.number("grid", 0.5, 1000.0)?.unwrap_or(t.step);
        t.adapt = a.flag("adapt")?.unwrap_or(t.adapt);
        t.snap_grid = a.flag("snap_grid")?.unwrap_or(t.snap_grid);
        t.snap_pattern = a.flag("snap_pattern")?.unwrap_or(t.snap_pattern);
        t.smart_guide = a.flag("smart_guide")?.unwrap_or(t.smart_guide);
        t.pan = a.flag("pan")?.unwrap_or(t.pan);
        t.unit = match a.choice("ruler_unit")? {
            None => t.unit,
            Some(word) => UNITS.iter().position(|u| *u == word),
        };
        t.origin.x = a.number("origin_x", -10_000.0, 10_000.0)?.unwrap_or(t.origin.x);
        t.origin.y = a.number("origin_y", -10_000.0, 10_000.0)?.unwrap_or(t.origin.y);
        if let Some(word) = a.choice("notches")? {
            t.notches = NOTCHES.iter().position(|n| *n == word).unwrap_or(0);
        }
        t.font = a.number("font", 6.0, 40.0)?.unwrap_or(t.font);
        self.desk.table = t;
        Ok(Json::obj())
    }

    fn table_show(&mut self, a: &Args<'_>) -> CommandResult {
        let mut shown = self.desk.table.shown;
        for (k, what) in SHOWN.iter().enumerate() {
            shown[k] = a.flag(what)?.unwrap_or(shown[k]);
        }
        self.desk.table.shown = shown;
        Ok(Json::obj())
    }

    /// The box round some pieces, or all of them; the middle of the table when there are none.
    fn table_frame(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = a.ids("patterns", 2000)?;
        for &id in &ids {
            self.pattern(id)?;
        }
        let points: Vec<Vec2> = self
            .doc
            .patterns
            .iter()
            .filter(|p| ids.is_empty() || ids.contains(&p.id))
            .flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q)).collect::<Vec<_>>())
            .collect();
        let found = (!points.is_empty()).then(|| geom::bounds(&points));
        let t = &mut self.desk.table;
        t.frame = (t.frame.0 + 1, found);
        let json = t.to_json();
        Ok(json.get("frame").cloned().unwrap_or(Json::Null))
    }

    pub(super) fn session_table(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "table.show" => self.table_show(a),
            "table.settings" => self.table_settings(a),
            "table.style" => a.choice("style").map(|word| {
                if let Some(k) = word.and_then(|w| STYLES.iter().position(|s| *s == w)) {
                    self.desk.table.style = k;
                }
                Json::obj()
            }),
            "table.frame" => self.table_frame(a),
            "table.forget-outlines" => {
                self.desk.table.before.clear();
                Ok(Json::obj())
            }
            _ => return None,
        })
    }

    // ---- guidelines ------------------------------------------------------------------------------

    fn guide_mut(&mut self, id: Id) -> Result<&mut Guide, CommandError> {
        let found = self.doc.more.guides.iter_mut().find(|g| g.id == id);
        found.ok_or_else(|| CommandError::not_found("guideline", id))
    }

    fn add_guide(&mut self, at: Vec2, angle: f32) -> Result<Id, CommandError> {
        if self.doc.more.guides.len() >= MAX_GUIDES {
            return Err(CommandError::refused("there are already as many guidelines as there can be"));
        }
        if !on_table(at) {
            return Err(CommandError::refused("that is beyond the table"));
        }
        let id = self.doc.new_id();
        // A line is the same turned half round.
        self.doc.more.guides.push(Guide { id, at, angle: angle.rem_euclid(180.0), locked: false });
        Ok(id)
    }

    /// Through an edge of a piece, or through two of its points.
    fn guide_along(&mut self, a: &Args<'_>) -> CommandResult {
        let p = self.pattern(a.need_id("pattern")?)?;
        let from = a.need_id("point")?;
        let place = |id: Id| {
            let all = p.points.iter().chain(p.inner.iter().flat_map(|l| l.points.iter()));
            let found = all.into_iter().find(|q| q.id == id);
            found.map(|q| p.to_table(q.p)).ok_or_else(|| CommandError::not_found("point", id))
        };
        let start = place(from)?;
        let end = match a.id("to_point")? {
            Some(to) => place(to)?,
            None => {
                let line = p.line_of(from).ok_or_else(|| {
                    CommandError::refused("no edge starts at that point; give the other point too")
                })?;
                p.to_table(*line.last().expect("an edge has points"))
            }
        };
        let d = end - start;
        if d.length() < 0.5 {
            return Err(CommandError::refused("the two points are in the same place"));
        }
        let id = self.add_guide(start, d.y.atan2(d.x).to_degrees())?;
        Ok(Json::obj().with("guide", id.into()))
    }

    fn guide_offset(&mut self, a: &Args<'_>) -> CommandResult {
        let g = *self.guide_mut(a.need_id("guide")?)?;
        let distance = a.need_number("distance", -10_000.0, 10_000.0)?;
        let count = a.integer("count", 1, 100)?.unwrap_or(1);
        if distance.abs() < 0.1 {
            return Err(CommandError::refused("guidelines need some distance between them"));
        }
        let (s, c) = g.angle.to_radians().sin_cos();
        let mut made = Vec::new();
        for k in 1..=count {
            made.push(self.add_guide(g.at + v2(-s, c) * (distance * k as f32), g.angle)?.into());
        }
        Ok(Json::obj().with("guides", Json::Arr(made)))
    }

    /// The part of a guideline that lies on a piece becomes a line inside it.
    fn guide_trace(&mut self, a: &Args<'_>) -> CommandResult {
        let g = *self.guide_mut(a.need_id("guide")?)?;
        let p = self.pattern(a.need_id("pattern")?)?;
        let outline = p.outline();
        let (s, c) = g.angle.to_radians().sin_cos();
        let reach = v2(c, s) * 30_000.0;
        let (from, to) = (p.from_table(g.at - reach), p.from_table(g.at + reach));
        let mut cuts: Vec<f32> = (0..outline.len())
            .filter_map(|i| geom::crossing(from, to, outline[i], outline[(i + 1) % outline.len()]))
            .map(|(t, _)| t)
            .collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-5);
        let pattern = p.id;
        let mut made = Vec::new();
        for w in cuts.windows(2) {
            let at = |t: f32| from + (to - from) * t;
            if !geom::point_in_polygon(at(0.5 * (w[0] + w[1])), &outline) {
                continue;
            }
            let ends = [at(w[0]), at(w[1])].map(|q| Json::Arr(vec![Json::f32(q.x), Json::f32(q.y)]));
            let args = Json::obj().with("pattern", pattern.into()).with("points", Json::Arr(ends.to_vec()));
            made.push(self.nested("line.add", &args)?.get("line").cloned().unwrap_or(Json::Null));
        }
        if made.is_empty() {
            return Err(CommandError::refused("that guideline does not cross the piece"));
        }
        Ok(Json::obj().with("lines", Json::Arr(made)))
    }

    pub(super) fn edit_table(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let place = |a: &Args<'_>, was: Vec2| -> Result<Vec2, CommandError> {
            let c = 10_000.0;
            Ok(v2(a.number("x", -c, c)?.unwrap_or(was.x), a.number("y", -c, c)?.unwrap_or(was.y)))
        };
        Some(match id {
            "guide.add" => (|| {
                let at = place(a, Vec2::ZERO)?;
                let id = self.add_guide(at, a.number("angle", -360.0, 360.0)?.unwrap_or(0.0))?;
                Ok(Json::obj().with("guide", id.into()))
            })(),
            "guide.along" => self.guide_along(a),
            "guide.offset" => self.guide_offset(a),
            "guide.trace" => self.guide_trace(a),
            "guide.move" => (|| {
                let c = 10_000.0;
                let d = v2(a.number("dx", -c, c)?.unwrap_or(0.0), a.number("dy", -c, c)?.unwrap_or(0.0));
                let along = a.number("by", -c, c)?.unwrap_or(0.0);
                let g = self.guide_mut(a.need_id("guide")?)?;
                if g.locked {
                    return Err(CommandError::refused("that guideline is locked"));
                }
                let (s, c) = g.angle.to_radians().sin_cos();
                let at = g.at + d + v2(-s, c) * along;
                if !on_table(at) {
                    return Err(CommandError::refused("that is beyond the table"));
                }
                g.at = at;
                Ok(Json::obj())
            })(),
            "guide.update" => (|| {
                let (angle, locked) = (a.number("angle", -360.0, 360.0)?, a.flag("locked")?);
                let g = self.guide_mut(a.need_id("guide")?)?;
                let at = place(a, g.at)?;
                (g.at, g.locked) = (at, locked.unwrap_or(g.locked));
                g.angle = angle.map_or(g.angle, |v| v.rem_euclid(180.0));
                Ok(Json::obj())
            })(),
            "guide.delete" => (|| {
                let id = a.need_id("guide")?;
                self.guide_mut(id)?;
                self.doc.more.guides.retain(|g| g.id != id);
                Ok(Json::obj())
            })(),
            "guide.clear" => {
                self.doc.more.guides.clear();
                Ok(Json::obj())
            }
            "table.lock" => (|| {
                let on = a.flag("locked")?.unwrap_or(true);
                match a.choice("what")? {
                    Some("outlines") => self.doc.patterns.iter_mut().for_each(|p| p.cutting.locked = on),
                    Some("guides") => self.doc.more.guides.iter_mut().for_each(|g| g.locked = on),
                    what => {
                        let guide = what == Some("baselines");
                        let lines = self.doc.patterns.iter_mut().flat_map(|p| p.inner.iter_mut());
                        lines.filter(|l| l.guide == guide).for_each(|l| l.locked = on);
                    }
                }
                Ok(Json::obj())
            })(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn fails(s: &mut Session, id: &str, args: &str) {
        let before = s.project_text();
        assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args}");
        assert_eq!(s.project_text(), before, "{id} {args}");
    }

    fn piece() -> (Session, Id) {
        let mut s = Session::new();
        let made = run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":400,"x":0,"y":0}"#);
        let id = made.get("pattern").and_then(Json::as_u32).unwrap();
        (s, id)
    }

    #[test]
    fn switches_are_kept_by_the_session_and_not_by_the_garment() {
        let (mut s, id) = piece();
        let before = s.project_text();
        run(&mut s, "table.show", r#"{"rulers":true,"names":false}"#);
        run(&mut s, "table.style", r#"{"style":"pieces"}"#);
        run(
            &mut s,
            "table.settings",
            r#"{"grid":25,"snap_grid":true,"ruler_unit":"in","origin_x":40,"font":14}"#,
        );
        assert_eq!(s.project_text(), before);
        let t = s.state().get("table").cloned().unwrap();
        let of = |k: &str| t.get("show").and_then(|s| s.get(k)).and_then(Json::as_bool).unwrap();
        assert!(of("rulers") && !of("names") && of("guides"));
        assert_eq!(t.get("grid").and_then(Json::as_f32), Some(25.0));
        assert_eq!(t.get("ruler_unit").and_then(Json::as_str), Some("in"));
        run(&mut s, "table.settings", r#"{"reset":true}"#);
        assert_eq!(s.desk.table, Table::default());
        fails(&mut s, "table.settings", r#"{"grid":0}"#);
        // What is framed is the box of the pieces, on the table.
        run(&mut s, "pattern.move", &format!(r#"{{"pattern":{id},"dx":300,"dy":0}}"#));
        let f = run(&mut s, "table.frame", "{}");
        let b: Vec<f32> = f.get("box").unwrap().as_array().unwrap().iter().filter_map(Json::as_f32).collect();
        assert_eq!(b, [200.0, -200.0, 400.0, 200.0]);
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{id}}}"#));
        assert!(run(&mut s, "table.frame", "{}").get("box").unwrap().is_null());
    }

    #[test]
    fn guidelines_are_drawn_moved_locked_repeated_and_traced() {
        let (mut s, id) = piece();
        let g = run(&mut s, "guide.add", r#"{"x":0,"y":50,"angle":180}"#)
            .get("guide")
            .and_then(Json::as_u32)
            .unwrap();
        assert_eq!(s.doc.more.guides[0].angle, 0.0);
        run(&mut s, "guide.offset", &format!(r#"{{"guide":{g},"distance":30,"count":3}}"#));
        let heights: Vec<f32> = s.doc.more.guides.iter().map(|g| g.at.y).collect();
        assert_eq!(heights, [50.0, 80.0, 110.0, 140.0]);
        run(&mut s, "guide.move", &format!(r#"{{"guide":{g},"by":10}}"#));
        assert_eq!(s.doc.more.guides[0].at.y, 60.0);
        let lines = run(&mut s, "guide.trace", &format!(r#"{{"guide":{g},"pattern":{id}}}"#));
        assert_eq!(lines.get("lines").unwrap().as_array().unwrap().len(), 1);
        let line = &s.doc.patterns[0].inner[0];
        assert!((geom::polyline_length(&line.polyline()) - 200.0).abs() < 0.2, "{:?}", line.polyline());
        run(&mut s, "table.lock", r#"{"what":"guides"}"#);
        fails(&mut s, "guide.move", &format!(r#"{{"guide":{g},"dy":10}}"#));
        run(&mut s, "table.lock", r#"{"what":"guides","locked":false}"#);
        run(&mut s, "guide.move", &format!(r#"{{"guide":{g},"dy":10}}"#));
        // Along the diagonal of the piece, by two of its corners.
        let (a, b) = (s.doc.patterns[0].points[0].id, s.doc.patterns[0].points[2].id);
        run(&mut s, "guide.along", &format!(r#"{{"pattern":{id},"point":{a},"to_point":{b}}}"#));
        let angle = s.doc.more.guides.last().unwrap().angle;
        assert!((angle - 400f32.atan2(200.0).to_degrees()).abs() < 0.01, "{angle}");
        // They travel with the garment.
        let text = s.project_text();
        let mut other = Session::new();
        other.load(&text).unwrap();
        assert_eq!(other.doc.more.guides, s.doc.more.guides);
        assert_eq!(other.project_text(), text);
        fails(&mut s, "guide.delete", r#"{"guide":9999}"#);
        fails(&mut s, "guide.offset", &format!(r#"{{"guide":{g},"distance":5000,"count":9}}"#));
        run(&mut s, "guide.delete", &format!(r#"{{"guide":{g}}}"#));
        assert_eq!(s.doc.more.guides.len(), 4);
        run(&mut s, "guide.clear", "{}");
        assert!(s.doc.more.guides.is_empty());
        run(&mut s, "edit.undo", "{}");
        assert_eq!(s.doc.more.guides.len(), 4);
    }

    #[test]
    fn the_outline_before_a_change_is_kept_until_it_is_let_go() {
        let (mut s, id) = piece();
        let corner = s.doc.patterns[0].points[0].id;
        for _ in 0..2 {
            run(&mut s, "point.move", &format!(r#"{{"pattern":{id},"point":{corner},"dx":-20,"dy":0}}"#));
        }
        let kept = &s.desk.table.before;
        assert_eq!((kept.len(), kept[0].1[0]), (1, v2(-100.0, -200.0)));
        run(&mut s, "table.forget-outlines", "{}");
        assert!(s.desk.table.before.is_empty());
    }

    #[test]
    fn locks_reach_only_what_they_name() {
        let (mut s, id) = piece();
        for y in [0, 50] {
            run(&mut s, "line.add", &format!(r#"{{"pattern":{id},"points":[[-50,{y}],[50,{y}]]}}"#));
        }
        let first = s.doc.patterns[0].inner[0].id;
        run(&mut s, "line.update", &format!(r#"{{"line":{first},"guide":true}}"#));
        run(&mut s, "table.lock", r#"{"what":"baselines"}"#);
        let locked = |s: &Session| s.doc.patterns[0].inner.iter().map(|l| l.locked).collect::<Vec<_>>();
        assert_eq!(locked(&s), [true, false]);
        run(&mut s, "table.lock", r#"{"what":"baselines","locked":false}"#);
        run(&mut s, "table.lock", r#"{"what":"lines"}"#);
        assert_eq!(locked(&s), [false, true]);
        run(&mut s, "table.lock", r#"{"what":"outlines"}"#);
        assert!(s.doc.patterns[0].cutting.locked);
    }
}
