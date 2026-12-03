//! A drawing as PDF at true size, cut into pages of a paper when it is larger than one.
//!
//! One millimetre is 72 / 25.4 of the format's points. The pages carry the lines and words of the
//! drawing, compressed with the program's own DEFLATE, and the marks to put them together: the frame
//! of each page is where it meets the next, its letter and number say where it goes, and the first
//! page has a line of 50 mm to check that the printer did not scale anything.

use crate::png::zlib;
use crate::sheet::{Mark, Sheet};
use cc_core::math::{v2, Vec2};
use std::fmt::Write as _;

/// Papers: name, width and height in millimetres. `roll` is one page as large as the drawing.
pub const PAPERS: &[(&str, f32, f32)] = &[
    ("a4", 210.0, 297.0),
    ("a3", 297.0, 420.0),
    ("a2", 420.0, 594.0),
    ("a1", 594.0, 841.0),
    ("a0", 841.0, 1189.0),
    ("letter", 215.9, 279.4),
    ("legal", 215.9, 355.6),
    ("tabloid", 279.4, 431.8),
    ("roll", 0.0, 0.0),
];
pub const PAPER_KEYS: &[&str] = &["a4", "a3", "a2", "a1", "a0", "letter", "legal", "tabloid", "roll"];

const POINT: f32 = 72.0 / 25.4;
/// What printers cannot reach, and the room the marks need.
const MARGIN: f32 = 12.0;
/// The format's largest page, in millimetres.
const LARGEST: f32 = 5_080.0;
const MAX_PAGES: usize = 2_000;

pub struct Document {
    pub bytes: Vec<u8>,
    pub pages: usize,
    pub columns: usize,
    pub rows: usize,
}

/// Writes the drawing, `scale` times its size, on `paper` turned on its side when `landscape`.
pub fn write(sheet: &Sheet, paper: &str, landscape: bool, scale: f32) -> Result<Document, String> {
    let (_, w, h) = *PAPERS.iter().find(|p| p.0 == paper).ok_or("there is no such paper")?;
    let (w, h) = if landscape { (h, w) } else { (w, h) };
    let (lo, hi) = sheet.bounds();
    // Words reach a little beyond the lines.
    let (lo, hi) = (lo * scale - v2(2.0, 2.0), hi * scale + v2(2.0, 2.0));
    let size = hi - lo;
    let roll = paper == "roll";
    let (w, h) = if roll { (size.x + 2.0 * MARGIN, size.y + 2.0 * MARGIN) } else { (w, h) };
    if w > LARGEST || h > LARGEST {
        return Err(format!("the drawing is {:.0} x {:.0} mm, and a PDF page cannot be longer than {LARGEST:.0} mm: choose a paper", size.x, size.y));
    }
    let tile = v2(w - 2.0 * MARGIN, h - 2.0 * MARGIN);
    let count = |length: f32, tile: f32| ((length - 0.01) / tile).ceil().max(1.0) as usize;
    let (columns, rows) = if roll { (1, 1) } else { (count(size.x, tile.x), count(size.y, tile.y)) };
    if columns * rows > MAX_PAGES {
        return Err(format!("it would take {} pages: choose a larger paper", columns * rows));
    }
    let mut pages: Vec<String> = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            // The first row is the top one, as the pages are read.
            let corner = v2(lo.x + column as f32 * tile.x, hi.y - (row + 1) as f32 * tile.y);
            let Some(drawn) = content(sheet, scale, corner, tile) else { continue };
            let mut page = format!("{POINT:.6} 0 0 {POINT:.6} 0 0 cm\n1 J 1 j\n");
            let _ = writeln!(page, "q {MARGIN} {MARGIN} {:.3} {:.3} re W n", tile.x, tile.y);
            let _ = writeln!(page, "1 0 0 1 {:.3} {:.3} cm", MARGIN - corner.x, MARGIN - corner.y);
            page.push_str(&drawn);
            page.push_str("Q\n");
            if !roll {
                let _ = writeln!(page, "q 0.1 w 0.6 G {MARGIN} {MARGIN} {:.3} {:.3} re S Q", tile.x, tile.y);
                page.push_str(&words(
                    v2(MARGIN, MARGIN - 6.0),
                    3.5,
                    0.0,
                    &format!("{}  {}{}  ({} x {})", sheet.title, letters(row), column + 1, columns, rows),
                    false,
                ));
            }
            if pages.is_empty() {
                let (x, y) = (MARGIN, h - MARGIN + 2.0);
                // A check line rather than a square: it never hides a piece.
                let _ = writeln!(page, "q 0.2 w {x:.2} {y:.2} m {:.2} {y:.2} l S {x:.2} {:.2} m {x:.2} {:.2} l S {:.2} {:.2} m {:.2} {:.2} l S Q", x + 50.0, y - 1.5, y + 1.5, x + 50.0, y - 1.5, x + 50.0, y + 1.5);
                page.push_str(&words(
                    v2(x + 53.0, y - 1.0),
                    3.0,
                    0.0,
                    &format!("50 mm, 1:{}", trim(1.0 / scale)),
                    false,
                ));
            }
            pages.push(page);
        }
    }
    if pages.is_empty() {
        return Err("there is nothing to print".to_string());
    }
    let count = pages.len();
    Ok(Document { bytes: file(&pages, w, h, &sheet.title), pages: count, columns, rows })
}

