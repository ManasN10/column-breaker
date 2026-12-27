//! `inspect`: the parse rate, columns and edges of one project version.

use cb_model::{Dialect, NodeKind, TypedColumn};
use serde::Serialize;
use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

#[derive(Serialize)]
struct Report {
    dialect: Dialect,
    models: usize,
    understood: usize,
    nodes: BTreeMap<String, NodeReport>,
}

#[derive(Serialize)]
struct NodeReport {
    kind: NodeKind,
    unknown: Option<String>,
    line: Option<u64>,
    columns: Vec<TypedColumn>,
    problems: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    edges: Option<Vec<cb_model::Edge>>,
}

pub fn run(
    manifest: &Path,
    catalog: Option<&Path>,
    dialect: Option<&str>,
    with_edges: bool,
) -> Result<u8, Box<dyn Error + Send + Sync>> {
    let project = cb_artifacts::read_project(manifest, catalog).map_err(|e| e.to_string())?;
    let dialect = crate::pick_dialect(dialect, &project)?;
    let lineage = cb_lineage::analyze(&project, dialect);
    let mut report = Report {
        dialect,
        models: 0,
        understood: 0,
        nodes: BTreeMap::new(),
    };
    for (id, found) in lineage {
        let kind = project.nodes[&id].kind;
        if matches!(kind, NodeKind::Model | NodeKind::Snapshot) {
            report.models += 1;
            report.understood += usize::from(found.unknown.is_none());
        }
        let columns = found.columns.into_iter().map(|column| TypedColumn {
            name: column.name,
            data_type: column.data_type,
        });
        report.nodes.insert(
            id.to_string(),
            NodeReport {
                kind,
                line: found.unknown.as_ref().and_then(|unknown| unknown.line),
                unknown: found.unknown.map(|unknown| unknown.reason),
                columns: columns.collect(),
                problems: found.problems.iter().map(|p| format!("{p:?}")).collect(),
                edges: with_edges.then_some(found.edges),
            },
        );
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(0)
}
