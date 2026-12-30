#!/bin/bash
# Run from the repository root after bin/build on macOS. Exercise actual bundle
# sealing but replace the private signing identity with an ad hoc test signature.
set -euo pipefail
root=$PWD
dir=$(mktemp -d "$root/build/sign-test.XXXXXXXX")
trap 'rm -rf "$dir"' EXIT
cd "$dir"
mkdir build
cp -R "$root/build/plunder-desktop.app" build/
cat > codesign <<'SH'
#!/bin/bash
set -euo pipefail
if [[ $2 == --timestamp=none ]]; then
    echo sign >> signatures
    exec /usr/bin/codesign --force --identifier "$4" --sign - "$7"
elif [[ $3 == -R* ]]; then
    exec /usr/bin/codesign --verify --strict -R='identifier "com.iwonderdesigns.plunder.server"' "$4"
fi
exec /usr/bin/codesign "$@"
SH
chmod +x codesign
export PATH="$dir:$PATH"
check_build() {
    cp "$root/build/$1" build/plunderd
    "$root/bin/sign-mac-development"
    cmp build/plunderd build/plunder-desktop.app/Contents/MacOS/plunderd
    test "$(wc -l < build/signatures)" -eq "$2"
}
export PLUNDER_CODESIGN_IDENTITY=0000000000000000000000000000000000000000
check_build plunderd 1
check_build plunderd 1
check_build plunder 2
export PLUNDER_CODESIGN_IDENTITY=1111111111111111111111111111111111111111
check_build plunder 3
