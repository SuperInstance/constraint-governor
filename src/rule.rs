//! The decision rule, written once and used by both the governor and the
//! verifier's replay, so the two cannot drift apart.

use crate::config::Config;

/// What one tick decides, given the configuration, the current allocation
/// and a validated demand vector.
pub(crate) struct Decision {
    pub(crate) reallocated: bool,
    pub(crate) refused: Vec<bool>,
}

/// The target of resource `r` for demand `d`: demand raised to the floor,
/// then cut to the cap. Always in `[floor, cap]` because `floor <= cap`.
///
/// Written with explicit comparisons rather than `f64::max`/`min`, whose
/// result for `-0.0` against `0.0` is unspecified: the verifier compares
/// allocations bit for bit, so every implementation must pick the same
/// zero. Ties keep the floor (or the cap), as `SPEC.md` states.
pub(crate) fn target(config: &Config, r: usize, d: f64) -> f64 {
    let (floor, cap) = (config.floors()[r], config.caps()[r]);
    let raised = if d > floor { d } else { floor };
    if raised > cap {
        cap
    } else {
        raised
    }
}

/// Decide one tick and apply it to `alloc`.
///
/// * A resource is **refused** when its demand exceeds its cap. Every such
///   resource-tick is counted, whether or not the tick reallocates.
/// * The tick **reallocates** when some resource's target differs from its
///   current allocation by more than `deadband_frac * cap` (a deadband
///   crossing). Then every resource moves to its target at once.
///   Otherwise nothing moves.
///
/// `demand` must already be validated: finite, one value per resource.
pub(crate) fn decide(config: &Config, alloc: &mut [f64], demand: &[f64]) -> Decision {
    let caps = config.caps();
    let refused: Vec<bool> = demand.iter().zip(caps).map(|(d, c)| d > c).collect();
    let reallocated = demand
        .iter()
        .enumerate()
        .any(|(r, &d)| (target(config, r, d) - alloc[r]).abs() > config.deadband_frac() * caps[r]);
    if reallocated {
        for (r, (a, &d)) in alloc.iter_mut().zip(demand).enumerate() {
            *a = target(config, r, d);
        }
    }
    Decision {
        reallocated,
        refused,
    }
}
