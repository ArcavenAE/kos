#![forbid(unsafe_code)]

use std::path::PathBuf;

use clap::Parser;
use kos::facts::store_path::db_or_default;

/// KOS; Knowledge Operating System
///
/// Graph-based knowledge accumulation for designed systems.
/// Reads typed YAML nodes, validates schema, renders graphs,
/// and detects drift across the knowledge substrate.
#[derive(Parser)]
#[command(name = "kos", version = env!("KOS_LONG_VERSION"), about)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(clap::Subcommand)]
enum Commands {
    /// Show relevant knowledge for the current directory
    Orient {
        /// Target repo name (inferred from cwd if omitted)
        target: Option<String>,

        /// Path to the aae-orc workspace root (env: KOS_WORKSPACE)
        #[arg(long, env = "KOS_WORKSPACE")]
        workspace: Option<PathBuf>,

        /// Output as JSONL instead of human-readable text
        #[arg(long)]
        json: bool,

        /// Append usage metrics to ~/.local/share/kos/orient.jsonl
        #[arg(long)]
        log: bool,

        /// Show only ready frontier questions (unblocked, dependencies resolved)
        #[arg(long)]
        ready: bool,
    },

    /// Ask a question; ranked, scoped retrieval over the knowledge graph
    ///
    /// Searches the nearest graph's nodes and findings, ranks them by lexical
    /// match strength boosted by graph proximity, and carries provenance
    /// (id, type, confidence tier, date) and freshness (superseded and
    /// ruled-out items are shown as such, not hidden) on every result.
    Ask {
        /// The question to search for (one or more words)
        #[arg(required = true, num_args = 1..)]
        question: Vec<String>,

        /// Path to the aae-orc workspace root (env: KOS_WORKSPACE)
        #[arg(long, env = "KOS_WORKSPACE")]
        workspace: Option<PathBuf>,

        /// Scope to a single named graph (its graph_id); defaults to the nearest graph
        #[arg(long)]
        target: Option<String>,

        /// Maximum number of results to return
        #[arg(long, default_value_t = 10)]
        limit: usize,

        /// Output as a JSON array instead of human-readable text
        #[arg(long)]
        json: bool,
    },

    /// Validate nodes against the schema (nearest graph by default)
    ///
    /// Validates the graph nearest to the current directory: the local
    /// subrepo graph when run inside one, the orchestrator graph at the
    /// orc root. Use --merged to validate every discovered graph.
    Validate {
        /// Validate all discovered graphs (orchestrator + includes + subrepos)
        #[arg(long, alias = "all")]
        merged: bool,

        /// Run only one section, with its own exit status. `duplicate-ids`
        /// checks that no two findings share a number and nothing else: no
        /// node results, no warnings, and node failures do not fail it.
        #[arg(long, value_enum)]
        only: Option<ValidateOnly>,
    },

    /// Render the node graph as mermaid or dot
    Graph {
        /// Output format: mermaid (default) or dot
        #[arg(long, default_value = "mermaid")]
        format: String,

        /// Render all discovered graphs merged with subgraph clusters
        #[arg(long)]
        merged: bool,
    },

    /// List all discovered knowledge graphs
    Graphs,

    /// Initialize a kos knowledge graph in the current directory
    Init {
        /// Graph scope: repo (default) or orchestrator
        #[arg(long, default_value = "repo")]
        scope: String,

        /// Graph ID (defaults to directory name)
        #[arg(long)]
        id: Option<String>,

        /// Update an existing _kos/ installation
        #[arg(long)]
        update: bool,
    },

    /// Detect drift; content changes and stale dependents
    Drift,

    /// Session-close retrospection audit; what changed, predicted vs actual, harvest debt
    Reflect {
        /// Git ref to compare against. Default: most recent harvest/charter commit.
        #[arg(long)]
        since: Option<String>,

        /// Output as JSON instead of human-readable markdown
        #[arg(long)]
        json: bool,
    },

    /// List nodes by size or compact a node with a provided summary
    Compact {
        /// Compact a specific node (requires --summary)
        #[arg(long)]
        node: Option<String>,

        /// Path to file containing the summary to replace content with
        #[arg(long)]
        summary: Option<PathBuf>,
    },

    /// Scan a repo for knowledge artifacts and SDD systems
    Seed {
        /// Subcommand: scan (default)
        #[arg(default_value = "scan")]
        action: String,

        /// Output as JSONL instead of human-readable text
        #[arg(long)]
        json: bool,

        /// Target directory (defaults to cwd)
        #[arg(long)]
        dir: Option<PathBuf>,
    },

