//! The formats through the commands, as a person uses them, with real values.

use crate::session::Session;
use cc_core::json::Json;

fn run(s: &mut Session, id: &str, args: &str) -> Json {
    s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn areas(s: &Session) -> Vec<f32> {
    let mut a: Vec<f32> = s.doc().patterns.iter().map(|p| p.area()).collect();
    a.sort_by(f32::total_cmp);
    a
}

#[test]
fn pieces_printed_to_pdf_come_back_from_it_at_their_size() {
    let mut s = Session::new();
    run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300,"x":0,"y":0}"#);
    run(&mut s, "pattern.add-ellipse", r#"{"width":150,"height":100,"x":400,"y":0}"#);
    let before = areas(&s);
    let pdf = run(&mut s, "export.pdf", r#"{"paper":"roll"}"#);
    let data = pdf.get("data").and_then(Json::as_str).unwrap().to_string();
    let text = s.project_text();
    // Read back in place of what was there: the same pieces, the same areas.
    let args = Json::obj()
        .with("data", Json::str(&data))
        .with("name", Json::str("pieces.pdf"))
        .with("replace", true.into());
    s.execute("import.patterns", &args).unwrap();
    let after = areas(&s);
    assert_eq!(after.len(), 2, "{after:?}");
    for (a, b) in before.iter().zip(&after) {
        assert!((a - b).abs() / a < 0.01, "{before:?} {after:?}");
    }
    // A file that is not one leaves the garment as it was.
    let mut t = Session::new();
    t.load(&text).unwrap();
    let kept = t.project_text();
    let bad = Json::obj()
        .with("data", Json::str(cc_core::base64::encode(b"%PDF-1.4\nnothing here")))
        .with("name", Json::str("x.pdf"));
    assert!(t.execute("import.patterns", &bad).is_err());
    assert_eq!(t.project_text(), kept);
}

#[test]
fn the_garment_goes_out_as_gltf_text_and_comes_back_as_a_model() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    let made = run(&mut s, "export.model", r#"{"format":"gltf"}"#);
    assert_eq!(made.get("extension").and_then(Json::as_str), Some("gltf"));
    let text = made.get("text").and_then(Json::as_str).unwrap();
    let mesh = cc_core::meshio::read("skirt.gltf", text.as_bytes()).unwrap();
    let cloth = s.cloth().unwrap();
    assert_eq!(mesh.triangles.len(), cloth.triangles.len());
    // In metres: the skirt is some tens of centimetres high.
    let (lo, hi) = mesh.bounds();
    assert!((0.2..1.5).contains(&(hi.y - lo.y)), "{lo:?} {hi:?}");
}

/// The bytes of an export: its one file, or the first of its set.
fn exported(made: &Json) -> Vec<u8> {
    let data = match made.get("files").and_then(Json::as_array) {
        Some(files) => files[0].get("data").and_then(Json::as_str).unwrap().to_string(),
        None => made.get("data").and_then(Json::as_str).unwrap().to_string(),
    };
    cc_core::base64::decode(&data).unwrap()
}

#[test]
fn the_garment_goes_out_as_fbx_in_both_forms_and_comes_back_in() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    let triangles = { s.ensure_cloth().unwrap().triangles.len() };
    let mut sizes = Vec::new();
    for text in [false, true] {
        let made = run(&mut s, "export.fbx", &format!(r#"{{"text":{text}}}"#));
        assert_eq!(made.get("extension").and_then(Json::as_str), Some("fbx"));
        let bytes = exported(&made);
        assert_eq!(bytes.starts_with(b"Kaydara FBX Binary"), !text);
        let mesh = cc_core::meshio::read("skirt.fbx", &bytes).unwrap();
        assert_eq!(mesh.triangles.len(), triangles);
        // Millimetres: the skirt is some tens of centimetres high.
        let (lo, hi) = mesh.bounds();
        assert!((200.0..1500.0).contains(&(hi.y - lo.y)), "{lo:?} {hi:?}");
        sizes.push(hi.y - lo.y);
    }
    assert!((sizes[0] - sizes[1]).abs() < 0.01);
    // With the mannequin, which comes back in as a mannequin.
    let made = run(&mut s, "export.fbx", r#"{"avatar":true}"#);
    let bytes = exported(&made);
    let mut t = Session::new();
    t.body_cell = 20.0;
    let only_body = {
        let nodes = cc_core::fbx::read(&bytes).unwrap();
        let mut keep = nodes.clone();
        // The mannequin alone: the meshes of the cloth are taken out.
        for n in keep.iter_mut().filter(|n| n.name == "Objects") {
            n.children.retain(|c| {
                c.name != "Geometry"
                    || c.values
                        .get(1)
                        .and_then(cc_core::fbx::Value::text)
                        .is_some_and(|t| t.starts_with("Mannequin"))
            });
        }
        cc_core::fbx::write_binary(&keep)
    };
    let args = Json::obj()
        .with("data", Json::str(cc_core::base64::encode(&only_body)))
        .with("name", Json::str("body.fbx"))
        .with("unit", Json::str("mm"));
    t.execute("avatar.import", &args).unwrap();
    let body = t.doc().avatar.custom.clone().unwrap();
    assert!(body.triangles.len() > 1000, "{}", body.triangles.len());
}

#[test]
fn the_garment_goes_out_as_usd_text_with_a_mesh_for_each_piece() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    let cloth: Vec<(usize, usize)> = {
        let c = s.ensure_cloth().unwrap();
        c.pieces.iter().map(|p| (p.point_count as usize, p.triangle_count as usize)).collect()
    };
    let made = run(&mut s, "export.usd", "{}");
    let text = String::from_utf8(exported(&made)).unwrap();
    assert!(
        text.starts_with("#usda 1.0")
            && text.contains("metersPerUnit = 0.001")
            && text.contains("UsdPreviewSurface")
    );
    assert_eq!(crate::formats::usd::meshes(&text), cloth);
    // Every mesh is bound to a material that is there.
    for bound in text.lines().filter_map(|l| l.trim().strip_prefix("rel material:binding = </Garment/Looks/"))
    {
        let name = bound.trim_end_matches('>');
        assert!(text.contains(&format!("def Material \"{name}\"")), "{name}");
    }
}

#[test]
fn the_recorded_movement_goes_out_as_a_cache_over_its_mesh_and_as_frames() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    assert!(s.execute("export.animation", &Json::obj()).is_err(), "nothing is recorded yet");
    run(&mut s, "timeline.record", r#"{"on":true}"#);
    run(&mut s, "sim.step", r#"{"frames":12}"#);
    run(&mut s, "timeline.record", r#"{"on":false}"#);
    let points = s.cloth().unwrap().positions_mm().len();
    let made = run(&mut s, "export.animation", r#"{"format":"pc2"}"#);
    let frames = made.get("frames").and_then(Json::as_u32).unwrap() as usize;
    assert!(frames >= 2, "{frames}");
    let files = made.get("files").and_then(Json::as_array).unwrap();
    let data =
        |k: usize| cc_core::base64::decode(files[k].get("data").and_then(Json::as_str).unwrap()).unwrap();
    let cache = crate::formats::cache::read_pc2(&data(1)).unwrap();
    assert_eq!((cache.len(), cache[0].len()), (frames, points));
    // The mesh beside it has the points of the first frame, in the same order.
    let mesh = cc_core::meshio::read("garment.obj", &data(0)).unwrap();
    assert_eq!(mesh.positions.len(), points);
    assert!(mesh.positions.iter().zip(&cache[0]).all(|(a, b)| a.distance(*b) < 1e-3));
    // The cloth moved between the first frame and the last.
    let moved = cache[0].iter().zip(&cache[frames - 1]).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max);
    assert!(moved > 1.0, "{moved}");
    let mdd = run(&mut s, "export.animation", r#"{"format":"mdd"}"#);
    let bytes = cc_core::base64::decode(
        mdd.get("files").and_then(Json::as_array).unwrap()[1].get("data").and_then(Json::as_str).unwrap(),
    )
    .unwrap();
    assert_eq!(bytes.len(), 8 + frames * 4 + frames * points * 12);
    assert_eq!(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize, frames);
    let sequence = run(&mut s, "export.animation", r#"{"format":"obj-sequence"}"#);
    assert_eq!(sequence.get("files").and_then(Json::as_array).unwrap().len(), frames);
}

#[test]
fn the_selected_pieces_go_out_alone_with_their_materials() {
    let mut s = Session::new();
    s.body_cell = 20.0;
    run(&mut s, "block.add", r#"{"block":"skirt"}"#);
    let first = s.doc().patterns[0].id;
    let own = {
        let c = s.ensure_cloth().unwrap();
        c.pieces.iter().find(|p| p.pattern == first).map(|p| p.triangle_count as usize).unwrap()
    };
    let made = run(&mut s, "export.obj-set", &format!(r#"{{"patterns":[{first}]}}"#));
    let files = made.get("files").and_then(Json::as_array).unwrap();
    let obj = cc_core::base64::decode(files[0].get("data").and_then(Json::as_str).unwrap()).unwrap();
    let mesh = cc_core::meshio::read("garment.obj", &obj).unwrap();
    assert_eq!(mesh.triangles.len(), own);
    assert!(s.execute("export.obj-set", &Json::parse(r#"{"patterns":[99999]}"#).unwrap()).is_err());
}
