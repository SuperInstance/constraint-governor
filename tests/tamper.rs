//! Tamper evidence: every one-bit change to a stored certificate is
//! reported at the certificate that carries it, and every structural
//! change (drop, repeat, reorder, truncate, forged suffix) is caught at
//! the first place it can be seen.

use constraint_governor::{
    audit_log, log_header, verify_chain, AuditErrorKind, Certificate, ChainHead, Config, Digest,
    Governor, LogError, Verifier,
};

const N: usize = 24;

fn config() -> Config {
    Config::new(vec![1.0, 4.0, 21.0], vec![0.0, 0.5, 1.0], 0.1).unwrap()
}

/// A chain with refusals, reallocations and quiet ticks.
fn chain() -> (Config, Vec<Certificate>, ChainHead) {
    let config = config();
    let mut g = Governor::from_config(config.clone());
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut u = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    // Demand holds a level for 4 ticks with small jitter, then jumps:
    // quiet ticks inside the deadband, crossings, and refusals above cap.
    let mut level = vec![0.0; config.resources()];
    let certs = (0..N)
        .map(|t| {
            let d: Vec<f64> = config
                .caps()
                .iter()
                .enumerate()
                .map(|(r, c)| {
                    if t % 4 == 0 {
                        level[r] = u() * c * 1.6;
                    }
                    level[r] + (u() - 0.5) * 0.04 * c
                })
                .collect();
            g.tick(&d)
        })
        .collect::<Vec<_>>();
    let head = g.head();
    (config, certs, head)
}

#[test]
fn honest_chain_verifies_and_exercises_every_branch() {
    let (config, certs, head) = chain();
    let report = verify_chain(&config, &certs, &head).unwrap();
    assert_eq!(report.certificates, N);
    assert!(report.refusals > 0, "fixture must contain refusals");
    assert!(report.reallocations > 0, "fixture must reallocate");
    assert!(
        certs.iter().any(|c| !c.reallocated),
        "fixture must contain quiet ticks"
    );
}

fn flip_u64(v: &mut u64, bit: u32) {
    *v ^= 1u64 << bit;
}
fn flip_f64(v: &mut f64, bit: u32) {
    *v = f64::from_bits(v.to_bits() ^ (1u64 << bit));
}
fn flip_digest(d: &mut Digest, bit: usize) {
    d.0[bit / 8] ^= 1 << (bit % 8);
}

/// Every single-bit mutation of certificate `k`'s stored content.
fn mutations(c: &Certificate) -> Vec<(String, Certificate)> {
    let mut out = Vec::new();
    let mut push = |what: String, f: &dyn Fn(&mut Certificate)| {
        let mut m = c.clone();
        f(&mut m);
        out.push((what, m));
    };
    for b in 0..64 {
        push(format!("tick bit {b}"), &|m| flip_u64(&mut m.tick, b));
        push(format!("refusals_total bit {b}"), &|m| {
            flip_u64(&mut m.refusals_total, b)
        });
        push(format!("reallocations_total bit {b}"), &|m| {
            flip_u64(&mut m.reallocations_total, b)
        });
        for r in 0..c.demand.len() {
            push(format!("demand[{r}] bit {b}"), &|m| {
                flip_f64(&mut m.demand[r], b)
            });
            push(format!("allocation[{r}] bit {b}"), &|m| {
                flip_f64(&mut m.allocation[r], b)
            });
        }
    }
    for b in 0..256 {
        push(format!("prev bit {b}"), &|m| flip_digest(&mut m.prev, b));
        push(format!("hash bit {b}"), &|m| flip_digest(&mut m.hash, b));
    }
    for r in 0..c.refused.len() {
        push(format!("refused[{r}]"), &|m| m.refused[r] = !m.refused[r]);
    }
    push("reallocated".into(), &|m| m.reallocated = !m.reallocated);
    out
}

#[test]
fn every_one_bit_change_is_caught_at_its_index() {
    let (config, certs, head) = chain();
    let mut checked = 0;
    for k in [0, 1, N / 2, N - 1] {
        for (what, m) in mutations(&certs[k]) {
            let mut tampered = certs.clone();
            tampered[k] = m;
            let err = verify_chain(&config, &tampered, &head)
                .expect_err(&format!("{what} at {k} was accepted"));
            assert_eq!(err.index, k, "{what} at {k} reported at {}", err.index);
            assert!(
                matches!(err.kind, AuditErrorKind::HashMismatch { .. }),
                "{what} at {k}: {:?}",
                err.kind
            );
            checked += 1;
        }
    }
    assert!(checked > 4 * 900, "only {checked} mutations checked");
}

