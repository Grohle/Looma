//! The drawing as DWG of release 2000 (AC1015): what `Sheet::dxf(false)` draws, for the programs that
//! open nothing else. Written from the Open Design specification of the format, which is public.
//!
//! The file is a list of objects, each a stream of bits that ends with its references to others, and a
//! map from the number of every object (its handle) to where it lies. Everything else is what any
//! drawing must have: its variables, the tables of layers, styles and kinds of line, and two layouts.
//! Millimetres. The same drawing always gives the same bytes, so its dates are fixed ones.

use crate::sheet::{Mark, Sheet, Stroke, Word};
use cc_core::math::Vec2;

// ---- what the objects are -----------------------------------------------------------------------

const TEXT: u16 = 1;
const BLOCK: u16 = 4;
const ENDBLK: u16 = 5;
const LINE: u16 = 19;
const DICTIONARY: u16 = 42;
const BLOCK_CONTROL: u16 = 48;
const BLOCK_HEADER: u16 = 49;
const LAYER_CONTROL: u16 = 50;
const LAYER: u16 = 51;
const STYLE_CONTROL: u16 = 52;
const STYLE: u16 = 53;
const LTYPE_CONTROL: u16 = 56;
const LTYPE: u16 = 57;
const VIEW_CONTROL: u16 = 60;
const UCS_CONTROL: u16 = 62;
const VPORT_CONTROL: u16 = 64;
const VPORT: u16 = 65;
const APPID_CONTROL: u16 = 66;
const APPID: u16 = 67;
const DIMSTYLE_CONTROL: u16 = 68;
const DIMSTYLE: u16 = 69;
const VIEWPORTS_CONTROL: u16 = 70;
const MLINESTYLE: u16 = 73;
const LWPOLYLINE: u16 = 77;
const PLACEHOLDER: u16 = 80;
const LAYOUT: u16 = 82;
/// The first of the kinds that the file itself declares: a dictionary with a default.
const DICTIONARY_WITH_DEFAULT: u16 = 500;

/// Handles of what every drawing has. Those of the layers and of what is drawn come after.
mod h {
    pub const BLOCKS: u32 = 0x01;
    pub const LAYERS: u32 = 0x02;
    pub const STYLES: u32 = 0x03;
    pub const LTYPES: u32 = 0x05;
    pub const VIEWS: u32 = 0x06;
    pub const UCSS: u32 = 0x07;
    pub const VPORTS: u32 = 0x08;
    pub const APPIDS: u32 = 0x09;
    pub const DIMSTYLES: u32 = 0x0A;
    pub const VIEWPORTS: u32 = 0x0B;
    pub const NAMED: u32 = 0x0C;
    pub const GROUPS: u32 = 0x0D;
    pub const PLOT_STYLES: u32 = 0x0E;
    pub const NORMAL: u32 = 0x0F;
    pub const LAYER_0: u32 = 0x10;
    pub const STANDARD: u32 = 0x11;
    pub const ACAD: u32 = 0x12;
    pub const BYBLOCK: u32 = 0x14;
    pub const BYLAYER: u32 = 0x15;
    pub const CONTINUOUS: u32 = 0x16;
    pub const MLINE_STYLES: u32 = 0x17;
    pub const MLINE: u32 = 0x18;
    pub const PLOT_SETTINGS: u32 = 0x19;
    pub const LAYOUTS: u32 = 0x1A;
    pub const PAPER: u32 = 0x1B;
    pub const MODEL: u32 = 0x1F;
    pub const ACTIVE: u32 = 0x23;
    pub const DIMSTYLE: u32 = 0x24;
    /// The layers, then what is drawn.
    pub const FREE: u32 = 0x30;
}

// What one object is to another that names it.
const OWNS: u8 = 2;
const OWNS_HARD: u8 = 3;
const POINTS: u8 = 4;
const POINTS_HARD: u8 = 5;

const VERSION: &[u8; 6] = b"AC1015";
/// The release's number and its revision, as the file's sections say them.
const RELEASE: u8 = 0x17;
const REVISION: u8 = 6;
/// Windows Latin 1.
const CODE_PAGE: u16 = 30;
/// Noon of the first day of 2000, as a day and the milliseconds of it.
const DATE: (u32, u32) = (2_451_545, 0);
const GUID: &str = "{00000000-0000-0000-0000-000000000000}";
/// Extents of what has nothing in it.
const NOWHERE: f64 = 1e20;

// ---- bits -----------------------------------------------------------------------------------------

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    /// Bits used of the last byte; zero when it is full.
    used: u32,
}

impl Bits {
    fn len(&self) -> usize {
        self.bytes.len() * 8 - if self.used == 0 { 0 } else { 8 - self.used as usize }
    }

    /// The lowest `n` bits of `value`, the highest of them first.
    fn bits(&mut self, value: u8, n: u32) -> &mut Bits {
        let value = value << (8 - n);
        match self.bytes.last_mut() {
            Some(last) if self.used > 0 => {
                *last |= value >> self.used;
                if self.used + n > 8 {
                    self.bytes.push(value << (8 - self.used));
                }
            }
            _ => self.bytes.push(value),
        }
        self.used = (self.used + n) % 8;
        self
    }

