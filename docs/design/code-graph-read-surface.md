# Code graph read surface: one call an agent can trust

**Date:** 2026-11-30
**Author:** team arcaven, role architect, on a director commission (I-892, I-893)
**Status:** items 2 and 3 are built; the rest is design. Requirements are tagged `[P]`
(provisional). Director ruled R1, R2, R3 and R5 on 2026-11-30; R4 is with the
operator (section 9).
**Tickets:** one flat ticket per item, with edges where order is real (section 8).
**Contract:** this document is the shared contract for both build chains
(section 8). Changes to it go through the arcaven supervisor.

The code graph trial (`docs/code-graph-trial/`) found that an agent with
`kos facts refs` answers "which files use this method" as often correctly as
one with grep, on 61 percent fewer working tokens in round 2. It took about as
many turns, though (6.33 against 6.25 in round 2, 6.50 each in round 3). The
trial's coordinator reports that the graph-arm agents checked the graph's
answers with grep; the kit records turns, not which tools a run used.
The aim of this design is that a single call is enough: the answer is complete
for what it covers, says what it does not cover, and needs no follow-up read.

## 1. Premises checked at kos `9536735`

- The store keeps `code/references (document, symbol)` and
  `code/defines (document, symbol)` with no position
  (`src/facts/scip_ingest.rs`, module doc). The SCIP bindings kos already
  uses (`scip` 0.10) carry `range` and `enclosing_range` on each occurrence,
  and `display_name` and `signature_documentation` on each symbol. The ingest
  reads none of them today.
- `refs` follows `code/references` only (`src/facts/read.rs`, `REFS`), so the
  declaring file appears only when it also references the symbol.
- Every read verb needs `--db` (`src/main.rs`, `FactsAction`). The read trailer
  carries query, name, at, count and truncated, but no commit, although each
  load records `prov/commit` on `load/<repo>@<at>`.
- A query is a SCIP name or its tail after a space or `/`.
- The ingest refuses any index whose indexer is not rust-analyzer or scip-go
  ("there is no health check for the indexer", `degraded_reasons`).
- ADR-009 fixes one query engine, with a CLI verb first and an MCP face over
  the same engine later.

## 2. Positions in every answer (item 2)

- `[P]` Positions are rows in a side table of the store file, not facts. The
  table holds each repo's latest load only; `code/` facts and their history are
  unchanged. Director's fallback ruling (2026-11-30, 01M8NDS3XA) supersedes
  R3's "in the same store" for occurrences: the shape that stored them as
  entities in the fact store was measured and failed the load bound below.
- `[P]` The key is R-A's, as columns: `(repo, path, symbol, n)`, where `n` is
  the 0-based rank of that symbol's occurrences in that file in source order
  (line, then column), never in index order. Line, column, `def` and the
  enclosing symbol are values, so a line moved by an edit above it changes only
  the line. `def` is a boolean on purpose: the answer needs only whether an
  occurrence defines. Dissent, recorded: hash the symbol in the key and count
  `n` per definition bit, and pack line, column and role into one value.
- `[P]` The enclosing symbol is the innermost non-local definition whose own
  enclosing range holds the occurrence. A reference's own `enclosing_range` is
  its nearest syntax node, not its function (scip.proto v0.10.0), so it is not
  used. Ranges are read typed form first, then the `repeated int32` form; a
  malformed range counts as absent. A definition never encloses itself, equal
  ranges pick the smaller symbol, and when nothing encloses, `refs` prints `-`.
  Known weak spots: field types (they enclose to the field), impl headers,
  macro expansions.
- `[P]` A load replaces its repo's rows, down to none, in the same transaction
  as its facts, and touches no other repo's rows. The load's commit is the one
  in its provenance, and a load that gives two is refused.
- `[P]` `refs` prints definition rows first (every definition, marked `def`;
  none, with a note, when the symbol is not defined in the store), then one row
  per occurrence: `path:line`, the enclosing symbol, and the source line. The
  count comes first in text, and `--json` rows keep the `document` key and add
  fields. The old shape is not kept.
- `[P]` A repo's positions answer a version only when they were loaded at or
  before it and are not older than the repo's load at that version. Otherwise,
  and for documents that never had positions, `refs` answers from the `code/`
  facts at that version: each document, `def` or `ref`, marked `without
  positions`, counted on the count line, with a note saying why.
- `[P]` What latest-only loses: there is no history of positions. `refs --at`
  an older version of a repo names documents, not lines.
