"""Publish exactly the staged catalog tree with GitHub's bot signature."""
import base64
import json
import os
import subprocess
import sys


def api(endpoint, method="POST", **body):
    data = json.dumps(body).encode()
    return json.loads(subprocess.check_output(
        ["gh", "api", "--method", method, f"repos/{os.environ['GITHUB_REPOSITORY']}/git/{endpoint}", "--input", "-"],
        input=data,
    ))


def git(*args):
    return subprocess.check_output(["git", "-C", sys.argv[1], *args]).strip().decode()


# Upload blobs individually so neither package is passed on the command line.
tree = git("write-tree")
entries = []
for entry in git("ls-tree", "-r", tree).splitlines():
    meta, path = entry.split("\t", 1)
    mode, kind, oid = meta.split()
    if (mode, kind) != ("100644", "blob"):
        sys.exit(f"Unexpected catalog entry {path}")
    content = subprocess.check_output(["git", "-C", sys.argv[1], "cat-file", "blob", oid])
    blob = api("blobs", content=base64.b64encode(content).decode(), encoding="base64")
    if blob["sha"] != oid:
        sys.exit(f"Upload mismatch for {path}")
    entries.append(dict(path=path, mode=mode, type=kind, sha=oid))
if api("trees", tree=entries)["sha"] != tree:
    sys.exit("Uploaded catalog differs from the staged tree")

# Omitting author and committer allows the Actions installation token to sign.
parent = sys.argv[2]
commit = api("commits", message=f"Plunder {os.environ['VERSION']}", tree=tree,
             parents=[parent] if parent else [])
if not commit["verification"]["verified"]:
    sys.exit("GitHub did not verify the catalog commit")
if parent:
    api("refs/heads/updates", method="PATCH", sha=commit["sha"], force=False)
else:
    api("refs", ref="refs/heads/updates", sha=commit["sha"])
print("Published verified catalog", commit["sha"])
