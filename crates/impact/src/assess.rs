//! The severity rules, one function per rule. ARCHITECTURE.md section 6 has the table.

use crate::trace::{Cause, Tracer};
use crate::{Assessment, ChangedColumn, Finding, Unknown};
use cb_diff::{Changes, Version};
use cb_lineage::Problem;
use cb_model::{Change, Column, Dialect, ModelId, Node, NodeKind, Severity, Usage};
use std::collections::{BTreeMap, BTreeSet};

pub fn assess(base: Version, head: Version, changes: &Changes, dialect: Dialect) -> Assessment {
    let tracer = Tracer::new(base, head, changes);
    let mut findings = Vec::new();
    for node in head.project.nodes.values() {
        broken_names(&tracer, node, &mut findings);
        broken_contract(&tracer, node, dialect, &mut findings);
    }
    // What a model means doesn't matter until it builds, so a broken one gets
    // no warnings about its rows or names on top.
    let broken: BTreeSet<ModelId> = findings
        .iter()
        .filter(|finding| finding.severity == Severity::Error)
        .map(|finding| finding.node.clone())
        .collect();
    for node in head.project.nodes.values() {
        if !broken.contains(&node.id) {
            moved_names(&tracer, node, &mut findings);
        }
    }
    dashboards(&tracer, &mut findings);
    changed_values(&tracer, &mut findings);
    changed_grain(&tracer, &broken, &mut findings);
    added(&tracer, &broken, &mut findings);
    findings.sort_by(|a, b| {
        (a.severity, &a.column, &a.node, a.line).cmp(&(b.severity, &b.column, &b.node, b.line))
    });
    // One line per place and cause, even when a model uses the column five times.
    findings.dedup_by(|b, a| {
        a.severity == b.severity && a.column == b.column && a.node == b.node && a.change == b.change
    });
    Assessment {
        models: head
            .project
            .nodes
            .values()
            .filter(|node| matches!(node.kind, NodeKind::Model | NodeKind::Snapshot))
            .count(),
        findings,
        unknown: unknown(&tracer),
        changes: changes
            .columns
            .iter()
            .map(|(column, change)| (column.clone(), change.clone()))
            .chain(
                changes
                    .grain
                    .iter()
                    .map(|model| (Column::new(model, "*"), Change::GrainChanged)),
            )
            .map(|(column, change)| ChangedColumn { column, change })
            .collect(),
    }
}

/// Removed, renamed or clashing names that a model still depends on.
fn broken_names(tracer: &Tracer, node: &Node, findings: &mut Vec<Finding>) {
    let now = &tracer.head.lineage[&node.id];
    let old = tracer.base.lineage.get(&node.id);
    // A problem that was there before is not this pull request's doing, and
    // may be something this tool misreads.
    let known: BTreeSet<String> = old
        .iter()
        .flat_map(|old| old.problems.iter().chain(&old.dormant))
        .map(Problem::key)
        .collect();
    let active = now.problems.iter().map(|p| (p, Severity::Error));
    let dormant = now.dormant.iter().map(|p| (p, Severity::Warning));
    for (problem, severity) in active.chain(dormant) {
        if known.contains(&problem.key()) {
            continue;
        }
        for (cause, usage, line, mut reason) in explain(tracer, node, problem) {
            if severity == Severity::Warning {
                reason.push_str(", but only in a WITH entry that nothing reads");
            }
            let blocks = if severity == Severity::Error {
                tracer.below(&node.id)
            } else {
                Vec::new()
            };
            let mut path = cause.path;
            path.push(Column::new(&node.id, "*"));
            findings.push(Finding {
                severity,
                column: cause.column,
                change: cause.change,
                node: node.id.clone(),
                path,
                usage,
                line,
                reason,
                exposures: tracer.exposures(blocks.iter().chain([&node.id])),
                blocks,
            });
        }
    }
}

type Explained = (Cause, Option<Usage>, Option<u64>, String);

