//! Turns changes into findings: what breaks, how badly, and by which path.

mod assess;
mod trace;

pub use assess::assess;

use cb_model::{Change, Column, ModelId, Severity, Usage};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub severity: Severity,
    /// The column the pull request changed.
    pub column: Column,
    pub change: Change,
    /// Where it matters: a model, snapshot, test or exposure.
    pub node: ModelId,
    /// From the changed column to the place that uses it.
    pub path: Vec<Column>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// Line in the compiled SQL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    pub reason: String,
    /// Models that can't be built because this one fails.
    pub blocks: Vec<ModelId>,
    /// Dashboards and other exposures that may be affected.
    pub exposures: Vec<String>,
}

/// A model the tool can't speak for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unknown {
    pub model: ModelId,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The model above that could not be understood, when it isn't this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub below: Option<ModelId>,
    /// Removed columns whose names appear in its SQL.
    pub mentions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedColumn {
    pub column: Column,
    pub change: Change,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Assessment {
    /// Models and snapshots in the head version.
    pub models: usize,
    pub findings: Vec<Finding>,
    pub unknown: Vec<Unknown>,
    pub changes: Vec<ChangedColumn>,
}

impl Assessment {
    pub fn count(&self, severity: Severity) -> usize {
        match severity {
            Severity::Unknown => self.unknown.len(),
            _ => self
                .findings
                .iter()
                .filter(|finding| finding.severity == severity)
                .count(),
        }
    }
}
