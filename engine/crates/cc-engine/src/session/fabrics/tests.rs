use super::super::production::bench::{id, num, Bench};
use super::*;
use cc_core::image::Pixels;
use cc_core::json::Json;

/// A picture as the commands take it.
fn file(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> String {
    let rgba: Vec<u8> = (0..w * h).flat_map(|i| f(i % w, i / w)).collect();
    cc_core::base64::encode(&crate::png::encode(w, h, 4, &rgba))
}

/// Four quarters: red, green, blue and white, from the top left.
fn quarters() -> String {
    file(32, 32, |x, y| match (x < 16, y < 16) {
        (true, true) => [255, 0, 0, 255],
        (false, true) => [0, 255, 0, 255],
        (true, false) => [0, 0, 255, 255],
        _ => [255; 4],
    })
}

fn add(b: &mut Bench, data: &str, name: &str) -> Id {
    id(&b.run("image.add", &format!(r#"{{"data":"{data}","name":"{name}"}}"#)), "image")
}

fn worn(b: &mut Bench, pattern: Id) -> Worn {
    let fabric = b.pattern(pattern).fabric;
    b.0.worn(&Run { pattern, fabric, first_triangle: 0, triangles: 0, parts: [u32::MAX; 2] }, true)
}

/// The colour picture's colour at a place of a piece, as it is drawn.
fn seen(b: &mut Bench, pattern: Id, at: Vec2) -> [u8; 3] {
    let w = worn(b, pattern);
    let m = &w.sides[0];
    let q = material::apply(&m.onto, at);
    let c = m.sheets[0].as_ref().unwrap().texture.as_ref().unwrap().sample(q.x, q.y, 0.0);
    [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)
}

fn near(a: Vec2, x: f32, y: f32) -> bool {
    a.distance(v2(x, y)) < 0.01
}

#[test]
fn a_picture_is_kept_once_and_goes_only_when_nothing_shows_it() {
    let mut b = Bench::new();
    let data = quarters();
    let one = add(&mut b, &data, "check_COL.png");
    let again = b.run("image.add", &format!(r#"{{"data":"{data}","name":"other.png"}}"#));
    assert_eq!((id(&again, "image"), again.get("slot").and_then(Json::as_str)), (one, Some("color")));
    assert_eq!(b.doc().artwork.images.len(), 1);
    assert!(b.fails("image.add", r#"{"data":"AAAA"}"#).contains("neither"));
    let half = &cc_core::base64::encode(&cc_core::base64::decode(&data).unwrap()[..60]);
    assert!(b.fails("image.add", &format!(r#"{{"data":"{half}"}}"#)).contains("ends early"));
    let f = b.doc().fabrics[0].id;
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{one}}}"#));
    assert!(b.fails("image.delete", &format!(r#"{{"image":{one}}}"#)).contains("still shows"));
    assert_eq!(b.run("image.clean", "{}").get("removed").and_then(Json::as_u32), Some(0));
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f}}}"#));
    assert_eq!(b.run("image.clean", "{}").get("removed").and_then(Json::as_u32), Some(1));
    b.run("edit.undo", "{}");
    let file = b.run("image.file", &format!(r#"{{"image":{one}}}"#));
    assert_eq!(file.get("data").and_then(Json::as_str), Some(data.as_str()));
    // A project whose picture is damaged is refused with the place.
    let text = b.0.project_text().replace(&data, half);
    let error = cc_core::project::read(&text).unwrap_err().to_string();
    assert!(error.contains("garment.artwork.images[0].file") && error.contains("ends early"), "{error}");
}

#[test]
fn the_design_lies_as_it_is_told_and_the_roll_repeats_with_it() {
    let mut b = Bench::new();
    let (p, _) = b.piece(300.0, 400.0);
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "q.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    let fab = &b.doc().fabrics[0];
    // 32 pixels at 150 an inch; and white, so that the picture keeps its colours.
    assert!((fab.look.material.size.x - 5.419).abs() < 0.01 && fab.color == [1.0; 3]);
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"width":80}}"#));
    assert_eq!(b.doc().fabrics[0].look.material.size, v2(80.0, 80.0));
    assert_eq!(b.doc().production.roll(f).repeat, v2(80.0, 80.0));
    // Its corner is the piece's origin: blue is up and to the right of it, red above blue.
    let at = |b: &mut Bench, x: f32, y: f32| seen(b, p, v2(x, y));
    assert_eq!([at(&mut b, 20.0, 20.0), at(&mut b, 20.0, 60.0)], [[0, 0, 255], [255, 0, 0]]);
    assert_eq!([at(&mut b, 60.0, 20.0), at(&mut b, 100.0, -20.0)], [[255; 3], [255, 0, 0]]);
    b.run(
        "fabric.set-texture",
        &format!(r#"{{"fabric":{f},"width":120,"height":40,"keep_ratio":false,"angle":90}}"#),
    );
    assert_eq!(b.doc().production.roll(f).repeat, v2(40.0, 120.0));
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"angle":13}}"#));
    assert_eq!(b.doc().production.roll(f).repeat, Vec2::ZERO);
    b.run(
        "fabric.set-texture",
        &format!(
            r#"{{"fabric":{f},"width":80,"height":80,"keep_ratio":false,"angle":0,"flip_horizontal":true}}"#
        ),
    );
    assert_eq!(at(&mut b, 60.0, 20.0), [0, 0, 255]);
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"flip_horizontal":false}}"#));

    // Slid on one piece only, and turned with its grain.
    let (q, _) = b.piece(300.0, 400.0);
    b.run("texture.move", &format!(r#"{{"pattern":{p},"dx":40,"dy":0}}"#));
    assert_eq!([seen(&mut b, p, v2(60.0, 20.0)), seen(&mut b, q, v2(60.0, 20.0))], [[0, 0, 255], [255; 3]]);
    let design = b.run("fabric.design", &format!(r#"{{"fabric":{f}}}"#));
    let mark =
        design.get("marks").and_then(Json::as_array).unwrap()[0].get("at").and_then(Json::as_array).unwrap();
    assert!((mark[0].as_f32().unwrap() - 40.0).abs() < 1e-3);
    b.run("texture.move", &format!(r#"{{"pattern":{p},"x":0,"y":0}}"#));
    b.run("texture.turn", &format!(r#"{{"pattern":{p},"angle":90}}"#));
    assert_eq!(b.pattern(p).cutting.grain, 90.0);
    // The warp now runs to the left: what was above is there.
    assert_eq!(seen(&mut b, p, v2(-60.0, 20.0)), [255, 0, 0]);
    b.run("texture.reset-angle", &format!(r#"{{"pattern":{p}}}"#));
    b.run("pattern.rotate", &format!(r#"{{"pattern":{p},"angle":30}}"#));
    b.run("texture.align-grain", &format!(r#"{{"patterns":[{p}],"axis":"y"}}"#));
    assert_eq!(b.pattern(p).cutting.grain, -30.0);
    b.run("texture.align-grain", &format!(r#"{{"patterns":[{p}],"axis":"x"}}"#));
    assert_eq!(b.pattern(p).cutting.grain, 60.0);
    // Where a mirrored piece shows a place, the piece itself shows its mirror's.
    b.run("pattern.lock", &format!(r#"{{"pattern":{p},"locked":true}}"#));
    assert!(b.fails("texture.turn", &format!(r#"{{"pattern":{p},"by":5}}"#)).contains("locked"));
}

#[test]
fn a_design_goes_on_over_a_seam_when_it_is_matched() {
    let mut b = Bench::new();
    let (p, pp) = b.piece(300.0, 400.0);
    let (q, qp) = b.piece(250.0, 400.0);
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "q.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"width":70}}"#));
    // The right side of the one to the bottom of the other.
    b.run(
        "seam.add",
        &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, pp[1], qp[1]),
    );
    b.run("texture.match", &format!(r#"{{"pattern":{q},"point":{}}}"#, qp[1]));
    // Right beside the seam, the same place of the picture on both, all along it.
    let place = |b: &mut Bench, piece: Id, at: Vec2| material::apply(&worn(b, piece).sides[0].onto, at);
    for k in 0..9 {
        let y = -190.0 + 47.0 * k as f32;
        let (near_side, far_side) = (v2(150.0, y), v2(125.0, -y));
        let (u, v) = (place(&mut b, p, near_side), place(&mut b, q, far_side));
        let d = u - v;
        assert!((d.x - d.x.round()).abs() < 1e-3 && (d.y - d.y.round()).abs() < 1e-3, "{u:?} {v:?}");
    }
    let (r, rp) = b.piece(100.0, 100.0);
    assert!(b
        .fails("texture.match", &format!(r#"{{"pattern":{r},"point":{}}}"#, rp[0]))
        .contains("not sewn"));
}

#[test]
fn materials_sides_and_maps() {
    let mut b = Bench::new();
    let f = b.doc().fabrics[0].id;
    b.run(
        "fabric.set-material",
        &format!(r##"{{"fabric":{f},"kind":"toon","color_one":"#203040","hardness":0.5,"opacity":0.5}}"##),
    );
    let m = b.doc().fabrics[0].look.material;
    assert_eq!((m.kind, m.amounts[0], color_to_hex(m.colors[0])), (Kind::Toon, 0.5, "#203040".into()));
    assert!(b
        .fails("fabric.set-material", &format!(r#"{{"fabric":{f},"side":"back","opacity":1}}"#))
        .contains("looks like the front"));
    b.run(
        "fabric.set-side",
        &format!(r##"{{"fabric":{f},"side":"back","color":"#ff0000","weave":"smooth"}}"##),
    );
    b.run("fabric.set-material", &format!(r#"{{"fabric":{f},"side":"back","kind":"leather"}}"#));
    let (c, look) = b.doc().fabrics[0].side(1);
    assert_eq!((c, look.material.kind), ([1.0, 0.0, 0.0], Kind::Leather));
    b.run("fabric.swap-sides", &format!(r#"{{"fabric":{f}}}"#));
    assert_eq!(b.doc().fabrics[0].color, [1.0, 0.0, 0.0]);
    assert_eq!(b.doc().fabrics[0].side(1).1.material.kind, Kind::Toon);
    b.run("fabric.set-side", &format!(r#"{{"fabric":{f},"side":"back","own":false}}"#));
    assert!(b.fails("fabric.swap-sides", &format!(r#"{{"fabric":{f}}}"#)).contains("nothing to exchange"));
    // A set of files finds its places by name.
    let grey = |v: u8| {
        file(8, 8, move |x, _| {
            let c = v + x as u8;
            [c, c, c, 255]
        })
    };
    let (base, rough, normal) = (
        add(&mut b, &grey(90), "Denim_BASE.png"),
        add(&mut b, &grey(120), "Denim_rough.png"),
        add(&mut b, &grey(7), "Denim_NRM.png"),
    );
    b.run("fabric.set-maps", &format!(r#"{{"fabric":{f},"images":[{rough},{base},{normal}]}}"#));
    let m = b.doc().fabrics[0].look.material;
    assert_eq!(
        (m.map(Slot::Color), m.map(Slot::Roughness), m.map(Slot::Normal)),
        (Some(base), Some(rough), Some(normal))
    );
    assert_eq!(m.relief, 1.0);
    let made = b.run("fabric.generate-maps", &format!(r#"{{"fabric":{f}}}"#));
    assert_eq!(made.get("maps").and_then(Json::as_array).map(<[Json]>::len), Some(3));
    assert!(b.doc().artwork.images.iter().any(|i| i.name == "Denim_height.png"));
    b.run("fabric.generate-maps", &format!(r#"{{"fabric":{f},"slot":"metalness"}}"#));
    // Colourways keep their own looks, pictures and all.
    b.run("colorway.add", "{}");
    b.run("colorway.link", &format!(r#"{{"item":{f},"linked":false}}"#));
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f}}}"#));
    assert_eq!(b.doc().fabrics[0].look.material.map(Slot::Color), None);
    let other = b.doc().production.colorways.iter().find(|c| c.id != b.doc().production.colorway).unwrap().id;
    let keys = b.run("fabric.drawing", &format!(r#"{{"colorway":{other}}}"#));
    assert!(!keys.get("fabrics").unwrap().as_array().unwrap()[0]
        .get("material")
        .unwrap()
        .get("color")
        .unwrap()
        .is_null());
    assert_eq!(b.doc().fabrics[0].look.material.map(Slot::Color), None, "asking changes nothing");
    assert!(b.fails("image.delete", &format!(r#"{{"image":{base}}}"#)).contains("still shows"));
}

#[test]
fn the_list_of_fabrics_is_a_library() {
    let mut b = Bench::new();
    let (p, _) = b.piece(100.0, 100.0);
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "q.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("print.add", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("fabric.info", &format!(r#"{{"fabric":{f},"name":"Check","item":"A-12","supplier":"Mill"}}"#));
    let copy = id(&b.run("fabric.duplicate", &format!(r#"{{"fabric":{f}}}"#)), "fabric");
    assert_eq!((b.doc().fabrics[1].id, b.doc().artwork.prints.len()), (copy, 2));
    assert_eq!(b.doc().fabrics[1].info.item, "A-12");
    b.run("fabric.assign", &format!(r#"{{"fabric":{copy},"patterns":[{p}]}}"#));
    let fresh = id(&b.run("fabric.assign-new", &format!(r#"{{"patterns":[{p}],"name":"New"}}"#)), "fabric");
    assert_eq!(b.pattern(p).fabric, fresh);
    b.run("fabric.replace", &format!(r#"{{"fabric":{fresh},"with":{copy},"delete":true}}"#));
    assert_eq!((b.pattern(p).fabric, b.doc().fabrics.len()), (copy, 2));
    let folder = id(&b.run("fabric.add-folder", r#"{"name":"Summer"}"#), "folder");
    b.run("fabric.set-folder", &format!(r#"{{"fabric":{copy},"folder":{folder}}}"#));
    b.run("fabric.rename-folder", &format!(r#"{{"folder":{folder},"name":"Winter"}}"#));

    // Out to a file and into another garment, pictures, prints and all.
    let text = b
        .run("fabric.file", &format!(r#"{{"fabric":{f}}}"#))
        .get("text")
        .and_then(Json::as_str)
        .unwrap()
        .to_string();
    let mut other = Bench::new();
    let load = |extra: &str| Json::obj().with("text", Json::str(&text)).to_compact().replace('}', extra);
    let at = text.len();
    assert!(at > 100);
    let args = format!("{}}}", Json::obj().with("text", Json::str(&text)).to_compact().trim_end_matches('}'));
    let seen = other.run("fabric.read-file", &args);
    assert_eq!(
        seen.get("fabrics").and_then(Json::as_array).unwrap()[0].get("item").and_then(Json::as_str),
        Some("A-12")
    );
    other.run("fabric.load", &args);
    let d = other.doc();
    assert_eq!((d.fabrics.len(), d.artwork.images.len(), d.artwork.prints.len()), (2, 1, 1));
    assert_eq!((d.fabrics[1].name.as_str(), d.artwork.prints[0].fabric), ("Check", d.fabrics[1].id));
    assert_eq!(d.fabrics[1].look.material.map(Slot::Color), Some(d.artwork.images[0].id));
    // Only how it looks from the front, into another.
    let first = d.fabrics[0].id;
    let only = format!(r#"{},"fabric":{first},"parts":"front"}}"#, args.trim_end_matches('}'));
    other.run("fabric.load", &only);
    let d = other.doc();
    assert!(d.fabrics[0].look == d.fabrics[1].look && d.fabrics[0].info.item.is_empty());
    assert_eq!(d.artwork.images.len(), 1);
    assert!(other
        .fails("fabric.load", &format!(r#"{},"parts":"soul"}}"#, args.trim_end_matches('}')))
        .contains("no part"));
    let _ = load;
    let error = other.fails("project.load", &args);
    assert!(error.contains("list of fabrics"), "{error}");
    assert!(other.fails("fabric.load", r#"{"text":"{}"}"#).contains("not a fabric"));

    b.run("fabric.delete-folder", &format!(r#"{{"folder":{folder}}}"#));
    assert_eq!(b.doc().fabrics[1].folder, None);
    b.run("fabric.reset", &format!(r#"{{"pattern":{p}}}"#));
    let reset = &b.doc().fabrics[1];
    assert_eq!(
        (reset.look, reset.info.item.as_str(), b.doc().artwork.prints.len()),
        (Look::default(), "A-12", 1)
    );
    b.run("fabric.delete", &format!(r#"{{"fabric":{f}}}"#));
    assert!(b.doc().artwork.prints.is_empty());
}

#[test]
fn graphics_are_placed_moved_cropped_and_ordered() {
    let mut b = Bench::new();
    let (p, _) = b.piece(300.0, 400.0);
    let image = add(&mut b, &quarters(), "logo.png");
    let made =
        b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{image},"x":50,"y":20,"width":60}}"#));
    let (g, style) = (id(&made, "graphic"), id(&made, "style"));
    assert!(near(b.doc().artwork.styles[0].material.size, 60.0, 60.0));
    let w = worn(&mut b, p);
    let on = |d: &Decal, x: f32, y: f32| d.place(material::apply(&d.material.onto, v2(x, y)));
    let (at, _) = on(&w.decals[0], 20.5, 49.5).unwrap();
    assert!(at.x < 0.02 && at.y < 0.02, "the top left corner of the picture: {at:?}");
    assert!(on(&w.decals[0], 19.0, 20.0).is_none());

    // From its outline to the piece's: 150 - 80 to the right.
    let m = b.run("graphic.measures", &format!(r#"{{"graphic":{g}}}"#));
    let read = |j: &Json, a: &str, c: &str| j.get(a).unwrap().get(c).and_then(Json::as_f32).unwrap();
    assert!(
        (read(&m, "outline", "right") - 70.0).abs() < 1e-3 && (read(&m, "centre", "up") - 180.0).abs() < 1e-3
    );
    b.run("graphic.measure", &format!(r#"{{"graphic":{g},"left":10,"up":25}}"#));
    assert!(near(b.doc().artwork.graphics[0].at, -110.0, 145.0));

    b.run("graphic.move", &format!(r#"{{"graphics":[{g}],"dx":110,"dy":-145,"turn":90,"scale":2}}"#));
    let now = &b.doc().artwork.graphics[0];
    assert!(near(now.at, 0.0, 0.0) && now.angle == 90.0);
    assert!(near(b.doc().artwork.styles[0].material.size, 120.0, 120.0));
    let w = worn(&mut b, p);
    let (at, _) = on(&w.decals[0], -59.0, -59.0).unwrap();
    assert!(at.x < 0.02 && at.y < 0.02, "turned a quarter, its top left is at the lower left: {at:?}");

    b.run(
        "graphic.crop",
        &format!(r##"{{"graphic":{g},"left":0.5,"right":1.5,"fill":"color","fill_color":"#123456"}}"##),
    );
    let w = worn(&mut b, p);
    let d = &w.decals[0];
    assert!(on(d, 0.0, -30.0).is_none(), "the half cut away");
    assert_eq!((on(d, 0.0, 30.0).map(|x| x.1), on(d, 0.0, 90.0).map(|x| x.1)), (Some(false), Some(true)));
    assert!(b.fails("graphic.crop", &format!(r#"{{"graphic":{g},"left":1.5}}"#)).contains("nothing"));
    b.run("graphic.crop", &format!(r#"{{"graphic":{g},"on":false}}"#));
    assert!(on(&worn(&mut b, p).decals[0], 0.0, -30.0).is_some());
    b.run("graphic.update", &format!(r#"{{"graphic":{g},"tile":"column","angle":0}}"#));
    let w = worn(&mut b, p);
    assert!(on(&w.decals[0], 0.0, 190.0).is_some() && on(&w.decals[0], 100.0, 0.0).is_none());
    b.run("graphic.update", &format!(r#"{{"graphic":{g},"tile":"none","locked":true}}"#));
    assert!(b.fails("graphic.move", &format!(r#"{{"graphics":[{g}],"dx":1}}"#)).contains("locked"));
    assert!(b.fails("graphic.update", &format!(r#"{{"graphic":{g},"x":1}}"#)).contains("locked"));
    b.run("graphic.update", &format!(r#"{{"graphic":{g},"locked":false}}"#));
    b.run(
        "graphic.update-style",
        &format!(r#"{{"style":{style},"locked":true,"field":"Thread","value":"matte"}}"#),
    );
    assert!(b.fails("graphic.update", &format!(r#"{{"graphic":{g},"width":10}}"#)).contains("locked"));
    b.run("graphic.update-style", &format!(r#"{{"style":{style},"locked":false,"original_size":true}}"#));
    assert!((b.doc().artwork.styles[0].material.size.x - 5.419).abs() < 0.01);

    // On the back, read from behind.
    b.run("graphic.update", &format!(r#"{{"graphic":{g},"width":100,"face":"both"}}"#));
    let w = worn(&mut b, p);
    let (front, back) = (on(&w.decals[0], -40.0, 40.0).unwrap().0, on(&w.decals[1], 40.0, 40.0).unwrap().0);
    assert!(w.decals[1].back && front.distance(back) < 1e-3);

    let two = b.run("graphic.duplicate", &format!(r#"{{"graphics":[{g}],"x":30,"y":0,"mirror":true}}"#));
    let h = two.get("graphics").and_then(Json::as_array).unwrap()[0].as_u32().unwrap();
    assert!(b.doc().artwork.graphic(h).unwrap().flip[0]);
    let picked =
        |b: &mut Bench| b.run("graphic.pick", &format!(r#"{{"pattern":{p},"x":10,"y":0}}"#)).to_compact();
    assert_eq!(picked(&mut b), format!(r#"{{"graphics":[{h},{g}]}}"#));
    b.run("graphic.order", &format!(r#"{{"graphic":{h},"to":"bottom"}}"#));
    assert_eq!(picked(&mut b), format!(r#"{{"graphics":[{g},{h}]}}"#));

    let group = id(&b.run("graphic.group", &format!(r#"{{"graphics":[{g},{h}]}}"#)), "group");
    b.run("graphic.move", &format!(r#"{{"graphics":[{g}],"dx":5}}"#));
    assert!(near(b.doc().artwork.graphic(h).unwrap().at, 35.0, 0.0));
    b.run("graphic.move", &format!(r#"{{"graphics":[{g}],"dx":5,"alone":true}}"#));
    assert!(near(b.doc().artwork.graphic(h).unwrap().at, 35.0, 0.0));
    b.run("graphic.update-group", &format!(r#"{{"group":{group},"locked":true}}"#));
    assert!(b
        .fails("graphic.move", &format!(r#"{{"graphics":[{g}],"dx":5,"alone":true}}"#))
        .contains("held"));
    b.run("graphic.ungroup", &format!(r#"{{"group":{group}}}"#));
    assert!(b.doc().artwork.graphics.iter().all(|g| g.group.is_none()));
    b.run("graphic.delete", &format!(r#"{{"graphics":[{h}]}}"#));
    b.run("graphic.delete-style", &format!(r#"{{"style":{style}}}"#));
    assert!(b.doc().artwork.graphics.is_empty());
}

#[test]
fn graphics_follow_their_pieces() {
    let mut b = Bench::new();
    let (p, pp) = b.piece(300.0, 400.0);
    let (q, qp) = b.piece(200.0, 400.0);
    let image = add(&mut b, &quarters(), "logo.png");
    let g = id(
        &b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{image},"x":140,"y":0,"width":100}}"#)),
        "graphic",
    );
    b.run(
        "seam.add",
        &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, pp[1], qp[3]),
    );
    assert!(worn(&mut b, q).decals.is_empty());
    b.run("graphic.update", &format!(r#"{{"graphic":{g},"over_seams":true}}"#));
    let w = worn(&mut b, q);
    // 40 of its 100 stick out; just over the seam the picture goes on where it left off.
    let there = |x: f32, y: f32| w.decals[0].place(material::apply(&w.decals[0].material.onto, v2(x, y)));
    let (at, _) = there(-99.0, 10.0).unwrap();
    assert!((at.x - 0.61).abs() < 1e-3 && (at.y - 0.4).abs() < 1e-3, "{at:?}");
    assert!(there(-55.0, 0.0).is_none());
    assert!(b.fails("graphic.update", &format!(r#"{{"graphic":{g},"tile":"all"}}"#)).contains("over seams"));
    b.run("graphic.update", &format!(r#"{{"graphic":{g},"over_seams":false,"x":60,"angle":20}}"#));

    b.run("pattern.flip", &format!(r#"{{"pattern":{p},"axis":"horizontal"}}"#));
    let now = &b.doc().artwork.graphics[0];
    assert!(near(now.at, -60.0, 0.0) && now.angle == -20.0);
    b.run("pattern.scale", &format!(r#"{{"pattern":{p},"factor":0.5}}"#));
    assert!(near(b.doc().artwork.graphics[0].at, -30.0, 0.0));
    b.run("pattern.duplicate", &format!(r#"{{"pattern":{p},"mirror":true}}"#));
    assert!(near(b.doc().artwork.graphics[1].at, 30.0, 0.0));
    let linked = id(&b.run("pattern.clone-linked", &format!(r#"{{"pattern":{q}}}"#)), "pattern");
    let h =
        id(&b.run("graphic.add", &format!(r#"{{"pattern":{q},"image":{image},"x":40,"y":50}}"#)), "graphic");
    b.run("graphic.to-twin", &format!(r#"{{"graphic":{h}}}"#));
    let copy = b.doc().artwork.graphics.last().unwrap();
    assert!(copy.pattern == linked && near(copy.at, -40.0, 50.0), "{copy:?}");
    b.run("pattern.delete", &format!(r#"{{"pattern":{q}}}"#));
    assert!(b.doc().artwork.graphics.iter().all(|g| g.pattern != q));

    // Cut through it, both parts have it.
    let (r, _) = b.piece(200.0, 200.0);
    b.run("graphic.add", &format!(r#"{{"pattern":{r},"image":{image},"x":0,"y":0,"width":80}}"#));
    b.run("graphic.add", &format!(r#"{{"pattern":{r},"image":{image},"x":60,"y":60,"width":20}}"#));
    let line = id(&b.run("line.add", &format!(r#"{{"pattern":{r},"points":[[5,-100],[5,100]]}}"#)), "line");
    b.run("line.cut", &format!(r#"{{"line":{line}}}"#));
    let half = b.doc().patterns.last().unwrap().id;
    let on = |b: &Bench, id: Id| b.doc().artwork.graphics.iter().filter(|g| g.pattern == id).count();
    assert_eq!(on(&b, r) + on(&b, half), 3);
    assert!(on(&b, r) >= 1 && on(&b, half) >= 1);
}

#[test]
fn the_outline_of_a_motif_becomes_a_shape() {
    let mut b = Bench::new();
    let (p, _) = b.piece(300.0, 300.0);
    // A disc on nothing.
    let disc = file(64, 64, |x, y| {
        let d = (x as f32 - 31.5).hypot(y as f32 - 31.5);
        [200, 30, 30, if d < 24.0 { 255 } else { 0 }]
    });
    let image = add(&mut b, &disc, "disc.png");
    let g = id(
        &b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{image},"x":20,"y":0,"width":128}}"#)),
        "graphic",
    );
    b.run("graphic.trace", &format!(r#"{{"graphic":{g}}}"#));
    let shape = &b.pattern(p).inner[0];
    let area = geom::signed_area(&shape.polyline());
    let round = std::f32::consts::PI * 48.0 * 48.0;
    assert!(shape.closed && (area - round).abs() < round * 0.04, "{area} {round}");
    let (lo, hi) = geom::bounds(&shape.polyline());
    assert!(((lo + hi) * 0.5).distance(v2(20.0, 0.0)) < 1.5 && shape.points.len() < 60);
    let plain = add(&mut b, &file(16, 16, |_, _| [9, 9, 9, 255]), "plain.png");
    let h = id(&b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{plain}}}"#)), "graphic");
    assert!(b.fails("graphic.trace", &format!(r#"{{"graphic":{h}}}"#)).contains("no outline"));
}

#[test]
fn prints_lie_over_the_whole_fabric() {
    let mut b = Bench::new();
    let (p, _) = b.piece(300.0, 400.0);
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "dot.png");
    let print = id(&b.run("print.add", &format!(r#"{{"fabric":{f},"image":{image}}}"#)), "print");
    b.run(
        "print.update",
        &format!(r#"{{"print":{print},"width":20,"space_x":30,"space_y":10,"repeat":"brick","blend":true}}"#),
    );
    let w = worn(&mut b, p);
    let d = &w.decals[0];
    let alpha = |x: f32, y: f32| {
        let q = d.place(material::apply(&d.material.onto, v2(x, y))).unwrap().0;
        d.material.sheets[0].as_ref().unwrap().texture.as_ref().unwrap().sample(q.x, q.y, 0.0)[3]
    };
    // Cells of 50 by 30 in two rows, the lower one moved half a cell; the corner is the piece's origin.
    assert_eq!([alpha(10.0, 50.0), alpha(60.0, 50.0), alpha(35.0, 50.0)], [1.0, 1.0, 0.0]);
    assert_eq!([alpha(10.0, 20.0), alpha(35.0, 20.0), alpha(10.0, 5.0)], [0.0, 1.0, 0.0]);
    let copy = id(&b.run("print.duplicate", &format!(r#"{{"print":{print}}}"#)), "print");
    assert_eq!(b.doc().artwork.prints.len(), 2);
    b.run("print.delete", &format!(r#"{{"print":{copy}}}"#));
    assert!(b.fails("print.update", &format!(r#"{{"print":{copy}}}"#)).contains("print"));
}

/// Mean colour of the middle of the engine's own picture from the front.
fn middle(b: &mut Bench) -> [f32; 3] {
    let (w, h) = (160usize, 200usize);
    let p = b.0.snapshot_pixels("front", w as u32, h as u32, false);
    let mut sum = [0.0; 3];
    for y in h / 2 - 8..h / 2 + 8 {
        for x in w / 2 - 8..w / 2 + 8 {
            (0..3).for_each(|k| sum[k] += f32::from(p[(y * w + x) * 3 + k]) / 256.0);
        }
    }
    sum
}

#[test]
fn the_engines_pictures_show_all_of_it() {
    let mut b = Bench::new();
    b.run("avatar.set", r#"{"visible":false}"#);
    b.run("sim.settings", r#"{"particle_distance":40}"#);
    let (p, _) = b.piece(600.0, 800.0);
    let f = b.doc().fabrics[0].id;
    let plain = middle(&mut b);
    let blue = add(&mut b, &file(4, 4, |_, _| [20, 30, 220, 255]), "blue.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{blue}}}"#));
    let dressed = middle(&mut b);
    assert!(dressed[2] > dressed[0] + 60.0 && plain[2] < plain[0] + 10.0, "{plain:?} {dressed:?}");
    let red = add(&mut b, &file(4, 4, |_, _| [230, 20, 20, 255]), "red.png");
    b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{red},"width":400}}"#));
    let printed = middle(&mut b);
    assert!(printed[0] > printed[2] + 60.0, "{printed:?}");
    // With holes in it the room behind is seen.
    b.run("graphic.delete", &format!(r#"{{"graphics":[{}]}}"#, b.doc().artwork.graphics[0].id));
    let holes = add(&mut b, &file(4, 4, |_, _| [0, 0, 0, 255]), "none.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"slot":"opacity","image":{holes}}}"#));
    let gone = middle(&mut b);
    assert!((gone[0] - gone[2]).abs() < 2.0 && gone[0] > 190.0, "{gone:?}");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"slot":"opacity"}}"#));
}

#[test]
fn no_two_kinds_of_material_look_alike() {
    let mut b = Bench::new();
    b.run("avatar.set", r#"{"visible":false}"#);
    b.run("sim.settings", r#"{"particle_distance":8}"#);
    let (p, _) = b.piece(60.0, 80.0);
    // Bent round, so that it turns to the light in every way.
    b.run("pattern.place", &format!(r#"{{"pattern":{p},"radius":22}}"#));
    let f = b.doc().fabrics[0].id;
    b.run(
        "fabric.update",
        &format!(r##"{{"fabric":{f},"color":"#805040","weave":"smooth","roughness":0.35}}"##),
    );
    let mut looks: Vec<(&str, Vec<u8>)> = Vec::new();
    for kind in Kind::KEYS {
        b.run("fabric.set-material", &format!(r#"{{"fabric":{f},"kind":"{kind}"}}"#));
        looks.push((kind, b.0.snapshot_pixels("front", 160, 200, false)));
    }
    for (i, (kind, c)) in looks.iter().enumerate() {
        for (other, d) in &looks[..i] {
            let far = c.iter().zip(d).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / c.len() as f32;
            // Denim is matte until it is washed.
            assert!(far > 0.5 || (*kind == "denim" && *other == "matte"), "{kind} looks like {other}: {far}");
        }
    }
}

#[test]
fn what_is_drawn_comes_with_the_sheets_it_names() {
    let mut b = Bench::new();
    let (p, _) = b.piece(100.0, 100.0);
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "q.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{image}}}"#));
    let d = b.run("fabric.drawing", "{}");
    let piece = &d.get("pieces").and_then(Json::as_array).unwrap()[0];
    let key = piece.get("sides").unwrap().as_array().unwrap()[0].get("color").and_then(Json::as_str).unwrap();
    let sheet: Pixels = b.0.sheet(key).unwrap();
    assert_eq!((sheet.width, sheet.at(2, 2), sheet.at(30, 30)), (32, [255, 0, 0, 255], [255; 4]));
    assert!(b.0.sheet("nothing").is_none());
    assert_eq!(piece.get("decals").and_then(Json::as_array).map(<[Json]>::len), Some(1));
}

#[test]
fn other_programs_get_the_pictures_too() {
    let mut b = Bench::new();
    b.run("avatar.set", r#"{"visible":false}"#);
    b.run("sim.settings", r#"{"particle_distance":40}"#);
    let (p, _) = b.piece(300.0, 400.0);
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "q.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"width":100}}"#));
    b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{image},"x":140,"width":100}}"#));
    let glb = b.run("export.model", r#"{"format":"glb"}"#);
    let bytes = cc_core::base64::decode(glb.get("data").and_then(Json::as_str).unwrap()).unwrap();
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let root = Json::parse(std::str::from_utf8(&bytes[20..20 + length]).unwrap()).unwrap();
    let count = |key: &str| root.get(key).and_then(Json::as_array).map_or(0, <[Json]>::len);
    // One picture for both, and the graphic as a sheet of its own.
    assert_eq!((count("meshes"), count("images"), count("textures"), count("materials")), (2, 1, 1, 2));
    let own = &root.get("materials").unwrap().as_array().unwrap()[0];
    assert!(own.get("pbrMetallicRoughness").unwrap().get("baseColorTexture").is_some());
    // The OBJ: places on the picture by the size of the repeat, the graphic cut where the piece ends.
    let set = b.run("export.obj-set", "{}");
    let files = set.get("files").and_then(Json::as_array).unwrap();
    let text = |k: usize| {
        let data = cc_core::base64::decode(files[k].get("data").and_then(Json::as_str).unwrap()).unwrap();
        String::from_utf8_lossy(&data).to_string()
    };
    assert_eq!(files.len(), 3);
    let (obj, mtl) = (text(0), text(1));
    assert!(mtl.contains("map_Kd picture1.png") && obj.contains("usemtl m2"));
    let sheet = obj.split("\no ").last().unwrap();
    let xs: Vec<f32> = sheet
        .lines()
        .filter_map(|l| l.strip_prefix("v "))
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    let (lo, hi) = xs.iter().fold((f32::MAX, f32::MIN), |m, x| (m.0.min(*x), m.1.max(*x)));
    assert!((lo - 90.0).abs() < 0.5 && (hi - 150.0).abs() < 0.5, "{lo} {hi}");
    let repack = b.run("export.repackshot", r#"{"avatar":false}"#);
    let repack = Json::parse(repack.get("text").and_then(Json::as_str).unwrap()).unwrap();
    assert_eq!(repack.get("images").and_then(Json::as_array).map(<[Json]>::len), Some(1));
}

#[test]
fn a_fabric_goes_to_gltf_and_back() {
    let mut b = Bench::new();
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "q.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("fabric.generate-maps", &format!(r#"{{"fabric":{f}}}"#));
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"width":64}}"#));
    b.run("fabric.update", &format!(r##"{{"fabric":{f},"name":"Check","weight":321,"bend_warp":77}}"##));
    let out = b.run("fabric.export-gltf", &format!(r#"{{"fabric":{f}}}"#));
    let data = out.get("data").and_then(Json::as_str).unwrap();
    let mut other = Bench::new();
    other.run("fabric.import-gltf", &format!(r#"{{"data":"{data}"}}"#));
    let g = other.doc().fabrics.last().unwrap();
    assert_eq!((g.name.as_str(), g.weight, g.bend_warp, g.color), ("Check", 321.0, 77.0, [1.0; 3]));
    let m = g.look.material;
    assert!(
        m.map(Slot::Color).is_some() && m.map(Slot::Normal).is_some() && m.map(Slot::Roughness).is_some()
    );
    assert!(near(m.size, 64.0, 64.0), "{:?}", m.size);
    for bad in ["", "AAAA", "eyJhIjoxfQ=="] {
        assert!(other.fails("fabric.import-gltf", &format!(r#"{{"data":"{bad}"}}"#)).contains("glTF"));
    }
}

#[test]
fn the_sheet_for_textures_is_laid_packed_and_baked() {
    let mut b = Bench::new();
    let (p, _) = b.piece(400.0, 400.0);
    let (q, _) = b.piece(200.0, 300.0);
    b.run("sim.settings", r#"{"particle_distance":40}"#);
    let outline = |b: &mut Bench, k: usize| -> Vec<Vec2> {
        let l = b.run("uv.layout", "{}");
        let line = l.get("pieces").unwrap().as_array().unwrap()[k]
            .get("outline")
            .unwrap()
            .as_array()
            .unwrap()
            .to_vec();
        line.chunks(2).map(|c| v2(c[0].as_f32().unwrap(), c[1].as_f32().unwrap())).collect()
    };
    let overlapping =
        |b: &mut Bench| b.run("uv.layout", "{}").get("overlapping").unwrap().as_array().unwrap().len();
    // As on the table: both inside the first tile, in proportion.
    let (lo, hi) = geom::bounds(&[outline(&mut b, 0), outline(&mut b, 1)].concat());
    assert!(lo.x >= 0.0 && lo.y >= 0.0 && hi.x <= 1.0 && hi.y <= 1.0 && hi.x - lo.x > 0.97);
    assert_eq!(overlapping(&mut b), 0);
    let before = outline(&mut b, 1);
    b.run("uv.move", &format!(r#"{{"patterns":[{q}],"du":-0.5}}"#));
    let moved = outline(&mut b, 1);
    assert!((before[0].x - moved[0].x - 0.5).abs() < 1e-5);
    assert_eq!(overlapping(&mut b), 2);
    b.run("uv.fit", r#"{"margin":0.1}"#);
    let (lo, hi) = geom::bounds(&[outline(&mut b, 0), outline(&mut b, 1)].concat());
    assert!((lo.x.min(lo.y) - 0.1).abs() < 1e-4 && (hi.x.max(hi.y) - 0.9).abs() < 1e-4, "{lo:?} {hi:?}");
    let filled =
        b.run("uv.pack", r#"{"padding":0.01,"fidelity":4}"#).get("filled").and_then(Json::as_f32).unwrap();
    assert!(filled > 0.5 && overlapping(&mut b) == 0, "{filled}");
    let (a, c) = (outline(&mut b, 0), outline(&mut b, 1));
    let ratio = geom::signed_area(&a) / geom::signed_area(&c);
    assert!((ratio - 16.0 / 6.0).abs() < 0.01, "{ratio}");
    let (lo, hi) = geom::bounds(&[a, c].concat());
    assert!(lo.x > 0.005 && lo.y > 0.005 && hi.x < 0.995 && hi.y < 0.995);
    let even = b.run("uv.pack", r#"{"keep_scale":false,"thorough":true,"tile_u":1}"#);
    assert!(even.get("filled").and_then(Json::as_f32).unwrap() > 0.5);
    let (a, c) = (outline(&mut b, 0), outline(&mut b, 1));
    assert!((geom::signed_area(&a) / geom::signed_area(&c) - 1.0).abs() < 0.01 && geom::bounds(&a).0.x > 1.0);
    b.run("uv.reset", "{}");
    assert!(b.doc().artwork.uv.is_empty());
    b.run("uv.area", r#"{"left":-200,"bottom":-200,"size":800}"#);
    assert!(b.fails("uv.area", r#"{"size":5}"#).contains("size"));

    // Baked: the piece in the colours of its picture, the graphic over it, nothing elsewhere.
    let f = b.doc().fabrics[0].id;
    let blue = add(&mut b, &file(4, 4, |_, _| [0, 0, 255, 255]), "blue.png");
    let red = add(&mut b, &file(4, 4, |_, _| [255, 0, 0, 255]), "red.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{blue}}}"#));
    b.run("graphic.add", &format!(r#"{{"pattern":{p},"image":{red},"width":100}}"#));
    b.run("fabric.update", &format!(r#"{{"fabric":{f},"roughness":0.5}}"#));
    let files = b.run("uv.bake", r#"{"maps":"color,roughness","size":128,"fill":2}"#);
    let files = files.get("files").and_then(Json::as_array).unwrap().to_vec();
    let read = |k: usize| {
        let data = cc_core::base64::decode(files[k].get("data").and_then(Json::as_str).unwrap()).unwrap();
        cc_core::image::decode(&data).unwrap().pixels
    };
    let (color, rough) = (read(0), read(1));
    let at = b.pattern(p).position;
    let spot = |q: Vec2| {
        let u = (at + q + v2(200.0, 200.0)) * (1.0 / 800.0);
        ((u.x * 128.0) as i32, ((1.0 - u.y) * 128.0) as i32)
    };
    let seen = |p: &Pixels, q: Vec2| p.at(spot(q).0, spot(q).1);
    assert_eq!(
        (seen(&color, v2(0.0, 0.0)), seen(&color, v2(150.0, 150.0))),
        ([255, 0, 0, 255], [0, 0, 255, 255])
    );
    assert_eq!((seen(&rough, v2(150.0, 0.0))[0], seen(&color, v2(0.0, 300.0))[3]), (128, 0));
    assert!(b.fails("uv.bake", r#"{"maps":"soul"}"#).contains("cannot be baked"));
    let lines = b.run("uv.snapshot", r##"{"size":256,"color":"#ff0000"}"##);
    let data = lines.get("files").unwrap().as_array().unwrap()[0]
        .get("data")
        .and_then(Json::as_str)
        .unwrap()
        .to_string();
    let lines = cc_core::image::decode(&cc_core::base64::decode(&data).unwrap()).unwrap().pixels;
    let drawn = lines.rgba.chunks_exact(4).filter(|c| c[3] > 128).count();
    assert!(drawn > 500 && drawn < 256 * 256 / 3, "{drawn}");
    // The whole garment with one set of pictures.
    let set = b.run("export.obj-set", r#"{"one_sheet":true,"size":256}"#);
    let names: Vec<&str> = set
        .get("files")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f.get("name")?.as_str())
        .collect();
    assert_eq!(
        names,
        ["garment.obj", "garment.mtl", "garment_color.png", "garment_surface.png", "garment_normal.png"]
    );
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"mapping":"unified","repeat_u":0.5}}"#));
    assert_eq!(b.doc().production.roll(f).repeat, Vec2::ZERO);
}

/// The colour of a pixel of `fabric.roll-picture`, counted from the top left.
fn roll_pixel(out: &Json, i: u32, j: u32) -> [u8; 3] {
    let png = cc_core::base64::decode(out.get("data").and_then(Json::as_str).unwrap()).unwrap();
    let p = cc_core::image::decode(&png).unwrap().pixels;
    let c = p.at(i as i32, j as i32);
    [c[0], c[1], c[2]]
}

#[test]
fn the_roll_shows_the_design_and_its_prints_repeating() {
    let mut b = Bench::new();
    b.piece(300.0, 400.0);
    let f = b.doc().fabrics[0].id;
    let image = add(&mut b, &quarters(), "q.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"width":80}}"#));
    let ask = |b: &mut Bench, more: &str| {
        b.run("fabric.roll-picture", &format!(r#"{{"fabric":{f},"width":160,"length":160,"size":16{more}}}"#))
    };
    let out = ask(&mut b, "");
    // Ten millimetres a pixel; the bottom row is the near end of the roll, where a repeat starts.
    assert_eq!((num(&out, "width"), num(&out, "height")), (16.0, 16.0));
    let mm = out.get("mmPerPixel").and_then(Json::as_array).unwrap()[0].as_f32();
    assert_eq!(mm, Some(10.0));
    // (25, 5) is blue, (65, 5) white, (25, 45) red, (65, 45) green, and again 80 mm further each way.
    assert_eq!([roll_pixel(&out, 2, 15), roll_pixel(&out, 6, 15)], [[0, 0, 255], [255; 3]]);
    assert_eq!([roll_pixel(&out, 2, 11), roll_pixel(&out, 6, 11)], [[255, 0, 0], [0, 255, 0]]);
    assert_eq!([roll_pixel(&out, 10, 7), roll_pixel(&out, 14, 3)], [[0, 0, 255], [0, 255, 0]]);
    // From further along the roll the same: 80 mm on, the rectangle starts where it did.
    let on = ask(&mut b, r#","x":80,"y":-80"#);
    assert_eq!(on.get("data"), out.get("data"));
    // A colour over a picture tints it.
    b.run("fabric.update", &format!(r##"{{"fabric":{f},"color":"#808080"}}"##));
    assert_eq!(roll_pixel(&ask(&mut b, ""), 6, 15), [128; 3]);
    b.run("fabric.update", &format!(r##"{{"fabric":{f},"color":"#ffffff"}}"##));

    // A print of black squares 20 mm wide, 60 mm apart: the roll repeats every 240 mm, which is both.
    let ink = add(&mut b, &file(4, 4, |_, _| [0, 0, 0, 255]), "ink.png");
    let print = id(&b.run("print.add", &format!(r#"{{"fabric":{f},"image":{ink}}}"#)), "print");
    b.run(
        "print.update",
        &format!(
            r#"{{"print":{print},"width":20,"height":20,"keep_ratio":false,"space_x":40,"space_y":40}}"#
        ),
    );
    assert_eq!(b.doc().production.roll(f).repeat, v2(240.0, 240.0));
    let design = b.run("fabric.design", &format!(r#"{{"fabric":{f}}}"#));
    assert_eq!(design.get("ownRepeat"), Some(&Json::Arr(vec![240.0.into(), 240.0.into()])));
    // The square lies in the top left of each cell of 60: from 0 to 20 across and 40 to 60 along.
    let out =
        b.run("fabric.roll-picture", &format!(r#"{{"fabric":{f},"width":120,"length":120,"size":24}}"#));
    let dark = |c: [u8; 3]| c.iter().all(|&v| v < 30);
    // Five millimetres a pixel: (12.5, 52.5) and (72.5, 112.5) are under squares, (32.5, 52.5) is not.
    assert!(dark(roll_pixel(&out, 2, 13)) && dark(roll_pixel(&out, 14, 1)), "{:?}", roll_pixel(&out, 2, 13));
    assert_eq!(roll_pixel(&out, 6, 13), [255, 0, 0]);
    assert_eq!(roll_pixel(&out, 2, 21), [0, 0, 255]);
    // A print that is turned so that it never repeats leaves the roll to the picture of the face.
    b.run("print.update", &format!(r#"{{"print":{print},"angle":17}}"#));
    assert_eq!(b.doc().production.roll(f).repeat, v2(80.0, 80.0));
    b.run("print.delete", &format!(r#"{{"print":{print}}}"#));
    assert_eq!(b.doc().production.roll(f).repeat, v2(80.0, 80.0));

    // Refused: no size, or too many pixels.
    assert!(b.fails("fabric.roll-picture", &format!(r#"{{"fabric":{f},"width":100}}"#)).contains("length"));
    let huge = format!(r#"{{"fabric":{f},"width":100000,"length":100000,"size":8192}}"#);
    assert!(b.fails("fabric.roll-picture", &huge).contains("too large"));
    // A plain fabric is its colour.
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f}}}"#));
    b.run("fabric.update", &format!(r##"{{"fabric":{f},"color":"#336699"}}"##));
    assert_eq!(roll_pixel(&ask(&mut b, ""), 3, 3), [0x33, 0x66, 0x99]);
}

#[test]
fn buckling_is_set_kept_in_the_file_and_left_to_the_threads_on_the_bias() {
    let mut b = Bench::new();
    let f = b.doc().fabrics[0].id;
    // As a fabric starts: folds never give way.
    assert_eq!(b.doc().fabrics[0].buckle_ratio, 0.0);
    b.run(
        "fabric.update",
        &format!(r#"{{"fabric":{f},"buckle_ratio":80,"buckle_ratio_bias":30,"buckle_weft":10,"buckle_warp":20,"buckle_bias":15}}"#),
    );
    let fab = &b.doc().fabrics[0];
    assert_eq!(
        (fab.buckle_ratio, fab.buckle_ratio_bias, fab.buckle_weft, fab.buckle_warp, fab.buckle_bias),
        (80.0, Some(30.0), 10.0, 20.0, Some(15.0))
    );
    // In the file a fabric is written in, and read back the same (`run` reads every project back).
    let file = b.run("fabric.file", &format!(r#"{{"fabric":{f}}}"#));
    assert!(file.get("text").and_then(Json::as_str).unwrap().contains("buckleRatioBias"));
    b.run("fabric.update", &format!(r#"{{"fabric":{f},"buckle_bias_from_threads":true}}"#));
    assert_eq!((b.doc().fabrics[0].buckle_ratio_bias, b.doc().fabrics[0].buckle_bias), (None, None));
    assert!(b
        .fails("fabric.update", &format!(r#"{{"fabric":{f},"buckle_ratio":120}}"#))
        .contains("buckle_ratio"));
}

#[test]
fn a_graphic_goes_just_above_another_of_its_piece() {
    let mut b = Bench::new();
    let (p, _) = b.piece(300.0, 400.0);
    let (q, _) = b.piece(200.0, 200.0);
    let image = add(&mut b, &quarters(), "q.png");
    let put = |b: &mut Bench, on: Id| {
        id(&b.run("graphic.add", &format!(r#"{{"pattern":{on},"image":{image}}}"#)), "graphic")
    };
    let (g1, g2, g3, other) = (put(&mut b, p), put(&mut b, p), put(&mut b, p), put(&mut b, q));
    let order = |b: &Bench| b.doc().artwork.graphics.iter().map(|g| g.id).collect::<Vec<_>>();
    // From the lowest: the third over the first, then the first over the second.
    b.run("graphic.order", &format!(r#"{{"graphic":{g3},"over":{g1}}}"#));
    assert_eq!(order(&b), [g1, g3, g2, other]);
    b.run("graphic.order", &format!(r#"{{"graphic":{g1},"over":{g2}}}"#));
    assert_eq!(order(&b), [g3, g2, g1, other]);
    assert!(b
        .fails("graphic.order", &format!(r#"{{"graphic":{g1},"over":{other}}}"#))
        .contains("same piece"));
}

#[test]
fn a_denim_wash_is_laid_as_its_blend_says() {
    let mut b = Bench::new();
    let (p, _) = b.piece(300.0, 400.0);
    let f = b.doc().fabrics[0].id;
    let indigo = file(16, 16, |_, _| [40, 60, 120, 255]);
    let image = add(&mut b, &indigo, "indigo.png");
    b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image}}}"#));
    b.run("fabric.set-material", &format!(r#"{{"fabric":{f},"kind":"denim","wash":"bleach","cycle":1}}"#));
    // The mean of the colour picture over the piece.
    let mean = |b: &mut Bench| {
        let mut sum = [0u32; 3];
        for i in 0..8 {
            for j in 0..8 {
                let c = seen(b, p, v2(20.0 + 30.0 * i as f32, 20.0 + 40.0 * j as f32));
                (0..3).for_each(|k| sum[k] += u32::from(c[k]));
            }
        }
        sum.map(|s| s / 64)
    };
    let normal = mean(&mut b);
    b.run("fabric.set-material", &format!(r#"{{"fabric":{f},"wash_blend":"overlay"}}"#));
    assert_eq!(b.doc().fabrics[0].look.material.wash_blend, cc_core::material::WashBlend::Overlay);
    let overlay = mean(&mut b);
    b.run("fabric.set-material", &format!(r#"{{"fabric":{f},"wash_blend":"screen"}}"#));
    let screen = mean(&mut b);
    // Bleached, plain blending takes the yarn nearly white; overlay keeps more of its blue under the wash,
    // screen only lightens it.
    assert!(
        normal[0] > 150 && overlay[0] < normal[0] && screen[2] >= 120,
        "{normal:?} {overlay:?} {screen:?}"
    );
    assert!(overlay != screen && screen != normal);
    assert!(b
        .fails("fabric.set-material", &format!(r#"{{"fabric":{f},"wash_blend":"glow"}}"#))
        .contains("wash_blend"));
}
