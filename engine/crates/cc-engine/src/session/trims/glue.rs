//! Commands on glue: a piece bonded over an area to another it lies on, on the pattern table.

use super::super::Session;
use super::{done, refused};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::limits;
use cc_core::geom;
use cc_core::glue::{ranges, Glue};
use cc_core::json::Json;
use cc_core::math::v2;
use cc_core::project::clean_name;
use cc_core::trims::MAX_TRIMS;

impl Session {
    pub(super) fn edit_glue(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "glue.add" => self.glue_add(a),
            "glue.update" => self.glue_update(a),
            "glue.delete" => self.glue_delete(a),
            "glue.flip" => self.glue_flip(a),
            "glue.turn" => self.glue_turn(a),
            _ => return None,
        })
    }

    fn glue_index(&self, a: &Args<'_>) -> Result<usize, CommandError> {
        let id = a.need_id("glue")?;
        self.doc
            .trims
            .glues
            .iter()
            .position(|g| g.id == id)
            .ok_or_else(|| CommandError::not_found("glue", id))
    }

    /// Glues a piece where it lies over another on the table: all of it, or the closed shape inside it
    /// that a point is in or that is named.
    fn glue_add(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.trims.glues.len() >= MAX_TRIMS {
            return Err(refused("the garment already has as much glue as it can hold"));
        }
        let piece = self.pattern(a.need_id("pattern")?)?.clone();
        let c = limits::COORD;
        let at = match (a.number("x", -c, c)?, a.number("y", -c, c)?) {
            (Some(x), Some(y)) => Some(v2(x, y)),
            _ => None,
        };
        let shape = match a.id("shape")? {
            Some(id) => {
                if !piece.inner.iter().any(|l| l.id == id && l.closed) {
                    return Err(CommandError::not_found("closed shape of that pattern", id));
                }
                Some(id)
            }
            // A click inside a closed shape of the piece glues that shape.
            None => at.and_then(|q| {
                let probe = |l: &&cc_core::doc::Inner| {
                    let g = Glue { shape: Some(l.id), ..blank() };
                    l.closed && !l.hole && geom::point_in_polygon(q, &g.area(&piece))
                };
                piece.inner.iter().find(probe).map(|l| l.id)
            }),
        };
        let mut glue = Glue { piece: piece.id, shape, ..blank() };
        let area = glue.area(&piece);
        if area.len() < 3 {
            return Err(refused("there is no area there to glue"));
        }
        // The piece under it on the table: under the point clicked, or under the middle of the area.
        let (lo, hi) = geom::bounds(&area);
        let middle = piece.to_table(at.unwrap_or((lo + hi) * 0.5));
        let base = match a.id("base")? {
            Some(id) => self.pattern(id)?.id,
            None => {
                let under = |p: &&cc_core::doc::Pattern| {
                    p.id != piece.id && geom::point_in_polygon(p.from_table(middle), &p.outline())
                };
                let found = self.doc.patterns.iter().find(under).map(|p| p.id);
                found.ok_or_else(|| {
                    refused("nothing lies under it on the table: lay it over the piece to glue it to")
                })?
            }
        };
        if base == piece.id {
            return Err(refused("a piece is not glued to itself"));
        }
        if self.doc.trims.glues.iter().any(|g| g.piece == piece.id && g.shape == shape) {
            return Err(refused("that area is glued already"));
        }
        let word = self.language.name("Glue");
        let taken = |n: &String| self.doc.trims.glues.iter().any(|g| &g.name == n);
        glue.name = (1..).map(|n| format!("{word} {n}")).find(|n| !taken(n)).unwrap_or_default();
        (glue.id, glue.base) = (self.doc.new_id(), base);
        let id = glue.id;
        self.doc.trims.glues.push(glue);
        Ok(Json::obj().with("glue", id.into()).with("base", base.into()))
    }

    fn glue_update(&mut self, a: &Args<'_>) -> CommandResult {
        let i = self.glue_index(a)?;
        let strength = a.number("strength", ranges::STRENGTH.0, ranges::STRENGTH.1)?;
        let thickness = a.number("thickness", ranges::THICKNESS.0, ranges::THICKNESS.1)?;
        let g = &mut self.doc.trims.glues[i];
        if let Some(name) = a.text("name")? {
            g.name = clean_name(name);
        }
        g.strength = strength.unwrap_or(g.strength);
        g.thickness = thickness.unwrap_or(g.thickness);
        done()
    }

    fn glue_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let i = self.glue_index(a)?;
        self.doc.trims.glues.remove(i);
        done()
    }

    /// Sees the bond in a mirror across its area's middle: left for right, or top for bottom.
    fn glue_flip(&mut self, a: &Args<'_>) -> CommandResult {
        let i = self.glue_index(a)?;
        let k = match a.choice("axis")? {
            Some("vertical") => 1,
            _ => 0,
        };
        self.doc.trims.glues[i].flip[k] ^= true;
        done()
    }

    /// Turns the glued piece on the table about the middle of its area: its bond turns with it.
    fn glue_turn(&mut self, a: &Args<'_>) -> CommandResult {
        let g = self.doc.trims.glues[self.glue_index(a)?].clone();
        let degrees = match a.choice("by")? {
            Some("ccw-90") => 90.0,
            Some("cw-90") => -90.0,
            Some("ccw-45") => 45.0,
            Some("cw-45") => -45.0,
            _ => return Err(CommandError::bad("say which way to turn it")),
        };
        let piece = self.pattern(g.piece)?.clone();
        let (lo, hi) = geom::bounds(&g.area(&piece));
        let pivot = piece.to_table((lo + hi) * 0.5);
        let p = self.doc.pattern_mut(g.piece).ok_or_else(|| CommandError::not_found("pattern", g.piece))?;
        p.rotation = (p.rotation + degrees).rem_euclid(360.0);
        // The middle of the area stays where it was on the table.
        p.position += pivot - p.to_table((lo + hi) * 0.5);
        done()
    }
}

