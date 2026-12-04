//! Commands on puckering: the wrinkles a tight seam or a gathered line leaves in the cloth beside it,
//! along part of an outline, a line inside a piece, or a seam.

use super::super::Session;
use super::{done, ids_json, refused};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::project::clean_name;
use cc_core::trims::{ranges, Face, Pucker, PuckerLook, Run, Sides, StyleKind, MAX_TRIMS};

macro_rules! set {
    ($place:expr, $value:expr) => {
        if let Some(v) = $value {
            $place = v;
        }
    };
}

impl Session {
    pub(super) fn edit_puckers(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "puckering.add" => self.pucker_add(a),
            "puckering.add-seam" => self.pucker_add_seam(a),
            "puckering.update" => self.pucker_update(a),
            "puckering.delete" => self.pucker_delete(a),
            "puckering-style.update" => self.pucker_style(a),
            _ => return None,
        })
    }

    pub(super) fn query_puckers(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "puckering.same" => self.pucker_same(a),
            _ => return None,
        })
    }

    /// A puckering's name: `Puckering 1`, `Puckering 2`, the first number free.
    fn pucker_name(&self) -> String {
        let word = self.language.name("Puckering");
        let taken = |n: &String| self.doc.trims.puckers.iter().any(|x| &x.name == n);
        (1..).map(|n| format!("{word} {n}")).find(|n| !taken(n)).unwrap_or_else(|| word.to_string())
    }

    fn push_pucker(&mut self, a: &Args<'_>, run: Run, sides: Sides) -> Result<Id, CommandError> {
        self.room_for(self.doc.trims.puckers.len())?;
        let style = self.style_arg(a, StyleKind::Pucker)?;
        let (id, name) = (self.doc.new_id(), self.pucker_name());
        self.doc.trims.puckers.push(Pucker {
            id,
            name,
            run,
            style,
            extend: [false; 2],
            offset: 0.0,
            within: false,
            lift: 0.0,
            sides,
        });
        Ok(id)
    }

    fn pucker_add(&mut self, a: &Args<'_>) -> CommandResult {
        let run = self.run_arg(a)?;
        let id = self.push_pucker(a, run, Sides::One)?;
        let length = run.length(self.pattern(run.pattern)?);
        Ok(Json::obj().with("puckering", id.into()).with("length", length.into()))
    }

    /// Along a seam: on both the pieces it joins, beside the seam on each.
    fn pucker_add_seam(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("seam")?;
        let seam = self.doc.seam(id).ok_or_else(|| CommandError::not_found("seam", id))?.clone();
        let (x, y) = (a.number("from", 0.0, 1.0)?.unwrap_or(0.0), a.number("to", 0.0, 1.0)?.unwrap_or(1.0));
        let (from, to) = (x.min(y), x.max(y));
        let mut made = Vec::new();
        for (k, (edge, span)) in seam.sides().into_iter().enumerate() {
            // Walking along one side the other is met backwards, unless the seam is flipped.
            let (u, v) = if k == 0 || seam.flip { (from, to) } else { (1.0 - to, 1.0 - from) };
            let at = |t: f32| span[0] + (span[1] - span[0]) * t;
            let run =
                Run { pattern: edge.pattern, from: edge.point, from_at: at(u), to: edge.point, to_at: at(v) };
            let run = self.checked(run)?;
            made.push(self.push_pucker(a, run, Sides::One)?);
        }
        Ok(Json::obj().with("puckering", ids_json(&made)))
    }

    fn puckers_arg(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let ids = a.ids("puckering", MAX_TRIMS)?;
        if ids.is_empty() {
            return Err(CommandError::bad("say which puckering"));
        }
        match ids.iter().find(|&&id| !self.doc.trims.puckers.iter().any(|x| x.id == id)) {
            Some(&id) => Err(CommandError::not_found("puckering", id)),
            None => Ok(ids),
        }
    }

    fn pucker_update(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.puckers_arg(a)?;
        let style = if a.has("style") { Some(self.style_arg(a, StyleKind::Pucker)?) } else { None };
        let sides = a.choice("sides")?.and_then(Sides::from_key);
        let (lo, hi) = ranges::OFFSET;
        let offset = a.number("offset", lo, hi)?;
        let lift = a.number("lift", ranges::LIFT.0, ranges::LIFT.1)?;
        let name = a.text("name")?.map(clean_name);
        if name.is_some() && ids.len() > 1 {
            return Err(refused("each puckering has a name of its own: rename one at a time"));
        }
        for id in ids {
            let i = self.doc.trims.puckers.iter().position(|x| x.id == id).expect("it was just found");
            let run = self.moved_run(a, self.doc.trims.puckers[i].run)?;
            let inner = run.inner(self.pattern(run.pattern)?);
            if sides.is_some_and(|s| s != Sides::One) && !inner {
                return Err(refused("along the outline puckering is always on the inside"));
            }
            let x = &mut self.doc.trims.puckers[i];
            x.run = run;
            set!(x.style, style);
            set!(x.sides, sides);
            set!(x.offset, offset);
            set!(x.lift, lift);
            set!(x.name, name.clone());
            set!(x.within, a.flag("within")?);
            set!(x.extend[0], a.flag("extend_start")?);
            set!(x.extend[1], a.flag("extend_end")?);
        }
        done()
    }

    fn pucker_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.puckers_arg(a)?;
        self.doc.trims.puckers.retain(|x| !ids.contains(&x.id));
        Ok(Json::obj().with("removed", ids.len().into()))
    }

    /// Every puckering that is as the one given: same style, side, offset, height and ends.
    fn pucker_same(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("puckering")?;
        let all = &self.doc.trims.puckers;
        let like = all.iter().find(|x| x.id == id).ok_or_else(|| CommandError::not_found("puckering", id))?;
        let key = |x: &Pucker| (x.style, x.sides, x.offset, x.within, x.lift, x.extend);
        let same: Vec<Id> = all.iter().filter(|x| key(x) == key(like)).map(|x| x.id).collect();
        Ok(Json::obj().with("puckering", ids_json(&same)))
    }

    fn pucker_style(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.style_arg(a, StyleKind::Pucker)?;
        let look = a.choice("look")?.and_then(PuckerLook::from_key);
        let s = self.doc.trims.pucker_styles.iter_mut().find(|s| s.id == id).expect("it was just found");
        set!(s.name, a.text("name")?.map(clean_name));
        // A fabric chosen brings its own wrinkles; what is typed with it is kept over them.
        if let Some(look) = look {
            s.wear(look);
        }
        set!(s.width, a.number("width", ranges::PUCKER_WIDTH.0, ranges::PUCKER_WIDTH.1)?);
        set!(s.density, a.number("density", ranges::PUCKER_DENSITY.0, ranges::PUCKER_DENSITY.1)?);
        set!(s.intensity, a.number("intensity", ranges::PUCKER_INTENSITY.0, ranges::PUCKER_INTENSITY.1)?);
        set!(s.face, a.choice("face")?.and_then(Face::from_key));
        done()
    }
}

