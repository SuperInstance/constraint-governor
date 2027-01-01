# Pre-registered test battery — constraint-governor 0.2.0

Written **before** the 0.2.0 implementation, per fleet discipline.
0.2.0 exists to pay one named claim debt (Duet Round 6, Q1/Q3):

> 0.1.0's docs promise "a hash-chained certificate an auditor can
> verify", but the published chain is FNV-1a (not collision-resistant)
> and `verify()` accepts only the live governor's current head — no
> auditor can verify a past certificate.

## The debt, demonstrated against 0.1.0 behaviour

- **D1 — certificate carries nothing to audit.** The 0.1.0
  `Certificate { tick: u64, hash: u64 }` contains no allocation, no
  previous-hash link and no counters. Given only a certificate, no
  recomputation is possible at all.
- **D2 — past certificates are unverifiable.** 0.1.0
  `Governor::verify` is `cert.tick == self.tick_count &&
  cert.hash == self.chain`: it answers only "is this the live head
  right now?". One tick later every earlier certificate fails.
- **D3 — FNV-1a is not collision-resistant.** FNV-1a is a
  non-cryptographic hash; distinct allocation histories can be made
  to collide, so even a live-head match is not evidence about a
  specific history. 0.2.0 replaces it with SHA-256 (`sha2` crate).

`tests/prereg.rs` encodes D1/D2 as a fail-before reproduction of the
0.1.0 algorithm (a small local re-implementation, clearly labelled)
and the corresponding pass-after properties of the 0.2.0 API.

## Battery

- **P1 Offline verification of a past certificate.** Run a governor
  for N ticks, keep every certificate, drop the governor. The full
  chain verifies standalone via `verify_certificate_chain` against
  the anchored head recorded at issue time. A single past
  certificate also verifies as a chain prefix ending at its own hash.
- **P2 Forged allocation fails.** Take a valid chain, change one
  allocation value in one certificate (hash left as issued):
  verification MUST fail.
- **P3 Reordered history fails.** Swap two certificates in a valid
  chain: verification MUST fail (tick sequence and prev-hash links).
- **P4 Truncated / extended chain fails against the anchor.** A
  chain missing its last certificate, or with an extra forged
  certificate appended, MUST fail against the original anchored head.
- **P5 Wrong anchor fails.** A valid chain checked against a
  different governor's head MUST fail.
- **P6 Live compatibility.** `Governor::verify(&cert)` still answers
  the live-head question, and `Governor::head()` equals the last
  certificate's hash.
- **P7 Feasibility invariants (carried from 0.1.0, re-tested).**
  Allocation always within [floor, cap] under 100k bursty ticks
  (`max_constraint_error() == 0.0`); refusals counted (> 0 under
  over-cap demand, exactly 1 in the doc example); snap deadband
  suppresses reallocation inside the band and reallocates on crossing.
- **P8 Determinism.** Two governors fed identical demand produce
  byte-identical certificate chains (hashes included).
- **P9 Genesis.** The first certificate's `prev_hash` is the
  all-zero genesis value and its tick is 1.

A test that cannot fail is not in this battery: P2–P5 are negative
controls that pass only if verification *rejects*.

## Addendum for 0.3.0 (written 2026-12-29, after the fact)

This battery is carried into 0.3.0 unchanged in intent; two tests had
to change because the release changed the facts they pinned, and say so
in their comments: P9 (the first `prev` is now the genesis digest of the
configuration, not all zeros) and P7 (the widest band is 0.9× cap,
because 1.0× cap can no longer be crossed and is rejected). P2 and P3
now also assert *where* the failure is reported. The 0.3.0 additions
(tamper battery, golden vectors, replay) were written in a parallel
build before it ran; they were not pre-registered here.
