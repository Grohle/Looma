//! The skeleton a glTF file may carry with its mesh (its "skin"): the joints, where each stands, which
//! carries which, and how much each point of the mesh follows each of them.
//!
//! The points are given in the very order `read` puts the mesh's, before unused ones are taken out:
//! the scene is walked the same way, and a mesh's positions are written once however many of its
//! primitives share them.

use super::*;

/// A joint of a file's skeleton, standing where the file puts it, in the file's units and axes.
#[derive(Clone, Debug, PartialEq)]
pub struct FileJoint {
    pub name: String,
    /// The joint that carries it, as an index into the same list.
    pub parent: Option<usize>,
    pub at: Vec3,
}

/// A file's skeleton and how its mesh follows it.
#[derive(Clone, Debug, PartialEq)]
pub struct FileSkin {
    pub joints: Vec<FileJoint>,
    /// Per point of the mesh, the joints it follows and how much; empty for a point no joint moves.
    pub weights: Vec<Vec<(u16, f32)>>,
}

/// How many joints a skeleton may have.
pub const MAX_JOINTS: usize = 1024;

pub fn skin_limit() -> usize {
    MAX_JOINTS
}

const VEC4: &str = "VEC4";

/// Element `i` of a VEC4 accessor of whole numbers (joints) or of shares (weights).
fn four(a: &Accessor<'_>, i: usize, shares: bool, at: &str) -> Result<[f32; 4], MeshError> {
    let raw = a.element(i).ok_or_else(|| fail(GLTF, At::Item(at), format!("element {i} is missing")))?;
    let mut out = [0.0f32; 4];
    for (k, slot) in out.iter_mut().enumerate() {
        *slot = match a.component {
            UNSIGNED_BYTE => raw[k] as f32 / if shares { 255.0 } else { 1.0 },
            UNSIGNED_SHORT => {
                u16::from_le_bytes([raw[2 * k], raw[2 * k + 1]]) as f32 / if shares { 65535.0 } else { 1.0 }
            }
            FLOAT if shares => {
                f32::from_le_bytes([raw[4 * k], raw[4 * k + 1], raw[4 * k + 2], raw[4 * k + 3]])
            }
            _ => {
                let what = if shares {
                    "its weights are not floats, bytes or shorts"
                } else {
                    "its joints are not bytes or shorts"
                };
                return Err(fail(GLTF, At::Item(at), what));
            }
        };
    }
    if !out.iter().all(|v| v.is_finite()) {
        return Err(fail(GLTF, At::Item(at), format!("element {i} is not four finite numbers")));
    }
    Ok(out)
}

