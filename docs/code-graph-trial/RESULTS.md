# Code graph trial: results

On the three rounds below, the graph arm answered as accurately as the grep arm and used fewer working tokens and less time. The trial is small, so read the numbers as a first measurement and not a verdict. Two later rounds are at the end of this file. Both were inconclusive by the rule set in advance. In round 4 the dF interval lies above zero; the rule tests accuracy only against a margin, so this is reported and not claimed. Neither round showed the token saving the rule requires. In the change round every run passed in both arms. `python3 score.py --check` rebuilds every figure here from the files in this folder; the method is in [README.md](README.md).

## Round 1: marvel, 8 questions, 1 run each

| Arm | Correct |
|---|---|
| grep | 8 of 8 |
| graph | 7 of 8 |

The graph arm's miss is `impl-Adapter`: its answer listed 10 of the 13 implementing entries and left out `internal/session/launch_placement_test.go:13`, `internal/session/secrets_by_file_test.go:98` and `internal/session/token_file_test.go:40`. The three missing entries are all test files in one package. The known cause is in the indexer and not in kos: `scip-go` drops implementers that sit in test files of another package (upstream [scip-code/scip-go#312](https://github.com/scip-code/scip-go/pull/312), open at the time of writing, about a fallback when `types.Implements` fails across test-variant universes). A later check on another host reports that a full `scip-go` run plus one run per package, merged, gives 13 of 13 and 10 of 10 for the `Adapter` and `Driver` interface questions. That check is not part of this kit and was not rerun here.

## Round 2: marvel, 6 method names, 2 runs each (12 runs per arm)

| Arm | Correct | Working tokens (mean) | Time (mean) |
|---|---|---|---|
| grep | 12 of 12 | 10,159 | 23.5 s |
| graph | 12 of 12 | 3,951 | 17.0 s |

The graph arm used about 61 percent fewer working tokens and about 27 percent less time.

## Round 3: ThreeDoors, 4 methods, 2 runs each (8 runs per arm)

| Arm | Correct | Working tokens (mean) | Time (mean) |
|---|---|---|---|
| grep | 7 of 8 | 5,801 | 19.2 s |
| graph | 8 of 8 | 4,367 | 16.6 s |

The grep arm's miss is the second run of `td-SearchViewUpdate`: it left out `internal/tui/workflow_replay_test.go`. The graph arm used about 25 percent fewer working tokens and about 14 percent less time.

Working tokens are total tokens minus 87,422, the total of an agent that only replied "ready".

## What was shown

- Over 18 questions on 2 repositories (28 runs per arm), each arm matched the answer keys in 27 runs and missed once.
- In the two rounds with repeated runs, the graph arm used fewer working tokens and less time than the grep arm. The gap was larger on marvel (round 2) than on ThreeDoors (round 3).

## What was not shown

- A difference in accuracy. One miss per arm in 28 runs cannot separate them.
- That the saving holds on other repositories, other languages or other question types. Both repositories are Go, and every question asks for references to one symbol or implementers of one interface.
- The cost of building and keeping a fact store. The usage figures count the agent's runs only, not the indexing step.
- That the order of runs or the choice of questions did not favor one arm. The files do not record the run order.
- That the keys are right. They were produced with `gopls` (commands in [method-notes.md](method-notes.md)) and were not checked by a second tool.
- Anything about the Round 1 working tokens and time as a result. They are printed by the scorer from single runs, and no figure was reported for them.

## Later rounds: change round and round 4

Each of these two rounds is inconclusive by the rule set in advance. Neither supports a claim for the graph arm or against it.

