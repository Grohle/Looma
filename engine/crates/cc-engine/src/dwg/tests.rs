//! A reader of its own, which shares nothing with the writer but the format: it follows the file from
//! its header to every object, checks each part's sum and that nothing is left over or missing, and
//! gives back what is drawn, to be held against the DXF of the same drawing.

use crate::session::Session;
use crate::sheet::{Mark, PieceHead, Sheet, Word};
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use std::collections::BTreeMap;

// ---- the reader -----------------------------------------------------------------------------------

type Read<T> = Result<T, String>;

/// The sum by its table, which is how the format describes it.
fn sum(seed: u16, bytes: &[u8]) -> u16 {
    let table: Vec<u16> =
        (0..256).map(|i| (0..8).fold(i, |x: u16, _| x >> 1 ^ if x & 1 == 1 { 0xA001 } else { 0 })).collect();
    bytes.iter().fold(seed, |s, &b| s >> 8 ^ table[usize::from(b ^ s as u8)])
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    end: usize,
}

impl Reader<'_> {
    fn new(bytes: &[u8]) -> Reader<'_> {
        Reader { bytes, at: 0, end: bytes.len() * 8 }
    }
    fn b(&mut self) -> Read<u8> {
        if self.at >= self.end {
            return Err("past the end".into());
        }
        let bit = self.bytes[self.at / 8] >> (7 - self.at % 8) & 1;
        self.at += 1;
        Ok(bit)
    }
    fn bits(&mut self, n: usize) -> Read<u32> {
        (0..n).try_fold(0, |v, _| Ok(v << 1 | u32::from(self.b()?)))
    }
    fn rc(&mut self) -> Read<u8> {
        Ok(self.bits(8)? as u8)
    }
    fn raw<const N: usize>(&mut self) -> Read<[u8; N]> {
        let mut out = [0; N];
        for b in &mut out {
            *b = self.rc()?;
        }
        Ok(out)
    }
    fn rs(&mut self) -> Read<u16> {
        self.raw().map(u16::from_le_bytes)
    }
    fn rl(&mut self) -> Read<u32> {
        self.raw().map(u32::from_le_bytes)
    }
    fn rd(&mut self) -> Read<f64> {
        self.raw().map(f64::from_le_bytes)
    }
    fn bs(&mut self) -> Read<u16> {
        Ok(match self.bits(2)? {
            0 => self.rs()?,
            1 => self.rc()?.into(),
            2 => 0,
            _ => 256,
        })
    }
    fn bl(&mut self) -> Read<u32> {
        match self.bits(2)? {
            0 => self.rl(),
            1 => Ok(self.rc()?.into()),
            2 => Ok(0),
            _ => Err("a long with code 3".into()),
        }
    }
    fn bd(&mut self) -> Read<f64> {
        match self.bits(2)? {
            0 => self.rd(),
            1 => Ok(1.0),
            2 => Ok(0.0),
            _ => Err("a double with code 3".into()),
        }
    }
    fn dd(&mut self, usual: f64) -> Read<f64> {
        let mut v = usual.to_le_bytes();
        match self.bits(2)? {
            0 => {}
            1 => v[..4].copy_from_slice(&self.raw::<4>()?),
            2 => {
                v[4..6].copy_from_slice(&self.raw::<2>()?);
                v[..4].copy_from_slice(&self.raw::<4>()?);
            }
            _ => v = self.raw()?,
        }
        Ok(f64::from_le_bytes(v))
    }
    fn tv(&mut self) -> Read<String> {
        let n = self.bs()?;
        let bytes = (0..n).map(|_| self.rc()).collect::<Read<Vec<u8>>>()?;
        Ok(words(&bytes))
    }
    /// A reference: what it is to the object, and which other.
    fn h(&mut self) -> Read<(u8, u32)> {
        let (code, n) = (self.bits(4)? as u8, self.bits(4)?);
        let mut v = 0;
        for i in 0..n {
            let b = self.rc()?;
            if i == 0 && b == 0 {
                return Err("a handle with a byte too many".into());
            }
            v = v << 8 | u32::from(b);
        }
        Ok((code, v))
    }
    fn is(&mut self, code: u8) -> Read<u32> {
        let (c, v) = self.h()?;
        if c == code {
            Ok(v)
        } else {
            Err(format!("a reference {c} to {v:X} where {code} goes"))
        }
    }
    /// What each letter of `kinds` says: b B (bit), s BS, l BL, d BD, r RD, c RC, t TV, h a hard
    /// pointer, o an owned object. Numbers are given back, references too.
    fn all(&mut self, kinds: &str, refs: &mut Vec<u32>) -> Read<Vec<f64>> {
        let mut out = Vec::new();
        for k in kinds.chars().filter(|c| !c.is_whitespace()) {
            match k {
                'b' => out.push(self.b()?.into()),
                's' => out.push(self.bs()?.into()),
                'l' => out.push(self.bl()?.into()),
                'd' => out.push(self.bd()?),
                'r' => out.push(self.rd()?),
                'c' => out.push(self.rc()?.into()),
                't' => drop(self.tv()?),
                'h' => refs.push(self.is(5)?),
                'o' => refs.push(self.is(3)?),
                _ => return Err(format!("no kind {k}")),
            }
        }
        Ok(out)
    }
}

