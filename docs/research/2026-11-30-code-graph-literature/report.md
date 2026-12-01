---
title: "Code graphs for LLM agents: what the literature says, and what it means for kos"
date: 2026-11-30
status: draft for review; research only, nothing here is a decision
bibliography: references.bib
csl: chicago-author-date.csl
---

# Code graphs for LLM agents: what the literature says, and what it means for kos

kos now holds a SCIP-derived code graph that agents query in place of grep, and the next choices about it (what an answer prints, which verbs to add, how fresh it must be) are cheaper to make against published evidence than to discover by trial. This report surveys 66 papers on code graphs used by LLM agents, maps them onto what kos does today, and ranks what to build, what to measure, and what to leave alone.

The short version: published gains from adding a graph to an agent are real but small (about 2 to 3 points of resolve rate on SWE-bench Lite), they usually cost more tokens, not fewer, and they shrink as models get stronger. The papers that save tokens do it by replacing reads: one precise lookup, pruning what a read returns, a signature in place of a body, or an initial view that shortens exploration. That is the direction kos is already taking, and the literature gives reasons to go further on three points (a bounded answer in place of a dump, ranked and capped impact answers, and an early test of signatures in outline) and to hold back on two (multi-hop dumps and a larger tool surface).

Operator ask I-898. Written by team arcaven, role research-supervisor, with a kos inventory from the team's architect. Sources read 2026-11-30.

## How this was done, and how far to trust it

- Three literature streams ran in parallel, one model subagent each: navigation and retrieval, how a graph is consumed in context, and edit planning with maintenance. Each subagent opened the papers it cites, but its fetch tool can return a model summary of a long page in place of the verbatim text, so the first read was not enough on its own.
- Every citation was then checked independently by two other seats, from the paper body (venue, year, link, benchmark, baseline, effect), in two parts covering 117 rows: 79 VERIFIED, 34 CORRECTED and 4 UNVERIFIED. Every correction is folded in below. Of the four UNVERIFIED, one claim was re-sourced to the paper it came from (RepoAtlas, Table 2, read verbatim), one was reworded to the paper's own terms (AllianceCoder), and two stay marked UNVERIFIED in the text (the model behind one Lin et al. comparison, and CodePlan's FSE-version figure).
- An earlier second read of five preprints had already found that one paper's first-read figures were not in the paper (Bellam); its figures here are the citation check's.
- Venues were checked on the paper or the proceedings page where possible. Preprints are labeled as preprints. Several papers are 2026 arXiv preprints with no review yet.
- Most of the evidence is Python and SWE-bench derived, and some of it predates the strongest current models. Where that limits a conclusion, the text says so.
- The kos side rests on the architect's static read of kos main at `86d682ef` (after #254), the four `docs/design/code-graph-*.md` records, and trial rounds 1 to 3 in `docs/code-graph-trial/`. Only published trial results are cited.

## 1. The survey

### 1.1 Navigation and retrieval: finding the code to look at

