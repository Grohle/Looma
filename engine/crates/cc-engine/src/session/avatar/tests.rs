use super::*;
use cc_core::doc::Solver;

fn run(s: &mut Session, id: &str, args: &str) -> Json {
    s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {}", e.message))
}

/// Runs a command that must be refused, and checks that it left the garment as it was.
fn fails(s: &mut Session, id: &str, args: &str) -> CommandError {
    let before = s.doc().clone();
    let e = s.execute(id, &Json::parse(args).unwrap()).expect_err(id);
    assert_eq!(s.doc(), &before, "{id} {args} changed the garment");
    e
}

fn session() -> Session {
    let mut s = Session::new();
    s.body_cell = 14.0;
    s
}

fn at(s: &mut Session, joint: &str) -> Vec3 {
    let joints = run(s, "avatar.joints", "{}");
    let list = joints.get("joints").and_then(Json::as_array).unwrap();
    let j = list.iter().find(|j| j.get("key").and_then(Json::as_str) == Some(joint)).unwrap();
    let p = j.get("at").and_then(Json::as_array).unwrap();
    v3(p[0].as_f32().unwrap(), p[1].as_f32().unwrap(), p[2].as_f32().unwrap())
}

fn text(json: &Json) -> String {
    json.get("text").and_then(Json::as_str).unwrap().to_string()
}

/// Saves and opens the project, and checks that nothing of it was lost.
fn reopened(s: &mut Session) {
    let text = s.save();
    let mut other = session();
    other.load(&text).unwrap();
    assert_eq!(other.doc(), s.doc());
    if s.cloth().is_none() {
        assert_eq!(other.save(), text);
    }
}

/// How deep the cloth is inside the body, over its points: the deepest, and the share deeper than 2 mm.
fn inside(s: &mut Session) -> (f32, f32) {
    let points = s.cloth().unwrap().positions_mm();
    let body = s.ensure_body();
    let grid = BodyGrid::from_surface(&body.mesh, body.grid.landmarks, 8.0);
    let depths: Vec<f32> = points.iter().map(|&p| -grid.distance(p)).collect();
    let deep = depths.iter().filter(|&&d| d > 2.0).count();
    (depths.iter().copied().fold(0.0, f32::max), deep as f32 / depths.len() as f32)
}

