#!/usr/bin/env python3
"""A small GitLab on this Mac, for looking at the app: shop/web, which is the
shop of shop.sh, with two merge requests, and shop/site with one, of which
there is no copy: git gets it from here. While FOLDER/closed is there, it
doesn't.

    Scripts/gitlab.py FOLDER    FOLDER/shop is there; writes its address to
                                FOLDER/address and answers till it is stopped

Its token is `test-token`, of the user ann; with `read-only` one can read,
but not comment. A comment is taken only if it names a version and a line that
the request has, as GitLab does, and is then in FOLDER/comments, one in a line.
While FOLDER/silent is there, it takes comments and doesn't say so. FOLDER/pid
is for a script that wants it gone.
"""
import json, os, signal, subprocess, sys
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from socketserver import ThreadingTCPServer
from urllib.parse import unquote, urlparse, parse_qs

at = Path(sys.argv[1]).resolve()
shop, server, author = at / "shop", at / "server.git", at / "author"


def git(where, *args):
    who = ["-c", "user.name=Bea", "-c", "user.email=bea@example.com", "-c", "commit.gpgsign=false"]
    return subprocess.run(["git", "-C", str(where), *who, *args], check=True, capture_output=True, text=True).stdout.strip()


def push(n, branch, what, change):
    git(author, "switch", "-q", "-C", branch, "origin/main")
    for path, edit in change.items():
        p = author / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(edit(p.read_text() if p.exists() else ""))
    git(author, "add", "-A")
    git(author, "commit", "-q", "-m", what)
    git(author, "push", "-q", "-f", "origin", f"HEAD:refs/heads/{branch}", f"HEAD:refs/merge-requests/{n}/head")


# Not an HTTPServer: that one looks its own name up, which may take half a
# minute.
ThreadingTCPServer.daemon_threads = True
web = ThreadingTCPServer(("127.0.0.1", 0), None)
port = web.server_address[1]
address = f"http://localhost:{port}"
git(at, "clone", "-q", "--bare", str(shop), str(server))
git(at, "clone", "-q", str(server), str(author))
card = "import Foundation\n\n/// Paid with instead of money.\nstruct GiftCard {\n    let code: String\n    var left: Decimal\n\n    mutating func pay(_ sum: Decimal) -> Decimal {\n        let paid = min(left, sum)\n        left -= paid\n        return paid\n    }\n}\n"
push(42, "gift-cards", "Gift cards", {
    "Sources/Billing/GiftCard.swift": lambda s: card,
    "Sources/Billing/Invoice.swift": lambda s: s.replace("var total: Decimal = 0", "var total: Decimal = 0\n    /// Taken off after the tax.\n    var cards: [GiftCard] = []"),
})
push(41, "tax-rounding", "Taxes are rounded once", {"Sources/Billing/Tax.swift": lambda s: s.replace("limit: Int = 10", "limit: Int = 12")})
# Another project, for git to fetch: plain files are enough for that.
site, pages = at / "site.git", at / "pages"
git(at, "init", "-q", "-b", "main", str(pages))
(pages / "index.html").write_text("<h1>The shop</h1>\n<p>Open from nine to six.</p>\n")
git(pages, "add", "-A"); git(pages, "commit", "-q", "-m", "The front page")
git(at, "clone", "-q", "--bare", str(pages), str(site))
(pages / "parcels.html").write_text("<h1>Lost parcels</h1>\n<p>Tell us the number, we will look for it.</p>\n")
git(pages, "add", "-A"); git(pages, "commit", "-q", "-m", "Lost parcels")
git(pages, "push", "-q", str(site), "HEAD:refs/heads/parcels", "HEAD:refs/merge-requests/7/head")
git(site, "update-server-info")
# Its way in the settings, its files beside: git goes to the folder.
git(shop, "remote", "add", "origin", f"{address}/shop/web.git")
git(shop, "config", f"url.{server}.insteadOf", f"{address}/shop/web.git")


def request(n, title, branch, author_name, time, project="shop/web", **more):
    return {"iid": n, "title": title, "state": "opened", "draft": False, "source_branch": branch, "target_branch": "main", "source_project_id": 1, "target_project_id": 1,
            "author": {"name": author_name}, "references": {"full": f"{project}!{n}"}, "web_url": f"{address}/{project}/-/merge_requests/{n}", "updated_at": time, **more}


cards = request(42, "Gift cards pay for an order", "gift-cards", "Bea Moss", "2026-12-20T10:00:00.000Z")
taxes = request(41, "Taxes are rounded once", "tax-rounding", "Carl Lind", "2026-12-18T09:00:00.000Z", draft=True)
other = request(7, "A page for the lost parcels", "parcels", "Ann Lee", "2026-12-22T09:00:00.000Z", project="shop/site")


def versions(n):
    """What the request was at each push, the newest first."""
    head, base = git(server, "rev-parse", f"refs/merge-requests/{n}/head"), git(server, "rev-parse", "main")
    all = git(server, "rev-list", "--first-parent", f"{base}..{head}").split()
    return [{"id": len(all) - i, "head_commit_sha": c, "base_commit_sha": base, "start_commit_sha": base} for i, c in enumerate(all)]


