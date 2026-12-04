//! Reading 3D models made in other programs into a plain triangle mesh: mannequins and trims
//! (buttons, zipper pulls) arrive as Wavefront OBJ, STL, PLY or glTF 2.0. Each reader is written
//! from the format's public specification.
//!
//! A model file is never trusted. Every index is checked against the vertex count, every offset
//! against the buffer, and every count against what the remaining bytes could hold before memory
//! is set aside for it, so a hundred-byte file cannot ask for gigabytes. Coordinates that are not
//! finite numbers are refused. Reading is all or nothing, and the same bytes always give the same
//! mesh.
//!
//! Positions stay in the file's own units and axes: scaling and turning a model to suit the
//! fitting room is the caller's decision. A file that is well formed but holds no faces (a point
//! cloud, say) reads as a mesh without triangles; `TriMesh::is_empty` tells.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::json::Json;
use crate::math::{v3, Vec3};

/// A model with more vertices than this is refused as too large.
pub const MAX_VERTICES: usize = 4_000_000;
/// A model with more triangles than this is refused as too large.
pub const MAX_TRIANGLES: usize = 8_000_000;

/// Triangles over shared vertices. Meshes that come out of `read` and `from_bytes` have finite
/// positions, indices inside `positions`, and no triangle that names the same vertex twice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TriMesh {
    /// In the file's own units and axes.
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Obj,
    Stl,
    Ply,
    /// Both the JSON form (`.gltf`) and the binary container (`.glb`).
    Gltf,
    /// Binary and text, read in `fbx`.
    Fbx,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Obj => "OBJ",
            Format::Stl => "STL",
            Format::Ply => "PLY",
            Format::Gltf => "glTF",
            Format::Fbx => "FBX",
        }
    }
}

/// Why a model could not be read: one plain sentence naming the format, the place (a line for text
/// formats, a byte offset for binary ones) and what was wrong there.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshError {
    pub message: String,
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MeshError {}

/// Where in a file something went wrong.
#[derive(Clone, Copy)]
enum At<'a> {
    File,
    Line(usize),
    Byte(usize),
    /// A named part of a structured document, such as `accessors[3]`.
    Item(&'a str),
}

fn fail(format: &str, at: At<'_>, what: impl std::fmt::Display) -> MeshError {
    let message = match at {
        At::File => format!("{format}: {what}"),
        At::Line(n) => format!("{format}, line {n}: {what}"),
        At::Byte(n) => format!("{format}, byte {n}: {what}"),
        At::Item(item) => format!("{format}, {item}: {what}"),
    };
    MeshError { message }
}

fn too_many_vertices(format: &str, at: At<'_>) -> MeshError {
    fail(format, at, format!("the model is too large: more than {MAX_VERTICES} vertices"))
}

fn too_many_triangles(format: &str, at: At<'_>) -> MeshError {
    fail(format, at, format!("the model is too large: more than {MAX_TRIANGLES} triangles"))
}

/// The start of a piece of a file, made safe to put in a message.
fn show(text: &[u8]) -> String {
    String::from_utf8_lossy(text).chars().filter(|c| !c.is_control()).take(40).collect()
}

const MESH_MAGIC: &[u8; 8] = b"CCMESH1\0";
const MESH_DATA: &str = "mesh data";

impl TriMesh {
    /// The lowest and highest corner of the box around every position, whether a triangle uses it
    /// or not. A mesh without positions gives a zero box at the origin.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let Some(&first) = self.positions.first() else {
            return (Vec3::ZERO, Vec3::ZERO);
        };
        self.positions.iter().fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }

    /// True when there is nothing to show or to collide with: no triangles.
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// Drops the positions no triangle uses and renumbers the triangles; the positions that stay
    /// keep their order.
    pub fn remove_unused_vertices(&mut self) {
        let count = self.positions.len();
        // The fields are public, so a mesh built by hand may point past its positions. Such a
        // triangle goes: after renumbering it could silently name a vertex it never meant.
        self.triangles.retain(|t| t.iter().all(|&i| (i as usize) < count));
        let mut used = vec![false; count];
        for &i in self.triangles.iter().flatten() {
            used[i as usize] = true;
        }
        let mut renumbered = vec![0u32; count];
        let mut kept = 0usize;
        for (i, &keep) in used.iter().enumerate() {
            if keep {
                renumbered[i] = kept as u32;
                self.positions[kept] = self.positions[i];
                kept += 1;
            }
        }
        self.positions.truncate(kept);
        for i in self.triangles.iter_mut().flatten() {
            *i = renumbered[*i as usize];
        }
    }

    /// The mesh as compact little-endian bytes: `CCMESH1\0`, the vertex count and the triangle
    /// count as `u32`, then `f32` x y z per vertex and `u32` a b c per triangle.
    pub fn to_bytes(&self) -> Vec<u8> {
        // A mesh too big for the counts gets counts that do not match its length, and
        // `from_bytes` refuses it; quietly wrapping round would describe a different mesh.
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
        let mut out = Vec::with_capacity(16 + 12 * (self.positions.len() + self.triangles.len()));
        out.extend_from_slice(MESH_MAGIC);
        out.extend_from_slice(&count(self.positions.len()));
        out.extend_from_slice(&count(self.triangles.len()));
        for p in &self.positions {
            for c in [p.x, p.y, p.z] {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        for &i in self.triangles.iter().flatten() {
            out.extend_from_slice(&i.to_le_bytes());
        }
        out
    }

    /// Reads what `to_bytes` wrote, with the same suspicion as any other file: the bytes may have
    /// been cached on a disk or sent across a network since.
    pub fn from_bytes(bytes: &[u8]) -> Result<TriMesh, MeshError> {
        if bytes.len() < 16 || !bytes.starts_with(MESH_MAGIC) {
            let what = "this is not Looma mesh data (it does not start with CCMESH1 and two counts)";
            return Err(fail(MESH_DATA, At::Byte(0), what));
        }
        let vertices = le_u32(bytes, 8).unwrap_or(0) as usize;
        let triangles = le_u32(bytes, 12).unwrap_or(0) as usize;
        if vertices > MAX_VERTICES {
            return Err(too_many_vertices(MESH_DATA, At::Byte(8)));
        }
        if triangles > MAX_TRIANGLES {
            return Err(too_many_triangles(MESH_DATA, At::Byte(12)));
        }
        // Within the limits the sum cannot overflow, and nothing is allocated until the length
        // is known to match.
        let need = 16 + 12 * (vertices as u64 + triangles as u64);
        if bytes.len() as u64 != need {
            let what = format!(
                "the header announces {vertices} vertices and {triangles} triangles, which take {need} bytes, \
                 but there are {}",
                bytes.len()
            );
            return Err(fail(MESH_DATA, At::Byte(8), what));
        }
        let cut = |at: usize| fail(MESH_DATA, At::Byte(at), "the data ends early");
        let mut out = Builder::new(MESH_DATA);
        out.mesh.positions.reserve(vertices);
        out.mesh.triangles.reserve(triangles);
        for v in 0..vertices {
            let at = 16 + 12 * v;
            out.vertex(le_f32x3(bytes, at).ok_or_else(|| cut(at))?, At::Byte(at))?;
        }
        let first_triangle = 16 + 12 * vertices;
        for t in 0..triangles {
            let at = first_triangle + 12 * t;
            let mut corners = [0u32; 3];
            for (k, corner) in corners.iter_mut().enumerate() {
                let index = le_u32(bytes, at + 4 * k).ok_or_else(|| cut(at))?;
                if index as usize >= vertices {
                    let what = format!("a triangle uses vertex {index}, but there are only {vertices}");
                    return Err(fail(MESH_DATA, At::Byte(at + 4 * k), what));
                }
                *corner = index;
            }
            out.triangle(corners, At::Byte(at))?;
        }
        Ok(out.mesh)
    }
}

/// Which format a file is in: by what it contains first (magic bytes, leading keywords), and by
/// the extension of its name only when the contents do not say.
pub fn detect(name: &str, bytes: &[u8]) -> Option<Format> {
    by_content(bytes).or_else(|| by_extension(name))
}

/// Reads a model file into a triangle mesh. `name` is only used to tell the format when the
/// contents do not.
pub fn read(name: &str, bytes: &[u8]) -> Result<TriMesh, MeshError> {
    if bytes.is_empty() {
        return Err(MeshError { message: "the file is empty".to_string() });
    }
    match detect(name, bytes) {
        Some(Format::Obj) => read_obj(bytes),
        Some(Format::Stl) => read_stl(bytes),
        Some(Format::Ply) => read_ply(bytes),
        Some(Format::Gltf) => read_gltf(bytes),
        Some(Format::Fbx) => crate::fbx::read(bytes).and_then(|nodes| crate::fbx::mesh(&nodes)),
        None => Err(MeshError {
            message: "the file is not a 3D model this program reads (OBJ, STL, PLY, glTF, GLB or FBX)"
                .to_string(),
        }),
    }
}

/// How far into a file `detect` looks for the first OBJ statement: a long comment header is
/// common, megabytes of it are not.
const SNIFF: usize = 64 * 1024;

fn by_content(bytes: &[u8]) -> Option<Format> {
    if crate::fbx::is_fbx(bytes) {
        return Some(Format::Fbx);
    }
    if bytes.starts_with(b"glTF") {
        return Some(Format::Gltf);
    }
    if bytes.starts_with(b"ply") && matches!(bytes.get(3), Some(b'\n' | b'\r' | b' ')) {
        return Some(Format::Ply);
    }
    // A binary STL has no magic, but its length follows exactly from its triangle count. No text
    // file passes by accident: four characters of text read as a count announce gigabytes.
    if binary_stl_triangles(bytes).is_some() {
        return Some(Format::Stl);
    }
    let text = text_start(bytes);
    if text.starts_with(b"{") {
        return Some(Format::Gltf);
    }
    if starts_with_word(text, b"solid") {
        return Some(Format::Stl);
    }
    // OBJ has no signature either, only statements. The first line that is not blank or a
    // comment decides.
    let head = &bytes[..bytes.len().min(SNIFF)];
    let first = Lines::new(head).map(|(_, line)| text_start(line)).find(|l| !l.is_empty() && l[0] != b'#')?;
    is_obj_statement(first).then_some(Format::Obj)
}

/// Whether a line is one of the statements OBJ files open with, complete with an argument. The
/// keywords are one or two letters, so a bare "g" or "s" proves nothing: it is also how a cut
/// "glTF" or "solid" starts, and then the name of the file is the better guide.
fn is_obj_statement(line: &[u8]) -> bool {
    if line.iter().any(|&b| is_binary(b)) {
        return false;
    }
    let mut words = line.split(|b| b.is_ascii_whitespace()).filter(|w| !w.is_empty());
    let (Some(keyword), Some(argument)) = (words.next(), words.next()) else {
        return false;
    };
    match keyword {
        b"v" | b"vt" | b"vn" | b"vp" => parse_f32(argument).is_some(),
        b"f" => argument.first().is_some_and(|&b| b == b'-' || b.is_ascii_digit()),
        b"o" | b"g" | b"s" | b"mtllib" | b"usemtl" => true,
        _ => false,
    }
}

/// A byte no text file holds: a control character other than white space and the Ctrl-Z that
/// old DOS programs end their files with.
fn is_binary(b: u8) -> bool {
    b < 0x20 && !matches!(b, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | 0x1A)
}

fn by_extension(name: &str) -> Option<Format> {
    let (_, extension) = name.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "obj" => Some(Format::Obj),
        "stl" => Some(Format::Stl),
        "ply" => Some(Format::Ply),
        "gltf" | "glb" => Some(Format::Gltf),
        "fbx" => Some(Format::Fbx),
        _ => None,
    }
}

/// Text editors on Windows put a UTF-8 byte order mark in front of a file; it is not part of it.
fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

/// The text without a byte order mark and leading white space.
fn text_start(bytes: &[u8]) -> &[u8] {
    let text = without_bom(bytes);
    let blank = text.iter().take_while(|b| b.is_ascii_whitespace()).count();
    &text[blank..]
}

fn starts_with_word(text: &[u8], word: &[u8]) -> bool {
    text.len() >= word.len()
        && text[..word.len()].eq_ignore_ascii_case(word)
        && text.get(word.len()).is_none_or(|b| b.is_ascii_whitespace())
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let raw = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(raw.try_into().ok()?))
}

fn le_f32x3(bytes: &[u8], at: usize) -> Option<[f32; 3]> {
    let raw = bytes.get(at..at.checked_add(12)?)?;
    let mut p = [0.0f32; 3];
    for (c, four) in p.iter_mut().zip(raw.chunks_exact(4)) {
        *c = f32::from_le_bytes(four.try_into().ok()?);
    }
    Some(p)
}

fn parse_f32(word: &[u8]) -> Option<f32> {
    std::str::from_utf8(word).ok()?.parse().ok()
}

fn parse_f64(word: &[u8]) -> Option<f64> {
    std::str::from_utf8(word).ok()?.parse().ok()
}

/// Collects a mesh for one reader and enforces what holds for every format: finite coordinates,
/// the size limits, and no triangle that names a vertex twice.
struct Builder {
    format: &'static str,
    mesh: TriMesh,
}

impl Builder {
    fn new(format: &'static str) -> Builder {
        Builder { format, mesh: TriMesh::default() }
    }

    fn vertex(&mut self, p: [f32; 3], at: At<'_>) -> Result<u32, MeshError> {
        if !p.iter().all(|c| c.is_finite()) {
            return Err(fail(self.format, at, "a vertex coordinate is not a finite number"));
        }
        if self.mesh.positions.len() >= MAX_VERTICES {
            return Err(too_many_vertices(self.format, at));
        }
        self.mesh.positions.push(v3(p[0], p[1], p[2]));
        Ok((self.mesh.positions.len() - 1) as u32)
    }

    /// Adds a triangle whose indices the caller has checked. One with two equal corners has no
    /// area and is left out without complaint: exporters write them all the time.
    fn triangle(&mut self, t: [u32; 3], at: At<'_>) -> Result<(), MeshError> {
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            return Ok(());
        }
        if self.mesh.triangles.len() >= MAX_TRIANGLES {
            return Err(too_many_triangles(self.format, at));
        }
        self.mesh.triangles.push(t);
        Ok(())
    }
}

/// Cuts a polygon into triangles that all share its first corner, as the corners arrive, so a
/// polygon of any size needs no memory of its own.
#[derive(Default)]
struct Fan {
    first: Option<u32>,
    last: Option<u32>,
}

impl Fan {
    fn corner(&mut self, out: &mut Builder, index: u32, at: At<'_>) -> Result<(), MeshError> {
        match (self.first, self.last) {
            (None, _) => self.first = Some(index),
            (Some(_), None) => self.last = Some(index),
            (Some(first), Some(last)) => {
                out.triangle([first, last, index], at)?;
                self.last = Some(index);
            }
        }
        Ok(())
    }
}

