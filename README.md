# constraint-governor

Constraint-aware always-on governor for scarce fleet resources: publish
slots, GPU slices, download bandwidth. Feasible set in the construction —
allocation never exceeds cap, never drops below floor. Reallocation is
snap-timed (only when demand crosses a deadband boundary). Refusals are
counted, never silent. Every tick carries a hash-chained certificate.

## Measured (Oracle aarch64, 2026-12-27, seeded, 100k ticks)

3 resources (caps 1 / 4 / 21), 12 bursty lanes:

| policy | cap violations / 300k | utility vs oracle | reallocations |
|---|---|---|---|
| unconstrained greedy | 93,998 | 1.0000 | 100,000 |
| governor, deadband 0.1x cap | 0 | 0.9998 | 98,961 |
| governor, deadband 0.5x cap | 0 | 0.9632 | 50,052 |
| governor, deadband 1.0x cap | 0 | 0.9407 | 20,081 |

58 ns/tick on one Ampere core; ~2.5 MiB RSS for the whole bench. An
always-on governor for a small CPU box costs nothing measurable.

Honest limit: at deadband 0.1x cap under bursty demand, snap timing
barely suppresses reallocation (98,961/100,000) — the deadband must be
sized to demand volatility, not chosen small for comfort.

## Use

```rust
use constraint_governor::Governor;
let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
let cert = g.tick(&[2.0, 3.0]);
assert_eq!(g.allocation(), &[1.0, 3.0]);
assert!(g.verify(&cert));
```

## When NOT to use

- Resources are divisible and agents must not double-spend: `escrow-budget`,
  `linear-budget` (compile-time budget), `escrow-crdt` (replicated).
- You need optimal control over a horizon: `mpc-certified`.
- Demand forecasts matter more than caps: pair with `gbdt-core` upstream;
  this crate enforces feasibility, it does not predict.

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

MIT. Zero dependencies. `#![forbid(unsafe_code)]`.

## UFC prototype (programme 3b, 2026-12-27)

`src/ufc.rs` implements the Undeclared Failure Counter from design v1:
residual-cluster, anomalous-silence, and retroactive-refusal detectors
that count candidate undeclared-constraint failures beside — never
summed with — this governor's refusals. Seeded experiment:
`cargo run --release --example ufc_experiment`. Results, verdicts
against the pre-stated kill criteria, and the negatives in full:
`constraint-native-papers/experiments/ufc-prototype/`.