#[test]
fn a_joint_turns_as_far_as_it_goes_and_the_other_side_with_it() {
    let mut s = session();
    let hand = at(&mut s, "left-wrist");
    run(&mut s, "avatar.joint", r#"{"joint":"left-shoulder","side":40}"#);
    let up = at(&mut s, "left-wrist");
    assert!(up.y > hand.y + 150.0, "the arm went up: {hand:?} {up:?}");
    assert!((at(&mut s, "right-wrist").x + hand.x).abs() < 3.0, "the other one did not");
    run(&mut s, "avatar.joint", r#"{"joint":"left-shoulder","side":10,"by":true,"symmetric":true}"#);
    let (l, r) = (at(&mut s, "left-wrist"), at(&mut s, "right-wrist"));
    assert!((l - v3(-r.x, r.y, r.z)).length() < 3.0, "{l:?} {r:?}");
    assert_eq!(s.doc().avatar.figure.pose.turns[6], [0.0, 50.0, 0.0]);
    // As far as the joint goes, and no further; a knee does not go to the side.
    run(&mut s, "avatar.joint", r#"{"joint":"left-knee","bend":400}"#);
    assert_eq!(s.doc().avatar.figure.pose.turns[15], [140.0, 0.0, 0.0]);
    assert_eq!(fails(&mut s, "avatar.joint", r#"{"joint":"left-knee","side":10}"#).code, "refused");
    assert_eq!(fails(&mut s, "avatar.joint", r#"{"joint":"left-ear","side":10}"#).code, "bad-argument");
    reopened(&mut s);
    run(&mut s, "avatar.reset-joints", r#"{"joint":"left-knee"}"#);
    run(&mut s, "avatar.reset-joints", "{}");
    assert!(s.doc().avatar.figure.pose.is_standing());
    assert!((at(&mut s, "left-wrist") - hand).length() < 1e-3);
}

#[test]
fn every_pose_stands_on_the_floor_with_its_skin_whole() {
    let mut s = session();
    let rest = s.body_mesh().clone();
    // The longest side of a triangle: skin that is torn is drawn out far longer than any there was.
    let longest = |m: &Surface| -> f32 {
        let p = |i: u32| m.positions[i as usize];
        let sides = m.triangles.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]);
        sides.map(|(a, b)| p(a).distance(p(b))).fold(0.0, f32::max)
    };
    let volume = |m: &Surface| -> f32 {
        let p = |i: u32| m.positions[i as usize];
        m.triangles.iter().map(|t| p(t[0]).dot(p(t[1]).cross(p(t[2]))) / 6.0e6).sum()
    };
    let (side, litres) = (longest(&rest), volume(&rest));
    for key in poses::KEYS {
        run(&mut s, "avatar.pose", &format!(r#"{{"pose":"{key}"}}"#));
        let mesh = s.body_mesh().clone();
        assert!(mesh.bounds().0.y.abs() < 0.01, "{key} stands at {}", mesh.bounds().0.y);
        assert!(mesh.positions.iter().all(|p| p.is_finite()));
        // Neither torn nor collapsed. Skin blended between bones does lose some volume where it folds (the
        // groin and the belly of a seated body: about a twentieth of it); a collapsed limb would lose more.
        let now = volume(&mesh);
        assert!((now / litres - 1.0).abs() < 0.06, "{key}: {now} l, standing {litres} l");
        assert!(longest(&mesh) < 1.35 * side, "{key}: skin drawn out to {}, {side} at rest", longest(&mesh));
        let l = s.landmarks();
        assert!((l.arm_dir.length() - 1.0).abs() < 1e-3 && l.arm_length > 400.0, "{key} {l:?}");
        reopened(&mut s);
    }
    run(&mut s, "avatar.pose", r#"{"pose":"standing"}"#);
    assert_eq!(s.body_mesh().positions, rest.positions, "and back exactly as it was");
    assert_eq!(fails(&mut s, "avatar.pose", "{}").code, "bad-argument");
    assert_eq!(fails(&mut s, "avatar.pose", r#"{"saved":"none"}"#).code, "not-found");
}

#[test]
fn the_grid_and_the_landmarks_follow_the_pose() {
    let mut s = session();
    let down = at(&mut s, "left-wrist");
    run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
    let out = at(&mut s, "left-elbow");
    let body = s.ensure_body();
    assert!(body.grid.distance(out) < -10.0, "the arm is where it is drawn");
    assert!(body.grid.distance(down) > 20.0, "and no longer where it was");
    assert!(body.grid.landmarks.arm_dir.x > 0.97, "{:?}", body.grid.landmarks.arm_dir);
    // What is drafted does not depend on it, and what is measured does not either.
    let girth = s.standing_landmarks();
    assert_eq!(s.landmarks().bust_girth, girth.bust_girth);
    assert_eq!(run(&mut s, "measure", "{}"), run(&mut session(), "measure", "{}"));
}

#[test]
fn a_hand_reaches_a_place_and_what_is_held_stays() {
    let mut s = session();
    let goal = v3(260.0, 1150.0, 330.0);
    let (x, y, z) = (goal.x, goal.y, goal.z);
    let foot = at(&mut s, "left-ankle");
    run(&mut s, "avatar.reach", &format!(r#"{{"joint":"left-wrist","x":{x},"y":{y},"z":{z}}}"#));
    assert!((at(&mut s, "left-wrist") - goal).length() < 3.0, "{:?}", at(&mut s, "left-wrist"));
    let turns = s.doc().avatar.figure.pose.turns;
    assert!(turns[1] == [0.0; 3] && turns[5] == [0.0; 3] && turns[19] == [0.0; 3], "only the arm moved");
    assert!((at(&mut s, "left-ankle") - foot).length() < 0.01);
    // Out of the arm's reach: the trunk helps when the whole body may.
    let far = |s: &mut Session, range: &str, more: &str| {
        run(s, "avatar.reset-joints", "{}");
        let args = format!(r#"{{"joint":"left-wrist","x":350,"y":700,"z":650,"range":"{range}"{more}}}"#);
        run(s, "avatar.reach", &args);
        (at(s, "left-wrist") - v3(350.0, 700.0, 650.0)).length()
    };
    let (arm, body) = (far(&mut s, "part", ""), far(&mut s, "body", ""));
    assert!(body < arm - 60.0, "the arm alone is {arm} mm short, the body {body}");
    assert!(s.doc().avatar.figure.pose.turns[1] != [0.0; 3]);
    far(&mut s, "body", r#","hold":"waist, left-elbow""#);
    let turns = s.doc().avatar.figure.pose.turns;
    assert!(turns[1] == [0.0; 3] && turns[7] == [0.0; 3] && turns[2] != [0.0; 3]);
    // The right hand is kept where it is while the trunk leans.
    let right = {
        run(&mut s, "avatar.reset-joints", "{}");
        at(&mut s, "right-wrist")
    };
    far(&mut s, "body", r#","still":"right-wrist""#);
    assert!((at(&mut s, "right-wrist") - right).length() < 12.0);
    // Dragged in steps, as by hand, with the other hand kept: it neither strays nor lays the body down.
    run(&mut s, "avatar.reset-joints", "{}");
    let start = at(&mut s, "left-wrist");
    for k in 1..=8 {
        let to = start + v3(130.0, 560.0, 0.0) * (k as f32 / 8.0);
        let args = format!(
            r#"{{"joint":"left-wrist","x":{},"y":{},"z":{},"range":"body","still":"right-wrist"}}"#,
            to.x, to.y, to.z
        );
        run(&mut s, "avatar.reach", &args);
    }
    let (left, kept) = (at(&mut s, "left-wrist"), at(&mut s, "right-wrist"));
    assert!((left - start - v3(130.0, 560.0, 0.0)).length() < 30.0, "{start:?} {left:?}");
    assert!((kept - right).length() < 20.0, "{right:?} {kept:?}");
    assert!(at(&mut s, "head").y > 1350.0, "the body still stands: {:?}", at(&mut s, "head"));
    assert_eq!(
        fails(&mut s, "avatar.reach", r#"{"joint":"left-wrist","x":0,"y":0,"z":0,"hold":"nose"}"#).code,
        "bad-argument"
    );
    reopened(&mut s);
}

#[test]
fn the_hips_carry_the_mannequin_or_bend_its_knees() {
    let mut s = session();
    let (hips, foot) = (at(&mut s, "hips"), at(&mut s, "left-ankle"));
    let to = format!(r#"{{"joint":"hips","x":{},"y":{},"z":{}}}"#, hips.x + 200.0, hips.y + 50.0, hips.z);
    run(&mut s, "avatar.reach", &to);
    assert!((at(&mut s, "left-ankle") - foot - v3(200.0, 50.0, 0.0)).length() < 0.1);
    run(&mut s, "avatar.move-to", r#"{"place":"ground"}"#);
    assert!(s.body_mesh().bounds().0.y.abs() < 0.01);
    run(&mut s, "avatar.move-to", r#"{"place":"center"}"#);
    assert!((at(&mut s, "hips") - hips).length() < 0.1);
    let to = format!(r#"{{"joint":"hips","x":0,"y":{},"z":{},"range":"body"}}"#, hips.y - 120.0, hips.z);
    run(&mut s, "avatar.reach", &to);
    let (hips2, foot2) = (at(&mut s, "hips"), at(&mut s, "left-ankle"));
    assert!((hips2.y - hips.y + 120.0).abs() < 25.0, "{hips:?} {hips2:?}");
    assert!((foot2 - foot).length() < 40.0, "{foot:?} {foot2:?}");
    assert!(s.doc().avatar.figure.pose.turns[15][0] > 20.0, "the knee gives");
    run(&mut s, "avatar.move", r#"{"x":100,"turn":90,"by":true}"#);
    assert_eq!(s.doc().avatar.figure.pose.at.x, 100.0);
    assert_eq!(s.doc().avatar.figure.pose.turns[0][2], 90.0);
    reopened(&mut s);
}

#[test]
fn poses_are_kept_in_the_garment_and_in_files_and_mirrored() {
    let mut s = session();
    run(&mut s, "avatar.pose", r#"{"pose":"walking"}"#);
    let walking = s.doc().avatar.figure.pose.clone();
    run(&mut s, "avatar.keep-pose", r#"{"name":"Step"}"#);
    let file = text(&run(&mut s, "avatar.save-pose", "{}"));
    run(&mut s, "avatar.flip-pose", "{}");
    assert_eq!(s.doc().avatar.figure.pose, walking.mirrored());
    run(&mut s, "avatar.pose", r#"{"saved":"Step"}"#);
    assert_eq!(s.doc().avatar.figure.pose, walking);
    run(&mut s, "avatar.pose", r#"{"pose":"standing"}"#);
    let args = Json::obj().with("text", Json::str(&file));
    s.execute("avatar.load-pose", &args).unwrap();
    assert_eq!(s.doc().avatar.figure.pose, walking);
    reopened(&mut s);
    // Only the hands of it.
    run(&mut s, "avatar.joint", r#"{"joint":"left-index","bend":70}"#);
    let hands = text(&run(&mut s, "avatar.save-pose", r#"{"hands":true}"#));
    run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
    s.execute("avatar.load-pose", &Json::obj().with("text", Json::str(&hands)).with("hands", true.into()))
        .unwrap();
    let pose = &s.doc().avatar.figure.pose;
    assert!(pose.turns[10] == [70.0, 0.0, 0.0] && pose.turns[6] == poses::preset("t").unwrap().turns[6]);
    let list = run(&mut s, "avatar.poses", "{}");
    assert_eq!(list.get("saved").and_then(Json::as_array).unwrap().len(), 1);
    run(&mut s, "avatar.forget-pose", r#"{"name":"Step"}"#);
    assert_eq!(fails(&mut s, "avatar.forget-pose", r#"{"name":"Step"}"#).code, "not-found");
    for bad in [
        "",
        "{}",
        &file.replace("looma-pose", "looma-size"),
        &file.replace("\"schema\": 1", "\"schema\": 2"),
        &file.replace("left-knee", "left-horn"),
    ] {
        let before = s.doc().clone();
        let e = s.execute("avatar.load-pose", &Json::obj().with("text", Json::str(bad))).unwrap_err();
        assert_eq!((e.code, s.doc()), ("refused", &before), "{bad}");
    }
}

#[test]
fn the_tape_reads_the_finer_measurements_asked_for() {
    for body in ["female", "male"] {
        let mut s = session();
        run(&mut s, "avatar.preset", &format!(r#"{{"body":"{body}"}}"#));
        let read = |s: &mut Session, key: &str| {
            let all = run(s, "avatar.measurements", "{}");
            let list = all.get("list").and_then(Json::as_array).unwrap().to_vec();
            let m = list.iter().find(|m| m.get("key").and_then(Json::as_str) == Some(key)).unwrap().clone();
            m.get("reads").and_then(Json::as_f32).unwrap()
        };
        let asked = [
            ("neck", 1.06),
            ("shoulders", 1.04),
            ("upper-arm", 1.08),
            ("wrist", 0.95),
            ("arm-upper", 1.04),
            ("thigh", 0.95),
            ("calf", 1.06),
            ("back-waist", 1.03),
            ("under-bust", 1.03),
        ];
        for (key, by) in asked {
            let want = (read(&mut s, key) * by).round();
            run(&mut s, "avatar.detail", &format!(r#"{{"measure":"{key}","value":{want}}}"#));
            assert!((read(&mut s, key) - want).abs() < 3.0, "{body} {key}: {} for {want}", read(&mut s, key));
        }
        // All of them together, with the five main ones still holding.
        let av = s.doc().avatar.clone();
        for (k, d) in DETAILS.iter().enumerate() {
            if let Some(want) = av.figure.details[k] {
                assert!(
                    (read(&mut s, d.key) - want).abs() < 4.0,
                    "{body} {}: {} for {want}",
                    d.key,
                    read(&mut s, d.key)
                );
            }
        }
        for (key, want) in [
            ("height", av.height),
            ("bust", av.bust),
            ("waist", av.waist),
            ("hip", av.hip),
            ("inseam", av.inseam),
        ] {
            assert!((read(&mut s, key) - want).abs() < 8.0, "{body} {key}: {} for {want}", read(&mut s, key));
        }
        reopened(&mut s);
        let file = text(&run(&mut s, "avatar.save-size", "{}"));
        run(&mut s, "avatar.detail", r#"{"measure":"neck"}"#);
        assert_eq!(s.doc().avatar.figure.details[0], None);
        run(&mut s, "avatar.reset-size", "{}");
        assert_eq!(s.doc().avatar, Avatar::preset(av.body));
        s.execute("avatar.load-size", &Json::obj().with("text", Json::str(&file))).unwrap();
        assert_eq!(s.doc().avatar, av);
        let bad = file.replace("\"waist\"", "\"waste\"");
        assert_eq!(
            s.execute("avatar.load-size", &Json::obj().with("text", Json::str(&bad))).unwrap_err().code,
            "refused"
        );
    }
    let mut s = session();
    assert_eq!(fails(&mut s, "avatar.detail", r#"{"measure":"neck","value":9000}"#).code, "bad-argument");
    assert_eq!(fails(&mut s, "avatar.detail", r#"{"measure":"nose","value":90}"#).code, "bad-argument");
}

#[test]
fn shapes_change_the_body_where_they_say_and_not_its_patterns() {
    let mut s = session();
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    let patterns = s.doc().patterns.clone();
    let before = s.body_mesh().clone();
    let moved = |s: &mut Session, key: &str| -> (f32, Vec3) {
        run(s, "avatar.detail", &format!(r#"{{"measure":"{key}","value":80}}"#));
        let mesh = s.body_mesh().clone();
        run(s, "avatar.detail", &format!(r#"{{"measure":"{key}"}}"#));
        let far = before.positions.iter().zip(&mesh.positions).map(|(a, b)| (a.distance(*b), *a));
        far.fold((0.0, Vec3::ZERO), |best, x| if x.0 > best.0 { x } else { best })
    };
    let l = s.standing_landmarks();
    for (key, low, high, least) in [
        ("breast-height", l.waist_y, l.armpit_y + 40.0, 4.0),
        ("breast-spacing", l.waist_y, l.armpit_y + 40.0, 3.0),
        ("breast-shape", l.waist_y, l.armpit_y + 40.0, 2.0),
        ("seat", l.crotch_y - 120.0, l.waist_y, 5.0),
        ("belly", l.crotch_y - 40.0, l.bust_y, 10.0),
        ("crotch", l.crotch_y - 80.0, l.hip_y + 80.0, 2.0),
        ("head", l.neck_y, 1700.0, 15.0),
        ("hands", 500.0, l.waist_y, 15.0),
    ] {
        let (far, place) = moved(&mut s, key);
        assert!(far > least && place.y > low && place.y < high, "{key} moved {far} mm at {place:?}");
    }
    assert_eq!(s.doc().patterns, patterns, "the pieces keep their size whatever the body does");
}

#[test]
fn a_sleeve_placed_round_an_arm_goes_where_the_arm_goes() {
    let mut s = session();
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    let rest = s.doc().patterns.clone();
    let gap = |s: &mut Session| -> Vec<f32> {
        let joints = [("left-shoulder", "left-elbow"), ("right-shoulder", "right-elbow")];
        let ends = joints.map(|(a, b)| (at(s, a), at(s, b)));
        s.doc().patterns[2..4]
            .iter()
            .map(|p| {
                let f = p.placement.frame();
                let axis = f.origin - f.z * p.placement.radius;
                ends.iter()
                    .map(|(a, b)| {
                        let d = (*b - *a).normalized();
                        let off = axis - *a;
                        (off - d * off.dot(d)).length()
                    })
                    .fold(f32::MAX, f32::min)
            })
            .collect()
    };
    let before = gap(&mut s);
    for key in ["t", "arms-forward", "arms-down", "walking", "a"] {
        run(&mut s, "avatar.pose", &format!(r#"{{"pose":"{key}"}}"#));
        let now = gap(&mut s);
        assert!(now.iter().zip(&before).all(|(n, b)| *n < b + 45.0), "{key}: {now:?} against {before:?}");
    }
    run(&mut s, "avatar.pose", r#"{"pose":"standing"}"#);
    for (p, q) in s.doc().patterns.iter().zip(&rest) {
        assert!((p.placement.origin - q.placement.origin).length() < 0.5, "{} came back", p.name);
        assert_eq!(p.points, q.points);
    }
    // A block added to a posed mannequin has the same pieces, round the arms where they are.
    let mut t = session();
    run(&mut t, "avatar.pose", r#"{"pose":"t"}"#);
    run(&mut t, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
    for (p, q) in t.doc().patterns.iter().zip(&s.doc().patterns) {
        assert!(p.points.iter().zip(&q.points).all(|(a, b)| a.p == b.p));
        assert!((p.placement.origin - q.placement.origin).length() < 1.0);
    }
}

#[test]
fn arrangement_points_follow_the_pose_and_measures_do_not() {
    let mut s = session();
    let point = |s: &mut Session, key: &str| {
        let all = run(s, "arrange.points", "{}");
        let list = all.get("points").and_then(Json::as_array).unwrap().to_vec();
        let p = list.iter().find(|p| p.get("point").and_then(Json::as_str) == Some(key)).unwrap().clone();
        let at = p.get("at").and_then(Json::as_array).unwrap().to_vec();
        v3(at[0].as_f32().unwrap(), at[1].as_f32().unwrap(), at[2].as_f32().unwrap())
    };
    let measures = run(&mut s, "measure.body", "{}");
    let (arm, leg) = (point(&mut s, "left-arm.middle.front"), point(&mut s, "right-leg.knee.front"));
    // One arm up and one leg forward: each side's points go with its own limb.
    run(&mut s, "avatar.joint", r#"{"joint":"left-shoulder","side":60}"#);
    run(&mut s, "avatar.joint", r#"{"joint":"right-thigh","bend":60}"#);
    let (elbow, knee) = (at(&mut s, "left-elbow"), at(&mut s, "right-knee"));
    let (arm2, leg2) = (point(&mut s, "left-arm.middle.front"), point(&mut s, "right-leg.knee.front"));
    assert!(arm2.y > arm.y + 120.0 && (arm2 - elbow).length() < 130.0, "{arm:?} {arm2:?} {elbow:?}");
    assert!(leg2.z > leg.z + 100.0 && (leg2 - knee).length() < 180.0, "{leg:?} {leg2:?} {knee:?}");
    assert_eq!(run(&mut s, "measure.body", "{}"), measures, "the body is the same size in any pose");
    // A tape on the skin stays on the same skin.
    run(&mut s, "avatar.reset-joints", "{}");
    let wrist = at(&mut s, "left-wrist");
    let args = format!(r#"{{"on":"mannequin","x":{},"y":{},"z":{}}}"#, wrist.x, wrist.y, wrist.z);
    let height = |j: &Json| {
        let list = j.get("measures").and_then(Json::as_array).unwrap().to_vec();
        list[0].get("value").and_then(Json::as_f32).unwrap()
    };
    run(&mut s, "measure.height", &args);
    let low = height(&run(&mut s, "measure.list", "{}"));
    run(&mut s, "avatar.joint", r#"{"joint":"left-shoulder","side":60}"#);
    let high = height(&run(&mut s, "measure.list", "{}"));
    assert!(high > low + 250.0, "{low} {high}");
}

#[test]
fn a_garment_draped_in_one_pose_is_worn_in_another() {
    for solver in [Solver::Looma, Solver::Repackshot] {
        let mut s = session();
        run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
        run(&mut s, "sim.settings", &format!(r#"{{"particle_distance":32,"solver":"{}"}}"#, solver.key()));
        run(&mut s, "sim.drape", r#"{"max_frames":200}"#);
        let count = s.cloth().unwrap().point_count();
        let body = s.body_mesh().positions.clone();
        run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
        assert!(s.body_moves());
        assert_eq!(s.body_mesh().positions, body, "it has not left yet");
        run(&mut s, "sim.step", r#"{"frames":20}"#);
        assert!(s.body_moves() && s.body_mesh().positions != body, "it is on its way");
        // Saved on its way, it goes on from there when it is opened.
        let text = s.save();
        let mut other = session();
        other.load(&text).unwrap();
        assert_eq!(other.body_mesh().positions, s.body_mesh().positions);
        assert!(other.body_moves() && other.cloth().is_some());
        for t in [&mut s, &mut other] {
            run(t, "sim.drape", r#"{"max_frames":300}"#);
            assert!(!t.body_moves());
            assert_eq!(t.cloth().unwrap().point_count(), count);
            let (deepest, share) = inside(t);
            assert!(share < 0.02 && deepest < 12.0, "{solver:?}: {deepest} mm deep, {share} of the points");
            let strain = t.cloth().unwrap().mean_strain();
            assert!(
                strain.abs() < 0.05 && t.cloth().unwrap().seam_gap().1 < 4.0,
                "{solver:?}: strain {strain}"
            );
            // The sleeves went up with the arms.
            let elbow = at(t, "left-elbow");
            let points = t.cloth().unwrap().positions_mm();
            let reach = points.iter().map(|p| p.x).fold(0.0, f32::max);
            let top = points.iter().filter(|p| p.x > reach - 30.0).map(|p| p.y).fold(0.0, f32::max);
            assert!(reach > 280.0 && (top - elbow.y).abs() < 130.0, "{solver:?}: {reach} {top} {elbow:?}");
        }
        // Undoing takes it back the same way, and a reset puts it there at once.
        run(&mut s, "edit.undo", "{}");
        assert!(s.body_moves() && s.cloth().is_some());
        run(&mut s, "sim.reset", "{}");
        assert!(!s.body_moves());
        assert_eq!(s.body_mesh().positions, body);
    }
}

#[test]
fn a_garment_goes_with_a_mannequin_that_is_moved_turned_or_sits() {
    let mut s = session();
    run(&mut s, "block.add", r#"{"block":"trousers"}"#);
    run(&mut s, "sim.settings", r#"{"particle_distance":32}"#);
    run(&mut s, "sim.drape", r#"{"max_frames":200}"#);
    let middle = |s: &Session| {
        let p = s.cloth().unwrap().positions_mm();
        p.iter().fold(Vec3::ZERO, |a, &b| a + b) / p.len() as f32
    };
    let before = middle(&s);
    run(&mut s, "avatar.move", r#"{"x":300,"z":-200}"#);
    run(&mut s, "sim.drape", r#"{"max_frames":300}"#);
    assert!((middle(&s) - before - v3(300.0, 0.0, -200.0)).length() < 15.0, "{before:?} {:?}", middle(&s));
    run(&mut s, "avatar.pose", r#"{"pose":"sitting"}"#);
    run(&mut s, "sim.drape", r#"{"max_frames":400}"#);
    assert!(!s.body_moves());
    let (deepest, share) = inside(&mut s);
    assert!(share < 0.06, "sitting: {deepest} mm deep, {share} of the points");
    assert!(s.cloth().unwrap().mean_strain() < 0.06);
    // Told to leave the garment, the mannequin goes alone and at once.
    let cloth = middle(&s);
    run(&mut s, "avatar.move", r#"{"x":-900,"garment":false}"#);
    assert!(!s.body_moves());
    run(&mut s, "sim.step", "{}");
    assert!((middle(&s) - cloth).length() < 20.0);
}

#[test]
fn a_garment_comes_to_rest_although_a_crease_holds_a_seam_open() {
    let mut s = session();
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "sim.settings", r#"{"particle_distance":32}"#);
    run(&mut s, "sim.drape", r#"{"max_frames":600}"#);
    assert!(!s.moving.sewn && s.seams_rest(), "its seams shut by themselves");
    run(&mut s, "avatar.pose", r#"{"pose":"sitting"}"#);
    let drape = run(&mut s, "sim.drape", r#"{"max_frames":900}"#);
    assert_eq!(drape.get("settled").and_then(Json::as_bool), Some(true), "{}", drape.to_compact());
    // What was sewn is sewn however the body holds it; a garment laid out again is not.
    assert!(s.moving.sewn && s.seams_rest());
    let mut other = session();
    other.load(&s.save()).unwrap();
    assert!(
        other.seams_rest() && !other.cloth().unwrap().is_sewing(),
        "and still is when it is opened again"
    );
    run(&mut s, "sim.reset", "{}");
    s.ensure_body();
    assert!(!s.moving.sewn && !s.seams_rest(), "its pieces are apart again");
    run(&mut s, "sim.step", "{}");
    assert!(!s.seams_rest());
    // Nor is one whose mannequin moved before it was sewn.
    run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
    run(&mut s, "sim.step", r#"{"frames":2}"#);
    assert!(!s.moving.sewn);
}

#[test]
fn a_movement_is_made_played_and_kept_in_a_file() {
    let mut s = session();
    assert_eq!(fails(&mut s, "avatar.play", "{}").code, "refused");
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "sim.settings", r#"{"particle_distance":40}"#);
    run(&mut s, "sim.drape", r#"{"max_frames":120}"#);
    run(&mut s, "avatar.motion", r#"{"motion":"walk"}"#);
    run(&mut s, "avatar.play", "{}");
    let mut feet = Vec::new();
    for _ in 0..12 {
        run(&mut s, "sim.step", r#"{"frames":10}"#);
        feet.push(at(&mut s, "left-ankle").z);
    }
    let (back, front) =
        (feet.iter().copied().fold(f32::MAX, f32::min), feet.iter().copied().fold(f32::MIN, f32::max));
    assert!(front - back > 200.0, "the foot goes to and fro: {feet:?}");
    let (deepest, share) = inside(&mut s);
    assert!(share < 0.05, "walking: {deepest} mm deep, {share} of the points");
    run(&mut s, "avatar.play", r#"{"on":false}"#);
    run(&mut s, "sim.drape", r#"{"max_frames":300}"#);
    assert!(!s.body_moves() && s.doc().avatar.figure.pose.is_standing());
    reopened(&mut s);
    // One of one's own.
    run(&mut s, "avatar.motion", "{}");
    run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
    run(&mut s, "avatar.add-beat", r#"{"seconds":0.5}"#);
    run(&mut s, "avatar.pose", r#"{"pose":"standing"}"#);
    run(&mut s, "avatar.add-beat", r#"{"seconds":0.5,"loops":false}"#);
    let file = text(&run(&mut s, "avatar.save-motion", "{}"));
    let motion = s.doc().avatar.figure.motion.clone();
    run(&mut s, "avatar.remove-beat", r#"{"beat":1}"#);
    assert_eq!(fails(&mut s, "avatar.remove-beat", r#"{"beat":2}"#).code, "bad-argument");
    run(&mut s, "avatar.remove-beat", "{}");
    assert_eq!(fails(&mut s, "avatar.save-motion", "{}").code, "refused");
    s.execute("avatar.load-motion", &Json::obj().with("text", Json::str(&file))).unwrap();
    assert_eq!(s.doc().avatar.figure.motion, motion);
    assert_eq!(
        s.doc().avatar.figure.pose,
        poses::preset("t").unwrap(),
        "it goes to where the movement starts"
    );
    run(&mut s, "avatar.play", "{}");
    run(&mut s, "sim.drape", r#"{"max_frames":600}"#);
    assert!(!s.body_moves(), "it ends by itself");
    // Without a garment there is nothing to wait for.
    let mut bare = session();
    run(&mut bare, "avatar.motion", r#"{"motion":"turn"}"#);
    run(&mut bare, "avatar.play", "{}");
    run(&mut bare, "sim.step", r#"{"frames":90}"#);
    assert!(bare.body_moves());
}

#[test]
fn the_skin_keeps_its_gap_grips_and_can_be_ignored() {
    let mut s = session();
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    run(&mut s, "sim.settings", r#"{"particle_distance":40}"#);
    run(
        &mut s,
        "avatar.surface",
        r##"{"offset":9,"friction_rest":3,"friction_sliding":2,"color":"#c08060"}"##,
    );
    assert_eq!(s.doc().sim.collision_gap, 9.0);
    reopened(&mut s);
    run(&mut s, "sim.drape", r#"{"max_frames":200}"#);
    let nearest = |s: &mut Session| {
        let points = s.cloth().unwrap().positions_mm();
        let grid = &s.ensure_body().grid;
        let mut d: Vec<f32> = points.iter().map(|&p| grid.distance(p)).collect();
        d.sort_by(f32::total_cmp);
        d[d.len() / 50]
    };
    let wide = nearest(&mut s);
    assert!(wide > 7.0, "{wide}");
    run(&mut s, "avatar.surface", r#"{"offset":2}"#);
    run(&mut s, "sim.drape", r#"{"max_frames":200}"#);
    assert!(nearest(&mut s) < wide - 3.0);
    // Without its skin to rest on, the skirt falls to the floor.
    run(&mut s, "avatar.surface", r#"{"solid":false}"#);
    run(&mut s, "sim.step", r#"{"frames":120}"#);
    let top = s.cloth().unwrap().positions_mm().iter().map(|p| p.y).fold(0.0, f32::max);
    assert!(top < 500.0, "{top}");
    run(&mut s, "avatar.surface", r#"{"color":""}"#);
    assert_eq!(s.doc().avatar.figure.skin.color, None);
    assert_eq!(fails(&mut s, "avatar.surface", r#"{"color":"red"}"#).code, "bad-argument");
    assert_eq!(fails(&mut s, "avatar.surface", r#"{"friction_rest":-1}"#).code, "bad-argument");
}

#[test]
fn a_slippery_skin_lets_go_of_what_a_rough_one_holds() {
    let slid = |friction: f32| {
        let mut s = session();
        run(&mut s, "block.add", r#"{"block":"skirt"}"#);
        run(&mut s, "sim.settings", r#"{"particle_distance":40}"#);
        let args = format!(r#"{{"friction_rest":{friction},"friction_sliding":{friction}}}"#);
        run(&mut s, "avatar.surface", &args);
        run(&mut s, "sim.step", r#"{"frames":400}"#);
        s.cloth().unwrap().positions_mm().iter().map(|p| p.y).fold(0.0, f32::max)
    };
    let (smooth, rough) = (slid(0.0), slid(4.0));
    assert!(rough > smooth + 5.0, "the waistband hangs at {smooth} smooth, {rough} rough");
}

#[test]
fn an_imported_body_has_no_joints_and_says_so() {
    let mut s = session();
    let mesh = s.body_mesh().clone();
    let mut obj = String::new();
    for p in &mesh.positions {
        obj += &format!("v {} {} {}\n", p.x, p.y, p.z);
    }
    for t in &mesh.triangles {
        obj += &format!("f {} {} {}\n", t[0] + 1, t[1] + 1, t[2] + 1);
    }
    let data = cc_core::base64::encode(obj.as_bytes());
    run(&mut s, "avatar.import", &format!(r#"{{"data":"{data}","name":"body.obj","unit":"mm"}}"#));
    for (id, args) in [
        ("avatar.pose", r#"{"pose":"t"}"#),
        ("avatar.joint", r#"{"joint":"left-elbow","bend":10}"#),
        ("avatar.flip-pose", "{}"),
        ("avatar.motion", r#"{"motion":"walk"}"#),
        ("avatar.joints", "{}"),
        ("avatar.detail", r#"{"measure":"neck","value":400}"#),
        ("avatar.save-size", "{}"),
        ("avatar.play", "{}"),
    ] {
        let e = fails(&mut s, id, args);
        assert!(e.code == "refused" && e.message.contains("imported"), "{id}: {}", e.message);
    }
    let all = run(&mut s, "avatar.measurements", "{}");
    assert_eq!(all.get("editable").and_then(Json::as_bool), Some(false));
    run(&mut s, "avatar.builtin", "{}");
    run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
}
