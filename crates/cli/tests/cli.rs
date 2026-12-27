//! The binary from the outside: exit codes, unknowns and the comment text.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn check(case: &str, extra: &[&str]) -> Output {
    let case = root().join("corpus").join(case);
    Command::new(env!("CARGO_BIN_EXE_column-breaker"))
        .current_dir(&case)
        .args(["check", "--base", "before/manifest.json"])
        .args(["--base-catalog", "before/catalog.json"])
        .args(["--head", "after/manifest.json"])
        .args(extra)
        .output()
        .unwrap()
}

fn json(case: &str, extra: &[&str]) -> serde_json::Value {
    let mut args = vec!["--format", "json"];
    args.extend(extra);
    serde_json::from_slice(&check(case, &args).stdout).unwrap()
}

fn temp(name: &str, text: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("column-breaker-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(name);
    std::fs::write(&file, text).unwrap();
    file
}

#[test]
fn exit_codes() {
    assert_eq!(check("removed_direct_select", &[]).status.code(), Some(1));
    assert_eq!(check("removed_unused", &[]).status.code(), Some(0));
    let never = check("removed_direct_select", &["--fail-on", "never"]);
    assert_eq!(never.status.code(), Some(0));
    let strict = check("unparsed_model", &["--fail-on", "unknown"]);
    assert_eq!(strict.status.code(), Some(1));
}

#[test]
fn missing_base_is_never_a_pass() {
    let output = Command::new(env!("CARGO_BIN_EXE_column-breaker"))
        .args([
            "check",
            "--base",
            "nowhere/manifest.json",
            "--head",
            "nowhere/manifest.json",
        ])
        .output()
        .unwrap();
    let message = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(message.contains("dbt compile"), "{message}");
    assert!(output.stdout.is_empty());
}

#[test]
fn unsupported_manifest_lists_what_is_supported() {
    let file = temp(
        "v5.json",
        r#"{"metadata": {"dbt_schema_version": "https://schemas.getdbt.com/dbt/manifest/v5.json"}}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_column-breaker"))
        .arg("inspect")
        .arg("--manifest")
        .arg(&file)
        .output()
        .unwrap();
    let message = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        message.contains("v5") && message.contains("v12"),
        "{message}"
    );
}

/// AC5: a model that can't be parsed is unknown, with everything below it.
#[test]
fn unparsed_model_and_its_children_are_unknown() {
    let report = json("unparsed_model_breaks", &[]);
    let unknown = report["unknown"].as_array().unwrap();
    assert_eq!(unknown.len(), 2);
    assert_eq!(unknown[0]["model"], "model.corpus.by_status");
    assert!(unknown[0]["reason"].as_str().unwrap().contains("parse"));
    assert_eq!(unknown[0]["line"], 1);
    assert_eq!(unknown[0]["mentions"][0], "status");
    assert_eq!(unknown[1]["model"], "model.corpus.report");
    assert_eq!(unknown[1]["below"], "model.corpus.by_status");
}

#[test]
fn settings_file() {
    let ignore = temp("ignore.yml", "ignore: [stg_orders.status]\n");
    let args = ["--config", ignore.to_str().unwrap()];
    assert_eq!(check("removed_direct_select", &args).status.code(), Some(0));

    let strict = temp("strict.yml", "type_changes: error\n");
    let args = ["--config", strict.to_str().unwrap()];
    assert_eq!(check("retyped_join_key", &args).status.code(), Some(1));

    let typo = temp("typo.yml", "fail_onn: error\n");
    let args = ["--config", typo.to_str().unwrap()];
    assert_eq!(check("removed_unused", &args).status.code(), Some(2));
}

/// Set `UPDATE_SNAPSHOTS=1` to rewrite the files, then read the difference.
#[test]
fn comment_matches_the_golden_files() {
    for case in [
        "removed_star_then_named",
        "removed_dashboard_only",
        "unparsed_model_breaks",
        "added_unused",
        "renamed_half_fixed",
    ] {
        let output = check(case, &["--format", "markdown"]);
        let got = String::from_utf8(output.stdout).unwrap();
        let file = root().join("tests/snapshots").join(format!("{case}.md"));
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
            std::fs::write(&file, &got).unwrap();
        }
        let want = std::fs::read_to_string(&file).unwrap_or_default();
        assert_eq!(got, want, "{case}");
    }
}

/// Trimmed manifests written by dbt 1.7, from the renamed_through_star case.
#[test]
fn reads_manifests_from_dbt_1_7() {
    let fixtures = root().join("tests/fixtures/v11");
    let output = Command::new(env!("CARGO_BIN_EXE_column-breaker"))
        .arg("check")
        .arg("--base")
        .arg(fixtures.join("before.json"))
        .arg("--head")
        .arg(fixtures.join("after.json"))
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(text.contains("stg_orders.status renamed to order_status"));
}

#[test]
fn very_deep_sql_is_unknown_and_does_not_crash() {
    let case = root().join("corpus/removed_direct_select/before/manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(case).unwrap()).unwrap();
    let inspect = |name: &str, manifest: &serde_json::Value| -> serde_json::Value {
        let file = temp(name, &manifest.to_string());
        let output = Command::new(env!("CARGO_BIN_EXE_column-breaker"))
            .arg("inspect")
            .arg("--manifest")
            .arg(file)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0));
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let table = "from \"corpus\".\"main\".\"stg_orders\"";
    let sql = &mut manifest["nodes"]["model.corpus.orders"]["compiled_code"];
    *sql = format!(
        "select {}1{} as x {table}",
        "(".repeat(3000),
        ")".repeat(3000)
    )
    .into();
    let report = inspect("nested.json", &manifest);
    let reason = &report["nodes"]["model.corpus.orders"]["unknown"];
    assert!(reason.as_str().unwrap().contains("recursion limit"));

    let sql = &mut manifest["nodes"]["model.corpus.orders"]["compiled_code"];
    *sql = format!("select {} as x {table}", vec!["amount"; 3000].join(" + ")).into();
    let report = inspect("long.json", &manifest);
    assert!(report["nodes"]["model.corpus.orders"]["unknown"].is_null());
}