    fn raw(&mut self, bytes: &[u8]) -> &mut Bits {
        if self.used == 0 {
            self.bytes.extend_from_slice(bytes);
        } else {
            for &b in bytes {
                self.bits(b, 8);
            }
        }
        self
    }

    fn append(&mut self, other: &Bits) {
        let whole = other.len() / 8;
        self.raw(&other.bytes[..whole]);
        if other.used > 0 {
            self.bits(other.bytes[whole] >> (8 - other.used), other.used);
        }
    }

    fn flag(&mut self, on: bool) -> &mut Bits {
        self.bits(on.into(), 1)
    }

    fn flags(&mut self, all: &[u8]) -> &mut Bits {
        for &f in all {
            self.bits(f, 1);
        }
        self
    }

    /// A short number, in as few bits as it takes.
    fn short(&mut self, v: u16) -> &mut Bits {
        match v {
            0 => self.bits(2, 2),
            256 => self.bits(3, 2),
            1..=255 => self.bits(1, 2).bits(v as u8, 8),
            _ => self.bits(0, 2).raw(&v.to_le_bytes()),
        }
    }

    fn shorts(&mut self, all: &[u16]) -> &mut Bits {
        for &v in all {
            self.short(v);
        }
        self
    }

    fn long(&mut self, v: u32) -> &mut Bits {
        match v {
            0 => self.bits(2, 2),
            1..=255 => self.bits(1, 2).bits(v as u8, 8),
            _ => self.bits(0, 2).raw(&v.to_le_bytes()),
        }
    }

    fn double(&mut self, v: f64) -> &mut Bits {
        if v == 0.0 {
            self.bits(2, 2)
        } else if v == 1.0 {
            self.bits(1, 2)
        } else {
            self.bits(0, 2).raw(&v.to_le_bytes())
        }
    }

    fn doubles(&mut self, all: &[f64]) -> &mut Bits {
        for &v in all {
            self.double(v);
        }
        self
    }

    /// Numbers always written whole.
    fn whole(&mut self, all: &[f64]) -> &mut Bits {
        for v in all {
            self.raw(&v.to_le_bytes());
        }
        self
    }

    /// A number that is often `usual`.
    fn near(&mut self, v: f64, usual: f64) -> &mut Bits {
        if v == usual {
            self.bits(0, 2)
        } else {
            self.bits(3, 2).raw(&v.to_le_bytes())
        }
    }

    fn text(&mut self, text: &str) -> &mut Bits {
        let mut bytes = Vec::new();
        for c in text.chars() {
            encode(c, &mut bytes);
            // The length is a short number; nothing the program writes comes near.
            if bytes.len() > 30_000 {
                break;
            }
        }
        self.short(bytes.len() as u16).raw(&bytes)
    }

    fn handle(&mut self, code: u8, handle: u32) -> &mut Bits {
        let bytes = handle.to_be_bytes();
        let from = handle.leading_zeros() as usize / 8;
        self.bits(code, 4).bits((4 - from) as u8, 4).raw(&bytes[from..])
    }

    fn handles(&mut self, code: u8, all: &[u32]) -> &mut Bits {
        for &x in all {
            self.handle(code, x);
        }
        self
    }

    fn date(&mut self, (day, ms): (u32, u32)) -> &mut Bits {
        self.long(day).long(ms)
    }
}

/// Characters of Windows Latin 1 that are elsewhere in Unicode: those of 0x80 to 0x9F.
const WINDOWS: [char; 32] = [
    '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0', '‘', '’', '“',
    '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
];

/// A character in the drawing's code page, or as the escape CAD programs read in any text.
fn encode(c: char, out: &mut Vec<u8>) {
    let code = u32::from(c);
    if c.is_control() {
        out.push(b' ');
    } else if code < 0x80 || (0xA0..0x100).contains(&code) {
        out.push(code as u8);
    } else if let Some(i) = WINDOWS.iter().position(|&w| w == c) {
        out.push(0x80 + i as u8);
    } else if code < 0x1_0000 {
        out.extend_from_slice(format!("\\U+{code:04X}").as_bytes());
    } else {
        out.push(b'?');
    }
}

/// The check each part of the file ends with.
fn crc(seed: u16, bytes: &[u8]) -> u16 {
    bytes.iter().fold(seed, |mut crc, &b| {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { 0xA001 } else { 0 };
        }
        crc
    })
}

const SEED: u16 = 0xC0C1;

/// What marks where a part begins; inverted, where it ends.
type Sentinel = [u8; 16];
const VARIABLES: Sentinel =
    [0xCF, 0x7B, 0x1F, 0x23, 0xFD, 0xDE, 0x38, 0xA9, 0x5F, 0x7C, 0x68, 0xB8, 0x4E, 0x6D, 0x33, 0x5F];
const CLASSES: Sentinel =
    [0x8D, 0xA1, 0xC4, 0xB8, 0xC4, 0xA9, 0xF8, 0xC5, 0xC0, 0xDC, 0xF4, 0x5F, 0xE7, 0xCF, 0xB6, 0x8A];
const SECOND_HEADER: Sentinel =
    [0xD4, 0x7B, 0x21, 0xCE, 0x28, 0x93, 0x9F, 0xBF, 0x53, 0x24, 0x40, 0x09, 0x12, 0x3C, 0xAA, 0x01];
