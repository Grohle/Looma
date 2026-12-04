//! The camera's movement as a glTF 2.0 file, for another 3D program to replay it, and the animated camera of
//! such a file read back as keys. Written from the Khronos glTF 2.0 specification: a JSON document whose
//! binary data travels inside it as a data URI, or a GLB holding both.

use super::Session;
use crate::command::{CommandError, CommandResult};
use crate::render::Camera;
use cc_core::base64;
use cc_core::json::Json;
use cc_core::math::{v3, Vec3};
use cc_core::stage::{Key, Target, Way, MAX_FRAMES};

/// The longest a movement is written or read: an hour.
const LONGEST: f32 = 3600.0;
const FLOAT: u32 = 5126;

/// A rotation as x, y, z, w.
type Quat = [f32; 4];

fn quat_of(right: Vec3, up: Vec3, back: Vec3) -> Quat {
    // The columns are where the camera's own x, y and z go; it looks along its -z.
    let (m00, m11, m22) = (right.x, up.y, back.z);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(up.z - back.y) / s, (back.x - right.z) / s, (right.y - up.x) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (up.x + right.y) / s, (back.x + right.z) / s, (up.z - back.y) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(up.x + right.y) / s, 0.25 * s, (back.y + up.z) / s, (back.x - right.z) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(back.x + right.z) / s, (back.y + up.z) / s, 0.25 * s, (right.y - up.x) / s]
    };
    let n = q.iter().map(|c| c * c).sum::<f32>().sqrt().max(1e-12);
    q.map(|c| c / n)
}

/// Where a rotation takes a direction.
fn turn(q: Quat, v: Vec3) -> Vec3 {
    let u = v3(q[0], q[1], q[2]);
    let w = q[3];
    u * (2.0 * u.dot(v)) + v * (w * w - u.dot(u)) + u.cross(v) * (2.0 * w)
}

fn floats_json(list: &[f32]) -> Json {
    Json::Arr(list.iter().map(|&x| Json::f32(x)).collect())
}

