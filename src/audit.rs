//! Offline verification of a certificate chain.

use core::fmt;

use crate::certificate::{genesis, Certificate, ChainHead};
use crate::config::Config;
use crate::digest::Digest;
use crate::governor::check_demand;
use crate::rule::decide;

/// What was wrong with the certificate at [`AuditError::index`].
#[derive(Debug, Clone, PartialEq)]
pub enum AuditErrorKind {
    /// The record does not have one value per resource in every field.
    WrongResourceCount,
    /// The stored hash is not the hash of the stored fields: the record
    /// was altered after it was written.
    HashMismatch {
        /// The hash recomputed from the fields.
        computed: Digest,
    },
    /// The tick is not the one that follows the previous certificate
    /// (a record is missing, repeated or out of order).
    TickOutOfSequence {
        /// The tick that should come next.
        expected: u64,
    },
    /// `prev` is not the hash of the previous certificate (or the genesis
    /// digest at the start).
    BrokenLink {
        /// The hash `prev` should equal.
        expected: Digest,
    },
    /// The demand recorded is not a valid demand (non-finite value).
    InvalidDemand,
    /// An allocation lies outside `[floor, cap]`.
    ConstraintViolated {
        /// Resource index.
        resource: usize,
    },
    /// Replaying the governor's rule on the recorded demand does not give
    /// the recorded allocation, flags or totals.
    ReplayMismatch {
        /// Which field differs: `allocation`, `refused`, `reallocated`,
        /// `refusals_total` or `reallocations_total`.
        field: &'static str,
    },
    /// The chain is intact but does not end at the anchored head: it was
    /// truncated, extended, or replaced by a different history.
    AnchorMismatch {
        /// The head the chain actually ends at.
        found: ChainHead,
    },
}

/// A failed audit: the first certificate that does not verify.
///
/// `index` is the 0-based position in the sequence given to the
/// verifier (for [`AuditErrorKind::AnchorMismatch`], the number of
/// certificates checked). `tick` is the tick the certificate claims.
#[derive(Debug, Clone, PartialEq)]
pub struct AuditError {
    /// Position of the failing certificate in the input.
    pub index: usize,
    /// The tick that certificate claims (0 for an anchor mismatch on an
    /// empty chain).
    pub tick: u64,
    /// What was wrong.
    pub kind: AuditErrorKind,
}

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "certificate #{} (tick {}): ", self.index, self.tick)?;
        match &self.kind {
            AuditErrorKind::WrongResourceCount => {
                write!(f, "wrong number of values for this configuration")
            }
            AuditErrorKind::HashMismatch { computed } => {
                write!(f, "record altered: its fields hash to {computed}")
            }
            AuditErrorKind::TickOutOfSequence { expected } => {
                write!(
                    f,
                    "expected tick {expected}: a record is missing, repeated or out of order"
                )
            }
            AuditErrorKind::BrokenLink { expected } => {
                write!(f, "broken link: prev should be {expected}")
            }
            AuditErrorKind::InvalidDemand => write!(f, "recorded demand is not finite"),
            AuditErrorKind::ConstraintViolated { resource } => {
                write!(
                    f,
                    "allocation of resource {resource} is outside [floor, cap]"
                )
            }
            AuditErrorKind::ReplayMismatch { field } => {
                write!(
                    f,
                    "replaying the rule on the recorded demand gives a different {field}"
                )
            }
            AuditErrorKind::AnchorMismatch { found } => {
                write!(f, "chain ends at {found}, not at the anchored head")
            }
        }
    }
}

impl std::error::Error for AuditError {}

/// What a successful audit established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditReport {
    /// Certificates checked.
    pub certificates: usize,
    /// The head the chain ends at (equal to the anchor, if one was given).
    pub head: ChainHead,
    /// Total refusals at the head.
    pub refusals: u64,
    /// Total reallocations at the head.
    pub reallocations: u64,
}

/// Streaming auditor for a certificate chain.
///
/// For each certificate, in order, it checks that the record is intact
/// (SHA-256 of its fields), that it follows the previous one (tick and
/// `prev` link), that every allocation lies in `[floor, cap]`, and that
/// replaying the governor's rule on the recorded demand reproduces the
/// recorded allocation, refusal flags, reallocation flag and totals.
/// Finally [`Verifier::finish`] checks the chain ends at an anchored head.
///
/// The first failure is reported with the position of the failing
/// certificate; after a failure the verifier refuses further input.
/// Memory is O(resources); each certificate costs one SHA-256 over
/// `~16 × resources + 90` bytes.
///
/// ```
/// use constraint_governor::{Governor, Verifier};
///
/// let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
/// let log: Vec<_> = [[2.0, 3.0], [0.2, 3.1], [0.9, 1.0]]
///     .iter()
///     .map(|d| g.tick(d))
///     .collect();
/// let anchor = g.head(); // published somewhere the governor cannot rewrite
///
/// // Later, offline, with only the configuration, the log and the anchor:
/// let mut v = Verifier::new(g.config().clone());
/// for cert in &log {
///     v.push(cert)?;
/// }
/// let report = v.finish(&anchor)?;
/// assert_eq!(report.refusals, 1);
/// # Ok::<(), constraint_governor::AuditError>(())
/// ```
#[derive(Debug, Clone)]
pub struct Verifier {
    config: Config,
    alloc: Vec<f64>,
    head: ChainHead,
    refusals: u64,
    reallocations: u64,
    checked: usize,
    failed: Option<AuditError>,
}

impl Verifier {
    /// Audit a chain from its start (genesis, allocation at the floors).
    pub fn new(config: Config) -> Self {
        Verifier {
            alloc: config.floors().to_vec(),
            head: ChainHead {
                tick: 0,
                hash: genesis(&config),
            },
            config,
            refusals: 0,
            reallocations: 0,
            checked: 0,
            failed: None,
        }
    }

