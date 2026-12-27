"""Keep the README's numbers equal to the result files.

Every measured number sits between `<!-- n:NAME -->` and `<!-- /n -->`. Without
--write this only checks, and exits with 1 when a number is out of date.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def load(name: str) -> dict:
    return json.loads((ROOT / "results" / name).read_text())


def percent(value: float) -> str:
    return f"{value * 100:.1f}".removesuffix(".0") + "%"


def numbers() -> dict[str, str]:
    corpus, public = load("corpus.json"), load("public.json")["total"]
    mutations, bench = load("mutations.json")["total"], load("bench.json")
    by_case = corpus["by_case"]
    breaking = by_case["true_positives"] + by_case["false_negatives"]
    return {
        "precision": percent(by_case["precision"]),
        "recall": percent(by_case["recall"]),
        "cases": str(corpus["cases"]),
        "breaking": str(breaking),
        "caught": str(by_case["true_positives"]),
        "false_alarms": str(by_case["false_positives"]),
        "parse_rate": percent(public["parse_rate"]),
        "parsed": str(public["parsed"]),
        "with_sql": str(public["models_with_compiled_sql"]),
        "models": str(public["models"]),
        "understood": str(public["fully_understood"]),
        "changes": str(mutations["changes"]),
        "changes_break": str(mutations["changes_that_break"]),
        "changes_right": str(mutations["changes_judged_right"]),
        "seconds": f"{bench['median_seconds']:.1f}",
        "slowest": f"{bench['slowest_seconds']:.2f}",
    }


def main() -> None:
    readme = ROOT / "README.md"
    text = readme.read_text()
    known = numbers()
    used = set()

    def fill(match: re.Match) -> str:
        name = match.group(1)
        used.add(name)
        return f"<!-- n:{name} -->{known[name]}<!-- /n -->"

    fresh = re.sub(r"<!-- n:(\w+) -->.*?<!-- /n -->", fill, text)
    if not used:
        sys.exit("README.md has no measured numbers")
    if "--write" in sys.argv:
        readme.write_text(fresh)
    elif fresh != text:
        sys.exit("README.md numbers are out of date: run `make readme`")
    print(f"{len(used)} numbers match the result files")


if __name__ == "__main__":
    main()
