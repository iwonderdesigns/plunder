"""Exercise connected sends on a disposable, loopback-only Stalwart 0.15.5."""
import argparse
import base64
import http.client
from email.parser import BytesHeaderParser
import imaplib
import json
import os
import ssl
from contextlib import contextmanager
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time


def ports():
    sockets = [socket.socket() for _ in range(3)]
    try:
        for sock in sockets:
            sock.bind(("127.0.0.1", 0))
        return [sock.getsockname()[1] for sock in sockets]
    finally:
        for sock in sockets:
            sock.close()


def certificate(root):
    for name, subject in [("ca", "Plunder Test CA"), ("server", "localhost")]:
        subprocess.run([
            "openssl", "req", "-new", "-nodes", "-newkey", "rsa:2048",
            "-subj", f"/CN={subject}", "-keyout", f"{name}.key",
            *(["-x509", "-days", "1", "-out", "ca.pem"] if name == "ca"
              else ["-out", "server.csr"]),
        ], cwd=root, check=True, stderr=subprocess.DEVNULL)
    (root / "extensions").write_text(
        "subjectAltName=DNS:localhost,IP:127.0.0.1\nextendedKeyUsage=serverAuth\n"
    )
    subprocess.run([
        "openssl", "x509", "-req", "-in", "server.csr", "-days", "1",
        "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial",
        "-extfile", "extensions", "-out", "server.pem",
    ], cwd=root, check=True)


@contextmanager
def server(binary, root):
    version = subprocess.check_output([binary, "--version"], text=True)
    if version.strip().split()[-1] not in ("0.15.5", "v0.15.5"):
        raise ValueError("Use Stalwart 0.15.5 with this configuration")
    certificate(root)
    http, imap, smtp = ports()
    admin = secrets.token_hex(24)
    config = root / "config.toml"
    config.write_text(f"""
server.hostname = "localhost"
spam-filter.pyzor.enable = false
server.listener.https.protocol = "http"
server.listener.https.bind = ["127.0.0.1:{http}"]
server.listener.https.tls.implicit = true
server.listener.imaptls.protocol = "imap"
server.listener.imaptls.bind = ["127.0.0.1:{imap}"]
server.listener.imaptls.tls.implicit = true
server.listener.submissions.protocol = "smtp"
server.listener.submissions.bind = ["127.0.0.1:{smtp}"]
server.listener.submissions.tls.implicit = true
certificate.local.cert = "%{{file:{root}/server.pem}}%"
certificate.local.private-key = "%{{file:{root}/server.key}}%"
certificate.local.default = true
storage.data = "rocksdb"
storage.fts = "rocksdb"
storage.blob = "rocksdb"
storage.lookup = "rocksdb"
storage.directory = "internal"
storage.search-index.email.fields = ["email-from", "email-to", "email-cc", "email-bcc", "email-subject", "email-body", "email-attachment", "email-received-at", "email-sent-at", "email-size", "email-has-attachment", "email-headers"]
store.rocksdb.type = "rocksdb"
store.rocksdb.path = "{root}/data"
directory.internal.type = "internal"
directory.internal.store = "rocksdb"
authentication.fallback-admin.user = "admin"
authentication.fallback-admin.secret = "{admin}"
""")
    # Keep inherited provider credentials out of the disposable server.
    with subprocess.Popen([binary, "-c", config], cwd=root,
                          env={"HOME": str(root), "PATH": os.defpath}) as process:
        try:
            for _ in range(100):
                if process.poll() is not None:
                    raise RuntimeError("Stalwart exited during startup")
                try:
                    with socket.create_connection(("127.0.0.1", http), timeout=1):
                        break
                except OSError:
                    time.sleep(0.1)
            else:
                raise TimeoutError("Stalwart did not start")
            yield http, imap, smtp, admin
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()


# Stalwart requires a recognized public suffix to create JMAP identities.
# Host the entire reserved domain locally before attempting any dispatch.
DOMAIN = "example.org"
SENDER = f"sender@{DOMAIN}"
RECIPIENT = f"recipient@{DOMAIN}"


