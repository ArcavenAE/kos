# Code graph store location and staleness (aae-orc-hypo3)

**Date:** 2026-11-30
**Author:** team arcaven, role architect, on a director commission (I-895)
**Status:** design only, nothing built. Requirements are tagged `[P]` (provisional). Director ruled R1a and R2a on 2026-11-30 (section 7).
**Contract:** ArcavenAE/kos#237, `docs/design/code-graph-read-surface.md` at `e92ce23c` (build chain B), section 5. This record plans that section; it does not change it.
**Method:** a 5ptdd party, closed in two rounds by a forced vote with no open split. The record is on kinu, under the orchestrator's `_bmad-output/party-mode/kos-code-graph-i895-5ptdd-2026-11-30/` (rounds 1 and 2, tally in `round-2/tally-hypo3.md`).

An agent that cannot tell whether a graph answer matches the tree it is working in checks the answer with grep, and that check costs what the graph saved. This record makes the store findable without `--db`, and makes every answer say which commit it describes and which files have moved since.

## 1. Premises, checked at kos `6fbcd25`

- Every action requires `--db`, and kos has no default location (`src/main.rs:282-290`).
- The read trailer carries query, name, at, count and truncated, but no commit (`src/facts/read.rs:148-153`). Each load records `prov/commit` on `load/<repo>@<at>` (`src/facts/scip_ingest.rs:337-352`).
- The ingest never compares `--commit` with the checkout. It runs `git ls-files` (`scip_ingest.rs:474`) and reads crate names from the working tree (`:417-447`), so the commit it records is the caller's word.
- The ingest reads the earlier facts outside its write transaction (`scip_ingest.rs:801-804` against `src/facts/mod.rs:195`). A write is refused only when it is behind the latest version (`mod.rs:367-377`). So two loads at one `--at` leave two live `prov/commit` values on one load entity, because `belongs_to` never ends a `prov/` fact (`scip_ingest.rs:362-369`).
- The ingest refuses a Rust index whose log has `can't load standard library` (`scip_ingest.rs:689-695`). The recipe gives missing `rust-src` as a cause that exits 0 (`docs/scip-ingest/indexing-recipe.md:104-106`). On kinu, usher pins toolchain 1.100.0 and that toolchain has no `lib/rustlib/src`, so this cause fires on every run. The ticket's notes carry a second cause, reported from the corporate trial and not verified here: one rust-analyzer build was refused with that line while another index was building at the same time, and a plain retry passed. The design covers both causes: a preflight for the first, and a lock plus one retry for the second.
- Stock macOS has no `flock(1)`. A kernel lock held on a shell file descriptor through perl works there: a second taker was refused, measured on kinu.
- Staleness by git is cheap at this size. On marvel (1,927 tracked files), `git diff --name-only HEAD~200 --` took 0.12 s and `git status --porcelain --untracked-files=no` took 0.01 s. The untracked-file count is not yet timed.

## 2. Where a store lives

- `[P]` kos alone resolves the default path, through `kos facts where [--checkout DIR]`. It prints the path and the key and creates nothing. The build script asks kos and never computes a key. This verb runs no indexer, so ruling R1 holds; Director confirmed that reading (R1a).
- `[P]` The base is `dirs_next::cache_dir()`. dirs-next 2.0.0 is already a dependency (`Cargo.lock`; used today only for `data_dir()`, `src/orient.rs:1348`).
- `[P]` The key comes from `origin`, normalized to `host/owner/repo`: scheme, `user@`, a default port, a trailing `/` and `.git` are dropped; the scp form `host:o/r` becomes `host/o/r`; only the host is lowercased. A key with `..` or an empty part is refused. The store is `<cache>/kos/facts/<host>_<owner>_<repo>-<first 12 hex of sha256(normalized)>/facts.db`. The hash keeps two remotes whose slugs match apart.
- `[P]` A checkout with no remote is refused, with a hint to pass `--db`. A path key would quietly start a second store when the directory moves. Director ruled this (R2a).
- `[P]` A fork has its own `origin`, so it has its own store, and `upstream` is never read. Two clones or worktrees of one remote share one store; section 4 says how each reads its own commit.
- `[P]` `--db` always wins, on reads and on the ingest. No environment variable sets the store.

## 3. The ingest states the truth

- `[P]` The ingest refuses a `--checkout` whose `HEAD` is not `--commit`, and one whose tracked files differ from `HEAD`.
- `[P]` `--at` becomes optional and defaults to latest plus one. The ingest reads the earlier facts and chooses the version inside its write transaction.
- `[P]` An explicit `--at` that already holds a load for this repo is refused. The lock in section 5 covers the script, not a hand run.

## 4. Every answer says what it was built at

