//! Reading PNG: every kind of colour and depth, interlaced or not, with the checksums looked at.

use super::{check_size, Decoded, Format, Pixels};
use crate::inflate::inflate_into;

fn crc32(data: &[u8], table: &[u32; 256]) -> u32 {
    !data.iter().fold(!0u32, |crc, &b| table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8))
}

fn crc_table() -> [u32; 256] {
    std::array::from_fn(|n| {
        (0..8).fold(n as u32, |c, _| if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })
    })
}

/// Where the rows of each pass of an interlaced picture start and how far apart its pixels are.
const PASSES: [[usize; 4]; 7] =
    [[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]];

struct Head {
    width: usize,
    height: usize,
    depth: usize,
    kind: u8,
    interlaced: bool,
}

impl Head {
    fn channels(&self) -> usize {
        match self.kind {
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let table = crc_table();
    let mut at = 8;
    let mut head: Option<Head> = None;
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut clear: Option<[u16; 3]> = None;
    let mut packed: Vec<u8> = Vec::new();
    let mut ppi = None;
    loop {
        let start = bytes.get(at..at + 8).ok_or("it ends early")?;
        let length = u32::from_be_bytes([start[0], start[1], start[2], start[3]]) as usize;
        let end = at.checked_add(12).and_then(|e| e.checked_add(length)).filter(|e| *e <= bytes.len());
        let end = end.ok_or("it ends early")?;
        let (kind, data) = (&start[4..8], &bytes[at + 8..end - 4]);
        let sum = &bytes[end - 4..end];
        let sum = u32::from_be_bytes([sum[0], sum[1], sum[2], sum[3]]);
        // What is not needed to see the picture may be wrong.
        if kind[0].is_ascii_uppercase() && crc32(&bytes[at + 4..end - 4], &table) != sum {
            return Err("a part of it is damaged (its checksum fails)".into());
        }
        if head.is_none() && kind != b"IHDR" {
            return Err("it does not start with its header".into());
        }
        match kind {
            b"IHDR" => {
                let [w0, w1, w2, w3, h0, h1, h2, h3, depth, kind, 0, 0, interlace @ 0..=1] = *data else {
                    return Err("its header is not one".into());
                };
                let (width, height) =
                    (u32::from_be_bytes([w0, w1, w2, w3]), u32::from_be_bytes([h0, h1, h2, h3]));
                check_size(width, height)?;
                let depths: &[u8] = match kind {
                    0 => &[1, 2, 4, 8, 16],
                    3 => &[1, 2, 4, 8],
                    2 | 4 | 6 => &[8, 16],
                    _ => &[],
                };
                if !depths.contains(&depth) || head.is_some() {
                    return Err("its header is not one".into());
                }
                let (width, height, depth) = (width as usize, height as usize, usize::from(depth));
                head = Some(Head { width, height, depth, kind, interlaced: interlace == 1 });
            }
            b"PLTE" => palette = data.chunks_exact(3).take(256).map(|c| [c[0], c[1], c[2], 255]).collect(),
            b"tRNS" => match head.as_ref().map(|h| h.kind) {
                Some(3) => palette.iter_mut().zip(data).for_each(|(p, a)| p[3] = *a),
                Some(0) if data.len() >= 2 => clear = Some([u16::from_be_bytes([data[0], data[1]]); 3]),
                Some(2) if data.len() >= 6 => {
                    clear = Some([0, 2, 4].map(|i| u16::from_be_bytes([data[i], data[i + 1]])));
                }
                _ => {}
            },
            b"pHYs" if data.len() == 9 && data[8] == 1 => {
                let per_metre =
                    |i: usize| u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
                ppi = Some([0, 4].map(|i| per_metre(i) as f32 * 0.0254))
                    .filter(|p| p.iter().all(|v| *v >= 1.0));
            }
            b"IDAT" => packed.extend_from_slice(data),
            b"IEND" => break,
            _ if kind[0].is_ascii_uppercase() => return Err("it has a part of a kind not known here".into()),
            _ => {}
        }
        at = end;
    }
    let head = head.ok_or("it has no header")?;
    if head.kind == 3 && palette.is_empty() {
        return Err("its palette is missing".into());
    }
    let pixels = rows(&head, &palette, clear, &packed)?;
    Ok(Decoded { format: Format::Png, pixels, ppi })
}

/// Undoes the compression and the filters, row by row, and puts every pixel in its place.
fn rows(h: &Head, palette: &[[u8; 4]], clear: Option<[u16; 3]>, packed: &[u8]) -> Result<Pixels, String> {
    let (bits, whole) = (h.channels() * h.depth, [[0, 0, 1, 1]]);
    let passes: &[[usize; 4]] = if h.interlaced { &PASSES } else { &whole };
    let size = |p: &[usize; 4]| {
        ((h.width + p[2] - 1 - p[0].min(h.width)) / p[2], (h.height + p[3] - 1 - p[1].min(h.height)) / p[3])
    };
    let sized: Vec<(usize, usize)> =
        passes.iter().map(size).map(|(w, n)| if w == 0 { (0, 0) } else { (w, n) }).collect();
    let total: usize = sized.iter().map(|(w, n)| n * ((w * bits).div_ceil(8) + 1)).sum();
    if packed.len() < 2 || packed[0] & 15 != 8 || packed[1] & 32 != 0 {
        return Err("its data is not compressed as it should".into());
    }
    let mut raw = Vec::with_capacity(total);
    inflate_into(&packed[2..], &mut raw, total).map_err(|e| e.to_string())?;
    if raw.len() != total {
        return Err("it ends early".into());
    }
    let mut out = Pixels::new(h.width as u32, h.height as u32, [0; 4]);
    let (step, mut from) = (bits.div_ceil(8), 0);
    for (pass, (width, height)) in passes.iter().zip(sized) {
        let stride = (width * bits).div_ceil(8);
        for y in 0..height {
            let (before, rest) = raw.split_at_mut(from);
            let filter = rest[0];
            let row = &mut rest[1..stride + 1];
            let above = if y > 0 { &before[from - stride..] } else { &[][..] };
            unfilter(filter, row, above, step)?;
            let target = (pass[1] + y * pass[3]) * h.width;
            for x in 0..width {
                let to = (target + pass[0] + x * pass[2]) * 4;
                out.rgba[to..to + 4].copy_from_slice(&pixel(h, palette, clear, row, x));
            }
            from += stride + 1;
        }
    }
    Ok(out)
}

fn unfilter(filter: u8, row: &mut [u8], above: &[u8], step: usize) -> Result<(), String> {
    let up = |i: usize| above.get(i).copied().unwrap_or(0);
    match filter {
        0 => {}
        1 => (step..row.len()).for_each(|i| row[i] = row[i].wrapping_add(row[i - step])),
        2 => row.iter_mut().zip(above).for_each(|(r, u)| *r = r.wrapping_add(*u)),
        3 => {
            for i in 0..row.len() {
                let left = if i >= step { row[i - step] } else { 0 };
                row[i] = row[i].wrapping_add(((u16::from(left) + u16::from(up(i))) / 2) as u8);
            }
        }
        4 => {
            for i in 0..row.len() {
                let (a, c) = if i >= step { (row[i - step], up(i - step)) } else { (0, 0) };
                let b = up(i);
                let p = i16::from(a) + i16::from(b) - i16::from(c);
                let (pa, pb, pc) =
                    ((p - i16::from(a)).abs(), (p - i16::from(b)).abs(), (p - i16::from(c)).abs());
                let near = if pa <= pb && pa <= pc {
                    a
                } else if pb <= pc {
                    b
                } else {
                    c
                };
                row[i] = row[i].wrapping_add(near);
            }
        }
        _ => return Err("a row of it is damaged".into()),
    }
    Ok(())
}

fn pixel(h: &Head, palette: &[[u8; 4]], clear: Option<[u16; 3]>, row: &[u8], x: usize) -> [u8; 4] {
    // A sample as it is written, and as 0 to 255.
    let sample = |i: usize| -> (u16, u8) {
        match h.depth {
            8 => (u16::from(row[i]), row[i]),
            16 => (u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]), row[i * 2]),
            d => {
                let shift = 8 - d - (i * d) % 8;
                let v = (row[i * d / 8] >> shift) & ((1 << d) - 1);
                (u16::from(v), v * (255 / ((1 << d) - 1) as u8))
            }
        }
    };
    let i = x * h.channels();
    match h.kind {
        0 => {
            let (raw, v) = sample(i);
            [v, v, v, if clear.is_some_and(|c| c[0] == raw) { 0 } else { 255 }]
        }
        2 => {
            let s = [0, 1, 2].map(|k| sample(i + k));
            [s[0].1, s[1].1, s[2].1, if clear == Some(s.map(|s| s.0)) { 0 } else { 255 }]
        }
        // A colour the palette does not have is black, as everywhere.
        3 => palette.get(usize::from(sample(i).0)).copied().unwrap_or([0, 0, 0, 255]),
        4 => {
            let v = sample(i).1;
            [v, v, v, sample(i + 1).1]
        }
        _ => [0, 1, 2, 3].map(|k| sample(i + k).1),
    }
}
