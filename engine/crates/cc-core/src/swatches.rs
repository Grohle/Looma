//! Named colours: the custom palette of a project, the palettes of its library, the ready-made ones, and
//! the files palettes are exchanged in. Adobe's swatch files (.aco, .ase) and GIMP's (.gpl) are read; .aco is
//! written, with the names.

use crate::json::Json;
use crate::project::{clean_name, color_from_hex, color_to_hex, damaged, Obj, ProjectError};

/// Swatches in one palette.
pub const MAX_SWATCHES: usize = 5_000;
/// Palettes in a library.
pub const MAX_PALETTES: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub name: String,
    pub color: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub name: String,
    pub swatches: Vec<Swatch>,
}

/// The palettes of a project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colors {
    /// The palette that is the designer's own.
    pub custom: Vec<Swatch>,
    /// Palettes added from files, after the ready-made ones.
    pub library: Vec<Palette>,
}

/// The palettes that come with Looma.
pub fn ready_made() -> Vec<Palette> {
    let of = |name: &str, list: &[(&str, &str)]| Palette {
        name: name.into(),
        swatches: list
            .iter()
            .map(|(n, c)| Swatch { name: (*n).into(), color: color_from_hex(c).unwrap_or([0.0; 3]) })
            .collect(),
    };
    vec![
        of(
            "Basics",
            &[
                ("White", "#ffffff"),
                ("Off white", "#f4f1ea"),
                ("Light grey", "#c8c8c8"),
                ("Mid grey", "#8a8a8a"),
                ("Charcoal", "#3c3c3e"),
                ("Black", "#141414"),
                ("Red", "#c62828"),
                ("Orange", "#ef6c00"),
                ("Yellow", "#f9c80e"),
                ("Green", "#2e7d32"),
                ("Teal", "#00796b"),
                ("Blue", "#1e56a0"),
                ("Purple", "#6a3d9a"),
                ("Pink", "#e46c9c"),
                ("Brown", "#6d4c3a"),
            ],
        ),
        of(
            "Neutrals",
            &[
                ("Ecru", "#e9e1cf"),
                ("Oatmeal", "#d9cdb4"),
                ("Sand", "#cbb994"),
                ("Stone", "#b5ab9a"),
                ("Taupe", "#8b7d6b"),
                ("Camel", "#b8865b"),
                ("Khaki", "#a69a6a"),
                ("Olive", "#6b6b3a"),
                ("Chocolate", "#4b3326"),
                ("Navy", "#1f2a44"),
                ("Slate", "#4f5b66"),
                ("Graphite", "#2b2d31"),
            ],
        ),
        of(
            "Denim",
            &[
                ("Raw indigo", "#1b2a4a"),
                ("Rinse", "#24365e"),
                ("Dark wash", "#30487a"),
                ("Mid wash", "#4d6a99"),
                ("Light wash", "#7f9cc2"),
                ("Bleached", "#b4c6dc"),
                ("Grey cast", "#5f6670"),
                ("Black denim", "#26272b"),
                ("Ecru denim", "#ddd4bf"),
            ],
        ),
        of(
            "Brights",
            &[
                ("Lemon", "#fff23a"),
                ("Tangerine", "#ff8f1f"),
                ("Coral", "#ff5f56"),
                ("Fuchsia", "#e3268f"),
                ("Violet", "#8e44ff"),
                ("Cobalt", "#1f5fff"),
                ("Aqua", "#1fd2d2"),
                ("Lime", "#8ee52b"),
                ("Emerald", "#00a86b"),
            ],
        ),
    ]
}

/// A swatch; one without a name is called by its code.
pub fn named(name: &str, color: [f32; 3]) -> Swatch {
    let name = if name.trim().is_empty() { color_to_hex(color) } else { clean_name(name) };
    Swatch { name, color }
}

fn swatches_json(list: &[Swatch]) -> Json {
    Json::Arr(
        list.iter().map(|s| Json::Arr(vec![Json::str(&s.name), Json::str(color_to_hex(s.color))])).collect(),
    )
}

