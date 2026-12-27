//! Random SQL never panics, whatever the dialect.

use cb_lineage::analyze;
use cb_model::{Dialect, ModelId, Node, NodeKind, Project, TypedColumn};
use proptest::prelude::*;

fn name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "a", "b", "t.a", "s.b", "\"A\"", "missing", "t", "c.d.e",
    ])
    .prop_map(str::to_string)
}

fn expr() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        name(),
        Just("1".to_string()),
        Just("'x'".to_string()),
        Just("null".to_string()),
    ];
    leaf.prop_recursive(4, 24, 3, |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} + {b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{a} = {b}")),
            inner.clone().prop_map(|a| format!("sum({a})")),
            inner.clone().prop_map(|a| format!("cast({a} as varchar)")),
            inner
                .clone()
                .prop_map(|a| format!("list_transform({a}, x -> x)")),
            (inner.clone(), inner.clone())
                .prop_map(|(a, b)| format!("case when {a} then {b} else {a} end")),
            (inner.clone(), inner.clone())
                .prop_map(|(a, b)| format!("row_number() over (partition by {a} order by {b})")),
            inner.prop_map(|a| format!("(select {a} from s where a = 1)")),
        ]
    })
}

fn query() -> impl Strategy<Value = String> {
    let item = prop_oneof![
        Just("*".to_string()),
        Just("t.*".to_string()),
        Just("* exclude (a)".to_string()),
        Just("* except (missing)".to_string()),
        (expr(), name()).prop_map(|(e, _)| format!("{e} as z")),
        expr(),
    ];
    let select = (
        prop::collection::vec(item, 1..4),
        prop::sample::select(vec![
            "t",
            "t, s",
            "t join s using (a)",
            "t left join s on t.a = s.b",
            "(select * from t) as t",
            "unnest([1, 2]) as t",
            "t natural join s",
            "nowhere as t",
        ]),
        prop::option::of(expr()),
        prop::option::of(1..5usize),
    )
        .prop_map(|(items, from, filter, group)| {
            let filter = filter.map(|f| format!(" where {f}")).unwrap_or_default();
            let group = group.map(|g| format!(" group by {g}")).unwrap_or_default();
            format!("select {} from {from}{filter}{group}", items.join(", "))
        });
    select.prop_recursive(3, 12, 2, |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{a} union all {b}")),
            (inner.clone(), inner.clone())
                .prop_map(|(a, b)| format!("with c as ({a}), t as (select * from c) {b}")),
            inner.prop_map(|a| format!("select * from ({a}) as t")),
        ]
    })
}

fn project(sql: String) -> Project {
    let node = |name: &str, sql: Option<String>| Node {
        id: ModelId(format!("model.p.{name}")),
        kind: if sql.is_some() {
            NodeKind::Model
        } else {
            NodeKind::Seed
        },
        relation: vec![name.to_string()],
        depends_on: ["t", "s"]
            .iter()
            .filter(|_| sql.is_some())
            .map(|parent| ModelId(format!("model.p.{parent}")))
            .collect(),
        sql,
        no_sql: None,
        ephemeral: false,
        known_columns: Some(
            ["a", "b"]
                .map(|name| TypedColumn {
                    name: name.into(),
                    data_type: None,
                })
                .into(),
        ),
        contract: None,
        path: String::new(),
        checksum: String::new(),
    };
    let nodes = [node("t", None), node("s", None), node("zz", Some(sql))];
    Project {
        nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
        ..Project::default()
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn random_queries_never_panic(sql in query()) {
        for dialect in [Dialect::DuckDb, Dialect::Snowflake, Dialect::BigQuery, Dialect::Postgres] {
            analyze(&project(sql.clone()), dialect);
        }
    }

    #[test]
    fn random_text_never_panics(sql in "[ -~\n]{0,80}") {
        analyze(&project(format!("select {sql}")), Dialect::DuckDb);
    }
}
