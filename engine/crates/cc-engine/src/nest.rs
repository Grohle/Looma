//! Laying pieces on a length of fabric, as close as a grid of cells tells.
//!
//! Every piece covers the cells it touches, its margins included, so two pieces that share no cell
//! cannot overlap: what the grid loses is a cell between neighbours, never a piece cut short. Each
//! piece in turn goes to the first free place from the start of the fabric; trying several orders
//! and then small changes to the best of them, is all the cleverness there is. Same pieces, same answer, always.

use cc_core::geom;
use cc_core::math::{v2, Vec2};

/// A piece to lay, in each of the ways it may lie. Its outlines are closed polygons.
#[derive(Default)]
pub struct Item {
    pub ways: Vec<Vec<Vec2>>,
    /// Where, with each way, the place of the piece is that has to fall on the design.
    pub marks: Vec<Vec2>,
    /// It lies at the very edge, on the fold, and does not leave it.
    pub at_edge: bool,
    /// With which of its ways it lies at the far edge instead.
    pub far: Vec<bool>,
    /// With each way, the line its outline is moved along, for a piece that lies on a fold drawn on the
    /// fabric: what moves it onto the line, and which way that runs. None moves anywhere.
    pub on: Vec<(Vec2, Vec2)>,
    /// How often the design repeats across and along, for a piece that has to match it; 0 is free.
    pub repeat: Vec2,
    /// Items with the same number have the same outlines: only the first of them needs to give them.
    pub shape: usize,
    /// Items of a later run lie after those of the ones before.
    pub run: usize,
}

pub struct Fabric {
    pub width: f32,
    /// A strip along it that no piece lies across.
    pub wall: Option<(f32, f32)>,
    /// No piece goes further than this along the fabric.
    pub max_length: f32,
    /// Room kept at the left, right, top and bottom of each piece.
    pub buffer: [f32; 4],
    pub cell: f32,
}

impl Fabric {
    /// Whether what covers this much from there on stays off the strip no piece lies across.
    fn clears(&self, from: f32, size: f32) -> bool {
        self.wall.is_none_or(|(a, b)| from + size <= a + 1e-3 || from >= b - 1e-3)
    }
}

/// How hard to look: rough, as a first idea; close; or on from an order already found, with changes
/// that depend on a number.
#[derive(Clone, Copy, PartialEq)]
pub enum Effort {
    Rough,
    Close,
}

/// Which way an item lies, and how far its outline is moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub way: usize,
    pub by: Vec2,
}

/// The cells a piece covers, its outline moved so that its margins start at the corner of one.
struct Mask {
    rows: Vec<Vec<u64>>,
    /// What moves the outline there.
    to_corner: Vec2,
    size: Vec2,
    /// The place that has to fall on the design, from that corner.
    mark: Vec2,
    repeat: Vec2,
    /// It lies at the far edge, exactly: its cells leave room for it to go that far into them.
    far: bool,
    /// What moves the outline onto its line, and which way that runs: upwards, or to the right.
    on: Option<(Vec2, Vec2)>,
}