fn read_swatches(o: &Obj<'_>, key: &str) -> Result<Vec<Swatch>, ProjectError> {
    let mut out = Vec::new();
    if o.json.get(key).is_none() {
        return Ok(out);
    }
    for s in o.list(key, MAX_SWATCHES)? {
        let part = |k: usize| s.as_array().and_then(|s| s.get(k)).and_then(Json::as_str);
        let color = part(1)
            .and_then(color_from_hex)
            .ok_or_else(|| damaged(&o.at(key), "has something that is not a named colour"))?;
        out.push(named(part(0).unwrap_or(""), color));
    }
    Ok(out)
}

impl Colors {
    /// Only what there is, into the object of the artwork.
    pub fn write(&self, out: &mut Json) {
        if !self.custom.is_empty() {
            out.set("palette", swatches_json(&self.custom));
        }
        if !self.library.is_empty() {
            let list = self.library.iter().map(|p| {
                Json::obj().with("name", Json::str(&p.name)).with("swatches", swatches_json(&p.swatches))
            });
            out.set("library", Json::Arr(list.collect()));
        }
    }

    pub(crate) fn read(root: &Obj<'_>) -> Result<Colors, ProjectError> {
        let mut out = Colors { custom: read_swatches(root, "palette")?, library: Vec::new() };
        if root.json.get("library").is_some() {
            for (k, p) in root.list("library", MAX_PALETTES)?.iter().enumerate() {
                let o = Obj::new(p, format!("{}[{k}]", root.at("library")))?;
                out.library.push(Palette { name: o.text("name")?, swatches: read_swatches(&o, "swatches")? });
            }
        }
        Ok(out)
    }
}

// ---- files ------------------------------------------------------------------------------------------

/// The swatches of a palette file: .aco, .ase or .gpl, told apart by what they start with.
pub fn read_file(bytes: &[u8]) -> Result<Vec<Swatch>, String> {
    let list = if bytes.starts_with(b"ASEF") {
        read_ase(bytes)?
    } else if bytes.starts_with(b"GIMP Palette") {
        read_gpl(&String::from_utf8_lossy(bytes))?
    } else if bytes.len() >= 4 && bytes[0] == 0 && (bytes[1] == 1 || bytes[1] == 2) {
        read_aco(bytes)?
    } else {
        return Err("it is not a palette file (.aco, .ase or .gpl)".into());
    };
    if list.is_empty() {
        return Err("it has no colours".into());
    }
    if list.len() > MAX_SWATCHES {
        return Err(format!("it has more than {MAX_SWATCHES} colours"));
    }
    Ok(list)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let out = self.bytes.get(self.at..self.at + n).ok_or("it ends early")?;
        self.at += n;
        Ok(out)
    }
    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }
    /// UTF-16 text of `n` units, the last of which may be a 0.
    fn utf16(&mut self, n: usize) -> Result<String, String> {
        let units: Vec<u16> = (0..n).map(|_| self.u16()).collect::<Result<_, _>>()?;
        Ok(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
    }
    fn left(&self) -> usize {
        self.bytes.len().saturating_sub(self.at)
    }
}

/// From CIE L*a*b* (D50, as print files use) to sRGB.
fn from_lab(l: f32, a: f32, b: f32) -> [f32; 3] {
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let inv =
        |t: f32| if t > 6.0 / 29.0 { t.powi(3) } else { 3.0 * (6.0f32 / 29.0).powi(2) * (t - 4.0 / 29.0) };
    let (x, y, z) = (0.9642 * inv(fx), inv(fy), 0.8249 * inv(fz));
    // Bradford-adapted D50 XYZ to linear sRGB.
    let lin = [
        3.1339 * x - 1.6169 * y - 0.4906 * z,
        -0.9788 * x + 1.9161 * y + 0.0335 * z,
        0.0719 * x - 0.2290 * y + 1.4052 * z,
    ];
    lin.map(|c| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    })
}

