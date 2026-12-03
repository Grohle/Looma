//! Places on the flat pieces, found on the hanging cloth.
//!
//! Looking a place up costs a search; where it is costs a few multiplications. So every place a trim
//! needs is looked up once, when the mesh or the trims change, and only worked out again as the cloth
//! moves.

use cc_core::doc::Id;
use cc_core::math::{v2, Vec2, Vec3};
use cc_sim::cloth::Cloth;

/// A place on the cloth: a triangle of it and where in it. `du` and `dv` are how the three shares
/// change along the pattern's x and y.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    tri: [u32; 3],
    w: [f32; 3],
    du: [f32; 3],
    dv: [f32; 3],
}

/// A place in the room: where, which way is out of the cloth, and the way the pattern's x and y run.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub p: Vec3,
    pub n: Vec3,
    pub x: Vec3,
    pub y: Vec3,
}

impl Spot {
    /// The direction in the room of one on the pattern, of length one.
    pub fn toward(&self, d: Vec2) -> Vec3 {
        (self.x * d.x + self.y * d.y).normalized()
    }

    /// Halfway between two places, or any share of the way.
    pub fn mix(&self, o: &Spot, t: f32) -> Spot {
        Spot {
            p: self.p.lerp(o.p, t),
            n: self.n.lerp(o.n, t).normalized(),
            x: self.x.lerp(o.x, t),
            y: self.y.lerp(o.y, t),
        }
    }
}

/// The cloth's points as they are now.
pub struct Now {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
}

impl Now {
    pub fn of(cloth: &Cloth) -> Now {
        Now { positions: cloth.positions_mm(), normals: cloth.normals() }
    }

    pub fn at(&self, a: &Anchor) -> Spot {
        let sum = |from: &[Vec3], w: &[f32; 3]| {
            from[a.tri[0] as usize] * w[0] + from[a.tri[1] as usize] * w[1] + from[a.tri[2] as usize] * w[2]
        };
        Spot {
            p: sum(&self.positions, &a.w),
            n: sum(&self.normals, &a.w).normalized(),
            x: sum(&self.positions, &a.du),
            y: sum(&self.positions, &a.dv),
        }
    }
}

/// The triangles of one piece, sorted into squares of the flat pattern.
struct Sheet {
    pattern: Id,
    low: Vec2,
    cell: f32,
    across: i32,
    down: i32,
    cells: Vec<Vec<u32>>,
}

pub struct Skin<'a> {
    cloth: &'a Cloth,
    sheets: Vec<Sheet>,
}

impl<'a> Skin<'a> {
    pub fn new(cloth: &'a Cloth) -> Skin<'a> {
        let sheets = cloth
            .pieces
            .iter()
            .map(|piece| {
                let points =
                    &cloth.flat[piece.first_point as usize..(piece.first_point + piece.point_count) as usize];
                let (low, high) = cc_core::geom::bounds(points);
                let size = high - low;
                // About two triangles to a square, and never more than a few thousand squares.
                let cell = (size.x * size.y / (piece.triangle_count.max(1) as f32 * 0.5)).sqrt();
                let cell = cell.max(size.x.max(size.y) / 400.0).max(0.5);
                let (across, down) = ((size.x / cell) as i32 + 1, (size.y / cell) as i32 + 1);
                let mut sheet = Sheet {
                    pattern: piece.pattern,
                    low,
                    cell,
                    across,
                    down,
                    cells: vec![Vec::new(); (across * down) as usize],
                };
                for t in piece.first_triangle..piece.first_triangle + piece.triangle_count {
                    let corners = cloth.triangles[t as usize].map(|i| cloth.flat[i as usize]);
                    let (lo, hi) = cc_core::geom::bounds(&corners);
                    let ((x0, y0), (x1, y1)) = (sheet.square(lo), sheet.square(hi));
                    for y in y0..=y1 {
                        for x in x0..=x1 {
                            sheet.cells[(y * across + x) as usize].push(t);
                        }
                    }
                }
                sheet
            })
            .collect();
        Skin { cloth, sheets }
    }

    /// The place on the cloth of a point of a piece. One beside the piece is reckoned from the
    /// nearest triangle, as if the cloth went on.
    pub fn find(&self, pattern: Id, p: Vec2) -> Option<Anchor> {
        let sheet = self.sheets.iter().find(|s| s.pattern == pattern)?;
        let (x, y) = sheet.square(p);
        let mut best: Option<(f32, u32)> = None;
        let mut ring = 0;
        loop {
            for cy in (y - ring).max(0)..=(y + ring).min(sheet.down - 1) {
                for cx in (x - ring).max(0)..=(x + ring).min(sheet.across - 1) {
                    if (cx - x).abs().max((cy - y).abs()) != ring {
                        continue;
                    }
                    for &t in &sheet.cells[(cy * sheet.across + cx) as usize] {
                        let d = self.off(t, p);
                        if best.is_none_or(|b| d < b.0) {
                            best = Some((d, t));
                        }
                    }
                }
            }
            match best {
                // Nothing further out can be nearer than the squares already looked at.
                Some((d, _)) if d <= (ring as f32) * sheet.cell => break,
                _ if ring > sheet.across.max(sheet.down) => break,
                _ => ring += 1,
            }
        }
        self.anchor(best?.1, p)
    }

    /// How far a point is from a triangle of the flat pattern: zero inside it.
    fn off(&self, t: u32, p: Vec2) -> f32 {
        let c = self.cloth.triangles[t as usize].map(|i| self.cloth.flat[i as usize]);
        let side = |a: Vec2, b: Vec2| (b - a).cross(p - a) >= 0.0;
        if side(c[0], c[1]) && side(c[1], c[2]) && side(c[2], c[0]) {
            return 0.0;
        }
        let far = |a, b| cc_core::geom::closest_on_segment(p, a, b).0.distance(p);
        far(c[0], c[1]).min(far(c[1], c[2])).min(far(c[2], c[0]))
    }

    fn anchor(&self, t: u32, p: Vec2) -> Option<Anchor> {
        let tri = self.cloth.triangles[t as usize];
        let [a, b, c] = tri.map(|i| self.cloth.flat[i as usize]);
        let area = (b - a).cross(c - a);
        if area.abs() < 1e-6 {
            return None;
        }
        // Each share is the area of the triangle across from its corner: linear in the point.
        let slope = |from: Vec2, to: Vec2| v2(from.y - to.y, to.x - from.x) / area;
        let (sa, sb, sc) = (slope(b, c), slope(c, a), slope(a, b));
        Some(Anchor {
            tri,
            w: [(b - p).cross(c - p) / area, (c - p).cross(a - p) / area, (a - p).cross(b - p) / area],
            du: [sa.x, sb.x, sc.x],
            dv: [sa.y, sb.y, sc.y],
        })
    }
}

impl Sheet {
    fn square(&self, p: Vec2) -> (i32, i32) {
        let q = (p - self.low) / self.cell;
        ((q.x as i32).clamp(0, self.across - 1), (q.y as i32).clamp(0, self.down - 1))
    }
}