impl Mask {
    fn new(outline: &[Vec2], fabric: &Fabric, mark: Vec2, repeat: Vec2) -> Mask {
        let [left, mut right, mut top, bottom] = fabric.buffer;
        // A piece that has to match the design is put exactly on it, somewhere inside its cell.
        right += if repeat.x > 0.0 { fabric.cell } else { 0.0 };
        top += if repeat.y > 0.0 { fabric.cell } else { 0.0 };
        let (lo, hi) = geom::bounds(outline);
        let size = hi - lo + v2(left + right, top + bottom);
        let to_corner = v2(left, bottom) - lo;
        let cell = fabric.cell;
        let across = (size.x / cell).ceil().max(1.0) as usize;
        let rows = (size.y / cell).ceil().max(1.0) as usize;
        let mut mask = vec![vec![0u64; across.div_ceil(64)]; rows];
        let mut fill = |row: usize, from: f32, to: f32| {
            let a = (from / cell).floor().max(0.0) as usize;
            let b = ((to / cell).floor().max(0.0) as usize).min(across - 1);
            for x in a..=b {
                mask[row][x / 64] |= 1 << (x % 64);
            }
        };
        let at: Vec<Vec2> = outline.iter().map(|&p| p + to_corner).collect();
        let sides = || (0..at.len()).map(|i| (at[i], at[(i + 1) % at.len()]));
        for row in 0..rows {
            let (y0, y1) = (row as f32 * cell, (row + 1) as f32 * cell);
            // The outline with its margins: every side that comes within them of this row.
            for (p, q) in sides() {
                let (a, b) = if p.y <= q.y { (p, q) } else { (q, p) };
                let (low, high) = (y0 - top, y1 + bottom);
                if b.y < low || a.y > high {
                    continue;
                }
                let x =
                    |y: f32| if b.y - a.y > 1e-6 { a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y) } else { a.x };
                let (u, v) = if b.y - a.y > 1e-6 { (x(low.max(a.y)), x(high.min(b.y))) } else { (a.x, b.x) };
                fill(row, u.min(v) - left, u.max(v) + right);
            }
            // The inside: cells no side touches are wholly in or wholly out.
            let y = (y0 + y1) * 0.5;
            let mut cuts: Vec<f32> = sides()
                .filter(|(p, q)| (p.y > y) != (q.y > y))
                .map(|(p, q)| p.x + (q.x - p.x) * (y - p.y) / (q.y - p.y))
                .collect();
            cuts.sort_by(f32::total_cmp);
            for pair in cuts.chunks_exact(2) {
                fill(row, pair[0], pair[1]);
            }
        }
        Mask { rows: mask, to_corner, size, mark: mark + to_corner, repeat, far: false, on: None }
    }

    /// The places along its line, from the start of the fabric: what moves the outline to each. The
    /// design, where it has to match, says which they are.
    fn along(&self, fabric: &Fabric) -> impl Iterator<Item = Vec2> {
        let (start, d) = self.on.unwrap_or((Vec2::ZERO, v2(0.0, 1.0)));
        let corner = start - self.to_corner;
        let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
        for (at, d, most) in
            [(corner.x, d.x, fabric.width - self.size.x), (corner.y, d.y, fabric.max_length - self.size.y)]
        {
            if d.abs() > 1e-4 {
                let (a, b) = (-at / d, (most - at) / d);
                (lo, hi) = (lo.max(a.min(b)), hi.min(a.max(b)));
            } else if at < -0.05 || at > most + 0.05 {
                hi = f32::NEG_INFINITY;
            }
        }
        let mark = corner + self.mark;
        let (mut first, mut step) = (lo, fabric.cell);
        for (at, d, repeat) in [(mark.y, d.y, self.repeat.y), (mark.x, d.x, self.repeat.x)] {
            if repeat > 0.0 && d.abs() > 0.1 {
                step = (repeat / d).abs();
                first = lo + (-(at + lo * d) / d).rem_euclid(step);
                break;
            }
        }
        let many = if hi >= first { ((hi - first) / step) as usize + 1 } else { 0 };
        (0..many).map(move |k| start + d * (first + k as f32 * step))
    }

    /// How far into a cell the piece goes to fall on the design, if it can there.
    fn into(&self, cell: usize, size: f32, along: bool) -> Option<f32> {
        let (mark, repeat) = if along { (self.mark.y, self.repeat.y) } else { (self.mark.x, self.repeat.x) };
        if repeat <= 0.0 {
            return Some(0.0);
        }
        let by = (-(mark + cell as f32 * size)).rem_euclid(repeat);
        (by < size || repeat <= size).then_some(if repeat <= size { by.min(size) } else { by })
    }

    /// Whether the mask moved `x` cells across meets something in the rows from `y` on.
    fn meets(&self, grid: &[Vec<u64>], x: usize, y: usize) -> bool {
        let (word, bit) = (x / 64, x % 64);
        // From both ends, where pieces differ most, so that most places are ruled out at once.
        let n = self.rows.len();
        (0..n).map(|i| if i % 2 == 0 { i / 2 } else { n - 1 - i / 2 }).any(|i| {
            let Some(taken) = grid.get(y + i) else { return false };
            self.rows[i].iter().enumerate().any(|(k, &m)| {
                let at = |j: usize| taken.get(j).copied().unwrap_or(0);
                (m << bit) & at(word + k) != 0 || (bit > 0 && (m >> (64 - bit)) & at(word + k + 1) != 0)
            })
        })
    }

    fn mark(&self, grid: &mut Vec<Vec<u64>>, words: usize, x: usize, y: usize) {
        let (word, bit) = (x / 64, x % 64);
        while grid.len() < y + self.rows.len() {
            grid.push(vec![0; words]);
        }
        for (i, row) in self.rows.iter().enumerate() {
            for (k, &m) in row.iter().enumerate() {
                let taken = &mut grid[y + i];
                if let Some(w) = taken.get_mut(word + k) {
                    *w |= m << bit;
                }
                if bit > 0 {
                    if let Some(w) = taken.get_mut(word + k + 1) {
                        *w |= m >> (64 - bit);
                    }
                }
            }
        }
    }
}

/// In which order the items are laid, and the way of those that are not left to lie as fits best.
#[derive(Clone)]
struct Plan {
    order: Vec<usize>,
    way: Vec<Option<usize>>,
}

