#!/usr/bin/env python3
"""Check the local Stalwart certificate and protocols without credentials."""
import http.client
import imaplib
from pathlib import Path
import ssl
import subprocess
import sys


def check_leaf(sock, expected):
    if sock.getpeercert(binary_form=True) != expected:
        raise ValueError("Unexpected certificate. Check the saved pair and reload TLS.")


def imap(context, expected):
    with imaplib.IMAP4_SSL("localhost", 993, ssl_context=context, timeout=5) as client:
        check_leaf(client.sock, expected)
        if client.capability()[0] != "OK":
            raise ValueError("CAPABILITY failed")
        print("IMAP 993: certificate matched and CAPABILITY succeeded.")


def request(context, expected, path):
    client = http.client.HTTPSConnection("localhost", 443, context=context, timeout=5)
    try:
        client.connect()
        check_leaf(client.sock, expected)
        client.request("GET", path)
        response = client.getresponse()
        return response.status, response.getheader("Location")
    finally:
        client.close()


def jmap(context, expected):
    status, location = request(context, expected, "/.well-known/jmap")
    if status in (301, 302, 303, 307, 308):
        if location not in ("/jmap/session", "https://localhost/jmap/session"):
            raise ValueError("Unexpected discovery redirect. Check the public URL.")
        print(f"JMAP discovery: HTTP {status} to /jmap/session.")
        status, _ = request(context, expected, "/jmap/session")
    if status not in (200, 401):
        raise ValueError(f"Unexpected HTTP {status} from JMAP endpoint")
    print(f"HTTPS 443: certificate matched and JMAP endpoint returned HTTP {status}.")


def main():
    try:
        ca = subprocess.check_output(["mkcert", "-CAROOT"], text=True).strip()
        context = ssl.create_default_context(cafile=str(Path(ca) / "rootCA.pem"))
        cert = Path.home() / ".plunder/certs/stalwart.pem"
        expected = ssl.PEM_cert_to_DER_cert(cert.read_text())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Check mkcert and run scripts/setup-stalwart-tls.sh first. {error}")

    failed = False
    for probe in (imap, jmap):
        try:
            probe(context, expected)
        except (OSError, ValueError, imaplib.IMAP4.error, http.client.HTTPException) as error:
            failed = True
            print(f"{probe.__name__.upper()} check failed: {error}", file=sys.stderr)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