def refuses(n, body):
    """Why GitLab wouldn't take a comment."""
    p = body.get("position", {})
    if not body.get("body", "").strip(): return "body is missing"
    v = next((v for v in versions(n) if v["head_commit_sha"] == p.get("head_sha")), None)
    if p.get("position_type") != "text" or not v or v["base_commit_sha"] != p.get("base_sha") or v["start_commit_sha"] != p.get("start_sha"): return "position is invalid"
    # Every line of the two files with its numbers, the whole files being one hunk.
    diff = git(server, "diff", "--find-renames=30%", "-U100000", p["base_sha"], p["head_sha"], "--", p["old_path"], p["new_path"])
    lines, old, new = set(), 0, 0
    for l in diff.split("\n@@", 1)[-1].split("\n")[1:]:
        if l[:1] != "+": old += 1
        if l[:1] != "-": new += 1
        lines.add((None if l[:1] == "+" else old, None if l[:1] == "-" else new))
    if (p.get("old_line"), p.get("new_line")) not in lines: return "400 Bad request - Note {:line_code=>[\"can't be blank\", \"must be a valid line code\"]}"


class Answers(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        token, path = self.headers.get("PRIVATE-TOKEN"), unquote(urlparse(self.path).path)
        if token not in ("test-token", "read-only") or (at / "expired").exists(): return self.say(401, {"message": "401 Unauthorized"})
        if token == "read-only": return self.say(403, {"error": "insufficient_scope", "error_description": "The request requires higher privileges than provided by the access token.", "scope": "api"})
        for n in (42, 41):
            if path == f"/api/v4/projects/shop/web/merge_requests/{n}/discussions":
                if self.headers.get("Content-Type") != "application/json": return self.say(415, {"error": "The provided content-type is not supported."})
                said = json.loads(body)
                if why := refuses(n, said): return self.say(400, {"message": why})
                p = said["position"]
                with open(at / "comments", "a") as f: f.write(f"{n} {p['new_path']} {p.get('old_line', '-')} {p.get('new_line', '-')} {json.dumps(said['body'], ensure_ascii=False)}\n")
                if (at / "silent").exists(): return self.say(504, {})
                return self.say(201, {"id": "1", "notes": []})
        self.say(404, {"message": "404 Not found"})

    def do_GET(self):
        url = urlparse(self.path)
        path, query = unquote(url.path), {k: v[0] for k, v in parse_qs(url.query).items()}
        token = self.headers.get("PRIVATE-TOKEN")
        if path.startswith("/shop/site.git/") and not (at / "closed").exists():
            file = (site / path.removeprefix("/shop/site.git/")).resolve()
            if file.is_relative_to(site) and file.is_file(): return self.give(200, file.read_bytes(), "application/octet-stream")
        if not path.startswith("/api/v4/"): return self.say(404, {})
        # A server that sends the token on to somebody else.
        if token == "sent-on": return self.say(302, {}, f"http://127.0.0.1:{port}/api/v4/leak")
        if token == "name-only" and path != "/api/v4/user": return self.say(403, {"error": "insufficient_scope"})
        if token not in ("test-token", "name-only", "read-only") or (at / "expired").exists(): return self.say(401, {"message": "401 Unauthorized"})
        path = path.removeprefix("/api/v4/")
        if path == "user": return self.say(200, {"username": "ann", "name": "Ann Lee"})
        if path == "merge_requests":
            mine = [cards] if query.get("reviewer_username") == "ann" else [other] if query.get("scope") == "created_by_me" else []
            return self.say(200, mine)
        if path == "projects/shop/web/merge_requests": return self.say(200, [cards, taxes])
        # Nobody is at port 1: git has to go another way.
        if path == "projects/shop/site": return self.say(200, {"path_with_namespace": "shop/site", "ssh_url_to_repo": "ssh://git@127.0.0.1:1/shop/site.git"})
        for n in (42, 41):
            if path == f"projects/shop/web/merge_requests/{n}/versions": return self.say(200, versions(n))
        for r in (cards, taxes, other):
            if path == f"projects/{r['references']['full'].replace('!', '/merge_requests/')}": return self.say(200, r)
        self.say(404, {"message": "404 Not found"})

    def say(self, status, body, to=None):
        if self.path.endswith("/leak"): (at / "leaked").touch()
        self.give(status, json.dumps(body).encode(), "application/json", to)

    def give(self, status, data, kind, to=None):
        self.send_response(status)
        if to: self.send_header("Location", to)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *a): pass


web.RequestHandlerClass = Answers
# Without a word from the shell that started it.
signal.signal(signal.SIGTERM, lambda *a: os._exit(0))
(at / "pid").write_text(str(os.getpid()))
(at / "address.new").write_text(address)
os.rename(at / "address.new", at / "address")
web.serve_forever()
