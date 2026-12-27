//! Neutral types shared by every other crate.
//!
//! Readers turn dbt artifacts into these types, and the analysis only ever sees
//! these types, so a new artifact format needs a new reader and nothing else.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// dbt's `unique_id`, such as `model.shop.orders`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModelId(pub String);

impl ModelId {
    /// The short name a person would use: `orders` for `model.shop.orders`.
    /// Versioned models keep their version, and tests drop the trailing hash.
    pub fn short(&self) -> &str {
        let mut parts = self.0.splitn(3, '.');
        let kind = parts.next().unwrap_or("");
        let _package = parts.next();
        let rest = parts.next().unwrap_or(&self.0);
        match kind {
            "test" => rest.rsplit_once('.').map_or(rest, |(name, _)| name),
            _ => rest,
        }
    }
}

impl fmt::Display for ModelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One output column of one model. `*` as the name means "the rows of the model".
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Column {
    pub model: ModelId,
    pub name: String,
}

impl Column {
    pub fn new(model: &ModelId, name: impl Into<String>) -> Self {
        Column {
            model: model.clone(),
            name: name.into(),
        }
    }
}

impl fmt::Display for Column {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.model.short(), self.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    Select,
    Expression,
    JoinKey,
    Filter,
    GroupBy,
    OrderBy,
}

impl Usage {
    pub fn describe(self) -> &'static str {
        match self {
            Usage::Select => "selects",
            Usage::Expression => "computes with",
            Usage::JoinKey => "joins on",
            Usage::Filter => "filters on",
            Usage::GroupBy => "groups by",
            Usage::OrderBy => "orders by",
        }
    }
}

/// `to` is built from `from`. For joins, filters, grouping and ordering, `to` is
/// the model's rows (`*`), since those affect every output column.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Edge {
    pub from: Column,
    pub to: Column,
    pub usage: Usage,
    /// False when the value was computed inside the model before this use.
    pub direct: bool,
    /// True when the value is compared with something, such as `status = 'x'`.
    pub compared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Change {
    Added,
    Removed,
    Renamed {
        to: String,
    },
    Retyped {
        from: String,
        to: String,
    },
    LogicChanged,
    /// `GROUP BY`, `DISTINCT` or join keys changed, so rows may repeat or vanish.
    GrainChanged,
    /// The pull request refers to a column that neither version has.
    NeverExisted,
}

impl Change {
    pub fn describe(&self) -> String {
        match self {
            Change::Added => "added".into(),
            Change::Removed => "removed".into(),
            Change::Renamed { to } => format!("renamed to `{to}`"),
            Change::Retyped { from, to } => format!("type changed from `{from}` to `{to}`"),
            Change::LogicChanged => "logic changed".into(),
            Change::GrainChanged => "grouping or join keys changed".into(),
            Change::NeverExisted => "does not exist".into(),
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    #[default]
    Error,
    Warning,
    Info,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Model,
    Snapshot,
    Seed,
    Source,
    Test,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedColumn {
    pub name: String,
    pub data_type: Option<String>,
}

/// One thing in a dbt project that holds or reads columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: ModelId,
    pub kind: NodeKind,
    /// Database, schema and identifier, as far as they are known.
    pub relation: Vec<String>,
    /// Compiled SQL. `None` when there isn't any, with the reason in `no_sql`.
    pub sql: Option<String>,
    pub no_sql: Option<String>,
    pub ephemeral: bool,
    /// Every column, in order, when something outside the SQL says so.
    pub known_columns: Option<Vec<TypedColumn>>,
    /// Columns promised by an enforced dbt contract.
    pub contract: Option<Vec<TypedColumn>>,
    pub depends_on: Vec<ModelId>,
    pub path: String,
    pub checksum: String,
}

/// A dashboard, notebook or other consumer declared in dbt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Exposure {
    pub id: ModelId,
    pub name: String,
    pub kind: String,
    pub url: Option<String>,
    pub owner: Option<String>,
    #[serde(skip)]
    pub depends_on: Vec<ModelId>,
}

#[derive(Debug, Clone, Default)]
pub struct Project {
    pub nodes: BTreeMap<ModelId, Node>,
    pub exposures: Vec<Exposure>,
    /// Adapter named in the artifacts, such as `duckdb`.
    pub adapter: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Dialect {
    #[default]
    DuckDb,
    Snowflake,
    BigQuery,
    Postgres,
}

impl Dialect {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "duckdb" => Some(Dialect::DuckDb),
            "snowflake" => Some(Dialect::Snowflake),
            "bigquery" => Some(Dialect::BigQuery),
            "postgres" | "postgresql" => Some(Dialect::Postgres),
            _ => None,
        }
    }

    /// The name a warehouse compares by, given how the name was written.
    pub fn fold(self, name: &str, quoted: bool) -> String {
        match self {
            Dialect::DuckDb | Dialect::BigQuery => name.to_lowercase(),
            Dialect::Postgres if quoted => name.to_string(),
            Dialect::Postgres => name.to_lowercase(),
            Dialect::Snowflake if quoted => name.to_string(),
            Dialect::Snowflake => name.to_uppercase(),
        }
    }
}

/// One spelling per type, so `int` and `INTEGER` do not look like a change.
pub fn normalize_type(raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    let (base, args) = match lower.split_once('(') {
        Some((base, rest)) => (base.trim().to_string(), Some(rest)),
        None => (lower.clone(), None),
    };
    let base = match base.as_str() {
        "text" | "string" | "character varying" | "char" | "bpchar" | "character" | "nvarchar" => {
            "varchar"
        }
        "int" | "int4" | "signed" => "integer",
        "int8" | "int64" | "long" => "bigint",
        "int2" | "short" => "smallint",
        "float8" | "double precision" | "float64" => "double",
        "float4" | "real" => "float",
        "numeric" | "number" | "bignumeric" => "decimal",
        "boolean" | "logical" => "boolean",
        "bool" => "boolean",
        "timestamp without time zone" | "timestamp_ntz" | "datetime" => "timestamp",
        "timestamp with time zone" | "timestamp_tz" => "timestamptz",
        other => other,
    }
    .to_string();
    match args {
        Some(args) if base == "decimal" => format!("{base}({}", args.replace(' ', "")),
        // A nested type keeps its full text; a varchar length is not a type change.
        Some(_) if matches!(base.as_str(), "struct" | "map" | "array" | "enum") => lower,
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names() {
        assert_eq!(ModelId("model.shop.orders".into()).short(), "orders");
        assert_eq!(ModelId("model.shop.orders.v2".into()).short(), "orders.v2");
        assert_eq!(
            ModelId("source.shop.raw.orders".into()).short(),
            "raw.orders"
        );
        assert_eq!(
            ModelId("test.shop.not_null_orders_id.abc123".into()).short(),
            "not_null_orders_id"
        );
    }

    #[test]
    fn type_spellings_agree() {
        assert_eq!(normalize_type("VARCHAR(20)"), normalize_type("text"));
        assert_eq!(normalize_type("INT"), normalize_type("integer"));
        assert_eq!(normalize_type("NUMERIC(10, 2)"), "decimal(10,2)");
        assert_ne!(normalize_type("integer"), normalize_type("bigint"));
    }

    #[test]
    fn names_fold_by_dialect() {
        assert_eq!(Dialect::DuckDb.fold("Id", true), "id");
        assert_eq!(Dialect::Snowflake.fold("Id", false), "ID");
        assert_eq!(Dialect::Snowflake.fold("Id", true), "Id");
        assert_eq!(Dialect::Postgres.fold("Id", true), "Id");
    }
}
