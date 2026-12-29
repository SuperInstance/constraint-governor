# constraint-governor

Cap/floor-feasible governor for scarce fleet resources (publish slots, GPU
slices, download bandwidth), with a certificate chain an auditor can
verify offline.

![One tick: demand is clamped to a target, compared with the allocation already given, snapped or held, and certified on a hash chain the verifier replays](docs/figures/rule.svg)

**What it is for.** One always-on process hands out a few scarce resources
to many lanes, tick by tick. Every allocation must stay inside hard limits,
the allocation should not thrash every time demand wobbles, unmet demand
must be counted rather than quietly clipped, and someone who does not trust
the process must be able to check afterwards, from a log, that it did all
of this.

**What it is not.** It does not forecast demand, optimise over a horizon,
split a divisible budget between agents, or prove that the demand it was
fed was real. Its certificate chain proves integrity and rule-following
against an *anchored* head, not who wrote it (a hash chain is not a
signature). See [What this version does and does not do](#what-this-version-does-and-does-not-do).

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

## The idea, from intuition to equations

### The intuition

Think of a thermostat with a dead zone. It does not switch the heating on
and off every time the temperature flickers; it waits until the room has
moved far enough from what it last set, then acts. The governor does the
same with resources: it holds the allocation it last gave out until the
demand, cut to what the limits allow, has moved more than a fixed margin
away from it, and then resets everything at once. Two details make it
trustworthy. The margin is measured from what it *last gave out*, not from
the previous reading, so a slow creep cannot sneak past it. And every tick
writes a receipt chained to the one before, so a log can be checked later
the way a bank statement is checked against a balance you wrote down at
the time.

### Definitions

For `n` resources and ticks `t = 1, 2, …`:

* `cap[r]` and `floor[r]`, with `0 ≤ floor[r] ≤ cap[r]` (units of the
  resource); `δ = deadband_frac ≥ 0`, a fraction of the cap.
* `d_t[r]`, the demand at tick `t`: a finite real, one per resource.
* The **target** `τ_t[r] = clamp(d_t[r], floor[r], cap[r])`: demand raised
  to the floor, then cut to the cap (`rule::target`, written with explicit
  comparisons so every implementation picks the same `-0.0` or `0.0`).
* The **allocation** `a_t[r]`, with `a_0 = floor`. It is the last value the
  governor *sent*.
* **Refused**: `ρ_t[r] = [d_t[r] > cap[r]]`. **Reallocated**:
  `R_t = [∃ r: |τ_t[r] − a_{t−1}[r]| > δ·cap[r]]`.
* The rule (`rule::decide`): if `R_t` then `a_t = τ_t` for every resource,
  else `a_t = a_{t−1}`. Totals: `Σρ` and `ΣR`.
* **Certificate** `c_t` (SPEC.md, chain format 3): tick, `prev`, demand,
  allocation, refused flags, `R_t`, both totals and
  `h_t = H(tag ‖ prev ‖ fields)` with SHA-256. `prev` of the first
  certificate is the **genesis digest** `G = H(caps, floors, δ)`.
* An **anchor** is a head `(T, h_T)` recorded somewhere the governor's host
  cannot rewrite later.

In the fleet's terms ("The mathematics under the fleet", structures 3 and
10): the allocation is a deadband *anchored at the last value sent*, and
the log is a hash-chained tape with an anchored head whose replay
localises the first wrong record.

### The precise statements

**1. Feasibility.** For every tick and resource, `floor[r] ≤ a_t[r] ≤ cap[r]`.
*Proven.* `a_0 = floor` is feasible, and `a_t` is either `a_{t−1}` or `τ_t`,
which lies in `[floor, cap]` by the clamp, since `floor ≤ cap`. Induction
on `t`. *Tested*: 0 cap violations in 300,000 resource-ticks at every
deadband (Table 1), the unit tests, and the verifier's bounds check on
every certificate it reads.

