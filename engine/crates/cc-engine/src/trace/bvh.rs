//! A bounding volume hierarchy over the triangles of a render.
//!
//! The build (binned surface area heuristic, ties broken by order, median splits below a depth) is
//! ported from Repackshot's `rt-core/src/geometry/bvh.rs`, same owner and licence; the tree stays
//! binary here and is walked without SIMD, so it is the same code natively and in WebAssembly.

use cc_core::math::{v3, Vec3};

const BINS: usize = 16;
/// Below this depth nodes are cut in half by count, which bounds how deep the tree gets.
const SAH_DEPTH: u32 = 32;
const LEAF_TARGET: usize = 2;
const LEAF_MAX: usize = 6;
/// Enough for `SAH_DEPTH` and the halving of four thousand million triangles.
const STACK: usize = 72;

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl Bounds {
    pub const EMPTY: Bounds = Bounds {
        lo: v3(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        hi: v3(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
    };

    pub fn with(self, p: Vec3) -> Bounds {
        Bounds { lo: self.lo.min(p), hi: self.hi.max(p) }
    }

    fn and(self, o: Bounds) -> Bounds {
        Bounds { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) }
    }

    fn area(self) -> f32 {
        let d = self.hi - self.lo;
        if d.x < 0.0 {
            return 0.0;
        }
        2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
    }
}

#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Bounds,
    /// The first triangle of a leaf, or the second child of another node; the first is the next node.
    at: u32,
    /// Triangles of a leaf; 0 for a node with children.
    count: u32,
}

#[derive(Clone, Copy)]
struct Triangle {
    corner: Vec3,
    e1: Vec3,
    e2: Vec3,
}

#[derive(Default)]
pub struct Bvh {
    nodes: Vec<Node>,
    triangles: Vec<Triangle>,
    /// Which triangle of the scene each of `triangles` is.
    order: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
    inverse: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3) -> Ray {
        let inverse = |d: f32| if d.abs() < 1e-12 { 1e12f32.copysign(d) } else { 1.0 / d };
        Ray {
            origin,
            direction,
            inverse: v3(inverse(direction.x), inverse(direction.y), inverse(direction.z)),
        }
    }

    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f32,
    pub triangle: u32,
    /// Weights of the second and third corners.
    pub u: f32,
    pub v: f32,
}

fn axis(p: Vec3, a: usize) -> f32 {
    [p.x, p.y, p.z][a]
}

struct Builder<'a> {
    boxes: &'a [Bounds],
    centres: &'a [Vec3],
    order: Vec<u32>,
    nodes: Vec<Node>,
}

