//! The draped garment as USD in its text form (`.usda`): a mesh for each part with its normals and the
//! places of its pictures, and a material for each look as a `UsdPreviewSurface`, its colour picture read
//! from a file beside the scene. Millimetres (`metersPerUnit` 0.001), y up. Written from the public
//! description of USD's text form and of its preview material.

use crate::mesh3d::{Part, Picture};
use std::fmt::Write as _;

/// A name USD takes for a prim: letters, digits and `_`, not starting with a digit.
fn prim(name: &str, n: usize) -> String {
    let mut out: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    format!("{out}_{n}")
}

fn list<T>(items: &[T], each: impl Fn(&T) -> String) -> String {
    let mut out = String::with_capacity(items.len() * 24);
    out.push('[');
    for (i, x) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&each(x));
    }
    out.push(']');
    out
}

/// The text of the scene.
pub fn write(title: &str, parts: &[Part], pictures: &[Picture]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "#usda 1.0\n(\n    defaultPrim = \"Garment\"\n    doc = \"{} - Looma {}\"\n    metersPerUnit = 0.001\n    upAxis = \"Y\"\n)\n",
        title.replace(['"', '\\', '\n'], " "),
        cc_core::VERSION
    );
    out.push_str("def Xform \"Garment\" (\n    kind = \"component\"\n)\n{\n");
    let mut looks: Vec<(String, String)> = Vec::new();
    let mut materials = String::new();
    for (n, part) in parts.iter().enumerate().filter(|(_, p)| !p.triangles.is_empty()) {
        let key = format!(
            "{}|{:?}|{}|{}|{:?}",
            part.material, part.color, part.roughness, part.opacity, part.pictures[0]
        );
        let look = match looks.iter().find(|l| l.0 == key) {
            Some(l) => l.1.clone(),
            None => {
                let name = prim(&part.material, looks.len() + 1);
                let [r, g, b] = part.color;
                let path = format!("/Garment/Looks/{name}");
                let _ = writeln!(materials, "        def Material \"{name}\"\n        {{");
                let _ = writeln!(
                    materials,
                    "            token outputs:surface.connect = <{path}/Surface.outputs:surface>"
                );
                let _ = writeln!(materials, "            def Shader \"Surface\"\n            {{");
                let _ = writeln!(materials, "                uniform token info:id = \"UsdPreviewSurface\"");
                match part.pictures[0] {
                    Some(k) => {
                        let _ = writeln!(materials, "                color3f inputs:diffuseColor.connect = <{path}/Picture.outputs:rgb>");
                        let picture = &pictures[k].name;
                        let _ = write!(
                            materials,
                            "                float inputs:roughness = {}\n                float inputs:metallic = {}\n                float inputs:opacity = {}\n                token outputs:surface\n            }}\n",
                            part.roughness, part.metalness, part.opacity
                        );
                        let _ = write!(
                            materials,
                            "            def Shader \"Places\"\n            {{\n                uniform token info:id = \"UsdPrimvarReader_float2\"\n                string inputs:varname = \"st\"\n                float2 outputs:result\n            }}\n"
                        );
                        let _ = write!(
                            materials,
                            "            def Shader \"Picture\"\n            {{\n                uniform token info:id = \"UsdUVTexture\"\n                asset inputs:file = @{picture}@\n                float2 inputs:st.connect = <{path}/Places.outputs:result>\n                token inputs:wrapS = \"repeat\"\n                token inputs:wrapT = \"repeat\"\n                float3 outputs:rgb\n            }}\n"
                        );
                    }
                    None => {
                        let _ = write!(
                            materials,
                            "                color3f inputs:diffuseColor = ({r}, {g}, {b})\n                float inputs:roughness = {}\n                float inputs:metallic = {}\n                float inputs:opacity = {}\n                token outputs:surface\n            }}\n",
                            part.roughness, part.metalness, part.opacity
                        );
                    }
                }
                materials.push_str("        }\n");
                looks.push((key, name.clone()));
                name
            }
        };
        let [r, g, b] = part.color;
        let _ = writeln!(
            out,
            "    def Mesh \"{}\" (\n        prepend apiSchemas = [\"MaterialBindingAPI\"]\n    )\n    {{",
            prim(&part.name, n + 1)
        );
        let _ =
            writeln!(out, "        int[] faceVertexCounts = {}", list(&part.triangles, |_| "3".to_string()));
        let _ = writeln!(
            out,
            "        int[] faceVertexIndices = {}",
            list(&part.triangles, |t| format!("{}, {}, {}", t[0], t[1], t[2]))
        );
        let _ = writeln!(
            out,
            "        point3f[] points = {}",
            list(&part.positions, |p| format!("({}, {}, {})", p.x, p.y, p.z))
        );
        let _ = writeln!(
            out,
            "        normal3f[] normals = {} (\n            interpolation = \"vertex\"\n        )",
            list(&part.normals, |p| format!("({}, {}, {})", p.x, p.y, p.z))
        );
        if part.uv.len() == part.positions.len() {
            // USD has v up.
            let _ = writeln!(
                out,
                "        texCoord2f[] primvars:st = {} (\n            interpolation = \"vertex\"\n        )",
                list(&part.uv, |t| format!("({}, {})", t.x, 1.0 - t.y))
            );
        }
        let _ = writeln!(out, "        color3f[] primvars:displayColor = [({r}, {g}, {b})]");
        let _ = writeln!(out, "        uniform token subdivisionScheme = \"none\"");
        let _ = writeln!(out, "        rel material:binding = </Garment/Looks/{look}>");
        out.push_str("    }\n\n");
    }
    out.push_str("    def Scope \"Looks\"\n    {\n");
    out.push_str(&materials);
    out.push_str("    }\n}\n");
    out
}

/// The meshes of a scene written in USD's text form, read back as positions and triangles: what the
/// tests use to see the file holds what was written.
#[cfg(test)]
pub fn meshes(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for block in text.split("def Mesh").skip(1) {
        let count = |key: &str| {
            let line = block.lines().find(|l| l.trim_start().starts_with(key)).unwrap_or("");
            line.matches('(').count()
        };
        let faces =
            block.lines().find(|l| l.contains("faceVertexCounts")).map_or(0, |l| l.matches('3').count());
        out.push((count("point3f[] points"), faces));
    }
    out
}
