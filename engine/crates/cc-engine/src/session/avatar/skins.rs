//! A body brought from a file with a skeleton of its own (a glTF skin): its joints, which of them plays
//! which role of the built-in skeleton (recognised by their names, or chosen by hand, on one side or
//! both), the mapping kept in a file, and the body given that skeleton, its own weights kept.

use super::super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::figure::{joint_index, Bones, Mapping, JOINTS, JOINT_COUNT, REQUIRED};
use cc_core::json::Json;
use cc_core::math::{v3, Vec3};
use cc_core::meshio::{self, FileJoint, TriMesh};
use std::sync::Arc;

const MAPPING_FILE: &str = "looma-mapping";

/// The skeleton a body file came with, put where `import::body` put the body: turned upright, in
/// millimetres, on the floor. Nothing when the file has none, or when its points cannot be matched to
/// the body's one for one.
pub fn bones_of(name: &str, bytes: &[u8], up: &str, mesh: &TriMesh) -> Option<Arc<Bones>> {
    let gltf = bytes.starts_with(b"glTF")
        || name.to_ascii_lowercase().ends_with(".gltf")
        || name.to_ascii_lowercase().ends_with(".glb");
    if !gltf {
        return None;
    }
    let skin = meshio::read_skin(bytes).ok()??;
    let raw = meshio::read(name, bytes).ok()?;
    if skin.weights.len() != raw.positions.len() {
        return None;
    }
    // The points the body keeps are those its triangles use, in their order.
    let mut used = vec![false; raw.positions.len()];
    let count = used.len();
    for t in raw.triangles.iter().filter(|t| t.iter().all(|&i| (i as usize) < count)) {
        for &i in t {
            used[i as usize] = true;
        }
    }
    let kept: Vec<usize> = (0..used.len()).filter(|&i| used[i]).collect();
    if kept.len() != mesh.positions.len() || kept.is_empty() {
        return None;
    }
    let turn = |p: Vec3| if up == "z" { v3(p.x, p.z, -p.y) } else { p };
    let turned: Vec<Vec3> = kept.iter().map(|&i| turn(raw.positions[i])).collect();
    let span = |ps: &mut dyn Iterator<Item = f32>| {
        ps.fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)))
    };
    let (a, b) = (span(&mut turned.iter().map(|p| p.y)), span(&mut mesh.positions.iter().map(|p| p.y)));
    let factor = (b.1 - b.0) / (a.1 - a.0).max(1e-9);
    let offset = mesh.positions[0] - turned[0] * factor;
    let last = turned.len() - 1;
    if (turned[last] * factor + offset).distance(mesh.positions[last]) > 0.5 {
        return None;
    }
    let joints = skin
        .joints
        .iter()
        .map(|j| FileJoint { name: j.name.clone(), parent: j.parent, at: turn(j.at) * factor + offset })
        .collect();
    let weights = kept
        .iter()
        .map(|&i| {
            skin.weights[i]
                .iter()
                .map(|&(j, w)| (j, (w * 65535.0).round().clamp(0.0, 65535.0) as u16))
                .collect()
        })
        .collect();
    Some(Arc::new(Bones { joints, weights }))
}