const PREVIEW: Sentinel =
    [0x1F, 0x25, 0x6D, 0x07, 0xD4, 0x36, 0x28, 0x28, 0x9D, 0x57, 0xCA, 0x3F, 0x9D, 0x44, 0x10, 0x2B];
/// Ends the file's header, which begins with its version.
const HEADER_END: Sentinel =
    [0x95, 0xA0, 0x4E, 0x28, 0x99, 0x82, 0x1A, 0xE5, 0x5E, 0x41, 0xE0, 0x5F, 0x9D, 0x3A, 0x4D, 0x00];

/// A part between its two marks, with its length and its check. `spare` bytes that mean nothing come
/// after the check and are part of the length.
fn framed(sentinel: Sentinel, data: &[u8], spare: usize) -> Vec<u8> {
    let mut out = sentinel.to_vec();
    out.extend_from_slice(&((data.len() + spare) as u32).to_le_bytes());
    out.extend_from_slice(data);
    out.extend_from_slice(&crc(SEED, &out[16..]).to_le_bytes());
    out.resize(out.len() + spare, 0);
    out.extend(sentinel.map(|b| !b));
    out
}

// ---- the file -------------------------------------------------------------------------------------

/// A coordinate with the four decimals the DXF has.
fn mm(v: f32) -> f64 {
    (f64::from(v) * 1e4).round_ties_even() / 1e4
}

fn xy(p: Vec2) -> [f64; 2] {
    [mm(p.x), mm(p.y)]
}

#[derive(Default)]
struct Objects {
    out: Vec<u8>,
    /// Every handle and where its object lies among them.
    map: Vec<(u32, usize)>,
    /// Whether there are lines, and so extents.
    drawn: bool,
}

/// Which of the drawing's two spaces a thing is in.
#[derive(Clone, Copy)]
enum Space {
    Paper = 1,
    Model = 2,
}

impl Objects {
    /// An object's own data and what it refers to, with what goes round them.
    fn put(&mut self, kind: u16, handle: u32, data: &Bits, refs: &Bits) {
        let mut b = Bits::default();
        b.short(kind);
        // Where the references begin, which counts itself.
        let mut tail = Bits::default();
        tail.handle(0, handle).short(0).append(data);
        let refs_at = b.len() + 32 + tail.len();
        b.raw(&(refs_at as u32).to_le_bytes()).append(&tail);
        b.append(refs);
        self.map.push((handle, self.out.len()));
        let from = self.out.len();
        let mut size = b.bytes.len();
        while size > 0x7FFF {
            self.out.extend_from_slice(&((size & 0x7FFF) as u16 | 0x8000).to_le_bytes());
            size >>= 15;
        }
        self.out.extend_from_slice(&(size as u16).to_le_bytes());
        self.out.extend_from_slice(&b.bytes);
        let check = crc(SEED, &self.out[from..]);
        self.out.extend_from_slice(&check.to_le_bytes());
    }

    /// Something that is not drawn. One in a dictionary (`told`) has its owner told of its changes.
    fn object(&mut self, kind: u16, handle: u32, owner: u32, told: bool, data: &Bits, refs: &Bits) {
        let mut all = Bits::default();
        all.long(told.into()).append(data);
        let mut links = Bits::default();
        links.handle(POINTS, owner);
        if told {
            links.handle(POINTS, owner);
        }
        links.handle(OWNS_HARD, 0).append(refs);
        self.put(kind, handle, &all, &links);
    }

    /// A table: what it holds, and what it holds without counting it.
    fn table(&mut self, kind: u16, handle: u32, entries: &[u32], apart: &[u32]) {
        let mut data = Bits::default();
        data.long(entries.len() as u32);
        if kind == DIMSTYLE_CONTROL {
            data.bits(0, 8);
        }
        let mut refs = Bits::default();
        refs.handles(OWNS, entries).handles(OWNS_HARD, apart);
        self.object(kind, handle, 0, false, &data, &refs);
    }

    /// An entry of a table: its name, its data and, after the drawing it might come from, its references.
    fn entry(&mut self, kind: u16, handle: u32, table: u32, name: &str, data: &Bits, refs: &Bits) {
        let mut all = Bits::default();
        all.text(name).flag(true).short(0).flag(false).append(data);
        let mut links = Bits::default();
        links.handle(POINTS_HARD, 0).append(refs);
        self.object(kind, handle, table, false, &all, &links);
    }

    fn dictionary(&mut self, handle: u32, owner: u32, entries: &[(&str, u32)]) {
        let mut data = Bits::default();
        let mut refs = Bits::default();
        // When a copy meets one of the same name, the one that is there stays.
        data.long(entries.len() as u32).short(1).bits(0, 8);
        for &(name, item) in entries {
            data.text(name);
            refs.handle(OWNS, item);
        }
        if handle == h::PLOT_STYLES {
            refs.handle(POINTS_HARD, h::NORMAL);
            self.object(DICTIONARY_WITH_DEFAULT, handle, owner, true, &data, &refs);
        } else {
            self.object(DICTIONARY, handle, owner, owner != 0, &data, &refs);
        }
    }