fn from_hsb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let f = |n: f32| {
        let k = (n + h / 60.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

fn from_cmyk(c: f32, m: f32, y: f32, k: f32) -> [f32; 3] {
    [c, m, y].map(|v| ((1.0 - v) * (1.0 - k)).clamp(0.0, 1.0))
}

fn read_aco(bytes: &[u8]) -> Result<Vec<Swatch>, String> {
    let mut r = Reader { bytes, at: 0 };
    let mut out = Vec::new();
    // Version 1 has no names; version 2, which usually follows it, repeats the colours with names.
    while r.left() >= 4 {
        let version = r.u16()?;
        let count = usize::from(r.u16()?);
        if !(1..=2).contains(&version) || count > MAX_SWATCHES {
            return Err("its header is damaged".into());
        }
        let mut list = Vec::with_capacity(count);
        for k in 0..count {
            let space = r.u16()?;
            let v = [r.u16()?, r.u16()?, r.u16()?, r.u16()?].map(f32::from);
            let color = match space {
                0 => [v[0] / 65535.0, v[1] / 65535.0, v[2] / 65535.0],
                1 => from_hsb(v[0] / 65535.0 * 360.0, v[1] / 65535.0, v[2] / 65535.0),
                // Ink is stored the other way round: 0 is all of it.
                2 => from_cmyk(
                    1.0 - v[0] / 65535.0,
                    1.0 - v[1] / 65535.0,
                    1.0 - v[2] / 65535.0,
                    1.0 - v[3] / 65535.0,
                ),
                7 => from_lab(
                    v[0] / 100.0,
                    (v[1] as u16 as i16) as f32 / 100.0,
                    (v[2] as u16 as i16) as f32 / 100.0,
                ),
                8 => [1.0 - v[0] / 10000.0; 3],
                other => {
                    return Err(format!(
                        "its colour {} is in a colour space it does not know ({other})",
                        k + 1
                    ))
                }
            };
            let name = if version == 2 {
                let n = r.u32()? as usize;
                if n > 1024 {
                    return Err("a name is too long".into());
                }
                r.utf16(n)?
            } else {
                String::new()
            };
            list.push(named(&name, color.map(|c| c.clamp(0.0, 1.0))));
        }
        out = list;
        if version == 2 {
            break;
        }
    }
    Ok(out)
}

fn read_ase(bytes: &[u8]) -> Result<Vec<Swatch>, String> {
    let mut r = Reader { bytes, at: 4 };
    r.take(4)?;
    let blocks = r.u32()? as usize;
    let mut out = Vec::new();
    for _ in 0..blocks.min(4 * MAX_SWATCHES) {
        let kind = r.u16()?;
        let length = r.u32()? as usize;
        let start = r.at;
        if kind == 0x0001 {
            let n = usize::from(r.u16()?);
            let name = r.utf16(n)?;
            let model = r.take(4)?.to_vec();
            let color = match &model[..] {
                b"RGB " => [r.f32()?, r.f32()?, r.f32()?],
                b"CMYK" => {
                    let v = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
                    from_cmyk(v[0], v[1], v[2], v[3])
                }
                b"LAB " => {
                    let v = [r.f32()?, r.f32()?, r.f32()?];
                    from_lab(v[0] * 100.0, v[1], v[2])
                }
                b"Gray" => [r.f32()?; 3],
                _ => return Err("a colour is in a model it does not know".into()),
            };
            if color.iter().any(|c| !c.is_finite()) {
                return Err("a colour is not a number".into());
            }
            out.push(named(&name, color.map(|c| c.clamp(0.0, 1.0))));
        }
        // Groups and whatever else are passed over by their length.
        r.at = start;
        r.take(length)?;
    }
    Ok(out)
}

fn read_gpl(text: &str) -> Result<Vec<Swatch>, String> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.contains(':') && !line.starts_with(|c: char| c.is_ascii_digit())
        {
            continue;
        }
        let mut words = line.split_whitespace();
        let mut channel = || -> Result<f32, String> {
            let v: u16 =
                words.next().and_then(|w| w.parse().ok()).ok_or(format!("'{line}' is not three numbers"))?;
            Ok(f32::from(v.min(255)) / 255.0)
        };
        let color = [channel()?, channel()?, channel()?];
        let name = words.collect::<Vec<_>>().join(" ");
        out.push(named(&name, color));
    }
    Ok(out)
}

