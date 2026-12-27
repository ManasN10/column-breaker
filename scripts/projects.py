"""Public dbt projects at pinned commits, cloned and compiled into data/.

Packages come from GitHub at pinned tags, so no package registry is needed.
"""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data" / "public"
DBT = Path(sys.executable).parent / "dbt"

UTILS = ("https://github.com/dbt-labs/dbt-utils", "49b932cb1f6fd0f7dfbf9048512db6415f570b20")

PROJECTS = {
    "jaffle_shop_duckdb": {
        "url": "https://github.com/dbt-labs/jaffle_shop_duckdb",
        "commit": "20cc904370818ceab08cf19f8fd196e9e81def88",
        "profile": "jaffle_shop",
        "build": True,
    },
    "jaffle-shop": {
        "url": "https://github.com/dbt-labs/jaffle-shop",
        "commit": "5beb145b00f5465ec759cfcdd9745e858818cf95",
        "profile": "default",
        "packages": {"dbt_utils": UTILS},
        # It asks for dbt 2 but uses nothing that dbt 1.12 lacks.
        "global_flags": ["--no-version-check"],
        "flags": ["--vars", "load_source_data: true"],
        "build": True,
    },
    "octocatalog": {
        "url": "https://github.com/gwenwindflower/octocatalog",
        "commit": "65bbe4640b52622d740b6c6e2b4abbb451251b15",
        "profile": "octocatalog",
        "packages": {"dbt_utils": UTILS},
    },
    "nba-monte-carlo": {
        "url": "https://github.com/matsonj/nba-monte-carlo",
        "commit": "181dc0b83657217508c292eea8cc990af108d9fe",
        "folder": "transform",
        "profile": "default",
        "packages": {"dbt_utils": UTILS},
    },
    "tuva": {
        "url": "https://github.com/tuva-health/tuva",
        "commit": "369a52d10294cd3cbb3b9041baf089fb6121f0fe",
        "folder": "integration_tests",
        "profile": "default",
        "packages": {"dbt_utils": UTILS},
        # The package under test is the folder above. The seven others that this
        # project also installs are left out.
        "parent_package": "the_tuva_project",
        # The excluded model asks a live warehouse for columns while compiling.
        "flags": [
            "--exclude",
            "core__stg_claims_encounter+",
        ],
    },
}


def run(command: list, cwd: Path, check: bool = True) -> subprocess.CompletedProcess:
    env = {**os.environ, "DBT_SEND_ANONYMOUS_USAGE_STATS": "false"}
    done = subprocess.run(command, cwd=cwd, env=env, capture_output=True, text=True, check=False)
    if check and done.returncode != 0:
        tail = (done.stdout + done.stderr)[-1500:]
        raise SystemExit(f"{' '.join(map(str, command))} failed in {cwd}:\n{tail}")
    return done


def clone(url: str, commit: str, folder: Path) -> None:
    """Fetches one commit. Safe to run twice."""
    if (folder / ".git").exists():
        head = run(["git", "rev-parse", "HEAD"], folder).stdout.strip()
        if head == commit:
            return
        shutil.rmtree(folder)
    folder.mkdir(parents=True, exist_ok=True)
    run(["git", "init", "-q"], folder)
    run(["git", "fetch", "-q", "--depth", "1", url, commit], folder)
    run(["git", "checkout", "-q", "FETCH_HEAD"], folder)


def prepare(name: str) -> dict:
    """Clones, compiles, and for some projects builds. Returns the paths."""
    spec = PROJECTS[name]
    repo = DATA / name / "repo"
    clone(spec["url"], spec["commit"], repo)
    project = repo / spec.get("folder", ".")
    database = DATA / name / f"{name.replace('-', '_')}.duckdb"
    profiles = DATA / name / "profiles"
    profiles.mkdir(exist_ok=True)
    target = {"type": "duckdb", "path": str(database), "threads": 1}
    profile = {spec["profile"]: {"target": "dev", "outputs": {"dev": target}}}
    # JSON is valid YAML.
    (profiles / "profiles.yml").write_text(json.dumps(profile))

    packages = spec.get("packages", {})
    for package, (url, commit) in packages.items():
        cache = DATA / "_packages" / package
        clone(url, commit, cache)
        shutil.copytree(cache, project / "dbt_packages" / package, dirs_exist_ok=True)
    if packages:
        # dbt compares this count with the installed folders. Packages that only
        # serve the project's own analyses are left out.
        names = list(packages)
        if parent := spec.get("parent_package"):
            names.append(parent)
            link = project / "dbt_packages" / parent
            if not link.is_symlink():
                link.symlink_to(project.parent, target_is_directory=True)
        listed = [{"local": f"dbt_packages/{package}"} for package in names]
        (project / "packages.yml").write_text(json.dumps({"packages": listed}))
        for other in ("dependencies.yml", "package-lock.yml"):
            (project / other).unlink(missing_ok=True)

    out = DATA / name / "target"
    common = ["--profiles-dir", str(profiles), "--target-path", str(out)]
    start = [str(DBT), *spec.get("global_flags", [])]
    flags = spec.get("flags", [])
    if spec.get("build"):
        run([*start, "seed", *common, *flags], project)
        run([*start, "run", *common, *flags], project)
        run([*start, "docs", "generate", *common, *flags], project)
    else:
        run([*start, "compile", *common, *flags], project)
    return {"manifest": out / "manifest.json", "target": out, "database": database}