/// Text as a CAD program reads it: Windows Latin 1 with `\U+XXXX` for the rest.
fn words(bytes: &[u8]) -> String {
    let latin: String = bytes
        .iter()
        .map(|&b| match b {
            0x80 => '€',
            0x93 => '“',
            0x94 => '”',
            0x96 => '–',
            0x97 => '—',
            0x9C => 'œ',
            _ => char::from(b),
        })
        .collect();
    let mut parts = latin.split("\\U+");
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts {
        out.extend(u32::from_str_radix(&p[..4], 16).ok().and_then(char::from_u32));
        out.push_str(&p[4..]);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
enum Thing {
    /// A closed polyline.
    Loop(Vec<[f64; 2]>),
    Line([f64; 2], [f64; 2]),
    Text {
        at: [f64; 2],
        height: f64,
        degrees: f64,
        text: String,
    },
}

/// What is drawn and the layer it is on.
type Drawn = Vec<(String, Thing)>;

#[derive(Default, Debug)]
struct Found {
    kinds: BTreeMap<u16, usize>,
    layers: Vec<String>,
    drawn: Drawn,
    units: f64,
    extents: Vec<f64>,
    objects: usize,
    runs: usize,
}

fn part(file: &[u8], at: usize, size: usize) -> Read<&[u8]> {
    file.get(at..at + size).ok_or_else(|| format!("{size} bytes at {at} are not in the file"))
}

/// What lies between two marks, its length and sum checked.
fn framed(part: &[u8], mark: &str, spare: usize) -> Read<Vec<u8>> {
    let begin: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&mark[2 * i..2 * i + 2], 16).unwrap()).collect();
    let end: Vec<u8> = begin.iter().map(|b| !b).collect();
    let n = part.len();
    if n < 38 + spare {
        return Err(format!("{n} bytes for {mark}"));
    }
    if part[..16] != begin || part[n - 16..] != end {
        return Err(format!("the marks of {mark}"));
    }
    let size = u32::from_le_bytes(part[16..20].try_into().unwrap()) as usize;
    if size + 38 != n {
        return Err(format!("{size} bytes said, {} there", n - 38));
    }
    let data = &part[16..n - 18 - spare];
    let said = u16::from_le_bytes(part[n - 18 - spare..n - 16 - spare].try_into().unwrap());
    if sum(0xC0C1, data) != said {
        return Err(format!("the sum of {mark}"));
    }
    Ok(data[4..].to_vec())
}

const DIMENSIONS: &str = "tt ddddddddd bbbbbb sss dddddddd dbs bbbb sss sssssssssss bb ssss b s";