/// An .aco file of version 1 followed by version 2, with the names, in RGB.
pub fn aco(list: &[Swatch]) -> Vec<u8> {
    let mut out = Vec::new();
    let count = list.len().min(usize::from(u16::MAX)) as u16;
    for version in [1u16, 2] {
        out.extend(version.to_be_bytes());
        out.extend(count.to_be_bytes());
        for s in &list[..usize::from(count)] {
            out.extend(0u16.to_be_bytes());
            for c in s.color {
                out.extend(((c.clamp(0.0, 1.0) * 65535.0).round() as u16).to_be_bytes());
            }
            out.extend(0u16.to_be_bytes());
            if version == 2 {
                let units: Vec<u16> = s.name.encode_utf16().chain([0]).collect();
                out.extend((units.len() as u32).to_be_bytes());
                units.iter().for_each(|u| out.extend(u.to_be_bytes()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01)
    }

    #[test]
    fn aco_goes_out_and_back_with_its_names() {
        let list = vec![
            Swatch { name: "Navy".into(), color: [0.12, 0.16, 0.27] },
            Swatch { name: "Ecru ñ".into(), color: [0.91, 0.88, 0.81] },
        ];
        let file = aco(&list);
        // Two sections of 4 bytes, two colours of 10 bytes each, and the names after the second.
        assert_eq!(file.len(), 4 + 20 + 4 + 20 + (4 + 5 * 2) + (4 + 7 * 2));
        let back = read_file(&file).unwrap();
        assert_eq!(back.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Navy", "Ecru ñ"]);
        assert!(near(back[0].color, list[0].color) && near(back[1].color, list[1].color));
        // Version 1 alone: the colours without names.
        let back = read_file(&file[..24]).unwrap();
        assert!(
            back.len() == 2
                && back[0].name == color_to_hex(back[0].color)
                && near(back[0].color, list[0].color)
        );
    }

    #[test]
    fn other_colour_spaces_and_files_are_read() {
        // HSB red, CMYK cyan (stored as 65535 minus the ink), Lab white, and 50 % grey.
        let mut file = vec![0, 1, 0, 4];
        for (space, v) in [
            (1u16, [0u16, 65535, 65535, 0]),
            (2, [0, 65535, 65535, 65535]),
            (7, [10000, 0, 0, 0]),
            (8, [5000, 0, 0, 0]),
        ] {
            file.extend(space.to_be_bytes());
            v.iter().for_each(|x| file.extend(x.to_be_bytes()));
        }
        let got: Vec<[f32; 3]> = read_file(&file).unwrap().iter().map(|s| s.color).collect();
        assert!(near(got[0], [1.0, 0.0, 0.0]) && near(got[1], [0.0, 1.0, 1.0]), "{got:?}");
        assert!(near(got[2], [1.0, 1.0, 1.0]) && near(got[3], [0.5, 0.5, 0.5]), "{got:?}");
        // ASE: one group with one RGB colour in it.
        let mut ase = b"ASEF".to_vec();
        ase.extend([0, 1, 0, 0, 0, 0, 0, 3]);
        let name: Vec<u8> = "Sky\0".encode_utf16().flat_map(u16::to_be_bytes).collect();
        ase.extend([0xc0, 0x01, 0, 0, 0, 4, 0, 1, 0, 0x41]);
        let mut color = 4u16.to_be_bytes().to_vec();
        color.extend(&name);
        color.extend(b"RGB ");
        [0.2f32, 0.4, 0.8].iter().for_each(|v| color.extend(v.to_be_bytes()));
        color.extend(2u16.to_be_bytes());
        ase.extend([0, 1]);
        ase.extend((color.len() as u32).to_be_bytes());
        ase.extend(&color);
        ase.extend([0xc0, 0x02, 0, 0, 0, 0]);
        let got = read_file(&ase).unwrap();
        assert!(got.len() == 1 && got[0].name == "Sky" && near(got[0].color, [0.2, 0.4, 0.8]), "{got:?}");
        // GIMP: a header, a name, a comment and two colours.
        let gpl = "GIMP Palette\nName: Mine\n#\n255 0 0 Red one\n0 0 255\n";
        let got = read_file(gpl.as_bytes()).unwrap();
        assert!(got.len() == 2 && got[0].name == "Red one" && near(got[1].color, [0.0, 0.0, 1.0]));
        // Refused with the reason.
        assert!(read_file(b"hello").unwrap_err().contains("not a palette"));
        assert!(read_file(&[0, 1, 0, 3, 0, 0]).unwrap_err().contains("ends early"));
        assert!(read_file(&[0, 1, 0, 1, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap_err().contains("colour space"));
    }
}
