//! Measuring what pieces enclose: their cloth as it hangs, joined where it is sewn, every face turned the
//! same way, and each opening closed flat across; the volume of that closed mesh, in litres.

use super::super::Session;
use super::{done, refused};
use crate::command::{Args, CommandError, CommandResult};
use crate::trims::TrimPart;
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::math::Vec3;
use cc_core::project::clean_name;
use cc_core::volume::{ranges, Volume, MAX_POINTS};
use cc_sim::cloth::Cloth;
use cc_sim::surface::Surface;
use std::collections::BTreeMap;

/// The colour the measurement mesh is drawn in: not the chrome's, the garment's room.
const COLOR: [f32; 3] = [0.93, 0.55, 0.18];

impl Session {
    pub(super) fn edit_volumes(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "volume.measure" => self.volume_measure(a),
            "volume.update" => self.volume_update(a),
            "volume.reset" => self.volume_one(a, |v| v.scale = 1.0),
            "volume.delete" => {
                let i = match self.volume_index(a) {
                    Ok(i) => i,
                    Err(e) => return Some(Err(e)),
                };
                self.doc.trims.volumes.remove(i);
                done()
            }
            _ => return None,
        })
    }

    fn volume_index(&self, a: &Args<'_>) -> Result<usize, CommandError> {
        let id = a.need_id("volume")?;
        self.doc
            .trims
            .volumes
            .iter()
            .position(|v| v.id == id)
            .ok_or_else(|| CommandError::not_found("volume", id))
    }

    fn volume_one(&mut self, a: &Args<'_>, change: impl FnOnce(&mut Volume)) -> CommandResult {
        let i = self.volume_index(a)?;
        change(&mut self.doc.trims.volumes[i]);
        done()
    }

    fn volume_measure(&mut self, a: &Args<'_>) -> CommandResult {
        let mut patterns = a.ids("patterns", 2_000)?;
        patterns.sort_unstable();
        patterns.dedup();
        if patterns.is_empty() {
            return Err(CommandError::bad("say which pieces enclose it"));
        }
        for &p in &patterns {
            self.pattern(p)?;
        }
        if self.doc.trims.volumes.len() >= 500 {
            return Err(refused("the garment already has as many volumes as it can hold"));
        }
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let (positions, triangles) = enclosed(cloth, &patterns);
        if triangles.is_empty() {
            return Err(refused("those pieces are not in the cloth"));
        }
        if positions.len() > MAX_POINTS {
            return Err(refused("those pieces are too finely meshed to measure"));
        }
        let litres = litres(&positions, &triangles);
        let word = self.language.name("Volume");
        let taken = |n: &String| self.doc.trims.volumes.iter().any(|v| &v.name == n);
        let name = match a.text("name")? {
            Some(name) => clean_name(name),
            None => (1..).map(|n| format!("{word} {n}")).find(|n| !taken(n)).unwrap_or_default(),
        };
        let id = self.doc.new_id();
        let volume = Volume {
            id,
            name,
            patterns,
            positions,
            triangles,
            litres,
            scale: 1.0,
            target: None,
            tolerance: 0.0,
            percent: false,
        };
        self.doc.trims.volumes.push(volume);
        Ok(Json::obj().with("volume", id.into()).with("litres", litres.into()))
    }

    fn volume_update(&mut self, a: &Args<'_>) -> CommandResult {
        let i = self.volume_index(a)?;
        let scale = a.number("scale", ranges::SCALE.0, ranges::SCALE.1)?;
        let target = a.number("target", ranges::LITRES.0, ranges::LITRES.1)?;
        let tolerance = a.number("tolerance", ranges::TOLERANCE.0, ranges::TOLERANCE.1)?;
        let percent = match a.choice("unit")? {
            Some("percent") => Some(true),
            Some(_) => Some(false),
            None => None,
        };
        let v = &mut self.doc.trims.volumes[i];
        if let Some(name) = a.text("name")? {
            v.name = clean_name(name);
        }
        v.scale = scale.unwrap_or(v.scale);
        // A target of nothing is none.
        if let Some(t) = target {
            v.target = (t > 0.0).then_some(t);
        }
        v.tolerance = tolerance.unwrap_or(v.tolerance);
        v.percent = percent.unwrap_or(v.percent);
        done()
    }

    /// The measurement meshes, as they are drawn in the room.
    pub(super) fn volume_parts(&self) -> Vec<TrimPart> {
        let t = &self.doc.trims;
        t.volumes
            .iter()
            .map(|v| TrimPart {
                kind: "volume",
                id: v.id,
                color: COLOR,
                shine: 0.2,
                look: (0, 0),
                surface: Surface::new(v.shown(), v.triangles.clone()),
            })
            .collect()
    }
}

