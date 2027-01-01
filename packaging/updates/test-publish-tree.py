"""Exercise API publication against local Git objects, with no network."""
import base64
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
from unittest.mock import patch

script = Path(__file__).with_name("publish-tree.py")
with tempfile.TemporaryDirectory() as work:
    def git(*args, data=None):
        return subprocess.run(["git", "-C", work, *args], input=data,
                              check=True, capture_output=True).stdout.decode().strip()

    git("init", "-q")
    (Path(work) / "arch").mkdir()
    (Path(work) / "arch" / "package").write_bytes(b"\x00\xff")
    git("add", "arch")
    expected = git("write-tree")
    real = subprocess.check_output

    def request(command, **kwargs):
        if command[0] == "git":
            return real(command, **kwargs)
        method, url = command[3:5]
        body = json.loads(kwargs["input"])
        endpoint = url.split("/git/")[1]
        if endpoint == "blobs":
            sha = git("hash-object", "--stdin", data=base64.b64decode(body["content"]))
            return json.dumps(dict(sha=sha))
        if endpoint == "trees":
            assert body["tree"][0]["path"] == "arch/package"
            return json.dumps(dict(sha=expected))
        if endpoint == "commits":
            assert body["parents"] == ([parent] if parent else [])
            assert body["tree"] == expected
            return json.dumps(dict(sha="signed", verification=dict(verified=verified)))
        refs.append((method, endpoint, body))
        return "{}"

    with patch.dict(os.environ, GITHUB_REPOSITORY="example/plunder", VERSION="0.4.2"), \
            patch.object(subprocess, "check_output", request):
        for parent, verified in [("", True), ("old", True), ("old", False)]:
            refs = []
            sys.argv = [str(script), work, parent]
            try:
                runpy.run_path(str(script))
            except SystemExit as error:
                assert not verified and "did not verify" in str(error)
            if not verified:
                assert not refs
            elif parent:
                assert refs == [("PATCH", "refs/heads/updates", dict(sha="signed", force=False))]
            else:
                assert refs == [("POST", "refs", dict(ref="refs/heads/updates", sha="signed"))]
