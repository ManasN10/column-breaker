"""Test verdicts on real projects with changes nobody chose by hand.

For every column of every model in a project, this removes it, renames it, and
adds a new one, one change at a time. DuckDB then runs every model and test
below the change, in order, the way `dbt build` would. The tool sees only the
two manifests. Each node it calls an error should be one DuckDB refuses, and
the other way round.

Usage: mutation_check.py NAME TARGET_DIR DATABASE [--write FILE]
"""

import argparse
import json
import subprocess
import sys
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import duckdb

ROOT = Path(__file__).resolve().parent.parent
BINARY = ROOT / "target" / "release" / "column-breaker"


def ordered(nodes: dict) -> list[str]:
    done: list[str] = []
    seen: set[str] = set()

    def visit(key: str) -> None:
        if key in seen or key not in nodes:
            return
        seen.add(key)
        for parent in sorted(nodes[key]["depends_on"]["nodes"]):
            visit(parent)
        done.append(key)

    for key in sorted(nodes):
        visit(key)
    return done


def below(nodes: dict, start: str, order: list[str]) -> list[str]:
    found = {start}
    for key in order:
        if found & set(nodes[key]["depends_on"]["nodes"]):
            found.add(key)
    return [key for key in order if key in found and key != start]


def truth(con, nodes: dict, model: str, sql: str, children: list[str]) -> tuple[set, set]:
    """Runs the change and everything below it, then puts it all back."""
    failing: set[str] = set()
    skipped: set[str] = set()
    for key in [model, *children]:
        node = nodes[key]
        if set(node["depends_on"]["nodes"]) & (failing | skipped):
            skipped.add(key)
            continue
        try:
            run(con, node, sql if key == model else node["compiled_code"])
        except duckdb.Error:
            failing.add(key)
    for key in [model, *children]:
        if nodes[key]["resource_type"] != "test":
            run(con, nodes[key], nodes[key]["compiled_code"])
    return failing, skipped


def run(con, node: dict, sql: str) -> None:
    if node["resource_type"] == "test":
        # EXPLAIN binds every name, which is where a missing one fails.
        con.execute(f"explain {sql}")
    else:
        con.execute(f"create or replace table {node['relation_name']} as {sql}")


def empty_copy(con) -> None:
    """Turns every table and view into an empty table. A missing column fails
    with or without rows, and hundreds of runs go faster without them."""
    rows = con.execute(
        "select table_schema, table_name, table_type from information_schema.tables "
        "where table_catalog = current_database()"
    ).fetchall()
    for number, (schema, name, _) in enumerate(rows):
        con.execute(f'create temp table t{number} as from "{schema}"."{name}" limit 0')
    for number, (schema, name, kind) in enumerate(rows):
        con.execute(f'drop {"view" if kind == "VIEW" else "table"} "{schema}"."{name}"')
        con.execute(f'create table "{schema}"."{name}" as from t{number}')


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("name")
    parser.add_argument("target", type=Path)
    parser.add_argument("database", type=Path)
    parser.add_argument("--write", type=Path)
    args = parser.parse_args()

    manifest = json.loads((args.target / "manifest.json").read_text())
    catalog = json.loads((args.target / "catalog.json").read_text())
    wanted = ("model", "snapshot", "test")
    nodes = {
        key: node
        for key, node in manifest["nodes"].items()
        if node["resource_type"] in wanted and node.get("compiled_code")
    }
    order = ordered(nodes)
    temp = Path(tempfile.mkdtemp(prefix="column-breaker-"))
    work = temp / args.database.name
    work.write_bytes(args.database.read_bytes())
    con = duckdb.connect(str(work))
    empty_copy(con)

    # The tool reads small manifests, so 300 runs do not spend their time on macros.
    small = {**manifest, "macros": {}, "docs": {}, "disabled": {}}
    base = temp / "base.json"
    base.write_text(json.dumps(small))

    changes = []
    for model in order:
        if nodes[model]["resource_type"] != "model":
            continue
        original = nodes[model]["compiled_code"].strip().rstrip(";")
        columns = [c["name"] for c in catalog["nodes"][model]["columns"].values()]
        for column in columns:
            quoted = f'"{column}"'
            if len(columns) > 1:
                sql = f"select * exclude ({quoted}) from (\n{original}\n) as before_change"
                changes.append((model, "removed", column, sql))
            new = f'"{column}_v2"'
            sql = f"select * rename ({quoted} as {new}) from (\n{original}\n) as before_change"
            changes.append((model, "renamed", column, sql))
        # A name that other models already use is the interesting one to add.
        others = {
            c["name"]
            for key, table in catalog["nodes"].items()
            if key != model
            for c in table["columns"].values()
        }
        for column in sorted(others - set(columns)):
            sql = f'select *, 1 as "{column}" from (\n{original}\n) as before_change'
            changes.append((model, "added", column, sql))

    def ask(job: tuple[int, tuple]) -> dict:
        index, (model, _, _, sql) = job
        nodes_after = dict(manifest["nodes"])
        nodes_after[model] = {**nodes_after[model], "compiled_code": sql}
        head = temp / f"head-{index}.json"
        head.write_text(json.dumps({**small, "nodes": nodes_after}))
        done = subprocess.run(
            [BINARY, "check", "--format", "json", "--base", base, "--head", head,
             "--base-catalog", args.target / "catalog.json"],
            cwd=temp, capture_output=True, text=True, check=False,
        )  # fmt: skip
        head.unlink()
        if done.returncode not in (0, 1):
            raise SystemExit(done.stderr)
        return json.loads(done.stdout)

    with ThreadPoolExecutor(4) as pool:
        answers = list(pool.map(ask, enumerate(changes)))

    counts: Counter = Counter()
    kinds: Counter = Counter()
    wrong = []
    for (model, kind, column, sql), answer in zip(changes, answers, strict=True):
        failing, skipped = truth(con, nodes, model, sql, below(nodes, model, order))
        said = {f["node"] for f in answer["findings"] if f["severity"] == "error"} - skipped
        kinds[kind] += 1
        counts["changes_that_break"] += bool(failing)
        counts["true_positives"] += len(said & failing)
        counts["false_positives"] += len(said - failing)
        counts["false_negatives"] += len(failing - said)
        counts["changes_judged_right"] += bool(said) == bool(failing)
        if said != failing:
            wrong.append(
                {
                    "change": f"{model.split('.')[-1]}.{column} {kind}",
                    "false_alarms": sorted(said - failing),
                    "missed": sorted(failing - said),
                }
            )
    tp, fp, fn = (counts[k] for k in ("true_positives", "false_positives", "false_negatives"))
    result = {
        "project": args.name,
        "changes": len(changes),
        "by_kind": dict(kinds),
        **counts,
        "precision": round(tp / (tp + fp), 4) if tp + fp else None,
        "recall": round(tp / (tp + fn), 4) if tp + fn else None,
        "wrong": wrong,
    }
    if args.write:
        args.write.parent.mkdir(parents=True, exist_ok=True)
        args.write.write_text(json.dumps(result, indent=2) + "\n")
    json.dump({**result, "wrong": wrong[:8]}, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
