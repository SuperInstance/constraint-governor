//! Cap/floor-feasible governor for scarce resources (publish slots, GPU
//! slices, download bandwidth), with a certificate chain an auditor can
//! verify offline.
//!
//! * **Feasible by construction.** Every allocation lies in
//!   `[floor, cap]` for every resource at every tick.
//! * **Snap-timed reallocation.** The governor moves only when some
//!   resource's target leaves a deadband of `deadband_frac × cap` around
//!   its current allocation; then every resource moves to its target at
//!   once.
//! * **Counted refusals.** Every resource-tick whose demand exceeds the cap
//!   is counted and flagged in that tick's certificate, whether or not the
//!   tick reallocates.
//! * **Auditable certificates.** Each tick's certificate records the
//!   demand, the allocation, the refusal and reallocation flags and the
//!   running totals, chained with SHA-256 from a genesis digest that
//!   commits to the configuration. An auditor holding the configuration,
//!   the log and one *anchored* head (see [`ChainHead`]) checks, without
//!   the governor: that no record was altered, dropped, reordered or
//!   inserted; that every allocation is feasible; and that replaying the
//!   governor's rule on the recorded demand reproduces every allocation,
//!   flag and total. A one-bit change anywhere is reported at the record
//!   that carries it.
//!
//! # Example
//! ```
//! use constraint_governor::{verify_chain, Governor};
//!
//! let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
//! let cert = g.tick(&[2.0, 3.0]); // demand above cap on resource 0
//! assert_eq!(g.allocation(), &[1.0, 3.0]);
//! assert_eq!(g.refusals(), 1);
//! assert!(g.verify(&cert)); // live check of the current head
//!
//! // Offline: configuration + certificates + an anchored head.
//! let anchor = g.head();
//! let report = verify_chain(g.config(), [&cert], &anchor)?;
//! assert_eq!(report.certificates, 1);
//! # Ok::<(), constraint_governor::AuditError>(())
//! ```
//!
//! # What the certificate does not prove
//!
//! The chain proves the *history is the one that was anchored* and that the
//! governor's rule was followed on the recorded demand. It cannot prove the
//! recorded demand is what the lanes really asked for: a dishonest host
//! could feed the governor false demand. Anchor often (each anchor fixes
//! everything before it), and record demand where it originates if that
//! matters to you.
//!
//! The byte layout and the rule are specified in `SPEC.md` (chain format 3),
//! so a verifier can be written in another language without reading this
//! crate.
//!
//! # Coming from 0.2.0
//!
//! 0.2.0's chain committed to the allocation and the running totals but
//! not to the configuration or the demand, so an auditor could check that
//! a history was intact but not that the governor followed its rule. 0.3.0
//! records both and replays the rule. `verify_certificate_chain(&certs,
//! &head)` becomes [`verify_chain`]`(&config, &certs, &head)`, which returns
//! *where* a chain fails, not just `false`; `Governor::head()` returns a
//! [`ChainHead`] (`TICK:HASH`) instead of 32 bytes; the 0.2.0 counter fields
//! are [`Certificate::refusals_total`] and
//! [`Certificate::reallocations_total`]. See `CHANGELOG.md` for the full
//! table.
//!
//! # Undeclared Failure Counter
//!
//! [`ufc`] is a research prototype carried unchanged in behaviour from the
//! repository: detectors for undeclared-constraint failures, counted beside
//! the governor's refusals and never summed with them. It is not part of
//! the governor's contract.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod audit;
mod certificate;
mod config;
mod digest;
mod governor;
mod log;
mod rule;

/// Undeclared Failure Counter prototype (research; see the crate docs).
#[allow(missing_docs)]
pub mod ufc;

pub use audit::{verify_chain, AuditError, AuditErrorKind, AuditReport, Verifier};
pub use certificate::{
    config_from_line, config_to_line, genesis, Certificate, ChainHead, ParseError,
};
pub use config::{Config, ConfigError};
pub use digest::{Digest, DigestParseError};
pub use governor::{DemandError, Governor};
pub use log::{audit_log, log_header, parse_log, Log, LogError};

