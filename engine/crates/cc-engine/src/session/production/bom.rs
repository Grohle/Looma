//! The bill of materials: what one garment takes of each thing, and what it costs.

use super::{csv, ok, text_file, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{Id, Role};
use cc_core::json::Json;
use cc_core::production::{Cost, Unit};
use cc_core::project::color_to_hex;
use cc_core::trims::{Part, Run, StyleKind};

pub const UNITS: &[&str] = Unit::KEYS;

/// A line of the bill.
struct Line {
    section: &'static str,
    item: Id,
    name: String,
    note: String,
    color: Option<[f32; 3]>,
    unit: Unit,
    price: f32,
    /// In that unit.
    each: f32,
    total: f32,
    /// Square metres of the pieces of one garment, for a fabric.
    area: f32,
    /// Whether the amount comes from a marker with every piece on it.
    nested: bool,
}

impl Session {
    pub(super) fn edit_bom(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "bom.set-cost" => self.bom_set_cost(a),
            _ => return None,
        })
    }

    pub(super) fn query_bom(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "bom.report" => self.bom_report(a),
            "export.bom" => self.bom_csv(a),
            _ => return None,
        })
    }

    fn bom_set_cost(&mut self, a: &Args<'_>) -> CommandResult {
        let item = a.need_id("item")?;
        let doc = &self.doc;
        let known = doc.fabric(item).is_some()
            || doc.prop(item).is_some()
            || doc.elastics.iter().any(|e| e.id == item)
            || self.trim_lines(None).iter().any(|l| l.item == item);
        if !known {
            return Err(CommandError::not_found("material", item));
        }
        let now = doc.production.costs.iter().find(|c| c.item == item).copied();
        let trim = self.trim_lines(None).into_iter().find(|l| l.item == item);
        let otherwise = match trim {
            Some(l) => l.unit,
            None if doc.prop(item).is_some() => Unit::Piece,
            None => Unit::Metre,
        };
        let mut cost = now.unwrap_or(Cost { item, unit: otherwise, price: 0.0 });
        cost.unit = a.choice("unit")?.and_then(Unit::from_key).unwrap_or(cost.unit);
        cost.price = a.number("price", 0.0, 1.0e7)?.unwrap_or(cost.price);
        if doc.fabric(item).is_some() && cost.unit == Unit::Piece {
            return Err(CommandError::bad(
                "a fabric is bought by the metre, by the square metre or by weight",
            ));
        }
        if doc.fabric(item).is_none() && matches!(cost.unit, Unit::SquareMetre | Unit::Kilogram) {
            return Err(CommandError::bad("that is bought by the piece or by the metre"));
        }
        self.doc.production.costs.retain(|c| c.item != item);
        self.doc.production.costs.push(cost);
        ok()
    }

    /// The colours a colourway gives to things; those they have when none is named.
    fn colors_of(&self, a: &Args<'_>) -> Result<Option<cc_core::production::Colorway>, CommandError> {
        let Some(id) = a.id("colorway")? else { return Ok(None) };
        let found = self.doc.production.colorways.iter().find(|c| c.id == id);
        found.cloned().map(Some).ok_or_else(|| CommandError::not_found("colourway", id))
    }

    fn bom_lines(&self, colors: Option<&cc_core::production::Colorway>) -> Vec<Line> {
        let doc = &self.doc;
        let garments = self.garments() as f32;
        let color = |item: Id, now: [f32; 3]| {
            Some(colors.and_then(|c| c.looks.iter().find(|l| l.item == item)).map_or(now, |l| l.color))
        };
        let cost = |item: Id, unit: Unit| {
            let found = doc.production.costs.iter().find(|c| c.item == item);
            found.copied().unwrap_or(Cost { item, unit, price: 0.0 })
        };
        let mut out = Vec::new();
        for laid in self.laid().into_iter().filter(|l| l.wanted > 0) {
            let Some(f) = doc.fabric(laid.fabric) else { continue };
            let pieces = doc.patterns.iter().filter(|p| p.fabric == f.id && p.cutting.role != Role::Template);
            let area: f32 = pieces
                .map(|p| {
                    // A half that is cut on the fold is twice itself.
                    let half = doc.production.piece(p.id).on_fold == cc_core::production::OnFold::Edge;
                    let times = p.cutting.count * if half { 2 } else { 1 };
                    cc_core::geom::signed_area(&p.cut_line()).abs() * times as f32
                })
                .sum::<f32>()
                * 1.0e-6;
            let nested = laid.placed == laid.wanted;
            let width = laid.roll.width * 0.001;
            // Without a marker, the pieces alone: less than anybody can cut them from.
            let metres = if nested { laid.length * 0.001 } else { area * garments / width };
            let cost = cost(f.id, Unit::Metre);
            let total = match cost.unit {
                Unit::SquareMetre => metres * width,
                Unit::Kilogram => metres * width * f.weight * 0.001,
                _ => metres,
            };
            out.push(Line {
                section: "fabric",
                item: f.id,
                name: f.name.clone(),
                note: format!("{:.0} mm, {:.0} g/m2", laid.roll.width, f.weight),
                color: color(f.id, f.color),
                unit: cost.unit,
                price: cost.price,
                each: total / garments,
                total,
                area,
                nested,
            });
        }
        for p in &doc.props {
            let cost = cost(p.id, Unit::Piece);
            out.push(Line {
                section: "object",
                item: p.id,
                name: p.name.clone(),
                note: String::new(),
                color: color(p.id, p.color),
                unit: cost.unit,
                price: cost.price,
                each: 1.0,
                total: garments,
                area: 0.0,
                nested: true,
            });
        }
        for e in &doc.elastics {
            let edge = doc.edge_length(e.edge).unwrap_or(0.0);
            let cost = cost(e.id, Unit::Metre);
            // Cut to the length it has once it is at rest, as many times as the piece is cut.
            let piece = doc.pattern(e.edge.pattern);
            let count = piece.map_or(1.0, |p| p.cutting.count as f32);
            let each = if cost.unit == Unit::Piece { count } else { edge * e.ratio * 0.001 * count };
            out.push(Line {
                section: "elastic",
                item: e.id,
                name: piece.map_or(String::new(), |p| p.name.clone()),
                note: format!("{:.0} %", e.ratio * 100.0),
                color: None,
                unit: cost.unit,
                price: cost.price,
                each,
                total: each * garments,
                area: 0.0,
                nested: true,
            });
        }
        out.extend(self.trim_lines(colors));
        out
    }

    /// The trims: buttons, snaps and zippers by the piece, stitching, piping and binding by the metre, as
    /// many times as the pieces they are on are cut. Buttonholes are only worked, not bought.
    fn trim_lines(&self, colors: Option<&cc_core::production::Colorway>) -> Vec<Line> {
        let doc = &self.doc;
        let trims = &doc.trims;
        let garments = self.garments() as f32;
        let cut = |id: Id| doc.pattern(id).map_or(1.0, |p| p.cutting.count as f32);
        let metres = |r: &Run| doc.pattern(r.pattern).map_or(0.0, |p| r.length(p) * 0.001) * cut(r.pattern);
        let mut out = Vec::new();
        let mut add =
            |section: &'static str, item: Id, name: &str, note: String, color, unit: Unit, each: f32| {
                let cost = doc.production.costs.iter().find(|c| c.item == item).copied();
                let cost = cost.unwrap_or(Cost { item, unit, price: 0.0 });
                let look = colors.and_then(|c| c.looks.iter().find(|l| l.item == item));
                out.push(Line {
                    section,
                    item,
                    name: name.to_string(),
                    note,
                    color: Some(look.map_or(color, |l| l.color)),
                    unit: cost.unit,
                    price: cost.price,
                    each,
                    total: each * garments,
                    area: 0.0,
                    nested: true,
                });
            };
        for s in trims.style_items() {
            let worn = |part: Part| -> f32 {
                let all = trims.fasteners.iter().filter(|f| f.part == part && f.style == s.style);
                all.map(|f| cut(f.pattern)).sum()
            };
            let zips = || trims.zippers.iter().filter(|z| z.style == s.style);
            // Bought another way than it is usually: the metres of a zipper, or the pieces (one to each
            // stretch) of what is bought by the metre.
            let by = doc.production.costs.iter().find(|c| c.item == s.item).map(|c| c.unit);
            let (section, unit, each, note) = match s.kind {
                StyleKind::Button => {
                    let width = trims.button_style(s.style).width;
                    ("button", Unit::Piece, worn(Part::Button), format!("{width:.1} mm"))
                }
                StyleKind::Snap => {
                    let sets = worn(Part::Stud).max(worn(Part::Socket));
                    ("snap", Unit::Piece, sets, format!("{:.1} mm", trims.snap_style(s.style).width))
                }
                StyleKind::Zip => {
                    let length: f32 = zips().map(|z| metres(&z.a)).sum();
                    let count: f32 = zips().map(|z| cut(z.a.pattern)).sum();
                    let each = if by == Some(Unit::Metre) { length } else { count };
                    ("zipper", Unit::Piece, each, format!("{:.0} mm", length * 1000.0))
                }
                StyleKind::Stitch => {
                    let style = trims.stitch_style(s.style);
                    let rows = style.rows as f32;
                    let on = trims.stitches.iter().filter(|x| x.style == s.style).map(|x| &x.run);
                    let on: Vec<&Run> = on.collect();
                    let held = trims.bindings.iter().filter(|b| b.stitch == Some(s.style)).map(|b| &b.run);
                    let length =
                        on.iter().map(|r| metres(r) * rows).sum::<f32>() + held.map(metres).sum::<f32>();
                    let each = if by == Some(Unit::Piece) { on.len() as f32 } else { length };
                    ("topstitch", Unit::Metre, each, format!("{:.2} mm", style.thread))
                }
                // Puckering is a look of the cloth: nothing is bought for it.
                StyleKind::Hole | StyleKind::Pucker => continue,
            };
            let number = if s.number.is_empty() { note } else { format!("{}, {note}", s.number) };
            add(section, s.item, &s.name, number, s.color, unit, each);
        }
        let of = |id: Id| doc.fabric(id).map_or([0.8; 3], |f| f.color);
        let pieces = |item: Id, r: &Run| {
            let by = doc.production.costs.iter().find(|c| c.item == item).map(|c| c.unit);
            if by == Some(Unit::Piece) {
                cut(r.pattern)
            } else {
                metres(r)
            }
        };
        let strips =
            trims.pipings.iter().map(|p| ("piping", p.id, &p.name, &p.item[..], p.width, p.fabric, &p.run));
        let bound = trims.bindings.iter().map(|b| ("binding", b.id, &b.name, "", b.width, b.fabric, &b.run));
        for (section, id, name, number, width, fabric, run) in strips.chain(bound) {
            let mut note = format!("{width:.1} mm, {}", doc.fabric(fabric).map_or("", |f| &f.name));
            if !number.is_empty() {
                note = format!("{number}, {note}");
            }
            let look = colors.and_then(|c| c.looks.iter().find(|l| l.item == fabric));
            add(section, id, name, note, look.map_or(of(fabric), |l| l.color), Unit::Metre, pieces(id, run));
        }
        out
    }

    /// Millimetres of seam in a garment.
    fn sewn_length(&self) -> f32 {
        self.doc
            .seams
            .iter()
            .filter(|s| s.active)
            .map(|s| self.doc.seam_lengths(s))
            .map(|(a, b)| a.max(b))
            .sum()
    }

    fn bom_report(&mut self, a: &Args<'_>) -> CommandResult {
        let colors = self.colors_of(a)?;
        let lines = self.bom_lines(colors.as_ref());
        let each: f32 = lines.iter().map(|l| l.each * l.price).sum();
        let total: f32 = lines.iter().map(|l| l.total * l.price).sum();
        let rows = lines
            .iter()
            .map(|l| {
                Json::obj()
                    .with("section", Json::str(l.section))
                    .with("item", l.item.into())
                    .with("name", Json::str(&l.name))
                    .with("note", Json::str(&l.note))
                    .with("color", l.color.map_or(Json::Null, |c| Json::str(color_to_hex(c))))
                    .with("unit", Json::str(l.unit.key()))
                    .with("price", l.price.into())
                    .with("each", l.each.into())
                    .with("total", l.total.into())
                    .with("costEach", (l.each * l.price).into())
                    .with("costTotal", (l.total * l.price).into())
                    .with("area", l.area.into())
                    .with("nested", l.nested.into())
            })
            .collect();
        Ok(Json::obj()
            .with("rows", Json::Arr(rows))
            .with("garments", self.garments().into())
            .with("costEach", each.into())
            .with("costTotal", total.into())
            .with("seams", self.sewn_length().into()))
    }

    fn bom_csv(&mut self, a: &Args<'_>) -> CommandResult {
        let colors = self.colors_of(a)?;
        let mut out = "section,name,details,color,unit,per_garment,total,unit_cost,cost_per_garment,total_cost,pieces_m2,from_marker\r\n".to_string();
        for l in self.bom_lines(colors.as_ref()) {
            out.push_str(&format!(
                "{},{},{},{},{},{:.3},{:.3},{:.2},{:.2},{:.2},{:.4},{}\r\n",
                l.section,
                csv(&l.name),
                csv(&l.note),
                l.color.map_or(String::new(), color_to_hex),
                l.unit.key(),
                l.each,
                l.total,
                l.price,
                l.each * l.price,
                l.total * l.price,
                l.area,
                if l.nested { "yes" } else { "no" }
            ));
        }
        text_file(out, "csv")
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{id, num, text, Bench};
    use super::*;

    #[test]
    fn fabric_comes_from_the_marker_and_is_paid_by_its_unit() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(500.0, 1000.0);
        let fabric = b.doc().fabrics[0].id;
        b.run("fabric.set-roll", &format!(r#"{{"fabric":{fabric},"width":1005}}"#));
        b.run("fabric.update", &format!(r#"{{"fabric":{fabric},"weight":200,"name":"=Cloth"}}"#));
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"count":2}}"#));
        let row = |b: &mut Bench, i: usize| {
            b.run("bom.report", "{}").get("rows").and_then(Json::as_array).unwrap()[i].clone()
        };
        // Before it is nested, only what the pieces themselves are.
        assert_eq!(row(&mut b, 0).get("nested"), Some(&Json::Bool(false)));
        assert!((num(&row(&mut b, 0), "each") - 1.0 / 1.005).abs() < 1e-4);
        b.run("marker.nest", "{}");
        b.run("bom.set-cost", &format!(r#"{{"item":{fabric},"price":8}}"#));
        let r = row(&mut b, 0);
        assert!((1.0..1.01).contains(&num(&r, "each")) && (num(&r, "area") - 1.0).abs() < 1e-5);
        assert!((num(&r, "costEach") - 8.0 * num(&r, "each")).abs() < 1e-3);
        b.run("bom.set-cost", &format!(r#"{{"item":{fabric},"unit":"kg"}}"#));
        assert!((num(&row(&mut b, 0), "each") - 1.005 * 0.2).abs() < 0.003);
        b.fails("bom.set-cost", &format!(r#"{{"item":{fabric},"unit":"piece"}}"#));
        b.fails("bom.set-cost", r#"{"item":9999,"price":1}"#);
        // An elastic is as long as the edge it draws in is meant to be, on both pieces.
        b.run("elastic.set", &format!(r#"{{"pattern":{p},"point":{},"ratio":0.7}}"#, pt[0]));
        let elastic = b.doc().elastics[0].id;
        b.run("bom.set-cost", &format!(r#"{{"item":{elastic},"price":2}}"#));
        assert!((num(&row(&mut b, 1), "each") - 0.7).abs() < 1e-5);
        let report = b.run("bom.report", "{}");
        assert!((num(&report, "costEach") - (num(&row(&mut b, 0), "costEach") + 1.4)).abs() < 1e-4);
        let out = b.run("export.bom", "{}");
        assert!(text(&out, "text").contains("fabric,\"'=Cloth\",\"1005 mm, 200 g/m2\",#"));
        // The colours are those of the colourway asked for.
        let way = id(&b.run("colorway.add", "{}"), "colorway");
        b.run("fabric.update", &format!(r##"{{"fabric":{fabric},"color":"#ff0000"}}"##));
        let first = b.doc().production.colorways[0].id;
        let color = |b: &mut Bench, c: u32| {
            let r = b.run("bom.report", &format!(r#"{{"colorway":{c}}}"#));
            text(&r.get("rows").and_then(Json::as_array).unwrap()[0], "color").to_string()
        };
        assert!(color(&mut b, way) == "#ff0000" && color(&mut b, first) != "#ff0000");
        b.run("elastic.delete", &format!(r#"{{"elastic":{elastic}}}"#));
        assert_eq!(b.doc().production.costs.len(), 1);
    }

    #[test]
    fn trims_are_counted_paid_for_and_have_their_colourways() {
        let mut b = Bench::new();
        let (p, pt) = b.piece(500.0, 1000.0);
        b.run("pattern.set-cutting", &format!(r#"{{"pattern":{p},"count":2}}"#));
        b.run("fastener.add-row", &format!(r#"{{"pattern":{p},"point":{},"count":5}}"#, pt[1]));
        b.run("buttonhole.add", &format!(r#"{{"pattern":{p}}}"#));
        b.run("topstitch-style.update", r#"{"rows":2}"#);
        b.run("topstitch.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, pt[0]));
        let cord = id(&b.run("piping.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, pt[2])), "piping");
        let edges = format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{p},"point_b":{}}}"#, pt[1], pt[3]);
        b.run("zipper.add", &edges);
        let rows = |b: &mut Bench| -> Vec<Json> {
            let r = b.run("bom.report", "{}");
            r.get("rows").and_then(Json::as_array).unwrap().to_vec()
        };
        let row = |b: &mut Bench, section: &str| -> Json {
            rows(b)
                .into_iter()
                .find(|r| text(r, "section") == section)
                .unwrap_or_else(|| panic!("no {section}"))
        };
        // Ten buttons, two rows of half a metre on two pieces, a metre of piping, two zippers.
        assert_eq!(num(&row(&mut b, "button"), "each"), 10.0);
        assert!((num(&row(&mut b, "topstitch"), "each") - 2.0).abs() < 1e-4);
        assert!((num(&row(&mut b, "piping"), "each") - 1.0).abs() < 1e-4);
        assert_eq!(num(&row(&mut b, "zipper"), "each"), 2.0);
        assert!(rows(&mut b).iter().all(|r| text(r, "section") != "buttonhole"));
        let button = id(&row(&mut b, "button"), "item");
        let zip = id(&row(&mut b, "zipper"), "item");
        b.run("bom.set-cost", &format!(r#"{{"item":{button},"price":0.2}}"#));
        b.run("bom.set-cost", &format!(r#"{{"item":{zip},"unit":"m","price":3}}"#));
        b.run("bom.set-cost", &format!(r#"{{"item":{cord},"price":1.5}}"#));
        b.fails("bom.set-cost", &format!(r#"{{"item":{button},"unit":"kg"}}"#));
        assert!((num(&row(&mut b, "button"), "costEach") - 2.0).abs() < 1e-4);
        assert!((num(&row(&mut b, "zipper"), "each") - 2.0).abs() < 1e-4, "two of a metre");
        assert!((num(&b.run("bom.report", "{}"), "costEach") - (2.0 + 6.0 + 1.5)).abs() < 1e-3);
        // Each colourway has its own buttons once they are not linked; the thread goes with them.
        b.run("button-style.update", r##"{"color":"#111111","thread_color":"#222222"}"##);
        let two = id(&b.run("colorway.add", "{}"), "colorway");
        let one = b.doc().production.colorways[0].id;
        b.run("colorway.link", &format!(r#"{{"item":{button},"linked":false}}"#));
        b.run("button-style.update", r##"{"color":"#aa0000","thread_color":"#bb0000"}"##);
        b.run("colorway.switch", &format!(r#"{{"colorway":{one}}}"#));
        let style = b.doc().trims.button_style(0).clone();
        assert_eq!(
            (color_to_hex(style.color), color_to_hex(style.thread_color.unwrap())),
            ("#111111".into(), "#222222".into())
        );
        b.run("colorway.set-look", &format!(r##"{{"colorway":{two},"item":{button},"color":"#00aa00"}}"##));
        b.run("colorway.switch", &format!(r#"{{"colorway":{two}}}"#));
        let style = b.doc().trims.button_style(0).clone();
        assert_eq!(
            (color_to_hex(style.color), color_to_hex(style.thread_color.unwrap())),
            ("#00aa00".into(), "#bb0000".into())
        );
        // What is taken off the garment is no longer paid for.
        let all: Vec<String> = b.doc().trims.fasteners.iter().map(|f| f.id.to_string()).collect();
        b.run("fastener.delete", &format!(r#"{{"fasteners":[{}]}}"#, all.join(",")));
        b.run("piping.delete", &format!(r#"{{"piping":{cord}}}"#));
        assert_eq!(b.doc().production.costs.len(), 1);
        assert!(b.doc().production.colorways.iter().all(|c| c.looks.iter().all(|l| l.item != button)));
    }
}
