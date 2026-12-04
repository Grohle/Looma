//! Flat pieces from drawings made elsewhere: DXF (plain, or with the blocks and the numbered layers
//! of the apparel interchange formats), SVG and HPGL.
//!
//! Each format is read into the same thing, closed and open lines with what their layer says they
//! are, and `assemble` makes pieces of that. Nothing of a file is trusted: every list is bounded and
//! every number checked, and what is not understood is left out and counted.

use cc_core::geom;
use cc_core::math::{v2, Vec2};

pub const MAX_PIECES: usize = 500;
const MAX_SHAPES: usize = 50_000;
const MAX_POINTS: usize = 400_000;
/// Ten metres: the size of the pattern table. Larger than that, the unit is wrong.
const LARGEST: f32 = 10_000.0;

/// What a line is, by the layer it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Cut,
    Sew,
    Notch,
    Grain,
    Corner,
    Inner,
    Hole,
    Other,
}

impl Role {
    fn of(layer: &str) -> Role {
        let name = layer.trim().trim_start_matches('0').to_ascii_uppercase();
        match name.as_str() {
            "1" | "CUT" => Role::Cut,
            "14" | "SEW" => Role::Sew,
            "4" | "NOTCH" => Role::Notch,
            "7" | "GRAIN" => Role::Grain,
            "2" => Role::Corner,
            "8" | "INNER" => Role::Inner,
            "11" => Role::Hole,
            _ => Role::Other,
        }
    }
}

/// A corner of an outline and the curve that leaves it, as patterns hold them.
pub type Corner = (Vec2, Vec<Vec2>);

#[derive(Clone, Debug)]
struct Shape {
    role: Role,
    flat: Vec<Vec2>,
    closed: bool,
    /// The outline as drawn, when it was drawn with Bézier curves.
    curves: Option<Vec<Corner>>,
    /// The block it came in.
    group: usize,
}

#[derive(Clone, Debug)]
struct Text {
    at: Vec2,
    text: String,
    group: usize,
}

#[derive(Default)]
struct Drawing {
    shapes: Vec<Shape>,
    points: Vec<(Role, Vec2, usize)>,
    texts: Vec<Text>,
    /// How many blocks; group 0 is what was drawn outside them.
    groups: usize,
    left_out: usize,
    total: usize,
}

impl Drawing {
    fn shape(&mut self, role: Role, flat: Vec<Vec2>, closed: bool, group: usize) -> Result<(), String> {
        self.total += flat.len();
        if self.shapes.len() >= MAX_SHAPES || self.total > MAX_POINTS {
            return Err("the drawing has more lines than can be read here".to_string());
        }
        if flat.iter().any(|p| !p.is_finite() || p.x.abs() > 1e7 || p.y.abs() > 1e7) {
            return Err("the drawing has a point that is not a place".to_string());
        }
        self.shapes.push(Shape { role, flat, closed, curves: None, group });
        Ok(())
    }
}

/// A piece found in a drawing, in millimetres.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub name: String,
    pub size: String,
    pub fabric: String,
    pub count: u32,
    pub corners: Vec<Corner>,
    pub bezier: bool,
    /// The cutting line, when the piece has a sewing line too.
    pub cut: Vec<Vec2>,
    pub notches: Vec<Vec2>,
    pub grain: Option<(Vec2, Vec2)>,
    pub notes: Vec<(Vec2, String)>,
    /// Lines inside: their points, whether they are closed, and whether they are cut away.
    pub inner: Vec<(Vec<Vec2>, bool, bool)>,
}

pub struct Read {
    pub pieces: Vec<Found>,
    /// Lines that made no piece.
    pub left_out: usize,
}

pub struct Options {
    /// Millimetres in one unit of the file; none for what the file says.
    pub unit: Option<f32>,
    /// The lines for cutting and for sewing are the other way round in the file.
    pub swap: bool,
}

pub fn dxf(text: &str, options: &Options) -> Result<Read, String> {
    let (drawing, unit) = read_dxf(text)?;
    assemble(drawing, options.unit.unwrap_or(unit), options.swap)
}

pub fn svg(text: &str, options: &Options) -> Result<Read, String> {
    let (drawing, unit) = read_svg(text)?;
    assemble(drawing, options.unit.unwrap_or(unit), options.swap)
}

pub fn plt(text: &str, options: &Options) -> Result<Read, String> {
    assemble(read_plt(text)?, options.unit.unwrap_or(1.0), options.swap)
}

/// A path drawn with Bezier curves in another program, y up: where it starts, each span's two handles
/// and its end, and whether it closes. `formats::pdfin` reads PDF and Illustrator drawings into these.
pub struct DrawnPath {
    pub start: Vec2,
    pub spans: Vec<[Vec2; 3]>,
    pub closed: bool,
}

/// Pieces from drawn paths, as an SVG drawing's are made: `unit` is millimetres in one unit of the file.
pub fn paths(list: &[DrawnPath], unit: f32, swap: bool) -> Result<Read, String> {
    let mut d = Drawing::default();
    let down = |p: Vec2| v2(p.x, -p.y);
    // Open lines, and closed ones drawn inside another, are lines of the piece they lie in.
    let outline = |p: &DrawnPath| -> Vec<Vec2> {
        std::iter::once(p.start).chain(p.spans.iter().map(|s| s[2])).collect()
    };
    let closed: Vec<(usize, Vec<Vec2>, f32)> = list
        .iter()
        .enumerate()
        .filter(|(_, p)| p.closed)
        .take(3_000)
        .map(|(i, p)| {
            let o = outline(p);
            let a = geom::signed_area(&o).abs();
            (i, o, a)
        })
        .collect();
    for (i, p) in list.iter().enumerate() {
        let inside = closed.iter().any(|(j, o, a)| {
            *j != i
                && *a > closed.iter().find(|c| c.0 == i).map_or(0.0, |c| c.2)
                && geom::point_in_polygon(p.start, o)
        });
        let role = if !p.closed || inside { Role::Inner } else { Role::Other };
        let path = Path {
            start: down(p.start),
            spans: p.spans.iter().map(|s| s.map(down)).collect(),
            closed: p.closed,
        };
        add_path(&mut d, &path, Affine::NONE, role)?;
    }
    if d.shapes.is_empty() {
        return Err("there are no lines in the drawing".to_string());
    }
    assemble(d, unit, swap)
}

// ---- making pieces ------------------------------------------------------------------------------

