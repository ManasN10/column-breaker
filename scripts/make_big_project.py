"""AC4: time the check on a generated 500-model dbt project.

Writes the project to data/big, compiles it with dbt for real manifests, renames
one column at the bottom, and times the tool. Writes results/bench.json.
"""

import json
import os
import platform
import statistics
import subprocess
import time

import projects

BIG = projects.ROOT / "data" / "big"
# CB_BINARY times another build, such as the static one that releases ship.
BINARY = projects.ROOT / os.environ.get("CB_BINARY", "target/release/column-breaker")
STAGING, MIDDLE, MARTS = 100, 250, 150
COLUMNS = 20
RUNS = 10


def staging(number: int, renamed: bool) -> str:
    lines = [f"    c{i} as s{number}_c{i}" for i in range(COLUMNS)]
    if renamed:
        lines[5] = f"    c5 as s{number}_renamed"
    source = f"{{{{ source('raw', 'table_{number}') }}}}"
    return "select\n    id,\n" + ",\n".join(lines) + f"\nfrom {source}\n"


def joined(parents: list[tuple[str, str]], number: int) -> str:
    """Import CTEs with SELECT *, a join, an aggregate and a window."""
    (left, l), (right, r) = parents
    picked = [f"        a.{l}_c{i}" for i in range(COLUMNS // 2)]
    picked += [f"        coalesce(b.{r}_c{i}, 0) as {r}_c{i}" for i in range(COLUMNS // 2, COLUMNS)]
    mine = [f"    {l}_c{i} as m{number}_c{i}" for i in range(COLUMNS // 2)]
    mine += [f"    {r}_c{i} as m{number}_c{i}" for i in range(COLUMNS // 2, COLUMNS)]
    return f"""with a as (
    select * from {{{{ ref('{left}') }}}}
),
b as (
    select * from {{{{ ref('{right}') }}}}
),
totals as (
    select id, sum({r}_c1) as total from b group by id
),
joined as (
    select
        a.id,
{",\n".join(picked)},
        totals.total,
        row_number() over (partition by a.{l}_c2 order by a.{l}_c3) as position
    from a
    left join b on b.id = a.id
    left join totals on totals.id = a.id
    where a.{l}_c4 > 0
)
select
    id,
{",\n".join(mine)},
    total as m{number}_total
from joined
where position <= 100
"""


def write_project(folder, renamed: bool) -> None:
    models = folder / "models"
    models.mkdir(parents=True, exist_ok=True)
    (folder / "dbt_project.yml").write_text(
        "name: big\nversion: '1.0'\nprofile: big\nmodel-paths: [models]\n"
    )
    outputs = {"dev": {"type": "duckdb", "path": ":memory:", "threads": 4}}
    profile = {"big": {"target": "dev", "outputs": outputs}}
    (folder / "profiles.yml").write_text(json.dumps(profile))
    tables = [{"name": f"table_{n}"} for n in range(STAGING)]
    source = {"version": 2, "sources": [{"name": "raw", "tables": tables}]}
    (models / "sources.yml").write_text(json.dumps(source))
    names: list[tuple[str, str]] = []
    for n in range(STAGING):
        (models / f"stg_{n}.sql").write_text(staging(n, renamed and n == 0))
        names.append((f"stg_{n}", f"s{n}"))
    for n in range(MIDDLE + MARTS):
        kind = "int" if n < MIDDLE else "mart"
        # Spread the parents so the project is about ten layers deep.
        pair = [names[(n * 7) % len(names)], names[-1 - (n * 13) % min(60, len(names))]]
        if pair[0] == pair[1]:
            pair[1] = names[(n * 7 + 1) % len(names)]
        (models / f"{kind}_{n}.sql").write_text(joined(pair, n))
        names.append((f"{kind}_{n}", f"m{n}"))


def main() -> None:
    for side in ("before", "after"):
        write_project(BIG / side, side == "after")
        projects.run([str(projects.DBT), "compile", "--profiles-dir", "."], BIG / side)
    command = [BINARY, "check", "--format", "json"]
    command += ["--base", BIG / "before/target/manifest.json"]
    command += ["--head", BIG / "after/target/manifest.json"]
    times = []
    for _ in range(RUNS):
        start = time.perf_counter()
        done = subprocess.run(command, capture_output=True, check=False)
        times.append(time.perf_counter() - start)
        if done.returncode != 1:
            raise SystemExit(f"expected a breaking change, got {done.returncode}: {done.stderr}")
    report = json.loads(done.stdout)
    size = (BIG / "after/target/manifest.json").stat().st_size
    result = {
        "models": report["models"],
        "columns_per_model": COLUMNS + 2,
        "manifest_megabytes": round(size / 1e6, 1),
        "binary": str(BINARY.relative_to(projects.ROOT)),
        "runs": RUNS,
        "median_seconds": round(statistics.median(times), 3),
        "slowest_seconds": round(max(times), 3),
        "errors_found": report["summary"]["errors"],
        "unknown": report["summary"]["unknown"],
        "machine": f"{platform.system()} {platform.machine()}, {os.cpu_count()} cores",
        "load_average_before_runs": round(os.getloadavg()[0], 2),
    }
    out = projects.ROOT / "results" / "bench.json"
    out.parent.mkdir(exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