fn explain(tracer: &Tracer, node: &Node, problem: &Problem) -> Vec<Explained> {
    let own = |name: &str, change: Change| Cause {
        column: Column::new(&node.id, name),
        change,
        path: Vec::new(),
    };
    match problem {
        Problem::Missing {
            name,
            candidates,
            usage,
            line,
        } => {
            let cause = tracer.why_lost(name, candidates).unwrap_or_else(|| {
                // Nothing took it away, so the pull request wrote a wrong name.
                match candidates.as_slice() {
                    [only] => Cause {
                        column: Column::new(only, name),
                        change: Change::NeverExisted,
                        path: vec![Column::new(only, name)],
                    },
                    _ => own(name, Change::NeverExisted),
                }
            });
            let reason = format!("still {} `{name}`", usage.describe());
            vec![(cause, Some(*usage), Some(*line), reason)]
        }
        Problem::Ambiguous {
            name,
            candidates,
            usage,
            line,
        } => {
            let cause = tracer
                .why_new(name, candidates)
                .unwrap_or_else(|| own(name, Change::Added));
            let reason = format!("uses a bare `{name}`, which more than one joined table now has");
            vec![(cause, Some(*usage), Some(*line), reason)]
        }
        Problem::UnionWidth {
            left,
            right,
            candidates,
        } => {
            let reason = format!("combines queries with {left} and {right} columns");
            let mut found: Vec<Explained> = Vec::new();
            for model in candidates {
                let names = |version: Version| -> Vec<String> {
                    let node = version.lineage.get(model);
                    node.iter()
                        .flat_map(|node| &node.columns)
                        .map(|column| column.name.clone())
                        .collect()
                };
                let one = std::slice::from_ref(model);
                let lost = names(tracer.base);
                let lost = lost.iter().filter_map(|name| tracer.why_lost(name, one));
                let new = names(tracer.head);
                let new = new.iter().filter_map(|name| tracer.why_new(name, one));
                for cause in lost.chain(new) {
                    // A rename keeps the width, so it is not to blame.
                    if !matches!(cause.change, Change::Renamed { .. })
                        && !found.iter().any(|(other, ..)| other.column == cause.column)
                    {
                        found.push((cause, None, None, reason.clone()));
                    }
                }
            }
            if found.is_empty() {
                found.push((own("*", Change::LogicChanged), None, None, reason));
            }
            found
        }
    }
}

/// dbt refuses to build a model whose columns differ from its enforced contract.
fn broken_contract(tracer: &Tracer, node: &Node, dialect: Dialect, findings: &mut Vec<Finding>) {
    let Some(contract) = &node.contract else {
        return;
    };
    let one = std::slice::from_ref(&node.id);
    if !tracer.head.is_known(&node.id) {
        return;
    }
    let promised: BTreeSet<String> = contract
        .iter()
        .map(|column| dialect.fold(&column.name, false))
        .collect();
    let mut report = |cause: Option<Cause>, name: &str, reason: String| {
        let cause = cause.unwrap_or_else(|| Cause {
            column: Column::new(&node.id, name),
            change: Change::NeverExisted,
            path: vec![Column::new(&node.id, name)],
        });
        let blocks = tracer.below(&node.id);
        findings.push(Finding {
            severity: Severity::Error,
            column: cause.column,
            change: cause.change,
            node: node.id.clone(),
            path: cause.path,
            usage: None,
            line: None,
            reason,
            exposures: tracer.exposures(blocks.iter().chain([&node.id])),
            blocks,
        });
    };
    let has = |name: &str| {
        let lineage = &tracer.head.lineage[&node.id];
        lineage
            .columns
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(name))
    };
    for name in promised.iter().filter(|name| !has(name)) {
        report(
            tracer.why_lost(name, one),
            name,
            format!("has an enforced contract that promises `{name}`"),
        );
    }
    for column in &tracer.head.lineage[&node.id].columns {
        if !promised
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&column.name))
        {
            report(
                tracer.why_new(&column.name, one),
                &column.name,
                format!(
                    "has an enforced contract that does not list `{}`",
                    column.name
                ),
            );
        }
    }
}

