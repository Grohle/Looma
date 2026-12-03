//! PNG writing, from scratch: scanline filters, a DEFLATE compressor (LZ77 with the fixed Huffman
//! code) and the two checksums the format needs. Small and fast rather than the tightest possible.

/// Encodes an 8-bit image as PNG. `channels` is 3 (RGB) or 4 (RGBA); `pixels` holds
/// `width * height * channels` bytes, rows from the top.
pub fn encode(width: u32, height: u32, channels: u32, pixels: &[u8]) -> Vec<u8> {
    assert!(channels == 3 || channels == 4, "PNG output is RGB or RGBA");
    let stride = (width * channels) as usize;
    assert_eq!(pixels.len(), stride * height as usize, "pixel buffer does not match the image size");

    // Each row is stored as the difference from a neighbour, whichever of three ways leaves the
    // smallest numbers: smooth gradients become runs of near-zero bytes.
    let bpp = channels as usize;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    let mut candidates = [vec![0u8; stride], vec![0u8; stride], vec![0u8; stride]];
    for y in 0..height as usize {
        let row = &pixels[y * stride..(y + 1) * stride];
        let above = if y > 0 { Some(&pixels[(y - 1) * stride..y * stride]) } else { None };
        for x in 0..stride {
            let left = if x >= bpp { row[x - bpp] } else { 0 };
            let up = above.map_or(0, |a| a[x]);
            candidates[0][x] = row[x];
            candidates[1][x] = row[x].wrapping_sub(left);
            candidates[2][x] = row[x].wrapping_sub(up);
        }
        let cost = |c: &Vec<u8>| c.iter().map(|&b| (b as i8).unsigned_abs() as u32).sum::<u32>();
        let best = (0..3).min_by_key(|&i| cost(&candidates[i])).unwrap_or(0);
        raw.push(best as u8);
        raw.extend_from_slice(&candidates[best]);
    }

    let mut out = Vec::with_capacity(raw.len() / 4 + 128);
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, if channels == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // 5552 is the most bytes that can be summed before `b` could overflow.
    for block in data.chunks(5552) {
        for &x in block {
            a += x as u32;
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    (b << 16) | a
}

/// A zlib stream holding `data`, compressed.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter { out: vec![0x78, 0x01], acc: 0, bits: 0 };
    deflate(data, &mut w);
    let mut out = w.finish();
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    /// Appends the low `count` bits of `value`, least significant first.
    fn put(&mut self, value: u32, count: u32) {
        self.acc |= (value as u64) << self.bits;
        self.bits += count;
        while self.bits >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    /// Appends a Huffman code, which goes most significant bit first.
    fn code(&mut self, code: u32, count: u32) {
        self.put(code.reverse_bits() >> (32 - count), count);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

/// Literal or length symbol in the fixed Huffman code.
fn symbol(w: &mut BitWriter, s: u32) {
    match s {
        0..=143 => w.code(0x30 + s, 8),
        144..=255 => w.code(0x190 + (s - 144), 9),
        256..=279 => w.code(s - 256, 7),
        _ => w.code(0xC0 + (s - 280), 8),
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195,
    227, 258,
];
const LENGTH_EXTRA: [u8; 29] =
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073,
    4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] =
    [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

fn deflate(data: &[u8], w: &mut BitWriter) {
    const WINDOW: usize = 32_768;
    const HASH_BITS: u32 = 15;
    const CHAIN: usize = 24;
    w.put(1, 1); // the only block
    w.put(1, 2); // fixed Huffman code
    let hash = |i: usize| -> usize {
        let v = (data[i] as u32) | ((data[i + 1] as u32) << 8) | ((data[i + 2] as u32) << 16);
        (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
    };
    // `head` is the latest position with each hash, `prev` the one before it with the same hash.
    let mut head = vec![usize::MAX; 1 << HASH_BITS];
    let mut prev = vec![usize::MAX; data.len()];
    let mut i = 0;
    while i < data.len() {
        let (mut best_len, mut best_dist) = (0usize, 0usize);
        if i + 3 <= data.len() {
            let limit = (data.len() - i).min(258);
            let mut at = head[hash(i)];
            let mut tries = 0;
            while at != usize::MAX && i - at <= WINDOW && tries < CHAIN {
                let mut len = 0;
                while len < limit && data[at + len] == data[i + len] {
                    len += 1;
                }
                if len > best_len {
                    best_len = len;
                    best_dist = i - at;
                    if len == limit {
                        break;
                    }
                }
                at = prev[at];
                tries += 1;
            }
        }
        let step = if best_len >= 3 {
            let li = LENGTH_BASE.iter().rposition(|&b| b as usize <= best_len).unwrap_or(0);
            symbol(w, 257 + li as u32);
            w.put((best_len - LENGTH_BASE[li] as usize) as u32, LENGTH_EXTRA[li] as u32);
            let di = DIST_BASE.iter().rposition(|&b| b as usize <= best_dist).unwrap_or(0);
            w.code(di as u32, 5);
            w.put((best_dist - DIST_BASE[di] as usize) as u32, DIST_EXTRA[di] as u32);
            best_len
        } else {
            symbol(w, data[i] as u32);
            1
        };
        for (k, link) in prev.iter_mut().enumerate().skip(i).take(step) {
            if k + 3 <= data.len() {
                let h = hash(k);
                *link = head[h];
                head[h] = k;
            }
        }
        i += step;
    }
    symbol(w, 256);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A plain inflater for the fixed Huffman code, only to check what the compressor wrote.
    pub(crate) fn inflate_fixed(z: &[u8]) -> Vec<u8> {
        let mut pos = 16usize; // skip the two zlib header bytes
        let mut bit = |n: u32| -> u32 {
            let mut v = 0;
            for k in 0..n {
                v |= (((z[pos / 8] >> (pos % 8)) & 1) as u32) << k;
                pos += 1;
            }
            v
        };
        assert_eq!(bit(1), 1);
        assert_eq!(bit(2), 1);
        let mut out = Vec::new();
        loop {
            // Huffman codes arrive most significant bit first.
            let mut code = 0u32;
            for _ in 0..7 {
                code = (code << 1) | bit(1);
            }
            let sym = if code <= 0x17 {
                256 + code
            } else {
                code = (code << 1) | bit(1);
                if (0x30..=0xBF).contains(&code) {
                    code - 0x30
                } else if (0xC0..=0xC7).contains(&code) {
                    280 + code - 0xC0
                } else {
                    code = (code << 1) | bit(1);
                    144 + code - 0x190
                }
            };
            if sym < 256 {
                out.push(sym as u8);
            } else if sym == 256 {
                break;
            } else {
                let li = (sym - 257) as usize;
                let len = LENGTH_BASE[li] as usize + bit(LENGTH_EXTRA[li] as u32) as usize;
                let mut dc = 0u32;
                for _ in 0..5 {
                    dc = (dc << 1) | bit(1);
                }
                let dist = DIST_BASE[dc as usize] as usize + bit(DIST_EXTRA[dc as usize] as u32) as usize;
                for _ in 0..len {
                    out.push(out[out.len() - dist]);
                }
            }
        }
        out
    }

    #[test]
    fn checksums_match_known_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(&[]), 1);
    }

    #[test]
    fn compressed_data_inflates_back() {
        let mut data = Vec::new();
        let mut s = 12345u32;
        for i in 0..40_000u32 {
            s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            // Long runs, repeats at a distance and some noise: every path of the compressor.
            data.push(if i % 97 < 60 { (i / 300) as u8 } else { (s >> 16) as u8 });
        }
        for sample in [&data[..], b"", b"a", b"abcabcabcabcabcabcabcabc", &[7u8; 5000][..]] {
            let z = zlib(sample);
            assert_eq!(inflate_fixed(&z), sample);
            assert_eq!(&z[z.len() - 4..], &adler32(sample).to_be_bytes());
        }
        assert!(zlib(&[7u8; 5000]).len() < 100, "a run of one byte should all but vanish");
    }

    #[test]
    fn png_has_the_right_shape() {
        let pixels: Vec<u8> = (0..4 * 3 * 3).map(|i| i as u8).collect();
        let png = encode(4, 3, 3, &pixels);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..24], &[0, 0, 0, 4, 0, 0, 0, 3]);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        // The IHDR checksum covers the chunk type and its 13 bytes.
        assert_eq!(&png[29..33], &crc32(&png[12..29]).to_be_bytes());
    }
}
