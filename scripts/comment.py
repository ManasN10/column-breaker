"""Post the report as one pull request comment, or update the one already there.

Reads the Markdown file named in the first argument. The report always goes to
the job summary too. Pull requests from forks get a read-only token, so when
GitHub refuses the comment this says so and still exits with 0: the check
result comes from the tool, not from here.
"""

import json
import os
import sys
import urllib.error
import urllib.request
from pathlib import Path

MARKER = "<!-- column-breaker -->"
LIMIT = 65_000


def call(method: str, url: str, token: str, body: dict | None = None):
    request = urllib.request.Request(
        url,
        method=method,
        data=None if body is None else json.dumps(body).encode(),
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "User-Agent": "column-breaker",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response)


def find_comment(api: str, repo: str, number: int, token: str) -> int | None:
    page = 1
    while True:
        url = f"{api}/repos/{repo}/issues/{number}/comments?per_page=100&page={page}"
        comments = call("GET", url, token)
        for comment in comments:
            # Only a comment that starts with the marker: a person may quote it.
            if (comment.get("body") or "").startswith(MARKER):
                return comment["id"]
        if len(comments) < 100:
            return None
        page += 1


def pull_request_number(env: dict) -> int | None:
    path = env.get("GITHUB_EVENT_PATH")
    if not path or not Path(path).exists():
        return None
    event = json.loads(Path(path).read_text())
    return (event.get("pull_request") or {}).get("number")


def main(env: dict, file: str) -> str:
    """Returns what happened: created, updated, or the reason for neither."""
    body = Path(file).read_text(encoding="utf-8")
    if len(body) > LIMIT:
        body = body[:LIMIT] + "\n\n…cut to fit. The job summary has the full report.\n"
    if summary := env.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            out.write(Path(file).read_text(encoding="utf-8"))
    if env.get("CB_COMMENT", "true").lower() != "true":
        return "comments are turned off"
    number = pull_request_number(env)
    if number is None:
        return "this run is not for a pull request"
    token = env.get("GITHUB_TOKEN", "")
    if not token:
        return "there is no token"
    api = env.get("GITHUB_API_URL", "https://api.github.com").rstrip("/")
    repo = env["GITHUB_REPOSITORY"]
    try:
        existing = find_comment(api, repo, number, token)
        if existing is None:
            call("POST", f"{api}/repos/{repo}/issues/{number}/comments", token, {"body": body})
            return "created"
        call("PATCH", f"{api}/repos/{repo}/issues/comments/{existing}", token, {"body": body})
        return "updated"
    except urllib.error.HTTPError as error:
        return f"GitHub refused with {error.code}, so the report is only in the job summary"
    except (urllib.error.URLError, TimeoutError) as error:
        return f"GitHub could not be reached ({error}), so the report is only in the job summary"


if __name__ == "__main__":
    outcome = main(dict(os.environ), sys.argv[1])
    level = "" if outcome in ("created", "updated") else "::notice::"
    print(f"{level}Column Breaker comment: {outcome}")
