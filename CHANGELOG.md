# Changelog

## 0.3.1 (2027-01-01)

Docs-only release; no code change from 0.3.0. The README, which is also the
crate's front page on docs.rs and crates.io, now explains the math behind the crate from
the intuition to the exact statements, with figures, references, runnable examples and the
numbers those examples print.

## 0.3.0 — 2026-12-29

Breaking release. 0.2.0's chain showed that a history was intact; 0.3.0's
also shows that the governor followed its rule on the recorded demand,
and fixes two places where the rule did not match the crate's own claims.
Folded together from the published 0.2.0 and a parallel 0.2.0 build.

### Fixed (behaviour)
- **Refusals are counted on every tick in which demand exceeds a cap.**
  0.1.0 and 0.2.0 counted them only on reallocating ticks, so demand
  slightly above a cap inside the deadband was refused silently, against
  the claim "refusals counted, never silent".
- **Reallocation compares the clamped target, not raw demand**, with the
  allocation. 0.1.0 and 0.2.0 counted a "reallocation" on every tick that
  demand sat far above a cap, though nothing moved.
- Invalid configurations are rejected (`new` panics with the reason;
  `try_new` returns `ConfigError`): empty, mismatched lengths, non-finite
  or negative caps, floors outside `[0, cap]`, negative or non-finite
  deadband, and a deadband no resource can ever cross. 0.2.0 accepted
  all of these; the 1.0× cap configuration from the historical table is
  now rejected because no resource could cross it under the fixed rule.
- Demand must be finite and one value per resource (`tick` panics,
  `try_tick` returns `DemandError` and changes nothing). 0.2.0 indexed
  out of bounds on extra values, ignored missing ones, and treated NaN
  as the floor.
- `-0.0` is handled identically everywhere (allocations are verified bit
  for bit).
- 0.2.0 failed `cargo fmt --check` and `cargo clippy -D warnings` (in
  `ufc` and `examples/ufc_experiment.rs`). Fixed; `ufc` behaviour is
  unchanged (`SimEnv` gains a `Default` impl).

### Changed (certificate chain, format 3)
- The chain starts from a genesis digest that commits to the
  configuration (0.2.0: all-zero `prev_hash`), so a chain verified under
  the wrong caps, floors or deadband fails at its first certificate.
- `Certificate` records `demand`, `allocation`, per-resource `refused`
  flags, `reallocated`, `refusals_total`, `reallocations_total`, `prev`
  and `hash: Digest`.
- The verifier replays the rule: every allocation must be feasible and
  equal, bit for bit, to what the rule gives on the recorded demand, with
  matching flags and totals. 0.2.0 checked only hashes, links and the
  anchor, so a host that rehashed a chain with infeasible or off-rule
  allocations was caught only by the anchor.
- Failures say where: `AuditError { index, tick, kind }`, and line
  numbers for text logs.
- Domain tags `constraint-governor/v3/genesis` and
  `constraint-governor/v3/record`; `SPEC.md` documents the bytes. (A
  parallel build called this layout "format 2"; it was renumbered because
  0.2.0's published chain already used a v2 tag.)

### Added
- `Verifier` (streaming, `resume` from a trusted certificate),
  `verify_chain`, `AuditReport`, `AuditError`, `AuditErrorKind`.
- Text log: `log_header`, `parse_log`, `audit_log`; `Certificate`,
  `ChainHead` (`TICK:HASH`) and `Digest` implement `Display`/`FromStr`.
- `Config`, `Governor::{try_new, from_config, try_tick, config, ticks}`,
  `ConfigError`, `DemandError`, `genesis`.
- `SPEC.md`; golden vectors `tests/vectors/chain-v3.log`;
  `tools/spec_verify.py`, a stdlib-Python verifier written from the spec.
- `tests/tamper.rs`: every one-bit change to a stored certificate is
  reported at its index; drops, repeats, swaps, truncation, rehashed lies
  and a forged consistent suffix are caught where they first become
  visible.
- `examples/record.rs`, `examples/audit.rs` (command-line auditor),
  `examples/bench.rs` (regenerates the README table, asserting refusals
  equal greedy's violations).
- `rust-version = "1.70"`, checked; `missing_docs` on (`ufc` exempt).

### Kept from 0.2.0
- `pub mod ufc` and `examples/ufc_experiment.rs`, unchanged in
  behaviour; `examples/basic_governor.rs`; `examples/offline_audit.rs`
  (now shows the rehashed and infeasible forgeries failing too);
  `tests/prereg.rs` P1–P9, each with its 0.2.0 intent, against the new
  verifier; `docs/PREREG.md`, `docs/CLAIM-AUDIT.md`; the historical
  Oracle table in the README, labelled as not reproducible;
  `Governor::verify` (live head), `max_constraint_error`,
  `Certificate::hash_hex`, `Certificate::prev_hash_hex`,
  `Governor::head_hex`.

### Migrating from 0.2.0

| 0.2.0 | 0.3.0 |
|---|---|
| `verify_certificate_chain(&certs, &anchor) -> bool` | `verify_chain(&config, &certs, &anchor) -> Result<AuditReport, AuditError>` |
| `Certificate::verify_chain(&certs, &anchor)`, `cert.verify_against_anchor(&certs, &anchor)` | `verify_chain(&config, &certs, &anchor)` (0.2.0's `verify_against_anchor` ignored `cert` itself) |
| `Governor::head() -> [u8; 32]` | `Governor::head() -> ChainHead` (`.hash.0` is the 32 bytes); `head_hex()` unchanged |
| `cert.refusals`, `cert.reallocations` | `cert.refusals_total`, `cert.reallocations_total` |
| `cert.prev_hash: [u8; 32]`, `cert.hash: [u8; 32]` | `cert.prev: Digest`, `cert.hash: Digest` (`.0` is the bytes) |
| `cert.recomputed_hash()`, `cert.is_internally_consistent()` | `cert.recompute_hash()`, `cert.is_intact()` |
| `GENESIS_HASH` (all zeros) | `genesis(&config)` |

## 0.2.0 — 2026-12-28

- SHA-256 hash-chained certificates carrying the allocation and the
  refusal/reallocation counters; offline `verify_certificate_chain`
  against an anchored head; `ufc` prototype carried from the
  repository; `tests/prereg.rs`, `docs/PREREG.md`, `docs/CLAIM-AUDIT.md`,
  `AGENTS.md`. Breaking: `Certificate`'s shape changed.

## 0.1.0 — 2026-12-27

- Cap/floor-feasible governor with snap-timed reallocation, counted
  refusals and an FNV-1a certificate chain.
