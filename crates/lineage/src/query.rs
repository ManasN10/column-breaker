//! Walks queries: `WITH`, `FROM`, joins, select lists and set operations.

use crate::expr::{Walked, shorten, strip};
use crate::scope::{Aliases, Hit, Relation, Scope, merge_models, merge_origins};
use crate::{Binding, Lineage, Origin, OutputColumn, Problem, Relations, Unsure};
use cb_model::{Column, Dialect, Edge, ModelId, Project, Usage};
use sqlparser::ast::{
    Distinct, ExcludeSelectItem, Expr, FunctionArg, FunctionArgExpr, GroupByExpr, Ident,
    JoinConstraint, JoinOperator, NamedWindowExpr, ObjectName, ObjectNamePart, OrderByExpr,
    OrderByKind, Query, RenameSelectItem, Select, SelectItem, SelectItemQualifiedWildcardKind,
    SetExpr, SetOperator, SetQuantifier, TableAlias, TableFactor, Value, WildcardAdditionalOptions,
};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// Each `WITH` entry with a number, so uses of it can be counted.
type Ctes = HashMap<String, (usize, Rc<Relation>)>;

pub(crate) struct Analyzer<'a> {
    id: &'a ModelId,
    dialect: Dialect,
    project: &'a Project,
    relations: &'a Relations,
    done: &'a Lineage,
    pub edges: BTreeSet<Edge>,
    pub problems: BTreeSet<Problem>,
    pub unsure: BTreeSet<Unsure>,
    pub grain: Vec<(String, String)>,
    pub unsupported: Option<String>,
    /// Problems inside `WITH` entries that nothing reads.
    pub dormant: BTreeSet<Problem>,
    /// What each name in the SQL turned out to mean, in reading order.
    pub bindings: Vec<Binding>,
    next_cte: usize,
    used_ctes: BTreeSet<usize>,
}

struct CteRecord {
    number: usize,
    problems: BTreeSet<Problem>,
    reads: BTreeSet<usize>,
}

/// What one expression reads, and its normal forms.
struct Evaluated {
    column: OutputColumn,
    has_aggregate: bool,
    expands: bool,
}

const PSEUDO_COLUMNS: &[&str] = &[
    "_file_name",
    "_partitiondate",
    "_partitiontime",
    "_table_suffix",
    "ctid",
    "current_date",
    "current_time",
    "current_timestamp",
    "current_user",
    "localtime",
    "localtimestamp",
    "rowid",
    "session_user",
    "sysdate",
    "user",
    "xmin",
];

impl<'a> Analyzer<'a> {
    pub fn new(
        id: &'a ModelId,
        dialect: Dialect,
        project: &'a Project,
        relations: &'a Relations,
        done: &'a Lineage,
    ) -> Self {
        Analyzer {
            id,
            dialect,
            project,
            relations,
            done,
            edges: BTreeSet::new(),
            problems: BTreeSet::new(),
            unsure: BTreeSet::new(),
            grain: Vec::new(),
            unsupported: None,
            dormant: BTreeSet::new(),
            bindings: Vec::new(),
            next_cte: 0,
            used_ctes: BTreeSet::new(),
        }
    }

