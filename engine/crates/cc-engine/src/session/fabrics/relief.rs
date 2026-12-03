//! The height map of a fabric as real relief in the engine's pictures: the cloth is cut into small triangles
//! and its face is pushed out by the map, as many millimetres as the material says at white. Towards the
//! edges of each piece the relief fades, so that seams stay closed. The fitting room keeps the map as shading.

use super::Session;
use crate::render::Worn;
use crate::session::seeing::Dressed;
use cc_core::image::Pixels;
use cc_core::material::{apply, Affine, Slot};
use cc_core::math::{Vec2, Vec3};
use std::sync::Arc;

/// The most triangles a picture's cloth is cut into.
const MOST: usize = 1_500_000;

/// The cloth of a picture once its relief is raised.
pub struct Raised {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub flat: Vec<Vec2>,
    pub triangles: Vec<[u32; 3]>,
}

/// What raises the face of one run of triangles.
struct Relief {
    map: Arc<Pixels>,
    onto: Affine,
    millimetres: f32,
}

/// How light a picture is at a place (0 to 1 across and down, repeating), blended from four pixels.
fn light_at(p: &Pixels, q: Vec2) -> f32 {
    let (x, y) = (q.x.rem_euclid(1.0) * p.width as f32 - 0.5, q.y.rem_euclid(1.0) * p.height as f32 - 0.5);
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ix, iy) = (ix as i32, iy as i32);
    let l = |dx: i32, dy: i32| {
        let c = p.at(ix + dx, iy + dy);
        (f32::from(c[0]) + f32::from(c[1]) + f32::from(c[2])) / (3.0 * 255.0)
    };
    let top = l(0, 0) + (l(1, 0) - l(0, 0)) * fx;
    let bottom = l(0, 1) + (l(1, 1) - l(0, 1)) * fx;
    top + (bottom - top) * fy
}