/// Lays the items in the order given. An item that fits nowhere has no spot.
fn lay(
    items: &[Item],
    plan: &Plan,
    masks: &[Vec<Mask>],
    fabric: &Fabric,
    taken: &[Vec<u64>],
) -> Vec<Option<Spot>> {
    let words = ((fabric.width / fabric.cell).ceil() as usize).div_ceil(64) + 1;
    let mut grid: Vec<Vec<u64>> = taken.to_vec();
    let mut out = vec![None; items.len()];
    // Where the search for a shape may start: the same one found nothing before.
    let mut from: Vec<Vec<usize>> = masks.iter().map(|m| vec![0; m.len()]).collect();
    let (mut run, mut floor) = (0, 0);
    for &i in &plan.order {
        let item = &items[i];
        if item.run != run {
            (run, floor) = (item.run, grid.len());
        }
        let mut best: Option<(usize, usize, usize, usize)> = None;
        let mut on_line = Vec2::ZERO;
        for (way, mask) in masks[item.shape].iter().enumerate() {
            if plan.way[i].is_some_and(|w| w != way) {
                continue;
            }
            if mask.size.x > fabric.width + 1e-3 || mask.size.y > fabric.max_length + 1e-3 {
                continue;
            }
            if mask.on.is_some() {
                let cell = |v: f32| (v / fabric.cell).max(0.0) as usize;
                for (k, by) in mask.along(fabric).enumerate().skip(from[item.shape][way]) {
                    let (x, y) = (cell(by.x - mask.to_corner.x), cell(by.y - mask.to_corner.y));
                    let key = (y + mask.rows.len(), x, y, way);
                    if best.is_some_and(|b| key >= b) {
                        break;
                    }
                    if y >= floor && !mask.meets(&grid, x, y) {
                        from[item.shape][way] = k;
                        (best, on_line) = (Some(key), by);
                        break;
                    }
                }
                continue;
            }
            let last = ((fabric.width - mask.size.x).max(0.0) / fabric.cell + 1e-4).floor() as usize;
            let first = if mask.far { last } else { 0 };
            let last = if item.at_edge && !mask.far { 0 } else { last };
            let start = from[item.shape][way].max(floor);
            let mut y = start;
            let found = loop {
                let end = (y as f32) * fabric.cell + mask.size.y;
                if end > fabric.max_length + 1e-3 || best.is_some_and(|b| y + mask.rows.len() > b.0) {
                    break None;
                }
                let free = |&x: &usize| {
                    fabric.clears(x as f32 * fabric.cell, mask.size.x)
                        && mask.into(x, fabric.cell, false).is_some()
                        && !mask.meets(&grid, x, y)
                };
                let row = mask.into(y, fabric.cell, true).is_some();
                match if row { (first..=last).find(free) } else { None } {
                    Some(x) => break Some((x, y)),
                    None => y += 1,
                }
            };
            if let Some((x, y)) = found {
                from[item.shape][way] = y;
                let key = (y + mask.rows.len(), x, y, way);
                if best.is_none_or(|b| key < b) {
                    best = Some(key);
                }
            }
        }
        if let Some((_, x, y, way)) = best {
            let mask = &masks[item.shape][way];
            mask.mark(&mut grid, words, x, y);
            let into = |c: usize, along: bool| mask.into(c, fabric.cell, along).unwrap_or(0.0);
            let mut by = v2(x as f32, y as f32) * fabric.cell + v2(into(x, false), into(y, true));
            if mask.far {
                by.x = fabric.width - mask.size.x;
            }
            let by = if mask.on.is_some() { on_line } else { mask.to_corner + by };
            out[i] = Some(Spot { way, by });
        }
    }
    out
}

/// Lays the items as close as it can among outlines that stay where they are.
pub struct Nest<'a> {
    items: &'a [Item],
    fabric: &'a Fabric,
    fixed: &'a [Vec<Vec2>],
    within: Option<&'a [Vec2]>,
    masks: Vec<Vec<Mask>>,
    /// The cells the fixed outlines cover.
    taken: Vec<Vec<u64>>,
    measure: Vec<[f32; 4]>,
}

