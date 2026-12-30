#!/bin/bash
# Exercise the pre-push hook against a local remote with a stand-in bin/check.
set -euo pipefail
hook=$(cd "$(dirname "$0")/.." && pwd)/.githooks/pre-push
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Test GIT_AUTHOR_EMAIL=test@example.invalid
export GIT_COMMITTER_NAME=Test GIT_COMMITTER_EMAIL=test@example.invalid
export RUNS="$work/runs" PLUNDER_CODESIGN_IDENTITY=unused

git init --quiet --bare "$work/remote"
git init --quiet -b main "$work/repo"
cd "$work/repo"
git remote add origin "$work/remote"
mkdir -p bin .githooks docs
cp "$hook" .githooks/pre-push
cat >bin/check <<'CHECK'
#!/bin/bash
[[ -z ${GIT_DIR:-}${PLUNDER_CODESIGN_IDENTITY:-} ]] || { echo "error: leaked environment"; exit 1; }
echo run >>"$RUNS"
[[ ! -e broken ]] || { echo "error: broken"; exit 1; }
CHECK
chmod +x bin/check .githooks/pre-push
git config core.hooksPath .githooks

commit() { git add -A && git commit --quiet -m "$1"; }
runs() { [[ $(cat "$RUNS" 2>/dev/null | wc -l) -eq $1 ]] || { echo "expected $1 check runs: $2" >&2; exit 1; }; }
push() { git push --quiet origin "$@" 2>"$work/out"; }
rejects() { if push "$@"; then echo "push should have failed" >&2; exit 1; fi; }

commit first && push main
runs 1 "new code is checked"

echo text >README.md; echo text >docs/a.md; commit docs && push main
runs 1 "documentation is not checked"

touch broken; commit broken; rejects main
grep -q "error: broken" "$work/out"
[[ $(git rev-parse origin/main) != $(git rev-parse HEAD) ]] || { echo "broken code was pushed" >&2; exit 1; }
runs 2 "broken code is checked"
rejects main
runs 3 "a failure is not remembered"

git rm --quiet broken; echo code >code; commit fixed
git remote set-url --push origin "$work/missing"; rejects main
git remote set-url --push origin "$work/remote"
push main
runs 4 "the same code is checked once"

git switch --quiet -c other; echo more >code; commit more; git switch --quiet main
rejects other
grep -q "check out the commit" "$work/out"
git switch --quiet other; push other; runs 5 "a new branch is checked"
push --delete other
runs 5 "deleting a branch is not checked"

echo 1 >code; commit dirty; echo 2 >code; push other
runs 6 "uncommitted changes are reported"
grep -q "uncommitted" "$work/out"
echo "pre-push hook: ok"