/// Joins open lines end to end into closed ones where they meet.
fn join(shapes: Vec<Shape>) -> Vec<Shape> {
    let (mut out, mut open): (Vec<Shape>, Vec<Shape>) = (Vec::new(), Vec::new());
    for mut s in shapes {
        let (Some(&a), Some(&b)) = (s.flat.first(), s.flat.last()) else { continue };
        if !s.closed && s.flat.len() > 3 && a.distance(b) < 1e-2 {
            s.closed = true;
        }
        if s.closed && s.flat.len() > 1 && a.distance(b) < 1e-3 {
            s.flat.pop();
        }
        if s.closed
            || !matches!(s.role, Role::Cut | Role::Sew | Role::Inner | Role::Other)
            || open.len() > 5_000
        {
            out.push(s);
        } else {
            open.push(s);
        }
    }
    while let Some(mut line) = open.pop() {
        // From one end as far as it goes, then from the other.
        let mut turned = false;
        loop {
            let end = *line.flat.last().unwrap_or(&Vec2::ZERO);
            let next = open.iter().position(|s| {
                s.role == line.role
                    && s.group == line.group
                    && (s.flat[0].distance(end) < 0.05 || s.flat[s.flat.len() - 1].distance(end) < 0.05)
            });
            let Some(i) = next else {
                if turned {
                    break;
                }
                turned = true;
                line.flat.reverse();
                continue;
            };
            let mut s = open.swap_remove(i);
            if s.flat[0].distance(end) >= 0.05 {
                s.flat.reverse();
            }
            line.flat.extend_from_slice(&s.flat[1..]);
        }
        if line.flat.len() > 3 && line.flat[0].distance(line.flat[line.flat.len() - 1]) < 0.05 {
            line.flat.pop();
            line.closed = true;
        }
        out.push(line);
    }
    out
}

fn assemble(mut d: Drawing, unit: f32, swap: bool) -> Result<Read, String> {
    for s in &mut d.shapes {
        s.flat.iter_mut().for_each(|p| *p *= unit);
        s.curves.iter_mut().flatten().for_each(|(p, c)| {
            *p *= unit;
            c.iter_mut().for_each(|q| *q *= unit);
        });
        if swap {
            s.role = match s.role {
                Role::Cut => Role::Sew,
                Role::Sew => Role::Cut,
                other => other,
            };
        }
    }
    d.points.iter_mut().for_each(|p| p.1 *= unit);
    d.texts.iter_mut().for_each(|t| t.at *= unit);
    let mut left_out = d.left_out;
    let shapes = join(std::mem::take(&mut d.shapes));
    let area = |s: &Shape| geom::signed_area(&s.flat).abs();
    let known = shapes.iter().any(|s| s.closed && matches!(s.role, Role::Cut | Role::Sew));
    let mut pieces = Vec::new();
    for group in 0..=d.groups {
        let own: Vec<&Shape> = shapes.iter().filter(|s| s.group == group).collect();
        let mut outlines: Vec<&Shape> = own
            .iter()
            .copied()
            .filter(|s| s.closed && s.flat.len() >= 3 && area(s) > 25.0)
            .filter(|s| if known { matches!(s.role, Role::Cut | Role::Sew) } else { s.role == Role::Other })
            .collect();
        outlines.sort_by(|a, b| area(b).total_cmp(&area(a)));
        // The outermost lines are pieces; a sewing line inside a cutting line is the piece itself,
        // and the cutting line its allowance.
        let mut tops: Vec<(&Shape, Option<&Shape>)> = Vec::new();
        let mut holes: Vec<&Shape> = Vec::new();
        for s in outlines {
            let inside = crate::nest::inner_point(&s.flat)
                .and_then(|p| tops.iter_mut().find(|(top, _)| geom::point_in_polygon(p, &top.flat)));
            match inside {
                None => tops.push((s, None)),
                // The largest of a block is the piece, whatever else is drawn in it.
                Some((top, sew)) if top.role == Role::Cut && s.role == Role::Sew && sew.is_none() => {
                    *sew = Some(s)
                }
                // A cutting line inside another cuts a hole.
                Some((top, _)) if top.role == Role::Cut && s.role == Role::Cut => holes.push(s),
                Some(_) => left_out += 1,
            }
        }
        let alone = tops.len() == 1 && group > 0;
        for (top, sew) in tops {
            if pieces.len() >= MAX_PIECES {
                return Err(format!("the drawing has more than {MAX_PIECES} pieces"));
            }
            let outline = sew.unwrap_or(top);
            let (lo, hi) = geom::bounds(&top.flat);
            if hi.x - lo.x > LARGEST || hi.y - lo.y > LARGEST {
                return Err(format!(
                    "a piece would be {:.0} mm across: say which unit the file is drawn in",
                    (hi - lo).length()
                ));
            }
            let on = |p: Vec2| {
                alone || geom::point_in_polygon(p, &top.flat) || geom::distance_to_polygon(p, &top.flat) < 1.0
            };
            let hints: Vec<Vec2> =
                d.points.iter().filter(|(r, _, g)| *r == Role::Corner && *g == group).map(|p| p.1).collect();
            let (corners, bezier) = match &outline.curves {
                Some(curves) => (curves.clone(), true),
                None => (corners_of(&outline.flat, &hints), false),
            };
            if corners.len() < 3 {
                left_out += 1;
                continue;
            }
            let mut found = Found { corners, bezier, count: 1, ..Found::default() };
            if sew.is_some() {
                found.cut = top.flat.clone();
            }
            let marks = own.iter().filter(|s| s.role == Role::Notch && !s.flat.is_empty()).map(|s| s.flat[0]);
            let dots = d.points.iter().filter(|(r, _, g)| *r == Role::Notch && *g == group).map(|p| p.1);
            found.notches = marks.chain(dots).filter(|&p| on(p)).take(2_000).collect();
            let grain = own.iter().filter(|s| s.role == Role::Grain && s.flat.len() >= 2 && on(s.flat[0]));
            found.grain = grain
                .map(|s| (s.flat[0], s.flat[s.flat.len() - 1]))
                .max_by(|a, b| a.0.distance(a.1).total_cmp(&b.0.distance(b.1)));
            let inside = own.iter().filter(|s| matches!(s.role, Role::Inner | Role::Hole)).chain(&holes);
            for s in inside.filter(|s| s.flat.len() >= 2 && on(s.flat[0])).take(500) {
                found.inner.push((s.flat.clone(), s.closed, s.closed && s.role != Role::Inner));
            }
            for t in d.texts.iter().filter(|t| t.group == group && on(t.at)) {
                let (key, value) = t.text.split_once(':').unwrap_or(("", &t.text));
                let value = value.trim().to_string();
                match key.trim().to_ascii_uppercase().as_str() {
                    "PIECE NAME" => found.name = value,
                    "SIZE" => found.size = value,
                    "QUANTITY" => found.count = value.parse().unwrap_or(1).min(1000),
                    "MATERIAL" => found.fabric = value,
                    _ if found.notes.len() < 200 => found.notes.push((t.at, t.text.trim().to_string())),
                    _ => {}
                }
            }
            pieces.push(found);
        }
    }
    if pieces.is_empty() {
        return Err("the file has no closed outline: there is no piece to bring in".to_string());
    }
    Ok(Read { pieces, left_out })
}

