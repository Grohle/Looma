//! A garment that hangs goes on hanging when its cloth is cut anew: every point of the new cloth goes
//! where the old one was at that place of its piece. A piece that is new, or was put somewhere else, goes
//! to where it starts, and the others stay.

use super::super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{Document, Id};
use cc_core::geom;
use cc_core::math::{Vec2, Vec3};
use cc_sim::cloth::Cloth;
use cc_sim::tape::Spot;

/// An outline may have grown by this much (millimetres) and the cloth there still be guessed.
const GROWN: f32 = 60.0;

/// The cloth before it was cut anew, and the garment it was cut from.
pub(in crate::session) struct PutBy {
    cloth: Cloth,
    worn: Document,
    /// Pieces turned over since: a place of one is the old place's mirror image.
    turned: Vec<Id>,
    /// Pieces moved where they hang with their placement: the cloth goes on from where it is.
    kept: Vec<Id>,
}

/// Where the cloth is at a place of its flat pieces.
pub(super) struct Lie<'a> {
    cloth: &'a Cloth,
    positions: Vec<Vec3>,
    triangles: Vec<u32>,
    lo: Vec2,
    cell: f32,
    columns: usize,
    rows: usize,
    grid: Vec<Vec<u32>>,
}

impl<'a> Lie<'a> {
    pub fn of(cloth: &'a Cloth, pieces: &[Id]) -> Option<Lie<'a>> {
        let triangles: Vec<u32> = cloth
            .pieces
            .iter()
            .filter(|p| pieces.contains(&p.pattern))
            .flat_map(|p| p.first_triangle..p.first_triangle + p.triangle_count)
            .collect();
        let corners = |t: u32| cloth.triangles[t as usize].map(|i| cloth.flat[i as usize]);
        let all: Vec<Vec2> = triangles.iter().flat_map(|&t| corners(t)).collect();
        if all.is_empty() {
            return None;
        }
        let (lo, hi) = geom::bounds(&all);
        let cell = ((hi.x - lo.x).max(hi.y - lo.y) / 48.0).max(5.0);
        let (columns, rows) = (((hi.x - lo.x) / cell) as usize + 1, ((hi.y - lo.y) / cell) as usize + 1);
        let mut grid = vec![Vec::new(); columns * rows];
        for &t in &triangles {
            let (a, b) = geom::bounds(&corners(t));
            let slot = |p: Vec2| (((p.x - lo.x) / cell) as usize, ((p.y - lo.y) / cell) as usize);
            let ((x0, y0), (x1, y1)) = (slot(a), slot(b));
            for y in y0..=y1.min(rows - 1) {
                for x in x0..=x1.min(columns - 1) {
                    grid[y * columns + x].push(t);
                }
            }
        }
        Some(Lie { cloth, positions: cloth.positions_mm(), triangles, lo, cell, columns, rows, grid })
    }

    /// The place in the room, going on from the nearest triangle outside them all, and how far outside.
    pub fn at(&self, q: Vec2) -> (Vec3, f32) {
        let (out, triangle, weights) = self.find(q);
        let corners = self.cloth.triangles[triangle as usize];
        ((0..3).fold(Vec3::ZERO, |p, c| p + self.positions[corners[c] as usize] * weights[c]), out)
    }

    /// The place as a spot of the cloth's mesh.
    pub fn spot(&self, q: Vec2) -> Spot {
        let (_, triangle, weights) = self.find(q);
        let held = weights.map(|w| w.max(0.0));
        let sum = held.iter().sum::<f32>().max(1e-9);
        Spot { triangle, weights: held.map(|w| w / sum) }
    }

    fn find(&self, q: Vec2) -> (f32, u32, [f32; 3]) {
        let mut best = (f32::INFINITY, 0u32, [1.0f32, 0.0, 0.0]);
        let mut try_one = |t: u32| {
            let [a, b, c] = self.cloth.triangles[t as usize].map(|i| self.cloth.flat[i as usize]);
            let all = (b - a).cross(c - a);
            if all.abs() < 1e-5 {
                return false;
            }
            let w = [(b - q).cross(c - q) / all, (c - q).cross(a - q) / all, (a - q).cross(b - q) / all];
            let out = if w.iter().all(|w| *w >= -1e-4) {
                0.0
            } else {
                let side = |p: Vec2, r: Vec2| geom::closest_on_segment(q, p, r).0.distance(q);
                side(a, b).min(side(b, c)).min(side(c, a))
            };
            if out < best.0 {
                best = (out, t, w);
            }
            out == 0.0
        };
        let (x, y) = ((q.x - self.lo.x) / self.cell, (q.y - self.lo.y) / self.cell);
        let inside = x >= 0.0 && y >= 0.0 && (x as usize) < self.columns && (y as usize) < self.rows;
        let here: &[u32] = if inside { &self.grid[y as usize * self.columns + x as usize] } else { &[] };
        if !here.iter().any(|&t| try_one(t)) {
            let _ = self.triangles.iter().any(|&t| try_one(t));
        }
        best
    }
}

/// A place of a piece as it was before it was turned over, if it was.
fn mirrored(q: Vec2, turned: bool) -> Vec2 {
    if turned {
        Vec2 { x: -q.x, y: q.y }
    } else {
        q
    }
}

impl Session {
    /// Keeps the cloth there is, while it hangs, for the one that will be cut anew.
    pub(in crate::session) fn put_by(&mut self, before: &Document) {
        let turned = std::mem::take(&mut self.design.turned);
        let kept = std::mem::take(&mut self.design.kept);
        let Some(cloth) = self.cloth.take() else { return };
        self.design.by =
            (cloth.time > 0.0).then(|| PutBy { cloth, worn: before.as_worn().into_owned(), turned, kept });
    }