**2. The deadband is anchored, so tracking error is bounded.** After every
tick, `|a_t[r] − τ_t[r]| ≤ δ·cap[r]` for every resource. *Proven.* If the
tick reallocates, the error is 0. If not, no resource crossed, which is
exactly the bound. *Tested*: the worst `|alloc − target|` over 300,000
resource-ticks equals the deadband at all four settings (Table 1), so the
bound is reached and cannot be tightened.

This is the fleet doc's Proposition 4 ("deadbands must be anchored"), and
this crate agrees with it: `decide` compares the target with the current
allocation, the last value sent. A deadband that compares each demand with
the previous demand has no such bound. Under a ramp of 0.04 per tick
against a band of 1.0, every step is under the band, so that rule never
moves and its error grows to the whole range (Table 2, figure below).

![Under slow drift the anchored governor steps every 26 ticks and stays within 1 of the target; a consecutive-compare deadband never moves and ends 10 behind](docs/figures/drift.svg)

The anchor must also live in the *same space* as the value sent. 0.2.0
compared the raw demand with the allocation. Demand pinned above a cap can
never be reached by an allocation that stops at the cap, so that test
tripped on every tick: 100 "reallocations" in 100 ticks of pinned demand,
against 1 for 0.3.0, which compares the clamped target (Table 2b).

**3. The shortfall per resource-tick is bounded by the deadband.** The
demand an every-tick oracle serves and the governor does not,
`min(d, cap) − min(a, d)`, is at most `δ·cap` on every resource-tick.
*Proven* from statement 2: the shortfall is positive only when
`a < min(d, cap) = τ`, and then it is at most `τ − a ≤ δ·cap`. *Tested*:
the worst shortfall equals the deadband at all four settings (Table 1).
It bounds each tick, not the total; the total depends on how often demand
sits above the allocation, which is why utility falls from 0.9978 to
0.7495 between 0.1 and 0.5 of cap.

**4. Refusals are counted whatever the deadband.** `Σρ` counts every
resource-tick with demand above cap, on quiet and reallocating ticks
alike, so it does not depend on `δ`. *Read from code* (`decide` computes
`refused` apart from the deadband test) and *tested*: 3,158 at every
deadband, equal to the unconstrained policy's cap violations, which the
bench and the proving ground assert.

**5. Fewer reallocations with a wider deadband.** *Observed, not proven.*
Reallocations fall from 61,635 to 10,556 as the deadband goes from 0.05
to 0.5 of cap on this harness, and `tests/prereg.rs` checks the order
qualitatively. Snapping every resource when any one crosses couples the
resources, and nothing here rules out a trace on which a wider deadband
reallocates more.

![A 120-tick window of resource 1: the allocation holds inside its band and snaps when the target leaves it](docs/figures/window.svg)

The window above is real output (resource 1, ticks 2,378 to 2,497 of the
harness). Some steps happen when this resource's own target leaves its
band; others happen because another resource crossed and every resource
snapped with it.

**6. The chain proves the anchored history, and replay proves the rule.**
If `verify_chain(config, log, anchor)` accepts, then, unless SHA-256 has a
collision, the log is exactly the history whose head was anchored, it
starts from this configuration's genesis, every allocation is feasible,
and each certificate's allocation, flags and totals are what `decide` gives
on its recorded demand. *Proof sketch.* The last certificate's hash equals
the anchor; its hash covers its fields and `prev`, so any other record
with the same hash is a collision; `prev` then pins the record before it,
and so on back to `G`, which pins the configuration. Checks 6 and 7 of the
verifier (SPEC.md) are the feasibility and replay claims, applied to each
pinned record. *Tested*: Table 3 and `tests/tamper.rs`.

**7. The first failure is reported where it first becomes visible.** A
record changed without recomputing its hash fails its own hash check, at
its own position. A record changed and *rehashed* fails replay at its own
position if the change alters what the rule decides; if it does not (a
demand nudged by 1% of cap that leaves every decision the same), the
record is self-consistent and the next record's `prev` no longer matches,
so it is reported one position later. *Read from code and tested* on
43,999 tampered logs, 0 accepted (Table 3).