/// The corners of a line inside a piece: where it turns sharply and, when it is open, its ends.
pub fn inner_corners(flat: &[Vec2], closed: bool) -> Vec<Corner> {
    if closed {
        return corners_of(flat, &[]);
    }
    let n = flat.len();
    let mut at = vec![0];
    at.extend((1..n - 1).filter(|&i| {
        let (u, v) = (flat[i] - flat[i - 1], flat[i + 1] - flat[i]);
        u.cross(v).atan2(u.dot(v)).abs() > 25f32.to_radians()
    }));
    at.push(n - 1);
    let mut out: Vec<Corner> =
        at.windows(2).map(|w| (flat[w[0]], curve_through(&flat[w[0]..=w[1]]))).collect();
    out.push((flat[n - 1], Vec::new()));
    out
}

/// The points between the ends of a stretch that its curve has to pass through.
fn curve_through(part: &[Vec2]) -> Vec<Vec2> {
    let mut slack = 0.05;
    let mut thin = simplify(part, slack);
    while thin.len() > cc_core::doc::limits::MAX_CURVE_POINTS + 2 {
        slack *= 2.0;
        thin = simplify(part, slack);
    }
    thin[1..thin.len() - 1].to_vec()
}

/// The corners of a closed line and the points its curves pass through. With hints, a corner is
/// where one lies; without, where the line turns sharply.
fn corners_of(flat: &[Vec2], hints: &[Vec2]) -> Vec<Corner> {
    let mut line: Vec<Vec2> = Vec::with_capacity(flat.len());
    for &p in flat {
        if line.last().is_none_or(|q: &Vec2| q.distance(p) > 0.01) {
            line.push(p);
        }
    }
    while line.len() > 1 && line[0].distance(line[line.len() - 1]) <= 0.01 {
        line.pop();
    }
    let n = line.len();
    if n < 3 {
        return Vec::new();
    }
    let mut at: Vec<usize> = (0..n).filter(|&i| hints.iter().any(|h| h.distance(line[i]) < 0.1)).collect();
    if at.len() < 3 {
        at = (0..n)
            .filter(|&i| {
                let (u, v) = (line[i] - line[(i + n - 1) % n], line[(i + 1) % n] - line[i]);
                u.cross(v).atan2(u.dot(v)).abs() > 25f32.to_radians()
            })
            .collect();
    }
    // A round piece has no corners: the ends of its axes do.
    if at.len() < 3 {
        let extreme =
            |f: &dyn Fn(Vec2) -> f32| (0..n).max_by(|&a, &b| f(line[a]).total_cmp(&f(line[b]))).unwrap_or(0);
        at.extend([extreme(&|p| p.x), extreme(&|p| p.y), extreme(&|p| -p.x), extreme(&|p| -p.y)]);
        at.sort_unstable();
        at.dedup();
    }
    if at.len() < 3 {
        at = vec![0, n / 3, 2 * n / 3];
        at.dedup();
    }
    let m = at.len();
    (0..m)
        .map(|k| {
            let (from, to) = (at[k], at[(k + 1) % m]);
            let steps = if to > from { to - from } else { to + n - from };
            let part: Vec<Vec2> = (0..=steps).map(|s| line[(from + s) % n]).collect();
            (line[from], curve_through(&part))
        })
        .collect()
}

/// The fewest of the points that keep the line within `slack` of itself.
fn simplify(line: &[Vec2], slack: f32) -> Vec<Vec2> {
    let mut keep = vec![false; line.len()];
    (keep[0], keep[line.len() - 1]) = (true, true);
    let mut spans = vec![(0, line.len() - 1)];
    while let Some((a, b)) = spans.pop() {
        let far = (a + 1..b)
            .map(|i| (i, geom::closest_on_segment(line[i], line[a], line[b]).0.distance(line[i])))
            .max_by(|p, q| p.1.total_cmp(&q.1));
        if let Some((i, d)) = far.filter(|f| f.1 > slack) {
            debug_assert!(d > 0.0);
            keep[i] = true;
            spans.extend([(a, i), (i, b)]);
        }
    }
    line.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect()
}

// ---- DXF ------------------------------------------------------------------------------------------

/// One entity: what it is and its group codes.
struct Entity<'a> {
    kind: &'a str,
    codes: Vec<(i32, &'a str)>,
    /// The corners of a POLYLINE, with the bulge of the side each starts.
    vertices: Vec<(Vec2, f32)>,
}

impl Entity<'_> {
    fn text(&self, code: i32) -> &str {
        self.codes.iter().find(|c| c.0 == code).map_or("", |c| c.1)
    }

    fn number(&self, code: i32, otherwise: f32) -> f32 {
        self.codes.iter().find(|c| c.0 == code).and_then(|c| c.1.parse().ok()).unwrap_or(otherwise)
    }

    fn at(&self, x: i32) -> Vec2 {
        v2(self.number(x, f32::NAN), self.number(x + 10, f32::NAN))
    }
}

/// The corners of a line whose sides may be arcs: a bulge is the tangent of a quarter of the angle.
fn bulged(vertices: &[(Vec2, f32)], closed: bool) -> Vec<Vec2> {
    let n = vertices.len();
    let mut out = Vec::new();
    for (i, &(a, bulge)) in vertices.iter().enumerate() {
        out.push(a);
        if bulge == 0.0 || !bulge.is_finite() || (i + 1 == n && !closed) {
            continue;
        }
        let b = vertices[(i + 1) % n].0;
        let angle = 4.0 * bulge.atan();
        let chord = b - a;
        let centre = (a + b) * 0.5 + v2(-chord.y, chord.x) * ((1.0 - bulge * bulge) / (4.0 * bulge));
        let steps = (angle.abs() / 0.1).ceil().clamp(1.0, 64.0) as usize;
        out.extend((1..steps).map(|k| centre + (a - centre).rotated(angle * k as f32 / steps as f32)));
    }
    out
}

fn arc(centre: Vec2, radius: f32, from: f32, sweep: f32) -> Vec<Vec2> {
    let steps = (sweep.abs() / 0.1).ceil().clamp(2.0, 64.0) as usize;
    (0..=steps).map(|k| centre + v2(radius, 0.0).rotated(from + sweep * k as f32 / steps as f32)).collect()
}