    /// The pieces of the old cloth that a piece was: itself, what it was cut from, or what was cut from it.
    fn forebears(&self, id: Id, old: &Cloth) -> Vec<Id> {
        let there = |id: &Id| old.pieces.iter().any(|p| p.pattern == *id);
        let mut line = vec![id];
        let mut k = 0;
        while k < line.len() {
            for &(from, to) in &self.seeing.heirs {
                // Its parts count only while they are not pieces of their own again.
                let part = from == line[k] && self.doc.pattern(to).is_none();
                let whole = to == line[k] && !there(&to);
                for other in [part.then_some(to), whole.then_some(from)].into_iter().flatten() {
                    if !line.contains(&other) {
                        line.push(other);
                    }
                }
            }
            k += 1;
        }
        line.retain(there);
        line
    }

    /// After the cloth was cut anew: hangs it as the old one hung, if that can be told.
    pub(in crate::session) fn hang_again(&mut self) {
        let Some(old) = self.design.by.take() else { return };
        let now = self.doc.as_worn();
        if now.sim.particle_distance != old.worn.sim.particle_distance {
            return;
        }
        let same_pose = now.avatar.figure.pose == old.worn.avatar.figure.pose;
        let mut hangs: Vec<(Id, Lie<'_>, bool)> = Vec::new();
        for p in &now.patterns {
            let turned = old.turned.contains(&p.id);
            let kept = old.kept.contains(&p.id);
            if let Some(q) = old.worn.pattern(p.id).filter(|_| !turned && !kept) {
                let moved = same_pose && p.placement != q.placement;
                let form = |d: &Document| d.design.forms.iter().find(|f| f.0 == p.id).map(|f| f.1.clone());
                if moved || form(&now) != form(&old.worn) {
                    continue;
                }
            }
            let Some(lie) = Lie::of(&old.cloth, &self.forebears(p.id, &old.cloth)) else { continue };
            if p.outline().iter().any(|&q| lie.at(mirrored(q, turned)).1 > GROWN) {
                return;
            }
            hangs.push((p.id, lie, turned));
        }
        if hangs.is_empty() {
            return;
        }
        let Some(cloth) = self.cloth.as_mut() else { return };
        for (id, lie, turned) in &hangs {
            cloth.put(*id, |flat, _| lie.at(mirrored(flat, *turned)).0);
        }
        (cloth.time, cloth.speed) = (old.cloth.time, old.cloth.speed);
    }

    pub(super) fn session_hang(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "cloth.redrape" => self.redrape(a),
            _ => return None,
        })
    }

    /// The garment goes with the mannequin's new size at once, and comes to rest on it.
    fn redrape(&mut self, a: &Args<'_>) -> CommandResult {
        let max = a.integer("max_frames", 1, 2000)?.unwrap_or(240) as u32;
        self.ensure_cloth()?;
        if !self.hangs() {
            return Err(CommandError::refused("there is no draped garment; drape it first"));
        }
        let (mut frames, mut calm) = (0, 0);
        while frames < max && calm < 20 {
            self.step(1)?;
            frames += 1;
            let speed = self.cloth().map_or(0.0, |c| c.speed);
            calm = if speed < 12.0 && !self.body_moves() { calm + 1 } else { 0 };
        }
        Ok(self.cloth_json().with("frames", frames.into()).with("settled", (calm >= 20).into()))
    }
}
