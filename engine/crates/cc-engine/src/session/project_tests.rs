//! Files, blocks, the library, scripts and what is kept between garments, with real values.

use super::*;
use cc_core::gather::With;

fn run(s: &mut Session, id: &str, args: Json) -> Json {
    s.execute(id, &args).unwrap_or_else(|e| panic!("{id} {}: {e}", args.to_compact()))
}

/// A refusal leaves the garment and its history as they were.
fn fails(s: &mut Session, id: &str, args: Json) -> String {
    let (text, undo) = (s.project_text(), s.undo.len());
    let e = s.execute(id, &args).expect_err(id);
    assert_eq!((s.project_text() == text, s.undo.len()), (true, undo), "{id}");
    e.message
}

fn args(text: &str) -> Json {
    Json::parse(text).unwrap()
}

fn text_of(j: &Json) -> String {
    j.get("text").and_then(Json::as_str).unwrap().to_string()
}

fn with_text(text: &str) -> Json {
    Json::obj().with("text", Json::str(text))
}

fn ids(j: &Json, key: &str) -> Vec<Id> {
    j.get(key).and_then(Json::as_array).unwrap().iter().filter_map(Json::as_u32).collect()
}

fn id(j: &Json, key: &str) -> Id {
    j.get(key).and_then(Json::as_u32).unwrap_or_else(|| panic!("no {key} in {}", j.to_compact()))
}