fn read_dxf(text: &str) -> Result<(Drawing, f32), String> {
    let mut lines = text.lines();
    let mut pairs: Vec<(i32, &str)> = Vec::new();
    while let Some(code) = lines.next() {
        if code.trim().is_empty() && pairs.is_empty() {
            continue;
        }
        let code = code.trim().parse().map_err(|_| "the file is not a DXF drawing in text".to_string())?;
        pairs.push((code, lines.next().unwrap_or("").trim_end_matches('\r')));
        if pairs.len() > 4_000_000 {
            return Err("the DXF file is too large".to_string());
        }
        if pairs[pairs.len() - 1] == (0, "EOF") {
            break;
        }
    }
    if !pairs.iter().any(|p| p.0 == 0 && p.1.trim() == "SECTION") {
        return Err("the file is not a DXF drawing in text".to_string());
    }
    let mut unit = 1.0;
    for w in pairs.windows(2) {
        if w[0].0 == 9 && w[0].1.trim() == "$INSUNITS" {
            unit = match w[1].1.trim() {
                "1" => 25.4,
                "2" => 304.8,
                "5" => 10.0,
                "6" => 1000.0,
                _ => unit,
            };
        } else if w[0].0 == 9 && w[0].1.trim() == "$MEASUREMENT" && w[1].1.trim() == "0" && unit == 1.0 {
            unit = 25.4;
        }
    }
    // Entities, by the block they are in; the first list is the drawing itself.
    let mut blocks: Vec<(String, Vec<Entity<'_>>)> = vec![(String::new(), Vec::new())];
    let (mut section, mut current) = ("", 0usize);
    let mut i = 0;
    while i < pairs.len() {
        let (code, kind) = (pairs[i].0, pairs[i].1.trim());
        i += 1;
        if code != 0 {
            continue;
        }
        let from = i;
        while i < pairs.len() && pairs[i].0 != 0 {
            i += 1;
        }
        let codes: Vec<(i32, &str)> = pairs[from..i].iter().map(|p| (p.0, p.1.trim())).collect();
        let entity = Entity { kind, codes, vertices: Vec::new() };
        match kind {
            "SECTION" => section = pairs.get(from).map_or("", |p| p.1.trim()),
            "BLOCK" if section == "BLOCKS" => {
                if blocks.len() > 5_000 {
                    return Err("the DXF file has too many blocks".to_string());
                }
                blocks.push((entity.text(2).to_string(), Vec::new()));
                current = blocks.len() - 1;
            }
            "ENDBLK" => current = 0,
            "VERTEX" => {
                let v = (entity.at(10), entity.number(42, 0.0));
                if let Some(line) = blocks[current].1.last_mut().filter(|e| e.kind == "POLYLINE") {
                    line.vertices.push(v);
                }
            }
            "SEQEND" => {}
            _ if section == "BLOCKS" || section == "ENTITIES" => {
                let into = if section == "BLOCKS" && current == 0 { continue } else { current };
                blocks[into].1.push(entity);
            }
            _ => {}
        }
    }
    // The units may be told in words, as the apparel formats do.
    for e in blocks.iter().flat_map(|b| &b.1).filter(|e| e.kind == "TEXT") {
        let said = e.text(1).to_ascii_uppercase();
        if let Some(("UNITS", name)) = said.split_once(':').map(|(k, v)| (k.trim(), v.trim())) {
            unit = match name {
                "ENGLISH" | "INCH" | "INCHES" => 25.4,
                "CM" | "CENTIMETERS" => 10.0,
                "METRIC" | "MM" | "MILLIMETERS" => 1.0,
                _ => unit,
            };
        }
    }
    let mut d = Drawing::default();
    let identity = |p: Vec2| p;
    let inserted = blocks[0].1.iter().any(|e| e.kind == "INSERT");
    draw(&mut d, &blocks, 0, &identity, 0, 0)?;
    if !inserted {
        // Nothing is placed: the blocks themselves are the drawing.
        for b in 1..blocks.len() {
            if !blocks[b].0.starts_with('*') {
                d.groups += 1;
                let group = d.groups;
                draw(&mut d, &blocks, b, &identity, group, 1)?;
            }
        }
    }
    Ok((d, unit))
}

fn draw(
    d: &mut Drawing,
    blocks: &[(String, Vec<Entity<'_>>)],
    which: usize,
    to: &dyn Fn(Vec2) -> Vec2,
    group: usize,
    depth: usize,
) -> Result<(), String> {
    for e in &blocks[which].1 {
        let role = Role::of(e.text(8));
        let put = |line: Vec<Vec2>| line.into_iter().map(to).collect::<Vec<_>>();
        let closed = e.number(70, 0.0) as i32 & 1 == 1;
        match e.kind {
            "POLYLINE" if e.vertices.len() >= 2 => {
                d.shape(role, put(bulged(&e.vertices, closed)), closed, group)?;
            }
            "LWPOLYLINE" => {
                let mut vertices: Vec<(Vec2, f32)> = Vec::new();
                for (code, value) in &e.codes {
                    let v: f32 = value.parse().unwrap_or(f32::NAN);
                    match code {
                        10 => vertices.push((v2(v, f32::NAN), 0.0)),
                        20 => vertices.iter_mut().last().into_iter().for_each(|x| x.0.y = v),
                        42 => vertices.iter_mut().last().into_iter().for_each(|x| x.1 = v),
                        _ => {}
                    }
                }
                if vertices.len() >= 2 {
                    d.shape(role, put(bulged(&vertices, closed)), closed, group)?;
                }
            }
            "LINE" => d.shape(role, put(vec![e.at(10), e.at(11)]), false, group)?,
            "ARC" => {
                let (a, b) = (e.number(50, 0.0).to_radians(), e.number(51, 360.0).to_radians());
                let sweep = (b - a).rem_euclid(std::f32::consts::TAU);
                d.shape(role, put(arc(e.at(10), e.number(40, f32::NAN), a, sweep)), false, group)?;
            }
            "CIRCLE" => {
                let mut line = arc(e.at(10), e.number(40, f32::NAN), 0.0, std::f32::consts::TAU);
                line.pop();
                d.shape(role, put(line), true, group)?;
            }
            "POINT" => {
                let p = to(e.at(10));
                if p.is_finite() && d.points.len() < MAX_POINTS {
                    d.points.push((role, p, group));
                }
            }
            "TEXT" | "MTEXT" => {
                let at = to(e.at(10));
                let text: String = e.text(1).chars().filter(|c| !c.is_control()).take(500).collect();
                if at.is_finite() && !text.trim().is_empty() && d.texts.len() < 20_000 {
                    d.texts.push(Text { at, text, group });
                }
            }
            "INSERT" if depth < 4 => {
                let Some(b) = blocks.iter().skip(1).position(|b| b.0 == e.text(2)) else { continue };
                let (by, turn) = (v2(e.number(10, 0.0), e.number(20, 0.0)), e.number(50, 0.0).to_radians());
                let (sx, sy) = (e.number(41, 1.0), e.number(42, 1.0));
                let place = |p: Vec2| to(v2(p.x * sx, p.y * sy).rotated(turn) + by);
                let group = if depth == 0 {
                    d.groups += 1;
                    if d.groups > 5_000 {
                        return Err("the DXF file places too many blocks".to_string());
                    }
                    d.groups
                } else {
                    group
                };
                draw(d, blocks, b + 1, &place, group, depth + 1)?;
            }
            "SPLINE" | "ELLIPSE" | "INSERT" => d.left_out += 1,
            _ => {}
        }
    }
    Ok(())
}

// ---- HPGL -----------------------------------------------------------------------------------------

fn read_plt(text: &str) -> Result<Drawing, String> {
    let mut d = Drawing::default();
    let bytes = text.as_bytes();
    let (mut i, mut down, mut relative, mut pen) = (0, false, false, Vec2::ZERO);
    let mut line: Vec<Vec2> = Vec::new();
    let mut known = false;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let Some(name) = bytes.get(i..i + 2).filter(|n| n.iter().all(u8::is_ascii_alphabetic)) else { break };
        let name = name.to_ascii_uppercase();
        i += 2;
        if name == b"LB" {
            // A label runs to its end mark.
            while i < bytes.len() && bytes[i] != 3 {
                i += 1;
            }
            continue;
        }
        let from = i;
        while i < bytes.len() && bytes[i] != b';' && !bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let numbers: Vec<f32> = String::from_utf8_lossy(&bytes[from..i])
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .map(|t| t.parse().unwrap_or(f32::NAN))
            .collect();
        match name.as_slice() {
            b"PU" | b"PD" | b"PA" | b"PR" => {
                known = true;
                if name == b"PA" || name == b"PR" {
                    relative = name == b"PR";
                } else {
                    let now = name == b"PD";
                    if now != down && !line.is_empty() {
                        d.shape(Role::Other, std::mem::take(&mut line), false, 0)?;
                    }
                    down = now;
                }
                for p in numbers.chunks_exact(2) {
                    let p = v2(p[0], p[1]) * 0.025;
                    let from = pen;
                    pen = if relative { pen + p } else { p };
                    if down {
                        if line.is_empty() {
                            line.push(from);
                        }
                        line.push(pen);
                    }
                }
            }
            _ => {}
        }
    }
    if !known {
        return Err("the file is not a plotter drawing in HPGL".to_string());
    }
    if !line.is_empty() {
        d.shape(Role::Other, line, false, 0)?;
    }
    // Single strokes are notches and marks, not pieces.
    d.shapes.retain(|s| s.flat.len() > 2);
    Ok(d)
}

// ---- SVG ------------------------------------------------------------------------------------------

/// Six numbers of a transform, as SVG writes them.
#[derive(Clone, Copy)]
struct Affine([f32; 6]);

impl Affine {
    const NONE: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn then(self, m: Affine) -> Affine {
        let ([a, b, c, d, e, f], n) = (self.0, m.0);
        Affine([
            a * n[0] + c * n[1],
            b * n[0] + d * n[1],
            a * n[2] + c * n[3],
            b * n[2] + d * n[3],
            a * n[4] + c * n[5] + e,
            b * n[4] + d * n[5] + f,
        ])
    }

    fn apply(self, p: Vec2) -> Vec2 {
        let [a, b, c, d, e, f] = self.0;
        v2(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    }

    fn read(text: &str) -> Affine {
        let mut out = Affine::NONE;
        for part in text.split(')').take(50) {
            let Some((name, args)) = part.split_once('(') else { continue };
            let n = numbers(args);
            let get = |i: usize, otherwise: f32| n.get(i).copied().unwrap_or(otherwise);
            let m = match name.trim_matches(|c: char| c.is_whitespace() || c == ',') {
                "matrix" if n.len() == 6 => [n[0], n[1], n[2], n[3], n[4], n[5]],
                "translate" => [1.0, 0.0, 0.0, 1.0, get(0, 0.0), get(1, 0.0)],
                "scale" => [get(0, 1.0), 0.0, 0.0, get(1, get(0, 1.0)), 0.0, 0.0],
                "rotate" => {
                    let (s, c) = get(0, 0.0).to_radians().sin_cos();
                    let (x, y) = (get(1, 0.0), get(2, 0.0));
                    [c, s, -s, c, x - c * x + s * y, y - s * x - c * y]
                }
                "skewX" => [1.0, 0.0, get(0, 0.0).to_radians().tan(), 1.0, 0.0, 0.0],
                "skewY" => [1.0, get(0, 0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
                _ => continue,
            };
            out = out.then(Affine(m));
        }
        out
    }
}

/// The numbers of a text, run together as SVG allows (`1-2.5.5`).
fn numbers(text: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((n, after)) = number(rest) {
        out.push(n);
        rest = after;
    }
    out
}

fn number(text: &str) -> Option<(f32, &str)> {
    let t = text.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let (mut dot, digits) = (false, i);
    while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && !dot)) {
        dot |= b[i] == b'.';
        i += 1;
    }
    if i == digits {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let from = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > from {
            i = j;
        }
    }
    Some((t[..i].parse().ok()?, &t[i..]))
}

/// A length as SVG writes it, in millimetres.
fn svg_length(text: &str) -> Option<f32> {
    let (n, unit) = number(text)?;
    let k = match unit.trim() {
        "mm" => 1.0,
        "cm" => 10.0,
        "in" => 25.4,
        "pt" => 25.4 / 72.0,
        "pc" => 25.4 / 6.0,
        "" | "px" => 25.4 / 96.0,
        _ => return None,
    };
    Some(n * k).filter(|v| v.is_finite() && *v > 0.0)
}

/// One path of an SVG drawing: where it starts, and each span's two handles and end.
struct Path {
    start: Vec2,
    spans: Vec<[Vec2; 3]>,
    closed: bool,
}

impl Path {
    fn line(&mut self, to: Vec2) {
        let from = self.spans.last().map_or(self.start, |s| s[2]);
        if from.distance(to) > 1e-6 {
            self.spans.push([from, to, to]);
        }
    }
}

fn path_data(text: &str) -> Vec<Path> {
    let mut out: Vec<Path> = Vec::new();
    let mut rest = text;
    let (mut command, mut at, mut handle) = (' ', Vec2::ZERO, Vec2::ZERO);
    let mut spans = 0;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        let Some(c) = rest.chars().next() else { break };
        let fresh = c.is_ascii_alphabetic();
        if fresh {
            command = c;
            rest = &rest[1..];
        } else if number(rest).is_none() || matches!(command, ' ' | 'Z' | 'z') {
            break;
        }
        let relative = command.is_ascii_lowercase();
        let count = match command.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'S' | 'Q' => 4,
            'C' => 6,
            'A' => 7,
            'Z' => 0,
            _ => break,
        };
        let mut n = [0.0f32; 7];
        let mut whole = true;
        for (k, slot) in n.iter_mut().take(count).enumerate() {
            // The two flags of an arc may be run together with what follows.
            let flag = command.eq_ignore_ascii_case(&'A') && (k == 3 || k == 4);
            let t = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
            let read = if flag && t.starts_with(['0', '1']) {
                Some((if t.starts_with('1') { 1.0 } else { 0.0 }, &t[1..]))
            } else {
                number(rest)
            };
            match read {
                Some((v, after)) => (*slot, rest) = (v, after),
                None => whole = false,
            }
        }
        spans += 1;
        if !whole || spans > 100_000 {
            break;
        }
        let base = if relative { at } else { Vec2::ZERO };
        let p = |k: usize| v2(n[k], n[k + 1]) + base;
        let upper = command.to_ascii_uppercase();
        if upper == 'M' && (fresh || out.is_empty()) {
            at = p(0);
            out.push(Path { start: at, spans: Vec::new(), closed: false });
            handle = at;
            command = if relative { 'l' } else { 'L' };
            continue;
        }
        if out.last().is_none_or(|q| q.closed) {
            out.push(Path { start: at, spans: Vec::new(), closed: false });
        }
        let Some(path) = out.last_mut() else { break };
        let reflected = at * 2.0 - handle;
        match upper {
            'L' | 'M' => {
                path.line(p(0));
                (at, handle) = (p(0), p(0));
            }
            'H' | 'V' => {
                let to = if upper == 'H' { v2(n[0] + base.x, at.y) } else { v2(at.x, n[0] + base.y) };
                path.line(to);
                (at, handle) = (to, to);
            }
            'C' => {
                path.spans.push([p(0), p(2), p(4)]);
                (handle, at) = (p(2), p(4));
            }
            'S' => {
                path.spans.push([reflected, p(0), p(2)]);
                (handle, at) = (p(0), p(2));
            }
            'Q' | 'T' => {
                let (c, to) = if upper == 'Q' { (p(0), p(2)) } else { (reflected, p(0)) };
                path.spans.push([at.lerp(c, 2.0 / 3.0), to.lerp(c, 2.0 / 3.0), to]);
                (handle, at) = (c, to);
            }
            'A' => {
                let to = p(5);
                path.spans.extend(svg_arc(at, n, to));
                (at, handle) = (to, to);
            }
            _ => {
                let start = path.start;
                path.line(start);
                path.closed = true;
                (at, handle) = (start, start);
            }
        }
        // A handle is only carried from a curve of the same kind to the next.
        if !matches!(upper, 'C' | 'S' | 'Q' | 'T') {
            handle = at;
        }
    }
    out
}

/// An elliptical arc as Bézier spans of at most a quarter turn each.
fn svg_arc(from: Vec2, n: [f32; 7], to: Vec2) -> Vec<[Vec2; 3]> {
    let (mut rx, mut ry) = (n[0].abs(), n[1].abs());
    if rx < 1e-6 || ry < 1e-6 || from.distance(to) < 1e-6 {
        return vec![[from, to, to]];
    }
    let tilt = n[2].to_radians();
    let half = ((from - to) * 0.5).rotated(-tilt);
    let fit = (half.x / rx).powi(2) + (half.y / ry).powi(2);
    if fit > 1.0 {
        (rx, ry) = (rx * fit.sqrt(), ry * fit.sqrt());
    }
    let (a, b) = ((rx * half.y).powi(2), (ry * half.x).powi(2));
    let k = ((rx * rx * ry * ry - a - b).max(0.0) / (a + b).max(1e-12)).sqrt();
    let k = if (n[3] != 0.0) == (n[4] != 0.0) { -k } else { k };
    let c = v2(k * rx * half.y / ry, -k * ry * half.x / rx);
    let unit = |p: Vec2| v2((p.x - c.x) / rx, (p.y - c.y) / ry);
    let (u, v) = (unit(half), unit(half * -1.0));
    let start = u.y.atan2(u.x);
    let mut sweep = u.cross(v).atan2(u.dot(v));
    if n[4] != 0.0 && sweep < 0.0 {
        sweep += std::f32::consts::TAU;
    } else if n[4] == 0.0 && sweep > 0.0 {
        sweep -= std::f32::consts::TAU;
    }
    let centre = c.rotated(tilt) + (from + to) * 0.5;
    let steps = (sweep.abs() / std::f32::consts::FRAC_PI_2 - 1e-3).ceil().max(1.0) as usize;
    let step = sweep / steps as f32;
    let reach = 4.0 / 3.0 * (step / 4.0).tan();
    let on = |t: f32| v2(t.cos(), t.sin());
    let put = |p: Vec2| v2(p.x * rx, p.y * ry).rotated(tilt) + centre;
    (0..steps)
        .map(|i| {
            let (s, e) = (start + step * i as f32, start + step * (i + 1) as f32);
            let (p, q) = (on(s), on(e));
            let end = if i + 1 == steps { to } else { put(q) };
            [put(p + v2(-p.y, p.x) * reach), put(q - v2(-q.y, q.x) * reach), end]
        })
        .collect()
}

/// The value of an attribute inside a tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(i) = rest.find('=') {
        let key = rest[..i].trim_end().rsplit(|c: char| c.is_whitespace()).next().unwrap_or("");
        let after = rest[i + 1..].trim_start();
        let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let end = after[1..].find(quote)? + 1;
        if key == name {
            return Some(&after[1..end]);
        }
        rest = &after[end + 1..];
    }
    None
}

