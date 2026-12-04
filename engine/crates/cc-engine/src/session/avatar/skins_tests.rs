use super::*;
use cc_core::math::v3;

fn run(s: &mut Session, id: &str, args: &str) -> Json {
    s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {}", e.message))
}

fn fails(s: &mut Session, id: &str, args: &str) -> CommandError {
    let before = s.doc().clone();
    let e = s.execute(id, &Json::parse(args).unwrap()).expect_err(id);
    assert_eq!(s.doc(), &before, "{id} {args} changed the garment");
    e
}

fn session() -> Session {
    let mut s = Session::new();
    s.body_cell = 14.0;
    s
}

fn reopened(s: &mut Session) {
    let text = s.save();
    let mut other = session();
    other.load(&text).unwrap();
    assert_eq!(other.doc(), s.doc());
}

fn joint_at(s: &mut Session, key: &str) -> Vec3 {
    let joints = run(s, "avatar.joints", "{}");
    let list = joints.get("joints").and_then(Json::as_array).unwrap();
    let j = list.iter().find(|j| j.get("key").and_then(Json::as_str) == Some(key)).unwrap();
    let p = j.get("at").and_then(Json::as_array).unwrap();
    v3(p[0].as_f32().unwrap(), p[1].as_f32().unwrap(), p[2].as_f32().unwrap())
}

/// How Mixamo names the built-in skeleton's joints.
const MIXAMO: [&str; JOINT_COUNT] = [
    "Hips",
    "Spine",
    "Spine2",
    "Neck",
    "Head",
    "LeftShoulder",
    "LeftArm",
    "LeftForeArm",
    "LeftHand",
    "LeftHandThumb1",
    "LeftHandIndex1",
    "LeftHandMiddle1",
    "LeftHandRing1",
    "LeftHandPinky1",
    "LeftUpLeg",
    "LeftLeg",
    "LeftFoot",
    "LeftToeBase",
    "RightShoulder",
    "RightArm",
    "RightForeArm",
    "RightHand",
    "RightHandThumb1",
    "RightHandIndex1",
    "RightHandMiddle1",
    "RightHandRing1",
    "RightHandPinky1",
    "RightUpLeg",
    "RightLeg",
    "RightFoot",
    "RightToeBase",
];