#[cfg(test)]
mod tests {
    use crate::session::Session;
    use cc_core::doc::Id;
    use cc_core::json::Json;
    use cc_core::math::Vec3;

    /// Runs a command; the garment saved and read back is the same.
    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        assert_eq!(&cc_core::project::read(&s.project_text()).unwrap(), s.doc(), "after {id}");
        out
    }

    fn fails(s: &mut Session, id: &str, args: &str) {
        let before = s.doc().clone();
        assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args} was accepted");
        assert_eq!(s.doc(), &before, "{id} changed something");
    }

    fn id_of(j: &Json, key: &str) -> Id {
        j.get(key).and_then(Json::as_u32).unwrap_or_else(|| panic!("no {key}"))
    }

    /// A rectangle of 200 by 300 facing the viewer at z 700, its middle 1100 up, without gravity. Its
    /// edges, from the bottom, go right, up, left and down.
    fn sheet() -> (Session, Id, Vec<Id>) {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":20,"gravity":0}"#);
        run(&mut s, "avatar.set", r#"{"visible":false}"#);
        run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#);
        let p = s.doc().patterns[0].clone();
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{},"y":1100,"z":700}}"#, p.id));
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        (s, p.id, p.points.iter().map(|q| q.id).collect())
    }

    /// The points of the bands drawn for a puckering.
    fn band(s: &mut Session, id: Id) -> Vec<Vec3> {
        let parts = s.trim_parts(false);
        parts
            .iter()
            .filter(|x| x.kind == "puckering" && x.id == id)
            .flat_map(|x| x.surface.positions.clone())
            .collect()
    }

    fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
        points.iter().fold((points[0], points[0]), |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }

    /// How many times the band rises along its length, on its middle line: wrinkles counted.
    fn wrinkles(points: &[Vec3], y: f32) -> usize {
        let mut middle: Vec<Vec3> = points.iter().copied().filter(|p| (p.y - y).abs() < 0.3).collect();
        middle.sort_by(|a, b| a.x.total_cmp(&b.x));
        middle.dedup_by(|a, b| (a.x - b.x).abs() < 1e-3);
        let z: Vec<f32> = middle.iter().map(|p| p.z).collect();
        (1..z.len().saturating_sub(1))
            .filter(|&k| z[k] > z[k - 1] && z[k] >= z[k + 1] && z[k] > 700.5)
            .count()
    }

    #[test]
    fn puckering_is_a_band_of_wrinkles_beside_its_line() {
        let (mut s, p, e) = sheet();
        let add = run(&mut s, "puckering.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, e[0]));
        let x = id_of(&add, "puckering");
        assert_eq!(s.doc().trims.puckers[0].name, "Puckering 1");
        // Cotton: a band 10 mm wide just inside the hem (y 950), wrinkles 0.8 mm high, 14 in 100 mm.
        let points = band(&mut s, x);
        let (lo, hi) = bounds(&points);
        assert!((lo.x + 100.0).abs() < 1.0 && (hi.x - 100.0).abs() < 1.0, "{lo:?} {hi:?}");
        assert!((lo.y - 950.0).abs() < 0.5 && (hi.y - 960.0).abs() < 0.5, "{lo:?} {hi:?}");
        // On both faces, standing off the cloth by its half thickness and as high as the wrinkles go.
        assert!(
            (hi.z - 700.0 - 0.35 - 0.8).abs() < 0.1 && (lo.z - 700.0 + 0.35 + 0.8).abs() < 0.1,
            "{lo:?} {hi:?}"
        );
        let n = wrinkles(&points, 955.0);
        assert!((27..=29).contains(&n), "{n} wrinkles in 200 mm");
        // Denim: wider, fewer, higher; on the front only.
        run(&mut s, "puckering-style.update", r#"{"style":0,"look":"denim","face":"front"}"#);
        let points = band(&mut s, x);
        let (lo, hi) = bounds(&points);
        assert!((hi.y - 964.0).abs() < 0.5 && lo.z > 700.0 && (hi.z - 700.0 - 0.35 - 1.4).abs() < 0.1);
        assert!((17..=19).contains(&wrinkles(&points, 957.0)));
        // Typed over the preset.
        run(&mut s, "puckering-style.update", r#"{"style":0,"density":30,"intensity":2,"width":20}"#);
        let points = band(&mut s, x);
        assert!((bounds(&points).1.y - 970.0).abs() < 0.5 && (59..=61).contains(&wrinkles(&points, 960.0)));
        fails(&mut s, "puckering-style.update", r#"{"style":0,"width":100}"#);
        fails(&mut s, "puckering-style.update", r#"{"style":0,"look":"silk"}"#);
        // Moved off its line by 15 mm, off the cloth by 2, and with its width counted in the offset.
        run(&mut s, "puckering.update", &format!(r#"{{"puckering":[{x}],"offset":15,"lift":2}}"#));
        let (lo, hi) = bounds(&band(&mut s, x));
        assert!((lo.y - 965.0).abs() < 0.5 && (hi.y - 985.0).abs() < 0.5 && hi.z > 700.0 + 0.35 + 2.0 + 1.9);
        run(&mut s, "puckering.update", &format!(r#"{{"puckering":[{x}],"within":true,"lift":0}}"#));
        let (lo, hi) = bounds(&band(&mut s, x));
        assert!((lo.y - 950.0).abs() < 0.5 && (hi.y - 970.0).abs() < 0.5, "{lo:?} {hi:?}");
        // Only on the inside of an outline.
        fails(&mut s, "puckering.update", &format!(r#"{{"puckering":[{x}],"sides":"both"}}"#));
        // Its ends moved: half the hem.
        run(&mut s, "puckering.update", &format!(r#"{{"puckering":[{x}],"from":0.5}}"#));
        let (lo, _) = bounds(&band(&mut s, x));
        assert!(lo.x > -2.0, "{lo:?}");
        run(&mut s, "puckering.update", &format!(r#"{{"puckering":[{x}],"name":"Hem"}}"#));
        assert_eq!(s.doc().trims.puckers[0].name, "Hem");
        // Hidden with every puckering, and back.
        run(&mut s, "trims.show", r#"{"what":"puckering","visible":false}"#);
        assert!(band(&mut s, x).is_empty());
        run(&mut s, "trims.show", r#"{"what":"puckering","visible":true}"#);
        assert!(!band(&mut s, x).is_empty());
        run(&mut s, "puckering.delete", &format!(r#"{{"puckering":[{x}]}}"#));
        fails(&mut s, "puckering.delete", &format!(r#"{{"puckering":[{x}]}}"#));
        assert!(s.doc().trims.puckers.is_empty());
    }

    #[test]
    fn puckering_goes_along_lines_inside_and_seams_and_has_styles() {
        let (mut s, p, e) = sheet();
        // A line across the middle, and puckering on both its sides, carried to the outline.
        let line = run(&mut s, "line.add", &format!(r#"{{"pattern":{p},"points":[[-60,0],[60,0]]}}"#));
        let line = id_of(&line, "line");
        // A line inside is cut into the mesh: the cloth is made again.
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let first = s.doc().pattern(p).unwrap().inner.iter().find(|l| l.id == line).unwrap().points[0].id;
        let x = id_of(
            &run(&mut s, "puckering.add", &format!(r#"{{"pattern":{p},"point":{first}}}"#)),
            "puckering",
        );
        let (lo, hi) = bounds(&band(&mut s, x));
        assert!(hi.y - lo.y < 11.0 && (hi.x - lo.x - 120.0).abs() < 1.5, "{lo:?} {hi:?}");
        run(
            &mut s,
            "puckering.update",
            &format!(r#"{{"puckering":[{x}],"sides":"both","extend_start":true,"extend_end":true}}"#),
        );
        let (lo, hi) = bounds(&band(&mut s, x));
        assert!((hi.y - lo.y - 20.0).abs() < 0.6 && (hi.x - lo.x - 200.0).abs() < 1.5, "{lo:?} {hi:?}");
        // Styles: a new one, given to it; one in use is not deleted; reset; saved and opened again.
        let style = id_of(&run(&mut s, "trim-style.add", r#"{"kind":"puckering"}"#), "style");
        assert_eq!(s.doc().trims.pucker_styles[1].name, "Puckering 1");
        run(&mut s, "trim-style.assign", &format!(r#"{{"kind":"puckering","style":{style},"items":[{x}]}}"#));
        run(&mut s, "puckering-style.update", &format!(r#"{{"style":{style},"look":"leather"}}"#));
        assert_eq!(s.doc().trims.puckers[0].style, style);
        fails(&mut s, "trim-style.delete", &format!(r#"{{"kind":"puckering","style":{style}}}"#));
        let saved = run(&mut s, "trim-style.save", &format!(r#"{{"kind":"puckering","style":{style}}}"#));
        run(&mut s, "trim-style.reset", &format!(r#"{{"kind":"puckering","style":{style}}}"#));
        assert_eq!(s.doc().trims.pucker_style(style).width, 10.0);
        let text = saved.get("text").and_then(Json::as_str).unwrap().to_string();
        let args = Json::obj()
            .with("kind", Json::str("puckering"))
            .with("style", style.into())
            .with("text", Json::str(&text));
        s.execute("trim-style.open", &args).unwrap();
        assert_eq!(s.doc().trims.pucker_style(style).width, 12.0, "leather again");
        let made = run(&mut s, "trim-style.assign-new", &format!(r#"{{"kind":"puckering","items":[{x}]}}"#));
        assert_eq!(s.doc().trims.puckers[0].style, id_of(&made, "style"));
        let copy = id_of(
            &run(&mut s, "trim-style.copy", &format!(r#"{{"kind":"puckering","style":{style}}}"#)),
            "style",
        );
        assert_eq!(s.doc().trims.pucker_style(copy).width, 12.0);
        // A seam: puckering on both its pieces, and the like found.
        run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#);
        let q = s.doc().patterns[1].clone();
        let seam = run(
            &mut s,
            "seam.add",
            &format!(
                r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{},"point_b":{}}}"#,
                e[1], q.id, q.points[3].id
            ),
        );
        let seam = id_of(&seam, "seam");
        let two = run(&mut s, "puckering.add-seam", &format!(r#"{{"seam":{seam}}}"#));
        let two: Vec<Id> = two
            .get("puckering")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .map(|v| v.as_u32().unwrap())
            .collect();
        let on: Vec<Id> = two
            .iter()
            .map(|id| s.doc().trims.puckers.iter().find(|x| x.id == *id).unwrap().run.pattern)
            .collect();
        assert_eq!(on, vec![p, q.id]);
        let same = run(&mut s, "puckering.same", &format!(r#"{{"puckering":{}}}"#, two[0]));
        assert_eq!(same.get("puckering").and_then(Json::as_array).unwrap().len(), 2);
        // A copy of the piece has its puckering.
        run(&mut s, "pattern.duplicate", &format!(r#"{{"pattern":{p}}}"#));
        assert_eq!(s.doc().trims.puckers.len(), 5);
        // The piece goes, and so does what was on it.
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{p}}}"#));
        assert!(s.doc().trims.puckers.iter().all(|x| x.run.pattern != p));
    }
}
