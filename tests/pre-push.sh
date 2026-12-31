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
mkdir -p bin .githooks docs apps/site tests "$work/tools"
export PATH="$work/tools:$PATH"
cat >"$work/tools/npm" <<'NPM'
#!/bin/bash
echo "$*" >>"$RUNS.npm"
[[ -z ${FAIL_NPM:-} ]] || exit 1
NPM
chmod +x "$work/tools/npm"
echo 'echo hooks >>"$RUNS.hooks"' >tests/pre-push.sh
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
git restore code
echo page >apps/site/page.tsx; commit site
FAIL_NPM=1 rejects other
runs 6 "a failed site check stops the push without running the client"
[[ $(cat "$RUNS.npm") == "run typecheck --workspace @plunder/site" ]]
: >"$RUNS.npm"
push other
[[ $(cat "$RUNS.npm") == $'run typecheck --workspace @plunder/site\ntest --workspace @plunder/site' ]]
runs 6 "site-only pushes run site checks"

: >"$RUNS.npm"
echo lock >package-lock.json; echo manifest >package.json; echo ignored >.gitignore
echo new >>apps/site/page.tsx; commit workspaces
echo '# update' >>.githooks/pre-push; commit hook
push other
[[ $(cat "$RUNS.npm") == $'run typecheck\ntest' ]]
[[ $(cat "$RUNS.hooks") == hooks ]]
runs 6 "shared npm and hook changes run both focused suites"

echo update >>bin/setup-hooks; commit setup; push other
[[ $(wc -l <"$RUNS.hooks") -eq 2 ]]
runs 6 "hook-only changes run the hook tests"

mkdir -p apps/desktop
echo native >apps/desktop/file; commit native
echo more >>apps/site/page.tsx; commit mixed; push other
runs 7 "a site commit cannot hide native changes earlier in the push"

git mv apps/desktop/file apps/site/moved; commit moved; push other
runs 8 "moving a native file into the site still checks the client"

mkdir -p design; echo data >design/tokens.json; commit shared; push other
runs 9 "desktop design inputs still require full checks"
echo "pre-push hook: ok"