    /// Extract RD findings from sprint/rd/ briefs into structured format
    Bridge {
        /// Output as JSONL instead of human-readable text
        #[arg(long)]
        json: bool,
    },

    /// Check the health of a kos knowledge graph
    Doctor {
        /// Check all discovered graphs (orchestrator + includes)
        #[arg(long)]
        merged: bool,

        /// Auto-fix safe issues (missing dirs, schema version)
        #[arg(long)]
        fix: bool,
    },

    /// Create an idea file; pre-hypothesis brainstorming
    Idea {
        /// Slug for the idea filename (e.g., "my-observation")
        slug: String,

        /// Optional title (defaults to slug)
        #[arg(long)]
        title: Option<String>,

        /// Target directory (defaults to cwd). Use when cwd differs from the target repo.
        #[arg(long)]
        dir: Option<PathBuf>,
    },

    /// Create a frontier question node; the unit of work
    Question {
        /// Slug for the question (e.g., "charter-scaling" → question-charter-scaling)
        slug: String,

        /// Title for the question node
        title: String,

        /// Target directory (defaults to cwd)
        #[arg(long)]
        dir: Option<PathBuf>,
    },

    /// Create a finding with a minted id (finding-<graph_id>-<suffix>-<slug>)
    Finding {
        /// Slug for the finding (e.g., "charter-inflation")
        slug: String,

        /// Title for the finding
        title: String,

        /// Write markdown with frontmatter (the default)
        #[arg(long, conflicts_with = "yaml")]
        md: bool,

        /// Write the YAML node shape instead of markdown
        #[arg(long)]
        yaml: bool,

        /// Target directory (defaults to cwd)
        #[arg(long)]
        dir: Option<PathBuf>,
    },

    /// Mint an id without writing a file
    Id {
        #[command(subcommand)]
        kind: IdKind,
    },

    /// Move a node up a confidence tier (placeholder, frontier, bedrock)
    ///
    /// Rewrites the node's `confidence:` line, runs the validate checks on
    /// the moved node before anything is written, and prints the commit line.
    /// Upward moves only: a demotion, a move out of the graveyard and a move
    /// to the same tier are refused and change no file.
    Promote {
        /// Id of the node to move (e.g., question-x)
        node_id: String,

        /// Target tier: placeholder, frontier or bedrock
        tier: String,

        /// Directory the graph is found from (defaults to cwd)
        #[arg(long)]
        dir: Option<PathBuf>,
    },

    /// Create an exploration brief; plan for a probe
    Probe {
        /// Slug for the brief (e.g., "substrate" → brief-substrate)
        slug: String,

        /// Title for the probe brief
        title: String,

        /// Target directory (defaults to cwd)
        #[arg(long)]
        dir: Option<PathBuf>,
    },

    /// Render the charter from the kos graph
    Charter {
        #[command(subcommand)]
        action: CharterAction,
    },

    /// Update kos to the latest release, or to a specific version
    Update {
        /// Target version tag (e.g., alpha-20260405-075244-abc1234). Omit for latest.
        version: Option<String>,
    },

    /// Show version, commit, tag (release reference), build time, and channel
    Version,

    /// Work with a fact store file (a SQLite valid-time store of facts)
    Facts {
        #[command(subcommand)]
        action: FactsAction,
    },
}

/// `kos facts <action>`. An action names its store with --db; without it the
/// store is the default one for the checkout's `origin` remote, under the user's
/// cache directory (`kos facts where` prints it).
#[derive(clap::Subcommand)]
enum FactsAction {
    /// Assert the facts of a harvested-facts YAML file at version --at
    Load {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to assert the facts at
        #[arg(long)]
        at: i64,

        /// A harvested-facts YAML file (a .jsonl file goes to `kos facts import`)
        file: PathBuf,
    },

    /// Load the facts of a SCIP index (one repo at one commit); --commit must be
    /// the checkout's HEAD and its tracked files must match it
    IngestScip {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to assert the facts at; without it, the latest version
        /// plus one, chosen inside the write transaction. A version that already
        /// holds a load for this repo is refused.
        #[arg(long)]
        at: Option<i64>,

        /// The repo's name; every document entity is prefixed with it
        #[arg(long)]
        repo: String,

        /// The commit the index was built at
        #[arg(long)]
        commit: String,

        /// The SCIP index file rust-analyzer or scip-go wrote
        #[arg(long)]
        index: PathBuf,

        /// The indexer's log
        #[arg(long)]
        log: PathBuf,

        /// The repo checkout at that commit
        #[arg(long)]
        checkout: PathBuf,

        /// `go list -json ./...` output for a Go repo: the files the module
        /// builds. Without it, a path rule stands in for it
        #[arg(long)]
        golist: Option<PathBuf>,
    },

