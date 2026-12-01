---
title: "Code graphs beyond token savings: what the evidence says, for and against"
date: 2026-12-01
status: citation-checked by a second seat; research only, nothing here is a decision
bibliography: references.bib
csl: chicago-author-date.csl
---

# Code graphs beyond token savings: what the evidence says, for and against

Part one of this survey (`docs/research/2026-11-30-code-graph-literature/report.md`) found that a code graph's published value for LLM agents is mostly a token story: small accuracy gains, savings only where one lookup replaces many reads. This part asks the question part one left open, whether a resolved index is better at finding, analysing and keeping track of code in ways search is not, and it reports the answer as the evidence gives it, including where the evidence runs the other way.

The short version: in the studies read, the clearest case for a resolved index is precision, not recall. Resolution removes false members that name matching adds (same-named and shadowed symbols), and across package ecosystems dependency-level matching is wrong far more often than right. But no resolved call graph measured against real execution is complete: every one misses edges through reflection, frameworks and dynamic dispatch, and a reference index leaves out comments and strings that a rename needs. Beyond lookup, a class-level static graph selected tests about as well as dynamic selection while a method-level one did not, and resolved dependencies made better input to architecture recovery, though recovery accuracy stayed low; graph centrality and tree-based clone detection did not hold up. An index's own answers are fixed for a fixed store, while agents vary run to run, but static analysers can vary too, and no study measures whether an agent using an index answers more consistently than one using grep. No study compares SCIP, LSIF, Kythe or Glean with grep head to head on the same questions.

## How this was done, and how far to trust it

