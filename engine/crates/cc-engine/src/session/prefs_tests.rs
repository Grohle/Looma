//! The preferences of the room and the table: wind controllers, the floor of the room, what the
//! pointer is drawn to while shapes are drawn, and what the fold tool of the room keeps in step.
//! Real values, refusals that change nothing, and a save and read after each change.

use super::*;
use cc_core::doc::{Pattern, Placement, Point};
use cc_core::math::v3;
use cc_core::wind::MAX_WINDS;

fn run(s: &mut Session, id: &str, args: Json) -> Json {
    s.execute(id, &args).unwrap_or_else(|e| panic!("{id} {}: {e}", args.to_compact()))
}

fn fails(s: &mut Session, id: &str, args: Json) -> CommandError {
    let (text, undo) = (s.project_text(), s.undo.len());
    let e = s.execute(id, &args).expect_err(id);
    assert_eq!((s.project_text() == text, s.undo.len()), (true, undo), "{id}");
    e
}

fn args(text: &str) -> Json {
    Json::parse(text).unwrap()
}

fn id(j: &Json, key: &str) -> Id {
    j.get(key).and_then(Json::as_u32).unwrap_or_else(|| panic!("no {key} in {}", j.to_compact()))
}

fn survives(s: &Session) {
    let text = s.project_text();
    let mut back = Session::new();
    back.load(&text).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.doc, s.doc);
}

