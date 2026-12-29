# CONTRACT — constraint-governor 0.2.0
Role: cap/floor-feasible allocation, snap-timed. In: demand slice per tick. Out: allocation + Certificate.
Signatures: `Governor::new(caps, floors, deadband_frac)`, `tick(&[f64]) -> Certificate`, `allocation() -> &[f64]`, `refusals()`, `reallocations()`, `verify(&Certificate) -> bool` (live head only), `head() -> [u8; 32]`, `max_constraint_error() -> f64`; free fn `verify_certificate_chain(&[Certificate], &[u8; 32]) -> bool` (offline, anchored).
Certificate (0.2.0): `{ tick, allocation, refusals, reallocations, prev_hash: [u8;32], hash: [u8;32] }` — SHA-256 chain over domain `constraint-governor-cert-v2`, genesis prev_hash all-zero.
Invariants: allocation within [floor, cap] always; refusals counted; certificate chain verifies offline against the head anchored at issue time; forged/reordered/truncated histories fail verification.
Not: prediction, divisible-budget double-spend (escrow-budget), horizon-optimal control (mpc-certified), issuer authentication (a hash chain is not a signature).
