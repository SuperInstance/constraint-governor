//! Narrated example 2 — offline audit.
//!
//! Run: `cargo run --example offline_audit`
//!
//! A governor runs, its certificates are collected, the head is
//! recorded as an anchor, and the governor is dropped. An auditor
//! with only the configuration, the certificates and the anchor
//! verifies the whole history — then watches three forgeries fail,
//! each reported at the certificate that carries it. In 0.1.0 neither
//! step was possible; in 0.2.0 the forged allocation was caught by the
//! hash, but a host that rehashed the whole chain after lying about the
//! allocation passed every check except the anchor, and nothing checked
//! that the allocation followed the rule.
use constraint_governor::{verify_chain, AuditErrorKind, Governor};

fn main() {
    let mut certs = Vec::new();
    let (anchor, config);
    {
        let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
        for demand in [[2.0, 3.0], [1.0, 1.0], [0.5, 4.5]] {
            certs.push(g.tick(&demand));
        }
        anchor = g.head(); // recorded out-of-band at issue time
        config = g.config().clone();
    } // governor dropped here

    let report = verify_chain(&config, &certs, &anchor).expect("honest history verifies");
    println!(
        "honest history: VERIFIED offline ({} certificates, {} refusals, {} reallocations)",
        report.certificates, report.refusals, report.reallocations
    );

    // 1. Change an allocation and leave the hash as issued.
    let mut forged = certs.clone();
    forged[1].allocation[0] = 0.75;
    let err = verify_chain(&config, &forged, &anchor).unwrap_err();
    assert!(matches!(err.kind, AuditErrorKind::HashMismatch { .. }));
    println!(
        "altered record:  REJECTED at certificate #{} ({err})",
        err.index
    );

    // 2. Rehash the altered record so it is internally consistent.
    forged[1].hash = forged[1].recompute_hash();
    let err = verify_chain(&config, &forged, &anchor).unwrap_err();
    println!(
        "rehashed lie:    REJECTED at certificate #{} ({err})",
        err.index
    );

    // 3. A whole consistent history the rule would never produce (over cap).
    let mut lie = certs.clone();
    lie[0].allocation[0] = 2.0;
    let err = verify_chain(&config, &lie[..1], &lie[0].head()).unwrap_err();
    assert!(matches!(
        err.kind,
        AuditErrorKind::HashMismatch { .. } | AuditErrorKind::ConstraintViolated { .. }
    ));
    lie[0].hash = lie[0].recompute_hash();
    let err = verify_chain(&config, &lie[..1], &lie[0].head()).unwrap_err();
    assert!(matches!(
        err.kind,
        AuditErrorKind::ConstraintViolated { .. }
    ));
    println!("infeasible lie:  REJECTED even against its own head ({err})");
}
