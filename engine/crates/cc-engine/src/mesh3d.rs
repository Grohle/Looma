//! The draped garment as 3D files: glTF (binary), STL and PLY. Written here, from the formats'
//! public descriptions. `export::obj` writes OBJ.

use cc_core::doc::{Document, Id};
use cc_core::json::Json;
use cc_core::math::{Vec2, Vec3};
use cc_sim::cloth::Cloth;
use cc_sim::surface::Surface;

/// One object of the scene, in millimetres.
pub struct Part {
    pub name: String,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// On the flat pattern, in metres; none for what is not cloth.
    pub flat: Vec<Vec2>,
    pub triangles: Vec<[u32; 3]>,
    /// Its colour and roughness, by which parts share a material.
    pub color: [f32; 3],
    pub roughness: f32,
    pub material: String,
    pub cloth: bool,
}

/// Everything there is to write: each piece of cloth, the objects and, when given, the mannequin.
/// With `thick`, cloth has its two faces and a border between them, as far apart as the fabric is thick.
pub fn parts(
    doc: &Document,
    cloth: &Cloth,
    body: Option<&Surface>,
    props: &[(Id, [f32; 3], Surface)],
    thick: bool,
) -> Vec<Part> {
    let (positions, normals) = (cloth.positions_mm(), cloth.normals());
    let mut out = Vec::new();
    for piece in &cloth.pieces {
        let (first, count) = (piece.first_point as usize, piece.point_count as usize);
        let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
        let fabric = doc.fabric(piece.fabric);
        let mut part = Part {
            name: doc.pattern(piece.pattern).map_or("piece".into(), |p| p.name.clone()),
            positions: positions[first..first + count].to_vec(),
            normals: normals[first..first + count].to_vec(),
            flat: cloth.flat[first..first + count].iter().map(|&p| p * 0.001).collect(),
            triangles: cloth.triangles[range].iter().map(|t| t.map(|i| i - piece.first_point)).collect(),
            color: fabric.map_or([0.8; 3], |f| f.color),
            roughness: fabric.map_or(0.8, |f| f.look.roughness),
            material: fabric.map_or("fabric".into(), |f| f.name.clone()),
            cloth: true,
        };
        if thick {
            thicken(&mut part, fabric.map_or(0.4, |f| f.thickness));
        }
        out.push(part);
    }
    let solid = |name: String, surface: &Surface, color: [f32; 3]| Part {
        material: name.clone(),
        name,
        positions: surface.positions.clone(),
        normals: surface.normals.clone(),
        flat: Vec::new(),
        triangles: surface.triangles.clone(),
        color,
        roughness: 0.6,
        cloth: false,
    };
    for (id, color, surface) in props {
        out.push(solid(doc.prop(*id).map_or("object".into(), |p| p.name.clone()), surface, *color));
    }
    if let Some(body) = body {
        out.push(solid("Mannequin".into(), body, doc.avatar.figure.skin.color.unwrap_or([0.62; 3])));
    }
    out
}

/// Gives a sheet its second face and the border that joins them.
fn thicken(part: &mut Part, thickness: f32) {
    let n = part.positions.len() as u32;
    let half = thickness * 0.5;
    let back: Vec<Vec3> = part.positions.iter().zip(&part.normals).map(|(p, d)| *p - *d * half).collect();
    part.positions.iter_mut().zip(&part.normals).for_each(|(p, d)| *p += *d * half);
    let mut sides: Vec<(u32, u32, bool)> = part
        .triangles
        .iter()
        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
        .map(|(a, b)| (a.min(b), a.max(b), a < b))
        .collect();
    sides.sort_unstable();
    let face: Vec<[u32; 3]> = part.triangles.iter().map(|t| [t[0] + n, t[2] + n, t[1] + n]).collect();
    let mut i = 0;
    while i < sides.len() {
        let (a, b, forward) = sides[i];
        let shared = sides[i..].iter().take_while(|s| (s.0, s.1) == (a, b)).count();
        if shared == 1 {
            let (a, b) = if forward { (a, b) } else { (b, a) };
            part.triangles.extend([[b, a, a + n], [b, a + n, b + n]]);
        }
        i += shared;
    }
    part.triangles.extend(face);
    part.positions.extend(back);
    let turned: Vec<Vec3> = part.normals.iter().map(|d| *d * -1.0).collect();
    part.normals.extend(turned);
    part.flat.extend_from_within(..);
}

fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
    let first = points.first().copied().unwrap_or(Vec3::ZERO);
    points.iter().fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