impl<'a> Nest<'a> {
    /// `within` is the outline of the fabric, when it is not a rectangle.
    pub fn new(
        items: &'a [Item],
        fabric: &'a Fabric,
        fixed: &'a [Vec<Vec2>],
        within: Option<&'a [Vec2]>,
    ) -> Nest<'a> {
        let shapes = items.iter().map(|i| i.shape + 1).max().unwrap_or(0);
        let mut masks: Vec<Vec<Mask>> = (0..shapes).map(|_| Vec::new()).collect();
        let mut measure = vec![[0.0f32; 4]; shapes];
        for item in items {
            if masks[item.shape].is_empty() && !item.ways.is_empty() {
                let mark = |k: usize| item.marks.get(k).copied().unwrap_or(Vec2::ZERO);
                let of = |(k, w): (usize, &Vec<Vec2>)| Mask::new(w, fabric, mark(k), item.repeat);
                let of_edge = |(k, w): (usize, &Vec<Vec2>)| {
                    let [left, right, top, bottom] = fabric.buffer;
                    if item.far.get(k).copied().unwrap_or(false) {
                        let edge = Fabric { buffer: [left, fabric.cell, top, bottom], ..*fabric };
                        let mut mask = Mask::new(w, &edge, mark(k), item.repeat);
                        (mask.size.x, mask.far) = (mask.size.x - fabric.cell, true);
                        return mask;
                    }
                    let edge = Fabric { buffer: [0.0, right, top, bottom], ..*fabric };
                    Mask::new(w, &edge, mark(k), item.repeat)
                };
                let of_line = |(k, w): (usize, &Vec<Vec2>)| {
                    // Its corner falls inside a cell: it covers one more each way than it would on the grid.
                    let [left, right, top, bottom] = fabric.buffer;
                    let wide = [left, right + fabric.cell, top + fabric.cell, bottom];
                    let mut mask = Mask::new(w, &Fabric { buffer: wide, ..*fabric }, mark(k), Vec2::ZERO);
                    mask.size -= v2(fabric.cell, fabric.cell);
                    (mask.repeat, mask.on) = (item.repeat, item.on.get(k).copied());
                    mask
                };
                let ways = item.ways.iter().enumerate();
                masks[item.shape] = match (item.at_edge, item.on.is_empty()) {
                    (true, _) => ways.map(of_edge).collect(),
                    (_, false) => ways.map(of_line).collect(),
                    _ => ways.map(of).collect(),
                };
                let (lo, hi) = geom::bounds(&item.ways[0]);
                let size = hi - lo;
                measure[item.shape] = [
                    geom::signed_area(&item.ways[0]).abs(),
                    size.y,
                    size.x,
                    size.x + size.y + 2.0 * size.x.max(size.y),
                ];
            }
        }
        let words = ((fabric.width / fabric.cell).ceil() as usize).div_ceil(64) + 1;
        let mut taken: Vec<Vec<u64>> = Vec::new();
        for line in fixed {
            // Its corner falls inside a cell: it covers one more each way than it would on the grid.
            let (lo, _) = geom::bounds(line);
            let [left, _, _, bottom] = fabric.buffer;
            let from = v2(lo.x - left, lo.y - bottom);
            let wide = Fabric {
                buffer: [left, fabric.buffer[1] + fabric.cell, fabric.buffer[2] + fabric.cell, bottom],
                ..*fabric
            };
            let mask = Mask::new(line, &wide, Vec2::ZERO, Vec2::ZERO);
            let cell = |v: f32| (v / fabric.cell).floor().max(0.0) as usize;
            if from.x < fabric.width {
                mask.mark(&mut taken, words, cell(from.x), cell(from.y));
            }
        }
        if let Some(shape) = within {
            // Every cell that is not wholly on it is taken.
            let (_, hi) = geom::bounds(shape);
            let (cell, reach) = (fabric.cell, 0.7072 * fabric.cell);
            let columns = (fabric.width / cell).ceil() as usize + 1;
            for y in 0..(hi.y / cell).ceil() as usize + 1 {
                if taken.len() <= y {
                    taken.push(vec![0; words]);
                }
                for x in 0..columns {
                    let middle = v2(x as f32 + 0.5, y as f32 + 0.5) * cell;
                    let on = geom::point_in_polygon(middle, shape)
                        && geom::distance_to_polygon(middle, shape) >= reach;
                    if !on && x / 64 < words {
                        taken[y][x / 64] |= 1 << (x % 64);
                    }
                }
            }
        }
        Nest { items, fabric, fixed, within, masks, taken, measure }
    }

    /// What a plan comes to.
    fn try_plan(&self, plan: &Plan) -> Outcome {
        let spots = lay(self.items, plan, &self.masks, self.fabric, &self.taken);
        let left = spots.iter().filter(|s| s.is_none()).count();
        let end = |(item, spot): (&Item, &Option<Spot>)| {
            let top = |s: Spot| {
                let m = &self.masks[item.shape][s.way];
                s.by.y - m.to_corner.y + m.size.y
            };
            spot.map_or(0.0, top)
        };
        let (mut length, mut sum) = (0.0f32, 0.0f32);
        for x in self.items.iter().zip(&spots) {
            let top = end(x);
            length = length.max(top);
            sum += top * top;
        }
        Outcome { left, length, sum, spots }
    }

    /// From the largest to the smallest, by each of several ideas of large.
    pub fn lay(&self, effort: Effort) -> Vec<Option<Spot>> {
        if self.items.is_empty() {
            return Vec::new();
        }
        let items = self.items;
        let mut best: Option<(Outcome, Plan)> = None;
        for by in 0..if effort == Effort::Rough { 1 } else { 4 } {
            let mut order: Vec<usize> = (0..items.len()).collect();
            order.sort_by(|&a, &b| {
                let (p, q) = (&items[a], &items[b]);
                let of = |i: &Item| self.measure[i.shape][by];
                let larger = of(q).total_cmp(&of(p));
                // A line has room for few: what lies on it goes before what may lie anywhere.
                let on = |i: &Item| !self.masks[i.shape].iter().any(|m| m.on.is_some());
                p.run
                    .cmp(&q.run)
                    .then(on(p).cmp(&on(q)))
                    .then(larger)
                    .then(p.shape.cmp(&q.shape))
                    .then(a.cmp(&b))
            });
            let plan = Plan { order, way: vec![None; items.len()] };
            let found = self.try_plan(&plan);
            if best.as_ref().is_none_or(|(b, _)| found.beats(b)) {
                best = Some((found, plan));
            }
        }
        let Some((best, plan)) = best else { return Vec::new() };
        // A few pieces leave time to look further at once.
        let tries = if effort == Effort::Rough || items.len() > 80 { 0 } else { 1_200 / items.len().max(20) };
        self.change(best, plan, tries, 1).spots
    }

    /// Goes on from how the items lie now: changes their order a little, many times, and keeps what
    /// takes no more fabric. `round` gives each call changes of its own.
    pub fn improve(&self, now: &[Option<(Vec2, usize)>], tries: usize, round: u32) -> Vec<Option<Spot>> {
        let mut order: Vec<usize> = (0..self.items.len()).collect();
        let place = |i: usize| now.get(i).copied().flatten().map_or((f32::MAX, 0.0), |(p, _)| (p.y, p.x));
        order.sort_by(|&a, &b| {
            let ((y, x), (v, u)) = (place(a), place(b));
            self.items[a]
                .run
                .cmp(&self.items[b].run)
                .then(y.total_cmp(&v))
                .then(x.total_cmp(&u))
                .then(a.cmp(&b))
        });
        let way = (0..self.items.len()).map(|i| now.get(i).copied().flatten().map(|n| n.1)).collect();
        let plan = Plan { order, way };
        let first = self.try_plan(&plan);
        self.change(first, plan, tries, round.wrapping_add(1)).spots
    }

    fn change(&self, mut best: Outcome, mut plan: Plan, tries: usize, round: u32) -> Outcome {
        let mut seed = 0x2545_f491u32 ^ round.wrapping_mul(0x9E37_79B1);
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % n.max(1)
        };
        let n = plan.order.len();
        for _ in 0..if n > 1 { tries } else { 0 } {
            let mut other = plan.clone();
            // One piece earlier or later, two that change places, or one that lies another way; often
            // more than one change, or the search would stay where it is.
            for _ in 0..=random(3) {
                match random(4) {
                    0 => other.order.swap(random(n), random(n)),
                    1 => {
                        let i = random(n);
                        let ways = self.masks[self.items[i].shape].len();
                        other.way[i] = if random(3) == 0 { None } else { Some(random(ways)) };
                    }
                    _ => {
                        let moved = other.order.remove(random(n));
                        other.order.insert(random(n), moved);
                    }
                }
            }
            // Runs stay one after another.
            other.order.sort_by_key(|&i| self.items[i].run);
            let found = self.try_plan(&other);
            if !best.beats(&found) {
                (best, plan) = (found, other);
            }
        }
        best
    }

    /// How far along the fabric the pieces go.
    pub fn length(&self, spots: &[Option<Spot>]) -> f32 {
        let top = |(item, spot): (&Item, &Option<Spot>)| {
            let s = (*spot)?;
            let first = self.items.iter().find(|x| x.shape == item.shape && !x.ways.is_empty())?;
            Some(geom::bounds(&first.ways[s.way]).1.y + s.by.y)
        };
        self.items.iter().zip(spots).filter_map(top).fold(0.0, f32::max)
    }

    /// Brings the pieces together by what the grid left between them: each slides down and to the
    /// left until it touches, unless the design holds it.
    pub fn settle(&self, spots: &mut [Option<Spot>]) {
        // On a remnant's own outline they stay where the grid put them, clear of it.
        if self.within.is_some() {
            return;
        }
        let outline = |i: usize, s: Spot| -> Vec<Vec2> {
            let first = self.items.iter().find(|x| x.shape == self.items[i].shape && !x.ways.is_empty());
            first.map_or(Vec::new(), |x| x.ways[s.way].iter().map(|&p| p + s.by).collect())
        };
        let mut lines: Vec<Vec<Vec2>> =
            spots.iter().enumerate().map(|(i, s)| s.map_or(Vec::new(), |s| outline(i, s))).collect();
        let mut order: Vec<usize> = (0..spots.len()).filter(|&i| spots[i].is_some()).collect();
        order.sort_by(|&a, &b| {
            geom::bounds(&lines[a]).0.y.total_cmp(&geom::bounds(&lines[b]).0.y).then(a.cmp(&b))
        });
        let [left, right, top, bottom] = self.fabric.buffer;
        for _ in 0..2 {
            for &i in &order {
                let Some(spot) = spots[i] else { continue };
                let repeat = self.items[i].repeat;
                for down in [true, false] {
                    // On the edge, or on a line, it only slides along it.
                    let line = self.masks[self.items[i].shape][spot.way].on.map(|(_, d)| d);
                    let held = line.is_some_and(|d| if down { d.x.abs() > 1e-3 } else { d.y.abs() > 1e-3 });
                    if held || (!down && self.items[i].at_edge) {
                        continue;
                    }
                    if (if down { repeat.y } else { repeat.x }) > 0.0 {
                        continue;
                    }
                    let (lo, hi) = geom::bounds(&lines[i]);
                    let mut far = if down { lo.y - bottom } else { lo.x - left };
                    if let (false, Some((_, wall))) = (down, self.fabric.wall) {
                        far = if lo.x >= wall { far.min(lo.x - left - wall) } else { far };
                    }
                    if far < 0.01 {
                        continue;
                    }
                    // Seen along the way it slides, which is made downwards for both.
                    let flat = |p: &Vec<Vec2>| -> Vec<Vec2> {
                        if down {
                            p.clone()
                        } else {
                            p.iter().map(|q| v2(q.y, q.x)).collect()
                        }
                    };
                    let (gap, side) =
                        if down { (top + bottom, left + right) } else { (left + right, top + bottom) };
                    let own = flat(&lines[i]);
                    let runs = self.items[i].run;
                    let others = lines.iter().enumerate().filter(|(k, l)| *k != i && !l.is_empty());
                    let others = others.map(|(k, l)| (l, self.items[k].run < runs));
                    for (line, before) in others.chain(self.fixed.iter().map(|l| (l, false))) {
                        let (a, b) = geom::bounds(line);
                        if before && down {
                            // A later size stays after the one before.
                            far = far.min((lo.y - bottom - b.y - top).max(0.0));
                        }
                        let beside = if down {
                            b.x + side < lo.x || hi.x + side < a.x || a.y > hi.y
                        } else {
                            b.y + side < lo.y || hi.y + side < a.y || a.x > hi.x
                        };
                        if !beside {
                            let there = flat(line);
                            for shift in if side > 0.0 { &[0.0, -1.0, 1.0][..] } else { &[0.0][..] } {
                                let moved: Vec<Vec2> =
                                    there.iter().map(|p| *p + v2(shift * side, 0.0)).collect();
                                far = far.min((drop_onto(&own, &moved) - gap).max(0.0));
                            }
                        }
                    }
                    // A hair between them: pieces that touch exactly would overlap by rounding.
                    far -= HAIR;
                    if far > 0.01 {
                        let by = if down { v2(0.0, -far) } else { v2(-far, 0.0) };
                        let moved: Vec<Vec2> = lines[i].iter().map(|&p| p + by).collect();
                        let free = |l: &Vec<Vec2>| l.is_empty() || !overlap(&moved, l);
                        if lines.iter().enumerate().all(|(k, l)| k == i || free(l))
                            && self.fixed.iter().all(free)
                        {
                            lines[i] = moved;
                            spots[i] = Some(Spot { by: spots[i].map_or(spot.by, |s| s.by) + by, ..spot });
                        }
                    }
                }
            }
        }
    }
}

