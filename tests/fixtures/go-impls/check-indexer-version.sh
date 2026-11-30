#!/usr/bin/env bash
# Check which indexer versions scripts/scip-go-index.sh accepts. A stand-in
# indexer prints the version under test and writes empty index files, so this
# needs go but not scip-go. cargo test does not run it.
#
# usage: tests/fixtures/go-impls/check-indexer-version.sh
#
# Exit 0: every version is refused or accepted as expected.
# Exit 1: at least one was not (an assertion).
# Exit 2: the check could not run (a setup failure, not an assertion).
set -euo pipefail

fixture=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$fixture/../../.." && pwd)
command -v go >/dev/null || {
  echo "SETUP FAILED: no go on PATH"
  exit 2
}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/go-impls-version.XXXXXX")
trap 'echo "output kept in $tmp"' EXIT

fake="$tmp/scip-go"
cat >"$fake" <<'FAKE'
#!/usr/bin/env bash
if [[ ${1:-} == --version ]]; then
  printf '%s\n' "$FAKE_VERSION"
  exit "${FAKE_VERSION_STATUS:-0}"
fi
while [[ $# -gt 0 ]]; do
  if [[ $1 == --output ]]; then : >"$2"; fi
  shift
done
FAKE
chmod +x "$fake"

failures=0
case_number=0

fail() {
  echo "FAIL $1"
  failures=$((failures + 1))
}

# run_script <version output> <--version exit status>: sets $out and $status.
run_script() {
  case_number=$((case_number + 1))
  out="$tmp/case-$case_number"
  status=0
  FAKE_VERSION=$1 FAKE_VERSION_STATUS=$2 SCIP_GO="$fake" \
    "$repo/scripts/scip-go-index.sh" "$fixture" "$out" \
    >"$out.stdout" 2>"$out.stderr" || status=$?
}

# refused <label> <version output> <--version exit status>
refused() {
  run_script "$2" "$3"
  if [[ $status -ne 2 ]]; then
    fail "$1: not refused (exit $status, expected 2)"
    return 0
  fi
  grep -q -F "v0.2.10 or later" "$out.stderr" ||
    fail "$1: the refusal does not say v0.2.10 or later is needed"
  [[ ! -e "$out" ]] || fail "$1: the refused run created the output directory"
}

# accepted <version output>
accepted() {
  run_script "$1" 0
  if [[ $status -ne 0 ]]; then
    fail "version $1: not accepted (exit $status): $(cat "$out.stderr")"
    return 0
  fi
  [[ -e "$out/index.scip" ]] || fail "version $1: accepted but wrote no index"
}

refused "version 0.2.7" 0.2.7 0
refused "version 0.2.9" 0.2.9 0
refused "version 0.1.26" 0.1.26 0
refused "unreadable version 'dev'" dev 0
refused "empty version output" "" 0
refused "unreadable version '0.2.10-rc.1'" 0.2.10-rc.1 0
refused "two lines of version output" $'0.2.10\nwarning' 0
refused "failing --version" 0.2.10 1

accepted 0.2.10
accepted 0.2.11
accepted 0.10.0
accepted 1.0.0

if [[ $failures -ne 0 ]]; then
  echo "FAILED: $failures assertion(s)"
  exit 1
fi
echo "PASSED: $case_number cases"
