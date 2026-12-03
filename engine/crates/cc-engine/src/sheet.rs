//! A drawing of flat pieces as lines and words that say what they are, and its formats: SVG, DXF,
//! DWG, HPGL for plotters, and (`pdf`) paper at true size. Millimetres, y up.

use cc_core::doc::{NotchShape, Pattern};
use cc_core::geom;
use cc_core::math::{v2, Vec2};
use std::fmt::Write as _;

/// What a line is for. Each has a layer of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// Where the piece is cut.
    Cut,
    /// Where it is sewn, when it has allowances.
    Sew,
    Notch,
    Grain,
    /// A line inside the piece.
    Inner,
    /// A size of the piece other than the one drawn.
    Size,
    /// The edges of the fabric.
    Fabric,
}

impl Mark {
    pub const ALL: [Mark; 7] =
        [Mark::Cut, Mark::Sew, Mark::Notch, Mark::Grain, Mark::Inner, Mark::Size, Mark::Fabric];

    pub fn layer(self) -> &'static str {
        match self {
            Mark::Cut => "CUT",
            Mark::Sew => "SEW",
            Mark::Notch => "NOTCH",
            Mark::Grain => "GRAIN",
            Mark::Inner => "INNER",
            Mark::Size => "SIZES",
            Mark::Fabric => "FABRIC",
        }
    }

    /// Dashes and gaps, in millimetres; none is a whole line.
    pub fn dashes(self) -> &'static [f32] {
        match self {
            Mark::Sew => &[4.0, 2.0],
            Mark::Inner => &[2.0, 1.5],
            Mark::Fabric => &[12.0, 3.0, 2.0, 3.0],
            _ => &[],
        }
    }

    /// Width of the line on paper.
    pub fn width(self) -> f32 {
        match self {
            Mark::Cut | Mark::Notch => 0.4,
            _ => 0.2,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub mark: Mark,
    pub line: Vec<Vec2>,
    pub closed: bool,
    pub piece: usize,
}

#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    /// The middle of the word's base line.
    pub at: Vec2,
    pub height: f32,
    pub angle: f32,
    pub piece: usize,
}

impl Word {
    /// Where a program that writes from the left starts, so that the middle falls about where it
    /// should: how wide its letters are is not known.
    pub(crate) fn start(&self) -> Vec2 {
        let half = 0.42 * self.height * self.text.chars().count() as f32;
        self.at - v2(half, 0.0).rotated(self.angle.to_radians())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub title: String,
    /// The pieces' names; strokes and words say whose they are.
    pub pieces: Vec<PieceHead>,
    pub strokes: Vec<Stroke>,
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, Default)]
pub struct PieceHead {
    pub name: String,
    pub size: String,
    pub fabric: String,
    pub count: u32,
    /// Where the outline has its corners, as placed.
    pub corners: Vec<Vec2>,
}

