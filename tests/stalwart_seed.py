"""Offline checks for the synthetic Stalwart messages. No credentials or network."""
import json
import subprocess
from email import policy
from email.parser import BytesParser
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

script = runpy.run_path(str(Path(__file__).resolve().parents[1] / "scripts/seed-stalwart.py"))


class SeedTests(unittest.TestCase):
    def test_mime_and_repeatable_ids(self):
        fixtures = script["fixtures"]
        items = fixtures("20260102")
        ids = [item["id"] for item in items]
        self.assertEqual(len(set(ids)), 6)
        self.assertEqual(ids, [item["id"] for item in fixtures("20260102")])
        self.assertTrue(set(ids).isdisjoint(item["id"] for item in fixtures("20260103")))
        messages = []
        for item in items:
            raw = item["raw"].encode()
            self.assertNotIn(b"\n", raw.replace(b"\r\n", b""))
            msg = BytesParser(policy=policy.default).parsebytes(raw)
            self.assertEqual(msg["Message-ID"], f'<{item["id"]}>')
            self.assertEqual(msg["Subject"], item["subject"])
            self.assertIn(item["marker"], msg.get_body(("plain",)).get_content())
            messages.append(msg)
        for i in (1, 2):
            self.assertEqual(messages[i]["In-Reply-To"], messages[i-1]["Message-ID"])
            self.assertEqual(messages[i]["References"].split(), [f"<{mid}>" for mid in ids[:i]])
        self.assertIsNotNone(messages[4].get_body(("html",)))
        file, = messages[5].iter_attachments()
        self.assertEqual(file.get_filename(), "supplies.csv")
        self.assertEqual(file.get_payload(decode=True), script["CSV"])

    def test_verify_checks_the_alternative_document(self):
        day = "20260102"
        item = script["fixtures"](day)[4]
        row = dict(id="fixture", generation="one", writable=False, subject=item["subject"],
                   unread=True, starred=False)
        page = dict(total=1, headers=[row])
        body = dict(text=item["text"] + "\n" + item["marker"], html=False,
                    document="<p>" + item["marker"] + "</p>")

        def run(args, **options):
            if args[-1] == "test":
                return
            if args[-2] == "desktop-read":
                self.assertEqual(json.loads(options["input"]), {"id": "fixture", "generation": "one"})
                result = body
            else:
                self.assertEqual(args[-2], "browse")
                result = page
            return subprocess.CompletedProcess(args, 0, json.dumps(result).encode())

        with patch("subprocess.run", run), patch("subprocess.check_output", return_value="/tmp/fixture"), patch("builtins.print"):
            script["verify"]("stalwart-imap", {}, day, [item])
            body.update(html=True, document=None)
            with self.assertRaisesRegex(SystemExit, "missing HTML alternative"):
                script["verify"]("stalwart-imap", {}, day, [item])

    def test_archive_setup_is_explicit_and_does_not_seed_mail(self):
        import tempfile
        with tempfile.TemporaryDirectory() as directory, patch("subprocess.run") as run, patch(
            "subprocess.check_output", return_value=directory
        ):
            script["seed"]([], {"host": "localhost", "port": 993, "user": "fixture"}, archive=True)
            args, options = run.call_args
            self.assertEqual(args[0][-2:], ["--", "--archive"])
            self.assertEqual(json.loads(options["input"]), ["fixture", []])

    def test_refuses_remote_and_custom_ports_before_login(self):
        with patch("subprocess.run") as run:
            for host, port in [("mail.example.org", 993), ("localhost", 143)]:
                with self.assertRaises(SystemExit):
                    script["seed"]([], {"host": host, "port": port})
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
