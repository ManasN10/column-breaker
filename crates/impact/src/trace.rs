//! Follows columns between models: up to the change, and down to its uses.

use cb_diff::{Changes, Version, arrived_by_star, left_by_star};
use cb_model::{Change, Column, Edge, ModelId, NodeKind, Usage};
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::{Dfs, EdgeRef};
use std::collections::{HashMap, HashSet, VecDeque};

/// The change behind a problem, and the way from it to the model that has it.
pub(crate) struct Cause {
    pub column: Column,
    pub change: Change,
    pub path: Vec<Column>,
}

pub(crate) struct Tracer<'a> {
    pub base: Version<'a>,
    pub head: Version<'a>,
    pub changes: &'a Changes,
    columns: DiGraph<Column, &'a Edge>,
    column_index: HashMap<Column, NodeIndex>,
    models: DiGraph<ModelId, ()>,
    model_index: HashMap<ModelId, NodeIndex>,
}

impl<'a> Tracer<'a> {
    pub fn new(base: Version<'a>, head: Version<'a>, changes: &'a Changes) -> Self {
        let mut columns = DiGraph::new();
        let mut column_index: HashMap<Column, NodeIndex> = HashMap::new();
        for edge in head.lineage.values().flat_map(|node| &node.edges) {
            let mut node = |column: &Column| {
                *column_index
                    .entry(column.clone())
                    .or_insert_with(|| columns.add_node(column.clone()))
            };
            let (from, to) = (node(&edge.from), node(&edge.to));
            columns.add_edge(from, to, edge);
        }
        let mut models = DiGraph::new();
        let model_index: HashMap<ModelId, NodeIndex> = head
            .project
            .nodes
            .keys()
            .map(|id| (id.clone(), models.add_node(id.clone())))
            .collect();
        for node in head.project.nodes.values() {
            for parent in &node.depends_on {
                if let Some(&from) = model_index.get(parent) {
                    models.add_edge(from, model_index[&node.id], ());
                }
            }
        }
        Tracer {
            base,
            head,
            changes,
            columns,
            column_index,
            models,
            model_index,
        }
    }

    /// True when the base version has the column and the head version surely doesn't.
    pub fn is_lost(&self, column: &Column) -> bool {
        self.base.column(column).is_some()
            && self.head.is_known(&column.model)
            && self.head.column(column).is_none()
    }

    fn is_new(&self, column: &Column) -> bool {
        self.head.column(column).is_some()
            && self.base.is_known(&column.model)
            && self.base.column(column).is_none()
    }

    /// Why `name` is no longer in one of `candidates`.
    pub fn why_lost(&self, name: &str, candidates: &[ModelId]) -> Option<Cause> {
        let start = candidates
            .iter()
            .map(|model| Column::new(model, name))
            .find(|column| self.is_lost(column))?;
        let path = climb(start, |column| {
            left_by_star(self.base.column(column)?, self.base, self.head)
        });
        let column = path[0].clone();
        let change = self
            .changes
            .columns
            .get(&column)
            .cloned()
            .unwrap_or(Change::Removed);
        Some(Cause {
            column,
            change,
            path,
        })
    }

    /// Why `name` is now in one of `candidates` when it wasn't before.
    pub fn why_new(&self, name: &str, candidates: &[ModelId]) -> Option<Cause> {
        let start = candidates
            .iter()
            .map(|model| Column::new(model, name))
            .find(|column| self.is_new(column))?;
        let path = climb(start, |column| {
            arrived_by_star(self.head.column(column)?, self.base)
        });
        let new = &path[0];
        // A rename is an old name lost and a new name gained: report the old.
        let renamed = self.changes.columns.iter().find(|(column, change)| {
            column.model == new.model && matches!(change, Change::Renamed { to } if *to == new.name)
        });
        let (column, change) = match renamed {
            Some((column, change)) => (column.clone(), change.clone()),
            None => (new.clone(), Change::Added),
        };
        Some(Cause {
            column,
            change,
            path,
        })
    }

    /// Every use of a column in the head version, following it while it is
    /// passed along untouched. Each use comes with the path to it.
    pub fn uses(&self, column: &Column) -> Vec<(Vec<Column>, &'a Edge)> {
        let Some(&start) = self.column_index.get(column) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([(start, vec![column.clone()])]);
        while let Some((at, path)) = queue.pop_front() {
            for link in self.columns.edges(at) {
                let edge = *link.weight();
                let mut path = path.clone();
                path.push(edge.to.clone());
                if edge.usage == Usage::Select && edge.direct && seen.insert(link.target()) {
                    queue.push_back((link.target(), path.clone()));
                }
                found.push((path, edge));
            }
        }
        found
    }

    /// Everything below a model, not counting tests.
    pub fn below(&self, model: &ModelId) -> Vec<ModelId> {
        let Some(&start) = self.model_index.get(model) else {
            return Vec::new();
        };
        let mut walk = Dfs::new(&self.models, start);
        let mut found = Vec::new();
        while let Some(at) = walk.next(&self.models) {
            let id = &self.models[at];
            if at != start && self.head.project.nodes[id].kind != NodeKind::Test {
                found.push(id.clone());
            }
        }
        found.sort();
        found
    }

    pub fn has_children(&self, model: &ModelId) -> bool {
        self.model_index.get(model).is_some_and(|&at| {
            self.models
                .neighbors_directed(at, Direction::Outgoing)
                .next()
                .is_some()
        })
    }

    /// Dashboards that read any of these models.
    pub fn exposures<'m>(&self, models: impl IntoIterator<Item = &'m ModelId>) -> Vec<String> {
        let models: HashSet<&ModelId> = models.into_iter().collect();
        self.head
            .project
            .exposures
            .iter()
            .filter(|exposure| exposure.depends_on.iter().any(|id| models.contains(id)))
            .map(|exposure| exposure.name.clone())
            .collect()
    }
}

/// Walks up from `start` and returns the path from the top down to it.
fn climb(start: Column, parent: impl Fn(&Column) -> Option<Column>) -> Vec<Column> {
    let mut path = vec![start];
    while let Some(up) = parent(&path[path.len() - 1]) {
        if path.contains(&up) {
            break;
        }
        path.push(up);
    }
    path.reverse();
    path
}
