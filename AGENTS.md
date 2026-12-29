# AGENTS.md — using `constraint-governor` without a tutor

Written for an AI agent (or a human's agent) picking up this crate
cold. Everything here is backed by a doc-test, an example, or a test
in `tests/prereg.rs`; if this file and the code disagree, the code
and its tests win — file the disagreement as a documentation bug.

## What this crate is for

Use it when one always-on process must hand out scarce resources
(slots, GPU slices, bandwidth) under hard caps and floors, you want
reallocation to be *snap-timed* (only on deadband crossings, not
every tick), refusals counted rather than silently clamped, and an
auditable certificate per tick.

Do not use it for divisible budgets with double-spend risk
(`escrow-budget`), horizon-optimal control (`mpc-certified`), or
demand prediction (it enforces feasibility; it does not forecast).

## Decision tree

| Your problem | API |
|---|---|
| Govern allocations tick by tick | `Governor::new(caps, floors, deadband_frac)` + `tick(&demand)` |
| Check the current allocation is feasible | `max_constraint_error()` (0.0 by construction) |
| "Is this certificate the governor's current head?" | `governor.verify(&cert)` — live check only |
| Audit past certificates after the fact | Record `governor.head()` as an anchor at issue time; later call `verify_certificate_chain(&certs, &anchor)` — no governor needed |
| Verify one past certificate | Verify the chain prefix ending at it, anchored at *its* hash: `verify_certificate_chain(&certs[..=i], &certs[i].hash)` — plus you must trust that hash was anchored when issued |
| Display a hash | `cert.hash_hex()` / `governor.head_hex()` |

## Failure modes and remedies

| Symptom | Cause | Remedy |
|---|---|---|
| `verify_certificate_chain` returns false on an honest chain | Anchor is not the head of *that* chain (wrong governor, or head recorded at a different tick), or the slice is a suffix, not a prefix from tick 1 | Anchor and chain must cover the same span; chains always start at genesis (tick 1, `prev_hash == GENESIS_HASH`) |
| Chain verifies but you don't trust it | You verified unanchored / against a head the presenter supplied at audit time | The anchor must be recorded out-of-band at issue time (log, sign, publish). A self-supplied anchor proves nothing |
| Past certificate fails `governor.verify()` | Expected: live `verify()` only accepts the *current* head | Use `verify_certificate_chain` with the anchored head from when it was issued |
| Reallocations ≈ ticks (deadband not helping) | Deadband too small for demand volatility (0.1×cap under bursty demand: 98,961/100,000) | Size the deadband to measured volatility, not comfort |
| `refusals()` grows fast | Demand chronically above cap — the governor is reporting scarcity, not causing it | Add capacity or shed demand upstream; the count is the signal |
| Code from 0.1.0 stops compiling | `Certificate { tick, hash: u64 }` changed shape in 0.2.0 | Migrate to the new fields (`allocation`, `prev_hash`, `hash: [u8;32]`); see README "What changed" |

## Invariants you can rely on

- Allocation is always within [floor, cap] for every resource;
  `max_constraint_error() == 0.0` after every tick.
- Identical demand sequences produce byte-identical certificate
  chains (deterministic; test P8).
- Certificate hashes commit to tick, previous hash, allocation, and
  both counters — changing any of them invalidates the chain from
  that point on (tests P2–P4).
- The crate never panics on demand data of the declared length and
  forbids unsafe code.

## Where the bodies are buried

`docs/PREREG.md` — the test battery as promised before the code was
written, including the fail-before reproduction of 0.1.0's scheme.
`docs/CLAIM-AUDIT.md` — every 0.1.0 claim and how 0.2.0 paid or
narrowed it. `CONTRACT.md` — the one-page contract.