- `[P]` `export`, `import`, `diff` and `as-of` carry facts only. `export` and
  `diff` say so when the store has positions. A store build (item 5) must never
  rebuild a store through `export` and `import`.
- `[P]` The source line comes from `git show <commit>:<path>` in the checkout
  named by `--checkout`, never the working tree and never stored. Without the
  flag there is no source column and the answer says so.
- `[P]` With `--checkout`, `refs` resolves its default store from that checkout
  too, so the store and the source always name one repository. Director ruled
  it for every verb that takes `--checkout` (2026-11-30, 01M8NF55XB).
- `[P]` The enclosing field is claimed for a language only where a measured
  load shows its definitions carry an enclosing range.
- Measured before the shape is kept (R-F, ruled), on marvel against the load
  before the change: a reload of the same index changes nothing; a next-commit
  load churns at most 15 percent of occurrences; store bytes at most 5x, ingest
  wall time at most 3x and peak RSS at most 3x. The figures are read before the
  storage code merges and go in its PR. This is a one-time decision rule, not a
  CI check. The same PR also bounded the rows a load changes at twice the new
  position rows in the changed files plus the number of those files, which on
  marvel's 30-file commit `5bf9077c` is 13,466 (2 x 6,718 + 30); 6,505 changed.

## 3. Callers, callees and impact (item 3)

- `[P]` `callers X`: the enclosing symbols of X's references that are functions
  or methods, by the last descriptor's suffix (`).`). SCIP marks no calls, and
  the first line says so, with the users the filter left out; `--all` lists
  every kind. A reference that sits in no definition is counted, not listed.
- `[P]` `callees X`: what is named inside X, under the same rule for X. Each row
  prints its kind.
- `[P]` The walk is breadth first over the positions table, one statement per
  frontier element in key order, each symbol listed once at its shortest
  distance. Depth defaults to 1 (`impact`: 2) and is at most 5. Rows default to
  200. `--work` caps the occurrences read, definitions included. The trailer
  names every limit that fired (depth, rows, work, positions) and says
  `complete` only when none did. Callees uses an index on the enclosing column,
  which a store gains at its next load; until then it scans the table and says
  so in a note.
- `[P]` The work cap, as the architect's proposal, revised after the measured
  load; not a party vote: "The work cap is the smallest round number at which no
  walk on the measured load is cut, provided the slowest walk at that cap stays
  under 2 seconds. If it does not, the cap is the largest round number under
  which every walk answers within 2 seconds." On marvel at `cd536da1` the
  largest walk reads 38,233 occurrences and the slowest of the largest walks,
  the ones timed, takes 0.50 s, so the cap is 40,000. The value is set by the
  rule once; no test or CI check asserts it.
- `[P]` Dispatch: an index that writes method-level implements relationships
  (scip-go does, and names an interface method as a term, `Iface#Method.`) lets
  `callers T#M().` also list the users of each interface method it implements,
  one hop, marked `via`; `--direct` leaves them out. Callers of an interface
  method do not fan out to its implementers, which the trailer counts.
  `callees` marks a call to an interface method with its implementer count. An
  index with no such relationships (rust-analyzer today) is named on the first
  line, and its answer is the direct one.
- `[P]` `impact X` prints the count of each group first: users, users through an
  interface, implementers, test files. Rows follow by quota (20, 10 and 5, what
  one group leaves passing to the next), each cut group ending `+<n> more`, and
  the test files as a list. Go test files are `_test.go`. Rust tests inside
  source files are a stated gap; no test role is stored.
- `[P]` The version rule is `refs`'s (item 2). Where a repo's positions do not
  answer, `callers` lists its `code/references` documents without positions and
  does not walk through it. No fact says what a definition references, so
  `callees` prints no rows for that repo and names it in a note. No verb
  refuses for want of positions.
- It depends on item 2, because callers need the enclosing symbol.
- Not built here: a stored symbol kind, and a hand-checked ground truth for
  `impact` before any pass threshold.

## 4. Names an agent already holds (item 4)

- `[P]` A query may be `pkg.Type.Method`, `pkg.Func`, `pkg.Type` or
  `file:line`, as well as a SCIP tail. Each form maps to one symbol, through
  the language's own descriptor grammar for the first three.
- `[P]` `file:line` resolves to the symbol defined or referenced on that line.
  An ambiguous query keeps today's refusal that lists the candidates.
- `file:line` depends on item 2's positions.

## 5. Where a graph lives, and whether it is current (item 5)

- `[P]` A default store per repository, under the user's cache directory, keyed
  by the repository's remote, never in the working tree, so that it cannot be
  committed by accident. `--db` still overrides it (R2, ruled).
