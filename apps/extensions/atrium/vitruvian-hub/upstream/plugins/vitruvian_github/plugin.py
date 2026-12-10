# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

"""Vitruvian GitHub widget: open pull requests you wrote or were asked to review.

Reads GitHub through the `gh` CLI the owner already signed in to (`gh api graphql`),
so Hub stores no GitHub token of its own. Every `gh` call is an argv list run with
asyncio.create_subprocess_exec; nothing goes through a shell.
"""

import asyncio
from datetime import datetime
import json
import os
from pathlib import Path
import re
import shutil
import sys

from aiohttp import web

from dashhub.api import Plugin, field

GH_TIMEOUT = 30
MAX_PRS = 20
MIN_INTERVAL = 30
MAX_INTERVAL = 3600
DEFAULT_INTERVAL = 120

_REPO_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,99}/[A-Za-z0-9_.-]{1,100}$")
_LOGIN_RE = re.compile(r"^(@me|[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})(?:\[bot\])?)$")

# Check conclusions that count as a failed check.
_FAILED_CONCLUSIONS = {"FAILURE", "TIMED_OUT", "STARTUP_FAILURE", "ACTION_REQUIRED", "CANCELLED"}
_FAILED_STATES = {"FAILURE", "ERROR"}

QUERY = """
query($authored: String!, $review: String!, $first: Int!) {
  viewer { login }
  authored: search(query: $authored, type: ISSUE, first: $first) { nodes { ...pr } }
  review: search(query: $review, type: ISSUE, first: $first) { nodes { ...pr } }
}
fragment pr on PullRequest {
  number
  title
  url
  isDraft
  updatedAt
  reviewDecision
  mergeStateStatus
  repository { nameWithOwner }
  author { login }
  mergeQueueEntry { state position }
  commits(last: 1) {
    nodes {
      commit {
        statusCheckRollup {
          state
          contexts(first: 50) {
            nodes {
              __typename
              ... on CheckRun {
                name
                status
                conclusion
                detailsUrl
                checkSuite { workflowRun { databaseId url } }
              }
              ... on StatusContext { context state targetUrl }
            }
          }
        }
      }
    }
  }
}
"""


def _executable(path):
    return bool(path) and os.path.isfile(path) and os.access(path, os.X_OK)


def gh_binary(configured=None, home=None):
    """Where `gh` is: the setting, then GH_BIN, then the usual install places, then PATH."""
    for candidate in ((configured or "").strip(), os.environ.get("GH_BIN", "").strip()):
        if candidate and os.path.isabs(candidate) and _executable(candidate):
            return candidate
    base = Path(home) if home is not None else Path.home()
    for candidate in (base / ".local" / "bin" / "gh", Path("/opt/homebrew/bin/gh"), Path("/usr/local/bin/gh")):
        if _executable(str(candidate)):
            return str(candidate)
    return shutil.which("gh")


def clean_repos(value):
    """The repository filter as a list of valid owner/name strings."""
    if isinstance(value, str):
        value = re.split(r"[\s,]+", value)
    out = []
    for item in value or []:
        repo = str(item).strip()
        if _REPO_RE.match(repo) and repo not in out:
            out.append(repo)
    return out


def clean_login(value):
    login = str(value or "").strip() or "@me"
    return login if _LOGIN_RE.match(login) else "@me"


def search_queries(repos, author):
    scope = "".join(f" repo:{r}" for r in repos)
    authored = f"is:pr is:open archived:false author:{author}{scope}"
    review = f"is:pr is:open archived:false review-requested:{author}{scope}"
    return authored, review


def gh_args(repos, author, first=MAX_PRS):
    authored, review = search_queries(repos, author)
    return [
        "api", "graphql",
        "-f", f"query={QUERY}",
        "-f", f"authored={authored}",
        "-f", f"review={review}",
        "-F", f"first={int(first)}",
    ]


def _epoch(value):
    try:
        return int(datetime.fromisoformat(str(value).replace("Z", "+00:00")).timestamp())
    except (TypeError, ValueError):
        return 0


def _checks(rollup):
    if not isinstance(rollup, dict):
        return "none", [], None
    state = str(rollup.get("state") or "").upper()
    summary = {"SUCCESS": "success", "FAILURE": "failure", "ERROR": "failure",
               "PENDING": "pending", "EXPECTED": "pending"}.get(state, "none")
    failing = []
    run_id = None
    nodes = ((rollup.get("contexts") or {}).get("nodes")) or []
    for node in nodes:
        if not isinstance(node, dict):
            continue
        if node.get("__typename") == "CheckRun":
            if str(node.get("conclusion") or "").upper() not in _FAILED_CONCLUSIONS:
                continue
            run = ((node.get("checkSuite") or {}).get("workflowRun")) or {}
            rid = run.get("databaseId")
            if run_id is None and isinstance(rid, int) and not isinstance(rid, bool) and rid > 0:
                run_id = rid
            failing.append({"name": str(node.get("name") or ""), "url": str(node.get("detailsUrl") or run.get("url") or "")})
        elif node.get("__typename") == "StatusContext":
            if str(node.get("state") or "").upper() not in _FAILED_STATES:
                continue
            failing.append({"name": str(node.get("context") or ""), "url": str(node.get("targetUrl") or "")})
    return summary, failing[:5], run_id