    /// Replay a JSONL export into an empty fact store
    Import {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// A JSONL export (a .yaml file goes to `kos facts load`)
        file: PathBuf,
    },

    /// Write the whole history as JSONL, to stdout or to a new file
    Export {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// Write to this file instead of stdout; an existing file is refused
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Print the facts that hold at version --at
    AsOf {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to read
        #[arg(long)]
        at: i64,

        /// Only facts of this entity
        #[arg(long)]
        entity: Option<String>,

        /// Only facts of this attribute
        #[arg(long)]
        attribute: Option<String>,

        /// Output JSONL, one {e,a,v} per line
        #[arg(long)]
        json: bool,
    },

    /// Print what changed from version --from to version --to
    Diff {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The earlier version
        #[arg(long)]
        from: i64,

        /// The later version
        #[arg(long)]
        to: i64,

        /// Output JSONL, one {op,e,a,v} per line
        #[arg(long)]
        json: bool,
    },

    /// Print where a symbol is defined and referenced, one row per occurrence,
    /// as the store holds at --at
    Refs {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to read; the latest when left out
        #[arg(long)]
        at: Option<i64>,

        /// Output JSONL: one object per occurrence, then a trailer with the
        /// resolved name, the version, the commit, the counts, whether it was
        /// cut short, and notes
        #[arg(long)]
        json: bool,

        /// Show at most this many results; 0 means no cap
        #[arg(long, default_value_t = 200)]
        limit: usize,

        /// A clone of the indexed repo: each row then carries its source line,
        /// read from the commit that was indexed, not from the working tree
        #[arg(long)]
        checkout: Option<PathBuf>,

        /// The symbol, whole or its tail after a space or `/` (for example `FactStore#traverse().`)
        query: String,
    },

    /// Print the functions and methods that use a symbol (references; SCIP
    /// marks no calls)
    Callers {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to read; the latest when left out
        #[arg(long)]
        at: Option<i64>,

        /// Output JSONL: one object per row, then a trailer with the resolved
        /// name, the counts, the limits that cut the answer short, and notes
        #[arg(long)]
        json: bool,

        /// Show at most this many results; 0 means no cap
        #[arg(long, default_value_t = 200)]
        limit: usize,

        /// How many hops to walk
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=5))]
        depth: u32,

        /// List every kind of symbol, not only functions and methods
        #[arg(long)]
        all: bool,

        /// Leave out the users of the interface methods a method implements
        #[arg(long)]
        direct: bool,

        /// The most occurrences to read; 0 means no cap
        #[arg(long, default_value_t = kos::facts::cli::WORK_CAP)]
        work: u64,

        /// A clone of the indexed repo: each row then carries its source line,
        /// read from the commit that was indexed, not from the working tree
        #[arg(long)]
        checkout: Option<PathBuf>,

        /// The symbol, whole or its tail after a space or `/` (for example `FactStore#traverse().`)
        query: String,
    },

    /// Print what a function or method uses
    Callees {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to read; the latest when left out
        #[arg(long)]
        at: Option<i64>,

        /// Output JSONL: one object per row, then a trailer with the resolved
        /// name, the counts, the limits that cut the answer short, and notes
        #[arg(long)]
        json: bool,

        /// Show at most this many results; 0 means no cap
        #[arg(long, default_value_t = 200)]
        limit: usize,

        /// How many hops to walk
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=5))]
        depth: u32,

        /// List every kind of symbol, not only functions and methods
        #[arg(long)]
        all: bool,

        /// The most occurrences to read; 0 means no cap
        #[arg(long, default_value_t = kos::facts::cli::WORK_CAP)]
        work: u64,

        /// A clone of the indexed repo: each row then carries its source line,
        /// read from the commit that was indexed, not from the working tree
        #[arg(long)]
        checkout: Option<PathBuf>,

        /// The symbol, whole or its tail after a space or `/` (for example `FactStore#traverse().`)
        query: String,
    },

    /// Print what a change to a symbol touches: users, users through an
    /// interface, implementers and test files
    Impact {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to read; the latest when left out
        #[arg(long)]
        at: Option<i64>,

        /// Output JSONL: one object per row, then a trailer with the resolved
        /// name, the counts, the limits that cut the answer short, and notes
        #[arg(long)]
        json: bool,

        /// How many hops to walk
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=5))]
        depth: u32,

        /// The most occurrences to read; 0 means no cap
        #[arg(long, default_value_t = kos::facts::cli::WORK_CAP)]
        work: u64,

        /// A clone of the indexed repo: each row then carries its source line,
        /// read from the commit that was indexed, not from the working tree
        #[arg(long)]
        checkout: Option<PathBuf>,

        /// The symbol, whole or its tail after a space or `/` (for example `FactStore#traverse().`)
        query: String,
    },

    /// Print the symbols that implement a symbol, as the store holds at --at
    Impls {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to read; the latest when left out
        #[arg(long)]
        at: Option<i64>,

        /// Output JSONL: one object per result, then a trailer with the
        /// resolved name, the version, the count and whether it was cut short
        #[arg(long)]
        json: bool,

        /// Show at most this many results; 0 means no cap
        #[arg(long, default_value_t = 200)]
        limit: usize,

        /// The symbol, whole or its tail after a space or `/` (for example `Reader#`)
        query: String,
    },

    /// Print the repos that depend on a package, as the store holds at --at
    Dependents {
        /// The fact store file; without it, the default store for this checkout's
        /// origin remote (see `kos facts where`)
        #[arg(long)]
        db: Option<PathBuf>,

        /// The version to read; the latest when left out
        #[arg(long)]
        at: Option<i64>,

        /// Output JSONL: one object per result, then a trailer with the
        /// resolved name, the version, the count and whether it was cut short
        #[arg(long)]
        json: bool,

        /// Show at most this many results; 0 means no cap
        #[arg(long, default_value_t = 200)]
        limit: usize,

        /// The package, whole or its tail after a space (for example `serde 1.0`)
        query: String,
    },

    /// Print the default store for a checkout: its path and its key, creating nothing
    Where {
        /// The checkout; the working directory when left out
        #[arg(long)]
        checkout: Option<PathBuf>,

        /// Output one JSON object: {path, key}
        #[arg(long)]
        json: bool,
    },
}

