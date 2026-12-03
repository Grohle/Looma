//! Random identifiers (the run's token, grant ids) and their comparison.
//!
//! The workspace allows no `unsafe` and no external crates, so the system's random generator is
//! reached the two ways `std` offers: the `/dev/urandom` file on Unix, and everywhere the keys
//! `std` draws from the system for its hash maps.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

/// 128 random bits as 32 hexadecimal digits.
pub fn random_hex() -> String {
    crate::encode::hex(&random_bytes())
}

fn random_bytes() -> [u8; 16] {
    #[cfg(unix)]
    if let Some(bytes) = from_urandom() {
        return bytes;
    }
    from_hash_keys()
}

#[cfg(unix)]
fn from_urandom() -> Option<[u8; 16]> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).ok()?;
    Some(bytes)
}

/// 128 bits out of the keys of `std`'s hash maps.
///
/// A `RandomState` holds a 128-bit SipHash key that `std` takes from the system's generator
/// (`ProcessPrng` on Windows) the first time a thread asks for one; later ones in the same thread
/// are that key plus a counter. So each 64-bit half comes from a thread of its own: two fresh
/// keys, and the output of a keyed hash that nobody else ever sees says nothing about either.
fn from_hash_keys() -> [u8; 16] {
    let half = |label: u8| -> u64 {
        let fresh = move || {
            let mut hasher = RandomState::new().build_hasher();
            hasher.write(b"looma");
            hasher.write_u8(label);
            hasher.finish()
        };
        // Should a thread not start, this thread's key still serves: it is random too, only
        // shared between the two halves.
        std::thread::Builder::new().spawn(fresh).ok().and_then(|t| t.join().ok()).unwrap_or_else(fresh)
    };
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&half(1).to_le_bytes());
    bytes[8..].copy_from_slice(&half(2).to_le_bytes());
    bytes
}

/// Compares two secrets in time that depends on their lengths only, never on where they differ,
/// so answering a wrong token tells nothing about the right one.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    // The length of a token is public (it is fixed), so it may decide early.
    if a.len() != b.len() {
        return false;
    }
    let mut difference = 0u8;
    for (x, y) in a.iter().zip(b) {
        difference |= x ^ y;
    }
    // `black_box` keeps the optimiser from turning the loop back into an early exit.
    std::hint::black_box(difference) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_token(text: &str) -> bool {
        text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    #[test]
    fn a_token_is_32_lower_case_hex_digits() {
        assert!(is_token(&random_hex()), "{}", random_hex());
    }

    #[test]
    fn tokens_do_not_repeat() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            assert!(seen.insert(random_hex()));
        }
    }

    #[test]
    fn the_hash_key_source_gives_different_bytes_each_time() {
        // This is the only source on Windows and the fallback elsewhere, so it is tested on its
        // own: each call must draw fresh keys, and the two halves must not be one value twice.
        let mut seen = std::collections::HashSet::new();
        for _ in 0..50 {
            let bytes = from_hash_keys();
            assert_ne!(bytes[..8], bytes[8..]);
            assert!(seen.insert(bytes));
        }
    }

    #[test]
    fn comparison_accepts_only_the_same_text() {
        let token = "0123456789abcdef0123456789abcdef";
        assert!(same(token, token));
        assert!(same("", ""));
        // A difference at any place is seen, the first and the last included.
        for i in 0..token.len() {
            let mut other = token.as_bytes().to_vec();
            other[i] ^= 1;
            assert!(!same(token, std::str::from_utf8(&other).unwrap()), "place {i}");
        }
        // A prefix, an extension and the empty text are not the token.
        assert!(!same(token, &token[..31]));
        assert!(!same(token, &format!("{token}0")));
        assert!(!same(token, ""));
        assert!(!same("", token));
    }
}
