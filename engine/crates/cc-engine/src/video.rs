//! Pictures that move, written here: AVI with a JPEG for each frame, animated PNG (which may be
//! see-through) and GIF. Nothing else is called to make them.

use crate::png;

// ---- JPEG ---------------------------------------------------------------------------------------

/// The order in which a block's numbers are written, from the coarsest wave to the finest.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7,
    14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39,
    46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// The tables of ITU-T T.81, annex K: how coarsely each wave of brightness and of colour is kept.
const COARSE: [[u16; 64]; 2] = [
    [
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14,
        17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49,
        64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
    ],
    [
        17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47,
        66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    ],
];
/// How many codes there are of each length, and what they stand for: the first number of a block, for
/// brightness and colour, and the others.
const FIRST_COUNTS: [[u8; 16]; 2] =
    [[0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0]];
const REST_COUNTS: [[u8; 16]; 2] =
    [[0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125], [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119]];
const REST: [&[u8; 162]; 2] = [
    b"\x01\x02\x03\x00\x04\x11\x05\x12!1A\x06\x13Qa\x07\"q\x142\x81\x91\xa1\x08#B\xb1\xc1\x15R\xd1\xf0$3br\x82\t\n\x16\x17\x18\x19\x1a%&'()*456789:CDEFGHIJSTUVWXYZcdefghijstuvwxyz\x83\x84\x85\x86\x87\x88\x89\x8a\x92\x93\x94\x95\x96\x97\x98\x99\x9a\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xe1\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xf1\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa",
    b"\x00\x01\x02\x03\x11\x04\x05!1\x06\x12AQ\x07aq\x13\"2\x81\x08\x14B\x91\xa1\xb1\xc1\t#3R\xf0\x15br\xd1\n\x16$4\xe1%\xf1\x17\x18\x19\x1a&'()*56789:CDEFGHIJSTUVWXYZcdefghijstuvwxyz\x82\x83\x84\x85\x86\x87\x88\x89\x8a\x92\x93\x94\x95\x96\x97\x98\x99\x9a\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa",
];

type Codes = [(u16, u8); 256];

fn codes(counts: &[u8; 16], values: &[u8]) -> Codes {
    let mut out = [(0, 0); 256];
    let (mut code, mut k) = (0u32, 0);
    for (length, &n) in counts.iter().enumerate() {
        for _ in 0..n {
            out[usize::from(values[k])] = (code as u16, length as u8 + 1);
            code += 1;
            k += 1;
        }
        code <<= 1;
    }
    out
}

struct Bits {
    out: Vec<u8>,
    held: u32,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, length: u32) {
        for i in (0..length).rev() {
            self.held = self.held << 1 | (value >> i & 1);
            self.count += 1;
            if self.count == 8 {
                self.out.push(self.held as u8);
                if self.held & 255 == 255 {
                    self.out.push(0);
                }
                (self.held, self.count) = (0, 0);
            }
        }
    }
}

/// How many bits a number takes, and those bits as JPEG writes them.
fn sized(v: i32) -> (u32, u32) {
    let size = 32 - v.unsigned_abs().leading_zeros();
    (size, if v < 0 { (v - 1) as u32 & ((1 << size) - 1) } else { v as u32 })
}