/// A glue with nothing said of it yet.
fn blank() -> Glue {
    Glue {
        id: 0,
        name: String::new(),
        piece: 0,
        base: 0,
        shape: None,
        strength: 80.0,
        thickness: 0.0,
        flip: [false; 2],
    }
}

#[cfg(test)]
mod tests {
    use crate::session::Session;
    use cc_core::doc::Id;
    use cc_core::json::Json;
    use cc_core::math::{v2, Vec2, Vec3};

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

    /// Where a point of a piece is in the room, between the points of the mesh.
    fn exact(s: &Session, pattern: Id, p: Vec2) -> Vec3 {
        let cloth = s.cloth().unwrap();
        let piece = cloth.pieces.iter().find(|x| x.pattern == pattern).unwrap();
        let positions = cloth.positions_mm();
        let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
        for t in &cloth.triangles[range] {
            let [a, b, c] = t.map(|i| cloth.flat[i as usize]);
            let area = (b - a).cross(c - a);
            let w = [(b - p).cross(c - p) / area, (c - p).cross(a - p) / area, (a - p).cross(b - p) / area];
            if w.iter().all(|w| *w >= -1e-4) {
                return (0..3).fold(Vec3::ZERO, |sum, k| sum + positions[t[k] as usize] * w[k]);
            }
        }
        panic!("the point is not on the piece");
    }

