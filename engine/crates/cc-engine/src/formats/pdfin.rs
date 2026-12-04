//! Patterns drawn in a PDF, or in an Illustrator file, which since its version 9 is a PDF inside: the
//! lines of each page, read from the PDF Reference (ISO 32000-1) and made into pieces as an SVG
//! drawing's are (`patternin::paths`).
//!
//! Objects are found where they are written, so a file whose table of where they begin is damaged
//! still reads; objects packed in object streams are read too. Streams compressed with DEFLATE are
//! opened with `cc_core::inflate`; a stream in another filter is left out. Of a page's content only
//! the paths that are painted count: clipping, text and pictures are passed over. Nothing is trusted:
//! objects, operations, bytes and the depth of forms inside forms are all bounded.

use crate::patternin::{self, DrawnPath, Options, Read};
use cc_core::math::{v2, Vec2};
use std::collections::HashMap;

const MAX_OBJECTS: usize = 500_000;
/// Bytes all the opened streams may take together.
const MAX_OPENED: usize = 256 << 20;
const MAX_OPERATIONS: usize = 4_000_000;
const MAX_PATHS: usize = 50_000;
const MAX_DEPTH: usize = 8;
const MAX_NESTING: usize = 64;
/// Millimetres in one point, the unit of PDF.
pub const POINT: f32 = 25.4 / 72.0;

#[derive(Clone, Debug, PartialEq)]
enum Obj {
    Null,
    Bool(bool),
    Num(f64),
    Name(String),
    Str(Vec<u8>),
    Arr(Vec<Obj>),
    Dict(Vec<(String, Obj)>),
    Ref(u32),
    /// A word of a content stream: an operator.
    Op(String),
}

