//! Exports: the draped garment as OBJ, the table as SVG. Text formats, written here.

use cc_core::doc::{Document, EdgeRef, Id};
use cc_core::json::Json;
use cc_core::math::Vec2;
use cc_core::project::color_to_hex;
use cc_sim::cloth::Cloth;
use cc_sim::surface::Surface;
use std::fmt::Write as _;

/// A name that is safe as an OBJ group or an SVG id: letters, digits, `-` and `_`.
pub(crate) fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() {
        "piece".to_string()
    } else {
        s
    }
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Wavefront OBJ of the cloth, one group per pattern, with texture coordinates taken from the
/// flat pattern (in metres, so one unit of texture is one metre of cloth). Millimetres, y up.
pub fn obj(
    doc: &Document,
    cloth: &Cloth,
    body: Option<&Surface>,
    props: &[(Id, [f32; 3], Surface)],
    trims: &[crate::trims::TrimPart],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {} - Looma {}", doc.name.replace('\n', " "), cc_core::VERSION);
    let _ = writeln!(out, "# units: millimetres, y up");
    let pos = cloth.positions_mm();
    let normals = cloth.normals();
    for p in &pos {
        let _ = writeln!(out, "v {} {} {}", p.x, p.y, p.z);
    }
    for t in &cloth.flat {
        let _ = writeln!(out, "vt {} {}", t.x * 0.001, t.y * 0.001);
    }
    for n in &normals {
        let _ = writeln!(out, "vn {} {} {}", n.x, n.y, n.z);
    }
    for piece in &cloth.pieces {
        let name = doc.pattern(piece.pattern).map_or("piece", |p| p.name.as_str());
        let _ = writeln!(out, "g {}", slug(name));
        let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
        for t in &cloth.triangles[range] {
            let (a, b, c) = (t[0] + 1, t[1] + 1, t[2] + 1);
            let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
    }
    // Everything after the cloth has positions and normals of its own and no texture coordinates.
    let mut base = pos.len();
    let mut solid = |out: &mut String, group: &str, surface: &Surface| {
        let _ = writeln!(out, "g {group}");
        for p in &surface.positions {
            let _ = writeln!(out, "v {} {} {}", p.x, p.y, p.z);
        }
        for n in &surface.normals {
            let _ = writeln!(out, "vn {} {} {}", n.x, n.y, n.z);
        }
        for t in &surface.triangles {
            let (a, b, c) = (t[0] as usize + base + 1, t[1] as usize + base + 1, t[2] as usize + base + 1);
            let _ = writeln!(out, "f {a}//{a} {b}//{b} {c}//{c}");
        }
        base += surface.positions.len();
    };
    for (id, _, surface) in props {
        let name = doc.prop(*id).map_or("object", |p| p.name.as_str());
        solid(&mut out, &format!("{}_{id}", slug(name)), surface);
    }
    for t in trims {
        solid(&mut out, &format!("{}_{}", t.kind, t.id), &t.surface);
    }
    if let Some(body) = body {
        solid(&mut out, "avatar", body);
    }
    out
}

/// Extensions a garment can be written with, each by its own command.
pub const EXTENSIONS: &str = ".repack, .obj, .glb, .stl, .ply, .svg, .dxf, .dwg, .plt, .pdf or .csv";

/// The command that writes a file with this extension, its arguments, and whether what it writes is
/// the garment as it hangs.
pub fn by_extension(extension: &str, avatar: bool) -> Option<(&'static str, Json, bool)> {
    let with = Json::obj().with("avatar", avatar.into());
    Some(match extension {
        "obj" => ("export.obj", with, true),
        "repack" => ("export.repackshot", with, true),
        "glb" | "stl" | "ply" => ("export.model", with.with("format", Json::str(extension)), true),
        "svg" => ("export.svg", Json::obj(), false),
        "dxf" => ("export.dxf", Json::obj(), false),
        "dwg" => ("export.dwg", Json::obj(), false),
        "plt" => ("export.plt", Json::obj(), false),
        "pdf" => ("export.pdf", Json::obj(), false),
        "csv" => ("export.pattern-table", Json::obj(), false),
        _ => return None,
    })
}

/// The bytes of the file an export command gave: its text, or its data in base64.
pub fn bytes_of(result: &Json) -> Vec<u8> {
    match result.get("data").and_then(Json::as_str) {
        Some(data) => cc_core::base64::decode(data).unwrap_or_default(),
        None => result.get("text").and_then(Json::as_str).unwrap_or("").as_bytes().to_vec(),
    }
}

/// Each pattern's outline on the table, as a closed polygon.
fn table_outlines(doc: &Document) -> Vec<Vec<Vec2>> {
    doc.patterns.iter().map(|p| p.outline().into_iter().map(|q| p.to_table(q)).collect()).collect()
}

/// The patterns as an SVG drawing at true size (one user unit is one millimetre), with each
/// pattern's name and a tick across every sewn edge carrying the seam's number.
pub fn svg(doc: &Document) -> String {
    let outlines = table_outlines(doc);
    let all: Vec<Vec2> = outlines.iter().flatten().copied().collect();
    let (lo, hi) = cc_core::geom::bounds(&all);
    let margin = 30.0;
    let (w, h) = (hi.x - lo.x + 2.0 * margin, hi.y - lo.y + 2.0 * margin);
    // SVG's y runs downwards; the table's runs upwards.
    let at = |p: Vec2| (p.x - lo.x + margin, hi.y - p.y + margin);
    let mut out = String::new();
    let _ = writeln!(out, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">"#
    );
    let _ = writeln!(out, "  <title>{}</title>", xml(&doc.name));
    for (p, outline) in doc.patterns.iter().zip(&outlines) {
        let fill = doc.fabric(p.fabric).map_or("#cccccc".to_string(), |f| color_to_hex(f.color));
        let mut d = String::new();
        for (i, &q) in outline.iter().enumerate() {
            let (x, y) = at(q);
            let _ = write!(d, "{}{x:.2},{y:.2} ", if i == 0 { "M" } else { "L" });
        }
        let _ = writeln!(out, r#"  <g id="pattern-{}">"#, p.id);
        let _ = writeln!(
            out,
            r##"    <path d="{d}Z" fill="{fill}" fill-opacity="0.35" stroke="#000000" stroke-width="1"/>"##
        );
        let (cx, cy) = at(p.position);
        let _ = writeln!(
            out,
            r#"    <text x="{cx:.2}" y="{cy:.2}" font-family="sans-serif" font-size="18" text-anchor="middle">{}</text>"#,
            xml(&p.name)
        );
        let _ = writeln!(out, "  </g>");
    }
    for s in &doc.seams {
        for e in [s.a, s.b] {
            if let Some((mid, normal)) = edge_middle(doc, e) {
                let (x1, y1) = at(mid - normal * 8.0);
                let (x2, y2) = at(mid + normal * 8.0);
                let (tx, ty) = at(mid - normal * 22.0);
                let _ = writeln!(
                    out,
                    r##"  <line x1="{x1:.2}" y1="{y1:.2}" x2="{x2:.2}" y2="{y2:.2}" stroke="#000000" stroke-width="1.5"/>"##
                );
                let _ = writeln!(
                    out,
                    r#"  <text x="{tx:.2}" y="{ty:.2}" font-family="sans-serif" font-size="12" text-anchor="middle" dominant-baseline="middle">{}</text>"#,
                    s.id
                );
            }
        }
    }
    let _ = writeln!(out, "</svg>");
    out
}

/// The middle of an edge on the table, and the unit normal pointing out of the pattern there.
fn edge_middle(doc: &Document, e: EdgeRef) -> Option<(Vec2, Vec2)> {
    let p = doc.pattern(e.pattern)?;
    let line: Vec<Vec2> = doc.edge_polyline(e)?.into_iter().map(|q| p.to_table(q)).collect();
    let mid = cc_core::geom::point_at(&line, 0.5);
    let ahead = cc_core::geom::point_at(&line, 0.52) - cc_core::geom::point_at(&line, 0.48);
    // Outlines run counter-clockwise, so the outside is to the right of the direction of travel.
    Some((mid, -ahead.normalized().perp()))
}

#[cfg(test)]
mod tests {
    use crate::session::Session;
    use cc_core::json::Json;

    fn garment() -> Session {
        let mut s = Session::new();
        s.body_cell = 30.0;
        s.execute("sim.settings", &Json::parse(r#"{"particle_distance":40}"#).unwrap()).unwrap();
        s.execute("block.add", &Json::parse(r#"{"block":"skirt"}"#).unwrap()).unwrap();
        s
    }

    #[test]
    fn obj_lists_every_point_and_face() {
        let mut s = garment();
        let text = s
            .execute("export.obj", &Json::obj())
            .unwrap()
            .get("text")
            .and_then(Json::as_str)
            .unwrap()
            .to_string();
        let cloth = s.cloth().unwrap();
        let count = |prefix: &str| text.lines().filter(|l| l.starts_with(prefix)).count();
        assert_eq!(count("v "), cloth.point_count());
        assert_eq!(count("vt "), cloth.point_count());
        assert_eq!(count("f "), cloth.triangles.len());
        assert_eq!(count("g "), 2);
        // Every face index names an existing vertex.
        for l in text.lines().filter(|l| l.starts_with("f ")) {
            for corner in l[2..].split(' ') {
                let i: usize = corner.split('/').next().unwrap().parse().unwrap();
                assert!(i >= 1 && i <= cloth.point_count());
            }
        }
        let with_body = s.execute("export.obj", &Json::parse(r#"{"avatar":true}"#).unwrap()).unwrap();
        assert!(with_body.get("text").and_then(Json::as_str).unwrap().contains("g avatar"));
    }

    #[test]
    fn svg_and_dxf_hold_every_pattern() {
        let mut s = garment();
        let svg = s
            .execute("export.svg", &Json::obj())
            .unwrap()
            .get("text")
            .and_then(Json::as_str)
            .unwrap()
            .to_string();
        assert_eq!(svg.matches("<path ").count(), 2);
        assert!(svg.contains("Skirt front") && svg.trim_end().ends_with("</svg>"));
        // Two seams, each marked on both of its edges.
        assert_eq!(svg.matches("<line ").count(), 4);
        let dxf = s
            .execute("export.dxf", &Json::obj())
            .unwrap()
            .get("text")
            .and_then(Json::as_str)
            .unwrap()
            .to_string();
        assert_eq!(dxf.matches("POLYLINE").count(), 2);
        assert!(dxf.trim_end().ends_with("EOF"));
        let vertices = dxf.matches("VERTEX").count();
        let outline: usize = s.doc().patterns.iter().map(|p| p.outline().len()).sum();
        assert_eq!(vertices, outline);
        let (command, args, worn) = super::by_extension("dwg", false).unwrap();
        let dwg = super::bytes_of(&s.execute(command, &args).unwrap());
        assert!(dwg.starts_with(b"AC1015") && !worn);
    }

    #[test]
    fn names_cannot_break_out_of_the_markup() {
        let mut s = garment();
        let id = s.doc().patterns[0].id;
        s.execute(
            "pattern.rename",
            &Json::parse(&format!(r#"{{"pattern":{id},"name":"a<b>\"&c"}}"#)).unwrap(),
        )
        .unwrap();
        let svg = s
            .execute("export.svg", &Json::obj())
            .unwrap()
            .get("text")
            .and_then(Json::as_str)
            .unwrap()
            .to_string();
        assert!(svg.contains("a&lt;b&gt;&quot;&amp;c"));
        assert!(!svg.contains("a<b>"));
    }
}
