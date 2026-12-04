use super::*;
use crate::registry;
use cc_core::base64;
use cc_core::math::v2;

fn run(s: &mut Session, id: &str, args: &str) -> Json {
    let args = Json::parse(args).unwrap();
    s.execute(id, &args).unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn fails(s: &mut Session, id: &str, args: &str) -> CommandError {
    let args = Json::parse(args).unwrap();
    s.execute(id, &args).expect_err("the command should fail")
}

fn number(json: &Json, path: &str) -> f32 {
    let found = path.split('.').try_fold(json, |j, k| match k.parse::<usize>() {
        Ok(i) => j.as_array()?.get(i),
        Err(_) => j.get(k),
    });
    found.and_then(Json::as_f32).unwrap_or_else(|| panic!("no number at {path} in {}", json.to_compact()))
}

fn word<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("no {key} in {}", json.to_compact()))
}

/// A session with a draped T-shirt, coarse enough to be quick.
fn shirt() -> Session {
    let mut s = Session::new();
    s.body_cell = 15.0;
    run(&mut s, "sim.settings", r#"{"particle_distance":25}"#);
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    run(&mut s, "sim.drape", "{}");
    s
}

/// A flat piece standing in front of the mannequin, 200 wide and 400 tall.
fn sheet() -> (Session, u32) {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "sim.settings", r#"{"particle_distance":20}"#);
    let id = number(&run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":400}"#), "pattern") as u32;
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{id},"x":0,"y":1000,"z":500,"radius":0}}"#));
    s.ensure_cloth().unwrap();
    (s, id)
}

fn picture(json: &Json, k: usize) -> Vec<u8> {
    let files = json.get("files").and_then(Json::as_array).unwrap();
    base64::decode(word(&files[k], "data")).unwrap()
}

/// Width, height and channels of a PNG.
fn size(png: &[u8]) -> (u32, u32, u32) {
    let n = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    (n(16), n(20), if png[25] == 6 { 4 } else { 3 })
}

