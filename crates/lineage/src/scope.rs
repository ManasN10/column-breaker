//! Name resolution: from a name in the SQL to the column it means.

use crate::{Origin, OutputColumn};
use cb_model::{Dialect, ModelId};
use sqlparser::ast::Ident;

/// A table, nested query or function in a `FROM` clause.
#[derive(Debug, Clone, Default)]
pub(crate) struct Relation {
    /// The names it answers to: an alias, or database, schema and table.
    pub names: Vec<String>,
    pub columns: Vec<OutputColumn>,
    pub open: bool,
    /// Models whose full column list flows into this relation.
    pub star_from: Vec<ModelId>,
    /// A second name for the only column, as in `range(5) AS i`, where `i.i`
    /// and `i.range` are the same.
    pub also: Option<String>,
}

impl Relation {
    pub fn find(&self, name: &str) -> Option<OutputColumn> {
        if self.also.as_deref() == Some(name) {
            return self.columns.first().cloned();
        }
        let mut found = self.columns.iter().filter(|column| column.name == name);
        let mut first = found.next()?.clone();
        // Two columns with one name happen after `SELECT *` over a join.
        for other in found {
            merge_origins(&mut first.origins, &other.origins);
        }
        Some(first)
    }

    fn answers_to(&self, qualifier: &[String]) -> bool {
        self.names.ends_with(qualifier)
    }
}

pub(crate) fn merge_origins(into: &mut Vec<Origin>, from: &[Origin]) {
    for origin in from {
        if !into.contains(origin) {
            into.push(origin.clone());
        }
    }
}

pub(crate) fn merge_models(into: &mut Vec<ModelId>, from: &[ModelId]) {
    for id in from {
        if !into.contains(id) {
            into.push(id.clone());
        }
    }
}

/// How names from the select list can be used in a clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Aliases {
    No,
    /// Table columns win, aliases are the fallback.
    Fallback,
    /// Aliases win, as in `ORDER BY`.
    First,
}

#[derive(Clone, Copy)]
pub(crate) struct Scope<'a> {
    pub relations: &'a [Relation],
    /// Columns merged by `JOIN ... USING`.
    pub merged: &'a [String],
    pub select_list: &'a [OutputColumn],
    pub aliases: Aliases,
    pub outer: Option<&'a Scope<'a>>,
}

#[derive(Debug, Clone)]
pub(crate) enum Hit {
    Column(OutputColumn),
    /// A table name used as a value, meaning the whole row.
    Row(Vec<Origin>),
    Ambiguous(Vec<ModelId>),
    Missing(Vec<ModelId>),
    Unsure(Vec<ModelId>),
}

impl Scope<'_> {
    pub fn resolve(&self, parts: &[Ident], dialect: Dialect) -> Hit {
        let names: Vec<String> = parts
            .iter()
            .map(|part| dialect.fold(&part.value, part.quote_style.is_some()))
            .collect();
        if names.len() == 1 {
            return self.bare(&names[0]);
        }
        if let Some(hit) = self.qualified(&names) {
            return hit;
        }
        // Not a table, so `a.b` reads field `b` of a struct column `a`.
        match self.bare(&names[0]) {
            Hit::Column(column) => Hit::Column(derived(column, &names[1..])),
            other => other,
        }
    }

    fn qualified(&self, names: &[String]) -> Option<Hit> {
        for split in (1..names.len()).rev() {
            let (qualifier, rest) = names.split_at(split);
            for relation in self.relations {
                if !relation.answers_to(qualifier) {
                    continue;
                }
                return Some(match relation.find(&rest[0]) {
                    Some(column) if rest.len() == 1 => Hit::Column(column),
                    Some(column) => Hit::Column(derived(column, &rest[1..])),
                    None if relation.open => Hit::Unsure(relation.star_from.clone()),
                    None => Hit::Missing(relation.star_from.clone()),
                });
            }
        }
        self.outer.and_then(|outer| outer.qualified(names))
    }

    fn bare(&self, name: &str) -> Hit {
        let alias = || {
            self.select_list
                .iter()
                .find(|column| column.name == name)
                .cloned()
                .map(Hit::Column)
        };
        if self.aliases == Aliases::First
            && let Some(hit) = alias()
        {
            return hit;
        }
        let matches: Vec<(OutputColumn, &Relation)> = self
            .relations
            .iter()
            .filter_map(|relation| relation.find(name).map(|column| (column, relation)))
            .collect();
        if matches.len() > 1 && !self.merged.iter().any(|merged| merged == name) {
            if self.aliases == Aliases::Fallback
                && let Some(hit) = alias()
            {
                return hit;
            }
            let mut models = Vec::new();
            for (_, relation) in &matches {
                merge_models(&mut models, &relation.star_from);
            }
            return Hit::Ambiguous(models);
        }
        let mut matches = matches.into_iter().map(|(column, _)| column);
        if let Some(mut first) = matches.next() {
            for other in matches {
                merge_origins(&mut first.origins, &other.origins);
            }
            return Hit::Column(first);
        }
        if self.aliases == Aliases::Fallback
            && let Some(hit) = alias()
        {
            return hit;
        }
        if let Some(relation) = self
            .relations
            .iter()
            .find(|relation| relation.names.last().is_some_and(|last| last == name))
        {
            let mut origins = Vec::new();
            for column in &relation.columns {
                merge_origins(&mut origins, &column.origins);
            }
            for origin in &mut origins {
                origin.direct = false;
            }
            return Hit::Row(origins);
        }
        let mut models = Vec::new();
        for relation in self.relations {
            merge_models(&mut models, &relation.star_from);
        }
        let open = self.relations.iter().any(|relation| relation.open);
        match self.outer.map(|outer| outer.bare(name)) {
            Some(Hit::Missing(more)) => {
                merge_models(&mut models, &more);
                if open {
                    Hit::Unsure(models)
                } else {
                    Hit::Missing(models)
                }
            }
            Some(Hit::Unsure(more)) => {
                merge_models(&mut models, &more);
                Hit::Unsure(models)
            }
            Some(found) => found,
            None if open => Hit::Unsure(models),
            None => Hit::Missing(models),
        }
    }
}

fn derived(mut column: OutputColumn, fields: &[String]) -> OutputColumn {
    let path = fields.join(".");
    for origin in &mut column.origins {
        origin.direct = false;
    }
    column.local = format!("{}.{path}", column.local);
    column.deep = format!("{}.{path}", column.deep);
    column.data_type = None;
    column
}
