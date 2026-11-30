# Method notes: answer keys and Round 1 prompts

These notes were written after the trial from its operator's records, to fill what the task and key files do not carry. They are the source for how each answer key was made and what the Round 1 agents were asked.

## Answer keys (gopls)

Run from the checkout root, with `GOCACHE` set outside the clone. Positions are `file:line:col` of the declared name.

Implementers (Round 1): `gopls implementation <pos>`; keep the `file:line` of each result, sorted and unique.

- impl-Adapter: `internal/runtime/adapter.go:358:6`
- impl-StreamCapable: `internal/runtime/stream.go:57:6`
- impl-TokenFileCapable: `internal/runtime/adapter.go:271:6`
- impl-Driver: `internal/broker/broker.go:63:6`

References (Rounds 1 to 3): `gopls references -d <pos>` (`-d` includes the declaration); keep the file of each result, sorted and unique.

Round 1, marvel `cd536da1`:

- refs-ManagerCreate: `internal/session/manager.go:1456:19`
- refs-AdapterName: `internal/runtime/adapter.go:360:2`
- refs-DefaultShiftHandoffWindow: `internal/api/types.go:1024`, column of the name
- refs-GetScheduleStatus: `internal/api/schedule_status.go:230:17`

Round 2, marvel `cd536da1`:

- DaemonStop: `internal/daemon/daemon.go:1028:18`
- SupervisorStart: `internal/bus/supervisor.go:388:22`
- TmuxInstanceKill: `internal/runtime/instance_tmux.go:124:24`
- ManagerDelete: `internal/session/manager.go:2908:19`
- KeeperClose: `internal/view/keeper.go:735:18`
- WatchClose: `internal/events/events.go:1125:17`

Round 3, ThreeDoors `7c1876ae` (column is the position of the method name on the line):

- TaskValidate: `internal/core/task.go:185`
- MilestoneCheckerLoad: `internal/core/milestones.go:75`
- HealthViewUpdate: `internal/tui/health_view.go:41`
- SearchViewUpdate: `internal/tui/search_view.go:422`

## Round 1 prompts

They were not saved as files. Each was sent inline, one agent per question. The common text:

> Answer one code question about the Go repo checked out at `<checkout>` (read-only: change nothing in it). Question: `<Q>`

The grep arm's tool line:

> Tools allowed: only grep, find, cat, sed and reading files. Do not use gopls, go, kos, guru or any compiler or language-server tool.

The graph arm's tool line:

> First read `<kos-note.md>`. Tools allowed: the kos facts commands it describes, plus grep, find, cat, sed and reading files. Do not use gopls, go, guru or any other compiler or language-server tool.

The ending:

> Write your answer to `<file>` as `<format>`, sorted, nothing else in the file. Then reply with one line: the number of entries.

The interface questions (`impl-*`):

> which types in this repo implement the interface `<pkg.Iface>` (declared in `<file>`)? Include types declared in test files and in other packages.

The format is one line per type, `path:line` of the type's declaration.

The reference questions (`refs-*`):

> which files contain a reference to (a call or any other use of) `<symbol>` declared in `<file>`? Include the declaring file itself. Do not count `<same-name methods of other types>`.

The format is one repo-relative path per line.

The `refs-AdapterName` wording:

> a reference to the interface method Name of runtime.Adapter ..., meaning a call of Name through a value whose static type is the Adapter interface ... Do not count calls of Name on other types, including on the concrete adapter types.

The placeholders are filled from the positions above. The exact per-question wording was not kept beyond what is quoted here.

## Agents

All subjects ran as subagents of one coordinating session, with model `sonnet`, one question each. The exact model identifier and the harness version were not recorded. Usage figures are the harness's per-agent totals (tokens, tool uses, duration).

Baseline: one agent told to read a file and reply "ready": 87,422 tokens, 1 tool use.
