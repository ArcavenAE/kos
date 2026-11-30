# Indexing a repo for `kos facts ingest-scip`

`kos facts ingest-scip` reads an index file that an indexer already wrote. It
does not run an indexer. This page is the recipe for producing the three inputs
it takes: the index, the indexer's log, and a checkout of the repo at the
commit that was indexed.

## Go

Use `scripts/scip-go-index.sh`, with scip-go v0.2.10 or later:

```sh
scripts/scip-go-index.sh "$CHECKOUT" "$SCRATCH"
```

It takes a checkout whose root holds `go.mod` and a new directory outside it,
and writes `index.scip`, `index.log` and `golist.json` there. `SCIP_GO` names
the indexer binary when `scip-go` is not on PATH.

### Why scip-go runs more than once

One `scip-go index` run misses implementers. When a package has an in-package
`_test.go` file, scip-go keeps the test build of that package and checks
interfaces against it, while packages that import it were type-checked against
the plain build. A type in another package whose method signatures name a type
of that package then gets no implementation relationship, and
`kos facts impls` does not return it. The upstream change
[scip-go#312](https://github.com/scip-code/scip-go/pull/312) addresses the same
mismatch and was open when this recipe was written.

The script therefore runs scip-go three ways and concatenates the outputs,
which protobuf reads as one index and the ingest stores as one set of facts:

| run | what it adds |
|---|---|
| `index ./...` | every definition and reference |
| `index --skip-tests ./...` | implementers outside test files, whether or not their package imports the interface's package |
| `index <package>`, once for each package | implementers in that package's test files, of interfaces from packages it imports |

The type check stays Go's own; the extra runs only change which build of a
dependency it sees. The ingest's `filtered:` counts include every run, so the
local symbol counts are larger than one run's.

Use v0.2.10 or later. On one repo with v0.2.7, the per-package runs added
method references under a second spelling of the interface method's symbol;
with v0.2.10 they added none. The script reads `scip-go --version` and refuses,
with exit 2 and before writing anything, a version older than v0.2.10 or output
that is not a bare `<major>.<minor>.<patch>`, so a pre-release or development
build is refused too. `tests/fixtures/go-impls/check-indexer-version.sh` checks
those cases with a stand-in indexer; it needs go, and `cargo test` and CI do not
run it.

### What `kos facts impls` still does not return for Go

- A type in a `_test.go` file that implements an interface of a package its own
  package does not import, when the one-run check misses it.
- A type declared outside the module. scip-go lists those apart from the
  documents, and the ingest reads documents only.
- An interface that satisfies another interface. scip-go records the
  relationship for concrete types.
- A type declared inside a function. scip-go matches package-level types.
- Anything outside the module at the checkout root, since each run indexes that
  module.

Generic types and interfaces have not been checked either way.

`tests/fixtures/go-impls/check.sh` runs the script on a small module and checks
the implementers kos returns. It needs scip-go, so `cargo test` and CI do not
run it:

```sh
KOS=target/debug/kos SCIP_GO=scip-go tests/fixtures/go-impls/check.sh
```

### The build cache stays outside the clone

The script sets `GOCACHE` to a directory under its output directory. When the
cache sat beside the clone, scip-go indexed the test mains the build generated
there, which added 67 to 68 documents and 6,516 to 6,801 facts per commit to
one repo in the probe that preceded this feature. The ingest skips any document
whose path leaves the repo root (`../`) and reports how many it skipped, but
that filter is the second line of defence.

### What the log and the file list are for

The last line of `index.log` is `exit: <n>`, written by the script, so the
ingest can see the indexer's exit status; it is the first nonzero status of any
run. A check that refuses a failed run reads it.

`golist.json` is the output of `go list -json ./...`, the file set the module
builds, with its own `exit: <n>` line. The ingest refuses a list that does not
end with `exit: 0`, so a `go list` that stopped part way is not trusted.
`--golist` is for a Go index only; the ingest refuses it with an index from any
other indexer.

The ingest requires an index document for every file in that output (`GoFiles`
and `CgoFiles`, relative to `Module.Dir`). Without it, a path rule stands in:
every tracked `.go` file that is not a test, and not under `testdata`,
`vendor`, or a directory starting with `_` or `.`. That rule wrongly requires a
document for a file a build constraint excludes.

## Rust

```sh
cd "$CHECKOUT"
rust-analyzer scip . --output "$SCRATCH/index.scip" > "$SCRATCH/index.log" 2>&1
```

Index with a toolchain that has `rust-src` installed. Without it the indexer
logs `can't load standard library`, exits 0 and writes an index with no
standard-library symbols.

## Load

```sh
kos facts ingest-scip --db facts.db --at 1 --repo kos --commit "$(git -C "$CHECKOUT" rev-parse HEAD)" \
  --index "$SCRATCH/index.scip" --log "$SCRATCH/index.log" --checkout "$CHECKOUT"
```

For Go, add `--golist "$SCRATCH/golist.json"`.

The ingest refuses a `--commit` that is not the checkout's `HEAD`, and a checkout
whose tracked files differ from `HEAD` (untracked files do not count). `--at` may
be left out: the load then takes the latest version plus one, chosen inside the
write transaction. An explicit `--at` that already holds a load for the repo is
refused.

## Read

Three verbs read the loaded graph. Each takes the store with `--db`, a query as
the last argument, and an optional `--at <version>` (the latest version when
left out; a version above the latest reads the latest).

```sh
kos facts refs --db facts.db --checkout "$CHECKOUT" 'FactStore#traverse().'  # where it is defined and referenced
kos facts impls --db facts.db 'Reader#'                 # symbols that implement it
kos facts dependents --db facts.db 'serde 1.0'          # repos that depend on it
```

A query is a whole symbol or package, or its end where the character before it
is a space or a `/`, so a descriptor is enough. A query that is a whole stored
name resolves to that name, even where longer names end with it. Any other query
that matches nothing, or more than one name, is refused with exit 1, and the
refusal lists up to ten candidates. Results go to stdout, sorted, with a
backslash, a tab and a newline escaped. `--limit <n>` caps the results (200 by
default); `--limit 0` means no cap.

For `impls` and `dependents` each result is one line, and the header
(`<symbol or package> <name> at version <n>: <k> results`) goes to stderr.
`--json` writes one object per result and a final trailer with the query, the
resolved name, the version, the count and whether the list was cut short.

### `refs`

`refs` prints a count line first, then one row per occurrence, definitions
first, then notes:

```
symbol <name> at version <n>, commit <sha>: <o> occurrences on <l> lines in <f> files, <d> defs
<repo>:<path>:<line>\t<def|ref>\t<enclosing symbol or ->\t<source line>
note: <what the answer does not hold>
```

- The enclosing symbol is the innermost definition whose range, as the indexer
  wrote it, holds the occurrence. An indexer that writes no such range for a
  definition gives `-`.
- `--checkout <path>` names a clone of the indexed repo. The source line is read
  from the git object at the indexed commit, never from the working tree, and is
  not stored. Without the flag there is no source column; a commit the clone does
  not have leaves its rows without one. A note says which. One clone serves one
  repo, so in a store of several repos the other repos' rows have no source line.
- A symbol defined outside the repos in the store has no `def` row.
- Lines and columns are counted from 1. A column is in the units the index
  counts in.
- Positions are kept for each repo's latest load only. They are not facts:
  `as-of`, `diff`, `export` and `import` do not carry them, and `export` and
  `diff` say so. Building a store by exporting and importing another leaves it
  without positions.
- Where a repo's positions do not answer the version read (an `--at` before its
  latest load, or a load by an earlier kos since), and for documents that never
  had positions, the `code/` facts answer instead: each document is a row
  `<repo>:<path>`, `def` or `ref`, `without positions`. The count line then ends
  `<n> documents without positions`, and a note says why.
- `--json` writes one object per row (`document`, `line`, `col`, `role`,
  `enclosing`, `source`, the source line exact; the first two and the last two
  are null in a row without positions) and a trailer with the query, the symbol,
  the version, `count` (the rows), `lines` and `defs` (of rows with positions),
  `without_positions`, `commit` (`<repo>@<sha>` for each when the rows come from
  several repos), `truncated` and `notes`.

`ingest-scip` prints `positions: written=<n> removed=<n>`: the position rows the
load inserted or updated, and those it removed.