impl Session {
    /// The cloth with the relief of the fabrics that have a height map, or nothing when none has. The runs of
    /// `worn`, which are those of `d`, are counted again in the smaller triangles.
    pub(in crate::session) fn raised(&mut self, d: &Dressed, worn: &mut [Worn]) -> Option<Raised> {
        let mut reliefs: Vec<Option<Relief>> = Vec::with_capacity(d.runs.len());
        let mut finest = f32::INFINITY;
        for (run, w) in d.runs.iter().zip(worn.iter()) {
            let fabric = self.doc.fabric(run.fabric).map(|f| f.look.material);
            let relief = match fabric {
                Some(m) if m.height > 0.0 && m.map(Slot::Height).is_some() => {
                    let map = self.textures.pixels(&self.doc.artwork, m.map(Slot::Height));
                    map.map(|map| {
                        // A few small triangles to a pixel of the map at most, and to a repeat at least.
                        finest = finest
                            .min((m.size.x.min(m.size.y) / map.width.max(map.height) as f32).max(0.5) * 2.0);
                        finest = finest.min(m.size.x.min(m.size.y) / 8.0);
                        Relief { map, onto: w.sides[0].onto, millimetres: m.height }
                    })
                }
                _ => None,
            };
            reliefs.push(relief);
        }
        if reliefs.iter().all(Option::is_none) {
            return None;
        }
        // How many times each side of a triangle is cut.
        let edge = {
            let (mut sum, mut n) = (0.0f32, 0.0f32);
            for t in d.triangles.iter().step_by(7) {
                sum += d.positions[t[0] as usize].distance(d.positions[t[1] as usize]);
                n += 1.0;
            }
            sum / n.max(1.0)
        };
        let by_room = ((MOST as f32 / d.triangles.len().max(1) as f32).sqrt().floor() as usize).max(1);
        let n = ((edge / finest.max(0.25)).ceil() as usize).clamp(1, by_room.min(24));
        let mut out =
            Raised { positions: Vec::new(), normals: Vec::new(), flat: Vec::new(), triangles: Vec::new() };
        let small = (n * n) as u32;
        for ((run, w), relief) in d.runs.iter().zip(worn.iter_mut()).zip(&reliefs) {
            let range = run.first_triangle as usize..(run.first_triangle + run.triangles) as usize;
            // Points on the outline of the piece: those of a side only one of its triangles has.
            let mut sides: Vec<(u32, u32)> = d.triangles[range.clone()]
                .iter()
                .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
                .map(|(a, b)| (a.min(b), a.max(b)))
                .collect();
            sides.sort_unstable();
            let mut outline: Vec<u32> = Vec::new();
            let mut k = 0;
            while k < sides.len() {
                let mut j = k + 1;
                while j < sides.len() && sides[j] == sides[k] {
                    j += 1;
                }
                if j - k == 1 {
                    outline.extend([sides[k].0, sides[k].1]);
                }
                k = j;
            }
            outline.sort_unstable();
            outline.dedup();
            w.first_triangle = out.triangles.len() as u32;
            w.parts = w.parts.map(|p| if p == u32::MAX { p } else { p * small });
            for (ti, t) in d.triangles[range].iter().enumerate() {
                let face = (ti as u32) < run.parts[0];
                let corner = t.map(|i| i as usize);
                let inner = t.map(|i| if outline.binary_search(&i).is_ok() { 0.0f32 } else { 1.0 });
                let first = out.positions.len() as u32;
                let index = |i: usize, j: usize| first + (i * (2 * n + 3 - i) / 2 + j) as u32;
                for i in 0..=n {
                    for j in 0..=n - i {
                        let (b1, b2) = (i as f32 / n as f32, j as f32 / n as f32);
                        let b = [1.0 - b1 - b2, b1, b2];
                        let mix3 = |v: [Vec3; 3]| v[0] * b[0] + v[1] * b[1] + v[2] * b[2];
                        let p = mix3(corner.map(|c| d.positions[c]));
                        let normal = mix3(corner.map(|c| d.normals[c])).normalized();
                        let flat =
                            d.flat[corner[0]] * b[0] + d.flat[corner[1]] * b[1] + d.flat[corner[2]] * b[2];
                        let fade = (inner[0] * b[0] + inner[1] * b[1] + inner[2] * b[2]).clamp(0.0, 1.0);
                        let rise = match relief {
                            Some(r) if face => light_at(&r.map, apply(&r.onto, flat)) * r.millimetres * fade,
                            _ => 0.0,
                        };
                        out.positions.push(p + normal * rise);
                        out.normals.push(normal);
                        out.flat.push(flat);
                    }
                }
                for i in 0..n {
                    for j in 0..n - i {
                        out.triangles.push([index(i, j), index(i + 1, j), index(i, j + 1)]);
                        if j + 1 < n - i {
                            out.triangles.push([index(i + 1, j), index(i + 1, j + 1), index(i, j + 1)]);
                        }
                    }
                }
                // The light follows the raised surface: each point takes the slopes of the small triangles round it.
                if relief.is_some() && face {
                    let end = out.positions.len();
                    let mut sum = vec![Vec3::ZERO; end - first as usize];
                    for s in &out.triangles[out.triangles.len() - n * n..] {
                        let p = s.map(|i| out.positions[i as usize]);
                        let f = (p[1] - p[0]).cross(p[2] - p[0]);
                        s.iter().for_each(|&i| sum[i as usize - first as usize] += f);
                    }
                    for (k, s) in sum.into_iter().enumerate() {
                        let old = out.normals[first as usize + k];
                        // Wound as the cloth is, so the sum points the same way as before.
                        let s = if s.dot(old) < 0.0 { s * -1.0 } else { s };
                        if s.length() > 1e-9 {
                            out.normals[first as usize + k] = s.normalized();
                        }
                    }
                }
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::production::bench::{id, Bench};
    use super::*;

    /// A picture white in a square in its middle and black round it.
    fn bump() -> String {
        let rgba: Vec<u8> = (0..32 * 32)
            .flat_map(|i| {
                let (x, y) = (i % 32, i / 32);
                let v = if (8..24).contains(&x) && (8..24).contains(&y) { 255 } else { 0 };
                [v, v, v, 255]
            })
            .collect();
        cc_core::base64::encode(&crate::png::encode(32, 32, 4, &rgba))
    }

    #[test]
    fn a_height_map_raises_the_face_of_the_cloth_in_pictures() {
        let mut b = Bench::new();
        b.piece(400.0, 400.0);
        let f = b.doc().fabrics[0].id;
        let image =
            id(&b.run("image.add", &format!(r#"{{"data":"{}","name":"bump.png"}}"#, bump())), "image");
        b.run("fabric.set-map", &format!(r#"{{"fabric":{f},"image":{image},"slot":"height"}}"#));
        b.run("fabric.set-texture", &format!(r#"{{"fabric":{f},"width":100}}"#));
        let raise = |b: &mut Bench, mm: f32| {
            b.run("fabric.set-material", &format!(r#"{{"fabric":{f},"height":{mm}}}"#));
            let _ = b.0.ensure_cloth();
            let d = b.0.drawn_cloth().unwrap();
            let mut worn: Vec<Worn> = d.runs.iter().map(|r| b.0.worn(r, true)).collect();
            let r = b.0.raised(&d, &mut worn);
            (d, r, worn)
        };
        // Without a height of its own the map raises nothing.
        assert!(raise(&mut b, 0.0).1.is_none());
        let flat = b.0.snapshot_pixels("three-quarter", 160, 160, false);
        let (_, low, _) = raise(&mut b, 0.01);
        let (d, high, worn) = raise(&mut b, 6.0);
        let (low, high) = (low.unwrap(), high.unwrap());
        assert!(
            high.triangles.len() >= 4 * d.triangles.len(),
            "{} {}",
            high.triangles.len(),
            d.triangles.len()
        );
        assert_eq!(worn[0].first_triangle, 0);
        // How far a point of the pattern went off the cloth.
        let at = |x: f32, y: f32| {
            let q = Vec2 { x, y };
            let k = (0..high.flat.len())
                .min_by(|&a, &b| high.flat[a].distance(q).total_cmp(&high.flat[b].distance(q)))
                .unwrap();
            high.positions[k].distance(low.positions[k])
        };
        // The map is white in the middle half of each 100 mm: there the face rises 6 mm, on black it does not,
        // and on the outline of the piece it stays where it was.
        let (white, black) = (at(150.0, 150.0), at(105.0, 105.0));
        assert!((white - 6.0).abs() < 0.3 && black < 0.3, "{white} {black}");
        assert!(at(0.0, 0.0) < 1e-3 && at(400.0, 200.0) < 1e-3);
        // And it is seen.
        assert_ne!(b.0.snapshot_pixels("three-quarter", 160, 160, false), flat);
    }
}