/// What is left between pieces that were brought together, millimetres.
const HAIR: f32 = 0.05;

/// How far a polygon falls before it touches another that lies under some of it.
fn drop_onto(a: &[Vec2], b: &[Vec2]) -> f32 {
    // Corners of one against the sides of the other, both ways.
    let fall = |points: &[Vec2], sides: &[Vec2], sign: f32| {
        let mut least = f32::INFINITY;
        for k in 0..sides.len() {
            let (p, q) = (sides[k], sides[(k + 1) % sides.len()]);
            let (p, q) = if p.x <= q.x { (p, q) } else { (q, p) };
            if q.x - p.x < 1e-4 {
                continue;
            }
            for c in points.iter().filter(|c| c.x > p.x - 1e-3 && c.x < q.x + 1e-3) {
                let y = p.y + (q.y - p.y) * ((c.x - p.x) / (q.x - p.x)).clamp(0.0, 1.0);
                let gap = (c.y - y) * sign;
                if gap > -0.02 {
                    least = least.min(gap.max(0.0));
                }
            }
        }
        least
    };
    fall(a, b, 1.0).min(fall(b, a, -1.0))
}

/// What laying the items came to: how many are left out, how much fabric it takes, how far back they
/// lie all together, and where each lies.
struct Outcome {
    left: usize,
    length: f32,
    sum: f32,
    spots: Vec<Option<Spot>>,
}

