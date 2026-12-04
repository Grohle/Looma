use super::super::Session;
use crate::command::CommandError;
use cc_core::design::Stroke;
use cc_core::doc::{Document, Id, Pattern};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, v3, Vec2, Vec3};
use cc_core::project;

fn session() -> Session {
    let mut s = Session::new();
    s.body_cell = 16.0;
    s
}

/// Runs a command; the garment saved and read back is the same.
fn run(s: &mut Session, id: &str, args: &str) -> Json {
    let json = Json::parse(args).unwrap_or_else(|e| panic!("{args}: {e:?}"));
    let out = s.execute(id, &json).unwrap_or_else(|e| panic!("{id} {args} failed: {e}"));
    let back = project::read(&project::write(s.doc())).unwrap_or_else(|e| panic!("{id}: {e}"));
    assert_eq!(&back, s.doc(), "{id} does not survive saving");
    out
}

/// A command that is refused leaves the garment as it was.
fn fails(s: &mut Session, id: &str, args: &str) -> CommandError {
    let before = s.doc().clone();
    let e = s.execute(id, &Json::parse(args).unwrap()).expect_err("the command should fail");
    assert_eq!(s.doc(), &before, "{id} was refused but changed the garment");
    e
}

fn number(j: &Json, key: &str) -> f32 {
    j.get(key).and_then(Json::as_f32).unwrap_or_else(|| panic!("no {key} in {}", j.to_compact()))
}

fn id_of(j: &Json, key: &str) -> Id {
    j.get(key).and_then(Json::as_u32).unwrap_or_else(|| panic!("no {key} in {}", j.to_compact()))
}

fn ids(j: &Json, key: &str) -> Vec<Id> {
    j.get(key).and_then(Json::as_array).unwrap().iter().filter_map(Json::as_u32).collect()
}

fn places(list: &[Vec3]) -> String {
    let all: Vec<String> = list.iter().map(|p| format!("[{},{},{}]", p.x, p.y, p.z)).collect();
    format!("[{}]", all.join(","))
}

fn piece(doc: &Document, id: Id) -> &Pattern {
    doc.pattern(id).unwrap()
}