/// A section of `kos validate` that can run alone, with its own exit status.
#[derive(Clone, Copy, clap::ValueEnum)]
enum ValidateOnly {
    /// Two findings claiming one finding number (structural, may gate).
    DuplicateIds,
}

#[derive(clap::Subcommand)]
enum IdKind {
    /// Print a minted finding id and its filename; writes nothing
    Finding {
        /// Slug the filename will carry
        slug: String,

        /// Print a .yaml filename instead of .md
        #[arg(long)]
        yaml: bool,

        /// Target directory (defaults to cwd)
        #[arg(long)]
        dir: Option<PathBuf>,
    },
}

#[derive(clap::Subcommand)]
enum CharterAction {
    /// Render the charter to stdout (or write to charter.md with --write)
    Render {
        /// Write the rendered output to charter.md instead of stdout
        #[arg(long)]
        write: bool,

        /// Path to the workspace root (env: KOS_WORKSPACE)
        #[arg(long, env = "KOS_WORKSPACE")]
        workspace: Option<PathBuf>,
    },

    /// Diff the rendered output against current charter.md
    /// (exit 0 if identical, exit 1 if they differ)
    Diff {
        /// Path to the workspace root (env: KOS_WORKSPACE)
        #[arg(long, env = "KOS_WORKSPACE")]
        workspace: Option<PathBuf>,

        /// Quiet mode; print nothing, just exit 0/1
        #[arg(long, short)]
        quiet: bool,
    },
}