impl Outcome {
    fn beats(&self, other: &Outcome) -> bool {
        (self.left, self.length, self.sum) < (other.left, other.length, other.sum)
    }
}

/// Whether two closed polygons share any area. Touching is not sharing.
pub fn overlap(a: &[Vec2], b: &[Vec2]) -> bool {
    let ((alo, ahi), (blo, bhi)) = (geom::bounds(a), geom::bounds(b));
    let apart = 0.01;
    if ahi.x <= blo.x + apart || bhi.x <= alo.x + apart || ahi.y <= blo.y + apart || bhi.y <= alo.y + apart {
        return false;
    }
    let side = |p: &[Vec2], i: usize| (p[i], p[(i + 1) % p.len()]);
    for i in 0..a.len() {
        let (p, q) = side(a, i);
        for k in 0..b.len() {
            let (r, s) = side(b, k);
            if geom::segments_cross(p, q, r, s) {
                return true;
            }
        }
    }
    // No side crosses another: if they share any area it is between two levels where a corner lies,
    // and half way between those both are cut by the same stretch of a line.
    let (low, high) = (alo.y.max(blo.y), ahi.y.min(bhi.y));
    let mut levels: Vec<f32> = a.iter().chain(b).map(|p| p.y).filter(|y| *y > low && *y < high).collect();
    levels.extend([low, high]);
    levels.sort_by(f32::total_cmp);
    levels.windows(2).filter(|w| w[1] - w[0] > apart).any(|w| {
        let y = (w[0] + w[1]) * 0.5;
        let (p, q) = (cuts(a, y), cuts(b, y));
        p.chunks_exact(2).any(|p| q.chunks_exact(2).any(|q| p[1].min(q[1]) - p[0].max(q[0]) > apart))
    })
}

