//! Small text encodings the shell needs: hexadecimal for tokens, percent-decoding for request
//! paths, and base64 over UTF-16 for talking to PowerShell.

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Lower-case hexadecimal, two digits per byte.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
}

/// Standard base64 with padding.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(BASE64[(n >> 18) as usize & 63] as char);
        out.push(BASE64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { BASE64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { BASE64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Reads standard base64. Padding is required where the length calls for it; anything else
/// (white space, a stray character, bits left over) is refused rather than guessed at.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let groups = bytes.len() / 4;
    for (g, chunk) in bytes.chunks(4).enumerate() {
        let padding = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        // Padding only closes the last group, and never takes more than two places.
        if padding > 2 || (padding > 0 && g + 1 != groups) {
            return None;
        }
        let mut n = 0u32;
        for &c in &chunk[..4 - padding] {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            n = (n << 6) | u32::from(v);
        }
        n <<= 6 * padding as u32;
        // The bits a padded group does not use must be zero, or two texts would read the same.
        if (padding == 1 && n & 0xff != 0) || (padding == 2 && n & 0xffff != 0) {
            return None;
        }
        out.push((n >> 16) as u8);
        if padding < 2 {
            out.push((n >> 8) as u8);
        }
        if padding < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// The text as UTF-16, little end first: what `powershell -EncodedCommand` expects under its
/// base64.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn utf16le(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Undoes the `%XX` escapes of a request path. `None` for a broken escape or for bytes that do
/// not form UTF-8.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let high = hex_value(*bytes.get(i + 1)?)?;
            let low = hex_value(*bytes.get(i + 2)?)?;
            out.push(high << 4 | low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_lower_case_and_two_digits_per_byte() {
        assert_eq!(hex(&[]), "");
        assert_eq!(hex(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
    }

    #[test]
    fn base64_matches_the_rfc_vectors() {
        // RFC 4648, section 10.
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), coded);
            assert_eq!(base64_decode(coded).as_deref(), Some(plain.as_bytes()));
        }
    }

    #[test]
    fn base64_round_trips_every_byte_and_every_length() {
        let all: Vec<u8> = (0..=255u8).collect();
        for len in 0..all.len() {
            let coded = base64_encode(&all[..len]);
            assert_eq!(base64_decode(&coded).as_deref(), Some(&all[..len]), "length {len}");
        }
        assert_eq!(base64_encode(&[0xfb, 0xff, 0xbf]), "+/+/");
    }

    #[test]
    fn base64_refuses_what_is_not_base64() {
        for bad in ["Zg", "Zg=", "Z===", "====", "Zm9v\n", "Zm 9", "Zm9*", "Zg==Zm9v", "=m9v", "Z=9v"] {
            assert_eq!(base64_decode(bad), None, "{bad:?}");
        }
        // Left-over bits: "Zh==" would read as "f" too if they were ignored.
        assert_eq!(base64_decode("Zh=="), None);
        assert_eq!(base64_decode("Zm9="), None);
    }

    #[test]
    fn utf16le_puts_the_low_byte_first_and_splits_astral_characters() {
        assert_eq!(utf16le("A"), [0x41, 0x00]);
        assert_eq!(utf16le("ñ"), [0xf1, 0x00]);
        // U+1F9F5 (a spool of thread) is the surrogate pair D83E DDF5.
        assert_eq!(utf16le("\u{1f9f5}"), [0x3e, 0xd8, 0xf5, 0xdd]);
        // What PowerShell documents for `-EncodedCommand`.
        assert_eq!(base64_encode(&utf16le("dir")), "ZABpAHIA");
    }

    #[test]
    fn percent_decoding_reads_escapes_and_refuses_broken_ones() {
        assert_eq!(percent_decode("/assets/app.js").as_deref(), Some("/assets/app.js"));
        assert_eq!(percent_decode("/a%20b%2Fc").as_deref(), Some("/a b/c"));
        assert_eq!(percent_decode("/%C3%B1").as_deref(), Some("/ñ"));
        assert_eq!(percent_decode("/%c3%b1").as_deref(), Some("/ñ"));
        for bad in ["/%", "/%2", "/%zz", "/%2g", "/%ff", "/%C3"] {
            assert_eq!(percent_decode(bad), None, "{bad:?}");
        }
    }
}
