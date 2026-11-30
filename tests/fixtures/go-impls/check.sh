#!/usr/bin/env bash
# Index this fixture with scripts/scip-go-index.sh, load it with kos and check
# what `kos facts impls` returns. Needs go, git and scip-go, so cargo test does
# not run it.
#
# usage: KOS=<kos binary> [SCIP_GO=<scip-go binary>] tests/fixtures/go-impls/check.sh
#
# Exit 0: every expected implementer is returned and nothing else.
# Exit 1: kos returned a different set (an assertion).
# Exit 2: the index or the load did not run (a setup failure, not an assertion).
set -euo pipefail

fixture=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$fixture/../../.." && pwd)
kos=${KOS:?set KOS to the kos binary to test}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/go-impls.XXXXXX")
trap 'echo "output kept in $tmp"' EXIT

setup_failed() {
  echo "SETUP FAILED: $1"
  exit 2
}

"$repo/scripts/scip-go-index.sh" "$fixture" "$tmp/out" ||
  setup_failed "indexing did not succeed, see $tmp/out"
"$kos" facts ingest-scip --db "$tmp/facts.db" --at 1 --repo go-impls \
  --commit "$(git -C "$fixture" rev-parse HEAD)" \
  --index "$tmp/out/index.scip" --log "$tmp/out/index.log" \
  --checkout "$fixture" --golist "$tmp/out/golist.json" ||
  setup_failed "kos did not load the index"

failures=0

# impls_of <package> <interface>: the implementers kos returns, as
# "<package>.<Type>", sorted.
impls_of() {
  # The backticks are part of the symbol, not command substitution.
  # shellcheck disable=SC2016
  "$kos" facts impls --db "$tmp/facts.db" --limit 0 "\`example.com/impls/$1\`/$2#" \
    2>"$tmp/impls.err" |
    sed -E 's|.*`example\.com/impls/([^`]*)`/([^#]*)#$|\1.\2|' |
    LC_ALL=C sort
}

# expect <package> <interface> <expected implementer>...
expect() {
  local pkg=$1 iface=$2 got want name
  shift 2
  got=$(impls_of "$pkg" "$iface") ||
    setup_failed "kos facts impls $pkg.$iface: $(cat "$tmp/impls.err")"
  want=$(printf '%s\n' "$@" | LC_ALL=C sort)
  for name in $want; do
    if ! grep -q -x -F "$name" <<<"$got"; then
      echo "FAIL impls $pkg.$iface: missing implementer $name"
      failures=$((failures + 1))
    fi
  done
  for name in $got; do
    if ! grep -q -x -F "$name" <<<"$want"; then
      echo "FAIL impls $pkg.$iface: unexpected implementer $name"
      failures=$((failures + 1))
    fi
  done
}

# In the interface's own package.
runner=(iface.Base)
# In a second package: declared outside and inside a test file.
runner+=(use.Plain use.Direct)
# In a second package, through an embedded struct and an embedded interface.
runner+=(use.Embedded use.Wrapped)
expect iface Runner "${runner[@]}"

# In a package that does not import the interface's package.
expect want Getter store.Store

known=$(impls_of want Getter) || setup_failed "kos facts impls want.Getter"
if grep -q -x -F store.fakeStore <<<"$known"; then
  echo "NOTE: store.fakeStore is now returned; the documented gap has closed"
else
  echo "NOTE: store.fakeStore is not returned (the documented gap)"
fi

if [[ $failures -ne 0 ]]; then
  echo "FAILED: $failures assertion(s)"
  exit 1
fi
echo "PASSED"