/// A joint's name made plain: lower case, without what exporters put before it, letters and digits only.
fn plain(name: &str) -> String {
    let low = name.to_ascii_lowercase();
    let low = low.rsplit(':').next().unwrap_or(&low).to_string();
    let low = ["cc_base_", "def-", "org-", "mch-", "bip01 ", "bip001 "]
        .iter()
        .fold(low, |n, p| n.strip_prefix(p).map_or(n.clone(), str::to_string));
    low.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// Which side a joint is on by its name, and its name without the side: Left/Right, L_/R_, _L/_R, .L/.R,
/// or a small l or r before a capital (lShldrBend).
fn side_of(name: &str) -> (Option<bool>, String) {
    let bare = name.rsplit(':').next().unwrap_or(name);
    let mut chars = bare.chars();
    if let (Some(first @ ('l' | 'r')), Some(second)) = (chars.next(), chars.next()) {
        if second.is_ascii_uppercase() {
            return (Some(first == 'l'), plain(&bare[1..]));
        }
    }
    let mut low = bare.to_ascii_lowercase();
    for p in ["cc_base_", "def-", "org-", "mch-"] {
        if let Some(rest) = low.strip_prefix(p) {
            low = rest.to_string();
        }
    }
    if let Some(at) = low.find("left") {
        return (Some(true), plain(&format!("{}{}", &low[..at], &low[at + 4..])));
    }
    if let Some(at) = low.find("right") {
        return (Some(false), plain(&format!("{}{}", &low[..at], &low[at + 5..])));
    }
    for (l, r) in [("l_", "r_"), ("l.", "r.")] {
        if let Some(rest) = low.strip_prefix(l) {
            return (Some(true), plain(rest));
        }
        if let Some(rest) = low.strip_prefix(r) {
            return (Some(false), plain(rest));
        }
    }
    for (l, r) in [("_l", "_r"), (".l", ".r")] {
        if let Some(rest) = low.strip_suffix(l) {
            return (Some(true), plain(rest));
        }
        if let Some(rest) = low.strip_suffix(r) {
            return (Some(false), plain(rest));
        }
    }
    (None, plain(&low))
}

/// The names each role goes by in the usual skeletons (Mixamo, Unreal and MetaHuman, Daz Genesis,
/// Character Creator, Blender's), without their side.
fn names_of(role: usize) -> &'static [&'static str] {
    match role.min(JOINTS[role].mirror) {
        0 => &["hips", "pelvis", "hip"],
        1 => &["spine", "spine01", "spine1", "abdomen", "abdomenlower", "spinelower", "waist"],
        2 => &[
            "spine2",
            "spine02",
            "spine03",
            "chest",
            "chestupper",
            "chestlower",
            "upperchest",
            "spine3",
            "spineupper",
        ],
        3 => &["neck", "neck01", "neck1", "necklower", "necktwist01"],
        4 => &["head"],
        5 => &["shoulder", "clavicle", "collar", "collarbone"],
        6 => &["arm", "upperarm", "shldrbend", "shldr", "uparm", "upperarm01"],
        7 => &["forearm", "lowerarm", "forearmbend", "elbow"],
        8 => &["hand", "wrist"],
        9 => &["handthumb1", "thumb1", "thumb01", "thumb"],
        10 => &["handindex1", "index1", "index01", "index", "carpal1"],
        11 => &["handmiddle1", "middle1", "middle01", "mid1", "middle"],
        12 => &["handring1", "ring1", "ring01", "ring"],
        13 => &["handpinky1", "pinky1", "pinky01", "pinky", "little1", "little"],
        14 => &["upleg", "thigh", "upperleg", "thighbend", "thigh01"],
        15 => &["leg", "calf", "shin", "lowerleg", "knee", "calf01"],
        16 => &["foot", "ankle"],
        17 => &["toebase", "toes", "toe", "ball", "toe01"],
        _ => &[],
    }
}

