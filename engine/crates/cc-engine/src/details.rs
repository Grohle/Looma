//! Edge paint as real geometry on the hanging cloth, and the lines the pattern table draws of the
//! finished details: paint, seam taping and bonded interlining.
//!
//! The bead of paint follows its stretch of outline as the cloth moves: the places it needs are
//! looked up once, when the mesh or the paints change, and worked out again from wherever the cloth
//! is now. See `trims::Plan`, which this follows.

use cc_core::details::EdgePaint;
use cc_core::doc::{Document, Id};
use cc_core::json::Json;
use cc_core::math::{Vec2, Vec3};
use cc_sim::cloth::Cloth;
use cc_sim::surface::Surface;

use crate::trims::flat;
use crate::trims::shapes::Solid;
use crate::trims::skin::{Anchor, Now, Skin};

/// One thing to draw: what it belongs to, its colour, its shine, and its shape in the room.
pub struct DetailPart {
    pub kind: &'static str,
    pub id: Id,
    pub color: [f32; 3],
    /// 0 is chalk, 1 is polished.
    pub shine: f32,
    pub surface: Surface,
}

/// How many places along one stretch of outline a bead of paint is followed at most.
const MOST_STATIONS: usize = 4_000;

impl DetailPart {
    /// The cross-section of a bead of paint, as `(u, h)`: how far into the piece and how far off
    /// its mid-plane. `t` is how far the paint stands out beyond the edge, `c` half the cloth, and
    /// `round` how round the bead is, 0 square to 1 round.
    fn profile(t: f32, c: f32, round: f32) -> Vec<(f32, f32)> {
        // A superellipse from one face to the other, bulging out `t` beyond the edge: nearly a
        // rectangle when the paint is square-edged, an ellipse when it is round.
        let n = 20.0 - 18.0 * round.clamp(0.0, 1.0);
        let steps = 12;
        let mut out = vec![(1.2, c)];
        for k in 0..=steps {
            let h = c * (1.0 - 2.0 * k as f32 / steps as f32);
            let off = (1.0 - (h / c).abs().powf(n)).powf(1.0 / n.max(1.0));
            out.push((-t * off, h));
        }
        out.push((1.2, -c));
        out
    }
}

/// Whether there is anything of this to draw.
pub fn any(doc: &Document) -> bool {
    !(doc.details.paints.is_empty() && doc.details.tapes.is_empty() && doc.details.bonds.is_empty())
}

/// The paints as they are on the cloth now. A merged group is one bead over the whole stack, at its
/// lead's edge, grown by the thickness of the layers under it.
pub fn paint_parts(doc: &Document, cloth: &Cloth) -> Vec<DetailPart> {
    if doc.details.paints.is_empty() {
        return Vec::new();
    }
    let skin = Skin::new(cloth);
    let now = Now::of(cloth);
    let mut out = Vec::new();
    let mut drawn: Vec<Id> = Vec::new();
    for paint in &doc.details.paints {
        let lead = paint.lead();
        if paint.merged.is_some_and(|m| m != paint.id) {
            // One of a merged stack: drawn with its lead.
            if !drawn.contains(&lead) && doc.details.paints.iter().any(|p| p.id == lead) {
                continue;
            }
        }
        if drawn.contains(&lead) {
            continue;
        }
        drawn.push(lead);
        // A merged stack reads as one painted edge: the bead takes in the layers under it.
        let stack: f32 = doc
            .details
            .paints
            .iter()
            .filter(|p| p.lead() == lead && p.id != lead)
            .filter_map(|p| doc.fabric(doc.pattern(p.run.pattern)?.fabric).map(|f| f.thickness))
            .sum();
        let mut solid = Solid::default();
        bead(doc, &skin, &now, paint, paint.thickness + stack, &mut solid);
        let style = doc.details.paint_style(paint.style);
        if !solid.triangles.is_empty() {
            out.push(DetailPart {
                kind: "paint",
                id: lead,
                color: style.color,
                shine: style.shine(),
                surface: solid.surface(),
            });
        }
    }
    out
}

