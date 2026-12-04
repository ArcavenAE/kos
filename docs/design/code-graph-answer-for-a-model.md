# Code graph answers a model can stop at (aae-orc-d4p4h)

**Date:** 2026-11-30
**Author:** team arcaven, role architect, on a director commission (I-895)
**Status:** design only, nothing built. Every requirement is provisional (`[P]`) until director rules. Rulings needed are in section 7.
**Contract:** ArcavenAE/kos#237, `docs/design/code-graph-read-surface.md` at `e92ce23c` (build chain B), section 6. This record plans that section; it does not change it. This record designs the CLI answer only. An MCP payload waits on ruling R4.
**Builds on:**
- the store and staleness design for aae-orc-hypo3 (`docs/design/code-graph-store-and-staleness.md`), whose `built` statement this record places in the header;
- the languages design for aae-orc-81dfr (`docs/design/code-graph-other-languages.md`), whose `prov/implements_count` this record reads.
Both are on their own branches.
**Method:** a 5ptdd party, rounds 5 and 6 of one party, closed by a forced vote with no open split. The record is on kinu, under the orchestrator's `_bmad-output/party-mode/kos-code-graph-i895-5ptdd-2026-11-30/` (tally in `round-6/tally-d4p4h.md`).

In the trial, the graph arm saved tokens but took as many turns as grep, and its agents checked the graph's answers with grep. An answer that puts its count first, says what it covers, and names what it does not cover lets a model stop at one call. The trial's own usage note told agents to "check if unsure" (`docs/code-graph-trial/kos-note.md:5`).

## 1. Premises, checked at kos `6fbcd25`

- The count and the truncated flag come after the rows. The JSON trailer is the last line (`src/facts/read.rs:144-154`), and the text header goes to stderr after the rows (`:158-174`). The count is already known before any row is printed (`:135`).
- The only reader of the JSON trailer is `tests/facts_read.rs`, which finds it by position (`:144-151`). A grep over the orchestrator, skills, wardrobe and tools found no other parser. The trial's `score.py` reads only agents' answer files.
- `tests/fixtures/go-impls/check.sh:39-42` pipes text stdout through `sed` and `sort`. It then reports every word not in the expected set as an unexpected implementer (`:58-60`). A header line on stdout would break it.
- Read verbs take only db, query, at, json and limit (`src/facts/cli.rs:302-308`). `--limit` is 200 by default, and 0 means no cap.
- `FactStore::values_of` exists (`src/facts/mod.rs:269`), so a document's defined symbols can be listed without an ingest change. No verb lists them today (`src/main.rs:285-446`).
- `KOS_COMMIT` reads `unknown` when kos is built without git (`build.rs:7-20`).
- It is not yet known which SCIP symbol fields rust-analyzer and scip-go fill: `kind`, `display_name` and `signature_documentation`. kinu has no index file to read.

## 2. Counts first

- `[P]` Text: the count line is line 1 of stdout for every read verb, and rows follow. stderr never carries the count. This replaces the stderr header first written here; section 2a gives the rule and its reason.
- `[P]` JSON: line 1 is a versioned header, `{"kos_facts_answer":1, ...}`, after the precedent of the export header (`src/facts/exchange.rs:3-4`), and rows follow. The trailer goes away, and `tests/facts_read.rs` is fixed in the same PR, which says so.
- `[P]` The header fields come in a fixed order: count, shown, the cut statement, `built` (from hypo3), coverage and known gaps.
- `[P]` The budget is in rows, through `--limit`. Tokens depend on the tokenizer and no test could pin them, and a byte cap would cut through a row.
- `[P]` A cut answer counts the document rows it left out, by top-level directory, capped and with the total. A new `--under <dir>` filter on document rows lets the caller narrow the query, and the cut line names it. Symbol and repo rows have no path, so they get no rollup.

## 2a. Amendment: where the text count line goes (2026-12-04)

**Rule.** In text output, the count line is line 1 of stdout, for `refs`, `impls`, `dependents`, `callers`, `callees` and `impact` alike. Rows follow it on stdout. stderr carries notes and warnings only, never the count. JSON is unchanged: line 1 is the versioned header.

**Why.** The first bullet of section 2 put the header on stderr, but the merged read-surface design already prints `refs`' count first on stdout (`tests/facts_read.rs:194`, `text_count_line_is_first_on_stdout`, which also asserts stderr is empty). Two rules cannot both hold, so one is picked by what a model is shown. Read for this amendment:

