//! Garments to Repackshot and models from it, in its own project file (`.repack`).
//!
//! Writing starts from an empty project that Repackshot itself made
//! (`data/repackshot-project.json`, see `tools/repackshot-data.mjs`) and adds the garment: a part
//! per piece, each wearing its fabric as a material of Repackshot's fabric family, the mannequin
//! and the objects. A piece also carries the fabric it moves like, for Repackshot's own simulator.
//!
//! There lengths are millimetres with z up, and colours linear.

use crate::mesh3d::{Part, Picture};
use cc_core::base64;
use cc_core::doc::{Document, Fabric, Weave};
use cc_core::json::Json;
use cc_core::math::{v2, v3, Vec2, Vec3};
use cc_core::meshio::{self, TriMesh, MAX_TRIANGLES, MAX_VERTICES};
use cc_sim::cloth::Cloth;
use cc_sim::surface::Surface;

static TEMPLATE: &str = include_str!("../data/repackshot-project.json");

pub const FORMAT: &str = "repackshot-project";
/// The schema of the project files written and read here.
const SCHEMA: u32 = 2;

fn zup(p: Vec3) -> Vec3 {
    v3(p.x, -p.z, p.y)
}

fn yup(p: Vec3) -> Vec3 {
    v3(p.x, p.z, -p.y)
}

fn list(values: &[f32]) -> Json {
    Json::Arr(values.iter().map(|&v| Json::f32(v)).collect())
}

/// An sRGB colour as linear RGBA.
fn linear(c: [f32; 3]) -> Json {
    let l = c.map(|v| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    list(&[l[0], l[1], l[2], 1.0])
}

struct Mesh {
    /// Z up.
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Option<Vec<Vec2>>,
    triangles: Vec<[u32; 3]>,
}

impl Mesh {
    fn of(surface: &Surface) -> Mesh {
        Mesh {
            positions: surface.positions.iter().map(|&p| zup(p)).collect(),
            normals: surface.normals.iter().map(|&n| zup(n)).collect(),
            uvs: None,
            triangles: surface.triangles.clone(),
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let first = self.positions.first().copied().unwrap_or(Vec3::ZERO);
        self.positions.iter().fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }

    /// The mesh as Repackshot embeds one: a binary glTF of a single primitive.
    fn glb(&self, name: &str) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let (mut views, mut accessors) = (Vec::new(), Vec::new());
        let mut attributes = Json::obj();
        let (lo, hi) = self.bounds();
        let mut stream = |floats: Option<Vec<f32>>, count: usize, kind: &str, name: Option<&str>| {
            let at = bin.len();
            let component = match floats {
                Some(values) => {
                    bin.extend(values.iter().flat_map(|v| v.to_le_bytes()));
                    5126u32
                }
                None => {
                    bin.extend(self.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()));
                    5125
                }
            };
            let target = if name.is_some() { 34962u32 } else { 34963 };
            let index = views.len();
            views.push(
                Json::obj()
                    .with("buffer", 0u32.into())
                    .with("byteOffset", at.into())
                    .with("byteLength", (bin.len() - at).into())
                    .with("target", target.into()),
            );
            let mut accessor = Json::obj()
                .with("bufferView", index.into())
                .with("componentType", component.into())
                .with("count", count.into())
                .with("type", Json::str(kind));
            if name == Some("POSITION") {
                accessor.set("min", list(&[lo.x, lo.y, lo.z]));
                accessor.set("max", list(&[hi.x, hi.y, hi.z]));
            }
            accessors.push(accessor);
            if let Some(name) = name {
                attributes.set(name, index.into());
            }
        };
        let flat = |v: &[Vec3]| v.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<f32>>();
        stream(Some(flat(&self.positions)), self.positions.len(), "VEC3", Some("POSITION"));
        stream(Some(flat(&self.normals)), self.normals.len(), "VEC3", Some("NORMAL"));
        if let Some(uvs) = &self.uvs {
            let values = uvs.iter().flat_map(|p| [p.x, p.y]).collect();
            stream(Some(values), uvs.len(), "VEC2", Some("TEXCOORD_0"));
        }
        stream(None, self.triangles.len() * 3, "SCALAR", None);
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let primitive = Json::obj()
            .with("attributes", attributes)
            .with("indices", (views.len() - 1).into())
            .with("mode", 4u32.into());
        let json = Json::obj()
            .with(
                "asset",
                Json::obj().with("version", Json::str("2.0")).with("generator", Json::str("Looma")),
            )
            .with("scene", 0u32.into())
            .with("scenes", Json::Arr(vec![Json::obj().with("nodes", Json::Arr(vec![0u32.into()]))]))
            .with(
                "nodes",
                Json::Arr(vec![Json::obj()
                    .with("name", Json::str(name))
                    .with("mesh", 0u32.into())
                    .with("rotation", list(&[-half, 0.0, 0.0, half]))
                    .with("scale", list(&[0.001; 3]))]),
            )
            .with(
                "meshes",
                Json::Arr(vec![Json::obj()
                    .with("name", Json::str(name))
                    .with("primitives", Json::Arr(vec![primitive]))]),
            )
            .with("accessors", Json::Arr(accessors))
            .with("bufferViews", Json::Arr(views))
            .with("buffers", Json::Arr(vec![Json::obj().with("byteLength", bin.len().into())]));
        let mut text = json.to_compact().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let mut out = Vec::with_capacity(28 + text.len() + bin.len());
        out.extend_from_slice(b"glTF");
        for word in [2, 28 + text.len() + bin.len(), text.len()] {
            out.extend_from_slice(&(word as u32).to_le_bytes());
        }
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&text);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
        out
    }
}

