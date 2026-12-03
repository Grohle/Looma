//! The files light comes from: pictures of surroundings (Radiance, `.hdr`) and measured lamps (IES).
//!
//! The readers are ported from Repackshot's `rt-core/src/hdr.rs` and `rt-core/src/ies.rs`, same owner
//! and licence, with what a garment's lights do not need left out.

pub type Rgb = [f32; 3];

/// A picture of the surroundings, as the project keeps it: Radiance's four bytes a pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct DomePicture {
    pub width: usize,
    pub height: usize,
    pub rgbe: Vec<u8>,
}

/// 2^e from its bits: the same on every machine.
fn pow2(e: i32) -> f32 {
    match e {
        -126..=127 => f32::from_bits(((e + 127) as u32) << 23),
        -149..=-127 => f32::from_bits(1 << (e + 149)),
        _ => 0.0,
    }
}

pub fn of_rgbe(p: &[u8]) -> Rgb {
    if p[3] == 0 {
        return [0.0; 3];
    }
    let f = pow2(i32::from(p[3]) - 136);
    [f32::from(p[0]) * f, f32::from(p[1]) * f, f32::from(p[2]) * f]
}

pub fn to_rgbe(c: Rgb) -> [u8; 4] {
    let m = c[0].max(c[1]).max(c[2]);
    if m < 1e-32 {
        return [0; 4];
    }
    // The power of two over the largest channel.
    let e = (((m.to_bits() >> 23) & 0xff) as i32 - 126).min(127);
    let scale = pow2(8 - e);
    let q = |v: f32| (v.max(0.0) * scale).min(255.0) as u8;
    [q(c[0]), q(c[1]), q(c[2]), (e + 128) as u8]
}

impl DomePicture {
    /// How large it is kept, whatever the file's size: light from all round has no fine detail.
    pub const WIDTH: usize = 256;
    pub const HEIGHT: usize = 128;

    /// What it shows in a direction, in degrees: round from the front towards the mannequin's left, and up.
    pub fn look(&self, yaw: f32, up: f32) -> Rgb {
        let x = ((yaw / 360.0 + 0.5).rem_euclid(1.0) * self.width as f32) as usize % self.width;
        let y = (((90.0 - up) / 180.0 * self.height as f32).max(0.0) as usize).min(self.height - 1);
        of_rgbe(&self.rgbe[(y * self.width + x) * 4..][..4])
    }

    /// Reads a Radiance file (`.hdr`) that goes all round, and brings it down to the size it is kept in.
    pub fn read(bytes: &[u8]) -> Result<DomePicture, &'static str> {
        const SHORT: &str = "the picture's data ends early or does not hold together";
        if !(bytes.starts_with(b"#?RADIANCE") || bytes.starts_with(b"#?RGBE")) {
            return Err("that is not a Radiance picture (.hdr)");
        }
        let mut pos = 0;
        let mut line = || {
            let end = bytes[pos..].iter().position(|&b| b == b'\n')? + pos;
            let found = &bytes[pos..end];
            pos = end + 1;
            Some(found)
        };
        loop {
            let l = line().ok_or(SHORT)?;
            if l.is_empty() {
                break;
            }
            if l.starts_with(b"FORMAT=") && !l.ends_with(b"rgbe") {
                return Err("only Radiance pictures in RGBE are read");
            }
        }
        let size = String::from_utf8_lossy(line().ok_or(SHORT)?).into_owned();
        let words: Vec<&str> = size.split_whitespace().collect();
        let (w, h, down) = match words[..] {
            [y, h, "+X", w] if y == "-Y" || y == "+Y" => {
                (w.parse::<usize>().unwrap_or(0), h.parse::<usize>().unwrap_or(0), y == "-Y")
            }
            _ => return Err("the picture has an orientation that is not read"),
        };
        if w < 2 || h < 2 || w > 16_384 || h > 8_192 {
            return Err("the picture must be from 2 to 16384 pixels wide and up to 8192 high");
        }
        if w != 2 * h {
            return Err("the surroundings must be a picture twice as wide as high");
        }
        let (kw, kh) = (DomePicture::WIDTH.min(w), DomePicture::HEIGHT.min(h));
        let mut sums = vec![[0.0f32; 4]; kw * kh];
        let mut row = vec![0u8; w * 4];
        for y in 0..h {
            scanline(bytes, &mut pos, &mut row, w).ok_or(SHORT)?;
            let to = (if down { y } else { h - 1 - y }) * kh / h * kw;
            for (x, p) in row.chunks_exact(4).enumerate() {
                let (c, s) = (of_rgbe(p), &mut sums[to + x * kw / w]);
                for k in 0..3 {
                    // Nothing in a room is brighter than this; a sun of its own keeps its strength.
                    s[k] += c[k].min(1e6);
                }
                s[3] += 1.0;
            }
        }
        let rgbe = sums.iter().flat_map(|s| to_rgbe([s[0] / s[3], s[1] / s[3], s[2] / s[3]])).collect();
        Ok(DomePicture { width: kw, height: kh, rgbe })
    }
}