    pub fn analyze(&mut self, query: &Query) -> Relation {
        let mut output = self.query(query, &Ctes::new(), None);
        // A table can't hold two columns with one name.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for column in &mut output.columns {
            let count = seen.entry(column.name.clone()).or_default();
            if *count > 0 {
                column.name = format!("{}_{count}", column.name);
            }
            *count += 1;
        }
        output
    }

    fn give_up(&mut self, what: &str) {
        if self.unsupported.is_none() {
            self.unsupported = Some(format!("uses {what}, which is not supported"));
        }
    }

    fn fold(&self, ident: &Ident) -> String {
        self.dialect.fold(&ident.value, ident.quote_style.is_some())
    }

    fn query(&mut self, query: &Query, ctes: &Ctes, outer: Option<&Scope>) -> Relation {
        let mut ctes = ctes.clone();
        let mut entries: Vec<CteRecord> = Vec::new();
        let used_before = std::mem::take(&mut self.used_ctes);
        for cte in query.with.iter().flat_map(|with| &with.cte_tables) {
            let recursive = query.with.as_ref().is_some_and(|with| with.recursive);
            let name = self.fold(&cte.alias.name);
            let number = self.next_cte;
            self.next_cte += 1;
            if let Some(model) = self.relations.find_ephemeral(&name) {
                // dbt pastes ephemeral models in as nested queries. They are
                // nodes of their own, so changes are blamed on them.
                let relation = self.model_relation(model);
                ctes.insert(name, (number, Rc::new(relation)));
                continue;
            }
            let problems = std::mem::take(&mut self.problems);
            if recursive && let SetExpr::SetOperation { left, .. } = cte.query.body.as_ref() {
                let mut first = self.set_expr(left, None, &ctes, outer);
                self.rename_columns(&mut first, Some(&cte.alias));
                ctes.insert(name.clone(), (number, Rc::new(first)));
            }
            let mut relation = self.query(&cte.query, &ctes, outer);
            self.rename_columns(&mut relation, Some(&cte.alias));
            ctes.insert(name, (number, Rc::new(relation)));
            entries.push(CteRecord {
                number,
                problems: std::mem::replace(&mut self.problems, problems),
                reads: std::mem::take(&mut self.used_ctes),
            });
        }
        if !query.pipe_operators.is_empty() {
            self.give_up("pipe syntax");
        }
        let order_by: Option<&[OrderByExpr]> = match query.order_by.as_ref().map(|o| &o.kind) {
            Some(OrderByKind::Expressions(items)) => Some(items),
            _ => None,
        };
        let output = self.set_expr(&query.body, order_by, &ctes, outer);
        // Last to first, since an entry can only read the ones before it.
        for entry in entries.into_iter().rev() {
            // DuckDB never looks inside an entry that nothing reads. Other
            // warehouses check it and fail.
            if self.dialect != Dialect::DuckDb || self.used_ctes.contains(&entry.number) {
                self.problems.extend(entry.problems);
                self.used_ctes.extend(entry.reads);
            } else {
                self.dormant.extend(entry.problems);
            }
        }
        self.used_ctes.extend(used_before);
        output
    }

    fn set_expr(
        &mut self,
        body: &SetExpr,
        order_by: Option<&[OrderByExpr]>,
        ctes: &Ctes,
        outer: Option<&Scope>,
    ) -> Relation {
        match body {
            SetExpr::Select(select) => self.select(select, order_by.unwrap_or(&[]), ctes, outer),
            SetExpr::Query(query) => self.query(query, ctes, outer),
            SetExpr::SetOperation {
                left,
                right,
                op,
                set_quantifier,
            } => {
                let left = self.set_expr(left, None, ctes, outer);
                let right = self.set_expr(right, None, ctes, outer);
                let output = self.combine(left, right, *op, *set_quantifier);
                let own = [output.clone()];
                let scope = Scope {
                    relations: &own,
                    merged: &[],
                    select_list: &[],
                    aliases: Aliases::No,
                    outer,
                };
                for item in order_by.unwrap_or(&[]) {
                    if ordinal(&item.expr).is_none() {
                        self.uses(&item.expr, &scope, ctes, Usage::OrderBy);
                    }
                }
                output
            }
            SetExpr::Values(values) => {
                let scope = Scope {
                    relations: &[],
                    merged: &[],
                    select_list: &[],
                    aliases: Aliases::No,
                    outer,
                };
                let mut columns = Vec::new();
                for (row, items) in values.rows.iter().enumerate() {
                    for (index, item) in items.iter().enumerate() {
                        let value = self.evaluate(item, &scope, ctes, Usage::Expression);
                        if row == 0 {
                            columns.push(OutputColumn {
                                name: self.dialect.fold(&format!("col{index}"), false),
                                ..value.column
                            });
                        }
                    }
                }
                Relation {
                    columns,
                    ..Relation::default()
                }
            }
            SetExpr::Table(table) => {
                let parts = [&table.schema_name, &table.table_name];
                let parts: Vec<String> = parts
                    .into_iter()
                    .flatten()
                    .map(|ident| ident.value.clone())
                    .collect();
                match self.relations.find(&parts) {
                    Some(model) => self.model_relation(model),
                    None => open_relation(parts),
                }
            }
            _ => {
                self.give_up("a statement that writes data");
                open_relation(Vec::new())
            }
        }
    }

    fn combine(
        &mut self,
        left: Relation,
        right: Relation,
        op: SetOperator,
        quantifier: SetQuantifier,
    ) -> Relation {
        use SetQuantifier::{All, AllByName, ByName, DistinctByName};
        let by_name = matches!(quantifier, ByName | AllByName | DistinctByName);
        if op == SetOperator::Union && !matches!(quantifier, All | AllByName) {
            self.grain
                .push(("union distinct".into(), "union distinct".into()));
        }
        let open = left.open || right.open;
        let mut star_from = left.star_from.clone();
        merge_models(&mut star_from, &right.star_from);
        if !by_name && !open && left.columns.len() != right.columns.len() {
            self.problems.insert(Problem::UnionWidth {
                left: left.columns.len(),
                right: right.columns.len(),
                candidates: star_from.clone(),
            });
        }
        let mut columns = left.columns;
        if by_name {
            for other in right.columns {
                match columns.iter_mut().find(|column| column.name == other.name) {
                    Some(column) => blend(column, &other),
                    None => columns.push(other),
                }
            }
        } else {
            for (column, other) in columns.iter_mut().zip(&right.columns) {
                blend(column, other);
            }
        }
        Relation {
            names: Vec::new(),
            columns,
            open,
            star_from,
            also: None,
        }
    }

    fn select(
        &mut self,
        select: &Select,
        order_by: &[OrderByExpr],
        ctes: &Ctes,
        outer: Option<&Scope>,
    ) -> Relation {
        if !select.lateral_views.is_empty() {
            self.give_up("LATERAL VIEW");
        }
        if !select.connect_by.is_empty() {
            self.give_up("CONNECT BY");
        }
        let mut relations: Vec<Relation> = Vec::new();
        let mut merged: Vec<String> = Vec::new();
        for table in &select.from {
            let relation = self.factor(&table.relation, &relations, ctes, outer);
            relations.push(relation);
            for join in &table.joins {
                let relation = self.factor(&join.relation, &relations, ctes, outer);
                relations.push(relation);
                self.join(&join.join_operator, &relations, &mut merged, ctes, outer);
            }
        }

        let lateral = matches!(self.dialect, Dialect::DuckDb | Dialect::Snowflake);
        let mut output = Relation::default();
        let mut plain: Vec<(String, String)> = Vec::new();
        for item in &select.projection {
            let scope = Scope {
                relations: &relations,
                merged: &merged,
                select_list: &output.columns.clone(),
                aliases: if lateral {
                    Aliases::Fallback
                } else {
                    Aliases::No
                },
                outer,
            };
            let (expr, names) = match item {
                SelectItem::UnnamedExpr(expr) => (expr, vec![self.implied_name(expr)]),
                SelectItem::ExprWithAlias { expr, alias } => (expr, vec![self.fold(alias)]),
                SelectItem::ExprWithAliases { expr, aliases } => {
                    (expr, aliases.iter().map(|alias| self.fold(alias)).collect())
                }
                SelectItem::Wildcard(options) => {
                    self.star(None, options, &scope, ctes, &mut output);
                    continue;
                }
                SelectItem::QualifiedWildcard(kind, options) => {
                    self.star(Some(kind), options, &scope, ctes, &mut output);
                    continue;
                }
            };
            let value = self.evaluate(expr, &scope, ctes, Usage::Expression);
            if value.expands {
                output.open = true;
                for relation in &relations {
                    merge_models(&mut output.star_from, &relation.star_from);
                }
                continue;
            }
            if !value.has_aggregate {
                plain.push((value.column.local.clone(), value.column.deep.clone()));
            }
            for name in names {
                output.columns.push(OutputColumn {
                    name,
                    ..value.column.clone()
                });
            }
        }
        if select.projection.is_empty() && !relations.is_empty() {
            // DuckDB's `FROM t` is short for `SELECT * FROM t`.
            let scope = Scope {
                relations: &relations,
                merged: &merged,
                select_list: &[],
                aliases: Aliases::No,
                outer,
            };
            let options = WildcardAdditionalOptions::default();
            self.star(None, &options, &scope, ctes, &mut output);
        }

        let list = output.columns.clone();
        let scope = |aliases: Aliases| Scope {
            relations: &relations,
            merged: &merged,
            select_list: &list,
            aliases,
            outer,
        };
        let where_aliases = if lateral {
            Aliases::Fallback
        } else {
            Aliases::No
        };
        for filter in select.selection.iter().chain(&select.prewhere) {
            self.uses(filter, &scope(where_aliases), ctes, Usage::Filter);
        }
        self.group_by(&select.group_by, &scope(Aliases::Fallback), ctes, &plain);
        let having_aliases = if self.dialect == Dialect::Postgres {
            Aliases::No
        } else {
            Aliases::Fallback
        };
        for filter in select.having.iter() {
            self.uses(filter, &scope(having_aliases), ctes, Usage::Filter);
        }
        for filter in select.qualify.iter() {
            self.uses(filter, &scope(Aliases::Fallback), ctes, Usage::Filter);
        }
        for window in &select.named_window {
            if let NamedWindowExpr::WindowSpec(spec) = &window.1 {
                let order = spec.order_by.iter().map(|item| &item.expr);
                for expr in spec.partition_by.iter().chain(order) {
                    self.uses(expr, &scope(Aliases::No), ctes, Usage::Expression);
                }
            }
        }
        match &select.distinct {
            Some(Distinct::Distinct) => self.grain.push(("distinct".into(), "distinct".into())),
            Some(Distinct::On(items)) => {
                for item in items {
                    let key = self.uses(item, &scope(Aliases::Fallback), ctes, Usage::GroupBy);
                    self.grain.push((
                        format!("distinct on {}", key.local),
                        format!("distinct on {}", key.deep),
                    ));
                }
            }
            _ => {}
        }
        for item in order_by {
            match ordinal(&item.expr) {
                Some(position) => {
                    if let Some(column) = list.get(position - 1) {
                        self.emit(&column.origins, Usage::OrderBy, false);
                    }
                }
                None => {
                    self.uses(&item.expr, &scope(Aliases::First), ctes, Usage::OrderBy);
                }
            }
        }
        output
    }

    fn group_by(
        &mut self,
        group_by: &GroupByExpr,
        scope: &Scope,
        ctes: &Ctes,
        plain: &[(String, String)],
    ) {
        let mut keys: Vec<(String, String)> = Vec::new();
        match group_by {
            GroupByExpr::All(_) => keys.extend(plain.iter().cloned()),
            GroupByExpr::Expressions(items, _) => {
                for item in items {
                    let position = ordinal(item).and_then(|n| scope.select_list.get(n - 1));
                    match position {
                        Some(column) => {
                            self.emit(&column.origins, Usage::GroupBy, false);
                            keys.push((column.local.clone(), column.deep.clone()));
                        }
                        None => {
                            let key = self.uses(item, scope, ctes, Usage::GroupBy);
                            keys.push((key.local, key.deep));
                        }
                    }
                }
            }
        }
        if !keys.is_empty() {
            keys.sort();
            let (local, deep): (Vec<_>, Vec<_>) = keys.into_iter().unzip();
            self.grain.push((
                shorten(format!("group by {}", local.join(", "))),
                shorten(format!("group by {}", deep.join(", "))),
            ));
        }
    }

    fn join(
        &mut self,
        operator: &JoinOperator,
        relations: &[Relation],
        merged: &mut Vec<String>,
        ctes: &Ctes,
        outer: Option<&Scope>,
    ) {
        use JoinOperator as J;
        let (kind, constraint) = match operator {
            J::Join(c) | J::Inner(c) => ("inner", c),
            J::Left(c) | J::LeftOuter(c) => ("left", c),
            J::Right(c) | J::RightOuter(c) => ("right", c),
            J::FullOuter(c) => ("full", c),
            J::CrossJoin(c) => ("cross", c),
            J::Semi(c) | J::LeftSemi(c) | J::RightSemi(c) => ("semi", c),
            J::Anti(c) | J::LeftAnti(c) | J::RightAnti(c) => ("anti", c),
            J::StraightJoin(c) => ("inner", c),
            J::AsOf {
                match_condition,
                constraint,
            } => {
                let seen = merged.clone();
                let scope = join_scope(relations, &seen, outer);
                self.uses(match_condition, &scope, ctes, Usage::JoinKey);
                ("asof", constraint)
            }
            J::CrossApply | J::OuterApply => return,
            J::ArrayJoin | J::LeftArrayJoin | J::InnerArrayJoin => {
                self.give_up("ARRAY JOIN");
                return;
            }
        };
        match constraint {
            JoinConstraint::On(on) => {
                let seen = merged.clone();
                let scope = join_scope(relations, &seen, outer);
                let key = self.uses(on, &scope, ctes, Usage::JoinKey);
                self.grain.push((
                    shorten(format!("{kind} join {}", key.local)),
                    shorten(format!("{kind} join {}", key.deep)),
                ));
            }
            JoinConstraint::Using(names) | JoinConstraint::UsingAlias(names, _) => {
                let (left, right) = relations.split_at(relations.len() - 1);
                for name in names {
                    let Some(ident) = last_ident(name) else {
                        continue;
                    };
                    let folded = self.fold(ident);
                    let line = ident.span.start.line;
                    let mut sides = Vec::new();
                    for side in [left, right] {
                        // Several tables on the left may have it when it was
                        // already merged by an earlier join.
                        let found: Vec<OutputColumn> =
                            side.iter().filter_map(|r| r.find(&folded)).collect();
                        if found.is_empty() {
                            let mut models = Vec::new();
                            for relation in side {
                                merge_models(&mut models, &relation.star_from);
                            }
                            if side.iter().any(|relation| relation.open) {
                                self.note_unsure(folded.clone(), models);
                            } else {
                                self.problems.insert(Problem::Missing {
                                    name: folded.clone(),
                                    candidates: models,
                                    usage: Usage::JoinKey,
                                    line,
                                });
                            }
                        }
                        for column in found {
                            self.emit(&column.origins, Usage::JoinKey, true);
                            sides.push(column);
                        }
                    }
                    let local: Vec<&str> = sides.iter().map(|c| c.local.as_str()).collect();
                    let deep: Vec<&str> = sides.iter().map(|c| c.deep.as_str()).collect();
                    self.grain.push((
                        shorten(format!("{kind} join using {}", local.join(" = "))),
                        shorten(format!("{kind} join using {}", deep.join(" = "))),
                    ));
                    merged.push(folded);
                }
            }
            JoinConstraint::Natural => self.give_up("NATURAL JOIN"),
            JoinConstraint::None => {}
        }
    }

    fn factor(
        &mut self,
        factor: &TableFactor,
        before: &[Relation],
        ctes: &Ctes,
        outer: Option<&Scope>,
    ) -> Relation {
        // Nested queries and functions may read tables to their left.
        let lateral = join_scope(before, &[], outer);
        match factor {
            TableFactor::Table {
                name, alias, args, ..
            } => {
                if let Some(args) = args {
                    self.function_args(&args.args, &lateral, ctes);
                    return self.table_function(name, alias.as_ref());
                }
                let parts = self.name_parts(name);
                let folded: Vec<String> = parts.iter().map(|ident| self.fold(ident)).collect();
                let raw: Vec<String> = parts.iter().map(|ident| ident.value.clone()).collect();
                let cte = (folded.len() == 1).then(|| ctes.get(&folded[0])).flatten();
                let mut relation = match (cte, self.relations.find(&raw)) {
                    (Some((number, cte)), _) => {
                        self.used_ctes.insert(*number);
                        cte.as_ref().clone()
                    }
                    (None, Some(model)) => self.model_relation(model),
                    (None, None) => open_relation(Vec::new()),
                };
                relation.names = folded;
                self.rename_columns(&mut relation, alias.as_ref());
                relation
            }
            TableFactor::Derived {
                subquery, alias, ..
            } => {
                let mut relation = self.query(subquery, ctes, Some(&lateral));
                relation.names = Vec::new();
                self.rename_columns(&mut relation, alias.as_ref());
                relation
            }
            TableFactor::NestedJoin {
                table_with_joins,
                alias,
            } => {
                let mut inner = vec![self.factor(&table_with_joins.relation, before, ctes, outer)];
                let mut merged = Vec::new();
                for join in &table_with_joins.joins {
                    let relation = self.factor(&join.relation, &inner, ctes, outer);
                    inner.push(relation);
                    self.join(&join.join_operator, &inner, &mut merged, ctes, outer);
                }
                if inner.len() == 1 && alias.is_none() {
                    return inner.remove(0);
                }
                if alias.is_none() {
                    // Inner tables stay visible by their own names outside the
                    // parentheses, which one relation can't express.
                    self.give_up("a join in parentheses");
                }
                let mut relation = Relation::default();
                for part in inner {
                    relation.open |= part.open;
                    merge_models(&mut relation.star_from, &part.star_from);
                    relation.columns.extend(part.columns);
                }
                self.rename_columns(&mut relation, alias.as_ref());
                relation
            }
            TableFactor::Function {
                name, args, alias, ..
            } => {
                self.function_args(args, &lateral, ctes);
                self.table_function(name, alias.as_ref())
            }
            TableFactor::TableFunction { expr, alias } => {
                self.uses(expr, &lateral, ctes, Usage::Expression);
                let mut relation = open_relation(Vec::new());
                self.rename_columns(&mut relation, alias.as_ref());
                relation
            }
            TableFactor::UNNEST {
                alias, array_exprs, ..
            } => {
                for expr in array_exprs {
                    self.uses(expr, &lateral, ctes, Usage::Expression);
                }
                let mut relation = self.function_relation(&["unnest"], alias.as_ref());
                // Elsewhere the alias can stand for a struct with its own fields.
                relation.open = self.dialect != Dialect::DuckDb;
                relation
            }
            TableFactor::Pivot {
                table,
                aggregate_functions,
                value_column,
                alias,
                ..
            } => {
                let inner = [self.factor(table, before, ctes, outer)];
                let scope = join_scope(&inner, &[], outer);
                for item in aggregate_functions {
                    self.uses(&item.expr, &scope, ctes, Usage::Expression);
                }
                for expr in value_column {
                    self.uses(expr, &scope, ctes, Usage::GroupBy);
                }
                self.reshaped(inner, alias.as_ref())
            }
            TableFactor::Unpivot {
                table,
                columns,
                alias,
                ..
            } => {
                let inner = [self.factor(table, before, ctes, outer)];
                let scope = join_scope(&inner, &[], outer);
                for item in columns {
                    self.uses(&item.expr, &scope, ctes, Usage::Expression);
                }
                self.reshaped(inner, alias.as_ref())
            }
            _ => {
                self.give_up("an uncommon table expression");
                open_relation(Vec::new())
            }
        }
    }

    /// `PIVOT` and `UNPIVOT` name columns after data, so the result is open.
    fn reshaped(&self, [mut inner]: [Relation; 1], alias: Option<&TableAlias>) -> Relation {
        inner.open = true;
        inner.names = Vec::new();
        self.rename_columns(&mut inner, alias);
        inner
    }

    fn function_args(&mut self, args: &[FunctionArg], scope: &Scope, ctes: &Ctes) {
        for arg in args {
            let (FunctionArg::Named { arg, .. }
            | FunctionArg::ExprNamed { arg, .. }
            | FunctionArg::Unnamed(arg)) = arg;
            if let FunctionArgExpr::Expr(expr) = arg {
                self.uses(expr, scope, ctes, Usage::Expression);
            }
        }
    }

    fn table_function(&self, name: &ObjectName, alias: Option<&TableAlias>) -> Relation {
        let function = last_ident(name).map(|ident| ident.value.to_lowercase());
        match function.as_deref() {
            Some(name @ ("generate_series" | "range" | "unnest")) => {
                self.function_relation(&[name], alias)
            }
            Some("flatten") => {
                self.function_relation(&["seq", "key", "path", "index", "value", "this"], alias)
            }
            _ => {
                let mut relation = open_relation(Vec::new());
                self.rename_columns(&mut relation, alias);
                relation
            }
        }
    }

    fn function_relation(&self, columns: &[&str], alias: Option<&TableAlias>) -> Relation {
        let column = |name: String| OutputColumn {
            local: format!("function.{name}"),
            deep: format!("function.{name}"),
            name,
            origins: Vec::new(),
            data_type: None,
            star: false,
        };
        let mut relation = Relation {
            columns: columns
                .iter()
                .map(|name| column(self.dialect.fold(name, false)))
                .collect(),
            ..Relation::default()
        };
        // With one column, the alias also names that column.
        if let (1, Some(alias)) = (columns.len(), alias)
            && alias.columns.is_empty()
        {
            relation.also = Some(relation.columns[0].name.clone());
            relation.columns[0] = column(self.fold(&alias.name));
        }
        self.rename_columns(&mut relation, alias);
        relation
    }

    fn model_relation(&self, model: &ModelId) -> Relation {
        let known = self.done.get(model);
        if model == self.id || known.is_none() {
            return Relation {
                star_from: vec![model.clone()],
                ..open_relation(Vec::new())
            };
        }
        let lineage = &self.done[model];
        debug_assert!(self.project.nodes.contains_key(model));
        let columns = lineage.columns.iter().map(|column| OutputColumn {
            name: column.name.clone(),
            origins: vec![Origin {
                column: Column::new(model, &column.name),
                direct: true,
                compared: false,
            }],
            local: format!("{model}.{}", column.name),
            deep: column.deep.clone(),
            data_type: column.data_type.clone(),
            star: true,
        });
        Relation {
            names: Vec::new(),
            columns: columns.collect(),
            open: lineage.open,
            star_from: vec![model.clone()],
            also: None,
        }
    }

    fn name_parts(&self, name: &ObjectName) -> Vec<Ident> {
        let mut parts = Vec::new();
        for part in &name.0 {
            if let ObjectNamePart::Identifier(ident) = part {
                // BigQuery allows `project.dataset.table` in one pair of quotes.
                if self.dialect == Dialect::BigQuery && ident.value.contains('.') {
                    parts.extend(ident.value.split('.').map(|piece| Ident {
                        value: piece.to_string(),
                        ..ident.clone()
                    }));
                } else {
                    parts.push(ident.clone());
                }
            }
        }
        parts
    }

    fn rename_columns(&self, relation: &mut Relation, alias: Option<&TableAlias>) {
        let Some(alias) = alias else { return };
        relation.names = vec![self.fold(&alias.name)];
        if !alias.columns.is_empty() {
            for (column, new) in relation.columns.iter_mut().zip(&alias.columns) {
                column.name = self.fold(&new.name);
                column.star = false;
            }
            if relation.columns.is_empty() {
                let made = alias.columns.iter().map(|new| OutputColumn {
                    name: self.fold(&new.name),
                    origins: Vec::new(),
                    local: format!("function.{}", self.fold(&new.name)),
                    deep: format!("function.{}", self.fold(&new.name)),
                    data_type: None,
                    star: false,
                });
                relation.columns = made.collect();
            }
        }
    }

    fn star(
        &mut self,
        kind: Option<&SelectItemQualifiedWildcardKind>,
        options: &WildcardAdditionalOptions,
        scope: &Scope,
        ctes: &Ctes,
        output: &mut Relation,
    ) {
        let relations: Vec<Relation> = match kind {
            None => scope.relations.to_vec(),
            Some(SelectItemQualifiedWildcardKind::ObjectName(name)) => {
                let names: Vec<String> = self
                    .name_parts(name)
                    .iter()
                    .map(|ident| self.fold(ident))
                    .collect();
                let found = scope.relations.iter().find(|r| r.names.ends_with(&names));
                match found {
                    Some(relation) => vec![relation.clone()],
                    // The fields of a struct column, which nothing declares.
                    None => vec![open_relation(Vec::new())],
                }
            }
            Some(SelectItemQualifiedWildcardKind::Expr(expr)) => {
                self.uses(expr, scope, ctes, Usage::Expression);
                vec![open_relation(Vec::new())]
            }
        };
        let open = relations.iter().any(|relation| relation.open);
        output.open |= open || options.opt_ilike.is_some();
        let mut star_from = Vec::new();
        for relation in &relations {
            merge_models(&mut star_from, &relation.star_from);
        }

        let mut columns: Vec<OutputColumn> = Vec::new();
        for relation in &relations {
            for column in &relation.columns {
                let is_merged = kind.is_none() && scope.merged.contains(&column.name);
                match columns
                    .iter_mut()
                    .find(|c| is_merged && c.name == column.name)
                {
                    Some(first) => merge_origins(&mut first.origins, &column.origins),
                    None => columns.push(column.clone()),
                }
            }
        }
        if let Some(ilike) = &options.opt_ilike {
            let wanted = ilike.pattern.replace('%', "").to_lowercase();
            columns.retain(|column| column.name.to_lowercase().contains(&wanted));
        }

        let mut dropped: Vec<&Ident> = Vec::new();
        match &options.opt_exclude {
            Some(ExcludeSelectItem::Single(name)) => dropped.extend(last_ident(name)),
            Some(ExcludeSelectItem::Multiple(names)) => {
                dropped.extend(names.iter().filter_map(last_ident));
            }
            None => {}
        }
        if let Some(except) = &options.opt_except {
            dropped.push(&except.first_element);
            dropped.extend(&except.additional_elements);
        }
        for ident in dropped {
            if self.must_have(&columns, ident, open, &star_from) {
                let name = self.fold(ident);
                columns.retain(|column| column.name != name);
            }
        }
        if let Some(replace) = &options.opt_replace {
            for item in &replace.items {
                let value = self.evaluate(&item.expr, scope, ctes, Usage::Expression);
                if self.must_have(&columns, &item.column_name, open, &star_from) {
                    let name = self.fold(&item.column_name);
                    for column in columns.iter_mut().filter(|column| column.name == name) {
                        *column = OutputColumn {
                            name: name.clone(),
                            star: false,
                            ..value.column.clone()
                        };
                    }
                }
            }
        }
        let renames = match &options.opt_rename {
            Some(RenameSelectItem::Single(item)) => std::slice::from_ref(item),
            Some(RenameSelectItem::Multiple(items)) => items.as_slice(),
            None => &[],
        };
        for item in renames {
            if self.must_have(&columns, &item.ident, open, &star_from) {
                let (from, to) = (self.fold(&item.ident), self.fold(&item.alias));
                for column in columns.iter_mut().filter(|column| column.name == from) {
                    column.name.clone_from(&to);
                    column.star = false;
                }
            }
        }
        merge_models(&mut output.star_from, &star_from);
        output.columns.extend(columns);
    }

    /// `EXCLUDE`, `REPLACE` and `RENAME` fail when the column isn't there.
    fn must_have(
        &mut self,
        columns: &[OutputColumn],
        ident: &Ident,
        open: bool,
        candidates: &[ModelId],
    ) -> bool {
        let name = self.fold(ident);
        if columns.iter().any(|column| column.name == name) {
            return true;
        }
        if open {
            self.note_unsure(name, candidates.to_vec());
        } else {
            self.problems.insert(Problem::Missing {
                name,
                candidates: candidates.to_vec(),
                usage: Usage::Select,
                line: ident.span.start.line,
            });
        }
        false
    }

    fn note_unsure(&mut self, name: String, candidates: Vec<ModelId>) {
        if !candidates.is_empty() {
            self.unsure.insert(Unsure { name, candidates });
        }
    }

    /// Evaluates an expression whose only effect is on the rows.
    fn uses(&mut self, expr: &Expr, scope: &Scope, ctes: &Ctes, usage: Usage) -> OutputColumn {
        self.evaluate(expr, scope, ctes, usage).column
    }

    fn emit(&mut self, origins: &[Origin], usage: Usage, compared: bool) {
        for origin in origins {
            self.edges.insert(Edge {
                from: origin.column.clone(),
                to: Column::new(self.id, "*"),
                usage,
                direct: origin.direct,
                compared: compared || origin.compared,
            });
        }
    }

    fn evaluate(&mut self, expr: &Expr, scope: &Scope, ctes: &Ctes, usage: Usage) -> Evaluated {
        let walked = Walked::new(expr, self.dialect);
        let mut origins: Vec<Origin> = Vec::new();
        let mut texts: Vec<(String, String)> = Vec::new();
        let mut passed: Option<OutputColumn> = None;
        for site in &walked.sites {
            let last = &site.parts[site.parts.len() - 1];
            let line = last.span.start.line;
            let folded = self.fold(last);
            let as_written = || (folded.clone(), folded.clone());
            let hit = scope.resolve(&site.parts, self.dialect);
            let name = self.missing_name(&site.parts, scope);
            self.bindings.push(Binding {
                name: name.clone(),
                origins: match &hit {
                    Hit::Column(column) => column.origins.clone(),
                    _ => Vec::new(),
                },
                found: matches!(hit, Hit::Column(_)),
            });
            match hit {
                Hit::Column(column) => {
                    texts.push((column.local.clone(), column.deep.clone()));
                    let mut found = column.origins.clone();
                    for origin in &mut found {
                        origin.compared |= site.compared;
                    }
                    if usage != Usage::Expression {
                        self.emit(&found, usage, false);
                    }
                    merge_origins(&mut origins, &found);
                    passed = Some(column);
                }
                Hit::Row(found) => {
                    texts.push(as_written());
                    if usage != Usage::Expression {
                        self.emit(&found, usage, false);
                    }
                    merge_origins(&mut origins, &found);
                }
                Hit::Ambiguous(candidates) => {
                    let text = as_written();
                    self.problems.insert(Problem::Ambiguous {
                        name: text.0.clone(),
                        candidates,
                        usage: self.projected(usage, &walked),
                        line,
                    });
                    texts.push(text);
                }
                Hit::Missing(candidates) => {
                    let text = as_written();
                    // `name` is the part that is missing: `a` in `a.b` when `a` is a
                    // struct column, otherwise the column after the table.
                    if !self.is_pseudo(&site.parts) {
                        self.problems.insert(Problem::Missing {
                            name,
                            candidates,
                            usage: self.projected(usage, &walked),
                            line,
                        });
                    }
                    texts.push(text);
                }
                Hit::Unsure(candidates) => {
                    texts.push(as_written());
                    self.note_unsure(name, candidates);
                }
            }
        }
        for query in &walked.subqueries {
            let inner = self.query(query, ctes, Some(scope));
            for column in inner.columns {
                if usage != Usage::Expression {
                    self.emit(&column.origins, usage, true);
                }
                merge_origins(&mut origins, &column.origins);
            }
        }
        let column = match passed {
            Some(column) if walked.is_name => column,
            _ => {
                for origin in &mut origins {
                    origin.direct = false;
                }
                OutputColumn {
                    name: String::new(),
                    origins,
                    local: shorten(walked.text(|slot| texts[slot].0.clone())),
                    deep: shorten(walked.text(|slot| texts[slot].1.clone())),
                    data_type: walked.cast_to.clone(),
                    star: false,
                }
            }
        };
        Evaluated {
            column: OutputColumn {
                star: false,
                ..column
            },
            has_aggregate: walked.has_aggregate,
            expands: walked.expands,
        }
    }

    fn projected(&self, usage: Usage, walked: &Walked) -> Usage {
        if usage == Usage::Expression && walked.is_name {
            Usage::Select
        } else {
            usage
        }
    }

    fn missing_name(&self, parts: &[Ident], scope: &Scope) -> String {
        if parts.len() == 1 {
            return self.fold(&parts[0]);
        }
        let names: Vec<String> = parts.iter().map(|part| self.fold(part)).collect();
        let mut current = Some(scope);
        while let Some(scope) = current {
            for split in (1..names.len()).rev() {
                let hit = scope
                    .relations
                    .iter()
                    .any(|relation| relation.names.ends_with(&names[..split]));
                if hit {
                    return names[split].clone();
                }
            }
            current = scope.outer;
        }
        names[0].clone()
    }

    fn is_pseudo(&self, parts: &[Ident]) -> bool {
        let last = parts[parts.len() - 1].value.to_lowercase();
        last.starts_with('$') || PSEUDO_COLUMNS.contains(&last.as_str())
    }

    /// The name a warehouse gives a column with no alias. Only plain names are
    /// sure to match, and nothing sensible refers to the others.
    fn implied_name(&self, expr: &Expr) -> String {
        match strip(expr) {
            Expr::Identifier(ident) => self.fold(ident),
            Expr::CompoundIdentifier(parts) => parts
                .last()
                .map(|ident| self.fold(ident))
                .unwrap_or_default(),
            other => self.dialect.fold(&other.to_string(), false),
        }
    }
}

