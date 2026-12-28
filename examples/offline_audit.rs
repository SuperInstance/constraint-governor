//! Narrated example 2 — the 0.2.0 point: offline audit.
//!
//! Run: `cargo run --example offline_audit`
//!
//! A governor runs, its certificates are collected, the head is
//! recorded as an anchor, and the governor is dropped. An auditor
//! with only the certificates + anchor verifies the whole history —
//! then watches a forged history fail. In 0.1.0 neither step was
//! possible: certificates carried no allocation, and `verify()`
//! needed the live governor's current head.
use constraint_governor::{verify_certificate_chain, Governor};

fn main() {
    let mut certs = Vec::new();
    let anchor;
    {
        let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
        for demand in [[2.0, 3.0], [1.0, 1.0], [0.5, 4.5]] {
            certs.push(g.tick(&demand));
        }
        anchor = g.head(); // recorded out-of-band at issue time
    } // governor dropped here

    assert!(verify_certificate_chain(&certs, &anchor));
    println!("honest history: VERIFIED offline against anchored head");

    let mut forged = certs.clone();
    forged[1].allocation[0] = 99.0; // pretend resource 0 once gave out 99
    assert!(!verify_certificate_chain(&forged, &anchor));
    println!("forged history:  REJECTED (as it must be)");
}
