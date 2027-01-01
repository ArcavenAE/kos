use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::aging;
use crate::error::{KosError, Result};
use crate::findings::{self, FindingClass, FindingLoad};
use crate::model::{
    Commitment, Confidence, EdgeType, Examination, LEGAL_EDGE_TYPES, Node, NodeType,
    ProvenanceKind, SourceGrade,
};
use crate::workspace::{KOS_DIR, MANIFEST_FILE, Workspace};

#[derive(Debug)]
pub struct ValidationResult {
    pub node_id: String,
    pub path: String,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationResult {
    pub fn passed(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Aggregate outcome of validating one graph. The caller decides the
/// process exit code; `run` never exits, so multi-graph validation
/// can accumulate results across graphs (kos#54 / aae-orc-z67m).
#[derive(Debug, Default, Clone, Copy)]
pub struct Summary {
    pub total: usize,
    pub passed: usize,
    pub warnings: usize,
    pub failed: usize,
    pub parse_errors: usize,
    /// Findings examined across all three on-disk shapes.
    pub findings_total: usize,
    /// Findings that share a finding number with another file (structural
    /// failure; two files claiming the same finding).
    pub findings_failed: usize,
    /// Findings with an id/filename mismatch, or files that would not load.
    pub findings_warnings: usize,
    /// Probe briefs and ideas examined.
    pub slugs_total: usize,
    /// Probe briefs or ideas that share a slug with another file in the same
    /// directory; counted once per slug.
    pub slugs_failed: usize,
}

impl Summary {
    pub fn clean(&self) -> bool {
        self.failed == 0
            && self.parse_errors == 0
            && self.findings_failed == 0
            && self.slugs_failed == 0
    }

    pub fn merge(&mut self, other: &Summary) {
        self.total += other.total;
        self.passed += other.passed;
        self.warnings += other.warnings;
        self.failed += other.failed;
        self.parse_errors += other.parse_errors;
        self.findings_total += other.findings_total;
        self.findings_failed += other.findings_failed;
        self.findings_warnings += other.findings_warnings;
        self.slugs_total += other.slugs_total;
        self.slugs_failed += other.slugs_failed;
    }
}

/// The outcome of resolving and validating the graph nearest a directory.
#[derive(Debug)]
pub enum ScopedValidation {
    /// A graph was found and validated; carries its summary.
    Validated(Summary),
    /// The directory has a `_kos/` that exists but has no `kos.yaml` manifest.
    /// kos treats that as "not a graph" and walks up, so validating here would
    /// silently attribute a parent graph's result to this location. Refused;
    /// carries the offending `_kos/` path for the caller's message.
    BareKosDir(PathBuf),
    /// The nearest `kos.yaml` exists but does not read or parse, so there is
    /// no graph to validate. A pass here would hide a broken manifest
    /// (kos#164). Carries the path and the reader's message.
    BadManifest(crate::workspace::ManifestProblem),
}

/// A `_kos/` directory at `dir` that exists but carries no `kos.yaml` manifest.
///
/// A bare `_kos/` is a strong signal the user intended a graph here, yet kos
/// walks up past it to a parent graph. Without this check, `kos validate` run
/// from such a directory returns the parent graph's clean result as if it were
/// this repo's — the aae-orc-5z4p / aae-orc-z67m misattribution in a new form.
pub fn bare_kos_dir(dir: &Path) -> Option<PathBuf> {
    let kos = dir.join(KOS_DIR);
    if kos.is_dir() && !kos.join(MANIFEST_FILE).exists() {
        Some(kos)
    } else {
        None
    }
}

/// The nearest bare `_kos/` at or above `cwd`, searched up to (and including)
/// `stop_at` (the workspace root). Walking up, the FIRST `_kos/` encountered
/// decides: a manifest present means a real graph (validate it — return `None`);
/// a manifest absent means the bare directory to refuse. Levels with no `_kos/`
/// are transparent and the walk continues. A repo with no `_kos/` anywhere up
/// to the root returns `None`, preserving the existing "inherit the parent
/// graph" behaviour for graph-less subrepos.
///
/// This is the walk-up form of [`bare_kos_dir`]: it closes the case where
/// `kos validate` is run from a *subdirectory* of a bare-`_kos` repo, where a
/// cwd-only check would miss the bare directory and misattribute a parent
/// graph (aae-orc-5z4p).
pub fn nearest_bare_kos(cwd: &Path, stop_at: &Path) -> Option<PathBuf> {
    let stop = std::fs::canonicalize(stop_at).ok();
    let mut cur = std::fs::canonicalize(cwd).ok()?;
    loop {
        let kos = cur.join(KOS_DIR);
        if kos.is_dir() {
            return if kos.join(MANIFEST_FILE).exists() {
                None
            } else {
                Some(kos)
            };
        }
        if stop.as_deref() == Some(cur.as_path()) {
            break;
        }
        match cur.parent() {
            Some(parent) => cur = parent.to_path_buf(),
            None => break,
        }
    }
    None
}

/// The graphs a `graph::target` citation can be looked up in, by lowercased
/// graph_id. Each graph is read once, on first use.
#[derive(Debug, Default)]
pub struct Siblings {
    roots: BTreeMap<String, PathBuf>,
    loaded: RefCell<BTreeMap<String, Rc<SiblingGraph>>>,
}

#[derive(Debug)]
struct SiblingGraph {
    node_ids: HashSet<String>,
    findings: findings::FindingIndex,
}

impl Siblings {
    /// Every graph the workspace discovered. When two roots share a graph id,
    /// the workspace's resolution rule picks one, never the listing order.
    pub fn from_workspace(workspace: &Workspace) -> Self {
        let (graphs, _) = crate::workspace::resolve_graph_ids(&workspace.root, &workspace.graphs);
        Self::from_roots(graphs.iter().map(|g| (g.graph_id.clone(), g.path.clone())))
    }

    /// Graphs by id and root (the directory holding `nodes/` and `findings/`).
    /// Where a caller passes two roots with one id, the smaller canonical path
    /// answers, so the input order never decides.
    pub fn from_roots<I: IntoIterator<Item = (String, PathBuf)>>(roots: I) -> Self {
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let mut by_id: BTreeMap<String, PathBuf> = BTreeMap::new();
        for (id, path) in roots {
            let id = id.to_lowercase();
            match by_id.get(&id) {
                Some(kept) if canon(kept) <= canon(&path) => {}
                _ => {
                    by_id.insert(id, path);
                }
            }
        }
        Self {
            roots: by_id,
            loaded: RefCell::default(),
        }
    }

    fn graph(&self, id: &str) -> Option<Rc<SiblingGraph>> {
        let root = self.roots.get(id)?;
        if let Some(done) = self.loaded.borrow().get(id) {
            return Some(Rc::clone(done));
        }
        let node_ids = load_all_nodes(&root.join("nodes"))
            .map(|(_, ids)| ids)
            .unwrap_or_default();
        let graph = Rc::new(SiblingGraph {
            node_ids,
            findings: findings::FindingIndex::load(root),
        });
        self.loaded
            .borrow_mut()
            .insert(id.to_string(), Rc::clone(&graph));
        Some(graph)
    }
}

/// What one graph's edge-target check reads: its own findings, its own id and
/// the graphs a `graph::` citation may name.
#[derive(Debug, Default)]
pub struct Citations {
    owner: Option<String>,
    findings: findings::FindingIndex,
    siblings: Siblings,
}

/// The verdict on one edge target.
#[derive(Debug, PartialEq, Eq)]
enum Cited {
    Resolved,
    /// Two or more findings answer to the target.
    Ambiguous(Vec<String>),
    /// A plain target found nowhere in this graph (it may be a probe).
    NotFound,
    /// A `graph::` target that should resolve and does not: an error.
    Fails(String),
    /// A `graph::` target naming a graph this run cannot read.
    Unchecked(String),
}

impl Citations {
    /// The graph at `kos_root`, with `siblings` as the other graphs.
    pub fn load(kos_root: &Path, siblings: Siblings) -> Self {
        Self {
            owner: findings::load_manifest(kos_root).map(|m| m.graph_id.to_lowercase()),
            findings: findings::FindingIndex::load(kos_root),
            siblings,
        }
    }

    /// Whether `target` is written `graph::id` for a graph other than this one.
    fn names_another_graph(&self, target: &str) -> bool {
        target.split_once("::").is_some_and(|(graph, _)| {
            self.owner
                .as_deref()
                .is_none_or(|own| !own.eq_ignore_ascii_case(graph))
        })
    }

    fn check(&self, target: &str, known_ids: &HashSet<String>) -> Cited {
        if known_ids.contains(target) {
            return Cited::Resolved;
        }
        let from_findings =
            |index: &findings::FindingIndex, rest: &str, whose: &str| match index.resolve(rest) {
                findings::Citation::Resolved(_) => Cited::Resolved,
                findings::Citation::Ambiguous(c) => Cited::Ambiguous(c),
                _ => Cited::Fails(format!("'{rest}' is not a node or finding in {whose}")),
            };
        match target.split_once("::") {
            Some((graph, rest)) if !graph.is_empty() && !rest.is_empty() => {
                let graph = graph.to_lowercase();
                if self.owner.as_deref() == Some(graph.as_str()) {
                    if known_ids.contains(rest) {
                        return Cited::Resolved;
                    }
                    return from_findings(&self.findings, rest, "this graph");
                }
                match self.siblings.graph(&graph) {
                    Some(sibling) if sibling.node_ids.contains(rest) => Cited::Resolved,
                    Some(sibling) => {
                        from_findings(&sibling.findings, rest, &format!("graph '{graph}'"))
                    }
                    None => Cited::Unchecked(format!("graph '{graph}' is not in this workspace")),
                }
            }
            _ => match self.findings.resolve(target) {
                findings::Citation::Resolved(_) => Cited::Resolved,
                findings::Citation::Ambiguous(c) => Cited::Ambiguous(c),
                _ => Cited::NotFound,
            },
        }
    }
}

/// Resolve the graph nearest `cwd` and validate it — but first refuse the
/// aae-orc-5z4p misattribution. If a bare `_kos/` (a `_kos/` with no `kos.yaml`)
/// sits at or above `cwd` up to the workspace root, return
/// [`ScopedValidation::BareKosDir`] instead of validating a walked-up parent
/// graph and reporting it as this repo's.
pub fn run_nearest(workspace: &Workspace, cwd: &Path) -> Result<ScopedValidation> {
    run_nearest_with(workspace, cwd, run_with)
}

/// [`run_nearest`] for the duplicate-id section alone (`--only duplicate-ids`).
pub fn run_nearest_duplicate_ids(workspace: &Workspace, cwd: &Path) -> Result<ScopedValidation> {
    run_nearest_with(workspace, cwd, |path, _| run_duplicate_ids(path))
}

fn run_nearest_with(
    workspace: &Workspace,
    cwd: &Path,
    pass: fn(&Path, Siblings) -> Result<Summary>,
) -> Result<ScopedValidation> {
    if let Some(bare) = nearest_bare_kos(cwd, &workspace.root) {
        return Ok(ScopedValidation::BareKosDir(bare));
    }
    if let Some(problem) = workspace.nearest_manifest_problem(cwd) {
        return Ok(ScopedValidation::BadManifest(problem.clone()));
    }

    let summary = if let Some(graph) = workspace.nearest_graph(cwd) {
        eprintln!("Validating graph: {} ({})", graph.graph_id, graph.scope);
        pass(&graph.path, Siblings::from_workspace(workspace))?
    } else {
        pass(&workspace.node_root(), Siblings::default())?
    };
    Ok(ScopedValidation::Validated(summary))
}

/// Run only the duplicate-finding-id section, with its own exit status
/// (aae-orc-dq328). A duplicate id is structural, so it may gate (ADR-007);
/// everything else `run` reports stays advisory. This prints no node results
/// and no warnings, and the returned `Summary` carries only the findings
/// counts, so `clean()` is false exactly when two files claim one number.
pub fn run_duplicate_ids(kos_root: &Path) -> Result<Summary> {
    let findings = validate_findings(kos_root, true)?;
    Ok(Summary {
        findings_total: findings.total,
        findings_failed: findings.failed,
        ..Summary::default()
    })
}

/// Run the validate subcommand against all nodes in the kos root. A
/// `graph::target` naming another graph is reported as unchecked; see
/// [`run_in`].
pub fn run(kos_root: &Path) -> Result<Summary> {
    run_with(kos_root, Siblings::default())
}

/// [`run`], with the other graphs of `workspace` readable, so a `graph::target`
/// that names one of them is resolved there and fails when it does not exist.
pub fn run_in(kos_root: &Path, workspace: &Workspace) -> Result<Summary> {
    run_with(kos_root, Siblings::from_workspace(workspace))
}

/// [`run`] against the given sibling graphs.
pub fn run_with(kos_root: &Path, siblings: Siblings) -> Result<Summary> {
    let nodes_dir = kos_root.join("nodes");
    if !nodes_dir.exists() {
        println!("no nodes/ directory found at {}", kos_root.display());
        return Ok(Summary::default());
    }

    // First pass: load all nodes and collect IDs
    let (nodes, known_ids) = load_all_nodes(&nodes_dir)?;
    let citations = Citations::load(kos_root, siblings);

    // Second pass: validate parsed nodes, skip parse errors
    let mut results: Vec<ValidationResult> = Vec::new();
    let mut parse_error_count = 0;

    let parents: HashMap<&str, &Node> = nodes
        .iter()
        .filter_map(|n| match n {
            LoadedNode::Parsed(node, _) => Some((node.id.as_str(), &**node)),
            LoadedNode::ParseError => None,
        })
        .collect();

    let graph_nodes: Vec<&Node> = parents.values().copied().collect();
    let manifest = findings::load_manifest(kos_root);
    let owner = manifest.as_ref().map(|m| m.graph_id.as_str());
    let mut manifest_warnings = 0;
    let max_age = match manifest
        .as_ref()
        .and_then(|m| m.checked_on_max_age_days.as_ref())
    {
        None => aging::DEFAULT_MAX_AGE_DAYS,
        Some(value) => value.as_u64().unwrap_or_else(|| {
            println!(
                "  WARN  kos.yaml: checked_on_max_age_days {value} cannot be used; using {}",
                aging::DEFAULT_MAX_AGE_DAYS
            );
            manifest_warnings += 1;
            aging::DEFAULT_MAX_AGE_DAYS
        }),
    };
    let today = jiff::tz::Offset::UTC
        .to_datetime(jiff::Timestamp::now())
        .date();
    let mut aging = aging::warnings(&graph_nodes, today, max_age, owner);

    for loaded in &nodes {
        match loaded {
            LoadedNode::Parsed(node, rel_path) => {
                let mut result = validate_node(node, rel_path, &known_ids, &citations);
                result
                    .warnings
                    .extend(aging.remove(&node.id).unwrap_or_default());
                result
                    .warnings
                    .extend(undermined_parent_warnings(node, &parents, owner));
                results.push(result);
            }
            LoadedNode::ParseError => {
                parse_error_count += 1;
            }
        }
    }

    // Output
    let mut pass_count = 0;
    let mut warn_count = manifest_warnings;
    let mut fail_count = 0;

    for r in &results {
        if r.errors.is_empty() && r.warnings.is_empty() {
            pass_count += 1;
            println!("  PASS  {}", r.node_id);
        } else if r.errors.is_empty() {
            warn_count += 1;
            println!("  WARN  {}", r.node_id);
            for w in &r.warnings {
                println!("        ⚠ {w}");
            }
        } else {
            fail_count += 1;
            println!("  FAIL  {}", r.node_id);
            for e in &r.errors {
                println!("        ✗ {e}");
            }
            for w in &r.warnings {
                println!("        ⚠ {w}");
            }
        }
    }

    let total = results.len() + parse_error_count;
    println!();
    println!(
        "{total} nodes: {pass_count} passed, {warn_count} warnings, {fail_count} failed, {parse_error_count} parse errors",
    );

    // Findings pass; a second section over _kos/findings/. Findings are not
    // under nodes/, so the node passes above never saw them; the collision
    // between two files claiming the same finding number went unnoticed.
    let findings = validate_findings(kos_root, false)?;

    // Probe briefs and ideas: no counter allocates them, so the failure is two
    // files taking one slug (opaque-finding-ids design, 2.6).
    let mut slugs = SlugReport::default();
    for (dir, label) in [("probes", "probes"), ("ideas", "ideas")] {
        validate_slugs(kos_root, dir, label, &mut slugs);
    }

    Ok(Summary {
        total,
        passed: pass_count,
        warnings: warn_count,
        failed: fail_count,
        parse_errors: parse_error_count,
        findings_total: findings.total,
        findings_failed: findings.failed,
        findings_warnings: findings.warnings,
        slugs_total: slugs.total,
        slugs_failed: slugs.failed,
    })
}

/// Counts from the probes and ideas passes, folded into the returned `Summary`.
#[derive(Default)]
struct SlugReport {
    total: usize,
    failed: usize,
}

/// The slug a probe or idea file answers to: its stem, lowercased, with a probe
/// brief's leading `brief-` dropped. `.md`, `.yaml` and `.yml` all count, so
/// `brief-a.md` and `brief-a.yaml` are one slug.
fn artifact_slug(dir: &str, path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?;
    if !matches!(ext, "md" | "yaml" | "yml") {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.to_lowercase();
    match dir {
        "probes" => Some(stem.strip_prefix("brief-").unwrap_or(&stem).to_string()),
        _ => Some(stem),
    }
}

/// Fail on two files in `_kos/<dir>/` that take one slug. Directories (a
/// probe's work product) are not briefs and are skipped. Prints a section only
/// when there is a collision to report.
fn validate_slugs(kos_root: &Path, dir: &str, label: &str, report: &mut SlugReport) {
    let Ok(read) = std::fs::read_dir(kos_root.join(dir)) else {
        return;
    };
    let mut by_slug: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in read.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(slug) = artifact_slug(dir, &path) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        by_slug.entry(slug).or_default().push(name);
        report.total += 1;
    }
    for (slug, mut names) in by_slug {
        if names.len() > 1 {
            names.sort();
            report.failed += 1;
            println!();
            println!("=== {label} ===");
            println!(
                "  FAIL  slug '{slug}' taken by {} files: {}",
                names.len(),
                names.join(", ")
            );
        }
    }
}

/// Counts from the findings pass, folded into the returned `Summary`.
#[derive(Default)]
struct FindingsReport {
    total: usize,
    failed: usize,
    warnings: usize,
}

/// Validate findings: fail on two files claiming the same finding number, warn
/// on id/filename drift and on files that will not load. Shape is never an
/// error; pure yaml, md+frontmatter, and legacy bare md are all valid. A
/// duplicate id is structural well-formedness (may gate per ADR-007), not a
/// health metric.
fn validate_findings(kos_root: &Path, duplicates_only: bool) -> Result<FindingsReport> {
    // A manifest that exists but does not parse stops the pass here, whether
    // or not there is a findings/ directory (kos#164).
    let manifest = findings::read_manifest(kos_root)?;
    let mut report = FindingsReport::default();
    let findings_dir = kos_root.join("findings");
    if !findings_dir.exists() {
        return Ok(report);
    }
    let findings_dir = findings_dir.as_path();

    // The prefixes this graph knows, its owner, and where its numbered
    // sequence was closed (opaque-finding-ids design, 2.3 and 2.4).
    let owner = manifest.as_ref().map(|m| m.graph_id.to_lowercase());
    let numbered_through = manifest
        .as_ref()
        .and_then(|m| m.findings.as_ref())
        .and_then(|f| f.numbered_through);
    let declared = findings::declared_graph_ids(kos_root);
    let known = findings::known_prefixes(kos_root);
    let mut id_warnings: Vec<String> = Vec::new();
    let mut seen_ids: BTreeMap<String, usize> = BTreeMap::new();
    for id in &declared {
        if !findings::graph_id_is_prefix_shaped(id) {
            id_warnings.push(format!(
                "graph_id '{id}' cannot be a finding-id prefix: it must start with a letter and use only [a-z0-9-] once lowercased"
            ));
        }
        *seen_ids.entry(id.to_lowercase()).or_default() += 1;
    }
    for (id, n) in &seen_ids {
        if *n > 1 {
            id_warnings.push(format!(
                "graph_id '{id}' is declared by {n} graphs; a finding-id prefix must name one graph"
            ));
        }
    }
    let mut by_slug: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    let loads = match findings::load_findings(findings_dir) {
        Ok(l) => l,
        Err(e) => {
            println!();
            println!("=== findings ===");
            println!("  could not read findings/: {e}");
            return Ok(report);
        }
    };

    // Group loaded findings by finding number so two files claiming the same
    // number are visible; carry an id/stem-drift warning per file.
    let mut by_key: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut drift: Vec<(String, String)> = Vec::new();
    let mut unloadable: Vec<(String, String)> = Vec::new();

    for load in loads {
        match load {
            FindingLoad::Loaded(l) => {
                report.total += 1;
                let class = findings::classify_finding_id(&l.node.id, &known);
                match &class.class {
                    FindingClass::Unrecognised => id_warnings.push(format!(
                        "unrecognised finding id '{}': not numbered, and no known prefix ({})",
                        l.node.id,
                        if known.is_empty() {
                            "none declared".to_string()
                        } else {
                            known.join(", ")
                        }
                    )),
                    FindingClass::Opaque { prefix } => {
                        if let Some(owner) = owner.as_deref().filter(|o| *o != prefix) {
                            id_warnings.push(format!(
                                "finding id '{}' carries prefix '{prefix}' but this graph is '{owner}'; a relocated finding keeps its id, so record it in the relocation index",
                                l.node.id
                            ));
                        }
                    }
                    FindingClass::Numbered(number) => {
                        if let Some(through) = numbered_through
                            && number.is_none_or(|n| n > through)
                        {
                            id_warnings.push(format!(
                                    "numbered finding '{}' is above findings.numbered_through ({through}); new findings take minted ids",
                                    l.node.id
                                ));
                        }
                    }
                    _ => {}
                }
                if let Some(slug) = findings::classify_finding_id(&l.stem, &known).slug {
                    by_slug.entry(slug).or_default().insert(class.key.clone());
                }
                by_key
                    .entry(class.key)
                    .or_default()
                    .push((l.node.id.clone(), l.stem.clone()));
                if l.node.id != l.stem {
                    drift.push((l.node.id.clone(), l.stem.clone()));
                }
            }
            FindingLoad::Unloadable { path, error } => {
                report.total += 1;
                let name = path
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or("?")
                    .to_string();
                unloadable.push((name, error));
            }
        }
    }

    println!();
    println!("=== findings ===");

    // Duplicate finding numbers; the structural failure.
    for (key, members) in &by_key {
        if members.len() > 1 {
            report.failed += 1;
            println!(
                "  FAIL  duplicate finding number '{key}' across {} files:",
                members.len()
            );
            for (id, stem) in members {
                if id == stem {
                    println!("        ✗ {stem}");
                } else {
                    println!("        ✗ {stem} (id '{id}')");
                }
            }
        }
    }

    // id/filename drift; a warning, not a failure.
    for (id, stem) in drift.iter().filter(|_| !duplicates_only) {
        report.warnings += 1;
        println!("  WARN  id '{id}' does not match filename stem '{stem}'");
    }

    // Finding-id shape: unrecognised ids, relocated prefixes, numbers above
    // the closed sequence, and graph_ids that cannot serve as prefixes.
    for w in id_warnings.iter().filter(|_| !duplicates_only) {
        report.warnings += 1;
        println!("  WARN  {w}");
    }

    // One slug under distinct ids: the id is the citation, so the slug stops
    // resolving as an alias. A warning, because the ids are still distinct.
    for (slug, keys) in by_slug.iter().filter(|_| !duplicates_only) {
        if keys.len() > 1 {
            report.warnings += 1;
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            println!(
                "  WARN  slug '{slug}' is used by {} distinct finding ids ({}); cite these by id",
                keys.len(),
                keys.join(", ")
            );
        }
    }

    // Files that would not load at all; kept visible as a warning.
    for (name, error) in unloadable.iter().filter(|_| !duplicates_only) {
        report.warnings += 1;
        println!("  WARN  could not load {name}: {error}");
    }

    println!();
    if duplicates_only {
        println!(
            "{} findings: {} duplicate-id failures",
            report.total, report.failed
        );
    } else {
        println!(
            "{} findings: {} duplicate-id failures, {} warnings",
            report.total, report.failed, report.warnings
        );
    }

    Ok(report)
}

/// A loaded node: either successfully parsed or failed to parse.
enum LoadedNode {
    Parsed(Box<Node>, String),
    ParseError,
}

/// Load all YAML files from nodes/**/*.yaml.
fn load_all_nodes(nodes_dir: &Path) -> Result<(Vec<LoadedNode>, HashSet<String>)> {
    let mut nodes = Vec::new();
    let mut known_ids = HashSet::new();

    for entry in walkdir::WalkDir::new(nodes_dir)
        .into_iter()
        .filter_map(std::result::Result::ok)
    {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("yaml") {
            continue;
        }

        let rel_path = path
            .strip_prefix(nodes_dir)
            .unwrap_or(path)
            .display()
            .to_string();

        let content = std::fs::read_to_string(path).map_err(KosError::Io)?;
        match crate::yaml::from_str::<Node>(&content) {
            Ok(mut node) => {
                node.source_path = path.to_path_buf();
                known_ids.insert(node.id.clone());
                nodes.push(LoadedNode::Parsed(Box::new(node), rel_path));
            }
            Err(e) => {
                // Parse error is the complete report; no further validation
                println!("  PARSE ERROR  {rel_path}: {e}");
                nodes.push(LoadedNode::ParseError);
            }
        }
    }

    Ok((nodes, known_ids))
}

/// One target of an edge, `conditional_on` or `promoted_from`. A plain target
/// found nowhere only warns (it may be a finding or probe); a `graph::` target
/// naming this graph or a workspace graph that resolves nowhere is an error;
/// one naming a graph outside the workspace warns "not checked". `label` names
/// the kind of target in the message.
fn check_target(
    label: &str,
    target: &str,
    known_ids: &HashSet<String>,
    citations: &Citations,
    errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    if known_ids.contains(target) {
        return;
    }
    match citations.check(target, known_ids) {
        Cited::Resolved => {}
        Cited::Ambiguous(candidates) => warnings.push(format!(
            "{label} '{target}' is ambiguous: it names {} findings ({})",
            candidates.len(),
            candidates.join(", ")
        )),
        Cited::Fails(why) => errors.push(format!("{label} '{target}' does not resolve: {why}")),
        Cited::Unchecked(why) => {
            warnings.push(format!("{label} '{target}' was not checked: {why}"));
        }
        Cited::NotFound => warnings.push(format!(
            "{label} '{target}' not found in nodes/ (may be a finding or probe)"
        )),
    }
}

/// Why a `conditional_on` parent no longer supports the nodes that depend on
/// it: the states design section 4 names. A `questioned` or `frontier` parent
/// is the normal case and is not listed; neither is a value outside a
/// vocabulary, which fails the parent on its own.
fn undermined_reasons(parent: &Node) -> Vec<String> {
    let mut reasons = Vec::new();
    match parent.confidence {
        Confidence::Graveyard => reasons.push("confidence is graveyard".to_string()),
        Confidence::Placeholder => reasons.push("confidence is placeholder".to_string()),
        _ => {}
    }
    if parent.examination == Some(Examination::RuledOut) {
        reasons.push("examination is ruled-out".to_string());
    }
    if parent.commitment == Some(Commitment::Abandoned) {
        reasons.push("commitment is abandoned".to_string());
    }
    reasons
}

/// The warnings for one node whose `conditional_on` parents, read from the
/// graph being checked, are undermined now. validate keeps no record of an
/// earlier run, so it cannot see a parent change; it warns on the state. A
/// parent that is a finding, unreadable, or in another graph is resolved for
/// existence only (check 3c) and gives no warning here. A warning only, never a
/// failure and never a move (SOUL section 8, ADR-007).
fn undermined_parent_warnings(
    node: &Node,
    parents: &HashMap<&str, &Node>,
    owner: Option<&str>,
) -> Vec<String> {
    // Plain and own-graph `graph::` spellings name one parent, warned once.
    let named: BTreeSet<&str> = node
        .conditional_on
        .iter()
        .map(|r| aging::plain(&r.target, owner))
        .collect();
    named
        .into_iter()
        .filter_map(|target| {
            let parent = parents.get(target)?;
            let reasons = undermined_reasons(parent);
            if reasons.is_empty() {
                return None;
            }
            Some(format!(
                "conditional_on parent '{}' is undermined ({}): this node's argument depends on it, so review it",
                target,
                reasons.join(" and ")
            ))
        })
        .collect()
}

pub(crate) fn validate_node(
    node: &Node,
    rel_path: &str,
    known_ids: &HashSet<String>,
    citations: &Citations,
) -> ValidationResult {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    // 1. Filename matches id
    let expected_filename = format!("{}.yaml", node.id);
    if let Some(actual_filename) = Path::new(rel_path).file_name().and_then(|f| f.to_str())
        && actual_filename != expected_filename
    {
        errors.push(format!(
            "filename '{actual_filename}' does not match id '{}'",
            node.id
        ));
    }

    // 2. File is in correct confidence directory
    let expected_dir = node.confidence.directory();
    if let Some(parent) = Path::new(rel_path).parent().and_then(|p| p.to_str())
        && parent != expected_dir
    {
        errors.push(format!(
            "in directory '{parent}' but confidence is '{}' (expected '{expected_dir}/')",
            node.confidence
        ));
    }

    // 3. Edge targets resolve. A plain target found nowhere only warns (it may be a
    // finding or probe); a `graph::` target naming this graph or a workspace graph
    // that resolves nowhere is an error; one naming a graph outside the workspace
    // warns "not checked". A workspace graph whose nodes fail to load counts as
    // empty, so its targets error rather than skip.
    for edge in node.all_edges() {
        check_target(
            "edge target",
            &edge.target,
            known_ids,
            citations,
            &mut errors,
            &mut warnings,
        );

        // 3b. Edge type is in the schema vocabulary. The loader is lenient so
        // one bad edge never hides a node from readers; the gate lives here,
        // at authorship, where the author can still fix it.
        if let Some(raw) = edge.edge_type.unknown_value() {
            errors.push(format!(
                "edge to '{}' has unknown type '{raw}' (expected one of: {})",
                edge.target,
                LEGAL_EDGE_TYPES.join(", ")
            ));
        }
    }

    // 3c. v0.4: `conditional_on` and `promoted_from` targets resolve as edge
    // targets do (design section 4).
    for r in &node.conditional_on {
        check_target(
            "conditional_on target",
            &r.target,
            known_ids,
            citations,
            &mut errors,
            &mut warnings,
        );
    }
    // `out_of_scope` and `replaces` targets resolve the same way but never fail
    // the node (aae-orc-gq1c, aae-orc-eym4j): what would be an error is
    // reported as a warning.
    let out_of_scope = node.out_of_scope.iter().map(|r| ("out_of_scope target", r));
    let replaces = node.replaces.iter().map(|r| ("replaces target", r));
    for (label, r) in out_of_scope.chain(replaces) {
        let mut unresolved = Vec::new();
        check_target(
            label,
            &r.target,
            known_ids,
            citations,
            &mut unresolved,
            &mut warnings,
        );
        warnings.append(&mut unresolved);
    }
    // The replacement checks read one graph, so say when a `replaces` target
    // that resolves is in another.
    let by_field = node.replaces.iter().map(|r| ("replaces", r.target.clone()));
    let by_edge = node
        .all_edges()
        .into_iter()
        .filter(|e| e.edge_type == EdgeType::Supersedes)
        .map(|e| ("supersedes", e.target));
    for (spelling, target) in by_field.chain(by_edge) {
        if citations.names_another_graph(&target)
            && citations.check(&target, known_ids) == Cited::Resolved
        {
            warnings.push(format!(
                "{spelling} target '{target}' was not checked for its state: these checks look within one graph"
            ));
        }
    }
    if let Some(p) = &node.provenance {
        for r in &p.promoted_from {
            check_target(
                "promoted_from target",
                &r.target,
                known_ids,
                citations,
                &mut errors,
                &mut warnings,
            );
        }
    }

    // 3d. v0.4: a value outside a vocabulary. The loader keeps the raw text so
    // the node still reads; the gate lives here, at authorship.
    let mut illegal = |field: &str, raw: Option<&str>, legal: &[&str]| {
        if let Some(raw) = raw {
            errors.push(format!(
                "{field} '{raw}' is not legal (expected one of: {})",
                legal.join(", ")
            ));
        }
    };
    illegal(
        "examination",
        node.examination
            .as_ref()
            .and_then(Examination::unknown_value),
        Examination::LEGAL,
    );
    illegal(
        "commitment",
        node.commitment.as_ref().and_then(Commitment::unknown_value),
        Commitment::LEGAL,
    );
    illegal(
        "source_grade",
        node.source_grade
            .as_ref()
            .and_then(SourceGrade::unknown_value),
        SourceGrade::LEGAL,
    );
    illegal(
        "provenance.kind",
        node.provenance
            .as_ref()
            .and_then(|p| p.kind.as_ref())
            .and_then(ProvenanceKind::unknown_value),
        ProvenanceKind::LEGAL,
    );

    // 4. Graveyard type-specific: should have graveyard section
    if node.node_type == NodeType::Graveyard && node.graveyard.is_none() {
        warnings.push("type is 'graveyard' but missing graveyard section (approach, context, finding, ruling, reopener)".to_string());
    }

    ValidationResult {
        node_id: node.id.clone(),
        path: rel_path.to_string(),
        errors,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// A minimal but valid kos root: one well-formed bedrock node, plus a
    /// findings/ dir the caller populates. Findings validation only runs when
    /// nodes/ exists, so the node is required scaffolding.
    fn scaffold() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let bedrock = root.join("nodes").join("bedrock");
        fs::create_dir_all(&bedrock).unwrap();
        fs::write(
            bedrock.join("elem-anchor.yaml"),
            "id: elem-anchor\ntype: element\nconfidence: bedrock\ntitle: anchor\ncontent: a body\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("findings")).unwrap();
        (dir, root)
    }

    fn write_finding(root: &Path, name: &str, text: &str) {
        fs::write(root.join("findings").join(name), text).unwrap();
    }

    #[test]
    fn duplicate_finding_number_fails() {
        let (_guard, root) = scaffold();
        // Two distinct findings, different slugs, SAME number; the collision.
        write_finding(
            &root,
            "finding-123-harness-invocation.md",
            "# harness invocation\n\n**Date:** 2026-08-01\n\nbody one\n",
        );
        write_finding(
            &root,
            "finding-123-org-owned-fork.md",
            "# org owned fork\n\n**Date:** 2026-08-02\n\nbody two\n",
        );

        let summary = run(&root).unwrap();
        assert!(
            !summary.clean(),
            "a duplicate finding number must fail the graph"
        );
        assert_eq!(summary.findings_total, 2);
        assert_eq!(summary.findings_failed, 1);
    }

    #[test]
    fn a_number_shared_by_three_files_is_one_failure() {
        let (_guard, root) = scaffold();
        for slug in ["alpha", "beta", "gamma"] {
            write_finding(
                &root,
                &format!("finding-310-{slug}.md"),
                "# t\n\n**Date:** 2026-08-01\n\nbody\n",
            );
        }
        let summary = run(&root).unwrap();
        assert!(!summary.clean());
        assert_eq!(summary.findings_total, 3);
        assert_eq!(summary.findings_failed, 1, "one collision counts once");
    }

    /// A graph with one node, `elem-citer`, whose edges name `targets`.
    fn citing_graph(targets: &[&str], findings: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let (guard, root) = scaffold();
        manifest(&root, ORC);
        let mut yaml = String::from(
            "id: elem-citer\ntype: element\nconfidence: bedrock\ntitle: citer\ncontent: body\nedges:\n",
        );
        for t in targets {
            yaml.push_str(&format!("  - target: {t}\n    type: derives\n"));
        }
        fs::write(root.join("nodes/bedrock/elem-citer.yaml"), yaml).unwrap();
        for f in findings {
            write_finding(&root, &format!("{f}.md"), MD);
        }
        (guard, root)
    }

    #[test]
    fn a_short_citation_that_resolves_to_a_finding_does_not_warn() {
        let (_g, root) = citing_graph(
            &[
                "finding-173",
                "finding-aae-orc-k3m9",
                "bd-ids",
                "aae-orc::finding-173",
            ],
            &["finding-173-bd-ids", "finding-aae-orc-k3m9-minted"],
        );
        let summary = run(&root).unwrap();
        assert_eq!(summary.warnings, 0, "every citation resolves to a finding");
    }

    #[test]
    fn the_ambiguous_warning_names_the_count_and_every_candidate() {
        let citations = Citations {
            owner: None,
            findings: findings::FindingIndex::from_stems(
                ["finding-300-a", "finding-300-b"],
                Vec::new(),
                None,
            ),
            siblings: Siblings::default(),
        };
        let node: Node = crate::yaml::from_str(
            "id: elem-c\ntype: element\nconfidence: bedrock\ntitle: c\ncontent: b\nedges:\n  - target: finding-300\n    type: derives\n",
        )
        .unwrap();
        let result = validate_node(&node, "bedrock/elem-c.yaml", &HashSet::new(), &citations);
        assert_eq!(result.warnings.len(), 1);
        let w = &result.warnings[0];
        assert!(
            w.contains("is ambiguous") && w.contains("names 2 findings"),
            "{w}"
        );
        assert!(
            w.contains("finding-300-a") && w.contains("finding-300-b"),
            "{w}"
        );
    }

    #[test]
    fn a_citation_that_resolves_nowhere_still_warns() {
        let (_g, root) = citing_graph(&["finding-999"], &["finding-173-bd-ids"]);
        let summary = run(&root).unwrap();
        assert_eq!(summary.warnings, 1);
    }

    #[test]
    fn an_ambiguous_citation_warns() {
        let (_g, root) = citing_graph(&["finding-300"], &["finding-300-a", "finding-300-b"]);
        let summary = run(&root).unwrap();
        assert_eq!(summary.warnings, 1);
    }

    #[test]
    fn an_own_graph_target_that_resolves_nowhere_fails() {
        let (_g, root) = citing_graph(&["aae-orc::elem-missing"], &[]);
        let summary = run(&root).unwrap();
        assert_eq!(summary.failed, 1, "a namespaced target must resolve");
    }

    /// `targets` cited from a graph that has `own_findings`, with a sibling
    /// graph `b` that holds `b_findings` and the node `elem-anchor`.
    fn run_beside_b(targets: &[&str], own_findings: &[&str], b_findings: &[&str]) -> Summary {
        let (_g, root) = citing_graph(targets, own_findings);
        let (_gb, b_root) = scaffold();
        for f in b_findings {
            write_finding(&b_root, &format!("{f}.md"), MD);
        }
        let siblings = Siblings::from_roots([("b".to_string(), b_root)]);
        run_with(&root, siblings).unwrap()
    }

    /// Two roots that share one graph id, one holding `elem-left` and the
    /// other `elem-right`; which answers must not depend on input order.
    #[test]
    fn two_roots_with_one_id_give_one_answer_in_both_orders() {
        let (_ga, a_root) = scaffold();
        let (_gb, b_root) = scaffold();
        let which = |first: &PathBuf, second: &PathBuf| {
            let s = Siblings::from_roots([
                ("x".to_string(), first.clone()),
                ("x".to_string(), second.clone()),
            ]);
            s.roots.get("x").cloned().unwrap()
        };
        assert_eq!(which(&a_root, &b_root), which(&b_root, &a_root));
        let smaller = std::cmp::min(&a_root, &b_root).clone();
        assert_eq!(
            which(&a_root, &b_root),
            smaller,
            "rule 3: the smallest path"
        );
    }

    #[test]
    fn a_workspace_with_a_shared_id_gives_the_resolved_root_in_both_orders() {
        use crate::model::{GraphInclude, GraphManifest, GraphScope, GraphSource};
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path().to_path_buf();
        let mk = |dir: &str, git_dir: bool| {
            let repo = r.join(dir);
            std::fs::create_dir_all(repo.join("_kos")).unwrap();
            if git_dir {
                std::fs::create_dir_all(repo.join(".git")).unwrap();
            } else {
                std::fs::write(repo.join(".git"), "gitdir: elsewhere\n").unwrap();
            }
            GraphSource {
                graph_id: "x".into(),
                path: repo.join("_kos"),
                scope: GraphScope::Repo,
                manifest: GraphManifest {
                    graph_id: "x".into(),
                    scope: GraphScope::Repo,
                    description: None,
                    schema_version: "0.3".into(),
                    includes: Vec::<GraphInclude>::new(),
                    findings: None,
                    checked_on_max_age_days: None,
                },
            }
        };
        let graphs = vec![mk("a-wt", false), mk("alpha", true)];
        let want = r.join("alpha").join("_kos");
        for order in [
            graphs.clone(),
            graphs.iter().rev().cloned().collect::<Vec<_>>(),
        ] {
            let ws = Workspace {
                root: r.clone(),
                kos_root: r.clone(),
                graphs: order,
                manifest_errors: Vec::new(),
            };
            let s = Siblings::from_workspace(&ws);
            assert_eq!(s.roots.get("x"), Some(&want));
        }
    }

    #[test]
    fn a_target_in_a_sibling_graph_resolves_there() {
        let s = run_beside_b(
            &["b::elem-anchor", "b::finding-7", "B::finding-007-x"],
            &[],
            &["finding-007-x"],
        );
        assert_eq!((s.failed, s.warnings), (0, 0));
    }

    #[test]
    fn a_target_missing_from_a_sibling_graph_fails() {
        let s = run_beside_b(&["b::elem-nope"], &[], &[]);
        assert_eq!(s.failed, 1);
    }

    #[test]
    fn a_graph_form_never_resolves_to_a_local_file_of_the_same_number() {
        // The citing graph has finding-024; b does not. The citation means b's.
        let s = run_beside_b(&["b::finding-024"], &["finding-024-local"], &[]);
        assert_eq!(s.failed, 1);
    }

    #[test]
    fn a_target_naming_a_graph_outside_the_workspace_warns_and_does_not_fail() {
        let s = run_beside_b(&["elsewhere::elem-x"], &[], &[]);
        assert_eq!((s.failed, s.warnings), (0, 1));
    }

    #[test]
    fn an_own_graph_target_that_resolves_passes() {
        let (_g, root) = citing_graph(
            &["aae-orc::elem-anchor", "aae-orc::finding-173"],
            &["finding-173-x"],
        );
        let s = run(&root).unwrap();
        assert_eq!((s.failed, s.warnings), (0, 0));
    }

    fn write_in(root: &Path, dir: &str, name: &str) {
        let d = root.join(dir);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(name), "slug: x\n").unwrap();
    }

    #[test]
    fn two_probe_briefs_with_one_slug_fail() {
        let (_g, root) = scaffold();
        write_in(&root, "probes", "brief-alpha.md");
        write_in(&root, "probes", "brief-alpha.yaml");
        let summary = run(&root).unwrap();
        assert!(!summary.clean(), "one slug in two files must fail");
        assert_eq!(summary.slugs_total, 2);
        assert_eq!(summary.slugs_failed, 1, "one collision counts once");
    }

    #[test]
    fn two_ideas_with_one_slug_fail() {
        let (_g, root) = scaffold();
        write_in(&root, "ideas", "same-idea.md");
        write_in(&root, "ideas", "Same-Idea.yaml");
        let summary = run(&root).unwrap();
        assert_eq!(summary.slugs_failed, 1);
        assert!(!summary.clean());
    }

    #[test]
    fn a_probe_brief_and_a_bare_file_in_probes_share_a_slug() {
        let (_g, root) = scaffold();
        write_in(&root, "probes", "brief-alpha.md");
        write_in(&root, "probes", "alpha.md");
        let summary = run(&root).unwrap();
        assert_eq!(summary.slugs_failed, 1, "brief- is not part of the slug");
    }

    #[test]
    fn a_directory_named_like_a_brief_is_not_a_second_file() {
        let (_g, root) = scaffold();
        write_in(&root, "probes", "brief-alpha.yaml");
        fs::create_dir_all(root.join("probes/brief-alpha.md")).unwrap();
        let summary = run(&root).unwrap();
        assert_eq!((summary.slugs_total, summary.slugs_failed), (1, 0));
    }

    #[test]
    fn a_yml_file_takes_its_slug_like_any_other_extension() {
        let (_g, root) = scaffold();
        write_in(&root, "ideas", "shared.yml");
        write_in(&root, "ideas", "shared.md");
        let summary = run(&root).unwrap();
        assert_eq!((summary.slugs_total, summary.slugs_failed), (2, 1));
    }

    #[test]
    fn distinct_probe_and_idea_slugs_pass() {
        let (_g, root) = scaffold();
        write_in(&root, "probes", "brief-alpha.md");
        write_in(&root, "probes", "brief-beta.yaml");
        write_in(&root, "ideas", "alpha.md");
        write_in(&root, "ideas", "gamma.md");
        // a probe's work directory is not a brief
        fs::create_dir_all(root.join("probes/brief-alpha-nodes")).unwrap();
        let summary = run(&root).unwrap();
        assert_eq!((summary.slugs_total, summary.slugs_failed), (4, 0));
        assert!(summary.clean());
    }

    #[test]
    fn distinct_finding_numbers_pass() {
        let (_guard, root) = scaffold();
        write_finding(
            &root,
            "finding-201-alpha.md",
            "# alpha\n\n**Date:** 2026-08-01\n\nbody\n",
        );
        write_finding(
            &root,
            "finding-202-beta.yaml",
            "id: finding-202-beta\ntype: finding\nconfidence: frontier\ntitle: beta\ncontent: body\n",
        );

        let summary = run(&root).unwrap();
        assert!(summary.clean(), "distinct finding numbers must pass");
        assert_eq!(summary.findings_total, 2);
        assert_eq!(summary.findings_failed, 0);
    }

    #[test]
    fn id_filename_drift_warns_without_failing() {
        let (_guard, root) = scaffold();
        // Frontmatter id disagrees with the filename stem: a drift warning.
        write_finding(
            &root,
            "finding-210-on-disk.md",
            "---\nid: finding-210-declared-differently\ntype: finding\nconfidence: frontier\n---\n# t\nbody\n",
        );

        let summary = run(&root).unwrap();
        assert!(summary.clean(), "id/stem drift is a warning, not a failure");
        assert_eq!(summary.findings_warnings, 1);
    }

    #[test]
    fn unloadable_yaml_finding_warns_but_does_not_fail() {
        let (_guard, root) = scaffold();
        write_finding(&root, "finding-220-broken.yaml", "id: [unterminated\n");

        let summary = run(&root).unwrap();
        assert!(summary.clean(), "an unloadable finding warns, never fails");
        assert_eq!(summary.findings_total, 1);
        assert_eq!(summary.findings_warnings, 1);
    }

    // ── opaque finding ids (aae-orc-ottn4) ───────────────────────

    fn manifest(root: &Path, yaml: &str) {
        fs::write(root.join("kos.yaml"), yaml).unwrap();
    }

    const ORC: &str = "graph_id: aae-orc\nscope: repo\nschema_version: '0.3'\n";
    const MD: &str = "# t\n\n**Date:** 2026-10-02\n\nbody\n";

    #[test]
    fn opaque_ids_with_distinct_suffixes_pass_clean() {
        let (_guard, root) = scaffold();
        manifest(&root, ORC);
        write_finding(&root, "finding-aae-orc-k3m9-alpha.md", MD);
        write_finding(&root, "finding-aae-orc-p2ab-beta.md", MD);
        let summary = run(&root).unwrap();
        assert!(summary.clean());
        assert_eq!(summary.findings_failed, 0);
        assert_eq!(summary.findings_warnings, 0);
    }

    #[test]
    fn one_minted_id_under_two_slugs_fails() {
        let (_guard, root) = scaffold();
        manifest(&root, ORC);
        write_finding(&root, "finding-aae-orc-k3m9-alpha.md", MD);
        write_finding(&root, "finding-aae-orc-k3m9-beta.md", MD);
        let summary = run(&root).unwrap();
        assert!(
            !summary.clean(),
            "two files claiming one minted id must fail"
        );
        assert_eq!(summary.findings_failed, 1);
    }

    #[test]
    fn zero_padded_and_bare_numbers_collide() {
        let (_guard, root) = scaffold();
        write_finding(&root, "finding-019-a.md", MD);
        write_finding(&root, "finding-19-b.md", MD);
        let summary = run(&root).unwrap();
        assert!(!summary.clean(), "019 and 19 are one finding number");
        assert_eq!(summary.findings_failed, 1);
    }

    #[test]
    fn one_slug_under_two_ids_warns_and_does_not_fail() {
        let (_guard, root) = scaffold();
        manifest(&root, ORC);
        write_finding(&root, "finding-aae-orc-k3m9-same-topic.md", MD);
        write_finding(&root, "finding-aae-orc-p2ab-same-topic.md", MD);
        let summary = run(&root).unwrap();
        assert!(
            summary.clean(),
            "a duplicate slug warns; the ids are distinct"
        );
        assert_eq!(summary.findings_warnings, 1);
    }

    #[test]
    fn an_id_with_no_known_prefix_warns_as_unrecognised() {
        let (_guard, root) = scaffold();
        manifest(&root, "graph_id: kos\nscope: repo\nschema_version: '0.3'\n");
        write_finding(&root, "finding-aae-orc-5lbu-named-after-a-ticket.md", MD);
        let summary = run(&root).unwrap();
        assert!(summary.clean());
        assert_eq!(summary.findings_warnings, 1);
    }

    #[test]
    fn a_prefix_other_than_the_owning_graph_warns() {
        let dir = tempfile::tempdir().unwrap();
        let orc = dir.path().join("_kos");
        let sub = dir.path().join("sub").join("_kos");
        fs::create_dir_all(orc.join("nodes").join("bedrock")).unwrap();
        fs::create_dir_all(orc.join("findings")).unwrap();
        fs::create_dir_all(&sub).unwrap();
        fs::write(
            orc.join("nodes/bedrock/elem-anchor.yaml"),
            "id: elem-anchor\ntype: element\nconfidence: bedrock\ntitle: anchor\ncontent: a body\n",
        )
        .unwrap();
        manifest(
            &orc,
            "graph_id: aae-orc\nscope: orchestrator\nschema_version: '0.3'\nincludes:\n- path: sub/_kos\n",
        );
        manifest(&sub, "graph_id: sub\nscope: repo\nschema_version: '0.3'\n");
        write_finding(&orc, "finding-sub-k3m9-moved-here.md", MD);
        let summary = run(&orc).unwrap();
        assert!(summary.clean(), "a relocated prefix warns, never fails");
        assert_eq!(summary.findings_warnings, 1);
    }

    #[test]
    fn a_numbered_finding_above_numbered_through_warns() {
        let (_guard, root) = scaffold();
        manifest(
            &root,
            "graph_id: aae-orc\nscope: repo\nschema_version: '0.3'\nfindings:\n  numbered_through: 10\n",
        );
        write_finding(&root, "finding-010-last-numbered.md", MD);
        write_finding(&root, "finding-011-hand-numbered-after-adoption.md", MD);
        let summary = run(&root).unwrap();
        assert!(summary.clean());
        assert_eq!(summary.findings_warnings, 1);
    }

    #[test]
    fn a_graph_id_outside_the_prefix_shape_warns() {
        let (_guard, root) = scaffold();
        manifest(
            &root,
            "graph_id: 9bad_id\nscope: repo\nschema_version: '0.3'\n",
        );
        write_finding(&root, "finding-001-x.md", MD);
        let summary = run(&root).unwrap();
        assert!(summary.clean());
        assert_eq!(summary.findings_warnings, 1);
    }

    // ── aae-orc-5z4p: bare _kos/ detection ───────────────────────

    #[test]
    fn bare_kos_dir_detects_missing_manifest() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("_kos/findings")).unwrap();
        let found = bare_kos_dir(dir.path()).expect("a _kos/ with no kos.yaml is bare");
        assert!(found.ends_with("_kos"));
    }

    #[test]
    fn bare_kos_dir_ignores_real_graph() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("_kos")).unwrap();
        fs::write(
            dir.path().join("_kos/kos.yaml"),
            "graph_id: g\nscope: repo\nschema_version: '0.3'\n",
        )
        .unwrap();
        assert!(bare_kos_dir(dir.path()).is_none());
    }

    #[test]
    fn bare_kos_dir_ignores_absent_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(bare_kos_dir(dir.path()).is_none());
    }
}
