//! The governor's fixed configuration and its validation.

use core::fmt;

/// The fixed parameters of a governor: one cap and one floor per resource,
/// and the deadband fraction that sets snap timing.
///
/// A `Config` is valid by construction: [`Config::new`] is the only way to
/// build one, and it checks every invariant the governor relies on. The
/// configuration is committed into the genesis digest of the certificate
/// chain (see [`crate::genesis`]), so an auditor checks a chain against
/// the configuration it was produced under.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    caps: Vec<f64>,
    floors: Vec<f64>,
    deadband_frac: f64,
}

/// Why a configuration was rejected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfigError {
    /// No resources were given.
    NoResources,
    /// `caps` and `floors` have different lengths.
    LengthMismatch {
        /// Number of caps.
        caps: usize,
        /// Number of floors.
        floors: usize,
    },
    /// A cap was negative, infinite or NaN.
    InvalidCap {
        /// Resource index.
        resource: usize,
        /// The rejected cap.
        value: f64,
    },
    /// A floor was negative, infinite or NaN, or above its cap.
    InvalidFloor {
        /// Resource index.
        resource: usize,
        /// The rejected floor.
        value: f64,
    },
    /// The deadband fraction was negative, infinite or NaN.
    InvalidDeadband {
        /// The rejected fraction.
        value: f64,
    },
    /// The deadband is so wide that no resource can ever cross it: every
    /// resource with room to move has `deadband_frac * cap >= cap - floor`,
    /// so the governor would sit at its floors forever.
    DeadbandFreezes {
        /// The rejected fraction.
        value: f64,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::NoResources => write!(f, "a governor needs at least one resource"),
            ConfigError::LengthMismatch { caps, floors } => {
                write!(f, "{caps} caps but {floors} floors")
            }
            ConfigError::InvalidCap { resource, value } => {
                write!(
                    f,
                    "cap {value} of resource {resource} is not finite and >= 0"
                )
            }
            ConfigError::InvalidFloor { resource, value } => write!(
                f,
                "floor {value} of resource {resource} is not finite, >= 0 and <= its cap"
            ),
            ConfigError::InvalidDeadband { value } => {
                write!(f, "deadband fraction {value} is not finite and >= 0")
            }
            ConfigError::DeadbandFreezes { value } => write!(
                f,
                "deadband fraction {value} is too wide: no resource can ever cross it"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Validate and build a configuration.
    ///
    /// Requirements: at least one resource; `caps.len() == floors.len()`;
    /// every cap finite and `>= 0`; every floor finite with
    /// `0 <= floor <= cap`; `deadband_frac` finite and `>= 0`; and, unless
    /// every resource is pinned (`floor == cap`), at least one resource
    /// that can cross the deadband: `cap - floor > deadband_frac * cap`.
    /// A resource that fails that last test never triggers a reallocation
    /// itself; it still moves when another resource triggers one.
    ///
    /// `deadband_frac` sets snap timing: the governor reallocates only when
    /// some resource's target moved by more than `deadband_frac * cap`
    /// from its current allocation. `0.0` reallocates on every change.
    ///
    /// # Errors
    /// The first violated requirement, as a [`ConfigError`].
    pub fn new(caps: Vec<f64>, floors: Vec<f64>, deadband_frac: f64) -> Result<Self, ConfigError> {
        if caps.is_empty() && floors.is_empty() {
            return Err(ConfigError::NoResources);
        }
        if caps.len() != floors.len() {
            return Err(ConfigError::LengthMismatch {
                caps: caps.len(),
                floors: floors.len(),
            });
        }
        for (resource, (&cap, &floor)) in caps.iter().zip(&floors).enumerate() {
            if !(cap.is_finite() && cap >= 0.0) {
                return Err(ConfigError::InvalidCap {
                    resource,
                    value: cap,
                });
            }
            if !(floor.is_finite() && floor >= 0.0 && floor <= cap) {
                return Err(ConfigError::InvalidFloor {
                    resource,
                    value: floor,
                });
            }
        }
        if !(deadband_frac.is_finite() && deadband_frac >= 0.0) {
            return Err(ConfigError::InvalidDeadband {
                value: deadband_frac,
            });
        }
        let movable = caps.iter().zip(&floors).any(|(c, f)| c > f);
        let crossable = caps
            .iter()
            .zip(&floors)
            .any(|(c, f)| c - f > deadband_frac * c);
        if movable && !crossable {
            return Err(ConfigError::DeadbandFreezes {
                value: deadband_frac,
            });
        }
        Ok(Config {
            caps,
            floors,
            deadband_frac,
        })
    }

    /// Number of resources.
    pub fn resources(&self) -> usize {
        self.caps.len()
    }

    /// Per-resource caps.
    pub fn caps(&self) -> &[f64] {
        &self.caps
    }

    /// Per-resource floors.
    pub fn floors(&self) -> &[f64] {
        &self.floors
    }

    /// The deadband fraction.
    pub fn deadband_frac(&self) -> f64 {
        self.deadband_frac
    }
}
