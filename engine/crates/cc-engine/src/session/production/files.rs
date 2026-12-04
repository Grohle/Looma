//! Files that go to other programs, to paper and to the cutter, and flat pieces that come from them.

use super::{binary_file, ids, refused, text_file, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::patternin::{self, Found, Options};
use crate::sheet::{PieceHead, Sheet};
use crate::{mesh3d, pdf, session};
use cc_core::doc::{limits, Allowance, AllowanceCorner, Id, Inner, Notch, NotchShape, Note, Pattern, Point};
use cc_core::geom;
use cc_core::grade;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::production::{Graded, Rule, Size, SizeGroup, MAX_SIZES};

pub const MODELS: &[&str] = &["glb", "gltf", "stl", "ply"];
pub const SIZES: &[&str] = &["drawn", "nested", "all"];
pub const STYLES: &[&str] = &["plain", "blocks"];
pub const MARKERS: &[&str] = &["svg", "dxf", "dwg", "pdf", "plt"];

impl Session {
    pub(super) fn edit_files(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "import.patterns" => self.import_patterns(a),
            _ => return None,
        })
    }

    pub(super) fn query_files(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "export.model" => self.export_model(a),
            "export.pdf" => self.export_pdf(a),
            "export.dwg" => a
                .choice("sizes")
                .and_then(|sizes| self.patterns_sheet(sizes))
                .and_then(|sheet| binary_file(&sheet.dwg(), "dwg")),
            "export.plt" => {
                self.patterns_sheet(a.choice("sizes").ok().flatten()).and_then(|s| text_file(s.plt(), "plt"))
            }
            "export.marker" => self.export_marker(a),
            _ => return None,
        })
    }

    fn export_model(&mut self, a: &Args<'_>) -> CommandResult {
        let format = a.choice("format")?.unwrap_or("glb").to_string();
        let thick = a.flag("thick")?.unwrap_or(false);
        self.ensure_cloth()?;
        let body =
            if a.flag("avatar")?.unwrap_or(false) { Some(self.ensure_body().mesh.clone()) } else { None };
        let (parts, pictures) =
            self.dressed_parts(body.as_ref(), thick, format == "glb" || format == "gltf")?;
        if format == "gltf" {
            // The text form, with all it needs inside it (formats/gltf.rs).
            let glb = mesh3d::glb(&self.doc.name, &parts, &pictures);
            return text_file(crate::formats::gltf::from_glb(&glb).map_err(refused)?, "gltf");
        }
        let bytes = match format.as_str() {
            "stl" => mesh3d::stl(&parts),
            "ply" => mesh3d::ply(&self.doc.name, &parts),
            _ => mesh3d::glb(&self.doc.name, &parts, &pictures),
        };
        binary_file(&bytes, &format)
    }

    // ---- drawings ----------------------------------------------------------------------------

    fn head(&self, p: &Pattern, size: &str) -> PieceHead {
        PieceHead {
            name: p.name.clone(),
            size: size.to_string(),
            fabric: self.doc.fabric(p.fabric).map_or(String::new(), |f| f.name.clone()),
            count: p.cutting.count,
            corners: Vec::new(),
        }
    }

    /// The pieces as they lie on the table: as drawn, with the other sizes nested round them, or
    /// every size a piece of its own.
    pub(in crate::session) fn patterns_sheet(&self, sizes: Option<&str>) -> Result<Sheet, CommandError> {
        if self.doc.patterns.is_empty() {
            return Err(refused("there are no pieces to draw"));
        }
        let mut sheet = Sheet { title: self.doc.name.clone(), ..Sheet::default() };
        let production = &self.doc.production;
        for p in &self.doc.patterns {
            let to = |q: Vec2| p.to_table(q);
            let graded = production.graded(p.id).and_then(|g| Some((g, production.group(g.group)?)));
            let base = graded.map_or("", |(_, group)| production.size_name(group.base));
            match (graded, sizes.unwrap_or("drawn")) {
                (Some((g, group)), "all") => {
                    for s in &group.sizes {
                        let shape = if s.id == group.base { p.clone() } else { grade::in_size(p, g, s.id) };
                        sheet.piece(&shape, self.head(p, &s.name), &to);
                    }
                }
                (Some((g, group)), "nested") => {
                    sheet.piece(p, self.head(p, base), &to);
                    for s in group.sizes.iter().filter(|s| s.id != group.base && s.show) {
                        let line = grade::in_size(p, g, s.id).cut_line();
                        sheet.size(line.into_iter().map(to).collect());
                    }
                }
                _ => sheet.piece(p, self.head(p, base), &to),
            }
        }
        Ok(sheet)
    }

    pub(in crate::session) fn patterns_dxf(&self, a: &Args<'_>) -> CommandResult {
        let blocks = a.choice("style")? == Some("blocks");
        // Nested outlines are one drawing; in blocks each size is a piece.
        let sizes = match a.choice("sizes")? {
            Some("nested") if blocks => Some("all"),
            other => other,
        };
        text_file(self.patterns_sheet(sizes)?.dxf(blocks), "dxf")
    }

    fn paper(&self, a: &Args<'_>, sheet: &Sheet) -> CommandResult {
        let scale = a.number("scale", 0.05, 2.0)?.unwrap_or(1.0);
        let made = pdf::write(
            sheet,
            a.choice("paper")?.unwrap_or("a4"),
            a.flag("landscape")?.unwrap_or(false),
            scale,
        );
        let made = made.map_err(refused)?;
        Ok(binary_file(&made.bytes, "pdf")?
            .with("pages", made.pages.into())
            .with("columns", made.columns.into())
            .with("rows", made.rows.into()))
    }

    fn export_pdf(&mut self, a: &Args<'_>) -> CommandResult {
        let mut sheet = self.patterns_sheet(a.choice("sizes")?)?;
        if let Some(turn) = a.number("turn", -360.0, 360.0)? {
            let by = turn.to_radians();
            sheet.strokes.iter_mut().flat_map(|s| s.line.iter_mut()).for_each(|p| *p = p.rotated(by));
            for w in &mut sheet.words {
                (w.at, w.angle) = (w.at.rotated(by), w.angle + turn);
            }
        }
        self.paper(a, &sheet)
    }

    /// The marker of one fabric, at true size.
    fn export_marker(&mut self, a: &Args<'_>) -> CommandResult {
        let p = &self.doc.production;
        let fabric = match a.id("fabric")? {
            Some(id) => id,
            None => p
                .marker
                .placed
                .first()
                .map(|x| x.fabric)
                .ok_or_else(|| refused("nothing is laid on any fabric yet: nest the pieces first"))?,
        };
        let name =
            self.doc.fabric(fabric).ok_or_else(|| CommandError::not_found("fabric", fabric))?.name.clone();
        let laid = self.laid().into_iter().find(|l| l.fabric == fabric).filter(|l| l.placed > 0);
        let laid =
            laid.ok_or_else(|| refused("nothing is laid on that fabric yet: nest the pieces first"))?;
        // On the table the fabric's length goes to the right or up, as the marker is looked at.
        let across = p.marker.across;
        let turn = move |q: Vec2| if across { v2(q.y, -q.x) } else { q };
        let mut sheet = Sheet { title: format!("{} - {name}", self.doc.name), ..Sheet::default() };
        // The bolts one after another, each with its outline.
        let only = a.id("bolt")?;
        let mut from = 0.0;
        for (bolt, length, _) in laid.bolts.iter().filter(|b| b.2 > 0 && only.is_none_or(|o| o == b.0.id)) {
            let up = v2(0.0, from);
            // Doubled, only the half that is seen is drawn.
            let width = if laid.roll.doubled() { bolt.width * 0.5 } else { bolt.width };
            let outline = if bolt.shape.is_empty() {
                vec![v2(0.0, 0.0), v2(width, 0.0), v2(width, *length), v2(0.0, *length)]
            } else {
                bolt.shape.clone()
            };
            sheet.frame(outline.into_iter().map(|q| turn(q + up)).collect(), true);
            // Where it is folded, as far as the fabric goes.
            for fold in self.folds(fabric, bolt.id) {
                let ends = self.across_fabric(&fold, bolt, *length);
                if !ends.is_empty() {
                    sheet.frame(ends.into_iter().map(|q| turn(q + up)).collect(), false);
                }
            }
            for x in p.marker.placed.iter().filter(|x| x.fabric == fabric && x.bolt == bolt.id) {
                let Some(piece) = self.cut_shape(x.pattern, x.size) else { continue };
                let onto = self.onto_fabric(&piece, x);
                sheet.piece(&piece, self.head(&piece, p.size_name(x.size)), &|q| turn(onto(q) + up));
            }
            let end = if bolt.shape.is_empty() { *length } else { bolt.length };
            from += end + 200.0;
        }
        match a.choice("format")?.unwrap_or("svg") {
            "dxf" => text_file(sheet.dxf(false), "dxf"),
            "dwg" => binary_file(&sheet.dwg(), "dwg"),
            "plt" => text_file(sheet.plt(), "plt"),
            "pdf" => self.paper(a, &sheet),
            _ => text_file(sheet.svg(), "svg"),
        }
    }

    // ---- bringing pieces in ------------------------------------------------------------------

    fn import_patterns(&mut self, a: &Args<'_>) -> CommandResult {
        let bytes = session::model_bytes(a)?;
        if bytes.len() > 40_000_000 {
            return Err(refused("the file is larger than 40 MB"));
        }
        // Old drawings are not always UTF-8: what cannot be read is only ever a name.
        let text = String::from_utf8_lossy(&bytes);
        let unit = match a.choice("unit")?.unwrap_or("auto") {
            "mm" => Some(1.0),
            "cm" => Some(10.0),
            "m" => Some(1000.0),
            "in" => Some(25.4),
            _ => None,
        };
        let options = Options { unit, swap: a.flag("swap")?.unwrap_or(false) };
        let name = a.text("name")?.unwrap_or("").to_ascii_lowercase();
        let drawn = bytes.starts_with(b"%PDF")
            || bytes.starts_with(b"%!PS")
            || name.ends_with(".pdf")
            || name.ends_with(".ai");
        let read = if drawn {
            // PDF, and Illustrator files, which are PDF inside (formats/pdfin.rs).
            crate::formats::pdfin::read(&bytes, &options)
        } else if name.ends_with(".svg") || (name.is_empty() && text.contains("<svg")) {
            patternin::svg(&text, &options)
        } else if name.ends_with(".plt") || name.ends_with(".hpgl") || text.trim_start().starts_with("IN;") {
            patternin::plt(&text, &options)
        } else {
            patternin::dxf(&text, &options)
        };
        let read = read.map_err(refused)?;
        if a.flag("replace")?.unwrap_or(false) {
            self.doc.patterns.clear();
            self.doc.drop_dangling_seams();
            self.doc.props.iter_mut().for_each(|p| p.attach = None);
        }
        let notes = !a.flag("without_notes")?.unwrap_or(false);
        // Everything goes to the right of what is on the table, as it lay in the file.
        let all: Vec<Vec2> = read.pieces.iter().flat_map(|f| f.corners.iter().map(|c| c.0)).collect();
        let (lo, hi) = geom::bounds(&all);
        let by = v2(self.next_free_x() - lo.x, -(lo.y + hi.y) * 0.5);
        if by.x + hi.x > limits::COORD || (hi.y - lo.y) * 0.5 > limits::COORD {
            return Err(refused(format!(
                "the drawing is {:.0} x {:.0} mm, larger than the table: say which unit it is drawn in",
                hi.x - lo.x,
                hi.y - lo.y
            )));
        }
        let mut made = Vec::new();
        let mut sizes = 0;
        let mut merged = 0;
        // Blocks with one name and several sizes are one piece, graded.
        let mut groups: Vec<(String, Vec<&Found>)> = Vec::new();
        for f in &read.pieces {
            let same = |g: &&mut (String, Vec<&Found>)| {
                !f.name.is_empty()
                    && !f.size.is_empty()
                    && g.0 == f.name
                    && g.1.iter().all(|x| x.size != f.size && !x.size.is_empty())
            };
            match groups.iter_mut().find(same) {
                Some(g) => g.1.push(f),
                None => groups.push((f.name.clone(), vec![f])),
            }
        }
        let mut made_groups: Vec<(Vec<String>, Id, Vec<Id>)> = Vec::new();
        for (_, run) in &groups {
            let base = run.len() / 2;
            let pattern = self.add_found(run[base], by, notes)?;
            made.push(pattern);
            let matching = run.iter().all(|f| f.corners.len() == run[base].corners.len());
            if run.len() < 2 || !matching || run.len() > MAX_SIZES {
                merged += run.len() - 1;
                continue;
            }
            sizes += run.len();
            let labels: Vec<String> = run.iter().map(|f| f.size.clone()).collect();
            let known = made_groups.iter().position(|g| g.0 == labels);
            let k = known.map_or_else(
                || {
                    self.add_imported_group(&labels, base).map(|g| {
                        made_groups.push(g);
                        made_groups.len() - 1
                    })
                },
                Ok,
            )?;
            let (_, group, ids) = made_groups[k].clone();
            let piece = self.pattern(pattern)?;
            let mut g = Graded { pattern, group, rules: Vec::new(), notches: Vec::new(), stack: None };
            for point in &piece.points {
                // The corner of the file that became this one, and where the other sizes have it.
                let at = piece.to_table(point.p) - by;
                let near = |i: &usize| run[base].corners[*i].0.distance(at);
                let i = (0..run[base].corners.len()).min_by(|p, q| near(p).total_cmp(&near(q))).unwrap_or(0);
                let mut rule = Rule { point: point.id, moves: Vec::new() };
                for (f, s) in run.iter().zip(&ids).enumerate().filter(|(k, _)| *k != base).map(|x| x.1) {
                    rule.set(
                        *s,
                        (f.corners[i].0 - run[base].corners[i].0).rotated(-piece.rotation.to_radians()),
                    );
                }
                g.rules.push(rule);
            }
            self.doc.production.graded.push(g);
        }
        Ok(Json::obj()
            .with("patterns", ids(made))
            .with("sizes", sizes.into())
            .with("leftOut", (read.left_out + merged).into()))
    }

    fn add_imported_group(
        &mut self,
        labels: &[String],
        base: usize,
    ) -> Result<(Vec<String>, Id, Vec<Id>), CommandError> {
        if self.doc.production.groups.len() >= cc_core::production::MAX_GROUPS {
            return Err(refused("the file has more size groups than a garment can hold"));
        }
        let id = self.doc.new_id();
        let sizes: Vec<Size> = labels
            .iter()
            .map(|l| Size { id: self.doc.new_id(), name: cc_core::project::clean_name(l), show: true })
            .collect();
        let made: Vec<Id> = sizes.iter().map(|s| s.id).collect();
        let name = format!("{} {}", self.language.name("Sizes"), self.doc.production.groups.len() + 1);
        self.doc.production.groups.push(SizeGroup {
            id,
            name,
            show: true,
            base: made[base],
            edited: made[base],
            sizes,
        });
        Ok((labels.to_vec(), id, made))
    }

    /// Makes a piece of what was found, with its allowances, notches, grain and notes.
    fn add_found(&mut self, f: &Found, by: Vec2, notes: bool) -> Result<Id, CommandError> {
        let corners = f.corners.iter().map(|(p, c)| (*p + by, c.iter().map(|q| *q + by).collect())).collect();
        let default = self.language.name("Pattern").to_string();
        let name = if f.name.trim().is_empty() { None } else { Some(f.name.as_str()) };
        let made = self.add_path(name, &default, corners, f.bezier).map_err(|e| {
            refused(format!("{}: {}", if f.name.is_empty() { &default } else { &f.name }, e.message))
        })?;
        let id = made.get("pattern").and_then(Json::as_u32).unwrap_or(0);
        let fabric =
            self.doc.fabrics.iter().find(|x| !f.fabric.is_empty() && x.name == f.fabric).map(|x| x.id);
        let mut inner = Vec::new();
        for (line, closed, hole) in &f.inner {
            let corners = patternin::inner_corners(line, *closed);
            if corners.len() < if *closed { 3 } else { 2 } {
                continue;
            }
            let piece = self.pattern(id)?;
            let onto = |q: &Vec2| piece.from_table(*q + by);
            let placed: Vec<(Vec2, Vec<Vec2>)> =
                corners.iter().map(|(p, c)| (onto(p), c.iter().map(onto).collect())).collect();
            let points = placed
                .into_iter()
                .map(|(p, curve)| Point { id: self.doc.new_id(), p, curve, bezier: false })
                .collect();
            let mut l = Inner::new(self.doc.new_id(), points, *closed);
            l.hole = *hole;
            l.make_counter_clockwise();
            inner.push(l);
        }
        let fresh: Vec<Id> = (0..f.notches.len() + f.notes.len()).map(|_| self.doc.new_id()).collect();
        let mut fresh = fresh.into_iter();
        let piece = self.pattern_mut(id)?;
        piece.fabric = fabric.unwrap_or(piece.fabric);
        piece.cutting.count = f.count;
        piece.inner = inner;
        let edges: Vec<Vec<Vec2>> = (0..piece.points.len()).map(|i| piece.edge_polyline(i)).collect();
        if !f.cut.is_empty() {
            let cut: Vec<Vec2> = f.cut.iter().map(|&p| piece.from_table(p + by)).collect();
            for (i, edge) in edges.iter().enumerate() {
                // As wide as the cutting line is far from the middle of the edge, if it is so all along.
                let far: Vec<f32> = [0.3, 0.5, 0.7]
                    .iter()
                    .map(|&t| geom::distance_to_polygon(geom::point_at(edge, t), &cut))
                    .collect();
                let (low, high) =
                    (far.iter().copied().fold(f32::MAX, f32::min), far.iter().copied().fold(0.0, f32::max));
                if high - low < 1.0 && (0.1..=200.0).contains(&far[1]) {
                    piece.cutting.allowances.push(Allowance {
                        point: piece.points[i].id,
                        width: (far[1] * 10.0).round() / 10.0,
                        corner: AllowanceCorner::Extension,
                    });
                }
            }
        }
        for &p in &f.notches {
            let at = piece.from_table(p + by);
            let near = edges.iter().enumerate().map(|(i, e)| (i, geom::distance_to_polyline(at, e)));
            let Some((i, (d, t))) = near.min_by(|a, b| a.1 .0.total_cmp(&b.1 .0)) else { continue };
            // One on the cutting line is the same notch again.
            let again = piece
                .cutting
                .notches
                .iter()
                .any(|n| n.point == piece.points[i].id && (n.at - t).abs() < 1e-3);
            if d > 1.0 || again {
                continue;
            }
            let Some(id) = fresh.next() else { break };
            piece.cutting.notches.push(Notch::new(id, piece.points[i].id, t, NotchShape::Slit, 5.0));
        }
        if let Some((a, b)) = f.grain {
            let d = b - a;
            let angle = (-d.x).atan2(d.y).to_degrees();
            // To a hundredth of a degree: a drawing's rounding is not a lean.
            piece.cutting.grain = (angle * 100.0).round() / 100.0;
        }
        if notes {
            for (at, text) in &f.notes {
                let Some(id) = fresh.next() else { break };
                let at = piece.from_table(*at + by);
                piece.cutting.notes.push(Note { id, text: text.chars().take(500).collect(), at, angle: 0.0 });
            }
        }
        self.check_pattern(id)?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, text, Bench};
    use super::*;

    /// A skirt panel with a curved hem, allowances, a notch, its grain and a note, in three sizes.
    fn panel() -> (Bench, Id) {
        let mut b = Bench::new();
        let (p, pt) = b.piece(300.0, 400.0);
        b.run("edge.set-curve", &format!(r#"{{"pattern":{p},"point":{},"through":[[0,-230]]}}"#, pt[0]));
        b.run("edge.set-allowance", &format!(r#"{{"pattern":{p},"width":12}}"#));
        b.run("notch.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.25}}"#, pt[1]));
        b.run("note.add", &format!(r#"{{"pattern":{p},"text":"Cut on fold","x":20,"y":60}}"#));
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"grain":45,"count":2}}"#));
        b.run("pattern.rename", &format!(r#"{{"pattern":{p},"name":"Panel"}}"#));
        b.run("size-group.add", &format!(r#"{{"sizes":"S,M,L","base":"M","patterns":[{p}]}}"#));
        b.run("grade.set-steps", &format!(r#"{{"pattern":{p},"points":[{},{}],"x":20}}"#, pt[1], pt[2]));
        (b, p)
    }

    fn import(b: &mut Bench, name: &str, text: &str, more: &str) -> Json {
        let data = cc_core::base64::encode(text.as_bytes());
        b.run("import.patterns", &format!(r#"{{"name":"{name}","data":"{data}"{more}}}"#))
    }

    #[test]
    fn pieces_go_out_as_blocks_and_come_back_with_their_marks_and_sizes() {
        let (mut b, p) = panel();
        let out = b.run("export.dxf", r#"{"style":"blocks","sizes":"all"}"#);
        assert_eq!(text(&out, "text").matches("\nENDBLK\n").count(), 3);
        let mut other = Bench::new();
        let made = import(&mut other, "panel.dxf", text(&out, "text"), "");
        assert_eq!(
            (made.get("patterns").and_then(Json::as_array).unwrap().len(), num(&made, "sizes")),
            (1, 3.0)
        );
        let (was, now) = (b.pattern(p).clone(), other.doc().patterns[0].clone());
        assert_eq!((now.name.as_str(), now.cutting.count, now.cutting.grain), ("Panel", 2, 45.0));
        assert_eq!(now.points.len(), 4);
        assert!((now.area() - was.area()).abs() < 5.0, "{} {}", now.area(), was.area());
        assert_eq!(now.cutting.allowances.iter().map(|w| w.width).collect::<Vec<_>>(), [12.0; 4]);
        assert_eq!(now.cutting.notches.len(), 1);
        let notch = |q: &Pattern| {
            let n = &q.cutting.notches[0];
            geom::point_at(&q.edge_polyline(q.point_index(n.point).unwrap()), n.at)
        };
        let middle = |q: &Pattern| (q.bounds().0 + q.bounds().1) * 0.5;
        assert!(((notch(&now) - middle(&now)) - (notch(&was) - middle(&was))).length() < 0.3);
        assert!(now.cutting.notes.iter().any(|n| n.text == "Cut on fold"));
        let width = |b: &Bench, size: usize| {
            let s = b.doc().production.groups[0].sizes[size].id;
            let (lo, hi) = b.doc().in_sizes(&[s]).patterns[0].bounds();
            hi.x - lo.x
        };
        for size in 0..3 {
            assert!((width(&other, size) - width(&b, size)).abs() < 0.05);
        }
        assert_eq!(other.doc().production.groups[0].sizes[1].name, "M");
        // Cutting and sewing lines the other way round, and without notes.
        let swapped = import(
            &mut other,
            "panel.dxf",
            text(&out, "text"),
            r#","swap":true,"without_notes":true,"replace":true"#,
        );
        assert_eq!(other.doc().patterns.len(), 1);
        assert!(num(&swapped, "leftOut") >= 1.0);
        assert!(other.doc().patterns[0].cutting.notes.is_empty());
    }

    #[test]
    fn plain_drawings_come_back_too() {
        let (mut b, p) = panel();
        let area = b.pattern(p).area();
        let cut = geom::signed_area(&b.pattern(p).cut_line());
        for (format, want, close) in [("dxf", area, 5.0), ("svg", area, 5.0), ("plt", cut, 40.0)] {
            let out = match format {
                "svg" => {
                    // The marker's drawing has the same layers as the patterns'.
                    b.run("marker.settings", r#"{"ways":"1-way","across":false}"#);
                    b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"grain":0,"count":1}}"#));
                    b.run("marker.nest", "{}");
                    b.run("export.marker", r#"{"format":"svg"}"#)
                }
                _ => b.run(&format!("export.{format}"), "{}"),
            };
            let mut other = Bench::new();
            let made = import(&mut other, &format!("a.{format}"), text(&out, "text"), "");
            assert_eq!(made.get("patterns").and_then(Json::as_array).unwrap().len(), 1, "{format}");
            let now = other.doc().patterns[0].area();
            assert!((now - want).abs() < close, "{format}: {now}, not {want}");
        }
        let (layers, dxf) =
            (["CUT", "SEW", "NOTCH", "GRAIN", "SIZES"], b.run("export.dxf", r#"{"sizes":"nested"}"#));
        for layer in layers {
            assert!(text(&dxf, "text").contains(&format!("  8\n{layer}\n")), "{layer}");
        }
        let before = b.doc().clone();
        let bad = cc_core::base64::encode(b"nothing to see");
        b.fails("import.patterns", &format!(r#"{{"name":"a.dxf","data":"{bad}"}}"#));
        b.fails("import.patterns", r#"{"name":"a.dxf","data":"***"}"#);
        assert_eq!(b.doc(), &before);
    }

    #[test]
    fn lines_inside_and_holes_go_out_and_come_back() {
        let mut b = Bench::new();
        let (p, _) = b.piece(300.0, 400.0);
        let add = |b: &mut Bench, points: &str, more: &str| {
            id(&b.run("line.add", &format!(r#"{{"pattern":{p},"points":{points}{more}}}"#)), "line")
        };
        add(&mut b, "[[-100,0],[0,20],[0,100]]", "");
        let hole = add(&mut b, "[[40,40],[80,40],[80,90],[40,90]]", r#","closed":true"#);
        b.run("line.update", &format!(r#"{{"line":{hole},"hole":true}}"#));
        let guide = add(&mut b, "[[-100,-50],[100,-50]]", "");
        b.run("line.update", &format!(r#"{{"line":{guide},"guide":true}}"#));
        for style in ["plain", "blocks"] {
            let out = b.run("export.dxf", &format!(r#"{{"style":"{style}"}}"#));
            let mut other = Bench::new();
            import(&mut other, "a.dxf", text(&out, "text"), "");
            let inner = &other.doc().patterns[0].inner;
            // A guide is not drawn for anybody else.
            assert_eq!(inner.len(), 2, "{style}");
            let cut = inner.iter().find(|l| l.hole).unwrap();
            assert!((geom::signed_area(&cut.polyline()).abs() - 2000.0).abs() < 0.5, "{style}");
            let line = inner.iter().find(|l| !l.hole).unwrap();
            assert_eq!((line.closed, line.points.len()), (false, 3), "{style}");
            assert!((geom::polyline_length(&line.polyline()) - (100f32.hypot(20.0) + 80.0)).abs() < 0.05);
        }
        let dashed = pages(&b.run("export.pdf", r#"{"paper":"a2"}"#)).0;
        assert!(dashed[0].contains("[2 1.5] 0 d") && dashed[0].matches(" l S").count() >= 3);
    }

    /// What the pages of a PDF of ours say, unpacked.
    fn pages(out: &Json) -> (Vec<String>, String) {
        let bytes = cc_core::base64::decode(text(out, "data")).unwrap();
        let raw: String = bytes.iter().map(|&b| b as char).collect();
        let mut list = Vec::new();
        let mut rest = raw.as_str();
        while let Some(i) = rest.find("stream\n") {
            let end = rest.find("\nendstream").unwrap();
            let packed: Vec<u8> = rest[i + 7..end].chars().map(|c| c as u8).collect();
            list.push(String::from_utf8_lossy(&crate::png::tests::inflate_fixed(&packed)).to_string());
            rest = &rest[end + 10..];
        }
        (list, raw)
    }

    #[test]
    fn paper_is_true_to_size_and_tiled() {
        let mut b = Bench::new();
        let (p, _) = b.piece(300.0, 400.0);
        let out = b.run("export.pdf", r#"{"paper":"a4"}"#);
        // 304 x 404 mm on pages that take 186 x 273: two by two.
        assert_eq!((num(&out, "columns"), num(&out, "rows"), num(&out, "pages")), (2.0, 2.0, 4.0));
        let (list, raw) = pages(&out);
        assert_eq!(list.len(), 4);
        // A page of A4 is 595.276 x 841.890 points, and a millimetre 2.834646 of them.
        assert!(
            raw.contains("/MediaBox [0 0 595.276 841.890]")
                && list[0].starts_with("2.834646 0 0 2.834646 0 0 cm")
        );
        // The whole outline is on each page, cut by its frame: its corners are 300 and 400 apart.
        let line = list[0].lines().find(|l| l.ends_with("l s")).unwrap();
        let n: Vec<f32> = line.split(' ').filter_map(|w| w.parse().ok()).collect();
        assert_eq!((n[2] - n[0], n[5] - n[3]), (300.0, 400.0));
        // Every object is where the table at the end says.
        let table = raw.rfind("xref\n").unwrap();
        assert!(raw.contains(&format!("startxref\n{table}\n")) || raw[..table].len() == table);
        for (i, entry) in raw[table..].lines().skip(3).take_while(|l| l.ends_with(" n ")).enumerate() {
            let at: usize = entry[..10].parse().unwrap();
            assert!(raw
                .chars()
                .skip(at)
                .take(12)
                .collect::<String>()
                .starts_with(&format!("{} 0 obj", i + 1)));
        }
        let one = b.run("export.pdf", r#"{"paper":"a2","landscape":true}"#);
        assert_eq!(num(&one, "pages"), 2.0);
        assert_eq!(num(&b.run("export.pdf", r#"{"paper":"a1"}"#), "pages"), 1.0);
        assert_eq!(num(&b.run("export.pdf", r#"{"paper":"a4","scale":0.5}"#), "pages"), 1.0);
        let roll = b.run("export.pdf", r#"{"paper":"roll"}"#);
        let width = (304.0 + 24.0) * 72.0 / 25.4;
        assert!(
            pages(&roll).1.contains(&format!("/MediaBox [0 0 {width:.3} ")),
            "{}",
            &pages(&roll).1[..700]
        );
        // Empty pages are left out: two pieces far apart.
        b.run("pattern.duplicate", &format!(r#"{{"pattern":{p}}}"#));
        let copy = b.doc().patterns[1].id;
        b.run("pattern.move", &format!(r#"{{"pattern":{copy},"dx":2000}}"#));
        let far = b.run("export.pdf", "{}");
        assert!(num(&far, "pages") < num(&far, "columns") * num(&far, "rows") * 0.5);
        // A page wholly inside a piece is kept: it is part of the piece.
        b.run("project.new", "{}");
        b.piece(700.0, 1000.0);
        let inside = b.run("export.pdf", "{}");
        assert_eq!(num(&inside, "pages"), num(&inside, "columns") * num(&inside, "rows"));
        assert!(num(&inside, "pages") >= 16.0);
        b.run("project.new", "{}");
        b.fails("export.pdf", "{}");
        b.fails("export.marker", r#"{"format":"pdf"}"#);
    }

    #[test]
    fn a_marker_goes_to_paper_and_to_the_plotter_at_its_size() {
        let (mut b, _) = panel();
        b.run("marker.nest", "{}");
        let fabric = b.doc().fabrics[0].id;
        let length = {
            let r = b.run("marker.report", "{}");
            num(&r.get("fabrics").and_then(Json::as_array).unwrap()[0], "length")
        };
        let svg = b.run("export.marker", &format!(r#"{{"fabric":{fabric}}}"#));
        // The length goes to the right: that is how wide the drawing is, with its margins.
        assert!(
            text(&svg, "text").contains(&format!("width=\"{:.2}mm\" height=\"1420.00mm\"", length + 20.0))
        );
        assert_eq!(text(&svg, "text").matches("<polygon").count(), 1 + 2 * 2);
        let plt = b.run("export.marker", r#"{"format":"plt"}"#);
        let last: i64 = (length * 40.0).round() as i64;
        assert!(text(&plt, "text").contains(&format!("{last},")), "{last}");
        assert!(num(&b.run("export.marker", r#"{"format":"pdf","paper":"a0"}"#), "pages") >= 2.0);
        assert!(text(&b.run("export.marker", r#"{"format":"dxf"}"#), "text").contains("FABRIC"));
        let _ = id(&b.run("fabric.add", "{}"), "fabric");
        let empty = b.doc().fabrics[1].id;
        b.fails("export.marker", &format!(r#"{{"fabric":{empty}}}"#));
    }
}