- `[P]` A read uses the newest load whose `prov/commit` equals the checkout's `HEAD`. If no load matches, it uses the newest load at or below the read version and says the tree moved. An explicit `--at` reads that version and states that version's load commit. A load that holds two commits (written before section 3) is stated `unchecked` and names both.
- `[P]` The checkout is `--checkout`, or the working directory when it is a git checkout. Per read: `git rev-parse HEAD`; `git cat-file -e <commit>`; `git diff --name-only <commit> --` for tracked changes, which covers both a moved `HEAD` and uncommitted edits; and a count of untracked, non-ignored files.
- `[P]` The words come from a closed set. The text form is one `built` line; the JSON form is a `built` object `{commit, head, tree, changed[], changed_count, untracked_count}`, where `tree` is one of `current`, `moved`, `dirty` or `unchecked`. `unchecked` always carries its reason: the commit is not in this clone, there is no checkout, or the load holds two commits. `changed[]` is capped and `changed_count` is the total. A result row from a changed file carries `stale: true`. No answer says "may", "possibly" or "check if unsure"; the trial's usage note said the last of these (`docs/code-graph-trial/kos-note.md:5`).
- As built, the whole repository is compared, and the ingest records the indexed directory (`prov/dir`) so rows are matched against it; a load without it is `unchecked`. A store of several repos gets a statement for each, the checkout's first. A changed submodule is listed once by its path, meaning its checked-out commit or files differ, and rows inside it are stale. A read goes back to an older load only when that moves no other repo back.
- This statement is provisional. d4p4h may move or rename it, so it does not become d4p4h's contract by default (casting condition).

## 5. One script builds or refreshes a store

