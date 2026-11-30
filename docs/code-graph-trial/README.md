# Code graph trial: kit

This kit lets another host rerun the trial that compared two ways of answering code questions about a Go repository: plain text search (the grep arm) and the kos fact store (the graph arm). It carries the method, the questions, the answer keys, the raw answers, the usage records and a scorer that rebuilds the result tables from those files alone. Results are in [RESULTS.md](RESULTS.md).

Run the scorer to see the three tables the trial produced:

```sh
python3 score.py --check     # Python 3, standard library only
```

`--check` compares the printed figures with `expected.tsv` and prints a `GAP` line for any that differ. It never alters a figure or the data to make them agree.

## What each arm got

One agent per task. Both arms were asked the same question about a checkout of one repository and told to write the answer to a file, one repo-relative path per line (rounds 2 and 3) or `path:line` per line (the interface questions of round 1), sorted, nothing else.

- Arm A, grep: `grep`, `find`, `cat`, `sed` and reading files. No `gopls`, `go`, `kos`, `guru` or other compiler or language-server tool.
- Arm B, graph: the same tools, plus the `kos facts refs` and `kos facts impls` commands, described in a note the agent reads first (`kos-note.md` for marvel, `kos-note-td.md` for ThreeDoors). The note names a fact store built from the exact commit under test.

The answer keys were made with `gopls`; the commands and positions for each key are in [method-notes.md](method-notes.md). The task files are in `tasks/`. They contain the variable `${KG}` where the original run had an absolute scratch path. Set `KG` to a folder you own and render a task with `sed "s#\${KG}#$KG#g" tasks/A-refs2-DaemonStop-1.md`. The repository checkouts go in `$KG/marvel` and `$KG/r-ThreeDoors/src`, the fact stores in `$KG/facts.db` and `$KG/r-ThreeDoors/facts.db`, and the answers in `$KG/ans`, `$KG/ans2` and `$KG/ans3`.

## Rounds

| Round | Repository and commit | Questions | Runs per question and arm |
|---|---|---|---|
| 1 | marvel, `cd536da18376033f7f413d0a9b8ba11f75dffd48` | 8: four "which files reference this symbol" and four "which types implement this interface" | 1 |
| 2 | marvel, same commit | 6 method names: DaemonStop, KeeperClose, ManagerDelete, SupervisorStart, TmuxInstanceKill, WatchClose | 2 |
| 3 | ThreeDoors, `7c1876ae77c7be2d6c199089eb0750fde942bd37` | 4 methods: HealthViewUpdate, MilestoneCheckerLoad, SearchViewUpdate, TaskValidate | 2 |

Fact stores were built with the kos build `alpha-20261128-165425-d7e6357` and `scip-go` 0.2.7, by the recipe in [docs/scip-ingest/indexing-recipe.md](../scip-ingest/indexing-recipe.md). `index-more.sh` is the loop that built the stores for the other repositories (ThreeDoors, director, sideshow, usher, kos). The source copies and fact stores themselves are not part of this kit.

One store did not build cleanly: the Go ingest of the director repository failed ("go list did not succeed", exit 1). Its modules are in `cmd/director-mcp` and `probe/leaf-fabric/fabtool`, with no `go.mod` at the root, and the loop runs `go list -json ./...` at the root. A rerun on a second host would likely fail the same way, so read that failure as a property of the repository layout and not of the host.

## How answers were scored

An answer is correct when the set of its non-empty lines equals the set of lines in the answer key (`truth/<question>.txt`). There is no partial credit: one missing or extra line makes the answer wrong. Order and duplicates do not matter.

## How usage was measured

`usage/round<N>.tsv` has one row per agent run: arm, question, run number (rounds 2 and 3), total tokens, turns, milliseconds. Rows are sorted by time, not by run order. `usage/baseline.txt` is one run of an agent that only replied "ready" (`tasks/null.md`): total tokens 87,422, one turn, 4,285 ms. Working tokens are the mean total of an arm's runs minus 87,422, so what remains is what the question and the tools added. The fraction is dropped. Time is the mean over an arm's runs, in seconds, rounded to one decimal.

## Gaps in this kit

- The agents' model was `sonnet`; the exact model identifier and the harness version were not recorded ([method-notes.md](method-notes.md)).
- The Round 1 task files were not saved as files. [method-notes.md](method-notes.md) gives the prompt text and the per-kind wording, but the exact wording of each of the eight questions was not kept beyond what it quotes. Rounds 2 and 3 task files are complete.
- The fact-store build for marvel is not in `index-more.sh`; it followed the same recipe.

## Contents

- `tasks/`: the 41 task files (rounds 2 and 3, both arms, plus `null.md`).
- `truth/`: the 18 answer keys.
- `answers/round1`, `round2`, `round3`: the 16, 24 and 16 raw answers, named `<arm>-<question>[-<run>].txt`.
- `usage/`: the three usage tables and the baseline.
- `method-notes.md`: the `gopls` commands behind each answer key, the Round 1 prompts, and what is known of the agents.
- `kos-note.md`, `kos-note-td.md`: what the graph arm read first.
- `index-more.sh`: building the fact stores.
- `score.py`, `expected.tsv`: the scorer and the figures it is checked against.