/// The lines of a text file with their numbers (from 1), whatever the line endings: `\n`, `\r\n`
/// or a lone `\r`.
struct Lines<'a> {
    s: &'a [u8],
    i: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn new(s: &'a [u8]) -> Lines<'a> {
        Lines { s, i: 0, line: 0 }
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = (usize, &'a [u8]);

    fn next(&mut self) -> Option<(usize, &'a [u8])> {
        if self.i >= self.s.len() {
            return None;
        }
        let rest = &self.s[self.i..];
        let end = rest.iter().position(|&b| b == b'\n' || b == b'\r').unwrap_or(rest.len());
        let ending = match &rest[end..] {
            [b'\r', b'\n', ..] => 2,
            [_, ..] => 1,
            [] => 0,
        };
        self.i += end + ending;
        self.line += 1;
        Some((self.line, &rest[..end]))
    }
}

/// The words of a text file, separated by any white space, with the line each one is on.
struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
    /// The line of the word returned last.
    line: usize,
}

impl<'a> Tokens<'a> {
    fn token(&mut self) -> Option<&'a [u8]> {
        while let Some(&b) = self.s.get(self.i) {
            if !b.is_ascii_whitespace() {
                break;
            }
            // A `\r\n` pair counts once: its `\r` is left to the `\n`.
            if b == b'\n' || (b == b'\r' && self.s.get(self.i + 1) != Some(&b'\n')) {
                self.line += 1;
            }
            self.i += 1;
        }
        let start = self.i;
        while self.s.get(self.i).is_some_and(|b| !b.is_ascii_whitespace()) {
            self.i += 1;
        }
        (self.i > start).then(|| &self.s[start..self.i])
    }

    /// Moves to the end of the current line, leaving the line break itself to `token`.
    fn skip_line(&mut self) {
        while self.s.get(self.i).is_some_and(|&b| b != b'\n' && b != b'\r') {
            self.i += 1;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Wavefront OBJ
// ---------------------------------------------------------------------------------------------

const OBJ: &str = "OBJ";

/// The line without its closing backslash, when it ends with one: the statement goes on.
fn before_backslash(line: &[u8]) -> Option<&[u8]> {
    let last = line.iter().rposition(|b| !b.is_ascii_whitespace())?;
    (line[last] == b'\\').then(|| &line[..last])
}

fn read_obj(bytes: &[u8]) -> Result<TriMesh, MeshError> {
    let mut out = Builder::new(OBJ);
    let mut lines = Lines::new(without_bom(bytes));
    let mut joined: Vec<u8> = Vec::new();
    // The highest vertex any face has asked for, and the line that asked. Faces are allowed to
    // come before the vertices they use, so the check waits until the whole file is read.
    let mut highest: Option<(u32, usize)> = None;
    while let Some((number, first)) = lines.next() {
        let at = At::Line(number);
        let mut line = first;
        // A comment that happens to end with a backslash (a Windows path, say) continues nothing.
        let is_comment = text_start(first).starts_with(b"#");
        if let Some(head) = before_backslash(first).filter(|_| !is_comment) {
            joined.clear();
            joined.extend_from_slice(head);
            loop {
                joined.push(b' ');
                let Some((_, part)) = lines.next() else { break };
                match before_backslash(part) {
                    Some(head) => joined.extend_from_slice(head),
                    None => {
                        joined.extend_from_slice(part);
                        break;
                    }
                }
            }
            line = joined.as_slice();
        }
        if let Some(&byte) = line.iter().find(|&&b| is_binary(b)) {
            let what =
                format!("the line holds a control character (byte {byte}): this is not a text OBJ file");
            return Err(fail(OBJ, at, what));
        }
        let line = line.iter().position(|&b| b == b'#').map_or(line, |hash| &line[..hash]);
        let mut words = line.split(|b| b.is_ascii_whitespace()).filter(|w| !w.is_empty());
        match words.next() {
            Some(b"v") => {
                // Anything after x y z (a weight, vertex colours) is of no use here.
                let mut p = [0.0f32; 3];
                for c in p.iter_mut() {
                    let word =
                        words.next().ok_or_else(|| fail(OBJ, at, "a vertex needs three coordinates"))?;
                    *c = parse_f32(word)
                        .ok_or_else(|| fail(OBJ, at, format!("\"{}\" is not a number", show(word))))?;
                }
                out.vertex(p, at)?;
            }
            Some(b"f") => {
                let defined = out.mesh.positions.len() as i64;
                let mut fan = Fan::default();
                let mut corners = 0usize;
                for word in words {
                    // `7`, `7/2`, `7//3` and `7/2/3` all start with the vertex; the texture
                    // coordinate and the normal after it are not used.
                    let vertex = word.split(|&b| b == b'/').next().unwrap_or(word);
                    let n: i64 = std::str::from_utf8(vertex)
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .ok_or_else(|| fail(OBJ, at, format!("\"{}\" is not a vertex number", show(word))))?;
                    // Vertices count from 1; a negative number counts back from the last vertex
                    // defined so far.
                    let index = match n {
                        0 => return Err(fail(OBJ, at, "vertex numbers start at 1, 0 is not one")),
                        n if n > 0 => n - 1,
                        n => defined + n,
                    };
                    if index < 0 {
                        let what = format!(
                            "the face uses vertex {n}, which counts back past the first of the {defined} \
                             vertices so far"
                        );
                        return Err(fail(OBJ, at, what));
                    }
                    if index >= MAX_VERTICES as i64 {
                        let what =
                            format!("the face uses vertex {n}, beyond the {MAX_VERTICES} a model may have");
                        return Err(fail(OBJ, at, what));
                    }
                    let index = index as u32;
                    if highest.is_none_or(|(h, _)| index > h) {
                        highest = Some((index, number));
                    }
                    fan.corner(&mut out, index, at)?;
                    corners += 1;
                }
                if corners < 3 {
                    return Err(fail(OBJ, at, "a face needs at least three vertices"));
                }
            }
            // Texture coordinates, normals, materials, groups, smoothing, lines, curves: not ours.
            _ => {}
        }
    }
    if let Some((index, line)) = highest {
        let count = out.mesh.positions.len();
        if index as usize >= count {
            let what = format!("the face uses vertex {}, but the file has only {count} vertices", index + 1);
            return Err(fail(OBJ, At::Line(line), what));
        }
    }
    Ok(out.mesh)
}

// ---------------------------------------------------------------------------------------------
// STL
// ---------------------------------------------------------------------------------------------

const STL: &str = "STL";
const STL_BINARY: &str = "binary STL";
const STL_TEXT: &str = "text STL";

/// The triangle count of a binary STL, when the file's length is exactly what that count needs
/// (an 80-byte header, the count, and 50 bytes per triangle).
fn binary_stl_triangles(bytes: &[u8]) -> Option<usize> {
    let count = le_u32(bytes, 80)? as u64;
    (bytes.len() as u64 == 84 + 50 * count).then_some(count as usize)
}

fn read_stl(bytes: &[u8]) -> Result<TriMesh, MeshError> {
    // The first word settles nothing: plenty of binary files start their header with "solid".
    // The length does, so it is asked first.
    if let Some(triangles) = binary_stl_triangles(bytes) {
        return read_stl_binary(bytes, triangles);
    }
    // A text file has no zero bytes; the count of a binary one nearly always holds some, and so
    // does a header padded out to its 80 bytes.
    let head = &bytes[..bytes.len().min(512)];
    if starts_with_word(text_start(bytes), b"solid") && !head.contains(&0) {
        return read_stl_text(bytes);
    }
    match le_u32(bytes, 80) {
        Some(count) => {
            let what = format!(
                "the header announces {count} triangles, which take a file of {} bytes, but this one has {}",
                84 + 50 * count as u64,
                bytes.len()
            );
            Err(fail(STL_BINARY, At::Byte(80), what))
        }
        None => {
            let what = "the file is too short: a binary STL starts with 84 bytes, a text one with \"solid\"";
            Err(fail(STL, At::Byte(bytes.len()), what))
        }
    }
}

/// STL repeats every corner in every triangle that touches it. This gives corners that are
/// bit for bit the same one shared vertex, numbered in the order they first appear.
#[derive(Default)]
struct Welder {
    // Keyed by the bits of the floats, never by the floats, and only ever looked up: the order
    // of the result comes from the file, not from the map.
    seen: HashMap<[u32; 3], u32>,
}

impl Welder {
    fn vertex(&mut self, out: &mut Builder, p: [f32; 3], at: At<'_>) -> Result<u32, MeshError> {
        // Adding zero turns -0.0 into 0.0 and changes nothing else: the two are the same place
        // and must not become two vertices with a crack between them.
        let p = p.map(|c| c + 0.0);
        let key = p.map(f32::to_bits);
        if let Some(&index) = self.seen.get(&key) {
            return Ok(index);
        }
        let index = out.vertex(p, at)?;
        self.seen.insert(key, index);
        Ok(index)
    }
}

fn read_stl_binary(bytes: &[u8], triangles: usize) -> Result<TriMesh, MeshError> {
    if triangles > MAX_TRIANGLES {
        return Err(too_many_triangles(STL_BINARY, At::Byte(80)));
    }
    let mut out = Builder::new(STL_BINARY);
    let mut weld = Welder::default();
    // The count has been checked against the file's length, so this cannot be asked to
    // reserve more than the file could hold.
    out.mesh.triangles.reserve(triangles);
    for t in 0..triangles {
        // Each record: a normal (not used: it follows from the corners), three corners, and
        // two bytes of "attribute".
        let record = 84 + 50 * t;
        let mut corners = [0u32; 3];
        for (k, corner) in corners.iter_mut().enumerate() {
            let at = record + 12 + 12 * k;
            let p = le_f32x3(bytes, at)
                .ok_or_else(|| fail(STL_BINARY, At::Byte(at), "the file ends inside a triangle"))?;
            *corner = weld.vertex(&mut out, p, At::Byte(at))?;
        }
        out.triangle(corners, At::Byte(record))?;
    }
    Ok(out.mesh)
}

fn stl_word(t: &mut Tokens<'_>, word: &str) -> Result<(), MeshError> {
    match t.token() {
        Some(w) if w.eq_ignore_ascii_case(word.as_bytes()) => Ok(()),
        Some(w) => {
            let what = format!("\"{word}\" was expected here, not \"{}\"", show(w));
            Err(fail(STL_TEXT, At::Line(t.line), what))
        }
        None => {
            let what = format!("the file ends where \"{word}\" was expected: it is cut short");
            Err(fail(STL_TEXT, At::Line(t.line), what))
        }
    }
}

fn read_stl_text(bytes: &[u8]) -> Result<TriMesh, MeshError> {
    let cut_short =
        |line: usize| fail(STL_TEXT, At::Line(line), "the file ends before \"endsolid\": it is cut short");
    let mut out = Builder::new(STL_TEXT);
    let mut weld = Welder::default();
    let mut t = Tokens { s: without_bom(bytes), i: 0, line: 1 };
    // Some programs write several solids one after the other; they become one mesh.
    while let Some(word) = t.token() {
        if !word.eq_ignore_ascii_case(b"solid") {
            let what = format!("\"solid\" was expected here, not \"{}\"", show(word));
            return Err(fail(STL_TEXT, At::Line(t.line), what));
        }
        // The rest of the line is the solid's name, which may be anything.
        t.skip_line();
        loop {
            let word = t.token().ok_or_else(|| cut_short(t.line))?;
            if word.eq_ignore_ascii_case(b"endsolid") {
                t.skip_line();
                break;
            }
            if !word.eq_ignore_ascii_case(b"facet") {
                let what = format!("\"facet\" or \"endsolid\" was expected here, not \"{}\"", show(word));
                return Err(fail(STL_TEXT, At::Line(t.line), what));
            }
            stl_word(&mut t, "normal")?;
            // The normal is skipped unread: it follows from the corners, and files in the wild
            // carry "nan" there for triangles without area.
            for _ in 0..3 {
                t.token().ok_or_else(|| cut_short(t.line))?;
            }
            stl_word(&mut t, "outer")?;
            stl_word(&mut t, "loop")?;
            let mut corners = [0u32; 3];
            for corner in corners.iter_mut() {
                stl_word(&mut t, "vertex")?;
                let mut p = [0.0f32; 3];
                for c in p.iter_mut() {
                    let word = t.token().ok_or_else(|| cut_short(t.line))?;
                    *c = parse_f32(word).ok_or_else(|| {
                        fail(STL_TEXT, At::Line(t.line), format!("\"{}\" is not a number", show(word)))
                    })?;
                }
                *corner = weld.vertex(&mut out, p, At::Line(t.line))?;
            }
            stl_word(&mut t, "endloop")?;
            stl_word(&mut t, "endfacet")?;
            out.triangle(corners, At::Line(t.line))?;
        }
    }
    Ok(out.mesh)
}

// ---------------------------------------------------------------------------------------------
// PLY
// ---------------------------------------------------------------------------------------------

const PLY: &str = "PLY";

#[derive(Clone, Copy, PartialEq)]
enum PlyEncoding {
    Ascii,
    Little,
    Big,
}

#[derive(Clone, Copy, PartialEq)]
enum Scalar {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Scalar {
    /// Both generations of type names are in use: `uchar` and `uint8`, `float` and `float32`.
    fn named(word: &[u8]) -> Option<Scalar> {
        Some(match word {
            b"char" | b"int8" => Scalar::I8,
            b"uchar" | b"uint8" => Scalar::U8,
            b"short" | b"int16" => Scalar::I16,
            b"ushort" | b"uint16" => Scalar::U16,
            b"int" | b"int32" => Scalar::I32,
            b"uint" | b"uint32" => Scalar::U32,
            b"float" | b"float32" => Scalar::F32,
            b"double" | b"float64" => Scalar::F64,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Scalar::I8 | Scalar::U8 => 1,
            Scalar::I16 | Scalar::U16 => 2,
            Scalar::I32 | Scalar::U32 | Scalar::F32 => 4,
            Scalar::F64 => 8,
        }
    }

    fn is_float(self) -> bool {
        matches!(self, Scalar::F32 | Scalar::F64)
    }

    /// The value as an `f64`, which holds every one of these types exactly.
    fn decode(self, raw: &[u8], big_endian: bool) -> Option<f64> {
        let size = self.size();
        if raw.len() != size {
            return None;
        }
        // Turning a big-endian value round first leaves one way of reading instead of two.
        let mut b = [0u8; 8];
        for (i, &byte) in raw.iter().enumerate() {
            b[if big_endian { size - 1 - i } else { i }] = byte;
        }
        Some(match self {
            Scalar::I8 => b[0] as i8 as f64,
            Scalar::U8 => b[0] as f64,
            Scalar::I16 => i16::from_le_bytes([b[0], b[1]]) as f64,
            Scalar::U16 => u16::from_le_bytes([b[0], b[1]]) as f64,
            Scalar::I32 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            Scalar::U32 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            Scalar::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            Scalar::F64 => f64::from_le_bytes(b),
        })
    }
}

#[derive(Clone, Copy)]
enum PlyKind {
    Scalar(Scalar),
    List { count: Scalar, item: Scalar },
}

struct PlyProperty<'a> {
    name: &'a [u8],
    kind: PlyKind,
}

struct PlyElement<'a> {
    name: &'a [u8],
    /// How many rows the header announces.
    count: u64,
    properties: Vec<PlyProperty<'a>>,
    /// The header line that declares it.
    line: usize,
}

struct PlyHeader<'a> {
    encoding: PlyEncoding,
    elements: Vec<PlyElement<'a>>,
    /// Offset of the first byte after the header.
    body: usize,
    /// The number of the `end_header` line.
    lines: usize,
}

fn ply_header(bytes: &[u8]) -> Result<PlyHeader<'_>, MeshError> {
    let mut lines = Lines::new(bytes);
    let mut started = false;
    let mut ended = false;
    let mut encoding = None;
    let mut elements: Vec<PlyElement<'_>> = Vec::new();
    for (number, line) in lines.by_ref() {
        let at = At::Line(number);
        let mut words = line.split(|b| b.is_ascii_whitespace()).filter(|w| !w.is_empty());
        let Some(keyword) = words.next() else { continue };
        if !started {
            if keyword != b"ply" {
                return Err(fail(PLY, at, "the file does not start with the word \"ply\""));
            }
            started = true;
            continue;
        }
        let scalar = |word: Option<&[u8]>| {
            let word = word.unwrap_or(b"");
            Scalar::named(word)
                .ok_or_else(|| fail(PLY, at, format!("\"{}\" is not a number type", show(word))))
        };
        match keyword {
            b"format" => {
                encoding = Some(match words.next() {
                    Some(b"ascii") => PlyEncoding::Ascii,
                    Some(b"binary_little_endian") => PlyEncoding::Little,
                    Some(b"binary_big_endian") => PlyEncoding::Big,
                    other => {
                        let what = format!(
                            "\"{}\" is not an encoding this program knows (ascii, binary_little_endian, \
                             binary_big_endian)",
                            show(other.unwrap_or(b""))
                        );
                        return Err(fail(PLY, at, what));
                    }
                });
            }
            b"comment" | b"obj_info" => {}
            b"element" => {
                let name = words.next();
                let count = words.next().and_then(|w| std::str::from_utf8(w).ok()?.parse::<u64>().ok());
                let (Some(name), Some(count)) = (name, count) else {
                    return Err(fail(
                        PLY,
                        at,
                        "an element needs a name and a count, as in \"element vertex 8\"",
                    ));
                };
                if elements.iter().any(|e| e.name == name) {
                    return Err(fail(PLY, at, format!("the element \"{}\" is declared twice", show(name))));
                }
                elements.push(PlyElement { name, count, properties: Vec::new(), line: number });
            }
            b"property" => {
                let Some(element) = elements.last_mut() else {
                    return Err(fail(PLY, at, "a property comes before any element"));
                };
                let first = words.next();
                let kind = if matches!(first, Some(b"list")) {
                    let count = scalar(words.next())?;
                    if count.is_float() {
                        return Err(fail(PLY, at, "the length of a list cannot be a fractional type"));
                    }
                    PlyKind::List { count, item: scalar(words.next())? }
                } else {
                    PlyKind::Scalar(scalar(first)?)
                };
                let name = words.next().ok_or_else(|| fail(PLY, at, "a property needs a name"))?;
                element.properties.push(PlyProperty { name, kind });
            }
            b"end_header" => {
                ended = true;
                break;
            }
            other => return Err(fail(PLY, at, format!("\"{}\" is not a header line", show(other)))),
        }
    }
    if !ended {
        let what =
            "the header never ends (there is no \"end_header\" line): the file is cut short or is not a PLY";
        return Err(fail(PLY, At::Line(lines.line.max(1)), what));
    }
    let encoding = encoding.ok_or_else(|| fail(PLY, At::File, "the header has no \"format\" line"))?;
    Ok(PlyHeader { encoding, elements, body: lines.i, lines: lines.line })
}

/// The part of a PLY after its header, read value by value in whichever encoding it is.
struct PlyBody<'a> {
    bytes: &'a [u8],
    encoding: PlyEncoding,
    /// Where the next binary value starts.
    pos: usize,
    /// The reader of an ASCII body.
    text: Tokens<'a>,
}

