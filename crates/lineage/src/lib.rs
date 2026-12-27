//! Column lineage: which columns each model reads, and what it does with them.

mod expr;
mod parse;
mod query;
mod scope;

pub use parse::{ParseFailure, parse};

use cb_model::{Column, Dialect, Edge, ModelId, Node, NodeKind, Project, Usage, normalize_type};
use petgraph::algo::toposort;
use petgraph::graph::{DiGraph, NodeIndex};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Where a value came from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Origin {
    pub column: Column,
    /// True while the value is passed along untouched.
    pub direct: bool,
    pub compared: bool,
}

/// One column of a table, nested query or model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputColumn {
    pub name: String,
    pub origins: Vec<Origin>,
    /// The normalized expression in terms of the columns of this model's parents.
    pub local: String,
    /// The same, but followed all the way up to sources. Renaming a column
    /// upstream changes `local` and leaves `deep` alone.
    pub deep: String,
    pub data_type: Option<String>,
    /// True when no step between the parent and here names the column.
    pub star: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Problem {
    /// A name that is not in any table in scope. `candidates` are the models
    /// whose columns reach that scope through a table name or `SELECT *`.
    Missing {
        name: String,
        candidates: Vec<ModelId>,
        usage: Usage,
        line: u64,
    },
    /// A bare name that more than one table in scope has.
    Ambiguous {
        name: String,
        candidates: Vec<ModelId>,
        usage: Usage,
        line: u64,
    },
    /// The two halves of a set operation have a different number of columns.
    UnionWidth {
        left: usize,
        right: usize,
        candidates: Vec<ModelId>,
    },
}

impl Problem {
    /// Identity without the line number, to recognise a problem that was
    /// already there before the pull request.
    pub fn key(&self) -> String {
        match self {
            Problem::Missing { name, usage, .. } => format!("missing {name} {usage:?}"),
            Problem::Ambiguous { name, usage, .. } => format!("ambiguous {name} {usage:?}"),
            Problem::UnionWidth { .. } => "union".to_string(),
        }
    }
}

/// A name that may or may not exist, because a table in scope has unknown columns.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unsure {
    pub name: String,
    pub candidates: Vec<ModelId>,
}