impl Builder<'_> {
    fn build(&mut self, begin: usize, end: usize, depth: u32) {
        let (mut bounds, mut middle) = (Bounds::EMPTY, Bounds::EMPTY);
        for &p in &self.order[begin..end] {
            bounds = bounds.and(self.boxes[p as usize]);
            middle = middle.with(self.centres[p as usize]);
        }
        let index = self.nodes.len();
        self.nodes.push(Node { bounds, at: begin as u32, count: (end - begin) as u32 });
        if end - begin <= LEAF_TARGET {
            return;
        }
        let Some(mid) = self.split(begin, end, bounds, middle, depth) else { return };
        self.build(begin, mid, depth + 1);
        let second = self.nodes.len() as u32;
        self.build(mid, end, depth + 1);
        (self.nodes[index].at, self.nodes[index].count) = (second, 0);
    }

    fn split(&mut self, begin: usize, end: usize, all: Bounds, middle: Bounds, depth: u32) -> Option<usize> {
        let count = end - begin;
        let median = begin + count / 2;
        if depth >= SAH_DEPTH {
            return Some(median);
        }
        let Some((a, plane, cost)) = self.best_plane(begin, end, middle) else {
            return (count > LEAF_MAX).then_some(median);
        };
        let area = all.area();
        if count <= LEAF_MAX && count as f32 <= 1.0 + if area > 0.0 { cost / area } else { 0.0 } {
            return None;
        }
        let lo = axis(middle.lo, a);
        let scale = BINS as f32 / (axis(middle.hi, a) - lo);
        let (mut i, mut j) = (begin, end);
        while i < j {
            if bin(axis(self.centres[self.order[i] as usize], a), lo, scale) <= plane {
                i += 1;
            } else {
                j -= 1;
                self.order.swap(i, j);
            }
        }
        Some(if i == begin || i == end { median } else { i })
    }

    fn best_plane(&self, begin: usize, end: usize, middle: Bounds) -> Option<(usize, usize, f32)> {
        let mut best: Option<(usize, usize, f32)> = None;
        for a in 0..3 {
            let (lo, size) = (axis(middle.lo, a), axis(middle.hi, a) - axis(middle.lo, a));
            if size <= 0.0 || !size.is_finite() {
                continue;
            }
            let scale = BINS as f32 / size;
            let (mut counts, mut boxes) = ([0u32; BINS], [Bounds::EMPTY; BINS]);
            for &p in &self.order[begin..end] {
                let b = bin(axis(self.centres[p as usize], a), lo, scale);
                counts[b] += 1;
                boxes[b] = boxes[b].and(self.boxes[p as usize]);
            }
            let mut right = [(0.0f32, 0u32); BINS];
            let (mut acc, mut n) = (Bounds::EMPTY, 0);
            for plane in (0..BINS - 1).rev() {
                acc = acc.and(boxes[plane + 1]);
                n += counts[plane + 1];
                right[plane] = (acc.area(), n);
            }
            let (mut acc, mut n) = (Bounds::EMPTY, 0);
            for plane in 0..BINS - 1 {
                acc = acc.and(boxes[plane]);
                n += counts[plane];
                if n == 0 || right[plane].1 == 0 {
                    continue;
                }
                let cost = acc.area() * n as f32 + right[plane].0 * right[plane].1 as f32;
                if best.is_none_or(|b| cost < b.2) {
                    best = Some((a, plane, cost));
                }
            }
        }
        best
    }
}

fn bin(c: f32, lo: f32, scale: f32) -> usize {
    // The cast saturates, so this is a bin whatever the numbers are.
    (((c - lo) * scale) as usize).min(BINS - 1)
}

impl Bvh {
    pub fn new(corners: &[[Vec3; 3]]) -> Bvh {
        if corners.is_empty() {
            return Bvh::default();
        }
        let boxes: Vec<Bounds> =
            corners.iter().map(|t| t.iter().fold(Bounds::EMPTY, |b, &p| b.with(p))).collect();
        let centres: Vec<Vec3> = boxes.iter().map(|b| (b.lo + b.hi) * 0.5).collect();
        let mut b = Builder {
            boxes: &boxes,
            centres: &centres,
            order: (0..corners.len() as u32).collect(),
            nodes: Vec::with_capacity(corners.len()),
        };
        b.build(0, corners.len(), 0);
        let triangles = b
            .order
            .iter()
            .map(|&i| {
                let [a, b, c] = corners[i as usize];
                Triangle { corner: a, e1: b - a, e2: c - a }
            })
            .collect();
        Bvh { nodes: b.nodes, triangles, order: b.order }
    }

    /// How far along the ray it enters a box, when it does before `far`.
    fn enter(b: &Bounds, ray: &Ray, far: f32) -> Option<f32> {
        let a = (b.lo - ray.origin).scale(ray.inverse);
        let c = (b.hi - ray.origin).scale(ray.inverse);
        let (lo, hi) = (a.min(c), a.max(c));
        let near = lo.x.max(lo.y).max(lo.z).max(0.0);
        // A hair further than the sum says: a box of no thickness is still met.
        (near <= hi.x.min(hi.y).min(hi.z).min(far) * 1.000_001).then_some(near)
    }