impl Session {
    /// The camera at every whole frame from its first key to its last, as a glTF file.
    pub(super) fn camera_gltf(&self) -> CommandResult {
        let t = &self.doc.stage.timeline;
        let frames: Vec<f32> = t
            .row(Target::Camera)
            .iter()
            .flat_map(|r| &r.layers)
            .flat_map(|l| &l.keys)
            .map(|k| k.frame)
            .collect();
        if frames.is_empty() {
            return Err(CommandError::refused("the camera has no keys to export"));
        }
        let fps = t.fps;
        let first = frames.iter().copied().fold(f32::INFINITY, f32::min).floor();
        let last = frames.iter().copied().fold(0.0f32, f32::max).ceil().min(first + LONGEST * fps);
        let (mut times, mut places, mut turns) = (Vec::new(), Vec::new(), Vec::new());
        let start = self.camera_at(first).unwrap_or(self.seeing.look.camera);
        let mut f = first;
        while f <= last + 1e-3 {
            let c = self.camera_at(f).unwrap_or(start);
            let (eye, right, up, forward) = c.frame();
            times.push(f / fps);
            places.extend([eye.x, eye.y, eye.z].map(|v| v / 1000.0));
            turns.extend(quat_of(right, up, -forward));
            f += 1.0;
        }
        let n = times.len();
        let mut bytes = Vec::with_capacity(n * 32);
        for x in times.iter().chain(&places).chain(&turns) {
            bytes.extend(x.to_le_bytes());
        }
        let view = |offset: usize, length: usize| {
            Json::obj()
                .with("buffer", 0u32.into())
                .with("byteOffset", offset.into())
                .with("byteLength", length.into())
        };
        let accessor = |view: u32, kind: &str| {
            Json::obj()
                .with("bufferView", view.into())
                .with("componentType", FLOAT.into())
                .with("count", n.into())
                .with("type", Json::str(kind))
        };
        let (lo, hi) = (times[0], times[n - 1]);
        let aspect = self.doc.stage.studio.width / self.doc.stage.studio.height.max(1.0);
        let gltf = Json::obj()
            .with(
                "asset",
                Json::obj().with("version", Json::str("2.0")).with("generator", Json::str("Looma")),
            )
            .with("scene", 0u32.into())
            .with("scenes", Json::Arr(vec![Json::obj().with("nodes", Json::Arr(vec![0u32.into()]))]))
            .with(
                "nodes",
                Json::Arr(vec![Json::obj()
                    .with("name", Json::str("Camera"))
                    .with("camera", 0u32.into())
                    .with("translation", floats_json(&places[..3]))
                    .with("rotation", floats_json(&turns[..4]))]),
            )
            .with(
                "cameras",
                Json::Arr(vec![Json::obj().with("type", Json::str("perspective")).with(
                    "perspective",
                    Json::obj()
                        .with("yfov", Json::f32(start.fov.to_radians()))
                        .with("aspectRatio", Json::f32(aspect))
                        .with("znear", Json::f32(0.01)),
                )]),
            )
            .with(
                "buffers",
                Json::Arr(vec![Json::obj().with("byteLength", bytes.len().into()).with(
                    "uri",
                    Json::str(format!("data:application/octet-stream;base64,{}", base64::encode(&bytes))),
                )]),
            )
            .with("bufferViews", Json::Arr(vec![view(0, n * 4), view(n * 4, n * 12), view(n * 16, n * 16)]))
            .with(
                "accessors",
                Json::Arr(vec![
                    accessor(0, "SCALAR").with("min", floats_json(&[lo])).with("max", floats_json(&[hi])),
                    accessor(1, "VEC3"),
                    accessor(2, "VEC4"),
                ]),
            )
            .with(
                "animations",
                Json::Arr(vec![Json::obj()
                    .with("name", Json::str("Camera"))
                    .with(
                        "samplers",
                        Json::Arr(vec![
                            Json::obj()
                                .with("input", 0u32.into())
                                .with("output", 1u32.into())
                                .with("interpolation", Json::str("LINEAR")),
                            Json::obj()
                                .with("input", 0u32.into())
                                .with("output", 2u32.into())
                                .with("interpolation", Json::str("LINEAR")),
                        ]),
                    )
                    .with(
                        "channels",
                        Json::Arr(vec![
                            Json::obj().with("sampler", 0u32.into()).with(
                                "target",
                                Json::obj().with("node", 0u32.into()).with("path", Json::str("translation")),
                            ),
                            Json::obj().with("sampler", 1u32.into()).with(
                                "target",
                                Json::obj().with("node", 0u32.into()).with("path", Json::str("rotation")),
                            ),
                        ]),
                    )]),
            );
        Ok(Json::obj()
            .with("text", Json::str(gltf.to_compact()))
            .with("extension", Json::str("gltf"))
            .with("frames", n.into()))
    }

