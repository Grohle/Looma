//! FBX, the exchange format of 3D animation programs, as a tree of nodes: read from its binary form
//! and from its readable text form, and written in both. Written from the public descriptions of the
//! format; nothing of any program's code.
//!
//! A node has a name, a list of values and nodes inside it. The binary form gives each node the
//! offset of its end, and long lists of numbers may be compressed with DEFLATE (`inflate`). A file is
//! never trusted: every offset is checked against the bytes, every count against what they could
//! hold, and a compressed list may not open larger than it says it is.
//!
//! `mesh` takes the triangles of every mesh out of a scene, each moved, turned and scaled as its model
//! is, for the mannequin and the objects brought in through `meshio`.

use crate::math::{v3, Vec3};
use crate::meshio::{MeshError, TriMesh, MAX_TRIANGLES, MAX_VERTICES};

/// The version written: 7.4, which every program that reads FBX reads.
pub const VERSION: u32 = 7400;
const MAGIC: &[u8; 23] = b"Kaydara FBX Binary  \x00\x1a\x00";
const MAX_NODES: usize = 2_000_000;
const MAX_DEPTH: usize = 64;
/// Bytes the lists of a file may open to, together.
const MAX_OPENED: usize = 1 << 30;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    I16(i16),
    Bool(bool),
    I32(i32),
    F32(f32),
    F64(f64),
    I64(i64),
    Str(String),
    Raw(Vec<u8>),
    F32s(Vec<f32>),
    F64s(Vec<f64>),
    I32s(Vec<i32>),
    I64s(Vec<i64>),
    Bools(Vec<bool>),
}

impl Value {
    pub fn num(&self) -> Option<f64> {
        Some(match self {
            Value::I16(n) => f64::from(*n),
            Value::I32(n) => f64::from(*n),
            Value::F32(n) => f64::from(*n),
            Value::F64(n) => *n,
            Value::I64(n) => *n as f64,
            Value::Bool(b) => f64::from(u8::from(*b)),
            _ => return None,
        })
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The numbers of a list, or of the values after a name in the text form, which writes them one by one.
    fn numbers(values: &[Value]) -> Vec<f64> {
        let mut out = Vec::new();
        for v in values {
            match v {
                Value::F64s(l) => out.extend_from_slice(l),
                Value::F32s(l) => out.extend(l.iter().map(|&x| f64::from(x))),
                Value::I32s(l) => out.extend(l.iter().map(|&x| f64::from(x))),
                Value::I64s(l) => out.extend(l.iter().map(|&x| x as f64)),
                other => out.extend(other.num()),
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub values: Vec<Value>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(name: &str, values: Vec<Value>) -> Node {
        Node { name: name.to_string(), values, children: Vec::new() }
    }

    pub fn with(mut self, child: Node) -> Node {
        self.children.push(child);
        self
    }

    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
}

/// Why an FBX file could not be read.
fn fail(what: impl std::fmt::Display) -> MeshError {
    MeshError { message: format!("FBX: {what}") }
}

// ---- reading -----------------------------------------------------------------------------------

/// Whether the bytes are an FBX file, in either form.
pub fn is_fbx(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC[..18]) || {
        let head = &bytes[..bytes.len().min(512)];
        String::from_utf8_lossy(head).trim_start_matches('\u{feff}').trim_start().starts_with("; FBX")
    }
}

/// The nodes at the top of a file, in either form.
pub fn read(bytes: &[u8]) -> Result<Vec<Node>, MeshError> {
    if bytes.starts_with(&MAGIC[..18]) {
        read_binary(bytes)
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| fail("the text form is not UTF-8"))?;
        read_text(text)
    }
}

struct Binary<'a> {
    b: &'a [u8],
    wide: bool,
    nodes: usize,
    opened: usize,
}

impl<'a> Binary<'a> {
    fn take(&self, at: usize, n: usize) -> Result<&'a [u8], MeshError> {
        at.checked_add(n)
            .and_then(|end| self.b.get(at..end))
            .ok_or_else(|| fail(format!("byte {at}: the file is cut short")))
    }

