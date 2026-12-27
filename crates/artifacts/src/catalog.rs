//! Adds column lists from `catalog.json`.

use cb_model::{ModelId, Project, TypedColumn};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Catalog {
    #[serde(default)]
    nodes: BTreeMap<String, Table>,
    #[serde(default)]
    sources: BTreeMap<String, Table>,
}

#[derive(Deserialize)]
struct Table {
    columns: BTreeMap<String, CatalogColumn>,
}

#[derive(Deserialize)]
struct CatalogColumn {
    name: String,
    #[serde(rename = "type")]
    data_type: Option<String>,
    #[serde(default)]
    index: i64,
}

pub(crate) fn apply(project: &mut Project, text: &str) -> Result<(), serde_json::Error> {
    let catalog: Catalog = serde_json::from_str(text)?;
    for (id, table) in catalog.nodes.into_iter().chain(catalog.sources) {
        let Some(node) = project.nodes.get_mut(&ModelId(id)) else {
            continue;
        };
        let mut columns: Vec<CatalogColumn> = table.columns.into_values().collect();
        columns.sort_by_key(|column| column.index);
        node.known_columns = Some(
            columns
                .into_iter()
                .map(|column| TypedColumn {
                    name: column.name,
                    data_type: column.data_type,
                })
                .collect(),
        );
    }
    Ok(())
}
