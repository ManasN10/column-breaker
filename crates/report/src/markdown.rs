//! Markdown for a pull request comment.

use crate::{headline, plural, route};
use cb_impact::{Assessment, Finding};
use cb_model::Severity;
use std::fmt::Write;

/// Hidden in the comment so the Action can find it again and update it.
pub const MARKER: &str = "<!-- column-breaker -->";

/// GitHub refuses comments over 65,536 characters, so long lists are cut and
/// the cut is announced.
const MAX_ROWS: usize = 40;

pub fn markdown(assessment: &Assessment) -> String {
    let icon = if assessment.count(Severity::Error) > 0 {
        "❌"
    } else if assessment.count(Severity::Warning) + assessment.unknown.len() > 0 {
        "⚠️"
    } else {
        "✅"
    };
    let mut out = format!("{MARKER}\n### {icon} {}\n", headline(assessment));
    let of = |severity: Severity| -> Vec<&Finding> {
        let all = assessment.findings.iter();
        all.filter(|finding| finding.severity == severity).collect()
    };

    let errors = of(Severity::Error);
    if !errors.is_empty() {
        out.push_str("\n**These will fail:**\n\n");
        out.push_str("| Changed column | Breaks | Why | Path |\n|---|---|---|---|\n");
        for finding in errors.iter().take(MAX_ROWS) {
            let _ = writeln!(
                out,
                "| {} | {} | {}{} | {} |",
                changed(finding),
                code(finding.node.short()),
                cell(&finding.reason),
                finding
                    .line
                    .map(|line| format!(", compiled line {line}"))
                    .unwrap_or_default(),
                cell(&route(finding, " → ")),
            );
        }
        cut(&mut out, errors.len());
        let mut blocked: Vec<&str> = errors
            .iter()
            .flat_map(|finding| &finding.blocks)
            .map(|id| id.short())
            .collect();
        blocked.sort_unstable();
        blocked.dedup();
        listing(&mut out, "dbt will also skip", blocked.iter().copied());
        let mut dashboards: Vec<&str> = errors
            .iter()
            .flat_map(|finding| &finding.exposures)
            .map(String::as_str)
            .collect();
        dashboards.sort_unstable();
        dashboards.dedup();
        listing(&mut out, "May affect", dashboards.iter().copied());
    }

    let warnings = of(Severity::Warning);
    if !warnings.is_empty() {
        out.push_str("\n**These still build, but check them:**\n\n");
        out.push_str("| Changed column | Where | Why |\n|---|---|---|\n");
        for finding in warnings.iter().take(MAX_ROWS) {
            let _ = writeln!(
                out,
                "| {} | {} | {} |",
                changed(finding),
                code(finding.node.short()),
                cell(&finding.reason),
            );
        }
        cut(&mut out, warnings.len());
    }

    let info = of(Severity::Info);
    if !info.is_empty() {
        let _ = write!(
            out,
            "\n<details><summary>{}</summary>\n\n",
            plural(info.len(), "note")
        );
        for finding in info.iter().take(MAX_ROWS) {
            // A note on the changed model itself doesn't need its name twice.
            let place = if finding.node == finding.column.model {
                String::new()
            } else {
                format!("{} ", code(finding.node.short()))
            };
            let _ = writeln!(out, "- {}: {place}{}", changed(finding), finding.reason);
        }
        cut(&mut out, info.len());
        out.push_str("\n</details>\n");
    }

    if !assessment.unknown.is_empty() {
        let _ = write!(
            out,
            "\n<details><summary><b>{} not checked</b></summary>\n\n\
             These could not be read, or depend on something that could not be. \
             They may or may not break.\n\n",
            plural(assessment.unknown.len(), "model")
        );
        // The ones naming a removed column first: those need a look.
        let mut unknown: Vec<_> = assessment.unknown.iter().collect();
        unknown.sort_by_key(|unknown| (unknown.mentions.is_empty(), unknown.below.is_some()));
        for unknown in unknown.iter().take(MAX_ROWS) {
            let line = unknown
                .line
                .map(|line| format!(", compiled line {line}"))
                .unwrap_or_default();
            let mentions: Vec<String> = unknown.mentions.iter().map(|name| code(name)).collect();
            let mentions = if mentions.is_empty() {
                String::new()
            } else {
                format!(". **Mentions {}**", mentions.join(", "))
            };
            let _ = writeln!(
                out,
                "- {}: {}{line}{mentions}",
                code(unknown.model.short()),
                cell(&unknown.reason)
            );
        }
        cut(&mut out, unknown.len());
        out.push_str("\n</details>\n");
    }
    out
}

fn changed(finding: &Finding) -> String {
    let column = match finding.column.name.as_str() {
        "*" => finding.column.model.short().to_string(),
        _ => finding.column.to_string(),
    };
    format!("{} {}", code(&column), cell(&finding.change.describe()))
}

fn code(text: &str) -> String {
    format!("`{}`", text.replace('`', "").replace('|', "\\|"))
}

/// Keeps table cells and lists in one piece whatever the SQL contains.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
        .replace(['\n', '\r'], " ")
        .replace('<', "&lt;")
        .replace('@', "@\u{200b}")
}

fn cut(out: &mut String, total: usize) {
    if total > MAX_ROWS {
        let _ = writeln!(
            out,
            "\n…and {} more. The JSON output has all of them.",
            total - MAX_ROWS
        );
    }
}

fn listing<'a>(out: &mut String, title: &str, names: impl ExactSizeIterator<Item = &'a str>) {
    let total = names.len();
    if total == 0 {
        return;
    }
    let shown: Vec<String> = names.take(MAX_ROWS).map(code).collect();
    let more = if total > MAX_ROWS {
        format!(" and {} more", total - MAX_ROWS)
    } else {
        String::new()
    };
    let _ = writeln!(out, "\n{title}: {}{more}", shown.join(", "));
}