    /// Calls `found` with every triangle the ray meets nearer than what `found` last returned, which
    /// starts as `far`.
    fn walk(&self, ray: &Ray, mut far: f32, mut found: impl FnMut(Hit) -> f32) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [(0u32, 0.0f32); STACK];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let (mut at, near) = stack[top];
            if near > far {
                continue;
            }
            loop {
                let node = &self.nodes[at as usize];
                if node.count > 0 {
                    for i in node.at..node.at + node.count {
                        let t = &self.triangles[i as usize];
                        let p = ray.direction.cross(t.e2);
                        let det = t.e1.dot(p);
                        if det == 0.0 {
                            continue;
                        }
                        let inv = 1.0 / det;
                        let s = ray.origin - t.corner;
                        let u = s.dot(p) * inv;
                        if !(0.0..=1.0).contains(&u) {
                            continue;
                        }
                        let q = s.cross(t.e1);
                        let v = ray.direction.dot(q) * inv;
                        if v < 0.0 || u + v > 1.0 {
                            continue;
                        }
                        let d = t.e2.dot(q) * inv;
                        if d > 0.0 && d < far {
                            far = found(Hit { t: d, triangle: self.order[i as usize], u, v });
                        }
                    }
                    break;
                }
                let (first, second) = (at + 1, node.at);
                let a = Bvh::enter(&self.nodes[first as usize].bounds, ray, far);
                let b = Bvh::enter(&self.nodes[second as usize].bounds, ray, far);
                at = match (a, b) {
                    (None, None) => break,
                    (Some(_), None) => first,
                    (None, Some(_)) => second,
                    (Some(a), Some(b)) => {
                        let (now, later) = if a <= b { (first, (second, b)) } else { (second, (first, a)) };
                        stack[top] = later;
                        top += 1;
                        now
                    }
                };
            }
        }
    }

    /// The nearest triangle the ray meets.
    pub fn nearest(&self, ray: &Ray, far: f32) -> Option<Hit> {
        let mut best = None;
        self.walk(ray, far, |h| {
            best = Some(h);
            h.t
        });
        best
    }

    /// Every triangle the ray meets before `far`, in no order, until `stop` says it is enough.
    pub fn each(&self, ray: &Ray, far: f32, mut stop: impl FnMut(Hit) -> bool) {
        self.walk(ray, far, |h| if stop(h) { -1.0 } else { far });
    }
}

#[cfg(test)]
mod tests {
    use super::super::sampler::Sampler;
    use super::*;

    #[test]
    fn the_tree_finds_what_trying_every_triangle_finds() {
        let mut triangles = Vec::new();
        for i in 0..900u32 {
            let mut s = Sampler::new(i, 7, 0);
            let mut p = |size: f32| {
                let (a, b) = s.two();
                v3(a - 0.5, b - 0.5, s.one() - 0.5) * size
            };
            let middle = p(1000.0);
            triangles.push([middle + p(200.0), middle + p(200.0), middle + p(200.0)]);
        }
        // Some that lie on each other and some without any area.
        triangles.extend(triangles[..40].to_vec());
        triangles.extend([[v3(1.0, 2.0, 3.0); 3]; 9]);
        let tree = Bvh::new(&triangles);
        let alone: Vec<Bvh> = triangles.iter().map(|t| Bvh::new(&[*t])).collect();
        let mut met = 0;
        for i in 0..400u32 {
            let mut s = Sampler::new(i, 1, 3);
            let mut p = || {
                let (a, b) = s.two();
                v3(a - 0.5, b - 0.5, s.one() - 0.5)
            };
            let ray = Ray::new(p() * 1500.0, p().normalized());
            let hits: Vec<f32> = alone.iter().filter_map(|t| t.nearest(&ray, 1e9)).map(|h| h.t).collect();
            let nearest = hits.iter().copied().fold(f32::INFINITY, f32::min);
            assert_eq!(tree.nearest(&ray, 1e9).map_or(f32::INFINITY, |h| h.t), nearest);
            let mut count = 0;
            tree.each(&ray, 1e9, |_| {
                count += 1;
                false
            });
            assert_eq!(count, hits.len());
            met += usize::from(!hits.is_empty());
        }
        assert!(met > 100, "only {met} rays met anything");
        assert!(Bvh::new(&[]).nearest(&Ray::new(Vec3::ZERO, Vec3::X), 1e9).is_none());
    }
}