Both rounds were decided by one rule, fixed before the first run. For each item, take the median over its runs of F1 (round 4) or the mean over its runs of the pass result (change round, so the item's pass rate), and the median over its runs of the tokens.
- The accuracy difference is the mean over items of the graph arm minus the grep arm: dF on median F1 for round 4, and dP on pass rate for the change round.
- The token ratio R is the geometric mean over items of the graph arm's median working tokens over the grep arm's. Working tokens are a run's total minus the median of its arm's 3 null runs.
- Intervals are two-level bootstrap 95% percentile intervals: 10,000 replicates, resampling items, then runs inside each item, then each arm's null runs.

The verdict:
- **Graph arm ahead** (round 4: "replicates"; change round: "kos helps") when both hold: the lower bound of the accuracy difference is at least the margin, and the upper bound of R is below 0.90.
- **Graph arm behind** ("does not replicate", "kos hurts") when either holds: the upper bound of the accuracy difference is below the margin, or the lower bound of R is at least 1.00.
- **Inconclusive** otherwise.
- The margin is -0.05 for round 4 and -0.10 for the change round.
- In words: the graph arm must be no worse on accuracy than the margin and must use at least 10% fewer working tokens with 95% confidence.
- R on raw totals is reported beside R on working tokens and does not decide. Both arms pay a fixed session overhead, which pulls raw-total R toward 1.

### Change round: Go code changes on three repositories, 6 items, 5 runs per arm

Six change tasks on three public repositories (C1 and C2 on marvel, C3 and C4 on ThreeDoors, C5 and C6 on sideshow), 5 runs per arm per item, 60 planned cells and 60 scored runs. All 60 runs passed, in both arms, so passing does not separate them. On code changes, the graph arm's mean working tokens were 4.9 percent higher than the grep arm's (kit mean working tokens: grep 415,290, graph 435,564).

The tables come from the change-round plan (sha256 `a066640556f1634efe24e07e6c1cb9747723ffae4b04520ddb068899149763f7`, not part of this kit), run with seed 20261130 and 10,000 bootstrap replicates, once with the audit exemption below (primary) and once without it (sensitivity). Tokens are counted with fix v4 (below). Columns: `n g/k` is runs for grep and graph, `pass g/k` the pass rate, `R raw` (raw bounds, not the decision figure) is the graph arm's median total tokens over the grep arm's, and `R working` is the same calculation on working tokens: each arm's median total minus the median of that arm's 3 null runs. The overall R raw and R working are geometric means of the per-item ratios. R on working tokens became the decision metric by a ruling of 2026-11-30T04:22:18Z, before the first run of either round; the draft design had named raw tokens. R on raw totals (raw bounds, not the decision figure) gives the same decision in both rounds; its lower bounds (0.764, 0.842, 0.803) are all below 1.00 and its upper bounds (1.253, 1.318, 1.318) are all above 0.90, in the order change round primary, change round sensitivity, round 4 ruled. The decision figure is the R working line in each change-round list below and the R working row of the round 4 table. The sign test counts, per item, whether the graph arm's accuracy beat the grep arm's (median F1 in round 4, pass rate in the change round); positive means the graph arm was ahead, ties count as not positive, and p is the one-sided binomial probability of at least that many positives out of all items. `dP` and `dF` are means over items of a graph-minus-grep difference: `dP` is the difference in pass rate (a run passes when the change builds and its tests pass), and `dF` is the difference in median F1 of the answer set against the answer key (F1 is the harmonic mean of precision and recall).

Primary: all 60 runs kept, class-only runs included (excluded by audit: grep 0, graph 0).

| Item | n g/k | pass g/k | median tokens grep | median tokens graph | R raw (not the decision figure) | R working |
|---|---|---|---|---|---|---|
| C1 | 5/5 | 1.0/1.0 | 529,143 | 412,455 | 0.779 | 0.765 |
| C2 | 5/5 | 1.0/1.0 | 285,143 | 382,896 | 1.343 | 1.326 |
| C3 | 5/5 | 1.0/1.0 | 1,423,853 | 1,686,097 | 1.184 | 1.18 |
| C4 | 5/5 | 1.0/1.0 | 80,712 | 96,487 | 1.195 | 1.123 |
| C5 | 5/5 | 1.0/1.0 | 188,234 | 163,372 | 0.868 | 0.828 |
| C6 | 5/5 | 1.0/1.0 | 130,189 | 96,700 | 0.743 | 0.678 |

- dP: 0.0, CI95 [0.0, 0.0].
- R raw (raw bounds, not the decision figure): 0.992, CI95 [0.764, 1.253]. R working: 0.954, CI95 [0.72, 1.221].
- Sign test: 0 positive, 6 ties, n 6, one-sided p 1.0 (ties counted as non-positive).
- Decision: inconclusive, margin -0.1. Kit mean working tokens: grep 415,290, graph 435,564 (graph 4.9 percent higher).

Sensitivity: the 7 class-only runs are excluded (grep 5, graph 2).

| Item | n g/k | pass g/k | median tokens grep | median tokens graph | R raw (not the decision figure) | R working |
|---|---|---|---|---|---|---|
| C1 | 2/4 | 1.0/1.0 | 305,168 | 386,750 | 1.267 | 1.251 |
| C2 | 4/4 | 1.0/1.0 | 263,084 | 329,360 | 1.252 | 1.232 |
| C3 | 5/5 | 1.0/1.0 | 1,423,853 | 1,686,097 | 1.184 | 1.18 |
| C4 | 5/5 | 1.0/1.0 | 80,712 | 96,487 | 1.195 | 1.123 |
| C5 | 5/5 | 1.0/1.0 | 188,234 | 163,372 | 0.868 | 0.828 |
| C6 | 4/5 | 1.0/1.0 | 128,808 | 96,700 | 0.751 | 0.686 |

- dP: 0.0, CI95 [0.0, 0.0].
- R raw (raw bounds, not the decision figure): 1.066, CI95 [0.842, 1.318]. R working: 1.025, CI95 [0.792, 1.29].
- Sign test: 0 positive, 6 ties, n 6, one-sided p 1.0 (ties counted as non-positive).
- Decision: inconclusive, margin -0.1. Kit mean working tokens: grep 407,633, graph 435,160 (graph 6.8 percent higher).

Two cautions from review of the sensitivity row:

- It drops more than the audit class. The 5 runs recounted under fix v4 (change-r2-C6-grep-1-a1, change-r2-C2-kos-2-a1, change-r2-C1-grep-2-a1, change-r2-C2-grep-3-a1, change-r2-C1-grep-5-a1) are all among the 7 class-only runs, so the sensitivity row drops every recounted run. It also drops every run that moved a `go test` to the background (6 runs: grep C1-grep-2, C1-grep-4, C1-grep-5, C6-grep-1; graph C1-kos-3, C2-kos-2; all 6 are among the 7). The seventh class-only run, C2-grep-3, read task output files, and the background-test check does not count a backgrounded `go test` for it.
- One recount moves a cell. C1-grep-2 had one result event; the run went on after it until the wall cap, and the 5 assistant messages that followed (176,677 tokens) are added from the stream. It was stopped by the wall-time cap (1201.1 s, 41 turns), and its end row says 390,288 tokens, which undercounts. The analysis counts 566,965 (the last result event plus trailing stream tokens). The whole stream totals 560,153. The C1 grep median over 5 runs is 529,143 with either recount (counted values 272,438, 337,898, 529,143, 566,965 and 663,857). With the end-row figure of 390,288 for that run alone, the median would be 390,288, so the recount matters for that cell. The primary row uses the recount.

### Audit rule and the exempted class

The audit flags runs that access paths outside their own checkout. One class, `cli-task-output-read`, covers a run reading its own clone, session or task output, and nothing wider. A ruling kept runs flagged only by that class in the primary and made the figure without them a sensitivity row. The class was chosen after seeing 2 flagged runs, one per arm. The full change round has 7 such runs, 5 grep and 2 graph. No run was flagged for any other access outside the checkout.

### Round 4: lookup

Round 4 has 12 lookup items (Q1 to Q4, Q6 and R1 to R7) on marvel, ThreeDoors and sideshow, with 5 runs per arm per item: 60 runs per arm, 120 planned. Each item is a refs question (which files reference a symbol) or an impls question (which types implement an interface). Q5 was replaced by R7 before the round, because its key had only 2 entries. The analysis used the same seed, 20261130, and 10,000 bootstrap replicates as the change round.

The headline is the "ruled" column below: decision inconclusive, margin -0.05. After two lookup runs were flagged on a quoted `//`, a ruling at 2026-11-30T06:19Z made the audit ignore tokens made only of slashes and allow `/dev/stdout`, `/dev/stderr` and `/dev/stdin`. It applies forward only, so round 4's ruled exclusions stand. A second ruling added one post hoc row under the current rules (the "current audit rules" column). It does not change the decision.

The round 4 table below, R7 pair row. The right-hand column is POST HOC: the lookup analysis rerun with the same seed and replicates on a scratch copy, with the audit regenerated under the current rules (analysis b86aa09f against the ruled analysis 623e43ef). The ruled audit and analysis were not touched.

| Measure | ruled (R7 pair excluded) | POST HOC: current audit rules (R7 pair in) |
|---|---|---|
| dF | 0.0277, CI95 [0.0010, 0.1779] | 0.0277, CI95 [0.0010, 0.1559] |
| R raw (raw bounds, not the decision figure) | 1.030, CI95 [0.803, 1.318] | 1.038, CI95 [0.807, 1.315] |
| R working | 0.912, CI95 [0.690, 1.209] | 0.920, CI95 [0.696, 1.204] |
| Sign test | 4 positive, 8 ties, n 12, p 0.927 | same |
| Kit mean working tokens grep / graph | 60,224 / 53,991, reduction 10.3% | 60,502 / 54,223, reduction 10.4% |
| Exact match grep / graph | 42 / 59 | 42 / 60 |
| Excluded by audit grep + graph | 1 + 1 | 0 + 0 |
| Refused attempts grep / graph | 1 / 1 | 1 / 0 |
| Decision | inconclusive, margin -0.05 | same |
| R7 cell alone | n 4/4, median tokens 70,415.5 / 72,931.5, R working 0.942 | n 5/5, median tokens 70,604 / 79,745, R working 1.044 |

Refused attempts are commands that reached outside the checkout and were blocked by the harness's permission rules before they ran, so they read nothing; they are counted and reported, not used to exclude a run. Exact match counts runs whose answer set equals the key set, out of the runs kept in that column.

### Multi-result runs and fix v4

Some runs emit more than one result event, and the end row counted only the last one, so their tokens were undercounted. Fix v4 sums every result event plus any trailing stream tokens. It passed review on two model families and was applied at analysis time, after the round. Five change-round runs were recounted (listed above).

### What these two rounds did not show

- A difference in accuracy: all 60 change-round runs passed in both arms.
- A token saving on code changes: the graph arm's mean working tokens were 4.9 percent higher in the primary row and 6.8 percent higher in the sensitivity row, and both confidence intervals include 1.
- A token difference on round 4 lookups by the rule set in advance: the decision is inconclusive, and the post hoc row does not change it.