/// The SQL is the same and still runs, but a name in it now means another column.
fn moved_names(tracer: &Tracer, node: &Node, findings: &mut Vec<Finding>) {
    let unchanged = tracer
        .base
        .project
        .nodes
        .get(&node.id)
        .is_some_and(|old| old.checksum == node.checksum);
    if !unchanged {
        return;
    }
    let old = &tracer.base.lineage[&node.id].bindings;
    let new = &tracer.head.lineage[&node.id].bindings;
    let same_names = old.iter().map(|b| &b.name).eq(new.iter().map(|b| &b.name));
    if !same_names {
        return;
    }
    for (old, new) in old.iter().zip(new) {
        if !new.found {
            continue;
        }
        let lost = old
            .origins
            .iter()
            .filter(|origin| origin.direct && origin.column.name == old.name)
            .find(|origin| tracer.is_lost(&origin.column));
        let Some(lost) = lost else { continue };
        let one = std::slice::from_ref(&lost.column.model);
        let Some(cause) = tracer.why_lost(&old.name, one) else {
            continue;
        };
        let meaning = match new.origins.first() {
            Some(origin) => format!("`{}`", origin.column),
            None => "a value computed in the same query".to_string(),
        };
        let mut path = cause.path;
        path.push(Column::new(&node.id, "*"));
        findings.push(Finding {
            severity: Severity::Warning,
            column: cause.column,
            change: cause.change,
            node: node.id.clone(),
            path,
            usage: None,
            line: None,
            reason: format!("still runs, but `{}` now means {meaning}", old.name),
            blocks: Vec::new(),
            exposures: tracer.exposures(tracer.below(&node.id).iter().chain([&node.id])),
        });
    }
}

/// dbt records which models a dashboard reads, not which columns, so a lost
/// column can only ever be a "may affect".
fn dashboards(tracer: &Tracer, findings: &mut Vec<Finding>) {
    for exposure in &tracer.head.project.exposures {
        for model in &exposure.depends_on {
            let Some(old) = tracer.base.lineage.get(model) else {
                continue;
            };
            let one = std::slice::from_ref(model);
            for column in &old.columns {
                let Some(cause) = tracer.why_lost(&column.name, one) else {
                    continue;
                };
                findings.push(Finding {
                    severity: Severity::Warning,
                    column: cause.column,
                    change: cause.change,
                    node: exposure.id.clone(),
                    path: cause.path,
                    usage: None,
                    line: None,
                    reason: format!(
                        "{} \"{}\" reads `{}` and may use `{}`",
                        exposure.kind,
                        exposure.name,
                        model.short(),
                        column.name
                    ),
                    blocks: Vec::new(),
                    exposures: vec![exposure.name.clone()],
                });
            }
        }
    }
}

/// Retyped columns that are joined or compared, and recomputed columns that
/// decide which rows exist.
fn changed_values(tracer: &Tracer, findings: &mut Vec<Finding>) {
    for (column, change) in &tracer.changes.columns {
        let retyped = matches!(change, Change::Retyped { .. });
        if !retyped && *change != Change::LogicChanged {
            continue;
        }
        let mut worst: BTreeMap<ModelId, Finding> = BTreeMap::new();
        for (path, edge) in tracer.uses(column) {
            // A test on the column is there to check exactly this.
            if tracer.head.project.nodes[&edge.to.model].kind == NodeKind::Test {
                continue;
            }
            let (severity, reason) = if retyped {
                match edge.usage {
                    _ if !edge.direct && edge.usage != Usage::Expression => continue,
                    Usage::JoinKey => (Severity::Warning, "joins on it"),
                    _ if edge.compared => (Severity::Warning, "compares it with something"),
                    Usage::Expression => (Severity::Info, "computes with it"),
                    _ => continue,
                }
            } else {
                match edge.usage {
                    Usage::JoinKey => (Severity::Warning, "joins on it"),
                    Usage::Filter => (Severity::Warning, "filters on it"),
                    Usage::GroupBy => (Severity::Warning, "groups by it"),
                    _ => continue,
                }
            };
            let node = &edge.to.model;
            let finding = Finding {
                severity,
                column: column.clone(),
                change: change.clone(),
                node: node.clone(),
                path,
                usage: Some(edge.usage),
                line: None,
                reason: reason.to_string(),
                blocks: Vec::new(),
                exposures: tracer.exposures(tracer.below(node).iter().chain([node])),
            };
            match worst.get(node) {
                Some(kept) if kept.severity <= severity => {}
                _ => {
                    worst.insert(node.clone(), finding);
                }
            }
        }
        findings.extend(worst.into_values());
    }
}

