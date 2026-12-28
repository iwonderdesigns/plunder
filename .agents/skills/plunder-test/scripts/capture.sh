#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/../../../.."
bin/build
app="$PWD/build/plunder-desktop"
if [[ $(uname -s) == Darwin ]]; then
    app="$PWD/build/plunder-desktop.app/Contents/MacOS/plunder-desktop"
fi
# Use the offscreen platform without loading the user’s desktop theme plugin.
unset QT_QPA_PLATFORMTHEME
output=$(mktemp -d "$PWD/build/plunder-previews.XXXXXXXX")
profile=$(mktemp -d)
trap 'rm -rf -- "$profile"' EXIT

HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data" \
XDG_CACHE_HOME="$profile/cache" XDG_STATE_HOME="$profile/state" \
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1 \
node .agents/skills/plunder-test/scripts/compare.mjs "$app" "$output" "$@"
