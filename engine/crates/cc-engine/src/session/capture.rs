//! Snapshots of the pattern table and of the fitting room, plotter output, films of a turn, and
//! avatar files. A snapshot at 1:1 is drawn here from the same strokes the paper exports use; a
//! film is made of pictures the room draws.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::render;
use crate::sheet::{Mark, Sheet};
use crate::video::Video;
use crate::{pdf, png};
use cc_core::base64;
use cc_core::doc::Document;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::project;

/// The most pixels a snapshot may have.
const MAX_PIXELS: u64 = 40_000_000;
/// The white kept round the pieces on a page, in millimetres.
const MARGIN: f32 = 8.0;
/// The most pictures a film may have in one command, so that it does not run for hours.
const MAX_FRAMES: i64 = 900;

fn refused(message: impl Into<String>) -> CommandError {
    CommandError::refused(message)
}

fn binary(bytes: &[u8], extension: &str) -> CommandResult {
    Ok(Json::obj().with("data", Json::str(base64::encode(bytes))).with("extension", Json::str(extension)))
}

fn text(text: String, extension: &str) -> CommandResult {
    Ok(Json::obj().with("text", Json::str(text)).with("extension", Json::str(extension)))
}

/// Which kinds of line the person asked for.
fn wanted(lines: &str) -> &'static [Mark] {
    match lines {
        "cut" => &[Mark::Cut, Mark::Notch, Mark::Grain],
        "sew" => &[Mark::Sew],
        "inner" => &[Mark::Inner],
        "sizes" => &[Mark::Size],
        _ => &Mark::ALL,
    }
}

fn keep_lines(sheet: &mut Sheet, lines: &str) {
    let keep = wanted(lines);
    sheet.strokes.retain(|s| keep.contains(&s.mark));
}

/// One stroke as dashes, in millimetres along the line.
fn dashes(line: &[Vec2], pattern: &[f32], closed: bool) -> Vec<(Vec2, Vec2)> {
    if pattern.is_empty() {
        return line.windows(2).map(|w| (w[0], w[1])).collect();
    }
    let mut out = Vec::new();
    let mut left = if pattern[0] > 0.0 { pattern[0] } else { 0.0 };
    let mut on = true;
    let mut k = 0;
    let mut at = line.first().copied().unwrap_or(Vec2::ZERO);
    let mut count = 0;
    let end = if closed { line.len() } else { line.len().saturating_sub(1) };
    while count < end {
        let next = if count + 1 < line.len() { line[count + 1] } else { line[0] };
        let mut length = at.distance(next);
        while length > 0.0 {
            let step = length.min(left.max(0.001));
            let to = at + (next - at) * (step / length);
            if on {
                out.push((at, to));
            }
            at = to;
            length -= step;
            left -= step;
            if left <= 0.001 {
                k = (k + 1) % pattern.len();
                left = pattern[k].max(0.001);
                on = !on;
            }
        }
        count += 1;
        if count < line.len() {
            at = line[count];
        }
    }
    out
}

/// A filled disc, for a line's thickness.
fn dot(pixels: &mut [u8], width: usize, height: usize, at: (f32, f32), radius: f32, colour: [u8; 4]) {
    let (cx, cy) = (at.0.round() as i32, at.1.round() as i32);
    let r = radius.max(0.5).ceil() as i32;
    for y in (cy - r).max(0)..=(cy + r).min(height as i32 - 1) {
        for x in (cx - r).max(0)..=(cx + r).min(width as i32 - 1) {
            let (dx, dy) = ((x - cx) as f32, (y - cy) as f32);
            if dx * dx + dy * dy <= radius.max(0.5).powi(2) {
                let k = (y as usize * width + x as usize) * 4;
                pixels[k..k + 4].copy_from_slice(&colour);
            }
        }
    }
}

fn segment(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    from: Vec2,
    to: Vec2,
    radius: f32,
    colour: [u8; 4],
) {
    let length = from.distance(to);
    let steps = (length / 0.45).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        dot(
            pixels,
            width,
            height,
            (from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
            radius,
            colour,
        );
    }
}

