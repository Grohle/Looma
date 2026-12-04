//! glTF 2.0 in its text form, with everything inside it: the binary container `mesh3d::glb` writes,
//! opened up, its buffer written into the JSON as a `data:` address. Images stay where the buffer has
//! them, so the one file is all there is.

use cc_core::json::Json;

/// The text form of a GLB file: the same scene, with its buffer embedded.
pub fn from_glb(glb: &[u8]) -> Result<String, String> {
    let word = |at: usize| -> Result<u32, String> {
        let b = glb.get(at..at + 4).ok_or("the binary glTF is cut short")?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if glb.get(..4) != Some(b"glTF") || word(4)? != 2 {
        return Err("it is not binary glTF 2.0".to_string());
    }
    let json_len = word(12)? as usize;
    if word(16)? != 0x4E4F_534A {
        return Err("the binary glTF does not start with its JSON".to_string());
    }
    let json = glb.get(20..20 + json_len).ok_or("the binary glTF is cut short")?;
    let text = std::str::from_utf8(json).map_err(|_| "the JSON of the glTF is not UTF-8")?;
    let mut root = Json::parse(text.trim_end_matches([' ', '\0'])).map_err(|e| e.to_string())?;
    let at = 20 + json_len;
    let bin = if glb.len() >= at + 8 && word(at + 4)? == 0x004E_4942 {
        let len = word(at)? as usize;
        glb.get(at + 8..at + 8 + len).ok_or("the binary glTF is cut short")?
    } else {
        &[][..]
    };
    if let Some(Json::Arr(buffers)) = root.get("buffers").cloned() {
        let mut buffers = buffers;
        if let Some(first) = buffers.first_mut() {
            let uri = format!("data:application/octet-stream;base64,{}", cc_core::base64::encode(bin));
            first.set("uri", Json::str(uri));
        }
        root.set("buffers", Json::Arr(buffers));
    }
    Ok(root.to_pretty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_form_holds_the_same_scene_and_its_bytes() {
        let part = crate::mesh3d::Part {
            name: "square".into(),
            positions: vec![
                cc_core::math::v3(0.0, 0.0, 0.0),
                cc_core::math::v3(100.0, 0.0, 0.0),
                cc_core::math::v3(100.0, 100.0, 0.0),
            ],
            normals: vec![cc_core::math::v3(0.0, 0.0, 1.0); 3],
            uv: Vec::new(),
            triangles: vec![[0, 1, 2]],
            color: [0.5, 0.2, 0.1],
            roughness: 0.7,
            material: "cotton".into(),
            cloth: true,
            pattern: None,
            printed: false,
            metalness: 0.0,
            opacity: 1.0,
            emission: [0.0; 3],
            pictures: [None; 3],
            clear: false,
        };
        let glb = crate::mesh3d::glb("test", &[part], &[]);
        let text = from_glb(&glb).unwrap();
        let json = Json::parse(&text).unwrap();
        let uri = json.get("buffers").unwrap().as_array().unwrap()[0].get("uri").unwrap().as_str().unwrap();
        let bytes =
            cc_core::base64::decode(uri.strip_prefix("data:application/octet-stream;base64,").unwrap())
                .unwrap();
        let length =
            json.get("buffers").unwrap().as_array().unwrap()[0].get("byteLength").unwrap().as_f64().unwrap();
        assert_eq!(bytes.len(), length as usize);
        // Read back as a model, the triangle is there, in metres.
        let mesh = cc_core::meshio::read("a.gltf", text.as_bytes()).unwrap();
        assert_eq!(mesh.triangles.len(), 1);
        let (lo, hi) = mesh.bounds();
        assert!(((hi.x - lo.x) - 0.1).abs() < 1e-6, "{lo:?} {hi:?}");
        assert!(from_glb(b"glTX").is_err());
    }
}