    /// Audit the continuation of a chain after `trusted`, a certificate
    /// already verified (for example in an earlier audit that ended at an
    /// anchor). Lets an auditor check a log in segments.
    ///
    /// # Errors
    /// If `trusted` does not fit `config` or is not intact (reported at
    /// index 0).
    pub fn resume(config: Config, trusted: &Certificate) -> Result<Self, AuditError> {
        let fail = |kind| AuditError {
            index: 0,
            tick: trusted.tick,
            kind,
        };
        if !fits(&config, trusted) {
            return Err(fail(AuditErrorKind::WrongResourceCount));
        }
        let computed = trusted.recompute_hash();
        if computed != trusted.hash {
            return Err(fail(AuditErrorKind::HashMismatch { computed }));
        }
        Ok(Verifier {
            alloc: trusted.allocation.clone(),
            head: trusted.head(),
            refusals: trusted.refusals_total,
            reallocations: trusted.reallocations_total,
            config,
            checked: 0,
            failed: None,
        })
    }

    /// Check the next certificate.
    ///
    /// # Errors
    /// The first failure, as an [`AuditError`]; the same error again for
    /// every later call.
    pub fn push(&mut self, cert: &Certificate) -> Result<(), AuditError> {
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }
        match self.check(cert) {
            Ok(()) => {
                self.checked += 1;
                Ok(())
            }
            Err(kind) => {
                let e = AuditError {
                    index: self.checked,
                    tick: cert.tick,
                    kind,
                };
                self.failed = Some(e.clone());
                Err(e)
            }
        }
    }

    fn check(&mut self, cert: &Certificate) -> Result<(), AuditErrorKind> {
        if !fits(&self.config, cert) {
            return Err(AuditErrorKind::WrongResourceCount);
        }
        let computed = cert.recompute_hash();
        if computed != cert.hash {
            return Err(AuditErrorKind::HashMismatch { computed });
        }
        let expected = self.head.tick + 1;
        if cert.tick != expected {
            return Err(AuditErrorKind::TickOutOfSequence { expected });
        }
        if cert.prev != self.head.hash {
            return Err(AuditErrorKind::BrokenLink {
                expected: self.head.hash,
            });
        }
        if check_demand(&self.config, &cert.demand).is_err() {
            return Err(AuditErrorKind::InvalidDemand);
        }
        let (caps, floors) = (self.config.caps(), self.config.floors());
        // `!(a >= f && a <= c)` also rejects NaN.
        if let Some(resource) = cert
            .allocation
            .iter()
            .enumerate()
            .position(|(r, &a)| !(a >= floors[r] && a <= caps[r]))
        {
            return Err(AuditErrorKind::ConstraintViolated { resource });
        }
        // Replay on a scratch copy; commit only if everything matches.
        let mut alloc = self.alloc.clone();
        let d = decide(&self.config, &mut alloc, &cert.demand);
        let refusals = self.refusals + d.refused.iter().filter(|&&r| r).count() as u64;
        let reallocations = self.reallocations + u64::from(d.reallocated);
        let same_bits = alloc
            .iter()
            .zip(&cert.allocation)
            .all(|(x, y)| x.to_bits() == y.to_bits());
        let mismatch = if !same_bits {
            Some("allocation")
        } else if d.refused != cert.refused {
            Some("refused")
        } else if d.reallocated != cert.reallocated {
            Some("reallocated")
        } else if refusals != cert.refusals_total {
            Some("refusals_total")
        } else if reallocations != cert.reallocations_total {
            Some("reallocations_total")
        } else {
            None
        };
        if let Some(field) = mismatch {
            return Err(AuditErrorKind::ReplayMismatch { field });
        }
        self.alloc = alloc;
        self.refusals = refusals;
        self.reallocations = reallocations;
        self.head = cert.head();
        Ok(())
    }

    /// The head of the chain verified so far.
    pub fn head(&self) -> ChainHead {
        self.head
    }

    /// Finish: the verified chain must end exactly at `anchor`.
    ///
    /// # Errors
    /// An earlier failure, or [`AuditErrorKind::AnchorMismatch`].
    pub fn finish(self, anchor: &ChainHead) -> Result<AuditReport, AuditError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        if self.head != *anchor {
            return Err(AuditError {
                index: self.checked,
                tick: self.head.tick,
                kind: AuditErrorKind::AnchorMismatch { found: self.head },
            });
        }
        Ok(self.report())
    }

    /// The report for what has been verified so far, without an anchor.
    /// Without an anchor, a verified chain shows only that it is
    /// *consistent*: someone who controls the log could have replaced it
    /// with a different consistent history. Prefer [`Verifier::finish`].
    pub fn report(&self) -> AuditReport {
        AuditReport {
            certificates: self.checked,
            head: self.head,
            refusals: self.refusals,
            reallocations: self.reallocations,
        }
    }
}

fn fits(config: &Config, cert: &Certificate) -> bool {
    let n = config.resources();
    cert.demand.len() == n && cert.allocation.len() == n && cert.refused.len() == n
}

/// Verify a whole chain from genesis against an anchored head.
///
/// # Errors
/// The first certificate that fails, or an anchor mismatch.
pub fn verify_chain<'a, I>(
    config: &Config,
    certs: I,
    anchor: &ChainHead,
) -> Result<AuditReport, AuditError>
where
    I: IntoIterator<Item = &'a Certificate>,
{
    let mut v = Verifier::new(config.clone());
    for c in certs {
        v.push(c)?;
    }
    v.finish(anchor)
}