/// The cloth of some pieces as one closed mesh: points sewn shut taken as one, faces all turned the
/// same way, each opening closed with a fan from its middle. Millimetres.
fn enclosed(cloth: &Cloth, patterns: &[Id]) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let positions = cloth.positions_mm();
    let n = positions.len();
    // Points sewn together, and near enough to be shut, are one.
    let mut root: Vec<u32> = (0..n as u32).collect();
    fn find(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    for &(a, b) in cloth.seams() {
        if positions[a as usize].distance(positions[b as usize]) < 5.0 {
            let (a, b) = (find(&mut root, a), find(&mut root, b));
            root[a.max(b) as usize] = a.min(b);
        }
    }
    // The triangles of the pieces asked for, on their points once welded.
    let mut keep: Vec<[u32; 3]> = Vec::new();
    for piece in cloth.pieces.iter().filter(|p| patterns.contains(&p.pattern)) {
        let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
        for t in &cloth.triangles[range] {
            let t = t.map(|i| find(&mut root, i));
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                keep.push(t);
            }
        }
    }
    // Numbered afresh, the welded points at the middle of those they were made of.
    let mut index: BTreeMap<u32, u32> = BTreeMap::new();
    let mut sum: Vec<(Vec3, f32)> = Vec::new();
    for i in 0..n as u32 {
        let r = find(&mut root, i);
        let k = *index.entry(r).or_insert_with(|| {
            sum.push((Vec3::ZERO, 0.0));
            sum.len() as u32 - 1
        });
        sum[k as usize].0 += positions[i as usize];
        sum[k as usize].1 += 1.0;
    }
    let mut points: Vec<Vec3> = sum.iter().map(|(p, c)| *p * (1.0 / c.max(1.0))).collect();
    let mut triangles: Vec<[u32; 3]> = keep.iter().map(|t| t.map(|r| index[&r])).collect();
    // Only the points those triangles use.
    let mut used = vec![u32::MAX; points.len()];
    let mut kept = Vec::new();
    for t in triangles.iter_mut() {
        for i in t.iter_mut() {
            if used[*i as usize] == u32::MAX {
                used[*i as usize] = kept.len() as u32;
                kept.push(points[*i as usize]);
            }
            *i = used[*i as usize];
        }
    }
    points = kept;
    turn_alike(&mut triangles);
    close(&mut points, &mut triangles);
    // Faces out: a mesh that holds a negative volume is the other way round.
    if signed(&points, &triangles) < 0.0 {
        triangles.iter_mut().for_each(|t| t.swap(1, 2));
    }
    (points, triangles)
}

/// Turns the triangles of each connected part the way the first of it is: two that share a side cross
/// it in opposite directions.
fn turn_alike(triangles: &mut [[u32; 3]]) {
    let mut by_side: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (k, t) in triangles.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            by_side.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    let mut done = vec![false; triangles.len()];
    for start in 0..triangles.len() {
        if done[start] {
            continue;
        }
        done[start] = true;
        let mut todo = vec![start];
        while let Some(k) = todo.pop() {
            let t = triangles[k];
            for e in 0..3 {
                let (a, b) = (t[e], t[(e + 1) % 3]);
                for &o in &by_side[&(a.min(b), a.max(b))] {
                    if done[o] {
                        continue;
                    }
                    // The other must cross the side from b to a.
                    let u = triangles[o];
                    let same = (0..3).any(|f| u[f] == a && u[(f + 1) % 3] == b);
                    if same {
                        triangles[o].swap(1, 2);
                    }
                    done[o] = true;
                    todo.push(o);
                }
            }
        }
    }
}

/// Closes every opening of a mesh whose faces are turned alike: each loop of sides only one triangle
/// has gets a fan from its middle, turned to match.
fn close(points: &mut Vec<Vec3>, triangles: &mut Vec<[u32; 3]>) {
    let mut count: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for t in triangles.iter() {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    // The open sides, each as its triangle walks it; an opening is walked the other way to close it.
    let mut next: BTreeMap<u32, u32> = BTreeMap::new();
    for t in triangles.iter() {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            if count[&(a.min(b), a.max(b))] == 1 {
                next.insert(b, a);
            }
        }
    }
    while let Some((&first, _)) = next.iter().next() {
        let mut ring = vec![first];
        let mut at = first;
        while let Some(to) = next.remove(&at) {
            if to == first {
                break;
            }
            ring.push(to);
            at = to;
        }
        if ring.len() < 3 {
            continue;
        }
        let middle = ring.iter().fold(Vec3::ZERO, |s, &i| s + points[i as usize]) * (1.0 / ring.len() as f32);
        let c = points.len() as u32;
        points.push(middle);
        for k in 0..ring.len() {
            triangles.push([ring[k], ring[(k + 1) % ring.len()], c]);
        }
    }
}

