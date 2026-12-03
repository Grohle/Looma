//! What is left of a fabric once the pieces are laid: found, cut to what is worth keeping, named, and
//! kept as bolts that other markers use up.

use super::{ok, refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::Id;
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::production::{Bolt, Fold, Remnant, MAX_BOLTS, MAX_SHAPE};
use cc_core::region::{polygon, Stroke, Web};

/// The cell (millimetres) in which free fabric is looked for.
const CELL: f32 = 10.0;

fn sides(shape: &[Vec2]) -> Vec<Stroke> {
    (0..shape.len())
        .map(|i| Stroke { start: shape[i], controls: vec![], end: shape[(i + 1) % shape.len()] })
        .collect()
}

/// Cells that are free, as outlines: every group of them that can hold a square of `least`.
fn outlines(free: &[Vec<bool>], least: f32) -> Vec<Vec<Vec2>> {
    let (rows, columns) = (free.len(), free.first().map_or(0, Vec::len));
    let size = ((least / CELL).round() as usize).max(1);
    if rows < size || columns < size {
        return Vec::new();
    }
    // Only where such a square fits: thin strips between pieces are no use to anybody.
    let mut sum = vec![vec![0u32; columns + 1]; rows + 1];
    for y in 0..rows {
        for x in 0..columns {
            sum[y + 1][x + 1] = sum[y][x + 1] + sum[y + 1][x] - sum[y][x] + free[y][x] as u32;
        }
    }
    let mut kept = vec![vec![false; columns]; rows];
    for y in 0..=rows - size {
        for x in 0..=columns - size {
            let all = sum[y + size][x + size] + sum[y][x] - sum[y][x + size] - sum[y + size][x];
            if all as usize == size * size {
                for row in kept.iter_mut().skip(y).take(size) {
                    row[x..x + size].fill(true);
                }
            }
        }
    }
    // A piece with free fabric all round it would be inside the remnant: it is opened there.
    loop {
        let (rings, holes) = rings(&kept);
        if holes.is_empty() {
            return rings;
        }
        for hole in holes {
            let (lo, hi) = geom::bounds(&hole);
            let y = (((lo.y + hi.y) * 0.5) / CELL) as usize;
            kept[y.min(rows - 1)].fill(false);
        }
    }
}

/// The groups of cells that are kept: the outlines round them, and those of the holes in them.
fn rings(kept: &[Vec<bool>]) -> (Vec<Vec<Vec2>>, Vec<Vec<Vec2>>) {
    let (rows, columns) = (kept.len(), kept.first().map_or(0, Vec::len));
    // Round each group, counter-clockwise: its border is every side between it and the rest.
    let at = |x: isize, y: isize| {
        x >= 0 && y >= 0 && (y as usize) < rows && (x as usize) < columns && kept[y as usize][x as usize]
    };
    let mut border: std::collections::BTreeMap<(isize, isize), Vec<(isize, isize)>> = Default::default();
    for y in 0..rows as isize {
        for x in 0..columns as isize {
            if !at(x, y) {
                continue;
            }
            for (out, from, to) in [
                (at(x, y - 1), (x, y), (x + 1, y)),
                (at(x + 1, y), (x + 1, y), (x + 1, y + 1)),
                (at(x, y + 1), (x + 1, y + 1), (x, y + 1)),
                (at(x - 1, y), (x, y + 1), (x, y)),
            ] {
                if !out {
                    border.entry(from).or_default().push(to);
                }
            }
        }
    }
    let (mut found, mut holes) = (Vec::new(), Vec::new());
    while let Some((&start, _)) = border.iter().next() {
        let mut ring = vec![start];
        let mut here = start;
        let mut came = (0, 0);
        while let Some(ways) = border.get_mut(&here) {
            // Where two groups touch by a corner, the way that keeps to this one turns left.
            let left = |t: &(isize, isize)| {
                let d = (t.0 - here.0, t.1 - here.1);
                came.0 * d.1 - came.1 * d.0
            };
            let k = (0..ways.len()).max_by_key(|&k| left(&ways[k])).unwrap_or(0);
            let next = ways.swap_remove(k);
            if ways.is_empty() {
                border.remove(&here);
            }
            came = (next.0 - here.0, next.1 - here.1);
            here = next;
            if here == start {
                break;
            }
            ring.push(here);
        }
        let points: Vec<Vec2> = ring.iter().map(|p| v2(p.0 as f32, p.1 as f32) * CELL).collect();
        if geom::signed_area(&points) > 0.0 {
            found.push(straight(&points));
        } else {
            holes.push(points);
        }
    }
    (found, holes)
}

/// The corners of a closed outline of cells where it turns.
fn straight(points: &[Vec2]) -> Vec<Vec2> {
    let n = points.len();
    (0..n)
        .filter(|&i| {
            let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
            (b - a).cross(c - b).abs() > 1e-3
        })
        .map(|i| points[i])
        .collect()
}

/// Whether an outline is a rectangle that stands straight.
fn rectangular(shape: &[Vec2]) -> bool {
    let (lo, hi) = geom::bounds(shape);
    (geom::signed_area(shape).abs() - (hi.x - lo.x) * (hi.y - lo.y)).abs() < 1.0
}

impl Session {
    pub(super) fn edit_remnants(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "remnant.find" => self.remnant_find(a),
            "remnant.split" => self.remnant_split(a),
            "remnant.erase" => self.remnant_erase(a),
            "remnant.rename" => self.remnant_rename(a),
            "remnant.delete" => self.remnant_delete(a),
            "remnant.keep" => self.remnant_keep(a),
            _ => return None,
        })
    }

    fn remnant(&self, id: Id) -> Result<Remnant, CommandError> {
        let found = self.doc.production.remnants.iter().find(|r| r.id == id).cloned();
        found.ok_or_else(|| CommandError::not_found("remnant", id))
    }

    fn push_remnant(&mut self, fabric: Id, bolt: Id, shape: Vec<Vec2>) -> Result<Id, CommandError> {
        if self.doc.production.remnants.len() >= MAX_BOLTS || shape.len() > MAX_SHAPE {
            return Err(refused("that is more remnants than can be kept"));
        }
        let word = self.language.name("Remnant").to_string();
        let taken = |n: &String| {
            self.doc.production.remnants.iter().any(|r| r.name == *n)
                || self.doc.production.bolts.iter().any(|r| r.name == *n)
        };
        let name = (1..).map(|k| format!("{word} {k}")).find(|n| !taken(n)).unwrap_or(word);
        let id = self.doc.new_id();
        self.doc.production.remnants.push(Remnant { id, fabric, bolt, name, shape });
        Ok(id)
    }

    /// Looks for what is worth keeping on a fabric: what is beyond the last piece, and what is free
    /// between them, a margin away from all of them.
    fn remnant_find(&mut self, a: &Args<'_>) -> CommandResult {
        let fabric = a.need_id("fabric")?;
        self.doc.fabric(fabric).ok_or_else(|| CommandError::not_found("fabric", fabric))?;
        let margin = a.number("margin", 0.0, 500.0)?.unwrap_or(10.0);
        let least = a.number("least", 10.0, 5_000.0)?.unwrap_or(200.0);
        self.doc.production.remnants.retain(|r| r.fabric != fabric);
        let laid = self.laid().into_iter().find(|l| l.fabric == fabric);
        let mut shapes: Vec<(Id, Vec<Vec2>)> = Vec::new();
        for (bolt, length, _) in laid.iter().flat_map(|l| &l.bolts).filter(|b| b.2 > 0) {
            let (from, to) = self.usable(bolt);
            // Doubled, it is looked at opened out, about the fold at its start: from where, to where, and
            // at what place of the doubled fabric each of it lies.
            let fold = laid.as_ref().map_or(Fold::Open, |l| l.roll.fold);
            let wall = self.wall(bolt).unwrap_or((to, to));
            let (l, r) = match fold {
                Fold::Open => (from, to),
                Fold::One => (-to, to),
                Fold::Both => (-wall.0, 2.0 * to - wall.1),
            };
            let lies = |x: f32| if fold == Fold::Both && x > to { 2.0 * to - x } else { x.abs() };
            let end = if bolt.shape.is_empty() { *length } else { bolt.length };
            let mut lines = Vec::new();
            for x in
                self.doc.production.marker.placed.iter().filter(|x| (x.fabric, x.bolt) == (fabric, bolt.id))
            {
                let Some(piece) = self.cut_shape(x.pattern, x.size) else { continue };
                let line = self.taken(&piece, x);
                let box_ = geom::bounds(&line);
                lines.push((line, box_));
            }
            // A cell is free when its middle is far enough from everything for all of it to be.
            let reach = margin + 0.7072 * CELL;
            let cell = |x: usize, y: usize| {
                let across = l + (x as f32 + 0.5) * CELL;
                let q = v2(lies(across), (y as f32 + 0.5) * CELL);
                let on = across + 0.5 * CELL <= r
                    && (bolt.shape.is_empty()
                        || (geom::point_in_polygon(q, &bolt.shape)
                            && geom::distance_to_polygon(q, &bolt.shape) >= 0.7072 * CELL));
                on && lines.iter().all(|(line, (lo, hi))| {
                    let far =
                        q.x < lo.x - reach || q.y < lo.y - reach || q.x > hi.x + reach || q.y > hi.y + reach;
                    far || (!geom::point_in_polygon(q, line) && geom::distance_to_polygon(q, line) >= reach)
                })
            };
            let (columns, rows) = (((r - l) / CELL).ceil() as usize, (end / CELL).floor() as usize);
            let free: Vec<Vec<bool>> =
                (0..rows).map(|y| (0..columns).map(|x| cell(x, y)).collect()).collect();
            for shape in outlines(&free, least) {
                shapes.push((bolt.id, shape.into_iter().map(|q| q + v2(l, 0.0)).collect()));
            }
            // Beyond the last piece, when it is known how much there is.
            let beyond = length + margin;
            if bolt.shape.is_empty() && bolt.length - beyond >= least {
                shapes.push((
                    bolt.id,
                    vec![v2(l, beyond), v2(r, beyond), v2(r, bolt.length), v2(l, bolt.length)],
                ));
            }
        }
        let mut made = Vec::new();
        for (bolt, shape) in shapes {
            made.push(self.push_remnant(fabric, bolt, shape)?);
        }
        Ok(Json::obj().with("remnants", super::ids(made)))
    }

    /// Puts the parts of a remnant in its place: the first keeps its name.
    fn remnant_becomes(&mut self, old: &Remnant, parts: Vec<Vec<Vec2>>) -> CommandResult {
        let all = &mut self.doc.production.remnants;
        let mut parts = parts.into_iter();
        let mut made = Vec::new();
        match (parts.next(), all.iter_mut().find(|r| r.id == old.id)) {
            (Some(first), Some(r)) => {
                r.shape = first;
                made.push(old.id);
            }
            _ => all.retain(|r| r.id != old.id),
        }
        for shape in parts {
            made.push(self.push_remnant(old.fabric, old.bolt, shape)?);
        }
        Ok(Json::obj().with("remnants", super::ids(made)))
    }

    /// Cuts a remnant along a straight line across it.
    fn remnant_split(&mut self, a: &Args<'_>) -> CommandResult {
        let old = self.remnant(a.need_id("remnant")?)?;
        let far = 1.0e6;
        let n = |name: &str| a.need_number(name, -far, far);
        let (from, to) = (v2(n("from_x")?, n("from_y")?), v2(n("to_x")?, n("to_y")?));
        if from.distance(to) < 1.0 {
            return Err(CommandError::bad("the limit needs two places apart"));
        }
        let (lo, hi) = geom::bounds(&old.shape);
        // As far as the remnant goes, whatever was drawn of it.
        let d = (to - from).normalized() * (from.distance((lo + hi) * 0.5) + lo.distance(hi) + 10.0);
        let mut strokes = sides(&old.shape);
        strokes.push(Stroke { start: from - d, controls: vec![], end: from + d });
        let web = Web::new(strokes);
        let side = |q: Vec2| geom::point_in_polygon(q, &old.shape).then(|| d.cross(q - from) > 0.0);
        let mut parts: Vec<Vec<Vec2>> = Vec::new();
        for s in [true, false] {
            parts.extend(web.areas(side, |x| *x == Some(s)).iter().map(polygon));
        }
        parts.retain(|p| geom::signed_area(p) > 0.0);
        if parts.len() < 2 {
            return Err(refused("the limit does not cross the remnant"));
        }
        parts.sort_by(|p, q| geom::signed_area(q).total_cmp(&geom::signed_area(p)));
        self.remnant_becomes(&old, parts)
    }

    /// Takes a rectangle out of a remnant.
    fn remnant_erase(&mut self, a: &Args<'_>) -> CommandResult {
        let old = self.remnant(a.need_id("remnant")?)?;
        let far = 1.0e6;
        let n = |name: &str| a.need_number(name, -far, far);
        let (p, q) = (v2(n("from_x")?, n("from_y")?), v2(n("to_x")?, n("to_y")?));
        let (lo, hi) = (p.min(q), p.max(q));
        if hi.x - lo.x < 1.0 || hi.y - lo.y < 1.0 {
            return Err(CommandError::bad("the part to erase needs two corners apart"));
        }
        let hole = vec![lo, v2(hi.x, lo.y), hi, v2(lo.x, hi.y)];
        let web = Web::new([sides(&old.shape), sides(&hole)].concat());
        let left = |q: Vec2| geom::point_in_polygon(q, &old.shape) && !geom::point_in_polygon(q, &hole);
        let rings: Vec<Vec<Vec2>> = web.areas(left, |x| *x).iter().map(polygon).collect();
        if rings.iter().any(|r| geom::signed_area(r) < 0.0) {
            return Err(refused("that would leave a hole: start from the edge of the remnant"));
        }
        let before = geom::signed_area(&old.shape);
        let after: f32 = rings.iter().map(|r| geom::signed_area(r)).sum();
        if before - after < 1.0 {
            return Err(refused("there is nothing of the remnant there"));
        }
        self.remnant_becomes(&old, rings)
    }

    fn remnant_rename(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("remnant")?;
        self.remnant(id)?;
        let name = cc_core::project::clean_name(a.text("name")?.unwrap_or(""));
        self.doc.production.remnants.iter_mut().filter(|r| r.id == id).for_each(|r| r.name = name.clone());
        ok()
    }

    /// Forgets some, or all of a fabric's.
    fn remnant_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = a.ids("remnants", MAX_BOLTS)?;
        let fabric = a.id("fabric")?;
        if ids.is_empty() && fabric.is_none() {
            return Err(CommandError::bad("say which remnants, or of which fabric"));
        }
        let before = self.doc.production.remnants.len();
        self.doc.production.remnants.retain(|r| !ids.contains(&r.id) && fabric != Some(r.fabric));
        Ok(Json::obj().with("removed", (before - self.doc.production.remnants.len()).into()))
    }

    /// Keeps the chosen ones as bolts of their fabric: the next marker can use them up. They are not
    /// used in this one, which still needs the fabric they are part of.
    fn remnant_keep(&mut self, a: &Args<'_>) -> CommandResult {
        let mut kept = Vec::new();
        for id in a.ids("remnants", MAX_BOLTS)? {
            let r = self.remnant(id)?;
            if self.doc.production.bolts.len() >= MAX_BOLTS {
                return Err(refused("the garment already keeps as many bolts as it can hold"));
            }
            let (lo, hi) = geom::bounds(&r.shape);
            let shape: Vec<Vec2> = r.shape.iter().map(|&q| q - lo).collect();
            let size = hi - lo;
            let bolt = Bolt {
                id: self.doc.new_id(),
                fabric: r.fabric,
                name: r.name,
                width: size.x.max(20.0),
                length: size.y,
                shape: if rectangular(&shape) { Vec::new() } else { shape.clone() },
                used: false,
            };
            kept.push(
                Json::obj()
                    .with("bolt", bolt.id.into())
                    .with("name", Json::str(&bolt.name))
                    .with("width", bolt.width.into())
                    .with("length", bolt.length.into())
                    .with(
                        "shape",
                        Json::Arr(
                            bolt.shape
                                .iter()
                                .map(|q| Json::Arr(vec![Json::f32(q.x), Json::f32(q.y)]))
                                .collect(),
                        ),
                    ),
            );
            self.doc.production.bolts.push(bolt);
            self.doc.production.remnants.retain(|x| x.id != id);
        }
        if kept.is_empty() {
            return Err(CommandError::bad("say which remnants to keep"));
        }
        Ok(Json::obj().with("bolts", Json::Arr(kept)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, Bench};
    use super::*;

    fn ids(j: &Json, key: &str) -> Vec<u32> {
        j.get(key).and_then(Json::as_array).unwrap().iter().map(|x| x.as_u32().unwrap()).collect()
    }

    fn area(b: &Bench, id: u32) -> f32 {
        geom::signed_area(&b.doc().production.remnants.iter().find(|r| r.id == id).unwrap().shape)
    }

    #[test]
    fn what_is_left_is_found_cut_named_and_used_up() {
        let mut b = Bench::new();
        b.piece(600.0, 500.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1400,"length":2000}}"#));
        assert!(ids(&b.run("remnant.find", &format!(r#"{{"fabric":{fabric}}}"#)), "remnants").is_empty());
        b.run("marker.nest", "{}");
        // Beside the piece, and all that is beyond it.
        let find = format!(r#"{{"fabric":{fabric},"margin":20,"least":300}}"#);
        let found = ids(&b.run("remnant.find", &find), "remnants");
        assert_eq!(found.len(), 2);
        let piece = vec![v2(0.0, 0.0), v2(600.0, 0.0), v2(600.0, 500.0), v2(0.0, 500.0)];
        for r in b.doc().production.remnants.clone() {
            assert!(r.shape.iter().all(|&q| geom::distance_to_polygon(q, &piece) >= 19.9), "{r:?}");
        }
        let (side, end) =
            if area(&b, found[0]) < area(&b, found[1]) { (found[0], found[1]) } else { (found[1], found[0]) };
        assert!((area(&b, end) - 1400.0 * 1480.0).abs() < 1400.0 * 10.0, "{}", area(&b, end));
        assert!((area(&b, side) - 780.0 * 500.0).abs() < 25_000.0, "{}", area(&b, side));
        // A limit across it, a part of it erased and forgotten, a name, and one is kept.
        let parts = b.run(
            "remnant.split",
            &format!(r#"{{"remnant":{end},"from_x":0,"from_y":1000,"to_x":900,"to_y":1000}}"#),
        );
        let parts = ids(&parts, "remnants");
        assert_eq!((parts.len(), parts[0]), (2, end));
        assert!((area(&b, end) - 1400.0 * 1000.0).abs() < 10.0);
        b.fails(
            "remnant.split",
            &format!(r#"{{"remnant":{end},"from_x":0,"from_y":10,"to_x":900,"to_y":10}}"#),
        );
        b.run(
            "remnant.erase",
            &format!(r#"{{"remnant":{end},"from_x":900,"from_y":1600,"to_x":1500,"to_y":2100}}"#),
        );
        assert!((area(&b, end) - (1_400_000.0 - 500.0 * 400.0)).abs() < 10.0);
        b.fails(
            "remnant.erase",
            &format!(r#"{{"remnant":{end},"from_x":100,"from_y":1300,"to_x":200,"to_y":1400}}"#),
        );
        b.run("remnant.delete", &format!(r#"{{"remnants":[{},{side}]}}"#, parts[1]));
        b.run("remnant.rename", &format!(r#"{{"remnant":{end},"name":"Esquina azul"}}"#));
        let kept = b.run("remnant.keep", &format!(r#"{{"remnants":[{end}]}}"#));
        let bolt = id(&kept.get("bolts").and_then(Json::as_array).unwrap()[0], "bolt");
        let it = b.doc().production.bolts[0].clone();
        assert_eq!((it.name.as_str(), it.shape.len(), it.used), ("Esquina azul", 6, false));
        assert!(b.doc().production.remnants.is_empty());
        // The next marker uses it up first, and nothing lies off its outline.
        b.run("marker.settings", r#"{"garments":5}"#);
        b.run("bolt.update", &format!(r#"{{"bolt":{bolt},"used":true}}"#));
        b.run("marker.nest", "{}");
        let placed = b.doc().production.marker.placed.clone();
        let on = placed.iter().filter(|x| x.bolt == bolt).count();
        assert!(on >= 2 && placed.len() == 5, "{on} of {}", placed.len());
        for x in placed.iter().filter(|x| x.bolt == bolt) {
            for c in [v2(-300.0, -250.0), v2(300.0, -250.0), v2(300.0, 250.0), v2(-300.0, 250.0)] {
                assert!(geom::point_in_polygon(c * 0.999 + x.at, &it.shape), "{x:?}");
            }
        }
        let report = b.run("marker.report", "{}");
        let f = &report.get("fabrics").and_then(Json::as_array).unwrap()[0];
        assert_eq!(f.get("bolts").and_then(Json::as_array).unwrap().len(), 2);
        assert!(num(f, "efficiency") < 1.0);
        b.run("bolt.delete", &format!(r#"{{"bolt":{bolt}}}"#));
        assert!(b.doc().production.marker.placed.iter().all(|x| x.bolt == 0));
    }

    #[test]
    fn a_piece_with_fabric_all_round_opens_the_remnant() {
        let mut b = Bench::new();
        let (p, _) = b.piece(200.0, 200.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("marker.add", &format!(r#"{{"pattern":{p},"x":700,"y":500}}"#));
        let (q, _) = b.piece(100.0, 100.0);
        b.run("marker.add", &format!(r#"{{"pattern":{q},"x":60,"y":1200}}"#));
        b.run("remnant.find", &format!(r#"{{"fabric":{fabric},"margin":10,"least":150}}"#));
        let found = b.doc().production.remnants.clone();
        assert!(found.len() >= 2);
        for r in &found {
            assert!(!geom::point_in_polygon(v2(700.0, 500.0), &r.shape));
        }
    }

    #[test]
    fn doubled_fabric_cuts_on_the_fold_and_in_pairs() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(500.0, 600.0);
        let (q, _) = b.piece(200.0, 300.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{q},"count":2}}"#));
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1200,"fold":"one"}}"#));
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"on_fold":"middle"}}"#));
        b.run("edge.set-allowance", &format!(r#"{{"pattern":{p},"width":10}}"#));
        b.run("marker.nest", "{}");
        let report = b.run("marker.report", "{}");
        let rows = report.get("rows").and_then(Json::as_array).unwrap().to_vec();
        // The whole piece is one cut of its half; the pair comes out of one too.
        assert_eq!(rows.iter().map(|r| num(r, "wanted")).collect::<Vec<_>>(), [1.0, 1.0]);
        assert_eq!((num(&rows[0], "width"), num(&rows[0], "height")), (260.0, 620.0));
        assert_eq!(rows[1].get("pairs").and_then(Json::as_bool), Some(true));
        let on = b.doc().production.marker.placed.iter().find(|x| x.pattern == p).copied().unwrap();
        assert!(on.at.x.abs() < 0.01, "its middle is on the fold: {on:?}");
        // By hand it slides along the fold and never off it.
        b.run("marker.place", &format!(r#"{{"piece":{},"dx":200,"dy":700}}"#, on.id));
        let moved = b.doc().production.marker.placed.iter().find(|x| x.id == on.id).copied().unwrap();
        assert!(moved.at.x.abs() < 0.01 && (moved.at.y - on.at.y - 700.0).abs() < 0.01);
        let f = report.get("fabrics").and_then(Json::as_array).unwrap()[0].clone();
        assert!((num(&f, "pieces") - 2.0 * (260.0 * 620.0 + 200.0 * 300.0)).abs() < 200.0);
        // A half with an edge on the fold: the half when doubled, the whole when open.
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"on_fold":"edge","fold_edge":{}}}"#, pt[1]));
        let size = |b: &mut Bench| {
            let r = b.run("marker.report", "{}");
            let row = r.get("rows").and_then(Json::as_array).unwrap()[0].clone();
            (num(&row, "width"), num(&row, "height"))
        };
        assert_eq!(size(&mut b), (510.0, 620.0));
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"fold":"open"}}"#));
        assert_eq!(size(&mut b), (1020.0, 620.0));
        assert!(b.doc().production.marker.placed.is_empty());
        // What is not alike on both sides has no middle to fold by, nor a curved edge.
        b.run(
            "point.move",
            &format!(r#"{{"pattern":{q},"point":{},"dx":60}}"#, b.doc().pattern(q).unwrap().points[2].id),
        );
        b.fails("pattern.set-info", &format!(r#"{{"patterns":[{q}],"on_fold":"middle"}}"#));
    }

    #[test]
    fn two_folds_leave_one_at_either_side() {
        let mut b = Bench::new();
        let (p, _) = b.piece(400.0, 600.0);
        let (q, _) = b.piece(150.0, 300.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"count":2}}"#));
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{q},"count":4}}"#));
        b.run(
            "fabric.set-roll",
            &format!(r#"{{"fabric":{fabric},"width":1200,"selvedge":10,"length":1500,"fold":"both"}}"#),
        );
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"on_fold":"middle"}}"#));
        b.run("marker.nest", "{}");
        let report = b.run("marker.report", "{}");
        let f = report.get("fabrics").and_then(Json::as_array).unwrap()[0].clone();
        assert_eq!((num(&f, "placed"), num(&f, "wanted")), (4.0, 4.0));
        // Side by side, one on each fold, and the small ones after them: 600 and 300 of length.
        assert!(num(&f, "length") < 905.0, "{}", num(&f, "length"));
        let lines = |b: &mut Bench| -> Vec<(Id, Vec2, Vec2)> {
            let placed = b.doc().production.marker.placed.clone();
            let of = |x: &cc_core::production::Placed| {
                let piece = b.0.cut_shape(x.pattern, x.size).unwrap();
                let (lo, hi) = geom::bounds(&b.0.taken(&piece, x));
                (x.pattern, lo, hi)
            };
            placed.iter().map(of).collect()
        };
        let all = lines(&mut b);
        assert!(all.iter().all(|(_, lo, hi)| hi.x <= 290.1 || lo.x >= 309.9), "{all:?}");
        let mut on: Vec<(f32, f32)> = all.iter().filter(|l| l.0 == p).map(|l| (l.1.x, l.2.x)).collect();
        on.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(on[0].0.abs() < 0.01 && (on[1].1 - 600.0).abs() < 0.01, "{on:?}");
        // Looking further knows them as they lie, and nothing is pending.
        b.run("marker.nest", r#"{"mode":"improve"}"#);
        assert_eq!(lines(&mut b).len(), 4);
        b.run("marker.nest", r#"{"mode":"pending"}"#);
        assert_eq!(lines(&mut b).len(), 4);
        // By hand, past the middle it goes to the other fold.
        let first = b.doc().production.marker.placed.iter().find(|x| x.pattern == p && !x.flipped).copied();
        b.run("marker.place", &format!(r#"{{"piece":{},"dx":350,"dy":800}}"#, first.unwrap().id));
        let there = lines(&mut b).into_iter().filter(|l| l.0 == p && (l.2.x - 600.0).abs() < 0.01).count();
        assert_eq!(there, 2);
        // Turned it stays on its fold, and the ways go round.
        b.run("marker.place", &format!(r#"{{"piece":{},"next_way":true}}"#, first.unwrap().id));
        assert!(lines(&mut b).iter().filter(|l| l.0 == p).all(|l| (l.2.x - 600.0).abs() < 0.01));
        // What is beyond the last piece is the whole width, opened.
        b.run("remnant.find", &format!(r#"{{"fabric":{fabric},"margin":10,"least":50}}"#));
        let wide = b.doc().production.remnants.iter().map(|r| geom::bounds(&r.shape));
        let wide = wide.map(|(lo, hi)| hi.x - lo.x).fold(0.0, f32::max);
        assert!((wide - 1180.0).abs() < 11.0, "{wide}");
        // A file from when a fabric had one fold or none.
        let (text, had) = (b.0.project_text(), r#""fold": "both""#);
        assert!(text.contains(had));
        for (old, fold) in [("true", Fold::One), ("false", Fold::Open)] {
            let text = text.replace(had, &format!(r#""fold": {old}"#));
            assert_eq!(cc_core::project::read(&text).unwrap().production.roll(fabric).fold, fold);
        }
    }

    #[test]
    fn what_is_round_a_piece_on_the_fold_does_not_hold_it() {
        let mut b = Bench::new();
        let (p, _) = b.piece(400.0, 400.0);
        let fabric = b.doc().fabrics[0].id;
        b.run(
            "fabric.set-roll",
            &format!(r#"{{"fabric":{fabric},"width":1600,"length":2000,"fold":"one"}}"#),
        );
        b.run("pattern.set-info", &format!(r#"{{"patterns":[{p}],"on_fold":"middle"}}"#));
        b.run("marker.nest", "{}");
        let on = b.doc().production.marker.placed[0];
        b.run("marker.place", &format!(r#"{{"piece":{},"dy":600}}"#, on.id));
        b.run("remnant.find", &format!(r#"{{"fabric":{fabric},"margin":10,"least":100}}"#));
        let found = &b.doc().production.remnants;
        assert!(!found.is_empty());
        let middle = b.doc().production.marker.placed[0].at.y;
        let area: f32 = found.iter().map(|r| geom::signed_area(&r.shape).abs()).sum();
        assert!(area <= 1600.0 * 2000.0 - 400.0 * 400.0, "{area} at {middle}");
    }

    #[test]
    fn two_hands_come_out_of_one_cut() {
        let mut b = Bench::new();
        let fabric = b.doc().fabrics[0].id;
        b.run("pattern.add-polygon", r#"{"points":[[0,0],[300,0],[300,200],[80,300]]}"#);
        let p = b.doc().patterns[0].id;
        b.run("pattern.duplicate", &format!(r#"{{"pattern":{p},"mirror":true}}"#));
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"fold":"one"}}"#));
        let r = b.run("marker.report", "{}");
        let rows = r.get("rows").and_then(Json::as_array).unwrap().to_vec();
        assert_eq!((rows.len(), num(&rows[0], "wanted")), (1, 1.0));
        assert!(rows[0].get("with").and_then(Json::as_str).is_some());
        // Three alike: two are a pair, and none is forgotten.
        b.run("pattern.duplicate", &format!(r#"{{"pattern":{p}}}"#));
        let r = b.run("marker.report", "{}");
        assert_eq!(r.get("rows").and_then(Json::as_array).unwrap().len(), 2);
        let third = b.doc().patterns[2].id;
        b.run("pattern.delete", &format!(r#"{{"pattern":{third}}}"#));
        let second = b.doc().patterns[1].id;
        b.run("pattern.delete", &format!(r#"{{"pattern":{second}}}"#));
        let r = b.run("marker.report", "{}");
        let rows = r.get("rows").and_then(Json::as_array).unwrap().to_vec();
        assert_eq!(rows[0].get("wasted").and_then(Json::as_bool), Some(true));
    }
}