/// A light's amount from a colour's, as glTF wants it.
fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// glTF 2.0 in its binary form: metres, y up, a node for each part and a material for each fabric.
pub fn glb(title: &str, parts: &[Part]) -> Vec<u8> {
    let mut data: Vec<u8> = Vec::new();
    let (mut views, mut accessors) = (Vec::new(), Vec::new());
    let (mut meshes, mut nodes, mut materials) = (Vec::new(), Vec::new(), Vec::new());
    let mut known: Vec<(&str, [f32; 3], f32)> = Vec::new();
    let list3 = |v: Vec3| Json::Arr(vec![Json::f32(v.x), Json::f32(v.y), Json::f32(v.z)]);
    for part in parts.iter().filter(|p| !p.triangles.is_empty()) {
        let key = (part.material.as_str(), part.color, part.roughness);
        let material = known.iter().position(|k| *k == key).unwrap_or_else(|| {
            let [r, g, b] = part.color.map(linear);
            let color = Json::Arr(vec![Json::f32(r), Json::f32(g), Json::f32(b), Json::f32(1.0)]);
            materials.push(
                Json::obj()
                    .with("name", Json::str(&part.material))
                    .with("doubleSided", part.cloth.into())
                    .with(
                        "pbrMetallicRoughness",
                        Json::obj()
                            .with("baseColorFactor", color)
                            .with("metallicFactor", 0.0.into())
                            .with("roughnessFactor", part.roughness.into()),
                    ),
            );
            known.push(key);
            known.len() - 1
        });
        let mut add = |bytes: Vec<u8>,
                       target: u32,
                       count: usize,
                       kind: &str,
                       component: u32,
                       range: Option<(Vec3, Vec3)>| {
            views.push(
                Json::obj()
                    .with("buffer", 0u32.into())
                    .with("byteOffset", data.len().into())
                    .with("byteLength", bytes.len().into())
                    .with("target", target.into()),
            );
            data.extend(bytes);
            let mut a = Json::obj()
                .with("bufferView", (views.len() - 1).into())
                .with("componentType", component.into())
                .with("count", count.into())
                .with("type", Json::str(kind));
            if let Some((lo, hi)) = range {
                a.set("min", list3(lo));
                a.set("max", list3(hi));
            }
            accessors.push(a);
            accessors.len() - 1
        };
        let floats3 =
            |v: &[Vec3]| v.iter().flat_map(|p| [p.x, p.y, p.z]).flat_map(f32::to_le_bytes).collect();
        let metres: Vec<Vec3> = part.positions.iter().map(|p| *p * 0.001).collect();
        let normals: Vec<Vec3> =
            part.normals.iter().map(|n| if n.length() > 0.5 { n.normalized() } else { Vec3::Y }).collect();
        let n = metres.len();
        let position = add(floats3(&metres), 34962, n, "VEC3", 5126, Some(bounds(&metres)));
        let normal = add(floats3(&normals), 34962, n, "VEC3", 5126, None);
        let mut attributes = Json::obj().with("POSITION", position.into()).with("NORMAL", normal.into());
        if !part.flat.is_empty() {
            // Texture v runs down in glTF.
            let uv = part.flat.iter().flat_map(|p| [p.x, -p.y]).flat_map(f32::to_le_bytes).collect();
            attributes.set("TEXCOORD_0", add(uv, 34962, n, "VEC2", 5126, None).into());
        }
        let index = part.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
        let index = add(index, 34963, part.triangles.len() * 3, "SCALAR", 5125, None);
        let primitive = Json::obj()
            .with("attributes", attributes)
            .with("indices", index.into())
            .with("material", material.into());
        meshes.push(
            Json::obj().with("name", Json::str(&part.name)).with("primitives", Json::Arr(vec![primitive])),
        );
        nodes.push(Json::obj().with("name", Json::str(&part.name)).with("mesh", (meshes.len() - 1).into()));
    }
    let all = (0..nodes.len()).map(Json::from).collect();
    let root = Json::obj()
        .with(
            "asset",
            Json::obj()
                .with("version", Json::str("2.0"))
                .with("generator", Json::str(format!("Looma {}", cc_core::VERSION))),
        )
        .with("scene", 0u32.into())
        .with(
            "scenes",
            Json::Arr(vec![Json::obj().with("name", Json::str(title)).with("nodes", Json::Arr(all))]),
        )
        .with("nodes", Json::Arr(nodes))
        .with("meshes", Json::Arr(meshes))
        .with("materials", Json::Arr(materials))
        .with("accessors", Json::Arr(accessors))
        .with("bufferViews", Json::Arr(views))
        .with("buffers", Json::Arr(vec![Json::obj().with("byteLength", data.len().into())]));
    let mut text = root.to_compact().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + data.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    for n in [2, total as u32, text.len() as u32] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&text);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&data);
    out
}

/// STL in its binary form, in millimetres. It holds triangles and nothing else; z is up, as the
/// programs that print in 3D expect.
pub fn stl(parts: &[Part]) -> Vec<u8> {
    let count: usize = parts.iter().map(|p| p.triangles.len()).sum();
    let mut out = format!("{:80}", format!("Looma {}: millimetres, z up", cc_core::VERSION)).into_bytes();
    out.extend_from_slice(&(count as u32).to_le_bytes());
    for part in parts {
        for t in &part.triangles {
            let [a, b, c] = t.map(|i| {
                let p = part.positions[i as usize];
                cc_core::math::v3(p.x, -p.z, p.y)
            });
            for v in [(b - a).cross(c - a).normalized(), a, b, c] {
                for x in [v.x, v.y, v.z] {
                    out.extend_from_slice(&x.to_le_bytes());
                }
            }
            out.extend_from_slice(&[0, 0]);
        }
    }
    out
}

