//! PREREG battery P1–P9 (written for 0.2.0, see docs/PREREG.md), carried
//! into 0.3.0 against the replaying verifier. Each test keeps its 0.2.0
//! intent; where the API or the rule changed, the comment says how.
//!
//! Includes a fail-before reproduction of the 0.1.0 FNV-1a scheme:
//! its certificate carries no allocation and its verify() can only
//! answer "is this the live head right now?".

use constraint_governor::{genesis, verify_chain, Certificate, ChainHead, Config, Governor};

// ---- 0.1.0 reproduction (fail-before evidence) ----
mod v010 {
    pub fn fnv_chain_step(chain: u64, alloc: &[f64]) -> u64 {
        let mut c = chain;
        for v in alloc {
            c ^= v.to_bits();
            c = c.wrapping_mul(0x100000001b3);
        }
        c
    }
}

#[test]
fn fail_before_v010_past_certificate_cannot_be_verified() {
    let mut chain = 0xcbf29ce484222325u64;
    chain = v010::fnv_chain_step(chain, &[1.0, 3.0]);
    let past_hash = chain;
    chain = v010::fnv_chain_step(chain, &[1.0, 2.0]);
    assert_ne!(
        past_hash, chain,
        "live head moved on; past cert is orphaned"
    );
    // A Certificate since 0.2.0 carries its allocation (and since 0.3.0
    // its demand):
    let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
    let c1 = g.tick(&[2.0, 3.0]);
    assert_eq!(c1.allocation, vec![1.0, 3.0]);
    assert_eq!(c1.demand, vec![2.0, 3.0]);
}

fn run(n: usize) -> (Vec<Certificate>, ChainHead, Config) {
    let mut g = Governor::new(vec![1.0, 4.0, 21.0], vec![0.0, 0.5, 1.0], 0.1);
    let mut certs = Vec::new();
    for i in 0..n {
        let d = (i % 7) as f64;
        certs.push(g.tick(&[d, d * 2.0, d * 3.0]));
    }
    let (head, config) = (g.head(), g.config().clone());
    (certs, head, config) // governor dropped here: everything below is offline
}

#[test]
fn p1_past_certificates_verify_offline_against_anchored_head() {
    let (certs, head, config) = run(50);
    assert!(verify_chain(&config, &certs, &head).is_ok());
    // A single past certificate verifies as the prefix ending at its own head.
    assert!(verify_chain(&config, &certs[..10], &certs[9].head()).is_ok());
}

#[test]
fn p2_forged_allocation_fails() {
    let (mut certs, head, config) = run(20);
    certs[5].allocation[0] += 1.0; // forged history, hash left as issued
    let err = verify_chain(&config, &certs, &head).unwrap_err();
    assert_eq!(err.index, 5);
}

#[test]
fn p3_reordered_history_fails() {
    let (mut certs, head, config) = run(20);
    certs.swap(3, 4);
    let err = verify_chain(&config, &certs, &head).unwrap_err();
    assert_eq!(err.index, 3);
}

#[test]
fn p4_truncated_or_extended_chain_fails_against_anchor() {
    let (certs, head, config) = run(20);
    assert!(verify_chain(&config, &certs[..19], &head).is_err());
    let mut extended = certs.clone();
    let mut fake = certs[19].clone();
    fake.tick = 21;
    extended.push(fake);
    assert!(verify_chain(&config, &extended, &head).is_err());
}

#[test]
fn p5_wrong_anchor_fails() {
    let (certs, _, config) = run(20);
    let (_, other_head, _) = run(21);
    assert!(verify_chain(&config, &certs, &other_head).is_err());
    let zero: ChainHead = format!("20:{}", "0".repeat(64)).parse().unwrap();
    assert!(verify_chain(&config, &certs, &zero).is_err());
    // An empty chain verifies only against the genesis head (tick 0), which
    // is not another governor's head. (0.2.0 rejected every empty chain.)
    assert!(verify_chain(&config, &[], &other_head).is_err());
}

#[test]
fn p6_live_verify_and_head_agree() {
    let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
    let cert = g.tick(&[2.0, 3.0]);
    assert!(g.verify(&cert));
    assert_eq!(g.head(), cert.head());
    assert_eq!(g.head_hex(), cert.hash_hex());
    let _later = g.tick(&[1.0, 1.0]);
    assert!(
        !g.verify(&cert),
        "live verify is only about the current head"
    );
}

#[test]
fn p8_identical_demand_identical_chain() {
    let (a, ha, _) = run(30);
    let (b, hb, _) = run(30);
    assert_eq!(a, b);
    assert_eq!(ha, hb);
}

#[test]
fn p9_genesis_link() {
    // 0.2.0's first `prev_hash` was all zeros; since 0.3.0 it is the
    // genesis digest, which commits to the configuration.
    let mut g = Governor::new(vec![1.0], vec![0.0], 0.1);
    let c = g.tick(&[1.0]);
    assert_eq!(c.tick, 1);
    assert_eq!(c.prev, genesis(g.config()));
    assert_ne!(c.prev.0, [0u8; 32]);
    assert_eq!(c.hash_hex().len(), 64);
    assert_eq!(c.prev_hash_hex().len(), 64);
}

#[test]
fn p7_measured_pattern_deadband_monotone() {
    // Qualitative re-test of the 0.1.0 measured table's pattern:
    // larger deadband => no more reallocations, on identical demand.
    // 0.2.0 used 1.0x cap as the widest band; under the clamped-target
    // rule (0.3.0) a 1.0x band can never be crossed and is rejected, so
    // the widest band here is 0.9x.
    let demand: Vec<[f64; 1]> = (0..2_000)
        .map(|i| [((i * 37 % 100) as f64) / 10.0])
        .collect();
    let reallocs = |frac: f64| {
        let mut g = Governor::new(vec![10.0], vec![0.0], frac);
        for d in &demand {
            g.tick(d);
            assert_eq!(g.max_constraint_error(), 0.0);
        }
        g.reallocations()
    };
    assert!(reallocs(0.9) <= reallocs(0.5));
    assert!(reallocs(0.5) <= reallocs(0.1));
    assert!(Governor::try_new(vec![10.0], vec![0.0], 1.0).is_err());
}
