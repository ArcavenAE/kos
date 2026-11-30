# Code graph for more repository shapes and languages (aae-orc-81dfr)

**Date:** 2026-11-30
**Author:** team arcaven, role architect, on a director commission (I-895)
**Status:** design only, nothing built. Every requirement is provisional (`[P]`) until director rules. Rulings needed are in section 7.
**Contract:** ArcavenAE/kos#237, `docs/design/code-graph-read-surface.md` at `e92ce23c` (build chain B), section 7. This record plans that section; it does not change it.
**Builds on:** the store and staleness design for aae-orc-hypo3 (`docs/design/code-graph-store-and-staleness.md`, on its own branch), whose tickets T-store, T-ingest and T-build this plan depends on.
**Method:** a 5ptdd party, rounds 3 and 4 of one party, closed by a forced vote with no open split. The record is on kinu, under the orchestrator's `_bmad-output/party-mode/kos-code-graph-i895-5ptdd-2026-11-30/` (tally in `round-4/tally-81dfr.md`).

A repository the graph cannot index returns nothing, and an agent then cannot tell a short answer from a complete one. This record plans three cases. The first is Go modules below the root, which failed the trial's director build. The second is a Rust implementer source, which kos lacks today. The third is Python, built only in CI.

## 1. Premises, checked at kos `6fbcd25` and current checkouts

- director tracks Go modules only below the root (`cmd/director-mcp`, `probe/leaf-fabric/fabtool`). `scripts/scip-go-index.sh:43` runs `go list ./...` at the root and stops there.
- ThreeDoors tracks `go.mod` and `scripts/spike/go.mod`. With `--golist`, the path rule is replaced by the go list set (`src/facts/scip_ingest.rs:719-724`), and go list at the root leaves a nested module out. So nothing requires the nested module's files. That nothing reports the gap is inferred from the code; a red test pins it.
- kos itself tracks `tests/fixtures/go-impls/go.mod` and three non-member `Cargo.toml` files under `_kos/probes/`. Discovery therefore needs an exclusion rule.
- A load carries one `prov/indexer` (`scip_ingest.rs:344-345`), and it ends every earlier `code/` fact under its repo name (`:356-369`). Two repo names such as `kos.go` and `kos.rust` do not end each other's facts, because the match requires a `:` after the name (`:358-361`).
- A load rewrites the version of its own packages to `.` (`scip_ingest.rs:179-223`). A reference from one module to a sibling module joins the sibling's definition only when both are in one load.
- The ingest refuses any indexer other than rust-analyzer and scip-go (`scip_ingest.rs:731-734`), and reads only `is_implementation` relationships (`:264`, `:294`). It drops relationships on local symbols (`:294-298`).
- The synthetic Rust fixture writes the implementation relationship itself (`tests/scip_ingest.rs:180-185`), so the suite cannot show what rust-analyzer writes. The report of 0 relationships from rust-analyzer 1.99.1 (corporate team) is unverified. kinu's rust-analyzer shim fails with `error: infinite recursion detected`. usher has 37 `impl ... for` lines, so a count of 0 in a usher load would be meaningful.
- `prov/commit` and `prov/repo` are copied from flags (`scip_ingest.rs:342-343`). `prov/index_sha256` is the digest of the bytes read and is checked against nothing.
- No fleet checkout tracks a `pyproject.toml` or `setup.py`.

## 2. Go modules below the root

- `[P]` Discovery: every tracked `go.mod` at the commit, except under `testdata/`, `vendor/`, `tests/fixtures/`, or a directory whose name starts with `_` or `.`. The build output lists each module it excluded. A `Cargo.toml` selects Rust only at the root; the Rust health check already ignores non-members (`scip_ingest.rs:77-81`).
- `[P]` Each module is indexed with `scripts/scip-go-index.sh`, unchanged, as its own checkout.
- `[P]` kos merges the modules into one load per repo through `ingest-scip --parts <file>`, one line per module: `<dir> <index> <log> <golist>`. The ingest prefixes each part's documents and go list paths with `<dir>/`. Concatenating indexes is out, because an entity is built from `relative_path` alone (`scip_ingest.rs:251`, `:274`).
- `[P]` Health is checked per part. Each part needs its log's exit line and its go list, and its path rule covers only its own directory, excluding nested module directories. All parts must share one scip-go version. One unhealthy part refuses the whole load and names it.
- `[P]` Refused: a prefixed path that is not tracked, and two modules that declare one module path. A tracked `.go` file in no module is named in the report, not refused. A module removed since the last load has its facts ended.
- `[P]` `prov/index_sha256` stays one value: the sha256 of the sorted `<dir> <sha256>` lines of the parts.
- `[P]` A repo with both Go and Rust stays refused (hypo3 V11) until one exists in the fleet. The shape recorded for then is two loads, `<name>.go` and `<name>.rust`, at one commit in one store. Reads then take every load at the HEAD commit, and a test pins that the two loads do not end each other.