    /// A panel of 300 by 300 hung by its top corners at z 700, and a pocket of 100 by 100 laid over its
    /// middle on the table but hanging in the room 200 mm in front of it and higher.
    fn panel_and_pocket() -> (Session, Id, Id) {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":15}"#);
        run(&mut s, "avatar.set", r#"{"visible":false}"#);
        run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":300}"#);
        run(&mut s, "pattern.add-rectangle", r#"{"width":100,"height":100}"#);
        let (panel, pocket) = (s.doc().patterns[0].clone(), s.doc().patterns[1].clone());
        let to = panel.position;
        run(&mut s, "pattern.move", &format!(r#"{{"pattern":{},"x":{},"y":{}}}"#, pocket.id, to.x, to.y));
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{},"y":1100,"z":700}}"#, panel.id));
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{},"y":1300,"z":900}}"#, pocket.id));
        for x in [-150, 150] {
            run(&mut s, "pin.add", &format!(r#"{{"pattern":{},"x":{x},"y":150}}"#, panel.id));
        }
        (s, panel.id, pocket.id)
    }

    /// How far a point of the pocket hangs from the place of the panel it should be on.
    fn off(s: &Session, pocket: Id, panel: Id, on_pocket: Vec2, on_panel: Vec2) -> f32 {
        exact(s, pocket, on_pocket).distance(exact(s, panel, on_panel))
    }

    #[test]
    fn a_glued_pocket_lies_on_its_panel_where_it_lies_on_the_table() {
        let (mut s, panel, pocket) = panel_and_pocket();
        let add = run(&mut s, "glue.add", &format!(r#"{{"pattern":{pocket},"x":0,"y":0}}"#));
        let glue = id_of(&add, "glue");
        assert_eq!(id_of(&add, "base"), panel);
        assert_eq!(s.doc().trims.glues[0].name, "Glue 1");
        run(&mut s, "sim.step", r#"{"frames":120}"#);
        // Its middle on the panel's middle, its corner on the panel 50 mm right and up from it, and a
        // thickness and a gap off it: half of each cloth and a millimetre.
        for at in [v2(0.0, 0.0), v2(40.0, 40.0), v2(-40.0, -40.0)] {
            let d = off(&s, pocket, panel, at, at);
            assert!((d - 1.4).abs() < 1.0, "{at:?}: {d} mm off");
        }
        // On the panel's face, towards the viewer, not behind it.
        assert!(exact(&s, pocket, v2(0.0, 0.0)).z > exact(&s, panel, v2(0.0, 0.0)).z);
        // Thicker: as much further off.
        run(
            &mut s,
            "glue.update",
            &format!(r#"{{"glue":{glue},"thickness":6,"strength":100,"name":"Pocket"}}"#),
        );
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        let d = off(&s, pocket, panel, v2(0.0, 0.0), v2(0.0, 0.0));
        assert!((d - 7.4).abs() < 1.2, "{d} mm off");
        run(&mut s, "glue.update", &format!(r#"{{"glue":{glue},"thickness":0}}"#));
        // Flipped left for right: its right side on the panel's left.
        run(&mut s, "glue.flip", &format!(r#"{{"glue":{glue},"axis":"horizontal"}}"#));
        run(&mut s, "sim.step", r#"{"frames":120}"#);
        let d = off(&s, pocket, panel, v2(40.0, 10.0), v2(-40.0, 10.0));
        assert!(d < 3.0, "flipped, {d} mm off");
        run(&mut s, "glue.flip", &format!(r#"{{"glue":{glue},"axis":"horizontal"}}"#));
        // Turned a quarter: its right side on the panel above its middle.
        run(&mut s, "glue.turn", &format!(r#"{{"glue":{glue},"by":"ccw-90"}}"#));
        assert_eq!(s.doc().pattern(pocket).unwrap().rotation, 90.0);
        run(&mut s, "sim.step", r#"{"frames":150}"#);
        let d = off(&s, pocket, panel, v2(40.0, 0.0), v2(0.0, 40.0));
        assert!(d < 3.0, "turned, {d} mm off");
        fails(&mut s, "glue.update", &format!(r#"{{"glue":{glue},"strength":200}}"#));
        fails(&mut s, "glue.turn", &format!(r#"{{"glue":{glue},"by":"cw-30"}}"#));
        fails(&mut s, "glue.add", &format!(r#"{{"pattern":{pocket}}}"#));
        // Unglued, it falls from the panel.
        run(&mut s, "glue.delete", &format!(r#"{{"glue":{glue}}}"#));
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        assert!(off(&s, pocket, panel, v2(0.0, 0.0), v2(0.0, 40.0)) > 30.0);
        fails(&mut s, "glue.delete", &format!(r#"{{"glue":{glue}}}"#));
    }

    #[test]
    fn a_shape_inside_is_glued_and_the_rest_is_free() {
        let (mut s, panel, pocket) = panel_and_pocket();
        // The top half of the pocket, as a closed shape inside it.
        let shape = run(
            &mut s,
            "line.add",
            &format!(r#"{{"pattern":{pocket},"points":[[-45,5],[45,5],[45,45],[-45,45]],"closed":true}}"#),
        );
        let shape = id_of(&shape, "line");
        let add = run(&mut s, "glue.add", &format!(r#"{{"pattern":{pocket},"x":0,"y":20}}"#));
        assert_eq!(s.doc().trims.glues[0].shape, Some(shape));
        let _ = add;
        run(&mut s, "sim.step", r#"{"frames":150}"#);
        let d = off(&s, pocket, panel, v2(0.0, 25.0), v2(0.0, 25.0));
        assert!(d < 3.0, "the glued part is {d} mm off");
        // Laid flat, the panel holds the glued half of the pocket on it; the other half, not glued, falls
        // away from it.
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{panel},"y":1100,"z":700,"pitch":90}}"#));
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{pocket},"y":1100,"z":700,"pitch":90}}"#));
        for (x, y) in [(-150, -150), (150, -150)] {
            run(&mut s, "pin.add", &format!(r#"{{"pattern":{panel},"x":{x},"y":{y}}}"#));
        }
        run(&mut s, "sim.step", r#"{"frames":120}"#);
        let held = off(&s, pocket, panel, v2(0.0, 25.0), v2(0.0, 25.0));
        let away = off(&s, pocket, panel, v2(0.0, -45.0), v2(0.0, -45.0));
        assert!(held < 3.0 && away > 20.0, "glued part {held} mm off, the rest {away} mm");
        fails(&mut s, "glue.add", &format!(r#"{{"pattern":{pocket},"x":0,"y":20}}"#));
        // The shape goes, and with it its glue.
        run(&mut s, "line.delete", &format!(r#"{{"line":{shape}}}"#));
        assert!(s.doc().trims.glues.is_empty());
        // Nothing under it: no glue.
        run(&mut s, "pattern.move", &format!(r#"{{"pattern":{pocket},"dx":2000}}"#));
        fails(&mut s, "glue.add", &format!(r#"{{"pattern":{pocket}}}"#));
        // A base that goes takes its glue along.
        run(&mut s, "pattern.move", &format!(r#"{{"pattern":{pocket},"dx":-2000}}"#));
        run(&mut s, "glue.add", &format!(r#"{{"pattern":{pocket}}}"#));
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{panel}}}"#));
        assert!(s.doc().trims.glues.is_empty());
    }
}