/// An RGBA picture as a JPEG, without its transparency. `quality` goes from 1 to 100.
pub fn jpeg(width: u32, height: u32, rgba: &[u8], quality: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let q = quality.clamp(1, 100);
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let tables = COARSE.map(|t| t.map(|v| ((u32::from(v) * scale + 50) / 100).clamp(1, 255) as u8));
    let mut out = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0];
    for (k, t) in tables.iter().enumerate() {
        out.extend([0xff, 0xdb, 0, 67, k as u8]);
        out.extend(ZIGZAG.iter().map(|&z| t[z]));
    }
    out.extend([0xff, 0xc0, 0, 17, 8, (h >> 8) as u8, h as u8, (w >> 8) as u8, w as u8, 3]);
    out.extend([1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    let firsts: [u8; 12] = std::array::from_fn(|i| i as u8);
    for k in 0..2 {
        for (class, counts, values) in
            [(0u8, &FIRST_COUNTS[k], &firsts[..]), (16, &REST_COUNTS[k], &REST[k][..])]
        {
            let size = 19 + values.len();
            out.extend([0xff, 0xc4, (size >> 8) as u8, size as u8, class | k as u8]);
            out.extend(counts);
            out.extend(values);
        }
    }
    out.extend([0xff, 0xda, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);
    let first = [0, 1].map(|k| codes(&FIRST_COUNTS[k], &firsts));
    let rest = [0, 1].map(|k| codes(&REST_COUNTS[k], REST[k]));
    // The waves: cos((2x + 1) u π / 16) / 2, the flat one times √½.
    let wave: [[f32; 8]; 8] = std::array::from_fn(|u| {
        std::array::from_fn(|x| {
            let c = rt_cloth::fmath::cos((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0);
            c * 0.5 * if u == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 }
        })
    });
    let mut bits = Bits { out, held: 0, count: 0 };
    let mut before = [0i32; 3];
    for by in (0..h).step_by(8) {
        for bx in (0..w).step_by(8) {
            let blocks: [[f32; 64]; 3] = std::array::from_fn(|c| {
                std::array::from_fn(|i| {
                    // Past the edge the last row and column go on.
                    let at = ((by + i / 8).min(h - 1) * w + (bx + i % 8).min(w - 1)) * 4;
                    let [r, g, b] = [0, 1, 2].map(|k| f32::from(rgba[at + k]));
                    match c {
                        0 => 0.299 * r + 0.587 * g + 0.114 * b - 128.0,
                        1 => -0.168_736 * r - 0.331_264 * g + 0.5 * b,
                        _ => 0.5 * r - 0.418_688 * g - 0.081_312 * b,
                    }
                })
            });
            for (c, block) in blocks.iter().enumerate() {
                let t = usize::from(c > 0);
                let mut rows = [0.0f32; 64];
                for i in 0..64 {
                    rows[i] = (0..8).map(|x| block[i / 8 * 8 + x] * wave[i % 8][x]).sum();
                }
                let kept = ZIGZAG.map(|z| {
                    let v: f32 = (0..8).map(|y| rows[y * 8 + z % 8] * wave[z / 8][y]).sum();
                    (v / f32::from(tables[t][z])).round() as i32
                });
                let (size, value) = sized(kept[0] - before[c]);
                before[c] = kept[0];
                let code = first[t][size as usize];
                bits.put(code.0.into(), code.1.into());
                bits.put(value, size);
                let mut zeros = 0;
                for &v in &kept[1..] {
                    if v == 0 {
                        zeros += 1;
                        continue;
                    }
                    while zeros > 15 {
                        bits.put(rest[t][0xf0].0.into(), rest[t][0xf0].1.into());
                        zeros -= 16;
                    }
                    let (size, value) = sized(v);
                    let code = rest[t][zeros << 4 | size as usize];
                    bits.put(code.0.into(), code.1.into());
                    bits.put(value, size);
                    zeros = 0;
                }
                if zeros > 0 {
                    bits.put(rest[t][0].0.into(), rest[t][0].1.into());
                }
            }
        }
    }
    bits.put(127, 7);
    bits.out.extend([0xff, 0xd9]);
    bits.out
}

// ---- moving pictures ----------------------------------------------------------------------------

pub const KINDS: &[&str] = &["avi", "apng", "gif"];
/// What a film may weigh: past it a player may not open it.
const MOST: usize = 1 << 30;

/// A film being written, a picture at a time.
pub struct Video {
    kind: usize,
    width: u32,
    height: u32,
    /// How long each picture is seen, in milliseconds.
    wait: f32,
    data: Vec<u8>,
    /// Where each picture starts in `data`, and how long it is (AVI); only their number for the others.
    index: Vec<(u32, u32)>,
}

impl Video {
    pub fn new(kind: &str, width: u32, height: u32, fps: f32) -> Result<Video, &'static str> {
        let kind = KINDS.iter().position(|k| *k == kind).ok_or("a film is an avi, an apng or a gif")?;
        if !(16..=4096).contains(&width) || !(16..=4096).contains(&height) {
            return Err("a film must be from 16 to 4096 pixels wide and high");
        }
        if !(0.1..=240.0).contains(&fps) {
            return Err("a film must have from 0.1 to 240 pictures a second");
        }
        Ok(Video { kind, width, height, wait: 1000.0 / fps, data: Vec::new(), index: Vec::new() })
    }

    pub fn frames(&self) -> usize {
        self.index.len()
    }

    /// Adds an RGBA picture.
    pub fn push(&mut self, rgba: &[u8]) -> Result<(), &'static str> {
        if rgba.len() != (self.width * self.height * 4) as usize {
            return Err("the picture is not of the film's size");
        }
        if self.data.len() > MOST {
            return Err("the film has grown too large; make it smaller or shorter");
        }
        match KINDS[self.kind] {
            "avi" => {
                let picture = jpeg(self.width, self.height, rgba, 92);
                // Counted from the word that opens the list of pictures.
                self.index.push((self.data.len() as u32 + 4, picture.len() as u32));
                self.data.extend(b"00dc");
                self.data.extend((picture.len() as u32).to_le_bytes());
                self.data.extend(&picture);
                if picture.len() % 2 == 1 {
                    self.data.push(0);
                }
            }
            "apng" => {
                let n = self.index.len() as u32;
                let mut control = Vec::new();
                for v in [if n == 0 { 0 } else { 2 * n - 1 }, self.width, self.height, 0, 0] {
                    control.extend(v.to_be_bytes());
                }
                control.extend((self.wait.round() as u16).to_be_bytes());
                control.extend(1000u16.to_be_bytes());
                control.extend([0, 0]);
                png_chunk(&mut self.data, b"fcTL", &control);
                // The pixels as an ordinary PNG has them.
                let whole = png::encode(self.width, self.height, 4, rgba);
                let pixels = &whole[41..whole.len() - 16];
                if n == 0 {
                    png_chunk(&mut self.data, b"IDAT", pixels);
                } else {
                    png_chunk(&mut self.data, b"fdAT", &[&(2 * n).to_be_bytes(), pixels].concat());
                }
                self.index.push((0, 0));
            }
            _ => {
                let at = |k: usize| (k as f32 * self.wait / 10.0).round() as u32;
                let wait = (at(self.index.len() + 1) - at(self.index.len())).max(2) as u16;
                gif_frame(&mut self.data, self.width as u16, self.height as u16, rgba, wait);
                self.index.push((0, 0));
            }
        }
        Ok(())
    }

    /// The film's file and its extension.
    pub fn finish(self) -> Result<(Vec<u8>, &'static str), &'static str> {
        if self.index.is_empty() {
            return Err("the film has no pictures");
        }
        Ok(match KINDS[self.kind] {
            "avi" => (self.avi(), "avi"),
            "apng" => {
                let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
                let head =
                    [&self.width.to_be_bytes()[..], &self.height.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
                png_chunk(&mut out, b"IHDR", &head);
                let control = [(self.index.len() as u32).to_be_bytes(), 0u32.to_be_bytes()].concat();
                png_chunk(&mut out, b"acTL", &control);
                out.extend(&self.data);
                png_chunk(&mut out, b"IEND", &[]);
                (out, "png")
            }
            _ => {
                let mut out = b"GIF89a".to_vec();
                out.extend((self.width as u16).to_le_bytes());
                out.extend((self.height as u16).to_le_bytes());
                out.extend([0, 0, 0]);
                // Again and again.
                out.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00");
                out.extend(&self.data);
                out.push(0x3b);
                (out, "gif")
            }
        })
    }

    fn avi(&self) -> Vec<u8> {
        let frames = self.index.len() as u32;
        let (w, h) = (self.width, self.height);
        let largest = self.index.iter().map(|i| i.1).max().unwrap_or(0);
        let words = |list: &[u32]| list.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let part =
            |name: &[u8; 4], body: &[u8]| [&name[..], &(body.len() as u32).to_le_bytes(), body].concat();
        let micro = (self.wait * 1000.0).round() as u32;
        let main = words(&[micro, 0, 0, 0x10, frames, 0, 1, largest, w, h, 0, 0, 0, 0]);
        let mut stream = b"vidsMJPG".to_vec();
        stream.extend(words(&[0, 0, 0, micro, 1_000_000, 0, frames, largest, u32::MAX, 0, 0, w | h << 16]));
        let format =
            [words(&[40, w, h, 1 | 24 << 16]), b"MJPG".to_vec(), words(&[w * h * 3, 0, 0, 0, 0])].concat();
        let list = [b"strl".to_vec(), part(b"strh", &stream), part(b"strf", &format)].concat();
        let header = [b"hdrl".to_vec(), part(b"avih", &main), part(b"LIST", &list)].concat();
        let index: Vec<u8> = self
            .index
            .iter()
            .flat_map(|&(at, size)| [b"00dc".to_vec(), words(&[0x10, at, size])].concat())
            .collect();
        let body = [
            b"AVI ".to_vec(),
            part(b"LIST", &header),
            part(b"LIST", &[b"movi", &self.data[..]].concat()),
            part(b"idx1", &index),
        ]
        .concat();
        part(b"RIFF", &body)
    }
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend(kind);
    out.extend(data);
    let crc = png::crc32(&out[from..]);
    out.extend(crc.to_be_bytes());
}

/// The 255 colours that stand for a picture's best: the box of its colours is cut again and again where
/// it is longest. Colours are told apart by five bits a channel.
fn palette(rgba: &[u8]) -> (Vec<[u8; 3]>, Vec<u8>) {
    let cell = |p: &[u8]| usize::from(p[0] >> 3) << 10 | usize::from(p[1] >> 3) << 5 | usize::from(p[2] >> 3);
    let mut sums = vec![[0u32; 4]; 32_768];
    for p in rgba.chunks_exact(4).filter(|p| p[3] >= 128) {
        let s = &mut sums[cell(p)];
        (0..3).for_each(|k| s[k] += u32::from(p[k]));
        s[3] += 1;
    }
    let part = |c: u16, k: usize| c >> (10 - 5 * k) & 31;
    let mut boxes: Vec<Vec<u16>> = vec![(0..32_768u16).filter(|&c| sums[usize::from(c)][3] > 0).collect()];
    while boxes.len() < 255 {
        let spread = |b: &Vec<u16>| {
            let one = |k| {
                let (lo, hi) = b.iter().fold((31, 0), |(l, h), &c| (part(c, k).min(l), part(c, k).max(h)));
                hi.saturating_sub(lo)
            };
            let long = (0..3).max_by_key(|&k| (one(k), 2 - k)).unwrap_or(0);
            let many: u64 = b.iter().map(|&c| u64::from(sums[usize::from(c)][3])).sum();
            (u64::from(one(long)) * u64::from(one(long)) * many, long)
        };
        let Some((i, (size, k))) =
            boxes.iter().map(spread).enumerate().max_by_key(|(i, s)| (s.0, usize::MAX - i))
        else {
            break;
        };
        if size == 0 {
            break;
        }
        let mut whole = std::mem::take(&mut boxes[i]);
        whole.sort_by_key(|&c| (part(c, k), c));
        let all: u64 = whole.iter().map(|&c| u64::from(sums[usize::from(c)][3])).sum();
        let mut half = 0;
        let cut = whole.iter().position(|&c| {
            half += u64::from(sums[usize::from(c)][3]);
            half * 2 >= all
        });
        let second = whole.split_off((cut.unwrap_or(0) + 1).min(whole.len() - 1));
        boxes[i] = whole;
        boxes.push(second);
    }
    let mut which = vec![0u8; 32_768];
    let colors = boxes.iter().enumerate().map(|(i, b)| {
        let mut sum = [0u64; 4];
        for &c in b {
            which[usize::from(c)] = i as u8;
            (0..4).for_each(|k| sum[k] += u64::from(sums[usize::from(c)][k]));
        }
        [0, 1, 2].map(|k| (sum[k] / sum[3].max(1)) as u8)
    });
    (colors.collect(), which)
}

fn gif_frame(out: &mut Vec<u8>, w: u16, h: u16, rgba: &[u8], wait: u16) {
    const CLEAR: u8 = 255;
    let (colors, which) = palette(rgba);
    // Wiped before the next picture, so that what is see-through stays so.
    out.extend([0x21, 0xf9, 4, 0b1001, wait as u8, (wait >> 8) as u8, CLEAR, 0]);
    out.extend([0x2c, 0, 0, 0, 0, w as u8, (w >> 8) as u8, h as u8, (h >> 8) as u8, 0x87]);
    (0..256).for_each(|i| out.extend(colors.get(i).copied().unwrap_or([0; 3])));
    // A gradient in few colours has steps: a fixed pattern of noise hides them.
    const ORDER: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let pixels = rgba.chunks_exact(4).enumerate().map(|(i, p)| {
        if p[3] < 128 {
            return CLEAR;
        }
        let (x, y) = (i % usize::from(w), i / usize::from(w));
        let off = (ORDER[y % 4 * 4 + x % 4] - 7) / 2;
        let cell = |k: usize| ((i32::from(p[k]) + off).clamp(0, 255) >> 3) as usize;
        let near = cell(0) << 10 | cell(1) << 5 | cell(2);
        let own = usize::from(p[0] >> 3) << 10 | usize::from(p[1] >> 3) << 5 | usize::from(p[2] >> 3);
        // The pattern may ask for a colour nothing has: then the pixel's own.
        if which[near] > 0 {
            which[near]
        } else {
            which[own]
        }
    });
    // LZW, whose table is a list of pairs found by a hash of its own.
    let mut codes = Vec::new();
    let (mut held, mut bits) = (0u32, 0u32);
    let mut put = |code: u16, size: u32, codes: &mut Vec<u8>| {
        held |= u32::from(code) << bits;
        bits += size;
        while bits >= 8 {
            codes.push(held as u8);
            held >>= 8;
            bits -= 8;
        }
    };
    let mut table = vec![(u32::MAX, 0u16); 8192];
    let (mut next, mut size) = (258u16, 9);
    put(256, size, &mut codes);
    let mut prefix: Option<u16> = None;
    for p in pixels {
        let Some(before) = prefix else {
            prefix = Some(u16::from(p));
            continue;
        };
        let key = u32::from(before) << 8 | u32::from(p);
        let mut at = (key.wrapping_mul(0x9e37_79b1) >> 19) as usize;
        while table[at].0 != u32::MAX && table[at].0 != key {
            at = (at + 1) & 8191;
        }
        if table[at].0 == key {
            prefix = Some(table[at].1);
            continue;
        }
        put(before, size, &mut codes);
        prefix = Some(u16::from(p));
        if next == 4096 {
            put(256, size, &mut codes);
            table.fill((u32::MAX, 0));
            (next, size) = (258, 9);
            continue;
        }
        table[at] = (key, next);
        if next == 1 << size {
            size += 1;
        }
        next += 1;
    }
    if let Some(last) = prefix {
        put(last, size, &mut codes);
    }
    put(257, size, &mut codes);
    put(0, 7, &mut codes);
    out.push(8);
    for part in codes.chunks(255) {
        out.push(part.len() as u8);
        out.extend(part);
    }
    out.push(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gradient with a disc that moves.
    pub fn picture(w: u32, h: u32, k: u32) -> Vec<u8> {
        let pixel = |i: u32| {
            let (x, y) = (i % w, i / w);
            let (dx, dy) = (x as i32 - 10 - 4 * k as i32, y as i32 - h as i32 / 2);
            if dx * dx + dy * dy < 49 {
                [220, 40, 30, 255]
            } else {
                [(x * 3) as u8, (y * 3) as u8, 120, 255]
            }
        };
        (0..w * h).flat_map(pixel).collect()
    }

    #[test]
    fn films_hold_what_they_say_they_hold() {
        for kind in KINDS {
            let mut v = Video::new(kind, 50, 40, 25.0).unwrap();
            assert!(v.push(&[0; 16]).is_err());
            (0..6).for_each(|k| v.push(&picture(50, 40, k)).unwrap());
            let (bytes, extension) = v.finish().unwrap();
            let find = |what: &[u8]| bytes.windows(what.len()).filter(|w| *w == what).count();
            match *kind {
                "avi" => {
                    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize, bytes.len() - 8);
                    assert!(find(b"00dc") == 12 && find(b"MJPG") == 2 && extension == "avi");
                    // The index points at each picture.
                    let movi = bytes.windows(4).position(|w| w == b"movi").unwrap();
                    let idx = bytes.windows(4).position(|w| w == b"idx1").unwrap() + 8;
                    for k in 0..6 {
                        let at =
                            u32::from_le_bytes(bytes[idx + k * 16 + 8..][..4].try_into().unwrap()) as usize;
                        assert_eq!(
                            (&bytes[movi + at..][..4], &bytes[movi + at + 8..][..2]),
                            (&b"00dc"[..], &[0xff, 0xd8][..])
                        );
                    }
                }
                "apng" => assert!(
                    find(b"fcTL") == 6 && find(b"fdAT") == 5 && find(b"acTL") == 1 && extension == "png"
                ),
                _ => assert!(bytes.starts_with(b"GIF89a") && bytes.ends_with(&[0x3b]) && extension == "gif"),
            }
            if let Ok(dir) = std::env::var("LOOMA_VIDEO_OUT") {
                std::fs::write(format!("{dir}/film-{kind}.{extension}"), &bytes).unwrap();
            }
        }
        assert!(Video::new("mp4", 50, 40, 25.0).is_err() && Video::new("avi", 5000, 40, 25.0).is_err());
        assert!(Video::new("gif", 50, 40, 25.0).unwrap().finish().is_err());
    }

    #[test]
    fn a_better_jpeg_is_a_larger_one() {
        let p = picture(64, 48, 1);
        let (low, high) = (jpeg(64, 48, &p, 30), jpeg(64, 48, &p, 95));
        assert!(low.len() < high.len() && high.starts_with(&[0xff, 0xd8]) && high.ends_with(&[0xff, 0xd9]));
    }
}
