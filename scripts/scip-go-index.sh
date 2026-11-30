#!/usr/bin/env bash
# Write the three Go inputs of `kos facts ingest-scip` for one checkout:
# index.scip, index.log and golist.json, as docs/scip-ingest/indexing-recipe.md
# describes them.
#
# usage: scripts/scip-go-index.sh <checkout> <new output directory>
#
# SCIP_GO names the indexer binary; the default is `scip-go` on PATH. The
# output directory must be outside the checkout and hold no earlier index.
set -euo pipefail

die() {
  echo "scip-go-index: $1" >&2
  exit 2
}

[[ $# -eq 2 ]] || die "usage: scip-go-index.sh <checkout> <new output directory>"
scip_go=${SCIP_GO:-scip-go}
command -v "$scip_go" >/dev/null || die "no indexer at \`$scip_go\` (set SCIP_GO)"
checkout=$(cd "$1" && pwd -P)
mkdir -p "$2"
out=$(cd "$2" && pwd -P)
case "$out/" in
"$checkout/"*) die "the output directory must be outside the checkout" ;;
esac
[[ ! -e "$out/index.scip" ]] || die "$out already holds an index; use a new directory"

# A build cache inside the checkout puts generated test mains in the index.
export GOCACHE="$out/gocache"
cd "$checkout"

status=0
"$scip_go" index --output "$out/index.scip" >"$out/index.log" 2>&1 </dev/null ||
  status=$?
# The ingest reads the indexer's exit status from the log's last line.
echo "exit: $status" >>"$out/index.log"
[[ $status -eq 0 ]] || die "scip-go failed, see $out/index.log"

status=0
go list -json ./... >"$out/golist.json" 2>"$out/golist.err" || status=$?
echo "exit: $status" >>"$out/golist.json"
[[ $status -eq 0 ]] || die "go list failed, see $out/golist.err"