| Work | Venue | Graph and use | Benchmark, baseline | Effect |
|---|---|---|---|---|
| RepoGraph [@ouyang2025repograph] | ICLR 2025 | tree-sitter line graph, def/ref and contain edges; k-hop ego graph flattened into the prompt or exposed as a search action | SWE-bench Lite, four frameworks with and without | +2.0 to +2.7 resolved points (Table 2), at +6 to +31 percent cost (tokens +4 to +32 percent); a 2-hop flattened context scored 26.00, below the 27.33 of Agentless on GPT-4o without the graph (Tables 2 and 4) |
| LocAgent [@chen2025locagent] | ACL 2025 | heterogeneous graph (contain, import, invoke, inherit) with search and traverse tools | SWE-bench Lite, Loc-Bench | ablation (Table 6): removing keyword search costs about 18 function points, removing traversal about 5.5 |
| CodexGraph [@liu2025codexgraph] | NAACL 2025 | graph database queried by the model in a query language | SWE-bench Lite, CrossCodeEval | ties AutoCodeRover with GPT-4o; below it with open models; with Qwen2-72B below no retrieval (5.00 vs 8.20 EM) |
| AutoCodeRover [@zhang2024autocoderover] | ISSTA 2024 | AST search APIs (class, method, code search) | SWE-bench Lite | about 0.43 USD per instance; symbol search with no graph edges |
| Agentless [@xia2025agentless] | FSE 2025 | no graph; tree, then file skeletons, then code | SWE-bench Lite | skeletons beat full files for choosing elements, 58.33 vs 53.67 percent at about one seventh the cost (Table 2) |
| SWE-agent [@yang2024sweagent] | NeurIPS 2024 | text search interface, no graph | SWE-bench Lite | a search interface that returned many matches one at a time scored below no search at all (Table 3) |
| SweRank [@reddy2025swerank] | ICLR 2026 | no graph; embedding retriever and LLM reranker | SWE-bench Lite, LocBench | function Acc@10 86.13 and 88.69 against 77.37 for LocAgent on Claude-3.5 (Table 1), at about 1/44 to 1/60 of that configuration's cost per instance (Table 5); against LocAgent on a fine-tuned Qwen the cost ratio is about 1/3 to 1/8 |
| KGCompass [@yang2025kgcompass] | preprint 2025 | repository plus issue knowledge graph; entity paths in the prompt | SWE-bench Lite | entity paths add 6 to 11 resolved instances on top of graph-ranked candidates (Table 6) |
| OrcaLoca [@yu2025orcaloca] | ICML 2025 | priority-scheduled actions, distance-pruned context | SWE-bench Lite | distance pruning adds about 4 points of function match on 93 instances |
| RepoNavigator [@zhang2025reponavigator] | ICML 2026 | one `jump` tool backed by the Pyright language server; RL-trained | SWE-bench Verified, Pro | one tool scored 24.28 function IoU against 13.71 with four tools (Table 4); 2.68k tokens per instance against 48.86k for LocAgent (Table 9) |
| Lin et al. [@lin2026anchoring] | ISSTA 2026 (as stated on the paper) | offline call graph written into source comments so grep finds it | SWE-bench Lite and Verified | a grep-first agent beat LocAgent 0.832 vs 0.595 Func@5 (Table 1; model for that comparison not named, UNVERIFIED); the Anchor-Topo variant added +2.2 points Func@5 on Lite (McNemar p = 0.041; +1.2 on Verified) at about 10 percent more input tokens (Tables 2, 3); the denser and inverse-only variants cost 30 to 39 percent more on Lite for no further gain, and the inverse-only one scored below baseline there; inverse-only links matched or slightly beat the other variants on hub-heavy Verified repositories, +0.2 points Func@5 at the same input tokens as Anchor-Topo (Section 5.3) |
| ARISE [@seddik2026arise] | preprint 2026 | structural tiers including intra-procedural data flow | SWE-bench Lite | +1.7 points for the structural tier (Table 2); with a stronger model, ARISE adds 0.7 to SWE-agent and subtracts 4.3 inside AutoCodeRover, and RepoGraph adds 0.0 to SWE-agent (Table 4) |
| Bellam [@bellam2026smallagents] | preprint 2026, pre-registered | grep, embedding, graph-tool and combined arms; small models 0.6B to 32B | 500 tasks from the SWE-bench test split outside Verified (Verified was the development set) | Qwen3-32B function Acc@10 G 0.289, E 0.321, T 0.306, ET 0.314 (Tables 1 and 10); at Gemma 4 12B the embedding and graph arms fell below grep (Table 10) |

Also read: CoSIL [@jiang2025cosil], LingmaAgent [@ma2024lingmaagent], MarsCode Agent [@liu2024marscode] and CGM [@tao2025cgm] on localization; BugCerberus [@chang2026bugcerberus]; CodeNav [@gupta2024codenav], which uses a search index and no graph; and RepoHyper [@phan2024repohyper], GraphCoder [@liu2024graphcoder] and GraphCodeAgent [@li2025graphcodeagent], which target completion or generation, not localization. The larger graph gains in this group come with open mid-size or fine-tuned models: BugCerberus (three fine-tuned 8B models) gained 5.0 points of function Top-1 over the best baseline on SWE-bench Lite (Table I), and training-free CoSIL gained 1.6 to 18.6 points of function Top-1, most at 14B and 32B (Tables II, III).

What the navigation papers show, taken together:

