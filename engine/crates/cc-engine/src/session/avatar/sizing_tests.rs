use super::*;
use cc_core::figure::{Stature, Width};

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

fn reopened(s: &mut Session) {
    let text = s.save();
    let mut other = session();
    other.load(&text).unwrap();
    assert_eq!(other.doc(), s.doc());
    assert_eq!(other.save(), text);
}

/// What the tape reads of a measurement.
fn reads(s: &mut Session, key: &str) -> f32 {
    let all = run(s, "avatar.measurements", "{}");
    let list = all.get("list").and_then(Json::as_array).unwrap().to_vec();
    let m = list.iter().find(|m| m.get("key").and_then(Json::as_str) == Some(key)).unwrap().clone();
    m.get("reads").and_then(Json::as_f32).unwrap()
}

fn sizing(s: &mut Session) -> Json {
    run(s, "avatar.measurements", "{}").get("sizing").cloned().unwrap()
}

fn index(key: &str) -> usize {
    detail_index(key).unwrap()
}

#[test]
fn a_bust_is_a_cup_over_the_band_under_it() {
    let mut s = session();
    let band = reads(&mut s, "under-bust");
    run(&mut s, "avatar.basis", r#"{"width":"under-bust"}"#);
    // The band is then asked for, at what it read.
    assert_eq!(s.doc().avatar.figure.details[index("under-bust")], Some(band.round()));
    run(&mut s, "avatar.cup", r#"{"cup":"d"}"#);
    let band = band.round();
    assert_eq!(s.doc().avatar.bust, band + 190.0);
    assert!((reads(&mut s, "bust") - (band + 190.0)).abs() < 8.0, "bust reads {}", reads(&mut s, "bust"));
    assert!((reads(&mut s, "under-bust") - band).abs() < 4.0, "band reads {}", reads(&mut s, "under-bust"));
    let z = sizing(&mut s);
    assert_eq!(z.get("cup").and_then(|c| c.get("name")).and_then(Json::as_str), Some("D"));
    // A wider band keeps the cup; a larger bust over the same band is another cup.
    run(&mut s, "avatar.detail", &format!(r#"{{"measure":"under-bust","value":{}}}"#, band + 40.0));
    assert_eq!(s.doc().avatar.bust, band + 230.0);
    run(&mut s, "avatar.set", &format!(r#"{{"bust":{}}}"#, band + 40.0 + 150.0));
    let z = sizing(&mut s);
    assert_eq!(z.get("cup").and_then(|c| c.get("name")).and_then(Json::as_str), Some("B"));
    // Cups of one's own.
    run(&mut s, "avatar.cups", r#"{"cups":"Small 100, Medium 160; Large 220"}"#);
    run(&mut s, "avatar.cup", r#"{"cup":"large"}"#);
    assert_eq!(s.doc().avatar.bust, band + 40.0 + 220.0);
    let cups: Vec<(String, f32)> =
        s.doc().avatar.figure.sizing.cups.iter().map(|c| (c.name.clone(), c.ease)).collect();
    assert_eq!(cups, [("Small".into(), 100.0), ("Medium".into(), 160.0), ("Large".into(), 220.0)]);
    for bad in ["A", "A 9000", "A 100, a 120", "A one"] {
        let e = fails(&mut s, "avatar.cups", &format!(r#"{{"cups":"{bad}"}}"#));
        assert_eq!(e.code, "bad-argument", "{bad}");
    }
    let e = fails(&mut s, "avatar.cup", r#"{"cup":"D"}"#);
    assert!(e.message.contains("Small, Medium, Large"), "{}", e.message);
    reopened(&mut s);
    // The size file keeps the cups and the basis.
    let file = run(&mut s, "avatar.save-size", "{}").get("text").and_then(Json::as_str).unwrap().to_string();
    let kept = s.doc().avatar.clone();
    run(&mut s, "avatar.reset-size", "{}");
    assert_eq!(s.doc().avatar.figure.sizing.width, Width::Bust);
    run(&mut s, "avatar.cups", r#"{"cups":""}"#);
    assert_eq!(s.doc().avatar.figure.sizing.cups, cc_core::figure::european_cups());
    run(&mut s, "avatar.load-size", &Json::obj().with("text", Json::str(&file)).to_compact());
    assert_eq!(s.doc().avatar, kept);
}

#[test]
fn a_mannequin_is_brought_to_a_weight() {
    let mut s = session();
    let z = sizing(&mut s);
    let weight = z.get("weight").and_then(Json::as_f32).unwrap();
    assert!((45.0..80.0).contains(&weight), "the woman of 1.68 m weighs {weight} kg");
    let (height, bust, hip) = (s.doc().avatar.height, s.doc().avatar.bust, s.doc().avatar.hip);
    run(&mut s, "avatar.weight", &format!(r#"{{"kg":{}}}"#, weight + 12.0));
    let now = sizing(&mut s).get("weight").and_then(Json::as_f32).unwrap();
    assert!((now - weight - 12.0).abs() < 0.5, "{now} kg for {}", weight + 12.0);
    let av = s.doc().avatar.clone();
    assert!(av.bust > bust + 30.0 && av.hip > hip + 30.0 && av.height == height, "{av:?}");
    // Together: the hip grew as much in proportion as the bust did.
    assert!((av.bust / bust - av.hip / hip).abs() < 1e-3);
    assert_eq!(fails(&mut s, "avatar.weight", r#"{"kg":900}"#).code, "bad-argument");
    reopened(&mut s);
}

#[test]
fn the_height_comes_from_the_neck_or_the_inseam_and_the_body_keeps_its_proportions() {
    let mut s = session();
    let av = s.doc().avatar.clone();
    run(&mut s, "avatar.stature", &format!(r#"{{"basis":"inseam","value":{}}}"#, av.inseam + 40.0));
    let k = (av.inseam + 40.0) / av.inseam;
    let now = s.doc().avatar.clone();
    assert!((now.height - av.height * k).abs() < 0.01 && now.inseam == av.inseam + 40.0, "{now:?}");
    assert_eq!(now.figure.sizing.stature, Stature::Inseam);
    assert!((reads(&mut s, "inseam") - now.inseam).abs() < 8.0);
    let neck = (reads(&mut s, "neck-height") - 30.0).round();
    run(&mut s, "avatar.stature", &format!(r#"{{"basis":"neck","value":{neck}}}"#));
    assert!((reads(&mut s, "neck-height") - neck).abs() < 3.0, "{} for {neck}", reads(&mut s, "neck-height"));
    assert!(s.doc().avatar.height < now.height - 20.0);
    let e = fails(&mut s, "avatar.stature", r#"{"basis":"inseam","value":1190}"#);
    assert!(e.message.contains("tall"), "{}", e.message);
    run(&mut s, "avatar.stature", r#"{"basis":"total","value":1700}"#);
    assert_eq!(s.doc().avatar.height, 1700.0);
    reopened(&mut s);
}

#[test]
fn linked_measurements_grow_with_the_body_and_others_stay() {
    let mut s = session();
    run(&mut s, "avatar.detail", r#"{"measure":"back-waist","value":400}"#);
    run(&mut s, "avatar.detail", r#"{"measure":"neck","value":340}"#);
    run(&mut s, "avatar.set", r#"{"height":1764}"#);
    let d = s.doc().avatar.figure.details;
    assert_eq!((d[index("back-waist")], d[index("neck")]), (Some(400.0), Some(340.0)), "not linked");
    run(&mut s, "avatar.basis", r#"{"linked":true}"#);
    let av = s.doc().avatar.clone();
    run(&mut s, "avatar.set", r#"{"height":1852.2,"bust":968,"waist":770,"hip":1056}"#);
    let d = s.doc().avatar.figure.details;
    let girths = (968.0 + 770.0 + 1056.0) / (av.bust + av.waist + av.hip);
    assert!((d[index("back-waist")].unwrap() - 420.0).abs() < 0.01, "{:?}", d[index("back-waist")]);
    assert!((d[index("neck")].unwrap() - 340.0 * girths).abs() < 0.01, "{:?}", d[index("neck")]);
    reopened(&mut s);
}

#[test]
fn the_front_the_arm_from_the_neck_and_the_bust_point_are_measured_and_asked_for() {
    let mut s = session();
    for (key, by) in [("front-waist", 1.05), ("neck-wrist", 1.04), ("neck-apex", 0.94)] {
        let was = reads(&mut s, key);
        let (lo, hi) = DETAILS[index(key)].limits;
        assert!(was > lo + 20.0 && was < hi - 20.0, "{key} reads {was}");
        let want = (was * by).round();
        run(&mut s, "avatar.detail", &format!(r#"{{"measure":"{key}","value":{want}}}"#));
        assert!((reads(&mut s, key) - want).abs() < 4.0, "{key}: {} for {want}", reads(&mut s, key));
    }
    // The front and the back length are one means: asking for one lets the other go.
    run(&mut s, "avatar.detail", r#"{"measure":"back-waist","value":420}"#);
    assert_eq!(s.doc().avatar.figure.details[index("front-waist")], None);
    run(&mut s, "avatar.detail", r#"{"measure":"arm-upper","value":300}"#);
    assert_eq!(s.doc().avatar.figure.details[index("neck-wrist")], None);
    reopened(&mut s);
}

fn table(s: &mut Session) -> Json {
    run(s, "avatar.table", "{}")
}

fn worn(s: &mut Session) -> Option<String> {
    table(s).get("worn").and_then(Json::as_str).map(str::to_string)
}

#[test]
fn a_table_keeps_several_sizes_and_the_mannequin_wears_any() {
    let mut s = session();
    assert_eq!(fails(&mut s, "avatar.table", "{}").code, "refused");
    run(&mut s, "avatar.table-add", r#"{"standard":"en-13402-women","sizes":"84, 88, 92"}"#);
    let rows = &s.doc().avatar.figure.table;
    let busts: Vec<(&str, f32, f32)> = rows.iter().map(|r| (r.label.as_str(), r.bust, r.hip)).collect();
    assert_eq!(busts, [("84", 840.0, 920.0), ("88", 880.0, 960.0), ("92", 920.0, 1000.0)]);
    // What the standard does not give is the mannequin's.
    assert!(rows.iter().all(|r| r.height == 1680.0 && r.inseam == 780.0));
    assert_eq!(worn(&mut s), None);
    run(&mut s, "avatar.wear", r#"{"size":"92"}"#);
    assert_eq!((s.doc().avatar.bust, s.doc().avatar.waist), (920.0, 760.0));
    assert_eq!(worn(&mut s).as_deref(), Some("92"));
    assert!((reads(&mut s, "hip") - 1000.0).abs() < 8.0);
    // A size the mannequin wears takes it along when it changes; another does not.
    run(&mut s, "avatar.table-set", r#"{"size":"92","hip":1010,"name":"L"}"#);
    assert_eq!((s.doc().avatar.hip, worn(&mut s).as_deref()), (1010.0, Some("L")));
    run(&mut s, "avatar.table-set", r#"{"size":"84","waist":690}"#);
    assert_eq!(s.doc().avatar.waist, 760.0);
    assert_eq!(fails(&mut s, "avatar.table-set", r#"{"size":"84","name":"l"}"#).code, "refused");
    assert_eq!(fails(&mut s, "avatar.wear", r#"{"size":"XL"}"#).code, "not-found");
    assert_eq!(
        fails(&mut s, "avatar.table-add", r#"{"standard":"en-13402-women","sizes":"85"}"#).code,
        "bad-argument"
    );
    // The mannequin as it is, under a label of its own.
    run(&mut s, "avatar.detail", r#"{"measure":"neck","value":350}"#);
    run(&mut s, "avatar.table-add", r#"{"size":"Fit model"}"#);
    let mine = s.doc().avatar.figure.table.last().unwrap().clone();
    assert_eq!((mine.label.as_str(), mine.hip, mine.details[0]), ("Fit model", 1010.0, Some(350.0)));
    reopened(&mut s);
    // Out to a spreadsheet and back.
    let csv = table(&mut s).get("text").and_then(Json::as_str).unwrap().to_string();
    assert!(
        csv.starts_with("size,body,height,bust,waist,hip,inseam,neck\n84,female,1680,840,690,920,780,\n"),
        "{csv}"
    );
    let rows = s.doc().avatar.figure.table.clone();
    run(&mut s, "avatar.table-remove", r#"{"size":"88"}"#);
    assert_eq!(s.doc().avatar.figure.table.len(), 3);
    run(&mut s, "avatar.table-remove", "{}");
    assert!(s.doc().avatar.figure.table.is_empty());
    run(&mut s, "avatar.load-table", &Json::obj().with("text", Json::str(&csv)).to_compact());
    assert_eq!(s.doc().avatar.figure.table, rows);
    // One's own, with semicolons and decimal commas; what it does not say is the mannequin's.
    run(
        &mut s,
        "avatar.load-table",
        &Json::obj().with("text", Json::str("Size;Bust;Waist\nS;820,5;640\nM;880;700\n")).to_compact(),
    );
    let t = &s.doc().avatar.figure.table;
    assert_eq!((t.len(), t[0].bust, t[1].waist, t[0].height), (2, 820.5, 700.0, s.doc().avatar.height));
    for bad in [
        "bust,waist\n880,700",
        "size,shoe\nS,40",
        "size,bust\nS,90",
        "size,bust\nS,880\ns,900",
        "size,body,bust\nS,cat,880",
    ] {
        let e = fails(&mut s, "avatar.load-table", &Json::obj().with("text", Json::str(bad)).to_compact());
        assert_eq!(e.code, "bad-argument", "{bad}");
    }
    reopened(&mut s);
}

/// The body as it stands now, as an OBJ file in base64.
fn as_obj(s: &mut Session) -> String {
    let mesh = s.body_mesh().clone();
    let mut obj = String::new();
    for p in &mesh.positions {
        obj += &format!("v {} {} {}\n", p.x, p.y, p.z);
    }
    for t in &mesh.triangles {
        obj += &format!("f {} {} {}\n", t[0] + 1, t[1] + 1, t[2] + 1);
    }
    cc_core::base64::encode(obj.as_bytes())
}

fn joint_at(s: &mut Session, key: &str) -> Vec3 {
    let joints = run(s, "avatar.joints", "{}");
    let list = joints.get("joints").and_then(Json::as_array).unwrap();
    let j = list.iter().find(|j| j.get("key").and_then(Json::as_str) == Some(key)).unwrap();
    let p = j.get("at").and_then(Json::as_array).unwrap();
    cc_core::math::v3(p[0].as_f32().unwrap(), p[1].as_f32().unwrap(), p[2].as_f32().unwrap())
}

#[test]
fn a_body_from_a_file_is_given_a_skeleton_and_poses_as_the_mannequin_does() {
    // The body: the built-in one with its arms raised a little and its legs apart, as a scan might be.
    let mut source = session();
    run(&mut source, "avatar.joint", r#"{"joint":"left-shoulder","side":18,"symmetric":true}"#);
    run(&mut source, "avatar.joint", r#"{"joint":"left-thigh","side":6,"symmetric":true}"#);
    let data = as_obj(&mut source);
    let mut s = session();
    assert_eq!(fails(&mut s, "avatar.rig", "{}").code, "refused");
    run(&mut s, "avatar.import", &format!(r#"{{"data":"{data}","name":"scan.obj","unit":"mm"}}"#));
    assert_eq!(fails(&mut s, "avatar.pose", r#"{"pose":"t"}"#).code, "refused");
    let before = s.body_mesh().clone();
    run(&mut s, "avatar.rig", r#"{"body":"female"}"#);
    // Nothing moved: it stands as it came, in a pose that says how.
    let now = s.body_mesh().clone();
    assert_eq!(now.positions.len(), before.positions.len());
    let off = now.positions.iter().zip(&before.positions).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
    assert!(off < 2.0, "the body moved {off} mm when it was given a skeleton");
    let turns = s.doc().avatar.figure.pose.turns;
    assert!(
        (turns[6][1] - 18.0).abs() < 6.0 && (turns[14][1] - 6.0).abs() < 5.0,
        "{:?} {:?}",
        turns[6],
        turns[14]
    );
    assert_eq!(fails(&mut s, "avatar.rig", "{}").code, "refused");
    reopened(&mut s);
    // Posed like the mannequin it came from, it goes where that one goes.
    for (id, args) in
        [("avatar.pose", r#"{"pose":"t"}"#), ("avatar.joint", r#"{"joint":"left-elbow","bend":70}"#)]
    {
        run(&mut source, id, args);
        run(&mut s, id, args);
    }
    for key in ["left-wrist", "right-ankle", "head", "left-elbow"] {
        let (a, b) = (joint_at(&mut source, key), joint_at(&mut s, key));
        assert!(a.distance(b) < 25.0, "{key}: {a:?} and {b:?}");
    }
    let (lo, hi) = (s.body_mesh().bounds(), source.body_mesh().bounds());
    assert!((lo.1.x - hi.1.x).abs() < 25.0 && (lo.0.x - hi.0.x).abs() < 25.0, "{lo:?} {hi:?}");
    // The skin is whole: no point of it went far from the mannequin's.
    let far = s.body_mesh().positions.iter().zip(&source.body_mesh().positions).map(|(a, b)| a.distance(*b));
    let mut far: Vec<f32> = far.collect();
    far.sort_by(f32::total_cmp);
    assert!(
        far[far.len() / 2] < 10.0 && far[far.len() * 99 / 100] < 40.0,
        "median {} p99 {}",
        far[far.len() / 2],
        far[far.len() * 99 / 100]
    );
    // A movement plays on it.
    run(&mut s, "avatar.motion", r#"{"motion":"walk"}"#);
    run(&mut s, "avatar.play", "{}");
    reopened(&mut s);
    // A file whose skeleton is damaged is refused.
    let text = s.save();
    let at = text.find("\"rig\": \"").or_else(|| text.find("\"rig\":\"")).expect("the skeleton is kept");
    let damaged = format!("{}{}", &text[..at + 8], &text[at + 20..]);
    assert!(session().load(&damaged).is_err());
    // Back to the built-in body, which has its own.
    run(&mut s, "avatar.builtin", "{}");
    assert!(s.doc().avatar.figure.rig.is_none());
}

#[test]
fn hair_and_shoes_are_worn_and_the_feet_stand_on_heels() {
    let mut s = session();
    run(&mut s, "block.add", r#"{"block":"trousers"}"#);
    let l = s.standing_landmarks();
    assert!(s.prop_surfaces().is_empty());
    // Just over the crown, and just behind the heel of a foot on the floor.
    let crown =
        s.body_mesh().positions.iter().copied().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap() + Vec3::Y * 5.0;
    assert!(s.ensure_body().grid.distance(crown) > 2.0, "over the bare head");
    run(&mut s, "avatar.hair", r##"{"style":"bun","color":"#402010"}"##);
    let d = s.ensure_body().grid.distance(crown);
    assert!(d < -2.0, "the cloth rests on the hair: 5 mm over the scalp is {d} mm from it");
    let worn = s.prop_surfaces();
    assert_eq!(worn.len(), 2, "a cap of hair and a bun");
    let (lo, hi) = worn[0].2.bounds();
    // Over the head: above the side of the neck, a little above the crown, round the skull.
    assert!(lo.y > l.neck_y && hi.y > l.height + 3.0 && hi.y < l.height + 30.0, "{lo:?} {hi:?}");
    assert!(hi.x - lo.x > 120.0 && hi.x - lo.x < 260.0, "{lo:?} {hi:?}");
    let (blo, bhi) = worn[1].2.bounds();
    assert!(bhi.z < lo.z + 60.0 && blo.y > l.neck_y, "the bun is at the back: {blo:?} {bhi:?}");
    assert_eq!(worn[0].1, cc_core::project::color_from_hex("#402010").unwrap());
    run(&mut s, "avatar.hair", r#"{"style":"bob"}"#);
    let bob = s.prop_surfaces()[0].2.bounds();
    assert!(bob.0.y < lo.y - 30.0, "a bob comes lower: {bob:?} against {lo:?}");
    // Shoes round the feet, and on heels the body stands higher by them.
    run(&mut s, "avatar.shoes", r#"{"style":"low","heel":70}"#);
    let shoes = s.prop_surfaces().into_iter().filter(|w| w.2.bounds().1.y < l.height * 0.2).count();
    assert_eq!(shoes, 1, "no heel blocks while the feet are flat");
    let crotch = s.landmarks().crotch_y;
    run(&mut s, "avatar.heels", "{}");
    assert!(s.doc().avatar.figure.shoes.unwrap().raised);
    let up = s.landmarks().crotch_y - crotch;
    assert!(up > 35.0 && up < 90.0, "the body rose {up} mm on heels of 70");
    let low: Vec<_> = s.prop_surfaces().into_iter().filter(|w| w.2.bounds().1.y < l.height * 0.2).collect();
    assert_eq!(low.len(), 3, "a shoe and two heels");
    let heel = low.iter().filter(|w| w.2.positions.len() == 8).map(|w| w.2.bounds().1.y).fold(0.0, f32::max);
    // And on the heels: the middle of one is inside what the cloth meets.
    let block = low.iter().find(|w| w.2.positions.len() == 8).unwrap().2.bounds();
    let inside = s.ensure_body().grid.distance((block.0 + block.1) * 0.5);
    assert!(inside < 0.0, "the middle of a heel is {inside} mm from what the cloth meets");
    assert!(heel > 40.0 && heel < 100.0, "the heels are {heel} mm high");
    // A pose keeps the feet on the heels; the garment went along.
    run(&mut s, "avatar.pose", r#"{"pose":"t"}"#);
    assert!((s.landmarks().crotch_y - crotch - up).abs() < 10.0);
    reopened(&mut s);
    run(&mut s, "avatar.heels", r#"{"raised":false}"#);
    assert!((s.landmarks().crotch_y - crotch).abs() < 3.0);
    run(&mut s, "avatar.shoes", r#"{"heel":0}"#);
    assert_eq!(fails(&mut s, "avatar.heels", r#"{"raised":true}"#).code, "refused");
    assert_eq!(fails(&mut s, "avatar.hair", r#"{"color":"red"}"#).code, "bad-argument");
    run(&mut s, "avatar.shoes", r#"{"style":"none"}"#);
    run(&mut s, "avatar.hair", r#"{"style":"none"}"#);
    assert!(s.prop_surfaces().is_empty());
    reopened(&mut s);
}

/// How far apart the thighs are just under the crotch: twice the nearest the skin of a leg comes to the
/// middle there.
fn thigh_gap(s: &mut Session) -> f32 {
    let l = s.standing_landmarks();
    let y = l.crotch_y - 40.0;
    let mesh = s.body_mesh().clone();
    let inner =
        mesh.positions.iter().filter(|p| (p.y - y).abs() < 6.0 && p.x.abs() < l.hip.x).map(|p| p.x.abs());
    inner.fold(f32::MAX, f32::min) * 2.0
}

#[test]
fn the_hips_are_fuller_or_dip_the_thighs_part_and_the_high_hip_is_measured() {
    let mut s = session();
    let l = s.standing_landmarks();
    // How far out the side of the trunk is, at a share of the way from the hip to the waist.
    let side = |s: &mut Session, share: f32| {
        let y = l.hip_y + (l.waist_y - l.hip_y) * share;
        let mesh = s.body_mesh().clone();
        mesh.positions
            .iter()
            .filter(|p| (p.y - y).abs() < 5.0 && p.x > 0.0 && p.x < l.hip.x * 1.25)
            .map(|p| p.x)
            .fold(0.0, f32::max)
    };
    let (high, hip_side, dip_side, gap) =
        (reads(&mut s, "high-hip"), side(&mut s, 0.0), side(&mut s, 0.5), thigh_gap(&mut s));
    assert!(high > reads(&mut s, "waist") && high < reads(&mut s, "hip"), "the high hip reads {high}");
    // Fuller hips: the hip girth asked for holds, and above it the body is fuller.
    run(&mut s, "avatar.detail", r#"{"measure":"hip-volume","value":100}"#);
    assert!((reads(&mut s, "hip") - s.doc().avatar.hip).abs() < 8.0, "hip reads {}", reads(&mut s, "hip"));
    let fuller = reads(&mut s, "high-hip");
    assert!(fuller > high + 8.0, "high hip {high} then {fuller}");
    run(&mut s, "avatar.detail", r#"{"measure":"hip-volume"}"#);
    // Dips: half way to the waist the side goes in, more than at the hip, whose girth holds.
    run(&mut s, "avatar.detail", r#"{"measure":"hip-dips","value":100}"#);
    let (at_hip, dipped) = (side(&mut s, 0.0) - hip_side, side(&mut s, 0.5) - dip_side);
    assert!(dipped < -10.0 && dipped < at_hip - 4.0, "the side went in {dipped} mm, at the hip {at_hip}");
    assert!((reads(&mut s, "hip") - s.doc().avatar.hip).abs() < 8.0);
    run(&mut s, "avatar.detail", r#"{"measure":"hip-dips","value":-100}"#);
    assert!(side(&mut s, 0.5) > dip_side + 5.0, "filled: {dip_side} then {}", side(&mut s, 0.5));
    run(&mut s, "avatar.detail", r#"{"measure":"hip-dips"}"#);
    // The gap at the crotch.
    run(&mut s, "avatar.detail", r#"{"measure":"crotch-gap","value":100}"#);
    let wider = thigh_gap(&mut s);
    assert!(wider > gap + 6.0, "the thighs were {gap} mm apart, then {wider}");
    run(&mut s, "avatar.detail", r#"{"measure":"crotch-gap","value":-100}"#);
    assert!(thigh_gap(&mut s) < gap - 3.0, "closer: {}", thigh_gap(&mut s));
    run(&mut s, "avatar.detail", r#"{"measure":"crotch-gap"}"#);
    // The high hip asked for; fullness given way to it.
    run(&mut s, "avatar.detail", r#"{"measure":"hip-volume","value":50}"#);
    let want = (high * 1.03).round();
    run(&mut s, "avatar.detail", &format!(r#"{{"measure":"high-hip","value":{want}}}"#));
    assert_eq!(s.doc().avatar.figure.details[index("hip-volume")], None);
    assert!((reads(&mut s, "high-hip") - want).abs() < 4.0, "{} for {want}", reads(&mut s, "high-hip"));
    reopened(&mut s);
}

#[test]
fn the_upper_or_the_lower_body_follows_and_the_height_stays() {
    let mut s = session();
    let (front, back, inseam) =
        (reads(&mut s, "front-waist"), reads(&mut s, "back-waist"), s.doc().avatar.inseam);
    let want = (front + 30.0).round();
    run(&mut s, "avatar.proportion", &format!(r#"{{"front_waist":{want}}}"#));
    assert!((reads(&mut s, "front-waist") - want).abs() < 4.0, "{} for {want}", reads(&mut s, "front-waist"));
    let legs = s.doc().avatar.inseam;
    assert!((legs - (inseam - (want - front))).abs() < 0.01, "the legs gave {}", inseam - legs);
    assert!((reads(&mut s, "inseam") - legs).abs() < 8.0 && (reads(&mut s, "height") - 1680.0).abs() < 1.0);
    // The inseam given, the trunk follows: shorter legs, a longer back.
    run(&mut s, "avatar.proportion", &format!(r#"{{"inseam":{}}}"#, inseam - 40.0));
    assert_eq!(s.doc().avatar.figure.details[index("front-waist")], None);
    assert!(
        reads(&mut s, "back-waist") > back + 10.0,
        "the back was {back}, now {}",
        reads(&mut s, "back-waist")
    );
    assert!((reads(&mut s, "height") - 1680.0).abs() < 1.0);
    assert_eq!(
        fails(&mut s, "avatar.proportion", r#"{"inseam":700,"front_waist":400}"#).code,
        "bad-argument"
    );
    reopened(&mut s);
}

#[test]
fn a_tape_on_the_mannequin_shows_its_length_or_not_and_keeps_it_in_its_file() {
    let mut s = session();
    let l = s.standing_landmarks();
    let ring = run(&mut s, "measure.ring", &format!(r#"{{"x":0,"y":{},"z":0,"on":"mannequin"}}"#, l.waist_y));
    let id = ring.get("measure").and_then(Json::as_u32).unwrap();
    let list = |s: &mut Session| {
        run(s, "measure.list", "{}").get("measures").and_then(Json::as_array).unwrap()[0].clone()
    };
    assert_eq!(list(&mut s).get("labelled").and_then(Json::as_bool), Some(true));
    let waist = list(&mut s).get("value").and_then(Json::as_f32).unwrap();
    assert!((waist - s.doc().avatar.waist).abs() < 30.0, "the tape round the waist reads {waist}");
    s.execute("measure.update", &Json::parse(&format!(r#"{{"measure":{id},"label":false}}"#)).unwrap())
        .unwrap();
    assert_eq!(list(&mut s).get("labelled").and_then(Json::as_bool), Some(false));
    let file = run(&mut s, "measure.save", "{}").get("text").and_then(Json::as_str).unwrap().to_string();
    let mut other = session();
    other.execute("measure.load", &Json::obj().with("text", Json::str(&file))).unwrap();
    assert_eq!(list(&mut other).get("labelled").and_then(Json::as_bool), Some(false));
    let bad = file
        .replace("\"labelled\": false", "\"labelled\": 3")
        .replace("\"labelled\":false", "\"labelled\":3");
    assert_ne!(bad, file);
    assert!(other.execute("measure.load", &Json::obj().with("text", Json::str(&bad))).is_err());
}

#[test]
fn the_mannequin_is_drawn_smoother_and_the_cloth_rests_on_it_as_it_was() {
    let mut s = session();
    let coarse = s.body_mesh().clone();
    assert_eq!(s.drawn_body().triangles.len(), coarse.triangles.len());
    run(&mut s, "avatar.surface", r#"{"divide":1}"#);
    let fine = s.drawn_body().clone();
    assert_eq!(fine.triangles.len(), coarse.triangles.len() * 4);
    assert_eq!(s.body_mesh().positions, coarse.positions, "what the cloth rests on stays");
    let (a, b) = (coarse.bounds(), fine.bounds());
    assert!((a.1.y - b.1.y).abs() < 6.0 && (a.1.x - b.1.x).abs() < 6.0, "{a:?} {b:?}");
    run(&mut s, "avatar.surface", r#"{"divide":2}"#);
    assert_eq!(s.drawn_body().triangles.len(), coarse.triangles.len() * 16);
    assert_eq!(fails(&mut s, "avatar.surface", r#"{"divide":3}"#).code, "bad-argument");
    reopened(&mut s);
    run(&mut s, "avatar.surface", r#"{"divide":0}"#);
    assert_eq!(s.drawn_body().triangles.len(), coarse.triangles.len());
}
