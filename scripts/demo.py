"""Rename a column in Jaffle Shop, the way a pull request would, and show the
comment the Action would post."""

import subprocess

import projects

FILE = "models/staging/stg_orders.sql"
OLD, NEW = "user_id as customer_id", "user_id as buyer_id"


def main() -> None:
    paths = projects.prepare("jaffle_shop_duckdb")
    repo = projects.DATA / "jaffle_shop_duckdb" / "repo"
    model = repo / FILE
    original = model.read_text()
    if OLD not in original:
        raise SystemExit(f"{FILE} no longer contains `{OLD}`")
    out = projects.DATA / "jaffle_shop_duckdb" / "target-after"
    profiles = projects.DATA / "jaffle_shop_duckdb" / "profiles"
    try:
        model.write_text(original.replace(OLD, NEW))
        command = [str(projects.DBT), "compile", "--profiles-dir", str(profiles)]
        projects.run([*command, "--target-path", str(out)], repo)
    finally:
        model.write_text(original)
    binary = projects.ROOT / "target" / "release" / "column-breaker"
    print(f"Changed {FILE}: `{OLD}` is now `{NEW}`\n", flush=True)
    done = subprocess.run(
        [binary, "check", "--format", "markdown", "--base", paths["manifest"],
         "--base-catalog", paths["target"] / "catalog.json", "--head", out / "manifest.json"],
        check=False,
    )  # fmt: skip
    if done.returncode != 1:
        raise SystemExit("expected a breaking change")


if __name__ == "__main__":
    main()