fn trim(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn letters(mut n: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
        if n == 0 {
            return out;
        }
        n -= 1;
    }
}

/// What of the drawing falls on a page, or nothing.
fn content(sheet: &Sheet, scale: f32, corner: Vec2, tile: Vec2) -> Option<String> {
    let far = corner + tile;
    let near = |a: Vec2, b: Vec2, room: f32| {
        a.x.min(b.x) - room <= far.x
            && a.x.max(b.x) + room >= corner.x
            && a.y.min(b.y) - room <= far.y
            && a.y.max(b.y) + room >= corner.y
    };
    let mut out = String::new();
    // A page in the middle of a piece has no line and is still part of it.
    let middle = (corner + far) * 0.5;
    let mut any = sheet.strokes.iter().filter(|s| s.closed && s.mark == Mark::Cut).any(|s| {
        let line: Vec<Vec2> = s.line.iter().map(|&p| p * scale).collect();
        cc_core::geom::point_in_polygon(middle, &line)
    });
    for mark in Mark::ALL {
        let dashes: Vec<String> = mark.dashes().iter().map(f32::to_string).collect();
        let _ = writeln!(out, "{} w [{}] 0 d", mark.width(), dashes.join(" "));
        for s in sheet.strokes.iter().filter(|s| s.mark == mark) {
            let line: Vec<Vec2> = s.line.iter().map(|&p| p * scale).collect();
            let n = line.len();
            let sides = if s.closed { n } else { n - 1 };
            if !(0..sides).any(|i| near(line[i], line[(i + 1) % n], 0.0)) {
                continue;
            }
            any = true;
            for (i, p) in line.iter().enumerate() {
                let _ = write!(out, "{:.2} {:.2} {} ", p.x, p.y, if i == 0 { "m" } else { "l" });
            }
            out.push_str(if s.closed { "s\n" } else { "S\n" });
        }
    }
    for w in &sheet.words {
        let at = w.at * scale;
        let reach = v2(w.text.chars().count() as f32 * w.height * scale, w.height * scale * 2.0);
        if near(at - reach, at + reach, 0.0) {
            out.push_str(&words(at, w.height * scale, w.angle, &w.text, true));
        }
    }
    any.then_some(out)
}

/// Words in Helvetica, which every reader has, written in its encoding: what it lacks is a question mark.
fn words(at: Vec2, height: f32, angle: f32, text: &str, centred: bool) -> String {
    let size = height * 1.4;
    let encoded: Vec<u8> = text.chars().filter(|c| !c.is_control()).map(win_ansi).collect();
    let width: f32 = encoded.iter().map(|&c| advance(c)).sum::<f32>() * size;
    let (s, c) = (angle.to_radians().sin(), angle.to_radians().cos());
    let start = if centred { at - v2(c, s) * (width * 0.5) } else { at };
    let hex: String = encoded.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "BT /F1 {size:.3} Tf {c:.5} {s:.5} {:.5} {c:.5} {:.3} {:.3} Tm <{hex}> Tj ET\n",
        -s, start.x, start.y
    )
}

fn win_ansi(c: char) -> u8 {
    match c {
        '\u{20}'..='\u{7e}' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
        '€' => 0x80,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '™' => 0x99,
        _ => b'?',
    }
}

/// About how wide a letter of Helvetica is, as a share of its size: enough to centre a label.
fn advance(c: u8) -> f32 {
    match c {
        b'i' | b'j' | b'l' | b'\'' | b'|' => 0.22,
        b' ' | b'f' | b't' | b'I' | b'.' | b',' | b':' | b';' | b'!' | b'/' | b'(' | b')' | b'-' | b'r' => {
            0.3
        }
        b'm' | b'w' | b'M' | b'W' | b'@' | b'%' => 0.87,
        b'A'..=b'Z' => 0.69,
        _ => 0.55,
    }
}

/// The file round the pages: objects, then the table that says where each begins.
fn file(pages: &[String], w: f32, h: f32, title: &str) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut starts: Vec<usize> = Vec::new();
    let mut object = |out: &mut Vec<u8>, body: &[u8]| {
        starts.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", starts.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    object(&mut out, b"<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /PrintScaling /None >> >>");
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    object(
        &mut out,
        format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")).as_bytes(),
    );
    object(&mut out, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    let name: String = title.encode_utf16().map(|u| format!("{u:04x}")).collect();
    object(&mut out, format!("<< /Title <feff{name}> /Producer (Looma {}) >>", cc_core::VERSION).as_bytes());
    for (i, page) in pages.iter().enumerate() {
        let head = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            w * POINT, h * POINT, 6 + 2 * i
        );
        object(&mut out, head.as_bytes());
        let packed = zlib(page.as_bytes());
        let mut body = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", packed.len()).into_bytes();
        body.extend_from_slice(&packed);
        body.extend_from_slice(b"\nendstream");
        object(&mut out, &body);
    }
    let table = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", starts.len() + 1);
    for s in &starts {
        let _ = writeln!(tail, "{s:010} 00000 n ");
    }
    let _ = write!(
        tail,
        "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{table}\n%%EOF\n",
        starts.len() + 1
    );
    out.extend_from_slice(tail.as_bytes());
    out
}
