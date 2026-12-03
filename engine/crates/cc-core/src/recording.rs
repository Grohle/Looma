//! How a garment moved, frame after frame, as it was simulated: what playing it needs and no more.
//!
//! Every point is kept to a tenth of a millimetre about the middle of its frame, and in the file as how
//! far it went since the frame before, which is a byte for most. Like a drape, it only means something for
//! the mesh it was made on.

use crate::base64;
use crate::figure::Pose;
use crate::json::Json;
use crate::math::{v3, Vec3};
use std::sync::Arc;

/// The most frames, and the most numbers kept altogether (256 MB).
pub const MAX_FRAMES: usize = 18_000;
pub const MAX_NUMBERS: usize = 128_000_000;
const STEP: f32 = 0.1;

#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    middle: Vec3,
    /// Three for each point, in tenths of a millimetre from the middle.
    points: Vec<i16>,
    /// How the mannequin stood.
    pub pose: Arc<Pose>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub fps: f32,
    pub triangles: u32,
    pub checksum: u32,
    pub shots: Vec<Shot>,
}

impl Recording {
    pub fn new(fps: f32, triangles: u32, checksum: u32) -> Recording {
        Recording { fps, triangles, checksum, shots: Vec::new() }
    }

    pub fn points(&self) -> usize {
        self.shots.first().map_or(0, |s| s.points.len() / 3)
    }

    pub fn bytes(&self) -> usize {
        self.shots.iter().map(|s| s.points.len() * 2).sum()
    }

    /// Adds a frame; `false` when there is no room for it, or it is of another mesh.
    pub fn push(&mut self, positions: &[Vec3], pose: &Pose) -> bool {
        let other = !self.shots.is_empty() && self.points() != positions.len();
        let full =
            self.shots.len() >= MAX_FRAMES || (self.shots.len() + 1) * positions.len() * 3 > MAX_NUMBERS;
        if other || full || positions.is_empty() || !positions.iter().all(|p| p.is_finite()) {
            return false;
        }
        let (lo, hi) = positions.iter().fold((positions[0], positions[0]), |(l, h), &p| (l.min(p), h.max(p)));
        let middle = (lo + hi) * 0.5;
        let near = |v: f32| (v / STEP).round().clamp(-32_767.0, 32_767.0) as i16;
        let points = positions.iter().flat_map(|&p| {
            let d = p - middle;
            [near(d.x), near(d.y), near(d.z)]
        });
        // The pose is nearly always that of the frame before: one is kept for all of them.
        let last = self.shots.last().map(|s| &s.pose).filter(|p| ***p == *pose);
        let pose = last.cloned().unwrap_or_else(|| Arc::new(pose.clone()));
        self.shots.push(Shot { middle, points: points.collect(), pose });
        true
    }

    /// Where the points are at a frame; between two, between where they were.
    pub fn at(&self, frame: f32) -> Option<(Vec<Vec3>, Pose)> {
        let last = self.shots.len().checked_sub(1)?;
        let frame = frame.clamp(0.0, last as f32);
        let (i, t) = (frame as usize, frame.fract());
        let (a, b) = (&self.shots[i], &self.shots[(i + 1).min(last)]);
        let place = |s: &Shot, k: usize| {
            s.middle
                + v3(f32::from(s.points[k]), f32::from(s.points[k + 1]), f32::from(s.points[k + 2])) * STEP
        };
        let positions = (0..a.points.len()).step_by(3);
        let positions =
            positions.map(|k| if t > 0.0 { place(a, k).lerp(place(b, k), t) } else { place(a, k) });
        let pose = if t > 0.0 && a.pose != b.pose { a.pose.toward(&b.pose, t) } else { (*a.pose).clone() };
        Some((positions.collect(), pose))
    }

    pub fn to_json(&self) -> Json {
        let mut bytes = Vec::new();
        let mut before: &[i16] = &[];
        for s in &self.shots {
            [s.middle.x, s.middle.y, s.middle.z].iter().for_each(|v| bytes.extend(v.to_le_bytes()));
            for (k, &v) in s.points.iter().enumerate() {
                let moved = i32::from(v) - i32::from(before.get(k).copied().unwrap_or(0));
                // Small numbers of either sign, seven bits at a time.
                let mut n = ((moved << 1) ^ (moved >> 31)) as u32;
                while n > 127 {
                    bytes.push(n as u8 | 128);
                    n >>= 7;
                }
                bytes.push(n as u8);
            }
            before = &s.points;
        }
        // The poses, each with the frame it starts at.
        let poses =
            self.shots.iter().enumerate().filter(|(i, s)| *i == 0 || self.shots[i - 1].pose != s.pose);
        let poses = poses.map(|(i, s)| Json::obj().with("from", i.into()).with("pose", s.pose.to_json()));
        Json::obj()
            .with("fps", self.fps.into())
            .with("triangles", self.triangles.into())
            .with("checksum", self.checksum.into())
            .with("frames", self.shots.len().into())
            .with("points", self.points().into())
            .with("poses", Json::Arr(poses.collect()))
            .with("data", Json::str(base64::encode(&bytes)))
    }