    /// Something drawn, on its layer. `links` are its neighbours, when it is in a chain.
    fn entity(
        &mut self,
        kind: u16,
        handle: u32,
        space: Space,
        layer: u32,
        links: Option<(u32, u32)>,
        (data, refs): (&Bits, &Bits),
    ) {
        let mut all = Bits::default();
        all.flag(false).bits(space as u8, 2).long(0).flag(links.is_none());
        // Its layer's colour, kind of line, plot style and width; seen.
        all.short(256).double(1.0).bits(0, 2).bits(0, 2).short(0).bits(29, 8).append(data);
        let mut all_refs = Bits::default();
        all_refs.handle(OWNS_HARD, 0);
        if let Some((before, after)) = links {
            all_refs.handle(POINTS, before).handle(POINTS, after);
        }
        all_refs.handle(POINTS_HARD, layer).append(refs);
        self.put(kind, handle, &all, &all_refs);
    }

    /// A space: its block, with where its entities begin and end, its two marks and its layout.
    fn space(&mut self, space: Space, ends: (u32, u32), (lo, hi): (Vec2, Vec2)) {
        let none = Bits::default();
        let (at, name) = match space {
            Space::Paper => (h::PAPER, "*Paper_Space"),
            Space::Model => (h::MODEL, "*Model_Space"),
        };
        let mut data = Bits::default();
        // Not anonymous, without attributes, not from another drawing.
        data.flags(&[0, 0, 0, 0, 0]).doubles(&[0.0; 3]).text("").bits(0, 8).text("").long(0);
        let mut refs = Bits::default();
        refs.handle(OWNS_HARD, at + 1).handles(POINTS, &[ends.0, ends.1]);
        refs.handle(OWNS_HARD, at + 2).handle(POINTS_HARD, at + 3);
        self.entry(BLOCK_HEADER, at, h::BLOCKS, name, &data, &refs);
        let mut data = Bits::default();
        data.text(name);
        self.entity(BLOCK, at + 1, space, h::LAYER_0, None, (&data, &none));
        self.entity(ENDBLK, at + 2, space, h::LAYER_0, None, (&none, &none));

        let model = matches!(space, Space::Model);
        let mut b = Bits::default();
        // How it would be printed: nothing chosen yet. Paper in millimetres, at true size.
        b.text("").text("none_device").short(if model { 1712 } else { 688 });
        b.doubles(&[0.0; 6]).text("").doubles(&[0.0; 2]);
        b.shorts(&[1, 0, if model { 0 } else { 5 }]).doubles(&[0.0; 4]).text("");
        b.doubles(&[1.0, 1.0]).text("").short(if model { 0 } else { 16 }).double(1.0).doubles(&[0.0; 2]);
        b.text(if model { "Model" } else { "Layout1" }).long((!model).into()).short(1);
        b.doubles(&[0.0; 3]).whole(&[0.0, 0.0, 420.0, 297.0]).doubles(&[0.0; 3]);
        b.doubles(&[1.0, 0.0, 0.0]).doubles(&[0.0, 1.0, 0.0]).double(0.0).short(0);
        b.doubles(&extents(model && self.drawn, lo, hi));
        let mut refs = Bits::default();
        refs.handles(POINTS, &[at, if model { h::ACTIVE } else { 0 }]).handles(POINTS_HARD, &[0, 0]);
        self.object(LAYOUT, at + 3, h::LAYOUTS, true, &b, &refs);
    }
}

fn extents(some: bool, lo: Vec2, hi: Vec2) -> [f64; 6] {
    if some {
        [mm(lo.x), mm(lo.y), 0.0, mm(hi.x), mm(hi.y), 0.0]
    } else {
        [NOWHERE, NOWHERE, NOWHERE, -NOWHERE, -NOWHERE, -NOWHERE]
    }
}

/// The file. `strokes` and `words` are in the order of the DXF.
pub fn write(sheet: &Sheet) -> Vec<u8> {
    let (objects, seed, bounds) = objects(sheet);
    let variables = framed(VARIABLES, &variables(seed, objects.drawn, bounds), 0);
    let classes = framed(CLASSES, &classes(), 0);
    // What the header says of each of the five parts: which, where, how long.
    const PARTS: usize = 5;
    let header = 25 + 9 * PARTS + 2 + 16;
    let variables_at = header;
    let classes_at = variables_at + variables.len();
    let objects_at = classes_at + classes.len() + 0x200;
    let map_at = objects_at + objects.out.len();
    let map = map(&objects.map, objects_at);
    let free_at = map_at + map.len();
    let free = free_space(objects.map.len(), objects_at);
    let template_at = free_at + free.len();
    // No description; metric.
    let template = [0, 0, 1, 0];
    let second_at = template_at + template.len();
    let parts = [
        (variables_at, variables.len()),
        (classes_at, classes.len()),
        (map_at, map.len()),
        (free_at, free.len()),
        (template_at, template.len()),
    ];
    let second = second_header(second_at, &parts, seed);
    let preview_at = second_at + second.len();

    let mut out = VERSION.to_vec();
    out.extend_from_slice(&[0, 0, 0, 0, 0, REVISION, 1]);
    out.extend_from_slice(&(preview_at as u32).to_le_bytes());
    out.extend_from_slice(&[RELEASE, REVISION]);
    out.extend_from_slice(&CODE_PAGE.to_le_bytes());
    out.extend_from_slice(&(PARTS as u32).to_le_bytes());
    for (i, &(at, size)) in parts.iter().enumerate() {
        out.push(i as u8);
        out.extend_from_slice(&(at as u32).to_le_bytes());
        out.extend_from_slice(&(size as u32).to_le_bytes());
    }
    // The check of a header with five parts is turned by this number.
    out.extend_from_slice(&(crc(0, &out) ^ 0x3CC4).to_le_bytes());
    out.extend_from_slice(&HEADER_END);
    out.extend_from_slice(&variables);
    out.extend_from_slice(&classes);
    out.resize(objects_at, 0);
    out.extend_from_slice(&objects.out);
    out.extend_from_slice(&map);
    out.extend_from_slice(&free);
    out.extend_from_slice(&template);
    out.extend_from_slice(&second);
    // No preview: one byte that says there are no pictures.
    out.extend_from_slice(&PREVIEW);
    out.extend_from_slice(&[1, 0, 0, 0, 0]);
    out.extend(PREVIEW.map(|b| !b));
    out
}

