Answer one code question about the Go repo checked out at ${KG}/r-ThreeDoors/src (read-only: change nothing in it).

Question: which files contain a reference to (a call or any other use of) the method (*core.MilestoneChecker).Load declared in internal/core/milestones.go? Include the declaring file itself. Do not count methods of the same name on other types.

First read ${KG}/kos-note-td.md. Tools allowed: the kos facts commands it describes, plus grep, find, cat, sed and reading files. Do not use gopls, go, guru or any other compiler or language-server tool.

Write your answer to ${KG}/ans3/B-td-MilestoneCheckerLoad-2.txt as one repo-relative file path per line, sorted, nothing else in the file. Then reply with one line: the number of entries.
