//! Reading JPEG: baseline and progressive, with Huffman codes and eight bits a sample, in grey, YCbCr,
//! RGB, CMYK or YCCK, whatever its subsampling. Turned as Exif says the camera was held.

use super::{check_size, Decoded, Format, Pixels};

/// Where each coefficient of the zigzag order goes.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7,
    14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39,
    46, 53, 60, 61, 54, 47, 55, 62, 63,
];

const EARLY: &str = "it ends early";
const DAMAGED: &str = "its data is damaged";

/// A Huffman code: what nine bits start with, and the rest one bit at a time.
#[derive(Clone)]
struct Code {
    /// The symbol and its length, for codes of up to nine bits; length 0 for longer ones.
    fast: Vec<(u8, u8)>,
    /// For each length, the first code too long for it (shifted to 16 bits) and what to add to a code.
    top: [u32; 18],
    shift: [i32; 17],
    symbols: Vec<u8>,
}

impl Code {
    fn new(counts: &[u8], symbols: &[u8]) -> Result<Code, String> {
        let mut c = Code { fast: vec![(0, 0); 512], top: [0; 18], shift: [0; 17], symbols: symbols.to_vec() };
        let (mut code, mut k) = (0u32, 0usize);
        for length in 1..=16 {
            let n = u32::from(counts[length - 1]);
            c.shift[length] = k as i32 - code as i32;
            if code + n > 1 << length {
                return Err(DAMAGED.into());
            }
            for _ in 0..n {
                if length <= 9 {
                    let from = (code as usize) << (9 - length);
                    c.fast[from..from + (1 << (9 - length))].fill((symbols[k], length as u8));
                }
                code += 1;
                k += 1;
            }
            c.top[length] = code << (16 - length);
            code <<= 1;
        }
        c.top[17] = u32::MAX;
        Ok(c)
    }
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    buffer: u64,
    count: u32,
    /// How many of the bits in the buffer are made up, past the end.
    beyond: u32,
}

impl<'a> Bits<'a> {
    fn fill(&mut self) {
        while self.count <= 48 {
            let byte = match (self.data.get(self.at), self.data.get(self.at + 1)) {
                (Some(0xFF), Some(0)) => {
                    self.at += 2;
                    0xFF
                }
                (Some(0xFF), _) | (None, _) => {
                    self.beyond += 8;
                    0
                }
                (Some(&b), _) => {
                    self.at += 1;
                    b
                }
            };
            self.buffer = self.buffer << 8 | u64::from(byte);
            self.count += 8;
        }
    }

    fn peek(&mut self, n: u32) -> u32 {
        if self.count < n {
            self.fill();
        }
        (self.buffer >> (self.count - n)) as u32 & ((1 << n) - 1)
    }

    fn skip(&mut self, n: u32) -> Result<(), String> {
        self.count -= n;
        if self.count < self.beyond {
            return Err(EARLY.into());
        }
        Ok(())
    }

    fn bits(&mut self, n: u32) -> Result<i32, String> {
        if n == 0 {
            return Ok(0);
        }
        let v = self.peek(n);
        self.skip(n)?;
        Ok(v as i32)
    }

    /// A number of `n` bits, of which the half that starts with 0 is negative.
    fn signed(&mut self, n: u32) -> Result<i32, String> {
        let v = self.bits(n)?;
        Ok(if n > 0 && v < 1 << (n - 1) { v - (1 << n) + 1 } else { v })
    }

    fn symbol(&mut self, code: &Code) -> Result<u8, String> {
        let next = self.peek(16);
        let (symbol, length) = code.fast[(next >> 7) as usize];
        if length > 0 {
            self.skip(u32::from(length))?;
            return Ok(symbol);
        }
        let length = (10..=17).find(|&l| next < code.top[l]).unwrap_or(17);
        if length == 17 {
            return Err(DAMAGED.into());
        }
        self.skip(length as u32)?;
        let i = (next >> (16 - length)) as i32 + code.shift[length];
        code.symbols.get(i as usize).copied().ok_or_else(|| DAMAGED.into())
    }

