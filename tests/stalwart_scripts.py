"""Offline checks. Use disposable paths and never contact the system service."""
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

SCRIPTS = Path(__file__).resolve().parents[1] / "scripts"


class StalwartScripts(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.env = dict(os.environ, HOME=temp.name, CAROOT=str(self.root / "ca"),
                        PATH=temp.name + os.pathsep + os.environ["PATH"])

    def stub(self, name, body):
        path = self.root / name
        path.write_text("#!/bin/sh\n" + body)
        path.chmod(0o700)

    def script(self, name, *args, success=True):
        result = subprocess.run([SCRIPTS / name, *args], env=self.env,
                                capture_output=True, text=True)
        self.assertEqual(result.returncode == 0, success, result.stderr)
        return result

    def test_start_and_reload(self):
        self.stub("sudo", 'exec "$@"')
        self.stub("uname", 'echo "$PLATFORM"')
        for service in ("launchctl", "systemctl"):
            self.stub(service, """
case "$1" in
    print) if test -f "$HOME/running"; then echo 'state = running'; else echo waiting; fi ;;
    is-active) test -f "$HOME/running" ;;
    kickstart|start) echo "$*" >> "$HOME/actions"; touch "$HOME/running" ;;
    kill|reload) echo "$*" >> "$HOME/actions" ;;
    *) exit 1 ;;
esac
""")
        for platform, commands in [
            ("Linux", ["start stalwart.service", "reload stalwart.service"]),
            ("Darwin", ["kickstart system/stalwart", "kill SIGHUP system/stalwart"]),
        ]:
            self.env["PLATFORM"] = platform
            self.script("start-stalwart.sh")
            self.script("start-stalwart.sh", "--reload-tls")
            actions = self.root / "actions"
            self.assertEqual(actions.read_text().splitlines(), commands)
            actions.unlink()
            (self.root / "running").unlink()

    @unittest.skipUnless(shutil.which("mkcert"), "requires mkcert")
    def test_generate_and_preserve(self):
        setup = "setup-stalwart-tls.sh"
        self.script(setup, success=False)
        # Generating a throwaway leaf creates a temporary CA without installing it.
        subprocess.run(["mkcert", "localhost"], cwd=self.root, env=self.env,
                       check=True, capture_output=True)
        self.script(setup, "mail.example.test")
        directory = self.root / ".plunder/certs"
        cert = directory / "stalwart.pem"
        key = directory / "stalwart-key.pem"
        self.assertEqual(key.stat().st_mode & 0o077, 0)
        original = cert.read_bytes()
        self.script(setup, "mail.example.test")
        self.script(setup, "different.example.test", success=False)
        self.script(setup)
        self.assertEqual(cert.read_bytes(), original)
        key.unlink()
        self.script(setup, success=False)
        self.assertEqual(cert.read_bytes(), original)

    def test_discovery(self):
        probe = runpy.run_path(str(SCRIPTS / "check-stalwart.py"))["jmap"]
        with patch.dict(probe.__globals__), patch("builtins.print"):
            request = Mock(side_effect=[(307, "/jmap/session"), (200, None)])
            probe.__globals__["request"] = request
            probe(None, None)
            self.assertEqual(request.call_args.args[-1], "/jmap/session")
            request.side_effect = [(307, "https://example.org/jmap/session")]
            with self.assertRaises(ValueError):
                probe(None, None)
            self.assertEqual(request.call_count, 3)


if __name__ == "__main__":
    unittest.main()