/// Sweeps one bead of paint along its run.
fn bead(doc: &Document, skin: &Skin<'_>, now: &Now, paint: &EdgePaint, thickness: f32, solid: &mut Solid) {
    let Some(p) = doc.pattern(paint.run.pattern) else { return };
    let fabric = doc.fabric(p.fabric).map_or(0.4, |f| f.thickness.max(0.05));
    let closed = paint.run.closed(p);
    let every = thickness.max(2.5);
    let stations = flat::stations(&paint.run.line(p), every, closed);
    if stations.len() < 2 || stations.len() > MOST_STATIONS {
        return;
    }
    let places: Vec<(Anchor, Vec2)> =
        stations.into_iter().filter_map(|(q, inward)| Some((skin.find(p.id, q)?, inward))).collect();
    let profile = DetailPart::profile(thickness, fabric * 0.5, paint.roundness);
    let rows: Vec<Vec<Vec3>> = profile
        .iter()
        .map(|&(u, h)| {
            places
                .iter()
                .map(|(a, inward)| {
                    let s = now.at(a);
                    // `u` is millimetres into the piece (negative stands out beyond the edge), so
                    // the direction is made whole first: the bead is as thick as it is told.
                    s.p + s.toward(*inward) * u + s.n * h
                })
                .collect()
        })
        .collect();
    solid.sheet(&rows);
}

/// What the table draws of the finished details: `[{kind, id, pattern, lines, color}]`, each line a
/// flat list of coordinates. Paint carries the colour of its style; tape and bond are drawn as the
/// trade sees them, in orange.
pub fn lines_json(doc: &Document) -> Json {
    let mut out = Vec::new();
    let add =
        |out: &mut Vec<Json>, kind: &str, id: Id, pattern: Id, color: [f32; 3], lines: Vec<Vec<Vec2>>| {
            let lines = lines
                .iter()
                .map(|l| Json::Arr(l.iter().flat_map(|p| [Json::f32(p.x), Json::f32(p.y)]).collect()))
                .collect();
            out.push(
                Json::obj()
                    .with("kind", Json::str(kind))
                    .with("id", id.into())
                    .with("pattern", pattern.into())
                    .with("color", Json::str(cc_core::project::color_to_hex(color)))
                    .with("lines", Json::Arr(lines)),
            );
        };
    for p in &doc.details.paints {
        let Some(piece) = doc.pattern(p.run.pattern) else { continue };
        add(
            &mut out,
            "paint",
            p.lead(),
            piece.id,
            doc.details.paint_style(p.style).color,
            vec![p.run.line(piece)],
        );
    }
    for t in &doc.details.tapes {
        let Some(piece) = doc.pattern(t.run.pattern) else { continue };
        let run = doc.details.tape_run(t, &doc.patterns);
        add(&mut out, "tape", t.id, piece.id, TAPE, vec![run.line(piece)]);
    }
    for b in &doc.details.bonds {
        let Some(piece) = doc.pattern(b.pattern) else { continue };
        match b.shape {
            None => add(&mut out, "bond", b.pattern, piece.id, BOND, vec![piece.outline()]),
            Some(shape) => {
                if let Some(line) = piece.inner.iter().find(|l| l.id == shape) {
                    add(&mut out, "bond", shape, piece.id, BOND, vec![line.polyline()]);
                }
            }
        }
    }
    Json::Arr(out)
}

/// Seam taping, drawn in orange on the piece as the trade marks it.
pub const TAPE: [f32; 3] = [212.0 / 255.0, 128.0 / 255.0, 32.0 / 255.0];
/// Bonded interlining, drawn over what it is fused onto.
pub const BOND: [f32; 3] = [204.0 / 255.0, 122.0 / 255.0, 51.0 / 255.0];