/// Everything in the drawing, the first handle nobody has, and the drawing's bounds.
fn objects(sheet: &Sheet) -> (Objects, u32, (Vec2, Vec2)) {
    let none = Bits::default();
    let mut o = Objects { drawn: !sheet.strokes.is_empty(), ..Objects::default() };
    let layers: Vec<&str> = Mark::ALL.iter().map(|m| m.layer()).chain(["TEXT"]).collect();
    let layer_at = |i: usize| h::FREE + i as u32;
    let first = layer_at(layers.len());

    // What is drawn, in the order of the DXF: piece by piece, its lines and then its words.
    let mut drawn: Vec<(u16, u32, Bits, Bits)> = Vec::new();
    for piece in (0..sheet.pieces.len()).chain([usize::MAX]) {
        for s in sheet.strokes.iter().filter(|s| s.piece == piece) {
            let layer = layer_at(Mark::ALL.iter().position(|&m| m == s.mark).unwrap_or(0));
            stroke(s, |kind, data| drawn.push((kind, layer, data, Bits::default())));
        }
        for w in sheet.words.iter().filter(|w| w.piece == piece) {
            let mut refs = Bits::default();
            refs.handle(POINTS_HARD, h::STANDARD);
            drawn.push((TEXT, layer_at(layers.len() - 1), word(w), refs));
        }
    }
    let seed = first + drawn.len() as u32;
    let ends = if drawn.is_empty() { (0, 0) } else { (first, seed - 1) };
    let bounds = if o.drawn { sheet.bounds() } else { (Vec2::ZERO, Vec2::ZERO) };

    let all_layers: Vec<u32> = std::iter::once(h::LAYER_0).chain((0..layers.len()).map(layer_at)).collect();
    o.table(BLOCK_CONTROL, h::BLOCKS, &[], &[h::MODEL, h::PAPER]);
    o.table(LAYER_CONTROL, h::LAYERS, &all_layers, &[]);
    o.table(STYLE_CONTROL, h::STYLES, &[h::STANDARD], &[]);
    o.table(LTYPE_CONTROL, h::LTYPES, &[h::CONTINUOUS], &[h::BYBLOCK, h::BYLAYER]);
    o.table(VIEW_CONTROL, h::VIEWS, &[], &[]);
    o.table(UCS_CONTROL, h::UCSS, &[], &[]);
    o.table(VPORT_CONTROL, h::VPORTS, &[h::ACTIVE], &[]);
    o.table(APPID_CONTROL, h::APPIDS, &[h::ACAD], &[]);
    o.table(DIMSTYLE_CONTROL, h::DIMSTYLES, &[h::DIMSTYLE], &[]);
    o.table(VIEWPORTS_CONTROL, h::VIEWPORTS, &[], &[]);
    let named = [
        ("ACAD_GROUP", h::GROUPS),
        ("ACAD_LAYOUT", h::LAYOUTS),
        ("ACAD_MLINESTYLE", h::MLINE_STYLES),
        ("ACAD_PLOTSETTINGS", h::PLOT_SETTINGS),
        ("ACAD_PLOTSTYLENAME", h::PLOT_STYLES),
    ];
    o.dictionary(h::NAMED, 0, &named);
    o.dictionary(h::GROUPS, h::NAMED, &[]);
    o.dictionary(h::PLOT_STYLES, h::NAMED, &[("Normal", h::NORMAL)]);
    o.object(PLACEHOLDER, h::NORMAL, h::PLOT_STYLES, true, &none, &none);
    layer(&mut o, h::LAYER_0, "0");

    let mut data = Bits::default();
    data.flags(&[0, 0]).doubles(&[0.0, 1.0, 0.0]).bits(0, 8).double(2.5).text("txt").text("");
    o.entry(STYLE, h::STANDARD, h::STYLES, "Standard", &data, &none);
    let mut data = Bits::default();
    data.bits(0, 8);
    o.entry(APPID, h::ACAD, h::APPIDS, "ACAD", &data, &none);
    for (at, name, about) in [
        (h::BYBLOCK, "ByBlock", ""),
        (h::BYLAYER, "ByLayer", ""),
        (h::CONTINUOUS, "Continuous", "Solid line"),
    ] {
        let mut data = Bits::default();
        // Without dashes, and the room their words would have.
        data.text(about).double(0.0).bits(b'A', 8).bits(0, 8).raw(&[0; 256]);
        o.entry(LTYPE, at, h::LTYPES, name, &data, &none);
    }
    o.dictionary(h::MLINE_STYLES, h::NAMED, &[("Standard", h::MLINE)]);
    let mut data = Bits::default();
    let square = std::f64::consts::FRAC_PI_2;
    data.text("Standard").text("").short(0).short(256).doubles(&[square, square]).bits(2, 8);
    data.double(0.5).short(256).short(32767).double(-0.5).short(256).short(32767);
    o.object(MLINESTYLE, h::MLINE, h::MLINE_STYLES, true, &data, &none);
    o.dictionary(h::PLOT_SETTINGS, h::NAMED, &[]);
    o.dictionary(h::LAYOUTS, h::NAMED, &[("Layout1", h::PAPER + 3), ("Model", h::MODEL + 3)]);
    o.space(Space::Paper, (0, 0), bounds);
    o.space(Space::Model, ends, bounds);
    let mut refs = Bits::default();
    refs.handles(POINTS_HARD, &[0, 0]);
    o.entry(VPORT, h::ACTIVE, h::VPORTS, "*Active", &viewport(bounds), &refs);
    let mut data = Bits::default();
    dimensions(&mut data);
    // Widths of its lines, as the block they are in.
    data.shorts(&[65534, 65534]).flag(false);
    let mut refs = Bits::default();
    refs.handles(POINTS_HARD, &[h::STANDARD, 0, 0, 0, 0]);
    o.entry(DIMSTYLE, h::DIMSTYLE, h::DIMSTYLES, "Standard", &data, &refs);

    for (i, name) in layers.iter().enumerate() {
        layer(&mut o, layer_at(i), name);
    }
    for (i, (kind, layer, data, refs)) in drawn.iter().enumerate() {
        let at = first + i as u32;
        let before = if i == 0 { 0 } else { at - 1 };
        let after = if at + 1 == seed { 0 } else { at + 1 };
        o.entity(*kind, at, Space::Model, *layer, Some((before, after)), (data, refs));
    }
    (o, seed, bounds)
}

