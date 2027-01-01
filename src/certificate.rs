//! Certificates, chain heads, the genesis digest, and their text form.

use core::fmt;
use core::str::FromStr;

use crate::config::Config;
use crate::digest::{Digest, Encoder, GENESIS_TAG, RECORD_TAG};

/// The digest every chain starts from. It commits to the configuration
/// (resource count, caps, floors, deadband), so a chain only verifies
/// against the configuration it was produced under.
pub fn genesis(config: &Config) -> Digest {
    let mut e = Encoder::new(GENESIS_TAG);
    e.u64(config.resources() as u64)
        .f64s(config.caps())
        .f64s(config.floors())
        .f64(config.deadband_frac());
    e.finish()
}

/// The certificate of one tick: everything the governor saw and did, and
/// the SHA-256 link to the previous certificate.
///
/// A certificate carries the demand as well as the allocation, so an
/// auditor holding the configuration can *replay* the governor's decision
/// and check it, not only check that the record is unaltered. See
/// [`crate::Verifier`].
///
/// `hash` is `SHA-256` over the canonical encoding of every other field
/// (see `SPEC.md`). Fields are public so the record can be stored and read
/// back in any format; [`Certificate::recompute_hash`] and the verifier
/// detect any change to them.
#[derive(Debug, Clone, PartialEq)]
pub struct Certificate {
    /// Tick number, starting at 1.
    pub tick: u64,
    /// Hash of the previous certificate, or the genesis digest at tick 1.
    pub prev: Digest,
    /// The demand presented this tick, one value per resource.
    pub demand: Vec<f64>,
    /// The allocation after this tick, one value per resource.
    pub allocation: Vec<f64>,
    /// For each resource, whether demand exceeded its cap this tick
    /// (a refusal).
    pub refused: Vec<bool>,
    /// Whether this tick reallocated (a deadband crossing).
    pub reallocated: bool,
    /// Running total of refusals up to and including this tick.
    pub refusals_total: u64,
    /// Running total of reallocations up to and including this tick.
    pub reallocations_total: u64,
    /// SHA-256 of the canonical encoding of the fields above.
    pub hash: Digest,
}

impl Certificate {
    /// Recompute the hash from the other fields. Equals `self.hash` exactly
    /// when the record is intact.
    pub fn recompute_hash(&self) -> Digest {
        let n = self.demand.len();
        let mut e = Encoder::new(RECORD_TAG);
        e.bytes(&self.prev.0)
            .u64(self.tick)
            .u64(n as u64)
            .u64(self.allocation.len() as u64)
            .u64(self.refused.len() as u64)
            .f64s(&self.demand)
            .f64s(&self.allocation);
        for &r in &self.refused {
            e.bytes(&[u8::from(r)]);
        }
        e.bytes(&[u8::from(self.reallocated)])
            .u64(self.refusals_total)
            .u64(self.reallocations_total);
        e.finish()
    }

    /// Is the stored hash the hash of the stored fields?
    pub fn is_intact(&self) -> bool {
        self.recompute_hash() == self.hash
    }

    /// This certificate's hash as 64 lowercase hex characters (0.2.0 name).
    pub fn hash_hex(&self) -> String {
        self.hash.to_string()
    }

    /// The previous certificate's hash (or the genesis digest) as 64
    /// lowercase hex characters (0.2.0 name).
    pub fn prev_hash_hex(&self) -> String {
        self.prev.to_string()
    }

    /// The chain head this certificate ends at.
    pub fn head(&self) -> ChainHead {
        ChainHead {
            tick: self.tick,
            hash: self.hash,
        }
    }

    /// Number of resources refused this tick.
    pub fn refused_count(&self) -> u64 {
        self.refused.iter().filter(|&&r| r).count() as u64
    }
}

/// A point on the chain: a tick number and the hash of its certificate.
///
/// This is what an operator *anchors*: writes somewhere the governor's
/// host cannot rewrite later (a signed log line, a ticket, a git commit,
/// a second machine). A chain verified against an anchored head cannot be
/// replaced by a different history without finding a SHA-256 collision.
/// The tick-0 head is the genesis digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChainHead {
    /// Tick of the certificate (0 for genesis).
    pub tick: u64,
    /// Its hash (the genesis digest for tick 0).
    pub hash: Digest,
}

impl fmt::Display for ChainHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.tick, self.hash)
    }
}

/// Why a line of the text format could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// What was wrong, in words.
    pub message: String,
}