| Harness | What the model sees | Source |
|---|---|---|
| Claude Code (Bash tool) | both streams, in the order written, also on a nonzero exit | observed: a command writing stdout, stderr, stdout, stderr came back in that order |
| Codex CLI (exec path) | all of stdout, then all of stderr; under the byte cap, the code comment says "reserve 1/3 for stdout and 2/3 for stderr; rebalance unused stderr to stdout", so a third is stdout's floor when stderr is long | `codex-rs/core/src/exec.rs`, `aggregate_output`, at fork commit `6eb6a1b970` (2026-09-17) |
| Crush (bash tool) | stdout, then stderr appended, each truncated on its own | `internal/agent/tools/bash.go`, `formatOutput`, read on main 2026-12-04 |
| OpenCode | not read: the tool's source path has moved | none |

A stderr header comes before the rows in only one of the three harnesses read. In the other two it lands after every row. A caller that adds `2>/dev/null` loses it in all of them. stdout line 1 is first in all three, so it is the one place a model can stop at.

**Cost.** Text stdout is no longer rows only.
- `tests/fixtures/go-impls/check.sh` reads `kos facts impls` stdout as implementer rows, so the PR that moves `impls` makes it skip line 1.
- A `| sort` caller sorts the count line in among the rows. A script that wants rows only skips line 1 or uses `--json`.
- T-order drops `text_header_precedes_rows_when_both_streams_share_one_file`. `refs`, `callers`, `callees` and `impact` already print the count as stdout line 1 on main (`tests/facts_read.rs:194`, `tests/facts_walk.rs:1281`), so T-order keeps those tests as guards and moves no verb's count line. The later PR that moves `impls` and `dependents` adds their stdout line-1 tests, retires the guard `text_stdout_holds_rows_only` with a note, and makes `check.sh` skip line 1.

**Order.** The T-order PR (aae-orc-rhiht) keeps `refs` as merged and leaves `impls` and `dependents` on stderr until the later PR that cites this section moves them to stdout line 1. Section 5's open question, whether a harness shows stderr first when it captures the streams apart, is answered by the table above for the three harnesses read; the round 4 transcripts can still confirm it.

## 3. The completeness statement

- `[P]` Every answer from every read verb, empty answers included, carries three statements from one closed vocabulary. A refusal carries none.
  - `built`: hypo3's statement of the commit and tree state.
  - coverage, per verb and per load: `full`, `partial`, `none` or `unrecorded`, computed from stored counts. A load with `prov/implements_count` of 0 states `none` for impls. A load built before the count existed, or whose kos commit is unknown, states `unrecorded`.
  - known gaps: stable codes. The text for each code lives in kos, keyed by verb, indexer and indexer version. For Go impls, the codes come from the list in `docs/scip-ingest/indexing-recipe.md:48-60`. Tracked shell files carry a stated-gap code (81dfr, section 4a), which the architect added after the vote from 81dfr's scope.