fn read_svg(text: &str) -> Result<(Drawing, f32), String> {
    let mut d = Drawing::default();
    let mut unit = 25.4 / 96.0;
    let mut open: Vec<(String, Affine, Role, bool)> = vec![(String::new(), Affine::NONE, Role::Other, false)];
    let mut rest = text;
    let mut known = false;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let skip = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>"), ("!", ">")];
        if let Some((_, end)) = skip.iter().find(|s| rest.starts_with(s.0)) {
            rest = rest.find(end).map_or("", |k| &rest[k + end.len()..]);
            continue;
        }
        // The end of the tag is the first `>` outside quotes.
        let mut quote = None;
        let end = rest.char_indices().find(|&(_, c)| {
            match quote {
                Some(q) if q == c => quote = None,
                None if c == '"' || c == '\'' => quote = Some(c),
                None if c == '>' => return true,
                _ => {}
            }
            false
        });
        let Some((end, _)) = end else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            if open.len() > 1 && open[open.len() - 1].0 == name.trim() {
                open.pop();
            }
            continue;
        }
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_string();
        let (_, above, role, hidden) = open[open.len() - 1].clone();
        let to = above.then(attribute(tag, "transform").map_or(Affine::NONE, Affine::read));
        let role = attribute(tag, "id").map(Role::of).filter(|r| *r != Role::Other).unwrap_or(role);
        let style: String = attribute(tag, "style").unwrap_or("").split_whitespace().collect();
        let apart = ["defs", "clipPath", "mask", "pattern", "marker", "symbol"].contains(&name.as_str());
        let hidden =
            hidden || apart || attribute(tag, "display") == Some("none") || style.contains("display:none");
        if !tag.ends_with('/') {
            if open.len() > 200 {
                return Err("the SVG drawing is nested too deep".to_string());
            }
            open.push((name.clone(), to, role, hidden));
        }
        let n = |key: &str| attribute(tag, key).and_then(number).map_or(0.0, |v| v.0);
        let paths = match name.as_str() {
            "svg" if !known => {
                known = true;
                let width = attribute(tag, "width").and_then(svg_length);
                let view = attribute(tag, "viewBox").map(numbers).filter(|v| v.len() == 4 && v[2] > 0.0);
                if let (Some(w), Some(v)) = (width, view) {
                    unit = w / v[2];
                }
                continue;
            }
            "path" => path_data(attribute(tag, "d").unwrap_or("")),
            "polygon" | "polyline" | "line" => {
                let list = if name == "line" {
                    vec![n("x1"), n("y1"), n("x2"), n("y2")]
                } else {
                    numbers(attribute(tag, "points").unwrap_or(""))
                };
                let mut points = list.chunks_exact(2).map(|p| v2(p[0], p[1]));
                let Some(start) = points.next() else { continue };
                let mut path = Path { start, spans: Vec::new(), closed: name == "polygon" };
                points.for_each(|p| path.line(p));
                if path.closed {
                    path.line(start);
                }
                vec![path]
            }
            "rect" => {
                let (x, y, w, h) = (n("x"), n("y"), n("width"), n("height"));
                let mut path = Path { start: v2(x, y), spans: Vec::new(), closed: true };
                [v2(x + w, y), v2(x + w, y + h), v2(x, y + h), v2(x, y)]
                    .into_iter()
                    .for_each(|p| path.line(p));
                vec![path]
            }
            "circle" | "ellipse" => {
                let (rx, ry) = if name == "circle" { (n("r"), n("r")) } else { (n("rx"), n("ry")) };
                let (cx, cy) = (n("cx"), n("cy"));
                let data = format!(
                    "M{} {cy}A{rx} {ry} 0 0 1 {} {cy}A{rx} {ry} 0 0 1 {} {cy}Z",
                    cx - rx,
                    cx + rx,
                    cx - rx
                );
                path_data(&data)
            }
            _ => continue,
        };
        if hidden {
            continue;
        }
        for path in paths {
            add_path(&mut d, &path, to, role)?;
        }
    }
    if !known {
        return Err("the file is not an SVG drawing".to_string());
    }
    Ok((d, unit))
}

