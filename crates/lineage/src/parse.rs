//! SQL text to syntax tree.

use cb_model::Dialect;
use sqlparser::ast::{Query, Statement};
use sqlparser::dialect::{
    BigQueryDialect, Dialect as SqlDialect, DuckDbDialect, GenericDialect, PostgreSqlDialect,
    SnowflakeDialect,
};
use sqlparser::parser::Parser;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseFailure {
    pub reason: String,
    pub line: Option<u64>,
}

/// Parses one query. The generic dialect accepts a few forms the specific ones
/// do not, so it gets a second try before the model is called unknown.
pub fn parse(sql: &str, dialect: Dialect) -> Result<Box<Query>, ParseFailure> {
    let specific: &dyn SqlDialect = match dialect {
        Dialect::DuckDb => &DuckDbDialect {},
        Dialect::Snowflake => &SnowflakeDialect {},
        Dialect::BigQuery => &BigQueryDialect {},
        Dialect::Postgres => &PostgreSqlDialect {},
    };
    attempt(sql, specific).or_else(|first| attempt(sql, &GenericDialect {}).map_err(|_| first))
}

fn attempt(sql: &str, dialect: &dyn SqlDialect) -> Result<Box<Query>, ParseFailure> {
    let statements = Parser::new(dialect)
        .with_recursion_limit(150)
        .try_with_sql(sql)
        .and_then(|mut parser| parser.parse_statements())
        .map_err(|error| failure(&error.to_string()))?;
    let mut statements = statements.into_iter();
    match (statements.next(), statements.next()) {
        (Some(Statement::Query(query)), None) => Ok(query),
        (None, _) => Err(ParseFailure {
            reason: "no SQL statement".into(),
            line: None,
        }),
        (Some(_), None) => Err(ParseFailure {
            reason: "not a SELECT query".into(),
            line: Some(1),
        }),
        (Some(_), Some(_)) => Err(ParseFailure {
            reason: "more than one SQL statement".into(),
            line: None,
        }),
    }
}

fn failure(message: &str) -> ParseFailure {
    let message = message
        .trim_start_matches("sql parser error: ")
        .trim_start_matches("ParserError(\"");
    let (reason, line) = match message.split_once(" at Line: ") {
        Some((reason, rest)) => {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            (reason, digits.parse().ok())
        }
        None => (message, None),
    };
    ParseFailure {
        reason: reason.to_string(),
        line,
    }
}