/// Where a level line enters and leaves a polygon, in order.
fn cuts(p: &[Vec2], y: f32) -> Vec<f32> {
    let mut out: Vec<f32> = (0..p.len())
        .map(|i| (p[i], p[(i + 1) % p.len()]))
        .filter(|(a, b)| (a.y > y) != (b.y > y))
        .map(|(a, b)| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
        .collect();
    out.sort_by(f32::total_cmp);
    out
}

/// A point inside a polygon.
pub fn inner_point(p: &[Vec2]) -> Option<Vec2> {
    let (lo, hi) = geom::bounds(p);
    let y = lo.y + (hi.y - lo.y) * 0.4937;
    let cuts = cuts(p, y);
    let widest = cuts.chunks_exact(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))?;
    Some(v2((widest[0] + widest[1]) * 0.5, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nest(items: &[Item], fabric: &Fabric, quick: bool) -> Vec<Option<Spot>> {
        let n = Nest::new(items, fabric, &[], None);
        let mut spots = n.lay(if quick { Effort::Rough } else { Effort::Close });
        n.settle(&mut spots);
        spots
    }

    fn rect(w: f32, h: f32) -> Vec<Vec2> {
        vec![v2(0.0, 0.0), v2(w, 0.0), v2(w, h), v2(0.0, h)]
    }

    fn moved(p: &[Vec2], by: Vec2) -> Vec<Vec2> {
        p.iter().map(|&q| q + by).collect()
    }

    #[test]
    fn equal_rectangles_fill_the_width() {
        let items: Vec<Item> =
            (0..8).map(|_| Item { ways: vec![rect(250.0, 100.0)], shape: 0, ..Item::default() }).collect();
        let fabric = Fabric { width: 1000.0, wall: None, max_length: 1e6, buffer: [0.0; 4], cell: 5.0 };
        let spots = nest(&items, &fabric, true);
        let ends: Vec<f32> = spots.iter().map(|s| s.unwrap().by.y + 100.0).collect();
        // Four across, two rows; a side on the line between two cells touches both.
        assert!(ends.iter().all(|e| *e <= 210.0), "{ends:?}");
    }

    #[test]
    fn pieces_never_overlap_nor_leave_the_fabric_and_keep_their_margins() {
        // Triangles and an L, which only a close nest puts inside each other's hollows.
        let tri = vec![v2(0.0, 0.0), v2(300.0, 0.0), v2(0.0, 400.0)];
        let ell = vec![
            v2(0.0, 0.0),
            v2(300.0, 0.0),
            v2(300.0, 80.0),
            v2(90.0, 80.0),
            v2(90.0, 500.0),
            v2(0.0, 500.0),
        ];
        let turned = |p: &[Vec2]| p.iter().map(|q| v2(-q.x, -q.y)).collect::<Vec<_>>();
        let items: Vec<Item> = (0..12)
            .map(|i| {
                let p = if i % 2 == 0 { &tri } else { &ell };
                Item { ways: vec![p.clone(), turned(p)], shape: i % 2, ..Item::default() }
            })
            .collect();
        for buffer in [[0.0; 4], [6.0, 4.0, 10.0, 0.0]] {
            let fabric = Fabric { width: 900.0, wall: None, max_length: 1e6, buffer, cell: 4.0 };
            let spots = nest(&items, &fabric, false);
            let laid: Vec<Vec<Vec2>> = items
                .iter()
                .zip(&spots)
                .map(|(i, s)| moved(&i.ways[s.unwrap().way], s.unwrap().by))
                .collect();
            for (i, p) in laid.iter().enumerate() {
                let (lo, hi) = geom::bounds(p);
                assert!(
                    lo.x >= buffer[0] - 0.01 && hi.x <= 900.0 - buffer[1] + 0.01 && lo.y >= buffer[3] - 0.01
                );
                for q in &laid[i + 1..] {
                    assert!(!overlap(p, q));
                    // Moved by the sum of the margins, still apart.
                    assert!(!overlap(&moved(p, v2(buffer[0] + buffer[1], 0.0)), q));
                    assert!(!overlap(&moved(p, v2(0.0, buffer[2] + buffer[3])), q));
                }
            }
            let end = laid.iter().map(|p| geom::bounds(p).1.y).fold(0.0, f32::max);
            let area: f32 = laid.iter().map(|p| geom::signed_area(p).abs()).sum();
            assert!(area / (end * 900.0) > 0.6, "only {} of the fabric used", area / (end * 900.0));
            assert_eq!(spots, nest(&items, &fabric, false));
        }
    }

    #[test]
    fn what_does_not_fit_is_left_out_and_runs_follow_each_other() {
        let item =
            |w: f32, h: f32, shape, run| Item { ways: vec![rect(w, h)], shape, run, ..Item::default() };
        let items = [
            item(1200.0, 50.0, 0, 0),
            item(400.0, 400.0, 1, 0),
            item(400.0, 100.0, 2, 1),
            item(400.0, 100.0, 2, 1),
        ];
        let fabric = Fabric { width: 1000.0, wall: None, max_length: 505.0, buffer: [0.0; 4], cell: 5.0 };
        let spots = nest(&items, &fabric, true);
        assert_eq!(spots[0], None);
        assert!(spots[2].unwrap().by.y >= 400.0 && spots[3].unwrap().by.y >= 400.0);
        let short = Fabric { max_length: 300.0, ..fabric };
        assert_eq!(nest(&items, &short, true)[1], None);
        assert!(
            overlap(&rect(10.0, 10.0), &rect(10.0, 10.0))
                && overlap(&rect(10.0, 10.0), &moved(&rect(2.0, 2.0), v2(4.0, 4.0)))
        );
        assert!(!overlap(&rect(10.0, 10.0), &moved(&rect(10.0, 10.0), v2(10.0, 0.0))));
    }

    #[test]
    fn what_matches_the_design_falls_on_it_and_fixed_pieces_stay_clear() {
        let item = |repeat: Vec2| Item {
            ways: vec![rect(230.0, 170.0)],
            marks: vec![v2(10.0, 20.0)],
            repeat,
            ..Item::default()
        };
        let items: Vec<Item> = (0..6).map(|i| item(if i < 4 { v2(0.0, 70.0) } else { Vec2::ZERO })).collect();
        // Free ones are another shape.
        let items: Vec<Item> =
            items.into_iter().enumerate().map(|(i, x)| Item { shape: (i >= 4) as usize, ..x }).collect();
        let fabric = Fabric { width: 800.0, wall: None, max_length: 1e6, buffer: [2.0; 4], cell: 4.0 };
        let fixed = vec![moved(&rect(100.0, 100.0), v2(350.0, 101.0))];
        let n = Nest::new(&items, &fabric, &fixed, None);
        let mut spots = n.lay(Effort::Close);
        n.settle(&mut spots);
        let laid: Vec<Vec<Vec2>> = spots.iter().map(|s| moved(&rect(230.0, 170.0), s.unwrap().by)).collect();
        for (i, p) in laid.iter().enumerate() {
            assert!(!overlap(p, &fixed[0]));
            assert!(laid[i + 1..].iter().all(|q| !overlap(p, q)));
            if i < 4 {
                let off = (p[0].y + 20.0).rem_euclid(70.0);
                assert!(off.min(70.0 - off) < 0.02, "{off}");
            }
        }
        // More rounds never take more fabric.
        let end = |s: &[Option<Spot>]| s.iter().map(|s| s.unwrap().by.y).fold(0.0, f32::max);
        let now: Vec<_> = spots.iter().map(|s| s.map(|s| (s.by, s.way))).collect();
        assert!(end(&n.improve(&now, 40, 3)) <= end(&n.lay(Effort::Rough)) + 0.01);
    }

    #[test]
    fn settling_closes_what_the_grid_leaves() {
        let items: Vec<Item> =
            (0..6).map(|_| Item { ways: vec![rect(301.0, 202.0)], ..Item::default() }).collect();
        let fabric = Fabric { width: 1000.0, wall: None, max_length: 1e6, buffer: [1.0; 4], cell: 10.0 };
        let spots = nest(&items, &fabric, true);
        let ends = spots.iter().map(|s| s.unwrap().by.y + 202.0).fold(0.0, f32::max);
        assert!((ends - (2.0 * 204.0 - 1.0)).abs() < 0.2, "{ends}");
        let laid: Vec<_> = spots.iter().map(|s| moved(&rect(301.0, 202.0), s.unwrap().by)).collect();
        assert!(laid.iter().enumerate().all(|(i, p)| laid[i + 1..].iter().all(|q| !overlap(p, q))));
    }
}
