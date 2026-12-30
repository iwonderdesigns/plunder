#!/bin/sh
# Start the native service installed by Stalwart's installer.
set -eu

case "$#:${1-}" in
    0:|1:--reload-tls) ;;
    *) echo "Usage: $0 [--reload-tls]" >&2; exit 2 ;;
esac

as_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    else
        sudo "$@"
    fi
}

case "$(uname -s)" in
    Darwin)
        reload_tls() { as_root launchctl kill SIGHUP system/stalwart; }
        plist=/Library/LaunchDaemons/stalwart.plist
        running() {
            launchctl print system/stalwart 2>/dev/null |
                grep -Eq '^[[:space:]]*state = running$'
        }
        if ! running; then
            if ! launchctl print system/stalwart >/dev/null 2>&1; then
                if [ ! -f "$plist" ]; then
                    echo "Missing $plist. Install Stalwart first." >&2
                    exit 1
                fi
                as_root launchctl bootstrap system "$plist"
            fi
            # Without -k, kickstart leaves an already running instance alone.
            as_root launchctl kickstart system/stalwart
        fi
        ;;
    Linux)
        reload_tls() { as_root systemctl reload stalwart.service; }
        running() {
            systemctl is-active --quiet stalwart.service
        }
        if ! running; then
            as_root systemctl start stalwart.service
        fi
        ;;
    *)
        echo "Requires macOS launchd or Linux systemd." >&2
        exit 1
        ;;
esac

for _ in 1 2 3 4 5 6 7 8 9 10; do
    if running; then
        echo "Stalwart service is running."
        if [ "${1-}" = --reload-tls ]; then
            reload_tls
            echo "TLS reload requested. Run scripts/check-stalwart.py to verify."
        else
            echo "Default setup URL: http://127.0.0.1:8080/admin"
        fi
        exit 0
    fi
    sleep 1
done
echo "Stalwart did not reach running state. Check the service logs." >&2
exit 1