impl PlyBody<'_> {
    fn is_text(&self) -> bool {
        self.encoding == PlyEncoding::Ascii
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(if self.is_text() { self.text.i } else { self.pos })
    }

    /// Where the row that started at binary offset `start`, and has just been read, is.
    fn row(&self, start: usize) -> At<'static> {
        if self.is_text() {
            At::Line(self.text.line)
        } else {
            At::Byte(start)
        }
    }

    fn number(&mut self, ty: Scalar, what: &str) -> Result<f64, MeshError> {
        if self.is_text() {
            let word = self.text.token().ok_or_else(|| {
                fail(PLY, At::Line(self.text.line), format!("the file ends in the middle of {what}"))
            })?;
            return parse_f64(word).ok_or_else(|| {
                fail(PLY, At::Line(self.text.line), format!("\"{}\" is not a number", show(word)))
            });
        }
        let big_endian = self.encoding == PlyEncoding::Big;
        let value = self
            .pos
            .checked_add(ty.size())
            .and_then(|end| self.bytes.get(self.pos..end))
            .and_then(|raw| ty.decode(raw, big_endian))
            .ok_or_else(|| {
                fail(PLY, At::Byte(self.bytes.len()), format!("the file ends in the middle of {what}"))
            })?;
        self.pos += ty.size();
        Ok(value)
    }

    fn list_length(&mut self, ty: Scalar, what: &str) -> Result<u64, MeshError> {
        let start = self.pos;
        let n = self.number(ty, what)?;
        if (0.0..=u32::MAX as f64).contains(&n) && n.fract() == 0.0 {
            Ok(n as u64)
        } else {
            Err(fail(PLY, self.row(start), format!("a list cannot have {n} items")))
        }
    }

    fn skip(&mut self, kind: PlyKind, what: &str) -> Result<(), MeshError> {
        match kind {
            PlyKind::Scalar(ty) => self.number(ty, what).map(|_| ()),
            PlyKind::List { count, item } => {
                let n = self.list_length(count, what)?;
                if self.is_text() {
                    // Each step takes a word from the file or fails at its end, so even an
                    // absurd length cannot keep this going.
                    for _ in 0..n {
                        self.number(item, what)?;
                    }
                    return Ok(());
                }
                let end = n
                    .checked_mul(item.size() as u64)
                    .and_then(|length| length.checked_add(self.pos as u64))
                    .filter(|&end| end <= self.bytes.len() as u64)
                    .ok_or_else(|| {
                        let what = format!("the file ends in the middle of {what}");
                        fail(PLY, At::Byte(self.bytes.len()), what)
                    })?;
                self.pos = end as usize;
                Ok(())
            }
        }
    }
}

fn read_ply(bytes: &[u8]) -> Result<TriMesh, MeshError> {
    let header = ply_header(bytes)?;
    let named = |name: &[u8]| header.elements.iter().find(|e| e.name == name);
    let vertex = named(b"vertex").ok_or_else(|| fail(PLY, At::File, "the file has no \"vertex\" element"))?;
    if vertex.count > MAX_VERTICES as u64 {
        return Err(too_many_vertices(PLY, At::Line(vertex.line)));
    }
    let axis = |name: &[u8]| {
        vertex
            .properties
            .iter()
            .position(|p| p.name == name && matches!(p.kind, PlyKind::Scalar(_)))
            .ok_or_else(|| {
                let what = format!("the vertex element has no \"{}\" coordinate", show(name));
                fail(PLY, At::Line(vertex.line), what)
            })
    };
    let axes = [axis(b"x")?, axis(b"y")?, axis(b"z")?];
    if named(b"face").is_none() {
        if let Some(strips) = named(b"tristrips") {
            let what = "the faces are stored as triangle strips (\"tristrips\"), which are not supported; \
                        export the model with plain faces";
            return Err(fail(PLY, At::Line(strips.line), what));
        }
    }

    let text = Tokens { s: bytes, i: header.body, line: header.lines + 1 };
    let mut body = PlyBody { bytes, encoding: header.encoding, pos: header.body, text };
    let mut out = Builder::new(PLY);
    for element in &header.elements {
        // Rows without properties take no room in the file. Walking them anyway would let a
        // header that announces billions of them keep the reader busy for hours.
        if element.properties.is_empty() {
            continue;
        }
        // Before any row is read or any memory reserved: could the rest of the file hold this
        // many rows at all? In text every value takes a character and a separator, except
        // perhaps the very last of the file.
        let smallest: u64 = element
            .properties
            .iter()
            .map(|p| match p.kind {
                _ if body.is_text() => 2,
                PlyKind::Scalar(ty) => ty.size() as u64,
                PlyKind::List { count, .. } => count.size() as u64,
            })
            .sum();
        let room = body.remaining() as u64 + u64::from(body.is_text());
        if element.count.checked_mul(smallest).is_none_or(|need| need > room) {
            let what = format!(
                "the header announces {} rows of \"{}\", more than the rest of the file could hold",
                element.count,
                show(element.name)
            );
            return Err(fail(PLY, At::Line(element.line), what));
        }
        let what = format!("the \"{}\" rows", show(element.name));
        match element.name {
            b"vertex" => ply_vertices(&mut body, element, axes, &mut out, &what)?,
            b"face" => ply_faces(&mut body, element, vertex.count, &mut out, &what)?,
            _ => {
                for _ in 0..element.count {
                    for property in &element.properties {
                        body.skip(property.kind, &what)?;
                    }
                }
            }
        }
    }
    Ok(out.mesh)
}

fn ply_vertices(
    body: &mut PlyBody<'_>,
    element: &PlyElement<'_>,
    axes: [usize; 3],
    out: &mut Builder,
    what: &str,
) -> Result<(), MeshError> {
    // The caller has checked the count against the limit and against the size of the file.
    out.mesh.positions.reserve(element.count as usize);
    for _ in 0..element.count {
        let start = body.pos;
        let mut p = [0.0f32; 3];
        for (k, property) in element.properties.iter().enumerate() {
            match property.kind {
                PlyKind::Scalar(ty) => {
                    let value = body.number(ty, what)?;
                    if let Some(axis) = axes.iter().position(|&a| a == k) {
                        // A double too large for an `f32` becomes infinite here, and is refused
                        // with the other non-finite coordinates.
                        p[axis] = value as f32;
                    }
                }
                list => body.skip(list, what)?,
            }
        }
        out.vertex(p, body.row(start))?;
    }
    Ok(())
}

fn ply_faces(
    body: &mut PlyBody<'_>,
    element: &PlyElement<'_>,
    vertices: u64,
    out: &mut Builder,
    what: &str,
) -> Result<(), MeshError> {
    let is_indices = |p: &PlyProperty<'_>| {
        (p.name == b"vertex_indices" || p.name == b"vertex_index") && matches!(p.kind, PlyKind::List { .. })
    };
    let Some(indices) = element.properties.iter().position(is_indices) else {
        let what = "the face element has no \"vertex_indices\" list";
        return Err(fail(PLY, At::Line(element.line), what));
    };
    if matches!(element.properties[indices].kind, PlyKind::List { item, .. } if item.is_float()) {
        let what = "the \"vertex_indices\" of the faces are of a fractional type; they must be whole numbers";
        return Err(fail(PLY, At::Line(element.line), what));
    }
    for _ in 0..element.count {
        let start = body.pos;
        for (k, property) in element.properties.iter().enumerate() {
            match property.kind {
                PlyKind::List { count, item } if k == indices => {
                    let corners = body.list_length(count, what)?;
                    let mut fan = Fan::default();
                    // Every corner is taken from the file or fails at its end: the length is
                    // never trusted with memory or with time.
                    for _ in 0..corners {
                        let v = body.number(item, what)?;
                        // The vertices may come later in the file than the faces; the count
                        // from the header is binding either way, since the vertex rows are
                        // read in full or the file is refused.
                        if !((0.0..vertices as f64).contains(&v) && v.fract() == 0.0) {
                            let what = format!(
                                "a face uses vertex {v}, but the file has {vertices} (numbered from 0)"
                            );
                            return Err(fail(PLY, body.row(start), what));
                        }
                        fan.corner(out, v as u32, body.row(start))?;
                    }
                }
                other => body.skip(other, what)?,
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// glTF 2.0
// ---------------------------------------------------------------------------------------------

const GLTF: &str = "glTF";
const GLB: &str = "GLB";

const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;

const UNSIGNED_BYTE: u64 = 5121;
const UNSIGNED_SHORT: u64 = 5123;
const UNSIGNED_INT: u64 = 5125;
const FLOAT: u64 = 5126;

/// How many triangles (kept or dropped) and primitives the glTF reader will look at. Every other
/// format is bounded by its size: each triangle takes bytes. A glTF scene can place one mesh on
/// any number of nodes, so a small file could otherwise keep the reader busy for hours. No model
/// within the limits comes near this.
const GLTF_WORK_LIMIT: usize = 2 * MAX_TRIANGLES;

const DRACO: &str = "the model is compressed with Draco (KHR_draco_mesh_compression), which is not \
                     supported; export it without compression";
const MESHOPT: &str = "the model is compressed with meshopt (EXT_meshopt_compression), which is not \
                       supported; export it without compression";

mod skin;
pub use skin::{read_skin, skin_limit, FileJoint, FileSkin};

/// A 4x4 matrix as glTF writes it: column after column.
type Mat4 = [f64; 16];

const IDENTITY: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0; 16];
    for column in 0..4 {
        for row in 0..4 {
            out[column * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum();
        }
    }
    out
}

/// The matrix applied to a point. Node transforms are affine, so the last row plays no part.
fn mat_point(m: &Mat4, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|row| m[row] * p[0] + m[4 + row] * p[1] + m[8 + row] * p[2] + m[12 + row])
}

/// Negative when the transform mirrors, which turns every triangle inside out.
fn mat_handedness(m: &Mat4) -> f64 {
    m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2])
        + m[8] * (m[1] * m[6] - m[5] * m[2])
}

/// An optional field that, when present, must be a whole number from 0 up.
fn uint(object: &Json, key: &str, at: &str) -> Result<Option<u64>, MeshError> {
    match object.get(key) {
        None => Ok(None),
        Some(value) => match value.as_i64() {
            Some(n) if n >= 0 => Ok(Some(n as u64)),
            _ => Err(fail(GLTF, At::Item(at), format!("\"{key}\" is not a whole number from 0 up"))),
        },
    }
}

/// A field that must be there, read with `uint`.
fn required(object: &Json, key: &str, at: &str) -> Result<u64, MeshError> {
    uint(object, key, at)?.ok_or_else(|| fail(GLTF, At::Item(at), format!("\"{key}\" is missing")))
}

/// An optional list; absent reads as empty.
fn list<'a>(object: &'a Json, key: &str, at: &str) -> Result<&'a [Json], MeshError> {
    match object.get(key) {
        None => Ok(&[]),
        Some(value) => {
            value.as_array().ok_or_else(|| fail(GLTF, At::Item(at), format!("\"{key}\" is not a list")))
        }
    }
}

/// An optional list of whole numbers from 0 up: the way glTF refers to nodes.
fn index_list(object: &Json, key: &str, at: &str) -> Result<Vec<u64>, MeshError> {
    list(object, key, at)?
        .iter()
        .map(|item| match item.as_i64() {
            Some(n) if n >= 0 => Ok(n as u64),
            _ => Err(fail(GLTF, At::Item(at), format!("\"{key}\" holds something that is not an index"))),
        })
        .collect()
}

/// An optional list of exactly `N` numbers.
fn numbers<const N: usize>(object: &Json, key: &str, at: &str) -> Result<Option<[f64; N]>, MeshError> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    let bad = || fail(GLTF, At::Item(at), format!("\"{key}\" is not a list of {N} numbers"));
    let items = value.as_array().filter(|items| items.len() == N).ok_or_else(bad)?;
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = item.as_f64().ok_or_else(bad)?;
    }
    Ok(Some(out))
}

fn item<T>(items: &[T], index: u64) -> Option<&T> {
    items.get(usize::try_from(index).ok()?)
}

/// What a `.glb` container holds.
struct Glb<'a> {
    json: &'a [u8],
    /// Where the JSON starts in the file, for messages.
    json_offset: usize,
    /// The binary chunk, which is the model's first buffer.
    bin: Option<&'a [u8]>,
}

fn glb_chunks(bytes: &[u8]) -> Result<Glb<'_>, MeshError> {
    let (Some(version), Some(length)) = (le_u32(bytes, 4), le_u32(bytes, 8)) else {
        return Err(fail(GLB, At::Byte(bytes.len()), "the file ends inside its 12-byte header"));
    };
    if version != 2 {
        let what = format!("this is a version {version} container; only version 2 is supported");
        return Err(fail(GLB, At::Byte(4), what));
    }
    let length = length as usize;
    if length > bytes.len() {
        let what = format!(
            "the header says the file is {length} bytes long, but only {} are here: it is cut short",
            bytes.len()
        );
        return Err(fail(GLB, At::Byte(8), what));
    }
    if length < 12 {
        return Err(fail(GLB, At::Byte(8), format!("the header says the file is {length} bytes long")));
    }
    let data = &bytes[..length];
    let mut json = None;
    let mut bin = None;
    let mut pos = 12;
    while pos < data.len() {
        let (Some(size), Some(kind)) = (le_u32(data, pos), le_u32(data, pos + 4)) else {
            return Err(fail(GLB, At::Byte(pos), "the file ends inside the header of a chunk"));
        };
        let start = pos + 8;
        let Some(end) = start.checked_add(size as usize).filter(|&end| end <= data.len()) else {
            let what = format!("a chunk claims {size} bytes, more than the file has left");
            return Err(fail(GLB, At::Byte(pos), what));
        };
        match kind {
            CHUNK_JSON if pos == 12 => json = Some((&data[start..end], start)),
            CHUNK_BIN if bin.is_none() => bin = Some(&data[start..end]),
            // Chunks of other kinds are there to be skipped, says the specification.
            _ => {}
        }
        // Chunks are padded to a multiple of four bytes.
        pos = (end + 3) & !3;
    }
    let (json, json_offset) = json
        .ok_or_else(|| fail(GLB, At::Byte(12), "the first chunk is not the JSON that describes the model"))?;
    Ok(Glb { json, json_offset, bin })
}

fn read_gltf(bytes: &[u8]) -> Result<TriMesh, MeshError> {
    let Glb { json, json_offset, bin } = if bytes.starts_with(b"glTF") {
        glb_chunks(bytes)?
    } else {
        let json = without_bom(bytes);
        // Named .glb or .gltf but neither: say so, rather than complain about its JSON.
        if !text_start(json).starts_with(b"{") {
            let what =
                "the file is neither a .glb (it does not start with \"glTF\") nor a .gltf (it does not \
                        start with \"{\")";
            return Err(fail(GLTF, At::Byte(0), what));
        }
        Glb { json, json_offset: bytes.len() - json.len(), bin: None }
    };
    let text = std::str::from_utf8(json).map_err(|e| {
        let what = "the description of the model is not valid UTF-8 text";
        fail(GLTF, At::Byte(json_offset + e.valid_up_to()), what)
    })?;
    let root = Json::parse(text).map_err(|e| {
        let what =
            format!("the description of the model is not valid JSON: {} (column {})", e.message, e.column);
        fail(GLTF, At::Line(e.line), what)
    })?;
    let document = Gltf::open(&root, bin)?;
    let mut sink = Sink { out: Builder::new(GLTF), work: 0 };
    document.read_scene(&root, &mut sink)?;
    Ok(sink.out.mesh)
}

