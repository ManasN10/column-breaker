//! Reads dbt artifacts into the neutral model.

mod catalog;
mod manifest;
mod v11;
mod v12;

use cb_model::Project;
use std::fmt;
use std::path::Path;

/// Manifest schema versions with a reader, and the dbt versions that write them.
pub const SUPPORTED: &[(&str, &str)] = &[("v11", "dbt 1.7"), ("v12", "dbt 1.8 to 1.12")];

#[derive(Debug)]
pub enum ArtifactError {
    Missing { path: String },
    Invalid { path: String, detail: String },
    Unsupported { path: String, found: String },
    NotCompiled { path: String },
}

impl fmt::Display for ArtifactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArtifactError::Missing { path } => write!(
                f,
                "no dbt manifest at {path}\n\
                 Create one by running `dbt compile` in that version of the project, then pass \
                 its target/manifest.json. Without both versions nothing can be compared, so \
                 this is not a pass."
            ),
            ArtifactError::Invalid { path, detail } => {
                write!(f, "cannot read {path}: {detail}")
            }
            ArtifactError::Unsupported { path, found } => {
                let known: Vec<String> = SUPPORTED
                    .iter()
                    .map(|(schema, dbt)| format!("{schema} ({dbt})"))
                    .collect();
                write!(
                    f,
                    "{path} uses manifest schema {found}, which is not supported. \
                     Supported: {}",
                    known.join(", ")
                )
            }
            ArtifactError::NotCompiled { path } => write!(
                f,
                "{path} has models but no compiled SQL. It was probably written by `dbt parse` \
                 or `dbt ls`. Run `dbt compile` and try again."
            ),
        }
    }
}

impl std::error::Error for ArtifactError {}

/// Reads `manifest.json`, and `catalog.json` when there is one.
pub fn read_project(
    manifest: &Path,
    catalog: Option<&Path>,
) -> Result<Project, ArtifactError> {
    let text = std::fs::read_to_string(manifest).map_err(|error| {
        let path = manifest.display().to_string();
        if error.kind() == std::io::ErrorKind::NotFound {
            ArtifactError::Missing { path }
        } else {
            ArtifactError::Invalid {
                path,
                detail: error.to_string(),
            }
        }
    })?;
    let mut project = manifest::parse(&text, &manifest.display().to_string())?;
    if let Some(path) = catalog {
        let invalid = |detail: String| ArtifactError::Invalid {
            path: path.display().to_string(),
            detail,
        };
        let text = std::fs::read_to_string(path).map_err(|e| invalid(e.to_string()))?;
        catalog::apply(&mut project, &text).map_err(|e| invalid(e.to_string()))?;
    }
    Ok(project)
}

/// Sources and unchanged seeds look the same in both versions, so columns known
/// on one side are used on the other. This is what lets a production catalog
/// serve both.
pub fn share_columns(base: &mut Project, head: &mut Project) {
    use cb_model::NodeKind::{Seed, Source};
    let fill = |from: &Project, to: &mut Project| {
        for node in to.nodes.values_mut() {
            if node.known_columns.is_some() || !matches!(node.kind, Seed | Source) {
                continue;
            }
            if let Some(other) = from.nodes.get(&node.id)
                && (node.kind == Source || node.checksum == other.checksum)
            {
                node.known_columns = other.known_columns.clone();
            }
        }
    };
    fill(base, head);
    fill(head, base);
}
