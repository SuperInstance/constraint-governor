# CONTRACT — constraint-governor
Role: cap/floor-feasible allocation, snap-timed. In: demand slice per tick. Out: allocation + Certificate.
Signatures: `Governor::new(caps, floors, deadband_frac)`, `tick(&[f64]) -> Certificate`, `allocation() -> &[f64]`, `refusals()`, `reallocations()`, `verify(&Certificate) -> bool`, `max_constraint_error() -> f64`.
Invariants: allocation within [floor, cap] always; refusals counted; certificate chain verifies.
Not: prediction, divisible-budget double-spend (escrow-budget), horizon-optimal control (mpc-certified).