    /// After so many units the code starts again on a whole byte, behind a mark.
    fn restart(&mut self) -> Result<(), String> {
        (self.buffer, self.count, self.beyond) = (0, 0, 0);
        match self.data.get(self.at..self.at + 2) {
            Some([0xFF, 0xD0..=0xD7]) => self.at += 2,
            _ => return Err(DAMAGED.into()),
        }
        Ok(())
    }
}

struct Component {
    id: u8,
    /// Samples in a unit, across and down.
    h: usize,
    v: usize,
    table: usize,
    /// Blocks of the picture, and of the whole units it is kept in.
    blocks: (usize, usize),
    stride: usize,
    coefficients: Vec<i16>,
}

#[derive(Default)]
struct File {
    tables: [Option<[u16; 64]>; 4],
    dc: [Option<Code>; 4],
    ac: [Option<Code>; 4],
    parts: Vec<Component>,
    size: (usize, usize),
    /// The largest samples in a unit.
    most: (usize, usize),
    progressive: bool,
    restart: usize,
    adobe: Option<u8>,
    ppi: Option<[f32; 2]>,
    turn: u16,
    scans: usize,
}

pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let mut f = File::default();
    let mut at = 2;
    loop {
        // Between the parts there may be filling.
        let mark = match bytes.get(at..at + 2) {
            Some([0xFF, 0xFF]) => {
                at += 1;
                continue;
            }
            Some(&[0xFF, mark]) => mark,
            // The end may be missing once the whole picture is there.
            _ if f.scans > 0 && !f.progressive => break,
            None => return Err(EARLY.into()),
            Some(_) => return Err(DAMAGED.into()),
        };
        at += 2;
        if mark == 0xD9 {
            break;
        }
        if matches!(mark, 0x01 | 0xD0..=0xD8) {
            continue;
        }
        let length =
            bytes.get(at..at + 2).map(|l| usize::from(u16::from_be_bytes([l[0], l[1]]))).ok_or(EARLY)?;
        let data = bytes.get(at + 2..at + length.max(2)).ok_or(EARLY)?;
        at += length.max(2);
        match mark {
            0xC4 => f.read_codes(data)?,
            0xDB => f.read_tables(data)?,
            0xC0..=0xC2 => f.read_frame(data, mark == 0xC2)?,
            0xC3 | 0xC5..=0xCF => {
                return Err("it is of a kind of JPEG that is not read (lossless or arithmetic)".into())
            }
            0xDD if data.len() >= 2 => f.restart = usize::from(u16::from_be_bytes([data[0], data[1]])),
            0xDA => at = f.read_scan(data, bytes, at)?,
            0xE0 if data.starts_with(b"JFIF\0") && data.len() >= 12 => {
                let per = [8, 10].map(|i| f32::from(u16::from_be_bytes([data[i], data[i + 1]])));
                let inch = [0.0, 1.0, 2.54][usize::from(data[7].min(2))];
                f.ppi = Some(per.map(|v| v * inch)).filter(|p| p.iter().all(|v| *v >= 1.0));
            }
            0xE1 if data.starts_with(b"Exif\0\0") => f.turn = orientation(&data[6..]).unwrap_or(1),
            0xEE if data.starts_with(b"Adobe") && data.len() >= 12 => f.adobe = Some(data[11]),
            _ => {}
        }
    }
    if f.scans == 0 {
        return Err("there is no picture in it".into());
    }
    let pixels = turned(f.pixels()?, f.turn);
    Ok(Decoded { format: Format::Jpeg, pixels, ppi: f.ppi })
}