/// Where a ray from the front (or the back) meets the skin.
fn skin(s: &mut Session, x: f32, y: f32, front: bool) -> Vec3 {
    let (z, d) = if front { (900.0, -1.0) } else { (-900.0, 1.0) };
    let hit = run(s, "skin.pick", &format!(r#"{{"ox":{x},"oy":{y},"oz":{z},"dx":0,"dy":0,"dz":{d}}}"#));
    v3(number(&hit, "x"), number(&hit, "y"), number(&hit, "z"))
}

fn draw(s: &mut Session, at: &[Vec3], more: &str) -> Json {
    run(s, "skin.draw", &format!(r#"{{"places":{}{more}}}"#, places(at)))
}

// ---- the pen on the garment ----------------------------------------------------------------------

/// Two panels sewn at one side, standing in front of the mannequin.
fn panels(s: &mut Session) -> (Id, Id) {
    let a = id_of(&run(s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#), "pattern");
    let b = id_of(&run(s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#), "pattern");
    for (id, x) in [(a, -100.0), (b, 100.0)] {
        run(s, "pattern.place", &format!(r#"{{"pattern":{id},"x":{x},"y":1000,"z":600,"yaw":0}}"#));
    }
    let (p, q) = (piece(s.doc(), a).points[1].id, piece(s.doc(), b).points[3].id);
    run(s, "seam.add", &format!(r#"{{"pattern_a":{a},"point_a":{p},"pattern_b":{b},"point_b":{q}}}"#));
    (a, b)
}

#[test]
fn a_line_drawn_over_a_seam_is_a_line_of_each_piece() {
    let mut s = session();
    let (a, b) = panels(&mut s);
    let out = run(&mut s, "draw.on-garment", r#"{"places":[[-150,1000,600],[150,1050,600]]}"#);
    assert_eq!(ids(&out, "lines").len(), 2);
    let (l, m) = (&piece(s.doc(), a).inner[0], &piece(s.doc(), b).inner[0]);
    assert!(l.guide && m.guide, "it is a baseline until it is told otherwise");
    let near = |p: Vec2, q: Vec2| assert!(p.distance(q) < 1.5, "{p:?} against {q:?}");
    near(l.points[0].p, v2(-50.0, 0.0));
    near(l.points[1].p, v2(100.0, 25.0));
    near(m.points[0].p, v2(-100.0, 25.0));
    near(m.points[1].p, v2(50.0, 50.0));
    // Seen before it is drawn, and how long it is.
    let seen = run(&mut s, "draw.preview", r#"{"places":[[-150,1000,600],[150,1050,600]]}"#);
    assert!((number(&seen, "length") - (300.0f32 * 300.0 + 2500.0).sqrt()).abs() < 2.0);
    // On one piece, with a curve point: an edge that passes through it, no corner.
    let arc = r#"{"places":[[-180,900,600],[-100,950,600],[-20,900,600]],"curves":[1],"becomes":"inner"}"#;
    run(&mut s, "draw.on-garment", arc);
    let l = &piece(s.doc(), a).inner[1];
    assert_eq!((l.points.len(), l.guide), (2, false));
    let line = l.polyline();
    assert!(geom::distance_to_polyline(v2(0.0, -50.0), &line).0 < 0.5, "{line:?}");
    // A shape closes on itself.
    run(&mut s, "draw.on-garment", r#"{"places":[[50,950,600],[150,950,600],[100,900,600]],"closed":true}"#);
    let l = &piece(s.doc(), b).inner[1];
    assert!(l.closed && (geom::signed_area(&l.polyline()) - 2500.0).abs() < 30.0);
    fails(&mut s, "draw.on-garment", r#"{"places":[[50,950,600]]}"#);
    // An end that stops short of the outline goes onto it when asked to reach that far.
    let short = r#"{"places":[[-185,1100,600],[-120,1100,600]]"#;
    let out = run(&mut s, "draw.on-garment", &format!("{short}}}"));
    let first = |s: &Session, out: &Json| {
        let id = ids(out, "lines")[0];
        piece(s.doc(), a).inner.iter().find(|l| l.id == id).unwrap().points[0].p
    };
    near(first(&s, &out), v2(-85.0, 100.0));
    let out = run(&mut s, "draw.on-garment", &format!(r#"{short},"reach":20}}"#));
    near(first(&s, &out), v2(-100.0, 100.0));
    fails(&mut s, "draw.on-garment", &format!(r#"{short},"reach":100}}"#));
    // Picked again on the cloth.
    let hit = run(&mut s, "draw.pick", r#"{"ox":-100,"oy":1008.3,"oz":2000,"dx":0,"dy":0,"dz":-1}"#);
    let first = piece(s.doc(), a).inner[0].id;
    assert_eq!((id_of(&hit, "pattern"), id_of(hit.get("line").unwrap(), "line")), (a, first));
    let line = run(&mut s, "draw.line", &format!(r#"{{"line":{first}}}"#));
    assert!((number(&line, "length") - 152.0).abs() < 2.0);
}

#[test]
fn a_hanging_garment_goes_on_hanging_when_it_is_cut() {
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":30}"#);
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "sim.step", r#"{"frames":150}"#);
    let high = |s: &Session| s.cloth().unwrap().positions_mm().iter().map(|p| p.y).fold(0.0, f32::max);
    let top = high(&s);
    let open = s.cloth().unwrap().seam_gap();
    let time = s.cloth().unwrap().time;
    let front = s.doc().patterns[0].id;
    let count = s.cloth().unwrap().point_count();
    // A baseline does not touch the cloth.
    let (l, r) = (
        s.cloth().unwrap().point_at(front, v2(-150.0, 0.0)),
        s.cloth().unwrap().point_at(front, v2(150.0, 0.0)),
    );
    let (l, r) = (l.unwrap(), r.unwrap());
    let out = run(&mut s, "draw.on-garment", &format!(r#"{{"places":{}}}"#, places(&[l, r])));
    assert_eq!(s.cloth().unwrap().point_count(), count);
    run(&mut s, "line.delete", &format!(r#"{{"line":{}}}"#, ids(&out, "lines")[0]));
    // Cut across and sewn back: two pieces where there was one, all of it where it hung.
    let side = |s: &Session, x: f32| s.cloth().unwrap().point_at(front, v2(x, -40.0)).unwrap();
    let (lo, hi) = s.doc().patterns[0].bounds();
    let across = [side(&s, lo.x + 1.0), side(&s, 0.0), side(&s, hi.x - 1.0)];
    let args = format!(r#"{{"places":{},"becomes":"cut-sew"}}"#, places(&across));
    let out = run(&mut s, "draw.on-garment", &args);
    assert_eq!(ids(&out, "pieces").len(), 1, "{}", out.to_compact());
    assert_eq!(s.doc().patterns.len(), 5);
    run(&mut s, "sim.step", r#"{"frames":1}"#);
    assert!(s.cloth().unwrap().time > time, "it did not start again");
    assert!((high(&s) - top).abs() < 12.0, "{} against {top}", high(&s));
    // No seam is opened by it: the new one is shut, the others as open as they were.
    let now = s.cloth().unwrap().seam_gap();
    assert!(now.0 < open.0 + 1.0 && now.1 < open.1 + 3.0, "gap {now:?} against {open:?}");
    // And whole again, still hanging.
    run(&mut s, "edit.undo", "{}");
    run(&mut s, "sim.step", r#"{"frames":1}"#);
    assert!(s.cloth().unwrap().time > time && (high(&s) - top).abs() < 12.0);
    run(&mut s, "sim.reset", "{}");
    assert_eq!(s.cloth().unwrap().time, 0.0);
}

#[test]
fn both_sides_are_drawn_and_cut_alike() {
    let mut s = session();
    // Symmetric about its own middle: the two halves of a line that reaches it are one line.
    let a = id_of(&run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#), "pattern");
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{a},"x":0,"y":1000,"z":600}}"#));
    run(&mut s, "draw.on-garment", r#"{"places":[[-60,1050,600],[0,1000,600]],"symmetric":true}"#);
    let l = &piece(s.doc(), a).inner[0];
    let got: Vec<Vec2> = l.points.iter().map(|p| p.p).collect();
    assert_eq!(piece(s.doc(), a).inner.len(), 1);
    assert!(
        got.len() == 3 && got[0].distance(v2(-60.0, 50.0)) < 1.0 && got[2].distance(v2(60.0, 50.0)) < 1.0,
        "{got:?}"
    );
    // A linked pair is cut on both sides and stays linked, part by part.
    let b = id_of(
        &run(&mut s, "pattern.add-polygon", r#"{"points":[[0,0],[200,0],[160,300],[0,300]]}"#),
        "pattern",
    );
    let c = id_of(&run(&mut s, "pattern.clone-linked", &format!(r#"{{"pattern":{b}}}"#)), "pattern");
    let line = run(&mut s, "line.add", &format!(r#"{{"pattern":{b},"points":[[-100,-20],[90,10]]}}"#));
    let line = id_of(&line, "line");
    assert_eq!(piece(s.doc(), c).inner.len(), 1);
    let out = run(&mut s, "line.cut", &format!(r#"{{"line":{line},"sew":true,"both":true}}"#));
    assert_eq!(out.get("linked").and_then(Json::as_bool), Some(true), "{}", out.to_compact());
    assert_eq!((s.doc().twins.len(), s.doc().patterns.len()), (2, 5));
    let area = |id: Id| piece(s.doc(), id).area();
    let mut parts: Vec<f32> = s.doc().patterns.iter().skip(1).map(|p| area(p.id)).collect();
    parts.sort_by(f32::total_cmp);
    assert!((parts[0] - parts[1]).abs() < 0.5 && (parts[2] - parts[3]).abs() < 0.5, "{parts:?}");
    // Cut on one side alone the two are no longer linked.
    run(&mut s, "edit.undo", "{}");
    run(&mut s, "line.cut", &format!(r#"{{"line":{line}}}"#));
    assert!(s.doc().twins.is_empty());
    // A line is copied onto the piece that is the mirror image of its own.
    let d = id_of(
        &run(&mut s, "pattern.add-polygon", r#"{"points":[[900,0],[1000,0],[960,300],[900,320]]}"#),
        "pattern",
    );
    let e =
        id_of(&run(&mut s, "pattern.duplicate", &format!(r#"{{"pattern":{d},"mirror":true}}"#)), "pattern");
    let l = id_of(
        &run(&mut s, "line.add", &format!(r#"{{"pattern":{d},"points":[[-30,-100],[20,50]]}}"#)),
        "line",
    );
    let out = run(&mut s, "line.to-mirror", &format!(r#"{{"line":{l}}}"#));
    assert_eq!(id_of(&out, "pattern"), e);
    let image = piece(s.doc(), e).inner[0].polyline();
    assert!(
        image[0].distance(v2(30.0, -100.0)) < 1.0 && image[1].distance(v2(-20.0, 50.0)) < 1.0,
        "{image:?}"
    );
    fails(&mut s, "line.to-mirror", r#"{"line":99999}"#);
}

#[test]
fn curve_points_are_put_on_any_edge() {
    let mut s = session();
    let a = id_of(&run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#), "pattern");
    let p = piece(s.doc(), a).points[0].id;
    run(&mut s, "edge.add-curve-point", &format!(r#"{{"pattern":{a},"point":{p},"at":0.5,"x":0,"y":-170}}"#));
    run(&mut s, "edge.add-curve-point", &format!(r#"{{"pattern":{a},"point":{p},"at":0.2}}"#));
    let edge = &piece(s.doc(), a).points[0];
    assert_eq!(edge.curve.len(), 2);
    assert!(edge.curve[0].x < -30.0 && edge.curve[1] == v2(0.0, -170.0));
    // On a Bézier edge the shape stays and the point is on it.
    let q = piece(s.doc(), a).points[1].id;
    run(
        &mut s,
        "edge.set-handles",
        &format!(r#"{{"pattern":{a},"point":{q},"handles":[[130,-50],[130,50]]}}"#),
    );
    let before = piece(s.doc(), a).edge_polyline(1);
    run(&mut s, "edge.add-curve-point", &format!(r#"{{"pattern":{a},"point":{q}}}"#));
    let edge = &piece(s.doc(), a).points[1];
    assert_eq!(edge.curve.len(), 5);
    assert!(geom::distance_to_polyline(edge.curve[2], &before).0 < 0.01);
    fails(&mut s, "edge.add-curve-point", &format!(r#"{{"pattern":{a},"point":99999}}"#));
    // On a line inside, where it hangs, the point it passes through is shown with its corners.
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{a},"x":0,"y":1000,"z":600}}"#));
    let line =
        id_of(&run(&mut s, "line.add", &format!(r#"{{"pattern":{a},"points":[[-60,0],[60,0]]}}"#)), "line");
    let start = piece(s.doc(), a).inner[0].points[0].id;
    run(&mut s, "edge.add-curve-point", &format!(r#"{{"pattern":{a},"point":{start},"x":0,"y":20}}"#));
    let drawn = run(&mut s, "draw.line", &format!(r#"{{"line":{line}}}"#));
    let points = drawn.get("points").and_then(Json::as_array).unwrap();
    let curve: Vec<&Json> =
        points.iter().filter(|p| p.get("curve").and_then(Json::as_bool) == Some(true)).collect();
    assert_eq!((points.len(), curve.len()), (3, 1));
    assert!(
        (number(curve[0], "y") - 20.0).abs() < 0.01
            && (number(&drawn, "length") - 2.0 * 60f32.hypot(20.0)).abs() < 2.0
    );
}

// ---- the pen on the mannequin --------------------------------------------------------------------

fn stretch_of(out: &Json) -> Vec<(f32, f32)> {
    let list = out.get("patterns").and_then(Json::as_array).unwrap();
    list.iter().map(|p| (number(p, "stretchMean"), number(p, "stretchMost"))).collect()
}

/// The garment made of areas of the skin, draped a moment: it lies on the body, sewn.
fn wears(s: &mut Session, frames: u32) -> (f32, f32) {
    run(s, "sim.step", &format!(r#"{{"frames":{frames}}}"#));
    let cloth = s.cloth().unwrap();
    (cloth.seam_gap().1, cloth.mean_strain())
}

#[test]
fn a_bodice_is_drawn_on_the_body_and_laid_flat() {
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":20}"#);
    let lm = s.standing_landmarks();
    let (w, b, n) = (lm.waist_y, lm.bust_y, lm.neck_y);
    let (tip, side) = (lm.shoulder.x - 20.0, lm.waist.x + 5.0);
    let mut at = |x: f32, y: f32, front: bool| skin(&mut s, x, y, front);
    // Places that front and back share, at the side and on the shoulder.
    let waist = v3(side, w, 0.0);
    let pit = v3(lm.bust.x + 2.0, lm.armpit_y - 25.0, -10.0);
    let (neck, out) = (at(62.0, n - 22.0, true), at(tip, lm.shoulder_y - 8.0, true));
    let cf = [at(0.0, w, true), at(0.0, n - 85.0, true)];
    let cb = [at(0.0, w, false), at(0.0, n - 25.0, false)];
    let (arm_f, arm_b) =
        (at(tip - 32.0, lm.armpit_y + 35.0, true), at(tip - 25.0, lm.armpit_y + 45.0, false));
    let (dart, apex) = (at(0.42 * side, w, true), at(0.5 * lm.bust.x, b - 5.0, true));
    let bust_side = at(0.5 * lm.bust.x + 40.0, b + 5.0, true);
    let (dart_b, blade) = (at(0.4 * side, w, false), at(0.45 * lm.bust.x, b, false));
    let (neck_f, neck_b) = (at(40.0, n - 60.0, true), at(35.0, n - 22.0, false));
    let sym = r#","symmetric":true"#;
    draw(&mut s, &cf, r#","straight":true"#);
    draw(&mut s, &cb, r#","straight":true"#);
    draw(&mut s, &[cf[0], waist], sym);
    draw(&mut s, &[cb[0], waist], sym);
    draw(&mut s, &[waist, pit], sym);
    draw(&mut s, &[pit, arm_f, out], r#","symmetric":true,"curves":[1]"#);
    draw(&mut s, &[pit, arm_b, out], r#","symmetric":true,"curves":[1]"#);
    draw(&mut s, &[out, neck], sym);
    draw(&mut s, &[neck, neck_f, cf[1]], r#","symmetric":true,"curves":[1]"#);
    draw(&mut s, &[neck, neck_b, cb[1]], r#","symmetric":true,"curves":[1]"#);
    let areas = run(&mut s, "skin.areas", "{}");
    assert_eq!(areas.get("areas").and_then(Json::as_array).unwrap().len(), 4, "{}", areas.to_compact());
    let before = s.doc().clone();
    let plain = run(&mut s, "skin.flatten", r#"{"ease":8}"#);
    let plain = stretch_of(&plain);
    run(&mut s, "edit.undo", "{}");
    assert_eq!(s.doc(), &before);
    // With darts from the waist to the bust and to the shoulder blades.
    draw(&mut s, &[dart, apex], sym);
    draw(&mut s, &[dart_b, blade], sym);
    // And from the side seam to the bust.
    draw(&mut s, &[waist.lerp(pit, 0.55), bust_side], sym);
    let out = run(&mut s, "skin.flatten", r#"{"ease":8}"#);
    let darted = stretch_of(&out);
    eprintln!("bodice: plain {plain:?} with darts {darted:?} {}", out.to_compact());
    let worst = |v: &[(f32, f32)]| v.iter().fold((0.0f32, 0.0f32), |m, p| (m.0.max(p.0), m.1.max(p.1)));
    assert!(worst(&darted).0 < worst(&plain).0, "{darted:?} against {plain:?}");
    assert!(worst(&darted).0 < 2.0 && worst(&darted).1 < 9.0, "{darted:?}");
    assert_eq!(s.doc().patterns.len(), 4);
    assert_eq!(s.doc().twins.len(), 2, "left and right are linked");
    // Middle front and back, shoulders, sides and four darts.
    assert!(number(&out, "seamsApart") < 8.0);
    // The middle comes out straight.
    let straight = |p: &Pattern| {
        (0..p.points.len())
            .any(|i| p.points[i].curve.is_empty() && geom::polyline_length(&p.edge_polyline(i)) > 230.0)
    };
    assert!(s.doc().patterns.iter().all(straight));
    // It starts where it was drawn, already shut, and stays.
    run(&mut s, "sim.reset", "{}");
    let gap = s.cloth().unwrap().seam_gap();
    assert!(gap.0 < 4.0 && gap.1 < 12.0, "the seams start {gap:?} apart");
    let (gap, strain) = wears(&mut s, 60);
    eprintln!("bodice worn: gap {gap} strain {strain}");
    assert!(gap < 6.0 && strain < 0.06, "gap {gap}, strain {strain}");
    let pos = s.cloth().unwrap().positions_mm();
    assert!(pos.iter().all(|p| p.y > w - 60.0 && p.y < n + 40.0), "it slid off");
}

#[test]
fn a_swimsuit_and_a_glove_for_the_forearm_are_laid_flat() {
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":20}"#);
    let lm = s.standing_landmarks();
    let mut at = |x: f32, y: f32, front: bool| skin(&mut s, x, y, front);
    let top = lm.armpit_y - 30.0;
    let side = v3(lm.bust.x, top, 0.0);
    let hip = v3(lm.hip.x + 10.0, lm.hip_y + 30.0, 0.0);
    let waist = v3(lm.waist.x + 5.0, lm.waist_y, 0.0);
    let low = lm.crotch_y + 18.0;
    let front = [at(0.0, top + 15.0, true), at(0.0, low + 25.0, true)];
    let back = [at(0.0, top, false), at(0.0, low + 40.0, false)];
    let (leg_f, leg_b) = (at(28.0, low + 25.0, true), at(45.0, low + 40.0, false));
    let (in_f, in_b) = (at(70.0, low + 70.0, true), at(95.0, low + 60.0, false));
    let sym = r#","symmetric":true"#;
    draw(&mut s, &front, r#","straight":true"#);
    draw(&mut s, &back, r#","straight":true"#);
    draw(&mut s, &[front[0], side], sym);
    draw(&mut s, &[back[0], side], sym);
    draw(&mut s, &[side, waist, hip], r#","symmetric":true,"curves":[1]"#);
    draw(&mut s, &[hip, in_f, leg_f, front[1]], r#","symmetric":true,"curves":[1]"#);
    draw(&mut s, &[hip, in_b, leg_b, back[1]], r#","symmetric":true,"curves":[1]"#);
    let out = run(&mut s, "skin.flatten", "{}");
    let got = stretch_of(&out);
    eprintln!("swimsuit: {got:?} {}", out.to_compact());
    assert_eq!(got.len(), 4);
    assert!(got.iter().all(|g| g.0 < 4.0 && g.1 < 14.5), "{got:?}");
    run(&mut s, "sim.reset", "{}");
    let (gap, strain) = wears(&mut s, 60);
    eprintln!("swimsuit worn: gap {gap} strain {strain}");
    assert!(gap < 6.0 && strain < 0.08, "gap {gap}, strain {strain}");

    // The arm round the elbow: two rings and a seam between them.
    let mut s = session();
    let dir = v3(lm.arm_dir.x, lm.arm_dir.y, lm.arm_dir.z).normalized();
    let on_arm = |t: f32| lm.shoulder + dir * (lm.arm_length * t);
    let mut rings = Vec::new();
    for t in [0.42, 0.62] {
        let c = on_arm(t);
        let hit = skin(&mut s, c.x, c.y, true);
        // Round the arm: square to it.
        let across = dir.cross(v3(0.0, 0.0, 1.0)).normalized() * 30.0 + hit;
        let args = format!(
            r#"{{"x":{},"y":{},"z":{},"to_x":{},"to_y":{},"to_z":{},"kind":"pen"}}"#,
            hit.x, hit.y, hit.z, across.x, across.y, across.z
        );
        rings.push(number(&run(&mut s, "skin.ring", &args), "length"));
    }
    assert!(rings[0] > rings[1] && rings[0] < 320.0 && rings[1] > 130.0, "{rings:?}");
    let e = fails(&mut s, "skin.flatten", "{}");
    assert!(e.message.contains("seam"), "{e}");
    // From the back of one ring to the back of the other.
    let list = run(&mut s, "skin.list", "{}");
    let back: Vec<Vec3> = list
        .get("lines")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .map(|l| {
            let path: Vec<f32> =
                l.get("path").and_then(Json::as_array).unwrap().iter().filter_map(Json::as_f32).collect();
            path.chunks_exact(3).map(|c| v3(c[0], c[1], c[2])).fold(v3(0.0, 0.0, f32::MAX), |m, p| {
                if p.z < m.z {
                    p
                } else {
                    m
                }
            })
        })
        .collect();
    let (from, to) = (back[0], back[1]);
    draw(&mut s, &[from, to], "");
    let out = run(&mut s, "skin.flatten", "{}");
    let got = stretch_of(&out);
    eprintln!("glove: {got:?} rings {rings:?}");
    assert!(got.len() == 1 && got[0].0 < 2.0 && got[0].1 < 8.0, "{got:?}");
    assert_eq!(s.doc().seams.len(), 1, "the seam along it is sewn");
    // As wide as the rings are round.
    let p = &s.doc().patterns[0];
    let mut edges: Vec<f32> =
        (0..p.points.len()).map(|i| geom::polyline_length(&p.edge_polyline(i))).collect();
    edges.sort_by(f32::total_cmp);
    assert!(
        (edges.iter().sum::<f32>() - 2.0 * from.distance(to) - rings[0] - rings[1]).abs() < 25.0,
        "{edges:?}"
    );
}

#[test]
fn lines_on_the_skin_are_changed_and_go_with_the_body() {
    let mut s = session();
    let lm = s.standing_landmarks();
    let (a, b) = (skin(&mut s, 30.0, lm.bust_y, true), skin(&mut s, 110.0, lm.waist_y, true));
    let out = draw(&mut s, &[a, b], r#","symmetric":true"#);
    assert_eq!(ids(&out, "lines").len(), 2);
    let line = ids(&out, "lines")[0];
    let list = run(&mut s, "skin.list", "{}");
    let of = |list: &Json, k: usize| list.get("lines").and_then(Json::as_array).unwrap()[k].clone();
    let (l, r) = (number(&of(&list, 0), "length"), number(&of(&list, 1), "length"));
    assert!((l - r).abs() < 1.0 && l > a.distance(b) - 0.5, "{l} {r} {}", a.distance(b));
    // A point more, moved with its image, then taken out.
    let mid = (a + b) * 0.5;
    let p = format!(r#"{{"line":{line},"x":{},"y":{},"z":{},"curve":true}}"#, mid.x, mid.y, mid.z);
    let point = id_of(&run(&mut s, "skin.add-point", &p), "point");
    assert!(s.doc().design.lines[0].stops[1].curve && s.doc().design.lines[0].stops[1].id == point);
    let end = s.doc().design.lines[0].stops[2].id;
    let to = skin(&mut s, 60.0, lm.waist_y + 20.0, true);
    let args = format!(r#"{{"point":{end},"x":{},"y":{},"z":{},"symmetric":true}}"#, to.x, to.y, to.z);
    run(&mut s, "skin.move-point", &args);
    let list = run(&mut s, "skin.list", "{}");
    let last = |j: &Json| {
        let p = j.get("points").and_then(Json::as_array).unwrap().last().unwrap().get("at").unwrap().clone();
        let v: Vec<f32> = p.as_array().unwrap().iter().filter_map(Json::as_f32).collect();
        v3(v[0], v[1], v[2])
    };
    let (p, q) = (last(&of(&list, 0)), last(&of(&list, 1)));
    assert!(p.distance(to) < 0.5 && q.distance(v3(-to.x, to.y, to.z)) < 3.0, "{p:?} {q:?}");
    run(&mut s, "skin.delete-point", &format!(r#"{{"point":{point}}}"#));
    // A larger mannequin: the line is longer and still on it.
    let was = number(&of(&run(&mut s, "skin.list", "{}"), 0), "length");
    run(&mut s, "avatar.set", r#"{"bust":1100,"waist":950}"#);
    let now = number(&of(&run(&mut s, "skin.list", "{}"), 0), "length");
    assert!(now > was, "{now} against {was}");
    run(
        &mut s,
        "skin.update",
        &format!(r#"{{"line":{line},"name":"Princess","straight":true,"length":false}}"#),
    );
    let l = &s.doc().design.lines[0];
    assert!(l.name == "Princess" && l.straight && !l.length && l.kind == Stroke::Pen);
    fails(&mut s, "skin.flatten", "{}");
    fails(&mut s, "skin.delete", r#"{"lines":[99999]}"#);
    run(&mut s, "skin.delete", &format!(r#"{{"lines":[{line}]}}"#));
    assert_eq!(s.doc().design.lines.len(), 1);
    run(&mut s, "skin.delete", "{}");
    assert!(s.doc().design.lines.is_empty());
    let centre = run(&mut s, "skin.centre", "{}");
    let path = centre.get("path").and_then(Json::as_array).unwrap();
    assert!(path.len() > 100 && path.iter().step_by(3).all(|x| x.as_f32().unwrap().abs() < 2.0));
}

#[test]
fn a_sketch_becomes_a_clean_line() {
    let mut s = session();
    let lm = s.standing_landmarks();
    // A square drawn by a hand that trembles, in two strokes.
    let corner = [(-60.0, 0.0), (60.0, 0.0), (60.0, 110.0), (-60.0, 110.0), (-60.0, 0.0)];
    let mut at = Vec::new();
    for (k, w) in corner.windows(2).enumerate() {
        for i in 0..12 {
            let t = i as f32 / 12.0;
            let shake = if i % 2 == 0 { 0.7 } else { -0.7 };
            let (x, y) = (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
            let (x, y) = if k % 2 == 0 { (x, y + shake) } else { (x + shake, y) };
            at.push(skin(&mut s, x, lm.waist_y - 20.0 + y, true));
        }
    }
    draw(&mut s, &at[..26], r#","kind":"sketch""#);
    at.push(at[0]);
    draw(&mut s, &at[25..], r#","kind":"sketch""#);
    let seen = run(&mut s, "skin.preview", r#"{"sketch":true}"#);
    assert_eq!(seen.get("paths").and_then(Json::as_array).unwrap().len(), 1);
    let before = s.doc().clone();
    let out = run(&mut s, "skin.convert", r#"{"detail":"detailed"}"#);
    assert_eq!(ids(&out, "lines").len(), 1, "two strokes that meet are one line");
    let l = &s.doc().design.lines[0];
    let corners = l.stops.iter().filter(|s| !s.curve).count();
    assert!(l.closed && corners == 4 && l.stops.len() < 14, "{corners} corners of {}", l.stops.len());
    assert!(s.doc().design.lines.len() == 1);
    let areas = run(&mut s, "skin.areas", "{}");
    let size = number(&areas.get("areas").and_then(Json::as_array).unwrap()[0], "size");
    assert!((size - 120.0 * 110.0).abs() < 0.12 * 120.0 * 110.0, "{size}");
    // The eraser takes what is under it and parts the stroke.
    run(&mut s, "edit.undo", "{}");
    assert_eq!(s.doc(), &before);
    let p = at[6];
    run(&mut s, "skin.erase", &format!(r#"{{"x":{},"y":{},"z":{},"radius":16}}"#, p.x, p.y, p.z));
    assert_eq!(s.doc().design.lines.len(), 3);
    run(&mut s, "skin.delete", r#"{"kind":"sketch"}"#);
    fails(&mut s, "skin.convert", "{}");
}

#[test]
fn several_areas_are_one_piece_when_asked() {
    let mut s = session();
    let lm = s.standing_landmarks();
    let y = lm.waist_y - 60.0;
    let mut at = |x: f32, dy: f32| skin(&mut s, x, y + dy, true);
    let square = [at(-70.0, 0.0), at(70.0, 0.0), at(70.0, 100.0), at(-70.0, 100.0)];
    let middle = [at(0.0, 0.0), at(0.0, 100.0)];
    draw(&mut s, &square, r#","closed":true"#);
    draw(&mut s, &middle, "");
    let two = run(&mut s, "skin.flatten", "{}");
    assert_eq!((stretch_of(&two).len(), s.doc().seams.len()), (2, 1));
    let area: f32 = s.doc().patterns.iter().map(Pattern::area).sum();
    run(&mut s, "edit.undo", "{}");
    let one = run(&mut s, "skin.flatten", r#"{"areas":[1,2],"merged":true}"#);
    assert_eq!((stretch_of(&one).len(), s.doc().seams.len()), (1, 0));
    assert!((s.doc().patterns[0].area() - area).abs() < 0.02 * area);
    // Laid on the table the way up it is on the body.
    let (lo, hi) = s.doc().patterns[0].bounds();
    assert!(((hi.y - lo.y) - 100.0).abs() < 8.0 && ((hi.x - lo.x) - 145.0).abs() < 14.0, "{lo:?} {hi:?}");
    // One area by its number; a number that is none is refused.
    run(&mut s, "edit.undo", "{}");
    assert_eq!(stretch_of(&run(&mut s, "skin.flatten", r#"{"areas":[2]}"#)).len(), 1);
    fails(&mut s, "skin.flatten", r#"{"areas":[7]}"#);
    // A line that only ends inside is a dart, or only drawn.
    run(&mut s, "skin.delete", "{}");
    run(&mut s, "edit.undo", "{}");
    run(&mut s, "edit.undo", "{}");
}

// ---- tapes ---------------------------------------------------------------------------------------

#[test]
fn a_line_of_the_garment_is_held_on_a_tape() {
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":30}"#);
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    let lm = s.standing_landmarks();
    let at = skin(&mut s, 0.0, lm.waist_y - 60.0, true);
    let ring = run(&mut s, "skin.ring", &format!(r#"{{"x":{},"y":{},"z":{}}}"#, at.x, at.y, at.z));
    assert!((number(&ring, "length") - 800.0).abs() < 160.0, "{}", ring.to_compact());
    let tape = id_of(&ring, "line");
    assert_eq!(s.doc().design.lines[0].kind, Stroke::Tape);
    let waists: Vec<(Id, Id)> = s.doc().patterns.iter().map(|p| (p.id, p.points[2].id)).collect();
    for (p, q) in &waists {
        run(&mut s, "skin.tie", &format!(r#"{{"pattern":{p},"point":{q},"tape":{tape}}}"#));
    }
    run(&mut s, "sim.step", r#"{"frames":150}"#);
    let off = |s: &Session| {
        let (p, q) = waists[0];
        let line = piece(s.doc(), p).line_of(q).unwrap();
        let at = |t: f32| s.cloth().unwrap().point_at(p, geom::point_at(&line, t)).unwrap().y;
        [0.1, 0.5, 0.9].map(|t| (at(t) - (lm.waist_y - 60.0)).abs()).into_iter().fold(0.0, f32::max)
    };
    assert!(off(&s) < 8.0, "{} from the tape", off(&s));
    fails(
        &mut s,
        "skin.tie",
        &format!(r#"{{"pattern":{},"point":{},"tape":99999}}"#, waists[0].0, waists[0].1),
    );
    run(&mut s, "skin.untie", &format!(r#"{{"tape":{tape}}}"#));
    assert!(s.doc().design.ties.is_empty());
    fails(&mut s, "skin.untie", &format!(r#"{{"tape":{tape}}}"#));
    // With the tape go its ties.
    run(
        &mut s,
        "skin.tie",
        &format!(r#"{{"pattern":{},"point":{},"tape":{tape}}}"#, waists[0].0, waists[0].1),
    );
    run(&mut s, "skin.delete", &format!(r#"{{"lines":[{tape}]}}"#));
    assert!(s.doc().design.ties.is_empty());
}

// ---- folding and laying by hand ------------------------------------------------------------------

#[test]
fn a_flap_is_folded_before_it_is_draped_and_where_it_hangs() {
    let mut s = session();
    let a = id_of(&run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#), "pattern");
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{a},"x":0,"y":1000,"z":600}}"#));
    let line = id_of(
        &run(&mut s, "line.add", &format!(r#"{{"pattern":{a},"points":[[-100,-100],[100,-100]]}}"#)),
        "line",
    );
    // The hem, the smaller side, turned square to the back.
    run(&mut s, "arrange.fold", &format!(r#"{{"line":{line},"angle":90}}"#));
    let place = |s: &Session, x: f32, y: f32| {
        let p = piece(s.doc(), a);
        s.doc().start(p).at(v2(x, y))
    };
    assert!(place(&s, 0.0, -50.0).distance(v3(0.0, 950.0, 600.0)) < 0.1, "what is above stays");
    let hem = place(&s, 0.0, -150.0);
    assert!(hem.distance(v3(0.0, 900.0, 550.0)) < 2.5, "{hem:?}");
    assert_eq!(piece(s.doc(), a).inner[0].fold, 90.0, "its fold angle follows");
    run(&mut s, "arrange.fold", &format!(r#"{{"line":{line},"angle":360,"sync":false}}"#));
    let hem = place(&s, 0.0, -150.0);
    assert!(hem.distance(v3(0.0, 950.0, 603.0)) < 1.0, "over the face: {hem:?}");
    assert_eq!(piece(s.doc(), a).inner[0].fold, 90.0);
    let at = run(&mut s, "arrange.fold-at", &format!(r#"{{"line":{line}}}"#));
    assert_eq!(number(&at, "angle"), 360.0);
    // The mesh that is simulated starts so.
    run(&mut s, "sim.reset", "{}");
    let low = s.cloth().unwrap().positions_mm().iter().map(|p| p.y).fold(f32::MAX, f32::min);
    assert!((low - 900.0).abs() < 1.0, "{low}");
    run(&mut s, "arrange.unfold", "{}");
    assert!(s.doc().design.bends.is_empty());
    // The other side, when it is asked for.
    run(&mut s, "arrange.fold", &format!(r#"{{"line":{line},"angle":0,"side":"left"}}"#));
    assert!(place(&s, 0.0, 100.0).distance(v3(0.0, 700.0, 597.0)) < 1.0);
    assert!(place(&s, 0.0, -150.0).distance(v3(0.0, 850.0, 600.0)) < 0.1);
    fails(&mut s, "arrange.fold", r#"{"line":99999,"angle":0}"#);
    run(&mut s, "line.delete", &format!(r#"{{"line":{line}}}"#));
    assert!(s.doc().design.bends.is_empty(), "with the line goes its fold");
    // A linked piece is folded alike; and one that hangs, where it hangs.
    let b = id_of(&run(&mut s, "pattern.clone-linked", &format!(r#"{{"pattern":{a}}}"#)), "pattern");
    // The copy starts where the piece is: put beside it, so that the two cloths do not push each other.
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{b},"x":-400,"y":1000,"z":600}}"#));
    let line = id_of(
        &run(&mut s, "line.add", &format!(r#"{{"pattern":{a},"points":[[60,-150],[60,150]]}}"#)),
        "line",
    );
    run(&mut s, "sim.step", r#"{"frames":10}"#);
    let time = s.cloth().unwrap().time;
    run(&mut s, "arrange.fold", &format!(r#"{{"line":{line},"angle":90}}"#));
    assert_eq!(s.doc().design.bends.len(), 2);
    assert_ne!(s.doc().design.bends[0].left, s.doc().design.bends[1].left);
    run(&mut s, "sim.step", r#"{"frames":1}"#);
    let cloth = s.cloth().unwrap();
    assert!(cloth.time > time);
    // Where it hangs, the flap now stands square to the rest of the piece, on both.
    for (id, side) in [(a, 1.0), (b, -1.0)] {
        let lie = super::hang::Lie::of(cloth, &[id]).unwrap();
        let at = |x: f32| lie.at(v2(side * x, 0.0)).0;
        let (stays, flap) = ((at(20.0) - at(60.0)).normalized(), (at(100.0) - at(60.0)).normalized());
        assert!(stays.dot(flap).abs() < 0.3, "{id}: {}", stays.dot(flap).acos().to_degrees());
    }
}

#[test]
fn a_piece_is_laid_on_the_one_it_is_sewn_to() {
    let mut s = session();
    let a = id_of(&run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#), "pattern");
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{a},"x":0,"y":1000,"z":600}}"#));
    run(&mut s, "sim.step", r#"{"frames":8}"#);
    let hung = s.cloth().unwrap().point_at(a, v2(0.0, 0.0)).unwrap();
    // A facing along the top edge, sewn right sides together.
    let f = id_of(&run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":60}"#), "pattern");
    let (p, q) = (piece(s.doc(), a).points[2].id, piece(s.doc(), f).points[0].id);
    fails(&mut s, "arrange.superimpose", &format!(r#"{{"pattern":{f}}}"#));
    run(&mut s, "seam.add", &format!(r#"{{"pattern_a":{a},"point_a":{p},"pattern_b":{f},"point_b":{q}}}"#));
    for (how, y, z) in [("over", -30.0, 1.0), ("under", -30.0, -1.0), ("side", 30.0, 0.0)] {
        run(&mut s, "arrange.superimpose", &format!(r#"{{"pattern":{f},"how":"{how}"}}"#));
        run(&mut s, "cloth.move", &format!(r#"{{"patterns":[{f}]}}"#));
        let cloth = s.cloth().unwrap();
        assert!(cloth.time > 0.0, "the rest goes on hanging");
        let (now, at) = (cloth.point_at(a, v2(0.0, 0.0)).unwrap(), cloth.point_at(f, v2(0.0, 0.0)).unwrap());
        assert!(now.distance(hung) < 0.5, "the other piece did not move");
        let want = v3(0.0, hung.y + 150.0 + y, hung.z);
        assert!((at.y - want.y).abs() < 9.0 && (at.x - want.x).abs() < 9.0, "{how}: {at:?} against {want:?}");
        assert!(
            if z == 0.0 { (at.z - want.z).abs() < 1.0 } else { (at.z - want.z) * z > 1.5 },
            "{how}: {at:?} {want:?}"
        );
    }
    // Put somewhere in its own way, it is that shape no more.
    run(&mut s, "arrange.flat", &format!(r#"{{"patterns":[{f}]}}"#));
    assert!(s.doc().design.forms.is_empty());
}

#[test]
fn faces_are_swapped_and_the_pieces_stay() {
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":40}"#);
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    let front = s.doc().patterns[0].id;
    run(&mut s, "line.add", &format!(r#"{{"pattern":{front},"points":[[-50,-200],[80,-200]]}}"#));
    let line = piece(s.doc(), front).inner[0].id;
    run(&mut s, "line.update", &format!(r#"{{"line":{line},"fold":30}}"#));
    let start = |s: &Session, x: f32| s.doc().start(piece(s.doc(), front)).at(v2(x, 40.0));
    let (before, seams) = ([start(&s, -90.0), start(&s, 70.0)], s.doc().seams.len());
    run(&mut s, "sim.reset", "{}");
    let gap = s.cloth().unwrap().seam_gap();
    run(&mut s, "sim.step", r#"{"frames":90}"#);
    let facing = s.cloth().unwrap().normals()[200].z;
    let grid: Vec<Vec2> =
        (0..25).map(|k| v2((k % 5) as f32 * 80.0 - 160.0, (k / 5) as f32 * 80.0 - 160.0)).collect();
    let worn: Vec<Vec3> = {
        let lie = super::hang::Lie::of(s.cloth().unwrap(), &[front]).unwrap();
        grid.iter().map(|&q| lie.at(q).0).collect()
    };
    run(&mut s, "pattern.swap-faces", "{}");
    assert!(start(&s, 90.0).distance(before[0]) < 0.1 && start(&s, -70.0).distance(before[1]) < 0.1);
    assert_eq!((piece(s.doc(), front).inner[0].fold, s.doc().seams.len()), (330.0, seams));
    // It goes on hanging where it hung, inside out: each point where the cloth was at its mirror image.
    run(&mut s, "sim.step", r#"{"frames":1}"#);
    let cloth = s.cloth().unwrap();
    let lie = super::hang::Lie::of(cloth, &[front]).unwrap();
    let off =
        grid.iter().zip(&worn).map(|(q, p)| lie.at(v2(-q.x, q.y)).0.distance(*p)).fold(0.0f32, f32::max);
    assert!(cloth.time > 0.0 && off < 4.0, "{off}");
    assert!(facing > 0.0 && cloth.normals().iter().take(200).map(|n| n.z).sum::<f32>() < 0.0, "it faces in");
    run(&mut s, "sim.reset", "{}");
    let now = s.cloth().unwrap().seam_gap();
    assert!((now.0 - gap.0).abs() < 4.0, "the same edges are sewn: {gap:?} {now:?}");
}

#[test]
fn a_garment_goes_with_a_larger_mannequin() {
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":35}"#);
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    fails(&mut s, "cloth.redrape", "{}");
    run(&mut s, "sim.step", r#"{"frames":200}"#);
    let time = s.cloth().unwrap().time;
    run(&mut s, "avatar.set", r#"{"bust":980,"waist":800}"#);
    run(&mut s, "cloth.redrape", r#"{"max_frames":80}"#);
    assert!(s.cloth().unwrap().time > time);
    s.ensure_body();
    let body = &s.body.as_ref().unwrap().grid;
    let deep = s.cloth().unwrap().positions_mm().iter().map(|p| body.distance(*p)).fold(f32::MAX, f32::min);
    assert!(deep > -6.0, "the cloth is {deep} inside the body");
}

// ---- drafts on the table -------------------------------------------------------------------------

#[test]
fn drafts_belong_to_no_piece_until_they_are_traced() {
    let mut s = session();
    let box_ = run(&mut s, "draft.add-rectangle", r#"{"width":100,"height":60,"x":500,"y":0}"#);
    run(&mut s, "draft.add", r#"{"points":[[500,-50],[503,50]]}"#);
    assert!(s.doc().patterns.is_empty() && s.doc().design.drafts.len() == 2);
    // The half of the box to the right of the line.
    run(&mut s, "draft.to-pattern", r#"{"x":530,"y":0}"#);
    let p = &s.doc().patterns[0];
    assert!((p.area() - 48.5 * 60.0).abs() < 2.0, "{}", p.area());
    let mid = p.to_table(p.outline().iter().fold(Vec2::ZERO, |m, &q| m + q) / p.outline().len() as f32);
    assert!((mid.x - 526.0).abs() < 2.0, "it lies where it was drafted: {mid:?}");
    assert_eq!(s.doc().design.drafts.len(), 2, "the drafts stay");
    fails(&mut s, "draft.to-pattern", r#"{"x":900,"y":0}"#);
    // Everything together is the box; two lines with a gap are closed on the piece only.
    run(&mut s, "draft.to-pattern", &format!(r#"{{"drafts":[{}]}}"#, id_of(&box_, "draft")));
    assert!((s.doc().patterns[1].area() - 6000.0).abs() < 1.0);
    let a = run(&mut s, "draft.add", r#"{"points":[[0,0],[100,0],[100,100]]}"#);
    let b = run(&mut s, "draft.add", r#"{"points":[[97,102],[0,98],[0,3]]}"#);
    let both = format!(r#"{{"drafts":[{},{}]}}"#, id_of(&a, "draft"), id_of(&b, "draft"));
    run(&mut s, "draft.to-pattern", &both);
    assert!((s.doc().patterns[2].area() - 9900.0).abs() < 250.0, "{}", s.doc().patterns[2].area());
    fails(&mut s, "draft.to-pattern", &both.replace('}', r#","gap":0}"#));
    // Joined, they are one line, and then a shape.
    let (pa, pb) = (ids(&a, "points"), ids(&b, "points"));
    let one = run(&mut s, "draft.join", &format!(r#"{{"point":{},"to":{},"at":"first"}}"#, pa[2], pb[0]));
    let points = ids(&one, "points");
    assert_eq!((points.len(), s.doc().design.drafts.len()), (5, 3));
    run(&mut s, "draft.join", &format!(r#"{{"point":{},"to":{},"at":"first"}}"#, points[0], points[4]));
    assert!(s.doc().design.drafts.iter().any(|d| d.closed && d.points.len() == 4));
}

#[test]
fn drafts_are_changed_like_the_lines_of_a_pattern() {
    let mut s = session();
    let d = run(&mut s, "draft.add", r#"{"points":[[0,0],[100,0],[100,100]]}"#);
    let (draft, p) = (id_of(&d, "draft"), ids(&d, "points"));
    let at = |s: &Session, point: Id| {
        s.doc().design.drafts.iter().flat_map(|d| &d.points).find(|q| q.id == point).unwrap().p
    };
    run(&mut s, "draft.move-point", &format!(r#"{{"point":{},"x":0,"y":-10}}"#, p[0]));
    assert_eq!(at(&s, p[0]), v2(0.0, -10.0));
    let m = id_of(&run(&mut s, "draft.add-point", &format!(r#"{{"point":{},"at":0.5}}"#, p[1])), "point");
    assert_eq!(at(&s, m), v2(100.0, 50.0));
    run(&mut s, "draft.set-handles", &format!(r#"{{"point":{m},"handles":[[120,60],[120,90]]}}"#));
    fails(&mut s, "draft.set-handles", &format!(r#"{{"point":{m},"handles":[[120,60]]}}"#));
    fails(&mut s, "draft.set-handles", &format!(r#"{{"point":{},"handles":[]}}"#, p[2]));
    run(&mut s, "draft.delete-point", &format!(r#"{{"point":{m}}}"#));
    // Longer by a length, and up to another draft.
    run(&mut s, "draft.extend", &format!(r#"{{"point":{},"length":25}}"#, p[2]));
    assert_eq!(at(&s, p[2]), v2(100.0, 125.0));
    let wall = id_of(&run(&mut s, "draft.add", r#"{"points":[[0,200],[300,200]]}"#), "draft");
    run(&mut s, "draft.extend", &format!(r#"{{"point":{},"to":{wall}}}"#, p[2]));
    assert!((at(&s, p[2]) - v2(100.0, 200.0)).length() < 0.05);
    fails(&mut s, "draft.extend", &format!(r#"{{"point":{},"length":10}}"#, p[1]));
    let square = run(&mut s, "draft.square", &format!(r#"{{"point":{},"at":0.5,"length":40}}"#, p[1]));
    let q = ids(&square, "points");
    assert!((at(&s, q[1]) - v2(60.0, 100.0)).length() < 0.1, "{:?}", at(&s, q[1]));
    let cut = run(&mut s, "draft.cut", &format!(r#"{{"point":{}}}"#, p[1]));
    assert_eq!(ids(&cut, "drafts").len(), 2);
    run(&mut s, "draft.move", &format!(r#"{{"draft":{draft},"dx":10,"dy":5,"angle":180}}"#));
    assert!((at(&s, p[0]) - v2(110.0, 5.0)).length() < 0.05, "{:?}", at(&s, p[0]));
    let n = s.doc().design.drafts.len();
    run(&mut s, "draft.mirror", &format!(r#"{{"draft":{draft}}}"#));
    assert_eq!(s.doc().design.drafts.len(), n + 1);
    run(&mut s, "draft.rename", &format!(r#"{{"draft":{draft},"name":"Axis"}}"#));
    // The outline of a piece as a draft, where it lies.
    let a =
        id_of(&run(&mut s, "pattern.add-rectangle", r#"{"width":50,"height":80,"x":700,"y":40}"#), "pattern");
    run(&mut s, "draft.from-pattern", &format!(r#"{{"pattern":{a}}}"#));
    assert_eq!(s.doc().design.drafts.last().unwrap().points[0].p, v2(675.0, 0.0));
    run(&mut s, "draft.delete", &format!(r#"{{"drafts":[{draft}]}}"#));
    assert!(s.doc().design.drafts.iter().all(|d| d.name != "Axis"));
    run(&mut s, "draft.delete", "{}");
    assert!(s.doc().design.drafts.is_empty());
}

// ---- blocks from measurements --------------------------------------------------------------------

#[test]
fn every_block_is_drafted_to_the_body_and_its_edges_agree() {
    for body in ["female", "male"] {
        let mut s = session();
        run(&mut s, "avatar.preset", &format!(r#"{{"body":"{body}"}}"#));
        for block in super::BLOCKS {
            let out = run(&mut s, "block.draft", &format!(r#"{{"block":"{block}"}}"#));
            for id in ids(&out, "patterns") {
                assert!(piece(s.doc(), id).problems().is_empty(), "{body} {block}");
            }
            for seam in &s.doc().seams {
                let (a, b) = s.doc().seam_lengths(seam);
                let name = |e: Id| piece(s.doc(), e).name.clone();
                let ratio = a.max(b) / a.min(b).max(0.1);
                assert!(
                    ratio < 1.14,
                    "{body} {block}: {} {a} to {} {b}",
                    name(seam.a.pattern),
                    name(seam.b.pattern)
                );
            }
            if ["sleeve", "collar", "waistband"].contains(block) {
                assert!(number(&out, "joined") >= 2.0, "{body} {block}: {}", out.to_compact());
            }
        }
    }
}

#[test]
fn a_block_has_the_measures_it_was_given_and_is_drafted_again() {
    let mut s = session();
    let given =
        "bust=1000, waist=800, ease=80, waist-ease=0, darts=1, back=420, bust-dart=1, front-longer=30";
    let out = run(&mut s, "block.draft", &format!(r#"{{"block":"bodice","values":"{given}"}}"#));
    let (drafted, pieces) = (id_of(&out, "drafted"), ids(&out, "patterns"));
    let wide = |s: &Session, id: Id| {
        let (lo, hi) = piece(s.doc(), id).bounds();
        hi.x - lo.x
    };
    assert!((wide(&s, pieces[0]) + wide(&s, pieces[1]) - 1080.0).abs() < 1.0);
    // What is left of the waist when the darts are sewn.
    let waist: f32 = pieces
        .iter()
        .map(|&id| {
            let p = piece(s.doc(), id);
            let (lo, _) = p.bounds();
            let flat = |i: usize| {
                let (a, b) = (p.points[i].p, p.points[(i + 1) % p.points.len()].p);
                (a.y - lo.y < 2.0 && b.y - lo.y < 2.0).then(|| geom::polyline_length(&p.edge_polyline(i)))
            };
            (0..p.points.len()).filter_map(flat).sum::<f32>()
        })
        .sum();
    assert!((waist - 800.0).abs() < 2.0, "{waist}");
    let (points, seams) = (piece(s.doc(), pieces[0]).points.clone(), s.doc().seams.clone());
    // Other values: the same corners by name, elsewhere; the seams hold.
    run(&mut s, "block.redraft", &format!(r#"{{"drafted":{drafted},"values":"bust=1100"}}"#));
    assert!((wide(&s, pieces[0]) + wide(&s, pieces[1]) - 1180.0).abs() < 1.0);
    let now = &piece(s.doc(), pieces[0]).points;
    assert!(now.iter().zip(&points).all(|(a, b)| a.id == b.id) && s.doc().seams == seams);
    assert_eq!(
        number(
            &run(&mut s, "block.values", &format!(r#"{{"drafted":{drafted}}}"#))
                .get("values")
                .unwrap()
                .as_array()
                .unwrap()[0],
            "value"
        ),
        1100.0
    );
    // Another number of darts: other corners, sewn again.
    run(&mut s, "block.redraft", &format!(r#"{{"drafted":{drafted},"values":"darts=2"}}"#));
    assert!(piece(s.doc(), pieces[0]).points.len() > points.len() && s.doc().seams.len() == seams.len() + 4);
    // As new, beside it.
    run(&mut s, "block.redraft", &format!(r#"{{"drafted":{drafted},"values":"bust=900","new":true}}"#));
    assert_eq!((s.doc().patterns.len(), s.doc().design.blocks.len()), (4, 2));
    // Changed by hand, it is not drafted again unless told so.
    let p = piece(s.doc(), pieces[0]).points[0].id;
    run(&mut s, "point.move", &format!(r#"{{"pattern":{},"point":{p},"dx":3}}"#, pieces[0]));
    fails(&mut s, "block.redraft", &format!(r#"{{"drafted":{drafted},"values":"bust=950"}}"#));
    run(&mut s, "block.redraft", &format!(r#"{{"drafted":{drafted},"values":"bust=950","force":true}}"#));
    // To the mannequin as it is now.
    run(&mut s, "avatar.set", r#"{"bust":1010}"#);
    run(&mut s, "block.redraft", &format!(r#"{{"drafted":{drafted},"body":true}}"#));
    let bust = s.doc().design.blocks[0].values.iter().find(|v| v.0 == "bust").unwrap().1;
    assert!((bust - 1010.0).abs() < 6.0, "{bust}");
    for wrong in ["bust=1", "wings=2", "bust"] {
        fails(&mut s, "block.redraft", &format!(r#"{{"drafted":{drafted},"values":"{wrong}"}}"#));
    }
    run(&mut s, "block.forget", &format!(r#"{{"drafted":{drafted}}}"#));
    let last = s.doc().patterns[3].id;
    run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{last}}}"#));
    assert!(s.doc().design.blocks.is_empty(), "a block without all its pieces is none");
}

#[test]
fn drafted_blocks_are_worn() {
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":25}"#);
    for block in ["bodice", "sleeve"] {
        run(&mut s, "block.draft", &format!(r#"{{"block":"{block}"}}"#));
    }
    let out = run(&mut s, "sim.drape", r#"{"max_frames":420}"#);
    let lm = s.landmarks();
    let pos = s.cloth().unwrap().positions_mm();
    let (lo, hi) = pos.iter().fold((f32::MAX, 0.0f32), |m, p| (m.0.min(p.y), m.1.max(p.y)));
    eprintln!("bodice and sleeves: {} from {lo} to {hi}, waist {}", out.to_compact(), lm.waist_y);
    assert!(number(&out, "seamGapMax") < 12.0 && hi > lm.shoulder_y, "{}", out.to_compact());
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":28}"#);
    run(&mut s, "block.draft", r#"{"block":"trousers"}"#);
    let out = run(&mut s, "sim.drape", r#"{"max_frames":420}"#);
    let hi = s.cloth().unwrap().positions_mm().iter().map(|p| p.y).fold(0.0, f32::max);
    eprintln!("trousers: {} up to {hi}, hip {}", out.to_compact(), lm.hip_y);
    assert!(number(&out, "seamGapMax") < 12.0 && hi > lm.hip_y + 30.0);
}

#[test]
fn a_sewn_piece_folded_where_it_hangs_comes_to_rest() {
    // The upper front, cut off and sewn back, turned about its side seam where it hangs: it goes through
    // the body, the back and the sleeves with its seams torn open, and is drawn back and comes to rest.
    let mut s = session();
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "sim.drape", "{}");
    let whole = s.doc().patterns[0].id;
    let outline = piece(s.doc(), whole).outline();
    let (lo, hi) = geom::bounds(&outline);
    let y = lo.y + 0.25 * (hi.y - lo.y);
    let mut xs: Vec<f32> = Vec::new();
    for k in 0..outline.len() {
        let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
        if (a.y - y) * (b.y - y) < 0.0 {
            xs.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
        }
    }
    let (x0, x1) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
    let line = id_of(
        &run(&mut s, "line.add", &format!(r#"{{"pattern":{whole},"points":[[{x0},{y}],[{x1},{y}]]}}"#)),
        "line",
    );
    let cut = run(&mut s, "line.cut", &format!(r#"{{"line":{line},"sew":true}}"#));
    let parts = [whole, id_of(&cut, "other")];
    let upper = *parts
        .iter()
        .max_by(|a, b| piece(s.doc(), **a).bounds().1.y.total_cmp(&piece(s.doc(), **b).bounds().1.y))
        .unwrap();
    run(&mut s, "sim.step", r#"{"frames":10}"#);
    let side = piece(s.doc(), upper).points[0].id;
    let hung = s.cloth().unwrap().positions_mm();
    run(&mut s, "arrange.fold", &format!(r#"{{"pattern":{upper},"point":{side},"angle":261}}"#));
    assert_eq!(s.doc().design.bends.len(), 1);
    let now = s.ensure_cloth().unwrap().positions_mm();
    let far = now.iter().zip(&hung).map(|(p, q)| p.distance(*q)).fold(0.0f32, f32::max);
    assert!(far > 100.0, "it was folded where it hangs: {far}");
    let start = std::time::Instant::now();
    run(&mut s, "sim.step", r#"{"frames":60}"#);
    eprintln!("60 frames in {:.2?}", start.elapsed());
    let cloth = s.cloth().unwrap();
    eprintln!("folded and hung again: speed {} strain {}", cloth.speed, cloth.mean_strain());
    assert!(cloth.speed < 600.0 && cloth.mean_strain() > -0.02, "{} {}", cloth.speed, cloth.mean_strain());
}

#[test]
fn a_piece_sewn_to_others_too_is_laid_where_it_hangs() {
    // A sleeve is sewn to the front and to the back: laid over the front where it hangs, its other seams
    // are torn open; they draw it back, and the garment comes to rest.
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":30}"#);
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "sim.step", r#"{"frames":60}"#);
    let sleeve = s.doc().patterns[2].id;
    let hung = s.cloth().unwrap().positions_mm();
    run(&mut s, "arrange.superimpose", &format!(r#"{{"pattern":{sleeve},"how":"over"}}"#));
    assert!(s.doc().design.form(sleeve).is_some(), "it starts laid over");
    // Cut anew, the cloth goes on hanging, but for the sleeve, which is where it was laid.
    s.ensure_cloth().unwrap();
    let start = s.doc().start(piece(s.doc(), sleeve)).at(v2(0.0, 0.0));
    let front = s.doc().patterns[0].id;
    let cloth = s.cloth().unwrap();
    let lie = super::hang::Lie::of(cloth, &[sleeve]).unwrap();
    assert!(cloth.time > 0.0 && lie.at(v2(0.0, 0.0)).0.distance(start) < 1.0);
    let at = super::hang::Lie::of(cloth, &[front]).unwrap().at(v2(0.0, 0.0)).0;
    assert!(hung.iter().any(|p| p.distance(at) < 20.0), "the front hangs where it hung");
    run(&mut s, "sim.step", r#"{"frames":90}"#);
    let cloth = s.cloth().unwrap();
    eprintln!("laid over and hung again: speed {} strain {}", cloth.speed, cloth.mean_strain());
    assert!(cloth.speed < 600.0 && cloth.mean_strain() > -0.02, "{} {}", cloth.speed, cloth.mean_strain());
}

/// The garment the browser check had made when it hung: a T-shirt with its front cut and sewn back, a
/// sleeve laid over its front and turned face for back, saved from the interface.
const HUNG: &str = include_str!("../../../data/design-hang.looma");

#[test]
fn a_sleeve_moved_across_the_draped_garment_comes_to_rest() {
    let mut s = Session::new();
    s.load(HUNG).unwrap();
    let start = std::time::Instant::now();
    run(&mut s, "sim.drape", "{}");
    eprintln!("draped in {:.2?}: {}", start.elapsed(), s.cloth_json().to_compact());
    // The left sleeve, sewn to the front and the back, taken across the front and its cloth with it.
    run(&mut s, "pattern.place", r#"{"pattern":29,"x":0,"y":1150,"z":160,"yaw":0}"#);
    run(&mut s, "cloth.move", r#"{"patterns":[29]}"#);
    // The cloth cut anew for the new place goes on hanging where it was; only the sleeve is moved.
    eprintln!("moved: {}", s.cloth_json().to_compact());
    let mut last = std::time::Instant::now();
    let mut total = 0.0f32;
    for frame in 1..=20 {
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let took = last.elapsed().as_secs_f32();
        last = std::time::Instant::now();
        total += took;
        let c = s.cloth().unwrap();
        eprintln!("frame {frame:2}: {took:.3} s, speed {:.0} mm/s, strain {:+.4}", c.speed, c.mean_strain());
    }
    let c = s.cloth().unwrap();
    assert!(c.speed < 1000.0 && c.mean_strain() > -0.02, "speed {} strain {}", c.speed, c.mean_strain());
    // Crumpling, every frame finds more cloth against cloth than the one before and the twenty took half a
    // minute; at rest they take a second or two, and a machine busy with other tests leaves room enough.
    assert!(total < 15.0, "the twenty frames took {total} s");
}

#[test]
fn pieces_are_turned_over_in_the_room_and_keep_their_drape() {
    let mut s = session();
    let a = id_of(&run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#), "pattern");
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{a},"x":0,"y":1000,"z":600}}"#));
    let at = |s: &Session| s.doc().start(piece(s.doc(), a)).at(v2(60.0, 40.0));
    assert!(at(&s).distance(v3(60.0, 1040.0, 600.0)) < 0.01);
    run(&mut s, "arrange.flip", &format!(r#"{{"patterns":[{a}]}}"#));
    assert!(at(&s).distance(v3(-60.0, 1040.0, 600.0)) < 0.01, "{:?}", at(&s));
    run(&mut s, "arrange.flip", &format!(r#"{{"patterns":[{a}],"axis":"vertical"}}"#));
    assert!(at(&s).distance(v3(-60.0, 960.0, 600.0)) < 0.01, "{:?}", at(&s));
    fails(&mut s, "arrange.flip", "{}");
    fails(&mut s, "arrange.flip", r#"{"patterns":[99999]}"#);
    // A sleeve that hangs is turned with its drape, about its middle, and the rest stays.
    let mut s = session();
    run(&mut s, "sim.settings", r#"{"particle_distance":30}"#);
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "sim.step", r#"{"frames":60}"#);
    let sleeve = s.doc().patterns[2].id;
    let front = s.doc().patterns[0].id;
    let (hung, front_was) = {
        let c = s.cloth().unwrap();
        (c.point_at(sleeve, v2(0.0, 0.0)).unwrap(), c.point_at(front, v2(0.0, 0.0)).unwrap())
    };
    run(&mut s, "arrange.flip", &format!(r#"{{"patterns":[{sleeve}]}}"#));
    let cloth = s.ensure_cloth().unwrap();
    assert!(cloth.time > 0.0, "it goes on hanging");
    assert!(cloth.point_at(front, v2(0.0, 0.0)).unwrap().distance(front_was) < 0.5, "the front stays");
    assert!(cloth.point_at(sleeve, v2(0.0, 0.0)).unwrap().distance(hung) > 5.0, "the sleeve was turned");
    run(&mut s, "sim.step", r#"{"frames":60}"#);
    let cloth = s.cloth().unwrap();
    assert!(cloth.speed < 600.0 && cloth.mean_strain() > -0.02, "{} {}", cloth.speed, cloth.mean_strain());
}

#[test]
fn the_outline_of_a_piece_is_given_where_it_hangs() {
    let mut s = session();
    let (a, _) = panels(&mut s);
    let out = run(&mut s, "draw.outline", &format!(r#"{{"pattern":{a}}}"#));
    let points = out.get("points").and_then(Json::as_array).unwrap();
    let edges = out.get("edges").and_then(Json::as_array).unwrap();
    assert_eq!((points.len(), edges.len()), (4, 4));
    // The rectangle stands at x -100, 200 wide and 300 high round y 1000, at z 600.
    let corner = |j: &Json| {
        let v: Vec<f32> =
            j.get("at").and_then(Json::as_array).unwrap().iter().filter_map(Json::as_f32).collect();
        v3(v[0], v[1], v[2])
    };
    let mut xs: Vec<f32> = points.iter().map(|p| corner(p).x).collect();
    xs.sort_by(f32::total_cmp);
    assert!((xs[0] + 200.0).abs() < 0.5 && xs[3].abs() < 0.5, "{xs:?}");
    assert!(points.iter().all(|p| (corner(p).z - 600.0).abs() < 0.5));
    let long: f32 = edges
        .iter()
        .map(|e| {
            let v: Vec<f32> =
                e.get("path").and_then(Json::as_array).unwrap().iter().filter_map(Json::as_f32).collect();
            v.chunks_exact(3)
                .collect::<Vec<_>>()
                .windows(2)
                .map(|w| v3(w[0][0], w[0][1], w[0][2]).distance(v3(w[1][0], w[1][1], w[1][2])))
                .sum::<f32>()
        })
        .sum();
    assert!((long - 1000.0).abs() < 2.0, "{long}");
    fails(&mut s, "draw.outline", r#"{"pattern":99999}"#);
}

#[test]
fn a_drafted_block_is_graded_from_a_table_of_sizes() {
    let mut s = session();
    let out = run(&mut s, "block.draft", r#"{"block":"skirt"}"#);
    let (drafted, pieces) = (id_of(&out, "drafted"), ids(&out, "patterns"));
    let table = r#"S: hip=-40, waist=-40; M; L: hip=+40, waist=+40, length=620"#;
    let out = run(&mut s, "block.grade", &format!(r#"{{"drafted":{drafted},"sizes":"{table}"}}"#));
    let sizes = ids(&out, "sizes");
    let group = s.doc().production.group(id_of(&out, "group")).unwrap().clone();
    assert_eq!(group.sizes.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["S", "M", "L"]);
    assert_eq!(group.base, sizes[1]);
    // Each piece in L is the block drafted with L's values, corner for corner.
    let value = |s: &Session, k: &str| s.doc().design.blocks[0].values.iter().find(|v| v.0 == k).unwrap().1;
    let (hip, waist) = (value(&s, "hip"), value(&s, "waist"));
    let again = format!(
        r#"{{"drafted":{drafted},"values":"hip={},waist={},length=620","new":true}}"#,
        hip + 40.0,
        waist + 40.0
    );
    let as_new = run(&mut s, "block.redraft", &again);
    let fresh = ids(&as_new, "patterns");
    for (&p, &q) in pieces.iter().zip(&fresh) {
        let graded = s.doc().production.graded.iter().find(|g| g.pattern == p).unwrap();
        let large = cc_core::grade::in_size(piece(s.doc(), p), graded, sizes[2]);
        let want = piece(s.doc(), q);
        assert_eq!(large.points.len(), want.points.len());
        for (a, b) in large.points.iter().zip(&want.points) {
            assert!(a.p.distance(b.p) < 0.05, "{:?} against {:?}", a.p, b.p);
        }
        // And in S it is narrower.
        let small = cc_core::grade::in_size(piece(s.doc(), p), graded, sizes[0]);
        let wide = |pat: &Pattern| pat.bounds().1.x - pat.bounds().0.x;
        assert!(wide(&small) < wide(piece(s.doc(), p)) - 5.0);
    }
    // Refused, and nothing changed.
    for wrong in ["S: hip=-40; L: hip=+40", "M; L", "S: wings=3; M", "S: hip=1; M"] {
        fails(&mut s, "block.grade", &format!(r#"{{"drafted":{drafted},"sizes":"{wrong}"}}"#));
    }
    let p = piece(s.doc(), pieces[0]).points[0].id;
    run(&mut s, "point.move", &format!(r#"{{"pattern":{},"point":{p},"dx":3}}"#, pieces[0]));
    fails(&mut s, "block.grade", &format!(r#"{{"drafted":{drafted},"sizes":"{table}"}}"#));
    run(&mut s, "block.grade", &format!(r#"{{"drafted":{drafted},"sizes":"{table}","force":true}}"#));
    assert_eq!(s.doc().production.groups.len(), 2);
}
