//! Picks the reader for a manifest and builds the neutral model.

use crate::{ArtifactError, v11, v12};
use cb_model::{Exposure, ModelId, Node, NodeKind, Project, TypedColumn};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;

/// What every schema version is reduced to before the model is built.
pub(crate) struct RawManifest {
    pub adapter: Option<String>,
    pub nodes: Vec<RawNode>,
    pub sources: Vec<RawNode>,
    pub exposures: Vec<Exposure>,
}

#[derive(Default)]
pub(crate) struct RawNode {
    pub id: String,
    pub resource_type: String,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub identifier: String,
    pub materialized: String,
    pub language: String,
    pub compiled: Option<String>,
    pub depends_on: Vec<String>,
    pub path: String,
    pub root_path: Option<String>,
    pub checksum: String,
    pub delimiter: Option<String>,
    pub contract: Option<Vec<TypedColumn>>,
}

#[derive(Deserialize)]
struct Header {
    metadata: Metadata,
}

#[derive(Deserialize)]
struct Metadata {
    #[serde(default)]
    dbt_schema_version: String,
}

pub(crate) fn parse(text: &str, path: &str) -> Result<Project, ArtifactError> {
    let invalid = |error: serde_json::Error| ArtifactError::Invalid {
        path: path.to_string(),
        detail: error.to_string(),
    };
    let header: Header = serde_json::from_str(text).map_err(invalid)?;
    let url = header.metadata.dbt_schema_version;
    let version = url
        .rsplit('/')
        .next()
        .and_then(|file| file.strip_suffix(".json"))
        .unwrap_or("");
    let raw = match version {
        "v12" => v12::read(text).map_err(invalid)?,
        "v11" => v11::read(text).map_err(invalid)?,
        other => {
            return Err(ArtifactError::Unsupported {
                path: path.to_string(),
                found: if other.is_empty() { "(none)" } else { other }.to_string(),
            });
        }
    };
    build(raw, path)
}

fn build(raw: RawManifest, path: &str) -> Result<Project, ArtifactError> {
    let mut project = Project {
        adapter: raw.adapter,
        exposures: raw.exposures,
        ..Project::default()
    };
    let (mut models, mut compiled) = (0, 0);
    for raw in raw.nodes {
        let kind = match raw.resource_type.as_str() {
            "model" => NodeKind::Model,
            "snapshot" => NodeKind::Snapshot,
            "seed" => NodeKind::Seed,
            "test" => NodeKind::Test,
            _ => continue,
        };
        let sql = match kind {
            NodeKind::Seed => None,
            _ if raw.language != "sql" => None,
            _ => raw.compiled.clone().filter(|sql| !sql.trim().is_empty()),
        };
        if kind == NodeKind::Model && raw.language == "sql" {
            models += 1;
            compiled += usize::from(sql.is_some());
        }
        let no_sql = match (&sql, kind) {
            (Some(_), _) | (None, NodeKind::Seed) => None,
            _ if raw.language != "sql" => Some(format!("written in {}, not SQL", raw.language)),
            _ => Some("no compiled SQL in the manifest".to_string()),
        };
        let known_columns = if kind == NodeKind::Seed {
            seed_header(&raw)
        } else {
            None
        };
        let node = node(raw, kind, sql, no_sql, known_columns);
        project.nodes.insert(node.id.clone(), node);
    }
    if models > 0 && compiled == 0 {
        return Err(ArtifactError::NotCompiled {
            path: path.to_string(),
        });
    }
    for raw in raw.sources {
        let node = node(raw, NodeKind::Source, None, None, None);
        project.nodes.insert(node.id.clone(), node);
    }
    Ok(project)
}

fn node(
    raw: RawNode,
    kind: NodeKind,
    sql: Option<String>,
    no_sql: Option<String>,
    known_columns: Option<Vec<TypedColumn>>,
) -> Node {
    let relation = [raw.database, raw.schema, Some(raw.identifier)]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    Node {
        id: ModelId(raw.id),
        kind,
        relation,
        sql,
        no_sql,
        ephemeral: raw.materialized == "ephemeral",
        known_columns,
        contract: raw.contract,
        depends_on: raw.depends_on.into_iter().map(ModelId).collect(),
        path: raw.path,
        checksum: raw.checksum,
    }
}

/// A seed's header row, but only from the exact file dbt read: the checksum has
/// to match, since the folder may hold another version by now.
fn seed_header(raw: &RawNode) -> Option<Vec<TypedColumn>> {
    let file = Path::new(raw.root_path.as_deref()?).join(&raw.path);
    let bytes = std::fs::read(file).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let digest = |data: &[u8]| {
        Sha256::digest(data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    // dbt hashes the text without surrounding whitespace.
    if digest(text.trim().as_bytes()) != raw.checksum && digest(&bytes) != raw.checksum {
        return None;
    }
    let delimiter = raw
        .delimiter
        .as_deref()
        .and_then(|d| d.bytes().next())
        .unwrap_or(b',');
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let header = reader.headers().ok()?;
    Some(
        header
            .iter()
            .map(|name| TypedColumn {
                name: name.trim().to_string(),
                data_type: None,
            })
            .collect(),
    )
}