impl Obj {
    fn get(&self, key: &str) -> Option<&Obj> {
        match self {
            Obj::Dict(d) => d.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn num(&self) -> Option<f64> {
        match self {
            Obj::Num(n) if n.is_finite() => Some(*n),
            _ => None,
        }
    }

    fn name(&self) -> Option<&str> {
        match self {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }
}

fn is_white(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C | 0)
}

fn is_delimiter(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

struct Lexer<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Lexer<'a> {
    fn new(b: &'a [u8], at: usize) -> Lexer<'a> {
        Lexer { b, at }
    }

    fn skip(&mut self) {
        while let Some(&c) = self.b.get(self.at) {
            if is_white(c) {
                self.at += 1;
            } else if c == b'%' {
                while self.b.get(self.at).is_some_and(|&c| c != b'\n' && c != b'\r') {
                    self.at += 1;
                }
            } else {
                break;
            }
        }
    }

    fn word(&mut self) -> &'a [u8] {
        let from = self.at;
        while self.b.get(self.at).is_some_and(|&c| !is_white(c) && !is_delimiter(c)) {
            self.at += 1;
        }
        &self.b[from..self.at]
    }

    fn starts(&self, s: &[u8]) -> bool {
        self.b[self.at.min(self.b.len())..].starts_with(s)
    }

    /// The next object, or none at the end. `refs` reads `1 0 R` as a reference, as files have them;
    /// content streams have none.
    fn next(&mut self, refs: bool, depth: usize) -> Result<Option<Obj>, String> {
        if depth > MAX_NESTING {
            return Err("the file nests too deep".to_string());
        }
        self.skip();
        let Some(&c) = self.b.get(self.at) else { return Ok(None) };
        let obj = match c {
            b'<' if self.starts(b"<<") => {
                self.at += 2;
                let mut d = Vec::new();
                loop {
                    self.skip();
                    if self.starts(b">>") {
                        self.at += 2;
                        break;
                    }
                    match self.next(refs, depth + 1)? {
                        Some(Obj::Name(k)) => {
                            let v = self.next(refs, depth + 1)?.ok_or("a dictionary is not closed")?;
                            d.push((k, v));
                        }
                        Some(_) => continue,
                        None => return Err("a dictionary is not closed".to_string()),
                    }
                }
                Obj::Dict(d)
            }
            b'<' => {
                self.at += 1;
                let mut digits = Vec::new();
                while let Some(&c) = self.b.get(self.at) {
                    self.at += 1;
                    if c == b'>' {
                        break;
                    }
                    if c.is_ascii_hexdigit() {
                        digits.push((c as char).to_digit(16).unwrap_or(0) as u8);
                    }
                }
                if digits.len() % 2 == 1 {
                    digits.push(0);
                }
                Obj::Str(digits.chunks(2).map(|p| p[0] * 16 + p[1]).collect())
            }
            b'[' => {
                self.at += 1;
                let mut a = Vec::new();
                loop {
                    self.skip();
                    if self.starts(b"]") {
                        self.at += 1;
                        break;
                    }
                    a.push(self.next(refs, depth + 1)?.ok_or("an array is not closed")?);
                }
                Obj::Arr(a)
            }
            b'(' => {
                self.at += 1;
                let (mut level, mut out) = (1, Vec::new());
                while let Some(&c) = self.b.get(self.at) {
                    self.at += 1;
                    match c {
                        b'\\' => {
                            if let Some(&e) = self.b.get(self.at) {
                                self.at += 1;
                                out.push(e);
                            }
                        }
                        b'(' => {
                            level += 1;
                            out.push(c);
                        }
                        b')' => {
                            level -= 1;
                            if level == 0 {
                                break;
                            }
                            out.push(c);
                        }
                        _ => out.push(c),
                    }
                }
                Obj::Str(out)
            }
            b'/' => {
                self.at += 1;
                let w = self.word();
                let mut name = String::new();
                let mut i = 0;
                while i < w.len() {
                    if w[i] == b'#' && i + 2 < w.len() {
                        let hex = std::str::from_utf8(&w[i + 1..i + 3])
                            .ok()
                            .and_then(|h| u8::from_str_radix(h, 16).ok());
                        if let Some(b) = hex {
                            name.push(b as char);
                            i += 3;
                            continue;
                        }
                    }
                    name.push(w[i] as char);
                    i += 1;
                }
                Obj::Name(name)
            }
            b')' | b'>' | b']' | b'}' | b'{' => {
                self.at += 1;
                return self.next(refs, depth);
            }
            _ => {
                let w = self.word();
                if w.is_empty() {
                    self.at += 1;
                    return self.next(refs, depth);
                }
                let text = std::str::from_utf8(w).unwrap_or("");
                match text {
                    "true" => Obj::Bool(true),
                    "false" => Obj::Bool(false),
                    "null" => Obj::Null,
                    _ => match number(text) {
                        Some(n) => {
                            if refs && n >= 0.0 && n.fract() == 0.0 {
                                // A reference is two whole numbers and an R.
                                let back = self.at;
                                self.skip();
                                let generation = self.word();
                                self.skip();
                                let r = self.word();
                                if !generation.is_empty()
                                    && generation.iter().all(u8::is_ascii_digit)
                                    && r == b"R"
                                {
                                    return Ok(Some(Obj::Ref(n as u32)));
                                }
                                self.at = back;
                            }
                            Obj::Num(n)
                        }
                        None => Obj::Op(text.to_string()),
                    },
                }
            }
        };
        Ok(Some(obj))
    }
}

fn number(text: &str) -> Option<f64> {
    let first = text.as_bytes().first()?;
    if !(first.is_ascii_digit() || matches!(first, b'-' | b'+' | b'.')) {
        return None;
    }
    // Some writers put two signs, or a sign alone: read what can be read.
    let t = text.trim_start_matches('+');
    let t = if t.starts_with("--") { &t[1..] } else { t };
    t.parse::<f64>().ok().or_else(|| (t == "-" || t == ".").then_some(0.0)).filter(|n| n.is_finite())
}

/// The objects of a file, by number, each with its stream when it has one.
struct File<'a> {
    objects: HashMap<u32, (Obj, Option<&'a [u8]>)>,
    unpacked: HashMap<u32, Obj>,
    opened: usize,
}

impl<'a> File<'a> {
    fn read(bytes: &'a [u8]) -> Result<File<'a>, String> {
        let mut objects = HashMap::new();
        let mut at = 0;
        while let Some(found) = find(bytes, b"obj", at) {
            at = found + 3;
            if bytes.get(at).is_some_and(|&c| !is_white(c) && !is_delimiter(c)) {
                continue;
            }
            // Before it, the object's number and its generation.
            let Some(number) = number_before(bytes, found) else { continue };
            if objects.len() >= MAX_OBJECTS {
                return Err("the file has more objects than can be read".to_string());
            }
            let mut lx = Lexer::new(bytes, at);
            let Ok(Some(obj)) = lx.next(true, 0) else { continue };
            lx.skip();
            let mut stream = None;
            if matches!(obj, Obj::Dict(_)) && lx.starts(b"stream") {
                let mut from = lx.at + 6;
                if bytes.get(from) == Some(&b'\r') {
                    from += 1;
                }
                if bytes.get(from) == Some(&b'\n') {
                    from += 1;
                }
                let told = obj.get("Length").and_then(Obj::num).map(|n| n as usize);
                let fits = told.filter(|&n| {
                    from + n <= bytes.len() && {
                        let mut after = Lexer::new(bytes, from + n);
                        after.skip();
                        after.starts(b"endstream")
                    }
                });
                let end = match fits {
                    Some(n) => from + n,
                    None => {
                        let e = find(bytes, b"endstream", from).unwrap_or(bytes.len());
                        let mut e = e;
                        while e > from && matches!(bytes[e - 1], b'\n' | b'\r') {
                            e -= 1;
                        }
                        e
                    }
                };
                stream = Some(&bytes[from..end]);
                at = end;
            } else {
                at = lx.at.max(at);
            }
            objects.insert(number, (obj, stream));
        }
        if objects.is_empty() {
            return Err("there are no objects in the file: it is not a PDF".to_string());
        }
        let mut file = File { objects, unpacked: HashMap::new(), opened: 0 };
        file.unpack();
        Ok(file)
    }

    /// Objects kept compressed in object streams.
    fn unpack(&mut self) {
        let packs: Vec<(Obj, &'a [u8])> = self
            .objects
            .values()
            .filter(|(o, _)| o.get("Type").and_then(Obj::name) == Some("ObjStm"))
            .filter_map(|(o, s)| s.map(|s| (o.clone(), s)))
            .collect();
        for (dict, raw) in packs {
            let Some(data) = self.decode(&dict, raw) else { continue };
            let count = dict.get("N").and_then(Obj::num).unwrap_or(0.0) as usize;
            let first = dict.get("First").and_then(Obj::num).unwrap_or(0.0) as usize;
            let mut head = Lexer::new(&data, 0);
            let mut pairs = Vec::new();
            for _ in 0..count.min(MAX_OBJECTS) {
                let (Ok(Some(Obj::Num(n))), Ok(Some(Obj::Num(off)))) =
                    (head.next(false, 0), head.next(false, 0))
                else {
                    break;
                };
                pairs.push((n as u32, off as usize));
            }
            for (n, off) in pairs {
                if self.objects.contains_key(&n) || self.unpacked.contains_key(&n) {
                    continue;
                }
                if first + off >= data.len() {
                    continue;
                }
                if let Ok(Some(obj)) = Lexer::new(&data, first + off).next(true, 0) {
                    self.unpacked.insert(n, obj);
                }
            }
        }
    }

    fn object(&self, n: u32) -> Option<&Obj> {
        self.objects.get(&n).map(|o| &o.0).or_else(|| self.unpacked.get(&n))
    }

    fn resolve<'b>(&'b self, mut o: &'b Obj) -> &'b Obj {
        for _ in 0..16 {
            match o {
                Obj::Ref(n) => match self.object(*n) {
                    Some(x) => o = x,
                    None => return &Obj::Null,
                },
                _ => return o,
            }
        }
        &Obj::Null
    }

    fn stream_of(&self, o: &Obj) -> Option<(&Obj, &'a [u8])> {
        match o {
            Obj::Ref(n) => self.objects.get(n).and_then(|(d, s)| s.map(|s| (d, s))),
            _ => None,
        }
    }

    /// A stream's bytes opened: as they are, or inflated.
    fn decode(&mut self, dict: &Obj, raw: &[u8]) -> Option<Vec<u8>> {
        let filters: Vec<String> = match dict.get("Filter").map(|f| self.resolve(f).clone()) {
            None | Some(Obj::Null) => Vec::new(),
            Some(Obj::Name(n)) => vec![n],
            Some(Obj::Arr(a)) => a.iter().filter_map(|x| x.name().map(str::to_string)).collect(),
            _ => return None,
        };
        let mut data = raw.to_vec();
        for f in filters {
            match f.as_str() {
                "FlateDecode" | "Fl" => {
                    // The two bytes of zlib's wrapper come first.
                    let body = data.get(2..)?;
                    let mut out = Vec::new();
                    let room = MAX_OPENED.saturating_sub(self.opened);
                    // A stream cut short still gives what it had.
                    let _ = cc_core::inflate::inflate_into(body, &mut out, room);
                    if out.is_empty() {
                        return None;
                    }
                    data = out;
                }
                _ => return None,
            }
        }
        self.opened += data.len();
        (self.opened <= MAX_OPENED).then_some(data)
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

/// The number of an object whose `obj` keyword is at `at`: `12 0 obj`.
fn number_before(b: &[u8], at: usize) -> Option<u32> {
    let mut i = at;
    let mut words = Vec::new();
    for _ in 0..2 {
        while i > 0 && is_white(b[i - 1]) {
            i -= 1;
        }
        let end = i;
        while i > 0 && b[i - 1].is_ascii_digit() {
            i -= 1;
        }
        if i == end {
            return None;
        }
        words.push(std::str::from_utf8(&b[i..end]).ok()?.parse::<u32>().ok()?);
    }
    Some(words[1])
}

/// How points of a content stream go to the page: a b c d e f, as PDF writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Matrix([f64; 6]);

impl Matrix {
    const NONE: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn apply(&self, x: f64, y: f64) -> Vec2 {
        let [a, b, c, d, e, f] = self.0;
        v2((a * x + c * y + e) as f32, (b * x + d * y + f) as f32)
    }

    /// `self` first, then `then`.
    fn then(&self, then: &Matrix) -> Matrix {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, then.0);
        Matrix([
            a * g + b * i,
            a * h + b * j,
            c * g + d * i,
            c * h + d * j,
            e * g + f * i + k,
            e * h + f * j + l,
        ])
    }

    fn of(o: &Obj) -> Option<Matrix> {
        let Obj::Arr(a) = o else { return None };
        let n: Vec<f64> = a.iter().filter_map(Obj::num).collect();
        (n.len() == 6).then(|| Matrix([n[0], n[1], n[2], n[3], n[4], n[5]]))
    }
}

struct Painter<'f, 'a> {
    file: &'f mut File<'a>,
    paths: Vec<DrawnPath>,
    operations: usize,
    /// The page's box, to tell its frame and its background from what is drawn on it.
    page: (Vec2, Vec2),
}

impl Painter<'_, '_> {
    fn run(&mut self, content: &[u8], resources: &Obj, start: Matrix, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Ok(());
        }
        let mut lx = Lexer::new(content, 0);
        let mut stack: Vec<Matrix> = Vec::new();
        let mut ctm = start;
        let mut args: Vec<Obj> = Vec::new();
        let mut current: Vec<DrawnPath> = Vec::new();
        let mut at = (0.0f64, 0.0f64);
        let n = |args: &[Obj], k: usize| args.get(k).and_then(Obj::num).unwrap_or(0.0);
        while let Some(token) = lx.next(false, 0)? {
            let Obj::Op(op) = token else {
                if args.len() < 32 {
                    args.push(token);
                }
                continue;
            };
            self.operations += 1;
            if self.operations > MAX_OPERATIONS {
                return Err("the drawing has more operations than can be read".to_string());
            }
            let take = |count: usize| -> Option<Vec<f64>> {
                (args.len() >= count).then(|| (0..count).map(|k| n(&args[args.len() - count..], k)).collect())
            };
            let put = |path: &mut Vec<DrawnPath>, ctm: &Matrix, span: [(f64, f64); 3]| {
                if let Some(p) = path.last_mut() {
                    p.spans.push(span.map(|(x, y)| ctm.apply(x, y)));
                }
            };
            match op.as_str() {
                "q" => {
                    if stack.len() < 256 {
                        stack.push(ctm);
                    }
                }
                "Q" => ctm = stack.pop().unwrap_or(start),
                "cm" => {
                    if let Some(m) = take(6) {
                        ctm = Matrix([m[0], m[1], m[2], m[3], m[4], m[5]]).then(&ctm);
                    }
                }
                "m" => {
                    if let Some(m) = take(2) {
                        at = (m[0], m[1]);
                        current.push(DrawnPath {
                            start: ctm.apply(m[0], m[1]),
                            spans: Vec::new(),
                            closed: false,
                        });
                    }
                }
                "l" => {
                    if let Some(m) = take(2) {
                        let to = (m[0], m[1]);
                        put(&mut current, &ctm, [at, to, to]);
                        at = to;
                    }
                }
                "c" => {
                    if let Some(m) = take(6) {
                        put(&mut current, &ctm, [(m[0], m[1]), (m[2], m[3]), (m[4], m[5])]);
                        at = (m[4], m[5]);
                    }
                }
                "v" => {
                    if let Some(m) = take(4) {
                        put(&mut current, &ctm, [at, (m[0], m[1]), (m[2], m[3])]);
                        at = (m[2], m[3]);
                    }
                }
                "y" => {
                    if let Some(m) = take(4) {
                        put(&mut current, &ctm, [(m[0], m[1]), (m[2], m[3]), (m[2], m[3])]);
                        at = (m[2], m[3]);
                    }
                }
                "h" => {
                    if let Some(p) = current.last_mut() {
                        p.closed = true;
                    }
                }
                "re" => {
                    if let Some(m) = take(4) {
                        let (x, y, w, h) = (m[0], m[1], m[2], m[3]);
                        let corners = [(x + w, y), (x + w, y + h), (x, y + h), (x, y)];
                        let mut p = DrawnPath { start: ctm.apply(x, y), spans: Vec::new(), closed: true };
                        let mut from = (x, y);
                        for c in corners {
                            p.spans.push([from, c, c].map(|(x, y)| ctm.apply(x, y)));
                            from = c;
                        }
                        current.push(p);
                        at = (x, y);
                    }
                }
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                    let closes = matches!(op.as_str(), "s" | "b" | "b*");
                    for mut p in current.drain(..) {
                        p.closed |= closes;
                        if p.spans.is_empty() || self.paths.len() >= MAX_PATHS {
                            continue;
                        }
                        // A path that is closed goes back to where it started.
                        let end = p.spans.last().map_or(p.start, |s| s[2]);
                        if p.closed && end.distance(p.start) > 1e-4 {
                            p.spans.push([end, p.start, p.start]);
                        }
                        // The page's frame or its background is not a piece.
                        if self.covers_page(&p) {
                            continue;
                        }
                        self.paths.push(p);
                    }
                }
                "n" => current.clear(),
                "Do" => {
                    if let Some(Obj::Name(name)) = args.last() {
                        self.form(name.clone(), resources, ctm, depth)?;
                    }
                }
                "BI" => {
                    // A picture inside the content: everything up to its end is passed over.
                    let end = find(content, b"EI", lx.at).unwrap_or(content.len());
                    lx.at = end + 2;
                }
                _ => {}
            }
            args.clear();
        }
        Ok(())
    }

    /// Whether a path is a rectangle almost as large as the page.
    fn covers_page(&self, p: &DrawnPath) -> bool {
        if !p.closed || p.spans.len() > 5 {
            return false;
        }
        let all: Vec<Vec2> = std::iter::once(p.start).chain(p.spans.iter().map(|s| s[2])).collect();
        let (lo, hi) = cc_core::geom::bounds(&all);
        let (plo, phi) = self.page;
        let (w, h) = (phi.x - plo.x, phi.y - plo.y);
        w > 0.0 && h > 0.0 && (hi.x - lo.x) >= 0.85 * w && (hi.y - lo.y) >= 0.85 * h
    }

    /// A form drawn with `Do`: its own content, in its own place.
    fn form(&mut self, name: String, resources: &Obj, ctm: Matrix, depth: usize) -> Result<(), String> {
        let resources = self.file.resolve(resources).clone();
        let xobjects = resources.get("XObject").map(|x| self.file.resolve(x).clone()).unwrap_or(Obj::Null);
        let Some(reference) = xobjects.get(&name).cloned() else { return Ok(()) };
        let Some((dict, raw)) = self.file.stream_of(&reference).map(|(d, s)| (d.clone(), s)) else {
            return Ok(());
        };
        if dict.get("Subtype").and_then(Obj::name) != Some("Form") {
            return Ok(());
        }
        let Some(content) = self.file.decode(&dict, raw) else { return Ok(()) };
        let matrix = dict.get("Matrix").and_then(Matrix::of).unwrap_or(Matrix::NONE);
        let own = dict.get("Resources").cloned().unwrap_or(resources);
        self.run(&content, &own, matrix.then(&ctm), depth + 1)
    }
}

/// The pages of the file in their order, each with the resources and the box it has or inherits.
fn pages(file: &File<'_>) -> Vec<(Obj, Obj, Obj)> {
    let root = file
        .objects
        .iter()
        .map(|(n, o)| (*n, &o.0))
        .chain(file.unpacked.iter().map(|(n, o)| (*n, o)))
        .filter(|(_, o)| o.get("Type").and_then(Obj::name) == Some("Pages") && o.get("Parent").is_none())
        .min_by_key(|(n, _)| *n);
    let mut out = Vec::new();
    if let Some((_, root)) = root {
        let mut walk = vec![(root.clone(), Obj::Null, Obj::Null, 0)];
        while let Some((node, inherited, media, depth)) = walk.pop() {
            if depth > MAX_NESTING || out.len() > 10_000 {
                break;
            }
            let resources = node.get("Resources").cloned().unwrap_or(inherited);
            let media = node.get("MediaBox").cloned().unwrap_or(media);
            match node.get("Type").and_then(Obj::name) {
                Some("Page") => out.push((node.clone(), resources, media)),
                _ => {
                    let kids = match node.get("Kids").map(|k| file.resolve(k)) {
                        Some(Obj::Arr(a)) => a.clone(),
                        _ => Vec::new(),
                    };
                    for kid in kids.iter().rev() {
                        walk.push((file.resolve(kid).clone(), resources.clone(), media.clone(), depth + 1));
                    }
                }
            }
        }
    }
    if out.is_empty() {
        let mut all: Vec<(u32, Obj)> = file
            .objects
            .iter()
            .map(|(n, o)| (*n, o.0.clone()))
            .filter(|(_, o)| o.get("Type").and_then(Obj::name) == Some("Page"))
            .collect();
        all.sort_by_key(|x| x.0);
        out = all
            .into_iter()
            .map(|(_, o)| {
                (
                    o.clone(),
                    o.get("Resources").cloned().unwrap_or(Obj::Null),
                    o.get("MediaBox").cloned().unwrap_or(Obj::Null),
                )
            })
            .collect();
    }
    out
}

/// The paths painted on every page, in points, the pages side by side.
pub fn drawn(bytes: &[u8]) -> Result<Vec<DrawnPath>, String> {
    if bytes.starts_with(b"%!PS-Adobe") {
        return Err(
            "this Illustrator file is of before version 9: save it again with PDF compatibility".to_string()
        );
    }
    if find(&bytes[..bytes.len().min(1024)], b"%PDF", 0).is_none() {
        return Err("the file is not a PDF".to_string());
    }
    let mut file = File::read(bytes)?;
    let list = pages(&file);
    if list.is_empty() {
        return Err("the PDF has no pages".to_string());
    }
    let mut paths = Vec::new();
    let mut across = 0.0f64;
    for (page, resources, media) in list {
        let media = Some(file.resolve(&media).clone());
        let b: Vec<f64> = match media {
            Some(Obj::Arr(a)) => a.iter().filter_map(Obj::num).collect(),
            _ => vec![0.0, 0.0, 612.0, 792.0],
        };
        let (x0, y0, x1, y1) = if b.len() == 4 { (b[0], b[1], b[2], b[3]) } else { (0.0, 0.0, 612.0, 792.0) };
        let shift = Matrix([1.0, 0.0, 0.0, 1.0, across - x0, -y0]);
        let contents: Vec<Obj> = match page.get("Contents") {
            Some(Obj::Arr(a)) => a.clone(),
            Some(c @ Obj::Ref(_)) => match file.resolve(c) {
                Obj::Arr(a) => a.clone(),
                _ => vec![c.clone()],
            },
            _ => Vec::new(),
        };
        let mut content = Vec::new();
        for c in contents {
            let Some((dict, raw)) = file.stream_of(&c).map(|(d, s)| (d.clone(), s)) else { continue };
            if let Some(data) = file.decode(&dict, raw) {
                content.extend_from_slice(&data);
                content.push(b'\n');
            }
        }
        let page_box = (v2(across as f32, 0.0), v2((across + x1 - x0) as f32, (y1 - y0) as f32));
        let mut painter = Painter { file: &mut file, paths: Vec::new(), operations: 0, page: page_box };
        painter.run(&content, &resources, shift, 0)?;
        paths.extend(painter.paths);
        if paths.len() > MAX_PATHS {
            return Err("the drawing has more lines than can be read here".to_string());
        }
        across += (x1 - x0).abs() + 36.0;
    }
    Ok(paths)
}

/// Pieces from the lines of a PDF or Illustrator file. Its unit is the point unless told otherwise.
pub fn read(bytes: &[u8], options: &Options) -> Result<Read, String> {
    let paths = drawn(bytes)?;
    patternin::paths(&paths, options.unit.unwrap_or(POINT), options.swap)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small PDF written by hand: one page, a rectangle and a closed curve, uncompressed.
    fn plain(content: &str) -> Vec<u8> {
        on_page(content, 1000.0, 1000.0)
    }

    /// The same, on a page of this size, given by the tree of pages as a page inherits it.
    fn on_page(content: &str, w: f32, h: f32) -> Vec<u8> {
        let mut out = String::from("%PDF-1.4\n");
        out += "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n";
        out += &format!("2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 {w} {h}] >> endobj\n");
        out += "3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << >> >> endobj\n";
        out += &format!("4 0 obj << /Length {} >>\nstream\n{content}\nendstream\nendobj\ntrailer << /Root 1 0 R >>\n%%EOF\n", content.len());
        out.into_bytes()
    }

    fn mm(n: f32) -> f32 {
        n / POINT
    }

    #[test]
    fn a_rectangle_and_a_moved_square_become_pieces_of_their_size() {
        // 100 by 200 mm, and a 50 mm square drawn at the origin and moved by `cm`.
        let content = format!(
            "0 0 0 RG 1 w\n0 0 {} {} re S\nq 1 0 0 1 {} 0 cm 0 0 m {} 0 l {} {} l 0 {} l h S Q\n0 0 1000 1000 re f\n",
            mm(100.0),
            mm(200.0),
            mm(300.0),
            mm(50.0),
            mm(50.0),
            mm(50.0),
            mm(50.0)
        );
        let read = read(&plain(&content), &Options { unit: None, swap: false }).unwrap();
        let mut areas: Vec<f32> = read
            .pieces
            .iter()
            .map(|p| cc_core::geom::signed_area(&p.corners.iter().map(|c| c.0).collect::<Vec<_>>()).abs())
            .collect();
        areas.sort_by(f32::total_cmp);
        assert_eq!(areas.len(), 2, "{areas:?}");
        assert!((areas[0] - 2_500.0).abs() < 1.0 && (areas[1] - 20_000.0).abs() < 2.0, "{areas:?}");
    }

    #[test]
    fn a_line_drawn_inside_a_piece_is_a_line_of_it() {
        let content = format!(
            "0 0 {} {} re S\n{} {} m {} {} l S\n{} {} {} {} re S\n",
            mm(200.0),
            mm(200.0),
            mm(50.0),
            mm(100.0),
            mm(150.0),
            mm(100.0),
            mm(20.0),
            mm(20.0),
            mm(30.0),
            mm(30.0)
        );
        let read = read(&plain(&content), &Options { unit: None, swap: false }).unwrap();
        assert_eq!(read.pieces.len(), 1);
        let inner = &read.pieces[0].inner;
        assert_eq!(inner.len(), 2, "{inner:?}");
        // The open line, and the small square inside, which stays closed and is not cut away.
        let open = inner.iter().find(|l| !l.1).unwrap();
        let line = &open.0;
        assert!((line[0].distance(line[line.len() - 1]) - 100.0).abs() < 0.5, "{line:?}");
        let square = inner.iter().find(|l| l.1).unwrap();
        assert!(!square.2 && (cc_core::geom::signed_area(&square.0).abs() - 900.0).abs() < 1.0);
    }

    #[test]
    fn a_piece_nearly_as_large_as_a_page_it_inherits_is_still_a_piece() {
        // Once the page's own box was looked for, a letter-sized one taken instead, and the piece read as its frame.
        let content = format!("{} {} {} {} re S\n", mm(20.0), mm(20.0), mm(200.0), mm(300.0));
        let read =
            read(&on_page(&content, mm(240.0), mm(340.0)), &Options { unit: None, swap: false }).unwrap();
        let area =
            cc_core::geom::signed_area(&read.pieces[0].corners.iter().map(|c| c.0).collect::<Vec<_>>()).abs();
        assert!((area - 60_000.0).abs() < 5.0, "{area}");
        // A frame round the page is not.
        let framed = format!("{content}{} {} {} {} re S\n", mm(2.0), mm(2.0), mm(236.0), mm(336.0));
        assert_eq!(read_ok(&on_page(&framed, mm(240.0), mm(340.0))), 1);
    }

    fn read_ok(bytes: &[u8]) -> usize {
        read(bytes, &Options { unit: None, swap: false }).map_or(0, |r| r.pieces.len())
    }

    #[test]
    fn what_is_not_a_drawing_is_refused() {
        assert!(read(b"hello", &Options { unit: None, swap: false }).is_err());
        assert!(read(b"%!PS-Adobe-3.0 EPSF", &Options { unit: None, swap: false })
            .err()
            .unwrap()
            .contains("version 9"));
        assert!(read(&plain("0 0 m 10 10 l S"), &Options { unit: None, swap: false }).is_err());
        // Endless nesting and numbers that are not numbers do not get through.
        let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
        assert!(read(&plain(&deep), &Options { unit: None, swap: false }).is_err());
    }
}