def _pr(node, role):
    if not isinstance(node, dict) or not isinstance(node.get("number"), int):
        return None
    repo = str(((node.get("repository") or {}).get("nameWithOwner")) or "")
    if not _REPO_RE.match(repo):
        return None
    commits = ((node.get("commits") or {}).get("nodes")) or []
    rollup = ((commits[-1] or {}).get("commit") or {}).get("statusCheckRollup") if commits else None
    checks, failing, run_id = _checks(rollup)
    entry = node.get("mergeQueueEntry")
    queue = None
    if isinstance(entry, dict):
        queue = {"state": str(entry.get("state") or ""), "position": entry.get("position")}
    url = str(node.get("url") or "")
    return {
        "id": f"{repo}#{node['number']}",
        "repo": repo,
        "number": node["number"],
        "title": str(node.get("title") or ""),
        "url": url if url.startswith("https://github.com/") else "",
        "author": str(((node.get("author") or {}).get("login")) or ""),
        "draft": bool(node.get("isDraft")),
        "updated_at": _epoch(node.get("updatedAt")),
        "role": role,
        "review_decision": node.get("reviewDecision"),
        "merge_state": str(node.get("mergeStateStatus") or "UNKNOWN"),
        "queue": queue,
        "checks": checks,
        "failing": failing,
        "failed_run_id": run_id,
    }


def parse_graphql(raw):
    """The published state for one `gh api graphql` response."""
    data = (raw or {}).get("data") if isinstance(raw, dict) else None
    if not isinstance(data, dict):
        message = ""
        if isinstance(raw, dict) and isinstance(raw.get("errors"), list) and raw["errors"]:
            message = str((raw["errors"][0] or {}).get("message") or "")
        return {"status": "error", "error": message[:200], "prs": []}
    prs, seen = [], set()
    for alias, role in (("authored", "authored"), ("review", "review")):
        nodes = ((data.get(alias) or {}).get("nodes")) or []
        group = [p for p in (_pr(n, role) for n in nodes) if p and p["id"] not in seen]
        group.sort(key=lambda p: p["updated_at"], reverse=True)
        seen.update(p["id"] for p in group)
        prs.extend(group)
    return {
        "status": "ok",
        "viewer": str(((data.get("viewer") or {}).get("login")) or ""),
        "prs": prs,
        "authored_count": sum(1 for p in prs if p["role"] == "authored"),
        "review_count": sum(1 for p in prs if p["role"] == "review"),
        "failing_count": sum(1 for p in prs if p["checks"] == "failure"),
    }


def classify_failure(stderr):
    """missing_cli / unauthenticated / offline / error from what `gh` printed."""
    text = (stderr or "").lower()
    if any(s in text for s in ("gh auth login", "not logged in", "authentication", "http 401", "bad credentials")):
        return "unauthenticated"
    if any(s in text for s in ("could not resolve", "dial tcp", "no such host", "network is unreachable",
                               "connection refused", "timeout", "tls handshake", "i/o timeout")):
        return "offline"
    return "error"