/// What a name in the SQL turned out to mean.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    pub origins: Vec<Origin>,
    pub found: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownReason {
    pub reason: String,
    pub line: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct NodeLineage {
    pub columns: Vec<OutputColumn>,
    /// True when there may be columns beyond `columns`.
    pub open: bool,
    pub edges: Vec<Edge>,
    pub problems: Vec<Problem>,
    /// Problems in a part of the SQL that the warehouse never looks at.
    pub dormant: Vec<Problem>,
    pub unsure: Vec<Unsure>,
    pub bindings: Vec<Binding>,
    /// Grouping, distinct and join keys, as (local, deep) expressions.
    pub grain: Vec<(String, String)>,
    /// Set when this model could not be understood.
    pub unknown: Option<UnknownReason>,
}

impl NodeLineage {
    pub fn column(&self, name: &str) -> Option<&OutputColumn> {
        self.columns.iter().find(|column| column.name == name)
    }
}

pub type Lineage = BTreeMap<ModelId, NodeLineage>;

/// Analyzes every node, parents first.
pub fn analyze(project: &Project, dialect: Dialect) -> Lineage {
    let relations = Relations::new(project);
    let mut done = Lineage::new();
    for id in parents_first(project) {
        let node = &project.nodes[&id];
        let lineage = analyze_node(node, project, &relations, &done, dialect);
        done.insert(id, lineage);
    }
    done
}

fn parents_first(project: &Project) -> Vec<ModelId> {
    let mut graph: DiGraph<ModelId, ()> = DiGraph::new();
    let index: HashMap<&ModelId, NodeIndex> = project
        .nodes
        .keys()
        .map(|id| (id, graph.add_node(id.clone())))
        .collect();
    for node in project.nodes.values() {
        for parent in &node.depends_on {
            if let Some(&from) = index.get(parent) {
                graph.add_edge(from, index[&node.id], ());
            }
        }
    }
    match toposort(&graph, None) {
        Ok(order) => order.into_iter().map(|i| graph[i].clone()).collect(),
        // dbt refuses cycles, so this only happens with a damaged manifest. A
        // parent that is not analyzed yet counts as having unknown columns.
        Err(_) => project.nodes.keys().cloned().collect(),
    }
}

fn analyze_node(
    node: &Node,
    project: &Project,
    relations: &Relations,
    done: &Lineage,
    dialect: Dialect,
) -> NodeLineage {
    if matches!(node.kind, NodeKind::Source | NodeKind::Seed) {
        return outside_columns(node, dialect, false);
    }
    let failed = |reason: String, line: Option<u64>| {
        // The catalog may describe an older version of this model, so its
        // columns are a hint about what exists and never proof of what doesn't.
        let mut lineage = outside_columns(node, dialect, true);
        lineage.unknown = Some(UnknownReason { reason, line });
        lineage
    };
    let Some(sql) = &node.sql else {
        let reason = node.no_sql.clone().unwrap_or_else(|| "no SQL".into());
        return failed(reason, None);
    };
    let query = match parse(sql, dialect) {
        Ok(query) => query,
        Err(error) => {
            return failed(
                format!("cannot parse the SQL: {}", error.reason),
                error.line,
            );
        }
    };
    // dbt_utils writes this comment when it could not ask the warehouse for a
    // column list, so the SQL that runs will be different.
    let placeholder = sql
        .contains("This star is only output during dbt compile")
        .then(|| {
            "was compiled without the tables it reads, so its column list is a placeholder"
                .to_string()
        });
    let mut analyzer = query::Analyzer::new(&node.id, dialect, project, relations, done);
    let output = analyzer.analyze(&query);
    let mut lineage = NodeLineage {
        open: output.open,
        columns: output.columns,
        problems: analyzer.problems.into_iter().collect(),
        dormant: analyzer.dormant.into_iter().collect(),
        unsure: analyzer.unsure.into_iter().collect(),
        bindings: analyzer.bindings,
        grain: analyzer.grain,
        unknown: analyzer
            .unsupported
            .or(placeholder)
            .map(|reason| UnknownReason { reason, line: None }),
        edges: Vec::new(),
    };
    if node.kind == NodeKind::Snapshot {
        for name in [
            "dbt_scd_id",
            "dbt_updated_at",
            "dbt_valid_from",
            "dbt_valid_to",
        ] {
            lineage.columns.push(made_here(node, name, dialect));
        }
    }
    let mut edges: BTreeSet<Edge> = analyzer.edges;
    for column in &lineage.columns {
        for origin in &column.origins {
            edges.insert(Edge {
                from: origin.column.clone(),
                to: Column::new(&node.id, &column.name),
                usage: if origin.direct {
                    Usage::Select
                } else {
                    Usage::Expression
                },
                direct: origin.direct,
                compared: origin.compared,
            });
        }
    }
    lineage.edges = edges.into_iter().collect();
    lineage.grain.sort();
    if lineage.open && lineage.unknown.is_none() && node.kind != NodeKind::Test {
        lineage.unknown = Some(UnknownReason {
            reason: "selects * from a table whose columns are not known".into(),
            line: None,
        });
    }
    lineage
}

fn made_here(node: &Node, name: &str, dialect: Dialect) -> OutputColumn {
    let name = dialect.fold(name, false);
    let text = format!("{}.{name}", node.id);
    OutputColumn {
        name,
        origins: Vec::new(),
        local: text.clone(),
        deep: text,
        data_type: None,
        star: false,
    }
}

/// Columns for a node whose SQL can't be used, from the catalog or seed header.
fn outside_columns(node: &Node, dialect: Dialect, always_open: bool) -> NodeLineage {
    let columns = node.known_columns.iter().flatten().map(|column| {
        // Catalog names are stored the way the warehouse compares them.
        OutputColumn {
            data_type: column.data_type.as_deref().map(normalize_type),
            ..made_here(node, &column.name, dialect)
        }
    });
    let columns = columns
        .zip(node.known_columns.iter().flatten())
        .map(|(mut out, known)| {
            // Seed headers are unquoted text; catalog names are exact.
            let exact = known.data_type.is_some();
            out.name = dialect.fold(&known.name, exact);
            out.local = format!("{}.{}", node.id, out.name);
            out.deep = out.local.clone();
            out
        })
        .collect();
    NodeLineage {
        columns,
        open: always_open || node.known_columns.is_none(),
        ..NodeLineage::default()
    }
}

/// Finds the node behind a table name in compiled SQL.
pub(crate) struct Relations {
    by_name: HashMap<String, Option<ModelId>>,
    ephemeral: HashMap<String, ModelId>,
}

impl Relations {
    fn new(project: &Project) -> Self {
        let mut by_name: HashMap<String, Option<ModelId>> = HashMap::new();
        let mut ephemeral = HashMap::new();
        for node in project.nodes.values() {
            if node.kind == NodeKind::Test {
                continue;
            }
            let parts: Vec<String> = node.relation.iter().map(|p| p.to_lowercase()).collect();
            if node.ephemeral {
                if let Some(name) = parts.last() {
                    ephemeral.insert(format!("__dbt__cte__{name}"), node.id.clone());
                }
                continue;
            }
            for start in 0..parts.len() {
                by_name
                    .entry(parts[start..].join("."))
                    // Two nodes share this short name, so it identifies neither.
                    .and_modify(|found| {
                        if found.as_ref() != Some(&node.id) {
                            *found = None;
                        }
                    })
                    .or_insert_with(|| Some(node.id.clone()));
            }
        }
        Relations { by_name, ephemeral }
    }

    pub(crate) fn find(&self, parts: &[String]) -> Option<&ModelId> {
        let name = parts.join(".").to_lowercase();
        self.by_name.get(&name).and_then(Option::as_ref)
    }

    pub(crate) fn find_ephemeral(&self, cte: &str) -> Option<&ModelId> {
        self.ephemeral.get(&cte.to_lowercase())
    }
}
