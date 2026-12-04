//! What the simulation is told about pieces for a while: some made much stiffer, some left out of it
//! (with their seams switched off, or not) and brought back.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{Document, Id};
use cc_core::json::Json;
use std::borrow::Cow;

impl Session {
    /// The garment the cloth is cut from: in the size that is worn, without the pieces left out of the
    /// simulation and what hangs from them alone.
    pub(super) fn cloth_doc(&self) -> Cow<'_, Document> {
        let worn = self.doc.as_worn();
        if self.doc.sim.held_out.is_empty() {
            return worn;
        }
        let mut doc = worn.into_owned();
        let out = doc.sim.held_out.clone();
        doc.patterns.retain(|p| !out.contains(&p.id));
        doc.drop_dangling_seams();
        Cow::Owned(doc)
    }

    pub(super) fn edit_simulating(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "sim.strengthen" => self.strengthen(a),
            "sim.leave-out" => self.leave_out(a),
            "sim.bring-in" => self.bring_in(a),
            _ => return None,
        })
    }

    /// The cloth about to be cut again keeps hanging as it does, each piece where it was.
    fn keep_hanging(&mut self) {
        if let Some(old) = self.cloth.take().filter(|c| c.time > 0.0) {
            self.carried = Some((old, Vec::new()));
        }
    }

    fn named_pieces(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let ids = a.ids("patterns", 2_000)?;
        if ids.is_empty() {
            return Err(CommandError::bad("name the pieces"));
        }
        for &id in &ids {
            self.pattern(id)?;
        }
        Ok(ids)
    }

    /// Strengthens pieces, or gives them back their fabric's stiffness; without `on`, the first piece
    /// named says which: the same command does and undoes it.
    fn strengthen(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.named_pieces(a)?;
        let list = &mut self.doc.sim.strengthened;
        let on = a.flag("on")?.unwrap_or(!list.contains(&ids[0]));
        list.retain(|id| !ids.contains(id));
        if on {
            list.extend(&ids);
            list.sort_unstable();
        }
        Ok(Json::obj().with("strengthened", on.into()))
    }

    /// Takes pieces out of the simulation; with `seams`, switches off their seams too, to be switched
    /// on again when the pieces come back.
    fn leave_out(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.named_pieces(a)?;
        if a.flag("seams")?.unwrap_or(false) {
            let sim = &mut self.doc.sim;
            for s in self
                .doc
                .seams
                .iter_mut()
                .filter(|s| s.active && (ids.contains(&s.a.pattern) || ids.contains(&s.b.pattern)))
            {
                s.active = false;
                sim.muted.push(s.id);
            }
            sim.muted.sort_unstable();
        }
        let out = &mut self.doc.sim.held_out;
        out.extend(ids.iter().filter(|id| !out.contains(id)).copied().collect::<Vec<_>>());
        out.sort_unstable();
        if self.doc.patterns.iter().all(|p| out.contains(&p.id)) {
            return Err(CommandError::refused("at least one piece has to stay in the simulation"));
        }
        let count = out.len();
        self.keep_hanging();
        Ok(Json::obj().with("out", count.into()))
    }

    /// Brings pieces back into the simulation, and the seams that were switched off with them, unless
    /// the piece at their other side is still out.
    fn bring_in(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.named_pieces(a)?;
        let sim = &mut self.doc.sim;
        sim.held_out.retain(|id| !ids.contains(id));
        let (out, muted) = (sim.held_out.clone(), sim.muted.clone());
        let mut back = Vec::new();
        for s in self.doc.seams.iter_mut().filter(|s| muted.contains(&s.id)) {
            let (x, y) = (s.a.pattern, s.b.pattern);
            if (ids.contains(&x) || ids.contains(&y)) && !out.contains(&x) && !out.contains(&y) {
                s.active = true;
                back.push(s.id);
            }
        }
        sim.muted.retain(|id| !back.contains(id));
        self.keep_hanging();
        Ok(Json::obj().with("seams", back.len().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::v2;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        assert_eq!(&cc_core::project::read(&s.project_text()).unwrap(), s.doc(), "after {id}");
        out
    }

    fn fails(s: &mut Session, id: &str, args: &str) {
        let before = s.doc().clone();
        assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args} should fail");
        assert_eq!(*s.doc(), before);
    }

    /// A strip of 60 by 600 of a very stretchy, heavy cloth hanging from its top corners: how long it
    /// hangs.
    fn hangs(strengthen: bool) -> f32 {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":15}"#);
        let fabric = s.doc().fabrics[0].id;
        run(
            &mut s,
            "fabric.update",
            &format!(r#"{{"fabric":{fabric},"stretch_weft":0,"stretch_warp":0,"weight":600}}"#),
        );
        run(&mut s, "pattern.add-rectangle", r#"{"width":60,"height":600}"#);
        let p = s.doc().patterns[0].id;
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{p},"x":400,"y":1500,"z":700}}"#));
        for x in [-28, 28] {
            run(&mut s, "pin.add", &format!(r#"{{"pattern":{p},"x":{x},"y":298}}"#));
        }
        if strengthen {
            run(&mut s, "sim.strengthen", &format!(r#"{{"patterns":[{p}]}}"#));
            assert_eq!(s.doc().sim.strengthened, [p]);
        }
        run(&mut s, "sim.step", r#"{"frames":150}"#);
        let cloth = s.cloth().unwrap();
        cloth.point_at(p, v2(0.0, 298.0)).unwrap().y - cloth.point_at(p, v2(0.0, -298.0)).unwrap().y
    }

    #[test]
    fn a_strengthened_piece_holds_its_shape_and_toggles_back() {
        // Its fabric stretches a long way; strengthened, the strip keeps its length.
        let (soft, stiff) = (hangs(false), hangs(true));
        assert!(soft > 625.0 && stiff < 606.0, "{soft} {stiff}");
        let mut s = Session::new();
        run(&mut s, "pattern.add-rectangle", r#"{"width":100,"height":100}"#);
        let p = s.doc().patterns[0].id;
        let args = format!(r#"{{"patterns":[{p}]}}"#);
        run(&mut s, "sim.strengthen", &args);
        run(&mut s, "sim.strengthen", &args);
        assert!(s.doc().sim.strengthened.is_empty());
        fails(&mut s, "sim.strengthen", r#"{"patterns":[99999]}"#);
        // Deleted, a piece is no longer strengthened.
        run(&mut s, "sim.strengthen", &args);
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{p}}}"#));
        assert!(s.doc().sim.strengthened.is_empty());
    }

    #[test]
    fn pieces_left_out_are_not_simulated_and_come_back_with_their_seams() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
        let ids: Vec<Id> = s.doc().patterns.iter().map(|p| p.id).collect();
        let sleeve = ids[2];
        let theirs = |s: &Session| {
            s.doc()
                .seams
                .iter()
                .filter(|x| x.a.pattern == sleeve || x.b.pattern == sleeve)
                .map(|x| x.active)
                .collect::<Vec<_>>()
        };
        let whole = s.ensure_cloth().unwrap().pieces.len();
        // Only the piece: its seams stay switched on, and the cloth is cut without it.
        run(&mut s, "sim.leave-out", &format!(r#"{{"patterns":[{sleeve}]}}"#));
        assert!(theirs(&s).iter().all(|&on| on));
        let cloth = s.ensure_cloth().unwrap();
        assert_eq!(cloth.pieces.len(), whole - 1);
        assert!(cloth.pieces.iter().all(|p| p.pattern != sleeve));
        // The rest keeps hanging where it was while the sleeve goes and comes back.
        run(&mut s, "sim.step", r#"{"frames":30}"#);
        let front = ids[0];
        let hung = s.cloth().unwrap().point_at(front, v2(0.0, 0.0)).unwrap();
        run(&mut s, "sim.bring-in", &format!(r#"{{"patterns":[{sleeve}]}}"#));
        let cloth = s.cloth().expect("the cloth was carried over");
        assert!(cloth.time > 0.0 && cloth.point_at(front, v2(0.0, 0.0)).unwrap().distance(hung) < 1.0);
        assert_eq!(s.ensure_cloth().unwrap().pieces.len(), whole);
        // With its seams: they are switched off, and on again when it comes back.
        run(&mut s, "sim.leave-out", &format!(r#"{{"patterns":[{sleeve}],"seams":true}}"#));
        let off = theirs(&s);
        assert!(!off.is_empty() && off.iter().all(|&on| !on));
        assert_eq!(s.doc().sim.muted.len(), off.len());
        let out = run(&mut s, "sim.bring-in", &format!(r#"{{"patterns":[{sleeve}]}}"#));
        assert_eq!(out.get("seams").and_then(Json::as_u32), Some(off.len() as u32));
        assert!(theirs(&s).iter().all(|&on| on) && s.doc().sim.muted.is_empty());
        // Every piece out is refused.
        let all = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        fails(&mut s, "sim.leave-out", &format!(r#"{{"patterns":[{all}]}}"#));
        fails(&mut s, "sim.bring-in", r#"{"patterns":[]}"#);
    }
}