/// The payload of a base64 `data:` URI; `Some(None)` for a data URI in another encoding, `None`
/// for a URI that points somewhere else.
fn data_uri(uri: &str) -> Option<Option<&str>> {
    let scheme = uri.get(..5)?;
    if !scheme.eq_ignore_ascii_case("data:") {
        return None;
    }
    let Some((kind, payload)) = uri[5..].split_once(',') else {
        return Some(None);
    };
    let is_base64 = kind.len() >= 7 && kind.is_char_boundary(kind.len() - 7) && {
        kind[kind.len() - 7..].eq_ignore_ascii_case(";base64")
    };
    Some(is_base64.then_some(payload))
}

fn load_buffer<'a>(
    buffer: &'a Json,
    index: usize,
    bin: Option<&'a [u8]>,
) -> Result<Cow<'a, [u8]>, MeshError> {
    let at = format!("buffers[{index}]");
    let at = at.as_str();
    let declared = required(buffer, "byteLength", at)?;
    let data: Cow<'a, [u8]> = match buffer.get("uri") {
        // Only the first buffer of a .glb may leave its uri out: it is the binary chunk.
        None => match bin {
            Some(bin) if index == 0 => Cow::Borrowed(bin),
            _ => return Err(fail(GLTF, At::Item(at), "it has no uri, and the file carries no data for it")),
        },
        Some(uri) => {
            let uri = uri.as_str().ok_or_else(|| fail(GLTF, At::Item(at), "its uri is not text"))?;
            match data_uri(uri) {
                Some(Some(payload)) => Cow::Owned(crate::base64::decode(payload).map_err(|e| {
                    fail(GLTF, At::Item(at), format!("its data URI is not valid base64: {e}"))
                })?),
                Some(None) => {
                    let what = "its data URI is not base64, the only encoding supported";
                    return Err(fail(GLTF, At::Item(at), what));
                }
                None => {
                    let what = format!(
                        "the model keeps its data in a separate file (\"{}\"), which cannot be read here; \
                         export it as a single .glb, or as a .gltf with embedded buffers",
                        show(uri.as_bytes())
                    );
                    return Err(fail(GLTF, At::Item(at), what));
                }
            }
        }
    };
    if declared > data.len() as u64 {
        let what = format!("it says it holds {declared} bytes, but only {} are in the file", data.len());
        return Err(fail(GLTF, At::Item(at), what));
    }
    // What lies past the declared length is padding.
    let length = declared as usize;
    Ok(match data {
        Cow::Borrowed(all) => Cow::Borrowed(&all[..length]),
        Cow::Owned(mut all) => {
            all.truncate(length);
            Cow::Owned(all)
        }
    })
}

/// The parts of a glTF document the reader walks.
struct Gltf<'a> {
    nodes: &'a [Json],
    meshes: &'a [Json],
    accessors: &'a [Json],
    views: &'a [Json],
    /// Each buffer's bytes, or why they could not be had. A buffer that cannot be read (an
    /// external file) is only an error if the geometry turns out to need it.
    buffers: Vec<Result<Cow<'a, [u8]>, MeshError>>,
}

/// Where the glTF reader puts its result, and how much it has looked at so far.
struct Sink {
    out: Builder,
    work: usize,
}

impl Sink {
    fn spend(&mut self, units: usize, at: &str) -> Result<(), MeshError> {
        self.work = self.work.saturating_add(units);
        if self.work > GLTF_WORK_LIMIT {
            let what = "the model is too large: its scene repeats more geometry than this program reads";
            return Err(fail(GLTF, At::Item(at), what));
        }
        Ok(())
    }
}

/// An accessor that has been checked against its buffer view and buffer: `count` elements of
/// `size` bytes, `stride` bytes apart, all inside `data`.
struct Accessor<'b> {
    data: &'b [u8],
    stride: usize,
    size: usize,
    count: usize,
    component: u64,
    /// For messages: the buffer the data is in, and where in it the first element starts.
    buffer: u64,
    start: usize,
}

impl Accessor<'_> {
    fn element(&self, i: usize) -> Option<&[u8]> {
        let at = i.checked_mul(self.stride)?;
        self.data.get(at..at.checked_add(self.size)?)
    }

    /// Where element `i` is in its buffer.
    fn place(&self, i: usize) -> String {
        format!("byte {} of buffer {}", self.start.saturating_add(i.saturating_mul(self.stride)), self.buffer)
    }
}

