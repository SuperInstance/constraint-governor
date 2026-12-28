# constraint-governor

Constraint-aware always-on governor for scarce fleet resources: publish
slots, GPU slices, download bandwidth. Feasible set in the construction —
allocation never exceeds cap, never drops below floor. Reallocation is
snap-timed (only when demand crosses a deadband boundary). Refusals are
counted, never silent. Every tick carries a hash-chained certificate —
and since 0.2.0, an auditor can actually verify it (see below).

## What changed in 0.2.0 — the certificate debt, paid

0.1.0's docs promised "a hash-chained certificate an auditor can
verify". That was claim debt: the chain was FNV-1a (not
collision-resistant) and `verify()` accepted only the live governor's
current head, so no auditor could verify a past certificate. 0.2.0:

- Certificates are **SHA-256** hash-chained (`sha2` crate) and
  **self-contained**: each carries its allocation, the refusal and
  reallocation counters, and its predecessor's hash.
- **Offline verification**: `verify_certificate_chain(&certs, &anchor)`
  needs no governor. Record the head (`Governor::head()`) out-of-band
  when certificates are issued; that anchor is what binds a chain to
  this governor's history. Forged, reordered, truncated or extended
  histories fail — each failure mode is a test in `tests/prereg.rs`.
- `Governor::verify()` keeps its 0.1.0 live-head meaning.
- Breaking change (hence 0.2.0): `Certificate`'s shape changed —
  `hash: u64` became `hash: [u8; 32]` plus the new fields.
- Full audit of every 0.1.0 claim: `docs/CLAIM-AUDIT.md`.
  Pre-registered test battery: `docs/PREREG.md`.

Honest limit of the new scheme: an *unanchored* chain proves only
internal consistency — anyone can forge a self-consistent chain from
scratch. Verification is only as strong as how you anchored the head.

## Measured (historical — Oracle aarch64, 2026-12-27, seeded, 100k ticks)

3 resources (caps 1 / 4 / 21), 12 bursty lanes, 0.1.0 code:

| policy | cap violations / 300k | utility vs oracle | reallocations |
|---|---|---|---|
| unconstrained greedy | 93,998 | 1.0000 | 100,000 |
| governor, deadband 0.1x cap | 0 | 0.9998 | 98,961 |
| governor, deadband 0.5x cap | 0 | 0.9632 | 50,052 |
| governor, deadband 1.0x cap | 0 | 0.9407 | 20,081 |

0.1.0 measured 58 ns/tick and ~2.5 MiB RSS for the bench. 0.2.0 makes
no timing claim: SHA-256 costs more than FNV-1a per tick, by design —
that is the price of a chain an auditor can trust. The invariants the
table rests on (0 violations; larger deadband ⇒ fewer reallocations)
are re-tested in 0.2.0's test suite.

Honest limit: at deadband 0.1x cap under bursty demand, snap timing
barely suppresses reallocation (98,961/100,000) — the deadband must be
sized to demand volatility, not chosen small for comfort.

## Use

```rust
use constraint_governor::{Governor, verify_certificate_chain};

let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
let certs = vec![g.tick(&[2.0, 3.0]), g.tick(&[1.0, 1.0])];
assert_eq!(certs[0].allocation, vec![1.0, 3.0]);
let anchor = g.head(); // record out-of-band
drop(g);
assert!(verify_certificate_chain(&certs, &anchor)); // offline audit
```

Runnable, narrated versions: `examples/basic_governor.rs`,
`examples/offline_audit.rs`. Agent-oriented guide: `AGENTS.md`.

## When NOT to use

- Resources are divisible and agents must not double-spend: `escrow-budget`,
  `linear-budget` (compile-time budget), `escrow-crdt` (replicated).
- You need optimal control over a horizon: `mpc-certified`.
- Demand forecasts matter more than caps: pair with `gbdt-core` upstream;
  this crate enforces feasibility, it does not predict.
- You need *signed* certificates (non-repudiation of the issuer):
  a hash chain binds history to an anchor, it does not authenticate
  who issued it. Anchor the head inside something signed.

## Near misses — where to look next

- Close but one slot, many bidders: `e-currency`.
- Close but when-to-check timing: `agent-perception`, `deadband-primitive`.
- Close but proof-carrying single decision: `proof-carrying-decision`.

## Goes with

`e-currency` (who gets the slot), `invariant-ledger` (audit trail),
`e-process` (is a lane's demand signal real?).

## Help improve / expand

Open invitations: (1) adaptive deadband sized from measured demand
volatility, same seeded harness; (2) fairness floors that rise under
starvation (counted, certified); (3) multi-box governor with escrow-crdt
replication. Keep violations at exactly 0 — that is the contract.

MIT. One dependency (`sha2` — 0.1.0's "zero dependencies" ended when
the chain had to become cryptographic; hand-rolling SHA-256 would be
worse). `#![forbid(unsafe_code)]`.
