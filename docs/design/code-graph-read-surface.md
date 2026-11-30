# Code graph read surface: one call an agent can trust

**Date:** 2026-11-30
**Author:** team arcaven, role architect, on a director commission (I-892, I-893)
**Status:** design only, nothing built. Requirements are tagged `[P]`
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

- `[P]` The ingest keeps each occurrence's line, column, role and enclosing
  symbol. The enclosing symbol comes from SCIP's `enclosing_range` where the
  indexer writes it. Otherwise it is the innermost definition whose range holds
  the occurrence, which the ingest can compute from the same index.
- `[P]` `refs` prints one row per occurrence: `path:line`, the enclosing symbol,
  and the source line read from the checkout at the indexed commit.
- `[P]` The definition is always a row, marked `def`, for every symbol, whether
  or not its file also references the symbol.
- `[P]` Storage shape (R3, ruled): occurrences as their own entities in the
  same bitemporal store (`occ/<repo>:<path>:<line>:<col>` with `occ/symbol`,
  `occ/role` and `occ/in`), which keeps one store and one history. The cost is
  fact count, which grows with occurrences rather than with (document, symbol)
  pairs. The PR that builds this item carries the measured fact count of one
  marvel load.

## 3. Callers, callees and impact (item 3)

- `[P]` `callers X`: the enclosing symbols of X's references that are functions
  or methods. `callees X`: the inverse.
- `[P]` A transitive walk takes a depth bound and an output budget, and says
  when either cut it short.
- `[P]` `impact X` joins callers, implementers (and, for an interface method,
  the methods that implement it) and the test files within the walk. This is
  the "what does a change to X touch" verb.
- It depends on item 2, because callers need the enclosing symbol.

## 4. Names an agent already holds (item 4)

- `[P]` A query may be `pkg.Type.Method`, `pkg.Func`, `pkg.Type` or
  `file:line`, as well as a SCIP tail. Each form maps to one symbol, through
  the language's own descriptor grammar for the first three.
- `[P]` `file:line` resolves to the symbol defined or referenced on that line.
  An ambiguous query keeps today's refusal that lists the candidates.
- `file:line` depends on item 2's positions.

## 5. Where a graph lives, and whether it is current (item 5)

- `[P]` A default store per repository, outside the working tree so that it
  cannot be committed by accident (for example under the user's cache
  directory, keyed by the repository's remote, never in the working tree).
  `--db` still overrides it (R2, ruled).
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
  after one measured load of marvel, whose fact count the item 2 PR carries.
- **R4, MCP timing. Open, with the operator:** whether ADR-009's ordering still
  holds for the code facts. Until then the CLI face is built first, and item
  6's tool-with-schema part waits.
- **R5, shell. Ruled:** a stated gap now.
