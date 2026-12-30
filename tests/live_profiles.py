"""Offline contract tests for bin/test-live. No keyring or network access."""
import io
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch

run = runpy.run_path(str(Path(__file__).resolve().parents[1] / "bin/test-live"))["run"]


class LiveProfiles(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        (root / "build").mkdir()
        (root / "build/plunderd").touch()
        self.file = root / ".live-profiles.json"
        self.profiles = {
            "gmail": {"email": "test@example.org"},
            "stalwart-imap": {"host": "mail.example.org", "user": "test", "port": 993},
            "stalwart-jmap": {"host": "mail.example.org"},
        }
        self.file.write_text(json.dumps(self.profiles))
        self.row = dict(account="gmail", provider="gmail", writable=False,
                        status="connected", generation="one")
        self.calls = []
        self.ca_files = []

        def server(argv, **kwargs):
            self.ca_files.append(kwargs["env"].get("PLUNDER_JMAP_CA_FILE"))
            self.calls.append((argv[2:], kwargs["env"]["PLUNDER_RUNTIME_DIR"], kwargs["input"]))
            self.assertEqual(kwargs["stderr"], subprocess.DEVNULL)
            output = json.dumps(self.row) + '\n{"unified":true}\n'
            return subprocess.CompletedProcess(argv, 0, output.encode())

        for context in (patch.dict(run.__globals__, ROOT=root), patch.object(Path, "home", return_value=root),
                        patch("subprocess.run", server), patch("sys.stdout", io.StringIO())):
            context.start()
            self.addCleanup(context.stop)

    def test_connect(self):
        paths = set()
        for name in self.profiles:
            self.row.update(account=name, provider=name.split("-")[-1])
            secret = {"secret": "fixture"}
            if name == "gmail":
                secret = {"client_id": "demo", "client_secret": "fixture"}
            with patch("sys.stdin", io.StringIO(json.dumps(secret))):
                run(name, "connect")
            args, path, payload = self.calls[-2]
            paths.add(path)
            self.assertEqual(args, ["connect", name])
            self.assertEqual(json.loads(payload), dict(self.profiles[name], **secret,
                             provider=self.row["provider"], access="read-only"))
        self.assertEqual(len(paths), 3)

    def test_stalwart_probe_is_anonymous_and_scopes_the_ca(self):
        config = self.profiles["stalwart-jmap"]
        config.update(basic_user="tester@example.org", mkcert=True)
        self.file.write_text(json.dumps(self.profiles))
        with patch("subprocess.check_output", return_value="/tmp/example-ca\n"):
            run("stalwart-jmap", "probe")
            run("stalwart-imap", "probe")
        self.assertEqual(self.ca_files, ["/tmp/example-ca/rootCA.pem", None])
        for args, _, payload in self.calls:
            self.assertEqual(args, ["probe"])
            self.assertNotIn("secret", json.loads(payload))
            self.assertNotIn("mkcert", json.loads(payload))
        self.assertEqual(json.loads(self.calls[0][2])["basic_user"], config["basic_user"])

    def test_refresh(self):
        run("gmail", "test")
        self.assertEqual([args[0] for args, _, _ in self.calls],
                         ["status", "configure", "sync", "status", "sync", "status"])
        self.assertEqual(json.loads(self.calls[1][0][2]), {"mode": "manual", "days": 1})
        self.profiles["gmail"]["email"] = "other@example.org"
        self.file.write_text(json.dumps(self.profiles))
        run("gmail", "status")
        self.assertNotEqual(self.calls[0][1], self.calls[-1][1])

    def test_reject_unsafe_targets(self):
        with patch("sys.stdin", io.StringIO('{"secret":"fixture","access":"edit"}')):
            with self.assertRaises(SystemExit):
                run("stalwart-imap", "connect")
        self.file.write_text('{"stalwart-jmap":{"host":"mail.example.invalid"}}')
        with self.assertRaises(SystemExit):
            run("stalwart-jmap", "test")
        self.assertFalse(self.calls)
        self.file.write_text(json.dumps(self.profiles))
        self.row["writable"] = True
        with self.assertRaises(SystemExit):
            run("gmail", "test")
        self.assertEqual([args for args, _, _ in self.calls], [["status"]])


if __name__ == "__main__":
    unittest.main()
