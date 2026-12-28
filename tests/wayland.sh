#!/bin/bash
# Called inside the private session bus created by tests/installed.mjs.
set -euo pipefail
: "${OMARCHY_LOOK_SCREENSHOT:?Run PLUNDER_TEST_WAYLAND=1 bin/test -R installed}"
log="$OMARCHY_LOOK_SCREENSHOT.log"
gtk-launch plunder >"$log" 2>&1

# gtk-launch returns as soon as it hands the request to the desktop.
for ((i = 0; i < 120; i++)); do
    if [[ -s "$OMARCHY_LOOK_SCREENSHOT" ]]; then
        cat "$log"
        # Late registration can log both a success and a duplicate-ID error.
        if grep -Fq 'Failed to register with host portal' "$log" ||
            ! grep -Fq 'Successfully registered with host portal as "plunder"' "$log"; then
            echo "Expected successful Plunder portal registration without errors." >&2
            exit 1
        fi
        exit 0
    fi
    sleep 0.1
done
cat "$log" >&2
echo "Timed out waiting for the Wayland window capture." >&2
exit 1