/// A project of Repackshot being filled in.
struct Project {
    nodes: Json,
    children: Vec<Json>,
    materials: Json,
    meshes: Vec<Json>,
    count: u32,
}

impl Project {
    fn next(&mut self, letter: char) -> String {
        self.count += 1;
        format!("{letter}{}", self.count)
    }

    fn part(&mut self, name: &str, mesh: &Mesh, material: &str, physics: Option<Json>) {
        let id = self.next('n');
        let mesh_id = format!("looma:{id}");
        let (lo, hi) = mesh.bounds();
        let mut node = still_node(&id, name, "PART")
            .with("parent", Json::str(ROOT))
            .with("children", Json::Arr(Vec::new()))
            .with(
                "mesh",
                Json::obj()
                    .with("id", Json::str(&mesh_id))
                    .with("vertices", mesh.positions.len().into())
                    .with("triangles", mesh.triangles.len().into())
                    .with(
                        "bounds",
                        Json::obj()
                            .with("min", list(&[lo.x, lo.y, lo.z]))
                            .with("max", list(&[hi.x, hi.y, hi.z])),
                    ),
            )
            .with("material", Json::str(material))
            .with("smooth", true.into());
        if let Some(physics) = physics {
            node.set("physics", physics);
        }
        self.nodes.set(&id, node);
        self.children.push(Json::str(&id));
        self.meshes.push(
            Json::obj()
                .with("id", Json::str(&mesh_id))
                .with("glb", Json::str(base64::encode(&mesh.glb(&mesh_id)))),
        );
    }

    /// A material made from one of the template's, with its own name and parameters.
    fn material(&mut self, template: &Json, name: &str, params: Json) -> String {
        let id = self.next('m');
        let mut material = template.clone();
        material.set("id", Json::str(&id));
        material.set("name", Json::str(name));
        material.set("params", params);
        self.materials.set(&id, material);
        id
    }
}

const ROOT: &str = "n0";

fn still_node(id: &str, name: &str, kind: &str) -> Json {
    let still = || {
        Json::obj()
            .with("position", list(&[0.0; 3]))
            .with("rotation", list(&[0.0; 3]))
            .with("scale", list(&[1.0; 3]))
    };
    Json::obj()
        .with("id", Json::str(id))
        .with("name", Json::str(name))
        .with("kind", Json::str(kind))
        .with("transform", still())
        .with("initial", still())
        .with("visible", true.into())
        .with("locked", false.into())
}

fn plain_params(color: [f32; 3], roughness: f32) -> Json {
    Json::obj().with("baseColor", linear(color)).with("roughness", Json::f32(roughness))
}

