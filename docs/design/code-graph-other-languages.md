# Code graph for more repository shapes and languages (aae-orc-81dfr)

**Date:** 2026-11-30
**Author:** team arcaven, role architect, on a director commission (I-895)
**Status:** design only, nothing built. Requirements are tagged `[P]` (provisional). Director ruled R-rs-host, R-rs-grade and R-cosign on 2026-11-30; R-py is with the operator, and R-rs-ingest is asked of director (section 7).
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
- The synthetic Rust fixture writes the implementation relationship itself (`tests/scip_ingest.rs:180-185`), so the suite cannot show what rust-analyzer writes. The count of 0 implementation relationships in the usher index from rust-analyzer 1.99.1 was measured on another host by the corporate team. It is cited here as reported, and director ruled that no seat re-measures it (2026-11-30). usher has 37 `impl ... for` lines, so the 0 is meaningful. kinu's rust-analyzer shim fails with `error: infinite recursion detected`, which is recorded with no fix now.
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

- `[P]` The count of 0 is taken as measured. What is not known is its cause: rust-analyzer writes no implementation relationship, or kos drops the ones it writes (kos keeps only `is_implementation` and drops local symbols, `scip_ingest.rs:264`, `:294-298`). The cause decides the source, so it is found before a source is chosen. Until then an answer states what its load measured, the implements count recorded in section 5, never a cause.
- `[P]` The cause check runs no indexer on a fleet host. A manual-dispatch CI job in kos, on ubuntu with rust-analyzer and rust-src at 1.99.1 and at stable, indexes a two-file trait fixture. It counts all relationships in the raw index against the `is_implementation` ones, and saves the index bytes as a golden fixture. It separates "rust-analyzer writes none" from "kos drops them". The same job also runs `tests/fixtures/go-impls/check.sh`, which no CI runs today.
- `[P]` Source order after the check:
  1. the ingest reads whatever relationship rust-analyzer does write. This is an ingest change, and #237 section 7 says the source is "Not an ingest fix", so option 1 differs from the contract and goes to director as a ruling with T-rs-check's result (below);
  2. otherwise, derive implementers from trait-impl symbols. Derived implementers are not compiler grade: they carry their own lower `prov/grade`, and the completeness statement names it (R-rs-grade, ruled). If T-rs-check shows the indexer can emit them, that path is compiler grade and wins;
  3. otherwise, use the trait reference in the impl header, which needs positions (aae-orc-l00v9);
  4. last, a syntactic source at a lower grade (a later question after R5).
- T-rs-check's result, for one fixture only (one trait, one implementer in another file; kos#248, open): rust-analyzer 1.99.1 and 1.100.1 each write 0 relationships of any kind, so the 0 comes from the indexer for this case, not from kos dropping them. The trait-impl symbol `circle/impl#[Circle][Shape]area().` is present in both indexes. On this fixture option 1 has nothing to read, and option 2 has its input. One fixture does not show this for every Rust construct.

## 4. Python, built in CI only

- `[P]` Design the health check and the binding now, and build them only after director names a repository that needs Python (ruling R-py). No fleet host runs npm, pip or uv. A test asserts that no build or fetch script calls them.
- `[P]` Health: the ingest gains a `scip-python` check beside the two that exist. Every tracked `.py` file needs a document, and the index must name an external standard-library symbol, as `names_std` does for Rust. The package name to check is not yet known.
- `[P]` Binding. The indexed repository's own workflow, on push to its default branch, writes `index.scip` and a predicate `{repo, commit, indexer, indexer_version, index_sha256}`. It writes a GitHub artifact attestation over the index bytes, with the predicate as a custom predicate type (R-cosign, ruled: no cosign install; `gh attestation verify`, which is on every host and already verifies marvel and kos releases). A bundle is required for a scip-python load. kos refuses before writing unless every comparison below holds:
  - the predicate `index_sha256` equals the digest of the index bytes;
  - the predicate `commit` equals `--commit` and equals the certificate's workflow sha;
  - the predicate `repo` equals the certificate's repo, and both equal the `owner/repo` of the origin kos resolves itself (hypo3 section 2), never the `--repo` flag;
  - the predicate `indexer` and `indexer_version` equal the index's `tool_info`;
  - the commit is the checkout's HEAD (hypo3 T-ingest).
