//! Walks one expression: finds the names in it and writes it in normal form.

use cb_model::{Dialect, normalize_type};
use sqlparser::ast::{
    AccessExpr, BinaryOperator, CastKind, Expr, Function, FunctionArg, FunctionArgExpr,
    FunctionArguments, Ident, InTarget, ObjectNamePart, Query, Value, ValueWithSpan, VisitMut,
    VisitorMut,
};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::ControlFlow;

/// A name used in an expression.
#[derive(Debug, Clone)]
pub(crate) struct Site {
    pub parts: Vec<Ident>,
    pub compared: bool,
}

/// An expression with its names pulled out and replaced by numbered slots.
pub(crate) struct Walked {
    pub sites: Vec<Site>,
    pub subqueries: Vec<Query>,
    /// The expression is only a name, so the value is passed along untouched.
    pub is_name: bool,
    pub has_aggregate: bool,
    /// Uses DuckDB's `COLUMNS(...)`, which can produce any number of columns.
    pub expands: bool,
    pub cast_to: Option<String>,
    template: String,
}

impl Walked {
    pub fn new(expr: &Expr, dialect: Dialect) -> Self {
        let mut copy = strip(expr).clone();
        let is_name = matches!(copy, Expr::Identifier(_) | Expr::CompoundIdentifier(_));
        let cast_to = type_of(&copy);
        let mut collector = Collector {
            dialect,
            ..Collector::default()
        };
        let _ = copy.visit(&mut collector);
        Walked {
            is_name,
            cast_to,
            template: copy.to_string(),
            sites: collector.sites,
            subqueries: collector.subqueries,
            has_aggregate: collector.has_aggregate,
            expands: collector.expands,
        }
    }

    /// The normal form, with each slot filled in by the caller.
    pub fn text(&self, fill: impl Fn(usize) -> String) -> String {
        let mut out = String::new();
        let mut rest = self.template.as_str();
        while let Some(start) = rest.find(OPEN) {
            out.push_str(&rest[..start]);
            let after = &rest[start + OPEN.len_utf8()..];
            let Some(end) = after.find(CLOSE) else { break };
            match after[..end].parse() {
                Ok(slot) => out.push_str(&fill(slot)),
                Err(_) => out.push_str(&after[..end]),
            }
            rest = &after[end + CLOSE.len_utf8()..];
        }
        out.push_str(rest);
        shorten(out)
    }
}

/// Normal forms are only ever compared, and nesting them would grow without
/// limit, so long ones are replaced by a hash.
pub(crate) fn shorten(text: String) -> String {
    if text.len() <= 200 {
        return text;
    }
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("#{:016x}", hasher.finish())
}

const OPEN: char = '\u{27e6}';
const CLOSE: char = '\u{27e7}';

pub(crate) fn strip(mut expr: &Expr) -> &Expr {
    while let Expr::Nested(inner) = expr {
        expr = inner;
    }
    expr
}

fn type_of(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Cast { data_type, .. } => Some(normalize_type(&data_type.to_string())),
        Expr::Value(value) => match &value.value {
            Value::Number(text, _) if text.contains('.') => Some("decimal".into()),
            Value::Number(..) => Some("integer".into()),
            Value::SingleQuotedString(_) => Some("varchar".into()),
            Value::Boolean(_) => Some("boolean".into()),
            _ => None,
        },
        Expr::Function(function) if function_name(function) == "count" => Some("bigint".into()),
        _ => None,
    }
}

fn function_name(function: &Function) -> String {
    match function.name.0.last() {
        Some(ObjectNamePart::Identifier(ident)) => ident.value.to_lowercase(),
        _ => String::new(),
    }
}

const AGGREGATES: &[&str] = &[
    "any_value",
    "approx_count_distinct",
    "arg_max",
    "arg_min",
    "array_agg",
    "avg",
    "bool_and",
    "bool_or",
    "count",
    "count_if",
    "countif",
    "first",
    "last",
    "list",
    "listagg",
    "logical_and",
    "logical_or",
    "max",
    "max_by",
    "median",
    "min",
    "min_by",
    "mode",
    "percentile_cont",
    "stddev",
    "string_agg",
    "sum",
    "variance",
];

/// Functions whose arguments can be a bare date part, as in `date_trunc(month, d)`.
const DATE_FUNCTIONS: &[&str] = &[
    "date_add",
    "date_diff",
    "date_part",
    "date_sub",
    "date_trunc",
    "dateadd",
    "datediff",
    "datetime_add",
    "datetime_diff",
    "datetime_sub",
    "datetime_trunc",
    "last_day",
    "time_slice",
    "time_trunc",
    "timediff",
    "timestamp_add",
    "timestamp_diff",
    "timestamp_sub",
    "timestamp_trunc",
    "timestampadd",
    "timestampdiff",
    "trunc",
];

const DATE_PARTS: &[&str] = &[
    "day",
    "dayofweek",
    "dayofyear",
    "days",
    "hour",
    "hours",
    "isoweek",
    "isoyear",
    "microsecond",
    "millisecond",
    "minute",
    "minutes",
    "month",
    "months",
    "nanosecond",
    "quarter",
    "quarters",
    "second",
    "seconds",
    "week",
    "weeks",
    "year",
    "years",
];

#[derive(Default)]
struct Collector {
    dialect: Dialect,
    sites: Vec<Site>,
    subqueries: Vec<Query>,
    depth: usize,
    lambdas: Vec<Vec<String>>,
    compared: HashSet<*const Expr>,
    has_aggregate: bool,
    expands: bool,
}

