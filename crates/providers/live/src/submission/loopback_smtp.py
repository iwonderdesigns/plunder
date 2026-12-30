"""One synthetic SMTP session on loopback, invoked by smtp_tests.rs."""
import email.policy
import socket
import ssl
import subprocess
import sys
from email.parser import BytesParser
from pathlib import Path

mode = sys.argv[1]
Path("tls.cnf").write_text("""[req]
distinguished_name = dn
prompt = no
x509_extensions = ext
[dn]
CN = localhost
[ext]
subjectAltName = DNS:localhost
extendedKeyUsage = serverAuth
basicConstraints = critical,CA:TRUE
""")
subprocess.run([
    "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
    "-config", "tls.cnf",
    "-keyout", "key.pem", "-out", "cert.pem",
], check=True, stderr=subprocess.DEVNULL)
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain("cert.pem", "key.pem")


def exchange(stream):
    def reply(line):
        stream.write(line.encode("ascii") + b"\r\n")

    def command():
        line = stream.readline(4096)
        assert line.endswith(b"\r\n")
        return line[:-2].decode("ascii")

    reply("220 localhost ready")
    assert command().startswith("EHLO ")
    reply("250-localhost\r\n250-8BITMIME\r\n250 AUTH PLAIN")
    assert command().startswith("AUTH PLAIN ")
    if mode == "auth":
        reply("535 Authentication unsuccessful")
        return
    reply("235 Authenticated")
    assert command().startswith("MAIL FROM:<lab@example.invalid>")
    reply("250 Sender accepted")
    recipients = set()
    for _ in range(3):
        rcpt = command()
        assert rcpt.startswith("RCPT TO:<")
        recipients.add(rcpt)
        if mode == "rcpt" and len(recipients) == 3:
            reply("550 Recipient rejected")
            assert command() == "QUIT"
            reply("221 Bye")
            return
        reply("250 Recipient accepted")
    assert recipients == {f"RCPT TO:<{name}@example.invalid>" for name in ("to", "cc", "blind")}
    assert command() == "DATA"
    reply("354 Send message")
    raw = bytearray()
    while True:
        line = stream.readline(4096)
        assert line.endswith(b"\r\n")
        if line == b".\r\n":
            break
        raw += line[1:] if line.startswith(b"..") else line
        assert len(raw) < 65536
    msg = BytesParser(policy=email.policy.default).parsebytes(raw)
    assert not msg.defects
    assert str(msg["Subject"]) == "Résumé"
    assert msg["To"].addresses[0].addr_spec == "to@example.invalid"
    assert msg["Cc"].addresses[0].addr_spec == "cc@example.invalid"
    assert "Bcc" not in msg and b"blind@example.invalid" not in raw
    assert msg["Message-ID"] == sys.argv[2]
    assert msg.get_body().get_content().replace("\r\n", "\n").rstrip() == "Hello, 世界\n.\n..Still here"
    attachment, = msg.iter_attachments()
    assert attachment.get_filename() == "sample.bin"
    assert attachment.get_payload(decode=True) == bytes(range(256))
    if mode == "lost":
        return
    reply("451 Try later" if mode == "data" else "250 Accepted")
    assert command() == "QUIT"
    reply("221 Bye")


with socket.socket() as listener:
    listener.bind(("127.0.0.1", 0))
    listener.listen(1)
    listener.settimeout(10)
    print(listener.getsockname()[1], flush=True)
    client, _ = listener.accept()
    client.settimeout(10)
    with tls.wrap_socket(client, server_side=True) as conn:
        with conn.makefile("rwb", buffering=0) as stream:
            exchange(stream)
