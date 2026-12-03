//! Pictures: PNG and JPEG files as rows of pixels. Written from the formats' public specifications
//! (PNG 1.2 and its third edition, ITU T.81, JFIF and Exif), like everything here without any crate.
//!
//! A file is never trusted: sizes are checked before anything is allocated, and a file that is damaged
//! or of a kind not read here is refused with the reason.

mod jpeg;
mod png;

/// The longest side and the most pixels a picture may have, and how many bytes its file.
pub const MAX_SIDE: u32 = 8192;
pub const MAX_PIXELS: u32 = 4096 * 4096;
pub const MAX_BYTES: usize = 24 << 20;

/// Four bytes a pixel, red, green, blue and opacity, in rows from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Pixels {
    pub fn new(width: u32, height: u32, color: [u8; 4]) -> Pixels {
        Pixels { width, height, rgba: color.repeat(width as usize * height as usize) }
    }

    /// The pixel at a place, coming back from the other side beyond the edges.
    pub fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let (x, y) = (x.rem_euclid(self.width as i32), y.rem_euclid(self.height as i32));
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    pub fn has_alpha(&self) -> bool {
        self.rgba.chunks_exact(4).any(|p| p[3] < 255)
    }
}

/// Which kind a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
}

impl Format {
    pub fn of(bytes: &[u8]) -> Option<Format> {
        match bytes {
            [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Some(Format::Png),
            [0xFF, 0xD8, 0xFF, ..] => Some(Format::Jpeg),
            _ => None,
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Format::Png => "image/png",
            Format::Jpeg => "image/jpeg",
        }
    }
}

/// What a file says of its picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub format: Format,
    pub pixels: Pixels,
    /// Pixels per inch, when the file says how large the picture is.
    pub ppi: Option<[f32; 2]>,
}

fn check_size(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("the picture has no size".into());
    }
    if width > MAX_SIDE || height > MAX_SIDE || width * height > MAX_PIXELS {
        return Err(format!(
            "the picture has {width} x {height} pixels; at most {} million are taken, and {MAX_SIDE} on a side",
            MAX_PIXELS / 1_000_000
        ));
    }
    Ok(())
}

/// Reads a PNG or a JPEG file, the right way up when the camera wrote how it was held.
pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("the file is larger than {} MB", MAX_BYTES >> 20));
    }
    match Format::of(bytes) {
        Some(Format::Png) => png::decode(bytes).map_err(|e| format!("the PNG file cannot be read: {e}")),
        Some(Format::Jpeg) => jpeg::decode(bytes).map_err(|e| format!("the JPEG file cannot be read: {e}")),
        None => Err("it is neither a PNG nor a JPEG file".into()),
    }
}

#[cfg(test)]
mod tests;
