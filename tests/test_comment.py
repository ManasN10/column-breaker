"""The comment script against a fake GitHub API."""

import json
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "scripts"))
import comment


class FakeGitHub(BaseHTTPRequestHandler):
    comments: list[dict] = []
    refuse = False
    calls: list[str] = []

    def reply(self, status: int, data) -> None:
        body = json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def body(self) -> dict:
        return json.loads(self.rfile.read(int(self.headers["Content-Length"])))

    def do_GET(self) -> None:
        page = int(self.path.rsplit("page=", 1)[1])
        self.reply(200, self.comments[(page - 1) * 100 : page * 100])

    def do_POST(self) -> None:
        sent = self.body()
        self.calls.append(f"POST {self.path}")
        if self.refuse:
            self.reply(403, {"message": "Resource not accessible by integration"})
            return
        self.comments.append({"id": len(self.comments) + 1, "body": sent["body"]})
        self.reply(201, self.comments[-1])

    def do_PATCH(self) -> None:
        sent = self.body()
        self.calls.append(f"PATCH {self.path}")
        number = int(self.path.rsplit("/", 1)[1])
        found = next(c for c in self.comments if c["id"] == number)
        found["body"] = sent["body"]
        self.reply(200, found)

    def log_message(self, *_) -> None:
        pass


class CommentTest(unittest.TestCase):
    def setUp(self) -> None:
        FakeGitHub.comments, FakeGitHub.calls, FakeGitHub.refuse = [], [], False
        self.server = HTTPServer(("127.0.0.1", 0), FakeGitHub)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.folder = Path(tempfile.mkdtemp())
        (self.folder / "event.json").write_text(json.dumps({"pull_request": {"number": 7}}))
        self.env = {
            "GITHUB_API_URL": f"http://127.0.0.1:{self.server.server_port}",
            "GITHUB_REPOSITORY": "shop/dbt",
            "GITHUB_TOKEN": "t",
            "GITHUB_EVENT_PATH": str(self.folder / "event.json"),
            "GITHUB_STEP_SUMMARY": str(self.folder / "summary.md"),
        }

    def tearDown(self) -> None:
        self.server.shutdown()
        self.server.server_close()

    def post(self, text: str) -> str:
        report = self.folder / "report.md"
        report.write_text(f"{comment.MARKER}\n{text}\n")
        return comment.main(self.env, str(report))

    def test_second_push_updates_the_same_comment(self) -> None:
        self.assertEqual(self.post("first"), "created")
        self.assertEqual(self.post("second"), "updated")
        self.assertEqual(len(FakeGitHub.comments), 1)
        self.assertIn("second", FakeGitHub.comments[0]["body"])

    def test_finds_its_comment_past_the_first_page(self) -> None:
        FakeGitHub.comments = [{"id": n, "body": f"chat {n}"} for n in range(1, 131)]
        FakeGitHub.comments[119]["body"] = f"{comment.MARKER}\nold"
        self.assertEqual(self.post("new"), "updated")
        self.assertEqual(FakeGitHub.calls, ["PATCH /repos/shop/dbt/issues/comments/120"])

    def test_leaves_a_quote_of_its_comment_alone(self) -> None:
        FakeGitHub.comments = [{"id": 1, "body": f"> {comment.MARKER}\nwhy is this red?"}]
        self.assertEqual(self.post("new"), "created")
        self.assertIn("why is this red?", FakeGitHub.comments[0]["body"])

    def test_read_only_token_falls_back_to_the_summary(self) -> None:
        FakeGitHub.refuse = True
        self.assertIn("403", self.post("from a fork"))
        self.assertIn("from a fork", (self.folder / "summary.md").read_text())

    def test_not_a_pull_request(self) -> None:
        (self.folder / "event.json").write_text("{}")
        self.assertIn("not for a pull request", self.post("x"))
        self.assertEqual(FakeGitHub.calls, [])


if __name__ == "__main__":
    unittest.main()
