# Code graph trial: results

On the three rounds below, the graph arm answered as accurately as the grep arm and used fewer working tokens and less time. The trial is small, so read the numbers as a first measurement and not a verdict. `python3 score.py --check` rebuilds every figure here from the files in this folder; the method is in [README.md](README.md).

## Round 1: marvel, 8 questions, 1 run each

| Arm | Correct |
|---|---|
| grep | 8 of 8 |
| graph | 7 of 8 |

The graph arm's miss is `impl-Adapter`: its answer listed 10 of the 13 implementing entries and left out `internal/session/launch_placement_test.go:13`, `internal/session/secrets_by_file_test.go:98` and `internal/session/token_file_test.go:40`. The three missing entries are all test files in one package. The files do not say why.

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
- That the keys are right. They were produced with `gopls`, but the commands were not recorded (see the gaps in the README).
- Anything about the Round 1 working tokens and time as a result. They are printed by the scorer from single runs, and no figure was reported for them.