/// On, plotted, white or black, with whole lines of the usual width.
fn layer(o: &mut Objects, at: u32, name: &str) {
    let mut data = Bits::default();
    data.short(16 | 31 << 5).short(7);
    let mut refs = Bits::default();
    refs.handles(POINTS_HARD, &[h::NORMAL, h::CONTINUOUS]);
    o.entry(LAYER, at, h::LAYERS, name, &data, &refs);
}

/// A closed stroke is one polyline; an open one, a line for each of its parts.
fn stroke(s: &Stroke, mut put: impl FnMut(u16, Bits)) {
    let mut b = Bits::default();
    if s.closed && !s.line.is_empty() {
        b.short(512).long(s.line.len() as u32);
        let mut last: Option<[f64; 2]> = None;
        for &p in &s.line {
            let p = xy(p);
            match last {
                None => b.whole(&p),
                Some(l) => b.near(p[0], l[0]).near(p[1], l[1]),
            };
            last = Some(p);
        }
        return put(LWPOLYLINE, b);
    }
    for w in s.line.windows(2) {
        let (from, to) = (xy(w[0]), xy(w[1]));
        let mut b = Bits::default();
        // Flat, without thickness, seen from above.
        b.flag(true).whole(&[from[0]]).near(to[0], from[0]).whole(&[from[1]]).near(to[1], from[1]);
        b.flags(&[1, 1]);
        put(LINE, b);
    }
}

fn word(w: &Word) -> Bits {
    let mut b = Bits::default();
    let height = (f64::from(w.height) * 100.0).round_ties_even() / 100.0;
    let angle = ((f64::from(w.angle) * 100.0).round_ties_even() / 100.0).to_radians();
    // What is as usual is left out: all but, perhaps, its angle.
    b.bits(if angle == 0.0 { 0xFF } else { 0xF7 }, 8).whole(&xy(w.start())).flags(&[1, 1]);
    if angle != 0.0 {
        b.whole(&[angle]);
    }
    b.whole(&[height]).text(&w.text);
    b
}

/// The window the drawing opens in, with all of it in sight.
fn viewport((lo, hi): (Vec2, Vec2)) -> Bits {
    let (w, h) = (mm(hi.x) - mm(lo.x), mm(hi.y) - mm(lo.y));
    let ratio = 1.6;
    let height = if w <= 0.0 && h <= 0.0 { 297.0 } else { h.max(w / ratio) * 1.1 };
    let middle = [(mm(lo.x) + mm(hi.x)) * 0.5, (mm(lo.y) + mm(hi.y)) * 0.5];
    let mut b = Bits::default();
    b.doubles(&[height, height * ratio]).whole(&middle).doubles(&[0.0; 3]).doubles(&[0.0, 0.0, 1.0]);
    // Not twisted, a lens of 50, no clipping, not in perspective, plain lines.
    b.doubles(&[0.0, 50.0, 0.0, 0.0]).flags(&[0, 0, 0, 0]).bits(0, 8);
    b.whole(&[0.0, 0.0, 1.0, 1.0]).flag(false).short(1000).flag(true).flags(&[1, 1]);
    b.flag(false).whole(&[10.0, 10.0]).flags(&[0, 0]).short(0).double(0.0).whole(&[0.0, 0.0, 10.0, 10.0]);
    b.flags(&[0, 1]).doubles(&[0.0; 3]).doubles(&[1.0, 0.0, 0.0]).doubles(&[0.0, 1.0, 0.0]).double(0.0);
    b.short(0);
    b
}

