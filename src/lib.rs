//! Constraint-aware always-on governor for scarce fleet resources
//! (publish slots, GPU slices, download bandwidth).
//!
//! Feasible set in the construction: allocation never exceeds cap, never
//! drops below floor. Reallocation is snap-timed — it happens only when
//! demand crosses a deadband boundary, not every tick. Refusals (demand
//! above cap) are counted, never silent.
//!
//! # Certificates (0.2.0 — the claim debt, paid)
//!
//! Every tick returns a [`Certificate`] carrying the allocation itself,
//! the refusal/reallocation counters, and a **SHA-256 hash chain**
//! (`prev_hash` → `hash`). An auditor who recorded the chain head at
//! issue time (the *anchor*) can verify any past certificate — or the
//! whole history — **offline**, with [`verify_certificate_chain`],
//! long after the governor has moved on or exited. This replaces
//! 0.1.0's FNV-1a chain (not collision-resistant) whose `verify()`
//! could only compare against the live governor's current head.
//!
//! An unanchored chain proves only internal consistency — anyone can
//! forge a self-consistent chain from scratch. The anchor is what
//! binds a chain to *this* governor's history: obtain it out-of-band
//! (log it, sign it, publish it) at the moment you may later audit.
//!
//! Measured on Oracle aarch64 (2026-12-27, 0.1.0, 100k ticks, 3
//! resources, 12 bursty lanes): unconstrained greedy violated caps on
//! 93,998 of 300k resource-ticks; this governor 0, at 0.02% utility
//! cost (deadband 0.1x cap). Deadband 0.5x cap halves reallocations
//! at 3.7% utility cost; 1.0x cap cuts reallocations 5x at 5.9%.
//! (Historical figures; see `docs/CLAIM-AUDIT.md` for what 0.2.0
//! re-tests and what it does not re-claim.)
//!
//! # Example
//! ```
//! use constraint_governor::Governor;
//! let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
//! let cert = g.tick(&[2.0, 3.0]); // demand above cap on resource 0
//! assert_eq!(g.allocation(), &[1.0, 3.0]);
//! assert_eq!(g.refusals(), 1);
//! assert!(g.verify(&cert));
//! ```
//!
//! Offline audit of that same certificate, after the governor is gone:
//! ```
//! use constraint_governor::{Governor, verify_certificate_chain};
//! let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
//! let certs = vec![g.tick(&[2.0, 3.0]), g.tick(&[1.0, 1.0])];
//! let anchor = g.head();           // record this out-of-band
//! drop(g);                          // the governor no longer exists
//! assert!(verify_certificate_chain(&certs, &anchor));
//! ```
#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};

/// Undeclared Failure Counter prototype (carried unchanged from the
/// repo's 0.1.0-era main branch; not part of the published 0.1.0
/// crate's claims — see `docs/CLAIM-AUDIT.md`).
pub mod ufc;

/// Domain separator for certificate hashes (versioned on purpose).
const CERT_DOMAIN: &[u8] = b"constraint-governor-cert-v2";
/// `prev_hash` of the first certificate.
pub const GENESIS_HASH: [u8; 32] = [0u8; 32];

fn compute_hash(
    tick: u64,
    prev_hash: &[u8; 32],
    allocation: &[f64],
    refusals: u64,
    reallocations: u64,
) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(CERT_DOMAIN);
    h.update(tick.to_le_bytes());
    h.update(prev_hash);
    h.update((allocation.len() as u64).to_le_bytes());
    for v in allocation {
        h.update(v.to_bits().to_le_bytes());
    }
    h.update(refusals.to_le_bytes());
    h.update(reallocations.to_le_bytes());
    h.finalize().into()
}