fn shirt() -> Session {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "sim.settings", args(r#"{"particle_distance":30}"#));
    run(&mut s, "block.add", args(r#"{"block":"t-shirt"}"#));
    s
}

/// Lengths of every seam, in order of size: what a garment is sewn like, whatever its ids.
fn sewn(doc: &Document) -> Vec<i32> {
    let mut all: Vec<i32> = doc
        .seams
        .iter()
        .flat_map(|s| {
            let (a, b) = doc.seam_lengths(s);
            [a.round() as i32, b.round() as i32]
        })
        .collect();
    all.sort_unstable();
    all
}

fn survives(s: &Session) {
    let text = s.project_text();
    let mut back = Session::new();
    back.load(&text).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.doc, s.doc);
    // The cloth is kept in millimetres and simulated in metres: read and written again, where it hangs
    // may move by the last bit of a number, and by nothing more.
    let again = back.project_text();
    let (_, was) = cc_core::project::read_with(&text).unwrap();
    let (_, now) = cc_core::project::read_with(&again).unwrap();
    match (was, now) {
        (Some(a), Some(b)) => {
            assert_eq!(
                (a.triangles, a.checksum, a.positions.len()),
                (b.triangles, b.checksum, b.positions.len())
            );
            assert!(a.positions.iter().zip(&b.positions).all(|(p, q)| p.distance(*q) < 1e-3));
            let still = |t: &str| {
                t.split('\n').filter(|l| !l.contains("\"positions\"")).collect::<Vec<_>>().join("\n")
            };
            assert_eq!(still(&again), still(&text));
        }
        (None, None) => assert_eq!(again, text),
        _ => panic!("the drape was lost or appeared"),
    }
}

#[test]
fn the_sheet_is_written_ordered_saved_and_taken_to_another_garment() {
    let mut s = Session::new();
    assert_eq!(s.doc.more.rows.len(), 6);
    run(&mut s, "sheet.update", args(r#"{"row":1,"text":"LM-01"}"#));
    let made = run(&mut s, "sheet.add", args(r#"{"category":"price","text":"40\n50"}"#));
    assert_eq!(made.get("row").and_then(Json::as_u32), Some(7));
    run(&mut s, "sheet.move", args(r#"{"row":7,"to":1}"#));
    assert_eq!((s.doc.more.rows[0].text.as_str(), s.doc.more.rows[1].text.as_str()), ("40\n50", "LM-01"));
    run(&mut s, "sheet.delete", args(r#"{"row":4}"#));
    run(&mut s, "sheet.show", Json::obj());
    survives(&s);
    let file = text_of(&run(&mut s, "sheet.save", Json::obj()));
    fails(&mut s, "sheet.delete", args(r#"{"row":9}"#));
    fails(&mut s, "sheet.open", with_text("{}"));
    let mut other = Session::new();
    run(&mut other, "sheet.open", with_text(&file));
    assert_eq!(other.doc.more.rows, s.doc.more.rows);
    run(&mut other, "edit.undo", Json::Null);
    assert_eq!(other.doc.more.rows.len(), 6);
}

#[test]
fn states_bring_back_the_garment_and_how_it_hung() {
    let mut s = shirt();
    run(&mut s, "sim.step", args(r#"{"frames":30}"#));
    let hung = s.cloth.as_ref().unwrap().positions_mm();
    let first = id(&run(&mut s, "state.keep", args(r#"{"name":"Long"}"#)), "state");
    let before = s.doc.patterns.clone();
    let piece = s.doc.patterns[0].id;
    run(&mut s, "pattern.scale", Json::obj().with("pattern", piece.into()).with("fy", Json::num(0.8)));
    let second = id(&run(&mut s, "state.keep", Json::obj()), "state");
    let shorter = s.doc.patterns.clone();
    survives(&s);
    run(&mut s, "state.open", Json::obj().with("state", first.into()));
    assert_eq!(s.doc.patterns, before);
    // Kept in millimetres and simulated in metres: the same place to a hair's breadth.
    let now = s.cloth.as_ref().unwrap().positions_mm();
    assert!(now.len() == hung.len() && now.iter().zip(&hung).all(|(p, q)| p.distance(*q) < 1e-3));
    assert_eq!(s.doc.more.states.len(), 2, "the states stay");
    assert!(s.is_dirty());
    run(&mut s, "state.open", Json::obj().with("state", second.into()));
    assert_eq!(s.doc.patterns, shorter);
    run(&mut s, "edit.undo", Json::Null);
    assert_eq!(s.doc.patterns, before);
    let list = run(&mut s, "state.list", Json::Null);
    let picture =
        list.get("states").unwrap().as_array().unwrap()[0].get("picture").unwrap().as_str().unwrap();
    assert!(cc_core::base64::decode(picture).unwrap().starts_with(b"\x89PNG"));
    run(&mut s, "state.rename", Json::obj().with("state", first.into()).with("name", Json::str("One")));
    run(&mut s, "state.delete", Json::obj().with("state", second.into()));
    assert_eq!(s.doc.more.states.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["One"]);
    fails(&mut s, "state.open", Json::obj().with("state", second.into()));
    // The state of the interface stays light.
    assert!(!s.state().to_compact().contains("positions"));
}

#[test]
fn the_history_is_listed_and_walked() {
    let mut s = Session::new();
    for k in 1..=4 {
        run(&mut s, "pattern.add-rectangle", args(&format!(r#"{{"width":{k}00,"height":100}}"#)));
    }
    run(&mut s, "history.go", args(r#"{"steps":-3}"#));
    assert_eq!(s.doc.patterns.len(), 1);
    let list = run(&mut s, "history.list", Json::Null);
    let steps: Vec<i64> = list
        .get("steps")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x.get("steps")?.as_i64())
        .collect();
    assert_eq!(steps, [0, 1, 2, 3]);
    run(&mut s, "history.go", args(r#"{"steps":2}"#));
    assert_eq!(s.doc.patterns.len(), 3);
    fails(&mut s, "history.go", args(r#"{"steps":-9}"#));
}

#[test]
fn a_garment_goes_whole_into_another_with_all_that_hangs_from_it() {
    let mut s = shirt();
    let (a, b) = (s.doc.patterns[0].clone(), s.doc.patterns[1].clone());
    let edge = |p: &Pattern| Json::obj().with("pattern", p.id.into()).with("point", p.points[0].id.into());
    run(
        &mut s,
        "button.add",
        Json::obj().with("pattern", a.id.into()).with("x", Json::num(0.0)).with("y", Json::num(20.0)),
    );
    run(&mut s, "button-style.update", args(r#"{"style":0,"width":22}"#));
    run(&mut s, "topstitch.add", edge(&a));
    run(&mut s, "elastic.set", edge(&b).with("ratio", Json::num(0.7)));
    run(
        &mut s,
        "pin.add",
        Json::obj().with("pattern", b.id.into()).with("x", Json::num(0.0)).with("y", Json::num(0.0)),
    );
    run(&mut s, "note.add", Json::obj().with("pattern", a.id.into()).with("text", Json::str("cut 1")));
    run(&mut s, "notch.add", edge(&a).with("at", Json::num(0.5)));
    run(&mut s, "fabric.add", args(r#"{"preset":"denim"}"#));
    let denim = s.doc.fabrics[1].id;
    run(&mut s, "pattern.set-fabric", Json::obj().with("pattern", b.id.into()).with("fabric", denim.into()));
    run(&mut s, "module.from-garment", Json::obj());
    let file = s.project_text();

    let mut other = Session::new();
    run(&mut other, "pattern.add-rectangle", args(r#"{"width":100,"height":100,"x":500,"y":0}"#));
    let there = other.doc.patterns[0].id;
    run(
        &mut other,
        "button.add",
        Json::obj().with("pattern", there.into()).with("x", Json::num(0.0)).with("y", Json::num(0.0)),
    );
    let made = run(&mut other, "garment.add", with_text(&file).with("dz", Json::num(300.0)));
    assert_eq!(ids(&made, "patterns").len(), s.doc.patterns.len());
    survives(&other);
    assert_eq!(sewn(&other.doc), sewn(&s.doc));
    let of = |d: &Document| {
        let t = &d.trims;
        (
            d.pins.len(),
            d.elastics.len(),
            t.stitches.len(),
            d.more.modular.joins.len(),
            d.more.modular.seams.len(),
        )
    };
    assert_eq!(of(&other.doc), of(&s.doc));
    // The same cotton is not there twice; the denim has come.
    assert_eq!(other.doc.fabrics.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Cotton", "Denim"]);
    // Its button had a default of another width: it keeps it, and the one there keeps its own.
    let widths: Vec<f32> =
        other.doc.trims.fasteners.iter().map(|f| other.doc.trims.button_style(f.style).width).collect();
    assert_eq!(widths, [15.0, 22.0]);
    let p = &other.doc.patterns[1];
    assert_eq!((p.cutting.notes[0].text.as_str(), p.cutting.notches.len()), ("cut 1", 1));
    assert_eq!(p.placement.origin.z, a.placement.origin.z + 300.0);
    let left = p.outline().iter().map(|q| p.to_table(*q).x).fold(f32::MAX, f32::min);
    assert!(left > 550.0, "beside what was there: {left}");
    run(&mut other, "edit.undo", Json::Null);
    assert_eq!((other.doc.patterns.len(), other.doc.fabrics.len()), (1, 1));
    fails(&mut other, "garment.add", with_text("{}"));
    fails(&mut other, "garment.add", with_text(&file).with("patterns", vec![Json::from(9999u32)].into()));

    // Part of it: two pieces, with the seams between them and no others.
    let made =
        run(&mut s, "garment.part", Json::obj().with("patterns", vec![a.id.into(), b.id.into()].into()));
    let part = cc_core::project::read(&text_of(&made)).unwrap();
    let both = |x: &cc_core::doc::Seam| [x.a, x.b].iter().all(|e| [a.id, b.id].contains(&e.pattern));
    assert_eq!(part.patterns.len(), 2);
    assert_eq!(part.seams.len(), s.doc.seams.iter().filter(|x| both(x)).count());
    assert!(!part.seams.is_empty());
    let bare = s.doc.part(&[a.id], &[], With { sewing: false, pins: false, trims: false, blocks: false });
    assert_eq!((bare.seams.len(), bare.trims.fasteners.len(), bare.fabrics.len()), (0, 0, 1));
    let look = run(&mut s, "garment.look", with_text(&file));
    assert_eq!(look.get("trims").and_then(Json::as_u32), Some(2));
    fails(&mut s, "garment.part", Json::obj());
}

#[test]
fn a_structure_is_sewn_again_as_the_garment_was() {
    for block in ["t-shirt", "skirt", "dress", "trousers"] {
        let mut s = Session::new();
        s.body_cell = 20.0;
        run(&mut s, "block.add", Json::obj().with("block", Json::str(block)));
        let (before, own) = (sewn(&s.doc), s.project_text());
        let made = run(&mut s, "module.from-garment", Json::obj());
        assert_eq!(made.get("joins").and_then(Json::as_u32).unwrap() as usize, s.doc.seams.len(), "{block}");
        let done = run(&mut s, "module.sew", Json::obj());
        assert_eq!(done.get("open").and_then(Json::as_u32), Some(0), "{block}");
        assert_eq!(sewn(&s.doc), before, "{block}");
        // Seams join the same points as before: the cloth comes together the same way.
        let gap = |garment: &str| {
            let mut s = Session::new();
            s.body_cell = 20.0;
            s.load(garment).unwrap();
            run(&mut s, "sim.settings", args(r#"{"particle_distance":35}"#));
            run(&mut s, "sim.step", args(r#"{"frames":60}"#));
            s.cloth.as_ref().unwrap().seam_gap().0
        };
        let (then, now) = (gap(&own), gap(&s.project_text()));
        assert!((then - now).abs() < 2.0, "{block}: {then} {now}");
        survives(&s);
    }
}

#[test]
fn a_template_takes_pieces_and_another_block_takes_their_place() {
    let mut s = shirt();
    let pieces: Vec<Id> = s.doc.patterns.iter().map(|p| p.id).collect();
    let whole = sewn(&s.doc);
    // The shirt without seams, put piece by piece into the empty structure.
    s.doc.seams.clear();
    let made = run(&mut s, "module.template", args(r#"{"block":"t-shirt"}"#));
    let boxes = ids(&made, "boxes");
    assert_eq!(boxes.len(), pieces.len());
    for (b, p) in boxes.iter().zip(&pieces) {
        let tied = run(
            &mut s,
            "module.place",
            Json::obj().with("box", (*b).into()).with("patterns", vec![(*p).into()].into()),
        );
        assert!(tied.get("tied").and_then(Json::as_u32).unwrap() > 2, "{}", tied.to_compact());
    }
    run(&mut s, "module.sew", Json::obj());
    assert_eq!(sewn(&s.doc), whole);
    survives(&s);

    // A sleeve saved as a block, shortened, goes back in place of the one there.
    let sleeve =
        s.doc.more.modular.boxes.iter().find(|b| cc_core::more::KINDS[b.kind] == "sleeve").unwrap().clone();
    let file = text_of(&run(&mut s, "module.save", Json::obj().with("box", sleeve.id.into())));
    let alone = cc_core::project::read(&file).unwrap();
    assert_eq!((alone.patterns.len(), alone.more.modular.boxes.len()), (1, 1));
    let area = s.doc.pattern(sleeve.patterns[0]).unwrap().area();
    run(
        &mut s,
        "pattern.scale",
        Json::obj().with("pattern", sleeve.patterns[0].into()).with("fy", Json::num(0.5)),
    );
    let put = run(&mut s, "module.put", with_text(&file));
    let new = ids(&put, "patterns")[0];
    assert_ne!(new, sleeve.patterns[0]);
    assert!((s.doc.pattern(new).unwrap().area() - area).abs() < 1.0);
    assert_eq!(sewn(&s.doc), whole);
    survives(&s);

    // Working on the sleeve alone, and then on everything.
    run(&mut s, "module.edit", Json::obj().with("box", sleeve.id.into()));
    let free = |s: &Session| s.doc.patterns.iter().filter(|p| !p.frozen).map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(free(&s), [new]);
    run(&mut s, "module.edit", Json::obj().with("box", sleeve.id.into()));
    assert_eq!(free(&s).len(), pieces.len());

    fails(&mut s, "module.put", with_text("{}"));
    fails(&mut s, "module.put", with_text(&file).with("box", 9999u32.into()));
    fails(&mut s, "module.save", Json::obj().with("box", 9999u32.into()));
    let n = s.doc.more.modular.boxes.len() as u32;
    assert!(n > 0);
    run(&mut s, "pattern.delete", Json::obj().with("pattern", new.into()));
    assert!(s.doc.more.modular.find(sleeve.id).unwrap().patterns.is_empty(), "the box stays, empty");
    survives(&s);
}

#[test]
fn ties_follow_edges_that_are_cut_and_pieces_that_are_turned_over() {
    let mut s = Session::new();
    let piece = |s: &mut Session, x: i32| {
        id(
            &run(s, "pattern.add-rectangle", args(&format!(r#"{{"width":200,"height":300,"x":{x},"y":0}}"#))),
            "pattern",
        )
    };
    let (a, b) = (piece(&mut s, 0), piece(&mut s, 400));
    let of = |s: &Session, p: Id, k: usize| s.doc.pattern(p).unwrap().points[k].id;
    // Their facing sides are sewn.
    let seam = Json::obj().with("pattern_a", a.into()).with("point_a", of(&s, a, 1).into());
    let seam = seam.with("pattern_b", b.into()).with("point_b", of(&s, b, 3).into());
    run(&mut s, "seam.add", seam);
    run(&mut s, "module.from-garment", Json::obj());
    let edge = of(&s, a, 1);
    run(
        &mut s,
        "edge.divide",
        Json::obj().with("pattern", a.into()).with("point", edge.into()).with("parts", 3u32.into()),
    );
    let tie = s.doc.more.modular.ties.iter().find(|t| t.edges.iter().any(|e| e.0.point == edge)).unwrap();
    assert_eq!(tie.edges.len(), 3, "{tie:?} {:?}", s.doc.pattern(a).unwrap().points);
    run(&mut s, "module.sew", Json::obj());
    assert_eq!(s.doc.seams.len(), 3);
    let total: f32 = s.doc.seams.iter().map(|x| s.doc.seam_lengths(x).0).sum();
    assert!((total - 300.0).abs() < 0.1);
    let flips: Vec<bool> = s.doc.seams.iter().map(|x| x.flip).collect();
    run(&mut s, "pattern.flip", Json::obj().with("pattern", b.into()).with("axis", Json::str("horizontal")));
    let turned: Vec<bool> = s.doc.seams.iter().map(|x| x.flip).collect();
    run(&mut s, "module.sew", Json::obj());
    assert_eq!(s.doc.seams.iter().map(|x| x.flip).collect::<Vec<_>>(), turned);
    assert_ne!(flips, turned);
    survives(&s);
    // A box drawn by hand, joined and tied by hand.
    let made = id(
        &run(
            &mut s,
            "box.add",
            args(r#"{"corners":[[900,0],[1100,0],[1100,200],[900,200]],"kind":"pocket"}"#),
        ),
        "box",
    );
    let free = s.doc.more.modular.boxes[0].id;
    let join = Json::obj().with("box_a", made.into()).with("side_a", 1u32.into()).with("box_b", free.into());
    run(&mut s, "box.join", join.clone().with("side_b", 1u32.into()));
    fails(&mut s, "box.join", join.with("side_b", 99u32.into()));
    let c = piece(&mut s, 1000);
    let top = of(&s, c, 0);
    run(
        &mut s,
        "module.tie",
        Json::obj()
            .with("box", made.into())
            .with("side", 1u32.into())
            .with("patterns", vec![c.into()].into())
            .with("points", vec![top.into()].into()),
    );
    assert_eq!(s.doc.more.modular.of(c).unwrap().id, made);
    run(&mut s, "module.sew", Json::obj());
    assert_eq!(s.doc.seams.len(), 4);
    run(
        &mut s,
        "box.update",
        Json::obj().with("box", made.into()).with("dx", Json::num(50.0)).with("tag", Json::str("left")),
    );
    assert_eq!(s.doc.pattern(c).unwrap().position.x, 1050.0);
    run(&mut s, "box.unjoin", Json::obj().with("box", made.into()).with("side", 1u32.into()));
    run(&mut s, "box.delete", Json::obj().with("box", made.into()));
    survives(&s);
    fails(&mut s, "box.add", args(r#"{"corners":[[0,0],[1,0]]}"#));
    let other = of(&s, b, 0);
    fails(
        &mut s,
        "module.tie",
        Json::obj()
            .with("box", free.into())
            .with("side", 1u32.into())
            .with("patterns", vec![b.into()].into())
            .with("points", vec![other.into()].into()),
    );
}

#[test]
fn the_library_keeps_shares_and_puts_garments_together() {
    let mut s = shirt();
    run(&mut s, "module.from-garment", args(r#"{"style":"Regular"}"#));
    let whole = sewn(&s.doc);
    let add = |s: &mut Session, level: &str, parent: Option<Id>, name: &str| {
        let a = Json::obj().with("level", Json::str(level)).with("name", Json::str(name));
        id(&run(s, "library.add", parent.map_or(a.clone(), |p| a.with("parent", p.into()))), "item")
    };
    let group = add(&mut s, "group", None, "Mine");
    let category = add(&mut s, "category", Some(group), "Tops");
    let line = add(&mut s, "line", Some(category), "Summer");
    let style = add(&mut s, "style", Some(line), "Regular");
    fails(&mut s, "library.add", Json::obj().with("level", Json::str("style")).with("name", Json::str("x")));
    // The style has a place for each box of the garment, and each gets its block.
    let listed = run(&mut s, "library.list", Json::Null);
    let places: Vec<Json> = listed
        .get("items")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i.get("parent").and_then(Json::as_u32) == Some(style))
        .cloned()
        .collect();
    assert_eq!(places.len(), s.doc.more.modular.boxes.len());
    let boxes = s.doc.more.modular.boxes.clone();
    let mut blocks = Vec::new();
    for (p, b) in places.iter().zip(&boxes) {
        let a = Json::obj().with("place", id(p, "id").into()).with("box", b.id.into());
        blocks.push(id(&run(&mut s, "library.add-block", a), "block"));
    }
    assert!(!s.state().to_compact().contains("\"style\":\"Regular\",\"text\""));

    // Another session is handed the library and puts the garment together from nothing.
    let kept = text_of(&run(&mut s, "desk.save", args(r#"{"part":"library"}"#)));
    let mut other = Session::new();
    other.body_cell = 20.0;
    run(&mut other, "desk.load", with_text(&kept));
    assert_eq!(other.desk.library, s.desk.library);
    run(&mut other, "library.start", Json::obj().with("style", style.into()));
    assert_eq!(sewn(&other.doc), whole);
    survives(&other);
    fails(&mut other, "library.start", Json::obj().with("style", style.into()));

    // A block of another style is refused while that is asked for, and goes in when it is said.
    run(&mut other, "module.style", args(r#"{"style":"Slim"}"#));
    run(&mut other, "library.settings", args(r#"{"prevent":true}"#));
    let said = fails(&mut other, "library.use", Json::obj().with("block", blocks[0].into()));
    assert!(said.contains("Slim") && said.contains("Regular"), "{said}");
    run(&mut other, "library.use", Json::obj().with("block", blocks[0].into()).with("anyway", true.into()));
    assert_eq!(sewn(&other.doc), whole);

    // One block in two styles is one block.
    let copy = id(&run(&mut s, "library.copy-line", Json::obj().with("item", line.into())), "item");
    let uses = |s: &mut Session, b: Id| {
        let l = run(s, "library.list", Json::Null);
        l.get("items").unwrap().as_array().unwrap().iter().filter(|i| ids(i, "blocks").contains(&b)).count()
    };
    assert_eq!(uses(&mut s, blocks[0]), 2);
    let a = Json::obj().with("place", id(&places[0], "id").into()).with("box", boxes[0].id.into());
    run(
        &mut s,
        "library.add-block",
        a.with("replace", blocks[0].into()).with("name", Json::str("New front")),
    );
    assert_eq!(uses(&mut s, blocks[0]), 2);
    run(
        &mut s,
        "library.share-block",
        Json::obj().with("block", blocks[1].into()).with("place", id(&places[0], "id").into()),
    );
    run(
        &mut s,
        "library.delete-block",
        Json::obj().with("block", blocks[1].into()).with("place", id(&places[0], "id").into()),
    );
    run(
        &mut s,
        "library.update",
        Json::obj().with("item", style.into()).with("name", Json::str("Wide")).with("hidden", true.into()),
    );
    run(&mut s, "library.settings", args(r#"{"protect":true}"#));
    fails(&mut s, "library.delete", Json::obj().with("item", copy.into()));
    run(&mut s, "library.settings", args(r#"{"protect":false}"#));
    run(&mut s, "library.delete", Json::obj().with("item", group.into()));
    let l = run(&mut s, "library.list", Json::Null);
    assert!(l.get("items").unwrap().as_array().unwrap().is_empty());
    assert!(l.get("blocks").unwrap().as_array().unwrap().is_empty(), "blocks in no place go too");
    assert!(s
        .execute("desk.load", &with_text(&kept.replace("\"level\": \"category\"", "\"level\": \"place\"")))
        .is_err());
}

#[test]
fn scripts_are_one_change_and_leave_nothing_when_they_fail() {
    let mut s = Session::new();
    run(&mut s, "pattern.add-rectangle", args(r#"{"width":50,"height":50}"#));
    run(&mut s, "pattern.add-rectangle", args(r#"{"width":60,"height":50}"#));
    run(&mut s, "edit.undo", Json::Null);
    let script = "for i in 1 to count\n  p = pattern.add-rectangle width=10cm height=i*100 x=i*150 y=0\n  note.add pattern=p.pattern text=\"no. \" + i\nend\nprint count";
    let done = run(&mut s, "script.run", with_text(script).with("variables", Json::str(r#"{"count":3}"#)));
    assert_eq!(done.get("commands").and_then(Json::as_u32), Some(6));
    assert_eq!(done.get("printed").unwrap().to_compact(), r#"["3"]"#);
    assert_eq!(s.doc.patterns.len(), 4);
    assert!((s.doc.patterns[3].area() - 30_000.0).abs() < 1.0);
    assert_eq!(s.doc.patterns[2].cutting.notes[0].text, "no. 2");
    assert_eq!(s.undo.last().unwrap().label.0, "Run script");
    run(&mut s, "edit.undo", Json::Null);
    assert_eq!(s.doc.patterns.len(), 1);
    // What fails half way, or asks for what is out of its reach, changes nothing; what was undone stays.
    run(&mut s, "edit.redo", Json::Null);
    run(&mut s, "edit.undo", Json::Null);
    s.saved = s.revision;
    for (bad, line) in [
        ("pattern.add-rectangle width=10 height=10\npattern.delete pattern=999", "line 2"),
        ("pattern.add-rectangle width=10 height=10\nproject.new", "line 2"),
        ("edit.undo", "line 1"),
        ("script.run text=\"print 1\"", "line 1"),
        ("desk.load text=\"\"", "line 1"),
    ] {
        let said = fails(&mut s, "script.run", with_text(bad));
        assert!(said.starts_with(line), "{said}");
        assert_eq!((s.redo.len(), s.is_dirty()), (1, false), "{bad}");
    }
    run(&mut s, "script.run", with_text("print 1"));
    assert_eq!((s.redo.len(), s.undo.len()), (1, 1), "nothing changed, nothing is recorded");
    let checked = run(&mut s, "script.check", with_text("print 1\nnope.nope"));
    assert_eq!(checked.get("line").and_then(Json::as_u32), Some(2));
    let v = run(&mut s, "calculate", args(r#"{"sum":"2in + 1.5cm","to":"cm"}"#));
    assert_eq!(v.get("value").and_then(Json::as_f64), Some(6.58));
}

#[test]
fn scripts_are_kept_in_groups() {
    let mut s = Session::new();
    run(&mut s, "script.group", args(r#"{"name":"Blocks"}"#));
    run(&mut s, "script.group", args(r#"{"name":"Other"}"#));
    let a =
        id(&run(&mut s, "script.add", args(r#"{"name":"Row","text":"print 5","group":"Blocks"}"#)), "script");
    let b = id(&run(&mut s, "script.add", Json::obj().with("copy", a.into())), "script");
    assert_eq!(
        run(&mut s, "script.run", Json::obj().with("script", b.into())).get("printed").unwrap().to_compact(),
        r#"["5"]"#
    );
    run(&mut s, "script.update", Json::obj().with("script", b.into()).with("pinned", true.into()));
    run(&mut s, "script.update", Json::obj().with("script", b.into()).with("group", Json::str("Other")));
    run(&mut s, "script.group", args(r#"{"name":"Blocks","rename":"Mine"}"#));
    run(&mut s, "script.group", args(r#"{"name":"Other","to":1}"#));
    let list = run(&mut s, "script.list", Json::Null);
    assert_eq!(list.get("groups").unwrap().to_compact(), r#"["Other","Mine"]"#);
    let of =
        |k: usize, f: &str| list.get("scripts").unwrap().as_array().unwrap()[k].get(f).unwrap().to_compact();
    assert_eq!(
        (of(0, "group"), of(1, "group"), of(1, "pinned")),
        ("\"Mine\"".into(), "\"Other\"".into(), "false".into())
    );
    run(&mut s, "script.group", args(r#"{"name":"Mine","remove":true}"#));
    run(&mut s, "script.delete", Json::obj().with("script", b.into()));
    fails(&mut s, "script.update", Json::obj().with("script", a.into()).with("group", Json::str("Nowhere")));
    let kept = text_of(&run(&mut s, "desk.save", Json::obj()));
    let mut other = Session::new();
    run(&mut other, "desk.load", with_text(&kept));
    assert_eq!(other.desk.scripts, s.desk.scripts);
}

#[test]
fn settings_travel_and_damaged_ones_change_nothing() {
    let mut s = shirt();
    run(
        &mut s,
        "session.preferences",
        args(r#"{"decimals":3,"decimals_of":"in","step_room":7,"view_distance":2500}"#),
    );
    run(&mut s, "session.shortcut", args(r#"{"function":"sim.drape","keys":"ctrl+shift+d"}"#));
    run(&mut s, "table.show", args(r#"{"rulers":true}"#));
    run(&mut s, "table.style", args(r#"{"style":"plain"}"#));
    run(&mut s, "table.settings", args(r#"{"grid":20,"origin_x":5,"origin_y":6}"#));
    run(&mut s, "toolbar.arrange", args(r#"{"preset":"designer"}"#));
    run(&mut s, "toolbar.arrange", args(r#"{"hide":"trim","keep":"Draw"}"#));
    run(&mut s, "window.arrange", args(r#"{"start":"table"}"#));
    let p = run(
        &mut s,
        "preset.add",
        args(r#"{"command":"export.obj","name":"With body","options":"{\"avatar\":true}"}"#),
    );
    let filled = run(&mut s, "preset.fill", Json::obj().with("preset", id(&p, "preset").into()));
    assert_eq!(filled.get("args").unwrap().to_compact(), r#"{"avatar":true}"#);
    for what in ["garment", "simulation", "sheet"] {
        run(&mut s, "project.default", Json::obj().with("what", Json::str(what)));
    }
    run(&mut s, "project.default", args(r#"{"what":"fabric","material":"denim"}"#));
    let text = text_of(&run(&mut s, "desk.save", Json::obj()));
    let mut o = Session::new();
    let before = o.project_text();
    run(&mut o, "desk.load", with_text(&text));
    assert_eq!(o.project_text(), before, "the garment is not touched");
    assert_eq!(o.seeing.preferences, s.seeing.preferences);
    assert_eq!(text_of(&run(&mut o, "desk.save", Json::obj())), text);
    assert_eq!(o.desk.bar.groups.len(), 6);
    for wrong in [
        "{}".to_string(),
        text.replace("\"step_room\": 7", "\"step_room\": -7"),
        text.replace("\"designer\"", "0").replace("\"sew\"", "\"saw\""),
        text.replace("export.obj", "export.nothing"),
        text.replace("\"grid\": 20", "\"grid\": \"x\""),
    ] {
        fails(&mut o, "desk.load", with_text(&wrong));
        assert_eq!(text_of(&run(&mut o, "desk.save", Json::obj())), text);
    }
    // A new garment starts with what was kept, and so does a new fabric.
    run(&mut o, "project.new", Json::obj());
    assert_eq!(o.doc.sim.particle_distance, 30.0);
    assert!((o.doc.fabrics[0].weight - crate::materials::find("denim").unwrap().fabric.weight).abs() < 0.01);
    assert!(!o.is_dirty());
    assert!(run(&mut o, "project.starting", Json::Null)
        .get("text")
        .unwrap()
        .as_str()
        .unwrap()
        .contains("looma"));
    run(&mut o, "project.default", args(r#"{"what":"garment","clear":true}"#));
    assert!(run(&mut o, "project.starting", Json::Null).get("text").unwrap().is_null());
    fails(&mut o, "toolbar.arrange", args(r#"{"groups":"[[\"pen\",\"pen\"]]"}"#));
    fails(&mut o, "toolbar.arrange", args(r#"{"preset":"none such"}"#));
    run(&mut o, "toolbar.arrange", args(r#"{"preset":"folded"}"#));
    assert_eq!(o.desk.bar.groups.len(), 4);
    run(&mut o, "toolbar.arrange", args(r#"{"ungroup":"pen"}"#));
    assert_eq!(o.desk.bar.groups.len(), 8);
    let sim = text_of(&run(&mut s, "sim.save-settings", Json::obj()));
    let mut third = Session::new();
    run(&mut third, "sim.load-settings", with_text(&sim));
    assert_eq!(third.doc.sim, s.doc.sim);
}

#[test]
fn a_package_holds_what_a_workshop_asks_for() {
    let mut s = shirt();
    let made = run(&mut s, "project.package", args(r#"{"svg":false}"#));
    let names: Vec<&str> = made
        .get("files")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f.get("name")?.as_str())
        .collect();
    assert_eq!(names, ["Untitled.looma", "Untitled.dxf", "Untitled.pdf", "Untitled.csv", "Untitled.png"]);
    let data = |k: usize| {
        let f = &made.get("files").unwrap().as_array().unwrap()[k];
        cc_core::base64::decode(f.get("data").unwrap().as_str().unwrap()).unwrap()
    };
    assert!(data(2).starts_with(b"%PDF") && data(4).starts_with(b"\x89PNG"));
    assert!(cc_core::project::read(std::str::from_utf8(&data(0)).unwrap()).is_ok());
}

#[test]
fn the_camera_goes_round_with_the_mannequin() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "view.from", args(r#"{"side":"left"}"#));
    assert_eq!(s.seeing.look.camera.yaw, 90.0);
    s.doc.avatar.figure.pose.turns[0][2] = 40.0;
    run(&mut s, "view.from", args(r#"{"side":"back"}"#));
    assert_eq!(s.seeing.look.camera.yaw, 220.0);
    let far = s.seeing.look.camera.distance;
    run(&mut s, "view.zoom", args(r#"{"by":2}"#));
    assert_eq!(s.seeing.look.camera.distance, far / 2.0);
}

#[test]
fn damage_in_what_the_project_carries_is_told() {
    let mut s = shirt();
    run(&mut s, "module.from-garment", Json::obj());
    run(&mut s, "guide.add", args(r#"{"x":0,"y":0}"#));
    let text = s.project_text();
    for (from, to) in [
        ("\"category\": \"name\"", "\"category\": \"nome\""),
        ("\"kind\": \"front\"", "\"kind\": \"frunt\""),
        ("\"turned\": false", "\"turned\": 3"),
        ("\"angle\": 0,\n          \"locked\"", "\"angle\": 9000,\n          \"locked\""),
        ("\"showSheet\": false", "\"showSheet\": \"no\""),
    ] {
        let damaged = text.replacen(from, to, 1);
        assert_ne!(damaged, text, "{from} is not in the file");
        assert!(Session::new().load(&damaged).is_err(), "{from}");
    }
    // A project from before all this opens with nothing of it.
    let json = Json::parse(&text).unwrap();
    let Json::Obj(mut root) = json else { panic!() };
    let Json::Obj(garment) = &mut root.iter_mut().find(|f| f.0 == "garment").unwrap().1 else { panic!() };
    garment.retain(|f| f.0 != "more");
    let mut old = Session::new();
    old.load(&Json::Obj(root).to_pretty()).unwrap();
    assert_eq!(old.doc.more, cc_core::more::More::default());
}
