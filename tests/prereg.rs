//! PREREG battery for 0.2.0 — see docs/PREREG.md (written before the impl).
//!
//! Includes a fail-before reproduction of the 0.1.0 FNV-1a scheme:
//! its certificate carries no allocation and its verify() can only
//! answer "is this the live head right now?".

use constraint_governor::{verify_certificate_chain, Certificate, Governor};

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
    // 0.1.0 verify() == (tick == live tick_count && hash == live chain).
    // After one more tick, the earlier certificate can never verify again,
    // and the certificate alone (tick + u64) carries nothing to recompute.
    let mut chain = 0xcbf29ce484222325u64;
    chain = v010::fnv_chain_step(chain, &[1.0, 3.0]);
    let past_hash = chain;
    chain = v010::fnv_chain_step(chain, &[1.0, 2.0]);
    assert_ne!(past_hash, chain, "live head moved on; past cert is orphaned");
    // A Certificate in 0.2.0, by contrast, carries its allocation:
    let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
    let c1 = g.tick(&[2.0, 3.0]);
    assert_eq!(c1.allocation, vec![1.0, 3.0]);
}

fn run(n: usize) -> (Vec<Certificate>, [u8; 32]) {
    let mut g = Governor::new(vec![1.0, 4.0, 21.0], vec![0.0, 0.5, 1.0], 0.1);
    let mut certs = Vec::new();
    for i in 0..n {
        let d = (i % 7) as f64;
        certs.push(g.tick(&[d, d * 2.0, d * 3.0]));
    }
    let head = g.head();
    (certs, head) // governor dropped here: everything below is offline
}

#[test]
fn p1_past_certificates_verify_offline_against_anchored_head() {
    let (certs, head) = run(50);
    assert!(verify_certificate_chain(&certs, &head));
    // A single past certificate verifies as the prefix ending at its own hash.
    assert!(verify_certificate_chain(&certs[..10], &certs[9].hash));
    assert!(certs[9].verify_against_anchor(&certs[..10], &certs[9].hash));
}

#[test]
fn p2_forged_allocation_fails() {
    let (mut certs, head) = run(20);
    certs[5].allocation[0] += 1.0; // forged history, hash left as issued
    assert!(!verify_certificate_chain(&certs, &head));
}

#[test]
fn p3_reordered_history_fails() {
    let (mut certs, head) = run(20);
    certs.swap(3, 4);
    assert!(!verify_certificate_chain(&certs, &head));
}

#[test]
fn p4_truncated_or_extended_chain_fails_against_anchor() {
    let (certs, head) = run(20);
    assert!(!verify_certificate_chain(&certs[..19], &head));
    let mut extended = certs.clone();
    let mut fake = certs[19].clone();
    fake.tick = 21;
    extended.push(fake);
    assert!(!verify_certificate_chain(&extended, &head));
}

#[test]
fn p5_wrong_anchor_fails() {
    let (certs, _) = run(20);
    let (_, other_head) = run(21);
    assert!(!verify_certificate_chain(&certs, &other_head));
    assert!(!verify_certificate_chain(&certs, &[0u8; 32]));
    assert!(!verify_certificate_chain(&[], &other_head));
}

#[test]
fn p6_live_verify_and_head_agree() {
    let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
    let cert = g.tick(&[2.0, 3.0]);
    assert!(g.verify(&cert));
    assert_eq!(g.head(), cert.hash);
    let _later = g.tick(&[1.0, 1.0]);
    assert!(!g.verify(&cert), "live verify is only about the current head");
}

#[test]
fn p8_identical_demand_identical_chain() {
    let (a, ha) = run(30);
    let (b, hb) = run(30);
    assert_eq!(a, b);
    assert_eq!(ha, hb);
}

#[test]
fn p9_genesis_link() {
    let mut g = Governor::new(vec![1.0], vec![0.0], 0.1);
    let c = g.tick(&[1.0]);
    assert_eq!(c.tick, 1);
    assert_eq!(c.prev_hash, [0u8; 32]);
    assert_eq!(c.hash_hex().len(), 64);
}

#[test]
fn p7_measured_pattern_deadband_monotone() {
    // Qualitative re-test of the 0.1.0 measured table's pattern:
    // larger deadband => no more reallocations, on identical demand.
    let demand: Vec<[f64; 1]> = (0..2_000).map(|i| [((i * 37 % 100) as f64) / 10.0]).collect();
    let reallocs = |frac: f64| {
        let mut g = Governor::new(vec![10.0], vec![0.0], frac);
        for d in &demand { g.tick(d); assert_eq!(g.max_constraint_error(), 0.0); }
        g.reallocations()
    };
    assert!(reallocs(1.0) <= reallocs(0.5));
    assert!(reallocs(0.5) <= reallocs(0.1));
}