    /// Keys for the camera from the first animated camera of a glTF or GLB file; the camera's keys are
    /// replaced, unless nothing in the file can be used.
    pub(super) fn read_camera_gltf(&mut self, file: &[u8]) -> CommandResult {
        let (json, bin) = split(file)?;
        let gltf =
            Json::parse(&json).map_err(|e| CommandError::refused(format!("the file is not glTF: {e}")))?;
        let list = |k: &str| gltf.get(k).and_then(Json::as_array).unwrap_or(&[]);
        let nodes = list("nodes");
        let node = nodes.iter().position(|n| n.get("camera").is_some());
        let node = node.ok_or_else(|| CommandError::refused("the file has no camera"))?;
        let buffers: Vec<Vec<u8>> = list("buffers")
            .iter()
            .enumerate()
            .map(|(i, b)| match b.get("uri").and_then(Json::as_str) {
                Some(uri) => uri
                    .split_once(";base64,")
                    .filter(|(head, _)| head.starts_with("data:"))
                    .and_then(|(_, data)| base64::decode(data).ok())
                    .ok_or_else(|| {
                        CommandError::refused(
                            "the file's data is in another file: export it as one .gltf or .glb",
                        )
                    }),
                None if i == 0 => {
                    bin.clone().ok_or_else(|| CommandError::refused("the file's buffer is missing"))
                }
                None => Err(CommandError::refused("the file's buffer is missing")),
            })
            .collect::<Result<_, _>>()?;
        let floats = |index: usize, width: usize| -> Result<Vec<f32>, CommandError> {
            let bad = || CommandError::refused("an accessor of the file cannot be read");
            let a = list("accessors").get(index).ok_or_else(bad)?;
            if a.get("componentType").and_then(Json::as_u32) != Some(FLOAT) {
                return Err(CommandError::refused("only cameras moved by floating point numbers are read"));
            }
            let count = a.get("count").and_then(Json::as_u32).ok_or_else(bad)? as usize;
            let v = list("bufferViews")
                .get(a.get("bufferView").and_then(Json::as_u32).ok_or_else(bad)? as usize)
                .ok_or_else(bad)?;
            let data =
                buffers.get(v.get("buffer").and_then(Json::as_u32).unwrap_or(0) as usize).ok_or_else(bad)?;
            let at = v.get("byteOffset").and_then(Json::as_u32).unwrap_or(0) as usize
                + a.get("byteOffset").and_then(Json::as_u32).unwrap_or(0) as usize;
            let stride = v.get("byteStride").and_then(Json::as_u32).map_or(width * 4, |s| s as usize);
            if count > 1_000_000 || at + stride * count.saturating_sub(1) + width * 4 > data.len() {
                return Err(bad());
            }
            Ok((0..count)
                .flat_map(|i| (0..width).map(move |k| (i, k)))
                .map(|(i, k)| {
                    let p = at + i * stride + k * 4;
                    f32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]])
                })
                .collect())
        };
        // Each path moved: its times and its values. STEP and CUBICSPLINE are taken as straight lines.
        let mut tracks: [Option<(Vec<f32>, Vec<f32>)>; 2] = [None, None];
        for anim in list("animations") {
            let samplers = anim.get("samplers").and_then(Json::as_array).unwrap_or(&[]);
            for ch in anim.get("channels").and_then(Json::as_array).unwrap_or(&[]) {
                let target = ch.get("target");
                if target.and_then(|t| t.get("node")).and_then(Json::as_u32) != Some(node as u32) {
                    continue;
                }
                let (slot, width) = match target.and_then(|t| t.get("path")).and_then(Json::as_str) {
                    Some("translation") => (0, 3),
                    Some("rotation") => (1, 4),
                    _ => continue,
                };
                if tracks[slot].is_some() {
                    continue;
                }
                let s = samplers.get(ch.get("sampler").and_then(Json::as_u32).unwrap_or(u32::MAX) as usize);
                let s = s.ok_or_else(|| CommandError::refused("a channel of the file has no sampler"))?;
                let (input, output) =
                    (s.get("input").and_then(Json::as_u32), s.get("output").and_then(Json::as_u32));
                let (Some(input), Some(output)) = (input, output) else { continue };
                let times = floats(input as usize, 1)?;
                let mut values = floats(output as usize, width)?;
                if s.get("interpolation").and_then(Json::as_str) == Some("CUBICSPLINE") {
                    // Three per time: in-tangent, value, out-tangent. The value is kept.
                    values = values.chunks(width * 3).flat_map(|c| c[width..width * 2].to_vec()).collect();
                }
                if values.len() == times.len() * width {
                    tracks[slot] = Some((times, values));
                }
            }
        }
        let own = &nodes[node];
        let fixed = |k: &str, n: usize, or: &[f32]| -> Vec<f32> {
            own.get(k)
                .and_then(Json::as_array)
                .filter(|l| l.len() == n)
                .map_or(or.to_vec(), |l| l.iter().map(|x| x.as_f32().unwrap_or(0.0)).collect())
        };
        let sample = |track: &Option<(Vec<f32>, Vec<f32>)>, width: usize, t: f32, or: &[f32]| -> Vec<f32> {
            let Some((times, values)) = track else { return or.to_vec() };
            let i = times.partition_point(|&x| x <= t);
            let get = |j: usize| values[j * width..(j + 1) * width].to_vec();
            if i == 0 {
                return get(0);
            }
            if i >= times.len() {
                return get(times.len() - 1);
            }
            let (a, b) = (times[i - 1], times[i]);
            let k = if b > a { (t - a) / (b - a) } else { 0.0 };
            let (p, mut q) = (get(i - 1), get(i));
            if width == 4 && p.iter().zip(&q).map(|(x, y)| x * y).sum::<f32>() < 0.0 {
                q.iter_mut().for_each(|x| *x = -*x);
            }
            let mut out: Vec<f32> = p.iter().zip(&q).map(|(x, y)| x + (y - x) * k).collect();
            if width == 4 {
                let n = out.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
                out.iter_mut().for_each(|x| *x /= n);
            }
            out
        };
        let (place0, turn0) =
            (fixed("translation", 3, &[0.0, 0.0, 0.0]), fixed("rotation", 4, &[0.0, 0.0, 0.0, 1.0]));
        let mut times: Vec<f32> = tracks
            .iter()
            .flatten()
            .flat_map(|(t, _)| t.iter().copied())
            .filter(|t| (0.0..=LONGEST).contains(t))
            .collect();
        times.sort_by(f32::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        let fps = self.doc.stage.timeline.fps;
        times.retain(|t| t * fps <= MAX_FRAMES);
        if times.is_empty() {
            return Err(CommandError::refused("the camera of the file does not move within the hour"));
        }
        let distance = self.seeing.look.camera.distance;
        self.doc.stage.timeline.rows.retain(|r| r.target != Target::Camera);
        for &t in &times {
            let p = sample(&tracks[0], 3, t, &place0);
            let q = sample(&tracks[1], 4, t, &turn0);
            let eye = v3(p[0], p[1], p[2]) * 1000.0;
            let forward = turn([q[0], q[1], q[2], q[3]], v3(0.0, 0.0, -1.0)).normalized();
            let aim = eye + forward * distance;
            let back = -forward;
            let c = Camera {
                target: aim,
                yaw: back.x.atan2(back.z).to_degrees(),
                pitch: back.y.clamp(-1.0, 1.0).asin().to_degrees(),
                distance,
                ..self.seeing.look.camera
            };
            let frame = t * fps;
            for (property, value) in [
                ("aim", [c.target.x, c.target.y, c.target.z]),
                ("orbit", [c.yaw, c.pitch, 0.0]),
                ("distance", [c.distance, 0.0, 0.0]),
            ] {
                self.layer_mut(Target::Camera, property)?.put(Key {
                    frame,
                    value,
                    way: Way::Linear,
                    slopes: None,
                });
            }
            let tl = &mut self.doc.stage.timeline;
            tl.length = tl.length.max(frame.ceil());
        }
        Ok(Json::obj().with("keys", times.len().into()))
    }
}

/// The JSON of a glTF file and, for a GLB, its binary chunk.
fn split(file: &[u8]) -> Result<(String, Option<Vec<u8>>), CommandError> {
    if !file.starts_with(b"glTF") {
        return String::from_utf8(file.to_vec())
            .map(|t| (t, None))
            .map_err(|_| CommandError::refused("the file is neither glTF nor GLB"));
    }
    let word =
        |at: usize| file.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (mut at, mut json, mut bin) = (12, None, None);
    while let (Some(length), Some(kind)) = (word(at), word(at + 4)) {
        let data = file
            .get(at + 8..at + 8 + length)
            .ok_or_else(|| CommandError::refused("the GLB file is cut short"))?;
        match kind {
            0x4E4F_534A => json = Some(String::from_utf8_lossy(data).into_owned()),
            0x004E_4942 => bin = Some(data.to_vec()),
            _ => {}
        }
        at += 8 + length;
    }
    Ok((json.ok_or_else(|| CommandError::refused("the GLB file has no JSON"))?, bin))
}