![The chain from genesis to an anchored head, and where the verifier reported each tampered log](docs/figures/chain.svg)

**8. Without an anchor, a verified chain is only consistent.** A second
governor fed different demand writes a chain in which every record passes
every per-record check. Only the anchored head rejects it. *Tested* on
three forgeries (Table 4). This is the fleet rule that an unanchored chain
is reported as unanchored, never as passed.

### A worked example

The quick start has caps `[1, 4]`, floors `[0, 0.5]`, `δ = 0.1` and starts
at `a_0 = [0, 0.5]`. Demand `[2.0, 3.0]` gives targets
`τ = [clamp(2, 0, 1), clamp(3, 0.5, 4)] = [1, 3]`. Resource 0 is 1 away
from its allocation, more than `0.1 × 1`, so the tick reallocates and
`a_1 = [1, 3]`. Its demand 2 is above its cap 1, so it is refused. A next
demand of `[0.95, 3.3]` has targets 0.05 and 0.3 away from the allocation,
inside the bands 0.1 and 0.4, so nothing moves. Then `[0.95, 3.5]` puts
resource 1 exactly 0.5 away, more than 0.4, and both resources snap,
including resource 0, which had not crossed:

```rust
use constraint_governor::Governor;

let mut g = Governor::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1);
let c1 = g.tick(&[2.0, 3.0]);
assert!(c1.reallocated && c1.refused == [true, false]);
let c2 = g.tick(&[0.95, 3.3]); // both targets inside their bands
assert!(!c2.reallocated);
assert_eq!(g.allocation(), &[1.0, 3.0]);
let c3 = g.tick(&[0.95, 3.5]); // resource 1 crosses; everyone snaps
assert!(c3.reallocated);
assert_eq!(g.allocation(), &[0.95, 3.5]);
assert_eq!((g.refusals(), g.reallocations()), (1, 2));
```

## Measured

`cargo run --release --example proving_ground` prints every table in this
section. Table 1 uses the bench's seeded harness unchanged: 100,000 ticks,
3 resources (caps 1 / 4 / 21, floors 0 / 0.5 / 1), 12 on/off burst lanes
(4 per resource) whose bursts reach twice the cap. Utility is demand served
within the caps, relative to an oracle that reallocates every tick. Gap and
shortfall are per resource-tick, in units of that resource's cap. Every
number in these tables is deterministic.

| policy | cap violations / 300,000 | utility vs oracle | reallocations | refusals | worst \|alloc − target\| | worst shortfall |
|---|---|---|---|---|---|---|
| unconstrained greedy | 3,158 | 1.0000 | 100,000 | – | – | – |
| governor, deadband 0.05× cap | 0 | 0.9997 | 61,635 | 3,158 | 0.0500 | 0.0500 |
| governor, deadband 0.1× cap | 0 | 0.9978 | 59,503 | 3,158 | 0.1000 | 0.1000 |
| governor, deadband 0.25× cap | 0 | 0.9497 | 40,433 | 3,158 | 0.2500 | 0.2500 |
| governor, deadband 0.5× cap | 0 | 0.7495 | 10,556 | 3,158 | 0.5000 | 0.5000 |

The refusal count equals greedy's violation count by construction (both
count demand above cap), and the bench asserts it.

![Utility, reallocations and worst shortfall against the deadband](docs/figures/tradeoff.svg)

**Timing.** `cargo run --release --example bench` runs the same harness
with timings. On an Intel Xeon 2.1 GHz container, rustc 1.100, 2026-12-29,
a tick cost 282 to 346 ns and an audited record 203 to 254 ns across the
four deadbands. Timings vary by run and machine; the bench's other
columns equal Table 1.

Honest limits, from this table:

* **Snap timing barely helps under bursty demand at small deadbands.**
  Going from 0.1× to 0.05× cap changes reallocations by 4%. Size the
  deadband to demand volatility, not small for comfort.