fn read(file: &[u8]) -> Read<Found> {
    let mut found = Found::default();
    if file.get(..13) != Some(b"AC1015\0\0\0\0\0\x06\x01") {
        return Err("not a drawing of release 2000".into());
    }
    let mut r = Reader::new(file);
    r.at = 13 * 8;
    let preview = r.rl()? as usize;
    let (release, page, count) = (r.rs()?, r.rs()?, r.rl()?);
    if (release, page, count) != (0x0617, 30, 5) {
        return Err(format!("header {release:X} {page} {count}"));
    }
    let mut parts = Vec::new();
    for i in 0..5 {
        let (n, at, size) = (r.rc()?, r.rl()? as usize, r.rl()? as usize);
        if n != i {
            return Err(format!("part {n} where {i} goes"));
        }
        parts.push((at, size, part(file, at, size)?));
    }
    if sum(0, &file[..r.at / 8]) ^ 0x3CC4 != r.rs()? {
        return Err("the sum of the header".into());
    }
    if r.raw::<16>()?
        != [0x95, 0xA0, 0x4E, 0x28, 0x99, 0x82, 0x1A, 0xE5, 0x5E, 0x41, 0xE0, 0x5F, 0x9D, 0x3A, 0x4D, 0]
    {
        return Err("the end of the header".into());
    }
    // The preview says that there is none, and ends the file.
    let last = part(file, preview, 37)?;
    if last[16..21] != [1, 0, 0, 0, 0] || preview + 37 != file.len() {
        return Err("the preview".into());
    }

    // The variables, to the last bit.
    let data = framed(parts[0].2, "CF7B1F23FDDE38A95F7C68B84E6D335F", 0)?;
    let mut r = Reader::new(&data);
    let mut refs = Vec::new();
    r.all("dddd tttt ll h bbbbbbbbb bbbbbbbbbbb ssssssss sssss ssssssssssssss", &mut refs)?;
    r.all("ddddddddd ddddd dddd ddd t llllllll s", &mut refs)?;
    let seed = r.is(0)?;
    r.all("hhhhh d", &mut refs)?;
    let space = "ddd dddddd rrrr d ddddddddd h h s h dddddddddddddddddd";
    r.all(space, &mut refs)?;
    found.extents = r.all(space, &mut refs)?[3..9].to_vec();
    r.all(DIMENSIONS, &mut refs)?;
    r.all("hhhhh ss", &mut refs)?;
    let tables = refs.len();
    r.all("oooooooooo hh o ss tt hhh", &mut refs)?;
    let flags = r.all("l s s tt", &mut refs)?;
    if flags[0] as u32 & 0x2000 == 0 || flags[2] != 0.0 {
        return Err("plot styles".into());
    }
    found.units = flags[1];
    r.all("hhhhh ssss", &mut refs)?;
    if r.end - r.at >= 8 {
        return Err(format!("{} bits after the variables", r.end - r.at));
    }
    let blocks = refs[tables];

    let data = framed(parts[1].2, "8DA1C4B8C4A9F8C5C0DCF45FE7CFB68A", 0)?;
    let mut r = Reader::new(&data);
    let class = (r.bs()?, r.bs()?, r.tv()?, r.tv()?, r.tv()?, r.b()?, r.bs()?);
    if (class.0, class.4.as_str(), class.6) != (500, "ACDBDICTIONARYWDFLT", 0x1F3) {
        return Err(format!("{class:?}"));
    }

    // Where the objects are.
    let mut map: BTreeMap<u32, usize> = BTreeMap::new();
    let mut left = parts[2].2;
    loop {
        let size = usize::from(u16::from_be_bytes(part(left, 0, 2)?.try_into().unwrap()));
        if !(2..=2032).contains(&size) || size + 2 > left.len() {
            return Err(format!("a run of {size}"));
        }
        if sum(0xC0C1, &left[..size]).to_be_bytes() != left[size..size + 2] {
            return Err("the sum of a run".into());
        }
        let (mut at, mut handle, mut place) = (2, 0i64, 0i64);
        while at < size {
            handle += step(left, &mut at);
            place += step(left, &mut at);
            if map.insert(handle as u32, place as usize).is_some() {
                return Err(format!("{handle:X} twice"));
            }
        }
        left = &left[size + 2..];
        if size == 2 {
            break;
        }
        found.runs += 1;
    }
    if !left.is_empty() || map.keys().any(|&k| k >= seed || k == 0) {
        return Err("the end of the map".into());
    }
    found.objects = map.len();

    // The bytes that are known to be there, with how many objects and where they begin.
    let first = *map.values().min().unwrap();
    let free = parts[3].2;
    let long = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    if free.len() != 53 || long(free, 4) != map.len() || long(free, 16) != first || free[20] != 4 {
        return Err("the space left".into());
    }
    if parts[4].2 != [0, 0, 1, 0] {
        return Err("not metric".into());
    }

    // The header again.
    let at = parts[4].0 + 4;
    let data = framed(part(file, at, preview - at)?, "D47B21CE28939FBF53244009123CAA01", 8)?;
    let mut r = Reader::new(&data);
    let same = r.bl()? as usize == at
        && &r.raw::<13>()? == b"AC1015\0\0\0\0\0\x06\x01"
        && (r.bs()?, r.rs()?, r.bs()?) == (0x0617, 30, 5);
    for (i, p) in parts.iter().enumerate() {
        if !same || (r.rc()?, r.bl()? as usize, r.bl()? as usize) != (i as u8, p.0, p.1) {
            return Err("the second header".into());
        }
    }
    let mut again = Vec::new();
    for i in 0..r.bs()? {
        let n = r.rc()?;
        if r.rc()? != i as u8 {
            return Err("the second header's handles".into());
        }
        again.push((0..n).try_fold(0, |v, _| Ok::<u32, String>(v << 8 | u32::from(r.rc()?)))?);
    }
    if again.len() != 14 || again[0] != seed || again[1..11] != refs[tables..tables + 10] {
        return Err(format!("{again:X?}"));
    }

    // Every object, one after the other without a gap, and all they refer to.
    let mut objects: BTreeMap<u32, Object> = BTreeMap::new();
    let mut places: Vec<(usize, u32)> = map.iter().map(|(&h, &at)| (at, h)).collect();
    places.sort_unstable();
    let mut next = first;
    for (at, handle) in places {
        if at != next {
            return Err(format!("{handle:X} is at {at}, not at {next}"));
        }
        let (object, end) = object(file, at).map_err(|e| format!("{handle:X}: {e}"))?;
        if object.handle != handle {
            return Err(format!("{:X} where {handle:X} goes", object.handle));
        }
        *found.kinds.entry(object.kind).or_default() += 1;
        objects.insert(handle, object);
        next = end;
    }
    if next != parts[2].0 {
        return Err("something between the objects and their map".into());
    }
    for o in objects.values() {
        refs.extend(&o.refs);
    }
    if let Some(r) = refs.iter().find(|&&r| r != 0 && !objects.contains_key(&r)) {
        return Err(format!("nothing is {r:X}"));
    }
    let name = |h: u32| objects[&h].name.clone();
    found.layers = objects[&refs[tables + 1]].refs.iter().filter(|&&h| h != 0).map(|&h| name(h)).collect();

    // The model's space, from its first entity to its last.
    let model = objects[&blocks].refs.iter().copied().find(|&h| h != 0 && name(h) == "*Model_Space");
    let model = &objects[&model.ok_or("there is no model")?];
    let (mut at, end) = model.ends;
    let mut before = 0;
    while at != 0 {
        let o = &objects[&at];
        if o.ends.0 != before {
            return Err(format!("{at:X} says {:X} is before it", o.ends.0));
        }
        let thing = o.thing.clone().ok_or("something that is not drawn")?;
        found.drawn.push((name(*o.refs.iter().find(|&&h| h != 0).unwrap()), thing));
        (before, at) = (at, o.ends.1);
    }
    let all = objects.values().filter(|o| o.thing.is_some()).count();
    if before != end || all != found.drawn.len() {
        return Err(format!("{} of {all} in the chain", found.drawn.len()));
    }
    Ok(found)
}

