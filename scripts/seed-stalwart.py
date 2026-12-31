#!/usr/bin/env python3
"""Preview synthetic mail, append it to local Stalwart, or verify both live profiles."""
import argparse
import base64
from datetime import datetime, timezone
from email.message import EmailMessage
from email.policy import SMTP
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
RUNNER = ROOT / "bin/test-live"
CSV = b"item,count\r\ncompass,2\r\nlantern,4\r\n"
CASES = [
    ("Harbor survey", "Meet at the north pier.", False, False),
    ("Re: Harbor survey", "The blue launch is ready.", True, False),
    ("Re: Harbor survey", "I packed the tide charts.", False, True),
    ("Café itinerary", "Crème brûlée in Montréal — 14:00.", True, False),
    ("Station bulletin", "The west gate opens at noon.", False, False),
    ("Supply inventory", "Attached are the supply counts.", False, False),
]


def fixtures(day):
    result = []
    history = []
    for i, (title, text, seen, starred) in enumerate(CASES):
        mid = f"plunder-{day}-{i}@seed.plunder.invalid"
        message = EmailMessage(policy=SMTP)
        message["From"] = "mira@example.invalid" if i != 1 else "kai@example.invalid"
        message["To"] = "crew@example.invalid"
        message["Date"] = datetime.now(timezone.utc)
        message["Message-ID"] = f"<{mid}>"
        if i in (1, 2):
            message["In-Reply-To"] = history[-1]
            message["References"] = " ".join(history)
        history.append(f"<{mid}>")
        prefix = "Re: " if title.startswith("Re: ") else ""
        subject = f"{prefix}[Plunder-{day}] {title.removeprefix(prefix)}"
        message["Subject"] = subject
        marker = f"tidepool{day}case{i}"
        message.set_content(f"{text}\n\n{marker}")
        if i == 4:
            message.add_alternative(f"<p>{text}</p><code>{marker}</code>", subtype="html")
        if i == 5:
            message.add_attachment(CSV, maintype="application", subtype="octet-stream", filename="supplies.csv")
        result.append(dict(id=mid, raw=message.as_bytes().decode("utf8"), seen=seen,
                           starred=starred, marker=marker, subject=subject, text=text))
    return result


def runtime(name):
    return Path(subprocess.check_output([RUNNER, name, "path"], text=True).strip())


def seed(items, config, *, archive=False):
    name = "stalwart-imap"
    if config["host"] != "localhost" or config["port"] != 993:
        sys.exit("Seeding requires the localhost:993 IMAP profile.")
    subprocess.run([RUNNER, name, "status"], check=True)
    subprocess.run([ROOT / "scripts/check-stalwart.py"], check=True)
    directory = runtime(name)
    with (directory / "seed.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        subprocess.run(["cargo", "run", "--quiet", "--locked", "-p", "plunder-live",
                        "--example", "seed_stalwart", *(["--", "--archive"] if archive else [])], cwd=ROOT, check=True,
                       env=dict(os.environ, PLUNDER_RUNTIME_DIR=str(directory)),
                       input=json.dumps([config["user"], items]).encode())


def require(condition, message):
    if not condition:
        sys.exit(message)


def verify(name, config, day, items):
    subprocess.run([RUNNER, name, "test"], check=True)
    env = dict(os.environ, PLUNDER_RUNTIME_DIR=str(runtime(name)))
    env.pop("PLUNDER_JMAP_CA_FILE", None)
    if name == "stalwart-jmap" and config.get("mkcert"):
        ca = subprocess.check_output(["mkcert", "-CAROOT"], text=True).strip()
        env["PLUNDER_JMAP_CA_FILE"] = str(Path(ca) / "rootCA.pem")

    def provider(action, *args, payload=None):
        result = subprocess.run([ROOT / "build/plunderd", "provider", action, name, *args],
                                env=env, input=json.dumps(payload).encode() if payload else b"",
                                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        require(result.returncode == 0, f"{name}: {action} failed.")
        return json.loads(result.stdout)

    def search(query):
        return provider("browse", payload=dict(folder="inbox", offset=0, query=query, unread=False))

    page = search(f"[Plunder-{day}]")
    require(page["total"] == len(items), f"{name}: expected {len(items)} seed rows, found {page['total']}.")
    subjects = {item["subject"] for item in items}
    remaining = {item["marker"]: item for item in items}
    for row in page["headers"]:
        require(not row["writable"] and row["subject"] in subjects,
                f"{name}: unexpected inbox result.")
        body = provider("desktop-read", payload=dict(id=row["id"], generation=row["generation"]))
        marker = body["text"].strip().rpartition("\n")[-1]
        item = remaining.pop(marker, None)
        require(item and item["text"] in body["text"] and row["subject"] == item["subject"],
                f"{name}: synthetic subject or body mismatch.")
        require(row["unread"] == (not item["seen"]) and row["starred"] == item["starred"],
                f"{name}: read or star flag mismatch.")
        if item["subject"].endswith("Station bulletin"):
            # The html flag describes an HTML-only message. Alternatives
            # are available as sanitized documents alongside the plain text.
            require(marker in (body["document"] or ""), f"{name}: missing HTML alternative.")
        if item["subject"].endswith("Supply inventory"):
            require([f["name"] for f in body["files"]] == ["supplies.csv"], f"{name}: missing CSV.")
            part = provider("attachment", row["id"], "1")
            require(part["base64url"] == base64.urlsafe_b64encode(CSV).decode().rstrip("="),
                    f"{name}: CSV content mismatch.")
        hits = search(marker)
        require(hits["total"] == 1 and hits["headers"][0]["id"] == row["id"],
                f"{name}: cached body search failed.")
    require(not remaining, f"{name}: incomplete seed set.")
    print(f"{name}: {len(items)} messages verified, including flags, HTML, CSV bytes and body search.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["preview", "apply", "verify", "archive"], nargs="?", default="preview")
    args = parser.parse_args()
    day = datetime.now(timezone.utc).strftime("%Y%m%d")
    items = fixtures(day)
    if args.action == "preview":
        for item in items:
            print(item["subject"])
        return
    profiles = json.loads((ROOT / ".live-profiles.json").read_text())
    if args.action == "archive":
        seed([], profiles["stalwart-imap"], archive=True)
        return
    if args.action == "apply":
        seed(items, profiles["stalwart-imap"])
    for name in ("stalwart-imap", "stalwart-jmap"):
        verify(name, profiles[name], day, items)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError):
        sys.exit("Stalwart check failed. Check the profiles, build, keyring and server.")
