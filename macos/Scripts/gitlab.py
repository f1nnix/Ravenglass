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
While FOLDER/silent is there, it takes comments and doesn't say so; while
FOLDER/lost is, it neither takes them nor says anything. FOLDER/pid is for a
script that wants it gone.

While FOLDER/denied is there, the user may not resolve or approve. What is done
to a thread, a comment or a request is in FOLDER/comments too.

The request 42 has threads already. What a script writes into FOLDER/answer is
Bea's answer in the last one, there the next time it is asked for them; with
FOLDER/deleted the last one is gone. What is in FOLDER/remark she says about the
whole request. It has a description, which FOLDER/description replaces.
"""
import json, os, signal, subprocess, sys, threading
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from socketserver import ThreadingTCPServer
from urllib.parse import unquote, urlparse, parse_qs

at = Path(sys.argv[1]).resolve()
shop, server, author = at / "shop", at / "server.git", at / "author"


def git(where, *args):
    who = ["-c", "user.name=Bea", "-c", "user.email=bea@example.com", "-c", "commit.gpgsign=false"]
    return subprocess.run(["git", "-C", str(where), *who, *args], check=True, capture_output=True, text=True).stdout.strip()


def push(n, branch, what, change, over=None):
    git(author, "switch", "-q", "-C", branch, over or "origin/main")
    if over: git(author, "checkout", "-q", "origin/main", "--", *change)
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
def pay(when): return lambda s: s.replace("var total: Decimal = 0", f"var total: Decimal = 0\n    /// Taken off {when} the tax.\n    var cards: [GiftCard] = []")
push(42, "gift-cards", "Gift cards", {"Sources/Billing/GiftCard.swift": lambda s: card, "Sources/Billing/Invoice.swift": pay("before")})
first = git(author, "rev-parse", "HEAD")
push(42, "gift-cards", "Gift cards are taken off after the tax", {"Sources/Billing/Invoice.swift": pay("after")}, over=first)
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


why = """<!-- What does it do, and why? -->
Customers can pay for a part of an order with a **gift card**. A card is money, so it is taken off *after* the tax: see `Invoice.total`, and [how the shop does it](https://example.com/shop/gift-cards).

## What changes

- A card knows how much is left on it
- An order takes several cards
  - the oldest one first
  - what a card doesn't cover is paid as before
- [x] The tax is owed on the whole order
- [ ] Cards of other shops

```swift
let paid = card.pay(invoice.total)
invoice.total -= paid
```

| Order | Card | To pay |
|:------|-----:|-------:|
| 40.00 | 25.00 | 15.00 |
| 10.00 | 25.00 | |

> Money that was given is money, whatever it is printed on.

1. Look at `GiftCard` first
2. Then at the invoice

![The page of an order](/uploads/1a2b/order.png){width=600 height=400}
"""


def request(n, title, branch, author_name, time, project="shop/web", **more):
    return {"iid": n, "title": title, "state": "opened", "draft": False, "source_branch": branch, "target_branch": "main", "source_project_id": 1, "target_project_id": 1,
            "author": {"name": author_name}, "references": {"full": f"{project}!{n}"}, "web_url": f"{address}/{project}/-/merge_requests/{n}", "updated_at": time, "created_at": (datetime.now(timezone.utc) - timedelta(hours=50)).strftime("%Y-%m-%dT%H:%M:%S.000Z"), "description": None, **more}


cards = request(42, "Gift cards pay for an order", "gift-cards", "Bea Moss", "2026-12-20T10:00:00.000Z", description=why)
taxes = request(41, "Taxes are rounded once", "tax-rounding", "Carl Lind", "2026-12-18T09:00:00.000Z", draft=True)
other = request(7, "A page for the lost parcels", "parcels", "Ann Lee", "2026-12-22T09:00:00.000Z", project="shop/site")


def versions(n):
    """What the request was at each push, the newest first."""
    head, base = git(server, "rev-parse", f"refs/merge-requests/{n}/head"), git(server, "rev-parse", "main")
    all = git(server, "rev-list", "--first-parent", f"{base}..{head}").split()
    return [{"id": len(all) - i, "head_commit_sha": c, "base_commit_sha": base, "start_commit_sha": base} for i, c in enumerate(all)]


lock, ids = threading.Lock(), iter(range(1000, 10**9))
people = {"ann": "Ann Lee", "bea": "Bea Moss", "carl": "Carl Lind"}


def note(user, text, position=None, hours=0.0, resolved=False, system=False, resolvable=False):
    time = (datetime.now(timezone.utc) - timedelta(hours=hours)).strftime("%Y-%m-%dT%H:%M:%S.000Z")
    return {"id": next(ids), "type": "DiffNote" if position else "DiscussionNote" if resolvable else None, "body": text, "author": {"id": 1, "username": user, "name": people[user]}, "created_at": time, "system": system,
            "resolvable": resolvable or position is not None, "resolved": resolved, **({"position": position} if position else {})}


def thread(*notes): return {"id": f"{next(ids):040x}", "individual_note": len(notes) == 1 and not notes[0]["resolvable"], "notes": list(notes)}


def position(head, path, old, new):
    base = git(server, "rev-parse", "main")
    return {"base_sha": base, "start_sha": base, "head_sha": head, "old_path": path, "new_path": path, "position_type": "text", "old_line": old, "new_line": new, "line_range": None}


early, late = position(first, "Sources/Billing/Invoice.swift", None, 7), position(git(author, "rev-parse", "gift-cards"), "Sources/Billing/Invoice.swift", None, 8)
threads = {42: [
    thread(note("bea", "added 1 commit", hours=50, system=True)),
    thread(note("bea", "Ready for a look", hours=49)),
    thread(note("carl", "After the tax, I think: a card is money, not a discount.", early, 48, True), note("bea", "Right, done", early, 30, True)),
    thread(note("carl", "Can an order be paid with **the same card** twice? `GiftCard` has no identity here, so nobody would notice.", late, 5), note("bea", "Not yet. What about this:\n\n```suggestion:-0+0\n    private(set) var cards: [GiftCard] = []\n```\n\nand a method that looks at the codes, as in https://example.com/shop/payments", late, 2)),
], 41: []}


def said(n):
    """The threads of a request, with what a script wants to be there."""
    with lock:
        if (at / "answer").exists():
            last = threads[n][-1]
            last["notes"].append(note("bea", (at / "answer").read_text().strip(), last["notes"][0].get("position")))
            (at / "answer").unlink()
        if (at / "deleted").exists():
            threads[n].pop()
            (at / "deleted").unlink()
        if (at / "remark").exists():
            threads[n].append(thread(note("bea", (at / "remark").read_text().strip(), resolvable=True)))
            (at / "remark").unlink()
        return list(threads[n])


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


# Who agreed to it, in the order they did.
approved = {42: ["bea"], 41: []}


def approvals(n):
    by = [{"user": {"username": u, "name": people[u]}} for u in approved[n]]
    return {"approved": True, "approved_by": by, "user_has_approved": "ann" in approved[n], "user_can_approve": "ann" not in approved[n]}


def write(line):
    with open(at / "comments", "a") as f: f.write(line + "\n")


class Answers(BaseHTTPRequestHandler):
    def writes(self):
        """What was sent and where; `None`: it was refused."""
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        token, path = self.headers.get("PRIVATE-TOKEN"), unquote(urlparse(self.path).path)
        if token not in ("test-token", "read-only") or (at / "expired").exists(): return self.say(401, {"message": "401 Unauthorized"})
        if token == "read-only": return self.say(403, {"error": "insufficient_scope", "error_description": "The request requires higher privileges than provided by the access token.", "scope": "api"})
        return path.removeprefix("/api/v4/projects/shop/web/merge_requests/"), body

    def at_note(self, path):
        """The request, the thread and the note that a path leads to."""
        n, _, rest = path.partition("/discussions/")
        id, _, last = rest.partition("/notes/")
        t = next((t for t in threads.get(int(n) if n.isdigit() else 0, []) if t["id"] == id), None)
        return n, t, t and next((x for x in t["notes"] if str(x["id"]) == last), None), bool(last)

    def do_PUT(self):
        if not (sent := self.writes()): return
        (n, t, x, is_note), body = self.at_note(sent[0]), json.loads(sent[1])
        if not t or (is_note and not x): return self.say(404, {"message": "404 Not found"})
        if is_note:
            if x["author"]["username"] != "ann": return self.say(403, {"message": "403 Forbidden"})
            write(f"{n} changed {json.dumps(body['body'], ensure_ascii=False)}")
            with lock: x["body"] = body["body"]
            return self.say(200, x)
        if set(body) != {"resolved"} or not isinstance(body["resolved"], bool): return self.say(400, {"error": "resolved is invalid"})
        if (at / "denied").exists(): return self.say(403, {"message": "403 Forbidden"})
        write(f"{n} {'resolved' if body['resolved'] else 'reopened'}")
        with lock:
            for x in t["notes"]: x["resolved"] = body["resolved"]
        self.say(200, t)

    def do_DELETE(self):
        if not (sent := self.writes()): return
        n, t, x, _ = self.at_note(sent[0])
        if not x: return self.say(404, {"message": "404 Not found"})
        if x["author"]["username"] != "ann": return self.say(403, {"message": "403 Forbidden"})
        write(f"{n} deleted {json.dumps(x['body'], ensure_ascii=False)}")
        with lock:
            t["notes"].remove(x)
            if not t["notes"]: threads[int(n)].remove(t)
        self.give(204, b"", "application/json")

    def do_POST(self):
        if not (sent := self.writes()): return
        path, body = f"/api/v4/projects/shop/web/merge_requests/{sent[0]}", sent[1]
        for n in (42, 41):
            for word, yes in (("approve", True), ("unapprove", False)):
                if path != f"/api/v4/projects/shop/web/merge_requests/{n}/{word}": continue
                if (at / "denied").exists() or yes == ("ann" in approved[n]): return self.say(401, {"message": "401 Unauthorized"})
                if yes and json.loads(body).get("sha") != versions(n)[0]["head_commit_sha"]: return self.say(409, {"message": "SHA does not match HEAD of source branch"})
                write(f"{n} {word}")
                approved[n].append("ann") if yes else approved[n].remove("ann")
                return self.say(201, approvals(n))
            if path == f"/api/v4/projects/shop/web/merge_requests/{n}/discussions":
                if self.headers.get("Content-Type") != "application/json": return self.say(415, {"error": "The provided content-type is not supported."})
                sent = json.loads(body)
                if set(sent) == {"body"} and sent["body"].strip():
                    if (at / "lost").exists(): return self.say(504, {})
                    write(f"{n} said {json.dumps(sent['body'], ensure_ascii=False)}")
                    new = thread(note("ann", sent["body"], resolvable=True))
                else:
                    if no := refuses(n, sent): return self.say(400, {"message": no})
                    p = sent["position"]
                    if (at / "lost").exists(): return self.say(504, {})
                    write(f"{n} {p['new_path']} {p.get('old_line', '-')} {p.get('new_line', '-')} {json.dumps(sent['body'], ensure_ascii=False)}")
                    new = thread(note("ann", sent["body"], {**p, "old_line": p.get("old_line"), "new_line": p.get("new_line")}))
                with lock: threads[n].append(new)
                if (at / "silent").exists(): return self.say(504, {})
                return self.say(201, new)
            for t in threads[n]:
                if path == f"/api/v4/projects/shop/web/merge_requests/{n}/discussions/{t['id']}/notes":
                    sent = json.loads(body)
                    if set(sent) != {"body"} or not sent["body"].strip(): return self.say(400, {"message": "body is missing"})
                    with open(at / "comments", "a") as f: f.write(f"{n} answer {json.dumps(sent['body'], ensure_ascii=False)}\n")
                    new = note("ann", sent["body"], t["notes"][0].get("position"), resolvable=True)
                    with lock:
                        # A single comment that is answered is a thread.
                        t["individual_note"], t["notes"][0]["resolvable"] = False, True
                        t["notes"].append(new)
                    return self.say(201, new)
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
            if path == f"projects/shop/web/merge_requests/{n}/approvals": return self.say(200, approvals(n))
            if path == f"projects/shop/web/merge_requests/{n}/versions": return self.say(200, versions(n))
            if path == f"projects/shop/web/merge_requests/{n}/discussions":
                size, page = int(query.get("per_page", 20)), int(query.get("page", 1))
                return self.say(200, said(n)[size * (page - 1):size * page])
        for r in (cards, taxes, other):
            if path == f"projects/{r['references']['full'].replace('!', '/merge_requests/')}":
                if r is cards and (at / "description").exists(): r = {**r, "description": (at / "description").read_text()}
                return self.say(200, r)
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