fn step(bytes: &[u8], at: &mut usize) -> i64 {
    let (mut v, mut shift) = (0i64, 0);
    loop {
        let b = bytes[*at];
        *at += 1;
        if b & 0x80 == 0 {
            v |= i64::from(b & 0x3F) << shift;
            return if b & 0x40 == 0 { v } else { -v };
        }
        v |= i64::from(b & 0x7F) << shift;
        shift += 7;
    }
}

#[derive(Default)]
struct Object {
    kind: u16,
    handle: u32,
    name: String,
    refs: Vec<u32>,
    /// A block's first and last entity; an entity's neighbours.
    ends: (u32, u32),
    thing: Option<Thing>,
}

fn object(file: &[u8], at: usize) -> Read<(Object, usize)> {
    let mut size = 0usize;
    let mut from = at;
    for shift in [0, 15] {
        let w = usize::from(u16::from_le_bytes([file[from], file[from + 1]]));
        size |= (w & 0x7FFF) << shift;
        from += 2;
        if w & 0x8000 == 0 {
            break;
        }
    }
    let end = from + size;
    let said = u16::from_le_bytes(part(file, end, 2)?.try_into().unwrap());
    if sum(0xC0C1, &file[at..end]) != said {
        return Err("its sum".into());
    }
    let mut r = Reader::new(&file[from..end]);
    let mut o = Object { kind: r.bs()?, ..Object::default() };
    let data_end = r.rl()? as usize;
    o.handle = r.is(0)?;
    if r.bs()? != 0 {
        return Err("extended data".into());
    }
    let none = &mut Vec::new();
    let all_end = r.end;
    r.end = data_end;
    let entity = matches!(o.kind, 1 | 4 | 5 | 19 | 77);
    let mut chained = false;
    let mut reactors = 0;
    if entity {
        let (picture, space) = (r.b()?, r.bits(2)?);
        (reactors, chained) = (r.bl()?, r.b()? == 0);
        let look = (r.bs()?, r.bd()?, r.bits(2)?, r.bits(2)?, r.bs()?, r.rc()?);
        if picture != 0 || space == 0 || look != (256, 1.0, 0, 0, 0, 29) {
            return Err(format!("{picture} {space} {look:?}"));
        }
        match o.kind {
            1 => {
                let flags = r.rc()?;
                let at = [r.rd()?, r.rd()?];
                let plain = (r.b()?, r.b()?);
                let degrees = if flags & 8 == 0 { r.rd()?.to_degrees() } else { 0.0 };
                if flags | 8 != 0xFF || plain != (1, 1) {
                    return Err(format!("a text of {flags:X}"));
                }
                o.thing = Some(Thing::Text { at, degrees, height: r.rd()?, text: r.tv()? });
            }
            4 => o.name = r.tv()?,
            19 => {
                let flat = r.b()?;
                let x = r.rd()?;
                let to_x = r.dd(x)?;
                let y = r.rd()?;
                let to_y = r.dd(y)?;
                if (flat, r.b()?, r.b()?) != (1, 1, 1) {
                    return Err("a line that is not flat".into());
                }
                o.thing = Some(Thing::Line([x, y], [to_x, to_y]));
            }
            77 => {
                let (flag, n) = (r.bs()?, r.bl()?);
                if flag != 512 || n == 0 {
                    return Err(format!("a polyline of {flag}, {n}"));
                }
                let mut line = vec![[r.rd()?, r.rd()?]];
                for i in 1..n as usize {
                    let l: [f64; 2] = line[i - 1];
                    line.push([r.dd(l[0])?, r.dd(l[1])?]);
                }
                o.thing = Some(Thing::Loop(line));
            }
            _ => {}
        }
    } else {
        reactors = r.bl()?.max(reactors);
    }
    // How many objects it owns, with and without counting them, and how many it points to.
    let (mut owned, mut apart, mut points) = (0, 0, 0);
    let record = matches!(o.kind, 49 | 51 | 53 | 57 | 65 | 67 | 69);
    if record {
        o.name = r.tv()?;
        if (r.b()?, r.bs()?, r.b()?) != (1, 0, 0) {
            return Err("from another drawing".into());
        }
        points = 1;
    }
    match o.kind {
        1 | 4 | 5 | 19 | 77 | 80 => {}
        42 | 500 => {
            owned = r.bl()?;
            if (r.bs()?, r.rc()?) != (1, 0) {
                return Err("a dictionary's flags".into());
            }
            for _ in 0..owned {
                r.tv()?;
            }
            points = u32::from(o.kind == 500);
        }
        48 | 50 | 52 | 56 | 60 | 62 | 64 | 66 | 68 | 70 => {
            owned = r.bl()?;
            if o.kind == 68 && r.rc()? != 0 {
                return Err("more dimension styles".into());
            }
            apart = if matches!(o.kind, 48 | 56) { 2 } else { 0 };
        }
        49 => drop(r.all("bbbbb ddd t c t l", none)?),
        51 => {
            // On, thawed, unlocked, plotted.
            if (r.bs()?, r.bs()?) != (0x3F0, 7) {
                return Err("a layer's state".into());
            }
            points += 2;
        }
        53 => drop(r.all("bb ddd c d tt", none)?),
        57 => {
            r.all("t d cc", none)?;
            for _ in 0..256 {
                r.rc()?;
            }
        }
        65 => {
            r.all("dd rr ddd ddd dddd bbbb c rrrr b s b bb b rr bb s d rrrr bb ddd ddd ddd d s", none)?;
            points += 2;
        }
        67 => drop(r.rc()?),
        69 => {
            r.all(DIMENSIONS, none)?;
            r.all("ss b", none)?;
            points += 5;
        }
        73 => drop(r.all("tt ss dd c dss dss", none)?),
        82 => {
            drop(r.all("tts dddddd t dd sss dddd t dd t s d dd t l s ddd rrrr ddd ddd ddd d s dddddd", none)?)
        }
        k => return Err(format!("no object of kind {k} goes here")),
    }
    if r.at != data_end {
        return Err(format!("its data ends at {}, not at {data_end}", r.at));
    }

    // Its references: its owner, whom it tells, its own dictionary, and what its kind has.
    r.end = all_end;
    if !entity {
        o.refs.push(r.is(4)?);
    }
    for _ in 0..reactors {
        o.refs.push(r.is(4)?);
    }
    if r.is(3)? != 0 {
        return Err("a dictionary of its own".into());
    }
    if entity {
        if chained {
            o.ends = (r.is(4)?, r.is(4)?);
        }
        r.all(if o.kind == 1 { "hh" } else { "h" }, &mut o.refs)?;
    }
    for _ in 0..owned {
        o.refs.push(r.is(2)?);
    }
    for _ in 0..apart {
        o.refs.push(r.is(3)?);
    }
    for _ in 0..points {
        o.refs.push(r.is(5)?);
    }
    if o.kind == 49 {
        r.all("o", &mut o.refs)?;
        o.ends = (r.is(4)?, r.is(4)?);
        r.all("oh", &mut o.refs)?;
    }
    if o.kind == 82 {
        o.refs.extend([r.is(4)?, r.is(4)?]);
        r.all("hh", &mut o.refs)?;
    }
    if r.end - r.at >= 8 || (r.at..r.end).any(|_| r.b() != Ok(0)) {
        return Err(format!("{} bits after its references", r.end - r.at));
    }
    Ok((o, end + 2))
}