- **The entry point matters more than the edges.** Keyword or embedding search finds the first anchor; the graph helps a little from there. LocAgent's own ablation and SweRank both point this way.
- **Definition lookup is the core primitive.** One precise jump beat a tool kit in RepoNavigator, and AutoCodeRover's symbol search matched richer graph agents.
- **More context near the anchor helps; more hops hurt.** RepoGraph's 2-hop dump fell below the same framework without the graph, and OrcaLoca and KGCompass gained by pruning and by showing the path.
- **Gains shrink with stronger models.** ARISE loses its margin with a stronger model, and a grep-first agent on a current model beat LocAgent outright. With open models, a graph database queried by the model can fall below no retrieval at all (CodexGraph).
- **Open gap:** no paper compares compiler-grade resolution (SCIP, LSIF, Kythe) with the name-matched tree-sitter graphs that nearly all of them use. The closest is RepoNavigator, which used a language server and did well.

### 1.2 Consumption: what goes into the context, at what grain, at what cost

| Work | Venue | What is serialized | Effect |
|---|---|---|---|
| RepoExec [@lehai2025repoexec] | Findings of NAACL 2025 | signatures only vs full bodies of a target function's dependencies, for completing it | signatures at 49 percent of the tokens (Table 1) kept 78 to 97 percent of full-body pass@1 across 13 models (Table 4) |
| AllianceCoder [@gu2025whattoretrieve] | preprint 2025 | invoked APIs (an oracle condition: every API the target calls is assumed known), current-file context, similar code | current-file context plus the invoked APIs was the best mix in all four settings; similar-code snippets hurt (Table 2) |
| Talk like a Graph [@fatemi2024talklikegraph] | ICLR 2024 | many text encodings of the same graph | encoding moved accuracy by tens of points on graph questions; per-node neighbor lists beat edge lists on node questions, 53.8 vs 19.8 (Table 1) |
| LocAgent format ablation [@chen2025locagent] | ACL 2025 | tree, JSON, DOT, edge rows, incident lists | indented tree led file Acc@1 (Table 9, n = 37) |
| Repoformer [@wu2024repoformer] | ICML 2024 | selective retrieval | retrieval helps 20 percent or fewer of instances and harms about 20 percent; skipping it where it does not help saves up to 69 percent of latency at about 1 point of edit similarity, or about 28 percent with no loss (Section 5.1, Table 3) |
| RepoAtlas [@zhang2026repoatlas] | preprint 2026 | budgeted repository view, a rendered image plus a text index (15 nodes, 20 edges) | against mini-SWE-agent, 8.6 percent fewer input tokens on average and +2.3 to +4.4 points (Table 2); removing the budget lost 3.3 points at nearly unchanged tokens, and the paper credits its saving to a guaranteed initial view that shortens exploration (Sections 5.2, 5.3, Table 3) |
| SWE-Pruner [@wang2026swepruner] | preprint 2026 | goal-conditioned line pruning of reads | reads were 67.5 to 76.1 percent of agent tokens, depending on the model (Figures 2 and 5); pruning cut 23 to 38 percent of tokens while resolve rate rose 1.2 to 1.4 points (Table 1, v4) |
| How Do AI Agents Spend Your Money? [@bai2026agentsspend] | preprint 2026 | trajectory analysis | for the higher-cost models, about half of file actions repeat a file already touched (Section 4, Figure 7) |
| LongCodeZip [@shi2025longcodezip] | ASE 2025 | perplexity-ranked function selection | 4.3 to 5.6x compression on completion, 4.5 to 5.3x on RepoQA and 1.7 to 3.5x on summarization, at or above full-context accuracy in 8 of 9 settings (Tables II to IV) |
| Practical Code RAG at Scale [@galimzyanov2025practicalrag] | preprint 2025 | BM25, dense and structure-aware chunks | BM25 with word-split tokenization was the best retriever for completion, and line chunking slightly beat syntax-aware chunking; the authors conclude structural information did not help (Table 2, Sections 4.1 and 6) |
| Long Code Arena [@bogomolov2024longcodearena] | preprint 2024 | context composers for completion | a declarations composer (declarations from all files but one, by path distance) helped less than whole files by path distance at the same 12k cap (Table 10) |
| RepoQA [@liu2024repoqa] | preprint 2024 | raw code, no structure | frontier models found a described function in 16k tokens of raw code about 90 percent of the time (Table 1) |
| Lost in the Middle [@liu2024lostmiddle]; Sense and Sensitivity [@storek2026sense] | TACL 2024; ACL 2026 | position of relevant material | material in the middle of a long context is used worse; for code, verbatim recall survives the middle while reasoning about it does not |