- `[P]` One command builds or refreshes a repository's store by running the
  indexing recipe for its languages, then the ingest. For now that command is
  a script beside the ingest; a `kos facts build` verb may follow (R1, ruled).
  The ingest itself stays indexer-free.
- `[P]` Every answer states the commit its store was built at, and whether the
  working tree has moved past it. A result row whose file changed since that
  commit is marked stale.

## 6. Cheap for a model to use (item 6)

These follow the operator's question of how a model can use the graph more
efficiently and effectively, and the trial's own observations.

- `[P]` Counts first, then rows, cut to a budget the caller sets, with the cut
  stated. (`refs` and `impls` already print a count and a truncated flag.)
- `[P]` An `outline` verb: a file's symbols with their signatures, in place of
  reading the file.
- `[P]` A completeness statement on every answer: the commit, whether the tree
  is current (item 5), and the language's known gaps by name (for Go impls,
  the list in `docs/scip-ingest/indexing-recipe.md`). Without it an agent
  cannot tell a short answer from a complete one, and it checks with grep.
- `[P]` Delivery as a tool with a schema, so no usage note is needed. Under
  ADR-009 that is the MCP face over the same engine, not a second
  implementation. ADR-009 also orders the MCP face after the schema repair it
  names; whether that still holds for the code facts is R4, with the operator.
  The CLI face is built first, and this tool-with-schema part waits on R4.
- It depends on item 5, because the completeness statement includes staleness.

## 7. Other languages (item 7)

| Case | Today | Proposed `[P]` |
|---|---|---|
| Rust | refs works (usher, kos). impls has no source: the corporate trial team reports 0 relationships in the usher index from rust-analyzer 1.99.1, against 594 `is_implementation` relationships in marvel's scip-go index (not verified here). kos reads only those relationships (`src/facts/scip_ingest.rs:264` and `:294`) | a source for Rust implementers: another indexer's output, or kos deriving them from rust-analyzer's data. Not an ingest fix |
| Go, module at the root | works, three-pass script | unchanged |
| Go, modules below the root | `go list ./...` fails at the root (director: `cmd/director-mcp`, `probe/leaf-fabric/fabtool`) | index each `go.mod` directory, prefix paths with it, one load per module or one merged load |
| Python | no path; the ingest refuses a scip-python index | accept a scip-python index with its own health check. The index is built where npm is allowed (CI), never on a fleet host, and fetched as an artifact |
| Shell | no SCIP indexer | a stated gap in the completeness statement (R5, ruled). A syntactic fact source with a lower `prov/grade` is a later question |

## 8. Tickets

| Item | Ticket | Depends on | Chain |
|---|---|---|---|
| 2 positions | aae-orc-l00v9 | | A |
| 3 callers and impact | aae-orc-h0s3l | l00v9 | A |
| 4 query forms | aae-orc-i345q | l00v9 | A |
| 5 location and staleness | aae-orc-hypo3 | | B |
| 6 model use | aae-orc-d4p4h | hypo3 | B |
| 7 languages | aae-orc-81dfr | | B |

The work is split into two build chains, A and B, each on its own host. Both
build against this document.

Item 1 (implementers across packages) is kos#234 and the version check is
kos#236; both are outside this design.

## 9. Rulings

Director ruled R1, R2, R3 and R5 on 2026-11-30, each as recommended. R4 is with
the operator.

- **R1, who runs indexers. Ruled:** scripts beside an indexer-free ingest now,
  and a `kos facts build` verb later if agents need one call.
- **R2, the default store path. Ruled:** under the user's cache directory,
  keyed by remote, never in the working tree.
- **R3, the occurrence shape. Ruled:** occurrence entities in the same store,
  after one measured load of marvel, whose figures the item 2 PR carries and
  which is read before the storage code merges. The load failed R-F, so for
  occurrences the fallback below supersedes this shape.
- **R4, MCP timing. Open, with the operator:** whether ADR-009's ordering still
  holds for the code facts. Until then the CLI face is built first, and item
  6's tool-with-schema part waits.
- **R5, shell. Ruled:** a stated gap now.
- **R-A, the occurrence key. Ruled 2026-11-30:** as section 2 states, with the
  dissent recorded there.
- **R-F, the load bound. Ruled 2026-11-30:** the figures in section 2, and the
  fallback if any fails.
- **The fallback, taken 2026-11-30 (01M8NDS3XA):** occurrences in a latest-only
  side table, `code/` history kept.