#[test]
fn looking_changes_neither_the_garment_nor_its_file() {
    let (mut s, id) = sheet();
    let (before, revision) = (s.project_text(), s.state().get("revision").cloned());
    for (command, args) in [
        ("view.style", r#"{"garment":"thick","mannequin":"mesh","faces":"inside"}"#.to_string()),
        ("view.show", r#"{"grid":false,"seams":true}"#.into()),
        ("view.map", r#"{"map":"stress","max":40,"palette":"grey"}"#.into()),
        ("view.hide", format!(r#"{{"patterns":[{id}]}}"#)),
        ("view.camera", r#"{"yaw":90,"fov":40}"#.into()),
        ("view.save", r#"{"name":"Side"}"#.into()),
        ("view.section", r#"{"on":true,"y":900}"#.into()),
        ("measure.height", r#"{"x":0,"y":1000,"z":500}"#.into()),
        ("session.preferences", r#"{"step_room":5}"#.into()),
        ("session.shortcut", r#"{"function":"sim.drape","keys":"ctrl+d"}"#.into()),
    ] {
        run(&mut s, command, &args);
    }
    assert_eq!(s.project_text(), before);
    assert_eq!(s.state().get("revision").cloned(), revision);
    assert!(s.undo.len() == 3, "nothing was added to the history");
    // Another garment: what named the pieces of the old one goes, what does not stays.
    run(&mut s, "project.new", "{}");
    assert!(s.look().hidden.is_empty() && s.look().views.len() == 1);
    assert_eq!(number(&run(&mut s, "measure.list", "{}").with("n", 0u32.into()), "n"), 0.0);
    assert_eq!(
        run(&mut s, "measure.list", "{}").get("measures").and_then(Json::as_array).map(<[Json]>::len),
        Some(0)
    );
}

#[test]
fn every_style_is_drawn_as_it_says() {
    let (mut s, id) = sheet();
    let points = s.cloth().unwrap().point_count();
    let triangles = s.cloth().unwrap().triangles.len();
    let d = s.drawn_cloth().unwrap();
    assert!(d.colors.is_empty() && d.triangles.len() == triangles && d.runs.len() == 1);
    run(&mut s, "view.style", r#"{"garment":"plain"}"#);
    let d = s.drawn_cloth().unwrap();
    assert!(d.colors.iter().all(|c| c[0] == c[1] && c[1] == c[2]));
    // With its thickness: 0.4 mm between the two sides, a rim all round, and closed.
    run(&mut s, "view.style", r#"{"garment":"thick"}"#);
    let d = s.drawn_cloth().unwrap();
    assert_eq!(d.positions.len(), 2 * points);
    for i in 0..points {
        assert!((d.positions[i].z - d.positions[points + i].z - 0.4).abs() < 1e-3);
    }
    let mut sides: Vec<(u32, u32)> =
        d.triangles.iter().flat_map(|t| (0..3).map(move |c| (t[c], t[(c + 1) % 3]))).collect();
    sides.sort_unstable();
    assert!(sides.iter().all(|&(a, b)| sides.binary_search(&(b, a)).is_ok()), "every side has its other");
    // The rim is as long as the outline: 1200 mm, two triangles for each step of the mesh.
    let rim: f32 = d
        .triangles
        .iter()
        .map(|t| t.map(|i| d.positions[i as usize]))
        .filter(|[a, b, c]| (*b - *a).cross(*c - *a).normalized().z.abs() < 0.1)
        .map(|[a, b, c]| (b - a).cross(c - a).length() * 0.5)
        .sum();
    assert!((rim - 1200.0 * 0.4).abs() < 1.0, "the rim measures {rim}");
    run(&mut s, "view.style", r#"{"faces":"outside"}"#);
    assert_eq!(s.drawn_cloth().unwrap().triangles.len(), d.triangles.len() - triangles);
    run(&mut s, "view.style", r#"{"garment":"pieces","faces":"both"}"#);
    let two = run(&mut s, "pattern.add-rectangle", r#"{"width":100,"height":100}"#);
    s.ensure_cloth().unwrap();
    let d = s.drawn_cloth().unwrap();
    assert_ne!(d.colors[0], *d.colors.last().unwrap());
    // Hidden pieces are neither drawn nor picked.
    let ray = r#"{"ox":0,"oy":1000,"oz":2000,"dx":0,"dy":0,"dz":-1}"#;
    assert_eq!(number(&run(&mut s, "sim.pick", ray), "pattern") as u32, id);
    run(&mut s, "view.hide", &format!(r#"{{"patterns":[{id}]}}"#));
    assert_eq!(s.drawn_cloth().unwrap().runs.len(), 1);
    let hit = run(&mut s, "sim.pick", ray);
    assert_ne!(hit.get("pattern").and_then(Json::as_u32), Some(id));
    let grabbed = run(&mut s, "sim.grab", ray);
    assert_ne!(grabbed.get("pattern").and_then(Json::as_u32), Some(id));
    run(&mut s, "sim.release", "{}");
    run(&mut s, "view.hide-all", "{}");
    assert!(s.drawn_cloth().unwrap().runs.is_empty());
    run(&mut s, "view.reveal", "{}");
    assert_eq!(s.drawn_cloth().unwrap().runs.len(), 2);
    // Alone, the set does not change until it is left.
    let other = number(&two, "pattern") as u32;
    run(&mut s, "view.hide", &format!(r#"{{"patterns":[{other}]}}"#));
    run(&mut s, "view.isolate", &format!(r#"{{"patterns":[{other}]}}"#));
    assert_eq!(s.drawn_cloth().unwrap().runs[0].pattern, other);
    assert!(!s.body_shown());
    run(&mut s, "view.isolate", "{}");
    assert_eq!(s.drawn_cloth().unwrap().runs[0].pattern, id, "what was hidden is hidden again");
    assert!(s.body_shown());
    assert_eq!(fails(&mut s, "view.hide", r#"{"patterns":[999]}"#).code, "not-found");
    assert_eq!(fails(&mut s, "view.style", r#"{"garment":"velvet"}"#).code, "bad-argument");
}

#[test]
fn the_maps_of_a_t_shirt_make_sense() {
    let mut s = shirt();
    assert_eq!(fails(&mut s, "map.read", "{}").code, "refused");
    run(&mut s, "view.map", r#"{"map":"strain"}"#);
    let r = run(&mut s, "map.read", "{}");
    assert_eq!(
        (word(&r, "unit"), number(&r, "steps.0.value"), number(&r, "steps.7.value")),
        ("%", 120.0, 100.0)
    );
    let mean = number(&r, "mean");
    assert!((99.0..106.0).contains(&mean), "a loose T-shirt is stretched to {mean} % on average");
    // Near the body the distance is small; at the hem it is not.
    run(&mut s, "view.map", r#"{"map":"distance"}"#);
    let r = run(&mut s, "map.read", "{}");
    assert!(number(&r, "least") < 6.0 && number(&r, "most") > 15.0, "{}", r.to_compact());
    // A smaller size of the same body presses more, and the fit says so.
    let pressure = |s: &mut Session| {
        run(s, "view.map", r#"{"map":"pressure"}"#);
        number(&run(s, "map.read", "{}"), "mean")
    };
    let tight = |s: &mut Session| {
        run(s, "view.map", r#"{"map":"fit"}"#);
        let r = run(s, "map.read", "{}");
        let shares: Vec<f32> = (0..4).map(|k| number(&r, &format!("steps.{k}.share"))).collect();
        assert!((shares.iter().sum::<f32>() - 100.0).abs() < 0.1);
        shares[1] + shares[2] + shares[3]
    };
    let (p0, t0) = (pressure(&mut s), tight(&mut s));
    run(&mut s, "avatar.set", r#"{"bust":1080,"waist":920,"hip":1150}"#);
    run(&mut s, "sim.drape", "{}");
    let (p1, t1) = (pressure(&mut s), tight(&mut s));
    assert!(p1 > p0 * 1.5 && t1 > t0 + 5.0, "pressure {p0} then {p1} kPa, tight {t0} then {t1} %");
    // A fabric that may stretch more is less tight: the limit is the judge.
    let fabric = s.doc().fabrics[0].id;
    let own = s.limit(&s.doc().fabrics[0]).0.unwrap();
    run(&mut s, "view.stretch-limit", &format!(r#"{{"fabric":{fabric},"stretch":200}}"#));
    assert!(tight(&mut s) < t1);
    run(&mut s, "view.stretch-limit", &format!(r#"{{"fabric":{fabric}}}"#));
    assert_eq!(s.limit(&s.doc().fabrics[0]), (Some(own), false));
    assert_eq!(fails(&mut s, "view.map", r#"{"max":3}"#).code, "refused");
    assert_eq!(fails(&mut s, "view.map", r#"{"map":"strain","max":50}"#).code, "bad-argument");
    assert_eq!(MAPS[s.look().map.kind], "fit", "a refused change changes nothing");
}

#[test]
fn a_stretched_sheet_is_read_at_a_point_and_coloured_by_its_scale() {
    let (mut s, id) = sheet();
    let fabric = s.doc().fabrics[0].clone();
    // 8 % longer along its height, by hand.
    s.cloth.as_mut().unwrap().put(id, |f, p| v3(p.x, 1000.0 + f.y * 1.08, p.z));
    let at = run(&mut s, "map.at", r#"{"ox":10,"oy":1010,"oz":2000,"dx":0,"dy":0,"dz":-1}"#);
    assert_eq!(word(&at, "direction"), "warp");
    assert!((number(&at, "stretch") - 8.0).abs() < 0.05 && number(&at, "weft").abs() < 0.05);
    let k = maps::fibres(&fabric);
    let limit = 100.0 * k.limits()[1];
    assert!((number(&at, "force") - 100.0 * 8.0 / limit).abs() < 1.0);
    let tension = 0.08 * k.warp;
    assert!((number(&at, "tension") / tension - 1.0).abs() < 0.01);
    assert!((number(&at, "stress") / (tension / fabric.thickness) - 1.0).abs() < 0.01);
    assert_eq!(number(&at, "pressure"), 0.0);
    // On a scale up to 108 it is at the top; on one to 116, half way; across, at the bottom.
    let hex = |c: [f32; 3]| cc_core::project::color_to_hex(c);
    let colors = |s: &mut Session, args: &str| {
        run(s, "view.map", args);
        hex(s.drawn_cloth().unwrap().colors[0])
    };
    let map = s.look().map.clone();
    assert_eq!(colors(&mut s, r#"{"map":"strain","max":107.9}"#), hex(map.color(1.0)));
    let half = colors(&mut s, r#"{"max":116}"#);
    assert!((color_from_hex(&half).unwrap()[1] - map.color(0.5)[1]).abs() < 0.02);
    assert_eq!(colors(&mut s, r#"{"direction":"weft"}"#), hex(map.color(0.0)));
    run(&mut s, "view.map", r#"{"direction":"all","max":107.9}"#);
    run(&mut s, "view.map-color", r##"{"step":8,"color":"#123456"}"##);
    assert_eq!(hex(s.drawn_cloth().unwrap().colors[0]), "#123456");
    run(&mut s, "view.map-color", "{}");
    assert_eq!(s.look().map.colors, map.colors);
    assert_eq!(fails(&mut s, "view.map-color", r#"{"step":3}"#).code, "bad-argument");
}

#[test]
fn measures_on_a_flat_sheet_and_as_it_moves() {
    let (mut s, id) = sheet();
    let line = r#"{"x":-60,"y":900,"z":500,"to_x":60,"to_y":1060,"to_z":500,"name":"Across"}"#;
    let m = run(&mut s, "measure.line", line);
    for key in ["value", "straight", "surface", "taut"] {
        assert!((number(&m, key) - 200.0).abs() < 0.5, "{key} of {}", m.to_compact());
    }
    // Half of it bent back: the surface keeps its length, the straight way is shorter.
    s.cloth.as_mut().unwrap().put(id, |f, p| if f.x > 0.0 { v3(0.0, p.y, p.z - f.x) } else { p });
    let read = |s: &mut Session, k: usize, key: &str| {
        number(&run(s, "measure.list", "{}"), &format!("measures.{k}.{key}"))
    };
    let straight = v3(60.0, 160.0, 60.0).length();
    assert!((read(&mut s, 0, "straight") - straight).abs() < 1.0);
    assert!((read(&mut s, 0, "surface") - 200.0).abs() < 2.0);
    run(&mut s, "measure.update", r#"{"measure":1,"how":"surface","shown":false}"#);
    assert!((read(&mut s, 0, "value") - 200.0).abs() < 2.0);
    // It follows the cloth: lifted by 100, a height grows by 100.
    run(&mut s, "measure.height", r#"{"x":-60,"y":900,"z":500}"#);
    assert!((read(&mut s, 1, "value") - 900.0).abs() < 0.1);
    run(&mut s, "cloth.move", &format!(r#"{{"patterns":[{id}],"dy":100}}"#));
    assert!((read(&mut s, 1, "value") - 1000.0).abs() < 0.1);
    let table = run(&mut s, "measure.table", "{}");
    let text = word(&table, "text");
    assert!(text.contains("\"Across\",garment,line,surface,") && text.contains("1000.0"), "{text}");
    // Saved and opened again they read the same; a file that is wrong adds nothing.
    let file = word(&run(&mut s, "measure.save", "{}"), "text").to_string();
    run(&mut s, "measure.clear", "{}");
    run(&mut s, "measure.load", &Json::obj().with("text", file.as_str().into()).to_compact());
    assert!(
        (read(&mut s, 1, "value") - 1000.0).abs() < 0.1 && (read(&mut s, 0, "value") - 200.0).abs() < 2.0
    );
    for wrong in [
        file.replace(&format!("\"pattern\": {id}"), "\"pattern\": 999"),
        file.replace("\"surface\"", "\"guess\""),
        file.replace("\"loomaMeasures\": 1", "\"loomaMeasures\": 2"),
        "{}".to_string(),
    ] {
        assert_ne!(wrong, file);
        let args = Json::obj().with("text", wrong.as_str().into()).to_compact();
        assert_eq!(fails(&mut s, "measure.load", &args).code, "refused");
    }
    assert_eq!(s.seeing.measures.len(), 2);
    // Without its piece a measure reads nothing, and undoing brings it back.
    run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{id}}}"#));
    let gone = run(&mut s, "measure.list", "{}");
    assert!(gone
        .get("measures")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .all(|m| m.get("value") == Some(&Json::Null)));
    run(&mut s, "edit.undo", "{}");
    s.ensure_cloth().unwrap();
    assert!((read(&mut s, 0, "value") - 200.0).abs() < 2.0);
    run(&mut s, "measure.delete", r#"{"measure":1}"#);
    assert_eq!(fails(&mut s, "measure.delete", r#"{"measure":1}"#).code, "not-found");
    assert_eq!(
        fails(&mut s, "measure.ring", r#"{"x":0,"y":900,"z":500,"how":"straight"}"#).code,
        "bad-argument"
    );
}

#[test]
fn measures_on_the_mannequin_agree_with_its_tape_and_follow_its_size() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    let l = s.landmarks();
    let at = |y: f32| format!(r#"{{"on":"mannequin","x":0,"y":{y},"z":200}}"#);
    let waist = run(&mut s, "measure.ring", &at(l.waist_y));
    assert!(
        (number(&waist, "value") - l.waist_girth).abs() < 2.0,
        "{} for {}",
        number(&waist, "value"),
        l.waist_girth
    );
    assert!(number(&waist, "surface") >= number(&waist, "taut"));
    assert!((number(&waist, "diameter") - number(&waist, "value") / std::f32::consts::PI).abs() < 0.1);
    let tilted = run(
        &mut s,
        "measure.ring",
        &format!(r#"{{"on":"mannequin","x":0,"y":{},"z":200,"tilt":20}}"#, l.waist_y),
    );
    assert!(number(&tilted, "value") > number(&waist, "value"));
    let arm = run(
        &mut s,
        "measure.line",
        &format!(
            r#"{{"on":"mannequin","how":"surface","x":{},"y":{},"z":0,"to_x":{},"to_y":{},"to_z":0}}"#,
            l.shoulder.x,
            l.shoulder_y + 20.0,
            l.shoulder.x + l.arm_dir.x * l.arm_length * 0.6 + 40.0,
            l.shoulder.y + l.arm_dir.y * l.arm_length * 0.6 + 40.0
        ),
    );
    let (straight, taut, surface) = (number(&arm, "straight"), number(&arm, "taut"), number(&arm, "surface"));
    assert!(
        straight <= taut + 0.1 && taut <= surface + 0.1 && surface < straight * 1.4,
        "{straight} {taut} {surface}"
    );
    let mirrored = run(&mut s, "measure.mirror", &format!(r#"{{"measure":{}}}"#, number(&arm, "measure")));
    assert!((number(&mirrored, "surface") / surface - 1.0).abs() < 0.03);
    assert!((number(&mirrored, "path.0") + number(&arm, "path.0")).abs() < 8.0);
    // A wider mannequin: the ring grows with it, where it is; no ring is below the waist's own.
    run(&mut s, "avatar.set", r#"{"waist":850}"#);
    let now = number(&run(&mut s, "measure.list", "{}"), "measures.0.value");
    assert!(now > s.landmarks().waist_girth - 3.0 && now > l.waist_girth + 80.0, "{now}");
    let body = run(&mut s, "measure.body", "{}");
    let rows = body.get("measures").and_then(Json::as_array).unwrap();
    let of = |key: &str| number(rows.iter().find(|r| word(r, "key") == key).unwrap(), "value");
    // The tape reads what the body came out at, which for unusual shapes is near what was asked.
    assert!((of("waist") - 850.0).abs() < 15.0, "waist {}", of("waist"));
    assert!((of("height") - 1680.0).abs() < 15.0, "height {}", of("height"));
    for (low, key, high) in [
        (125.0, "wrist", 200.0),
        (380.0, "arm", 560.0),
        (200.0, "upper-arm", 360.0),
        (180.0, "forearm", 300.0),
        (440.0, "thigh", 680.0),
        (300.0, "calf", 430.0),
        (180.0, "ankle", 280.0),
        (280.0, "neck", 420.0),
    ] {
        assert!((low..high).contains(&of(key)), "{key} is {}", of(key));
    }
    let hit =
        run(&mut s, "room.pick", &format!(r#"{{"ox":0,"oy":{},"oz":3000,"dx":0,"dy":0,"dz":-1}}"#, l.hip_y));
    assert_eq!(word(&hit, "on"), "mannequin");
    assert!(number(&hit, "normal.2") > 0.8);
}

#[test]
fn the_girth_of_a_draped_garment_is_one_ring_through_its_seams() {
    let mut s = shirt();
    let l = s.landmarks();
    let girth =
        run(&mut s, "measure.ring", &format!(r#"{{"x":0,"y":{},"z":250,"how":"surface"}}"#, l.waist_y));
    assert_eq!(girth.get("closed").and_then(Json::as_bool), Some(true));
    // The shirt's two sides at the waist, front and back together.
    let flat: f32 = s.doc().patterns[..2].iter().map(|p| p.bounds().1.x - p.bounds().0.x).sum();
    assert!((number(&girth, "value") / flat - 1.0).abs() < 0.12, "{} for {flat}", number(&girth, "value"));
    assert!(number(&girth, "taut") > l.waist_girth);
}

#[test]
fn pieces_are_put_on_points_adjusted_and_turned_over() {
    let (mut s, id) = sheet();
    let points = run(&mut s, "arrange.points", "{}");
    let points = points.get("points").and_then(Json::as_array).unwrap();
    assert_eq!(points.len(), 24 + 4 + 2 * 16 + 2 * 16);
    let middle = |s: &Session| {
        let p = s.doc().pattern(id).unwrap();
        let (lo, hi) = p.bounds();
        p.placement.apply((lo + hi) * 0.5)
    };
    for p in points {
        let (key, at) = (word(p, "point"), v3(number(p, "at.0"), number(p, "at.1"), number(p, "at.2")));
        run(&mut s, "arrange.on-point", &format!(r#"{{"pattern":{id},"point":"{key}","flat":true}}"#));
        assert!(middle(&s).distance(at) < 0.1, "{key}");
        let out = v3(number(p, "out.0"), number(p, "out.1"), number(p, "out.2"));
        assert!(s.doc().pattern(id).unwrap().placement.frame().z.dot(out) > 0.999);
        // What it was put on is read back from where it stands, curved or flat.
        for flat in [true, false] {
            run(
                &mut s,
                "arrange.on-point",
                &format!(r#"{{"pattern":{id},"point":"{key}","flat":{flat},"offset":10}}"#),
            );
            let at = run(&mut s, "arrange.where", &format!(r#"{{"pattern":{id}}}"#));
            assert_eq!(at.get("point").and_then(Json::as_str), Some(key), "{}", at.to_compact());
            assert!((number(&at, "offset") - 10.0).abs() < 0.1 && number(&at, "away") < 0.5);
            assert_eq!(at.get("flat").and_then(Json::as_bool), Some(flat));
        }
    }
    let on = format!(r#"{{"pattern":{id},"point":"torso.chest.front"}}"#);
    run(&mut s, "arrange.on-point", &on);
    let before = middle(&s);
    let moved =
        run(&mut s, "arrange.adjust", &format!(r#"{{"pattern":{id},"along":0,"offset":30,"around":90}}"#));
    assert!((number(&moved, "around") - 90.0).abs() < 0.1 && (number(&moved, "offset") - 30.0).abs() < 0.1);
    assert!(middle(&s).x > 150.0 && middle(&s).z.abs() < before.z * 0.5);
    let turned = run(&mut s, "arrange.adjust", &format!(r#"{{"pattern":{id},"orientation":"90"}}"#));
    assert_eq!(
        (word(&turned, "orientation"), turned.get("flat").and_then(Json::as_bool)),
        ("90", Some(true))
    );
    // Turned over: the outside faces in, the middle stays and so does the curve round the body.
    run(&mut s, "arrange.on-point", &on);
    let (p, c) = (s.doc().pattern(id).unwrap().placement, middle(&s));
    let corner = v2(100.0, 150.0);
    for (axis, same) in [("horizontal", v2(-100.0, 150.0)), ("vertical", v2(100.0, -150.0))] {
        run(&mut s, "arrange.turn-over", &format!(r#"{{"pattern":{id},"axis":"{axis}"}}"#));
        let q = s.doc().pattern(id).unwrap().placement;
        assert!(middle(&s).distance(c) < 0.1 && q.frame().z.dot(p.frame().z) < -0.999);
        assert!(q.apply(corner).distance(p.apply(same)) < 0.1, "{axis}");
        run(&mut s, "edit.undo", "{}");
    }
    run(&mut s, "pattern.place", &format!(r#"{{"pattern":{id},"yaw":20,"pitch":33}}"#));
    let refused = fails(&mut s, "arrange.adjust", &format!(r#"{{"pattern":{id},"along":0}}"#));
    assert_eq!(refused.code, "refused");
    assert_eq!(
        fails(&mut s, "arrange.on-point", &format!(r#"{{"pattern":{id},"point":"tail"}}"#)).code,
        "bad-argument"
    );
    // It is part of the garment: saved and read again.
    run(&mut s, "arrange.on-point", &on);
    let text = s.project_text();
    let mut again = Session::new();
    again.load(&text).unwrap();
    assert_eq!(again.doc().pattern(id).unwrap().placement, s.doc().pattern(id).unwrap().placement);
}

#[test]
fn pieces_are_arranged_by_their_names() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    let mut add = |name: &str, w: f32, h: f32, x: f32| {
        let args = format!(r#"{{"width":{w},"height":{h},"name":"{name}","x":{x},"y":0}}"#);
        number(&run(&mut s, "pattern.add-rectangle", &args), "pattern") as u32
    };
    let (front, back) = (add("Delantero", 480.0, 650.0, 0.0), add("Espalda", 480.0, 650.0, 600.0));
    let (one, two) = (add("Manga", 300.0, 250.0, 1400.0), add("Manga copia", 300.0, 250.0, 1000.0));
    let (cuff, what) = (add("Left cuff", 200.0, 60.0, 0.0), add("Bolsillo", 100.0, 100.0, 0.0));
    let before = s.doc().pattern(what).unwrap().placement;
    let done = run(&mut s, "arrange.auto", "{}");
    assert_eq!(number(&done, "placed"), 5.0);
    assert_eq!(number(&done, "leftOut.0") as u32, what);
    assert_eq!(s.doc().pattern(what).unwrap().placement, before);
    let at = |id: u32| {
        let p = s.doc.pattern(id).unwrap();
        p.placement.apply(v2(0.0, 0.0))
    };
    let l = s.body.as_ref().unwrap().grid.landmarks;
    assert!(at(front).z > 100.0 && at(back).z < -100.0);
    assert!((at(front).y + 325.0 - l.neck_y).abs() < 1.0, "its top is at the neck");
    // On the table the first sleeve lies to the right of the second: it is the left arm's.
    assert!(at(one).x > 150.0 && at(two).x < -150.0);
    assert!(at(cuff).x > at(one).x && at(cuff).y < at(one).y);
    run(&mut s, "edit.undo", "{}");
    assert_eq!(fails(&mut s, "arrange.auto", &format!(r#"{{"patterns":[{what}]}}"#)).code, "refused");
    // Laid out flat, the room is a copy of the table.
    run(&mut s, "arrange.flat", "{}");
    let p = |id: u32, s: &Session| s.doc().pattern(id).unwrap().placement.apply(v2(0.0, 0.0));
    assert!(
        (p(back, &s).x - p(front, &s).x - 600.0).abs() < 0.1 && (p(back, &s).z - p(front, &s).z).abs() < 1e-3
    );
    run(&mut s, "edit.undo", "{}");
    run(&mut s, "arrange.flat", &format!(r#"{{"patterns":[{front}]}}"#));
    assert_eq!(s.doc().pattern(what).unwrap().placement, before);
}

#[test]
fn things_are_moved_turned_and_stood_on_surfaces() {
    let (mut s, id) = sheet();
    run(&mut s, "arrange.move", &format!(r#"{{"patterns":[{id}],"dx":30,"dy":-20,"dz":5}}"#));
    let p = s.doc().pattern(id).unwrap().placement;
    assert!(p.origin.distance(v3(30.0, 980.0, 505.0)) < 1e-2);
    // A quarter turn about the vertical: its left edge comes to the front or goes to the back.
    run(&mut s, "arrange.move", &format!(r#"{{"patterns":[{id}],"uy":1,"angle":90}}"#));
    let p = s.doc().pattern(id).unwrap().placement;
    assert!(p.apply(v2(100.0, 0.0)).distance(v3(30.0, 980.0, 405.0)) < 0.1, "{:?}", p.apply(v2(100.0, 0.0)));
    assert!(p.frame().z.dot(Vec3::X) > 0.999);
    assert_eq!(
        fails(&mut s, "arrange.move", &format!(r#"{{"patterns":[{id}],"angle":90}}"#)).code,
        "bad-argument"
    );
    assert_eq!(fails(&mut s, "arrange.move", "{}").code, "bad-argument");
    assert_eq!(
        fails(&mut s, "arrange.move", &format!(r#"{{"patterns":[{id}],"dx":20000}}"#)).code,
        "refused"
    );
    run(&mut s, "arrange.at", &format!(r#"{{"pattern":{id},"x":0,"y":1200,"z":120,"nx":0,"ny":0,"nz":1}}"#));
    let p = s.doc().pattern(id).unwrap().placement;
    assert!(p.apply(v2(0.0, 0.0)).distance(v3(0.0, 1200.0, 132.0)) < 0.1 && p.frame().z.dot(Vec3::Z) > 0.999);
    assert_eq!(
        fails(&mut s, "arrange.at", r#"{"x":0,"y":1,"z":1,"nx":0,"ny":0,"nz":1}"#).code,
        "bad-argument"
    );

    // A piece of the draped cloth is moved by itself, and put back as arranged, without undoing it.
    let mut s = shirt();
    let (one, two) = (s.doc().patterns[0].id, s.doc().patterns[1].id);
    let first = |s: &Session, k: usize| {
        let c = s.cloth().unwrap();
        c.positions_mm()[c.pieces[k].first_point as usize]
    };
    let (a, b, text) = (first(&s, 0), first(&s, 1), cc_core::project::write(s.doc()));
    run(&mut s, "cloth.move", &format!(r#"{{"patterns":[{one}],"dz":50}}"#));
    assert!((first(&s, 0) - a - v3(0.0, 0.0, 50.0)).length() < 0.01 && first(&s, 1) == b);
    run(&mut s, "cloth.reset-pieces", &format!(r#"{{"patterns":[{two}]}}"#));
    let c = s.cloth().unwrap();
    let flat = c.flat[c.pieces[1].first_point as usize];
    assert!(first(&s, 1).distance(s.doc().pattern(two).unwrap().placement.apply(flat)) < 0.01);
    assert!((first(&s, 0) - a - v3(0.0, 0.0, 50.0)).length() < 0.01);
    assert_eq!(cc_core::project::write(s.doc()), text, "the garment itself did not change");
    assert_eq!(fails(&mut s, "cloth.reset-pieces", "{}").code, "bad-argument");
}

#[test]
fn the_camera_is_placed_framed_and_its_views_are_kept() {
    let (mut s, id) = sheet();
    run(&mut s, "view.camera", r#"{"yaw":40,"pitch":20,"distance":3000,"x":1}"#);
    let framed = run(&mut s, "view.frame", &format!(r#"{{"patterns":[{id}]}}"#));
    assert!((number(&framed, "y") - 1000.0).abs() < 0.5 && (number(&framed, "z") - 500.0).abs() < 0.5);
    assert_eq!((number(&framed, "yaw"), number(&framed, "pitch")), (40.0, 20.0));
    assert!(number(&framed, "distance") < 1500.0);
    let all = run(&mut s, "view.frame", "{}");
    assert!(number(&all, "distance") > 2500.0);
    let focus = run(&mut s, "view.focus", &format!(r#"{{"patterns":[{id}]}}"#));
    assert_eq!(number(&focus, "distance"), number(&all, "distance"));
    let snapped = run(&mut s, "view.turn-to", r#"{"axis":"y"}"#);
    assert_eq!((number(&snapped, "pitch"), number(&snapped, "distance")), (90.0, number(&all, "distance")));
    let one = number(&run(&mut s, "view.save", r#"{"name":"From above"}"#), "view");
    run(&mut s, "view.style", r#"{"garment":"mesh"}"#);
    let two = number(&run(&mut s, "view.save", r#"{"display":true}"#), "view");
    run(&mut s, "view.style", r#"{"garment":"textured"}"#);
    run(&mut s, "view.reset-camera", "{}");
    assert_eq!(s.look().camera, Camera::default());
    run(&mut s, "view.recall", &format!(r#"{{"view":{one}}}"#));
    assert_eq!((s.look().camera.pitch, GARMENT[s.look().garment]), (90.0, "textured"));
    run(&mut s, "view.recall", &format!(r#"{{"view":{two}}}"#));
    assert_eq!(GARMENT[s.look().garment], "mesh", "this one brings its display back");
    run(&mut s, "view.camera", r#"{"yaw":-30}"#);
    run(&mut s, "view.overwrite", &format!(r#"{{"view":{one}}}"#));
    run(&mut s, "view.rename", &format!(r#"{{"view":{one},"name":"Right"}}"#));
    assert_eq!((s.look().views[0].camera.yaw, s.look().views[0].name.as_str()), (-30.0, "Right"));
    let file = word(&run(&mut s, "view.settings", "{}"), "text").to_string();
    run(&mut s, "view.delete", &format!(r#"{{"view":{one}}}"#));
    run(&mut s, "view.delete-all", "{}");
    assert!(s.look().views.is_empty());
    run(&mut s, "view.load-settings", &Json::obj().with("text", file.as_str().into()).to_compact());
    assert_eq!(s.look().views.len(), 2);
    assert_eq!(fails(&mut s, "view.recall", r#"{"view":77}"#).code, "not-found");
    assert_eq!(fails(&mut s, "view.load-settings", r#"{"text":"{\"strength\":-1}"}"#).code, "refused");
}

#[test]
fn pictures_show_what_the_room_shows() {
    let (mut s, id) = sheet();
    let small = r#""width":120,"height":160"#;
    let front = picture(&run(&mut s, "picture.render", &format!(r#"{{{small},"side":"front"}}"#)), 0);
    assert_eq!(size(&front), (120, 160, 3));
    let clear =
        picture(&run(&mut s, "picture.render", &format!(r#"{{{small},"transparent":true,"ppi":300}}"#)), 0);
    assert_eq!(size(&clear), (120, 160, 4));
    // 300 pixels in an inch are 11811 in a metre.
    assert_eq!(
        (&clear[37..41], u32::from_be_bytes(clear[41..45].try_into().unwrap())),
        (&b"pHYs"[..], 11_811)
    );
    let take =
        |s: &mut Session| picture(&run(s, "picture.render", &format!(r#"{{{small},"side":"front"}}"#)), 0);
    for (command, args) in [
        ("view.hide", format!(r#"{{"patterns":[{id}]}}"#)),
        ("view.show", r#"{"mannequin":false}"#.into()),
        ("view.style", r#"{"mannequin":"mesh"}"#.into()),
        ("view.style", r#"{"garment":"transparent"}"#.into()),
        ("view.style", r#"{"garment":"mesh"}"#.into()),
        ("view.map", r#"{"map":"strain"}"#.into()),
        ("view.light", r#"{"preset":"side"}"#.into()),
        ("view.light", r#"{"strength":0.4}"#.into()),
        ("view.background", r##"{"top":"#202020"}"##.into()),
        ("view.section", r#"{"on":true,"y":1000}"#.into()),
        ("view.show", r#"{"seams":true}"#.into()),
        ("measure.height", r#"{"x":0,"y":1000,"z":500}"#.into()),
    ] {
        s.seeing.look = Look::default();
        s.seeing.measures.clear();
        assert!(take(&mut s) == front, "the settings were not all put back");
        run(&mut s, command, &args);
        // A sheet alone has no seams to show; everything else is seen.
        assert_eq!(take(&mut s) == front, args.contains("seams"), "{command} {args}");
    }
    s.seeing.look = Look::default();
    s.seeing.measures.clear();
    assert!(take(&mut s) == front, "a picture depends only on what is shown");
    let sides = run(&mut s, "picture.views", &format!(r#"{{{small},"strip":true}}"#));
    let files = sides.get("files").and_then(Json::as_array).unwrap();
    assert_eq!(files.len(), 5);
    assert_eq!(size(&picture(&sides, 4)), (480, 160, 3));
    let column = run(&mut s, "picture.views", &format!(r#"{{{small},"strip":true,"layout":"vertical"}}"#));
    assert_eq!(size(&picture(&column, 4)), (120, 640, 3));
    let boxed = run(&mut s, "picture.views", &format!(r#"{{{small},"strip":true,"layout":"box"}}"#));
    assert_eq!(size(&picture(&boxed, 4)), (240, 320, 3));
    run(&mut s, "view.save", r#"{"name":"A/B"}"#);
    let views = run(&mut s, "picture.views", &format!("{{{small}}}"));
    assert_eq!(word(&views.get("files").and_then(Json::as_array).unwrap()[0], "name"), "01 A-B.png");
    let turn = run(&mut s, "picture.turntable", &format!(r#"{{{small},"count":4}}"#));
    let files = turn.get("files").and_then(Json::as_array).unwrap();
    assert_eq!((files.len(), word(&files[3], "name")), (4, "turntable-004.png"));
    assert!(picture(&turn, 0) == front, "it starts at the front");
    let third = run(&mut s, "picture.turntable", &format!(r#"{{{small},"count":4,"frame":3}}"#));
    assert!(picture(&third, 0) == picture(&turn, 2));
    let back = run(
        &mut s,
        "picture.turntable",
        &format!(r#"{{{small},"count":4,"frame":2,"direction":"clockwise"}}"#),
    );
    assert!(picture(&back, 0) == picture(&turn, 3), "the other way round");
    assert_eq!(fails(&mut s, "picture.render", r#"{"width":8000,"height":8000}"#).code, "refused");
    assert_eq!(fails(&mut s, "picture.views", r#"{"views":[9]}"#).code, "not-found");
}

#[test]
fn preferences_are_checked_and_shortcuts_do_not_clash() {
    let mut s = Session::new();
    run(
        &mut s,
        "session.preferences",
        r#"{"theme":"light","unit":"in","decimals":3,"decimals_of":"in","step_room":2.5}"#,
    );
    run(&mut s, "project.new", "{}");
    assert_eq!(s.doc().unit.key(), "in");
    let state = s.state();
    let p = state.get("preferences").unwrap();
    assert_eq!((word(p, "theme"), number(p, "step_room"), number(p, "decimals.2")), ("light", 2.5, 3.0));
    assert_eq!(
        fails(&mut s, "session.preferences", r#"{"theme":"dark","step_table":0}"#).code,
        "bad-argument"
    );
    assert_eq!(word(s.state().get("preferences").unwrap(), "theme"), "light");
    let set = |s: &mut Session, f: &str, k: &str| {
        run(s, "session.shortcut", &format!(r#"{{"function":"{f}","keys":"{k}"}}"#))
    };
    assert_eq!(word(&set(&mut s, "sim.drape", "Shift+CTRL+k"), "keys"), "ctrl+shift+k");
    assert_eq!(word(&set(&mut s, "ui.fit", "ctrl++"), "keys"), "ctrl++");
    for (f, k) in [
        ("no.such", "a"),
        ("sim.drape", "ctrl+ctrl+a"),
        ("sim.drape", "hyper+a"),
        ("ui.", "a"),
        ("sim.drape", "f13"),
    ] {
        let args = format!(r#"{{"function":"{f}","keys":"{k}"}}"#);
        assert_eq!(fails(&mut s, "session.shortcut", &args).code, "bad-argument", "{f} {k}");
    }
    let clash = r#"{"function":"sim.reset","keys":"shift+ctrl+K"}"#;
    assert_eq!(fails(&mut s, "session.shortcut", clash).code, "refused");
    run(&mut s, "session.shortcut", r#"{"function":"sim.drape","reset":true}"#);
    run(&mut s, "session.shortcut", clash);
    run(&mut s, "session.shortcut", r#"{"reset":true}"#);
    assert_eq!(
        s.state().get("preferences").unwrap().get("shortcuts").and_then(Json::as_array).map(<[Json]>::len),
        Some(0)
    );
    run(&mut s, "session.preferences", r#"{"reset":true}"#);
    assert_eq!(s.seeing.preferences, Preferences::default());
}

#[test]
fn the_last_change_is_made_again_on_another_piece() {
    let mut s = Session::new();
    assert_eq!(fails(&mut s, "edit.repeat", "{}").code, "refused");
    let mut add =
        || number(&run(&mut s, "pattern.add-rectangle", r#"{"width":100,"height":100}"#), "pattern") as u32;
    let (a, b) = (add(), add());
    run(&mut s, "pattern.scale", &format!(r#"{{"pattern":{a},"factor":2}}"#));
    // A refused change and one that only looks are not remembered.
    fails(&mut s, "pattern.delete", r#"{"pattern":99}"#);
    run(&mut s, "view.style", r#"{"garment":"mesh"}"#);
    assert_eq!(
        word(&run(&mut s, "edit.repeat", &format!(r#"{{"pattern":{b}}}"#)), "command"),
        "pattern.scale"
    );
    let width = |s: &Session, id| {
        let (lo, hi) = s.doc().pattern(id).unwrap().bounds();
        hi.x - lo.x
    };
    assert_eq!((width(&s, a), width(&s, b)), (200.0, 200.0));
    assert!(registry::find("edit.repeat").is_some());
    run(&mut s, "edit.undo", "{}");
    assert_eq!(width(&s, b), 100.0);
}

#[test]
fn lines_inside_a_piece_are_shown_and_a_measure_follows_the_half_it_is_on() {
    let (mut s, id) = sheet();
    let shown =
        |s: &mut Session| s.room_lines().into_iter().find(|l| l.0 == "lines").map_or(Vec::new(), |l| l.1);
    assert!(shown(&mut s).is_empty());
    let line = run(&mut s, "line.add", &format!(r#"{{"pattern":{id},"points":[[-100,50],[100,50]]}}"#));
    run(&mut s, "line.add", &format!(r#"{{"pattern":{id},"points":[[-50,-50],[50,-50]],"guide":true}}"#));
    s.ensure_cloth().unwrap();
    let drawn = shown(&mut s);
    let length: f32 = drawn.chunks(2).map(|p| p[0].distance(p[1])).sum();
    assert!((length - 200.0).abs() < 0.5, "only the line that is not a guide: {length}");
    assert!(drawn.iter().all(|p| (p.y - 1050.0).abs() < 0.2 && p.z > 500.0));
    run(&mut s, "view.show", r#"{"lines":false}"#);
    assert!(shown(&mut s).is_empty());
    run(&mut s, "measure.height", r#"{"x":0,"y":1100,"z":500}"#);
    run(&mut s, "measure.height", r#"{"x":0,"y":900,"z":500}"#);
    run(&mut s, "line.cut", &format!(r#"{{"line":{}}}"#, number(&line, "line")));
    let halves: Vec<Id> = s.doc().patterns.iter().map(|p| p.id).collect();
    assert_eq!(halves.len(), 2);
    s.ensure_cloth().unwrap();
    // Each half moved its own way: each measure goes with the half it was taken on.
    let upper = s.doc().patterns.iter().max_by(|a, b| a.bounds().1.y.total_cmp(&b.bounds().1.y)).unwrap().id;
    let before =
        |s: &mut Session, k: usize| number(&run(s, "measure.list", "{}"), &format!("measures.{k}.value"));
    let (a, b) = (before(&mut s, 0), before(&mut s, 1));
    run(&mut s, "cloth.move", &format!(r#"{{"patterns":[{upper}],"dy":70}}"#));
    assert!((before(&mut s, 0) - a - 70.0).abs() < 0.1 && (before(&mut s, 1) - b).abs() < 0.1);
    run(&mut s, "edit.undo", "{}");
    s.ensure_cloth().unwrap();
    assert!((before(&mut s, 0) - 1100.0).abs() < 0.2 && (before(&mut s, 1) - 900.0).abs() < 0.2);
}

#[test]
fn a_piece_and_its_mirror_image_are_put_on_both_sides_at_once() {
    let (mut s, id) = sheet();
    let made = run(&mut s, "pattern.clone-linked", &format!(r#"{{"pattern":{id}}}"#));
    let twin = number(&made, "pattern") as u32;
    let at = |s: &Session, id| s.doc().pattern(id).unwrap().placement.apply(v2(0.0, 0.0));
    for point in ["left-arm.upper.front", "torso.chest.back-right"] {
        run(&mut s, "arrange.on-point", &format!(r#"{{"pattern":{id},"point":"{point}"}}"#));
        let (a, b) = (at(&s, id), at(&s, twin));
        assert!((a - v3(-b.x, b.y, b.z)).length() < 1.0 && a.x.abs() > 50.0, "{a:?} {b:?}");
    }
    // In the middle there is no other side: its twin stays.
    let before = at(&s, twin);
    run(&mut s, "arrange.on-point", &format!(r#"{{"pattern":{id},"point":"torso.chest.front"}}"#));
    assert_eq!(at(&s, twin), before);
    run(&mut s, "edit.undo", "{}");
    run(&mut s, "edit.undo", "{}");
    assert!((at(&s, id).x + at(&s, twin).x).abs() < 1.0, "both are one step to undo");
}

#[test]
fn settled_finely_a_loose_t_shirt_is_not_tight() {
    let mut s = shirt();
    run(&mut s, "view.map", r#"{"map":"stress"}"#);
    let rough = run(&mut s, "map.read", "{}");
    assert_eq!(rough.get("fair").and_then(Json::as_bool), Some(false));
    let substeps = s.doc().sim.substeps;
    run(&mut s, "map.settle", "{}");
    assert_eq!(s.doc().sim.substeps, substeps);
    let fine = run(&mut s, "map.read", "{}");
    assert_eq!(fine.get("fair").and_then(Json::as_bool), Some(true));
    assert!(
        number(&fine, "mean") < number(&rough, "mean") * 0.6,
        "{} {}",
        number(&fine, "mean"),
        number(&rough, "mean")
    );
    run(&mut s, "view.map", r#"{"map":"fit"}"#);
    let loose = number(&run(&mut s, "map.read", "{}"), "steps.0.share");
    assert!(loose > 93.0, "{loose} % of it is loose");
    // Simulated again as usual, it has to be settled again.
    run(&mut s, "sim.step", r#"{"frames":5}"#);
    assert_eq!(run(&mut s, "map.read", "{}").get("fair").and_then(Json::as_bool), Some(false));
    run(&mut s, "sim.reset", "{}");
    assert_eq!(fails(&mut s, "map.settle", "{}").code, "refused");
}