/// Compiles and runs every Rust code block in README.md as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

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
        let caps = [1.0, 4.0, 21.0];
        let mut g = Governor::new(caps.to_vec(), vec![0.0, 0.5, 1.0], 0.1);
        let mut v = Verifier::new(g.config().clone());
        for _ in 0..20_000 {
            let demand: Vec<f64> = (0..3).map(|r| rng.f() * caps[r] * 2.0).collect();
            let cert = g.tick(&demand);
            assert!(g.verify(&cert));
            assert_eq!(g.max_constraint_error(), 0.0);
            v.push(&cert).unwrap();
        }
        assert!(g.refusals() > 0);
        let report = v.finish(&g.head()).unwrap();
        assert_eq!(report.refusals, g.refusals());
        assert_eq!(report.reallocations, g.reallocations());
    }

    #[test]
    fn snap_deadband_suppresses_reallocation() {
        let mut g = Governor::new(vec![10.0], vec![0.0], 0.5);
        g.tick(&[10.0]);
        let before = g.reallocations();
        for _ in 0..100 {
            g.tick(&[9.0]); // inside deadband
        }
        assert_eq!(g.reallocations(), before);
        g.tick(&[4.0]); // crosses boundary
        assert_eq!(g.reallocations(), before + 1);
        assert_eq!(g.allocation(), &[4.0]);
    }

    #[test]
    fn refusals_counted_inside_the_deadband() {
        // 0.1.0 counted a refusal only on reallocating ticks, so demand
        // slightly above the cap was refused silently. Now every
        // resource-tick above cap is counted.
        let mut g = Governor::new(vec![1.0], vec![0.0], 0.1);
        g.tick(&[1.5]); // reallocates to the cap, refused
        let c = g.tick(&[1.05]); // inside the deadband, still refused
        assert!(!c.reallocated);
        assert_eq!(c.refused, vec![true]);
        assert_eq!(g.refusals(), 2);
    }

    #[test]
    fn demand_pinned_above_cap_does_not_reallocate() {
        // 0.1.0 compared raw demand with the allocation, so demand stuck at
        // 2x cap "reallocated" every tick without moving anything.
        let mut g = Governor::new(vec![1.0], vec![0.0], 0.1);
        for _ in 0..50 {
            g.tick(&[2.0]);
        }
        assert_eq!(g.reallocations(), 1);
        assert_eq!(g.refusals(), 50);
    }

    #[test]
    fn invalid_input_is_typed_and_leaves_state_alone() {
        assert_eq!(
            Governor::try_new(vec![1.0], vec![2.0], 0.1).unwrap_err(),
            ConfigError::InvalidFloor {
                resource: 0,
                value: 2.0
            }
        );
        assert!(Governor::try_new(vec![], vec![], 0.1).is_err());
        assert!(Governor::try_new(vec![1.0], vec![0.0, 0.0], 0.1).is_err());
        assert!(Governor::try_new(vec![f64::NAN], vec![0.0], 0.1).is_err());
        assert!(Governor::try_new(vec![1.0], vec![0.0], -0.1).is_err());
        // deadband 1x cap can never be crossed: the governor would freeze.
        assert_eq!(
            Governor::try_new(vec![1.0, 4.0], vec![0.0, 0.5], 1.0).unwrap_err(),
            ConfigError::DeadbandFreezes { value: 1.0 }
        );
        // One crossable resource is enough; pinned resources are fine.
        assert!(Governor::try_new(vec![1.0, 4.0], vec![0.0, 0.5], 0.9).is_ok());
        assert!(Governor::try_new(vec![2.0], vec![2.0], 5.0).is_ok());
        let mut g = Governor::new(vec![1.0, 2.0], vec![0.0, 0.0], 0.1);
        let head = g.head();
        assert!(g.try_tick(&[1.0]).is_err());
        assert!(g.try_tick(&[1.0, f64::NAN]).is_err());
        assert!(g.try_tick(&[f64::INFINITY, 1.0]).is_err());
        assert_eq!(g.head(), head);
        assert_eq!(g.ticks(), 0);
    }

    #[test]
    #[should_panic(expected = "invalid demand")]
    fn tick_panics_on_wrong_length() {
        Governor::new(vec![1.0], vec![0.0], 0.1).tick(&[1.0, 2.0]);
    }

    #[test]
    fn verify_only_accepts_the_live_head() {
        let mut g = Governor::new(vec![1.0], vec![0.0], 0.0);
        let first = g.tick(&[0.5]);
        assert!(g.verify(&first));
        g.tick(&[0.7]);
        assert!(!g.verify(&first)); // past certificates: use a Verifier
    }

    #[test]
    fn genesis_commits_to_configuration() {
        let a = Config::new(vec![1.0], vec![0.0], 0.1).unwrap();
        let b = Config::new(vec![1.0], vec![0.0], 0.2).unwrap();
        assert_ne!(genesis(&a), genesis(&b));
        // A chain made under `a` does not verify under `b`.
        let mut g = Governor::from_config(a);
        let c = g.tick(&[0.5]);
        let err = verify_chain(&b, [&c], &g.head()).unwrap_err();
        assert!(matches!(err.kind, AuditErrorKind::BrokenLink { .. }));
    }
}