/// The volume a closed mesh holds, signed by which way its faces are turned: summed about its middle
/// and in double precision, so that a mesh far from the origin loses nothing to rounding.
fn signed(points: &[Vec3], triangles: &[[u32; 3]]) -> f64 {
    let n = points.len().max(1) as f64;
    let mid =
        points.iter().fold([0.0f64; 3], |s, p| [s[0] + p.x as f64, s[1] + p.y as f64, s[2] + p.z as f64]);
    let mid = mid.map(|v| v / n);
    let at = |i: u32| {
        let p = points[i as usize];
        [p.x as f64 - mid[0], p.y as f64 - mid[1], p.z as f64 - mid[2]]
    };
    triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(at);
            let cross = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]
        })
        .sum::<f64>()
        / 6.0
}

/// What a closed mesh in millimetres holds, in litres.
fn litres(points: &[Vec3], triangles: &[[u32; 3]]) -> f32 {
    (signed(points, triangles).abs() / 1.0e6) as f32
}

#[cfg(test)]
mod tests {
    use crate::session::Session;
    use cc_core::json::Json;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        assert_eq!(&cc_core::project::read(&s.project_text()).unwrap(), s.doc(), "after {id}");
        out
    }

    fn fails(s: &mut Session, id: &str, args: &str) {
        let before = s.doc().clone();
        assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args} was accepted");
        assert_eq!(s.doc(), &before, "{id} changed something");
    }

    #[test]
    fn a_tube_holds_what_a_cylinder_of_its_size_holds() {
        let mut s = Session::new();
        run(&mut s, "sim.settings", r#"{"particle_distance":10,"gravity":0}"#);
        run(&mut s, "avatar.set", r#"{"visible":false}"#);
        // A tube 200 mm high round a cylinder of 50 mm: its side sewn shut.
        let width = 2.0 * std::f32::consts::PI * 50.0;
        run(&mut s, "pattern.add-rectangle", &format!(r#"{{"width":{width},"height":200}}"#));
        let p = s.doc().patterns[0].clone();
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{},"y":1000,"z":300,"radius":50}}"#, p.id));
        let sew = format!(
            r#"{{"pattern_a":{0},"point_a":{1},"pattern_b":{0},"point_b":{2}}}"#,
            p.id, p.points[1].id, p.points[3].id
        );
        run(&mut s, "seam.add", &sew);
        let made = run(&mut s, "volume.measure", &format!(r#"{{"patterns":[{}]}}"#, p.id));
        let litres = made.get("litres").and_then(Json::as_f32).unwrap();
        let whole = std::f32::consts::PI * 50.0 * 50.0 * 200.0 / 1.0e6;
        assert!((litres / whole - 1.0).abs() < 0.03, "{litres} L against {whole} L");
        let id = made.get("volume").and_then(Json::as_u32).unwrap();
        let v = &s.doc().trims.volumes[0];
        assert_eq!(v.name, "Volume 1");
        // Its mesh is closed: every side has its other.
        let mut sides: Vec<(u32, u32)> =
            v.triangles.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
        sides.sort_unstable();
        assert!(sides.iter().all(|e| sides.binary_search(&(e.1, e.0)).is_ok()));
        // Drawn in the room.
        assert!(s.trim_parts(false).iter().any(|x| x.kind == "volume" && x.id == id));
        // Grown a tenth: a third more; a target and a tolerance in litres and as a share.
        run(
            &mut s,
            "volume.update",
            &format!(r#"{{"volume":{id},"scale":1.1,"target":2,"tolerance":0.1,"name":"Bag"}}"#),
        );
        let v = &s.doc().trims.volumes[0];
        assert!((v.now() / litres - 1.331).abs() < 1e-3 && v.name == "Bag");
        assert_eq!(v.within(), Some(true), "{} L against 2 ± 0.1", v.now());
        run(&mut s, "volume.update", &format!(r#"{{"volume":{id},"tolerance":1,"unit":"percent"}}"#));
        assert_eq!(s.doc().trims.volumes[0].within(), Some(false));
        fails(&mut s, "volume.update", &format!(r#"{{"volume":{id},"scale":3}}"#));
        run(&mut s, "volume.reset", &format!(r#"{{"volume":{id}}}"#));
        assert_eq!(s.doc().trims.volumes[0].scale, 1.0);
        // A snapshot: the piece goes, the volume stays as measured.
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{}}}"#, p.id));
        assert!((s.doc().trims.volumes[0].litres - litres).abs() < 1e-6);
        run(&mut s, "volume.delete", &format!(r#"{{"volume":{id}}}"#));
        fails(&mut s, "volume.delete", &format!(r#"{{"volume":{id}}}"#));
        fails(&mut s, "volume.measure", r#"{"patterns":[999]}"#);
    }
}
