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
