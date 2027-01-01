//! The live governor.

use core::fmt;

use crate::certificate::{genesis, Certificate, ChainHead};
use crate::config::{Config, ConfigError};
use crate::digest::Digest;
use crate::rule::decide;

/// Why a tick's demand was rejected. The governor's state is unchanged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DemandError {
    /// The demand vector had the wrong length.
    WrongLength {
        /// Number of resources the governor has.
        expected: usize,
        /// Length of the demand given.
        found: usize,
    },
    /// A demand value was infinite or NaN.
    NotFinite {
        /// Resource index.
        resource: usize,
        /// The rejected value.
        value: f64,
    },
}

impl fmt::Display for DemandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DemandError::WrongLength { expected, found } => {
                write!(
                    f,
                    "demand has {found} values, governor has {expected} resources"
                )
            }
            DemandError::NotFinite { resource, value } => {
                write!(f, "demand {value} for resource {resource} is not finite")
            }
        }
    }
}

impl std::error::Error for DemandError {}

pub(crate) fn check_demand(config: &Config, demand: &[f64]) -> Result<(), DemandError> {
    if demand.len() != config.resources() {
        return Err(DemandError::WrongLength {
            expected: config.resources(),
            found: demand.len(),
        });
    }
    if let Some((resource, &value)) = demand.iter().enumerate().find(|(_, d)| !d.is_finite()) {
        return Err(DemandError::NotFinite { resource, value });
    }
    Ok(())
}

/// A cap/floor-feasible allocator with snap-timed reallocation, counted
/// refusals and a SHA-256 certificate chain.
///
/// Every allocation lies in `[floor, cap]` for every resource, at every
/// tick, by construction: the allocation is only ever set to a target that
/// is clamped into that interval.
#[derive(Debug, Clone)]
pub struct Governor {
    config: Config,
    alloc: Vec<f64>,
    refusals: u64,
    reallocations: u64,
    tick_count: u64,
    head: Digest,
}

impl Governor {
    /// A governor over `caps.len()` resources, starting at its floors.
    ///
    /// # Panics
    /// If the configuration is invalid (see [`Config::new`]). Use
    /// [`Governor::try_new`] to get the error instead.
    pub fn new(caps: Vec<f64>, floors: Vec<f64>, deadband_frac: f64) -> Self {
        match Governor::try_new(caps, floors, deadband_frac) {
            Ok(g) => g,
            Err(e) => panic!("invalid constraint-governor configuration: {e}"),
        }
    }

    /// As [`Governor::new`], returning the configuration error.
    ///
    /// # Errors
    /// See [`Config::new`].
    pub fn try_new(
        caps: Vec<f64>,
        floors: Vec<f64>,
        deadband_frac: f64,
    ) -> Result<Self, ConfigError> {
        Ok(Governor::from_config(Config::new(
            caps,
            floors,
            deadband_frac,
        )?))
    }

    /// A governor for a validated configuration, starting at its floors.
    pub fn from_config(config: Config) -> Self {
        Governor {
            alloc: config.floors().to_vec(),
            head: genesis(&config),
            config,
            refusals: 0,
            reallocations: 0,
            tick_count: 0,
        }
    }

    /// One tick of demand. Returns the certificate of the resulting
    /// allocation, which is also the new chain head.
    ///
    /// # Panics
    /// If `demand` has the wrong length or a non-finite value. Use
    /// [`Governor::try_tick`] to get the error instead.
    pub fn tick(&mut self, demand: &[f64]) -> Certificate {
        match self.try_tick(demand) {
            Ok(c) => c,
            Err(e) => panic!("invalid demand: {e}"),
        }
    }

    /// One tick of demand, rejecting invalid demand without changing any
    /// state.
    ///
    /// # Errors
    /// [`DemandError`] if `demand` has the wrong length or a non-finite
    /// value.
    pub fn try_tick(&mut self, demand: &[f64]) -> Result<Certificate, DemandError> {
        check_demand(&self.config, demand)?;
        let decision = decide(&self.config, &mut self.alloc, demand);
        self.tick_count += 1;
        if decision.reallocated {
            self.reallocations += 1;
        }
        let mut cert = Certificate {
            tick: self.tick_count,
            prev: self.head,
            demand: demand.to_vec(),
            allocation: self.alloc.clone(),
            refused: decision.refused,
            reallocated: decision.reallocated,
            refusals_total: 0,
            reallocations_total: self.reallocations,
            hash: self.head,
        };
        self.refusals += cert.refused_count();
        cert.refusals_total = self.refusals;
        cert.hash = cert.recompute_hash();
        self.head = cert.hash;
        Ok(cert)
    }

    /// The configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The current allocation.
    pub fn allocation(&self) -> &[f64] {
        &self.alloc
    }

    /// Total refusals: resource-ticks whose demand exceeded the cap.
    pub fn refusals(&self) -> u64 {
        self.refusals
    }

    /// Total reallocations: ticks that crossed the deadband.
    pub fn reallocations(&self) -> u64 {
        self.reallocations
    }

    /// Ticks taken so far.
    pub fn ticks(&self) -> u64 {
        self.tick_count
    }

    /// The current chain head: hand it to an auditor, or anchor it.
    pub fn head(&self) -> ChainHead {
        ChainHead {
            tick: self.tick_count,
            hash: self.head,
        }
    }

    /// The current head's hash as 64 lowercase hex characters (0.2.0 name;
    /// [`head`](Self::head) also carries the tick).
    pub fn head_hex(&self) -> String {
        self.head().hash.to_string()
    }

    /// Is `cert` intact and the live head of this governor's chain?
    ///
    /// This only answers for the *current* certificate. To check past
    /// certificates, or to check without access to the governor, use
    /// [`crate::Verifier`] or [`crate::verify_chain`].
    pub fn verify(&self, cert: &Certificate) -> bool {
        cert.tick == self.tick_count && cert.hash == self.head && cert.is_intact()
    }

    /// Worst cap/floor violation in the current allocation; `0.0` by
    /// construction.
    pub fn max_constraint_error(&self) -> f64 {
        let (caps, floors) = (self.config.caps(), self.config.floors());
        self.alloc
            .iter()
            .enumerate()
            .map(|(r, a)| (a - caps[r]).max(floors[r] - a).max(0.0))
            .fold(0.0, f64::max)
    }
}