## 3. Rust implementers

- `[P]` The claim is settled before a source is chosen. Until then an answer states what its load measured: the implements count recorded in section 5, never the unverified cause.
- `[P]` The check, in order. Neither step runs an indexer on a fleet host.
  1. On the corporate host, against its existing usher store, count `code/implements` and read the load's `prov/indexer_version` beside the count. This counts what kos kept, so a 0 does not yet show what rust-analyzer wrote.
  2. A manual-dispatch CI job in kos, on ubuntu with rust-analyzer and rust-src at 1.99.1 and at stable, indexes a two-file trait fixture. It counts all relationships in the raw index against the `is_implementation` ones, and saves the index bytes as a golden fixture. Only this step separates "rust-analyzer writes none" from "kos drops them". The same job also runs `tests/fixtures/go-impls/check.sh`, which no CI runs today.
- `[P]` Source order after the check:
  1. the ingest reads whatever relationship rust-analyzer does write;
  2. otherwise, derive implementers from trait-impl symbols;
  3. otherwise, use the trait reference in the impl header, which needs positions (aae-orc-l00v9);
  4. last, a syntactic source at a lower grade (a later question after R5).

## 4. Python, built in CI only

- `[P]` Design the health check and the binding now, and build them only after director names a repository that needs Python (ruling R-py). No fleet host runs npm, pip or uv. A test asserts that no build or fetch script calls them.
- `[P]` Health: the ingest gains a `scip-python` check beside the two that exist. Every tracked `.py` file needs a document, and the index must name an external standard-library symbol, as `names_std` does for Rust. The package name to check is not yet known.
- `[P]` Binding. The indexed repository's own workflow, on push to its default branch, writes `index.scip` and a predicate `{repo, commit, indexer, indexer_version, index_sha256}`. It signs the predicate as a keyless cosign attestation over the index bytes, with the identity pinned to that workflow at `refs/heads/<default>`. A bundle is required for a scip-python load. kos refuses before writing unless every comparison below holds:
  - the predicate `index_sha256` equals the digest of the index bytes;
  - the predicate `commit` equals `--commit` and equals the certificate's workflow sha;
  - the predicate `repo` equals the certificate's repo, and both equal the `owner/repo` of the origin kos resolves itself (hypo3 section 2), never the `--repo` flag;
  - the predicate `indexer` and `indexer_version` equal the index's `tool_info`;
  - the commit is the checkout's HEAD (hypo3 T-ingest).
- `[P]` cosign sits behind a Verifier trait, with a fake in tests, after the shape of sideshow's release check (not its code). Two more `prov/` values record the bundle's sha256 and the signer identity.
- `[P]` Fetched files land under `<cache>/kos/facts/<key>/fetched/<commit>/<run-id>/`, only from the repository that origin names, so a fork never fetches upstream's. The fetch itself is not trusted: the run id in the path is a label, and the binding reads the commit from the signature.

## 4a. Shell

- `[P]` Shell has no SCIP indexer, so it is a stated gap, as director ruled under R5 (2026-11-30). An answer names tracked shell files as not covered, with a gap code in aae-orc-d4p4h's completeness statement. A syntactic fact source at a lower grade stays ruling R5.
- This section was added by the architect after the vote, from the ticket's own scope (it names shell). The party voted no shell item, because the brief did not raise one. It adds no ticket of its own: the gap code is d4p4h's.

## 5. What each load records about its coverage

- `[P]` Every load records `prov/implements_count`: the live `code/implements` facts for the repo after the load, never `report.added` (`scip_ingest.rs:816`), which counts only new facts and would read 0 on an unchanged refresh.
- How an answer words coverage is aae-orc-d4p4h's. Loads built before this field exists read as unrecorded until the next commit is built.

## 6. Tickets, edges and red tests

Seven flat tickets, with no parent. aae-orc-81dfr keeps its id for Go below the root. The six new ones are a real later split of 81dfr (bd-hierarchy case 1). kos deletes merged branches, so a ticket that edits a file another ticket edits branches from main after that ticket merges, never stacked.

| Ticket | Scope | Depends on |
|---|---|---|
| aae-orc-81dfr | section 2 | hypo3 T-ingest (same file), hypo3 T-build (script test) |
| T-coverage-count (new) | section 5 | hypo3 T-ingest (same function) |
| T-rs-check (new) | section 3, the CI job and golden fixture; step 1 is a run on corporate (R-rs-host) | |
| T-rs-impls (new) | section 3, the source | T-rs-check |
| T-py-ingest (new) | section 4, health and binding | hypo3 T-store (origin), hypo3 T-ingest; ruling R-py |
| T-py-fetch (new) | section 4, the fetch | T-py-ingest, hypo3 T-build; ruling R-cosign |

