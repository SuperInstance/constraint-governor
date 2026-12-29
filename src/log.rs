//! The plain-text chain log: what a governor writes and an auditor reads.
//!
//! ```text
//! # any comment line
//! config=3 caps=1.0,4.0 floors=0.0,0.5 deadband=0.1
//! t=1 prev=… d=2.0,3.0 a=1.0,3.0 r=10 R=1 nr=1 nR=1 h=…
//! t=2 prev=… …
//! ```
//!
//! Blank lines and lines starting with `#` are ignored. The first other
//! line is the configuration; every line after it is one certificate. The
//! anchor is deliberately *not* part of the log: it must come from
//! somewhere the log's writer cannot rewrite.

use core::fmt;

use crate::audit::{AuditError, AuditReport, Verifier};
use crate::certificate::{config_from_line, config_to_line, Certificate, ChainHead, ParseError};
use crate::config::Config;

/// A log file's first line(s): a comment naming the format and the
/// configuration line. Append one certificate per line after it
/// (`format!("{cert}\n")`).
pub fn log_header(config: &Config) -> String {
    format!(
        "# constraint-governor certificate chain, format 3\n{}\n",
        config_to_line(config)
    )
}

/// Why a log failed to read or to verify. Line numbers are 1-based.
#[derive(Debug, Clone, PartialEq)]
pub enum LogError {
    /// The log has no configuration line.
    MissingConfig,
    /// A line could not be parsed.
    Parse {
        /// 1-based line number.
        line: usize,
        /// What was wrong.
        error: ParseError,
    },
    /// The chain failed verification.
    Audit {
        /// 1-based line number of the failing certificate (for an anchor
        /// mismatch, the last certificate line, or the configuration line
        /// of an empty log).
        line: usize,
        /// The verifier's finding.
        error: AuditError,
    },
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LogError::MissingConfig => write!(f, "log has no configuration line"),
            LogError::Parse { line, error } => write!(f, "line {line}: {error}"),
            LogError::Audit { line, error } => write!(f, "line {line}: {error}"),
        }
    }
}

impl std::error::Error for LogError {}

/// A parsed log.
#[derive(Debug, Clone, PartialEq)]
pub struct Log {
    /// The configuration the chain claims.
    pub config: Config,
    /// The certificates, in file order.
    pub certificates: Vec<Certificate>,
    /// 1-based line number of each certificate.
    pub lines: Vec<usize>,
    /// 1-based line number of the configuration.
    pub config_line: usize,
}

/// Parse a log without verifying it.
///
/// # Errors
/// [`LogError::MissingConfig`] or [`LogError::Parse`].
pub fn parse_log(text: &str) -> Result<Log, LogError> {
    let mut config = None;
    let mut certificates = Vec::new();
    let mut lines = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let n = i + 1;
        match config {
            None => {
                let c =
                    config_from_line(line).map_err(|error| LogError::Parse { line: n, error })?;
                config = Some((c, n));
            }
            Some(_) => {
                let c = line
                    .parse::<Certificate>()
                    .map_err(|error| LogError::Parse { line: n, error })?;
                certificates.push(c);
                lines.push(n);
            }
        }
    }
    let (config, config_line) = config.ok_or(LogError::MissingConfig)?;
    Ok(Log {
        config,
        certificates,
        lines,
        config_line,
    })
}

/// Parse and verify a log against an anchored head, from genesis.
///
/// # Errors
/// The first parse or audit failure, with its line number.
pub fn audit_log(text: &str, anchor: &ChainHead) -> Result<AuditReport, LogError> {
    let log = parse_log(text)?;
    let line_of = |index: usize| {
        log.lines
            .get(index)
            .or(log.lines.last())
            .copied()
            .unwrap_or(log.config_line)
    };
    let mut v = Verifier::new(log.config.clone());
    for (i, c) in log.certificates.iter().enumerate() {
        v.push(c).map_err(|error| LogError::Audit {
            line: line_of(i),
            error,
        })?;
    }
    v.finish(anchor).map_err(|error| LogError::Audit {
        line: line_of(error.index),
        error,
    })
}