impl ParseError {
    fn new(message: impl Into<String>) -> Self {
        ParseError {
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

impl FromStr for ChainHead {
    type Err = ParseError;

    /// Parses `TICK:HEX64`, the form [`ChainHead`] displays as.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (t, h) = s
            .trim()
            .split_once(':')
            .ok_or_else(|| ParseError::new("a chain head is TICK:HASH"))?;
        Ok(ChainHead {
            tick: t
                .parse()
                .map_err(|_| ParseError::new(format!("bad tick {t:?}")))?,
            hash: h
                .parse()
                .map_err(|_| ParseError::new(format!("bad hash {h:?}")))?,
        })
    }
}

// ---------------------------------------------------------------------------
// Text form. One record per line, `key=value` fields separated by single
// spaces, in a fixed order. Reals use Rust's shortest round-trip decimal
// form, so a parsed value has exactly the bits that were written; the hash
// covers the bits, so formatting can never change what is verified.

fn fmt_reals(f: &mut fmt::Formatter<'_>, vs: &[f64]) -> fmt::Result {
    for (i, v) in vs.iter().enumerate() {
        if i > 0 {
            f.write_str(",")?;
        }
        write!(f, "{v:?}")?;
    }
    Ok(())
}

fn parse_reals(s: &str) -> Result<Vec<f64>, ParseError> {
    if s.is_empty() {
        return Ok(Vec::new());
    }
    s.split(',')
        .map(|t| {
            t.parse::<f64>()
                .map_err(|_| ParseError::new(format!("bad number {t:?}")))
        })
        .collect()
}

fn parse_u64(s: &str) -> Result<u64, ParseError> {
    s.parse()
        .map_err(|_| ParseError::new(format!("bad integer {s:?}")))
}

fn parse_flag(s: &str) -> Result<bool, ParseError> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(ParseError::new(format!("bad flag {s:?}"))),
    }
}

/// Split a line into its `key=value` fields, requiring exactly `keys` in
/// that order.
fn fields<'a, const N: usize>(line: &'a str, keys: [&str; N]) -> Result<[&'a str; N], ParseError> {
    let mut out = [""; N];
    let mut parts = line.split(' ');
    for (slot, key) in out.iter_mut().zip(keys) {
        let part = parts
            .next()
            .ok_or_else(|| ParseError::new(format!("missing field {key}")))?;
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| ParseError::new(format!("field {part:?} has no '='")))?;
        if k != key {
            return Err(ParseError::new(format!("expected field {key}, found {k}")));
        }
        *slot = v;
    }
    if let Some(extra) = parts.next() {
        return Err(ParseError::new(format!(
            "unexpected trailing field {extra:?}"
        )));
    }
    Ok(out)
}

const CERT_KEYS: [&str; 9] = ["t", "prev", "d", "a", "r", "R", "nr", "nR", "h"];
const CONFIG_KEYS: [&str; 4] = ["config", "caps", "floors", "deadband"];

impl fmt::Display for Certificate {
    /// `t=1 prev=… d=2.0,3.0 a=1.0,3.0 r=10 R=1 nr=1 nR=1 h=…`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "t={} prev={} d=", self.tick, self.prev)?;
        fmt_reals(f, &self.demand)?;
        f.write_str(" a=")?;
        fmt_reals(f, &self.allocation)?;
        f.write_str(" r=")?;
        for &r in &self.refused {
            f.write_str(if r { "1" } else { "0" })?;
        }
        write!(
            f,
            " R={} nr={} nR={} h={}",
            u8::from(self.reallocated),
            self.refusals_total,
            self.reallocations_total,
            self.hash
        )
    }
}

impl FromStr for Certificate {
    type Err = ParseError;

    fn from_str(line: &str) -> Result<Self, Self::Err> {
        let [t, prev, d, a, r, re, nr, nre, h] = fields(line, CERT_KEYS)?;
        let refused = r
            .bytes()
            .map(|c| match c {
                b'0' => Ok(false),
                b'1' => Ok(true),
                _ => Err(ParseError::new(format!("bad refusal flags {r:?}"))),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Certificate {
            tick: parse_u64(t)?,
            prev: prev
                .parse()
                .map_err(|_| ParseError::new(format!("bad prev hash {prev:?}")))?,
            demand: parse_reals(d)?,
            allocation: parse_reals(a)?,
            refused,
            reallocated: parse_flag(re)?,
            refusals_total: parse_u64(nr)?,
            reallocations_total: parse_u64(nre)?,
            hash: h
                .parse()
                .map_err(|_| ParseError::new(format!("bad hash {h:?}")))?,
        })
    }
}

/// Text form of a configuration:
/// `config=3 caps=1.0,4.0 floors=0.0,0.5 deadband=0.1`.
/// The value of `config` is the chain format version.
pub fn config_to_line(config: &Config) -> String {
    struct Reals<'a>(&'a [f64]);
    impl fmt::Display for Reals<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            fmt_reals(f, self.0)
        }
    }
    format!(
        "config=3 caps={} floors={} deadband={:?}",
        Reals(config.caps()),
        Reals(config.floors()),
        config.deadband_frac()
    )
}

/// Read a configuration line written by [`config_to_line`]. The
/// configuration is validated as by [`Config::new`].
///
/// # Errors
/// A [`ParseError`] for a malformed line, an unknown format version or an
/// invalid configuration.
pub fn config_from_line(line: &str) -> Result<Config, ParseError> {
    let [version, caps, floors, deadband] = fields(line, CONFIG_KEYS)?;
    if version != "3" {
        return Err(ParseError::new(format!(
            "unsupported chain format version {version:?} (this crate reads 3)"
        )));
    }
    let deadband = deadband
        .parse::<f64>()
        .map_err(|_| ParseError::new(format!("bad deadband {deadband:?}")))?;
    Config::new(parse_reals(caps)?, parse_reals(floors)?, deadband)
        .map_err(|e| ParseError::new(format!("invalid configuration: {e}")))
}
