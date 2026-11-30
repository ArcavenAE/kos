#!/bin/bash
# Build a fact store per repository for the code graph trial (the graph arm's input).
# Set KG to a scratch folder you own and SRC_ROOT to the folder that holds the
# checkouts to index. Needs git, go, scip-go, rust-analyzer and a kos build with
# `kos facts ingest-scip`. The recipe behind it is docs/scip-ingest/indexing-recipe.md.
# One further private repository was indexed with the same loop for the trial; it is
# not part of this kit and its lines are removed here.
set -uo pipefail
: "${KG:?set KG to a scratch folder}"; : "${SRC_ROOT:?set SRC_ROOT to the folder holding the checkouts}"
S="$KG"; O="$SRC_ROOT"
mkdir -p "$S/gocache2"
for r in ThreeDoors director sideshow; do
  d=$S/r-$r; mkdir -p "$d"; [[ -d $d/src ]] || git clone -q "$O/$r" "$d/src"
  cd "$d/src"; c=$(git rev-parse HEAD); t=$SECONDS
  GOCACHE=$S/gocache2 scip-go index --output "$d/index.scip" > "$d/index.log" 2>&1; echo "exit: $?" >> "$d/index.log"
  GOCACHE=$S/gocache2 go list -json ./... > "$d/golist.json" 2> "$d/golist.err"; echo "exit: $?" >> "$d/golist.json"
  kos facts ingest-scip --db "$d/facts.db" --at 1 --repo "$r" --commit "$c" --index "$d/index.scip" --log "$d/index.log" --checkout "$d/src" --golist "$d/golist.json" > "$d/ingest.out" 2>&1
  echo "GO $r $c secs=$((SECONDS-t)) rc=$? $(head -1 "$d/ingest.out" | cut -c1-120)"
done
for r in kos; do
  d=$S/r-$r; mkdir -p "$d"; [[ -d $d/src ]] || git clone -q "$O/$r" "$d/src"
  cd "$d/src"; c=$(git rev-parse HEAD); t=$SECONDS
  CARGO_TARGET_DIR=$d/target rust-analyzer scip . --output "$d/index.scip" > "$d/index.log" 2>&1; echo "exit: $?" >> "$d/index.log"
  kos facts ingest-scip --db "$d/facts.db" --at 1 --repo "$r" --commit "$c" --index "$d/index.scip" --log "$d/index.log" --checkout "$d/src" > "$d/ingest.out" 2>&1
  echo "RUST $r $c secs=$((SECONDS-t)) rc=$? $(head -1 "$d/ingest.out" | cut -c1-120)"
done
echo DONE