fn part_params(p: &Part) -> Json {
    plain_params(p.color, p.roughness).with("metallic", Json::f32(p.metalness))
}

/// A material of the template with the pictures of a part in its slots.
fn with_pictures(template: &Json, p: &Part, pictures: &[Picture]) -> Json {
    let mut out = template.clone();
    let mut textures = template.get("textures").cloned().unwrap_or(Json::obj());
    let mut put = |slot: &str, picture: Option<usize>, channel: &str| {
        let Some(i) = picture else { return };
        let image = Json::obj()
            .with("id", Json::str(format!("tex:looma{i}")))
            .with("name", Json::str(&pictures[i].name))
            .with("width", pictures[i].size[0].into())
            .with("height", pictures[i].size[1].into());
        let read = Json::obj()
            .with("image", image)
            .with("mapping", Json::Null)
            .with("channel", Json::str(channel))
            .with("strength", 1.0.into());
        textures.set(slot, read);
    };
    put("color", p.pictures[0], "L");
    put("roughness", p.pictures[1], "G");
    put("metal", p.pictures[1], "B");
    put("normal", p.pictures[2], "L");
    if p.clear {
        put("alpha", p.pictures[0], "A");
    }
    out.set("textures", textures);
    out
}

fn fabric_params(fabric: &Fabric) -> Json {
    let look = &fabric.look;
    Json::obj()
        .with("threadColor1", linear(fabric.color))
        .with("threadColor2", linear(look.weft_color))
        .with("weave", Json::str(look.weave.key().to_ascii_uppercase()))
        .with("threadCount", Json::f32(look.threads_per_cm.max(2.0)))
        .with("weaveDepth", Json::f32(look.depth))
        .with("fuzz", Json::f32(look.fuzz))
        .with("fuzzRoughness", Json::f32(0.4))
        .with("roughness", Json::f32(look.roughness))
}

/// How Repackshot's simulator should move a piece, should the person make it cloth there. Its
/// fields are factors on a fabric of its table: here, always the same one.
fn physics(fabric: &Fabric) -> Json {
    // Repackshot's fine cotton, in the units of `Measured`.
    const STRETCH: f32 = 3000.0;
    const BEND: f32 = 5.0e-6;
    let m = cc_sim::repackshot::measured(fabric);
    let stiffness = (m.stretch / STRETCH).clamp(0.1, 10.0);
    let bending = (m.bend / (BEND * stiffness)).clamp(0.05, 20.0);
    Json::obj().with(
        "cloth",
        Json::obj()
            .with("fabric", Json::str("COTTON_FINE"))
            .with("weightGsm", Json::f32(fabric.weight))
            .with("stiffness", Json::f32(stiffness))
            .with("bending", Json::f32(bending))
            .with("damping", Json::f32(m.damping.clamp(0.0, 10.0)))
            .with("friction", Json::f32(fabric.friction)),
    )
}