/// The skeleton of a glTF file, if it has one.
pub fn read_skin(bytes: &[u8]) -> Result<Option<FileSkin>, MeshError> {
    let Glb { json, bin, .. } = if bytes.starts_with(b"glTF") {
        glb_chunks(bytes)?
    } else {
        Glb { json: without_bom(bytes), json_offset: 0, bin: None }
    };
    let text = std::str::from_utf8(json)
        .map_err(|_| fail(GLTF, At::File, "the description of the model is not UTF-8"))?;
    let root = Json::parse(text).map_err(|e| fail(GLTF, At::Line(e.line), e.message))?;
    let skins = list(&root, "skins", "the model")?;
    if skins.is_empty() {
        return Ok(None);
    }
    let document = Gltf::open(&root, bin)?;
    let nodes = document.nodes;

    // Every joint of every skin, once, in the order the skins name them.
    let mut joint_nodes: Vec<u64> = Vec::new();
    let mut skin_joints: Vec<Vec<usize>> = Vec::new();
    for (s, skin) in skins.iter().enumerate() {
        let mut own = Vec::new();
        for n in index_list(skin, "joints", &format!("skins[{s}]"))? {
            if item(nodes, n).is_none() {
                return Err(fail(GLTF, At::Item(&format!("skins[{s}]")), format!("joint {n} is not a node")));
            }
            let k = match joint_nodes.iter().position(|&j| j == n) {
                Some(k) => k,
                None => {
                    joint_nodes.push(n);
                    joint_nodes.len() - 1
                }
            };
            own.push(k);
        }
        skin_joints.push(own);
    }
    if joint_nodes.len() > MAX_JOINTS {
        return Err(fail(GLTF, At::File, format!("the skeleton has more than {MAX_JOINTS} joints")));
    }

    // The scene, walked as `read` walks it: each node's world, and the meshes in order.
    let scenes = list(&root, "scenes", "the model")?;
    let roots: Vec<u64> =
        match uint(&root, "scene", "the model")?.and_then(|i| item(scenes, i)).or(scenes.first()) {
            Some(scene) => index_list(scene, "nodes", "the scene")?,
            None => {
                let mut is_child = vec![false; nodes.len()];
                for node in nodes {
                    for c in index_list(node, "children", "a node")? {
                        if let Some(flag) = usize::try_from(c).ok().and_then(|c| is_child.get_mut(c)) {
                            *flag = true;
                        }
                    }
                }
                (0..nodes.len() as u64).filter(|&n| !is_child[n as usize]).collect()
            }
        };
    let mut world: Vec<Option<Mat4>> = vec![None; nodes.len()];
    let mut parent: Vec<Option<u64>> = vec![None; nodes.len()];
    let mut meshes: Vec<(u64, u64)> = Vec::new();
    let mut stack: Vec<(u64, Mat4, Option<u64>)> = roots.iter().rev().map(|&n| (n, IDENTITY, None)).collect();
    while let Some((n, above, from)) = stack.pop() {
        let at = format!("nodes[{n}]");
        let Some(node) = item(nodes, n) else {
            return Err(fail(GLTF, At::File, format!("the scene refers to node {n}, which does not exist")));
        };
        if world[n as usize].is_some() {
            return Err(fail(GLTF, At::Item(&at), "it is reached twice: nodes must form a tree"));
        }
        let here = mat_mul(&above, &Gltf::local(node, &at)?);
        world[n as usize] = Some(here);
        parent[n as usize] = from;
        if let Some(mesh) = uint(node, "mesh", &at)? {
            meshes.push((n, mesh));
        }
        for &child in index_list(node, "children", &at)?.iter().rev() {
            stack.push((child, here, Some(n)));
        }
    }

    let joints: Vec<FileJoint> = joint_nodes
        .iter()
        .map(|&n| {
            let node = &nodes[n as usize];
            let mut up = parent[n as usize];
            let mut carrier = None;
            while let Some(p) = up {
                if let Some(k) = joint_nodes.iter().position(|&j| j == p) {
                    carrier = Some(k);
                    break;
                }
                up = parent[p as usize];
            }
            let p = mat_point(&world[n as usize].unwrap_or(IDENTITY), [0.0; 3]);
            let name = node
                .get("name")
                .and_then(Json::as_str)
                .map_or_else(|| format!("joint {n}"), |s| show(s.as_bytes()));
            FileJoint { name, parent: carrier, at: v3(p[0] as f32, p[1] as f32, p[2] as f32) }
        })
        .collect();

    let mut weights: Vec<Vec<(u16, f32)>> = Vec::new();
    for (n, index) in meshes {
        let skin = uint(&nodes[n as usize], "skin", "a node")?.and_then(|s| skin_joints.get(s as usize));
        let Some(mesh) = item(document.meshes, index) else { continue };
        let mut written: Vec<u64> = Vec::new();
        for (p, primitive) in list(mesh, "primitives", "a mesh")?.iter().enumerate() {
            let at = format!("meshes[{index}].primitives[{p}]");
            if !matches!(uint(primitive, "mode", &at)?.unwrap_or(4), 4..=6) {
                continue;
            }
            let Some(attributes) = primitive.get("attributes") else { continue };
            let Some(position) = uint(attributes, "POSITION", &at)? else { continue };
            if written.contains(&position) {
                continue;
            }
            written.push(position);
            let count = document.accessor(position, "VEC3", &at)?.count;
            let pair = match (skin, uint(attributes, "JOINTS_0", &at)?, uint(attributes, "WEIGHTS_0", &at)?) {
                (Some(skin), Some(j), Some(w)) => {
                    Some((skin, document.accessor(j, VEC4, &at)?, document.accessor(w, VEC4, &at)?))
                }
                _ => None,
            };
            for i in 0..count {
                let mut own = Vec::new();
                if let Some((skin, j, w)) = &pair {
                    if j.count != count || w.count != count {
                        return Err(fail(
                            GLTF,
                            At::Item(&at),
                            "its joints and weights are not one per point",
                        ));
                    }
                    let (js, ws) = (four(j, i, false, &at)?, four(w, i, true, &at)?);
                    for (joint, share) in js.into_iter().zip(ws) {
                        if share <= 0.0 {
                            continue;
                        }
                        let k = *skin.get(joint as usize).ok_or_else(|| {
                            fail(
                                GLTF,
                                At::Item(&at),
                                format!("point {i} follows joint {joint}, which its skin does not have"),
                            )
                        })?;
                        own.push((k as u16, share));
                    }
                    let whole: f32 = own.iter().map(|o| o.1).sum();
                    if whole > 0.0 {
                        for o in own.iter_mut() {
                            o.1 /= whole;
                        }
                    }
                }
                weights.push(own);
            }
        }
    }
    Ok(Some(FileSkin { joints, weights }))
}