/// The built-in mannequin as it stands now, written as a glTF file with a skin of its own: Mixamo's
/// names, a joint for each of its roles where it is, and each point following the role its bones play.
fn as_skinned_glb(s: &mut Session) -> String {
    let mesh = s.body_mesh().clone();
    let rig = cc_sim::human::rig();
    let mut role_of_bone: Vec<Option<usize>> = vec![None; rig.bones.len()];
    for r in 0..JOINT_COUNT {
        role_of_bone[rig.place(&cc_sim::pose::bone_of(r))] = Some(r);
    }
    for b in 0..rig.bones.len() {
        if role_of_bone[b].is_none() {
            role_of_bone[b] = Some(rig.bones[b].parent.and_then(|p| role_of_bone[p]).unwrap_or(0));
        }
    }
    let at: Vec<Vec3> = (0..JOINT_COUNT).map(|r| joint_at(s, JOINTS[r].key)).collect();
    let mut bin: Vec<u8> = Vec::new();
    for p in &mesh.positions {
        for c in [p.x, p.y, p.z] {
            bin.extend(c.to_le_bytes());
        }
    }
    let index_at = bin.len();
    for t in &mesh.triangles {
        for i in t {
            bin.extend(i.to_le_bytes());
        }
    }
    let joints_at = bin.len();
    let mut shares: Vec<[f32; 4]> = Vec::new();
    for w in &rig.weights {
        let mut parts = [0f32; JOINT_COUNT];
        for &(b, part) in w {
            parts[role_of_bone[b as usize].unwrap()] += part as f32 / 255.0;
        }
        let mut top: Vec<(usize, f32)> = parts.iter().copied().enumerate().filter(|p| p.1 > 0.0).collect();
        top.sort_by(|a, b| b.1.total_cmp(&a.1));
        top.resize(4, (0, 0.0));
        for (j, _) in &top {
            bin.extend((*j as u16).to_le_bytes());
        }
        shares.push([top[0].1, top[1].1, top[2].1, top[3].1]);
    }
    let weights_at = bin.len();
    for w in &shares {
        for c in w {
            bin.extend(c.to_le_bytes());
        }
    }
    let n = mesh.positions.len();
    let view = |offset: usize, length: usize| {
        format!(r#"{{"buffer":0,"byteOffset":{offset},"byteLength":{length}}}"#)
    };
    let (lo, hi) = mesh.bounds();
    let mut nodes = vec![r#"{"mesh":0,"skin":0}"#.to_string()];
    for r in 0..JOINT_COUNT {
        let parent = JOINTS[r].parent;
        let local = if r == 0 { at[0] } else { at[r] - at[parent] };
        let children: Vec<String> =
            (1..JOINT_COUNT).filter(|&c| JOINTS[c].parent == r).map(|c| (c + 1).to_string()).collect();
        nodes.push(format!(
            r#"{{"name":"mixamorig:{}","translation":[{},{},{}],"children":[{}]}}"#,
            MIXAMO[r],
            local.x,
            local.y,
            local.z,
            children.join(",")
        ));
    }
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0,1]}}],"nodes":[{}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"JOINTS_0":2,"WEIGHTS_0":3}},"indices":1}}]}}],"skins":[{{"joints":[{}]}}],"buffers":[{{"byteLength":{}}}],"bufferViews":[{},{},{},{}],"accessors":[{{"bufferView":0,"componentType":5126,"count":{n},"type":"VEC3","min":[{},{},{}],"max":[{},{},{}]}},{{"bufferView":1,"componentType":5125,"count":{},"type":"SCALAR"}},{{"bufferView":2,"componentType":5123,"count":{n},"type":"VEC4"}},{{"bufferView":3,"componentType":5126,"count":{n},"type":"VEC4"}}]}}"#,
        nodes.join(","),
        (1..=JOINT_COUNT).map(|j| j.to_string()).collect::<Vec<_>>().join(","),
        bin.len(),
        view(0, index_at),
        view(index_at, joints_at - index_at),
        view(joints_at, weights_at - joints_at),
        view(weights_at, bin.len() - weights_at),
        lo.x,
        lo.y,
        lo.z,
        hi.x,
        hi.y,
        hi.z,
        mesh.triangles.len() * 3,
    );
    let mut json = json.into_bytes();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut glb: Vec<u8> = Vec::new();
    glb.extend(b"glTF");
    glb.extend(2u32.to_le_bytes());
    glb.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
    glb.extend((json.len() as u32).to_le_bytes());
    glb.extend(0x4E4F_534Au32.to_le_bytes());
    glb.extend(&json);
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(0x004E_4942u32.to_le_bytes());
    glb.extend(&bin);
    cc_core::base64::encode(&glb)
}