def provision(port, admin, tls, password):
    token = base64.b64encode(f"admin:{admin}".encode()).decode()
    for principal in [
        {"type": "domain", "name": DOMAIN},
        *({"type": "individual", "name": email, "emails": [email],
           "roles": ["user"], "secrets": [password]} for email in (SENDER, RECIPIENT)),
    ]:
        conn = http.client.HTTPSConnection("127.0.0.1", port, context=tls, timeout=10)
        try:
            conn.request("POST", "/api/principal", json.dumps(principal), {
                "Authorization": f"Basic {token}", "Content-Type": "application/json",
            })
            response = conn.getresponse()
            if response.status != 200 or "data" not in json.load(response):
                raise RuntimeError(f"Could not provision test {principal['type']}")
        finally:
            conn.close()


def inbox(port, tls, password):
    with imaplib.IMAP4_SSL("127.0.0.1", port, ssl_context=tls, timeout=10) as client:
        client.login(RECIPIENT, password)
        status, counts = client.select("INBOX", readonly=True)
        if status != "OK":
            raise RuntimeError("Cannot inspect test INBOX")
        messages = []
        for seq in range(1, int(counts[0]) + 1):
            status, data = client.fetch(str(seq), "(BODY.PEEK[HEADER.FIELDS (MESSAGE-ID SUBJECT)])")
            if status != "OK":
                raise RuntimeError("Cannot fetch delivery evidence")
            headers = BytesHeaderParser().parsebytes(data[0][1])
            messages.append([headers["Message-ID"], headers["Subject"]])
        return sorted(messages)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stalwart", type=Path)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--benchmark-pool", action="store_true", help="compare fresh and pooled mailbox sessions without sending mail")
    modes.add_argument("--archive-only", action="store_true", help="test IMAP moves without sending mail")
    args = parser.parse_args()
    guard = Path("build/plunderd").resolve()
    if not (args.archive_only or args.benchmark_pool) and not os.access(guard, os.X_OK):
        parser.error("Build build/plunderd from the repository root first")
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        with server(args.stalwart.resolve(), root) as (http, imap, smtp, admin):
            tls = ssl.create_default_context(cafile=str(root / "ca.pem"))
            password = secrets.token_hex(24)
            provision(http, admin, tls, password)
            if inbox(imap, tls, password):
                raise RuntimeError("Expected a fresh test mailbox")
            ca = str(root / "ca.pem")
            env = dict(os.environ, PLUNDER_LAB_RESULTS=str(root),
                       SSL_CERT_FILE=ca, PLUNDER_JMAP_CA_FILE=ca,
                       PLUNDER_TEST_GUARD_BIN=str(guard),
                       PLUNDER_LAB_HTTP=str(http), PLUNDER_LAB_IMAP=str(imap),
                       PLUNDER_LAB_SMTP=str(smtp), PLUNDER_LAB_PASSWORD=password)
            if args.benchmark_pool:
                subprocess.run(["cargo", "test", "--locked", "-p", "plunder-live", "--lib",
                                "archive_test::benchmark_pool", "--", "--ignored", "--nocapture"],
                               env=env, check=True, timeout=300)
                return
            if args.archive_only:
                subprocess.run(["cargo", "test", "--locked", "-p", "plunder-live",
                                "archive_test::controlled_archive", "--", "--ignored"],
                               env=env, check=True, timeout=300)
                return
            subprocess.run(["cargo", "test", "--locked", "-p", "plunder-live",
                            "submission::delivery::controlled", "--", "--ignored"],
                           env=env, check=True, timeout=300)
            expected = [json.loads((root / f"{name}-{case}.json").read_text())
                        for name in ("smtp", "jmap") for case in ("direct", "interrupted")]
            for _ in range(40):
                observed = inbox(imap, tls, password)
                if len(observed) >= len(expected):
                    break
                time.sleep(0.25)
            if len({mid for mid, _ in expected}) != 4 or observed != sorted(expected):
                raise RuntimeError("Missing, unexpected or duplicate delivery")
    print("Verified four distinct deliveries and both restart recovery paths.")


if __name__ == "__main__":
    main()