impl<'a> Gltf<'a> {
    fn open(root: &'a Json, bin: Option<&'a [u8]>) -> Result<Gltf<'a>, MeshError> {
        let version = root.get("asset").and_then(|asset| asset.get("version")).and_then(Json::as_str);
        match version {
            None => {
                let what = "this is not a glTF model: it has no \"asset\" with a \"version\"";
                return Err(fail(GLTF, At::File, what));
            }
            Some(v) if v.split('.').next() != Some("2") => {
                let what =
                    format!("the model is glTF version {}; only version 2 is supported", show(v.as_bytes()));
                return Err(fail(GLTF, At::File, what));
            }
            Some(_) => {}
        }
        for extension in list(root, "extensionsRequired", "the model")? {
            match extension.as_str() {
                Some("KHR_draco_mesh_compression") => return Err(fail(GLTF, At::File, DRACO)),
                Some("EXT_meshopt_compression" | "KHR_meshopt_compression") => {
                    return Err(fail(GLTF, At::File, MESHOPT));
                }
                // Other extensions (materials, lights, textures) do not change the shape.
                _ => {}
            }
        }
        let buffers = list(root, "buffers", "the model")?
            .iter()
            .enumerate()
            .map(|(index, buffer)| load_buffer(buffer, index, bin))
            .collect();
        Ok(Gltf {
            nodes: list(root, "nodes", "the model")?,
            meshes: list(root, "meshes", "the model")?,
            accessors: list(root, "accessors", "the model")?,
            views: list(root, "bufferViews", "the model")?,
            buffers,
        })
    }

    /// Checks accessor `index` from end to end (accessor, buffer view, buffer) and returns its
    /// bytes. `kind` is the element type the user needs: `VEC3` or `SCALAR`.
    fn accessor(&self, index: u64, kind: &str, user: &str) -> Result<Accessor<'_>, MeshError> {
        let at = format!("accessors[{index}]");
        let at = at.as_str();
        let accessor = item(self.accessors, index).ok_or_else(|| {
            fail(GLTF, At::Item(user), format!("it refers to accessor {index}, which does not exist"))
        })?;
        if accessor.get("sparse").is_some() {
            return Err(fail(GLTF, At::Item(at), "sparse accessors are not supported"));
        }
        let Some(view_index) = uint(accessor, "bufferView", at)? else {
            let what = "it has no bufferView; accessors without stored data are not supported";
            return Err(fail(GLTF, At::Item(at), what));
        };
        let view_at = format!("bufferViews[{view_index}]");
        let view_at = view_at.as_str();
        let view = item(self.views, view_index).ok_or_else(|| {
            fail(GLTF, At::Item(at), format!("it refers to buffer view {view_index}, which does not exist"))
        })?;
        let meshopt = |name: &str| view.get("extensions").and_then(|e| e.get(name)).is_some();
        if meshopt("EXT_meshopt_compression") || meshopt("KHR_meshopt_compression") {
            return Err(fail(GLTF, At::Item(view_at), MESHOPT));
        }
        let buffer_index = required(view, "buffer", view_at)?;
        let buffer: &[u8] = match item(&self.buffers, buffer_index) {
            Some(Ok(bytes)) => bytes.as_ref(),
            Some(Err(why)) => return Err(why.clone()),
            None => {
                let what = format!("it refers to buffer {buffer_index}, which does not exist");
                return Err(fail(GLTF, At::Item(view_at), what));
            }
        };
        let view_offset = uint(view, "byteOffset", view_at)?.unwrap_or(0);
        let view_length = required(view, "byteLength", view_at)?;
        let view_end = view_offset
            .checked_add(view_length)
            .filter(|&end| end <= buffer.len() as u64)
            .ok_or_else(|| {
                let what = format!(
                    "it covers {view_length} bytes from byte {view_offset} of buffer {buffer_index}, which \
                     has only {}",
                    buffer.len()
                );
                fail(GLTF, At::Item(view_at), what)
            })?;

        let component = required(accessor, "componentType", at)?;
        let component_size: u64 = match component {
            5120 | UNSIGNED_BYTE => 1,
            5122 | UNSIGNED_SHORT => 2,
            UNSIGNED_INT | FLOAT => 4,
            other => return Err(fail(GLTF, At::Item(at), format!("{other} is not a component type"))),
        };
        let ty = accessor.get("type").and_then(Json::as_str).unwrap_or("");
        if ty != kind {
            let what = format!("its type is \"{}\", where {kind} is needed", show(ty.as_bytes()));
            return Err(fail(GLTF, At::Item(at), what));
        }
        let size = component_size
            * match kind {
                "VEC3" => 3,
                "VEC4" => 4,
                _ => 1,
            };
        // Without a stride the elements are packed one after the other.
        let stride = uint(view, "byteStride", view_at)?.unwrap_or(size);
        if stride < size {
            let what = format!("its byteStride of {stride} is smaller than the {size} bytes of one element");
            return Err(fail(GLTF, At::Item(view_at), what));
        }
        let count = required(accessor, "count", at)?;
        let offset = uint(accessor, "byteOffset", at)?.unwrap_or(0);
        if count == 0 {
            return Ok(Accessor {
                data: &[],
                stride: 1,
                size: 0,
                count: 0,
                component,
                buffer: buffer_index,
                start: 0,
            });
        }
        // The last element needs its own bytes only, not a whole stride.
        let need = (count - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(size))
            .and_then(|n| n.checked_add(offset));
        if need.is_none_or(|need| need > view_length) {
            let what = format!(
                "it announces {count} elements, more than the {view_length} bytes of its buffer view hold"
            );
            return Err(fail(GLTF, At::Item(at), what));
        }
        // Everything is inside the buffer now, so it fits a `usize`.
        let start = (view_offset + offset) as usize;
        let data = buffer.get(start..view_end as usize).unwrap_or(&[]);
        Ok(Accessor {
            data,
            stride: stride as usize,
            size: size as usize,
            count: count as usize,
            component,
            buffer: buffer_index,
            start,
        })
    }

    /// A node's own transform: its matrix, or its translation, rotation and scale put together.
    fn local(node: &Json, at: &str) -> Result<Mat4, MeshError> {
        if let Some(matrix) = numbers::<16>(node, "matrix", at)? {
            return Ok(matrix);
        }
        let t = numbers::<3>(node, "translation", at)?.unwrap_or([0.0; 3]);
        let q = numbers::<4>(node, "rotation", at)?.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let s = numbers::<3>(node, "scale", at)?.unwrap_or([1.0; 3]);
        // The rotation should be a unit quaternion. One that is slightly off (rounding in the
        // exporter) is brought back, or it would stretch the model.
        let length = q.iter().map(|c| c * c).sum::<f64>().sqrt();
        if length == 0.0 || !length.is_finite() {
            return Err(fail(
                GLTF,
                At::Item(at),
                "its rotation is not a rotation (a quaternion of length 1)",
            ));
        }
        let [x, y, z, w] = q.map(|c| c / length);
        let columns = [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
            [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
            [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        ];
        let mut m = IDENTITY;
        for (c, column) in columns.iter().enumerate() {
            for (r, value) in column.iter().enumerate() {
                m[c * 4 + r] = value * s[c];
            }
        }
        m[12..15].copy_from_slice(&t);
        Ok(m)
    }

    /// Walks the default scene (or everything, when the file names no scene) and writes every
    /// triangle primitive it meets, in the order of the file.
    fn read_scene(&self, root: &Json, sink: &mut Sink) -> Result<(), MeshError> {
        let scenes = list(root, "scenes", "the model")?;
        let scene = match uint(root, "scene", "the model")? {
            Some(index) => Some((
                index,
                item(scenes, index).ok_or_else(|| {
                    fail(GLTF, At::File, format!("the default scene, number {index}, does not exist"))
                })?,
            )),
            // A file with scenes but no default: viewers show the first.
            None => scenes.first().map(|scene| (0, scene)),
        };
        let roots: Vec<u64> = match scene {
            Some((index, scene)) => index_list(scene, "nodes", &format!("scenes[{index}]"))?,
            // No scene at all: a library of meshes rather than a scene. Read every one as it is.
            None if self.nodes.is_empty() => {
                for index in 0..self.meshes.len() {
                    self.mesh(index as u64, &IDENTITY, "the model", sink)?;
                }
                return Ok(());
            }
            // Nodes but no scene: read them all, starting from those that are nobody's child so
            // that each still gets the transforms of its parents.
            None => {
                let mut is_child = vec![false; self.nodes.len()];
                for (n, node) in self.nodes.iter().enumerate() {
                    for child in index_list(node, "children", &format!("nodes[{n}]"))? {
                        if let Some(flag) = usize::try_from(child).ok().and_then(|c| is_child.get_mut(c)) {
                            *flag = true;
                        }
                    }
                }
                (0..self.nodes.len() as u64).filter(|&n| !is_child[n as usize]).collect()
            }
        };

        // A stack of our own rather than recursion: a chain of nodes a hundred thousand deep
        // must not overflow the real one. Children go on in reverse so they come off in order.
        let mut visited = vec![false; self.nodes.len()];
        let mut stack: Vec<(u64, Mat4)> = roots.iter().rev().map(|&n| (n, IDENTITY)).collect();
        while let Some((n, parent)) = stack.pop() {
            let at = format!("nodes[{n}]");
            let at = at.as_str();
            let node = item(self.nodes, n).ok_or_else(|| {
                fail(GLTF, At::File, format!("the scene refers to node {n}, which does not exist"))
            })?;
            // A node hierarchy is a tree. Reading a node twice would follow a loop for ever, or
            // let a few shared children multiply into billions.
            if std::mem::replace(&mut visited[n as usize], true) {
                let what = "it is reached twice: nodes must form a tree, without loops or shared children";
                return Err(fail(GLTF, At::Item(at), what));
            }
            let world = mat_mul(&parent, &Self::local(node, at)?);
            if let Some(mesh) = uint(node, "mesh", at)? {
                self.mesh(mesh, &world, at, sink)?;
            }
            for &child in index_list(node, "children", at)?.iter().rev() {
                stack.push((child, world));
            }
        }
        Ok(())
    }

    /// Writes the triangle primitives of mesh `index` as placed by `world`.
    fn mesh(&self, index: u64, world: &Mat4, user: &str, sink: &mut Sink) -> Result<(), MeshError> {
        let mesh = item(self.meshes, index).ok_or_else(|| {
            fail(GLTF, At::Item(user), format!("it refers to mesh {index}, which does not exist"))
        })?;
        let mirrored = mat_handedness(world) < 0.0;
        // The primitives of a mesh often share one set of positions (one primitive per
        // material). Those vertices are written once: accessor -> (first vertex, count). The map
        // is only looked up, never walked, so it does not disturb the order of the result.
        let mut written: HashMap<u64, (u32, u32)> = HashMap::new();
        for (p, primitive) in list(mesh, "primitives", &format!("meshes[{index}]"))?.iter().enumerate() {
            let at = format!("meshes[{index}].primitives[{p}]");
            let at = at.as_str();
            sink.spend(1, at)?;
            let mode = uint(primitive, "mode", at)?.unwrap_or(4);
            match mode {
                // Points, lines, line loops and line strips have no surface.
                0..=3 => continue,
                4..=6 => {}
                other => return Err(fail(GLTF, At::Item(at), format!("{other} is not a drawing mode"))),
            }
            if primitive.get("extensions").and_then(|e| e.get("KHR_draco_mesh_compression")).is_some() {
                return Err(fail(GLTF, At::Item(at), DRACO));
            }
            let Some(attributes) = primitive.get("attributes") else { continue };
            let Some(position) = uint(attributes, "POSITION", at)? else { continue };

            let (first, vertices) = match written.get(&position) {
                Some(&shared) => shared,
                None => {
                    let accessor = self.accessor(position, "VEC3", at)?;
                    if accessor.component != FLOAT {
                        let what = "its positions are not floats; quantized positions \
                                    (KHR_mesh_quantization) are not supported";
                        return Err(fail(GLTF, At::Item(at), what));
                    }
                    if accessor.count > MAX_VERTICES {
                        return Err(too_many_vertices(GLTF, At::Item(at)));
                    }
                    let first = sink.out.mesh.positions.len() as u32;
                    for i in 0..accessor.count {
                        let p = accessor.element(i).and_then(|raw| le_f32x3(raw, 0)).filter(|p| {
                            // Checked before the transform as well: a NaN must be reported as
                            // the file's, with its place, not as an accident of the arithmetic.
                            p.iter().all(|c| c.is_finite())
                        });
                        let Some(p) = p else {
                            let what =
                                format!("vertex {i} ({}) is not three finite numbers", accessor.place(i));
                            return Err(fail(GLTF, At::Item(at), what));
                        };
                        let placed = mat_point(world, p.map(f64::from));
                        sink.out.vertex(placed.map(|c| c as f32), At::Item(at))?;
                    }
                    let shared = (first, accessor.count as u32);
                    written.insert(position, shared);
                    shared
                }
            };

            let indices = match uint(primitive, "indices", at)? {
                None => None,
                Some(index) => {
                    let accessor = self.accessor(index, "SCALAR", at)?;
                    if !matches!(accessor.component, UNSIGNED_BYTE | UNSIGNED_SHORT | UNSIGNED_INT) {
                        let what = "its indices are not unsigned bytes, shorts or ints";
                        return Err(fail(GLTF, At::Item(at), what));
                    }
                    Some(accessor)
                }
            };
            // Without indices the vertices are used in the order they are stored.
            let corners = indices.as_ref().map_or(vertices as usize, |accessor| accessor.count);
            let corner = |k: usize| -> Result<u32, MeshError> {
                let Some(accessor) = &indices else {
                    return Ok(first + k as u32);
                };
                let value = match accessor.element(k) {
                    Some(&[a]) => a as u32,
                    Some(&[a, b]) => u16::from_le_bytes([a, b]) as u32,
                    Some(&[a, b, c, d]) => u32::from_le_bytes([a, b, c, d]),
                    _ => vertices,
                };
                if value >= vertices {
                    let what = format!(
                        "index {k} ({}) asks for vertex {value}, but the primitive has {vertices}",
                        accessor.place(k)
                    );
                    return Err(fail(GLTF, At::Item(at), what));
                }
                Ok(first + value)
            };
            // Mode 4 is a plain list of triangles (a stray corner or two at the end is
            // ignored); in a strip and in a fan every corner after the second makes one more.
            let triangles = if mode == 4 { corners / 3 } else { corners.saturating_sub(2) };
            sink.spend(triangles, at)?;
            for t in 0..triangles {
                let [a, b, c] = match mode {
                    4 => [3 * t, 3 * t + 1, 3 * t + 2],
                    // A strip alternates its winding; swapping two corners of every other
                    // triangle keeps them all facing the same way.
                    5 if t % 2 == 0 => [t, t + 1, t + 2],
                    5 => [t, t + 2, t + 1],
                    _ => [t + 1, t + 2, 0],
                };
                let (a, b, c) = (corner(a)?, corner(b)?, corner(c)?);
                // A mirroring transform turns triangles inside out; the specification asks for
                // the winding to be reversed so that they face outwards again.
                sink.out.triangle(if mirrored { [a, c, b] } else { [a, b, c] }, At::Item(at))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base64;

    /// The model every sample describes: a wall 1.5 wide and 2 high made of two triangles, and
    /// a triangular gable on top whose tip leans back.
    fn house() -> TriMesh {
        TriMesh {
            positions: vec![
                v3(0.0, 0.0, 0.0),
                v3(1.5, 0.0, 0.0),
                v3(1.5, 2.0, 0.0),
                v3(0.0, 2.0, 0.0),
                v3(0.75, 3.0, -0.5),
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3], [3, 2, 4]],
        }
    }

    /// A mesh the way STL stores it: three corners per triangle, nothing shared.
    fn soup(mesh: &TriMesh) -> Vec<[[f32; 3]; 3]> {
        let corner = |i: u32| {
            let p = mesh.positions[i as usize];
            [p.x, p.y, p.z]
        };
        mesh.triangles.iter().map(|t| t.map(corner)).collect()
    }

    /// What must hold for anything a reader lets through.
    fn assert_sound(mesh: &TriMesh) {
        assert!(mesh.positions.len() <= MAX_VERTICES && mesh.triangles.len() <= MAX_TRIANGLES);
        assert!(mesh.positions.iter().all(|p| p.is_finite()), "a position is not finite");
        for t in &mesh.triangles {
            assert!(t.iter().all(|&i| (i as usize) < mesh.positions.len()), "{t:?} points outside");
            assert!(t[0] != t[1] && t[1] != t[2] && t[0] != t[2], "{t:?} is degenerate");
        }
    }

    fn good(name: &str, bytes: &[u8]) -> TriMesh {
        let mesh = read(name, bytes).unwrap_or_else(|e| panic!("{name} was refused: {e}"));
        assert_sound(&mesh);
        mesh
    }

    /// The message of the refusal; a file that is accepted fails the test.
    fn refusal(name: &str, bytes: &[u8]) -> String {
        match read(name, bytes) {
            Err(e) => e.to_string(),
            Ok(mesh) => {
                panic!("{name} should have been refused, but gave {} triangles", mesh.triangles.len())
            }
        }
    }

    fn assert_refused(name: &str, bytes: &[u8], because: &[&str]) {
        let message = refusal(name, bytes);
        for part in because {
            assert!(message.contains(part), "{name}: \"{message}\" does not mention \"{part}\"");
        }
    }

    /// A sample with one piece of its text replaced.
    fn edited(file: &[u8], from: &str, to: &str) -> Vec<u8> {
        let text = std::str::from_utf8(file).unwrap();
        assert!(text.contains(from), "the sample does not contain {from}");
        text.replacen(from, to, 1).into_bytes()
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    /// Damages a good file in a few random places, thousands of times. Each result must be a
    /// refusal or a sound mesh; a panic, an endless loop or a wild index fails the test.
    fn storm(name: &str, file: &[u8]) {
        let mut rng = Rng(0x2545_F491_4F6C_DD1D ^ file.len() as u64);
        for _ in 0..4000 {
            let mut bytes = file.to_vec();
            for _ in 0..1 + rng.next() % 3 {
                let at = (rng.next() % bytes.len() as u64) as usize;
                bytes[at] = match rng.next() % 4 {
                    0 => 0,
                    1 => 0xFF,
                    2 => bytes[at] ^ (1 << (rng.next() % 8)),
                    _ => rng.next() as u8,
                };
            }
            if let Ok(mesh) = read(name, &bytes) {
                assert_sound(&mesh);
            }
        }
    }

    fn assert_every_cut_is_refused(name: &str, file: &[u8]) {
        for cut in 0..file.len() {
            assert!(read(name, &file[..cut]).is_err(), "{name} cut to {cut} bytes was accepted");
        }
    }

    // ----- OBJ -----

    /// With Windows line endings, tabs, and every statement a reader has to step over.
    const OBJ_HOUSE: &str = "# The house, written by hand\r\n\
        mtllib house.mtl\r\n\
        o Wall\r\n\
        v 0 0 0\r\n\
        v 1.5 0 0\r\n\
        v 1.5 2 0\r\n\
        v\t0\t2\t0\r\n\
        vt 0 0\r\n\
        vt 1 1\r\n\
        vn 0 0 1\r\n\
        usemtl plaster\r\n\
        s off\r\n\
        f 1/1/1 2/2/1 3/2/1 4/1/1\r\n\
        g Gable\r\n\
        v 0.75 3 -5e-1\r\n\
        s 1\r\n\
        f 4//1 3//1 5//1\r\n";

    #[test]
    fn obj_sample_reads_value_by_value() {
        assert_eq!(good("house.obj", OBJ_HOUSE.as_bytes()), house());
        // The same without a final line break, and behind a byte order mark.
        assert_eq!(good("house.obj", OBJ_HOUSE.trim_end().as_bytes()), house());
        assert_eq!(good("house.obj", format!("\u{feff}{OBJ_HOUSE}").as_bytes()), house());
    }

    #[test]
    fn obj_relative_indices_polygons_and_continuations() {
        let text = "v 0 0 0\n\
            v 1 0 0\n\
            v 1 1 0\n\
            f -3 -2 -1\n\
            v 0 1 0 1.0 0.5 0.5 0.5\n\
            f -4/1 -3/1 \\\n\
            \x20 -2/1 -1/1\n\
            v 2 0 0\n\
            v 2 1 0\n\
            v 3 0.5 0\n\
            f 2 5 7 6 3   # a pentagon\n";
        let mesh = good("shapes.obj", text.as_bytes());
        assert_eq!(mesh.positions.len(), 7);
        assert_eq!(mesh.positions[3], v3(0.0, 1.0, 0.0), "weight and colour after x y z are ignored");
        assert_eq!(mesh.triangles, [[0, 1, 2], [0, 1, 2], [0, 2, 3], [1, 4, 6], [1, 6, 5], [1, 5, 2]]);
        // A line joined to the next still counts as a line for the messages that follow.
        let longer = format!("{text}f 1 2 99\n");
        assert_refused("shapes.obj", longer.as_bytes(), &["OBJ, line 12", "vertex 99", "only 7"]);
    }

    #[test]
    fn obj_tolerates_what_exporters_do() {
        // Faces before their vertices, and old Macintosh line endings.
        let early = good("early.obj", b"f 1 2 3\nv 0 0 0\nv 1 0 0\nv 0 1 0\n");
        assert_eq!((early.positions.len(), early.triangles.as_slice()), (3, &[[0, 1, 2]][..]));
        let mac = good("mac.obj", b"v 0 0 0\rv 1 0 0\rv 0 1 0\rf 1 2 3\r");
        assert_eq!(mac.triangles, [[0, 1, 2]]);
        // Triangles without area are dropped; the rest of the polygon stays.
        let flat = good("flat.obj", b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 1 2\nf 1 2 2 3\n");
        assert_eq!(flat.triangles, [[0, 1, 2]]);
        // A comment that ends with a backslash does not swallow the next line.
        let path = good("path.obj", b"# from C:\\models\\\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
        assert_eq!(path.positions.len(), 3);
        // Only vertices: a point cloud, read as a mesh with nothing to draw.
        let cloud = good("cloud.obj", b"v 0 0 0\nv 1 0 0\n");
        assert!(cloud.is_empty() && cloud.positions.len() == 2);
    }

    #[test]
    fn obj_hostile_input_is_refused_with_its_line() {
        let cases: [(&str, &[&str]); 12] = [
            ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 4\n", &["line 4", "vertex 4", "only 3"]),
            ("v 0 0 0\nv 1 0\n", &["line 2", "three coordinates"]),
            ("v 0 zero 0\n", &["line 1", "\"zero\" is not a number"]),
            ("v 0 0 0\nv nan 0 0\n", &["line 2", "finite"]),
            ("v 0 0 0\n\nv 0 inf 0\n", &["line 3", "finite"]),
            ("v 0 0 1e39\n", &["line 1", "finite"]),
            ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2\n", &["line 4", "three vertices"]),
            ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n", &["line 4", "start at 1"]),
            ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf -4 -2 -1\n", &["line 4", "-4"]),
            ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 x/1\n", &["line 4", "\"x/1\""]),
            ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 99999999999999999999\n", &["line 4", "not a vertex number"]),
            ("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 4000000001\n", &["line 4", "4000000001"]),
        ];
        for (text, because) in cases {
            assert_refused("bad.obj", text.as_bytes(), because);
        }
        assert_refused("bad.obj", b"v 0 0 0\nv 1 0 \0 0\n", &["line 2", "control character (byte 0)"]);
        assert_refused("bad.obj", b"v 0 0 0\n\x7FELF\x02\x01\x01", &["line 2", "not a text OBJ"]);
        // A file that ends with the Ctrl-Z of old DOS programs is still text.
        assert_eq!(
            good("dos.obj", b"v 0 0 0\r\nv 1 0 0\r\nv 0 1 0\r\nf 1 2 3\r\n\x1A").triangles,
            [[0, 1, 2]]
        );
    }

    // ----- STL -----

    fn stl_binary(header: &[u8], triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
        let mut out = vec![0u8; 80];
        out[..header.len()].copy_from_slice(header);
        out.extend((triangles.len() as u32).to_le_bytes());
        for triangle in triangles {
            out.extend([0u8; 12]); // the normal, which readers ignore
            for c in triangle.iter().flatten() {
                out.extend(c.to_le_bytes());
            }
            out.extend([0u8; 2]);
        }
        out
    }

    const STL_HOUSE: &str = "solid house
 facet normal 0 0 1
  outer loop
   vertex 0 0 0
   vertex 1.5 0 0
   vertex 1.5 2 0
  endloop
 endfacet
 facet normal 0.0 0.0 1.0
  outer loop
   vertex 0 0 0
   vertex 1.5 2 0
   vertex 0 2 0
  endloop
 endfacet
 facet normal nan nan nan
  outer loop
   vertex 0 2 0
   vertex 1.5e0 2 0
   vertex 0.75 3 -0.5
  endloop
 endfacet
endsolid house
";

    #[test]
    fn stl_binary_sample_reads_value_by_value() {
        let file = stl_binary(b"made by hand", &soup(&house()));
        assert_eq!(file.len(), 84 + 3 * 50);
        // Nine corners in the file, five vertices in the mesh, in order of first appearance.
        assert_eq!(good("house.stl", &file), house());
    }

    #[test]
    fn stl_binary_that_starts_with_solid_is_still_binary() {
        for header in [
            &b"solid house"[..],
            &[b' '; 80][..],
            b"solid made of spaces                                                          .",
        ] {
            let file = stl_binary(header, &soup(&house()));
            assert_eq!(detect("house", &file), Some(Format::Stl));
            assert_eq!(good("house.stl", &file), house());
        }
    }

    #[test]
    fn stl_text_sample_reads_value_by_value() {
        assert_eq!(good("house.stl", STL_HOUSE.as_bytes()), house());
        // Capitals, Windows line endings and no line break at the end.
        let shouted = STL_HOUSE.to_uppercase().replace("NAN", "nan").replace('\n', "\r\n");
        assert_eq!(good("house.stl", shouted.trim_end().as_bytes()), house());
        // Two solids in one file make one mesh, and share the corners they have in common.
        let twice = format!(
            "{STL_HOUSE}solid lean-to\nfacet normal 0 0 1\nouter loop\n\
             vertex 1.5 0 0\nvertex 3 0 0\nvertex 1.5 2 0\n\
             endloop\nendfacet\nendsolid\n"
        );
        let mesh = good("house.stl", twice.as_bytes());
        assert_eq!(mesh.positions.len(), 6);
        assert_eq!(mesh.triangles[3], [1, 5, 2]);
    }

    #[test]
    fn stl_welds_identical_corners_and_only_those() {
        let file = stl_binary(
            b"",
            &[
                [[-0.0, 0.0, -0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                // Minus zero is the same place as zero; one bit off in x is another place.
                [[0.0, -0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
                [[f32::from_bits(1), 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
                // A sliver with two corners in the same place is not a triangle.
                [[5.0, 5.0, 5.0], [5.0, 5.0, 5.0], [6.0, 5.0, 5.0]],
            ],
        );
        let mesh = good("welded.stl", &file);
        assert_eq!(mesh.triangles, [[0, 1, 2], [0, 2, 3], [4, 1, 5]]);
        assert_eq!(mesh.positions.len(), 8);
        let origin = mesh.positions[0];
        assert_eq!(
            [origin.x.to_bits(), origin.y.to_bits(), origin.z.to_bits()],
            [0; 3],
            "stored as plain zero"
        );
        assert_eq!(read("welded.stl", &file), Ok(mesh), "the same bytes give the same mesh");
    }

    #[test]
    fn stl_hostile_binary_is_refused() {
        let file = stl_binary(b"made by hand", &soup(&house()));
        assert_every_cut_is_refused("house.stl", &file);
        assert_every_cut_is_refused("house.stl", &stl_binary(b"solid house", &soup(&house())));
        // A header that promises more than the file holds: refused before anything is reserved.
        let mut absurd = file.clone();
        absurd[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_refused("house.stl", &absurd, &["binary STL, byte 80", "4294967295 triangles", "234"]);
        let mut header_only = vec![0u8; 84];
        header_only[80..84].copy_from_slice(&3_000_000u32.to_le_bytes());
        assert_refused("big.stl", &header_only, &["3000000 triangles"]);
        // One byte too many is not the announced size either.
        let mut longer = file.clone();
        longer.push(0);
        assert_refused("house.stl", &longer, &["byte 80"]);
        // The second corner of the first triangle: 84 + 12 for the normal + 12 for a corner.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut poisoned = file.clone();
            poisoned[112..116].copy_from_slice(&bad.to_le_bytes());
            assert_refused("house.stl", &poisoned, &["binary STL, byte 108", "finite"]);
        }
        storm("house.stl", &file);
    }

    #[test]
    fn stl_hostile_text_is_refused_with_its_line() {
        let text = "solid a\n\
            facet normal 0 0 1\n\
            outer loop\n\
            vertex 0 0 0\n\
            vertex 1 0 0\n\
            vertex 0 1 0\n\
            endloop\n\
            endfacet\n\
            endsolid a\n";
        assert_eq!(good("a.stl", text.as_bytes()).triangles, [[0, 1, 2]]);
        let cases: [(&str, &str, &[&str]); 7] = [
            ("vertex 1 0 0", "vertex 1 0 zero", &["text STL, line 5", "\"zero\" is not a number"]),
            ("vertex 1 0 0", "vertex 1 nan 0", &["line 5", "finite"]),
            ("vertex 1 0 0", "vertex 1 1e60 0", &["line 5", "finite"]),
            ("vertex 0 1 0\n", "", &["line 6", "\"vertex\" was expected", "endloop"]),
            ("outer loop", "outer hoop", &["line 3", "\"loop\" was expected"]),
            ("endfacet\n", "", &["line 8", "\"endfacet\" was expected"]),
            ("endsolid a\n", "", &["cut short"]),
        ];
        for (from, to, because) in cases {
            assert_refused("a.stl", &edited(text.as_bytes(), from, to), because);
        }
        assert_refused("a.stl", b"solid", &["cut short"]);
        assert_refused("a.stl", b"sol", &["too short"]);
        storm("house.stl", STL_HOUSE.as_bytes());
    }

    // ----- PLY -----

    const PLY_HOUSE: &str = "ply
format ascii 1.0
comment the house, with a few things a reader has to step over
element vertex 5
property float x
property float y
property float z
property uchar red
property list uchar short tags
element edge 1
property int vertex1
property int vertex2
element face 2
property list uchar int vertex_indices
property uchar flag
end_header
0 0 0 255 0
1.5 0 0 255 1 -7
1.5 2 0 0 2 -7 -8
0 2 0 0 0
0.75 3 -0.5 7 1 9
0 1
4 0 1 2 3 1
3 3 2 4 0
";

    /// Writes binary values in either byte order.
    struct Writer {
        out: Vec<u8>,
        big_endian: bool,
    }

    impl Writer {
        fn put<const N: usize>(&mut self, mut little_endian: [u8; N]) {
            if self.big_endian {
                little_endian.reverse();
            }
            self.out.extend_from_slice(&little_endian);
        }
    }

    /// The house as a binary PLY with doubles and floats for coordinates, properties and a whole
    /// element to skip (some of them lists), a quad, and lists counted in three different types.
    fn ply_binary(big_endian: bool, indices: &str) -> Vec<u8> {
        let order = if big_endian { "big" } else { "little" };
        let header = format!(
            "ply\n\
             format binary_{order}_endian 1.0\n\
             comment the house\n\
             element vertex 5\n\
             property double x\n\
             property float32 y\n\
             property float z\n\
             property uchar red\n\
             property list uchar short tags\n\
             element edge 1\n\
             property int a\n\
             property list ushort uint8 path\n\
             element face 2\n\
             property char flag\n\
             property list uchar uint {indices}\n\
             property list uint float weights\n\
             end_header\n"
        );
        let mut w = Writer { out: header.into_bytes(), big_endian };
        for (i, p) in house().positions.iter().enumerate() {
            w.put((p.x as f64).to_le_bytes());
            w.put(p.y.to_le_bytes());
            w.put(p.z.to_le_bytes());
            w.put([200u8]);
            let tags = i % 3;
            w.put([tags as u8]);
            for tag in 0..tags as i16 {
                w.put((-1 - tag).to_le_bytes());
            }
        }
        w.put(7i32.to_le_bytes());
        w.put(2u16.to_le_bytes());
        w.put([1u8]);
        w.put([2u8]);
        for face in [&[0u32, 1, 2, 3][..], &[3, 2, 4]] {
            w.put([0x80u8]);
            w.put([face.len() as u8]);
            for &corner in face {
                w.put(corner.to_le_bytes());
            }
            w.put(1u32.to_le_bytes());
            w.put(0.5f32.to_le_bytes());
        }
        w.out
    }

    /// Offset of the first byte after the header.
    fn ply_body(file: &[u8]) -> usize {
        let end = b"end_header\n";
        file.windows(end.len()).position(|w| w == end).unwrap() + end.len()
    }

    #[test]
    fn ply_text_sample_reads_value_by_value() {
        assert_eq!(good("house.ply", PLY_HOUSE.as_bytes()), house());
        assert_eq!(good("house.ply", PLY_HOUSE.replace('\n', "\r\n").as_bytes()), house());
        // The other spelling of the list, and the faces written before the vertices.
        let renamed = edited(PLY_HOUSE.as_bytes(), "vertex_indices", "vertex_index");
        assert_eq!(good("house.ply", &renamed), house());
        let faces_first = "ply\n\
            format ascii 1.0\n\
            element face 1\n\
            property list uchar int vertex_indices\n\
            element vertex 3\n\
            property float x\n\
            property float y\n\
            property float z\n\
            end_header\n\
            3 0 1 2\n\
            0 0 0\n\
            1 0 0\n\
            0 1 0";
        let mesh = good("early.ply", faces_first.as_bytes());
        assert_eq!((mesh.positions.len(), mesh.triangles.as_slice()), (3, &[[0, 1, 2]][..]));
    }

    #[test]
    fn ply_binary_samples_read_value_by_value_in_both_byte_orders() {
        assert_eq!(good("house.ply", &ply_binary(false, "vertex_indices")), house());
        assert_eq!(good("house.ply", &ply_binary(true, "vertex_indices")), house());
        assert_eq!(good("house.ply", &ply_binary(true, "vertex_index")), house());
        assert_ne!(ply_binary(false, "vertex_index"), ply_binary(true, "vertex_index"));
    }

    #[test]
    fn ply_coordinates_and_indices_of_every_number_type() {
        for big_endian in [false, true] {
            let order = if big_endian { "big" } else { "little" };
            let header = format!(
                "ply\n\
                 format binary_{order}_endian 1.0\n\
                 element vertex 3\n\
                 property short x\n\
                 property int y\n\
                 property uchar z\n\
                 property char w\n\
                 property ushort u\n\
                 property uint v\n\
                 element face 3\n\
                 property list uint8 int8 vertex_indices\n\
                 property list int16 uint16 a\n\
                 property list int32 int16 b\n\
                 end_header\n"
            );
            let mut w = Writer { out: header.into_bytes(), big_endian };
            for (x, y, z) in [(-300i16, 70_000i32, 0u8), (300, -70_000, 255), (0, 0, 9)] {
                w.put(x.to_le_bytes());
                w.put(y.to_le_bytes());
                w.put([z]);
                w.put([0xFFu8]);
                w.put(65_535u16.to_le_bytes());
                w.put(u32::MAX.to_le_bytes());
            }
            for face in [[0i8, 1, 2], [2, 1, 0], [1, 1, 0]] {
                w.put([3u8]);
                for corner in face {
                    w.put(corner.to_le_bytes());
                }
                w.put(1i16.to_le_bytes());
                w.put(40_000u16.to_le_bytes());
                w.put(0i32.to_le_bytes());
            }
            let mesh = good("types.ply", &w.out);
            assert_eq!(
                mesh.positions,
                [v3(-300.0, 70_000.0, 0.0), v3(300.0, -70_000.0, 255.0), v3(0.0, 0.0, 9.0)]
            );
            assert_eq!(mesh.triangles, [[0, 1, 2], [2, 1, 0]], "the face with a repeated corner is dropped");
            assert_every_cut_is_refused("types.ply", &w.out);
        }
        // The same types written as text.
        let text = "ply\n\
            format ascii 1.0\n\
            element vertex 3\n\
            property short x\n\
            property int y\n\
            property double z\n\
            element face 1\n\
            property list ushort uint vertex_index\n\
            end_header\n\
            -300 70000 0.25\n\
            300 -70000 1e2\n\
            0 0 9\n\
            3 0 1 2\n";
        let mesh = good("types.ply", text.as_bytes());
        assert_eq!(mesh.positions[1], v3(300.0, -70_000.0, 100.0));
        assert_eq!(mesh.triangles, [[0, 1, 2]]);
    }

    #[test]
    fn ply_hostile_binary_is_refused() {
        for big_endian in [false, true] {
            let file = ply_binary(big_endian, "vertex_indices");
            assert_every_cut_is_refused("house.ply", &file);
            storm("house.ply", &file);
        }
        let file = ply_binary(false, "vertex_indices");
        let body = ply_body(&file);
        // The last face ends with an index, then a list of one weight (4 + 4 bytes).
        let last_index = file.len() - 12;
        let mut wild = file.clone();
        wild[last_index..last_index + 4].copy_from_slice(&99u32.to_le_bytes());
        assert_refused("house.ply", &wild, &["PLY, byte", "vertex 99", "has 5"]);
        wild[last_index..last_index + 4].copy_from_slice(&5u32.to_le_bytes());
        assert_refused("house.ply", &wild, &["vertex 5"]);
        // The y of the first vertex follows its x, a double.
        for bad in [f32::NAN, f32::INFINITY] {
            let mut poisoned = file.clone();
            poisoned[body + 8..body + 12].copy_from_slice(&bad.to_le_bytes());
            assert_refused("house.ply", &poisoned, &[&format!("PLY, byte {body}"), "finite"]);
        }
        // A double that no `f32` can hold.
        let mut huge = file.clone();
        huge[body..body + 8].copy_from_slice(&1.0e300f64.to_le_bytes());
        assert_refused("house.ply", &huge, &[&format!("byte {body}"), "finite"]);
        // A face that claims 255 corners runs off the end of the file.
        // Before the last face (22 bytes) comes the quad: a flag, its corner count, four
        // indices and its own list of one weight (26 bytes).
        let first_face = file.len() - 22 - 26;
        assert_eq!(file[first_face + 1], 4, "the quad's corner count is where the test expects it");
        let mut greedy = file.clone();
        greedy[first_face + 1] = 255;
        assert!(read("house.ply", &greedy).is_err());
    }

    #[test]
    fn ply_absurd_headers_are_refused_before_anything_is_reserved() {
        let house = PLY_HOUSE.as_bytes();
        let cases: [(&str, &str, &[&str]); 12] = [
            ("element vertex 5", "element vertex 4000001", &["line 4", "too large"]),
            ("element vertex 5", "element vertex 18446744073709551615", &["line 4", "too large"]),
            ("element vertex 5", "element vertex 100", &["line 4", "100 rows of \"vertex\""]),
            ("element face 2", "element face 4000000000", &["line 13", "4000000000 rows of \"face\""]),
            ("element edge 1", "element edge 99999999999", &["line 10", "rows of \"edge\""]),
            ("element vertex 5", "element vertex -5", &["line 4", "name and a count"]),
            ("property float z", "property quad z", &["line 7", "\"quad\" is not a number type"]),
            ("property float z", "property float depth", &["line 4", "no \"z\" coordinate"]),
            (
                "property list uchar int vertex_indices",
                "property list float int vertex_indices",
                &["line 14"],
            ),
            (
                "property list uchar int vertex_indices",
                "property list uchar float vertex_indices",
                &["line 13"],
            ),
            (
                "property list uchar int vertex_indices",
                "property list uchar int corners",
                &["line 13", "vertex_indices"],
            ),
            ("format ascii 1.0", "format ebcdic 1.0", &["line 2", "ebcdic"]),
        ];
        for (from, to, because) in cases {
            assert_refused("house.ply", &edited(house, from, to), because);
        }
        assert_refused(
            "house.ply",
            &edited(house, "end_header\n", ""),
            &["line 16", "\"0\" is not a header line"],
        );
        let cut = PLY_HOUSE.split_inclusive("property float x\n").next().unwrap();
        assert_refused("house.ply", cut.as_bytes(), &["line 5", "end_header", "cut short"]);
        assert_refused(
            "house.ply",
            &edited(house, "element vertex 5", "element point 5"),
            &["no \"vertex\""],
        );
        assert_refused("house.ply", &edited(house, "format ascii 1.0\n", ""), &["format"]);
        assert_refused("house.ply", &edited(house, "element face 2", "element tristrips 2"), &["strips"]);
        assert_refused("house.ply", b"plywood\n", &["line 1"]);
        // Billions of rows that hold nothing take no time and no memory.
        let hollow = edited(house, "element edge 1", "element nothing 18446744073709551615\nelement edge 1");
        assert_eq!(good("house.ply", &hollow), super::tests::house());
    }

    #[test]
    fn ply_hostile_text_is_refused_with_its_line() {
        let house = PLY_HOUSE.as_bytes();
        let cases: [(&str, &str, &[&str]); 9] = [
            ("3 3 2 4 0", "3 3 2 5 0", &["PLY, line 24", "vertex 5", "has 5"]),
            ("3 3 2 4 0", "3 3 2 -1 0", &["line 24", "vertex -1"]),
            ("3 3 2 4 0", "3 3 2 1.5 0", &["line 24", "vertex 1.5"]),
            ("3 3 2 4 0", "3 3 2 nan 0", &["line 24"]),
            ("4 0 1 2 3 1", "-4 0 1 2 3 1", &["line 23", "-4 items"]),
            ("1.5 2 0 0 2 -7 -8", "1.5 nan 0 0 2 -7 -8", &["line 19", "finite"]),
            ("1.5 2 0 0 2 -7 -8", "1.5 2 inf 0 2 -7 -8", &["line 19", "finite"]),
            ("1.5 2 0 0 2 -7 -8", "1.5 2 1e39 0 2 -7 -8", &["line 19", "finite"]),
            ("1.5 2 0 0 2 -7 -8", "1.5 two 0 0 2 -7 -8", &["line 19", "\"two\" is not a number"]),
        ];
        for (from, to, because) in cases {
            assert_refused("house.ply", &edited(house, from, to), because);
        }
        // A list that claims more items than the file has words.
        assert_refused(
            "house.ply",
            &edited(house, "4 0 1 2 3 1", "4000000000 0 1 2 3 1"),
            &["ends in the middle"],
        );
        assert_refused("house.ply", &edited(house, "3 3 2 4 0\n", ""), &["ends in the middle"]);
        storm("house.ply", house);
    }

    // ----- glTF -----

    fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut json = json.as_bytes().to_vec();
        json.resize(json.len().next_multiple_of(4), b' ');
        let mut bin = bin.to_vec();
        bin.resize(bin.len().next_multiple_of(4), 0);
        let mut out = b"glTF".to_vec();
        out.extend(2u32.to_le_bytes());
        out.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(&json);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(&bin);
        out
    }

    /// A unit square under two nodes: the child turns it a quarter turn about z and moves it one
    /// along x, the parent doubles it and moves it ten along x. The buffer has junk before, between
    /// and after the values, so every offset and the stride have to be honoured. A third node
    /// with the same mesh is in no scene and must not be read.
    fn glb_sample() -> Vec<u8> {
        let mut bin = vec![0xEE; 4];
        for p in [[9.0f32, 9.0, 9.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in p {
                bin.extend(c.to_le_bytes());
            }
            bin.extend([0xEE; 4]);
        }
        bin.extend([0xEE; 2]);
        for i in [0u16, 1, 2, 0, 2, 3] {
            bin.extend(i.to_le_bytes());
        }
        assert_eq!(bin.len(), 98);
        let json = r#"{
            "asset": {"version": "2.0", "generator": "by hand"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [
                {"name": "parent", "scale": [2, 2, 2], "translation": [10, 0, 0], "children": [1]},
                {"name": "child", "rotation": [0, 0, HALF, HALF], "translation": [1, 0, 0], "mesh": 0},
                {"name": "stray", "mesh": 0}
            ],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0, "NORMAL": 7}, "indices": 1, "material": 0}
            ]}],
            "accessors": [
                {"bufferView": 0, "byteOffset": 16, "componentType": 5126, "count": 4, "type": "VEC3"},
                {"bufferView": 1, "byteOffset": 2, "componentType": 5123, "count": 6, "type": "SCALAR"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 4, "byteLength": 80, "byteStride": 16},
                {"buffer": 0, "byteOffset": 84, "byteLength": 14}
            ],
            "buffers": [{"byteLength": 98}]
        }"#;
        glb(&json.replace("HALF", &std::f64::consts::FRAC_1_SQRT_2.to_string()), &bin)
    }

    fn assert_close(mesh: &TriMesh, expected: &[[f32; 3]]) {
        assert_eq!(mesh.positions.len(), expected.len());
        for (p, e) in mesh.positions.iter().zip(expected) {
            assert!((*p - v3(e[0], e[1], e[2])).length() < 1e-5, "{p:?} is not {e:?}");
        }
    }

    /// A `.gltf` whose one buffer is a data URI; `rest` is the JSON after the buffers.
    fn gltf_text(buffer: &[u8], rest: &str) -> Vec<u8> {
        format!(
            "{{\"asset\":{{\"version\":\"2.0\"}},\
             \"buffers\":[{{\"byteLength\":{},\"uri\":\"data:application/octet-stream;base64,{}\"}}],\
             {rest}}}",
            buffer.len(),
            base64::encode(buffer)
        )
        .into_bytes()
    }

    /// One node with one mesh of one primitive: positions, and indices of the given component
    /// type if any. `node` is extra JSON for the node, starting with a comma.
    fn simple_gltf(positions: &[[f32; 3]], indices: Option<(u32, &[u32])>, mode: u32, node: &str) -> Vec<u8> {
        let mut buffer: Vec<u8> = positions.iter().flatten().flat_map(|c| c.to_le_bytes()).collect();
        let vertex_bytes = buffer.len();
        let mut accessors =
            format!(r#"{{"bufferView":0,"componentType":5126,"count":{},"type":"VEC3"}}"#, positions.len());
        let mut views = format!(r#"{{"buffer":0,"byteLength":{vertex_bytes}}}"#);
        let mut primitive = format!(r#""attributes":{{"POSITION":0}},"mode":{mode}"#);
        if let Some((component, list)) = indices {
            for &i in list {
                match component {
                    5121 => buffer.push(i as u8),
                    5123 => buffer.extend((i as u16).to_le_bytes()),
                    _ => buffer.extend(i.to_le_bytes()),
                }
            }
            accessors += &format!(
                r#",{{"bufferView":1,"componentType":{component},"count":{},"type":"SCALAR"}}"#,
                list.len()
            );
            views += &format!(
                r#",{{"buffer":0,"byteOffset":{vertex_bytes},"byteLength":{}}}"#,
                buffer.len() - vertex_bytes
            );
            primitive += r#","indices":1"#;
        }
        let rest = format!(
            "\"accessors\":[{accessors}],\"bufferViews\":[{views}],\
             \"meshes\":[{{\"primitives\":[{{{primitive}}}]}}],\"nodes\":[{{\"mesh\":0{node}}}]"
        );
        gltf_text(&buffer, &rest)
    }

    const TRIANGLE: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    const SQUARE: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];

    fn triangle_gltf() -> Vec<u8> {
        simple_gltf(&TRIANGLE, Some((5123, &[0, 1, 2])), 4, "")
    }

    #[test]
    fn glb_sample_with_a_node_hierarchy_reads_value_by_value() {
        let file = glb_sample();
        assert_eq!(detect("model", &file), Some(Format::Gltf));
        let mesh = good("square.glb", &file);
        // (1, 0, 0): turned to (0, 1, 0), moved to (1, 1, 0), doubled to (2, 2, 0), moved to (12, 2, 0).
        assert_close(&mesh, &[[12.0, 0.0, 0.0], [12.0, 2.0, 0.0], [10.0, 2.0, 0.0], [10.0, 0.0, 0.0]]);
        assert_eq!(mesh.triangles, [[0, 1, 2], [0, 2, 3]]);
    }

    #[test]
    fn gltf_with_a_data_uri_reads_value_by_value() {
        let h = house();
        let positions: Vec<[f32; 3]> = h.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
        let indices: Vec<u32> = h.triangles.iter().flatten().copied().collect();
        for component in [5121, 5123, 5125] {
            let file = simple_gltf(&positions, Some((component, &indices)), 4, "");
            assert_eq!(detect("model", &file), Some(Format::Gltf));
            assert_eq!(good("house.gltf", &file), h, "indices of component type {component}");
        }
        // Without indices the corners are the vertices in order, and nothing is shared.
        let corners: Vec<[f32; 3]> = soup(&h).into_iter().flatten().collect();
        let mesh = good("house.gltf", &simple_gltf(&corners, None, 4, ""));
        assert_eq!(mesh.positions.len(), 9);
        assert_eq!(mesh.triangles, [[0, 1, 2], [3, 4, 5], [6, 7, 8]]);
        // A byte order mark and white space in front change nothing.
        let mut marked = b"\xEF\xBB\xBF \n".to_vec();
        marked.extend(triangle_gltf());
        assert_eq!(good("triangle.gltf", &marked).triangles, [[0, 1, 2]]);
    }

    #[test]
    fn gltf_strips_fans_and_what_has_no_surface() {
        let strip = good("strip.gltf", &simple_gltf(&SQUARE, None, 5, ""));
        assert_eq!(strip.triangles, [[0, 1, 2], [1, 3, 2]]);
        let strip = good("strip.gltf", &simple_gltf(&SQUARE, Some((5121, &[0, 1, 3, 2, 0])), 5, ""));
        assert_eq!(strip.triangles, [[0, 1, 3], [1, 2, 3], [3, 2, 0]]);
        let fan = good("fan.gltf", &simple_gltf(&SQUARE, Some((5125, &[0, 1, 2, 3])), 6, ""));
        assert_eq!(fan.triangles, [[1, 2, 0], [2, 3, 0]]);
        let fan = good("fan.gltf", &simple_gltf(&SQUARE, None, 6, ""));
        assert_eq!(fan.triangles, [[1, 2, 0], [2, 3, 0]]);
        for mode in 0..=3 {
            let mesh = good("lines.gltf", &simple_gltf(&SQUARE, None, mode, ""));
            assert!(mesh.is_empty() && mesh.positions.is_empty(), "mode {mode} has no surface");
        }
        assert_refused(
            "odd.gltf",
            &simple_gltf(&SQUARE, None, 7, ""),
            &["primitives[0]", "7 is not a drawing mode"],
        );
        // Two corners left over after the last whole triangle are ignored.
        let ragged = good("ragged.gltf", &simple_gltf(&SQUARE, Some((5123, &[0, 1, 2, 3, 0])), 4, ""));
        assert_eq!(ragged.triangles, [[0, 1, 2]]);
        // A triangle that uses a vertex twice is dropped.
        let flat = good("flat.gltf", &simple_gltf(&SQUARE, Some((5123, &[0, 1, 1, 0, 2, 3])), 4, ""));
        assert_eq!(flat.triangles, [[0, 2, 3]]);
    }

    #[test]
    fn gltf_node_transforms() {
        let moved = simple_gltf(&TRIANGLE, None, 4, r#","matrix":[1,0,0,0, 0,1,0,0, 0,0,1,0, 5,6,7,1]"#);
        assert_close(&good("moved.gltf", &moved), &[[5.0, 6.0, 7.0], [6.0, 6.0, 7.0], [5.0, 7.0, 7.0]]);
        // Scale first, then rotation (half a turn about y), then translation.
        let all =
            simple_gltf(&TRIANGLE, None, 4, r#","translation":[0,0,1],"rotation":[0,1,0,0],"scale":[3,4,5]"#);
        assert_close(&good("all.gltf", &all), &[[0.0, 0.0, 1.0], [-3.0, 0.0, 1.0], [0.0, 4.0, 1.0]]);
        // A quaternion that is not quite of length one must not stretch the model.
        let sloppy = simple_gltf(&TRIANGLE, None, 4, r#","rotation":[0,0,0,1.001]"#);
        assert_close(&good("sloppy.gltf", &sloppy), &TRIANGLE);
        // A mirror turns triangles inside out, so their winding is reversed to face out again.
        let mirrored = good("mirror.gltf", &simple_gltf(&TRIANGLE, None, 4, r#","scale":[-1,1,1]"#));
        assert_close(&mirrored, &[[0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        assert_eq!(mirrored.triangles, [[0, 2, 1]]);
        let p = |i: u32| mirrored.positions[i as usize];
        let [a, b, c] = mirrored.triangles[0];
        assert!((p(b) - p(a)).cross(p(c) - p(a)).z > 0.0, "the triangle still faces +z");

        assert_refused(
            "bad.gltf",
            &simple_gltf(&TRIANGLE, None, 4, r#","rotation":[0,0,0,0]"#),
            &["nodes[0]", "rotation"],
        );
        assert_refused(
            "bad.gltf",
            &simple_gltf(&TRIANGLE, None, 4, r#","matrix":[1,2,3]"#),
            &["nodes[0]", "16 numbers"],
        );
        assert_refused(
            "bad.gltf",
            &simple_gltf(&TRIANGLE, None, 4, r#","scale":[1,"1",1]"#),
            &["nodes[0]", "scale"],
        );
        // A scale so large that the result leaves the range of an `f32`.
        assert_refused("bad.gltf", &simple_gltf(&TRIANGLE, None, 4, r#","scale":[1e300,1,1]"#), &["finite"]);
    }

    #[test]
    fn gltf_scenes_instances_and_shared_positions() {
        let triangle = triangle_gltf();
        // The same mesh on two nodes is two copies.
        let twice = edited(
            &triangle,
            r#""nodes":[{"mesh":0}]"#,
            r#""nodes":[{"mesh":0},{"mesh":0,"translation":[0,0,5]}]"#,
        );
        let mesh = good("twice.gltf", &twice);
        assert_eq!(mesh.triangles, [[0, 1, 2], [3, 4, 5]]);
        assert_eq!(mesh.positions[4], v3(1.0, 0.0, 5.0));
        // With scenes but no default, the first scene is the one read.
        let chosen = edited(&twice, r#""nodes":["#, r#""scenes":[{"nodes":[1]},{"nodes":[0]}],"nodes":["#);
        assert_eq!(good("chosen.gltf", &chosen).positions[0], v3(0.0, 0.0, 5.0));
        let second = edited(&chosen, r#""scenes":"#, r#""scene":1,"scenes":"#);
        assert_eq!(
            good("second.gltf", &second).positions,
            [v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0)]
        );
        // Without a scene every node is read, each under its parents.
        let nested = edited(
            &triangle,
            r#""nodes":[{"mesh":0}]"#,
            r#""nodes":[{"mesh":0,"translation":[1,0,0]},{"children":[0],"translation":[0,2,0]}]"#,
        );
        assert_eq!(good("nested.gltf", &nested).positions[0], v3(1.0, 2.0, 0.0));
        // No nodes at all: a library of meshes, read as they are.
        let library = edited(&triangle, r#","nodes":[{"mesh":0}]"#, "");
        assert_eq!(good("library.gltf", &library).triangles, [[0, 1, 2]]);
        // A node without a mesh, and a mesh without positions, are simply nothing.
        let bare = edited(&triangle, r#""attributes":{"POSITION":0}"#, r#""attributes":{}"#);
        assert!(good("bare.gltf", &bare).positions.is_empty());

        // Two primitives (two materials, say) over one set of positions: the vertices are
        // written once.
        let mut buffer: Vec<u8> = SQUARE.iter().flatten().flat_map(|c| c.to_le_bytes()).collect();
        buffer.extend([0u8, 1, 2, 0, 2, 3]);
        let shared = gltf_text(
            &buffer,
            r#""accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3"},
                {"bufferView":1,"componentType":5121,"count":3,"type":"SCALAR"},
                {"bufferView":1,"byteOffset":3,"componentType":5121,"count":3,"type":"SCALAR"}],
            "bufferViews":[{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":6}],
            "meshes":[{"primitives":[
                {"attributes":{"POSITION":0},"indices":1},{"attributes":{"POSITION":0},"indices":2}]}],
            "nodes":[{"mesh":0}]"#,
        );
        let mesh = good("shared.gltf", &shared);
        assert_eq!(mesh.positions.len(), 4);
        assert_eq!(mesh.triangles, [[0, 1, 2], [0, 2, 3]]);
    }

    #[test]
    fn gltf_features_that_are_not_supported_say_so() {
        let triangle = triangle_gltf();
        let outside = br#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":36,"uri":"house.bin"}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"nodes":[{"mesh":0}]}"#;
        assert_refused(
            "house.gltf",
            outside,
            &["glTF, buffers[0]", "separate file", "house.bin", "cannot be read here"],
        );
        // An outside file the shape does not need (textures, say) is no obstacle.
        let unused =
            edited(&triangle, r#""}],"accessors""#, r#""},{"byteLength":9,"uri":"skin.bin"}],"accessors""#);
        assert_eq!(good("triangle.gltf", &unused).triangles, [[0, 1, 2]]);

        let sparse = edited(&triangle, r#""type":"VEC3"}"#, r#""type":"VEC3","sparse":{"count":1}}"#);
        assert_refused("sparse.gltf", &sparse, &["accessors[0]", "sparse accessors are not supported"]);
        let draco = edited(
            &triangle,
            r#""mode":4"#,
            r#""mode":4,"extensions":{"KHR_draco_mesh_compression":{"bufferView":0}}"#,
        );
        assert_refused("draco.gltf", &draco, &["primitives[0]", "Draco", "not supported"]);
        let draco = edited(
            &triangle,
            r#""asset":"#,
            r#""extensionsRequired":["KHR_draco_mesh_compression"],"asset":"#,
        );
        assert_refused("draco.gltf", &draco, &["Draco", "not supported"]);
        let meshopt = edited(
            &triangle,
            r#"{"buffer":0,"byteLength":36}"#,
            r#"{"buffer":0,"byteLength":36,"extensions":{"EXT_meshopt_compression":{}}}"#,
        );
        assert_refused("meshopt.gltf", &meshopt, &["bufferViews[0]", "meshopt", "not supported"]);
        let meshopt =
            edited(&triangle, r#""asset":"#, r#""extensionsRequired":["EXT_meshopt_compression"],"asset":"#);
        assert_refused("meshopt.gltf", &meshopt, &["meshopt", "not supported"]);
        // Extensions that do not change the shape may be required without harm.
        let harmless =
            edited(&triangle, r#""asset":"#, r#""extensionsRequired":["KHR_materials_unlit"],"asset":"#);
        assert_eq!(good("unlit.gltf", &harmless).triangles, [[0, 1, 2]]);

        let old = edited(&triangle, r#""version":"2.0""#, r#""version":"1.0""#);
        assert_refused("old.gltf", &old, &["version 1.0", "only version 2"]);
        assert_refused("other.gltf", br#"{"hello": 1}"#, &["not a glTF model"]);
        assert_refused("other.gltf", br#"{"asset": {"generator": "by hand"}}"#, &["not a glTF model"]);
        assert_refused("other.glb", b"not a glb file", &["glTF, byte 0", "neither a .glb"]);
        assert_refused("other.gltf", b"[1, 2]", &["glTF, byte 0", "nor a .gltf"]);
        let quantized = edited(&triangle, r#""componentType":5126"#, r#""componentType":5123"#);
        assert_refused("quantized.gltf", &quantized, &["not floats"]);
        let no_data = edited(&triangle, r#"{"bufferView":0,"#, r#"{"#);
        assert_refused("nodata.gltf", &no_data, &["accessors[0]", "no bufferView"]);
        let text_uri =
            br#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":3,"uri":"data:text/plain,abc"}],
            "bufferViews":[{"buffer":0,"byteLength":3}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}]}"#;
        assert_refused("text.gltf", text_uri, &["buffers[0]", "not base64"]);
    }

    #[test]
    fn gltf_hostile_documents_are_refused() {
        let triangle = triangle_gltf();
        let cases: [(&str, &str, &[&str]); 22] = [
            (
                r#""count":3,"type":"VEC3""#,
                r#""count":4000000000,"type":"VEC3""#,
                &["accessors[0]", "4000000000 elements"],
            ),
            (r#""count":3,"type":"VEC3""#, r#""count":4,"type":"VEC3""#, &["accessors[0]", "4 elements"]),
            (r#""count":3,"type":"VEC3""#, r#""count":-1,"type":"VEC3""#, &["accessors[0]", "count"]),
            (r#""count":3,"type":"VEC3""#, r#""count":2.5,"type":"VEC3""#, &["accessors[0]", "count"]),
            (r#""count":3,"type":"VEC3""#, r#""type":"VEC3""#, &["accessors[0]", "\"count\" is missing"]),
            (r#""count":3,"type":"VEC3""#, r#""count":3,"byteOffset":4,"type":"VEC3""#, &["accessors[0]"]),
            (r#""count":3,"type":"SCALAR""#, r#""count":4,"type":"SCALAR""#, &["accessors[1]", "4 elements"]),
            (r#""type":"VEC3""#, r#""type":"VEC2""#, &["accessors[0]", "VEC2"]),
            (r#""type":"SCALAR""#, r#""type":"VEC3""#, &["accessors[1]", "SCALAR is needed"]),
            (r#""componentType":5126"#, r#""componentType":5130"#, &["accessors[0]", "5130"]),
            (r#""componentType":5123"#, r#""componentType":5122"#, &["primitives[0]", "indices"]),
            (
                r#"{"buffer":0,"byteLength":36}"#,
                r#"{"buffer":0,"byteOffset":8,"byteLength":36}"#,
                &["bufferViews[0]", "has only 42"],
            ),
            (
                r#"{"buffer":0,"byteLength":36}"#,
                r#"{"buffer":0,"byteLength":9000000000000000}"#,
                &["bufferViews[0]"],
            ),
            (
                r#"{"buffer":0,"byteLength":36}"#,
                r#"{"buffer":0,"byteLength":36,"byteStride":8}"#,
                &["bufferViews[0]", "byteStride of 8"],
            ),
            (
                r#"{"buffer":0,"byteLength":36}"#,
                r#"{"buffer":0,"byteLength":36,"byteStride":16}"#,
                &["accessors[0]"],
            ),
            (
                r#"{"buffer":0,"byteLength":36}"#,
                r#"{"buffer":3,"byteLength":36}"#,
                &["bufferViews[0]", "buffer 3"],
            ),
            (
                r#"{"buffer":0,"byteLength":36}"#,
                r#"{"byteLength":36}"#,
                &["bufferViews[0]", "\"buffer\" is missing"],
            ),
            (r#""POSITION":0"#, r#""POSITION":7"#, &["primitives[0]", "accessor 7"]),
            (r#""indices":1"#, r#""indices":1e15"#, &["primitives[0]", "accessor 1000000000000000"]),
            (r#""bufferView":1"#, r#""bufferView":2"#, &["accessors[1]", "buffer view 2"]),
            (r#"{"mesh":0}"#, r#"{"mesh":5}"#, &["nodes[0]", "mesh 5"]),
            (r#""byteLength":42,"uri""#, r#""byteLength":43,"uri""#, &["buffers[0]", "43 bytes", "only 42"]),
        ];
        for (from, to, because) in cases {
            assert_refused("bad.gltf", &edited(&triangle, from, to), because);
        }
        let hierarchies: [(&str, &[&str]); 5] = [
            (
                r#""nodes":[{"mesh":0,"children":[1]},{"children":[0]}],"scenes":[{"nodes":[0]}]"#,
                &["nodes[0]", "twice"],
            ),
            (r#""nodes":[{"children":[1,1]},{"mesh":0}]"#, &["nodes[1]", "twice"]),
            (r#""nodes":[{"mesh":0}],"scenes":[{"nodes":[4]}]"#, &["node 4"]),
            (r#""nodes":[{"mesh":0,"children":[-1]}]"#, &["nodes[0]", "children"]),
            (r#""nodes":[{"mesh":0}],"scene":3"#, &["scene, number 3"]),
        ];
        for (nodes, because) in hierarchies {
            assert_refused("bad.gltf", &edited(&triangle, r#""nodes":[{"mesh":0}]"#, nodes), because);
        }

        assert_refused(
            "wild.gltf",
            &simple_gltf(&TRIANGLE, Some((5123, &[0, 1, 3])), 4, ""),
            &["primitives[0]", "index 2 (byte 40 of buffer 0)", "vertex 3", "has 3"],
        );
        assert_refused(
            "wild.gltf",
            &simple_gltf(&TRIANGLE, Some((5125, &[0, u32::MAX, 1])), 4, ""),
            &["vertex 4294967295"],
        );
        assert_refused(
            "wild.gltf",
            &simple_gltf(&TRIANGLE, Some((5121, &[0, 1, 2, 255])), 5, ""),
            &["index 3", "vertex 255"],
        );
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let poisoned = simple_gltf(&[[0.0, 0.0, 0.0], [1.0, bad, 0.0], [0.0, 1.0, 0.0]], None, 4, "");
            assert_refused(
                "nan.gltf",
                &poisoned,
                &["primitives[0]", "vertex 1 (byte 12 of buffer 0)", "finite"],
            );
        }
        assert_refused(
            "bad.gltf",
            &edited(&triangle, "base64,AAAA", "base64,AA*A"),
            &["buffers[0]", "base64", "offset 2"],
        );
        assert_refused(
            "bad.gltf",
            &edited(&triangle, r#""meshes":["#, r#""meshes":{"a":["#),
            &["line 1", "JSON"],
        );
        let primitives = r#"[{"attributes":{"POSITION":0},"mode":4,"indices":1}]"#;
        assert_refused(
            "bad.gltf",
            &edited(&triangle, primitives, "3"),
            &["meshes[0]", "\"primitives\" is not a list"],
        );
        // Any proper prefix of the file is broken JSON.
        assert_every_cut_is_refused("triangle.gltf", &triangle);
        storm("triangle.gltf", &triangle);
    }

    #[test]
    fn gltf_cannot_make_the_reader_work_for_ever() {
        // A chain of nodes far deeper than any call stack.
        let depth = 100_000;
        let mut nodes = String::new();
        for n in 1..depth {
            nodes += &format!(r#"{{"children":[{n}]}},"#);
        }
        nodes += r#"{"mesh":0}"#;
        let deep = edited(
            &triangle_gltf(),
            r#""nodes":[{"mesh":0}]"#,
            &format!(r#""scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{nodes}]"#),
        );
        assert_eq!(good("deep.gltf", &deep).triangles, [[0, 1, 2]]);

        // A small file that puts one mesh of ten thousand flat triangles on two thousand nodes:
        // twenty million triangles to look at, none to keep. It is stopped, not obeyed.
        let flat = vec![0u32; 30_000];
        let nodes = vec![r#"{"mesh":0}"#; 2_000].join(",");
        let bomb = edited(&simple_gltf(&TRIANGLE, Some((5121, &flat)), 4, ""), r#"{"mesh":0}"#, &nodes);
        assert!(bomb.len() < 100_000);
        assert_refused("bomb.gltf", &bomb, &["too large"]);
        // The same goes for vertices: a million copies of a three-vertex mesh pass the limit.
        let nodes = vec![r#"{"mesh":0}"#; 1_400_000].join(",");
        let crowd = edited(&triangle_gltf(), r#"{"mesh":0}"#, &nodes);
        assert_refused("crowd.gltf", &crowd, &["too large", "4000000 vertices"]);
    }

    #[test]
    fn glb_hostile_containers_are_refused() {
        let file = glb_sample();
        assert_every_cut_is_refused("square.glb", &file);
        storm("square.glb", &file);

        let patched = |at: usize, value: u32| {
            let mut bytes = file.clone();
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
            bytes
        };
        assert_refused("square.glb", &patched(4, 1), &["GLB, byte 4", "version 1"]);
        assert_refused("square.glb", &patched(8, file.len() as u32 + 1), &["GLB, byte 8", "cut short"]);
        assert_refused("square.glb", &patched(8, u32::MAX), &["GLB, byte 8", "4294967295 bytes"]);
        assert_refused("square.glb", &patched(8, 5), &["GLB, byte 8"]);
        assert_refused("square.glb", &patched(8, 14), &["GLB, byte 12", "header of a chunk"]);
        assert_refused("square.glb", &patched(12, u32::MAX), &["GLB, byte 12", "4294967295 bytes"]);
        assert_refused("square.glb", &patched(16, CHUNK_BIN), &["GLB, byte 12", "first chunk"]);
        // The header may stop before the binary chunk; then the buffer has nothing behind it.
        let json_length = le_u32(&file, 12).unwrap();
        assert_refused("square.glb", &patched(8, 20 + json_length), &["buffers[0]", "no data"]);
        // A binary chunk of some other kind is not the buffer either.
        let bin_header = 20 + json_length as usize;
        assert_refused("square.glb", &patched(bin_header + 4, 0x1234_5678), &["buffers[0]", "no data"]);
        // A buffer that claims more than the chunk holds.
        let greedy = glb(r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":101}]}"#, &[0; 100]);
        assert_eq!(good("greedy.glb", &greedy), TriMesh::default(), "an unused buffer is never looked at");
        let greedy = glb(
            r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":101}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}]}"#,
            &[0; 100],
        );
        assert_refused("greedy.glb", &greedy, &["buffers[0]", "101 bytes", "only 100"]);
        // JSON that is not text.
        let mut garbled = file.clone();
        garbled[40] = 0xFF;
        assert_refused("square.glb", &garbled, &["glTF, byte 40", "UTF-8"]);
        let mut broken = file.clone();
        broken[20] = b'[';
        assert_refused("square.glb", &broken, &["JSON"]);
    }

    // ----- everything else -----

    #[test]
    fn formats_are_told_by_content_before_extension() {
        let stl = stl_binary(b"made by hand", &soup(&house()));
        assert_eq!(detect("house.dat", OBJ_HOUSE.as_bytes()), Some(Format::Obj));
        assert_eq!(detect("house.obj", &stl), Some(Format::Stl));
        assert_eq!(detect("house.obj", STL_HOUSE.as_bytes()), Some(Format::Stl));
        assert_eq!(detect("house.stl", PLY_HOUSE.as_bytes()), Some(Format::Ply));
        assert_eq!(detect("house.stl", &ply_binary(true, "vertex_indices")), Some(Format::Ply));
        assert_eq!(detect("house.ply", &glb_sample()), Some(Format::Gltf));
        assert_eq!(detect("house.ply", &triangle_gltf()), Some(Format::Gltf));
        // A file that is misnamed still reads as what it is.
        assert_eq!(good("house.gltf", &stl), house());
        assert_eq!(good("house", PLY_HOUSE.as_bytes()), house());
        // Contents that say nothing leave it to the name, in any case of letters.
        for (name, format) in [
            ("a.OBJ", Format::Obj),
            ("a.Stl", Format::Stl),
            ("a.ply", Format::Ply),
            ("a.gltf", Format::Gltf),
            ("b.a.GLB", Format::Gltf),
        ] {
            assert_eq!(detect(name, b"\x01\x02\x03"), Some(format), "{name}");
            assert_refused(name, b"\x01\x02\x03", &[]);
        }
        // One or two letters that happen to be an OBJ keyword do not outweigh the name: this is
        // how a cut "glTF", "solid" or "ply" starts.
        for (name, start) in
            [("a.glb", &b"g"[..]), ("a.stl", b"s"), ("a.stl", b"so"), ("a.ply", b"p"), ("a.glb", b"g\n")]
        {
            assert_ne!(detect(name, start), Some(Format::Obj), "{name}");
        }
        assert_eq!(detect("a.stl", b"g gable\n"), Some(Format::Obj));
        assert_eq!(detect("a.stl", b"\n# made by hand\n\n  v 1 2 3"), Some(Format::Obj));
        assert_eq!(detect("a.stl", b"# only a comment\n"), Some(Format::Stl));
        for name in ["notes.txt", "stl", "", "a.obj.bak"] {
            assert_eq!(detect(name, b"hello there"), None, "{name}");
            assert_refused(name, b"hello there", &["not a 3D model"]);
        }
        assert_refused("a.obj", b"", &["empty"]);
        assert_eq!(Format::Gltf.name(), "glTF");
    }

    #[test]
    fn mesh_helpers() {
        let mut mesh = house();
        assert_eq!(mesh.bounds(), (v3(0.0, 0.0, -0.5), v3(1.5, 3.0, 0.0)));
        assert!(!mesh.is_empty());
        let empty = TriMesh::default();
        assert_eq!(empty.bounds(), (Vec3::ZERO, Vec3::ZERO));
        assert!(empty.is_empty());

        // Without the wall's first triangle vertex 1 is unused; without the gable, vertex 4.
        mesh.triangles = vec![[0, 2, 3]];
        mesh.remove_unused_vertices();
        assert_eq!(mesh.positions, [v3(0.0, 0.0, 0.0), v3(1.5, 2.0, 0.0), v3(0.0, 2.0, 0.0)]);
        assert_eq!(mesh.triangles, [[0, 1, 2]]);
        let again = mesh.clone();
        mesh.remove_unused_vertices();
        assert_eq!(mesh, again);

        // A hand-made mesh that points outside its positions loses those triangles and nothing
        // else; it does not panic.
        let mut wild = TriMesh { positions: house().positions, triangles: vec![[4, 3, 9], [4, 3, 2]] };
        wild.remove_unused_vertices();
        assert_eq!(wild.positions.len(), 3);
        assert_eq!(wild.triangles, [[2, 1, 0]]);
        let mut hollow = TriMesh { positions: house().positions, triangles: Vec::new() };
        hollow.remove_unused_vertices();
        assert_eq!(hollow, TriMesh::default());
    }

    #[test]
    fn mesh_bytes_round_trip() {
        let mesh = house();
        let bytes = mesh.to_bytes();
        assert_eq!(&bytes[..8], b"CCMESH1\0");
        assert_eq!(&bytes[8..16], [5, 0, 0, 0, 3, 0, 0, 0]);
        assert_eq!(bytes.len(), 16 + 5 * 12 + 3 * 12);
        assert_eq!(bytes[16 + 12..16 + 16], 1.5f32.to_le_bytes(), "x of the second vertex");
        assert_eq!(
            bytes[16 + 60 + 12 + 8..16 + 60 + 12 + 12],
            [3, 0, 0, 0],
            "last corner of the second triangle"
        );
        assert_eq!(TriMesh::from_bytes(&bytes), Ok(mesh));
        assert_eq!(TriMesh::from_bytes(&TriMesh::default().to_bytes()), Ok(TriMesh::default()));
    }

    #[test]
    fn mesh_bytes_are_checked_like_any_other_file() {
        let bytes = house().to_bytes();
        let refusal = |bytes: &[u8]| TriMesh::from_bytes(bytes).unwrap_err().to_string();
        for cut in 0..bytes.len() {
            assert!(TriMesh::from_bytes(&bytes[..cut]).is_err(), "cut to {cut} bytes");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(refusal(&longer).contains("take 112 bytes, but there are 113"), "{}", refusal(&longer));
        assert!(refusal(b"CCMESH2\0\0\0\0\0\0\0\0\0").contains("mesh data, byte 0"));

        let patched = |at: usize, value: [u8; 4]| {
            let mut bytes = bytes.clone();
            bytes[at..at + 4].copy_from_slice(&value);
            bytes
        };
        // Counts that the data cannot back, small and absurd: nothing is reserved for them.
        assert!(refusal(&patched(8, 6u32.to_le_bytes())).contains("6 vertices"));
        assert!(refusal(&patched(12, 2u32.to_le_bytes())).contains("2 triangles"));
        assert!(refusal(&patched(8, u32::MAX.to_le_bytes())).contains("too large"));
        assert!(refusal(&patched(12, 8_000_001u32.to_le_bytes())).contains("too large"));
        assert!(refusal(&patched(8, 4_000_000u32.to_le_bytes())).contains("4000000 vertices"));
        // The first corner of the third triangle, and the y of the second vertex.
        let message = refusal(&patched(16 + 60 + 24, 5u32.to_le_bytes()));
        assert!(message.contains("mesh data, byte 100") && message.contains("vertex 5"), "{message}");
        for bad in [f32::NAN, f32::INFINITY] {
            let message = refusal(&patched(16 + 12 + 4, bad.to_le_bytes()));
            assert!(message.contains("mesh data, byte 28") && message.contains("finite"), "{message}");
        }
        // A triangle without area is dropped here as everywhere else.
        let flat = TriMesh::from_bytes(&patched(16 + 60, 1u32.to_le_bytes())).unwrap();
        assert_eq!(flat.triangles, [[0, 2, 3], [3, 2, 4]]);

        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..4000 {
            let mut damaged = bytes.clone();
            let at = (rng.next() % damaged.len() as u64) as usize;
            damaged[at] = rng.next() as u8;
            if let Ok(mesh) = TriMesh::from_bytes(&damaged) {
                assert_sound(&mesh);
            }
        }
    }

    #[test]
    fn every_sample_survives_a_storm_of_damage() {
        storm("house.obj", OBJ_HOUSE.as_bytes());
        storm("house.gltf", &simple_gltf(&SQUARE, Some((5125, &[0, 1, 2, 3])), 6, r#","scale":[2,2,2]"#));
        // And read under the wrong name, so that the detection is part of what is shaken.
        storm("house.obj", &stl_binary(b"solid house", &soup(&house())));
        storm("house", &ply_binary(false, "vertex_index"));
        storm("house", &glb_sample());
    }
}