* **Wide deadbands cost utility fast** here: 0.5× cap serves 75% of what
  the oracle serves. A deadband of `(cap − floor)/cap` or more can never
  be crossed, so a configuration in which no resource can cross is
  rejected (`ConfigError::DeadbandFreezes`).
* **The certificate is the cost.** A tick costs about 0.3 µs here, most of
  it SHA-256 and the certificate's vectors. If that matters, call the
  governor less often, not with a weaker hash.

**Slow drift** (Table 2): one resource, cap 10, floor 0, deadband 0.1× cap
(1.0). Demand rises 0.04 per tick for 250 ticks, then holds at 10; 300
ticks. The baseline is written in the proving ground, not in the crate.

| deadband compares | reallocations | worst \|alloc − target\| | \|alloc − target\| at tick 300 |
|---|---|---|---|
| target with current allocation (this crate) | 9 | 1.00 | 0.64 |
| demand with previous demand (baseline) | 0 | 10.00 | 10.00 |

**Demand pinned at 1.5× cap** (Table 2b): one resource, cap 10, floor 0,
deadband 0.1× cap, 100 ticks. 0.3.0 counts 100 refusals either way.

| deadband compares | reallocations |
|---|---|
| clamped target with current allocation (0.3.0) | 1 |
| raw demand with current allocation (0.2.0) | 100 |

**Tamper campaign** (Table 3): a 40-certificate chain (deadband 0.1, seed
7), anchored at its head; each case is one tampered log audited by
`verify_chain`. Positions are 0-based; for the last certificate, "the next
one" is the anchor check.

| change | cases | reported at the changed certificate | reported at the next one | reported elsewhere | accepted |
|---|---|---|---|---|---|
| one bit flipped in any field (hash not recomputed) | 43,680 | 43,680 | 0 | 0 | 0 |
| allocation changed, hash recomputed | 120 | 120 | 0 | 0 | 0 |
| demand nudged by 1% of cap, hash recomputed | 120 | 41 | 79 | 0 | 0 |
| one certificate dropped | 40 | 40 | 0 | 0 | 0 |
| two neighbours swapped | 39 | 39 | 0 | 0 | 0 |

**What the anchor adds** (Table 4). "Per-record checks only" pushes every
certificate through `Verifier::push` with no anchor; "with the anchored
head" is `verify_chain` against the head recorded when the honest chain
was issued. Each "different history" is real output of a second governor
that saw the true demand up to position k and demand 1% of cap higher
after it.

| log presented | per-record checks only | with the anchored head |
|---|---|---|
| the honest chain | consistent | verified (40 certificates) |
| a different history from position 1 on | consistent | rejected: chain does not end at the anchor |
| a different history from position 20 on | consistent | rejected: chain does not end at the anchor |
| a different history from position 39 on | consistent | rejected: chain does not end at the anchor |
| the honest chain without its last certificate | consistent | rejected: chain does not end at the anchor |
| the honest chain, audited with deadband 0.25 | rejected at position 0 | rejected at position 0: broken link |

### Historical (0.1.0, Oracle aarch64, 2026-12-27; not reproducible here)

0.1.0 and 0.2.0 quoted this table. Its harness is not in the crate, it
ran 0.1.0's FNV chain, and it used the rule before 0.3.0's fixes
(reallocation compared raw demand, so demand pinned above a cap counted
a "reallocation" every tick; refusals were counted only on reallocating
ticks). Kept for the record; the tables above govern.

| policy | cap violations / 300k | utility vs oracle | reallocations |
|---|---|---|---|
| unconstrained greedy | 93,998 | 1.0000 | 100,000 |
| governor, deadband 0.1x cap | 0 | 0.9998 | 98,961 |
| governor, deadband 0.5x cap | 0 | 0.9632 | 50,052 |
| governor, deadband 1.0x cap | 0 | 0.9407 | 20,081 |