#[test]
fn rehashed_lie_about_the_allocation_fails_replay_at_its_index() {
    let (config, certs, head) = chain();
    for k in [0, N / 2, N - 1] {
        let mut tampered = certs.clone();
        let c = &mut tampered[k];
        // Still feasible, so only the replay can tell it is a lie.
        c.allocation[2] = (c.allocation[2] + 0.25).clamp(1.0, 21.0);
        if c.allocation[2] == certs[k].allocation[2] {
            c.allocation[2] -= 0.5;
        }
        c.hash = c.recompute_hash();
        let err = verify_chain(&config, &tampered, &head).unwrap_err();
        assert_eq!(err.index, k);
        assert_eq!(
            err.kind,
            AuditErrorKind::ReplayMismatch {
                field: "allocation"
            }
        );
    }
}

#[test]
fn rehashed_infeasible_allocation_is_a_constraint_violation() {
    let (config, certs, head) = chain();
    let mut tampered = certs.clone();
    tampered[5].allocation[0] = 1.5; // above cap 1.0
    tampered[5].hash = tampered[5].recompute_hash();
    let err = verify_chain(&config, &tampered, &head).unwrap_err();
    assert_eq!(err.index, 5);
    assert_eq!(err.kind, AuditErrorKind::ConstraintViolated { resource: 0 });
}

#[test]
fn rehashed_lie_about_refusals_fails_replay() {
    let (config, certs, head) = chain();
    let k = certs.iter().position(|c| c.refused_count() > 0).unwrap();
    let mut tampered = certs.clone();
    let c = &mut tampered[k];
    c.refused = vec![false; c.refused.len()];
    c.refusals_total -= certs[k].refused_count();
    c.hash = c.recompute_hash();
    let err = verify_chain(&config, &tampered, &head).unwrap_err();
    assert_eq!(err.index, k);
    assert_eq!(
        err.kind,
        AuditErrorKind::ReplayMismatch { field: "refused" }
    );
}

#[test]
fn rehashing_one_record_breaks_the_next_link() {
    // Change demand inside the deadband so the decision is unchanged and
    // the record is self-consistent: the lie surfaces at the next link.
    let (config, certs, head) = chain();
    let k = (0..N - 1)
        .find(|&k| !certs[k].reallocated && !certs[k].refused[2])
        .expect("a quiet tick");
    let mut tampered = certs.clone();
    let c = &mut tampered[k];
    c.demand[2] = c.allocation[2]; // same target as current allocation
    c.hash = c.recompute_hash();
    let err = verify_chain(&config, &tampered, &head).unwrap_err();
    assert_eq!(err.index, k + 1);
    assert!(matches!(err.kind, AuditErrorKind::BrokenLink { .. }));
}

#[test]
fn structural_changes_are_caught() {
    let (config, certs, head) = chain();
    let k = 7;

    let mut dropped = certs.clone();
    dropped.remove(k);
    let err = verify_chain(&config, &dropped, &head).unwrap_err();
    assert_eq!(
        (err.index, err.kind),
        (
            k,
            AuditErrorKind::TickOutOfSequence {
                expected: k as u64 + 1
            }
        )
    );

    let mut repeated = certs.clone();
    repeated.insert(k + 1, certs[k].clone());
    let err = verify_chain(&config, &repeated, &head).unwrap_err();
    assert_eq!(err.index, k + 1);
    assert!(matches!(err.kind, AuditErrorKind::TickOutOfSequence { .. }));

    let mut swapped = certs.clone();
    swapped.swap(k, k + 1);
    let err = verify_chain(&config, &swapped, &head).unwrap_err();
    assert_eq!(err.index, k);
    assert!(matches!(err.kind, AuditErrorKind::TickOutOfSequence { .. }));

    let truncated = &certs[..N - 1];
    let err = verify_chain(&config, truncated, &head).unwrap_err();
    assert_eq!(err.index, N - 1);
    assert!(matches!(err.kind, AuditErrorKind::AnchorMismatch { .. }));

    let err = verify_chain(&config, &[] as &[Certificate], &head).unwrap_err();
    assert!(matches!(err.kind, AuditErrorKind::AnchorMismatch { .. }));
}