/// Capital letters, five dots wide and seven high, for the names on a page; the engine's own
/// small font has the digits and signs.
const CAPITALS: [[u8; 7]; 26] = [
    [14, 17, 17, 31, 17, 17, 17],
    [30, 17, 17, 30, 17, 17, 30],
    [14, 17, 16, 16, 16, 17, 14],
    [30, 17, 17, 17, 17, 17, 30],
    [31, 16, 16, 30, 16, 16, 31],
    [31, 16, 16, 30, 16, 16, 16],
    [14, 17, 16, 23, 17, 17, 15],
    [17, 17, 17, 31, 17, 17, 17],
    [14, 4, 4, 4, 4, 4, 14],
    [7, 2, 2, 2, 2, 18, 12],
    [17, 18, 20, 24, 20, 18, 17],
    [16, 16, 16, 16, 16, 16, 31],
    [17, 27, 21, 21, 17, 17, 17],
    [17, 17, 25, 21, 19, 17, 17],
    [14, 17, 17, 17, 17, 17, 14],
    [30, 17, 17, 30, 16, 16, 16],
    [14, 17, 17, 17, 21, 18, 13],
    [30, 17, 17, 30, 20, 18, 17],
    [15, 16, 16, 14, 1, 1, 30],
    [31, 4, 4, 4, 4, 4, 4],
    [17, 17, 17, 17, 17, 17, 14],
    [17, 17, 17, 17, 17, 10, 4],
    [17, 17, 17, 21, 21, 21, 10],
    [17, 17, 10, 4, 10, 17, 17],
    [17, 17, 10, 4, 4, 4, 4],
    [31, 1, 2, 4, 8, 16, 31],
];

/// A name as it is written on a page: in capitals, without accents.
fn capitals(text: &str) -> String {
    text.chars()
        .flat_map(char::to_uppercase)
        .map(|c| match c {
            'Á' | 'À' | 'Â' | 'Ä' => 'A',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'Ó' | 'Ò' | 'Ô' | 'Ö' => 'O',
            'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'Ñ' => 'N',
            'Ç' => 'C',
            c => c,
        })
        .collect()
}

/// Writes a name in capitals with its left end at `x` and its top at `y`, dots `size` pixels wide.
fn write_name(pixels: &mut [u8], width: usize, (x, y): (i32, i32), size: i32, text: &str) {
    let ink = [20, 20, 20];
    for (n, c) in text.chars().enumerate() {
        let left = x + n as i32 * 6 * size;
        match c {
            'A'..='Z' => {
                for (r, bits) in CAPITALS[c as usize - 'A' as usize].iter().enumerate() {
                    for dot in 0..5 {
                        if bits >> (4 - dot) & 1 == 1 {
                            let at = (left + dot * size, y + r as i32 * size);
                            render::rectangle(pixels, width, at, (size, size), ink);
                        }
                    }
                }
            }
            c => render::write(pixels, width, (left, y), size, ink, &c.to_string()),
        }
    }
}

/// Draws the sheet at true size on a page of its own: its top left corner a margin in from the
/// page's, so that what does not fit is what goes past the right and the foot.
fn raster(
    sheet: &Sheet,
    width_mm: f32,
    height_mm: f32,
    dpi: f32,
    transparent: bool,
) -> Result<Vec<u8>, String> {
    let scale = dpi / 25.4;
    let width = (width_mm * scale).round().max(1.0) as usize;
    let height = (height_mm * scale).round().max(1.0) as usize;
    if width as u64 * height as u64 > MAX_PIXELS {
        return Err("that snapshot would have more than forty million pixels: lower the resolution".into());
    }
    let (lo, hi) = sheet.bounds();
    // From millimetres on the table, with y up, to pixels on the page, with y down.
    let at = |q: Vec2| v2((q.x - lo.x + MARGIN) * scale, (hi.y - q.y + MARGIN) * scale);
    let paper = if transparent { [255, 255, 255, 0] } else { [255, 255, 255, 255] };
    let mut pixels = vec![0u8; width * height * 4];
    for p in pixels.chunks_exact_mut(4) {
        p.copy_from_slice(&paper);
    }
    let ink = [20, 20, 20, 255];
    for stroke in &sheet.strokes {
        let radius = (stroke.mark.width() * scale * 0.5).max(0.55);
        for (a, b) in dashes(&stroke.line, stroke.mark.dashes(), stroke.closed) {
            let (a, b) = (at(a), at(b));
            segment(&mut pixels, width, height, a, b, radius, ink);
        }
    }
    for word in &sheet.words {
        let text = capitals(&word.text);
        let size = ((word.height * scale) / 7.0).round().max(1.0) as i32;
        let wide = render::text_size(&text, size).0;
        let base = at(word.at);
        write_name(&mut pixels, width, (base.x as i32 - wide / 2, base.y as i32 - 7 * size), size, &text);
    }
    if transparent {
        Ok(png::encode(width as u32, height as u32, 4, &pixels))
    } else {
        Ok(png::encode(width as u32, height as u32, 3, &render::opaque(&pixels)))
    }
}