Also read: RepoCoder [@zhang2023repocoder], repository-level prompt generation [@shrivastava2023repoprompt], RepoFusion [@shrivastava2023repofusion], CrossCodeEval [@ding2023crosscodeeval], RepoBench [@liu2024repobench], CodeRAG-Bench [@wang2025coderagbench], Beyond More Context [@yusuf2025beyondmorecontext], RIG [@chernyshahar2026rig] and hierarchical summarization [@dhulshette2025hierarchical].

What the consumption papers show:

- **Interfaces at the choosing step.** Skeletons beat full files when the model decides what to look at (Agentless). When completing a function, the signatures of its dependencies keep most of the value of their bodies (RepoExec), and the APIs it calls with the current file beat similar code (AllianceCoder). For plain completion the structural picture is mixed (Long Code Arena, Practical Code RAG).
- **Bounded beats unbounded.** No paper found an unbounded neighborhood dump helpful, and two found an unbounded context harmful: RepoGraph's 2-hop context scored 26.00 against 27.33 for Agentless without the graph, and RepoAtlas without its budget scored 59.8 against 60.8 for mini-SWE-agent, on one model.
- **Reads are where the tokens go.** If an agent spends two thirds or more of its tokens reading files, and some models repeat half of their file actions, a tool saves tokens by replacing reads, not by adding context.
- **Graph tools usually add tokens.** RepoGraph, CodexGraph (15x BM25 on CrossCodeEval) and LocAgent all cost more. In RepoAtlas's comparison on SWE-bench Verified, LocAgent used 42 to 76 percent more input tokens than mini-SWE-agent across three models, for +0.7 to +1.4 points (computed here from Table 2 of @zhang2026repoatlas; the paper does not state this ratio itself). The two clear savings in the set work differently: SWE-Pruner cuts what reads return, and RepoAtlas gives an initial view that shortens exploration, while its budget bought accuracy, not tokens.
- **Open gap:** no paper measures a graph tool's answer size against the raw reads it replaces, per question, which is exactly the ratio the kos trial measures. No paper evaluates Aider's repository map against grep for an agent.

### 1.3 Edit planning and maintenance: changing many files, keeping the graph true

