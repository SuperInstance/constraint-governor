# constraint-governor

Cap/floor-feasible governor for scarce fleet resources (publish slots, GPU
slices, download bandwidth), with a certificate chain an auditor can
verify offline.

* **Feasible by construction.** Allocation never exceeds a cap and never
  drops below a floor, at any tick.
* **Snap-timed reallocation.** The governor moves only when some
  resource's target leaves a deadband of `deadband_frac × cap` around its
  current allocation; then every resource moves to its target at once.
* **Counted refusals.** Every resource-tick whose demand exceeds the cap
  is counted and flagged in that tick's certificate.
* **Certificates an auditor can verify.** Each tick's certificate records
  the demand, the allocation, the flags and the running totals, chained
  with SHA-256 from a genesis digest that commits to the configuration.
  With the configuration, the log and one anchored head, an auditor checks
  without the governor that nothing was altered, dropped, reordered or
  inserted, that every allocation was feasible, and that replaying the
  rule on the recorded demand reproduces every allocation, flag and
  total. A one-bit change is reported at the certificate that carries it.

```toml
[dependencies]
constraint-governor = "0.3"
```

## Use

```rust
use constraint_governor::{verify_chain, Governor};

let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
let cert = g.tick(&[2.0, 3.0]); // demand above cap on resource 0
assert_eq!(g.allocation(), &[1.0, 3.0]);
assert_eq!(g.refusals(), 1);
assert!(g.verify(&cert)); // the live head, checked by the governor itself

// Offline, by someone else: configuration + certificates + anchored head.
let anchor = g.head();
let report = verify_chain(g.config(), [&cert], &anchor).unwrap();
assert_eq!(report.refusals, 1);
```

Runnable, narrated versions: `examples/basic_governor.rs`,
`examples/offline_audit.rs`. Agent-oriented guide: `AGENTS.md`.

### Audit a log from the command line

The governor's host appends `format!("{cert}\n")` to a text log that
starts with `log_header(config)`, and periodically *anchors* its head
(`g.head()`, printed as `TICK:HASH`) somewhere it cannot rewrite later:
a signed log line, a ticket, a git commit, another machine.

```console
$ cargo run --example record -- governor.log
wrote governor.log
anchor this head: 1000:85087c7f…
$ cargo run --example audit -- governor.log 1000:85087c7f…
OK 1000 certificates, head 1000:85087c7f…, 420 refusals, 135 reallocations
$ # change one character on line 500, then:
$ cargo run --example audit -- governor.log 1000:85087c7f…
FAIL line 500: certificate #497 (tick 498): record altered: its fields hash to 234789d0…
```

`SPEC.md` gives the byte layout and the rule, so a verifier can be
written without this crate. `tools/spec_verify.py` is one, about 40 lines of
standard-library Python written from the spec; it accepts the golden log
in `tests/vectors/` and rejects it after a one-character change.

## What the certificate proves, and what it does not

| an auditor with the log and an anchored head learns | |
|---|---|
| the log is the history that was anchored (no record altered, dropped, repeated, reordered or inserted; a different consistent history is rejected) | yes, unless SHA-256 collides |
| every allocation lay in `[floor, cap]` | yes |
| the governor followed its rule on the recorded demand | yes, by replay |
| the recorded demand is what the lanes actually asked for | **no**: a dishonest host can feed false demand |
| anything after the last anchor | only consistency: anchor often |

Without an anchor, a verified chain is only *consistent*: whoever controls
the log could have replaced it with another consistent history. The tests
include exactly that forgery, and only the anchor catches it.

## Measured

`cargo run --release --example bench` regenerates this table. Seeded
harness, 100,000 ticks: 3 resources (caps 1 / 4 / 21, floors 0 / 0.5 /
1), 12 on/off burst lanes (4 per resource) whose bursts reach twice the
cap. Utility is demand served within the caps, relative to an oracle
that reallocates every tick. Every column but the two timings is
deterministic; timings from an Intel Xeon 2.1 GHz container, rustc 1.100,
2026-12-29:

| policy | cap violations / 300,000 | utility vs oracle | reallocations | refusals | ns/tick | audit ns/record |
|---|---|---|---|---|---|---|
| unconstrained greedy | 3,158 | 1.0000 | 100,000 | – | – | – |
| governor, deadband 0.05× cap | 0 | 0.9997 | 61,635 | 3,158 | 345 | 231 |
| governor, deadband 0.1× cap | 0 | 0.9978 | 59,503 | 3,158 | 298 | 223 |
| governor, deadband 0.25× cap | 0 | 0.9497 | 40,433 | 3,158 | 256 | 222 |
| governor, deadband 0.5× cap | 0 | 0.7495 | 10,556 | 3,158 | 259 | 225 |

