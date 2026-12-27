"""Check the verdict on every corpus case against the labels.

Two things are compared:
  1. AC1 and AC2: does an error verdict match what `dbt build` did? This uses
     only the recorded builds, never the hand-written expectations.
  2. Are the findings exactly the ones written down in expected.json?

A case the tool answers with "unknown" and no error counts as no error, so an
unknown on a build that fails lowers recall.

Exits with 1 when a finding differs, unless the case lists it under "known_gap".

Usage: run_corpus.py [--write results/corpus.json]
"""

import argparse
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / "corpus"
BINARY = ROOT / "target" / "release" / "column-breaker"


def short(node: str) -> str:
    kind, _, rest = node.split(".", 2)
    return rest.rsplit(".", 1)[0] if kind == "test" else rest


def check(case: Path) -> dict:
    command = [
        BINARY, "check", "--format", "json",
        "--base", case / "before/manifest.json",
        "--base-catalog", case / "before/catalog.json",
        "--head", case / "after/manifest.json",
    ]  # fmt: skip
    # Runs in the case folder, which has no column-breaker.yml.
    done = subprocess.run(command, cwd=case, capture_output=True, text=True, check=False)
    if done.returncode not in (0, 1):
        raise SystemExit(f"{case.name}: {done.stderr}")
    return json.loads(done.stdout)


def found(result: dict) -> list[dict]:
    items = [
        {
            "severity": f["severity"],
            "column": f"{short(f['column']['model'])}.{f['column']['name']}",
            "change": f["change"]["kind"],
            "node": short(f["node"]),
        }
        for f in result["findings"]
    ]
    items += [{"severity": "unknown", "node": short(u["model"])} for u in result["unknown"]]
    return items


def ratio(top: int, bottom: int) -> float | None:
    return round(top / bottom, 4) if bottom else None


def score(pairs: list[tuple[bool, bool]]) -> dict:
    tp = sum(said and real for said, real in pairs)
    fp = sum(said and not real for said, real in pairs)
    fn = sum(real and not said for said, real in pairs)
    tn = len(pairs) - tp - fp - fn
    return {
        "precision": ratio(tp, tp + fp),
        "recall": ratio(tp, tp + fn),
        "true_positives": tp,
        "false_positives": fp,
        "false_negatives": fn,
        "true_negatives": tn,
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", type=Path)
    args = parser.parse_args()

    def key(item: dict) -> str:
        return json.dumps(item, sort_keys=True)

    cases, nodes, disagreements, different = [], [], [], []
    names = sorted(p for p in CORPUS.iterdir() if (p / "before").is_dir())
    for case in names:
        label = json.loads((case / "expected.json").read_text())
        build = label["dbt_build"]
        got = found(check(case))
        errors = {f["node"] for f in got if f["severity"] == "error"}
        cases.append((bool(errors), build["build_fails"]))
        if bool(errors) != build["build_fails"]:
            said_unknown = any(f["severity"] == "unknown" for f in got)
            disagreements.append(
                {
                    "case": case.name,
                    "dbt_build": "fails" if build["build_fails"] else "succeeds",
                    "tool": "error" if errors else "unknown" if said_unknown else "no error",
                }
            )
        # A node dbt skipped was never tried, so nothing can be said about it.
        failing = {short(n) for n in build["failing"]}
        for node in errors | failing:
            if node not in {short(n) for n in build["skipped"]}:
                nodes.append((node in errors, node in failing))

        want = sorted(label["findings"], key=key)
        got = sorted(got, key=key)
        if want != got:
            missing = [f for f in want if f not in got]
            extra = [f for f in got if f not in want]
            gap = label.get("known_gap")
            different.append(
                {"case": case.name, "missing": missing, "extra": extra, "known_gap": gap}
            )

    result = {
        "cases": len(cases),
        "builds_that_fail": sum(real for _, real in cases),
        "by_case": score(cases),
        "by_failing_node": {k: v for k, v in score(nodes).items() if k != "true_negatives"},
        "disagreements_with_dbt_build": disagreements,
        "findings_exactly_as_written": len(cases) - len(different),
        "different_findings": different,
    }
    print(json.dumps(result, indent=2))
    if args.write:
        args.write.parent.mkdir(parents=True, exist_ok=True)
        args.write.write_text(json.dumps(result, indent=2) + "\n")
    unexplained = [item["case"] for item in different if not item["known_gap"]]
    if unexplained:
        sys.exit(f"findings differ from expected.json: {', '.join(unexplained)}")


if __name__ == "__main__":
    main()