/// One row of a Radiance picture: flat, or in either of its two run-length encodings.
fn scanline(bytes: &[u8], pos: &mut usize, row: &mut [u8], width: usize) -> Option<()> {
    let head = bytes.get(*pos..*pos + 4)?;
    if (8..0x8000).contains(&width) && head[0] == 2 && head[1] == 2 && head[2] & 0x80 == 0 {
        if usize::from(head[2]) << 8 | usize::from(head[3]) != width {
            return None;
        }
        *pos += 4;
        for channel in 0..4 {
            let mut x = 0;
            while x < width {
                let count = usize::from(*bytes.get(*pos)?);
                *pos += 1;
                let (n, run) = if count > 128 { (count - 128, true) } else { (count, false) };
                if n == 0 || x + n > width {
                    return None;
                }
                for k in 0..n {
                    row[(x + k) * 4 + channel] = *bytes.get(*pos + if run { 0 } else { k })?;
                }
                *pos += if run { 1 } else { n };
                x += n;
            }
        }
        return Some(());
    }
    let (mut x, mut shift) = (0, 0);
    while x < width {
        let p = bytes.get(*pos..*pos + 4)?;
        *pos += 4;
        if p[..3] == [1, 1, 1] {
            let n = usize::from(p[3]) << shift;
            if x == 0 || x + n > width {
                return None;
            }
            (0..n).for_each(|k| row.copy_within((x - 1) * 4..x * 4, (x + k) * 4));
            x += n;
            shift = (shift + 8).min(16);
        } else {
            row[x * 4..x * 4 + 4].copy_from_slice(p);
            x += 1;
            shift = 0;
        }
    }
    Some(())
}

// ---- measured lamps -------------------------------------------------------------------------------

/// How a lamp shines in every direction, from an IES file (LM-63, photometry of type C).
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    vertical: Vec<f32>,
    horizontal: Vec<f32>,
    candela: Vec<f32>,
}

impl Profile {
    /// The longest file read.
    pub const MAX_BYTES: usize = 512 * 1024;