/// How measures would be drawn: the usual metric sizes. The drawing's variables and its one style of
/// dimensions say the same in the same order.
fn dimensions(b: &mut Bits) {
    b.text("").text("");
    // DIMSCALE, ASZ, EXO, DLI, EXE, RND, DLE, TP, TM.
    b.doubles(&[1.0, 2.5, 0.625, 3.75, 1.25, 0.0, 0.0, 0.0, 0.0]);
    // DIMTOL, LIM, TIH, TOH, SE1, SE2; TAD, ZIN, AZIN.
    b.flags(&[0; 6]).shorts(&[1, 8, 0]);
    // DIMTXT, CEN, TSZ, ALTF, LFAC, TVP, TFAC, GAP; ALTRND, ALT, ALTD; TOFL, SAH, TIX, SOXD.
    b.doubles(&[2.5, 2.5, 0.0, 0.03937, 1.0, 0.0, 1.0, 0.625]).double(0.0).flag(false).short(3);
    b.flags(&[1, 0, 0, 0]);
    // DIMCLRD, CLRE, CLRT; ADEC, DEC, TDEC, ALTU, ALTTD, AUNIT, FRAC, LUNIT, DSEP, TMOVE, JUST.
    b.shorts(&[0, 0, 0]).shorts(&[0, 2, 2, 2, 3, 0, 0, 2, u16::from(b'.'), 0, 0]);
    // DIMSD1, SD2; TOLJ, TZIN, ALTZ, ALTTZ; UPT; ATFIT.
    b.flags(&[0, 0]).shorts(&[0, 8, 0, 0]).flag(false).short(3);
}