/// How the camera was held, from the first list of its Exif data.
fn orientation(tiff: &[u8]) -> Option<u16> {
    let little = tiff.starts_with(b"II");
    let word = |i: usize| {
        let b = tiff.get(i..i + 2)?;
        Some(if little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    };
    let long = |i: usize| {
        let (a, b) = (u32::from(word(i)?), u32::from(word(i + 2)?));
        Some(if little { b << 16 | a } else { a << 16 | b } as usize)
    };
    let list = long(4)?;
    let count = usize::from(word(list)?);
    let entry = (0..count).map(|k| list + 2 + k * 12).find(|&e| word(e) == Some(0x112))?;
    word(entry + 8).filter(|t| (1..=8).contains(t))
}

fn turned(p: Pixels, turn: u16) -> Pixels {
    if turn < 2 {
        return p;
    }
    let (w, h) = (p.width as usize, p.height as usize);
    let (tw, th) = if turn > 4 { (h, w) } else { (w, h) };
    let mut out = Pixels::new(tw as u32, th as u32, [0; 4]);
    for y in 0..th {
        for x in 0..tw {
            let (sx, sy) = match turn {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let (from, to) = ((sy * w + sx) * 4, (y * tw + x) * 4);
            out.rgba[to..to + 4].copy_from_slice(&p.rgba[from..from + 4]);
        }
    }
    out
}

impl File {
    fn read_tables(&mut self, mut data: &[u8]) -> Result<(), String> {
        while let Some((&head, rest)) = data.split_first() {
            let (wide, slot) = (head >> 4, usize::from(head & 15));
            let size = if wide == 0 { 64 } else { 128 };
            let (values, next) = rest.split_at_checked(size).ok_or(EARLY)?;
            let mut table = [0u16; 64];
            for (k, &to) in ZIGZAG.iter().enumerate() {
                table[usize::from(to)] = if wide == 0 {
                    u16::from(values[k])
                } else {
                    u16::from_be_bytes([values[2 * k], values[2 * k + 1]])
                };
            }
            *self.tables.get_mut(slot).ok_or(DAMAGED)? = Some(table);
            data = next;
        }
        Ok(())
    }

    fn read_codes(&mut self, mut data: &[u8]) -> Result<(), String> {
        while !data.is_empty() {
            let (head, rest) = data.split_at_checked(17).ok_or(EARLY)?;
            let total: usize = head[1..].iter().map(|&n| usize::from(n)).sum();
            let (symbols, next) = rest.split_at_checked(total).ok_or(EARLY)?;
            let code = Code::new(&head[1..], symbols)?;
            let set = if head[0] >> 4 == 0 { &mut self.dc } else { &mut self.ac };
            *set.get_mut(usize::from(head[0] & 15)).ok_or(DAMAGED)? = Some(code);
            data = next;
        }
        Ok(())
    }

    fn read_frame(&mut self, data: &[u8], progressive: bool) -> Result<(), String> {
        let [8, h0, h1, w0, w1, n @ 1..=4, list @ ..] = data else {
            return Err("it is not of eight bits a sample".into());
        };
        let (width, height) = (u16::from_be_bytes([*w0, *w1]), u16::from_be_bytes([*h0, *h1]));
        check_size(u32::from(width), u32::from(height))?;
        if !self.parts.is_empty() || list.len() < 3 * usize::from(*n) || *n == 2 {
            return Err(DAMAGED.into());
        }
        let (width, height) = (usize::from(width), usize::from(height));
        (self.size, self.progressive) = ((width, height), progressive);
        let parts: Vec<(usize, usize)> = list
            .chunks_exact(3)
            .take(usize::from(*n))
            .map(|c| (usize::from(c[1] >> 4), usize::from(c[1] & 15)))
            .collect();
        if parts.iter().any(|(h, v)| !(1..=4).contains(h) || !(1..=4).contains(v)) {
            return Err(DAMAGED.into());
        }
        let most = parts.iter().fold((1, 1), |m, p| (m.0.max(p.0), m.1.max(p.1)));
        let units = (width.div_ceil(8 * most.0), height.div_ceil(8 * most.1));
        self.most = most;
        for (c, (h, v)) in list.chunks_exact(3).zip(parts) {
            let samples = ((width * h).div_ceil(most.0), (height * v).div_ceil(most.1));
            let stride = units.0 * h;
            self.parts.push(Component {
                id: c[0],
                h,
                v,
                table: usize::from(c[2]),
                blocks: (samples.0.div_ceil(8), samples.1.div_ceil(8)),
                stride,
                coefficients: vec![0; stride * units.1 * v * 64],
            });
        }
        Ok(())
    }

    /// Reads one scan and returns where the next part of the file starts.
    fn read_scan(&mut self, data: &[u8], bytes: &[u8], at: usize) -> Result<usize, String> {
        let (&n, rest) = data.split_first().ok_or(EARLY)?;
        let n = usize::from(n);
        if !(1..=4).contains(&n) || rest.len() < 2 * n + 3 || self.parts.is_empty() {
            return Err(DAMAGED.into());
        }
        let (mut from, mut to) = (usize::from(rest[2 * n]), usize::from(rest[2 * n + 1]));
        let (mut high, mut low) = (rest[2 * n + 2] >> 4, rest[2 * n + 2] & 15);
        if !self.progressive {
            (from, to, high, low) = (0, 63, 0, 0);
        }
        if from > to
            || to > 63
            || low > 13
            || (from == 0 && to > 0 && self.progressive)
            || (from > 0 && n > 1)
        {
            return Err(DAMAGED.into());
        }
        let mut chosen: Vec<(usize, usize, usize)> = Vec::new();
        for c in rest[..2 * n].chunks_exact(2) {
            let part = self.parts.iter().position(|p| p.id == c[0]).ok_or(DAMAGED)?;
            chosen.push((part, usize::from(c[1] >> 4), usize::from(c[1] & 15)));
        }
        let mut bits = Bits { data: bytes, at, buffer: 0, count: 0, beyond: 0 };
        let mut before = [0i32; 4];
        let mut run = 0u32;
        let (codes_dc, codes_ac) = (&self.dc, &self.ac);
        let pick = |set: &'_ [Option<Code>; 4], k: usize, needed: bool| -> Result<Option<Code>, String> {
            match set.get(k).and_then(Option::as_ref) {
                Some(c) => Ok(Some(c.clone())),
                None if needed => Err(DAMAGED.into()),
                None => Ok(None),
            }
        };
        let mut codes = Vec::new();
        for &(_, dc, ac) in &chosen {
            codes.push((pick(codes_dc, dc, from == 0 && high == 0)?, pick(codes_ac, ac, to > 0)?));
        }
        // With one component its blocks come in rows; with several, unit by unit.
        let single = n == 1;
        let units = if single {
            self.parts[chosen[0].0].blocks
        } else {
            (self.size.0.div_ceil(8 * self.most.0), self.size.1.div_ceil(8 * self.most.1))
        };
        for unit in 0..units.0 * units.1 {
            if self.restart > 0 && unit > 0 && unit % self.restart == 0 {
                bits.restart()?;
                (before, run) = ([0; 4], 0);
            }
            let (ux, uy) = (unit % units.0, unit / units.0);
            for (&(part, ..), (dc, ac)) in chosen.iter().zip(&codes) {
                let c = &mut self.parts[part];
                let (across, down) = if single { (1, 1) } else { (c.h, c.v) };
                for k in 0..across * down {
                    let (bx, by) = (ux * across + k % across, uy * down + k / across);
                    let i = (by * c.stride + bx) * 64;
                    let block = &mut c.coefficients[i..i + 64];
                    if from == 0 {
                        if high == 0 {
                            let size = bits.symbol(dc.as_ref().ok_or(DAMAGED)?)?;
                            if size > 15 {
                                return Err(DAMAGED.into());
                            }
                            before[part] += bits.signed(u32::from(size))?;
                            block[0] = (before[part] << low) as i16;
                        } else if bits.bits(1)? == 1 {
                            block[0] |= 1 << low;
                        }
                    }
                    if to > 0 {
                        let ac = ac.as_ref().ok_or(DAMAGED)?;
                        let band = (from.max(1), to);
                        if high == 0 {
                            first(&mut bits, ac, block, band, low, &mut run)?;
                        } else {
                            refine(&mut bits, ac, block, band, low, &mut run)?;
                        }
                    }
                }
            }
        }
        self.scans += 1;
        // On to the next mark: what is left over is filling.
        let mut at = bits.at;
        while bytes.get(at..at + 2).is_some_and(|m| m[0] != 0xFF || matches!(m[1], 0 | 0xD0..=0xD7)) {
            at += 1;
        }
        Ok(at)
    }

    fn pixels(&self) -> Result<Pixels, String> {
        let mut planes = Vec::new();
        for c in &self.parts {
            let table = self.tables.get(c.table).copied().flatten().ok_or("a table is missing in it")?;
            planes.push(plane(c, &table));
        }
        let (w, h) = self.size;
        let mut out = Pixels::new(w as u32, h as u32, [255; 4]);
        let ycc = match (self.parts.len(), self.adobe) {
            (3, Some(t)) => t == 1,
            (3, None) => self.parts.iter().map(|p| p.id).ne(*b"RGB"),
            (4, Some(t)) => t == 2,
            _ => false,
        };
        let mut rows = vec![vec![0u8; w]; planes.len()];
        for y in 0..h {
            for ((row, c), plane) in rows.iter_mut().zip(&self.parts).zip(&planes) {
                widen(c, plane, self.size, self.most, y, row);
            }
            let line = &mut out.rgba[y * w * 4..(y + 1) * w * 4];
            for (x, px) in line.chunks_exact_mut(4).enumerate() {
                let s = |k: usize| rows[k][x];
                let rgb = match planes.len() {
                    1 => [s(0); 3],
                    _ if ycc => to_rgb(s(0), s(1), s(2)),
                    _ => [s(0), s(1), s(2)],
                };
                // Inks are written the other way round by the programs that write them.
                let rgb = if planes.len() == 4 {
                    let k = u32::from(s(3));
                    let rgb = if self.adobe.is_some() { rgb } else { rgb.map(|v| 255 - v) };
                    let k = if self.adobe.is_some() { k } else { 255 - k };
                    rgb.map(|v| ((u32::from(v) * k + 127) / 255) as u8)
                } else {
                    rgb
                };
                px[..3].copy_from_slice(&rgb);
            }
        }
        Ok(out)
    }
}

/// The first bits of a band of coefficients.
fn first(
    bits: &mut Bits<'_>,
    code: &Code,
    block: &mut [i16],
    (from, to): (usize, usize),
    low: u8,
    run: &mut u32,
) -> Result<(), String> {
    if *run > 0 {
        *run -= 1;
        return Ok(());
    }
    let mut k = from;
    while k <= to {
        let symbol = bits.symbol(code)?;
        let (skip, size) = (u32::from(symbol >> 4), u32::from(symbol & 15));
        if size == 0 {
            if skip < 15 {
                // Nothing else here, nor in as many blocks as follow.
                *run = (1 << skip) - 1 + bits.bits(skip)? as u32;
                break;
            }
            k += 16;
            continue;
        }
        k += skip as usize;
        if k > to {
            return Err(DAMAGED.into());
        }
        block[usize::from(ZIGZAG[k])] = (bits.signed(size)? << low) as i16;
        k += 1;
    }
    Ok(())
}

/// One more bit for a band of coefficients some of which are known.
fn refine(
    bits: &mut Bits<'_>,
    code: &Code,
    block: &mut [i16],
    (from, to): (usize, usize),
    low: u8,
    run: &mut u32,
) -> Result<(), String> {
    let one = 1i16 << low;
    let more = |bits: &mut Bits<'_>, v: &mut i16| -> Result<(), String> {
        if bits.bits(1)? == 1 && *v & one == 0 {
            *v += if *v < 0 { -one } else { one };
        }
        Ok(())
    };
    let mut k = from;
    if *run == 0 {
        while k <= to {
            let symbol = bits.symbol(code)?;
            let (mut skip, size) = (u32::from(symbol >> 4), symbol & 15);
            let mut new = 0;
            if size == 0 {
                if skip < 15 {
                    *run = (1 << skip) + bits.bits(skip)? as u32;
                    break;
                }
            } else {
                new = if bits.bits(1)? == 1 { one } else { -one };
            }
            // Over the zeros to skip, with a bit for every one on the way that is not.
            while k <= to {
                let v = &mut block[usize::from(ZIGZAG[k])];
                k += 1;
                if *v != 0 {
                    more(bits, v)?;
                } else if skip == 0 {
                    *v = new;
                    break;
                } else {
                    skip -= 1;
                }
            }
        }
    }
    if *run > 0 {
        for &z in &ZIGZAG[k..=to.max(k - 1)] {
            let v = &mut block[usize::from(z)];
            if *v != 0 {
                more(bits, v)?;
            }
        }
        *run -= 1;
    }
    Ok(())
}

