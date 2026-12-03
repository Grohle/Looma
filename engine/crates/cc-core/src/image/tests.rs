//! The fixtures are one picture, 37 by 29, red across, green down and blue on the diagonal, written by
//! other programs in the ways the formats have.

use super::*;

fn want(x: u32, y: u32) -> [u8; 3] {
    [x * 255 / 36, y * 255 / 28, (x + y) * 255 / 64].map(|v| v as u8)
}

/// The largest difference from the picture, on average of the whole and at one place.
fn off(p: &Pixels, of: impl Fn(u32, u32) -> [u8; 3]) -> (f32, u8) {
    let (mut sum, mut most) = (0u32, 0);
    for (i, px) in p.rgba.chunks_exact(4).enumerate() {
        let w = of(i as u32 % p.width, i as u32 / p.width);
        for k in 0..3 {
            let d = px[k].abs_diff(w[k]);
            (sum, most) = (sum + u32::from(d), most.max(d));
        }
    }
    (sum as f32 / (p.width * p.height * 3) as f32, most)
}

fn read(bytes: &[u8]) -> Decoded {
    let d = decode(bytes).unwrap();
    assert_eq!(d.pixels.rgba.len() as u32, d.pixels.width * d.pixels.height * 4);
    d
}

#[test]
fn jpeg_in_its_many_ways() {
    let base = read(include_bytes!("fixtures/base.jpg"));
    assert_eq!((base.format, base.pixels.width, base.pixels.height), (Format::Jpeg, 37, 29));
    assert_eq!(base.ppi, Some([300.0; 2]));
    let files: [(&str, &[u8], f32, u8); 4] = [
        ("base", include_bytes!("fixtures/base.jpg"), 1.5, 9),
        ("progressive, quarter colour", include_bytes!("fixtures/half.jpg"), 3.0, 40),
        ("restarts, half colour", include_bytes!("fixtures/restart.jpg"), 3.0, 40),
        ("inks", include_bytes!("fixtures/ink.jpg"), 3.0, 20),
    ];
    for (name, bytes, mean, most) in files {
        let d = off(&read(bytes).pixels, want);
        assert!(d.0 < mean && d.1 <= most, "{name}: {d:?}");
    }
    let grey = read(include_bytes!("fixtures/grey.jpg")).pixels;
    let light = |x, y| {
        let c = want(x, y).map(f32::from);
        [(c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114).round() as u8; 3]
    };
    assert!(off(&grey, light).1 < 8);
    // Held on its side: the picture is turned clockwise.
    let turned = read(include_bytes!("fixtures/turned.jpg")).pixels;
    assert_eq!((turned.width, turned.height), (29, 37));
    assert!(off(&turned, |x, y| want(y, 28 - x)).0 < 1.5);
}

#[test]
fn png_in_its_many_ways() {
    let d = read(include_bytes!("fixtures/rgb.png"));
    assert_eq!((d.format, off(&d.pixels, want)), (Format::Png, (0.0, 0)));
    assert!((d.ppi.unwrap()[0] - 150.0).abs() < 0.1);
    assert_eq!(off(&read(include_bytes!("fixtures/interlaced.png")).pixels, want), (0.0, 0));
    let clear = read(include_bytes!("fixtures/rgba.png")).pixels;
    assert_eq!(off(&clear, want), (0.0, 0));
    assert_eq!([clear.at(0, 3)[3], clear.at(36, 3)[3], clear.at(-1, 3)[3]], [0, 255, 255]);
    let deep = read(include_bytes!("fixtures/deep.png")).pixels;
    assert_eq!(off(&deep, |x, _| [want(x, 0)[0]; 3]), (0.0, 0));
    let bits = read(include_bytes!("fixtures/bits.png")).pixels;
    assert_eq!((bits.at(0, 0), bits.at(36, 28)), ([0, 0, 0, 255], [255; 4]));
    let palette = read(include_bytes!("fixtures/palette.png")).pixels;
    assert!(palette.has_alpha() && off(&palette, want).0 < 30.0);
}

#[test]
fn damaged_files_are_refused_and_never_panic() {
    let files: [&[u8]; 6] = [
        include_bytes!("fixtures/base.jpg"),
        include_bytes!("fixtures/half.jpg"),
        include_bytes!("fixtures/restart.jpg"),
        include_bytes!("fixtures/rgb.png"),
        include_bytes!("fixtures/palette.png"),
        include_bytes!("fixtures/interlaced.png"),
    ];
    for (n, whole) in files.into_iter().enumerate() {
        for cut in 0..whole.len() - 12 {
            assert!(
                decode(&whole[..cut]).is_err() || (n < 3 && cut + 3 > whole.len()),
                "file {n} cut at {cut}"
            );
        }
        let mut seed = 7u32;
        for _ in 0..400 {
            let mut bad = whole.to_vec();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (seed >> 8) as usize % bad.len();
                bad[at] ^= (seed >> 3) as u8 | 1;
            }
            let _ = decode(&bad);
        }
    }
    assert!(decode(b"GIF89a").unwrap_err().contains("neither"));
    // A header that asks for a hundred million pixels takes no memory.
    let mut huge = include_bytes!("fixtures/base.jpg").to_vec();
    let frame = huge.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    huge[frame + 5..frame + 9].copy_from_slice(&[0x27, 0x10, 0x27, 0x10]);
    assert!(decode(&huge).unwrap_err().contains("10000 x 10000"));
}
