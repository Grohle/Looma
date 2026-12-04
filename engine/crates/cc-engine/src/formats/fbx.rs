//! The draped garment as an FBX scene (`cc_core::fbx` writes the file): a model and a mesh for each
//! part, with its normals and the places of its pictures, a material for each fabric with its colour,
//! and the colour picture of each, as a file beside the scene. Millimetres, y up.

use crate::mesh3d::{Part, Picture};
use cc_core::fbx::{write_binary, write_text, Node, Value};

fn s(text: &str) -> Value {
    Value::Str(text.to_string())
}

/// A name with its class, as FBX joins them.
fn named(name: &str, class: &str) -> Value {
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    Value::Str(format!("{clean}\u{0}\u{1}{class}"))
}

fn p(name: &str, kind: &str, flag: &str, values: Vec<Value>) -> Node {
    let mut all = vec![s(name), s(kind), s(""), s(flag)];
    all.extend(values);
    Node::new("P", all)
}

fn int(name: &str, value: i32) -> Node {
    Node::new(name, vec![Value::I32(value)])
}

fn text(name: &str, value: &str) -> Node {
    Node::new(name, vec![s(value)])
}

/// The scene's nodes.
pub fn scene(title: &str, parts: &[Part], pictures: &[Picture]) -> Vec<Node> {
    let mut next: i64 = 1_000_000;
    let mut id = || {
        next += 1;
        next
    };
    let header = Node::new("FBXHeaderExtension", Vec::new())
        .with(int("FBXHeaderVersion", 1003))
        .with(int("FBXVersion", cc_core::fbx::VERSION as i32))
        .with(text("Creator", &format!("Looma {}", cc_core::VERSION)));
    let axes = Node::new("Properties70", Vec::new())
        .with(p("UpAxis", "int", "", vec![Value::I32(1)]))
        .with(p("UpAxisSign", "int", "", vec![Value::I32(1)]))
        .with(p("FrontAxis", "int", "", vec![Value::I32(2)]))
        .with(p("FrontAxisSign", "int", "", vec![Value::I32(1)]))
        .with(p("CoordAxis", "int", "", vec![Value::I32(0)]))
        .with(p("CoordAxisSign", "int", "", vec![Value::I32(1)]))
        // Centimetres in one unit of the file: the unit is the millimetre.
        .with(p("UnitScaleFactor", "double", "", vec![Value::F64(0.1)]))
        .with(p("OriginalUnitScaleFactor", "double", "", vec![Value::F64(0.1)]));
    let settings = Node::new("GlobalSettings", Vec::new()).with(int("Version", 1000)).with(axes);
    let mut objects = Node::new("Objects", Vec::new());
    let mut links = Node::new("Connections", Vec::new());
    let link = |links: &mut Node, a: i64, b: i64| {
        links.children.push(Node::new("C", vec![s("OO"), Value::I64(a), Value::I64(b)]))
    };
    let mut materials: Vec<(String, i64)> = Vec::new();
    let mut textures: Vec<(usize, i64)> = Vec::new();
    let (mut models, mut geometries) = (0, 0);
    for part in parts.iter().filter(|p| !p.triangles.is_empty()) {
        let (geometry, model) = (id(), id());
        let mut g =
            Node::new("Geometry", vec![Value::I64(geometry), named(&part.name, "Geometry"), s("Mesh")]);
        g = g.with(Node::new(
            "Vertices",
            vec![Value::F64s(part.positions.iter().flat_map(|v| [v.x, v.y, v.z].map(f64::from)).collect())],
        ));
        let corners: Vec<i32> =
            part.triangles.iter().flat_map(|t| [t[0] as i32, t[1] as i32, !(t[2] as i32)]).collect();
        g = g
            .with(Node::new("PolygonVertexIndex", vec![Value::I32s(corners)]))
            .with(int("GeometryVersion", 124));
        let normals = Node::new("LayerElementNormal", vec![Value::I32(0)])
            .with(int("Version", 101))
            .with(text("Name", ""))
            .with(text("MappingInformationType", "ByVertice"))
            .with(text("ReferenceInformationType", "Direct"))
            .with(Node::new(
                "Normals",
                vec![Value::F64s(part.normals.iter().flat_map(|n| [n.x, n.y, n.z].map(f64::from)).collect())],
            ));
        g = g.with(normals);
        let mut layer = Node::new("Layer", vec![Value::I32(0)]).with(int("Version", 100)).with(
            Node::new("LayerElement", Vec::new())
                .with(text("Type", "LayerElementNormal"))
                .with(int("TypedIndex", 0)),
        );
        if part.uv.len() == part.positions.len() {
            // FBX has v up, as OBJ does.
            let uv = Node::new("LayerElementUV", vec![Value::I32(0)])
                .with(int("Version", 101))
                .with(text("Name", "UVMap"))
                .with(text("MappingInformationType", "ByVertice"))
                .with(text("ReferenceInformationType", "Direct"))
                .with(Node::new(
                    "UV",
                    vec![Value::F64s(
                        part.uv.iter().flat_map(|t| [f64::from(t.x), 1.0 - f64::from(t.y)]).collect(),
                    )],
                ));
            g = g.with(uv);
            layer = layer.with(
                Node::new("LayerElement", Vec::new())
                    .with(text("Type", "LayerElementUV"))
                    .with(int("TypedIndex", 0)),
            );
        }
        let all_same = Node::new("LayerElementMaterial", vec![Value::I32(0)])
            .with(int("Version", 101))
            .with(text("Name", ""))
            .with(text("MappingInformationType", "AllSame"))
            .with(text("ReferenceInformationType", "IndexToDirect"))
            .with(Node::new("Materials", vec![Value::I32s(vec![0])]));
        g = g.with(all_same);
        layer = layer.with(
            Node::new("LayerElement", Vec::new())
                .with(text("Type", "LayerElementMaterial"))
                .with(int("TypedIndex", 0)),
        );
        g = g.with(layer);
        let m = Node::new("Model", vec![Value::I64(model), named(&part.name, "Model"), s("Mesh")])
            .with(int("Version", 232))
            .with(Node::new("Properties70", Vec::new()))
            .with(Node::new("Shading", vec![Value::Bool(true)]))
            .with(text("Culling", "CullingOff"));
        objects.children.push(g);
        objects.children.push(m);
        link(&mut links, model, 0);
        link(&mut links, geometry, model);
        (models, geometries) = (models + 1, geometries + 1);
        // One material for each look, shared by the parts that have it.
        let key = format!("{}|{:?}|{}|{:?}", part.material, part.color, part.opacity, part.pictures[0]);
        let material = match materials.iter().find(|m| m.0 == key) {
            Some(m) => m.1,
            None => {
                let mid = id();
                let [r, gr, b] = part.color.map(f64::from);
                let props = Node::new("Properties70", Vec::new())
                    .with(p("DiffuseColor", "Color", "A", vec![Value::F64(r), Value::F64(gr), Value::F64(b)]))
                    .with(p("DiffuseFactor", "Number", "A", vec![Value::F64(1.0)]))
                    .with(p(
                        "SpecularFactor",
                        "Number",
                        "A",
                        vec![Value::F64(f64::from(1.0 - part.roughness) * 0.5)],
                    ))
                    .with(p(
                        "Shininess",
                        "Number",
                        "A",
                        vec![Value::F64(f64::from((1.0 - part.roughness) * 100.0))],
                    ))
                    .with(p(
                        "TransparencyFactor",
                        "Number",
                        "A",
                        vec![Value::F64(f64::from(1.0 - part.opacity))],
                    ))
                    .with(p("Opacity", "double", "", vec![Value::F64(f64::from(part.opacity))]));
                objects.children.push(
                    Node::new("Material", vec![Value::I64(mid), named(&part.material, "Material"), s("")])
                        .with(int("Version", 102))
                        .with(text("ShadingModel", "phong"))
                        .with(int("MultiLayer", 0))
                        .with(props),
                );
                if let Some(k) = part.pictures[0] {
                    let tid = match textures.iter().find(|t| t.0 == k) {
                        Some(t) => t.1,
                        None => {
                            let (tid, vid) = (id(), id());
                            let file = &pictures[k].name;
                            objects.children.push(
                                Node::new("Video", vec![Value::I64(vid), named(file, "Video"), s("Clip")])
                                    .with(text("Type", "Clip"))
                                    .with(text("FileName", file))
                                    .with(text("RelativeFilename", file)),
                            );
                            objects.children.push(
                                Node::new("Texture", vec![Value::I64(tid), named(file, "Texture"), s("")])
                                    .with(text("Type", "TextureVideoClip"))
                                    .with(int("Version", 202))
                                    .with(Node::new("TextureName", vec![named(file, "Texture")]))
                                    .with(text("FileName", file))
                                    .with(text("RelativeFilename", file)),
                            );
                            link(&mut links, vid, tid);
                            textures.push((k, tid));
                            tid
                        }
                    };
                    links.children.push(Node::new(
                        "C",
                        vec![s("OP"), Value::I64(tid), Value::I64(mid), s("DiffuseColor")],
                    ));
                }
                materials.push((key, mid));
                mid
            }
        };
        link(&mut links, material, model);
    }
    let count = |kind: &str, n: usize| Node::new("ObjectType", vec![s(kind)]).with(int("Count", n as i32));
    let definitions = Node::new("Definitions", Vec::new())
        .with(int("Version", 100))
        .with(int("Count", (models + geometries + materials.len() + 2 * textures.len()) as i32))
        .with(count("Model", models))
        .with(count("Geometry", geometries))
        .with(count("Material", materials.len()))
        .with(count("Texture", textures.len()))
        .with(count("Video", textures.len()));
    let documents = Node::new("Documents", Vec::new()).with(int("Count", 1)).with(
        Node::new("Document", vec![Value::I64(id()), s(title), s("Scene")])
            .with(Node::new("RootNode", vec![Value::I64(0)])),
    );
    vec![header, settings, documents, Node::new("References", Vec::new()), definitions, objects, links]
}

/// The scene as a file: binary, or the readable text form.
pub fn write(title: &str, parts: &[Part], pictures: &[Picture], readable: bool) -> Vec<u8> {
    let nodes = scene(title, parts, pictures);
    if readable {
        write_text(&nodes, &format!("Looma {}: millimetres, y up", cc_core::VERSION)).into_bytes()
    } else {
        write_binary(&nodes)
    }
}