/// The samples of a component, from its coefficients.
fn plane(c: &Component, table: &[u16; 64]) -> Vec<u8> {
    let width = c.stride * 8;
    let mut out = vec![0u8; c.coefficients.len()];
    for (b, block) in c.coefficients.chunks_exact(64).enumerate() {
        let corner = (b / c.stride) * 8 * width + (b % c.stride) * 8;
        if block[1..].iter().all(|v| *v == 0) {
            let v = (f32::from(block[0]) * f32::from(table[0]) * 0.125 + 128.5).clamp(0.0, 255.0) as u8;
            (0..8).for_each(|y| out[corner + y * width..][..8].fill(v));
            continue;
        }
        let mut m: [f32; 64] = std::array::from_fn(|i| f32::from(block[i]) * f32::from(table[i]));
        for x in 0..8 {
            turn_back(&mut m, x, 8);
        }
        for y in 0..8 {
            turn_back(&mut m, y * 8, 1);
            for x in 0..8 {
                out[corner + y * width + x] = (m[y * 8 + x] * 0.125 + 128.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// The inverse cosine transform of eight numbers, times the square root of eight.
fn turn_back(m: &mut [f32; 64], at: usize, step: usize) {
    // Cosines of k sixteenths of half a turn, times the square root of two.
    const C: [f32; 8] = [
        std::f32::consts::SQRT_2,
        1.387_039_8,
        1.306_563,
        1.175_875_6,
        1.0,
        0.785_694_96,
        0.541_196_1,
        0.275_899_38,
    ];
    let v = |k: usize| m[at + k * step];
    let (a, b) = (v(0) + v(4), v(0) - v(4));
    let (c, d) = (v(2) * C[2] + v(6) * C[6], v(2) * C[6] - v(6) * C[2]);
    let even = [a + c, b + d, b - d, a - c];
    let (p, q, r, s) = (v(1), v(3), v(5), v(7));
    let odd = [
        p * C[1] + q * C[3] + r * C[5] + s * C[7],
        p * C[3] - q * C[7] - r * C[1] - s * C[5],
        p * C[5] - q * C[1] + r * C[7] + s * C[3],
        p * C[7] - q * C[5] + r * C[3] - s * C[1],
    ];
    for k in 0..4 {
        m[at + k * step] = even[k] + odd[k];
        m[at + (7 - k) * step] = even[k] - odd[k];
    }
}

/// A row of the picture from a component that may have fewer samples than it: between them, a blend.
fn widen(c: &Component, plane: &[u8], size: (usize, usize), most: (usize, usize), y: usize, row: &mut [u8]) {
    let width = c.stride * 8;
    let (w, h) = ((size.0 * c.h).div_ceil(most.0), (size.1 * c.v).div_ceil(most.1));
    if (c.h, c.v) == most {
        row.copy_from_slice(&plane[y * width..y * width + row.len()]);
        return;
    }
    // In 256ths of a sample, from the middle of one to the middle of the next.
    let place = |i: usize, n: usize, of: usize, last: usize| {
        let p = ((2 * i + 1) * n * 128 / of) as i32 - 128;
        let p = p.clamp(0, (last as i32 - 1) * 256) as usize;
        (p / 256, (p / 256 + 1).min(last - 1), (p % 256) as u32)
    };
    let (top, under, fy) = place(y, c.v, most.1, h);
    let (above, below) = (&plane[top * width..][..w], &plane[under * width..][..w]);
    for (x, out) in row.iter_mut().enumerate() {
        let (a, b, fx) = place(x, c.h, most.0, w);
        let mix = |r: &[u8]| u32::from(r[a]) * (256 - fx) + u32::from(r[b]) * fx;
        *out = ((mix(above) * (256 - fy) + mix(below) * fy + 32_768) >> 16) as u8;
    }
}

fn to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let (y, cb, cr) = (i32::from(y) << 16, i32::from(cb) - 128, i32::from(cr) - 128);
    let whole = |v: i32| ((v + 32_768) >> 16).clamp(0, 255) as u8;
    [whole(y + 91_881 * cr), whole(y - 22_554 * cb - 46_802 * cr), whole(y + 116_130 * cb)]
}
