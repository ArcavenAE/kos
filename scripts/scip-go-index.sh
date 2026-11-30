#!/usr/bin/env bash
# Write the three Go inputs of `kos facts ingest-scip` for one checkout:
# index.scip, index.log and golist.json, as docs/scip-ingest/indexing-recipe.md
# describes them.
#
# usage: scripts/scip-go-index.sh <checkout> <new output directory>
#
# SCIP_GO names the indexer binary; the default is `scip-go` on PATH. It must
# be v0.2.10 or later: an older one, or one whose `--version` output cannot be
# read, is refused. The output directory must be outside the checkout and hold
# no earlier index.
#
# scip-go runs three ways and index.scip is the three outputs concatenated,
# which protobuf reads as one index. One run alone misses implementers: it
# checks interfaces against the test build of their package, so a type in
# another package does not match a method that names one of that package's
# types. The runs per package and without tests load those packages as the
# implementer sees them.
set -euo pipefail

die() {
  echo "scip-go-index: $1" >&2
  exit 2
}

[[ $# -eq 2 ]] || die "usage: scip-go-index.sh <checkout> <new output directory>"
scip_go=${SCIP_GO:-scip-go}
command -v "$scip_go" >/dev/null || die "no indexer at \`$scip_go\` (set SCIP_GO)"

# Before v0.2.10 the runs per package add method references under a second
# spelling, and nothing later reports it. `scip-go --version` prints the bare
# version, for example 0.2.10.
version=$("$scip_go" --version </dev/null) ||
  die "cannot read the version of \`$scip_go\`: \`--version\` failed; v0.2.10 or later is needed"
pattern='^([0-9]+)\.([0-9]+)\.([0-9]+)$'
[[ $version =~ $pattern ]] ||
  die "cannot read the version of \`$scip_go\`: \`--version\` printed \"$version\"; v0.2.10 or later is needed"
major=$((10#${BASH_REMATCH[1]}))
minor=$((10#${BASH_REMATCH[2]}))
patch=$((10#${BASH_REMATCH[3]}))
((major > 0 || minor > 2 || (minor == 2 && patch >= 10))) ||
  die "\`$scip_go\` is v$version; v0.2.10 or later is needed"

checkout=$(cd "$1" && pwd -P)
mkdir -p "$2"
out=$(cd "$2" && pwd -P)
case "$out/" in
"$checkout/"*) die "the output directory must be outside the checkout" ;;
esac
passes="$out/passes"
[[ ! -e "$out/index.scip" && ! -e "$passes" ]] ||
  die "$out already holds an index or its passes; use a new directory"

# A build cache inside the checkout puts generated test mains in the index.
export GOCACHE="$out/gocache"
cd "$checkout"

mkdir -p "$passes/package"
go list ./... >"$passes/packages.txt" 2>"$passes/packages.err" ||
  die "go list failed, see $passes/packages.err"

status=0
: >"$out/index.log"
# run_pass <output> <scip-go index arguments>...: keep the first failure.
run_pass() {
  local output=$1 rc=0
  shift
  "$scip_go" index --output "$output" "$@" >>"$out/index.log" 2>&1 </dev/null ||
    rc=$?
  if [[ $rc -ne 0 && $status -eq 0 ]]; then
    status=$rc
    echo "scip-go-index: scip-go index $* exited $rc" >>"$out/index.log"
  fi
}

# 1. Every package with its tests: every definition and reference.
run_pass "$passes/all.scip" ./...
# 2. No test builds: implementers outside test files, whether or not their
#    package imports the interface's package.
run_pass "$passes/notests.scip" --skip-tests ./...
# 3. One package at a time, so its dependencies load without their tests:
#    implementers in its test files.
count=0
while IFS= read -r package; do
  count=$((count + 1))
  run_pass "$passes/package/$count.scip" "$package"
done <"$passes/packages.txt"

# The ingest reads the indexer's exit status from the log's last line.
echo "exit: $status" >>"$out/index.log"
[[ $status -eq 0 ]] || die "scip-go failed, see $out/index.log"
cat "$passes/all.scip" "$passes/notests.scip" "$passes/package"/*.scip \
  >"$out/index.scip"

status=0
go list -json ./... >"$out/golist.json" 2>"$out/golist.err" || status=$?
echo "exit: $status" >>"$out/golist.json"
[[ $status -eq 0 ]] || die "go list failed, see $out/golist.err"