fn join_scope<'s>(
    relations: &'s [Relation],
    merged: &'s [String],
    outer: Option<&'s Scope<'s>>,
) -> Scope<'s> {
    Scope {
        relations,
        merged,
        select_list: &[],
        aliases: Aliases::No,
        outer,
    }
}

fn open_relation(names: Vec<String>) -> Relation {
    Relation {
        names,
        open: true,
        ..Relation::default()
    }
}

fn blend(column: &mut OutputColumn, other: &OutputColumn) {
    merge_origins(&mut column.origins, &other.origins);
    column.local = shorten(format!("{} | {}", column.local, other.local));
    column.deep = shorten(format!("{} | {}", column.deep, other.deep));
    if column.data_type != other.data_type {
        column.data_type = None;
    }
}

fn last_ident(name: &ObjectName) -> Option<&Ident> {
    match name.0.last() {
        Some(ObjectNamePart::Identifier(ident)) => Some(ident),
        _ => None,
    }
}

/// `2` in `GROUP BY 2`.
fn ordinal(expr: &Expr) -> Option<usize> {
    let Expr::Value(value) = strip(expr) else {
        return None;
    };
    match &value.value {
        Value::Number(text, _) => text.parse().ok().filter(|n| *n > 0),
        _ => None,
    }
}
