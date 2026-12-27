//! `column-breaker.yml`.

use cb_impact::Assessment;
use cb_model::{Change, Severity};
use serde::Deserialize;
use std::path::Path;

pub const DEFAULT_FILE: &str = "column-breaker.yml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum FailOn {
    Error,
    Warning,
    /// Also fail when a model could not be checked.
    Unknown,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypeChanges {
    Error,
    Warning,
    Ignore,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub dialect: Option<String>,
    pub fail_on: FailOn,
    /// Changed columns to leave out, as `model.column` or `model.*`.
    pub ignore: Vec<String>,
    pub type_changes: TypeChanges,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            dialect: None,
            fail_on: FailOn::Error,
            ignore: Vec::new(),
            type_changes: TypeChanges::Warning,
        }
    }
}

impl Config {
    /// A named file must exist. The default file is optional.
    pub fn load(path: Option<&Path>) -> Result<Self, String> {
        let file = path.unwrap_or(Path::new(DEFAULT_FILE));
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(_) if path.is_none() => return Ok(Config::default()),
            Err(error) => return Err(format!("cannot read {}: {error}", file.display())),
        };
        if text.lines().all(|line| {
            let line = line.trim();
            line.is_empty() || line.starts_with('#')
        }) {
            return Ok(Config::default());
        }
        serde_yaml_ng::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
    }

    pub fn apply(&self, assessment: &mut Assessment) {
        assessment.findings.retain_mut(|finding| {
            let column = finding.column.to_string();
            let whole_model = format!("{}.*", finding.column.model.short());
            let ignored = self.ignore.iter().any(|entry| {
                entry.eq_ignore_ascii_case(&column) || entry.eq_ignore_ascii_case(&whole_model)
            });
            if matches!(finding.change, Change::Retyped { .. })
                && finding.severity == Severity::Warning
            {
                match self.type_changes {
                    TypeChanges::Error => finding.severity = Severity::Error,
                    TypeChanges::Warning => {}
                    TypeChanges::Ignore => return false,
                }
            }
            !ignored
        });
        assessment
            .findings
            .sort_by(|a, b| (a.severity, &a.column, &a.node).cmp(&(b.severity, &b.column, &b.node)));
    }

    pub fn fails(&self, assessment: &Assessment) -> bool {
        let errors = assessment.count(Severity::Error);
        let warnings = assessment.count(Severity::Warning);
        match self.fail_on {
            FailOn::Never => false,
            FailOn::Error => errors > 0,
            FailOn::Warning => errors + warnings > 0,
            FailOn::Unknown => errors + assessment.unknown.len() > 0,
        }
    }
}