/// Places the pieces of the table in rows on a roll, a margin away from its edges. A piece wider
/// than the roll leaves it as it was and is named.
fn onto_roll(sheet: &mut Sheet, width: f32, margin: f32) -> Result<(), String> {
    let mut at = v2(margin, margin);
    let mut row = 0.0;
    for piece in 0..sheet.pieces.len() {
        let lower =
            sheet.strokes.iter().filter(|s| s.piece == piece).flat_map(|s| s.line.iter().copied()).fold(
                None,
                |b: Option<(Vec2, Vec2)>, q| {
                    Some(b.map_or((q, q), |(lo, hi)| {
                        (v2(lo.x.min(q.x), lo.y.min(q.y)), v2(hi.x.max(q.x), hi.y.max(q.y)))
                    }))
                },
            );
        let Some((lo, hi)) = lower else { continue };
        let (w, h) = (hi.x - lo.x, hi.y - lo.y);
        if w + 2.0 * margin > width + 0.01 {
            return Err(format!(
                "{} is {:.0} mm wide and does not fit on a roll of {width:.0} mm with its margins",
                sheet.pieces[piece].name, w
            ));
        }
        if at.x > margin && at.x + w > width - margin {
            at = v2(margin, at.y + row + margin);
            row = 0.0;
        }
        let by = at - lo;
        for s in sheet.strokes.iter_mut().filter(|s| s.piece == piece) {
            for q in &mut s.line {
                *q += by;
            }
        }
        for word in sheet.words.iter_mut().filter(|w| w.piece == piece) {
            word.at += by;
        }
        for q in &mut sheet.pieces[piece].corners {
            *q += by;
        }
        at.x += w + margin;
        row = row.max(h);
    }
    Ok(())
}