- Four research streams, one per group of questions, each run by a model subagent with web access, read papers and operator documents in November 2026. Every figure below was read from the paper body, a table, a section or a quoted sentence, with the copy named in the stream notes (arXiv, the author's preprint, an institutional copy, or the publisher's open-access copy). A figure the streams could only see second-hand is either left out or marked UNVERIFIED.
- The streams read 96 rows from paper or document bodies. Eleven sources were not read because they are paywalled or the host refused automated access; they are listed at the end, and a question the evidence does not reach because of them is marked "not read (paywalled)", not "no evidence".
- An independent second seat then checked 196 claims against the source bodies: 155 confirmed, 36 corrected and folded into this revision, and 5 unreadable, of which 4 are sources listed as not read and 1 was then read from the author's preprint.
- The kos side rests on a static read of kos main at `a7875d49`, and the trial rounds published there in `docs/code-graph-trial/RESULTS.md` (rounds 1 to 3). Only published trial results are cited.
- Grades used throughout: **controlled study** (a measurement against a stated baseline on the same subjects), **industry report** (an operator's own published figures), **argued** (a claim with no measurement), **none**.

## 1. Does a resolved index find what search misses? (Q1)

**What the evidence shows.** There is no published head-to-head of a compiler-grade index against grep or embedding search on definition, reference, caller or implementer questions. The evidence is indirect, and it splits cleanly: resolution wins on precision, and it does not win on recall.

- **Precision, for resolution.** Tools that match calls by name add false members wherever names repeat. On Node.js modules, in a random sample of 240 of the 641 call edges found only by the name-matching Closure Compiler, 40 were true, against 149 of a sample of 179 of the 336 edges found only by the resolving ACG, and on a benchmark program Closure linked a call to other functions named `e` that were not the one in scope [@antal2018jscallgraphs, Section IV-B]. On five hand-built Python call graphs, PyCG reached 99.2 percent precision and 69.9 percent recall, against 74.4 and 20.6 for the name-level Pyan and 98.7 and 14.4 for Depends [@salis2021pycg, Table IV]. The one agent study is small (five functions and three rollouts, on one model in its Section 6.3 and repeated on three models in Section 6.4): with a language server, agents found references at precision 1.00 against 0.76 with grep, about a quarter of grep's hits being comments, strings or unrelated same-named symbols [@xu2026lspgrep, Section 6.3].
- **Recall, against the index.** The same agent study found recall the same, about 0.66, in every arm, which the author calls "an agent-thoroughness problem, not a retrieval one" [@xu2026lspgrep, Section 6.3], and the gain was zero on a repository with distinctive names [@xu2026lspgrep, Section 6.5]. Measured against execution, resolved call graphs miss edges: median recall 0.884 of reachable Java methods [@sui2020recall, Section 4.2], 21 to 67 percent recall for class-hierarchy tools on Android, where "the more precise the algorithm, the more unsound" [@samhi2024androidsoundness, Section 4.2], and 37.95 to 100 percent recall on Node.js packages [@chakraborty2024indirection, Table 3]. Even PyCG, the best tool in its own benchmark, missed about 30 percent of edges [@salis2021pycg, Table IV].
- **An older counterpoint.** In the 1998 study of nine C call-graph extractors, a lexical extractor did about as well as a syntactic one on one system (95 false and 206 missed edges against 90 and 243), and only one tool matched the compiler-based baseline on every system [@murphy1998callgraph, Section 3.1].

**The hard cases.**

| case | evidence | direction |
|---|---|---|
| shadowed and same-named functions | Closure's name matching links a call to other functions named `e` in other scopes [@antal2018jscallgraphs, Section IV-B] | for resolution |
| same-named symbols in agent search | about 24 percent of grep hits false [@xu2026lspgrep, Section 6.3]; grep precision 0.51 on one noisy repository [@xu2026lspgrep, Section 6.5] | for resolution, on precision only |
| interface and virtual dispatch | class-hierarchy graphs keep recall (81.1 to 93.1 percent) at edge precision under 1 percent on one program, a lower bound [@helm2024totalrecall, Table 5] | mixed: dispatch is handled by over-approximating |
| imports (re-exports and aliases not measured separately) | PyCG found all 14 import cases with no missed edges, Pyan 4 of 14 [@salis2021pycg, Table III]; no study found isolates re-exports or aliases | for resolution on imports, one benchmark; re-exports and aliases a gap |
| reflection | 78 percent of the 457 Java projects analysed use reflection that is harder to analyse and needs some form of reflection support in a static tool [@landman2017reflection, Section IV-B]; `Method.invoke` alone explains under 10 percent of misses, methods invoked by the JVM and dynamic allocations most [@sui2020recall, Section 4.5] | against the index |
| dependency injection and frameworks | without framework models, 14.48 percent of application methods reachable on average, 0.0 on one Spring application, against 58.04 with models [@antoniadis2020jackee, Section 5.1, Figure 4] | against an index without framework models |
| generated code | after manual configuration, the 77 of 198 reflective targets a tuned call graph still missed on one program were "related to code that is generated at runtime" [@reif2019judge, Section 4.5]; no study of build-time generated code (protobuf, ORM) was found | gap |

**Local evidence.** Two kos-side measurements, which show different things. A 2026-08 probe in kos's own graph found a live language server returned an implementation that a hand-built ripgrep answer missed because its author guessed the directory (a test double in another directory; a scoping error in that search, not a limit of text search), and returned 42 matches for a blast radius where grep returned 51; the finding counts the nine as false positives and classes eight of them (template strings, doc comments, a string literal and definition headers) (`_kos/findings/finding-kos-wre7-serena-live-lsp-baseline.md`; a nine-minute run on two repositories). Separately, the published trial rounds found no accuracy difference between the arms: each arm matched the keys in 27 of 28 runs, and the graph arm's one miss came from the indexer, `scip-go` dropping implementers in another package's test files (`docs/code-graph-trial/RESULTS.md`, Round 1).

**Grade:** controlled studies, mostly on call-graph tools rather than on agents; one small agent preprint. **Not read (no open copy reached):** the approximate call graphs for JavaScript IDE services that underlie ACG [@feldthaus2013acg].

## 2. Does the whole-set answer matter? (Q2)

**What the evidence shows.** No study builds the same exhaustive set (all callers, all implementers, unused exports) once with grep and once from an index and compares the errors. What exists is the error rate of sets built by static analysis, measured against manual or dynamic ground truth, and it runs both ways depending on which error the task punishes.

- **Dead code from a static graph carries false members**, because a missed edge makes live code look dead. An earlier static-only JavaScript dead-code analyser reached 56 percent precision and 49 percent recall [@malavolta2023jsdeadcode, Table 1]; the later tool, combining dynamic analysis with the TAJS static analyser, reached 82.5 and 97.2 percent on 39 applications [@malavolta2023jsdeadcode, Section 2.2.7], a different version and dataset. Of 15 answered pull requests removing unused Maven dependencies, 14 were merged; the rejection was a false positive from a reflective use [@sotovalero2021depclean, Section 5.3].
- **Whole-program call chains degrade sharply.** Scored by call chains from entry functions, where one false edge marks the rest of its chain false, PyCG's whole-program precision was 0.19 and recall 0.48, against 0.99 and 0.76 for exhaustive analysis of application code scored on sets of call relations, a change of scoring the paper says "magnified" the drop [@huang2023jarvis, Table V].
- **Rename, the classic all-references task, is reliable in a resolved Java engine:** Eclipse's Java rename failed on 92 of 81,713 tasks, its C rename on 598 of 10,652 [@gligoric2013refactoring, Figures 8 and 10]. Resolved engines still ship bugs that generated programs expose [@daniel2007refactoring, Figure 9]. These counts catch compile errors and exceptions, not silent misses.
- **Against the index for agent renames.** Grep-only agents passed 6 of 6 multi-file renames; agents with a language server passed 0.67 to 0.83 [@xu2026lspgrep, Section 6.7]. The one rename both language-server arms failed needed a change to a comment, which semantic references leave out by design. Six renames is a small sample.
- **No accuracy study was found** for unused-export detection, API-surface extraction or Python dead-code tools.

**Grade:** controlled studies of tools, not of agents, except one small preprint. **Not read (no open copy reached):** a multi-study investigation of dead code in Java [@romano2018deadcode] and a study of rapid type analysis for dead methods [@romano2018rta], either of which may change this answer.

## 3. Analysis beyond lookup (Q3)

**Regression test selection is the strongest controlled evidence: a class-level static graph was about as good as dynamic selection, and a method-level one was not.** Across 985 revisions of 22 Java projects, a static class-level dependency graph selected 29.4 percent of tests against 20.6 for dynamic file-level selection, yet ran end to end at about the same 62.5 to 68.2 percent of the time of running every test, and in 0.2 percent of revisions missed a test that dynamic selection picked. The method-level static call graph did so in 10.6 percent of revisions and took 695.3 percent of the time of running all tests [@legunsen2016staticrts, Section 4.2, Tables 2 and 3]. Those safety figures are measured against the dynamic tool's selection, not against tests known to fail. Dynamic analysis shows the same grain effect [@gligoric2015ekstazi, Figure 9]. Against the structural rule at scale: at Meta, selection by transitive build dependencies picks targets that pass "almost 99.9%" of the time, and a model trained on test history halved infrastructure cost while still reporting over 95 percent of individual test failures and over 99.9 percent of faulty changes [@machalica2019predictive, Sections I and III].

**Correction to part one.** Part one groups TestPrune with TDAD as tools that use "dependents of a change" to pick tests. On reading, TestPrune selects tests by LLM localization with each test file's import list in the prompt, then dynamic line coverage with greedy minimization, and uses no static dependency graph [@chen2026testprune, Sections 3.1.2 and 3.1.3], so it is not counted as graph evidence here. TDAD does score impact over its AST graph's call-chain and import edges, but links tests to code by naming convention, prefix and directory proximity [@alonso2026tdad, Sections 3.3 and 3.4], and reports no ablation that separates the graph's part from the naming links; it counts here as weak graph evidence. Their figures in part one are unchanged.

**Hubs and centrality as defect predictors did not hold up.** On Windows Server 2003, dependency-graph network measures found 60 percent of critical binaries against 30 percent for complexity metrics [@zimmermann2008network, Table 3]. A replication on three open-source systems found the advantage only under random splits; under forward-release and cross-project prediction, which match practical use, network measures did no better than eight code metrics [@premraj2011network, Sections VII and VIII]. Not read (paywalled): a study of network measures on small projects [@tosun2009network].

**Change coupling: history finds what structure does not, but much of it is not code structure.** History-based recommendation answered 66 percent of queries, and where it did, a correct next location was in its top three 70 percent of the time [@zimmermann2005rose, Section 7.4, Table 4]. On Eclipse, eight of nine tasks with recommendations had structurally dependent solutions; the surprising recommendations included cross-platform and XML files on Eclipse and cross-language files on Mozilla [@ying2004changehistory, Section 4.4]. In one hand-classified Java project, structural dependency explained 18.4 percent of joint changes, cross-cutting edits such as license headers 40.4 percent [@oliva2011origins, Table 7]. Part one's RIPPLE result (history found impact sites dependence coupling missed) stands. Not read (paywalled): the two head-to-head comparisons of history and structure for change propagation [@hassan2004changeprop; @oliva2015structural].

**Architecture recovery: resolved dependencies are better input, and still not good.** Recovery techniques scored about 9 points higher on the a2a metric with resolved symbol dependencies than with include lines, and 16.8 points higher with all symbol dependencies than with function calls alone; a plain directory-structure baseline beat every technique on two of five systems [@lutellier2017archrecovery, Sections 6.1, 6.2.1 and 6.4]. Reflexion-model conformance checking against a call graph has experience reports at a million-line scale, not effect sizes [@murphy1995reflexion, Section 4].

**Clone detection gains little from trees.** On BigCloneBench, the tree-based Deckard found 60 percent of exact clones against 100 for the best token tools, and no tool found semantic clones above 1 percent [@svajlenko2015bigclonebench, Table IV]. Two learned tree-based detectors fell from F1 0.96 on seen functionality to 0.42 (ASTNN) and 0.48 (TBCCD) on unseen [@liu2021clonegeneralize, Section I, Table I].

**Migrations at scale use the index, without a controlled comparison.** Both Google reports find sites through a code index and hand them to an LLM: one through Kythe references [@ziftci2025migrating, Section 3.1], the other through Code Search, Kythe and custom scripts [@nikolov2025googlemigrations, Section IV]. Time savings are developer estimates, and neither runs a controlled comparison; one compares qualitatively with its earlier regex-based approach [@ziftci2025migrating, Sections 4.3 and 5]. The second lists generic types, C++ macros and identifiers serialized as text as challenges that needed addressing [@nikolov2025googlemigrations, Section IV], and Guice wiring and renamed test flags among what site discovery missed [@nikolov2025googlemigrations, Sections VI and VII-A].

**Dependency cycles:** no evidence read. **Not read (paywalled or blocked):** the three empirical cycle studies [@oyetoyan2013cycles; @oyetoyan2015circular; @melton2007cycles]. This is a gap, not an absence.

**Grade:** controlled studies for test selection, defect prediction, architecture recovery and clones; controlled single-case and heuristic studies for change coupling; industry reports for migration and Meta's test selection; experience reports without effect sizes, one of them industrial, for conformance.

## 4. Navigation and edit accuracy, apart from cost (Q4)

**For: resolved information cuts the error it targets.** A language-server monitor in decoding raised the compile rate of repository Java completions from 52.4 to 65.4 percent for a small model and from 62.7 to 74.3 for a larger one [@agrawal2023mgd, Table 1]. Type-constrained decoding removed 31.6 to 88.2 percent of TypeScript synthesis compile errors [@mundler2025typeconstrained, Table 2]. A language-server completion engine raised compilable repair patches from 43.2 to 63.4 percent [@wei2023repilot, Table 4]. Project dependency information cut API hallucination from 59.7 to 75.6 percent down to 11.8 to 29.0 percent on a benchmark built from 98 GitHub repositories, with dependency information and dependency-constrained decoding together [@chen2025marin, Table 1]. The error is common: "cannot find symbol" is 67.9 to 86.5 percent of compile errors in LLM-written Java tests [@ouedraogo2026testgen, Table 10].

**Against: correctness moves much less, and plain retrieval sometimes matches.** Cutting compile errors by more than half raised synthesis pass@1 by only 0.3 to 8.0 percent relative, though repair rose by up to 86.7 percent relative [@mundler2025typeconstrained, Table 3]; 13.4 to 20.2 more points of compilable patches gave 1 to 6 more correct fixes [@wei2023repilot, Table 4]. Similar-code retrieval sometimes did as well or better. In one ablation removing retrieved code cost far more than removing type context [@pan2024catcoder, Table 7]. RepoCoder beat a tool approach built on the Jedi autocompletion engine with one of three models and lost with the other two [@wang2024toolgen, Table IV]. One study found static analysis in the prompt beat retrieval overall, while static analysis at decoding or post-processing did less well than retrieval [@liu2024stallplus, Section 5.3, Figure 4]. Retrieving resolved API signatures alone did no better than similar-code retrieval [@chen2025marin, Table 1]. Documentation retrieval for every call hurt well-known APIs by 17 to 39 points [@jain2024cloudapibench, Table 3]. Monitors cost time: 83 percent slower decoding [@agrawal2023mgd, Table 2].

**Gaps.** No study measures hallucinated symbols, wrong-receiver edits or unresolved-name failures for a current agent on repository tasks with and without a language server. The closest is SWE-agent's edit linter, which rejects undefined names together with syntax errors and was worth 3 resolve points, with no split [@yang2024sweagent, Table 3]. No study isolates the choice of the wrong definition among same-named symbols, the error that separates compiler-grade resolution from name matching. Most evidence uses 2023 to 2024 models of 34B parameters or fewer, and the gap between commercial and open models in package hallucination (5.2 against 21.7 percent) [@spracklen2025package, Section 5.1] may mean the benefit shrinks with stronger models; that is an inference here, not the paper's claim.

**Grade:** controlled studies, of completion, generation and repair, not of agents.

## 5. Determinism and auditability (Q5)

**For: agents disagree with themselves; an index need not.** Ten identical runs of the same agent configuration on SWE-bench Verified spread 2.2 to 6.0 points in resolution rate, temperature 0 did not remove the spread, and one agent that solved 34.4 percent of tasks on average solved only 15.5 percent in all five of five attempts [@bjarnason2026randomness, Table 1, Section 2.4]. For a model generating code, five identical requests produced no test case on which all five outputs agreed on 43.6 percent of one benchmark's problems, even at temperature 0 [@ouyang2024nondeterminism, Section 4.1.1, Table 5].

**Against: static analysers are less deterministic than assumed.** Eight of 12 popular static analysis tools, including the call-graph builders Soot, DOOP, OPAL and PyCG, gave different results across identical runs [@miao2025nondeterminism, Section I, Table V]. The effect is uneven: PyCG varied on 3 programs [@miao2025nondeterminism, Table VI], and on those, about half of its call-graph edges varied [@miao2025nondeterminism, Section IV.C, Figure 3].

**Answers fixed to a commit have little direct evidence.** Fixed-snapshot infrastructures argue reproducibility (eight researchers reproduced prior results on the first try [@dyer2013boa, Section V.C]; versioned maps over a large share of public version control, with "no guarantee it closely approximates the entirety" [@ma2021worldofcode, Section 10]), but measure ease of reuse, not decision quality. An outside user reported that agents on SWE-bench could read future repository state through `git log --all`, and the maintainers fixed it by stripping future history, a practical case for answers fixed to a commit [@swebench2025repostate]. An agent given past merged pull requests cut off at the task's creation time gained 2.8 to 6.2 points, though its baselines were single runs [@yin2026chronos, Table 4, Section 4.2]. Provenance appears in industry only as a cost: Glean's per-fact ownership tracking costs 2 to 3 percent at index time for Python ("in the noise" for Hack) and about 7 percent of database size [@marlow2022gleanincremental]. No study measures whether commit-pinned or provenance-carrying answers improve review or agent outcomes.

**Freshness cuts the other way at scale.** Google keeps "only one 'version'" of its daily cross-reference index, and its gap with the instant text index "is a source of rare but recurring issues" [@neubeck2020codesearch]. Glean's index "is perpetually out of date, perhaps by many hours" [@marlow2024glean].

No study measures whether an agent that uses an index answers more consistently than one that uses grep; that comparison, not a query against itself, is where an index's benefit to an agent would show.

**Grade:** controlled studies on the agent and analyser side; argued or industry cost lines on the index side.

## 6. Scale: monorepos and cross-repository references (Q6)

**Grep does not scale, but the first index at scale is a text index.** GitHub estimates brute-force ripgrep over its corpus at 0.01 queries per second, against an estimated upper bound of about 640 per host for its index [@clem2023githubcodesearch]. Google's Code Search indexes about 1.5 TB with a median commit-to-index latency under 10 seconds; its Kythe cross-reference index is rebuilt daily, each phase about as expensive as a full build, about six hours for Chromium in a distributed setup [@neubeck2020codesearch]. Developers' own questions are partly reference questions: reachability was 8.5 percent of one study's search intents, and "where" questions 18 percent ten years later [@sadowski2015codesearch, Table 1; @stolee2025codesearch, Table 3].

**Across repositories, resolution beats dependency-level matching by a wide margin.**

- For the top 10 Maven CVEs, package-level reachability flagged 786,921 versioned packages; function-level reachability found 4,485 actually using the vulnerable code, summing the columns of its Table IV [@mir2023transitivity, Section V.C], and only 1.2 percent of 1.1 million transitively affected projects use it [@mir2023transitivity, Section I].
- 86.1 percent of vulnerable Maven functions are reachable from no downstream project [@wu2023upstream, Section IV, Finding 1].
- On 12 Node.js applications, `npm audit` reached 24 percent precision; a call-graph scanner found all 8 true alarms and cut false positives by 81 percent [@nielsen2021jam, Section 7.2, Table 1].
- 22 of 30 outdated npm clients did not use the vulnerable function [@zapata2018smoother, Section III.C]. Usage was found there by a regular expression plus manual checks [@zapata2018smoother, Section III.B]; the paper does not evaluate that method's accuracy.

**Against: the resolved method has its own gaps and costs.** A call-based dependency network under-approximated in 7 of 34 hand-checked disagreements, and building it took 10 days on 4 servers [@hejderup2022prazi, Section 4, Tables 1 and 7]. A code-centric scanner could analyse 42 of 65 industrial Node.js applications [@chinthanet2020nodejs, Section 4]. Ecosystem call graphs are "very computationally expensive" [@mir2023transitivity, Section VI].

**Grade:** controlled studies for ecosystem reachability; industry reports for scale, including one industry-track case study [@chinthanet2020nodejs]. **Not read:** Potvin and Levenberg's monorepo paper [@potvin2016monorepo] (the publisher refused automated access) and a large enterprise comparison of code-centric and metadata scanning [@ponta2020steady] (paywalled).

## 7. Industry practice (Q7)

Operators publish numbers on format size, speed and latency, rarely on precision or coverage.

- **SCIP and LSIF.** SCIP indexes are about 4x smaller than LSIF gzipped, and replacing one indexer gave a 10x CI speedup; precision is stated, not measured [@geirsson2022scip].
- **Glean.** Queries in about a millisecond; the index is "perpetually out of date"; incremental cost is bounded by fan-out, not by the size of the change [@marlow2024glean].
- **Kythe.** Daily rebuilds at about a full build per phase [@neubeck2020codesearch]; the project's own overview is argued only [@kythe2026overview].
- **CodeQL.** A database is one language "at a particular point in time" [@github2026aboutcodeql]. CodeQL now scans without a build by default for several languages, enabled for over 90 percent of C# repositories without manual work, and with a success rate over 70 percent across over 10,000 C/C++ repositories in public preview, while its documentation says build-free mode "may produce less accurate results" [@github2024codeqlcsharp; @github2025codeqlcpp; @github2026codeqlbuildmodes]. That is an operator trading precision for coverage, with no accuracy figure published.
- **Search over index for LLM context.** Sourcegraph, which created SCIP, moved its assistant's context from embeddings to its search engine and does not name SCIP as a context source [@isken2024cody]. Its documentation states the trade plainly: search-based navigation can match "unrelated same-named symbols", while precise navigation across repositories needs compatible package identities and versions [@sourcegraph2026codenav].

**Grade:** industry reports and argued claims. No operator publishes a precision or recall figure for its resolved index.

## 8. Each benefit, its evidence, and kos at main

"kos at main" is from a static read of kos `a7875d49`: YES (built), PARTIAL, DESIGN (designed, not built), NO.

| benefit | evidence grade | what the evidence says | kos at main |
|---|---|---|---|
| fewer false members on same-named and shadowed symbols | controlled study | for: name matching adds many false edges (Q1) | YES: `refs` by SCIP symbol; an ambiguous name is refused with candidates |
| complete reference and caller sets | controlled study | against: every resolved graph misses edges (reflection, frameworks, dispatch); agents' recall unchanged (Q1, Q2) | PARTIAL: `callers`, `callees` and `impact` state `complete` or the cut; `refs`, `impls` and `dependents` state only truncation at the row limit; indexer gaps not stated |
| implementers through interfaces | controlled study (dispatch) | mixed: handled by over-approximating (Q1) | YES for Go; Rust implementers derived from symbol names at a lower grade |
| re-exports and aliases followed | none (imports measured, not re-exports or aliases) | gap (Q1) | NO |
| generated code handled | none | gap (Q1) | NO: indexed like any other file, not marked |
| renames that touch every occurrence | controlled study, small | against: a reference index leaves out comments and strings (Q2) | not applicable: kos is read-only |
| dead code and unused exports | controlled study | against static-only lists: missed edges make live code look dead; for: 14 of 15 answered pull requests removing unused dependencies found by a static tool were merged (Q2) | NO |
| API surface | none | gap (Q2) | NO: facts carry no visibility |
| static test selection | controlled study | class-level static selection about as good as dynamic selection (more tests selected, similar time, rare misses against the dynamic tool); method-level static selection worse than running every test; history-trained selection halved the cost of build-dependency selection at Meta, at a small recall loss (Q3) | PARTIAL: `impact` lists Go test files it reaches |
| defect prediction from hubs and centrality | controlled study (replication) | against: no advantage in realistic setups (Q3) | NO |
| change coupling | controlled study (single-case and heuristic) | history finds coupling structure does not, much of it non-code (Q3) | NO |
| architecture recovery and layering | controlled study (recovery); experience reports (conformance) | for as input quality, accuracy still low (Q3) | NO |
| dependency cycles | not read (paywalled or blocked) | unknown (Q3) | NO: walks stop on cycles but do not report them |
| clone detection | controlled study | against tree-based methods (Q3) | NO |
| fewer hallucinated or unresolved names | controlled study (completion, not agents) | for on the error, small on correctness; retrieval sometimes matches (Q4) | not applicable: kos answers lookups, it does not constrain decoding |
| the same answer every time | controlled study (agents and analysers each vary) | an index's own answers are fixed for a fixed store, but analysers can vary between builds; whether an agent using an index varies less than one using grep is not measured (Q5) | YES: sorted answers over a fixed store |
| answers as of a commit, version diffs | argued | little direct evidence (Q5) | YES: `as-of`, `diff`, `--at` |
| provenance | industry report (cost only) | no outcome evidence (Q5) | YES, per load (indexer, version, commit, grade), not per fact |
| staleness stated at read time | industry report | operators' indexes run hours behind (Q5, Q7) | PARTIAL: `refs`, `callers`, `callees` and `impact` name the load commit, `impls` and `dependents` only the store version; the tree-moved statement is design only |
| cross-repository references | controlled study | for resolution over package matching, by a wide margin (Q6) | PARTIAL: several repositories per store; `dependents` is package-level, which is the coarse method this evidence argues against; a symbol-level cross-repository join is not tested |
| search at monorepo scale | industry report | an index is required; the first index is a text index (Q6) | not measured |

## 9. Measurements kos could run

Each uses the trial harness's repositories and answer keys (`gopls`, per `docs/code-graph-trial/method-notes.md`) and needs no agent runs. Part one's recommendation 5 (score a name-matched tree-sitter graph against kos's `refs` and `impls` on the trial keys) and recommendation 2 (score `impact` for precision) are not repeated; the first measurement below adds a grep arm to recommendation 5's scoring.

1. **False and missed members, kos against grep, per question.** For each trial question, run kos `refs` or `impls`, and the grep an agent would run, and score both against the keys: false members, missed members, and which hard case each error falls in (same-named symbol, test file, comment or string). For `refs` the grep arm is `rg -w <name>` filtered to code files. For `impls` it is a method-set search, since a Go type implements an interface without naming it: a regular expression for receivers that define each of the interface's methods, of the kind the 2026-08 probe used, keeping the types that define all of them. Because the keys come from `gopls`, this tests the precision half of Q1's split directly; on recall it tests agreement with `gopls` (a missed member is one the keys hold and the arm does not), not recall against execution, which is how the Q1 studies measure recall.
2. **Indexer gaps in the whole set.** For each implementer and reference key, count members kos misses, grouped by cause: test files in another package (the Round 1 cause), generated files, build tags. Report the share per repository. This tells the operator whether a `complete` or untruncated answer is complete relative to the `gopls` keys. `gopls` loads one build configuration, by default the host's, so a member behind another build tag can be missing from the keys and from kos alike; to keep build tags as a cause class, build the keys under each tag set.
3. **Run-to-run agreement, like for like, and for the index itself.** From the answer files of rounds 2 and 3 in the kit, compare each arm's two answers per question as sets, the graph arm's pair against the grep arm's pair; this measures whether an agent's answers through kos vary less than through grep, with data already in the kit. Separately, build the store twice from the same commit and diff the facts; this tests the analyser-side risk in Q5, that the index itself is not reproducible.
4. **Symbol-level cross-repository join.** Load marvel and one repository that imports it into one store, and run `refs` on three exported marvel symbols. Count references found in the importing repository against `gopls` run there. The static read suggests a reference from another repository may not join its definition; this checks it before anything relies on it.

## 10. Not read

Listed so a reader does not take a gap for an absence; the operator may be able to obtain them.

- Romano, Vendome, Scanniello and Poshyvanyk, "A Multi-Study Investigation into Dead Code", TSE 2018, DOI 10.1109/TSE.2018.2842781 (an author copy is listed but refused the connection).
- Romano and Scanniello, rapid type analysis for dead methods in Java, SEAA 2018 (no open copy reached).
- Feldthaus, Schaefer, Sridharan, Dolby and Tip, approximate call graphs for JavaScript IDE services, ICSE 2013 (no open copy reached).
- Tosun, Turhan and Bener, network measures as defect indicators, PROMISE 2009, DOI 10.1145/1540438.1540446 (paywalled).
- Hassan and Holt, "Predicting change propagation in software systems", ICSM 2004, DOI 10.1109/ICSM.2004.1357812 (paywalled).
- Oliva and Gerosa, structural dependencies and change propagation, ISSRE 2015, DOI 10.1109/ISSRE.2015.7381818 (paywalled).
- Oyetoyan, Cruzes and Conradi, cyclic dependencies and defects, JSS 2013, DOI 10.1016/j.jss.2013.07.039 (paywalled).
- Oyetoyan, Falleri, Dietrich and Jezek, circular dependencies and change-proneness, SANER 2015, DOI 10.1109/SANER.2015.7081834 (open copy blocked by bot protection).
- Melton and Tempero, cycles among Java classes, EMSE 2007, DOI 10.1007/s10664-006-9033-1 (paywalled).
- Potvin and Levenberg, CACM 2016, DOI 10.1145/2854146 (publisher refused automated access).
- Ponta, Plate and Sabetta, EMSE 2020, DOI 10.1007/s10664-020-09830-x (paywalled).

## References
