//! Manifest schema v12, written by dbt 1.8 to 1.12.

use crate::manifest::{RawManifest, RawNode};
use cb_model::{Exposure, ModelId, TypedColumn};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Manifest {
    metadata: Metadata,
    nodes: BTreeMap<String, Node>,
    #[serde(default)]
    sources: BTreeMap<String, Source>,
    #[serde(default)]
    exposures: BTreeMap<String, RawExposure>,
}

#[derive(Deserialize)]
struct Metadata {
    adapter_type: Option<String>,
}

#[derive(Deserialize)]
struct Node {
    unique_id: String,
    resource_type: String,
    database: Option<String>,
    schema: Option<String>,
    alias: Option<String>,
    name: String,
    original_file_path: String,
    root_path: Option<String>,
    language: Option<String>,
    compiled_code: Option<String>,
    checksum: Option<Checksum>,
    #[serde(default)]
    config: Config,
    #[serde(default)]
    depends_on: DependsOn,
    contract: Option<Contract>,
    #[serde(default)]
    columns: BTreeMap<String, DeclaredColumn>,
}

#[derive(Deserialize)]
struct Checksum {
    checksum: String,
}

#[derive(Deserialize, Default)]
struct Config {
    materialized: Option<String>,
    delimiter: Option<String>,
}

#[derive(Deserialize, Default)]
struct DependsOn {
    #[serde(default)]
    nodes: Vec<String>,
}

#[derive(Deserialize)]
struct Contract {
    #[serde(default)]
    enforced: bool,
}

#[derive(Deserialize)]
struct DeclaredColumn {
    name: String,
    data_type: Option<String>,
}

#[derive(Deserialize)]
struct Source {
    unique_id: String,
    database: Option<String>,
    schema: Option<String>,
    identifier: String,
    original_file_path: String,
}

#[derive(Deserialize)]
struct RawExposure {
    name: String,
    label: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    url: Option<String>,
    owner: Option<Owner>,
    #[serde(default)]
    depends_on: DependsOn,
}

#[derive(Deserialize)]
struct Owner {
    name: Option<String>,
    #[serde(default)]
    email: serde_json::Value,
}

pub(crate) fn read(text: &str) -> Result<RawManifest, serde_json::Error> {
    let manifest: Manifest = serde_json::from_str(text)?;
    let nodes = manifest.nodes.into_values().map(|node| RawNode {
        id: node.unique_id,
        resource_type: node.resource_type,
        database: node.database,
        schema: node.schema,
        identifier: node.alias.unwrap_or(node.name),
        materialized: node.config.materialized.unwrap_or_default(),
        language: node.language.unwrap_or_else(|| "sql".into()),
        compiled: node.compiled_code,
        depends_on: node.depends_on.nodes,
        path: node.original_file_path,
        root_path: node.root_path,
        checksum: node.checksum.map(|c| c.checksum).unwrap_or_default(),
        delimiter: node.config.delimiter,
        contract: node.contract.filter(|c| c.enforced).map(|_| {
            node.columns
                .into_values()
                .map(|column| TypedColumn {
                    name: column.name,
                    data_type: column.data_type,
                })
                .collect()
        }),
    });
    let sources = manifest.sources.into_values().map(|source| RawNode {
        id: source.unique_id,
        resource_type: "source".into(),
        database: source.database,
        schema: source.schema,
        identifier: source.identifier,
        path: source.original_file_path,
        ..RawNode::default()
    });
    let exposures = manifest
        .exposures
        .into_iter()
        .map(|(id, exposure)| Exposure {
            id: ModelId(id),
            name: exposure.label.unwrap_or(exposure.name),
            kind: exposure.kind,
            url: exposure.url,
            owner: exposure
                .owner
                .and_then(|owner| owner.name.or(owner.email.as_str().map(str::to_string))),
            depends_on: exposure.depends_on.nodes.into_iter().map(ModelId).collect(),
        });
    Ok(RawManifest {
        adapter: manifest.metadata.adapter_type,
        nodes: nodes.collect(),
        sources: sources.collect(),
        exposures: exposures.collect(),
    })
}