/// The garment as a Repackshot project, ready to light and render.
pub fn project(
    doc: &Document,
    cloth: &Cloth,
    body: Option<&Surface>,
    props: &[(u32, [f32; 3], Surface)],
    trims: &[crate::trims::TrimPart],
    (dressed, pictures): (&[Part], &[Picture]),
) -> String {
    let template = Json::parse(TEMPLATE).unwrap_or(Json::obj());
    let blank = |key: &str| template.get(key).cloned().unwrap_or(Json::obj());
    let (fabric_blank, plain_blank) = (blank("fabric"), blank("plain"));
    let mut out = Project {
        nodes: Json::obj(),
        children: Vec::new(),
        materials: Json::obj(),
        meshes: Vec::new(),
        count: 0,
    };
    let fallback = Fabric::new(0, "");
    let mut worn: Vec<(u32, String)> = Vec::new();
    let (positions, normals) = (cloth.positions_mm(), cloth.normals());
    for (k, piece) in cloth.pieces.iter().enumerate() {
        let fabric = doc.fabric(piece.fabric).unwrap_or(&fallback);
        // A fabric with pictures is drawn with them, wherever its design lies on the piece.
        let pictured = dressed.get(k).filter(|p| p.pictures != [None; 3]);
        let material = match worn.iter().find(|(id, _)| *id == piece.fabric) {
            Some((_, material)) => material.clone(),
            None => {
                let material = if let Some(p) = pictured {
                    out.material(&with_pictures(&plain_blank, p, pictures), &fabric.name, part_params(p))
                } else if fabric.look.weave == Weave::Smooth {
                    let params = plain_params(fabric.color, fabric.look.roughness);
                    out.material(&plain_blank, &fabric.name, params)
                } else {
                    out.material(&fabric_blank, &fabric.name, fabric_params(fabric))
                };
                worn.push((piece.fabric, material.clone()));
                material
            }
        };
        let points = piece.first_point as usize..(piece.first_point + piece.point_count) as usize;
        let triangles = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
        let mesh = Mesh {
            positions: positions[points.clone()].iter().map(|&p| zup(p)).collect(),
            normals: normals[points.clone()].iter().map(|&n| zup(n)).collect(),
            // One unit of texture is one metre of cloth.
            uvs: Some(match pictured {
                Some(p) => p.uv.iter().map(|q| v2(q.x, 1.0 - q.y)).collect(),
                None => cloth.flat[points].iter().map(|&p| p * 0.001).collect(),
            }),
            triangles: cloth.triangles[triangles].iter().map(|t| t.map(|i| i - piece.first_point)).collect(),
        };
        let name = doc.pattern(piece.pattern).map_or("", |p| p.name.as_str());
        out.part(name, &mesh, &material, Some(physics(fabric)));
    }
    for p in dressed.iter().filter(|p| p.printed) {
        let material = out.material(&with_pictures(&plain_blank, p, pictures), &p.name, part_params(p));
        let mesh = Mesh {
            positions: p.positions.iter().map(|&q| zup(q)).collect(),
            normals: p.normals.iter().map(|&n| zup(n)).collect(),
            uvs: Some(p.uv.iter().map(|q| v2(q.x, 1.0 - q.y)).collect()),
            triangles: p.triangles.clone(),
        };
        out.part(&p.name, &mesh, &material, None);
    }
    for (id, color, surface) in props {
        let name = doc.props.iter().find(|p| p.id == *id).map_or("", |p| p.name.as_str());
        let material = out.material(&plain_blank, name, plain_params(*color, 0.4));
        out.part(name, &Mesh::of(surface), &material, None);
    }
    for t in trims {
        let name = format!("{} {}", t.kind, t.id);
        let material = out.material(&plain_blank, &name, plain_params(t.color, 0.9 - 0.65 * t.shine));
        out.part(&name, &Mesh::of(&t.surface), &material, None);
    }
    if let Some(body) = body {
        let material = out.material(
            &plain_blank,
            "Mannequin",
            plain_params(doc.avatar.figure.skin.color.unwrap_or([0.62; 3]), 0.6),
        );
        out.part("Mannequin", &Mesh::of(body), &material, None);
    }
    let mut state = blank("state");
    out.nodes.set(
        ROOT,
        still_node(ROOT, &doc.name, "MODEL")
            .with("parent", Json::Null)
            .with("children", Json::Arr(std::mem::take(&mut out.children)))
            .with(
                "source",
                Json::obj()
                    .with("kind", Json::str("FILE"))
                    .with("name", Json::str(format!("{}.looma", doc.name)))
                    .with("format", Json::str("OBJ")),
            ),
    );
    let mut scene = state.get("scene").cloned().unwrap_or(Json::obj());
    scene.set("nodes", out.nodes);
    scene.set("roots", Json::Arr(vec![Json::str(ROOT)]));
    state.set("scene", scene);
    state.set("materials", out.materials);
    let mut meta = state.get("meta").cloned().unwrap_or(Json::obj());
    meta.set("name", Json::str(&doc.name));
    state.set("meta", meta);
    let mut root = Json::obj()
        .with("format", Json::str(FORMAT))
        .with("schema", SCHEMA.into())
        .with("state", state)
        .with("meshes", Json::Arr(out.meshes));
    if !pictures.is_empty() {
        let files = pictures.iter().enumerate().map(|(i, p)| {
            Json::obj()
                .with("id", Json::str(format!("tex:looma{i}")))
                .with("name", Json::str(&p.name))
                .with("file", Json::str(base64::encode(&p.png)))
        });
        root.set("images", Json::Arr(files.collect()));
    }
    root.to_compact()
}