/// The same from the DXF.
fn read_dxf(text: &str) -> (Vec<String>, Drawn) {
    let lines: Vec<&str> = text.lines().collect();
    let pairs: Vec<(i32, &str)> = lines.chunks(2).map(|p| (p[0].trim().parse().unwrap(), p[1])).collect();
    let mut items: Vec<Vec<(i32, &str)>> = Vec::new();
    for &p in &pairs {
        if p.0 == 0 {
            items.push(Vec::new());
        }
        items.last_mut().unwrap().push(p);
    }
    let (mut layers, mut drawn): (Vec<String>, Drawn) = Default::default();
    for item in &items {
        let get = |code: i32| item.iter().find(|p| p.0 == code).map_or("0", |p| p.1);
        let number = |code: i32| get(code).parse::<f64>().unwrap();
        let at = [10, 20].map(|c| if get(c) == "0" { 0.0 } else { number(c) });
        let thing = match item[0].1 {
            "LAYER" => {
                layers.push(get(2).to_string());
                continue;
            }
            "POLYLINE" => Thing::Loop(Vec::new()),
            "LINE" => Thing::Line(at, [number(11), number(21)]),
            "TEXT" => Thing::Text { at, height: number(40), degrees: number(50), text: get(1).to_string() },
            "VERTEX" => {
                if let Some((_, Thing::Loop(line))) = drawn.last_mut() {
                    line.push(at);
                }
                continue;
            }
            _ => continue,
        };
        drawn.push((get(8).to_string(), thing));
    }
    (layers, drawn)
}