impl Sheet {
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let all: Vec<Vec2> = self.strokes.iter().flat_map(|s| s.line.iter().copied()).collect();
        geom::bounds(&all)
    }

    fn stroke(&mut self, mark: Mark, line: Vec<Vec2>, closed: bool) {
        self.strokes.push(Stroke { mark, line, closed, piece: self.pieces.len() - 1 });
    }

    /// A line across the fabric or round it.
    pub fn frame(&mut self, line: Vec<Vec2>, closed: bool) {
        self.strokes.push(Stroke { mark: Mark::Fabric, line, closed, piece: usize::MAX });
    }

    /// Draws a piece with everything it carries, put in its place by `to`.
    pub fn piece(&mut self, p: &Pattern, head: PieceHead, to: &dyn Fn(Vec2) -> Vec2) {
        let lines = [head.name.clone(), [head.size.as_str(), &head.fabric].join(" ").trim().to_string()];
        self.pieces.push(PieceHead { corners: p.points.iter().map(|q| to(q.p)).collect(), ..head });
        let put = |line: Vec<Vec2>| line.into_iter().map(to).collect::<Vec<_>>();
        let sewn = !p.cutting.allowances.is_empty();
        self.stroke(Mark::Cut, put(p.cut_line()), true);
        if sewn {
            self.stroke(Mark::Sew, put(p.outline()), true);
        }
        // A hole is cut; a guide is only for the eye, and stays on the table.
        for l in p.inner.iter().filter(|l| !l.guide) {
            self.stroke(if l.hole { Mark::Cut } else { Mark::Inner }, put(l.polyline()), l.closed);
        }
        for (i, point) in p.points.iter().enumerate() {
            let line = p.edge_polyline(i);
            let width = p.allowance(point.id).unwrap_or(0.0);
            for n in p.cutting.notches.iter().filter(|n| n.point == point.id) {
                let (at, along) = place_on(&line, n.at);
                // Into the piece, leaning as the notch does.
                let into = v2(-along.y, along.x).rotated(n.angle.to_radians());
                for part in notch_lines(n.shape, at, into, n.length) {
                    self.stroke(Mark::Notch, put(part), false);
                }
                if width > 0.0 {
                    // And on the cutting line, where the scissors are.
                    let edge = at - v2(-along.y, along.x) * width;
                    for part in notch_lines(n.shape, edge, into, n.length) {
                        self.stroke(Mark::Notch, put(part), false);
                    }
                }
            }
        }
        // The grain through the middle, with a barb at the end of the warp.
        let outline = p.outline();
        let (lo, hi) = geom::bounds(&outline);
        let centre = crate::nest::inner_point(&outline).unwrap_or((lo + hi) * 0.5);
        let up = v2(0.0, 1.0).rotated(p.cutting.grain.to_radians());
        let reach = 0.3 * (hi.y - lo.y).min(hi.x - lo.x).max(20.0);
        let (a, b) = (centre - up * reach, centre + up * reach);
        self.stroke(Mark::Grain, put(vec![a, b]), false);
        let barb = reach * 0.15;
        let side = v2(up.y, -up.x);
        self.stroke(
            Mark::Grain,
            put(vec![b - up * barb - side * barb * 0.5, b, b - up * barb + side * barb * 0.5]),
            false,
        );
        let piece = self.pieces.len() - 1;
        let height = (0.05 * (hi.x - lo.x).min(hi.y - lo.y)).clamp(2.5, 14.0);
        let base = to(centre);
        for (i, text) in lines.into_iter().filter(|l| !l.is_empty()).enumerate() {
            let at = base + v2(0.0, -(i as f32) * height * 1.4 - height * 2.0);
            self.words.push(Word { text, at, height, angle: 0.0, piece });
        }
        for n in &p.cutting.notes {
            for (i, text) in n.text.lines().enumerate() {
                let at = to(n.at) - v2(0.0, i as f32 * 7.0);
                self.words.push(Word { text: text.to_string(), at, height: 5.0, angle: n.angle, piece });
            }
        }
    }

    /// The outline of another size round the piece drawn last.
    pub fn size(&mut self, outline: Vec<Vec2>) {
        self.stroke(Mark::Size, outline, true);
    }

    // ---- formats -------------------------------------------------------------------------------

    pub fn svg(&self) -> String {
        let (lo, hi) = self.bounds();
        let margin = 10.0;
        let (w, h) = (hi.x - lo.x + 2.0 * margin, hi.y - lo.y + 2.0 * margin);
        let at = |p: Vec2| format!("{:.2},{:.2}", p.x - lo.x + margin, hi.y - p.y + margin);
        let mut out = String::new();
        let _ = writeln!(out, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
        let _ = writeln!(
            out,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.2}mm" height="{h:.2}mm" viewBox="0 0 {w:.2} {h:.2}" fill="none" stroke="black">"#
        );
        let _ = writeln!(out, "  <title>{}</title>", xml(&self.title));
        for mark in Mark::ALL {
            let mut strokes = self.strokes.iter().filter(|s| s.mark == mark).peekable();
            if strokes.peek().is_none() {
                continue;
            }
            let dashes: Vec<String> = mark.dashes().iter().map(f32::to_string).collect();
            let dashes = if dashes.is_empty() {
                String::new()
            } else {
                format!(r#" stroke-dasharray="{}""#, dashes.join(" "))
            };
            let _ = writeln!(out, r#"  <g id="{}" stroke-width="{}"{dashes}>"#, mark.layer(), mark.width());
            for s in strokes {
                let points: Vec<String> = s.line.iter().map(|&p| at(p)).collect();
                let kind = if s.closed { "polygon" } else { "polyline" };
                let _ = writeln!(out, r#"    <{kind} points="{}"/>"#, points.join(" "));
            }
            let _ = writeln!(out, "  </g>");
        }
        let _ = writeln!(
            out,
            r#"  <g id="TEXT" fill="black" stroke="none" font-family="sans-serif" text-anchor="middle">"#
        );
        for word in &self.words {
            let place = at(word.at);
            let turn = if word.angle == 0.0 {
                String::new()
            } else {
                format!(r#" transform="rotate({:.2} {})""#, -word.angle, place.replace(',', " "))
            };
            let (x, y) = place.split_once(',').unwrap_or(("0", "0"));
            let _ = writeln!(
                out,
                r#"    <text x="{x}" y="{y}" font-size="{:.2}"{turn}>{}</text>"#,
                word.height * 1.4,
                xml(&word.text)
            );
        }
        out.push_str("  </g>\n</svg>\n");
        out
    }

    /// DXF of release 12. Plain: entities on a layer per kind of line. With `blocks`, a block per
    /// piece and the numbered layers of the apparel interchange formats (AAMA, ASTM D6673): 1 the
    /// cutting line, 14 the sewing line, 4 notches, 7 grain, 15 text, with the piece's facts as text.
    pub fn dxf(&self, blocks: bool) -> String {
        let mut d = Dxf(String::new());
        let number = |m: Mark| match m {
            Mark::Cut => "1",
            Mark::Sew => "14",
            Mark::Notch => "4",
            Mark::Grain => "7",
            Mark::Inner => "8",
            Mark::Size => "8",
            Mark::Fabric => "0",
        };
        let layer = |m: Mark| if blocks { number(m) } else { m.layer() };
        d.pair(0, "SECTION").pair(2, "HEADER").pair(9, "$ACADVER").pair(1, "AC1009");
        d.pair(9, "$INSUNITS").pair(70, "4").pair(9, "$MEASUREMENT").pair(70, "1").pair(0, "ENDSEC");
        d.pair(0, "SECTION").pair(2, "TABLES").pair(0, "TABLE").pair(2, "LAYER").pair(70, "7");
        for name in Mark::ALL.map(layer).into_iter().chain([if blocks { "15" } else { "TEXT" }]) {
            if name != "0" || !blocks {
                d.pair(0, "LAYER").pair(2, name).pair(70, "0").pair(62, "7").pair(6, "CONTINUOUS");
            }
        }
        d.pair(0, "ENDTAB").pair(0, "ENDSEC");
        let text = if blocks { "15" } else { "TEXT" };
        let whole = |d: &mut Dxf, piece: usize| {
            for s in self.strokes.iter().filter(|s| s.piece == piece) {
                d.stroke(s, layer(s.mark), blocks);
            }
            for w in self.words.iter().filter(|w| w.piece == piece) {
                d.word(&Word { at: w.start(), ..w.clone() }, text);
            }
        };
        let mut names: Vec<String> = Vec::new();
        for head in &self.pieces {
            let mut name = plain_name(&[head.name.as_str(), &head.size].join("_"));
            while names.contains(&name) {
                name.push('_');
            }
            names.push(name);
        }
        if blocks {
            d.pair(0, "SECTION").pair(2, "BLOCKS");
            for (i, (head, name)) in self.pieces.iter().zip(&names).enumerate() {
                d.pair(0, "BLOCK").pair(8, "1").pair(2, name).pair(70, "0").at(Vec2::ZERO);
                whole(&mut d, i);
                for &corner in &head.corners {
                    d.pair(0, "POINT").pair(8, "2").at(corner);
                }
                let middle = self.strokes.iter().find(|s| s.piece == i).map_or(Vec2::ZERO, |s| s.line[0]);
                let facts = [
                    format!("PIECE NAME: {}", head.name),
                    format!("SIZE: {}", head.size),
                    format!("QUANTITY: {}", head.count),
                    format!("MATERIAL: {}", head.fabric),
                ];
                for (k, fact) in facts.iter().enumerate() {
                    let at = middle + v2(0.0, -6.0 * k as f32);
                    d.word(&Word { text: fact.clone(), at, height: 3.0, angle: 0.0, piece: i }, "1");
                }
                d.pair(0, "ENDBLK").pair(8, "1");
            }
            d.pair(0, "ENDSEC");
        }
        d.pair(0, "SECTION").pair(2, "ENTITIES");
        if blocks {
            for name in &names {
                d.pair(0, "INSERT").pair(8, "1").pair(2, name).at(Vec2::ZERO);
            }
        } else {
            (0..self.pieces.len()).for_each(|i| whole(&mut d, i));
        }
        whole(&mut d, usize::MAX);
        d.pair(0, "ENDSEC").pair(0, "EOF");
        d.0
    }

    /// What `dxf(false)` draws, as DWG of release 2000.
    pub fn dwg(&self) -> Vec<u8> {
        crate::dwg::write(self)
    }

    /// HPGL for plotters and cutters: forty units a millimetre, one pen per kind of line.
    pub fn plt(&self) -> String {
        let (lo, _) = self.bounds();
        let at = |p: Vec2| {
            format!("{},{}", ((p.x - lo.x) * 40.0).round() as i64, ((p.y - lo.y) * 40.0).round() as i64)
        };
        let mut out = "IN;PA;".to_string();
        for (pen, mark) in Mark::ALL.into_iter().enumerate() {
            let mut strokes = self.strokes.iter().filter(|s| s.mark == mark).peekable();
            if strokes.peek().is_none() {
                continue;
            }
            let _ = write!(out, "SP{};", pen + 1);
            for s in strokes {
                let rest: Vec<String> = s.line[1..]
                    .iter()
                    .chain(s.line[..1].iter().filter(|_| s.closed))
                    .map(|&p| at(p))
                    .collect();
                let _ = write!(out, "PU{};PD{};", at(s.line[0]), rest.join(","));
            }
        }
        // The label's end mark is a control character, which no name holds.
        for w in &self.words {
            let text: String = w.text.chars().filter(|c| (' '..='~').contains(c)).collect();
            let _ = write!(
                out,
                "SP1;PU{};SI{:.2},{:.2};LO4;LB{text}\u{3};",
                at(w.at),
                w.height * 0.07,
                w.height * 0.1
            );
        }
        out.push_str("PU;SP0;\n");
        out
    }
}

struct Dxf(String);

impl Dxf {
    fn pair(&mut self, code: i32, value: &str) -> &mut Dxf {
        let _ = writeln!(self.0, "{code:>3}\n{value}");
        self
    }

    fn at(&mut self, p: Vec2) -> &mut Dxf {
        self.pair(10, &format!("{:.4}", p.x)).pair(20, &format!("{:.4}", p.y))
    }

    fn stroke(&mut self, s: &Stroke, layer: &str, blocks: bool) {
        if blocks && s.mark == Mark::Notch {
            // In these formats a notch is a point on its line.
            self.pair(0, "POINT").pair(8, layer).at(s.line[0]);
            return;
        }
        if !s.closed {
            for w in s.line.windows(2) {
                self.pair(0, "LINE").pair(8, layer).at(w[0]);
                self.pair(11, &format!("{:.4}", w[1].x)).pair(21, &format!("{:.4}", w[1].y));
            }
            return;
        }
        self.pair(0, "POLYLINE").pair(8, layer).pair(66, "1").pair(70, "1");
        for &p in &s.line {
            self.pair(0, "VERTEX").pair(8, layer).at(p);
        }
        self.pair(0, "SEQEND");
    }

    fn word(&mut self, w: &Word, layer: &str) {
        let text: String = w.text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        self.pair(0, "TEXT").pair(8, layer).at(w.at).pair(40, &format!("{:.2}", w.height)).pair(1, &text);
        if w.angle != 0.0 {
            self.pair(50, &format!("{:.2}", w.angle));
        }
    }
}

/// A name a block may have in release 12.
fn plain_name(name: &str) -> String {
    let s: String = name
        .chars()
        .take(60)
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' })
        .collect();
    s.trim_matches('_').to_string()
}

pub fn xml(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A place along a line, and which way the line runs there.
fn place_on(line: &[Vec2], at: f32) -> (Vec2, Vec2) {
    let ahead = geom::point_at(line, (at + 0.01).min(1.0)) - geom::point_at(line, (at - 0.01).max(0.0));
    (geom::point_at(line, at), ahead.normalized())
}

/// The lines of a notch that starts at `at` and goes `into` the piece.
fn notch_lines(shape: NotchShape, at: Vec2, into: Vec2, length: f32) -> Vec<Vec<Vec2>> {
    let side = v2(into.y, -into.x) * (length * 0.5);
    let tip = at + into * length;
    match shape {
        NotchShape::Slit => vec![vec![at, tip]],
        NotchShape::Wedge => vec![vec![at - side, tip, at + side]],
        NotchShape::Tee => vec![vec![at, tip], vec![tip - side, tip + side]],
        NotchShape::Box => vec![vec![at - side, tip - side, tip + side, at + side]],
    }
}
