use super::*;
use crate::session::production::bench::{id, num, text, Bench};
use cc_core::json::Json;
use cc_core::stage::Target;

/// A cloth held by one corner: it swings.
fn cape() -> (Bench, u32) {
    let mut b = Bench::new();
    b.run("sim.settings", r#"{"particle_distance":40}"#);
    b.run("avatar.set", r#"{"visible":false}"#);
    let (piece, _) = b.piece(300.0, 300.0);
    let pin = id(&b.run("pin.add", &format!(r#"{{"pattern":{piece},"x":-140,"y":140}}"#)), "pin");
    (b, pin)
}

fn lit(b: &mut Bench, samples: u32) -> f32 {
    b.run("render.settings", r#"{"width":48,"height":64,"clean":0}"#);
    let file = b.0.render_now(b.0.look().camera, crate::trace::Frame::whole(48, 64), None, samples);
    file.chunks_exact(4).map(|p| f32::from(p[0])).sum::<f32>() / (48.0 * 64.0)
}

#[test]
fn lights_are_added_changed_and_taken_away() {
    let mut b = Bench::new();
    assert!(b.doc().stage.lights.is_empty() && b.0.lighting().len() == 2);
    // The default lighting becomes the garment's own with the first change.
    let made = id(
        &b.run("light.add", r##"{"kind":"spot","cone":30,"color":"#ff8000","x":100,"y":2000,"z":1500}"##),
        "light",
    );
    let l = b.doc().stage.lights.last().unwrap().clone();
    assert_eq!(
        (b.doc().stage.lights.len(), l.id, l.cone, l.at.y, l.name.as_str()),
        (3, made, 30.0, 2000.0, "Spot")
    );
    b.run("light.update", &format!(r#"{{"light":{made},"on":false,"strength":7.5,"name":"Key"}}"#));
    let l = b.doc().stage.lights.last().unwrap().clone();
    assert_eq!((l.on, l.strength, l.name.as_str(), l.cone), (false, 7.5, "Key", 30.0));
    for (args, why) in [
        (format!(r#"{{"light":{made},"cone":400}}"#), "number"),
        (r#"{"light":99,"on":true}"#.to_string(), "no light"),
        (format!(r#"{{"light":{made},"picture":"AAAA"}}"#), "dome"),
        (format!(r#"{{"light":{made},"profile":"AAAA"}}"#), "IES"),
    ] {
        let m = b.fails("light.update", &args);
        assert!(m.contains(why), "{m}");
    }
    assert!(b.fails("light.add", r#"{"kind":"ies"}"#).contains("IES file"));
    b.run("light.delete", &format!(r#"{{"lights":[{made}]}}"#));
    assert!(b.fails("light.delete", r#"{"lights":[1,77]}"#).contains("77"));
    // None at all is dark, and not the default again.
    b.run("light.delete", r#"{"lights":[1,2]}"#);
    assert!(b.0.lighting().is_empty());
    b.run("light.preset", r#"{"preset":"three-point"}"#);
    assert_eq!(b.doc().stage.lights.len(), 4);
    let kept = b.doc().stage.lights.clone();
    let file = b.run("light.save", "{}");
    b.run("light.preset", r#"{"preset":"soft"}"#);
    b.run("light.load", &Json::obj().with("text", Json::str(text(&file, "text"))).to_compact());
    assert_eq!(b.doc().stage.lights, kept);
    assert!(b.fails("light.load", r#"{"text":"{}"}"#).contains("looma-lights"));
}

#[test]
fn a_measured_lamp_and_a_picture_travel_with_the_project() {
    let mut b = Bench::new();
    let ies = cc_core::base64::encode(b"TILT=NONE\n1 1000 2 3 1 1 2 0 0 0\n1 1 10\n0 45 90\n0\n500 250 0\n");
    let made = id(&b.run("light.add", &format!(r#"{{"kind":"ies","profile":"{ies}"}}"#)), "light");
    b.run("light.update", &format!(r#"{{"light":{made},"lumens":900}}"#));
    assert_eq!(b.doc().stage.lights.last().unwrap().lumens, Some(900.0));
    b.run("light.update", &format!(r#"{{"light":{made},"own_lumens":true}}"#));
    assert_eq!(b.doc().stage.lights.last().unwrap().lumens, None);
    let mut hdr = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n".to_vec();
    hdr.extend([128u8, 128, 128, 129].repeat(8));
    let hdr = cc_core::base64::encode(&hdr);
    b.run("light.add", &format!(r#"{{"kind":"dome","picture":"{hdr}"}}"#));
    let dome = b.doc().stage.lights.last().unwrap();
    assert_eq!(dome.picture.as_ref().map(|p| (p.width, p.height)), Some((4, 2)));
}

#[test]
fn the_settings_of_a_render_do_what_they_say() {
    let mut b = Bench::new();
    let plain = lit(&mut b, 4);
    b.run("render.settings", r##"{"top":"#000000","bottom":"#000000"}"##);
    let usual = lit(&mut b, 4);
    assert!(usual < plain);
    // Twice the light by each way of asking for it, and back.
    for brighter in [r#"{"iso":200}"#, r#"{"shutter":30}"#, r#"{"exposure":1}"#, r#"{"f_number":5.6569}"#] {
        let before = b.0.developing().exposure;
        b.run("render.settings", brighter);
        assert!((b.0.developing().exposure / before - 2.0).abs() < 0.01, "{brighter}");
        b.run("edit.undo", "{}");
    }
    b.run("render.settings", r#"{"width":800,"height":600,"cap":"low","curve":"reinhard","burn":0.2}"#);
    let studio = b.doc().stage.studio.clone();
    let file = b.run("render.save-settings", "{}");
    b.run("render.settings", r#"{"cap":"none","width":90}"#);
    b.run("render.load-settings", &Json::obj().with("text", Json::str(text(&file, "text"))).to_compact());
    assert_eq!(b.doc().stage.studio, studio);
    assert!(b.fails("render.settings", r#"{"near":500,"far":400}"#).contains("far limit"));
    assert!(b.fails("render.settings", r#"{"width":8192,"height":8192}"#).contains("24 million"));
    b.fails("render.settings", r#"{"curve":"aces"}"#);
}

#[test]
fn renders_are_files_of_the_size_and_region_asked_for() {
    let mut b = Bench::new();
    b.run("block.add", r#"{"block":"t-shirt"}"#);
    b.run("render.settings", r#"{"width":60,"height":80,"smooth":0}"#);
    let size = |f: &Json| {
        let png = cc_core::base64::decode(text(f, "data")).unwrap();
        let at = |i: usize| u32::from_be_bytes(png[i..i + 4].try_into().unwrap());
        (at(16), at(20), png[25])
    };
    let files = |j: &Json| j.get("files").unwrap().as_array().unwrap().to_vec();
    assert_eq!(size(&files(&b.run("render.picture", r#"{"samples":1}"#))[0]), (60, 80, 2));
    b.run("render.settings", r#"{"clear":true}"#);
    let part = b.run("render.picture", r#"{"samples":1,"left":0.5,"upper":0.25,"lower":0.75}"#);
    assert_eq!(size(&files(&part)[0]), (30, 40, 6));
    assert!(b.fails("render.picture", r#"{"format":"jpg"}"#).contains("see-through"));
    b.fails("render.picture", r#"{"left":0.6,"right":0.4}"#);
    b.run("render.settings", r#"{"clear":false}"#);
    b.run("colorway.add", "{}");
    b.run("view.save", r#"{"name":"A/B"}"#);
    let before = b.doc().clone();
    let all =
        files(&b.run("render.picture", r#"{"samples":1,"views":[1],"all_colorways":true,"format":"jpg"}"#));
    let names: Vec<&str> = all.iter().map(|f| text(f, "name")).collect();
    assert_eq!(names, ["01 A-B Colourway 1.jpg", "02 A-B Colourway 2.jpg"]);
    assert_eq!(b.doc(), &before, "rendering a colourway does not wear it");
}

#[test]
fn what_is_clicked_is_in_focus() {
    let mut b = Bench::new();
    b.run("view.camera", r#"{"x":0,"y":1200,"z":0,"yaw":0,"pitch":0,"distance":3000}"#);
    let far = num(&b.run("render.focus", r#"{"x":0.5,"y":0.5}"#), "focus");
    // The chest is nearer than the middle of the body, which is three metres away.
    assert!((2750.0..2990.0).contains(&far), "{far}");
    let s = &b.doc().stage.studio;
    assert!(s.blur && s.focus == far);
    assert!(b.fails("render.focus", r#"{"x":0.01,"y":0.01}"#).contains("nothing there"));
    let view = id(&b.run("view.save", "{}"), "view");
    assert_eq!(b.0.look().views[0].focus, Some(far));
    b.run("view.set-focus", &format!(r#"{{"view":{view},"focus":1234}}"#));
    assert_eq!(b.0.look().views[0].focus, Some(1234.0));
}

#[test]
fn the_garment_is_recorded_played_and_trimmed() {
    let (mut b, _) = cape();
    b.run("timeline.settings", r#"{"length":40,"end":40}"#);
    b.run("timeline.record", "{}");
    b.run("sim.step", r#"{"frames":40}"#);
    let film = b.run("timeline.record", r#"{"on":false}"#);
    // Thirty frames a second of a simulation of sixty, and the one it starts with.
    assert_eq!((num(&film, "frames"), num(&film, "fps")), (21.0, 30.0));
    b.run("sim.step", r#"{"frames":10}"#);
    let hung = b.0.cloth().unwrap().positions_mm();
    let low =
        |b: &Bench| b.0.cloth().unwrap().positions_mm().iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    b.run("timeline.seek", r#"{"frame":0}"#);
    let first = low(&b);
    b.run("timeline.seek", r#"{"frame":20}"#);
    assert!(low(&b) < first - 20.0, "it fell: {first} {}", low(&b));
    b.run("timeline.leave", "{}");
    let back = b.0.cloth().unwrap().positions_mm();
    assert!(hung.iter().zip(&back).all(|(p, q)| p.distance(*q) < 0.01));
    // It is in the project, and plays there too.
    let mut other = Session::new();
    other.body_cell = 30.0;
    other.load(&b.0.project_text()).unwrap();
    other.execute("timeline.seek", &Json::parse(r#"{"frame":20}"#).unwrap()).unwrap();
    let trimmed = b.run("timeline.trim", r#"{"from":5,"to":15}"#);
    assert_eq!(num(&trimmed, "frames"), 11.0);
    b.fails("timeline.trim", r#"{"from":30,"to":35}"#);
    b.run("timeline.warp", r#"{"speed":2}"#);
    assert_eq!(b.0.film_json().get("fps").and_then(Json::as_f32), Some(60.0));
    // Another mesh cannot be played with it.
    b.run("sim.settings", r#"{"particle_distance":30}"#);
    assert!(b.fails("timeline.seek", r#"{"frame":1}"#).contains("record it again"));
    b.run("timeline.erase", "{}");
    b.run("timeline.seek", r#"{"frame":1}"#);
}

#[test]
fn keys_let_go_of_a_pin_and_change_gravity_while_it_is_recorded() {
    let fall = |keys: &dyn Fn(&mut Bench, u32)| {
        let (mut b, pin) = cape();
        keys(&mut b, pin);
        b.run("timeline.record", "{}");
        b.run("sim.step", r#"{"frames":60}"#);
        b.run("timeline.record", r#"{"on":false}"#);
        let y = b.0.cloth().unwrap().positions_mm().iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        // What keys change is only for the recording.
        assert_eq!((b.doc().sim.gravity, b.doc().pins.len()), (Session::new().doc().sim.gravity, 1));
        y
    };
    let held = fall(&|_, _| {});
    let let_go = fall(&|b, pin| {
        b.run("timeline.key", &format!(r#"{{"of":"pin","id":{pin},"property":"on","frame":0,"a":1}}"#));
        b.run("timeline.key", &format!(r#"{{"of":"pin","id":{pin},"property":"on","frame":10,"a":0}}"#));
    });
    assert!(let_go < held - 200.0, "{held} {let_go}");
    let floating = fall(&|b, pin| {
        b.run("timeline.key", &format!(r#"{{"of":"pin","id":{pin},"property":"on","frame":0,"a":0}}"#));
        b.run("timeline.key", r#"{"of":"simulation","property":"gravity","frame":0,"a":0}"#);
    });
    assert!(floating > let_go + 200.0, "{floating} {let_go}");
}

#[test]
fn keys_move_the_camera_and_the_lights() {
    let mut b = Bench::new();
    b.run("view.camera", r#"{"yaw":350,"distance":3000}"#);
    b.run("timeline.key", r#"{"of":"camera","frame":0,"way":"linear"}"#);
    b.run("view.camera", r#"{"yaw":30,"distance":4000}"#);
    b.run("timeline.key", r#"{"of":"camera","frame":40}"#);
    // The short way from 350 to 30 degrees, and half of it half way.
    let c = b.0.camera_at(20.0).unwrap();
    assert!((c.yaw - 370.0).abs() < 1e-3 && (c.distance - 3500.0).abs() < 0.1, "{c:?}");
    b.run("timeline.seek", r#"{"frame":20}"#);
    assert!((b.0.look().camera.distance - 3500.0).abs() < 0.1);
    b.run("timeline.leave", "{}");
    assert!(num(
        &b.run("timeline.path", "{}").get("path").unwrap().as_array().unwrap()[0..1]
            .iter()
            .fold(Json::obj(), |o, v| o.with("x", v.clone())),
        "x"
    )
    .is_finite());
    let file = b.run("timeline.save-camera", "{}");
    b.run("timeline.remove-row", r#"{"of":"camera"}"#);
    assert!(b.0.camera_at(20.0).is_none() && b.fails("timeline.save-camera", "{}").contains("no keys"));
    b.run("timeline.load-camera", &Json::obj().with("text", Json::str(text(&file, "text"))).to_compact());
    assert!((b.0.camera_at(20.0).unwrap().yaw - 370.0).abs() < 1e-2);

    b.run("timeline.add-row", r#"{"of":"light","id":2}"#);
    b.run("timeline.key", r#"{"of":"light","id":2,"property":"strength","frame":0,"a":0,"way":"linear"}"#);
    b.run("timeline.key", r#"{"of":"light","id":2,"property":"strength","frame":10,"a":8}"#);
    b.run("timeline.seek", r#"{"frame":5}"#);
    assert_eq!(b.0.lighting()[1].strength, 4.0);
    b.run("timeline.update-row", r#"{"of":"light","id":2,"property":"strength","on":false}"#);
    assert!(b.0.lighting()[1].strength > 8.0);
    // A light that is gone takes its row with it.
    b.run("light.delete", r#"{"lights":[2]}"#);
    assert!(b.doc().stage.timeline.row(Target::Light(2)).is_none());
    for (args, why) in [
        (r#"{"of":"light","id":9,"frame":1}"#, "nothing"),
        (r#"{"of":"camera","property":"wings","frame":1}"#, "cannot be animated"),
        (r#"{"of":"camera","property":"fov","frame":1,"a":500}"#, "out of range"),
        (r#"{"of":"light","frame":1}"#, "'id' is needed"),
    ] {
        let m = b.fails("timeline.key", args);
        assert!(m.contains(why) || why == "nothing", "{m}");
    }
}

fn frames(b: &Bench, property: &str) -> Vec<f32> {
    let row = b.doc().stage.timeline.row(Target::Camera).unwrap();
    row.layers.iter().find(|l| l.property == property).unwrap().keys.iter().map(|k| k.frame).collect()
}

#[test]
fn keys_are_moved_copied_stretched_baked_and_put_on_whole_frames() {
    let mut b = Bench::new();
    for (f, v) in [(0, 20), (10, 40), (20, 30)] {
        b.run(
            "timeline.key",
            &format!(r#"{{"of":"camera","property":"fov","frame":{f},"a":{v},"way":"linear"}}"#),
        );
    }
    b.run("timeline.move-keys", r#"{"keys":"camera/fov@10","by":4}"#);
    assert_eq!(frames(&b, "fov"), [0.0, 14.0, 20.0]);
    b.run("timeline.move-keys", r#"{"keys":"camera/fov@0, camera/fov@14","to":30,"copy":true}"#);
    assert_eq!(frames(&b, "fov"), [0.0, 14.0, 20.0, 30.0, 44.0]);
    b.run("timeline.delete-keys", r#"{"keys":"camera/fov@30, camera/fov@44"}"#);
    b.run(
        "timeline.scale-keys",
        r#"{"keys":"camera/fov@0, camera/fov@14, camera/fov@20","pivot":0,"factor":0.5}"#,
    );
    assert_eq!(frames(&b, "fov"), [0.0, 7.0, 10.0]);
    // Slower by a quarter: keys fall between frames, and the whole keeps its time.
    b.run("timeline.settings", r#"{"fps":24}"#);
    assert_eq!(frames(&b, "fov").map_to(|f| (f * 100.0).round() / 100.0), [0.0, 5.6, 8.0]);
    b.run("timeline.whole-frames", r#"{"of":"camera"}"#);
    assert_eq!(frames(&b, "fov"), [0.0, 6.0, 8.0]);
    let mid = b.doc().stage.timeline.at(Target::Camera, "fov", 3.0).unwrap()[0];
    b.run("timeline.bake", r#"{"of":"camera","property":"fov"}"#);
    assert_eq!(frames(&b, "fov").len(), 9);
    assert!((b.doc().stage.timeline.at(Target::Camera, "fov", 3.0).unwrap()[0] - mid).abs() < 1e-4);
    b.run("timeline.key-way", r#"{"keys":"camera/fov@0","way":"constant"}"#);
    assert_eq!(b.doc().stage.timeline.at(Target::Camera, "fov", 0.9).unwrap()[0], 20.0);
    b.run("timeline.settings", r#"{"fit":true}"#);
    assert_eq!((b.doc().stage.timeline.start, b.doc().stage.timeline.end), (0.0, 8.0));
    for (id, args) in [
        ("timeline.move-keys", r#"{"keys":"camera/fov@0","by":-3}"#),
        ("timeline.delete-keys", r#"{"keys":"camera/fov@99"}"#),
        ("timeline.delete-keys", r#"{"keys":"camera fov"}"#),
        ("timeline.scale-keys", r#"{"keys":"camera/fov@0","pivot":0,"factor":2}"#),
        ("timeline.scale-keys", r#"{"keys":"camera/fov@0, camera/fov@1","pivot":0,"factor":0.01}"#),
        ("timeline.settings", r#"{"start":50,"end":20}"#),
    ] {
        b.fails(id, args);
    }
}

trait MapTo {
    fn map_to(&self, f: fn(f32) -> f32) -> Vec<f32>;
}

impl MapTo for Vec<f32> {
    fn map_to(&self, f: fn(f32) -> f32) -> Vec<f32> {
        self.iter().map(|&v| f(v)).collect()
    }
}

#[test]
fn marks_are_put_changed_copied_and_taken_away() {
    let mut b = Bench::new();
    let one = id(&b.run("timeline.mark", r#"{"frame":10,"name":"Turn"}"#), "mark");
    let two = id(&b.run("timeline.mark", r#"{"frame":25}"#), "mark");
    b.run("timeline.change-mark", &format!(r#"{{"mark":{one},"frame":12}}"#));
    b.run("timeline.copy-marks", &format!(r#"{{"marks":[{one},{two}],"frame":100}}"#));
    let all: Vec<(String, f32)> =
        b.doc().stage.timeline.markers.iter().map(|m| (m.name.clone(), m.frame)).collect();
    let is = |n: &str, f: f32| (n.to_string(), f);
    assert_eq!(all, [is("Turn", 12.0), is("Mark 2", 25.0), is("Turn", 100.0), is("Mark 2", 113.0)]);
    b.run("timeline.delete-marks", &format!(r#"{{"marks":[{one}]}}"#));
    assert!(b.doc().stage.timeline.markers.len() == 3);
    b.fails("timeline.delete-marks", &format!(r#"{{"marks":[{one}]}}"#));
}

#[test]
fn films_are_made_of_the_timeline_and_of_a_turn() {
    let (mut b, _) = cape();
    b.run("timeline.settings", r#"{"length":10,"end":4}"#);
    assert!(b.fails("timeline.video", "{}").contains("nothing on the timeline"));
    b.run("timeline.key", r#"{"of":"camera","frame":0}"#);
    let film = b.run("timeline.video", r#"{"width":32,"height":32}"#);
    assert_eq!((num(&film, "frames"), text(&film, "extension")), (5.0, "avi"));
    let camera = b.0.look().camera;
    let turn = b.run(
        "timeline.video",
        r#"{"turn":true,"count":4,"format":"gif","width":32,"height":32,"samples":1}"#,
    );
    assert_eq!((num(&turn, "frames"), text(&turn, "extension"), b.0.look().camera), (4.0, "gif", camera));
    assert!(b
        .fails("timeline.video", r#"{"samples":1024,"count":3600,"turn":true,"width":2048,"height":2048}"#)
        .contains("too much"));
}

#[test]
fn remarks_stay_where_they_were_put_on_the_cloth() {
    let (mut b, _) = cape();
    let piece = b.doc().patterns[0].id;
    let note = id(
        &b.run("remark.add", &format!(r#"{{"places":"{piece} 50 -50","text":"Take in here"}}"#)),
        "remark",
    );
    let line = b.run(
        "remark.add",
        &format!(r#"{{"places":"{piece} -90 0; {piece} 0 60; {piece} 90 0","curved":true}}"#),
    );
    b.run("sim.step", r#"{"frames":5}"#);
    let list = b.run("remark.list", "{}");
    let list = list.get("remarks").unwrap().as_array().unwrap();
    let places = |k: usize| list[k].get("line").unwrap().as_array().unwrap().len() / 3;
    assert_eq!((places(0), places(1)), (1, 17));
    b.run("remark.update", &format!(r#"{{"remark":{note},"text":"Let out"}}"#));
    assert_eq!(b.doc().stage.remarks[0].text, "Let out");
    b.fails("remark.update", &format!(r#"{{"remark":{note},"text":""}}"#));
    b.fails("remark.add", r#"{"places":"999 0 0","text":"x"}"#);
    b.fails("remark.add", &format!(r#"{{"places":"{piece} 0 0"}}"#));
    b.run("remark.delete", &format!(r#"{{"remark":{}}}"#, id(&line, "remark")));
    // They go with their piece.
    b.run("pattern.delete", &format!(r#"{{"pattern":{piece}}}"#));
    assert!(b.doc().stage.remarks.is_empty());
}

#[test]
fn versions_keep_the_garment_and_how_it_hung() {
    let (mut b, _) = cape();
    b.run("sim.step", r#"{"frames":8}"#);
    let kept = b.0.cloth().unwrap().positions_mm();
    let v = id(&b.run("version.keep", r#"{"name":"First","note":"Too wide","when":"Monday"}"#), "version");
    let piece = b.doc().patterns[0].id;
    assert!(b
        .run("version.compare", &format!(r#"{{"version":{v}}}"#))
        .get("differences")
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    b.run("pattern.scale", &format!(r#"{{"pattern":{piece},"fx":0.5,"fy":1}}"#));
    let diff = b.run("version.compare", &format!(r#"{{"version":{v}}}"#));
    let width = diff
        .get("differences")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|d| text(d, "what") == "width")
        .unwrap()
        .clone();
    assert_eq!((num(&width, "before"), num(&width, "after")), (300.0, 150.0));
    // It opens as a garment of its own, hanging as it did.
    let open = b.run("version.open", &format!(r#"{{"version":{v}}}"#));
    let mut other = Session::new();
    other.load(text(&open, "text")).unwrap();
    assert!(other.doc().stage.versions.is_empty());
    let hung = other.cloth().unwrap().positions_mm();
    assert!(kept.iter().zip(&hung).all(|(p, q)| p.distance(*q) < 0.01));
    b.run("version.update", &format!(r#"{{"version":{v},"note":"Right"}}"#));
    b.run("version.restore", &format!(r#"{{"version":{v}}}"#));
    let (lo, hi) = b.doc().patterns[0].bounds();
    assert!((hi.x - lo.x - 300.0).abs() < 0.01 && b.doc().stage.versions[0].note == "Right");
    b.run("edit.undo", "{}");
    b.run("version.delete", &format!(r#"{{"version":{v}}}"#));
    b.fails("version.restore", &format!(r#"{{"version":{v}}}"#));
}

#[test]
fn damaged_stages_are_refused_with_their_place() {
    let (mut b, _) = cape();
    b.run("light.add", r#"{"kind":"sphere"}"#);
    b.run("timeline.key", r#"{"of":"camera","frame":3}"#);
    b.run("version.keep", "{}");
    let good = b.0.project_text();
    assert!(cc_core::project::read(&good).is_ok());
    for (from, to, place) in [
        ("\"kind\": \"sphere\"", "\"kind\": \"candle\"", "lights[2].kind"),
        ("\"radius\": 120", "\"radius\": 1e9", "lights"),
        ("\"of\": \"camera\"", "\"of\": \"moon\"", "rows[0].of"),
        ("\"fps\": 30", "\"fps\": 0", "timeline.fps"),
    ] {
        assert!(good.contains(from), "{from}");
        let e = cc_core::project::read(&good.replacen(from, to, 1)).unwrap_err().to_string();
        assert!(e.contains(place), "{e}");
    }
}

#[test]
fn a_finite_dome_is_met_at_its_distance_and_on_the_floor() {
    let mut b = Bench::new();
    b.run("avatar.set", r#"{"visible":true}"#);
    let dome = b.0.lighting().iter().find(|l| l.kind == cc_core::stage::LightKind::Dome).unwrap().id;
    let key = b.0.lighting().iter().find(|l| l.kind != cc_core::stage::LightKind::Dome).unwrap().id;
    b.run("light.update", &format!(r#"{{"light":{key},"on":false}}"#));
    let far = lit(&mut b, 8);
    b.run(
        "light.update",
        &format!(r#"{{"light":{dome},"finite":true,"reach":2500,"projection":6000,"blend":0.4}}"#),
    );
    let l = b.doc().stage.lights.iter().find(|l| l.id == dome).unwrap();
    assert_eq!((l.finite, l.reach, l.projection, l.blend), (true, 2500.0, 6000.0, 0.4));
    // Seen from high above, the room's sides are read from the dome's lower half: another light.
    let near = lit(&mut b, 8);
    assert!((near - far).abs() > 2.0, "{far} {near}");
    let keyed = |b: &mut Bench| {
        let all = b.run("timeline.list", "{}");
        let me = all
            .get("targets")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .find(|t| t.get("id").and_then(Json::as_f32) == Some(dome as f32))
            .cloned()
            .unwrap();
        me.get("properties")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .filter_map(|p| p.get("property").and_then(Json::as_str).map(str::to_string))
            .collect::<Vec<_>>()
    };
    assert_eq!(keyed(&mut b), ["on", "strength", "turn", "reach", "projection", "blend"]);
    b.run("timeline.key", &format!(r#"{{"of":"light","id":{dome},"property":"reach","frame":0,"a":4000}}"#));
    b.run("light.update", &format!(r#"{{"light":{dome},"finite":false}}"#));
    // Not finite, its distance cannot be keyed, but the keys it had are kept.
    assert_eq!(keyed(&mut b), ["on", "strength", "turn"]);
    assert!(b
        .doc()
        .stage
        .timeline
        .rows
        .iter()
        .any(|r| r.layers.iter().any(|l| l.property == "reach" && l.keys.len() == 1)));
    for (args, why) in [
        (format!(r#"{{"light":{key},"finite":true}}"#), "only a dome"),
        (format!(r#"{{"light":{dome},"blend":2}}"#), "blend"),
        (format!(r#"{{"light":{dome},"reach":10}}"#), "reach"),
    ] {
        let m = b.fails("light.update", &args);
        assert!(m.contains(why), "{m}");
    }
}

#[test]
fn the_sizes_to_review_are_those_of_the_grading() {
    let mut b = Bench::new();
    assert_eq!(b.run("review.sizes", "{}").get("sizes").and_then(Json::as_array).map(<[Json]>::len), Some(0));
    let (piece, _) = b.piece(300.0, 400.0);
    b.run(
        "size-group.add",
        &format!(r#"{{"name":"Tops","sizes":"S, M, L","base":"M","patterns":[{piece}]}}"#),
    );
    let sizes = b.run("review.sizes", "{}");
    let list = sizes.get("sizes").and_then(Json::as_array).unwrap();
    let names: Vec<&str> = list.iter().map(|s| text(s, "name")).collect();
    assert_eq!(names, ["S", "M", "L"]);
    assert_eq!(
        list.iter().map(|s| s.get("base") == Some(&Json::Bool(true))).collect::<Vec<_>>(),
        [false, true, false]
    );
    // What each one says is what makes the garment in it.
    let small = list[0].get("wear").unwrap().to_compact();
    b.run("grade.wear", &small);
    let s = b.doc().production.groups[0].sizes[0].id;
    assert_eq!(b.doc().production.worn, [s]);
    // Pairs of sizes, when there are any, are what is reviewed.
    b.run("size-pair.add", &format!(r#"{{"sizes":[{s}]}}"#));
    let pairs = b.run("review.sizes", "{}");
    let list = pairs.get("sizes").and_then(Json::as_array).unwrap();
    assert_eq!((list.len(), text(&list[0], "name")), (1, "S"));
    assert!(text(&list[0], "key").starts_with("pair:"));
}

#[test]
fn keys_are_moved_in_value_and_their_handles_shape_the_curve() {
    let mut b = Bench::new();
    for (f, v) in [(0, 30.0), (10, 40.0), (20, 30.0)] {
        b.run("timeline.key", &format!(r#"{{"of":"camera","property":"fov","frame":{f},"a":{v}}}"#));
    }
    let fov = |b: &Bench, f: f32| {
        b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().at(f).unwrap()[0]
    };
    let curve = |b: &mut Bench| {
        b.run("timeline.curve", r#"{"of":"camera","property":"fov","from":0,"to":20,"count":21}"#)
    };
    // The curve is what the layer gives on each frame, and each key says its handles.
    let c = curve(&mut b);
    let values = c.get("values").and_then(Json::as_array).unwrap();
    assert_eq!(values.len(), 21);
    assert!((values[5].as_array().unwrap()[0].as_f32().unwrap() - fov(&b, 5.0)).abs() < 1e-4);
    let middle = &c.get("keys").and_then(Json::as_array).unwrap()[1];
    assert_eq!(
        (middle.get("own"), middle.get("in").and_then(Json::as_array).unwrap()[0].as_f32()),
        (Some(&Json::Bool(false)), Some(0.0))
    );
    // Moved on the graph: frames and value at once, and refused out of the property's range.
    b.run("timeline.move-keys", r#"{"keys":"camera/fov@10","by":2,"value":5,"part":0}"#);
    let l = b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().clone();
    assert_eq!((l.keys[1].frame, l.keys[1].value[0]), (12.0, 45.0));
    assert!(b
        .fails("timeline.move-keys", r#"{"keys":"camera/fov@12","value":500}"#)
        .contains("out of range"));
    // A steeper handle out of the middle key lifts the curve just after it; joined, both sides follow.
    let before = fov(&b, 14.0);
    b.run("timeline.tangent", r#"{"keys":"camera/fov@12","out":3}"#);
    let k = b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().keys[1];
    assert_eq!(k.slopes.map(|s| (s.into[0], s.out[0], s.broken)), Some((3.0, 3.0, false)));
    assert!(fov(&b, 14.0) > before + 1.0, "{before} {}", fov(&b, 14.0));
    // Broken, a side moves alone; joined again, both take the middle way.
    b.run("timeline.tangent", r#"{"keys":"camera/fov@12","broken":true,"in":-1}"#);
    let s = b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().keys[1]
        .slopes
        .unwrap();
    assert_eq!((s.into[0], s.out[0], s.broken), (-1.0, 3.0, true));
    b.run("timeline.tangent", r#"{"keys":"camera/fov@12","broken":false}"#);
    let s = b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().keys[1]
        .slopes
        .unwrap();
    assert_eq!((s.into[0], s.out[0], s.broken), (1.0, 1.0, false));
    // Written again, a key keeps its handles; given back, they are worked out.
    b.run("timeline.key", r#"{"of":"camera","property":"fov","frame":12,"a":44}"#);
    assert!(b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().keys[1]
        .slopes
        .is_some());
    b.run("timeline.tangent", r#"{"keys":"camera/fov@12","reset":true}"#);
    assert!(b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().keys[1]
        .slopes
        .is_none());
    for (args, why) in
        [(r#"{"keys":"camera/fov@3","out":1}"#, "no key"), (r#"{"keys":"camera/fov@12","out":1e9}"#, "out")]
    {
        let m = b.fails("timeline.tangent", args);
        assert!(m.contains(why), "{m}");
    }
}

#[test]
fn the_camera_goes_out_as_gltf_and_comes_back_as_keys() {
    let mut b = Bench::new();
    b.run("timeline.key", r#"{"of":"camera","property":"orbit","frame":0,"a":0,"b":5}"#);
    b.run("timeline.key", r#"{"of":"camera","property":"orbit","frame":30,"a":90,"b":20}"#);
    let out = b.run("timeline.export-camera", "{}");
    let gltf = Json::parse(text(&out, "text")).unwrap();
    assert_eq!((text(&out, "extension"), num(&out, "frames")), ("gltf", 31.0));
    assert_eq!(gltf.get("asset").and_then(|a| a.get("version")).and_then(Json::as_str), Some("2.0"));
    let accessors = gltf.get("accessors").and_then(Json::as_array).unwrap();
    assert!(accessors.iter().all(|a| a.get("count").and_then(Json::as_u32) == Some(31)));
    // The first place written is the camera's eye at its first key, in metres.
    let uri =
        gltf.get("buffers").and_then(Json::as_array).unwrap()[0].get("uri").and_then(Json::as_str).unwrap();
    let data = cc_core::base64::decode(uri.split_once(";base64,").unwrap().1).unwrap();
    let at = |i: usize| f32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    let eye = b.0.camera_at(0.0).unwrap().frame().0;
    assert!((v3(at(31 * 4), at(31 * 4 + 4), at(31 * 4 + 8)) * 1000.0 - eye).length() < 0.5);
    // Read into another garment, the camera passes the same places looking the same way.
    let mut other = Bench::new();
    let file = cc_core::base64::encode(text(&out, "text").as_bytes());
    let read = other.run("timeline.import-camera", &format!(r#"{{"file":"{file}"}}"#));
    assert_eq!(num(&read, "keys"), 31.0);
    for f in [0.0, 12.0, 30.0] {
        let (a, c) = (b.0.camera_at(f).unwrap(), other.0.camera_at(f).unwrap());
        assert!((a.frame().0 - c.frame().0).length() < 1.0, "{f}");
        assert!(a.frame().3.dot(c.frame().3) > 0.9999, "{f}");
    }
    // A GLB holds the same in a binary chunk.
    let mut json = gltf.clone();
    json.set("buffers", Json::Arr(vec![Json::obj().with("byteLength", data.len().into())]));
    let mut head = json.to_compact().into_bytes();
    while !head.len().is_multiple_of(4) {
        head.push(b' ');
    }
    let mut glb = b"glTF".to_vec();
    glb.extend(2u32.to_le_bytes());
    glb.extend(((12 + 8 + head.len() + 8 + data.len()) as u32).to_le_bytes());
    glb.extend((head.len() as u32).to_le_bytes());
    glb.extend(0x4E4F_534Au32.to_le_bytes());
    glb.extend(&head);
    glb.extend((data.len() as u32).to_le_bytes());
    glb.extend(0x004E_4942u32.to_le_bytes());
    glb.extend(&data);
    let mut third = Bench::new();
    third.run("timeline.import-camera", &format!(r#"{{"file":"{}"}}"#, cc_core::base64::encode(&glb)));
    assert!(
        (third.0.camera_at(30.0).unwrap().frame().0 - b.0.camera_at(30.0).unwrap().frame().0).length() < 1.0
    );
    // What cannot be used is refused, and leaves the keys as they were.
    let refuse = |b: &mut Bench, file: &str, why: &str| {
        let m = b.fails(
            "timeline.import-camera",
            &format!(r#"{{"file":"{}"}}"#, cc_core::base64::encode(file.as_bytes())),
        );
        assert!(m.contains(why), "{m}");
    };
    refuse(&mut third, "not json", "not glTF");
    refuse(&mut third, r#"{"asset":{"version":"2.0"},"nodes":[{"name":"box"}]}"#, "no camera");
    refuse(
        &mut third,
        &text(&out, "text").replace("data:application/octet-stream;base64,", "camera.bin#"),
        "another file",
    );
    assert!(Bench::new().fails("timeline.export-camera", "{}").contains("no keys"));
}

#[test]
fn handles_read_from_a_file_are_checked() {
    let mut b = Bench::new();
    b.run("timeline.key", r#"{"of":"camera","property":"fov","frame":0,"a":30}"#);
    b.run("timeline.key", r#"{"of":"camera","property":"fov","frame":10,"a":40}"#);
    b.run("timeline.tangent", r#"{"keys":"camera/fov@10","out":2}"#);
    let text = Json::parse(&b.0.project_text()).unwrap().to_compact();
    assert!(text.contains(r#""broken":false"#), "{text}");
    for (from, to) in [
        (r#""broken":false"#, r#""broken":3"#),
        (r#""out":[2]"#, r#""out":[2,1]"#),
        (r#""out":[2]"#, r#""out":[2e9]"#),
    ] {
        let bad = text.replacen(from, to, 1);
        let e = cc_core::project::read(&bad).expect_err(to);
        assert!(format!("{e:?}").contains("keys[1]"), "{e:?}");
    }
}

#[test]
fn the_drape_of_a_size_is_kept_and_known_to_go_stale() {
    let (mut b, _) = cape();
    let piece = b.doc().patterns[0].id;
    b.run(
        "size-group.add",
        &format!(r#"{{"name":"Tops","sizes":"S, M, L","base":"M","patterns":[{piece}]}}"#),
    );
    let ids: Vec<u32> = b.doc().production.groups[0].sizes.iter().map(|s| s.id).collect();
    let (s, l) = (format!("size:{}", ids[0]), format!("size:{}", ids[2]));
    b.run("grade.wear", &format!(r#"{{"sizes":[{}]}}"#, ids[0]));
    // Not draped yet: nothing to keep.
    assert!(b.fails("review.keep-size", &format!(r#"{{"size":"{s}"}}"#)).contains("not draped"));
    b.run("sim.drape", r#"{"max_frames":60}"#);
    b.run("review.keep-size", &format!(r#"{{"size":"{s}"}}"#));
    // Worn in S, the drape is no drape of L.
    assert!(b.fails("review.keep-size", &format!(r#"{{"size":"{l}"}}"#)).contains("another size"));
    let kept = |b: &mut Bench, key: &str| {
        let all = b.run("review.sizes", "{}");
        let me = all
            .get("sizes")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .find(|x| text(x, "key") == key)
            .cloned()
            .unwrap();
        (me.get("kept") == Some(&Json::Bool(true)), me.get("current") == Some(&Json::Bool(true)))
    };
    assert_eq!(kept(&mut b, &s), (true, true));
    assert_eq!(kept(&mut b, &l), (false, false));
    // What is kept is the garment in S as it hung.
    let state = b.run("review.size-state", &format!(r#"{{"size":"{s}"}}"#));
    let (garment, drape) = cc_core::project::read_with(text(&state, "text")).unwrap();
    assert_eq!((garment.production.worn.clone(), drape.is_some()), (vec![ids[0]], true));
    // A drape a helper made in L is kept too.
    let mut helper = Bench::new();
    helper.run("project.load", &Json::obj().with("text", Json::str(b.0.project_text())).to_compact());
    helper.run("grade.wear", &format!(r#"{{"sizes":[{}]}}"#, ids[2]));
    helper.run("sim.drape", r#"{"max_frames":60}"#);
    let made =
        Json::obj().with("size", Json::str(&l)).with("text", Json::str(helper.0.project_text())).to_compact();
    b.run("review.keep-size", &made);
    assert_eq!((kept(&mut b, &l), b.doc().stage.fits.len()), ((true, true), 2));
    // The garment changed: what is kept is of the garment as it was.
    b.run("pattern.rename", &format!(r#"{{"pattern":{piece},"name":"Cape"}}"#));
    assert_eq!(kept(&mut b, &s), (true, false));
    assert!(b.fails("review.keep-size", &made).contains("as it was"));
    b.run("review.forget-size", &format!(r#"{{"size":"{s}"}}"#));
    assert!(b.fails("review.forget-size", &format!(r#"{{"size":"{s}"}}"#)).contains("no drape"));
    // A size that goes takes its drape with it.
    b.run("size.delete", &format!(r#"{{"size":{}}}"#, ids[2]));
    assert!(b.doc().stage.fits.is_empty());
}

#[test]
fn the_camera_angles_turn_it_round_or_where_it_stands() {
    let mut b = Bench::new();
    assert_eq!(b.doc().stage.studio.orientation, 0);
    b.run("render.settings", r#"{"orientation":"standing"}"#);
    assert_eq!(b.doc().stage.studio.orientation, 1);
    let file = b.run("render.save-settings", "{}");
    assert!(
        text(&file, "text").contains(r#""orientation": "standing""#)
            || text(&file, "text").contains(r#""orientation":"standing""#)
    );
    assert!(b.fails("render.settings", r#"{"orientation":"sideways"}"#).contains("orientation"));
}

#[test]
fn a_saved_view_goes_to_a_file_and_comes_back_added() {
    let mut b = Bench::new();
    b.run("view.camera", r#"{"yaw":30,"distance":3000}"#);
    let made = id(&b.run("view.save", r#"{"name":"Three quarter"}"#), "view");
    b.run("view.set-focus", &format!(r#"{{"view":{made},"focus":2500}}"#));
    let file = b.run("view.export", &format!(r#"{{"view":{made}}}"#));
    assert_eq!(text(&file, "extension"), "lview");
    b.run("view.camera", r#"{"yaw":90}"#);
    b.run("view.save", r#"{"name":"Side"}"#);
    let read = b.run("view.import", &Json::obj().with("text", Json::str(text(&file, "text"))).to_compact());
    let views = &b.0.seeing.look.views;
    assert_eq!(
        views.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        ["Three quarter", "Side", "Three quarter"]
    );
    assert_eq!((views[2].camera.yaw, views[2].camera.distance, views[2].focus), (30.0, 3000.0, Some(2500.0)));
    assert_eq!(read.get("views").and_then(Json::as_array).map(<[Json]>::len), Some(1));
    // The camera of now is not touched by opening views.
    assert_eq!(b.0.seeing.look.camera.yaw, 90.0);
    for (args, why) in [(r#"{"text":"{}"}"#, "no saved view"), (r#"{"text":"nothing"}"#, "not JSON")] {
        let m = b.fails("view.import", args);
        assert!(m.contains(why), "{m}");
    }
    assert!(b.fails("view.export", r#"{"view":99}"#).contains("99"));
}

#[test]
fn clips_wrap_keys_and_are_moved_stretched_split_merged_copied_and_deleted() {
    let mut b = Bench::new();
    for f in [0, 10, 20, 30] {
        b.run("timeline.key", &format!(r#"{{"of":"camera","property":"fov","frame":{f},"a":{}}}"#, 20 + f));
    }
    let frames = |b: &Bench| {
        b.doc().stage.timeline.rows[0]
            .layers
            .iter()
            .find(|l| l.property == "fov")
            .unwrap()
            .keys
            .iter()
            .map(|k| k.frame)
            .collect::<Vec<_>>()
    };
    let clips = |b: &Bench| {
        b.doc().stage.timeline.rows[0]
            .clips
            .iter()
            .map(|c| (c.name.clone(), c.start, c.end))
            .collect::<Vec<_>>()
    };
    let made = id(&b.run("timeline.clip", r#"{"of":"camera","from":0,"to":21,"name":"Walk in"}"#), "clip");
    assert_eq!(clips(&b), [("Walk in".to_string(), 0.0, 21.0)]);
    assert!(b.fails("timeline.clip", r#"{"of":"camera","from":15,"to":40}"#).contains("another clip"));
    assert!(b.fails("timeline.clip", r#"{"of":"camera","from":40,"to":60}"#).contains("no keys"));
    // Moved, its keys go with it; not onto another key.
    b.run("timeline.clip-move", &format!(r#"{{"clip":{made},"by":5}}"#));
    assert_eq!((frames(&b), clips(&b)[0].1), (vec![5.0, 15.0, 25.0, 30.0], 5.0));
    assert!(b.fails("timeline.clip-move", &format!(r#"{{"clip":{made},"to":25}}"#)).contains("in the way"));
    // Its length changed, its keys are stretched to fit.
    b.run("timeline.clip-move", &format!(r#"{{"clip":{made},"to":40}}"#));
    b.run("timeline.clip-update", &format!(r#"{{"clip":{made},"length":42,"shade":3}}"#));
    assert_eq!(frames(&b), [30.0, 40.0, 60.0, 80.0]);
    assert_eq!(
        (clips(&b)[0].1, clips(&b)[0].2, b.doc().stage.timeline.rows[0].clips[0].shade),
        (40.0, 82.0, 3)
    );
    // Split: a key on the cut keeps both halves' shape.
    let value_at = |b: &Bench, f: f32| {
        b.doc().stage.timeline.rows[0].layers.iter().find(|l| l.property == "fov").unwrap().at(f).unwrap()[0]
    };
    let before = value_at(&b, 50.0);
    let second = id(&b.run("timeline.clip-split", &format!(r#"{{"clip":{made},"frame":50}}"#)), "clip");
    assert_eq!((frames(&b), clips(&b).len()), (vec![30.0, 40.0, 50.0, 60.0, 80.0], 2));
    assert!((value_at(&b, 50.0) - before).abs() < 1e-4);
    assert!(b.fails("timeline.clip-split", &format!(r#"{{"clip":{made},"frame":70}}"#)).contains("inside"));
    // Merged: the one chosen first is what they become.
    b.run("timeline.clip-update", &format!(r#"{{"clip":{second},"name":"Turn"}}"#));
    b.run("timeline.clip-merge", &format!(r#"{{"clips":[{second},{made}]}}"#));
    assert_eq!(clips(&b), [("Turn".to_string(), 40.0, 82.0)]);
    // Copied and pasted where the frame is free; refused where it is not.
    b.run("timeline.clip-copy", &format!(r#"{{"clip":{second}}}"#));
    let pasted = id(&b.run("timeline.clip-paste", r#"{"frame":100}"#), "clip");
    assert_eq!(&frames(&b)[5..], [100.0, 110.0, 120.0, 140.0]);
    assert!(b.fails("timeline.clip-paste", r#"{"frame":110}"#).contains("already occupied"));
    // A key put while it is open: the clip grows to hold it.
    b.run("timeline.clip-update", &format!(r#"{{"clip":{pasted},"hold":150}}"#));
    assert_eq!(clips(&b)[1].2, 151.0);
    // Deleted, its keys go too.
    b.run("timeline.clip-delete", &format!(r#"{{"clips":[{pasted}]}}"#));
    assert_eq!((frames(&b).len(), clips(&b).len()), (5, 1));
    // A camera movement loaded as a clip is named after its file.
    let file = b.run("timeline.save-camera", "{}");
    let mut other = Bench::new();
    other.run(
        "timeline.load-camera",
        &Json::obj()
            .with("text", Json::str(text(&file, "text")))
            .with("clip", Json::str("dolly"))
            .to_compact(),
    );
    assert_eq!(
        other.doc().stage.timeline.rows[0].clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["dolly"]
    );
    // Clips lying over each other in a file are refused.
    let json = Json::parse(&b.0.project_text()).unwrap().to_compact();
    let bad = json.replacen(
        r#""start":40"#,
        r#""start":40},{"id":999,"name":"x","start":45,"end":46,"shade":0"#,
        1,
    );
    assert!(format!("{:?}", cc_core::project::read(&bad).expect_err("overlap")).contains("clips"));
}
