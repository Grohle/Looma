//! Base64 (RFC 4648), written from scratch: glTF models carry their buffers as `data:` URIs.
//!
//! Writing uses the standard alphabet with padding. Reading is forgiving about what differs from
//! one writer to the next (the URL-safe alphabet, missing padding, line breaks) and strict about
//! everything else, because the text comes from files that are not trusted.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[derive(Clone, Debug, PartialEq)]
pub enum Base64Error {
    /// A character that belongs to neither alphabet, with its byte offset in the text.
    BadCharacter { offset: usize, found: char },
    /// Padding (`=`) of the wrong length, or followed by more data; the offset is of the first `=`.
    BadPadding { offset: usize },
    /// The text stops one character into a group of four: six bits do not make a byte.
    Truncated,
}

impl std::fmt::Display for Base64Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Base64Error::BadCharacter { offset, found } => {
                write!(f, "the character {found:?} at offset {offset} is not base64")
            }
            Base64Error::BadPadding { offset } => {
                write!(f, "the padding that starts at offset {offset} is misplaced or of the wrong length")
            }
            Base64Error::Truncated => write!(f, "the base64 text is cut short"),
        }
    }
}

impl std::error::Error for Base64Error {}

/// Standard alphabet, padded with `=` to a multiple of four characters.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let second = chunk.get(1).copied();
        let third = chunk.get(2).copied();
        let group =
            ((chunk[0] as u32) << 16) | ((second.unwrap_or(0) as u32) << 8) | third.unwrap_or(0) as u32;
        let letter = |shift: u32| ALPHABET[((group >> shift) & 63) as usize] as char;
        out.push(letter(18));
        out.push(letter(12));
        out.push(if second.is_some() { letter(6) } else { '=' });
        out.push(if third.is_some() { letter(0) } else { '=' });
    }
    out
}

/// The six bits a character stands for, in the standard or the URL-safe alphabet.
fn value(b: u8) -> Option<u32> {
    Some(match b {
        b'A'..=b'Z' => (b - b'A') as u32,
        b'a'..=b'z' => (b - b'a') as u32 + 26,
        b'0'..=b'9' => (b - b'0') as u32 + 52,
        b'+' | b'-' => 62,
        b'/' | b'_' => 63,
        _ => return None,
    })
}

/// Reads standard or URL-safe base64, with or without padding. ASCII whitespace is skipped
/// wherever it appears (long values are often wrapped); anything else is refused.
pub fn decode(text: &str) -> Result<Vec<u8>, Base64Error> {
    // Never more than three bytes for four characters, so the input bounds the allocation.
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let mut group = 0u32;
    let mut filled = 0u32;
    let mut padding = 0u32;
    let mut first_padding = 0usize;
    for (offset, &b) in text.as_bytes().iter().enumerate() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            if padding == 0 {
                first_padding = offset;
            }
            padding += 1;
            continue;
        }
        let Some(bits) = value(b) else {
            // Every byte before this one was ASCII, so `offset` is on a character boundary.
            let found = text[offset..].chars().next().unwrap_or(char::REPLACEMENT_CHARACTER);
            return Err(Base64Error::BadCharacter { offset, found });
        };
        if padding > 0 {
            return Err(Base64Error::BadPadding { offset: first_padding });
        }
        group = (group << 6) | bits;
        filled += 1;
        if filled == 4 {
            out.extend_from_slice(&group.to_be_bytes()[1..]);
            group = 0;
            filled = 0;
        }
    }
    // A last group of two or three characters carries one or two bytes. Its unused low bits are
    // not required to be zero: some writers leave noise there and the bytes are unambiguous.
    match filled {
        0 => {}
        1 => return Err(Base64Error::Truncated),
        2 => out.push((group >> 4) as u8),
        _ => out.extend_from_slice(&[(group >> 10) as u8, (group >> 2) as u8]),
    }
    // Padding is optional, but when it is there it must complete the last group exactly.
    if padding > 0 && (filled == 0 || filled + padding != 4) {
        return Err(Base64Error::BadPadding { offset: first_padding });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_4648_vectors() {
        let vectors = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, coded) in vectors {
            assert_eq!(encode(plain.as_bytes()), coded);
            assert_eq!(decode(coded).unwrap(), plain.as_bytes());
            assert_eq!(decode(coded.trim_end_matches('=')).unwrap(), plain.as_bytes(), "unpadded {coded}");
        }
    }

    #[test]
    fn every_length_round_trips() {
        // A small generator instead of a fixed pattern: every byte value turns up, at every
        // position of a group of three.
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        };
        for len in 0..=300usize {
            let data: Vec<u8> = (0..len).map(|_| next()).collect();
            let text = encode(&data);
            assert_eq!(text.len(), len.div_ceil(3) * 4);
            assert_eq!(decode(&text).unwrap(), data, "length {len}");
        }
    }

    #[test]
    fn both_alphabets_and_whitespace_are_read() {
        assert_eq!(encode(&[0xfb, 0xff, 0xbe]), "+/++");
        assert_eq!(decode("+/++").unwrap(), [0xfb, 0xff, 0xbe]);
        assert_eq!(decode("-_--").unwrap(), [0xfb, 0xff, 0xbe]);
        assert_eq!(decode("-_8").unwrap(), [0xfb, 0xff]);
        assert_eq!(decode(" Zm9v\r\n\tYmFy \n").unwrap(), b"foobar");
        assert_eq!(decode("Z g = =").unwrap(), b"f");
    }

    #[test]
    fn bad_characters_are_refused_with_their_offset() {
        assert_eq!(decode("Zm9v!mFy"), Err(Base64Error::BadCharacter { offset: 4, found: '!' }));
        assert_eq!(decode("Zm\n9vYé"), Err(Base64Error::BadCharacter { offset: 6, found: 'é' }));
        assert_eq!(decode("\u{0}"), Err(Base64Error::BadCharacter { offset: 0, found: '\u{0}' }));
        let message = decode("Zm9v*").unwrap_err().to_string();
        assert!(message.contains("offset 4") && message.contains('*'), "{message}");
    }

    #[test]
    fn bad_padding_and_cut_text_are_refused() {
        assert_eq!(decode("Z"), Err(Base64Error::Truncated));
        assert_eq!(decode("Zm9vY"), Err(Base64Error::Truncated));
        assert_eq!(decode("Zg="), Err(Base64Error::BadPadding { offset: 2 }));
        assert_eq!(decode("Zg==="), Err(Base64Error::BadPadding { offset: 2 }));
        assert_eq!(decode("Zm8=="), Err(Base64Error::BadPadding { offset: 3 }));
        assert_eq!(decode("Zm9v="), Err(Base64Error::BadPadding { offset: 4 }));
        assert_eq!(decode("="), Err(Base64Error::BadPadding { offset: 0 }));
        // Two padded values glued together are not one value.
        assert_eq!(decode("Zg==Zg=="), Err(Base64Error::BadPadding { offset: 2 }));
    }
}