#[test]
fn a_forged_consistent_history_is_caught_only_by_the_anchor() {
    // Someone with write access to the log re-runs the governor on
    // different demand from tick k on and rewrites everything after.
    let (config, certs, head) = chain();
    let k = 10;
    let mut v = Verifier::resume(config.clone(), &certs[k - 1]).unwrap();
    let mut g = Governor::from_config(config.clone());
    for c in &certs[..k] {
        g.tick(&c.demand);
    }
    let mut forged = certs[..k].to_vec();
    for _ in k..N {
        forged.push(g.tick(&[0.3, 2.0, 5.0]));
    }
    for c in &forged[k..] {
        v.push(c).unwrap(); // every record checks out on its own...
    }
    // ...and only the anchor exposes the substitution.
    let err = verify_chain(&config, &forged, &head).unwrap_err();
    assert!(matches!(err.kind, AuditErrorKind::AnchorMismatch { .. }));
    assert_eq!(err.index, N);
}

#[test]
fn segments_verify_with_resume() {
    let (config, certs, head) = chain();
    let mid = N / 2;
    let first = verify_chain(&config, &certs[..mid], &certs[mid - 1].head()).unwrap();
    assert_eq!(first.certificates, mid);
    let mut v = Verifier::resume(config.clone(), &certs[mid - 1]).unwrap();
    for c in &certs[mid..] {
        v.push(c).unwrap();
    }
    let report = v.finish(&head).unwrap();
    assert_eq!(report.certificates, N - mid);
    assert_eq!(report.refusals, certs[N - 1].refusals_total);

    let mut bad = certs[mid - 1].clone();
    bad.refusals_total += 1;
    assert!(Verifier::resume(config, &bad).is_err());
}

#[test]
fn verifier_latches_its_first_failure() {
    let (config, certs, _) = chain();
    let mut v = Verifier::new(config);
    v.push(&certs[0]).unwrap();
    let err = v.push(&certs[2]).unwrap_err();
    assert_eq!(v.push(&certs[1]).unwrap_err(), err);
}

fn log_text(config: &Config, certs: &[Certificate]) -> String {
    let mut s = log_header(config);
    for c in certs {
        s.push_str(&format!("{c}\n"));
    }
    s
}

#[test]
fn text_log_round_trips_exactly() {
    let (config, certs, head) = chain();
    let text = log_text(&config, &certs);
    let log = constraint_governor::parse_log(&text).unwrap();
    assert_eq!(log.config, config);
    assert_eq!(log.certificates, certs);
    assert_eq!(audit_log(&text, &head).unwrap().certificates, N);
}

#[test]
fn every_one_bit_change_to_a_log_line_is_caught_on_that_line() {
    // Flip each bit of each byte of one certificate line. The result must
    // be rejected on that line (parse or audit) or parse to the very same
    // certificate (for example a hex digit changing case).
    let (config, certs, head) = chain();
    let text = log_text(&config, &certs);
    let lines: Vec<&str> = text.lines().collect();
    let k = N / 2;
    let target_line = 2 + k; // comment, config, then certificates
    let original = lines[target_line].as_bytes().to_vec();
    let mut caught = 0;
    for i in 0..original.len() {
        for bit in 0..8 {
            let mut bytes = original.clone();
            bytes[i] ^= 1 << bit;
            let Ok(new_line) = String::from_utf8(bytes) else {
                caught += 1; // not text: a log reader cannot even load it
                continue;
            };
            let mut ls = lines.clone();
            ls[target_line] = &new_line;
            let tampered = ls.join("\n");
            match audit_log(&tampered, &head) {
                Ok(_) => {
                    let parsed: Certificate = new_line.parse().unwrap();
                    assert_eq!(
                        parsed, certs[k],
                        "byte {i} bit {bit} changed meaning silently"
                    );
                }
                Err(LogError::Parse { line, .. }) | Err(LogError::Audit { line, .. }) => {
                    assert!(
                        line == target_line + 1 || line == target_line + 2,
                        "byte {i} bit {bit} reported on line {line}"
                    );
                    caught += 1;
                }
                Err(e) => panic!("unexpected {e}"),
            }
        }
    }
    assert!(caught > original.len() * 6, "only {caught} caught");
}
