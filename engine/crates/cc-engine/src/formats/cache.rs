//! How the garment moved, for other programs: the recorded frames as a vertex cache over a mesh written
//! with it, in the Point Cache 2 format (`.pc2`, little-endian) or in MDD (big-endian, with the time of
//! each frame), or as one OBJ file for each frame. Millimetres, y up, the points in the order of the
//! mesh beside them. Written from the public descriptions of the formats.

use cc_core::math::Vec3;
use std::fmt::Write as _;

/// Point Cache 2: a header, then every point of every frame.
pub fn pc2(frames: &[Vec<Vec3>]) -> Vec<u8> {
    let points = frames.first().map_or(0, Vec::len);
    let mut out = b"POINTCACHE2\0".to_vec();
    out.extend_from_slice(&1i32.to_le_bytes());
    out.extend_from_slice(&(points as i32).to_le_bytes());
    out.extend_from_slice(&0f32.to_le_bytes());
    // Frames a sample: one, the cache has every frame.
    out.extend_from_slice(&1f32.to_le_bytes());
    out.extend_from_slice(&(frames.len() as i32).to_le_bytes());
    for f in frames {
        for p in f {
            out.extend([p.x, p.y, p.z].into_iter().flat_map(f32::to_le_bytes));
        }
    }
    out
}

/// MDD: the frames and points, the time of each frame in seconds, then every point, big-endian.
pub fn mdd(frames: &[Vec<Vec3>], fps: f32) -> Vec<u8> {
    let points = frames.first().map_or(0, Vec::len);
    let mut out = Vec::new();
    out.extend_from_slice(&(frames.len() as i32).to_be_bytes());
    out.extend_from_slice(&(points as i32).to_be_bytes());
    for k in 0..frames.len() {
        out.extend_from_slice(&(k as f32 / fps.max(1.0)).to_be_bytes());
    }
    for f in frames {
        for p in f {
            out.extend([p.x, p.y, p.z].into_iter().flat_map(f32::to_be_bytes));
        }
    }
    out
}

/// One frame as OBJ: the points, and the triangles of each piece as a group of its own.
pub fn obj(
    positions: &[Vec3],
    pieces: &[(String, std::ops::Range<usize>)],
    triangles: &[[u32; 3]],
) -> String {
    let mut out = format!("# Looma {}\n# units: millimetres, y up\n", cc_core::VERSION);
    for p in positions {
        let _ = writeln!(out, "v {} {} {}", p.x, p.y, p.z);
    }
    for (name, range) in pieces {
        let _ = writeln!(out, "g {}", crate::export::slug(name));
        for t in &triangles[range.clone()] {
            let _ = writeln!(out, "f {} {} {}", t[0] + 1, t[1] + 1, t[2] + 1);
        }
    }
    out
}

/// What a Point Cache 2 file holds: its frames, each with its points.
pub fn read_pc2(bytes: &[u8]) -> Option<Vec<Vec<Vec3>>> {
    let word = |at: usize| bytes.get(at..at + 4).map(|b| [b[0], b[1], b[2], b[3]]);
    if bytes.get(..12) != Some(b"POINTCACHE2\0") {
        return None;
    }
    let points = i32::from_le_bytes(word(16)?) as usize;
    let count = i32::from_le_bytes(word(28)?) as usize;
    if bytes.len() != 32 + count.checked_mul(points)?.checked_mul(12)? {
        return None;
    }
    let f = |at: usize| f32::from_le_bytes(word(at).unwrap_or([0; 4]));
    Some(
        (0..count)
            .map(|k| {
                (0..points)
                    .map(|i| {
                        let at = 32 + (k * points + i) * 12;
                        cc_core::math::v3(f(at), f(at + 4), f(at + 8))
                    })
                    .collect()
            })
            .collect(),
    )
}
