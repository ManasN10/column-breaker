//! Output formats. Each one is a function from an assessment to text.

mod markdown;
mod text;

pub use markdown::{MARKER, markdown};
pub use text::text;

use cb_impact::Assessment;
use serde::Serialize;

#[derive(Serialize)]
struct Json<'a> {
    /// Fields are only ever added, never renamed or removed.
    schema: u32,
    summary: Summary,
    #[serde(flatten)]
    assessment: &'a Assessment,
}

#[derive(Serialize)]
struct Summary {
    errors: usize,
    warnings: usize,
    info: usize,
    unknown: usize,
}

pub fn json(assessment: &Assessment) -> Result<String, serde_json::Error> {
    use cb_model::Severity::{Error, Info, Unknown, Warning};
    serde_json::to_string_pretty(&Json {
        schema: 1,
        summary: Summary {
            errors: assessment.count(Error),
            warnings: assessment.count(Warning),
            info: assessment.count(Info),
            unknown: assessment.count(Unknown),
        },
        assessment,
    })
}

fn plural(count: usize, one: &str) -> String {
    let many = if count == 1 { "" } else { "s" };
    format!("{count} {one}{many}")
}

/// The one-line answer that opens every format.
fn headline(assessment: &Assessment) -> String {
    use cb_model::Severity::{Error, Unknown, Warning};
    let errors = assessment.count(Error);
    let warnings = assessment.count(Warning);
    let unknown = assessment.count(Unknown);
    let mut parts = Vec::new();
    if errors > 0 {
        parts.push(plural(errors, "breaking use"));
    }
    if warnings > 0 {
        parts.push(plural(warnings, "warning"));
    }
    if parts.is_empty() {
        let checked = plural(assessment.models.saturating_sub(unknown), "model");
        parts.push(format!("No breaking column changes found in {checked}"));
    }
    if unknown > 0 {
        parts.push(format!("{} could not be checked", plural(unknown, "model")));
    }
    parts.join(", ")
}

/// `stg_orders.status -> int_orders.status -> report`
fn route(finding: &cb_impact::Finding, arrow: &str) -> String {
    let mut steps: Vec<String> = finding
        .path
        .iter()
        .map(|column| match column.name.as_str() {
            "*" => column.model.short().to_string(),
            _ => column.to_string(),
        })
        .collect();
    steps.dedup();
    steps.join(arrow)
}