/// Turns a path the right way up, and its spans into edges: those that go on smoothly are one.
fn add_path(d: &mut Drawing, path: &Path, to: Affine, role: Role) -> Result<(), String> {
    let put = |p: Vec2| {
        let q = to.apply(p);
        v2(q.x, -q.y)
    };
    let spans: Vec<[Vec2; 3]> = path.spans.iter().map(|s| s.map(put)).collect();
    let start = put(path.start);
    let Some(end) = spans.last().map(|s| s[2]) else { return Ok(()) };
    let closed = path.closed || (spans.len() > 1 && end.distance(start) < 1e-3);
    let from = |i: usize| if i == 0 { start } else { spans[i - 1][2] };
    let straight = |i: usize| {
        let (a, [p, q, b]) = (from(i), spans[i]);
        let off = |c: Vec2| geom::closest_on_segment(c, a, b).0.distance(c);
        off(p).max(off(q)) < 1e-3 * a.distance(b).max(1e-3)
    };
    let mut flat = vec![start];
    let mut corners: Vec<Corner> = Vec::new();
    // Joining spans must leave at least three corners.
    let joined = sharp_corners(&spans) >= 3;
    for (i, s) in spans.iter().enumerate() {
        let a = from(i);
        if straight(i) {
            flat.push(s[2]);
        } else {
            flat.extend_from_slice(&geom::bezier_polyline(a, &s[..2], s[2])[1..]);
        }
        let room = cc_core::doc::limits::MAX_CURVE_POINTS - 3;
        let smooth = i > 0
            && !straight(i)
            && !straight(i - 1)
            && corners.last().is_some_and(|c| c.1.len() < room)
            && {
                let (u, v) = (a - spans[i - 1][1], s[0] - a);
                u.length() > 1e-4 && v.length() > 1e-4 && u.cross(v).atan2(u.dot(v)).abs() < 0.05
            };
        match corners.last_mut() {
            Some(last) if smooth && joined => last.1.extend([a, s[0], s[1]]),
            // The handles of a straight edge lie on its ends.
            _ => corners.push((a, if straight(i) { vec![a, s[2]] } else { vec![s[0], s[1]] })),
        }
    }
    if flat.len() > 1 && closed && flat[0].distance(flat[flat.len() - 1]) < 1e-3 {
        flat.pop();
    }
    d.shape(role, flat, closed, 0)?;
    if closed && corners.len() >= 3 && corners.len() <= cc_core::doc::limits::MAX_POINTS {
        if let Some(s) = d.shapes.last_mut() {
            s.curves = Some(corners);
        }
    }
    Ok(())
}