/// Reads a drawing back and holds it against its DXF: the same things, in the same order, on the same
/// layers, at the same places to the last of its decimals.
fn check(sheet: &Sheet) -> Found {
    let file = sheet.dwg();
    assert_eq!(file, sheet.dwg(), "the same drawing gives the same bytes");
    let found = read(&file).unwrap();
    let (layers, drawn) = read_dxf(&sheet.dxf(false));
    assert_eq!(found.layers[0], "0");
    assert_eq!(found.layers[1..], layers);
    assert_eq!(found.drawn.len(), drawn.len());
    for ((layer, thing), (dxf_layer, dxf)) in found.drawn.iter().zip(&drawn) {
        assert_eq!(layer, dxf_layer);
        match (thing, dxf) {
            // Angles go through radians.
            (
                Thing::Text { at, height, degrees, text },
                Thing::Text { at: a, height: h, degrees: d, text: t },
            ) => {
                assert_eq!((at, height, text), (a, h, t));
                assert!((degrees - d).abs() < 1e-9, "{degrees} {d}");
            }
            _ => assert_eq!(thing, dxf),
        }
    }
    assert_eq!(found.units, 4.0);
    found
}

// ---- the drawings ---------------------------------------------------------------------------------

fn square(side: f32, at: Vec2) -> Vec<Vec2> {
    [v2(0.0, 0.0), v2(side, 0.0), v2(side, side), v2(0.0, side)].map(|p| p + at).to_vec()
}

