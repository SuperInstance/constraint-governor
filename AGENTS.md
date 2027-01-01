# AGENTS.md — using `constraint-governor` without a tutor

Written for an AI agent (or a human's agent) picking up this crate
cold. Everything here is backed by a doc-test, an example, or a test
in `tests/`; if this file and the code disagree, the code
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
| Govern allocations tick by tick | `Governor::new(caps, floors, deadband_frac)` (panics on a bad config) or `try_new` (returns `ConfigError`) + `tick(&demand)` / `try_tick` |
| Check the current allocation is feasible | `max_constraint_error()` (0.0 by construction) |
| "Is this certificate the governor's current head?" | `governor.verify(&cert)` — live check only |
| Audit past certificates after the fact | Record `governor.head()` (`TICK:HASH`) as an anchor at issue time, and keep `governor.config()`; later `verify_chain(&config, &certs, &anchor)` — no governor needed. The error names the first failing certificate and why |
| Audit a long or growing log | `Verifier::new(config)`, `push(&cert)` per record, `finish(&anchor)`; or `Verifier::resume(config, &trusted_cert)` to start mid-chain |
| Audit a text log | `audit_log(&text, &anchor)` (failures by line); `cargo run --example audit -- LOG TICK:HASH` |
| Verify one past certificate | Verify the chain prefix ending at it, anchored at *its* head: `verify_chain(&config, &certs[..=i], &certs[i].head())` — plus you must trust that head was anchored when issued |
| Verify without Rust | `SPEC.md` (format 3); `tools/spec_verify.py` is a reference |
| Display a hash | `cert.hash_hex()` / `governor.head_hex()`; `ChainHead` and `Digest` implement `Display`/`FromStr` |

## Failure modes and remedies

| Symptom | Cause | Remedy |
|---|---|---|
| `AnchorMismatch` on an honest chain | Anchor is not the head of *that* chain (wrong governor, or head recorded at a different tick) | Anchor and chain must cover the same span |
| `BrokenLink` at certificate #0 | Wrong configuration: the genesis digest commits to caps, floors and deadband, or the slice does not start at tick 1 | Pass the configuration the governor ran with; for a suffix use `Verifier::resume` from a trusted certificate |
| `ReplayMismatch` | The recorded allocation, flags or totals are not what the rule gives on the recorded demand: a lie, or a log from another version of the rule | Treat as tampering unless you can show the log came from another rule version |
| Chain verifies but you don't trust it | You verified against a head the presenter supplied at audit time | The anchor must be recorded out-of-band at issue time (log, sign, publish). A self-supplied anchor proves only consistency |
| Past certificate fails `governor.verify()` | Expected: live `verify()` only accepts the *current* head | Use `verify_chain` with the anchored head from when it was issued |
| Panic: invalid configuration / `ConfigError::DeadbandFreezes` | Floors outside `[0, cap]`, mismatched lengths, non-finite values, or a deadband no resource can ever cross (e.g. 1.0× cap with floor 0) | Fix the configuration; use `try_new` to handle it |
| Panic: invalid demand | Wrong length or a non-finite value | Validate upstream or call `try_tick`, which leaves the governor unchanged |
| Reallocations ≈ ticks (deadband not helping) | Deadband too small for demand volatility | Size the deadband to measured volatility, not comfort (README table) |
| `refusals()` grows fast | Demand chronically above cap — the governor is reporting scarcity, not causing it | Add capacity or shed demand upstream; the count is the signal |
| Code from 0.2.0 stops compiling | 0.3.0 changed `Certificate`, `head()` and the verifier | See the migration table in `CHANGELOG.md` |

## Invariants you can rely on

- Allocation is always within [floor, cap] for every resource;
  `max_constraint_error() == 0.0` after every tick.
- Every tick whose demand exceeds a cap counts and flags a refusal,
  whether or not it reallocates; a tick reallocates only when some
  clamped target leaves the deadband around the current allocation.
- Identical demand sequences produce byte-identical certificate
  chains (deterministic; test P8; golden vectors in `tests/vectors/`).
- Certificate hashes commit to the configuration (via the genesis
  digest), tick, previous hash, demand, allocation, flags and totals;
  any one-bit change is reported at the certificate that carries it
  (`tests/tamper.rs`).
- `tick` panics only on wrong-length or non-finite demand (`try_tick`
  returns the error instead); the crate forbids unsafe code.

## Where the bodies are buried

`docs/PREREG.md` — the test battery as promised before the code was
written, including the fail-before reproduction of 0.1.0's scheme.
`docs/CLAIM-AUDIT.md` — every 0.1.0 claim and how 0.2.0 paid or
narrowed it, and what 0.3.0 changed. `SPEC.md` — the chain format. `CONTRACT.md` — the one-page contract.
