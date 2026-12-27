//! Twenty small models whose edges were written down by hand before running them.

use cb_lineage::analyze;
use cb_model::{Dialect, ModelId, Node, NodeKind, Project, TypedColumn, Usage};
use std::collections::BTreeSet;
use std::path::Path;

fn table(name: &str, columns: &[&str], dialect: Dialect) -> Node {
    let columns = columns.iter().map(|column| TypedColumn {
        name: dialect.fold(column, false),
        data_type: Some("varchar".into()),
    });
    Node {
        id: ModelId(format!("model.shop.{name}")),
        kind: NodeKind::Seed,
        relation: vec!["shop".into(), "main".into(), name.into()],
        sql: None,
        no_sql: None,
        ephemeral: false,
        known_columns: Some(columns.collect()),
        contract: None,
        depends_on: Vec::new(),
        path: String::new(),
        checksum: String::new(),
    }
}

fn project(sql: &str, dialect: Dialect) -> Project {
    let mut nodes = vec![
        table(
            "orders",
            &["id", "customer_id", "status", "amount", "ordered_at"],
            dialect,
        ),
        table("customers", &["id", "name", "email"], dialect),
        table("items", &["order_id", "sku", "qty"], dialect),
    ];
    nodes.push(Node {
        id: ModelId("model.shop.it".into()),
        kind: NodeKind::Model,
        sql: Some(sql.into()),
        known_columns: None,
        depends_on: nodes.iter().map(|node| node.id.clone()).collect(),
        ..table("it", &[], dialect)
    });
    Project {
        nodes: nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Project::default()
    }
}

fn usage(usage: Usage) -> &'static str {
    match usage {
        Usage::Select => "select",
        Usage::Expression => "expression",
        Usage::JoinKey => "join_key",
        Usage::Filter => "filter",
        Usage::GroupBy => "group_by",
        Usage::OrderBy => "order_by",
    }
}

#[test]
fn edges_match_the_drawings() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    assert_eq!(files.len(), 20);
    let mut wrong = Vec::new();
    for file in files {
        let sql = std::fs::read_to_string(&file).unwrap();
        let header = |key: &str| {
            let prefix = format!("-- {key}: ");
            sql.lines()
                .filter_map(|line| line.strip_prefix(&prefix).map(str::to_string))
                .collect::<BTreeSet<String>>()
        };
        let dialect = Dialect::from_name(header("dialect").first().unwrap()).unwrap();
        let lineage = analyze(&project(&sql, dialect), dialect);
        let node = &lineage[&ModelId("model.shop.it".into())];
        let drawn: BTreeSet<String> = node
            .edges
            .iter()
            .map(|edge| format!("{} -> {} {}", edge.from, edge.to.name, usage(edge.usage)))
            .collect();
        if drawn != header("edge") || !node.problems.is_empty() || node.unknown.is_some() {
            wrong.push(format!(
                "{}\n  expected {:?}\n  got      {drawn:?}\n  problems {:?}, unknown {:?}",
                file.display(),
                header("edge"),
                node.problems,
                node.unknown
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
