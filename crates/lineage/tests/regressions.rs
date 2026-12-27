//! Real failures from docs/INCIDENTS.md, one test each.

use cb_lineage::{NodeLineage, analyze};
use cb_model::{Dialect, ModelId, Node, NodeKind, Project, TypedColumn};

fn lineage(sql: &str, dialect: Dialect) -> NodeLineage {
    let node = |name: &str, kind: NodeKind, sql: Option<&str>| Node {
        id: ModelId(format!("model.p.{name}")),
        kind,
        relation: vec!["db".into(), "main".into(), name.into()],
        sql: sql.map(str::to_string),
        no_sql: None,
        ephemeral: false,
        known_columns: sql.is_none().then(|| {
            let columns = ["id", "status"].map(|name| TypedColumn {
                name: name.into(),
                data_type: None,
            });
            columns.into()
        }),
        contract: None,
        // Parents are analyzed first only if they are declared.
        depends_on: sql
            .iter()
            .map(|_| ModelId("model.p.orders".into()))
            .collect(),
        path: String::new(),
        checksum: String::new(),
    };
    let nodes = [
        node("orders", NodeKind::Seed, None),
        node("zz", NodeKind::Model, Some(sql)),
    ];
    let project = Project {
        nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
        ..Project::default()
    };
    analyze(&project, dialect)
        .remove(&ModelId("model.p.zz".into()))
        .unwrap()
}

#[test]
fn function_alias_and_function_name_are_the_same_column() {
    let found = lineage(
        "select i.generate_series as a, i.i as b from generate_series(1, 5) as i",
        Dialect::DuckDb,
    );
    assert!(found.problems.is_empty(), "{:?}", found.problems);
}

#[test]
fn placeholder_from_dbt_utils_is_unknown() {
    let found = lineage(
        "select 1 as source, /* No columns from any of the relations.\n\
         This star is only output during dbt compile, and exists to keep SQLFluff happy. */\n\
         * from orders",
        Dialect::DuckDb,
    );
    assert!(found.unknown.unwrap().reason.contains("placeholder"));
}

#[test]
fn unread_with_entry_only_fails_where_the_warehouse_checks_it() {
    let sql = "with unread as (select gone from orders) select id from orders";
    let duckdb = lineage(sql, Dialect::DuckDb);
    assert!(duckdb.problems.is_empty());
    assert_eq!(duckdb.dormant.len(), 1);
    let snowflake = lineage(sql, Dialect::Snowflake);
    assert_eq!(snowflake.problems.len(), 1, "{snowflake:?}");
}

#[test]
fn run_time_values_are_not_a_logic_change() {
    let at = |time: &str| {
        let sql = format!("select id, cast('{time}' as timestamp) as loaded_at from orders");
        lineage(&sql, Dialect::DuckDb).columns[1].local.clone()
    };
    assert_eq!(
        at("2026-12-27 17:17:11.831461+00:00"),
        at("2026-12-28 09:00:00.000001+00:00")
    );
    assert_ne!(at("2026-12-27"), at("2026-12-28"));
}