/// The store a verb that takes --checkout reads: --db when given, else the
/// default store of that checkout, as ingest-scip and where resolve it, else of
/// the working directory.
fn db_for_checkout(
    db: Option<PathBuf>,
    checkout: Option<&std::path::Path>,
) -> Result<PathBuf, kos::error::KosError> {
    db_or_default(db, || match checkout {
        Some(c) => Ok(c.to_path_buf()),
        None => std::env::current_dir(),
    })
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Orient {
            target,
            workspace: workspace_path,
            json,
            log,
            ready,
        } => {
            let cwd = std::env::current_dir()?;

            let workspace = kos::workspace::Workspace::discover(&cwd).or_else(|discover_err| {
                if let Some(ref ws_path) = workspace_path {
                    kos::workspace::Workspace::from_explicit(ws_path)
                } else {
                    Err(discover_err)
                }
            })?;

            let target = target
                .or_else(|| workspace.infer_target(&cwd))
                .or_else(|| {
                    cwd.file_name()
                        .and_then(|n| n.to_str())
                        .map(ToString::to_string)
                })
                .unwrap_or_else(|| "kos".to_string());

            kos::orient::run(&workspace, &target, json, log, ready)?;
        }

        Commands::Ask {
            question,
            workspace: workspace_path,
            target,
            limit,
            json,
        } => {
            let cwd = std::env::current_dir()?;

            let workspace = kos::workspace::Workspace::discover(&cwd).or_else(|discover_err| {
                if let Some(ref ws_path) = workspace_path {
                    kos::workspace::Workspace::from_explicit(ws_path)
                } else {
                    Err(discover_err)
                }
            })?;

            let query = question.join(" ");
            kos::ask::run(&workspace, &cwd, target.as_deref(), &query, limit, json)?;
        }

        Commands::Validate { merged, only } => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;

            if merged {
                // Validate every discovered graph, accumulating results ;
                // one failing graph must not mask the others (aae-orc-z67m).
                let mut combined = kos::validate::Summary::default();
                let mut io_errors = 0;
                for graph in &workspace.graphs {
                    eprintln!("Validating graph: {} ({})", graph.graph_id, graph.scope);
                    let ran = match only {
                        Some(ValidateOnly::DuplicateIds) => {
                            kos::validate::run_duplicate_ids(&graph.path)
                        }
                        None => kos::validate::run_in(&graph.path, &workspace),
                    };
                    match ran {
                        Ok(summary) => combined.merge(&summary),
                        Err(e) => {
                            eprintln!("  error: {e}");
                            io_errors += 1;
                        }
                    }
                }
                // A manifest that exists but does not parse yields no graph,
                // so the loop above never saw it (kos#164).
                for problem in &workspace.manifest_errors {
                    eprintln!("error: manifest {problem}");
                    io_errors += 1;
                }
                // Two roots that share a graph id: say so once. A report, not
                // a failure (aae-orc-gtv04).
                for shared in workspace.shared_graph_ids() {
                    eprintln!("note: manifest {shared}");
                }
                // Also validate legacy layout if no _kos/ graphs found
                if workspace.graphs.is_empty() {
                    combined.merge(&match only {
                        Some(ValidateOnly::DuplicateIds) => {
                            kos::validate::run_duplicate_ids(&workspace.kos_root)?
                        }
                        None => kos::validate::run(&workspace.kos_root)?,
                    });
                }
                eprintln!();
                if only.is_some() {
                    eprintln!(
                        "all graphs: {} findings, {} duplicate-id failures",
                        combined.findings_total, combined.findings_failed
                    );
                } else {
                    eprintln!(
                        "all graphs: {} nodes, {} passed, {} warnings, {} failed, {} parse errors; {} findings, {} duplicate-id failures, {} findings warnings; {} probes and ideas, {} slug collisions",
                        combined.total,
                        combined.passed,
                        combined.warnings,
                        combined.failed,
                        combined.parse_errors,
                        combined.findings_total,
                        combined.findings_failed,
                        combined.findings_warnings,
                        combined.slugs_total,
                        combined.slugs_failed
                    );
                }
                if !combined.clean() || io_errors > 0 {
                    std::process::exit(1);
                }
            } else {
                // Validate the graph nearest to cwd; the local subrepo graph
                // when inside one, the orchestrator graph at orc root.
                // Previously this always resolved to the kos repo's own graph
                // regardless of cwd (aae-orc-z67m / finding-060 anomaly 1).
                let scoped = match only {
                    Some(ValidateOnly::DuplicateIds) => {
                        kos::validate::run_nearest_duplicate_ids(&workspace, &cwd)?
                    }
                    None => kos::validate::run_nearest(&workspace, &cwd)?,
                };
                match scoped {
                    kos::validate::ScopedValidation::Validated(summary) => {
                        if !summary.clean() {
                            std::process::exit(1);
                        }
                    }
                    // A bare _kos/ here (dir exists, no kos.yaml) would walk up
                    // and validate a parent graph, reporting its clean result
                    // as this repo's. Refuse loudly instead of a false pass
                    // (aae-orc-5z4p).
                    kos::validate::ScopedValidation::BadManifest(problem) => {
                        eprintln!("error: manifest {problem}");
                        eprintln!(
                            "kos.yaml exists but does not parse, so there is no graph to validate."
                        );
                        std::process::exit(1);
                    }
                    kos::validate::ScopedValidation::BareKosDir(path) => {
                        eprintln!(
                            "error: {} exists but has no {} manifest.",
                            path.display(),
                            kos::workspace::MANIFEST_FILE
                        );
                        eprintln!();
                        eprintln!(
                            "A bare _kos/ is not a graph, so `kos validate` would walk up and"
                        );
                        eprintln!(
                            "validate a parent graph — silently reporting its result as this repo's."
                        );
                        eprintln!("Refusing to do that. To fix, either:");
                        eprintln!("  • run `kos init` here to create the graph, or");
                        eprintln!(
                            "  • remove the empty {} directory if this repo carries no graph.",
                            path.display()
                        );
                        std::process::exit(1);
                    }
                }
            }
        }

        Commands::Graph { format, merged } => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            let fmt = match format.as_str() {
                "dot" => kos::graph::GraphFormat::Dot,
                _ => kos::graph::GraphFormat::Mermaid,
            };

            if merged {
                for graph in &workspace.graphs {
                    eprintln!("--- graph: {} ({}) ---", graph.graph_id, graph.scope);
                    if let Err(e) = kos::graph::run(&graph.path, fmt) {
                        eprintln!("  error: {e}");
                    }
                }
                if workspace.graphs.is_empty() {
                    kos::graph::run(&workspace.kos_root, fmt)?;
                }
            } else {
                let node_root = workspace.node_root();
                kos::graph::run(&node_root, fmt)?;
            }
        }

        Commands::Drift => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            let node_root = workspace.node_root();
            kos::drift::run(&node_root)?;
        }

        Commands::Reflect { since, json } => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::reflect::run(&workspace, &cwd, since.as_deref(), json)?;
        }

        Commands::Compact { node, summary } => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;

            if let Some(ref node_id) = node {
                let summary_path = summary.as_deref().unwrap_or_else(|| {
                    eprintln!("--node requires --summary <file>");
                    std::process::exit(1);
                });
                let summary_text =
                    std::fs::read_to_string(summary_path).expect("cannot read summary file");
                kos::compact::apply_compaction(&workspace, &cwd, node_id, &summary_text)?;
            } else {
                let entries = kos::compact::list_by_size(&workspace, &cwd)?;
                kos::compact::print_size_listing(&entries);
            }
        }

        Commands::Seed { action, json, dir } => match action.as_str() {
            "scan" => {
                let target = dir.unwrap_or_else(|| {
                    std::env::current_dir().expect("cannot determine current directory")
                });
                let result = kos::seed::scan(&target)?;
                if json {
                    kos::seed::print_jsonl(&result);
                } else {
                    kos::seed::print_human(&result);
                }
            }
            other => {
                eprintln!("unknown seed action: {other}");
                eprintln!("available: scan");
                std::process::exit(1);
            }
        },

        Commands::Bridge { json } => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::bridge::run(&workspace, json)?;
        }

        Commands::Graphs => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;

            if workspace.graphs.is_empty() {
                println!(
                    "No _kos/ graphs discovered. Using legacy layout at {}",
                    workspace.kos_root.display()
                );
                println!("Run `kos init` to create a _kos/ graph.");
            } else {
                println!("{:<16} {:<14} {:<30} NODES", "GRAPH_ID", "SCOPE", "PATH");
                for graph in &workspace.graphs {
                    let node_count = count_nodes(&graph.path);
                    let rel_path = graph
                        .path
                        .strip_prefix(&workspace.root)
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|_| graph.path.display().to_string());
                    println!(
                        "{:<16} {:<14} {:<30} {}",
                        graph.graph_id, graph.scope, rel_path, node_count
                    );
                }
            }
        }

        Commands::Init { scope, id, update } => {
            let cwd = std::env::current_dir()?;
            let scope = match scope.as_str() {
                "orchestrator" => kos::model::GraphScope::Orchestrator,
                _ => kos::model::GraphScope::Repo,
            };
            kos::init::run(&cwd, &scope, id, update)?;
        }

        Commands::Doctor { merged, fix } => {
            let cwd = std::env::current_dir()?;
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::doctor::run(&workspace, &cwd, merged, fix)?;
        }

        Commands::Idea { slug, title, dir } => {
            let cwd = dir.unwrap_or(std::env::current_dir()?);
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::process::idea(&workspace, &cwd, &slug, title.as_deref())?;
        }

        Commands::Question { slug, title, dir } => {
            let cwd = dir.unwrap_or(std::env::current_dir()?);
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::process::question(&workspace, &cwd, &slug, &title)?;
        }

        Commands::Finding {
            slug,
            title,
            md: _,
            yaml,
            dir,
        } => {
            let cwd = dir.unwrap_or(std::env::current_dir()?);
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::process::finding(&workspace, &cwd, &slug, &title, yaml)?;
        }

        Commands::Id {
            kind: IdKind::Finding { slug, yaml, dir },
        } => {
            let cwd = dir.unwrap_or(std::env::current_dir()?);
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::process::id_finding(&workspace, &cwd, &slug, yaml)?;
        }

        Commands::Promote { node_id, tier, dir } => {
            let cwd = dir.unwrap_or(std::env::current_dir()?);
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::promote::promote(&workspace, &cwd, &node_id, &tier)?;
        }

        Commands::Probe { slug, title, dir } => {
            let cwd = dir.unwrap_or(std::env::current_dir()?);
            let workspace = kos::workspace::Workspace::discover(&cwd)?;
            kos::process::probe(&workspace, &cwd, &slug, &title)?;
        }

        Commands::Charter { action } => match action {
            CharterAction::Render {
                write,
                workspace: ws_path,
            } => {
                let cwd = std::env::current_dir()?;
                let workspace = kos::workspace::Workspace::discover(&cwd).or_else(|err| {
                    if let Some(ref p) = ws_path {
                        kos::workspace::Workspace::from_explicit(p)
                    } else {
                        Err(err)
                    }
                })?;
                let rendered = kos::charter::render(&workspace)?;
                if write {
                    let target = workspace.root.join("charter.md");
                    std::fs::write(&target, &rendered)?;
                    eprintln!("wrote {}", target.display());
                } else {
                    print!("{rendered}");
                }
            }
            CharterAction::Diff {
                workspace: ws_path,
                quiet,
            } => {
                let cwd = std::env::current_dir()?;
                let workspace = kos::workspace::Workspace::discover(&cwd).or_else(|err| {
                    if let Some(ref p) = ws_path {
                        kos::workspace::Workspace::from_explicit(p)
                    } else {
                        Err(err)
                    }
                })?;
                let (diff, differs) = kos::charter::diff(&workspace)?;
                if !quiet {
                    print!("{diff}");
                }
                if differs {
                    std::process::exit(1);
                }
            }
        },

        Commands::Update { version } => {
            let method = kos::updater::detect_install_method()?;
            match method {
                kos::updater::InstallMethod::Homebrew => {
                    let formula = kos::updater::brew_formula_name();
                    println!("kos was installed via Homebrew. Run: brew upgrade {formula}");
                    return Ok(());
                }
                kos::updater::InstallMethod::LinuxPackageManager { manager } => {
                    println!(
                        "kos was installed via {manager}. Use your package manager to update."
                    );
                    return Ok(());
                }
                kos::updater::InstallMethod::DirectBinary => {}
            }

            let current_tag = env!("KOS_TAG");
            let target = version.as_deref();

            match kos::updater::check_for_update(target)? {
                Some(tag) if tag == current_tag => {
                    println!("Already up to date: {current_tag}");
                }
                Some(tag) => {
                    println!("Current: {current_tag}");
                    if target.is_some() {
                        println!("Target:  {tag}");
                    } else {
                        println!("Latest:  {tag}");
                    }
                    let new_tag = kos::updater::download_and_install(target)?;
                    println!("Updated to {new_tag}. Restart kos to use the new version.");
                }
                None => {
                    if let Some(v) = target {
                        println!("No release matching '{v}' found.");
                    } else {
                        println!("No releases found.");
                    }
                }
            }
        }

        Commands::Facts { action } => match action {
            FactsAction::Load { db, at, file } => {
                kos::facts::cli::load(&db_or_default(db, std::env::current_dir)?, at, &file)?
            }
            FactsAction::IngestScip {
                db,
                at,
                repo,
                commit,
                index,
                log,
                checkout,
                golist,
            } => kos::facts::cli::ingest_scip(&kos::facts::cli::IngestScip {
                db: &db_or_default(db, || Ok(checkout.clone()))?,
                at,
                repo: &repo,
                commit: &commit,
                index: &index,
                log: &log,
                checkout: &checkout,
                go_list: golist.as_deref(),
            })?,
            FactsAction::Import { db, file } => {
                kos::facts::cli::import(&db_or_default(db, std::env::current_dir)?, &file)?
            }
            FactsAction::Export { db, out } => {
                kos::facts::cli::export(&db_or_default(db, std::env::current_dir)?, out.as_deref())?
            }
            FactsAction::AsOf {
                db,
                at,
                entity,
                attribute,
                json,
            } => kos::facts::cli::as_of(
                &db_or_default(db, std::env::current_dir)?,
                at,
                entity.as_deref(),
                attribute.as_deref(),
                json,
            )?,
            FactsAction::Diff { db, from, to, json } => {
                kos::facts::cli::diff(&db_or_default(db, std::env::current_dir)?, from, to, json)?;
            }
            FactsAction::Refs {
                db,
                at,
                json,
                limit,
                checkout,
                query,
            } => kos::facts::cli::refs(
                &kos::facts::cli::ReadArgs {
                    db: &db_for_checkout(db, checkout.as_deref())?,
                    query: &query,
                    at,
                    json,
                    limit,
                },
                checkout.as_deref(),
            )?,
            FactsAction::Callers {
                db,
                at,
                json,
                limit,
                all,
                direct,
                depth,
                work,
                checkout,
                query,
            } => kos::facts::cli::callers(&kos::facts::cli::WalkArgs {
                read: kos::facts::cli::ReadArgs {
                    db: &db_for_checkout(db, checkout.as_deref())?,
                    query: &query,
                    at,
                    json,
                    limit,
                },
                depth,
                work,
                all,
                direct,
                checkout: checkout.as_deref(),
            })?,
            FactsAction::Callees {
                db,
                at,
                json,
                limit,
                all,
                depth,
                work,
                checkout,
                query,
            } => kos::facts::cli::callees(&kos::facts::cli::WalkArgs {
                read: kos::facts::cli::ReadArgs {
                    db: &db_for_checkout(db, checkout.as_deref())?,
                    query: &query,
                    at,
                    json,
                    limit,
                },
                depth,
                work,
                all,
                direct: true,
                checkout: checkout.as_deref(),
            })?,
            FactsAction::Impact {
                db,
                at,
                json,
                depth,
                work,
                checkout,
                query,
            } => kos::facts::cli::impact(&kos::facts::cli::WalkArgs {
                read: kos::facts::cli::ReadArgs {
                    db: &db_for_checkout(db, checkout.as_deref())?,
                    query: &query,
                    at,
                    json,
                    limit: 0,
                },
                depth,
                work,
                all: false,
                direct: false,
                checkout: checkout.as_deref(),
            })?,
            FactsAction::Impls {
                db,
                at,
                json,
                limit,
                query,
            } => kos::facts::cli::impls(&kos::facts::cli::ReadArgs {
                db: &db_or_default(db, std::env::current_dir)?,
                query: &query,
                at,
                json,
                limit,
            })?,
            FactsAction::Dependents {
                db,
                at,
                json,
                limit,
                query,
            } => kos::facts::cli::dependents(&kos::facts::cli::ReadArgs {
                db: &db_or_default(db, std::env::current_dir)?,
                query: &query,
                at,
                json,
                limit,
            })?,
            FactsAction::Where { checkout, json } => {
                let checkout = match checkout {
                    Some(c) => c,
                    None => std::env::current_dir()?,
                };
                kos::facts::store_path::where_cmd(&checkout, json)?;
            }
        },

        Commands::Version => {
            println!("kos {}", env!("KOS_LONG_VERSION"));
            println!("  version:    {}", env!("KOS_VERSION"));
            println!("  commit:     {}", env!("KOS_COMMIT"));
            // tagged and built are two distinct events; the delta between
            // them (CI queue latency, build duration) is real data. The tag
            // is the release reference the updater compares against.
            println!("  tagged:     {}  (release reference)", env!("KOS_TAG"));
            println!("  built:      {}  (compile event)", env!("KOS_BUILD_TIME"));
            println!("  channel:    {}", env!("KOS_CHANNEL"));
        }
    }

    Ok(())
}

/// Count node YAML files in a _kos/ graph directory.
fn count_nodes(kos_dir: &std::path::Path) -> usize {
    let nodes_dir = kos_dir.join("nodes");
    if !nodes_dir.exists() {
        return 0;
    }
    walkdir::WalkDir::new(nodes_dir)
        .into_iter()
        .filter_map(std::result::Result::ok)
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|ext| ext == "yaml" || ext == "yml")
        })
        .count()
}