#[test]
fn a_body_with_a_skeleton_of_its_own_is_mapped_and_posed_with_it() {
    let mut source = session();
    run(&mut source, "avatar.joint", r#"{"joint":"left-shoulder","side":30,"symmetric":true}"#);
    run(&mut source, "avatar.joint", r#"{"joint":"left-elbow","bend":25,"symmetric":true}"#);
    run(&mut source, "avatar.joint", r#"{"joint":"left-thigh","side":8,"symmetric":true}"#);
    let data = as_skinned_glb(&mut source);
    let mut s = session();
    assert_eq!(fails(&mut s, "avatar.map-auto", "{}").code, "refused");
    run(&mut s, "avatar.import", &format!(r#"{{"data":"{data}","name":"model.glb","unit":"mm"}}"#));
    let bones = s.doc().avatar.figure.bones.clone().expect("the skeleton came in");
    assert_eq!(bones.joints.len(), JOINT_COUNT);
    assert_eq!(bones.weights.len(), s.doc().avatar.custom.as_ref().unwrap().positions.len());
    let hand = bones.joints.iter().find(|j| j.name == "mixamorig:LeftHand").unwrap().at;
    // Brought in, the body was stood in the middle of the room, and the skeleton with it.
    let shift = s.body_mesh().positions[0] - source.body_mesh().positions[0];
    let wrist = joint_at(&mut source, "left-wrist") + shift;
    assert!(hand.distance(wrist) < 1.0, "the joints stand where the file puts them: {hand:?} {wrist:?}");
    // Not all roles played: the built-in skeleton would be given, unless its own is asked for.
    assert_eq!(fails(&mut s, "avatar.rig", r#"{"own":true}"#).code, "refused");
    // By hand, both sides at once; then all of them by their names.
    run(
        &mut s,
        "avatar.map-joint",
        r#"{"role":"left-elbow","joint":"mixamorig:LeftForeArm","symmetric":true}"#,
    );
    let m = s.doc().avatar.figure.mapping;
    assert_eq!((m[7], m[20]), (Some(7), Some(20)));
    assert_eq!(
        fails(&mut s, "avatar.map-joint", r#"{"role":"head","joint":"mixamorig:Tail"}"#).code,
        "bad-argument"
    );
    let all = run(&mut s, "avatar.map-auto", "{}");
    assert_eq!(all.get("ready").and_then(Json::as_bool), Some(true));
    for (r, k) in s.doc().avatar.figure.mapping.iter().enumerate() {
        assert_eq!(*k, Some(r as u16), "{} plays {}", MIXAMO[r], JOINTS[r].key);
    }
    // The roles kept in a file, and back.
    let file =
        run(&mut s, "avatar.save-mapping", "{}").get("text").and_then(Json::as_str).unwrap().to_string();
    run(&mut s, "avatar.map-joint", r#"{"role":"head"}"#);
    run(&mut s, "avatar.load-mapping", &Json::obj().with("text", Json::str(&file)).to_compact());
    assert_eq!(s.doc().avatar.figure.mapping[4], Some(4));
    let bad = file.replace("mixamorig:Head", "mixamorig:Skull");
    assert_eq!(
        fails(&mut s, "avatar.load-mapping", &Json::obj().with("text", Json::str(&bad)).to_compact()).code,
        "refused"
    );
    reopened(&mut s);

    // Given its own skeleton: nothing moves, and it stands as it came.
    let before = s.body_mesh().clone();
    run(&mut s, "avatar.rig", "{}");
    let now = s.body_mesh().clone();
    let off = now.positions.iter().zip(&before.positions).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
    assert!(off < 2.0, "the body moved {off} mm");
    let turns = s.doc().avatar.figure.pose.turns;
    assert!(
        (turns[6][1] - 30.0).abs() < 6.0 && (turns[7][0] - 25.0).abs() < 6.0,
        "{:?} {:?}",
        turns[6],
        turns[7]
    );
    for key in ["left-wrist", "right-knee", "head"] {
        let (a, b) = (joint_at(&mut source, key), joint_at(&mut s, key));
        assert!(a.distance(b) < 6.0, "{key} stands at {b:?}, the file's at {a:?}");
    }
    reopened(&mut s);
    // Posed as the mannequin it came from, it goes where that one goes, skin and all.
    for (id, args) in
        [("avatar.pose", r#"{"pose":"t"}"#), ("avatar.joint", r#"{"joint":"right-knee","bend":60}"#)]
    {
        run(&mut source, id, args);
        run(&mut s, id, args);
    }
    for key in ["left-wrist", "right-ankle", "head"] {
        let (a, b) = (joint_at(&mut source, key), joint_at(&mut s, key));
        assert!(a.distance(b) < 15.0, "{key}: {a:?} and {b:?}");
    }
    let mut far: Vec<f32> = s
        .body_mesh()
        .positions
        .iter()
        .zip(&source.body_mesh().positions)
        .map(|(a, b)| a.distance(*b))
        .collect();
    far.sort_by(f32::total_cmp);
    assert!(
        far[far.len() / 2] < 6.0 && far[far.len() * 99 / 100] < 25.0,
        "median {} p99 {}",
        far[far.len() / 2],
        far[far.len() * 99 / 100]
    );
    // And back to the stance it came in.
    run(&mut s, "avatar.registered-pose", "{}");
    let back = s.body_mesh().clone();
    let off = back.positions.iter().zip(&before.positions).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
    assert!(off < 2.0, "back, it is {off} mm off");
    assert_eq!(fails(&mut s, "avatar.map-auto", "{}").code, "refused");
    reopened(&mut s);
    // A file whose own skeleton is damaged, or whose roles name joints it lacks, is refused.
    let text = s.save();
    let at = text.find("\"bones\": \"").or_else(|| text.find("\"bones\":\"")).expect("the skeleton is kept");
    assert!(session().load(&format!("{}{}", &text[..at + 10], &text[at + 22..])).is_err());
    let wrong = text.replacen("\"left-wrist\": 8", "\"left-wrist\": 800", 1).replacen(
        "\"left-wrist\":8",
        "\"left-wrist\":800",
        1,
    );
    assert_ne!(wrong, text);
    assert!(session().load(&wrong).unwrap_err().to_string().contains("mapping"));
}