fn to_hex(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// One tick's allocation, hash-chained to its predecessor.
///
/// Self-contained: everything needed to recompute `hash` is in this
/// struct, which is exactly what 0.1.0's `{tick, hash: u64}` lacked.
#[derive(Debug, Clone, PartialEq)]
pub struct Certificate {
    pub tick: u64,
    pub allocation: Vec<f64>,
    pub refusals: u64,
    pub reallocations: u64,
    pub prev_hash: [u8; 32],
    pub hash: [u8; 32],
}

impl Certificate {
    /// Recompute this certificate's hash from its own fields.
    pub fn recomputed_hash(&self) -> [u8; 32] {
        compute_hash(self.tick, &self.prev_hash, &self.allocation, self.refusals, self.reallocations)
    }
    /// This certificate's own fields are internally consistent.
    pub fn is_internally_consistent(&self) -> bool {
        self.recomputed_hash() == self.hash
    }
    pub fn hash_hex(&self) -> String {
        to_hex(&self.hash)
    }
    pub fn prev_hash_hex(&self) -> String {
        to_hex(&self.prev_hash)
    }
    /// Verify `chain` (which must end at or before this certificate)
    /// offline against `anchored_head`. Convenience wrapper over
    /// [`verify_certificate_chain`].
    pub fn verify_against_anchor(&self, chain: &[Certificate], anchored_head: &[u8; 32]) -> bool {
        verify_certificate_chain(chain, anchored_head)
    }
    /// Verify a whole chain offline against its anchored head.
    pub fn verify_chain(chain: &[Certificate], anchored_head: &[u8; 32]) -> bool {
        verify_certificate_chain(chain, anchored_head)
    }
}

/// Offline verification: `certs` is a complete chain from genesis
/// (tick 1, `prev_hash == GENESIS_HASH`), each hash recomputes from
/// its own fields and links to its predecessor, ticks are sequential,
/// and the final hash equals `anchored_head` — the head recorded
/// out-of-band when the certificates were issued.
///
/// No governor is involved. Returns `false` for an empty chain, any
/// forged allocation, any reordering, any truncation or extension
/// relative to the anchor, and any wrong anchor.
pub fn verify_certificate_chain(certs: &[Certificate], anchored_head: &[u8; 32]) -> bool {
    if certs.is_empty() {
        return false;
    }
    let mut prev = GENESIS_HASH;
    for (i, c) in certs.iter().enumerate() {
        if c.tick != (i as u64) + 1 || c.prev_hash != prev || !c.is_internally_consistent() {
            return false;
        }
        prev = c.hash;
    }
    prev == *anchored_head
}

#[derive(Debug, Clone)]
pub struct Governor {
    caps: Vec<f64>,
    floors: Vec<f64>,
    deadband_frac: f64,
    alloc: Vec<f64>,
    refusals: u64,
    reallocations: u64,
    tick_count: u64,
    chain: [u8; 32],
}

impl Governor {
    /// `deadband_frac`: reallocate only when some demand moved more than
    /// this fraction of its cap since the current allocation (snap timing).
    pub fn new(caps: Vec<f64>, floors: Vec<f64>, deadband_frac: f64) -> Self {
        let alloc = floors.clone();
        Governor {
            caps,
            floors,
            deadband_frac,
            alloc,
            refusals: 0,
            reallocations: 0,
            tick_count: 0,
            chain: GENESIS_HASH,
        }
    }
    /// One tick of demand. Returns a certificate for the resulting allocation.
    pub fn tick(&mut self, demand: &[f64]) -> Certificate {
        self.tick_count += 1;
        let crossed = demand.iter().enumerate().any(|(r, d)| {
            (d.max(self.floors[r]) - self.alloc[r]).abs() > self.deadband_frac * self.caps[r]
        });
        if crossed {
            self.reallocations += 1;
            for (r, d) in demand.iter().enumerate().take(self.caps.len()) {
                let want = d.max(self.floors[r]);
                if want > self.caps[r] {
                    self.refusals += 1;
                }
                self.alloc[r] = want.min(self.caps[r]); // feasible by construction
            }
        }
        let prev_hash = self.chain;
        self.chain = compute_hash(
            self.tick_count,
            &prev_hash,
            &self.alloc,
            self.refusals,
            self.reallocations,
        );
        Certificate {
            tick: self.tick_count,
            allocation: self.alloc.clone(),
            refusals: self.refusals,
            reallocations: self.reallocations,
            prev_hash,
            hash: self.chain,
        }
    }
    pub fn allocation(&self) -> &[f64] {
        &self.alloc
    }
    pub fn refusals(&self) -> u64 {
        self.refusals
    }
    pub fn reallocations(&self) -> u64 {
        self.reallocations
    }
    /// Current chain head — record this out-of-band as the audit anchor.
    pub fn head(&self) -> [u8; 32] {
        self.chain
    }
    pub fn head_hex(&self) -> String {
        to_hex(&self.chain)
    }
    /// Live check only: is `cert` the current head? For auditing a
    /// *past* certificate, use [`verify_certificate_chain`] with the
    /// head that was anchored when that certificate was current.
    pub fn verify(&self, cert: &Certificate) -> bool {
        cert.tick == self.tick_count && cert.hash == self.chain && cert.is_internally_consistent()
    }
    /// Worst cap/floor violation in the current allocation; 0.0 by construction.
    pub fn max_constraint_error(&self) -> f64 {
        self.alloc
            .iter()
            .enumerate()
            .map(|(r, a)| (a - self.caps[r]).max(self.floors[r] - a).max(0.0))
            .fold(0.0, f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Rng(u64);
    impl Rng {
        fn f(&mut self) -> f64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            (x >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    #[test]
    fn never_violates_under_bursty_demand() {
        let mut rng = Rng(42);
        let mut g = Governor::new(vec![1.0, 4.0, 21.0], vec![0.0, 0.5, 1.0], 0.1);
        let mut certs = Vec::new();
        for _ in 0..100_000 {
            let demand: Vec<f64> = (0..3).map(|r| rng.f() * [1.0, 4.0, 21.0][r] * 2.0).collect();
            certs.push(g.tick(&demand));
            assert_eq!(g.max_constraint_error(), 0.0);
        }
        assert!(g.refusals() > 0);
        assert!(verify_certificate_chain(&certs, &g.head()));
    }
    #[test]
    fn snap_deadband_suppresses_reallocation() {
        let mut g = Governor::new(vec![10.0], vec![0.0], 0.5);
        g.tick(&[10.0]);
        let before = g.reallocations();
        for _ in 0..100 {
            g.tick(&[9.0]);
        }
        assert_eq!(g.reallocations(), before);
        g.tick(&[4.0]);
        assert_eq!(g.reallocations(), before + 1);
        assert_eq!(g.allocation(), &[4.0]);
    }
}