class VitruvianGitHub(Plugin):
    id = "vitruvian_github"
    name = "vitruvian_github.name"
    icon = "git-pull-request"
    description = "vitruvian_github.description"
    category = "agents"
    interval = DEFAULT_INTERVAL
    # Off until the owner turns it on: it reads GitHub as the signed-in `gh` user
    # and can re-run their failed workflows.
    opt_in = True
    settings = [
        field("repos", "vitruvian_github.repos", kind="list", default=[], help="vitruvian_github.repos_help"),
        field("author_filter", "vitruvian_github.author_filter", default="@me", help="vitruvian_github.author_filter_help"),
        field("gh_bin", "vitruvian_github.gh_bin", default="", help="vitruvian_github.gh_bin_help"),
        field("interval", "vitruvian_github.interval", kind="number", default=DEFAULT_INTERVAL,
              help="vitruvian_github.interval_help"),
    ]
    widgets = [
        dict(
            type="vitruvian_github.prs",
            may=[],
            label="vitruvian_github.widget",
            icon="git-pull-request",
            w=6,
            h=4,
            fields=[
                field(
                    "show",
                    "vitruvian_github.show",
                    kind="select",
                    default="all",
                    choices=[
                        ["all", "vitruvian_github.show_all"],
                        ["authored", "vitruvian_github.show_authored"],
                        ["review", "vitruvian_github.show_review"],
                    ],
                ),
            ],
        ),
    ]

    async def start(self):
        self._last = None
        self._apply_interval()

    async def configure(self):
        self._apply_interval()

    def _apply_interval(self):
        try:
            every = int(self.config.get("interval") or DEFAULT_INTERVAL)
        except (TypeError, ValueError):
            every = DEFAULT_INTERVAL
        self.interval = max(MIN_INTERVAL, min(MAX_INTERVAL, every))

    def routes(self):
        return [
            ("POST", "refresh", self.refresh_route),
            ("POST", "rerun", self.rerun_route),
            ("POST", "open", self.open_route),
        ]

    def redact(self, key, value):
        """A view-only screen sees counts and check status, never repos, titles, people or links."""
        if key != self.id or not isinstance(value, dict):
            return value
        prs = []
        for i, p in enumerate(value.get("prs") or []):
            if not isinstance(p, dict):
                continue
            prs.append({
                "id": f"pr-{i}",
                "role": p.get("role"),
                "draft": p.get("draft"),
                "checks": p.get("checks"),
                "merge_state": p.get("merge_state"),
                "queue": p.get("queue"),
                "review_decision": p.get("review_decision"),
                "updated_at": p.get("updated_at"),
                "redacted": True,
            })
        out = {k: v for k, v in value.items() if k not in ("viewer", "prs", "error")}
        out["prs"] = prs
        return out

    async def _gh(self, *args):
        """(returncode, stdout, stderr) of one `gh` run, or None when `gh` is missing."""
        exe = gh_binary(self.config.get("gh_bin"))
        if not exe:
            return None
        try:
            proc = await asyncio.create_subprocess_exec(
                exe,
                *args,
                stdin=asyncio.subprocess.DEVNULL,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE,
                env={**os.environ, "GH_PROMPT_DISABLED": "1", "NO_COLOR": "1"},
            )
        except OSError:
            return None
        try:
            stdout, stderr = await asyncio.wait_for(proc.communicate(), timeout=GH_TIMEOUT)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
            return 124, b"", b"timeout"
        return proc.returncode, stdout or b"", stderr or b""

    async def _fetch(self):
        repos = clean_repos(self.config.get("repos"))
        author = clean_login(self.config.get("author_filter"))
        result = await self._gh(*gh_args(repos, author))
        if result is None:
            return {"status": "missing_cli", "prs": []}
        code, stdout, stderr = result
        err = stderr.decode("utf-8", "replace")
        try:
            raw = json.loads(stdout.decode("utf-8", "replace")) if stdout else None
        except ValueError:
            raw = None
        # gh exits non-zero on partial GraphQL errors but still prints the data it got.
        if isinstance(raw, dict) and isinstance(raw.get("data"), dict):
            return parse_graphql(raw)
        if code != 0:
            return {"status": classify_failure(err), "error": err.strip().splitlines()[-1][:200] if err.strip() else "", "prs": []}
        return parse_graphql(raw)

    async def poll(self):
        state = await self._fetch()
        if state != self._last:
            self._last = state
            self.publish(state)

    @staticmethod
    def _allowed(req):
        origin = req.headers.get("Origin")
        if origin and origin != f"http://{req.host}":
            raise web.HTTPForbidden()
        if req.get("role") not in ("admin", "control"):
            raise web.HTTPForbidden()

    def _known(self, pr_id):
        for p in (self._last or {}).get("prs") or []:
            if p.get("id") == pr_id:
                return p
        return None

    async def _body(self, req):
        try:
            body = await req.json()
        except Exception:
            raise web.HTTPBadRequest()
        if not isinstance(body, dict):
            raise web.HTTPBadRequest()
        return body

    async def refresh_route(self, req):
        self._allowed(req)
        state = await self._fetch()
        self._last = state
        self.publish(state)
        return web.json_response({"ok": state.get("status") == "ok", "status": state.get("status")})

    async def rerun_route(self, req):
        """Re-run the failed jobs of the workflow run a listed pull request is failing on."""
        self._allowed(req)
        pr = self._known(str((await self._body(req)).get("id") or ""))
        run_id = pr.get("failed_run_id") if pr else None
        if not pr or not isinstance(run_id, int) or run_id <= 0 or not _REPO_RE.match(pr["repo"]):
            return web.json_response({"ok": False, "error": "unknown"}, status=404)
        result = await self._gh("run", "rerun", str(run_id), "--failed", "--repo", pr["repo"])
        if result is None:
            return web.json_response({"ok": False, "error": "missing_cli"}, status=503)
        code, _, stderr = result
        if code != 0:
            return web.json_response({"ok": False, "error": classify_failure(stderr.decode("utf-8", "replace"))}, status=502)
        self.refresh()
        return web.json_response({"ok": True})

    async def open_route(self, req):
        """Open a listed pull request in the Mac's browser (a Cast display cannot follow a link)."""
        self._allowed(req)
        pr = self._known(str((await self._body(req)).get("id") or ""))
        url = pr.get("url") if pr else ""
        if not url or not url.startswith("https://github.com/"):
            return web.json_response({"ok": False, "error": "unknown"}, status=404)
        opener = "/usr/bin/open" if sys.platform == "darwin" else shutil.which("xdg-open")
        if not opener:
            return web.json_response({"ok": False, "error": "unsupported"}, status=501)
        proc = await asyncio.create_subprocess_exec(
            opener, url,
            stdin=asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.DEVNULL,
            stderr=asyncio.subprocess.DEVNULL,
        )
        try:
            code = await asyncio.wait_for(proc.wait(), timeout=10)
        except asyncio.TimeoutError:
            proc.kill()
            code = -1
        return web.json_response({"ok": code == 0})
