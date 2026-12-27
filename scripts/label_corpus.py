"""Label every corpus case by running real dbt builds on DuckDB.

For each case this writes, next to the SQL:
  before/manifest.json, before/catalog.json   artifacts of the base version
  after/manifest.json                         artifacts of the head version
and records in expected.json which nodes `dbt build` failed on after the change.
The artifacts are trimmed to the fields the tool reads, so they stay small.

Usage: label_corpus.py [case ...]
"""

import json
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / "corpus"
SHARED = CORPUS / "_shared"
WORKERS = 4

NODE_KEYS = [
    "unique_id", "resource_type", "database", "schema", "alias", "name",
    "original_file_path", "language", "compiled_code", "checksum", "depends_on",
]  # fmt: skip
SOURCE_KEYS = ["unique_id", "database", "schema", "identifier", "original_file_path"]
EXPOSURE_KEYS = ["name", "label", "type", "url", "owner", "depends_on"]


def keep(data: dict, keys: list[str]) -> dict:
    return {key: data[key] for key in keys if key in data}


def trim_manifest(manifest: dict) -> dict:
    nodes = {}
    for key, node in manifest["nodes"].items():
        small = keep(node, NODE_KEYS)
        small["depends_on"] = {"nodes": node["depends_on"].get("nodes", [])}
        small["config"] = keep(node["config"], ["materialized", "delimiter"])
        if node.get("contract", {}).get("enforced"):
            small["contract"] = {"enforced": True}
            small["columns"] = {
                name: keep(column, ["name", "data_type"])
                for name, column in node["columns"].items()
            }
        nodes[key] = small
    meta = keep(manifest["metadata"], ["dbt_schema_version", "dbt_version", "adapter_type"])
    return {
        "metadata": meta,
        "nodes": nodes,
        "sources": {k: keep(v, SOURCE_KEYS) for k, v in manifest["sources"].items()},
        "exposures": {k: keep(v, EXPOSURE_KEYS) for k, v in manifest["exposures"].items()},
    }


def trim_catalog(catalog: dict) -> dict:
    def table(entry: dict) -> dict:
        columns = entry["columns"].items()
        return {"columns": {k: keep(v, ["name", "type", "index"]) for k, v in columns}}

    return {part: {k: table(v) for k, v in catalog[part].items()} for part in ("nodes", "sources")}


def write_json(path: Path, data: dict) -> None:
    path.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n")


def run_case(name: str, dbt) -> dict:
    """Runs inside a worker process, with dbt already imported."""
    case = CORPUS / name
    with tempfile.TemporaryDirectory() as temp:
        results = {}
        for side in ("before", "after"):
            project = Path(temp) / side
            shutil.copytree(SHARED, project)
            for folder in ("models", "snapshots"):
                if (case / side / folder).exists():
                    shutil.copytree(case / side / folder, project / folder)
            # One database file name for both, so compiled names match.
            flags = ["--project-dir", str(project), "--profiles-dir", str(project)]
            shutil.copy(SHARED / "profiles.yml", project / "profiles.yml")
            text = (project / "profiles.yml").read_text()
            database = project / "corpus.duckdb"
            (project / "profiles.yml").write_text(text.replace("corpus.duckdb", str(database)))

            quiet = ["--quiet", "--log-level-file", "none"]
            if not dbt.invoke([*quiet, "compile", *flags]).success:
                raise SystemExit(f"{name}/{side}: dbt compile failed")
            compiled = json.loads((project / "target/manifest.json").read_text())
            write_json(case / side / "manifest.json", trim_manifest(compiled))
            build = dbt.invoke([*quiet, "build", *flags])
            if build.result is None:
                raise SystemExit(f"{name}/{side}: dbt build did not run: {build.exception}")
            results[side] = {r.node.unique_id: str(r.status) for r in build.result}
            messages = {r.node.unique_id: r.message for r in build.result}
            if side == "before":
                dbt.invoke([*quiet, "docs", "generate", *flags])
                catalog = json.loads((project / "target/catalog.json").read_text())
                write_json(case / side / "catalog.json", trim_catalog(catalog))
    bad = {node for node, status in results["before"].items() if status in ("error", "fail")}
    if bad:
        raise SystemExit(f"{name}: the version before the change does not build: {bad}")
    after = results["after"]
    failing = sorted(node for node, status in after.items() if status in ("error", "fail"))
    return {
        "build_fails": bool(failing),
        "failing": failing,
        "skipped": sorted(node for node, status in after.items() if status == "skipped"),
        "messages": {node: messages[node].split("\n")[1:2] for node in failing},
    }


def worker(names: list[str]) -> None:
    from dbt.cli.main import dbtRunner

    dbt = dbtRunner()
    for name in names:
        label = run_case(name, dbt)
        messages = label.pop("messages")
        path = CORPUS / name / "expected.json"
        expected = json.loads(path.read_text())
        expected["dbt_build"] = label
        path.write_text(json.dumps(expected, indent=2) + "\n")
        print(
            f"{'FAILS ' if label['build_fails'] else 'builds'} {name} {messages or ''}", flush=True
        )


def main() -> None:
    if sys.argv[1:2] == ["--worker"]:
        worker(sys.argv[2:])
        return
    names = sys.argv[1:] or sorted(p.name for p in CORPUS.iterdir() if (p / "before").is_dir())
    chunks = [names[i::WORKERS] for i in range(WORKERS) if names[i::WORKERS]]

    def launch(chunk: list[str]) -> int:
        return subprocess.run(
            [sys.executable, __file__, "--worker", *chunk], check=False
        ).returncode

    with ThreadPoolExecutor(WORKERS) as pool:
        codes = list(pool.map(launch, chunks))
    if any(codes):
        raise SystemExit("labeling failed for at least one case")


if __name__ == "__main__":
    main()
