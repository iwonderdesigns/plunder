#!/bin/sh
# Generate a local server identity only. Installing a trust root is a separate step.
set -eu
umask 077

if [ "$#" -gt 1 ]; then
    echo "Usage: $0 [additional-dns-name]" >&2
    exit 2
fi
case "${1-localhost}" in
    ''|-*|*[!A-Za-z0-9.-]*) echo "Expected a DNS name without scheme or port." >&2; exit 2 ;;
esac
command -v mkcert >/dev/null || { echo "Install mkcert first." >&2; exit 1; }
ca="$(mkcert -CAROOT)/rootCA.pem"
if [ ! -f "$ca" ]; then
    echo "Review docs/local-stalwart.md and run mkcert -install first." >&2
    exit 1
fi

dir="$HOME/.plunder/certs"
cert="$dir/stalwart.pem"
key="$dir/stalwart-key.pem"
mkdir -p "$dir"
if [ -L "$cert" ] || [ -L "$key" ]; then
    echo "Refusing symlinked certificate files." >&2
    exit 1
elif [ -f "$cert" ] && [ -f "$key" ]; then
    echo "Using existing pair. No new DNS names were added."
elif [ -e "$cert" ] || [ -e "$key" ]; then
    echo "Incomplete certificate pair in $dir. Restore the missing file before continuing." >&2
    exit 1
else
    tmp=$(mktemp -d "$dir/.generate.XXXXXXXX")
    trap 'rm -f "$tmp/cert" "$tmp/key"; rmdir "$tmp"' EXIT
    mkcert -cert-file "$tmp/cert" -key-file "$tmp/key" localhost 127.0.0.1 ::1 "$@"
    # Hard links fail if a concurrent invocation has already created the pair.
    ln "$tmp/key" "$key"
    ln "$tmp/cert" "$cert"
fi
for name in localhost "$@"; do
    if ! openssl verify -CAfile "$ca" -verify_hostname "$name" "$cert"; then
        echo "Check the saved certificate covers $name and the advertised JMAP apiUrl." >&2
        echo "Preserve the existing pair before generating a replacement." >&2
        exit 1
    fi
done
python3 - "$cert" "$key" <<'PYTHON'
import ssl
import sys

try:
    ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER).load_cert_chain(
        sys.argv[1], sys.argv[2], password=b""
    )
except (OSError, ValueError):
    sys.exit("Check that the certificate and unencrypted private key form a valid pair.")
PYTHON
echo "In Stalwart Settings > TLS > Certificates, load:"
echo "  Certificate: $cert"
echo "  Private key: $key"
echo "Save, then run scripts/start-stalwart.sh --reload-tls"