- `[P]` What a load measured is stored on the load, as codes and counts: `prov/implements_count` (from 81dfr), the uncovered files, the filtered counts, the kos version and the kos commit. Gap text is never stored, because rewording it would end and restart every load's fact. The gap table is keyed on the kos version, not the commit.
- `[P]` Where coverage is `none` or `partial`, the answer lists the uncovered and changed files as the re-check scope, capped and with the total. A `full` answer lists none. No answer carries a grep pattern: a pattern from kos reads as authoritative, and it can be wrong (a Rust impl split over lines). Round 4's optional arm C2 measures a pattern, and the question goes to director only if C2 shows a gain.
- `[P]` A load whose implementers kos derived itself, rather than read from the indexer, carries a lower `prov/grade`, and the statement names that grade (director's R-rs-grade ruling for 81dfr, 2026-11-30).
- `[P]` No answer says "may", "possibly" or "check if unsure".

## 4. Outline

- `[P]` `kos facts outline <path>` ships now in a small form. It reads `code/defines` for the document and gives each symbol a coarse kind from its descriptor suffix (`#` a type, `().` a method), with members nested under their type. It carries the completeness statement, and it says "order: by name; kind: from the symbol name; signatures: none in this store". For a tracked file with no document, it says "not indexed" rather than looking like a file that defines nothing.
- `[P]` One step is added to 81dfr's T-rs-check CI job: print, per indexer, how often `kind`, `display_name` and `signature_documentation` are filled. Then T-outline-sig ingests `code/kind` and `code/signature`, preferring the indexer's own field, then the symbol name, then the first code block of the documentation.
- `[P]` Line numbers come with aae-orc-l00v9's positions, in T-outline-lines.

## 5. The acceptance measurement (a diagnostic, not a gate)

Whether the statement stops the grep check is this ticket's claim. The trial kit cannot test it as it stands, because every round used one fixed commit (`docs/code-graph-trial/README.md:24-28`). Round 4 is designed to test it; director ruled that the corporate trial team runs it after d4p4h merges (R-m4).

- Store at marvel `cd536da` (C0), the trial's commit. The checkout is C0 plus a fixed patch committed in a scratch clone (C1). The patch changes which files reference 3 of the 6 round-2 methods; the other 3 are controls. The round is void unless the gopls keys at C0 and C1 differ on exactly those 3.
- Arms, 3 runs per question:
  - A, grep;
  - B, today's kos with today's note, unchanged;
  - C, the new output, with the note's commit claim removed.
  Two arms are optional: D separates the new binary from the note change, and C2 tests a re-check pattern. Each run's transcript is saved so tool calls can be counted (a new column in `usage/`), and the sandbox keeps agents away from the keys.
- Falsifiers, written before the run and reported as counts:
  - F1: C answers fewer moved questions correctly than A.
  - F2: C spends as many working tokens as A, or more, on the moved questions.
  - F3: on the controls, C costs more than 1.5 times round 2's graph arm, which would mean the statement triggers needless checking.
  - F4: B is as correct as C on the moved questions, which would mean the statement adds nothing.
- The cost, about 5.0M tokens, is an estimate and not checked; the corporate team sizes it. Until the round runs, the claim is recorded as unmeasured, not as shown.
- The transcripts also settle whether a harness shows stderr first when it captures the two streams apart.

## 6. Tickets, edges and red tests

Six flat tickets, with no parent. aae-orc-d4p4h keeps its id for the completeness statement, so #237's edge from d4p4h to hypo3 holds. The five new tickets are a real later split of d4p4h (bd-hierarchy case 1). d4p4h closes on merge. Round 4 gets its own ticket, T-round4, rather than a `REMAINING:` line on d4p4h: it lands as its own PR (the run's data and a tool-call column in `usage/`), by another team, after d4p4h merges, and a closed ticket with a remaining line reads the same as a finished one (finding-152).

| Ticket | Scope | Depends on |
|---|---|---|
| T-order (aae-orc-rhiht) | section 2 | |
| aae-orc-d4p4h | section 3 | aae-orc-hypo3, 81dfr's T-coverage-count, T-order |
| T-outline (aae-orc-vkon2) | section 4, small form | T-order, aae-orc-d4p4h (the statement) |
| T-outline-sig (aae-orc-dmp5v) | section 4, kind and signature | 81dfr's T-rs-check (fill rates), T-outline; branches after hypo3 T-ingest and aae-orc-81dfr (same file) |
| T-outline-lines (aae-orc-z2v1h) | section 4, line numbers | aae-orc-l00v9, T-outline |
| T-round4 (to be filed) | section 5, round 4 run by the corporate trial team, and a tool-call column in `usage/` (R-m4) | aae-orc-d4p4h |

The new tickets were filed flat in bd on 2026-11-30, with their edges; the ids are in the table.

All tests drive the binary through `CARGO_BIN_EXE_kos` in a tempdir, under `cargo test`.

**T-order.** The tests that change output fail today because the header comes last (`read.rs:144-174`) and there is no `--under`.
- `json_header_is_line_one_with_count_truncated_and_statement` (inverts `tests/facts_read.rs:144-152` and `:366-368` on purpose)
- `the_header_fields_come_in_the_fixed_order`
- `a_cut_answer_counts_left_out_rows_by_directory`
- `a_cut_answers_directory_breakdown_is_capped_with_its_total`
- `under_filters_document_rows_and_the_cut_names_it`
- guards, green today: `limit_truncates_and_says_so_in_both_forms` (`tests/facts_read.rs:336`, moved to the header), `a_cut_symbol_answer_has_no_directory_rollup`, and the stdout line-1 tests of `refs`, `callers`, `callees` and `impact` (`tests/facts_read.rs:194`, `tests/facts_walk.rs:1281`). `text_header_precedes_rows_when_both_streams_share_one_file` is dropped (section 2a).
- guard, planned: `text_stdout_holds_rows_only` for `impls` and `dependents` (protects `check.sh`), which T-order keeps green.

**The later PR that cites section 2a** (moves `impls` and `dependents`):
- `text_count_line_is_first_on_stdout` for `impls` and for `dependents`, after the merged `refs` test: the count line is stdout line 1 and stderr is empty.
- retires `text_stdout_holds_rows_only` with a note citing section 2a, and `tests/fixtures/go-impls/check.sh` skips line 1 of `impls` output.

**aae-orc-d4p4h.** Each fails today because no answer carries a statement (`read.rs:148-153`) and the load records six values (`scip_ingest.rs:337-352`). The two `load_facts` tests branch after T-coverage-count.
- `every_read_verb_carries_one_statement_from_the_closed_set` (refs, impls and dependents)
- `impls_on_a_load_with_zero_relationships_states_coverage_none`
- `a_load_without_implements_count_states_unrecorded`
- `a_load_whose_kos_commit_is_unknown_states_unrecorded`
- `go_impls_names_the_recipe_gaps_by_name`
- `an_empty_answer_still_carries_the_statement` (the empty case at `tests/facts_read.rs:323`)
- `no_answer_holds_may_possibly_or_check_if_unsure`
- `a_refusal_carries_no_statement`
- `a_none_or_partial_answer_lists_its_recheck_scope_capped_with_the_total`
- `a_full_answer_lists_no_recheck_scope`
- `ingest_records_kos_version_and_filtered_counts`
- `an_uncovered_file_is_listed_and_capped`
- `a_tracked_shell_file_is_named_as_a_stated_gap` (added by the architect after the vote, with the shell code above)

**T-outline.** Each fails today because there is no outline verb (`src/main.rs:285-446`).
- `outline_lists_a_documents_symbols_nested_by_type`
- `outline_of_an_unknown_document_is_refused_with_a_hint`
- `outline_states_kind_source_and_no_signatures`
- `outline_says_not_indexed_for_a_tracked_file_without_a_document`
- `outline_carries_the_completeness_statement`

**T-outline-sig.** Each fails today because the ingest keeps no kind or signature. The architect named these two tests after the vote, and the builder sets their exact fixtures from the fill rates.
- `ingest_records_kind_and_signature_from_symbol_information`
- `outline_prints_signatures_when_the_store_has_them`

**T-outline-lines.** It fails until positions exist (aae-orc-l00v9). The architect named it after the vote.
- `outline_prints_line_numbers_when_positions_exist`

**Plan check.** Every ticket names its red tests. Each test reaches only its own ticket's code and that of the tickets it depends on:
- d4p4h's statement reads `built` from hypo3, the count from T-coverage-count, and the header from T-order;
- the outline statement test reaches d4p4h;
- the signature tests reach T-rs-check's fill rates;
- the line-number test reaches l00v9.

## 7. Rulings (director, 2026-11-30, 01M8NE1VK5)

Director accepted the plan and its build order, and the move from the JSON trailer to a header.

- **R-m4, the round 4 spend. Ruled: not now.** After d4p4h merges, the measurement goes to the corporate trial team, which holds a reviewed harness and scorer, and is sized then. The falsifiers in section 5 stay here so that they exist before any run.
- **R4** (MCP timing) stays open with the operator; nothing here designs the MCP payload.
- **R-hint** goes back to director only if arm C2 shows a gain.

Tickets that may turn out to be clauses of another PR, flagged at director's request (each closes into that PR if so):
- T-outline-lines is one field on outline rows once positions exist, and may be a clause of aae-orc-l00v9's PR or of a T-outline follow-up.
- The fill-rate step for T-outline-sig is already a clause of 81dfr's T-rs-check job, not a ticket.
- The two `load_facts` tests here (kos version, filtered counts) and 81dfr's T-coverage-count both add load values in one function. They may land as one PR.

## 8. Dissent

None stands: every round-5 position against the voted design was withdrawn by its holder in round 6.