/// PLY in its binary form, in millimetres, y up, with each point's colour.
pub fn ply(title: &str, parts: &[Part]) -> Vec<u8> {
    let (points, triangles) =
        parts.iter().fold((0, 0), |n, p| (n.0 + p.positions.len(), n.1 + p.triangles.len()));
    let title: String = title.chars().filter(|c| !c.is_control()).collect();
    let mut out = format!(
        "ply\nformat binary_little_endian 1.0\ncomment {title}, Looma {}, millimetres, y up\nelement vertex {points}\n",
        cc_core::VERSION
    );
    for name in ["x", "y", "z", "nx", "ny", "nz"] {
        out.push_str(&format!("property float {name}\n"));
    }
    out.push_str("property uchar red\nproperty uchar green\nproperty uchar blue\n");
    out.push_str(&format!("element face {triangles}\nproperty list uchar int vertex_indices\nend_header\n"));
    let mut out = out.into_bytes();
    for part in parts {
        let color = part.color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        for (p, n) in part.positions.iter().zip(&part.normals) {
            out.extend([p.x, p.y, p.z, n.x, n.y, n.z].into_iter().flat_map(f32::to_le_bytes));
            out.extend(color);
        }
    }
    let mut base = 0u32;
    for part in parts {
        for t in &part.triangles {
            out.push(3);
            out.extend(t.iter().flat_map(|i| (i + base).to_le_bytes()));
        }
        base += part.positions.len() as u32;
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::session::Session;
    use cc_core::json::Json;
    use cc_core::meshio;

    #[test]
    fn the_garment_goes_out_and_is_read_back_the_same_size() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        s.execute("sim.settings", &Json::parse(r#"{"particle_distance":40}"#).unwrap()).unwrap();
        s.execute("block.add", &Json::parse(r#"{"block":"skirt"}"#).unwrap()).unwrap();
        s.execute("sim.step", &Json::parse(r#"{"frames":3}"#).unwrap()).unwrap();
        let cloth = s.cloth().unwrap();
        let (points, triangles) = (cloth.point_count(), cloth.triangles.len());
        let (lo, hi) = super::bounds(&cloth.positions_mm());
        for (format, scale, shared) in [("glb", 1000.0, true), ("stl", 1.0, false), ("ply", 1.0, true)] {
            let mut read = |args: &str| {
                let args = Json::parse(&args.replace("FORMAT", format)).unwrap();
                let out = s.execute("export.model", &args).unwrap();
                let bytes = cc_core::base64::decode(out.get("data").and_then(Json::as_str).unwrap()).unwrap();
                assert_eq!(out.get("extension").and_then(Json::as_str), Some(format));
                meshio::read(&format!("a.{format}"), &bytes).unwrap_or_else(|e| panic!("{format}: {e}"))
            };
            let mesh = read(r#"{"format":"FORMAT"}"#);
            assert_eq!(mesh.triangles.len(), triangles, "{format}");
            if shared {
                assert_eq!(mesh.positions.len(), points, "{format}");
            }
            let (a, b) = mesh.bounds();
            let size = (b - a) * scale;
            assert!((size.x - (hi - lo).x).abs() < 0.1, "{format}");
            // An STL stands on its feet with z up.
            let tall = if format == "stl" { size.z } else { size.y };
            assert!((tall - (hi - lo).y).abs() < 0.1, "{format}: {tall}");
            // Two faces and a border: more than twice the triangles, and as thick as the fabric.
            let thick = read(r#"{"format":"FORMAT","thick":true}"#);
            assert!(thick.triangles.len() > 2 * triangles, "{format}");
            let with_body = read(r#"{"format":"FORMAT","avatar":true}"#);
            assert!(with_body.triangles.len() > triangles + 1000, "{format}");
        }
    }

    #[test]
    fn thick_cloth_is_closed() {
        let mut part = super::Part {
            name: "p".into(),
            positions: vec![
                cc_core::math::v3(0.0, 0.0, 0.0),
                cc_core::math::v3(10.0, 0.0, 0.0),
                cc_core::math::v3(0.0, 10.0, 0.0),
            ],
            normals: vec![cc_core::math::Vec3::Z; 3],
            flat: vec![cc_core::math::Vec2::ZERO; 3],
            triangles: vec![[0, 1, 2]],
            color: [0.0; 3],
            roughness: 1.0,
            material: "m".into(),
            cloth: true,
        };
        super::thicken(&mut part, 2.0);
        assert_eq!((part.positions.len(), part.triangles.len(), part.flat.len()), (6, 8, 6));
        // The volume it encloses, by the divergence theorem, is that of the prism, and positive.
        let volume: f32 = part
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| part.positions[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum();
        assert!((volume - 100.0).abs() < 1e-3, "{volume}");
    }
}