impl Session {
    /// Commands that make a file out of what is seen, without changing the garment.
    pub(super) fn query_capture(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "snapshot.patterns" => self.snapshot_patterns(a),
            "plotter.plot" => self.plot_patterns(a),
            "video.turntable" => self.turntable_film(a),
            "avatar.save-file" => self.save_avatar_file(),
            _ => return None,
        })
    }

    pub(super) fn edit_capture(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "avatar.open-file" => self.open_avatar_file(a),
            _ => return None,
        })
    }

    /// The patterns as a page at true size: a PNG the size asked for, a PDF on paper, or a DXF.
    fn snapshot_patterns(&mut self, a: &Args<'_>) -> CommandResult {
        let mut sheet = self.patterns_sheet(a.choice("sizes")?)?;
        keep_lines(&mut sheet, a.choice("lines")?.unwrap_or("all"));
        if a.flag("names")? == Some(false) {
            sheet.words.clear();
        }
        match a.choice("format")?.unwrap_or("png") {
            "pdf" => {
                let made = pdf::write(
                    &sheet,
                    a.choice("paper")?.unwrap_or("a4"),
                    a.flag("landscape")?.unwrap_or(false),
                    1.0,
                )
                .map_err(refused)?;
                Ok(binary(&made.bytes, "pdf")?.with("pages", made.pages.into()))
            }
            "dxf" => text(sheet.dxf(false), "dxf"),
            _ => {
                let (lo, hi) = sheet.bounds();
                let margin = 2.0 * MARGIN;
                let width = a.number("width", 20.0, 3000.0)?.unwrap_or(hi.x - lo.x + margin);
                let height = a.number("height", 20.0, 3000.0)?.unwrap_or(hi.y - lo.y + margin);
                let dpi = a.number("dpi", 30.0, 600.0)?.unwrap_or(150.0);
                let fits = hi.x - lo.x + margin <= width + 0.01 && hi.y - lo.y + margin <= height + 0.01;
                let made = raster(&sheet, width, height, dpi, a.flag("transparent")?.unwrap_or(false))
                    .map_err(refused)?;
                let made = crate::session::seeing::with_ppi(made, Some(dpi));
                Ok(binary(&made, "png")?
                    .with("width", ((width * dpi / 25.4).round() as u32).into())
                    .with("height", ((height * dpi / 25.4).round() as u32).into())
                    .with("fits", fits.into()))
            }
        }
    }

    /// The pieces laid in rows on a roll and written as HPGL for a plotter.
    fn plot_patterns(&mut self, a: &Args<'_>) -> CommandResult {
        let mut sheet = self.patterns_sheet(Some("drawn"))?;
        keep_lines(&mut sheet, a.choice("lines")?.unwrap_or("all"));
        if a.flag("names")? == Some(false) {
            sheet.words.clear();
        }
        let width = a.number("width", 100.0, 3000.0)?.unwrap_or(1600.0);
        let margin = a.number("margin", 0.0, 200.0)?.unwrap_or(10.0);
        onto_roll(&mut sheet, width, margin).map_err(refused)?;
        Ok(Json::obj()
            .with("text", Json::str(sheet.plt()))
            .with("extension", Json::str("plt"))
            .with("width", width.into()))
    }

    /// A film of the garment turning, a picture at a time.
    fn turntable_film(&mut self, a: &Args<'_>) -> CommandResult {
        let width = a.integer("width", 32, 1280)?.unwrap_or(480) as u32;
        let height = a.integer("height", 32, 1280)?.unwrap_or(600) as u32;
        if width as u64 * height as u64 > MAX_PIXELS {
            return Err(refused("that film would have more than forty million pixels a picture"));
        }
        let fps = a.number("fps", 1.0, 30.0)?.unwrap_or(12.0);
        let seconds = a.number("seconds", 0.2, 60.0)?.unwrap_or(4.0);
        let frames = (fps * seconds).round().max(1.0) as i64;
        if frames > MAX_FRAMES {
            return Err(refused(format!(
                "that would be {frames} pictures; a film can have at most {MAX_FRAMES}: make it shorter or slower"
            )));
        }
        let format = a.choice("format")?.unwrap_or("avi");
        let clear = a.flag("transparent")?.unwrap_or(false);
        let sign = if a.choice("direction")? == Some("clockwise") { 1.0 } else { -1.0 };
        let mut film = Video::new(format, width, height, fps).map_err(refused)?;
        for frame in 0..frames {
            let yaw = sign * 360.0 * frame as f32 / frames as f32;
            let pixels = self.turn_frame(yaw, width, height, clear);
            film.push(&pixels).map_err(refused)?;
        }
        let (bytes, extension) = film.finish().map_err(refused)?;
        Ok(binary(&bytes, extension)?.with("frames", (frames as u32).into()).with("fps", fps.into()))
    }

    /// The mannequin, with its measures, pose and body, as a file of its own.
    fn save_avatar_file(&self) -> CommandResult {
        let mut doc = Document::new();
        doc.name = self.doc.name.clone();
        doc.unit = self.doc.unit;
        doc.avatar = self.doc.avatar.clone();
        text(project::write(&doc), "looma")
    }

    /// Takes the mannequin of a saved avatar file, leaving the garment where it is.
    fn open_avatar_file(&mut self, a: &Args<'_>) -> CommandResult {
        let doc = project::read(a.text("text")?.unwrap_or("")).map_err(|e| refused(e.to_string()))?;
        self.doc.avatar = doc.avatar;
        Ok(Json::obj().with("height", self.doc.avatar.height.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::base64;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let args = Json::parse(args).unwrap();
        s.execute(id, &args).unwrap_or_else(|e| panic!("{id} failed: {e}"))
    }

    fn fails(s: &mut Session, id: &str, args: &str) -> CommandError {
        let args = Json::parse(args).unwrap();
        s.execute(id, &args).expect_err("the command should fail")
    }

    fn number(json: &Json, key: &str) -> f32 {
        json.get(key).and_then(Json::as_f32).unwrap_or_else(|| panic!("no {key}"))
    }

    fn word<'a>(json: &'a Json, key: &str) -> &'a str {
        json.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("no {key}"))
    }

    fn png_size(bytes: &[u8]) -> (u32, u32, u32) {
        let n = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        (n(16), n(20), if bytes[25] == 6 { 4 } else { 3 })
    }

    /// The first and last columns and rows with ink in a PNG.
    fn ink(bytes: &[u8]) -> (u32, u32, u32, u32) {
        let picture = cc_core::image::decode(bytes).unwrap().pixels;
        let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..picture.height {
            for x in 0..picture.width {
                let k = ((y * picture.width + x) * 4) as usize;
                if picture.rgba[k + 3] > 0 && picture.rgba[k] < 128 {
                    (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
                }
            }
        }
        (left, top, right, bottom)
    }

    #[test]
    fn names_are_written_in_capitals_that_can_be_read() {
        assert_eq!(capitals("Espalda baja ñ"), "ESPALDA BAJA N");
        let width = 6 * 5;
        let mut pixels = vec![255u8; width * 7 * 4];
        write_name(&mut pixels, width, (0, 0), 1, "FB2-I");
        let dark = |x: usize, y: usize| pixels[(y * width + x) * 4] < 128;
        // F: a full top row and stem; B: a stem and three bars; 2 from the engine's own font.
        assert!((0..5).all(|x| dark(x, 0)) && (0..7).all(|y| dark(0, y)) && !dark(4, 6));
        assert!((0..7).all(|y| dark(6, y)) && dark(9, 0) && dark(9, 3) && dark(9, 6) && !dark(10, 0));
        assert!(dark(13, 0) && (12..17).all(|x| dark(x, 6)));
        assert!((18..23).all(|x| !dark(x, 0)) && dark(20, 3));
        assert!((24..29).filter(|&x| dark(x, 0)).count() == 3 && dark(26, 3));
    }

    fn two_pieces() -> Session {
        let mut s = Session::new();
        run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":400,"x":100,"y":0}"#);
        run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":400,"x":400,"y":0}"#);
        s
    }

    #[test]
    fn a_pattern_snapshot_is_true_size_and_does_not_change_the_garment() {
        let mut s = two_pieces();
        let before = s.project_text();
        let shot = run(
            &mut s,
            "snapshot.patterns",
            r#"{"format":"png","width":700,"height":600,"dpi":100,"transparent":true}"#,
        );
        let bytes = base64::decode(word(&shot, "data")).unwrap();
        assert_eq!(png_size(&bytes), (2756, 2362, 4));
        assert!(shot.get("fits").and_then(Json::as_bool) == Some(true));
        // The ink covers the drawing at true size: as many millimetres as the pieces, a margin in.
        let (lo, hi) = s.patterns_sheet(None).unwrap().bounds();
        let (left, top, right, bottom) = ink(&bytes);
        let mm = |px: u32| px as f32 * 25.4 / 100.0;
        assert!((mm(left) - MARGIN).abs() < 1.0 && (mm(top) - MARGIN).abs() < 1.0, "{left} {top}");
        assert!(
            (mm(right - left) - (hi.x - lo.x)).abs() < 1.5,
            "{} mm for {}",
            mm(right - left),
            hi.x - lo.x
        );
        assert!(
            (mm(bottom - top) - (hi.y - lo.y)).abs() < 1.5,
            "{} mm for {}",
            mm(bottom - top),
            hi.y - lo.y
        );
        // A page smaller than the pieces says so, and keeps their top left corner.
        let small = run(&mut s, "snapshot.patterns", r#"{"width":200,"height":200,"dpi":50}"#);
        assert_eq!(small.get("fits").and_then(Json::as_bool), Some(false));
        let (left, top, ..) = ink(&base64::decode(word(&small, "data")).unwrap());
        assert!(
            (left as f32 * 25.4 / 50.0 - MARGIN).abs() < 1.5
                && (top as f32 * 25.4 / 50.0 - MARGIN).abs() < 1.5
        );
        let pdf = run(&mut s, "snapshot.patterns", r#"{"format":"pdf","paper":"a3","landscape":true}"#);
        assert!(word(&pdf, "extension") == "pdf");
        let bytes = base64::decode(word(&pdf, "data")).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        assert!(number(&pdf, "pages") >= 1.0);
        let dxf = run(&mut s, "snapshot.patterns", r#"{"format":"dxf","names":false}"#);
        assert!(word(&dxf, "text").contains("CUT"));
        assert_eq!(s.project_text(), before, "a picture changes nothing");
        // And the garment is still the one that was saved.
        let text = word(&run(&mut s, "project.save", "{}"), "text").to_string();
        run(&mut s, "project.load", &Json::obj().with("text", text.as_str().into()).to_compact());
        assert_eq!(s.doc().patterns.len(), 2);
        let big =
            fails(&mut s, "snapshot.patterns", r#"{"format":"png","width":3000,"height":3000,"dpi":600}"#);
        assert_eq!(big.code, "refused");
        assert_eq!(s.project_text(), before, "a refused snapshot changes nothing");
    }

    #[test]
    fn the_plotter_lays_the_pieces_on_a_roll_and_stays_within_its_width() {
        let mut s = two_pieces();
        let made = run(&mut s, "plotter.plot", r#"{"width":250,"margin":10,"names":true}"#);
        let plt = word(&made, "text");
        assert!(plt.starts_with("IN;"), "{}", &plt[..plt.len().min(20)]);
        let mut widest: f32 = 0.0;
        let mut highest: f32 = 0.0;
        for pair in plt.split(['P', ';']).filter_map(|p| {
            let p = p.trim_start_matches(['U', 'D', 'A']);
            let (x, y) = p.split_once(',')?;
            Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))
        }) {
            widest = widest.max(pair.0);
            highest = highest.max(pair.1);
        }
        // Forty plotter units to the millimetre.
        assert!(widest <= 250.0 * 40.0, "{widest}");
        assert!(highest > 400.0 * 40.0, "the second piece goes in another row: {highest}");
        let plain = run(&mut s, "plotter.plot", r#"{"width":250,"margin":10,"names":false,"lines":"cut"}"#);
        assert!(!word(&plain, "text").contains("LB"));
        // Both pieces in one row on a roll wide enough for them.
        let wide = run(&mut s, "plotter.plot", r#"{"width":600,"margin":10}"#);
        let highest = word(&wide, "text")
            .split(['P', ';'])
            .filter_map(|p| p.trim_start_matches(['U', 'D', 'A']).split_once(',')?.1.parse::<f32>().ok())
            .fold(0.0f32, f32::max);
        assert!(highest < 410.0 * 40.0, "one row: {highest}");
        // A piece wider than the roll is refused, and named.
        let narrow = fails(&mut s, "plotter.plot", r#"{"width":200,"margin":10}"#);
        assert_eq!(narrow.code, "refused");
        assert!(narrow.message.contains("does not fit"), "{}", narrow.message);
    }

    #[test]
    fn a_turntable_film_is_written_with_its_pictures() {
        let mut s = two_pieces();
        s.body_cell = 40.0;
        let made = run(&mut s, "video.turntable", r#"{"width":32,"height":40,"fps":2,"seconds":1}"#);
        assert_eq!(number(&made, "frames"), 2.0);
        assert_eq!(word(&made, "extension"), "avi");
        let bytes = base64::decode(word(&made, "data")).unwrap();
        assert!(bytes.starts_with(b"RIFF"));
        assert!(bytes.windows(4).any(|w| w == b"AVI "));
        let png_film =
            run(&mut s, "video.turntable", r#"{"format":"apng","width":32,"height":40,"fps":2,"seconds":1}"#);
        let bytes = base64::decode(word(&png_film, "data")).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"));
        let too_many = fails(&mut s, "video.turntable", r#"{"width":32,"height":40,"fps":30,"seconds":60}"#);
        assert_eq!(too_many.code, "refused");
        assert_eq!(fails(&mut s, "video.turntable", r#"{"format":"mp4"}"#).code, "bad-argument");
    }

    #[test]
    fn an_avatar_file_keeps_the_mannequin_and_opens_in_another_garment() {
        let mut s = Session::new();
        run(&mut s, "avatar.set", r#"{"height":1760,"bust":920,"waist":740,"hip":990}"#);
        run(&mut s, "avatar.joint", r#"{"joint":"neck","bend":12}"#);
        let before = s.project_text();
        let made = run(&mut s, "avatar.save-file", "{}");
        let text = word(&made, "text").to_string();
        assert!(text.contains("\"bust\": 920"));
        let bust = s.doc().avatar.bust;
        let mut other = two_pieces();
        let was = other.project_text();
        let opened =
            run(&mut other, "avatar.open-file", &Json::obj().with("text", text.as_str().into()).to_compact());
        assert_eq!(number(&opened, "height"), 1760.0);
        assert_eq!(other.doc().avatar.bust, bust);
        assert_eq!(other.doc().avatar.figure.pose, s.doc().avatar.figure.pose);
        assert_eq!(other.doc().patterns.len(), 2, "the garment stays");
        assert_ne!(other.project_text(), was);
        // Saving and reading the garment after an avatar came in gives the same document.
        let saved = word(&run(&mut other, "project.save", "{}"), "text").to_string();
        run(&mut other, "project.load", &Json::obj().with("text", saved.as_str().into()).to_compact());
        assert_eq!(other.doc().avatar.bust, bust);
        let wrong = fails(&mut other, "avatar.open-file", r#"{"text":"not an avatar"}"#);
        assert_eq!(wrong.code, "refused");
        assert_eq!(other.project_text(), saved, "a refused avatar leaves the garment untouched");
        assert_eq!(s.project_text(), before);
    }
}
