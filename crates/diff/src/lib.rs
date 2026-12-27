//! Compares the columns of two versions of a project.

use cb_lineage::{Lineage, NodeLineage, OutputColumn};
use cb_model::{Change, Column, ModelId, NodeKind, Project, normalize_type};
use std::collections::BTreeMap;

/// One side of the comparison.
#[derive(Clone, Copy)]
pub struct Version<'a> {
    pub project: &'a Project,
    pub lineage: &'a Lineage,
}

impl<'a> Version<'a> {
    pub fn column(&self, column: &Column) -> Option<&'a OutputColumn> {
        self.lineage.get(&column.model)?.column(&column.name)
    }

    /// True when the full column list of a node is known.
    pub fn is_known(&self, model: &ModelId) -> bool {
        self.lineage
            .get(model)
            .is_some_and(|node| !node.open && node.unknown.is_none())
    }

    fn data_type(&self, column: &Column) -> Option<String> {
        let inferred = self.column(column)?.data_type.clone();
        inferred.or_else(|| {
            let node = self.project.nodes.get(&column.model)?;
            let known = node.known_columns.as_ref()?;
            known
                .iter()
                .find(|known| known.name.eq_ignore_ascii_case(&column.name))
                .and_then(|known| known.data_type.as_deref())
                .map(normalize_type)
        })
    }
}

/// Every change, keyed by the column it happened to. Changes that only arrived
/// through `SELECT *` belong to the model they came from and are not repeated.
#[derive(Debug, Default)]
pub struct Changes {
    pub columns: BTreeMap<Column, Change>,
    pub grain: Vec<ModelId>,
}

pub fn compare(base: Version, head: Version) -> Changes {
    let mut changes = Changes::default();
    for (id, node) in &head.project.nodes {
        if node.kind == NodeKind::Test || !base.is_known(id) || !head.is_known(id) {
            continue;
        }
        let (old, new) = (&base.lineage[id], &head.lineage[id]);
        compare_columns(id, base, head, old, new, &mut changes);
        if grain_changed(old, new) {
            changes.grain.push(id.clone());
        }
    }
    changes
}

fn compare_columns(
    id: &ModelId,
    base: Version,
    head: Version,
    old: &NodeLineage,
    new: &NodeLineage,
    changes: &mut Changes,
) {
    let removed = old.columns.iter().filter(|c| new.column(&c.name).is_none());
    let mut added: Vec<&OutputColumn> = new
        .columns
        .iter()
        .filter(|c| old.column(&c.name).is_none())
        .filter(|c| arrived_by_star(c, base).is_none())
        .collect();
    for column in removed {
        if left_by_star(column, base, head).is_some() {
            continue;
        }
        let same = |other: &&OutputColumn| other.local == column.local || other.deep == column.deep;
        let change = match added.iter().position(same) {
            Some(index) => Change::Renamed {
                to: added.remove(index).name.clone(),
            },
            None => Change::Removed,
        };
        changes
            .columns
            .insert(Column::new(id, &column.name), change);
    }
    for column in added {
        changes
            .columns
            .insert(Column::new(id, &column.name), Change::Added);
    }
    for before in &old.columns {
        let Some(after) = new.column(&before.name) else {
            continue;
        };
        let column = Column::new(id, &before.name);
        if let Some((from, to)) = type_change(&column, base, head) {
            let inherited = after
                .origins
                .iter()
                .any(|origin| origin.direct && type_change(&origin.column, base, head).is_some());
            if !inherited {
                changes.columns.insert(column, Change::Retyped { from, to });
            }
        } else if before.local != after.local && before.deep != after.deep {
            changes.columns.insert(column, Change::LogicChanged);
        }
    }
}

fn type_change(column: &Column, base: Version, head: Version) -> Option<(String, String)> {
    let (from, to) = (base.data_type(column)?, head.data_type(column)?);
    (from != to).then_some((from, to))
}

/// The parent column whose loss took `column` with it, if it came by `SELECT *`.
pub fn left_by_star(column: &OutputColumn, base: Version, head: Version) -> Option<Column> {
    let gone = |column: &Column| {
        base.column(column).is_some()
            && head.is_known(&column.model)
            && head.column(column).is_none()
    };
    star_parent(column, gone)
}

/// The new parent column that brought `column` along by `SELECT *`.
pub fn arrived_by_star(column: &OutputColumn, base: Version) -> Option<Column> {
    star_parent(column, |column| {
        base.is_known(&column.model) && base.column(column).is_none()
    })
}

fn star_parent(column: &OutputColumn, test: impl Fn(&Column) -> bool) -> Option<Column> {
    if !column.star {
        return None;
    }
    column
        .origins
        .iter()
        .find(|origin| origin.direct && test(&origin.column))
        .map(|origin| origin.column.clone())
}

fn grain_changed(old: &NodeLineage, new: &NodeLineage) -> bool {
    let split = |node: &NodeLineage| {
        let (mut local, mut deep): (Vec<_>, Vec<_>) = node.grain.iter().cloned().unzip();
        local.sort();
        deep.sort();
        (local, deep)
    };
    let (old_local, old_deep) = split(old);
    let (new_local, new_deep) = split(new);
    old_local != new_local && old_deep != new_deep
}