| Work | Venue | Analysis | Effect |
|---|---|---|---|
| CodePlan [@bairi2024codeplan] | FSE 2024 | incremental dependency analysis with change-type rules (a signature change propagates to callers and overrides; a body change only if an escaping object changed), plus a build oracle | found every derived edit site in 5 of 6 repositories, where oracle-guided repair missed 3 to 101 blocks per repository across the six (6 to 101 on the three C# repositories) and found almost nothing when the seed edit still compiled (Table 3); the arXiv and FSE abstracts differ on 5 of 6 vs 5 of 7 (FSE body UNVERIFIED) |
| Coeditor [@wei2024coeditor] | ICLR 2024 | function and class signatures from static analysis in the edit context | removing them cut exact match from 42.1 to 33.3 percent (Table 5; ablation models trained for half the steps) |
| CodeAgent [@zhang2024codeagent] | ACL 2024 | definition lookup among repository tools | removing it cost 7.9 points of Pass@1 |
| RIPPLE [@yadavally2026ripple] | ICSE 2026 | one-hop dependence coupling, then an LLM planner and filter | one-hop dependents hit a true impacted site in 86 percent of commits at 7.6 percent precision (F1 11.1); with GPT-4o filtering, F1 25.0 (Table 1); history coupling found sites dependence coupling missed in 21 percent of commits |
| katIA [@stengg2026katia] | preprint 2026 | static plus LLM impact analysis | static set 15.8 percent precision, 23.5 percent recall |
| Code Isn't Memory [@bhola2026codeisntmemory] | preprint 2026, by the vendor of the harness tested | tree-sitter definitions and call edges plus vector and BM25 indexes, as two tools; same harness and model with the index on and off | 91 instances, 34 Go: file acc@5 44.3 to 84.5 percent (p < 0.0001), resolve 41.9 to 50.4 percent (p = 0.003); Go resolve 47.1 vs 29.9 percent (exploratory, Table VI); 2.30 vs 2.92 USD per solved task against OpenCode; p-values unadjusted across ten tests; the incremental update path was not exercised |
| CodeNib [@yu2026codenib] | preprint 2026 | lexical, dense and structural views; can ingest SCIP occurrences; incremental repair from git diffs | symbol-level graph repair finished on every change but reproduced a full rebuild on only 13 of 24 in the repository-disjoint held-out cohort, and 7 of those 11 mismatches are on changes where repeat rebuilds agree (Section 9.5, Table 3; Section 10); the original cohort is 15 of 33 (Section 9.5, Table 3); static navigation matched a live language server on 705 of 940 requests of all kinds (75 percent) and on 86 percent for definitions alone, and references held on Go alone (v2, Sections 1 and 9.4) |
| TDAD [@alonso2026tdad]; TestPrune [@chen2026testprune] | preprint 2026; FSE 2026 | dependents of a change used to pick tests | TDAD (Phase 1) cut test regressions from 6.08 to 1.82 percent while resolution went from 31 to 29 percent; TestPrune raised resolution by 8.0 to 12.9 percent relative, pooled over three agent systems, at 0.02 to 0.05 USD per instance |
| Multi-file failures [@liu2025issuefailures] | preprint 2025 | failure analysis | Agentless passed 12 of 13 multi-file issues with single-file edits, so pass/fail can hide missed propagation |

Also read: GrACE [@gupta2023grace], CoEdPilot [@liu2024coedpilot], RepoAgent [@luo2024repoagent], multi-hunk patches [@nashid2025multihunk], two Google migration reports (one sets Kythe reference distance up to five, trading irrelevant references against missed ones [@ziftci2025migrating]; the other records connections missed when components depend on each other through Guice [@nikolov2025googlemigrations]), EM-Assist [@pomian2024emassist], an LLM impact-analysis baseline [@stengg2025gpt5cia], stack graphs [@creager2023stackgraphs], scope-graph name resolution [@neron2015nameresolution], and two classic impact-analysis anchors [@arnold1993impact; @law2003pathimpact].

What the planning and maintenance papers show:

- **Usage facts in the edit context pay.** Coeditor and CodeAgent each isolate one signal (signatures, definitions) at 7.9 to 8.8 points. CodePlan's rules show that "who uses this" must be filtered by the kind of change.
- **Dependents are wide and imprecise.** One hop reaches most of the true impact but buries it: 7.6 percent precision in RIPPLE, 15.8 in katIA. The model's job is filtering, and it filters better with a plan.
- **Structural edges miss real coupling.** History coupling (RIPPLE) and Guice wiring (a Google migration) both carried impact that no static edge showed.
- **Incremental update is where correctness quietly breaks.** CodeNib is the only paper that checks incremental graph repair against a rebuild, and in its repository-disjoint held-out cohort it diverged in 11 of 24 cases while reporting success, 7 of them on changes where repeat rebuilds agree (Section 9.5, Table 3; the original cohort matched the rebuild on 15 of 33). No paper measures how a stale graph affects an agent's edits.
- **The closest published design to a with-graph and without-graph agent trial** is Code Isn't Memory: the same harness with and without a structural index, Go included, with the largest localization gains on changes that touch three or more files. Its tasks resolve at 40 to 50 percent, well below ceiling.

## 2. kos today, held against the literature

The rows below summarize the architect's inventory at kos `86d682ef` by the five verbs. "Literature" says whether published work supports, questions, or is silent on each.

| Verb | kos today | Literature |
|---|---|---|
| **Index** | Ingests SCIP from rust-analyzer and scip-go: defines, references, implements, depends_on; positions in a side table; provenance per load with a grade; Rust implementers derived at a lower grade; a degraded index is refused; Go via a three-run scip-go recipe. Python and shell are design only. | Supports compiler-grade input: almost every paper uses name-matched tree-sitter graphs, and the one that used a language server (RepoNavigator) did well. CodeNib reports static references agree with a live server on Go only, which matches kos's Go-first trial. Refusing a degraded index matches CodeNib's rule that graph builders "fail explicitly rather than silently substitute weaker data". Not in kos: call edges (kos approximates them by enclosing definition), types, signatures, data flow. ARISE found data flow the largest single tier but costly to build (about 33 minutes on sympy, the largest repository it measured). |
| **Traverse** | `refs` (per occurrence, definitions first), `callers` and `callees` over positions; `impls` and `dependents` over facts; a library-level multi-hop traverse; ambiguous names refused with candidates. | Supports a small, precise surface: one lookup beat four tools (RepoNavigator), and a grep-first agent beat a graph agent (Lin et al.). Inverse-only links matched or slightly beat the other variants in hub-heavy code (Lin et al., +0.2 points Func@5 on Verified); kos `callers` is close but not the same, because by default it also follows users through the interface methods a method implements. kos exposes no general multi-hop verb, which matches the finding that more hops hurt. |
| **Analyze** | `impact` with per-group quotas (20, 10, 5), named cuts on depth, rows and work, caveats on the first line; `as-of` and `diff` over versions; `refs` and `impls` already print a count and a truncated flag, after the rows. Counts before the rows, an `outline` verb and a completeness statement are design (d4p4h). | Questions the unranked impact list: one-hop impact is 7.6 to 15.8 percent precise, so the order and cap of rows decide its value (RIPPLE, katIA, RepoGraph 2-hop). Supports bounded answers over dumps (RepoAtlas, SWE-agent's interface result); no paper tests counts first or a completeness statement. Supports `outline` (Agentless), and gives reason to test signatures early (Agentless, RepoExec), which d4p4h defers to a later ticket. |
| **Organize** | One store per repository keyed by remote, outside the tree; several repositories per store; JSONL exchange; a knowledge-to-code bridge by crate name; lexical `ask` with graph-proximity boost on the knowledge side. | Mostly silent: papers keep one index per repository and do not study cross-repository stores. The bridge from findings to code has no published analog. |
| **Maintain** | Valid-time facts; a new load ends facts the index no longer has; every load is a full index run. Answer-time staleness (commit and tree state, changed files marked stale) is design (hypo3). | Supports full reloads over incremental repair (CodeNib, 13 of 24 in the repository-disjoint held-out cohort, Section 9.5, Table 3; 15 of 33 in the original cohort). Supports stating staleness at read time; no paper measures a stale graph's effect on edits. |

### What the literature says kos lacks

- An answer form shaped for a model: the count before the rows (today it comes after them), coverage stated, a bounded and ranked list (designed in d4p4h; not built).
- Signatures and kinds in an outline (designed as a later ticket, T-outline-sig).
- Relevance ordering for `impact` and `dependents`. Today's order is by group with fixed quotas.
- A call edge proper. SCIP marks no calls, and kos's enclosing-definition rule is a reasonable stand-in that no paper has tested.

### What the literature says is not worth building now

- **Multi-hop neighborhood dumps.** Two papers found unbounded context worse than none: RepoGraph's 2-hop context and RepoAtlas without its budget.
- **A larger tool surface.** More tools made a trained agent worse, and graph-heavy agents lost to grep-first agents on current models.
- **An embedding retriever on the code side, for the current question types.** The embedding wins in the literature are for issue-text localization, where the agent has no symbol name yet. The kos trial questions start from a name, and grep already finds the entry point. Revisit only if kos takes on issue-text localization.
- **LLM-inferred edges.** No paper in the set showed them beating resolved edges, and they cost a model call per edge.
- **Incremental symbol-level graph repair.** The one measurement says it fails silently; kos's full reloads avoid that.

## 3. The trial, held against the literature

**Rounds 1 to 3** (marvel and ThreeDoors, Go, references and implementers) found equal accuracy, and in rounds 2 and 3 the graph arm used 25 to 61 percent fewer working tokens (`docs/code-graph-trial/RESULTS.md`). That falls between SWE-Pruner's 23 to 38 percent and RepoNavigator's roughly 95 percent against LocAgent (2.68k against 48.86k tokens), and is consistent with the consumption papers: the questions were exactly the kind where grep must read many files and a precise lookup replaces those reads. RESULTS.md also states the limits: 28 runs per arm, two Go repositories, one question shape, and keys from one tool.

A fourth lookup round is published in `docs/code-graph-trial/RESULTS.md`; this draft gives no figures from it. The Go change round has been run and analysed, and its results are in the same file; nothing from it is reported here.

Where the literature and the trial seem to disagree, they do not on inspection. The literature's main token findings come from issue-text localization, where the entry point is the hard part. The lookup rounds ask from a known symbol, where a precise lookup is the whole task.

## 4. Ranked recommendations

Each recommendation is a proposal for the operator to accept or reject, ranked by the strength of published evidence. "Harness" means the kos-versus-grep trial harness (I-892, I-893) and its scorer. Each one names the measurement that would test it; none says what an unpublished round has shown.

**1. Build the d4p4h answer form as designed: bounded answers, with counts first and a completeness statement as hypotheses for the d4p4h repeat.** Evidence: bounded answers beat dumps (RepoGraph's 2-hop context fell below no graph, SWE-agent's many-matches interface scored below no search, and RepoAtlas lost 3.3 points without its budget); the d4p4h record notes that trial agents grep-checked graph answers. No paper tests counts before rows or a completeness statement; those two choices are hypotheses the d4p4h repeat would test, not findings from the literature. Cost: as designed in d4p4h (T-order, d4p4h). Measure: the lookup repeat already written into d4p4h section 5, with falsifiers F1 to F4 stated before the run. The literature has nothing against any d4p4h choice: a row budget rather than a token budget, no grep pattern in answers, no hedging words. The literature does not test grep patterns inside answers.

**2. Rank and cap `impact` and `dependents`, and score them for precision.** Evidence: one-hop impact is 7.6 to 15.8 percent precise (RIPPLE, katIA); unbounded neighborhoods hurt (RepoGraph); inverse-only links matched or slightly beat the other variants in hub-heavy code (Lin et al., +0.2 points Func@5); CodePlan filters propagation by the kind of change. Cost: scoring is cheap and needs no agent runs. Measure: for any change task in the harness that has a reference patch, run `impact` on the changed symbol and score its rows against the files and functions the patch touches. Report precision and recall, a reframing of Arnold and Bohner's estimated and actual impact sets (EIS and AIS). Then try an order (by change kind, then by distance) and rescore. Build only if precision moves.

**3. Bring signatures forward in `outline`.** Evidence: skeletons beat full files when the model chooses what to look at (Agentless); signatures of a function's dependencies, at about half the tokens, kept 78 to 97 percent of full-body pass@1 when completing it (RepoExec). For plain completion, declarations-only context helped less than whole files (Long Code Arena), so the claim is about navigation and planning only. d4p4h ships `outline` without signatures and defers them to T-outline-sig behind a fill-rate check. Agentless compares a skeleton (declaration headers, class fields, method signatures, comments) with full files and does not ablate signatures, and RepoExec compares dependency signatures with bodies for completion, not outlines for navigation; together they support testing signatures early, which argues for running the fill-rate check early. Cost: the T-outline-sig ticket as designed. Measure: add a question type to the harness ("which function in this file does X", "what does this type expose") and compare outline against reading the file.

**4. Keep full reloads, and state staleness at read time (hypo3).** Evidence: incremental symbol repair diverged from a rebuild in 11 of 24 changes of the repository-disjoint held-out cohort in the one study that checks it, 7 of them on changes where repeat rebuilds agree (CodeNib, Section 9.5, Table 3; the original cohort matched the rebuild on 15 of 33); no paper measures a stale graph's effect on edits. Cost: as designed in hypo3. Measure, with no agent runs: load the store before and after a task's reference edit; count with `kos facts diff` the reference and implementer facts the edit ends or adds (diff does not compare positions), and run `refs` and `impact` on the edited symbol after each load and before the next (kos keeps positions only for a repository's latest load), or against two stores, then count the rows that differ. That is the number of rows an unrefreshed store would answer wrongly or miss for that edit.

**5. Measure compiler-grade against name-matched resolution, as kos's own contribution.** Evidence: the literature's largest open gap; nearly every graph in it is name-matched. Cost: low, with no agent runs. Build a name-matched def/ref graph for the trial repositories with tree-sitter tags, and score it and kos's `refs` and `impls` against the trial's gopls keys. Measure: precision and recall per question. This tells the operator how much of kos's accuracy comes from SCIP and not from having a graph at all.

**6. Keep the tool surface small, and measure what its instructions cost.** Evidence: one tool beat four in RepoNavigator, whose authors argue for fewer, more capable tools. No paper measures the length of a tool's instructions, so that half is a measurement to make, not a finding. Cost: small. Measure: the harness already subtracts a fixed cost, 87,422 tokens for an agent that only replied "ready" (`docs/code-graph-trial/RESULTS.md`). The same null run with and without the usage note gives the note's cost directly; compare it with a shorter note, or with usage carried in `--help` and the answer header.

**Not recommended now:** multi-hop dumps, more tools, a code-side embedding index, LLM-inferred edges and incremental symbol repair, for the reasons in section 2. The MCP face (ruling R4) is the operator's call, and the literature does not compare a CLI with an MCP tool.

## References