/// How many times a closed path turns sharply.
fn sharp_corners(spans: &[[Vec2; 3]]) -> usize {
    let n = spans.len();
    let sharp = (0..n).filter(|&i| {
        let (before, here) = (&spans[(i + n - 1) % n], &spans[i]);
        let u =
            if before[1].distance(before[2]) > 1e-4 { before[2] - before[1] } else { before[2] - before[0] };
        let v = if here[0].distance(before[2]) > 1e-4 { here[0] - before[2] } else { here[1] - before[2] };
        u.cross(v).atan2(u.dot(v)).abs() > 0.05
    });
    sharp.count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AS_IT_SAYS: Options = Options { unit: None, swap: false };

    fn size(f: &Found) -> Vec2 {
        let all: Vec<Vec2> = f.corners.iter().map(|c| c.0).collect();
        let (lo, hi) = geom::bounds(&all);
        hi - lo
    }

    #[test]
    fn svg_shapes_paths_and_transforms() {
        let text = r##"<?xml version="1.0"?><!-- <rect width="9" height="9"/> -->
            <svg width="100mm" height="200mm" viewBox="0 0 50 100" xmlns="http://www.w3.org/2000/svg">
            <defs><rect width="40" height="40"/></defs>
            <g transform="translate(5,5) scale(2)"><rect x="0" y="0" width="10" height="20" title="a > b"/></g>
            <path d="M30,10h10v-5C40,0,30,0 30,5z"/>
            <circle cx="10" cy="80" r="10"/>
            <polyline points="0,0 5,5"/></svg>"##;
        let read = svg(text, &AS_IT_SAYS).unwrap();
        assert_eq!(read.pieces.len(), 3);
        let area = |f: &Found| {
            let n = f.corners.len();
            let line: Vec<Vec2> = (0..n)
                .flat_map(|i| {
                    let l = geom::bezier_polyline(f.corners[i].0, &f.corners[i].1, f.corners[(i + 1) % n].0);
                    l[..l.len() - 1].to_vec()
                })
                .collect();
            geom::signed_area(&line).abs()
        };
        let mut areas: Vec<f32> = read.pieces.iter().map(area).collect();
        areas.sort_by(f32::total_cmp);
        // Two millimetres a unit: a rectangle of 40 x 80, a circle of radius 20, a bag of 20 x 10 and its bulge, 0.6 of its box.
        assert!((areas[2] - 3200.0).abs() < 1.0, "{areas:?}");
        assert!((areas[1] - std::f32::consts::PI * 400.0).abs() < 2.0, "{areas:?}");
        assert!((areas[0] - (200.0 + 0.6 * 10.0 * 20.0)).abs() < 1.0, "{areas:?}");
        assert!(read.pieces.iter().all(|p| p.bezier
            && p.corners.len() >= 3
            && p.corners.iter().all(|c| cc_core::geom::are_controls(&c.1))));
    }

    #[test]
    fn dxf_lines_arcs_and_bulges_become_outlines() {
        // A square of lines in inches, and a slot whose ends are half circles.
        let line = |a: (f32, f32), b: (f32, f32)| {
            format!("0\nLINE\n8\nX\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a.0, a.1, b.0, b.1)
        };
        let square = [
            ((0.0, 0.0), (4.0, 0.0)),
            ((4.0, 3.0), (4.0, 0.0)),
            ((4.0, 3.0), (0.0, 3.0)),
            ((0.0, 3.0), (0.0, 0.0)),
        ];
        let lines: String = square.iter().map(|&(a, b)| line(a, b)).collect();
        let slot = "0\nLWPOLYLINE\n8\nX\n90\n4\n70\n1\n10\n10\n20\n0\n10\n12\n20\n0\n42\n1\n10\n12\n20\n2\n10\n10\n20\n2\n42\n1\n";
        let text = format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{lines}{slot}0\nENDSEC\n0\nEOF\n");
        let read = dxf(&text, &AS_IT_SAYS).unwrap();
        assert_eq!(read.pieces.len(), 2);
        let square = read.pieces.iter().find(|p| p.corners.iter().all(|c| c.1.is_empty())).unwrap();
        assert!((size(square) - v2(101.6, 76.2)).length() < 1e-3);
        let slot = read.pieces.iter().find(|p| p.corners.iter().any(|c| !c.1.is_empty())).unwrap();
        let (lo, hi) = geom::bounds(
            &slot.corners.iter().flat_map(|c| c.1.iter().copied().chain([c.0])).collect::<Vec<_>>(),
        );
        assert!((hi.x - lo.x - 4.0 * 25.4).abs() < 0.3, "{}", hi.x - lo.x);
        let in_mm = dxf(&text, &Options { unit: Some(1.0), swap: false });
        assert!(in_mm.is_err(), "a piece of 4 x 3 mm is no piece");
    }

    #[test]
    fn broken_files_are_refused_without_a_panic() {
        let whole = "0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n8\n1\n70\n1\n0\nVERTEX\n10\n0\n20\n0\n0\nVERTEX\n10\n100\n20\n0\n0\nVERTEX\n10\n0\n20\n100\n0\nSEQEND\n0\nENDSEC\n0\nEOF\n";
        assert_eq!(dxf(whole, &AS_IT_SAYS).unwrap().pieces.len(), 1);
        for cut in 0..whole.len() {
            let _ = dxf(&whole[..cut], &AS_IT_SAYS);
        }
        for bad in [
            "",
            "hello",
            "0\nSECTION\n2\nENTITIES\n0\nEOF\n",
            &whole.replace("100", "nan"),
            &whole.replace("100", "1e30"),
        ] {
            assert!(dxf(bad, &AS_IT_SAYS).is_err(), "{bad}");
        }
        // Blocks that place each other for ever stop being followed.
        let round = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nA\n0\nINSERT\n2\nA\n0\nINSERT\n2\nA\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nINSERT\n2\nA\n0\nENDSEC\n0\nEOF\n";
        assert!(dxf(round, &AS_IT_SAYS).is_err());
        let path = "<svg viewBox='0 0 1 1' width='1mm'><path d='M0 0L100 0 100 100a5 5 0 1150 3q1 2 3 4t5 6Z' transform='rotate(3 4 5)'/></svg>";
        assert_eq!(svg(path, &AS_IT_SAYS).unwrap().pieces.len(), 1);
        for cut in 0..path.len() {
            let _ = svg(&path[..cut], &AS_IT_SAYS);
        }
        assert!(svg("<svg><path d='MMM'/></svg>", &AS_IT_SAYS).is_err());
        assert!(plt("hello", &AS_IT_SAYS).is_err());
        let square = plt("IN;SP1;PU0,0;PD4000,0,4000,8000,0,8000,0,0;PU;LBPD1,1\u{3};", &AS_IT_SAYS).unwrap();
        assert_eq!((square.pieces.len(), size(&square.pieces[0])), (1, v2(100.0, 200.0)));
    }
}
