"""AC3: parse rate on public projects, and verdicts on machine-made changes.

Writes results/public.json and results/mutations.json.
"""

import json
import subprocess
import sys
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import projects

ROOT = projects.ROOT
BINARY = ROOT / "target" / "release" / "column-breaker"


def inspect(name: str, paths: dict) -> dict:
    command = [BINARY, "inspect", "--manifest", paths["manifest"]]
    catalog_file = paths["target"] / "catalog.json"
    built = projects.PROJECTS[name].get("build")
    catalog = json.loads(catalog_file.read_text()) if built else None
    if catalog:
        # Only seeds and sources: model columns have to come from the SQL.
        sources = {
            **catalog,
            "nodes": {k: v for k, v in catalog["nodes"].items() if k[:5] == "seed."},
        }
        only = paths["target"] / "sources-only.json"
        only.write_text(json.dumps(sources))
        command += ["--catalog", only]
    report = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)
    nodes = report["nodes"]
    models = {k: n for k, n in nodes.items() if n["kind"] in ("model", "snapshot")}
    reasons = Counter(n["unknown"] for n in models.values() if n["unknown"])
    unparsed = {k: n for k, n in models.items() if "cannot parse" in (n["unknown"] or "")}
    unsupported = {k: n for k, n in models.items() if "not supported" in (n["unknown"] or "")}
    outside = ("no compiled SQL", "not SQL")
    with_sql = [n for n in models.values() if not any(o in (n["unknown"] or "") for o in outside)]
    result = {
        "commit": projects.PROJECTS[name]["commit"][:7],
        "models": len(models),
        "models_with_compiled_sql": len(with_sql),
        "parsed": len(with_sql) - len(unparsed),
        "fully_understood": sum(not n["unknown"] for n in with_sql),
        "reasons_for_unknown": dict(reasons.most_common()),
        "unsupported_sql": {
            k.split(".", 2)[2]: n["unknown"] for k, n in {**unparsed, **unsupported}.items()
        },
    }
    if catalog:
        same = 0
        for key, table in catalog["nodes"].items():
            if key in models:
                columns = sorted(table["columns"].values(), key=lambda c: c["index"])
                want = [c["name"].lower() for c in columns]
                same += want == [c["name"] for c in models[key]["columns"]]
        result["columns_match_catalog"] = same
    return result


def mutate(name: str, paths: dict) -> dict:
    out = paths["target"] / "mutations.json"
    script = ROOT / "scripts" / "mutation_check.py"
    command = [sys.executable, script, name, paths["target"], paths["database"], "--write", out]
    subprocess.run(command, check=True, capture_output=True)
    return json.loads(out.read_text())


def write(file: str, data: dict) -> None:
    path = Path(ROOT / "results" / file)
    path.parent.mkdir(exist_ok=True)
    path.write_text(json.dumps(data, indent=2) + "\n")


def main() -> None:
    names = list(projects.PROJECTS)
    # The first one alone, so the shared package is only cloned once.
    paths = {names[1]: projects.prepare(names[1])}
    rest = [name for name in names if name not in paths]
    with ThreadPoolExecutor(4) as pool:
        paths |= dict(zip(rest, pool.map(projects.prepare, rest), strict=True))
        found = {name: inspect(name, paths[name]) for name in names}
        keys = ("models", "models_with_compiled_sql", "parsed", "fully_understood")
        total = {key: sum(result[key] for result in found.values()) for key in keys}
        total["parse_rate"] = round(total["parsed"] / total["models_with_compiled_sql"], 4)
        write("public.json", {"total": total, "projects": found})
        print(json.dumps(total, indent=2))

        built = [name for name in names if projects.PROJECTS[name].get("build")]
        results = list(pool.map(lambda name: mutate(name, paths[name]), built))
    keys = ("changes", "changes_that_break", "changes_judged_right")
    keys += ("true_positives", "false_positives", "false_negatives")
    total = {key: sum(result[key] for result in results) for key in keys}
    write("mutations.json", {"total": total, "projects": results})
    print(json.dumps(total, indent=2))


if __name__ == "__main__":
    main()