/// Whether a file is a Repackshot project, by how it starts.
pub fn is_project(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
    head.trim_start_matches('\u{feff}').trim_start().starts_with('{') && head.contains(FORMAT)
}

/// Position, rotation (degrees, about x then y then z as three.js has it) and scale, as three
/// columns and an origin.
#[derive(Clone, Copy)]
struct Place {
    x: Vec3,
    y: Vec3,
    z: Vec3,
    origin: Vec3,
}

impl Place {
    const STILL: Place = Place {
        x: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
        y: Vec3::Y,
        z: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
        origin: Vec3::ZERO,
    };

    fn of(node: &Json) -> Option<Place> {
        let Some(t) = node.get("transform") else { return Some(Place::STILL) };
        let three = |key: &str, default: f32| -> Option<[f32; 3]> {
            let Some(values) = t.get(key) else { return Some([default; 3]) };
            let values = values.as_array()?;
            let at = |i: usize| values.get(i).and_then(Json::as_f32).filter(|v| v.is_finite());
            Some([at(0)?, at(1)?, at(2)?])
        };
        let (p, r, s) = (three("position", 0.0)?, three("rotation", 0.0)?, three("scale", 1.0)?);
        let [(b, a), (d, c), (f, e)] = r.map(|deg| deg.to_radians().sin_cos());
        Some(Place {
            x: v3(c * e, a * f + b * e * d, b * f - a * e * d) * s[0],
            y: v3(-c * f, a * e - b * f * d, b * e + a * f * d) * s[1],
            z: v3(d, -b * c, a * c) * s[2],
            origin: v3(p[0], p[1], p[2]),
        })
    }

    fn turn(&self, p: Vec3) -> Vec3 {
        self.x * p.x + self.y * p.y + self.z * p.z
    }

    fn apply(&self, p: Vec3) -> Vec3 {
        self.turn(p) + self.origin
    }

    fn then(&self, inner: &Place) -> Place {
        Place {
            x: self.turn(inner.x),
            y: self.turn(inner.y),
            z: self.turn(inner.z),
            origin: self.apply(inner.origin),
        }
    }
}