    pub fn parse(text: &str) -> Result<Profile, &'static str> {
        if text.len() > Profile::MAX_BYTES {
            return Err("the IES file is too large");
        }
        let mut rest = text;
        loop {
            let Some((line, after)) = rest.split_once('\n') else {
                return Err("the IES file has no TILT= line");
            };
            rest = after;
            let line = line.trim().to_ascii_uppercase();
            if let Some(tilt) = line.strip_prefix("TILT=") {
                if tilt.trim() != "NONE" {
                    return Err("only IES files with TILT=NONE are read");
                }
                break;
            }
        }
        let numbers: Vec<f32> = rest
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect::<Option<_>>()
            .ok_or("the IES table holds a value that is not a number")?;
        if numbers.len() < 13 {
            return Err("the IES file ends inside its header");
        }
        let count = |x: f32| (x.fract() == 0.0 && (1.0..=4096.0).contains(&x)).then_some(x as usize);
        let (Some(nv), Some(nh)) = (count(numbers[3]), count(numbers[4])) else {
            return Err("the IES angle counts must be whole numbers from 1 to 4096");
        };
        if numbers[5] != 1.0 {
            return Err("only photometric type C is read");
        }
        if numbers[2] <= 0.0 {
            return Err("the IES candela multiplier must be positive");
        }
        if numbers.len() != 13 + nv + nh + nv * nh {
            return Err("the IES file has not as many values as its counts say");
        }
        let vertical = numbers[13..13 + nv].to_vec();
        let horizontal = numbers[13 + nv..13 + nv + nh].to_vec();
        let same = |a: f32, b: f32| (a - b).abs() < 1e-3;
        let up = |l: &[f32]| l.windows(2).all(|w| w[0] < w[1]);
        let last = vertical[nv - 1];
        let runs = [(0.0, 90.0), (0.0, 180.0), (90.0, 180.0)];
        if nv < 2 || !up(&vertical) || !runs.iter().any(|r| same(vertical[0], r.0) && same(last, r.1)) {
            return Err("the IES vertical angles must increase and run 0-90, 0-180 or 90-180");
        }
        let runs = [(0.0, 90.0), (0.0, 180.0), (90.0, 270.0), (0.0, 360.0)];
        let last = horizontal[nh - 1];
        if nh > 1 && !(up(&horizontal) && runs.iter().any(|r| same(horizontal[0], r.0) && same(last, r.1))) {
            return Err(
                "the IES horizontal angles must be one, or increase and run 0-90, 0-180, 90-270 or 0-360",
            );
        }
        let table = &numbers[13 + nv + nh..];
        if table.iter().any(|&c| c < 0.0) || table.iter().all(|&c| c == 0.0) {
            return Err("the IES table must give light, and never less than none");
        }
        let candela = table.iter().map(|&c| c * numbers[2]).collect();
        Ok(Profile { vertical, horizontal, candela })
    }

    /// Candelas at an angle from the axis and one round it, in degrees.
    pub fn at(&self, gamma: f32, phi: f32) -> f32 {
        let v = &self.vertical;
        if !(v[0]..=v[v.len() - 1]).contains(&gamma) {
            return 0.0;
        }
        let cell = |l: &[f32], x: f32| l.partition_point(|&a| a <= x).saturating_sub(1).min(l.len() - 2);
        let i = cell(v, gamma);
        let t = (gamma - v[i]) / (v[i + 1] - v[i]);
        let row = |r: usize| {
            let a = self.candela[r * v.len() + i];
            a + (self.candela[r * v.len() + i + 1] - a) * t
        };
        let h = &self.horizontal;
        if h.len() == 1 {
            return row(0);
        }
        // What the file leaves out is the mirror image of what it has.
        let mut p = phi.rem_euclid(360.0);
        let last = h[h.len() - 1];
        if h[0] > 45.0 {
            if !(90.0..=270.0).contains(&p) {
                p = (180.0 - p).rem_euclid(360.0);
            }
        } else if last < 300.0 {
            p = if p > 180.0 { 360.0 - p } else { p };
            p = if last < 100.0 && p > 90.0 { 180.0 - p } else { p };
        }
        let j = cell(h, p);
        let s = ((p - h[j]) / (h[j + 1] - h[j])).clamp(0.0, 1.0);
        row(j) + (row(j + 1) - row(j)) * s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hdr(width: usize, height: usize, pixel: impl Fn(usize, usize) -> Rgb) -> Vec<u8> {
        let mut out = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {height} +X {width}\n").into_bytes();
        for y in 0..height {
            (0..width).for_each(|x| out.extend(to_rgbe(pixel(x, y))));
        }
        out
    }

    #[test]
    fn surroundings_come_from_a_radiance_picture() {
        // Bright to the mannequin's left, which is right of the middle.
        let file = hdr(512, 256, |x, _| if x > 300 && x < 400 { [8.0, 4.0, 2.0] } else { [0.25; 3] });
        let p = DomePicture::read(&file).unwrap();
        assert_eq!((p.width, p.height, p.rgbe.len()), (256, 128, 256 * 128 * 4));
        let near = |a: Rgb, b: Rgb| (0..3).all(|k| (a[k] - b[k]).abs() < 0.07 * b[k].max(0.1));
        assert!(near(p.look(90.0, 0.0), [8.0, 4.0, 2.0]), "{:?}", p.look(90.0, 0.0));
        assert!(near(p.look(-90.0, 0.0), [0.25; 3]));
        // The encoding most programs write.
        let mut runs = b"#?RGBE\n\n-Y 4 +X 8\n".to_vec();
        for _ in 0..4 {
            runs.extend([2, 2, 0, 8, 136, 128, 136, 64, 4, 1, 2, 3, 4, 132, 5, 136, 129]);
        }
        assert!(DomePicture::read(&runs).unwrap().rgbe[..8] == [128, 64, 1, 129, 128, 64, 2, 129]);
        for (wrong, why) in [
            (b"PNG".to_vec(), "not a Radiance"),
            (hdr(64, 64, |_, _| [1.0; 3]), "twice as wide"),
            (file[..file.len() - 9].to_vec(), "ends early"),
            (b"#?RGBE\n\n+X 8 -Y 4\n".to_vec(), "orientation"),
        ] {
            assert!(DomePicture::read(&wrong).unwrap_err().contains(why), "{why}");
        }
    }

    #[test]
    fn a_measured_lamp_shines_as_its_file_says() {
        let file = "IESNA:LM-63-2002\n[LUMINAIRE] round\nTILT=NONE\n1 1000 2 3 1 1 2 0 0 0\n1 1 10\n0 45 90\n0\n500 250 0\n";
        let p = Profile::parse(file).unwrap();
        assert_eq!(
            (p.at(0.0, 10.0), p.at(45.0, 200.0), p.at(22.5, 0.0), p.at(120.0, 0.0)),
            (1000.0, 500.0, 750.0, 0.0)
        );
        // Two quadrants that differ, mirrored into the other two.
        let quad = "TILT=NONE\n1 1 1 2 2 1 2 0 0 0\n1 1 1\n0 180\n0 90\n10 10 30 30\n";
        let q = Profile::parse(quad).unwrap();
        assert_eq!(
            [0.0, 45.0, 90.0, 135.0, 180.0, 270.0, 315.0].map(|a| q.at(30.0, a)),
            [10.0, 20.0, 30.0, 20.0, 10.0, 30.0, 20.0]
        );
        for (wrong, why) in [
            ("no tilt\n", "TILT="),
            ("TILT=INCLUDE\n1", "TILT=NONE"),
            ("TILT=NONE\n1 2 3\n", "header"),
            ("TILT=NONE\n1 1 1 2 1 2 2 0 0 0 1 1 1 0 90 0 1 1\n", "type C"),
            ("TILT=NONE\n1 1 1 2 1 1 2 0 0 0 1 1 1 0 90 0 1\n", "as many"),
            ("TILT=NONE\n1 1 1 2 1 1 2 0 0 0 1 1 1 0 70 0 1 1\n", "vertical"),
            ("TILT=NONE\n1 1 1 2 1 1 2 0 0 0 1 1 1 0 90 0 -1 1\n", "less than none"),
            ("TILT=NONE\n1 1 1 2 1 1 2 0 0 0 1 1 1 0 90 0 x 1\n", "not a number"),
        ] {
            assert!(Profile::parse(wrong).unwrap_err().contains(why), "{why}");
        }
    }
}