fn changed_grain(tracer: &Tracer, broken: &BTreeSet<ModelId>, findings: &mut Vec<Finding>) {
    for model in tracer
        .changes
        .grain
        .iter()
        .filter(|id| !broken.contains(id))
    {
        let column = Column::new(model, "*");
        let below = tracer.below(model);
        findings.push(Finding {
            severity: Severity::Warning,
            column: column.clone(),
            change: Change::GrainChanged,
            node: model.clone(),
            path: vec![column],
            usage: None,
            line: None,
            reason: "may now return repeated or missing rows".to_string(),
            blocks: Vec::new(),
            exposures: tracer.exposures(below.iter().chain([model])),
        });
    }
}

fn added(tracer: &Tracer, broken: &BTreeSet<ModelId>, findings: &mut Vec<Finding>) {
    let blamed: BTreeSet<Column> = findings.iter().map(|f| f.column.clone()).collect();
    for (column, change) in &tracer.changes.columns {
        if *change != Change::Added || blamed.contains(column) || broken.contains(&column.model) {
            continue;
        }
        let reason = if tracer.has_children(&column.model) {
            "nothing downstream breaks"
        } else {
            "nothing reads this model yet"
        };
        findings.push(Finding {
            severity: Severity::Info,
            column: column.clone(),
            change: Change::Added,
            node: column.model.clone(),
            path: vec![column.clone()],
            usage: None,
            line: None,
            reason: reason.to_string(),
            blocks: Vec::new(),
            exposures: Vec::new(),
        });
    }
}

/// Models that can't be understood, and everything below them.
fn unknown(tracer: &Tracer) -> Vec<Unknown> {
    let mut found: BTreeMap<ModelId, Unknown> = BTreeMap::new();
    let lost: BTreeSet<&str> = tracer
        .changes
        .columns
        .iter()
        .filter(|(_, change)| matches!(change, Change::Removed | Change::Renamed { .. }))
        .map(|(column, _)| column.name.as_str())
        .collect();
    let mentions = |id: &ModelId| -> Vec<String> {
        let sql = tracer.head.project.nodes[id].sql.as_deref().unwrap_or("");
        let words: BTreeSet<String> = sql
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .map(str::to_lowercase)
            .collect();
        lost.iter()
            .filter(|name| words.contains(&name.to_lowercase()))
            .map(|name| (*name).to_string())
            .collect()
    };
    for (id, node) in &tracer.head.project.nodes {
        let now = &tracer.head.lineage[id];
        let before = tracer.base.lineage.get(id);
        let own = match (&now.unknown, before.and_then(|old| old.unknown.as_ref())) {
            (Some(unknown), _) => Some((unknown.reason.clone(), unknown.line)),
            (None, Some(old)) if node.kind != NodeKind::Test => Some((
                format!("the base version could not be compared: {}", old.reason),
                old.line,
            )),
            _ => {
                let doubt = now
                    .unsure
                    .iter()
                    .find(|unsure| tracer.why_lost(&unsure.name, &unsure.candidates).is_some());
                doubt.map(|unsure| (format!("may still read `{}`", unsure.name), None))
            }
        };
        if let Some((reason, line)) = own {
            found.insert(
                id.clone(),
                Unknown {
                    model: id.clone(),
                    reason,
                    line,
                    below: None,
                    mentions: mentions(id),
                },
            );
        }
    }
    let sources: Vec<ModelId> = found.keys().cloned().collect();
    for source in sources {
        for id in tracer.below(&source) {
            let mentions = mentions(&id);
            found.entry(id.clone()).or_insert_with(|| Unknown {
                model: id,
                reason: format!("reads from `{}`, which is unknown", source.short()),
                line: None,
                below: Some(source.clone()),
                mentions,
            });
        }
    }
    found.into_values().collect()
}