Three can be PRs now: aae-orc-81dfr, T-coverage-count and T-rs-check. T-rs-impls waits on evidence, and T-py-ingest and T-py-fetch wait on rulings. aae-orc-d4p4h depends on T-coverage-count.

All tests run under `cargo test` with fixture indexes from the existing builder (`tests/scip_ingest.rs:112`) or stub tools first on `PATH`. CI has no Go, rust-analyzer or Python indexer (`.github/workflows/ci.yml:87-107`).

**aae-orc-81dfr.** Each fails today because `--parts` and the discovery rules do not exist.
- `ingest_parts_prefixes_each_module_dir` (it also pins that scip-go writes paths relative to its module directory)
- `ingest_parts_joins_refs_across_modules`
- `ingest_parts_path_rule_skips_nested_module_files`
- `nested_module_files_are_required_of_their_own_part`
- `ingest_parts_refuses_two_scip_go_versions`
- `ingest_parts_refuses_two_modules_declaring_one_path`
- `ingest_parts_refuses_a_prefixed_path_not_tracked`
- `ingest_parts_names_go_files_in_no_module_in_the_report`
- `ingest_parts_one_unhealthy_part_refuses_the_load_naming_it`
- `ingest_parts_a_removed_module_ends_its_facts`
- `ingest_parts_records_one_index_sha256`
- `discovery_skips_tests_fixtures_and_testdata`
- `the_build_output_lists_each_excluded_go_mod`
- `a_repo_with_go_only_below_root_builds` and `build_indexes_each_go_mod_dir` (stub scip-go, against hypo3's script)

**T-coverage-count.** Each fails because the load writes six values (`scip_ingest.rs:337-352`).
- `every_load_records_its_implements_count`
- `a_refresh_with_no_change_keeps_the_implements_count`

**T-rs-check.**
- `the_golden_rust_index_records_its_indexer_name_and_version` (fails today: no golden fixture exists)

**T-rs-impls.**
- `ingest_reads_implements_from_a_real_rust_analyzer_index` (reads T-rs-check's golden fixture; its exact assertion is set by the check's result)

**T-py-ingest.** Each fails because the ingest refuses any indexer but two (`scip_ingest.rs:731-734`) and compares nothing. Every refusal test asserts that no `load/` entity and no `code/` fact was written.
- `ingest_accepts_a_healthy_scip_python_index`
- `ingest_refuses_scip_python_missing_a_tracked_py`
- `ingest_refuses_index_whose_digest_differs_from_predicate`
- `ingest_refuses_predicate_commit_not_equal_to_flag`
- `ingest_refuses_cert_sha_not_equal_to_predicate_commit`
- `ingest_refuses_a_cert_repo_that_is_not_the_origin`
- `ingest_refuses_indexer_mismatch`
- `ingest_refuses_unverified_bundle`
- `ingest_refuses_scip_python_without_bundle`

**T-py-fetch.** Each fails because no fetch script exists. They use a stub `gh`.
- `fetched_files_land_under_the_store_key`
- `a_fork_never_fetches_from_upstream`
- `no_build_or_fetch_script_calls_npm_pip_or_uv`

**Plan check.** Every ticket names its red tests. Each test reaches only its own ticket's code and that of the tickets it depends on:
- `--parts` and discovery are in 81dfr, and the script tests reach hypo3's T-build;
- the origin comparison reaches T-store;
- the stale rule reaches T-ingest;
- T-rs-impls' fixture comes from T-rs-check.

**Trial kit.** A round on director, with gopls keys and the kit's set-equality scoring (`docs/code-graph-trial/score.py:54`), can measure 81dfr. It starts with an arm that runs no agent: kos output scored against the keys, at no token cost. This is a diagnostic, not a gate. The kit cannot score Rust or Python, since its keys come from gopls only.

## 7. Rulings needed (director)

Each recommendation is valid until 2026-12-14; the architect re-checks it then.

- **R-py, which repository needs Python indexing.** Recommended: name one before T-py-ingest is built. Until then, design only.
- **R-cosign, cosign on fleet hosts.** May cosign be installed on fleet hosts, and how is its trusted root kept current offline? Installing it is the operator's act. Recommended: ask with R-py, since only Python needs it.
- **R-rs-host, who runs the read check on the corporate host.** Recommended: the corporate team's seat that reported the claim.
- **R-rs-grade, derived implementers.** Do derived implementers share `code/implements` under grade `compiler`? Recommended: decide after T-rs-check.
- **R5** was ruled by director on 2026-11-30: shell is a stated gap now (#237 section 9).
- Reported, not ruled here: kinu's toolchain 1.100.0 has no rust-src, and its rust-analyzer shim loops. Both are host matters for the operator.

## 8. Dissent and withdrawals

- Withdrawn: Evalyn's one load across languages (a load has one indexer), and Yara's request for a ruling on part refusal (the code already refuses the whole load).
- Casting (Orla): Foley in place of Batten for this ticket. Foley sat on call, in writing, on section 4.