- `[P]` `scripts/kos-facts-build.sh [--db PATH] [CHECKOUT]` builds from a scratch `git clone --shared` at `HEAD`. The source tree is never written, a dirty tree does not matter, and the build output names the dirty files. The commit it records is true by construction.
- `[P]` The recipe is picked from the manifests tracked at that commit. A root `Cargo.toml` selects the Rust recipe; a root `go.mod` selects `scripts/scip-go-index.sh`. A repo with both, with Go modules only below the root, or with neither is refused, naming aae-orc-81dfr. A refresh at the commit already loaded adds no version.
- `[P]` One lock per host and user, `<cache>/kos/locks/index.lock`, is a kernel flock held on a file descriptor for the whole run: every indexer and the ingest. A killed holder frees it, so there is no stale-lock state. Indexers run with that descriptor closed (`9>&-`), so a child left running holds nothing.
- `[P]` Rust order: preflight, then lock, then at most one retry. The preflight reads `~/.rustup/toolchains` directly, for both the checkout's pinned toolchain and the one that supplies rust-analyzer. It never calls a rustup proxy, which could install a toolchain. A toolchain without `lib/rustlib/src` is refused by name. The retry runs once, only after the preflight passed, only on the `can't load standard library` refusal, and only under the lock.
- `[P]` Retry and lock lines go to the build output, never into a read answer. A failed ingest writes nothing a read could see (`scip_ingest.rs:52-53`). The ticket asks that the retry be stated "in the answer". This record reads that as the build command's answer, its output. Putting it in read answers too would need a seventh provenance value; that was weighed and left out. The line forms:
  - `waiting for the indexer lock (<path>)`
  - `rust-analyzer logged "can't load standard library"; ran it once more holding the host indexer lock; the second run was healthy`
  - on a second failure: `GAP: ... twice, the second time holding the host indexer lock; check that the toolchain has rust-src`
  - on a refused preflight: `toolchain <name> (from rust-toolchain.toml) has no rust-src; index not built`

## 6. Tickets, edges and red tests

Four flat tickets, with no parent. aae-orc-hypo3 keeps its id for the answer statement, so the edge d4p4h to hypo3 in #237 section 8 still holds. The three new tickets are a real later split of hypo3 (bd-hierarchy case 1) and are filed flat.

| Ticket | Scope | Depends on |
|---|---|---|
| T-store (aae-orc-mwws7) | section 2: the resolver, `where`, default reads and ingest | |
| T-ingest (aae-orc-b6eqp) | section 3: the HEAD and tree checks, optional `--at`, version chosen in the transaction | |
| aae-orc-hypo3 | section 4: the answer statement | T-store, T-ingest |
| T-build (aae-orc-5q52m) | section 5: the script, lock, preflight and retry | T-store, T-ingest |

The new tickets were filed flat in bd on 2026-11-30, with their edges; the ids are in the table.

All tests are cargo integration tests that drive the real binary through `CARGO_BIN_EXE_kos` in a tempdir, as `tests/facts_cli.rs:17-18` and `tests/facts_read.rs:17-18` do. CI runs `cargo test --all-targets` (`.github/workflows/ci.yml:87-107`) and has no Go, rust-analyzer or scip-go, so the script tests put stub indexers first on `PATH`. A stub copies a fixture index built by the existing `index()` helper (`tests/scip_ingest.rs:112`). Every test helper that reads runs from its tempdir and clears `GIT_DIR`, `GIT_WORK_TREE` and `GIT_INDEX_FILE`, as `tests/scip_ingest.rs:291-294` does. Today `tests/facts_read.rs:17-22` sets no working directory, so a read would see the kos clone itself.

**T-store.** Every test fails today because `--db` is required (`src/main.rs:289-290`) and no resolver exists.
- `without_db_reads_and_ingests_use_the_default_store_for_the_remote` (this inverts `tests/facts_cli.rs:411-417`, on purpose, said in the PR)
- `the_default_store_is_never_inside_the_working_tree`
- `a_checkout_with_no_remote_is_refused_with_a_hint_naming_db`
- `store_key_scp_and_https_agree`, and a table test of the normalization cases (https, scp, `user@`, port, `.git`, trailing `/`, host case)
- `store_key_refuses_dotdot_and_empty_parts`
- `where_prints_the_path_and_key_and_creates_nothing`
- `a_fork_and_its_upstream_get_different_stores`
- `db_still_overrides_the_default` (a guard, green today)

**T-ingest.** Each fails today because the ingest runs no HEAD check and `--at` is required (`src/main.rs:306-308`). The fixture helper (`tests/scip_ingest.rs:300-301`) commits once per load and passes its own HEAD, so the 53 call sites change in one place.
- `ingest_refuses_commit_not_checkout_head`
- `ingest_refuses_a_checkout_whose_tracked_files_differ_from_head`
- `without_at_the_ingest_loads_at_latest_plus_one`
- `a_second_load_at_an_existing_version_is_refused` (two loads at one version leave two commits today, section 1)

**aae-orc-hypo3.** Each fails today because the trailer has no commit (`read.rs:148-153`), rows are bare paths (`:158-160`), and `read.rs` runs no git.
- `every_answer_states_the_commit_its_store_was_built_at` (refs, impls and dependents; JSON and text)
- `an_at_between_two_loads_states_the_earlier_loads_commit`
- `an_answer_says_the_tree_moved_past_its_store` (asserts `tree` = moved, then dirty)
- `a_row_whose_file_changed_since_the_store_commit_is_marked_stale`
- `two_clones_share_a_store_and_each_reads_its_own_commit`
- `refs_names_the_changed_files_capped_with_the_total`
- `a_store_commit_absent_from_this_clone_says_unchecked`
- `outside_a_checkout_the_answer_says_unchecked_no_checkout`
- `a_load_with_two_commits_is_stated_unchecked`
- `answer_words_are_from_the_closed_set`

**T-build.** Each fails today because `scripts/` holds no build script.
- `build_loads_at_head_with_the_checkouts_commit`
- `refresh_adds_a_version_and_the_old_one_stays_readable`
- `a_refresh_at_the_same_commit_adds_no_version`
- `a_dirty_tree_builds_head_and_says_so`
- `a_std_refusal_after_preflight_passed_is_retried_once` (with a variant: refused twice gives the GAP line, and a refused preflight gives no retry)
- `build_refuses_a_toolchain_without_rust_src` (a fake `~/.rustup/toolchains/<pin>` under a test HOME)
- `preflight_never_installs_a_toolchain`
- `two_builds_on_one_host_never_overlap`
- `a_killed_build_frees_the_lock`
- `indexer_children_do_not_hold_the_lock`
- `a_go_and_rust_repo_is_refused_naming_81dfr`
- The lock tests check for perl first and fail by name without it. A real-indexer run stays a manual check, on a host where rust-analyzer works.

**Plan check.** Every ticket names its red tests. Each test reaches only code in its own ticket or in the tickets it depends on:
- hypo3's tests need a default store (T-store) and loads that record a true commit (T-ingest);
- T-build's tests call the ingest without `--db` (T-store) and without `--at` (T-ingest).
No test needs a later ticket.

**Trial kit.** The kit cannot score this ticket. Every round used one fixed commit (`docs/code-graph-trial/README.md:24-28`), and `score.py` compares answer lines by set equality (`score.py:54`). Whether the `built` statement stops the grep check is d4p4h's claim, so the moved-tree round (round 4) and a tool-call column in `usage/` go into d4p4h's acceptance.

## 7. Rulings (director, 2026-11-30)

Director ruled both on 2026-11-30 (01M8NDH62X) and confirmed the flat split.

- **R1a, `kos facts where`. Ruled:** "yes. `kos facts where` runs no indexer, so it is inside R1; one resolver in kos, and the script asks it."
- **R2a, a checkout with no remote. Ruled:** "refuse with a hint naming --db, as recommended."

## 8. Dissent

- V9 method (Evalyn): read the sysroot through a stub-able `rustc`. The design reads the toolchain directory instead, because a proxy call can install.
- Casting (Orla): seat Foley in place of Batten for 81dfr. Casting (Bex): bench Yara. Both are in the casting ruling.