impl Collector {
    fn mark(&mut self, expr: &Expr) {
        self.compared.insert(std::ptr::from_ref(strip(expr)));
    }

    fn is_lambda_parameter(&self, ident: &Ident) -> bool {
        self.lambdas
            .iter()
            .flatten()
            .any(|name| name.eq_ignore_ascii_case(&ident.value))
    }

    fn take(&mut self, expr: &mut Expr, parts: Vec<Ident>) {
        if self.is_lambda_parameter(&parts[0]) {
            return;
        }
        let compared = self.compared.contains(&std::ptr::from_ref::<Expr>(expr));
        let slot = self.sites.len();
        self.sites.push(Site { parts, compared });
        *expr = Expr::Identifier(Ident::new(format!("{OPEN}{slot}{CLOSE}")));
    }

    fn function(&mut self, function: &mut Function) {
        let name = function_name(function);
        for part in &mut function.name.0 {
            if let ObjectNamePart::Identifier(ident) = part {
                ident.value = ident.value.to_lowercase();
                ident.quote_style = None;
            }
        }
        if name == "columns" && self.dialect == Dialect::DuckDb {
            self.expands = true;
        }
        if function.over.is_none() && AGGREGATES.contains(&name.as_str()) {
            self.has_aggregate = true;
        }
        if !DATE_FUNCTIONS.contains(&name.as_str()) {
            return;
        }
        let FunctionArguments::List(list) = &mut function.args else {
            return;
        };
        for arg in &mut list.args {
            if let FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) = arg
                && let Expr::Identifier(ident) = expr
                && ident.quote_style.is_none()
                && DATE_PARTS.contains(&ident.value.to_lowercase().as_str())
            {
                *expr = text_literal(&ident.value.to_lowercase());
            }
        }
    }
}

fn text_literal(text: &str) -> Expr {
    Expr::Value(Value::SingleQuotedString(text.to_string()).into())
}

fn is_comparison(op: &BinaryOperator) -> bool {
    use BinaryOperator::{Eq, Gt, GtEq, Lt, LtEq, NotEq, Spaceship};
    matches!(op, Eq | NotEq | Gt | GtEq | Lt | LtEq | Spaceship)
}

impl VisitorMut for Collector {
    type Break = ();

    fn pre_visit_query(&mut self, query: &mut Query) -> ControlFlow<()> {
        if self.depth == 0 {
            self.subqueries.push(query.clone());
        }
        self.depth += 1;
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _: &mut Query) -> ControlFlow<()> {
        self.depth -= 1;
        ControlFlow::Continue(())
    }

    fn pre_visit_value(&mut self, value: &mut ValueWithSpan) -> ControlFlow<()> {
        // Models can hold the time or id of the dbt run that compiled them.
        if let Value::SingleQuotedString(text) = &mut value.value
            && differs_every_run(text)
        {
            *text = "<run>".to_string();
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, expr: &mut Expr) -> ControlFlow<()> {
        if self.depth > 0 {
            return ControlFlow::Continue(());
        }
        match expr {
            Expr::Identifier(ident) => {
                let parts = vec![ident.clone()];
                self.take(expr, parts);
            }
            Expr::CompoundIdentifier(parts) => {
                let parts = parts.clone();
                self.take(expr, parts);
            }
            Expr::CompoundFieldAccess { access_chain, .. } => {
                // `a[1].b`: `b` is a field, not a column.
                for access in access_chain {
                    if let AccessExpr::Dot(field) = access {
                        *field = text_literal(&field.to_string().to_lowercase());
                    }
                }
            }
            Expr::BinaryOp { left, op, right } if is_comparison(op) => {
                self.mark(left);
                self.mark(right);
            }
            Expr::IsDistinctFrom(left, right) | Expr::IsNotDistinctFrom(left, right) => {
                self.mark(left);
                self.mark(right);
            }
            Expr::Between {
                expr, low, high, ..
            } => {
                self.mark(expr);
                self.mark(low);
                self.mark(high);
            }
            Expr::In { expr, target, .. } => {
                self.mark(expr);
                if let InTarget::List(items) = target {
                    for item in items.iter() {
                        self.mark(item);
                    }
                }
            }
            Expr::Like { expr, .. } | Expr::ILike { expr, .. } => self.mark(expr),
            Expr::Case {
                operand: Some(operand),
                ..
            } => self.mark(operand),
            Expr::Cast { kind, .. } if *kind == CastKind::DoubleColon => *kind = CastKind::Cast,
            Expr::Function(function) => self.function(function),
            Expr::Lambda(lambda) => {
                let names = lambda.params.iter().map(|p| p.name.value.clone());
                self.lambdas.push(names.collect());
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn post_visit_expr(&mut self, expr: &mut Expr) -> ControlFlow<()> {
        if self.depth == 0 && matches!(expr, Expr::Lambda(_)) {
            self.lambdas.pop();
        }
        ControlFlow::Continue(())
    }
}

/// A timestamp with microseconds, or a random UUID.
fn differs_every_run(text: &str) -> bool {
    let shape: String = text
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    let timestamp = shape.starts_with("0000-00-00 00:00:00.000000")
        || shape.starts_with("0000-00-00T00:00:00.000000");
    let groups: Vec<&str> = text.split('-').collect();
    let uuid = groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups[2].starts_with('4')
        && text.chars().all(|c| c == '-' || c.is_ascii_hexdigit());
    timestamp || uuid
}