0.1.0 measured 58 ns/tick and about 2.5 MiB RSS for that bench. The
1.0× row is now a rejected configuration: under the clamped-target rule
no resource could ever cross it.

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
include exactly that forgery, and only the anchor catches it (Table 4).

## Refusals and undeclared failures: two counts, never one sum

The `ufc` module is a research prototype outside the 0.3.0 contract. It
looks for constraints nobody declared: regions where accepted work quietly
degrades (residual clusters, confirmed by a fresh probe), accepted demand
that history says should have been refused (shadow refusals), and past
work that would be refused now (retroactive refusals). It keeps each of
these in its own counter and never adds them to the refusal count.

That separation is the fleet's information order again. A refusal is a
certified fact: the recorded demand was above the declared cap. A UFC
event is a *candidate*, inferred from statistics and a noisy probe. Adding
the two would turn a count of what is known into a count of what is known
plus what is suspected, and the sum could be read as neither. The fleet
doc states the same rule for certificates: never summed, combined only by
a named rule.

`cargo run --release --example ufc_experiment` runs the pre-registered
experiment (kill criteria fixed in the example before it ran) and prints
its results as JSON. On this version: 0 false clusters in 100,000 clean
ticks; an injected hidden constraint flagged 600 to 800 ticks after onset
in all 8 seeds, with 128 confirmed clusters and 0 false ones; 100 of 100
injected derates caught by the retroactive detector, with 0 events in 20
controls; workaround-loop AUC 0.9722 on 600 planted and 600 organic
episodes. All three verdicts: SURVIVES. The shadow-refusal detector has no
pre-stated budget and fired 579 times in the 100,000 clean ticks (see the
list below).

## When to reach for it

- **A few scarce resources, many requesters, hard limits.** Publish slots,
  GPU slices, bandwidth: anything where "never over the cap, never under
  the floor" is a contract and a thrashing allocation costs something.
- **Someone else must be able to check you.** An operator, a customer or
  another agent gets the configuration, the log and an anchored head, and
  checks without trusting your process; `tools/spec_verify.py` shows it
  can be done without Rust.
- **You want unmet demand on the record.** Every over-cap resource-tick is
  counted and flagged, so scarcity shows up as a number, not as silence.

**Look elsewhere** for divisible budgets that agents must not double-spend
(`escrow-budget`, `linear-budget`, `escrow-crdt`), for optimal control over
a horizon (`mpc-certified`), for demand forecasting (pair with `gbdt-core`
upstream), or for signed, non-repudiable records (anchor the head inside
something signed).

