use crate::session::Session;
use cc_core::doc::{Id, Prop};
use cc_core::json::Json;
use cc_core::math::{v2, v3};
use cc_core::ware::Motion;

fn run(s: &mut Session, id: &str, args: &str) -> Json {
    s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e:?}"))
}

/// Refused, and the garment as it was.
fn fails(s: &mut Session, id: &str, args: &str) {
    let before = s.doc().clone();
    assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args} should be refused");
    assert_eq!(*s.doc(), before);
}

fn kept(s: &mut Session) {
    let text = s.project_text();
    let mut t = Session::new();
    t.load(&text).unwrap();
    assert_eq!(t.doc().props.len(), s.doc().props.len());
    for (p, q) in t.doc().props.iter().zip(&s.doc().props) {
        assert!(p.mesh == q.mesh, "the model of {} came back another", q.name);
        let rest = |p: &Prop| (p.id, p.name.clone(), p.color, p.origin, [p.yaw, p.pitch, p.roll], p.scale);
        assert_eq!((rest(p), p.attach, &p.ware), (rest(q), q.attach, &q.ware));
    }
}

fn make(s: &mut Session, shape: &str) -> Id {
    run(s, "prop.make", &format!(r#"{{"shape":"{shape}"}}"#)).get("prop").unwrap().as_u32().unwrap()
}

fn size(s: &Session, id: Id) -> [f32; 3] {
    let (lo, hi) = s.prop_surfaces().iter().find(|p| p.0 == id).unwrap().2.bounds();
    [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z]
}

fn made(j: &Json) -> Vec<Id> {
    j.get("props").unwrap().as_array().unwrap().iter().map(|i| i.as_u32().unwrap()).collect()
}

#[test]
fn every_shape_of_the_library_is_made_at_its_size() {
    let mut s = Session::new();
    for shape in crate::hardware::SHAPES {
        let id = make(&mut s, shape);
        let p = s.doc().prop(id).unwrap();
        assert!(p.ware.weight > 0.0 && p.ware.weight < 60.0, "{shape} weighs {} g", p.ware.weight);
        assert_eq!(p.ware.motion, Motion::Free);
        let j = run(&mut s, "prop.make", &format!(r#"{{"shape":"{shape}","width":60}}"#));
        let big = size(&s, j.get("prop").unwrap().as_u32().unwrap());
        assert!((58.5..84.0).contains(&big[0].max(big[2])), "{shape} of 60 mm measures {big:?}");
    }
    // A ring of 25 mm across: a rod 2.75 mm thick, 70 mm long; 2.7 g of zinc.
    let id = make(&mut s, "ring");
    let (d, g) = (size(&s, id), s.doc().prop(id).unwrap().ware.weight);
    assert!((d[0] - 25.0).abs() < 0.2 && (d[2] - 2.75).abs() < 0.2, "{d:?}");
    assert!((2.3..2.8).contains(&g), "{g} g");
    kept(&mut s);
    fails(&mut s, "prop.make", r#"{"shape":"ring","width":1}"#);
}

#[test]
fn an_article_is_shared_by_its_copies_and_not_by_a_new_one() {
    let mut s = Session::new();
    let a = make(&mut s, "buckle");
    let b = made(&run(&mut s, "prop.copy", &format!(r#"{{"props":[{a}],"dx":80}}"#)))[0];
    let c = made(&run(&mut s, "prop.copy", &format!(r#"{{"props":[{a}],"mirror":true,"kin":"new"}}"#)))[0];
    assert!((s.doc().prop(b).unwrap().origin.x - 80.0).abs() < 1e-3);
    run(
        &mut s,
        "prop.article",
        &format!(r#"{{"prop":{b},"weight":12.5,"item":"HB-40","sx":2,"keep":true}}"#),
    );
    run(&mut s, "prop.update", &format!(r##"{{"prop":{a},"name":"Old brass","color":"#aa8844"}}"##));
    let (pa, pb, pc) = (s.doc().prop(a).unwrap(), s.doc().prop(b).unwrap(), s.doc().prop(c).unwrap());
    assert_eq!((pa.ware.weight, &pa.ware.item, pa.ware.stretch), (12.5, &"HB-40".to_string(), [2.0; 3]));
    assert_eq!((&pb.name, pb.color), (&pa.name, pa.color));
    assert_eq!((pc.name.as_str(), pc.ware.stretch), ("Buckle", [1.0; 3]));
    assert!(pc.ware.mirrored && !pb.ware.mirrored);
    // Seen in a mirror, the tongue points the other way and the shape still faces out.
    let seen = s.prop_surfaces();
    let volume = |id: Id| -> f32 {
        let m = &seen.iter().find(|p| p.0 == id).unwrap().2;
        let t = m.triangles.iter().map(|t| t.map(|i| m.positions[i as usize]));
        t.map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    };
    assert!(volume(a) * volume(c) > 0.0 && (volume(a) / volume(c) - 8.0).abs() < 0.05);
    kept(&mut s);
    run(&mut s, "prop.delete", &format!(r#"{{"prop":{b}}}"#));
    assert_eq!(s.doc().prop(a).unwrap().ware.family, 0);
}

#[test]
fn objects_are_sized_and_grouped() {
    let mut s = Session::new();
    let (a, b) = (make(&mut s, "ring"), make(&mut s, "bead"));
    run(&mut s, "prop.update", &format!(r#"{{"prop":{b},"x":100}}"#));
    run(&mut s, "prop.size", &format!(r#"{{"props":[{a}],"x":2}}"#));
    assert!((size(&s, a)[0] - 50.0).abs() < 0.4 && (size(&s, a)[1] - 25.0).abs() < 0.2);
    run(&mut s, "prop.group", &format!(r#"{{"props":[{a},{b}]}}"#));
    // Moving one moves both, and they grow about their middle.
    let was = [a, b].map(|i| s.doc().prop(i).unwrap().origin);
    run(&mut s, "arrange.move", &format!(r#"{{"objects":[{a}],"dy":50}}"#));
    run(&mut s, "prop.size", &format!(r#"{{"props":[{b}],"by":2}}"#));
    let now = [a, b].map(|i| s.doc().prop(i).unwrap().origin);
    assert!((now[0].y - was[0].y - 50.0).abs() < 1e-2 && (now[1].y - was[1].y - 50.0).abs() < 1e-2);
    assert!((now[1].x - now[0].x - 200.0).abs() < 1e-2 && (now[0].x + 50.0).abs() < 1e-2);
    fails(&mut s, "prop.size", &format!(r#"{{"props":[{a}],"y":2}}"#));
    fails(&mut s, "prop.size", &format!(r#"{{"props":[{a}],"by":100}}"#));
    kept(&mut s);
    run(&mut s, "prop.ungroup", &format!(r#"{{"props":[{a}]}}"#));
    assert!(s.doc().props.iter().all(|p| p.ware.group.is_none()));
    fails(&mut s, "prop.group", &format!(r#"{{"props":[{a}]}}"#));
}

#[test]
fn an_object_hangs_from_a_garment_and_comes_back_when_it_is_undone() {
    let mut s = Session::new();
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    let piece = s.doc().patterns[0].id;
    let a = make(&mut s, "ring");
    let hem = s.doc().patterns[0].bounds().0.y;
    let f = s.doc().prop(a).unwrap().origin;
    let tie = format!(
        r#"{{"prop":{a},"x":{},"y":{},"z":{},"pattern":{piece},"u":0,"v":{},"thread":3}}"#,
        f.x,
        f.y + 12.0,
        f.z,
        hem + 15.0
    );
    run(&mut s, "prop.tie", &tie);
    let t = s.doc().prop(a).unwrap().ware.ties[0];
    assert!((t.at.y - 12.0).abs() < 0.8 && t.at.x.abs() < 2.0, "{:?}", t.at);
    // Drawn from the point of the ring to the point of the skirt.
    let threads = run(&mut s, "prop.threads", "{}");
    let one = &threads.get("threads").unwrap().as_array().unwrap()[0];
    let end = |k: &str| -> Vec<f32> {
        one.get(k).unwrap().as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect()
    };
    assert!((end("from")[1] - f.y - 12.0).abs() < 1.0, "{:?}", end("from"));
    let skirt = s.doc().patterns[0].placement.apply(v2(0.0, hem + 15.0));
    assert!(v3(end("to")[0], end("to")[1], end("to")[2]).distance(skirt) < 20.0, "{:?} {skirt:?}", end("to"));
    run(&mut s, "sim.step", r#"{"frames":150}"#);
    let cloth = s.cloth().unwrap();
    let now = cloth.object_frame(a).unwrap();
    let near = cloth.positions_mm().iter().map(|p| p.distance(now.apply(t.at))).fold(f32::INFINITY, f32::min);
    assert!(near < 25.0 && now.origin.y < f.y - 100.0, "{near} mm from the cloth, at {}", now.origin.y);
    let shown = s.prop_surfaces()[0].2.bounds();
    assert!(((shown.0 + shown.1) * 0.5).distance(now.origin) < 3.0, "it is drawn where it hangs");
    // The project remembers where it hung.
    let mut t = Session::new();
    t.load(&s.project_text()).unwrap();
    assert!(t.cloth().unwrap().object_frame(a).unwrap().origin.distance(now.origin) < 0.1);
    // Moved by hand it starts from where it hangs; undone, it is back where it was before.
    run(&mut s, "arrange.move", &format!(r#"{{"objects":[{a}],"dx":30}}"#));
    assert!((s.doc().prop(a).unwrap().origin.x - now.origin.x - 30.0).abs() < 0.1);
    run(&mut s, "edit.undo", "{}");
    assert_eq!(s.doc().prop(a).unwrap().origin, f);
    run(&mut s, "prop.behave", &format!(r#"{{"props":[{a}],"motion":"off"}}"#));
    assert!(s.cloth().unwrap().object_frame(a).is_none());
    fails(&mut s, "prop.tie", &tie);
    run(&mut s, "prop.untie", &format!(r#"{{"prop":{a}}}"#));
    fails(&mut s, "prop.untie", &format!(r#"{{"prop":{a}}}"#));
    // A thread to a piece that goes, goes.
    run(&mut s, "prop.behave", &format!(r#"{{"props":[{a}],"motion":"active"}}"#));
    run(&mut s, "prop.tie", &tie);
    run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{piece}}}"#));
    assert!(s.doc().prop(a).unwrap().ware.ties.is_empty());
}

#[test]
fn a_trim_travels_in_a_file_of_its_own() {
    let mut s = Session::new();
    let a = make(&mut s, "d-ring");
    run(&mut s, "prop.article", &format!(r#"{{"prop":{a},"weight":7,"supplier":"Acme","shine":0.2}}"#));
    run(&mut s, "prop.name-part", &format!(r#"{{"prop":{a},"name":"The rod"}}"#));
    let file = run(&mut s, "prop.save", &format!(r#"{{"prop":{a}}}"#));
    let text = file.get("text").unwrap().as_str().unwrap().to_string();
    let mut t = Session::new();
    let args = Json::obj().with("text", Json::str(&text));
    let b = t.execute("prop.open", &args).unwrap().get("prop").unwrap().as_u32().unwrap();
    let (p, q) = (s.doc().prop(a).unwrap(), t.doc().prop(b).unwrap());
    assert!(p.mesh == q.mesh, "the model came back another");
    assert_eq!((&p.name, p.color, &p.ware), (&q.name, q.color, &q.ware));
    for bad in [
        text.replace("looma-trim", "other"),
        text.replace(r#""weight":7"#, r#""weight":-7"#),
        text.replacen(r#""triangles":["#, r#""triangles":[999999,0,1,"#, 1),
        text.replace(r#""version":1"#, r#""version":2"#),
        "{}".into(),
        "nonsense".into(),
    ] {
        assert!(bad != text && t.execute("prop.open", &Json::obj().with("text", Json::str(&bad))).is_err());
    }
    assert_eq!(t.doc().props.len(), 1);
    let parts = run(&mut s, "prop.parts", &format!(r#"{{"prop":{a}}}"#));
    assert_eq!(parts.to_compact(), r#"{"parts":["The rod"]}"#);
    let buckle = make(&mut s, "buckle");
    assert_eq!(s.doc().prop(buckle).unwrap().part_count(), 3);
    fails(&mut s, "prop.name-part", &format!(r#"{{"prop":{buckle},"part":4,"name":"x"}}"#));
}

#[test]
fn it_goes_to_the_mirror_piece_and_pieces_become_an_object() {
    let mut s = Session::new();
    run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
    let sleeves: Vec<Id> =
        s.doc().patterns.iter().filter(|p| p.name.contains("sleeve")).map(|p| p.id).collect();
    let a = make(&mut s, "bead");
    run(&mut s, "prop.attach", &format!(r#"{{"prop":{a},"pattern":{},"x":20,"y":10}}"#, sleeves[0]));
    let b = made(&run(&mut s, "prop.copy-symmetric", &format!(r#"{{"props":[{a}]}}"#)))[0];
    let on = s.doc().prop(b).unwrap().attach.unwrap();
    assert!(
        on.pattern == sleeves[1] && (on.at.x + 20.0).abs() < 0.6 && (on.at.y - 10.0).abs() < 0.6,
        "{on:?}"
    );
    // On the body the two are each other's image.
    let seen = s.prop_surfaces();
    let mid = |i: usize| (seen[i].2.bounds().0 + seen[i].2.bounds().1) * 0.5;
    assert!(mid(0).distance(v3(-mid(1).x, mid(1).y, mid(1).z)) < 2.0, "{:?} {:?}", mid(0), mid(1));
    let pieces = s.doc().patterns.len();
    let j = run(&mut s, "prop.from-pieces", &format!(r#"{{"patterns":[{}]}}"#, sleeves[0]));
    let c = j.get("prop").unwrap().as_u32().unwrap();
    assert_eq!(s.doc().patterns.len(), pieces - 1);
    let p = s.doc().prop(c).unwrap();
    // A sleeve of jersey, some 0.06 m2 of it.
    assert!(p.ware.weight > 3.0 && p.ware.weight < 40.0, "{} g", p.ware.weight);
    // The shell is closed: every side has its other.
    let mut sides: Vec<(u32, u32)> =
        p.mesh.triangles.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
    sides.sort_unstable();
    assert!(sides.iter().all(|s| sides.binary_search(&(s.1, s.0)).is_ok()));
    kept(&mut s);
    run(&mut s, "edit.undo", "{}");
    assert_eq!(s.doc().patterns.len(), pieces);
    let every: Vec<String> = s.doc().patterns.iter().map(|p| p.id.to_string()).collect();
    fails(&mut s, "prop.from-pieces", &format!(r#"{{"patterns":[{}]}}"#, every.join(",")));
}

#[test]
fn a_ray_finds_the_nearest_object_shown() {
    let mut s = Session::new();
    let (a, b) = (make(&mut s, "bead"), make(&mut s, "bead"));
    // The second one 40 mm behind the first, on the same line of sight.
    let o = s.doc().prop(a).unwrap().origin;
    run(&mut s, "prop.update", &format!(r#"{{"prop":{b},"z":{}}}"#, o.z - 40.0));
    let ray = format!(r#"{{"ox":{},"oy":{},"oz":3000,"dx":0,"dy":0,"dz":-1}}"#, o.x, o.y);
    let hit = run(&mut s, "prop.pick", &ray);
    assert_eq!(hit.get("prop").unwrap().as_u32(), Some(a));
    // A bead of 12 mm: the ray meets it 6 mm before its middle.
    let z = hit.get("z").unwrap().as_f64().unwrap() as f32;
    assert!((z - o.z - 6.0).abs() < 0.2, "{z} against {}", o.z);
    run(&mut s, "prop.behave", &format!(r#"{{"props":[{a}],"hidden":true}}"#));
    assert_eq!(run(&mut s, "prop.pick", &ray).get("prop").unwrap().as_u32(), Some(b));
    run(&mut s, "prop.show-all", "{}");
    assert!(!s.doc().prop(a).unwrap().ware.hidden);
    let away = format!(r#"{{"ox":{},"oy":{},"oz":3000,"dx":0,"dy":0,"dz":-1}}"#, o.x + 50.0, o.y);
    assert_eq!(run(&mut s, "prop.pick", &away).get("hit").unwrap().as_bool(), Some(false));
}