The refusal count equals greedy's violation count by construction (both
count demand above cap), and the bench asserts it.

Honest limits, from this table:

* **Snap timing barely helps under bursty demand at small deadbands.**
  Going from 0.1× to 0.05× cap changes reallocations by 4%. Size the
  deadband to demand volatility, not small for comfort.
* **Wide deadbands cost utility fast** here: 0.5× cap serves 75% of what
  the oracle serves. A deadband of `(cap − floor)/cap` or more can never
  be crossed, so a configuration in which no resource can cross is
  rejected (`ConfigError::DeadbandFreezes`).
* **The certificate is the cost.** A tick costs about 0.3–0.4 µs here,
  most of it SHA-256 and the certificate's two vectors. If that matters,
  call the governor less often, not with a weaker hash.

### Historical (0.1.0, Oracle aarch64, 2026-12-27; not reproducible here)

0.1.0 and 0.2.0 quoted this table. Its harness is not in the crate, it
ran 0.1.0's FNV chain, and it used the rule before 0.3.0's fixes
(reallocation compared raw demand, so demand pinned above a cap counted
a "reallocation" every tick; refusals were counted only on reallocating
ticks). Kept for the record; the table above governs.

| policy | cap violations / 300k | utility vs oracle | reallocations |
|---|---|---|---|
| unconstrained greedy | 93,998 | 1.0000 | 100,000 |
| governor, deadband 0.1x cap | 0 | 0.9998 | 98,961 |
| governor, deadband 0.5x cap | 0 | 0.9632 | 50,052 |
| governor, deadband 1.0x cap | 0 | 0.9407 | 20,081 |

0.1.0 measured 58 ns/tick and about 2.5 MiB RSS for that bench. The
1.0× row is now a rejected configuration: under the clamped-target rule
no resource could ever cross it.

## Versions

* **0.1.0**: FNV-1a chain; `verify()` checked only the live head.
* **0.2.0**: SHA-256 chain over tick, allocation and the two counters,
  offline `verify_certificate_chain(&certs, &anchor)`. It proved a history
  was intact, not that the governor followed its rule: the chain did not
  commit to the configuration or the demand, so a host that rehashed a
  chain with infeasible or off-rule allocations was caught only by the
  anchor, and nothing checked the decisions themselves.
* **0.3.0**: the chain commits to the configuration (genesis digest) and
  records demand and per-resource refusal flags; the verifier replays the
  rule and reports the first failing certificate. Two rule fixes (refusals
  counted on every over-cap tick; reallocation compares the clamped
  target), input validation, `SPEC.md` format 3, golden vectors, an
  independent Python verifier. Migration table in `CHANGELOG.md`.

## API

| item | does |
|---|---|
| `Governor::new(caps, floors, deadband)` / `try_new` / `from_config` | start at the floors; `new` panics on an invalid configuration, `try_new` returns `ConfigError` |
| `tick(&demand) -> Certificate` / `try_tick` | one tick; `tick` panics on wrong-length or non-finite demand, `try_tick` returns `DemandError` and changes nothing |
| `allocation()`, `refusals()`, `reallocations()`, `ticks()`, `max_constraint_error()` | state; the last is `0.0` by construction |
| `head() -> ChainHead`, `head_hex()`, `verify(&cert)` | the current head to anchor (`head_hex` is its hash alone); whether `cert` is the intact live head |
| `Verifier::new(config)` / `resume(config, &trusted)`, `push(&cert)`, `finish(&anchor)` | streaming offline audit, from genesis or from a trusted certificate; the first failure is reported with its position |
| `verify_chain(config, certs, anchor)` | the same in one call |
| `log_header`, `parse_log`, `audit_log(text, anchor)` | the text log; `audit_log` reports failures by line |
| `Certificate` (`Display`/`FromStr`, `hash_hex()`, `prev_hash_hex()`), `ChainHead` (`TICK:HASH`), `Digest` (hex) | records and their text forms |
| `ufc` | research prototype: undeclared-failure detectors, counted beside refusals, never summed with them (`examples/ufc_experiment.rs`) |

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
replication; (4) a verifier in another language, checked against
`tests/vectors/`. Keep violations at exactly 0: that is the contract.

MIT. One dependency (`sha2`, RustCrypto; 0.1.0's "zero dependencies"
ended when the chain had to become cryptographic). `#![forbid(unsafe_code)]`.
MSRV 1.70, checked.