**Cost.** One tick is O(n) in the number of resources plus one SHA-256
over `17n + 111` bytes (SPEC.md's record layout), and allocates the
certificate's demand, allocation and flag vectors; about 0.3 µs for n = 3
on the machine above. Auditing costs the same per record. The governor
holds O(n) state; the log grows by one line per tick. Needs `std`; one
dependency (`sha2`).

## How it fits the fleet

In the terms of "The mathematics under the fleet":

* **Structure 3, deadbands that act against the last value sent.** The
  allocation is the anchor, which is what Proposition 4 requires;
  statement 2 above is that proposition for this crate, with the bound
  measured to be tight.
* **Structure 10, hash-chained tapes with anchored heads.** Format 3 binds
  the configuration (genesis), the order (`prev`) and every decision
  (replay); a flipped bit is reported at the record that holds it, and an
  unanchored chain is only consistent (statements 6 to 8).
* **The information order.** Refusals are counted, never clamped away, and
  UFC candidates are counted beside them, never summed with them.

It meshes with `e-currency` (who gets the slot), `invariant-ledger` (audit
trail) and `e-process` (is a lane's demand signal real?).

## What this version does and does not do

Checked against 0.3.0 (commit `5b83a37`) on 2026-12-29 with the proving
ground, the UFC experiment and the tests.

1. **It cannot record "could not look".** Demand must be a finite number
   for every resource (`try_tick` rejects NaN and wrong lengths and
   changes nothing). A lane that did not report has to be given some
   number by the host, and a host that writes 0 makes "not reporting" look
   like "no demand" in a chain that then verifies. The fleet rule is that
   could-not-look is not zero; here keeping it so is the host's job.
2. **The deadband bound is per tick, not per run.** Statement 3 bounds
   each resource-tick's shortfall by `δ·cap`; total utility can still fall
   far (0.7495 at 0.5× cap), because the bound is reached on many ticks.
3. **Fewer reallocations with a wider deadband is observed, not proven**
   (statement 5).
4. **The UFC prototype is not wired to the governor.** `ufc` runs on its
   own simulated environment (`ufc::SimEnv`, 12 regions, cap 10) and never
   reads a `Governor` or a `Certificate`. "Counted beside refusals" holds
   for its own counters; nothing in the crate yet places UFC counts beside
   a live governor's `refusals_total`.
5. **The shadow-refusal detector is noisy and unbudgeted.** It counted 579
   shadow refusals on 100,000 clean ticks and 703 in 20 control trials;
   the pre-registered kill criteria cover the other two detectors and the
   workaround score only.
6. **Recorded demand is trusted.** As the table above says, the chain
   proves the rule was followed on the demand recorded, not that the
   demand was real.

The previous README's claims all hold. Its timing columns came from an
earlier run (259 to 345 ns per tick); this README gives this run's range
and the bench command instead of fixed timing columns.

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
| `ufc` | research prototype: undeclared-failure detectors, counted beside refusals, never summed with them (`examples/ufc_experiment.rs`); runs on its own simulated environment |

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

## Reproduce the numbers and figures

```sh
cargo test                                        # unit, tamper, pre-registered, vector and README tests
cargo run --release --example proving_ground      # every table in this README
cargo run --release --example bench               # Table 1 again, with timings
cargo run --release --example ufc_experiment      # the UFC results (JSON on stdout)
python3 docs/figures/make_figures.py              # redraw every figure from the proving ground
python3 tools/spec_verify.py tests/vectors/chain-v3.log 6:ed350f52e4e30f9aa66537834444779b6a69e9dd125daefcb29c255704d7684e
```

The figure script needs only the Python standard library;
`docs/figures/svgkit.py` draws the SVGs.

## Help improve / expand

Open invitations: (1) adaptive deadband sized from measured demand
volatility, same seeded harness; (2) fairness floors that rise under
starvation (counted, certified); (3) multi-box governor with escrow-crdt
replication; (4) a verifier in another language, checked against
`tests/vectors/`. Keep violations at exactly 0: that is the contract.

## References

Cited from memory, not re-checked against the papers.

- R. D. Luce. Semiorders and a theory of utility discrimination. *Econometrica* 24(2), 178–191, 1956. (Indifference is not transitive, which is why a deadband must be anchored.)
- M. Miśkowicz. Send-on-delta concept: an event-based data reporting strategy. *Sensors* 6(1), 49–63, 2006.
- K. J. Åström, B. Bernhardsson. Comparison of Riemann and Lebesgue sampling for first order stochastic systems. *Proc. IEEE Conference on Decision and Control*, 2002.
- P. Tabuada. Event-triggered real-time scheduling of stabilizing control tasks. *IEEE Trans. Automatic Control* 52(9), 1680–1685, 2007.
- S. Haber, W. S. Stornetta. How to time-stamp a digital document. *J. Cryptology* 3(2), 99–111, 1991.
- S. A. Crosby, D. S. Wallach. Efficient data structures for tamper-evident logging. *USENIX Security Symposium*, 2009.
- NIST FIPS 180-4, Secure Hash Standard.
- "The mathematics under the fleet" (SuperInstance, 2026-12-29): structures 3 and 10, Proposition 4, the information order.

MIT. One dependency (`sha2`, RustCrypto; 0.1.0's "zero dependencies"
ended when the chain had to become cryptographic). `#![forbid(unsafe_code)]`.
MSRV 1.70, checked.
