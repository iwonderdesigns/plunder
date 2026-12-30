"""Exercise connected sends on a disposable, loopback-only Stalwart 0.15.5."""
import argparse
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
store.rocksdb.type = "rocksdb"
store.rocksdb.path = "{root}/data"
directory.internal.type = "internal"
directory.internal.store = "rocksdb"
authentication.fallback-admin.user = "admin"
authentication.fallback-admin.secret = "{admin}"
""")
    with subprocess.Popen([binary, "-c", config], cwd=root) as process:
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stalwart", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        with server(args.stalwart.resolve(), root) as (http, imap, smtp, admin):
            print("Disposable server ready")


if __name__ == "__main__":
    main()
