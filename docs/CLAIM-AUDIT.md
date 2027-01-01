# Claim audit — constraint-governor 0.1.0 → 0.2.0 → 0.3.0

## 0.3.0 (2026-12-29): claims 0.2.0 made that did not hold

| # | 0.2.0 claim | 0.3.0 status |
|---|---|---|
| A | "Refusals are counted, never silent" | **was false**: counted only on reallocating ticks. Fixed; tested (`refusals_counted_inside_the_deadband`, bench asserts refusals = greedy violations) |
| B | "Reallocation is snap-timed (only when demand crosses a deadband boundary)" | **was false for demand above cap**: raw demand far above cap counted a reallocation every tick. Fixed; tested (`demand_pinned_above_cap_does_not_reallocate`) |
| C | "An auditor can verify" | **narrowed in 0.2.0's own docs to integrity**; 0.3.0 adds what an audit needs: configuration commitment, recorded demand, rule replay. Tested by `tests/tamper.rs` (every one-bit change, rehashed lies, forged consistent suffix) and golden vectors with an independent verifier |
| D | `cert.verify_against_anchor(&chain, &head)` checks this certificate | **was false**: it ignored `self`. Removed (migration table in CHANGELOG) |
| E | Allocation never exceeds cap / never below floor | held; still tested (unit test, bench, P7). Input that 0.2.0 mishandled (NaN, wrong length, floors above caps) is now rejected, tested |
| F | Historical Oracle table | still historical, labelled; a regenerated table from `examples/bench.rs` governs |


Every capability or number in 0.1.0's description, README, crate
docs and CONTRACT.md, marked for 0.2.0. Rule (Duet Round 6, Q3):
a claimed item ends **implemented + tested**, or the text is
narrowed to say so. Where a local build already carried the claim,
only a depth release pays — here the local build
(`~/workspace/oracle-decision-20261227/constraint-governor/`) was
byte-identical to the published 0.1.0, so *no* fuller certificate
implementation existed locally; 0.2.0 builds it.

| # | 0.1.0 claim (source) | 0.2.0 status |
|---|---|---|
| 1 | Allocation never exceeds cap, never below floor — "feasible by construction" (README, docs, CONTRACT) | Implemented (unchanged core) + tested: P7, 100k bursty ticks, `max_constraint_error()==0` |
| 2 | Snap-timed reallocation: only when demand crosses a deadband boundary (README, docs) | Implemented + tested: P7 deadband test |
| 3 | Refusals counted, never silent (README, docs, description) | Implemented + tested: doc example asserts exactly 1; P7 asserts >0 under over-cap demand |
| 4 | "Every tick carries a hash-chained certificate" (README) | Implemented, strengthened: SHA-256 chain, certificate carries allocation + counters + prev-hash link. Tested P1/P8/P9 |
| 5 | "A hash-chained certificate an auditor can verify" (crate docs) — **THE DEBT** | **PAID in 0.2.0.** Offline verifier `verify_certificate_chain(certs, anchored_head)` + `Certificate::verify_chain` / `verify_against_anchor`; no live governor needed. Tested P1–P5. In 0.1.0 this was false in two ways (FNV-1a, live-head-only `verify`) |
| 6 | "verify in nanoseconds" (crate docs) | Narrowed: 0.2.0 docs say verification is one SHA-256 per certificate — cheap, no nanosecond figure claimed (SHA-256 is slower than FNV-1a by design) |
| 7 | Measured table: greedy 93,998 cap violations / 300k; governor 0 at deadbands 0.1/0.5/1.0×cap, utility 0.9998/0.9632/0.9407, reallocations 98,961/50,052/20,081 (README) | Historical measurement (Oracle aarch64, 2026-12-27, paper-01 harness), labelled as such in the 0.2.0 README — not re-measured. The invariant it rests on (0 violations) IS re-tested (P7); the monotone pattern (larger deadband ⇒ fewer reallocations, lower utility) is re-tested qualitatively in `tests/prereg.rs` |
| 8 | "58 ns/tick … ~2.5 MiB RSS" (README) | Historical, labelled as 0.1.0/FNV-era measurement in 0.2.0 README; no 0.2.0 timing figure is claimed |
| 9 | "Zero dependencies" (README) | **No longer true, text changed:** 0.2.0 depends on `sha2` — a cryptographic chain cannot be had dependency-free without hand-rolling SHA-256, which would be worse. `#![forbid(unsafe_code)]` still holds |
| 10 | API in CONTRACT.md: `new/tick/allocation/refusals/reallocations/verify/max_constraint_error` | All present in 0.2.0. `verify` keeps its live-head meaning; offline verification is additional API. `Certificate` shape changed (breaking — hence 0.2.0, not 0.1.1) |
| 11 | "Honest limit: deadband 0.1×cap barely suppresses reallocation under bursty demand" (README) | Retained verbatim in spirit; consistent with P7 pattern test |

Note (not a 0.1.0 published claim): the GitHub repo's main branch
carried an unpublished UFC prototype (`src/ufc.rs`,
`examples/ufc_experiment.rs`) on top of 0.1.0. It is carried into
0.2.0 unchanged as `pub mod ufc`, so the repo and the crate stay
the same tree and no work is lost.

**Result: 11 claims audited; claim 5 (the debt) paid by
implementation; claims 6, 8, 9 narrowed in text; all others
implemented + tested in 0.2.0.**