/// The joint of a skeleton that plays a role, by name.
fn recognise(joints: &[FileJoint], role: usize) -> Option<usize> {
    let left = JOINTS[role].mirror;
    let want_side = if left == role { None } else { Some(role < left) };
    for name in names_of(role) {
        let found = joints.iter().position(|j| {
            let (side, bare) = side_of(&j.name);
            side == want_side && bare == *name
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// The name of the joint on the other side: the side's word or letter swapped.
fn mirror_name(name: &str) -> Option<String> {
    let swaps = [
        ("Left", "Right"),
        ("left", "right"),
        ("LEFT", "RIGHT"),
        ("L_", "R_"),
        ("_L", "_R"),
        (".L", ".R"),
        ("_l", "_r"),
        (".l", ".r"),
        ("l_", "r_"),
    ];
    for (a, b) in swaps {
        if name.contains(a) {
            return Some(name.replacen(a, b, 1));
        }
        if name.contains(b) {
            return Some(name.replacen(b, a, 1));
        }
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some('l'), Some(c)) if c.is_ascii_uppercase() => Some(format!("r{}", &name[1..])),
        (Some('r'), Some(c)) if c.is_ascii_uppercase() => Some(format!("l{}", &name[1..])),
        _ => None,
    }
}

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

impl Session {
    fn bones(&self) -> Result<Arc<Bones>, CommandError> {
        if self.doc.avatar.figure.rig.is_some() {
            return Err(refused(
                "the body has been given its skeleton already; import it again to map its joints anew",
            ));
        }
        self.doc.avatar.figure.bones.clone().ok_or_else(|| {
            refused("this mannequin brought no skeleton of its own: only a glTF file with a skin does")
        })
    }

    pub(super) fn edit_skins(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let result = match id {
            "avatar.map-joint" => self.map_joint(a),
            "avatar.map-auto" => self.map_auto(),
            "avatar.load-mapping" => self.load_mapping(a),
            "avatar.registered-pose" => self.back_to_registered(),
            _ => return None,
        };
        Some(result)
    }

    pub(super) fn query_skins(&mut self, id: &str) -> Option<CommandResult> {
        let result = match id {
            "avatar.file-joints" => self.file_joints(),
            "avatar.save-mapping" => self.bones().map(|bones| {
                let mut m = Json::obj();
                for (joint, k) in JOINTS.iter().zip(&self.doc.avatar.figure.mapping) {
                    if let Some(k) = k {
                        m.set(joint.key, Json::str(&bones.joints[*k as usize].name));
                    }
                }
                let text = Json::obj()
                    .with("format", Json::str(MAPPING_FILE))
                    .with("schema", 1u32.into())
                    .with(MAPPING_FILE, m);
                Json::obj().with("text", Json::str(text.to_pretty())).with("extension", Json::str("lmap"))
            }),
            _ => return None,
        };
        Some(result)
    }

    fn map_joint(&mut self, a: &Args<'_>) -> CommandResult {
        let bones = self.bones()?;
        let role =
            a.choice("role")?.and_then(joint_index).ok_or_else(|| CommandError::bad("unknown role"))?;
        let joint = match a.text("joint")? {
            None | Some("") => None,
            Some(name) => Some(
                bones
                    .joints
                    .iter()
                    .position(|j| j.name == name)
                    .ok_or_else(|| CommandError::bad(format!("the skeleton has no joint '{name}'")))?,
            ),
        };
        let mapping = &mut self.doc.avatar.figure.mapping;
        mapping[role] = joint.map(|k| k as u16);
        let other = JOINTS[role].mirror;
        // Its namesake on the other side, when the skeleton has one; otherwise that side stays as it is.
        if a.flag("symmetric")?.unwrap_or(false) && other != role {
            match joint {
                None => mapping[other] = None,
                Some(k) => {
                    let name = mirror_name(&bones.joints[k].name);
                    if let Some(found) =
                        name.and_then(|name| bones.joints.iter().position(|j| j.name == name))
                    {
                        mapping[other] = Some(found as u16);
                    }
                }
            }
        }
        self.file_joints()
    }

    fn map_auto(&mut self) -> CommandResult {
        let bones = self.bones()?;
        let mut mapping: Mapping = [None; JOINT_COUNT];
        for (role, slot) in mapping.iter_mut().enumerate() {
            *slot = recognise(&bones.joints, role).map(|k| k as u16);
        }
        let missing: Vec<&str> =
            REQUIRED.iter().filter(|&&r| mapping[r].is_none()).map(|&r| JOINTS[r].key).collect();
        if missing.len() == REQUIRED.len() {
            return Err(refused(
                "none of the skeleton's joints was recognised by its name; map them by hand",
            ));
        }
        self.doc.avatar.figure.mapping = mapping;
        self.file_joints()
    }

    fn load_mapping(&mut self, a: &Args<'_>) -> CommandResult {
        let bones = self.bones()?;
        let json = Json::parse(a.text("text")?.unwrap_or(""))
            .map_err(|e| refused(&format!("the file is not readable: {e}")))?;
        if json.get("format").and_then(Json::as_str) != Some(MAPPING_FILE) {
            return Err(refused("this is not a mapping of joints"));
        }
        let Some(Json::Obj(fields)) = json.get(MAPPING_FILE) else {
            return Err(refused("the file maps nothing"));
        };
        let mut mapping: Mapping = [None; JOINT_COUNT];
        for (key, value) in fields {
            let role =
                joint_index(key).ok_or_else(|| refused(&format!("'{key}' is not a role of the skeleton")))?;
            let name = value.as_str().unwrap_or("");
            let k = bones.joints.iter().position(|j| j.name == name).ok_or_else(|| {
                refused(&format!("this body's skeleton has no joint '{name}': the file is for another one"))
            })?;
            mapping[role] = Some(k as u16);
        }
        self.doc.avatar.figure.mapping = mapping;
        self.file_joints()
    }

    fn back_to_registered(&mut self) -> CommandResult {
        let Some(pose) = self.doc.avatar.figure.registered.clone() else {
            return Err(refused("the body was not given its skeleton, so it has no stance to go back to"));
        };
        let before = self.doc.avatar.figure.pose.clone();
        self.doc.avatar.figure.pose = pose;
        self.pieces_follow(&before);
        Ok(Json::obj())
    }

    /// The body's own joints, where they are, and which plays which role; the roles, and those needed.
    fn file_joints(&mut self) -> CommandResult {
        let Some(bones) = self.doc.avatar.figure.bones.clone() else {
            return Err(refused(
                "this mannequin brought no skeleton of its own: only a glTF file with a skin does",
            ));
        };
        let mapping = self.doc.avatar.figure.mapping;
        let joints = bones
            .joints
            .iter()
            .map(|j| {
                Json::obj()
                    .with("name", Json::str(&j.name))
                    .with("parent", j.parent.map_or(Json::Null, |p| (p as u32).into()))
                    .with("at", Json::Arr(vec![j.at.x.into(), j.at.y.into(), j.at.z.into()]))
            })
            .collect();
        let roles = JOINTS
            .iter()
            .enumerate()
            .map(|(r, joint)| {
                Json::obj()
                    .with("key", Json::str(joint.key))
                    .with(
                        "title",
                        Json::obj().with("en", Json::str(joint.title.0)).with("es", Json::str(joint.title.1)),
                    )
                    .with("required", REQUIRED.contains(&r).into())
                    .with(
                        "joint",
                        mapping[r].map_or(Json::Null, |k| Json::str(&bones.joints[k as usize].name)),
                    )
            })
            .collect();
        let ready = REQUIRED.iter().all(|&r| mapping[r].is_some());
        Ok(Json::obj()
            .with("joints", Json::Arr(joints))
            .with("roles", Json::Arr(roles))
            .with("ready", ready.into())
            .with("rigged", self.doc.avatar.figure.rig.is_some().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_and_names_are_told_as_the_usual_skeletons_write_them() {
        for (name, side, bare) in [
            ("mixamorig:LeftForeArm", Some(true), "forearm"),
            ("upperarm_r", Some(false), "upperarm"),
            ("lShldrBend", Some(true), "shldrbend"),
            ("CC_Base_R_Thigh", Some(false), "thigh"),
            ("DEF-forearm.L", Some(true), "forearm"),
            ("mixamorig:Hips", None, "hips"),
            ("spine_03", None, "spine03"),
        ] {
            assert_eq!(side_of(name), (side, bare.to_string()), "{name}");
        }
        assert_eq!(mirror_name("mixamorig:LeftHand").as_deref(), Some("mixamorig:RightHand"));
        assert_eq!(mirror_name("calf_l").as_deref(), Some("calf_r"));
        assert_eq!(mirror_name("rShin").as_deref(), Some("lShin"));
        assert_eq!(mirror_name("Hips"), None);
    }
}