    /// One that does not hold together is nothing: it can be recorded again.
    pub fn read(json: &Json) -> Option<Recording> {
        let count = |key: &str| json.get(key).and_then(Json::as_u32).map(|n| n as usize);
        let (frames, points) = (count("frames")?, count("points")?);
        let fps = json.get("fps")?.as_f32().filter(|f| (1.0..=240.0).contains(f))?;
        let fits = (1..=MAX_FRAMES).contains(&frames) && points > 0;
        if !fits || frames.checked_mul(points)?.checked_mul(3)? > MAX_NUMBERS {
            return None;
        }
        let bytes = base64::decode(json.get("data")?.as_str()?).ok()?;
        // Every number takes a byte at least: a file that claims more than it holds asks for no memory.
        if bytes.len() < frames * (12 + points * 3) {
            return None;
        }
        let poses = json.get("poses")?.as_array()?;
        let mut poses = poses.iter().map(|p| {
            let pose = Pose::read(p.get("pose")?, "recording.poses").ok()?;
            Some((p.get("from")?.as_u32()? as usize, Arc::new(pose)))
        });
        let mut next = Some(poses.next()??);
        let mut pose = next.clone().filter(|p| p.0 == 0)?.1;
        let mut at = 0;
        let mut r = Recording::new(fps, json.get("triangles")?.as_u32()?, json.get("checksum")?.as_u32()?);
        for frame in 0..frames {
            if next.as_ref().is_some_and(|n| n.0 == frame) {
                pose = next.take()?.1;
                next = match poses.next() {
                    Some(n) => Some(n?),
                    None => None,
                };
            }
            let mut middle = [0.0f32; 3];
            for m in &mut middle {
                *m = f32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?);
                at += 4;
            }
            if middle.iter().any(|m| !m.is_finite() || m.abs() > 100_000.0) {
                return None;
            }
            let mut list = Vec::with_capacity(points * 3);
            for k in 0..points * 3 {
                let (mut n, mut shift) = (0u32, 0);
                loop {
                    let b = *bytes.get(at)?;
                    at += 1;
                    n |= u32::from(b & 127) << shift;
                    shift += 7;
                    if b < 128 {
                        break;
                    }
                    if shift > 21 {
                        return None;
                    }
                }
                let moved = (n >> 1) as i32 ^ -((n & 1) as i32);
                let before = r.shots.last().map_or(0, |s| i32::from(s.points[k]));
                list.push(i16::try_from(before + moved).ok()?);
            }
            r.shots.push(Shot {
                middle: v3(middle[0], middle[1], middle[2]),
                points: list,
                pose: pose.clone(),
            });
        }
        (at == bytes.len()).then_some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving(frames: usize) -> Recording {
        let mut r = Recording::new(30.0, 8, 77);
        let bent = Pose::of(&[(3, [20.0, 0.0, 0.0])]);
        let still = Pose::default();
        for f in 0..frames {
            let t = f as f32;
            let points: Vec<Vec3> = (0..50)
                .map(|i| v3(i as f32 * 20.0 + t * 1.23, 900.0 - t * t * 0.1, (t * 0.3).sin() * 90.0))
                .collect();
            assert!(r.push(&points, if f < 5 { &bent } else { &still }));
        }
        r
    }

    #[test]
    fn it_is_kept_to_a_tenth_of_a_millimetre_and_read_back_the_same() {
        let r = moving(12);
        for (f, i) in [(0usize, 0usize), (7, 49), (11, 20)] {
            let t = f as f32;
            let at = r.at(t).unwrap().0[i];
            let was = v3(i as f32 * 20.0 + t * 1.23, 900.0 - t * t * 0.1, (t * 0.3).sin() * 90.0);
            assert!(at.distance(was) < 0.1, "{at:?} {was:?}");
        }
        let (a, b, m) = (r.at(3.0).unwrap().0[9], r.at(4.0).unwrap().0[9], r.at(3.5).unwrap().0[9]);
        assert!(m.distance(a.lerp(b, 0.5)) < 1e-3);
        assert!(
            r.at(4.0).unwrap().1 != r.at(5.0).unwrap().1 && r.at(99.0).unwrap().0 == r.at(11.0).unwrap().0
        );
        let text = r.to_json().to_compact();
        assert_eq!(Recording::read(&Json::parse(&text).unwrap()).unwrap(), r);
        // Well under the twelve bytes a point would take.
        assert!(text.len() < 12 * 50 * 12 * 4 / 3, "{}", text.len());
    }

    #[test]
    fn a_damaged_one_is_nothing_and_another_mesh_is_not_added() {
        let mut r = moving(4);
        assert!(
            !r.push(&[Vec3::ZERO; 3], &Pose::default())
                && !r.push(&[v3(f32::NAN, 0.0, 0.0); 50], &Pose::default())
        );
        let good = r.to_json();
        for (key, wrong) in
            [("frames", 5u32), ("points", 49), ("fps", 0), ("frames", 4_000_000_000), ("frames", 0)]
        {
            assert!(
                Recording::read(&{
                    let mut j = good.clone();
                    j.set(key, wrong.into());
                    j
                })
                .is_none(),
                "{key} {wrong}"
            );
        }
        assert!(Recording::read(&Json::obj()).is_none());
    }
}