- `[P]` The check is `gh attestation verify <index> --bundle <bundle> --repo <owner/repo> --signer-workflow <owner/repo>/<workflow path> --source-digest <commit> --source-ref refs/heads/<default> --predicate-type <the custom type> --format json`, with `--custom-trusted-root` where the host must verify offline. Each flag binds one comparison above: the subject digest binds the bytes (and the `tool_info` inside them), `--repo` the repo, `--signer-workflow` the workflow, and `--source-digest` the commit. kos then reads the predicate from the JSON output and compares the indexer and its version. Read from `gh attestation verify --help` (gh 2.104.0); no run was made. The architect finds nothing missing, so no cosign request goes to the operator. The trusted root file needs refreshing; how often is a build question for T-py-fetch.
- `[P]` gh sits behind a Verifier trait, with a fake in tests, after the shape of sideshow's release check (not its code). Two more `prov/` values record the bundle's sha256 and the signer identity.
- `[P]` Fetched files land under `<cache>/kos/facts/<key>/fetched/<commit>/<run-id>/`, only from the repository that origin names, so a fork never fetches upstream's. The fetch itself is not trusted: the run id in the path is a label, and the binding reads the commit from the signature.

## 4a. Shell

- `[P]` Shell has no SCIP indexer, so it is a stated gap, as director ruled under R5 (2026-11-30). An answer names tracked shell files as not covered, with a gap code in aae-orc-d4p4h's completeness statement. A syntactic fact source at a lower grade stays ruling R5.
- This section was added by the architect after the vote, from the ticket's own scope (it names shell). The party voted no shell item, because the brief did not raise one. It adds no ticket of its own: the gap code is d4p4h's.

## 5. What each load records about its coverage

- `[P]` Every load records `prov/implements_count`: the live `code/implements` facts for the repo after the load, never `report.added` (`scip_ingest.rs:816`), which counts only new facts and would read 0 on an unchanged refresh.
- How an answer words coverage is aae-orc-d4p4h's. Loads built before this field exists read as unrecorded until the next commit is built.

## 6. Tickets, edges and red tests

Six flat tickets, with no parent. aae-orc-81dfr keeps its id for Go below the root. The five new ones are a real later split of 81dfr (bd-hierarchy case 1). kos deletes merged branches, so a ticket that edits a file another ticket edits branches from main after that ticket merges, never stacked.

| Ticket | Scope | Depends on |
|---|---|---|
| aae-orc-81dfr | section 2 | hypo3 T-ingest (same file), hypo3 T-build (script test) |
| T-coverage-count (aae-orc-f6coi) | section 5 | hypo3 T-ingest (same function) |
| T-rs-check (aae-orc-sgnm6) | section 3, the CI job and golden fixture (director: build now) | |
| T-rs-impls (aae-orc-fpuaa) | section 3, the source | T-rs-check |
| T-py-ingest (aae-orc-sxaa9) | section 4, health and binding | hypo3 T-store (origin), hypo3 T-ingest; unbuilt until R-py |
| T-py-fetch (aae-orc-uk5jn) | section 4, the fetch | T-py-ingest, hypo3 T-build; unbuilt until R-py |

The new tickets were filed flat in bd on 2026-11-30, with their edges; the ids are in the table.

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

## 7. Rulings (director, 2026-11-30, 01M8NDTQBP)

Director ordered the three buildable tickets built (aae-orc-81dfr, T-coverage-count, T-rs-check).

- **R-rs-host. Ruled:** "T-rs-check's CI job and golden fixture are enough; no seat re-reads the usher store."
- **R-rs-grade. Ruled:** "implementers kos derives itself are not compiler grade; they carry their own lower prov/grade and the completeness statement names it. If T-rs-check shows the indexer can emit them, that path is compiler grade and wins."
- **R-cosign. Ruled:** "no cosign install. Have the design use `gh attestation verify` against the CI-built index's artifact attestation". Section 4 does, and finds nothing missing.
- **R-py. With the operator.** T-py-ingest and T-py-fetch stay unbuilt until it is ruled.
- **R5** was ruled by director on 2026-11-30: shell is a stated gap now (#237 section 9).
- **R-rs-ingest. Asked of director.** Source option 1 (section 3) is an ingest change, which #237 section 7 rules out ("Not an ingest fix"). Options: (a) drop option 1, so the order starts at derived trait-impl symbols; (b) keep option 1 as an amendment to #237 for an indexer that does write the relationship. Recommendation: (a), because T-rs-check found 0 relationships of any kind on its fixture (kos#248) while the trait-impl symbol is present. Valid until 2026-12-07; the architect re-checks it then, or sooner if T-rs-check widens past one fixture.
- Reported, not ruled here: kinu's toolchain 1.100.0 has no rust-src, and its rust-analyzer shim loops. Both are host matters for the operator.

## 8. Dissent and withdrawals

- Withdrawn: Evalyn's one load across languages (a load has one indexer), and Yara's request for a ruling on part refusal (the code already refuses the whole load).
- Casting (Orla): Foley in place of Batten for this ticket. Foley sat on call, in writing, on section 4.