/// The visible parts of a Repackshot project as one mesh, in millimetres with y up.
pub fn read(bytes: &[u8]) -> Result<TriMesh, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the Repackshot project is not text".to_string())?;
    let root = Json::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the Repackshot project is damaged: {e}"))?;
    if root.get("format").and_then(Json::as_str) != Some(FORMAT) {
        return Err("the file is not a Repackshot project".to_string());
    }
    let schema = root.get("schema").and_then(Json::as_u32).unwrap_or(0);
    if schema > SCHEMA {
        return Err(format!(
            "the Repackshot project is of a newer version (schema {schema}, this reads up to {SCHEMA})"
        ));
    }
    let nodes = root
        .get("state")
        .and_then(|s| s.get("scene"))
        .and_then(|s| s.get("nodes"))
        .filter(|n| n.as_object().is_some())
        .ok_or("the Repackshot project has no scene")?;
    let embedded = root.get("meshes").and_then(Json::as_array).unwrap_or(&[]);
    let mut out = TriMesh::default();
    let mut shapes: Vec<(&str, TriMesh)> = Vec::new();
    let mut made_there = 0usize;
    for (id, node) in nodes.as_object().unwrap_or(&[]) {
        if node.get("kind").and_then(Json::as_str) != Some("PART") {
            continue;
        }
        // Up to the root: where the part is, and whether it can be seen.
        let (mut place, mut seen) = (Place::STILL, true);
        let mut at = Some(node);
        let mut steps = 0;
        while let Some(n) = at {
            let here = Place::of(n).ok_or_else(|| format!("the part {id} of the project is nowhere"))?;
            place = here.then(&place);
            seen &= n.get("visible").and_then(Json::as_bool).unwrap_or(true);
            steps += 1;
            if steps > 256 {
                return Err("the Repackshot project's parts hang from each other in a circle".to_string());
            }
            at = n.get("parent").and_then(Json::as_str).and_then(|parent| nodes.get(parent));
        }
        let Some(mesh_id) = node.get("mesh").and_then(|m| m.get("id")).and_then(Json::as_str) else {
            continue;
        };
        if !seen {
            continue;
        }
        let index = match shapes.iter().position(|(known, _)| *known == mesh_id) {
            Some(index) => index,
            None => {
                let entry = embedded.iter().find(|m| m.get("id").and_then(Json::as_str) == Some(mesh_id));
                // A primitive is kept as its measures, not as a mesh: only Repackshot can make it.
                let Some(glb) = entry.and_then(|m| m.get("glb")).and_then(Json::as_str) else {
                    made_there += 1;
                    continue;
                };
                let bytes =
                    base64::decode(glb).map_err(|e| format!("a mesh of the project is damaged: {e}"))?;
                let mesh =
                    meshio::read("mesh.glb", &bytes).map_err(|e| format!("a mesh of the project: {e}"))?;
                shapes.push((mesh_id, mesh));
                shapes.len() - 1
            }
        };
        let mesh = &shapes[index].1;
        if out.positions.len() + mesh.positions.len() > MAX_VERTICES
            || out.triangles.len() + mesh.triangles.len() > MAX_TRIANGLES
        {
            return Err("the Repackshot project is too large to bring in".to_string());
        }
        let first = out.positions.len() as u32;
        // The embedded mesh reads as y up in metres; the part's place is told in z up and millimetres.
        out.positions.extend(mesh.positions.iter().map(|&p| yup(place.apply(zup(p * 1000.0)))));
        out.triangles.extend(mesh.triangles.iter().map(|t| t.map(|i| i + first)));
    }
    if !out.positions.iter().all(|p| p.is_finite()) {
        return Err("a part of the Repackshot project is nowhere".to_string());
    }
    if out.is_empty() && made_there > 0 {
        return Err("the project's parts are primitives, which only Repackshot can make: convert them to meshes there and save it again".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_turn_as_three_js_does() {
        // 90 degrees about z takes x to y; then moved.
        let node =
            Json::parse(r#"{"transform":{"position":[1,2,3],"rotation":[0,0,90],"scale":[2,1,1]}}"#).unwrap();
        let p = Place::of(&node).unwrap().apply(v3(1.0, 0.0, 0.0));
        assert!(p.distance(v3(1.0, 4.0, 3.0)) < 1e-5, "{p:?}");
        // About x, y goes to z; about y, z goes to x.
        let turn = |r: &str, v: Vec3| {
            let node = Json::parse(&format!(r#"{{"transform":{{"rotation":{r}}}}}"#)).unwrap();
            Place::of(&node).unwrap().apply(v)
        };
        assert!(turn("[90,0,0]", v3(0.0, 1.0, 0.0)).distance(v3(0.0, 0.0, 1.0)) < 1e-6);
        assert!(turn("[0,90,0]", v3(0.0, 0.0, 1.0)).distance(v3(1.0, 0.0, 0.0)) < 1e-6);
    }

    #[test]
    fn hostile_projects_are_refused() {
        let bad = |text: &str| read(text.as_bytes()).unwrap_err();
        assert!(bad(r#"{"format":"other"}"#).contains("not a Repackshot"));
        assert!(bad(r#"{"format":"repackshot-project","schema":99}"#).contains("newer"));
        assert!(bad(r#"{"format":"repackshot-project","schema":2}"#).contains("no scene"));
        let circle = r#"{"format":"repackshot-project","schema":2,"state":{"scene":{"nodes":{
            "a":{"kind":"PART","parent":"b","mesh":{"id":"x"}},"b":{"kind":"MODEL","parent":"a"}}}}}"#;
        assert!(bad(circle).contains("circle"));
        let cut = r#"{"format":"repackshot-project","schema":2,"state":{"scene":{"nodes":{
            "a":{"kind":"PART","parent":null,"mesh":{"id":"x"}}}}},"meshes":[{"id":"x","glb":"Z2xURg=="}]}"#;
        assert!(bad(cut).contains("a mesh of the project"));
    }
}