    fn u32(&self, at: usize) -> Result<u32, MeshError> {
        let s = self.take(at, 4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u64(&self, at: usize) -> Result<u64, MeshError> {
        let s = self.take(at, 8)?;
        Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
    }

    /// A node and where the next one begins, or none for the record that ends a list.
    fn node(&mut self, at: usize, depth: usize) -> Result<(Option<Node>, usize), MeshError> {
        if depth > MAX_DEPTH {
            return Err(fail("the nodes nest too deep"));
        }
        let (end, count, _length, head) = if self.wide {
            (self.u64(at)? as usize, self.u64(at + 8)? as usize, self.u64(at + 16)?, at + 24)
        } else {
            (self.u32(at)? as usize, self.u32(at + 4)? as usize, u64::from(self.u32(at + 8)?), at + 12)
        };
        let name_length = usize::from(*self.take(head, 1)?.first().unwrap_or(&0));
        if end == 0 {
            return Ok((None, head + 1 + name_length));
        }
        if end <= at || end > self.b.len() {
            return Err(fail(format!("byte {at}: a node ends where there is nothing")));
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(fail("the file has more nodes than can be read"));
        }
        let name = String::from_utf8_lossy(self.take(head + 1, name_length)?).into_owned();
        let mut p = head + 1 + name_length;
        if count > end - p {
            return Err(fail(format!("byte {at}: a node has more values than bytes")));
        }
        let mut node = Node { name, values: Vec::with_capacity(count), children: Vec::new() };
        for _ in 0..count {
            let (value, next) = self.value(p)?;
            node.values.push(value);
            p = next;
        }
        while p < end {
            let (child, next) = self.node(p, depth + 1)?;
            match child {
                Some(c) => node.children.push(c),
                None => break,
            }
            p = next;
        }
        Ok((Some(node), end))
    }

    fn value(&mut self, at: usize) -> Result<(Value, usize), MeshError> {
        let kind = *self.take(at, 1)?.first().unwrap_or(&0);
        let p = at + 1;
        let fixed = |s: &Self, n: usize| s.take(p, n).map(<[u8]>::to_vec);
        Ok(match kind {
            b'Y' => {
                let s = fixed(self, 2)?;
                (Value::I16(i16::from_le_bytes([s[0], s[1]])), p + 2)
            }
            b'C' => (Value::Bool(fixed(self, 1)?[0] & 1 == 1), p + 1),
            b'I' => (Value::I32(self.u32(p)? as i32), p + 4),
            b'F' => (Value::F32(f32::from_bits(self.u32(p)?)), p + 4),
            b'D' => (Value::F64(f64::from_bits(self.u64(p)?)), p + 8),
            b'L' => (Value::I64(self.u64(p)? as i64), p + 8),
            b'S' | b'R' => {
                let n = self.u32(p)? as usize;
                let s = self.take(p + 4, n)?;
                let v = if kind == b'S' {
                    Value::Str(String::from_utf8_lossy(s).into_owned())
                } else {
                    Value::Raw(s.to_vec())
                };
                (v, p + 4 + n)
            }
            b'f' | b'd' | b'l' | b'i' | b'b' => {
                let (count, encoding, length) =
                    (self.u32(p)? as usize, self.u32(p + 4)?, self.u32(p + 8)? as usize);
                let size = match kind {
                    b'f' | b'i' => 4,
                    b'd' | b'l' => 8,
                    _ => 1,
                };
                let wanted = count.checked_mul(size).ok_or_else(|| fail("a list is too long"))?;
                let packed = self.take(p + 12, length)?;
                let data = match encoding {
                    0 if length == wanted => packed.to_vec(),
                    1 => {
                        self.opened += wanted;
                        if self.opened > MAX_OPENED {
                            return Err(fail("the lists of the file open to more than can be held"));
                        }
                        let mut out = Vec::with_capacity(wanted.min(1 << 24));
                        let body = packed.get(2..).ok_or_else(|| fail("a compressed list is cut short"))?;
                        crate::inflate::inflate_into(body, &mut out, wanted)
                            .map_err(|e| fail(format!("byte {at}: a compressed list is damaged ({e:?})")))?;
                        if out.len() != wanted {
                            return Err(fail(format!(
                                "byte {at}: a compressed list is not as long as it says"
                            )));
                        }
                        out
                    }
                    _ => return Err(fail(format!("byte {at}: a list is stored in a way not known here"))),
                };
                let v = match kind {
                    b'f' => Value::F32s(
                        data.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
                    ),
                    b'i' => Value::I32s(
                        data.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
                    ),
                    b'd' => Value::F64s(
                        data.chunks_exact(8)
                            .map(|c| f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
                            .collect(),
                    ),
                    b'l' => Value::I64s(
                        data.chunks_exact(8)
                            .map(|c| i64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
                            .collect(),
                    ),
                    _ => Value::Bools(data.iter().map(|&x| x & 1 == 1).collect()),
                };
                (v, p + 12 + length)
            }
            other => return Err(fail(format!("byte {at}: a value of kind {other} is not known"))),
        })
    }
}

fn read_binary(bytes: &[u8]) -> Result<Vec<Node>, MeshError> {
    if bytes.len() < 27 || &bytes[..23] != MAGIC {
        return Err(fail("the binary form does not start as it should"));
    }
    let version = u32::from_le_bytes([bytes[23], bytes[24], bytes[25], bytes[26]]);
    let mut r = Binary { b: bytes, wide: version >= 7500, nodes: 0, opened: 0 };
    let mut out = Vec::new();
    let mut at = 27;
    while at < bytes.len() {
        match r.node(at, 0)? {
            (Some(n), next) => {
                out.push(n);
                at = next;
            }
            (None, _) => break,
        }
    }
    Ok(out)
}

struct Text<'a> {
    s: &'a str,
    at: usize,
    line: usize,
    nodes: usize,
}

impl<'a> Text<'a> {
    fn fail(&self, what: &str) -> MeshError {
        fail(format!("line {}: {what}", self.line))
    }

    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    /// Spaces, commas and comments; `lines` says whether the end of a line is passed over too.
    fn blank(&mut self, lines: bool) {
        while let Some(c) = self.rest().chars().next() {
            if c == ';' {
                let n = self.rest().find('\n').unwrap_or(self.rest().len());
                self.at += n;
            } else if c == '\n' {
                if !lines {
                    return;
                }
                self.line += 1;
                self.at += 1;
            } else if c.is_whitespace() || c == ',' {
                self.at += c.len_utf8();
            } else {
                return;
            }
        }
    }

    fn nodes(&mut self, depth: usize) -> Result<Vec<Node>, MeshError> {
        if depth > MAX_DEPTH {
            return Err(self.fail("the nodes nest too deep"));
        }
        let mut out = Vec::new();
        loop {
            self.blank(true);
            let rest = self.rest();
            if rest.is_empty() {
                return Ok(out);
            }
            if rest.starts_with('}') {
                self.at += 1;
                return Ok(out);
            }
            let colon = rest.find(':').ok_or_else(|| self.fail("a name has no colon after it"))?;
            let name = rest[..colon].trim();
            if name.is_empty() || name.contains(['\n', '{', '}', '"']) {
                return Err(self.fail("a name is not one"));
            }
            self.at += colon + 1;
            self.nodes += 1;
            if self.nodes > MAX_NODES {
                return Err(self.fail("the file has more nodes than can be read"));
            }
            let mut node = Node::new(name, Vec::new());
            loop {
                self.blank(false);
                let rest = self.rest();
                let Some(c) = rest.chars().next() else { break };
                match c {
                    '\n' | '}' => break,
                    '{' => {
                        self.at += 1;
                        node.children = self.nodes(depth + 1)?;
                        // A list written as `*3 { a: 1,2,3 }` is the values of its node.
                        if let [only] = node.children.as_slice() {
                            if only.name == "a"
                                && node
                                    .values
                                    .iter()
                                    .all(|v| matches!(v, Value::Str(s) if s.starts_with('*')))
                            {
                                node.values = node.children.remove(0).values;
                            }
                        }
                        break;
                    }
                    '"' => {
                        let end = rest[1..].find('"').ok_or_else(|| self.fail("a text is not closed"))?;
                        node.values.push(Value::Str(rest[1..1 + end].to_string()));
                        self.at += end + 2;
                    }
                    _ => {
                        let end = rest
                            .find(|c: char| {
                                c == ',' || c == '\n' || c == '{' || c == '}' || c.is_whitespace()
                            })
                            .unwrap_or(rest.len());
                        let word = &rest[..end];
                        self.at += end.max(1);
                        node.values.push(match word.parse::<f64>() {
                            Ok(n) if n.is_finite() => Value::F64(n),
                            _ => match word {
                                "T" | "Y" => Value::Bool(true),
                                "F" | "N" => Value::Bool(false),
                                _ => Value::Str(word.to_string()),
                            },
                        });
                        if node.values.len() > 400_000_000 {
                            return Err(self.fail("a list is too long"));
                        }
                    }
                }
            }
            out.push(node);
        }
    }
}

fn read_text(text: &str) -> Result<Vec<Node>, MeshError> {
    let mut t = Text { s: text, at: 0, line: 1, nodes: 0 };
    t.nodes(0)
}

// ---- writing -----------------------------------------------------------------------------------

/// The binary form, with 32-bit offsets, as version 7.4 has it.
pub fn write_binary(nodes: &[Node]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    for n in nodes {
        put_node(&mut out, n);
    }
    out.extend_from_slice(&[0; 13]);
    // The footer programs look for after the last node.
    out.extend_from_slice(&[
        0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e,
    ]);
    out.extend_from_slice(&[0; 4]);
    let pad = match out.len() % 16 {
        0 => 16,
        r => 16 - r,
    };
    out.extend(std::iter::repeat_n(0, pad));
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&[0; 120]);
    out.extend_from_slice(&[
        0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b,
    ]);
    out
}

fn put_node(out: &mut Vec<u8>, n: &Node) {
    let start = out.len();
    out.extend_from_slice(&[0; 12]);
    out.push(n.name.len().min(255) as u8);
    out.extend_from_slice(&n.name.as_bytes()[..n.name.len().min(255)]);
    let values = out.len();
    for v in &n.values {
        put_value(out, v);
    }
    let length = (out.len() - values) as u32;
    for c in &n.children {
        put_node(out, c);
    }
    if !n.children.is_empty() || n.values.is_empty() {
        out.extend_from_slice(&[0; 13]);
    }
    let end = out.len() as u32;
    out[start..start + 4].copy_from_slice(&end.to_le_bytes());
    out[start + 4..start + 8].copy_from_slice(&(n.values.len() as u32).to_le_bytes());
    out[start + 8..start + 12].copy_from_slice(&length.to_le_bytes());
}

fn put_value(out: &mut Vec<u8>, v: &Value) {
    let list = |out: &mut Vec<u8>, kind: u8, count: usize, bytes: Vec<u8>| {
        out.push(kind);
        out.extend_from_slice(&(count as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&bytes);
    };
    match v {
        Value::I16(n) => {
            out.push(b'Y');
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Bool(b) => out.extend_from_slice(&[b'C', u8::from(*b)]),
        Value::I32(n) => {
            out.push(b'I');
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::F32(n) => {
            out.push(b'F');
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::F64(n) => {
            out.push(b'D');
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::I64(n) => {
            out.push(b'L');
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Str(s) => {
            out.push(b'S');
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        Value::Raw(r) => {
            out.push(b'R');
            out.extend_from_slice(&(r.len() as u32).to_le_bytes());
            out.extend_from_slice(r);
        }
        Value::F32s(l) => list(out, b'f', l.len(), l.iter().flat_map(|x| x.to_le_bytes()).collect()),
        Value::F64s(l) => list(out, b'd', l.len(), l.iter().flat_map(|x| x.to_le_bytes()).collect()),
        Value::I32s(l) => list(out, b'i', l.len(), l.iter().flat_map(|x| x.to_le_bytes()).collect()),
        Value::I64s(l) => list(out, b'l', l.len(), l.iter().flat_map(|x| x.to_le_bytes()).collect()),
        Value::Bools(l) => list(out, b'b', l.len(), l.iter().map(|&b| u8::from(b)).collect()),
    }
}

/// The text form. A name joined to its class with the two bytes the binary form uses is written as
/// `Class::Name`, as the text form has it.
pub fn write_text(nodes: &[Node], comment: &str) -> String {
    let mut out = format!(
        "; FBX 7.4.0 project file\n; {comment}\n; ----------------------------------------------------\n\n"
    );
    for n in nodes {
        put_text(&mut out, n, 0);
    }
    out
}

fn text_of(v: &Value) -> String {
    let list = |l: Vec<String>| format!("*{} {{\n\ta: {}\n}}", l.len(), l.join(","));
    match v {
        Value::I16(n) => n.to_string(),
        Value::Bool(b) => (if *b { "T" } else { "F" }).to_string(),
        Value::I32(n) => n.to_string(),
        Value::F32(n) => n.to_string(),
        Value::F64(n) => n.to_string(),
        Value::I64(n) => n.to_string(),
        Value::Str(s) => {
            let s = match s.split_once("\u{0}\u{1}") {
                Some((name, class)) => format!("{class}::{name}"),
                None => s.clone(),
            };
            format!("\"{}\"", s.replace('"', "'"))
        }
        Value::Raw(r) => format!("\"{}\"", crate::base64::encode(r)),
        Value::F32s(l) => list(l.iter().map(f32::to_string).collect()),
        Value::F64s(l) => list(l.iter().map(f64::to_string).collect()),
        Value::I32s(l) => list(l.iter().map(i32::to_string).collect()),
        Value::I64s(l) => list(l.iter().map(i64::to_string).collect()),
        Value::Bools(l) => list(l.iter().map(|&b| u8::from(b).to_string()).collect()),
    }
}

fn put_text(out: &mut String, n: &Node, depth: usize) {
    let tab = "\t".repeat(depth);
    let values: Vec<String> = n.values.iter().map(text_of).collect();
    // A list stands alone after the name, with its own braces.
    let is_list = matches!(
        n.values.as_slice(),
        [Value::F32s(_) | Value::F64s(_) | Value::I32s(_) | Value::I64s(_) | Value::Bools(_)]
    );
    if is_list {
        let inner = values[0].replace('\n', &format!("\n{tab}"));
        out.push_str(&format!("{tab}{}: {inner}\n", n.name));
        return;
    }
    out.push_str(&format!("{tab}{}: {}", n.name, values.join(", ")));
    if n.children.is_empty() {
        out.push('\n');
        return;
    }
    out.push_str(" {\n");
    for c in &n.children {
        put_text(out, c, depth + 1);
    }
    out.push_str(&format!("{tab}}}\n"));
}

// ---- meshes ------------------------------------------------------------------------------------

fn props70(model: &Node, name: &str) -> Option<[f64; 3]> {
    let p = model
        .child("Properties70")?
        .children
        .iter()
        .find(|p| p.name == "P" && p.values.first().and_then(Value::text) == Some(name))?;
    let n = Value::numbers(&p.values[4.min(p.values.len())..]);
    (n.len() >= 3).then(|| [n[0], n[1], n[2]])
}

/// How a model places its mesh: scaled, turned about x, then y, then z, and moved.
fn placement(model: Option<&Node>) -> impl Fn(Vec3) -> Vec3 {
    let get = |k: &str, d: [f64; 3]| model.and_then(|m| props70(m, k)).unwrap_or(d);
    let (t, r, s) =
        (get("Lcl Translation", [0.0; 3]), get("Lcl Rotation", [0.0; 3]), get("Lcl Scaling", [1.0; 3]));
    let [rx, ry, rz] = r.map(|a| a.to_radians());
    move |p: Vec3| {
        let (x, y, z) = (f64::from(p.x) * s[0], f64::from(p.y) * s[1], f64::from(p.z) * s[2]);
        let (y, z) = (y * rx.cos() - z * rx.sin(), y * rx.sin() + z * rx.cos());
        let (x, z) = (x * ry.cos() + z * ry.sin(), -x * ry.sin() + z * ry.cos());
        let (x, y) = (x * rz.cos() - y * rz.sin(), x * rz.sin() + y * rz.cos());
        v3((x + t[0]) as f32, (y + t[1]) as f32, (z + t[2]) as f32)
    }
}

fn id_of(n: &Node) -> Option<i64> {
    match n.values.first()? {
        Value::I64(i) => Some(*i),
        Value::F64(f) => Some(*f as i64),
        Value::I32(i) => Some(i64::from(*i)),
        _ => None,
    }
}

/// Every mesh of a scene as triangles, in the file's units, each placed as its model is.
pub fn mesh(nodes: &[Node]) -> Result<TriMesh, MeshError> {
    let objects =
        nodes.iter().find(|n| n.name == "Objects").ok_or_else(|| fail("the file has no objects"))?;
    let links: Vec<(i64, i64)> = nodes
        .iter()
        .find(|n| n.name == "Connections")
        .map(|c| {
            c.children
                .iter()
                .filter(|l| l.name == "C" && l.values.len() >= 3)
                .filter_map(|l| Some((l.values[1].num()? as i64, l.values[2].num()? as i64)))
                .collect()
        })
        .unwrap_or_default();
    let mut out = TriMesh::default();
    for g in objects.children.iter().filter(|n| n.name == "Geometry") {
        let (Some(vertices), Some(indices)) = (g.child("Vertices"), g.child("PolygonVertexIndex")) else {
            continue;
        };
        let points = Value::numbers(&vertices.values);
        let polygon = Value::numbers(&indices.values);
        if !points.len().is_multiple_of(3) {
            return Err(fail("a mesh has vertices that are not in threes"));
        }
        let model = id_of(g)
            .and_then(|id| links.iter().find(|l| l.0 == id))
            .and_then(|l| objects.children.iter().find(|m| m.name == "Model" && id_of(m) == Some(l.1)));
        let place = placement(model);
        let base = out.positions.len();
        if base + points.len() / 3 > MAX_VERTICES {
            return Err(fail(format!("the model is too large: more than {MAX_VERTICES} vertices")));
        }
        for c in points.chunks_exact(3) {
            let p = v3(c[0] as f32, c[1] as f32, c[2] as f32);
            if !p.is_finite() {
                return Err(fail("a vertex is not a place"));
            }
            out.positions.push(place(p));
        }
        let count = (points.len() / 3) as i64;
        let mut face: Vec<u32> = Vec::new();
        for &raw in &polygon {
            let raw = raw as i64;
            // The last corner of each polygon is written as its index turned negative, less one.
            let (index, last) = if raw < 0 { (-raw - 1, true) } else { (raw, false) };
            if index >= count {
                return Err(fail("a polygon names a vertex that is not there"));
            }
            face.push((base as i64 + index) as u32);
            if last {
                for k in 1..face.len().saturating_sub(1) {
                    let t = [face[0], face[k], face[k + 1]];
                    if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                        out.triangles.push(t);
                    }
                }
                face.clear();
                if out.triangles.len() > MAX_TRIANGLES {
                    return Err(fail(format!("the model is too large: more than {MAX_TRIANGLES} triangles")));
                }
            }
        }
    }
    if out.positions.is_empty() {
        return Err(fail("the file has no mesh"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Node> {
        let geometry = Node::new(
            "Geometry",
            vec![Value::I64(10), Value::Str("Square\u{0}\u{1}Geometry".into()), Value::Str("Mesh".into())],
        )
        .with(Node::new(
            "Vertices",
            vec![Value::F64s(vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 2.0, 2.0, 0.0, 0.0, 2.0, 0.0])],
        ))
        .with(Node::new("PolygonVertexIndex", vec![Value::I32s(vec![0, 1, 2, -4])]));
        let props = Node::new("Properties70", Vec::new()).with(Node::new(
            "P",
            vec![
                Value::Str("Lcl Translation".into()),
                Value::Str("Lcl Translation".into()),
                Value::Str(String::new()),
                Value::Str("A".into()),
                Value::F64(10.0),
                Value::F64(0.0),
                Value::F64(0.0),
            ],
        ));
        let model = Node::new(
            "Model",
            vec![Value::I64(20), Value::Str("Square\u{0}\u{1}Model".into()), Value::Str("Mesh".into())],
        )
        .with(props);
        let links = Node::new("Connections", Vec::new())
            .with(Node::new("C", vec![Value::Str("OO".into()), Value::I64(10), Value::I64(20)]));
        vec![Node::new("Objects", Vec::new()).with(geometry).with(model), links]
    }

    #[test]
    fn a_square_written_in_either_form_reads_back_moved_by_its_model() {
        for bytes in [write_binary(&square()), write_text(&square(), "test").into_bytes()] {
            assert!(is_fbx(&bytes));
            let mesh = mesh(&read(&bytes).unwrap()).unwrap();
            assert_eq!(mesh.triangles.len(), 2);
            let (lo, hi) = mesh.bounds();
            assert_eq!((lo.x, hi.x, hi.y), (10.0, 12.0, 2.0));
        }
        // Through the reader of models, by its contents.
        let mesh = crate::meshio::read("x", &write_binary(&square())).unwrap();
        assert_eq!(mesh.positions.len(), 4);
    }

    #[test]
    fn compressed_lists_open_and_damage_is_told() {
        // A list of three doubles, stored compressed: zlib's two bytes, then one stored DEFLATE block.
        let raw: Vec<u8> = [1.0f64, 2.0, 3.0].iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut packed = vec![0x78, 0x01, 1, 24, 0, !24u8, 0xff];
        packed.extend_from_slice(&raw);
        let mut value = vec![b'd'];
        value.extend_from_slice(&3u32.to_le_bytes());
        value.extend_from_slice(&1u32.to_le_bytes());
        value.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        value.extend_from_slice(&packed);
        let mut r = Binary { b: &value, wide: false, nodes: 0, opened: 0 };
        assert_eq!(r.value(0).unwrap().0, Value::F64s(vec![1.0, 2.0, 3.0]));
        // Saying it is longer than it opens to is refused, and so is a file cut short.
        value[1] = 4;
        let mut r = Binary { b: &value, wide: false, nodes: 0, opened: 0 };
        assert!(r.value(0).is_err());
        let whole = write_binary(&square());
        for cut in [30, 60, 120, whole.len() / 2] {
            assert!(read(&whole[..cut]).and_then(|n| mesh(&n)).is_err(), "{cut}");
        }
        assert!(read(b"; FBX 7.4.0\nObjects: {\n Geometry: 1, \"x\" {\n").and_then(|n| mesh(&n)).is_err());
    }
}
