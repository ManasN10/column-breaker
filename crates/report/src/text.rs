//! Plain text for a terminal.

use crate::{headline, plural, route};
use cb_impact::Assessment;
use cb_model::Severity;
use std::fmt::Write;

pub fn text(assessment: &Assessment) -> String {
    let mut out = format!("{}\n", headline(assessment));
    for finding in &assessment.findings {
        let label = match finding.severity {
            Severity::Error => "ERROR",
            Severity::Warning => "WARN ",
            Severity::Info => "INFO ",
            Severity::Unknown => "?    ",
        };
        let line = finding
            .line
            .map(|line| format!(" (compiled line {line})"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "\n{label} {} {}\n      {}: {}{line}\n      path: {}",
            finding.column,
            finding.change.describe().replace('`', ""),
            finding.node.short(),
            finding.reason,
            route(finding, " -> "),
        );
        if !finding.blocks.is_empty() {
            let names: Vec<&str> = finding.blocks.iter().map(|id| id.short()).collect();
            let _ = writeln!(out, "      also blocked: {}", names.join(", "));
        }
        if !finding.exposures.is_empty() {
            let _ = writeln!(out, "      may affect: {}", finding.exposures.join(", "));
        }
    }
    if !assessment.unknown.is_empty() {
        let _ = writeln!(
            out,
            "\nNOT CHECKED: {}",
            plural(assessment.unknown.len(), "model")
        );
        for unknown in &assessment.unknown {
            let line = unknown
                .line
                .map(|line| format!(" (compiled line {line})"))
                .unwrap_or_default();
            let mentions = if unknown.mentions.is_empty() {
                String::new()
            } else {
                format!("; mentions {}", unknown.mentions.join(", "))
            };
            let _ = writeln!(
                out,
                "  {}: {}{line}{mentions}",
                unknown.model.short(),
                unknown.reason
            );
        }
    }
    out
}