/// The drawing's variables, in the order the format gives them.
fn variables(seed: u32, drawn: bool, (lo, hi): (Vec2, Vec2)) -> Vec<u8> {
    let mut b = Bits::default();
    let origin = [0.0; 3];
    let axes = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    b.doubles(&[412_148_564_080.0, 1.0, 1.0, 1.0]).text("").text("").text("").text("").long(24).long(0);
    b.handle(POINTS_HARD, 0);
    // DIMASO, DIMSHO, PLINEGEN, ORTHOMODE, REGENMODE, FILLMODE, QTEXTMODE, PSLTSCALE, LIMCHECK.
    b.flags(&[1, 1, 0, 0, 1, 1, 0, 1, 0]);
    // USRTIMER, SKPOLY, ANGDIR, SPLFRAME, MIRRTEXT, WORLDVIEW, TILEMODE, PLIMCHECK, VISRETAIN,
    // DISPSILH, PELLIPSE.
    b.flags(&[1, 0, 0, 0, 0, 1, 1, 0, 1, 0, 0]);
    // PROXYGRAPHICS, TREEDEPTH, LUNITS, LUPREC, AUNITS, AUPREC, ATTMODE, PDMODE.
    b.shorts(&[1, 3020, 2, 4, 0, 0, 1, 0]);
    // USERI1 to 5.
    b.shorts(&[0; 5]);
    // SPLINESEGS, SURFU, SURFV, SURFTYPE, SURFTAB1, SURFTAB2, SPLINETYPE, SHADEDGE, SHADEDIF, UNITMODE,
    // MAXACTVP, ISOLINES, CMLJUST, TEXTQLTY.
    b.shorts(&[8, 6, 6, 6, 6, 6, 6, 3, 70, 0, 64, 4, 0, 50]);
    // LTSCALE, TEXTSIZE, TRACEWID, SKETCHINC, FILLETRAD, THICKNESS, ANGBASE, PDSIZE, PLINEWID.
    b.doubles(&[1.0, 2.5, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    // USERR1 to 5; CHAMFERA to D; FACETRES, CMLSCALE, CELTSCALE; MENUNAME.
    b.doubles(&[0.0; 5]).doubles(&[0.0; 4]).doubles(&[0.5, 20.0, 1.0]).text(".");
    // When it was made and changed, and how long it has been worked on.
    b.date(DATE).date(DATE).date((0, 0)).date((0, 0));
    // CECOLOR, HANDSEED, CLAYER, TEXTSTYLE, CELTYPE, DIMSTYLE, CMLSTYLE, PSVPSCALE.
    b.short(256).handle(0, seed);
    b.handles(POINTS_HARD, &[h::LAYER_0, h::STANDARD, h::BYLAYER, h::DIMSTYLE, h::MLINE]).double(0.0);
    // The paper's space and then the model's: origin, extents, limits, elevation, axes and their views.
    for some in [false, true] {
        b.doubles(&origin).doubles(&extents(some && drawn, lo, hi));
        b.whole(&[0.0, 0.0, 420.0, 297.0]).double(0.0).doubles(&origin).doubles(&axes);
        b.handle(POINTS_HARD, 0).handle(POINTS_HARD, 0).short(0).handle(POINTS_HARD, 0);
        b.doubles(&[0.0; 18]);
    }
    dimensions(&mut b);
    // DIMTXSTY, LDRBLK, BLK, BLK1, BLK2; LWD, LWE.
    b.handles(POINTS_HARD, &[h::STANDARD, 0, 0, 0, 0]).shorts(&[65534, 65534]);
    b.handles(
        OWNS_HARD,
        &[
            h::BLOCKS,
            h::LAYERS,
            h::STYLES,
            h::LTYPES,
            h::VIEWS,
            h::UCSS,
            h::VPORTS,
            h::APPIDS,
            h::DIMSTYLES,
            h::VIEWPORTS,
        ],
    );
    b.handles(POINTS_HARD, &[h::GROUPS, h::MLINE_STYLES]).handle(OWNS_HARD, h::NAMED);
    // TSTACKALIGN, TSTACKSIZE, HYPERLINKBASE, STYLESHEET.
    b.shorts(&[1, 70]).text("").text("");
    b.handles(POINTS_HARD, &[h::LAYOUTS, h::PLOT_SETTINGS, h::PLOT_STYLES]);
    // Width of new lines as their layer, widths not shown, long names, plot styles by colour;
    // INSUNITS in millimetres; CEPSNTYPE by layer.
    b.long(0x2A1D).short(4).short(0).text(GUID).text(GUID);
    b.handles(POINTS_HARD, &[h::PAPER, h::MODEL, h::BYLAYER, h::BYBLOCK, h::CONTINUOUS]);
    b.shorts(&[0; 4]);
    b.bytes
}

/// The one kind of object this file has that the format does not number itself.
fn classes() -> Vec<u8> {
    let mut b = Bits::default();
    b.short(DICTIONARY_WITH_DEFAULT).short(0).text("ObjectDBX Classes");
    b.text("AcDbDictionaryWithDefault").text("ACDBDICTIONARYWDFLT").flag(false).short(0x1F3);
    b.bytes
}

/// Where every object lies: runs of steps from one to the next, each run with its check.
fn map(objects: &[(u32, usize)], from: usize) -> Vec<u8> {
    const RUN: usize = 2030;
    let mut out = Vec::new();
    let mut run = vec![0, 0];
    let mut last = (0i64, 0i64);
    let mut close = |run: &mut Vec<u8>| {
        let size = run.len() as u16;
        run[..2].copy_from_slice(&size.to_be_bytes());
        let check = crc(SEED, run);
        out.extend_from_slice(run);
        out.extend_from_slice(&check.to_be_bytes());
        run.truncate(2);
    };
    for &(handle, at) in objects {
        let now = (i64::from(handle), (from + at) as i64);
        let mut step = Vec::new();
        modular(now.0 - last.0, &mut step);
        modular(now.1 - last.1, &mut step);
        if run.len() + step.len() > RUN {
            close(&mut run);
            step.clear();
            modular(now.0, &mut step);
            modular(now.1, &mut step);
        }
        run.extend_from_slice(&step);
        last = now;
    }
    if run.len() > 2 {
        close(&mut run);
    }
    close(&mut run);
    out
}

/// A number by sevens of bits, the lowest first; the last byte also has the sign.
fn modular(v: i64, out: &mut Vec<u8>) {
    let mut left = v.unsigned_abs();
    while left > 0x3F {
        out.push((left & 0x7F) as u8 | 0x80);
        left >>= 7;
    }
    out.push(left as u8 | if v < 0 { 0x40 } else { 0 });
}

fn free_space(objects: usize, from: usize) -> Vec<u8> {
    let mut b = Bits::default();
    let all = [0, objects as u32, DATE.0, DATE.1, from as u32];
    for v in all {
        b.raw(&v.to_le_bytes());
    }
    b.bits(4, 8);
    for v in [0x32u64, 0x64, 0x200, 0xFFFF_FFFF] {
        b.raw(&v.to_le_bytes());
    }
    b.bytes
}

/// The header again, near the end, with the handles of the tables: for mending a broken file.
fn second_header(at: usize, parts: &[(usize, usize)], seed: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.long(at as u32).raw(VERSION).raw(&[0, 0, 0, 0, 0, REVISION, 1]);
    b.short(u16::from_le_bytes([RELEASE, REVISION])).raw(&CODE_PAGE.to_le_bytes()).long(parts.len() as u32);
    for (i, &(at, size)) in parts.iter().enumerate() {
        b.bits(i as u8, 8).long(at as u32).long(size as u32);
    }
    let handles = [
        seed,
        h::BLOCKS,
        h::LAYERS,
        h::STYLES,
        h::LTYPES,
        h::VIEWS,
        h::UCSS,
        h::VPORTS,
        h::APPIDS,
        h::DIMSTYLES,
        h::VIEWPORTS,
        h::NAMED,
        h::MLINE_STYLES,
        h::GROUPS,
    ];
    b.short(handles.len() as u16);
    for (i, handle) in handles.into_iter().enumerate() {
        let from = handle.leading_zeros() as usize / 8;
        b.bits((4 - from) as u8, 8).bits(i as u8, 8).raw(&handle.to_be_bytes()[from..]);
    }
    framed(SECOND_HEADER, &b.bytes, 8)
}

#[cfg(test)]
mod tests;