#[test]
fn the_sum_is_the_one_the_format_names() {
    // The check value every description of this sum gives.
    assert_eq!(sum(0, b"123456789"), 0xBB3D);
    assert_eq!(super::crc(0, b"123456789"), 0xBB3D);
    assert_eq!(super::crc(0xC0C1, b"looma"), sum(0xC0C1, b"looma"));
}

#[test]
fn an_empty_drawing_is_a_whole_file() {
    let found = check(&Sheet::default());
    assert!(found.drawn.is_empty() && found.extents[0] > found.extents[3]);
    assert_eq!(found.layers, ["0", "CUT", "SEW", "NOTCH", "GRAIN", "INNER", "SIZES", "FABRIC", "TEXT"]);
    // Two spaces, each with its block, its two marks and its layout.
    assert_eq!([49, 4, 5, 82].map(|k| found.kinds[&k]), [2; 4]);
}

#[test]
fn lines_words_and_letters_come_back_as_they_were() {
    let mut sheet = Sheet::default();
    sheet.frame(square(100.125, v2(-3000.5, 20.1)), true);
    sheet.frame(vec![v2(0.0, 0.0), v2(1.0, 0.0), v2(1.0, 0.03125), v2(0.33333, -7.7)], false);
    let mut word = |text: &str, angle: f32| {
        let at = v2(1.5, -2.25);
        sheet.words.push(Word { text: text.into(), at, height: 5.0, angle, piece: usize::MAX });
    };
    word("Año: delantero niño, çà et là, Größe “M” – œuvre", 0.0);
    word("10 € 前身頃 Ж Ω", 33.3);
    word("", -90.0);
    let long = "ñ€Ж".repeat(90);
    word(&long, 0.0);
    let found = check(&sheet);
    assert_eq!(found.drawn.len(), 1 + 3 + 4);
    assert_eq!(found.drawn[0].0, "FABRIC");
    assert_eq!(found.extents, [-3000.5, -7.7, 0.0, 1.0, 120.225, 0.0]);
    let texts: Vec<_> = found
        .drawn
        .iter()
        .filter_map(|d| if let Thing::Text { text, .. } = &d.1 { Some(text.as_str()) } else { None })
        .collect();
    assert_eq!(texts, ["Año: delantero niño, çà et là, Größe “M” – œuvre", "10 € 前身頃 Ж Ω", "", &long]);
    // What is no letter at all, and what the format has no way to say, take one place each.
    sheet.words.truncate(1);
    sheet.words[0].text = "a\u{7}b\n😀".into();
    match &read(&sheet.dwg()).unwrap().drawn[4].1 {
        Thing::Text { text, .. } => assert_eq!(text, "a b ?"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_thousand_polylines_and_a_very_long_one() {
    let mut sheet = Sheet::default();
    let mut add = |mark: Mark, line: Vec<Vec2>, closed: bool| {
        let piece = sheet.pieces.len();
        sheet.pieces.push(PieceHead { name: format!("Pieza nº {piece}"), ..PieceHead::default() });
        sheet.strokes.push(crate::sheet::Stroke { mark, line, closed, piece });
    };
    for i in 0..1000 {
        let at = v2((i % 40) as f32 * 31.7, (i / 40) as f32 * 29.3);
        add(Mark::ALL[i % 3], square(25.0 + i as f32 * 0.001, at), i % 5 != 0);
    }
    // More bytes than one short number says.
    let round = |i: usize| v2(500.0, 0.0).rotated(i as f32 * std::f32::consts::TAU / 9000.0);
    add(Mark::Cut, (0..9000).map(round).collect(), true);
    let found = check(&sheet);
    assert_eq!(found.kinds[&77], 801);
    assert_eq!(found.kinds[&19], 200 * 3);
    assert!(found.runs > 1, "the map of {} objects has several runs", found.objects);
    assert!(found.drawn.iter().all(|d| ["CUT", "SEW", "NOTCH"].contains(&d.0.as_str())));
}

#[test]
fn a_damaged_file_is_noticed() {
    let mut sheet = Sheet::default();
    sheet.frame(square(100.0, Vec2::ZERO), true);
    let good = sheet.dwg();
    let found = read(&good).unwrap();
    assert_eq!(found.drawn.len(), 1);
    // Every byte is under a check of some kind, but for the empty room between the parts.
    let empty = good.windows(0x200).position(|w| w.iter().all(|&b| b == 0)).unwrap();
    let spared = empty..empty + 0x200;
    let mut missed = 0;
    for i in (0..good.len()).filter(|i| !spared.contains(i)) {
        let mut bad = good.clone();
        bad[i] ^= 0x10;
        missed += usize::from(read(&bad).is_ok());
    }
    // The two marks of the preview, the eight bytes that mean nothing, and those of the space left that
    // are only known to be valid.
    assert_eq!(missed, 32 + 8 + 44);
}

#[test]
fn a_garment_and_its_marker_are_the_same_in_both_formats() {
    let mut s = Session::new();
    s.body_cell = 30.0;
    let mut run = |id: &str, args: &str| s.execute(id, &Json::parse(args).unwrap()).unwrap();
    run("block.add", r#"{"block":"skirt"}"#);
    let patterns = run("export.dxf", "{}");
    let drawing = run("export.dwg", "{}");
    run("marker.nest", "{}");
    let marker = [r#"{"format":"dxf"}"#, r#"{"format":"dwg"}"#].map(|a| run("export.marker", a));
    for (dxf, dwg) in [(&patterns, &drawing), (&marker[0], &marker[1])] {
        assert_eq!(dwg.get("extension").and_then(Json::as_str), Some("dwg"));
        let found = read(&crate::export::bytes_of(dwg)).unwrap();
        let (_, drawn) = read_dxf(dxf.get("text").and_then(Json::as_str).unwrap());
        assert!(drawn.len() > 10);
        assert_eq!(found.drawn, drawn);
    }
}
