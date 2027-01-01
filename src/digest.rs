//! SHA-256 digests and the canonical byte encoding of the chain.
//!
//! Every hashed message starts with a domain tag that names the crate, the
//! chain version and the kind of message, so a genesis digest can never be
//! confused with a record digest, nor a v3 chain with another format.
//! Integers are little-endian `u64`; reals are the IEEE-754 bit pattern of
//! the `f64` as a little-endian `u64`. `SPEC.md` states the layout byte by
//! byte for independent verifiers.

use core::fmt;
use core::str::FromStr;

use sha2::{Digest as _, Sha256};

/// Domain tag of the genesis message (includes the trailing NUL).
pub(crate) const GENESIS_TAG: &[u8] = b"constraint-governor/v3/genesis\0";
/// Domain tag of a record message (includes the trailing NUL).
pub(crate) const RECORD_TAG: &[u8] = b"constraint-governor/v3/record\0";

/// A SHA-256 digest: a genesis digest, or the hash of one certificate.
///
/// Displays as 64 lowercase hex characters and parses from the same
/// (upper- or lowercase).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Digest(pub [u8; 32]);

impl Digest {
    /// The raw 32 bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Digest({self})")
    }
}

/// The text was not 64 hex characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigestParseError;

impl fmt::Display for DigestParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a digest is exactly 64 hex characters")
    }
}

impl std::error::Error for DigestParseError {}

impl FromStr for Digest {
    type Err = DigestParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.as_bytes();
        if s.len() != 64 {
            return Err(DigestParseError);
        }
        let mut out = [0u8; 32];
        for (i, pair) in s.chunks_exact(2).enumerate() {
            let hi = hex_val(pair[0]).ok_or(DigestParseError)?;
            let lo = hex_val(pair[1]).ok_or(DigestParseError)?;
            out[i] = (hi << 4) | lo;
        }
        Ok(Digest(out))
    }
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Incremental writer of the canonical encoding.
pub(crate) struct Encoder(Sha256);

impl Encoder {
    pub(crate) fn new(tag: &[u8]) -> Self {
        let mut h = Sha256::new();
        h.update(tag);
        Encoder(h)
    }

    pub(crate) fn u64(&mut self, v: u64) -> &mut Self {
        self.0.update(v.to_le_bytes());
        self
    }

    pub(crate) fn f64(&mut self, v: f64) -> &mut Self {
        self.u64(v.to_bits())
    }

    pub(crate) fn f64s(&mut self, vs: &[f64]) -> &mut Self {
        for &v in vs {
            self.f64(v);
        }
        self
    }

    pub(crate) fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.0.update(b);
        self
    }

    pub(crate) fn finish(self) -> Digest {
        Digest(self.0.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_answer() {
        // FIPS 180-2 example: SHA-256("abc").
        let d = Encoder::new(b"abc").finish();
        assert_eq!(
            d.to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn hex_round_trip_and_rejects() {
        let d = Encoder::new(b"x").finish();
        assert_eq!(d.to_string().parse::<Digest>(), Ok(d));
        assert_eq!(d.to_string().to_uppercase().parse::<Digest>(), Ok(d));
        assert!("00".parse::<Digest>().is_err());
        assert!("g".repeat(64).parse::<Digest>().is_err());
        assert!("é".repeat(32).parse::<Digest>().is_err());
    }
}