/// A flat piece of cloth high up, out of the mannequin's way: what falls, drifts or rests in the room.
fn sheet(s: &mut Session) {
    s.body_cell = 20.0;
    run(s, "sim.settings", args(r#"{"particle_distance":30}"#));
    let points = cc_core::doc::rectangle_points(300.0, 300.0)
        .into_iter()
        .map(|p| Point { id: s.doc.new_id(), p, curve: Vec::new(), bezier: false })
        .collect();
    let id = s.doc.new_id();
    let fabric = s.doc.fabrics[0].id;
    s.doc.patterns.push(Pattern {
        id,
        name: "Sheet".into(),
        points,
        position: cc_core::math::Vec2::ZERO,
        rotation: 0.0,
        fabric,
        placement: Placement { origin: v3(0.0, 500.0, 600.0), yaw: 0.0, pitch: 0.0, roll: 0.0, radius: 0.0 },
        particle_distance: None,
        layer: 0,
        frozen: false,
        cutting: cc_core::doc::Cutting::default(),
        inner: Vec::new(),
    });
}

/// Where the piece of cloth is, in millimetres.
fn places(s: &Session) -> Vec<cc_core::math::Vec3> {
    s.cloth.as_ref().expect("the cloth was built").positions_mm()
}

fn mean_x(s: &Session) -> f32 {
    let all = places(s);
    all.iter().map(|p| p.x).sum::<f32>() / all.len().max(1) as f32
}

#[test]
fn wind_controllers_are_made_changed_copied_and_kept() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    let made = run(&mut s, "wind.add", args(r#"{"name":"North"}"#));
    let first = id(&made, "wind");
    assert_eq!(made.get("kind").and_then(Json::as_str), Some("spherical"));
    assert_eq!(s.doc.wind.len(), 1);
    let w = &s.doc.wind[0];
    assert_eq!((w.id, w.name.as_str(), w.on), (first, "North", true));
    assert_eq!(w.strength, 30.0, "the strength a new wind comes with");
    // A place of its own: out from where the camera looks, at about the height of a shoulder.
    let across = (w.at.x * w.at.x + w.at.z * w.at.z).sqrt();
    assert!((1150.0..1250.0).contains(&across), "the wind stands {across} mm out");
    assert!((1300.0..1800.0).contains(&w.at.y), "and {} mm up", w.at.y);
    survives(&s);

    let made = run(
        &mut s,
        "wind.add",
        args(
            r#"{"kind":"planar","x":-1200,"y":400,"z":0,"turn":90,"strength":75.5,"decay":20,"frequency":4,"turbulence":30,"bound":"limited","reach":3000}"#,
        ),
    );
    let second = id(&made, "wind");
    assert_eq!(made.get("kind").and_then(Json::as_str), Some("planar"));
    assert_eq!(s.doc.wind[1].name, "Wind 2", "one of many has its own number");
    let w = &s.doc.wind[1];
    assert_eq!(
        (w.kind.key(), w.at.x, w.at.y, w.at.z, w.turn, w.strength, w.decay, w.frequency, w.turbulence),
        ("planar", -1200.0, 400.0, 0.0, 90.0, 75.5, 20.0, 4.0, 30.0)
    );
    assert_eq!(w.reach, Some(3000.0), "a bounded wind reaches only so far");
    survives(&s);

    // What one command changes of a controller: switched off, softened, and let loose on the room.
    run(
        &mut s,
        "wind.update",
        args(&format!(r#"{{"wind":{second},"on":false,"strength":10,"bound":"unlimited"}}"#)),
    );
    let w = &s.doc.wind[1];
    assert_eq!((w.on, w.strength, w.reach), (false, 10.0, None));
    survives(&s);

    // A copy of its own, with everything it was set to, beside it.
    let made = run(&mut s, "wind.duplicate", args(&format!(r#"{{"wind":{second}}}"#)));
    let third = id(&made, "wind");
    assert_eq!(s.doc.wind.len(), 3);
    let (b, c) = (&s.doc.wind[1], &s.doc.wind[2]);
    assert_eq!(
        (c.kind, c.on, c.strength, c.turn, c.tilt, c.reach),
        (b.kind, b.on, b.strength, b.turn, b.tilt, b.reach)
    );
    assert_eq!(c.at.x, b.at.x + 200.0, "the copy stands beside the one it came from");
    assert_ne!(c.id, b.id);
    survives(&s);

    run(&mut s, "wind.delete", args(&format!(r#"{{"winds":[{first},{third}]}}"#)));
    assert_eq!(s.doc.wind.iter().map(|w| w.id).collect::<Vec<_>>(), vec![second]);
    survives(&s);

    // What the interface is shown of them.
    let list = run(&mut s, "wind.list", Json::Null);
    let winds = list.get("winds").and_then(Json::as_array).unwrap();
    assert_eq!(winds.len(), 1);
    assert_eq!(winds[0].get("name").and_then(Json::as_str), Some("Wind 2"));
}

#[test]
fn wind_refusals_leave_the_room_as_it_was() {
    let mut s = Session::new();
    let first = id(&run(&mut s, "wind.add", Json::Null), "wind");
    let before = s.doc.wind.clone();
    fails(&mut s, "wind.update", args(r#"{"wind":9,"strength":50}"#));
    fails(&mut s, "wind.duplicate", args(r#"{"wind":9}"#));
    fails(&mut s, "wind.delete", args(r#"{"winds":[9]}"#));
    fails(&mut s, "wind.add", args(r#"{"kind":"sideways"}"#));
    fails(&mut s, "wind.add", args(r#"{"strength":101}"#));
    fails(&mut s, "wind.add", args(r#"{"frequency":-1}"#));
    fails(&mut s, "wind.add", args(r#"{"reach":10}"#));
    assert_eq!(s.doc.wind, before, "nothing changed by what was refused");
    // The room can hold only so many winds.
    for _ in 0..MAX_WINDS - 1 {
        run(&mut s, "wind.add", Json::Null);
    }
    let full = s.doc.wind.clone();
    let error = fails(&mut s, "wind.add", Json::Null);
    assert_eq!(s.doc.wind, full);
    assert!(error.message.contains("as many winds"), "{}", error.message);
    assert_eq!(s.doc.wind.len(), MAX_WINDS);
    // The one that is there can still be asked for by name.
    run(&mut s, "wind.update", args(&format!(r#"{{"wind":{first},"strength":5}}"#)));
    assert_eq!(s.doc.wind[0].strength, 5.0);
}

#[test]
fn wind_is_undone_and_made_again_as_one_step() {
    let mut s = Session::new();
    run(&mut s, "wind.add", args(r#"{"strength":80}"#));
    run(&mut s, "wind.update", args(r#"{"wind":1,"strength":40}"#));
    assert_eq!(s.doc.wind[0].strength, 40.0);
    run(&mut s, "edit.undo", Json::Null);
    assert_eq!(s.doc.wind[0].strength, 80.0, "the change of one command is one step back");
    run(&mut s, "edit.undo", Json::Null);
    assert!(s.doc.wind.is_empty(), "the wind itself is one step more back");
    run(&mut s, "edit.redo", Json::Null);
    assert_eq!(s.doc.wind.len(), 1);
}

#[test]
fn the_floor_stops_the_cloth_or_lets_it_fall() {
    let mut s = Session::new();
    sheet(&mut s);
    // The floor as it comes: the piece falls from 500 mm and comes to rest on it.
    run(&mut s, "sim.step", args(r#"{"frames":90}"#));
    let rest = places(&s).iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    assert!(rest < 100.0, "the sheet rests {} mm up", rest);
    assert!(rest > -1.0, "nothing sinks through the floor");
    let (was, undo) = (s.project_text(), s.undo.len());
    run(&mut s, "sim.settings", args(r#"{"ground":false}"#));
    assert!(s.project_text() != was && s.undo.len() == undo + 1);
    survives(&s);
    // Without a floor, the piece falls for as long as it is simulated.
    run(&mut s, "sim.step", args(r#"{"frames":30}"#));
    let lowest = places(&s).iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    assert!(lowest < -300.0, "with no floor the cloth fell only to {lowest} mm");
    // And a floor may be put at any height.
    run(&mut s, "sim.settings", args(r#"{"ground":true,"ground_height":300}"#));
    run(&mut s, "sim.reset", Json::Null);
    run(&mut s, "sim.step", args(r#"{"frames":90}"#));
    let lowest = places(&s).iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    assert!((295.0..310.0).contains(&lowest), "the sheet rests at {} mm on a floor at 300", lowest);
    survives(&s);
}

#[test]
fn the_floor_is_kept_in_the_project_file() {
    let mut s = Session::new();
    run(&mut s, "sim.settings", args(r#"{"ground":false,"ground_height":-40}"#));
    assert!(!s.doc.sim.ground && s.doc.sim.ground_height == -40.0);
    survives(&s);
    // Wrong values are refused and change nothing.
    fails(&mut s, "sim.settings", args(r#"{"ground_height":3000}"#));
    assert!(!s.doc.sim.ground && s.doc.sim.ground_height == -40.0);
    run(&mut s, "sim.settings", args(r#"{"ground":true,"ground_height":0}"#));
    assert!(s.doc.sim.ground && s.doc.sim.ground_height == 0.0);
    survives(&s);
}

#[test]
fn the_wind_moves_the_cloth_only_where_it_reaches() {
    let mut s = Session::new();
    sheet(&mut s);
    run(&mut s, "sim.step", args(r#"{"frames":1}"#));
    // What the cloth does with no wind at all, for the runs after it to be measured against.
    run(&mut s, "sim.step", args(r#"{"frames":30}"#));
    let calm = mean_x(&s);
    run(&mut s, "sim.reset", Json::Null);
    // A planar wind from the left, blowing to the right, hard enough to see.
    run(
        &mut s,
        "wind.add",
        args(r#"{"kind":"planar","x":-2000,"y":1000,"z":600,"turn":90,"strength":60,"decay":0}"#),
    );
    run(&mut s, "sim.step", args(r#"{"frames":30}"#));
    let blown = mean_x(&s);
    assert!(
        (blown - calm).abs() > 50.0,
        "the wind carried the sheet only {} mm to the right beyond its own drift",
        blown - calm
    );
    // The same wind, reaching only a short way: the sheet, far away, never feels it.
    run(&mut s, "wind.update", args(r#"{"wind":1,"bound":"limited","reach":60}"#));
    run(&mut s, "sim.reset", Json::Null);
    run(&mut s, "sim.step", args(r#"{"frames":30}"#));
    let still = mean_x(&s);
    assert!(
        (still - calm).abs() < 2.0,
        "outside its reach the wind added {} mm to the sheet's own drift",
        still - calm
    );
    // And a wind switched off is no wind at all.
    run(&mut s, "wind.update", args(r#"{"wind":1,"on":false,"bound":"unlimited"}"#));
    run(&mut s, "sim.reset", Json::Null);
    run(&mut s, "sim.step", args(r#"{"frames":30}"#));
    let off = mean_x(&s);
    assert!((off - calm).abs() < 2.0, "with the wind off it added {} mm", off - calm);
}

#[test]
fn the_wind_blows_by_its_kind_strength_fading_gusts_and_turbulence() {
    let mut s = Session::new();
    sheet(&mut s);
    run(&mut s, "sim.step", args(r#"{"frames":1}"#));
    run(&mut s, "sim.step", args(r#"{"frames":30}"#));
    let calm = mean_x(&s);
    // How far one wind alone carries the sheet across, beyond its own drift, in millimetres.
    let blown = |s: &mut Session, wind: &str| -> f32 {
        let all: Vec<Json> = s.doc.wind.iter().map(|w| Json::from(w.id)).collect();
        if !all.is_empty() {
            run(s, "wind.delete", Json::obj().with("winds", Json::Arr(all)));
        }
        run(s, "wind.add", args(wind));
        run(s, "sim.reset", Json::Null);
        run(s, "sim.step", args(r#"{"frames":30}"#));
        mean_x(s) - calm
    };
    // One way: to the right at 90, to the left at 270, and harder the stronger it is.
    let soft =
        blown(&mut s, r#"{"kind":"planar","x":-2000,"y":500,"z":600,"turn":90,"strength":30,"decay":0}"#);
    let hard =
        blown(&mut s, r#"{"kind":"planar","x":-2000,"y":500,"z":600,"turn":90,"strength":60,"decay":0}"#);
    let back =
        blown(&mut s, r#"{"kind":"planar","x":-2000,"y":500,"z":600,"turn":270,"strength":60,"decay":0}"#);
    assert!(soft > 10.0 && hard > 1.6 * soft, "strength 30 carried it {soft} mm, 60 {hard} mm");
    assert!(back < -10.0 && (back + hard).abs() < 0.2 * hard, "the other way it went {back} mm");
    // From where it stands, outwards: from the left it blows right, from the right it blows left,
    // whatever its direction says.
    let left =
        blown(&mut s, r#"{"kind":"spherical","x":-1000,"y":500,"z":600,"turn":270,"strength":60,"decay":0}"#);
    let right =
        blown(&mut s, r#"{"kind":"spherical","x":1000,"y":500,"z":600,"turn":270,"strength":60,"decay":0}"#);
    assert!(left > 10.0 && right < -10.0, "spherical from the left {left} mm, from the right {right} mm");
    // Fading along its way: two metres off, a wind that fades carries it less far, and bends down in
    // an arc, so that it pushes the sheet lower than a wind that goes straight on.
    let mean_y = |s: &Session| {
        let all = places(s);
        all.iter().map(|p| p.y).sum::<f32>() / all.len().max(1) as f32
    };
    blown(&mut s, r#"{"kind":"planar","x":-2000,"y":500,"z":600,"turn":90,"strength":60,"decay":0}"#);
    let straight = mean_y(&s);
    let faded =
        blown(&mut s, r#"{"kind":"planar","x":-2000,"y":500,"z":600,"turn":90,"strength":60,"decay":50}"#);
    let arched = mean_y(&s);
    assert!(faded > 1.0 && faded < 0.6 * hard, "fading, it carried it {faded} mm against {hard} mm");
    assert!(arched < straight - 5.0, "fading, it left the sheet at {arched} mm against {straight} mm");
    // Gusts: over a four-second cycle it swells and drops, so in its first half second it blows
    // less than a steady wind but still blows.
    let gusty = blown(
        &mut s,
        r#"{"kind":"planar","x":-2000,"y":500,"z":600,"turn":90,"strength":60,"decay":0,"frequency":4}"#,
    );
    assert!(gusty > 1.0 && gusty < 0.98 * hard, "gusting, it carried it {gusty} mm against {hard} mm");
    // Turbulence: erratic, so not as the steady wind, but the same each time it is run.
    let wild =
        r#"{"kind":"planar","x":-2000,"y":500,"z":600,"turn":90,"strength":60,"decay":0,"turbulence":100}"#;
    let first = blown(&mut s, wild);
    let again = blown(&mut s, wild);
    assert!((first - hard).abs() > 0.5, "turbulence changed nothing: {first} mm against {hard} mm");
    assert_eq!(first, again, "turbulence is not the same when run again");
}

#[test]
fn preferences_of_the_interface_are_kept_and_checked() {
    let mut s = Session::new();
    let made = run(
        &mut s,
        "session.preferences",
        args(
            r#"{"language":"es","rotate":"alt-left","pan":"middle","zoom":"shift-right","antialias":"4","currency":"eur","sync_fold":false}"#,
        ),
    );
    assert_eq!(made.get("language").and_then(Json::as_str), Some("es"));
    assert_eq!(made.get("rotate").and_then(Json::as_str), Some("alt-left"));
    assert_eq!(made.get("pan").and_then(Json::as_str), Some("middle"));
    assert_eq!(made.get("zoom").and_then(Json::as_str), Some("shift-right"));
    assert_eq!(made.get("antialias").and_then(Json::as_str), Some("4"));
    assert_eq!(made.get("currency").and_then(Json::as_str), Some("eur"));
    assert!(!made.get("sync_fold").unwrap().as_bool().unwrap());
    // What is written can be read again from the same text, as the interface keeps it.
    let kept = run(&mut s, "desk.save", args(r#"{"part":"preferences"}"#));
    let text = kept.get("text").and_then(Json::as_str).unwrap();
    let mut back = Session::new();
    run(&mut back, "desk.load", Json::obj().with("text", Json::str(text)));
    assert_eq!(back.seeing.preferences, s.seeing.preferences);
    // 'preset' gives the combinations back to the preset's own.
    let made =
        run(&mut s, "session.preferences", args(r#"{"rotate":"preset","pan":"preset","zoom":"preset"}"#));
    for name in ["rotate", "pan", "zoom"] {
        assert_eq!(made.get(name), Some(&Json::Null), "{name}");
    }
    // Unknown words are refused and leave everything as it was.
    let before = s.seeing.preferences.clone();
    for wrong in [
        r#"{"language":"fr"}"#,
        r#"{"rotate":"meta-left"}"#,
        r#"{"antialias":"3"}"#,
        r#"{"currency":"peseta"}"#,
    ] {
        fails(&mut s, "session.preferences", args(wrong));
    }
    assert_eq!(s.seeing.preferences, before);
}

#[test]
fn folding_in_the_room_keeps_the_fold_angle_in_step_or_not() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    let piece = id(&run(&mut s, "pattern.add-rectangle", args(r#"{"width":400,"height":600}"#)), "pattern");
    let line = id(
        &run(&mut s, "line.add", args(&format!(r#"{{"pattern":{piece},"points":[[-150,0],[150,0]]}}"#))),
        "line",
    );
    let angle = |s: &Session| {
        s.doc
            .patterns
            .iter()
            .find(|p| p.id == piece)
            .unwrap()
            .inner
            .iter()
            .find(|l| l.id == line)
            .unwrap()
            .fold
    };
    // As the person prefers: folding in the room does not write the angle on the line.
    run(&mut s, "session.preferences", args(r#"{"sync_fold":false}"#));
    run(&mut s, "arrange.fold", args(&format!(r#"{{"line":{line},"angle":40}}"#)));
    assert_eq!(angle(&s), 180.0, "the fold angle of the line is untouched");
    assert_eq!(s.doc.design.bends.len(), 1, "the piece still starts folded");
    survives(&s);
    // And with the preference on, the line is given the same fold angle.
    run(&mut s, "session.preferences", args(r#"{"sync_fold":true}"#));
    run(&mut s, "arrange.fold", args(&format!(r#"{{"line":{line},"angle":90}}"#)));
    assert_eq!(angle(&s), 90.0);
    survives(&s);
    // Said outright, a command may do either whatever the preference is.
    run(&mut s, "arrange.fold", args(&format!(r#"{{"line":{line},"angle":120,"sync":false}}"#)));
    assert_eq!(angle(&s), 90.0, "a command that says not to sync does not");
}

#[test]
fn the_table_snaps_to_pieces_and_draws_guides_as_asked() {
    let mut s = Session::new();
    run(&mut s, "table.settings", args(r#"{"snap_pattern":false,"smart_guide":false}"#));
    assert!(!s.desk.table.snap_pattern && !s.desk.table.smart_guide);
    // They are kept with the rest of the table's settings.
    let kept = run(&mut s, "desk.save", args(r#"{"part":"table"}"#));
    let text = kept.get("text").and_then(Json::as_str).unwrap();
    let mut back = Session::new();
    run(&mut back, "desk.load", Json::obj().with("text", Json::str(text)));
    assert!(!back.desk.table.snap_pattern && !back.desk.table.smart_guide);
    // And put back as they came.
    run(&mut s, "table.settings", args(r#"{"reset":true}"#));
    assert!(s.desk.table.snap_pattern && s.desk.table.smart_guide);
    fails(&mut s, "table.settings", args(r#"{"smart_guide":"maybe"}"#));
}
