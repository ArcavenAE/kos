#![forbid(unsafe_code)]

//! `kos reflect` — session-close retrospection audit.
//!
//! Surfaces what a session did in the graph's vocabulary so the operator
//! can tell whether a session converged without external validation.
//! Read-only; never modifies the graph.
//!
//! See `_kos/probes/brief-kos-reflect.yaml` for the hypothesis this
//! subcommand exists to test.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::Result;
use crate::findings;
use crate::model::{Confidence, Node};
use crate::workspace::Workspace;

// ── Report types ──────────────────────────────────────────────

#[derive(Debug, Serialize)]
struct Reflection {
    since: String,
    head: String,
    commits: Vec<CommitInfo>,
    added: Vec<NodeChange>,
    moved: Vec<NodeMove>,
    deleted: Vec<NodeChange>,
    findings: Vec<FindingChange>,
    briefs_added: Vec<ArtifactRef>,
    briefs_in_flight: Vec<ArtifactRef>,
    ideas_added: Vec<ArtifactRef>,
    charter_deltas: Vec<CharterDelta>,
    un_updated: Vec<UnUpdated>,
    calibration: CalibrationStats,
    working_tree: WorkingTree,
}

/// Uncommitted changes in the working tree — staged adds, untracked files,
/// and unstaged modifications. Separate from the committed diff so the
/// operator can see what they wrote this session but haven't yet committed.
#[derive(Debug, Default, Serialize)]
struct WorkingTree {
    nodes_new: Vec<String>,      // untracked or staged-added node yamls
    nodes_modified: Vec<String>, // existing nodes with unstaged edits
    briefs_new: Vec<String>,
    findings_new: Vec<String>,
    ideas_new: Vec<String>,
    charter_modified: Vec<String>,
    other: Vec<String>,
}

#[derive(Debug, Serialize)]
struct CommitInfo {
    sha: String,
    subject: String,
}

#[derive(Debug, Serialize)]
struct NodeChange {
    id: String,
    confidence: String,
    title: String,
    path: String,
}

#[derive(Debug, Serialize)]
struct NodeMove {
    id: String,
    from: String,
    to: String,
    kind: String, // "promote" | "demote" | "graveyard" | "other"
    title: String,
}

#[derive(Debug, Serialize)]
struct FindingChange {
    id: String,
    title: String,
    probe: Option<String>,
    result: Option<String>,
    surprise: Option<String>,
    predicted_confidence: Option<f64>,
    actual_confidence: String,
    delta: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
struct ArtifactRef {
    id: String,
    title: String,
    path: String,
}

#[derive(Debug, Serialize)]
struct CharterDelta {
    path: String,
    lines_before: Option<usize>,
    lines_after: usize,
    delta: Option<i64>,
}

#[derive(Debug, Serialize)]
struct UnUpdated {
    dependent_id: String,
    dependent_title: String,
    changed_upstream: Vec<String>,
}

#[derive(Debug, Serialize, Default)]
struct CalibrationStats {
    pairs: usize,
    mean_delta: Option<f64>,
    mean_surprise_score: Option<f64>,
    entries: Vec<CalibrationEntry>,
}

#[derive(Debug, Serialize)]
struct CalibrationEntry {
    brief: String,
    finding: String,
    predicted: f64,
    actual: f64,
    delta: f64,
    surprise: Option<String>,
}

// ── Entry point ──────────────────────────────────────────────

pub fn run(workspace: &Workspace, cwd: &Path, since: Option<&str>, json: bool) -> Result<()> {
    let graph_root = crate::process::resolve_graph_root(workspace, cwd)?;
    let repo_root = infer_repo_root(&graph_root, &workspace.root);

    let since_ref = resolve_since(&repo_root, since)?;
    let head_ref = run_git(&repo_root, &["rev-parse", "--short", "HEAD"])
        .unwrap_or_else(|| "HEAD".to_string())
        .trim()
        .to_string();

    let reflection = build_reflection(&graph_root, &repo_root, &since_ref, &head_ref, workspace)?;

    if json {
        match serde_json::to_string_pretty(&reflection) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("json serialization failed: {e}"),
        }
    } else {
        render_markdown(&reflection);
    }

    Ok(())
}

// ── Scope resolution ─────────────────────────────────────────

/// Infer the git repo root that contains this graph.
/// For orc graphs, graph_root = <orc>/_kos, repo = <orc>.
/// For subrepo graphs, graph_root = <subrepo>/_kos, repo = <subrepo>.
fn infer_repo_root(graph_root: &Path, workspace_root: &Path) -> PathBuf {
    graph_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| workspace_root.to_path_buf())
}

// ── Session boundary detection ───────────────────────────────

fn resolve_since(repo_root: &Path, explicit: Option<&str>) -> Result<String> {
    if let Some(r) = explicit {
        return Ok(r.to_string());
    }
    if let Some(sha) = find_last_boundary_commit(repo_root) {
        return Ok(sha);
    }
    // Fallback: previous commit. If that fails too (single-commit repo),
    // fall back to the empty tree so everything shows as added.
    if run_git(repo_root, &["rev-parse", "HEAD^"]).is_some() {
        Ok("HEAD^".to_string())
    } else {
        Ok(EMPTY_TREE.to_string())
    }
}

/// Git's canonical empty tree SHA. Safe fallback for first-commit repos.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

fn find_last_boundary_commit(repo_root: &Path) -> Option<String> {
    // Skip HEAD itself — if HEAD is a harvest, we want the previous one.
    let out = run_git(
        repo_root,
        &["log", "--pretty=%H|%s", "--skip=1", "-200", "HEAD"],
    )?;
    for line in out.lines() {
        let (sha, subject) = line.split_once('|')?;
        let trimmed = subject.trim_start();
        if is_boundary_subject(trimmed) {
            return Some(sha.to_string());
        }
    }
    None
}

fn is_boundary_subject(subject: &str) -> bool {
    // A harvest or charter commit marks a session close, in either the scoped
    // conventional form (`harvest(orc): ...`) or the documented unscoped kos
    // action form (`harvest: ...`, per `.claude/rules/kos-commits.md`). Match
    // the action token up to the first `(` or `:` so both forms are accepted
    // and near-misses (`harvest-debt:`, `charterhouse:`) are not (kos#92).
    let action = subject.split(['(', ':']).next().unwrap_or("").trim();
    matches!(action, "harvest" | "charter")
}

// ── Build reflection ─────────────────────────────────────────

fn build_reflection(
    graph_root: &Path,
    repo_root: &Path,
    since: &str,
    head: &str,
    _workspace: &Workspace,
) -> Result<Reflection> {
    let commits = git_commits_in_range(repo_root, since);
    let graph_rel = graph_root
        .strip_prefix(repo_root)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| graph_root.display().to_string());

    let diff_entries = git_diff_name_status(repo_root, since, &graph_rel);

    let (added, moved, deleted, briefs_added, findings_added, ideas_added, _charter_edits) =
        classify_changes(graph_root, repo_root, &diff_entries);

    let mut changed_ids: HashSet<String> = HashSet::new();
    for c in &added {
        changed_ids.insert(c.id.clone());
    }
    for m in &moved {
        changed_ids.insert(m.id.clone());
    }
    for d in &deleted {
        changed_ids.insert(d.id.clone());
    }
    for b in &briefs_added {
        changed_ids.insert(b.id.clone());
    }
    for f in &findings_added {
        changed_ids.insert(f.id.clone());
    }

    let all_nodes = load_all_nodes(graph_root);
    let un_updated = detect_un_updated(&all_nodes, &changed_ids);

    let briefs_by_id: HashMap<String, &Node> =
        all_nodes.iter().map(|n| (n.id.clone(), n)).collect();
    let findings = findings_with_calibration(&findings_added, graph_root, &briefs_by_id);

    let briefs_in_flight = detect_in_flight(graph_root, &all_nodes);

    let charter_deltas = charter_line_deltas(repo_root, since);

    let calibration = running_calibration(graph_root, &all_nodes);

    let working_tree = detect_working_tree(repo_root, &graph_rel);

    Ok(Reflection {
        since: since.to_string(),
        head: head.to_string(),
        commits,
        added,
        moved,
        deleted,
        findings,
        briefs_added,
        briefs_in_flight,
        ideas_added,
        charter_deltas,
        un_updated,
        calibration,
        working_tree,
    })
}

// ── Git helpers ──────────────────────────────────────────────

fn run_git(root: &Path, args: &[&str]) -> Option<String> {
    crate::gitenv::git_in(root)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
}

fn git_commits_in_range(repo_root: &Path, since: &str) -> Vec<CommitInfo> {
    let range = format!("{since}..HEAD");
    let out = match run_git(repo_root, &["log", "--pretty=%h|%s", &range]) {
        Some(s) => s,
        None => return vec![],
    };
    out.lines()
        .filter_map(|line| {
            line.split_once('|').map(|(sha, sub)| CommitInfo {
                sha: sha.to_string(),
                subject: sub.to_string(),
            })
        })
        .collect()
}

fn detect_working_tree(repo_root: &Path, scope_path: &str) -> WorkingTree {
    let mut wt = WorkingTree::default();
    let out = match run_git(repo_root, &["status", "--porcelain", "--", scope_path]) {
        Some(s) => s,
        None => return wt,
    };
    for line in out.lines() {
        // Porcelain v1: XY<space>path   (XY = 2-char status, then path)
        // Renames / copies use "XY old -> new"; rare in working tree, ignore specially.
        if line.len() < 4 {
            continue;
        }
        let status = &line[0..2];
        let path = line[3..].trim().to_string();
        // Classify by path regardless of exact status; untracked (??),
        // staged-added (A ), and modified ( M / M ) all surface as uncommitted.
        let is_new = status.starts_with("??") || status.starts_with('A');
        let is_modified = !is_new && (status.contains('M') || status.contains('T'));

        // Skip ignored files (!! status) and unusual states.
        if status.starts_with("!!") {
            continue;
        }

        match classify_path(&path) {
            PathKind::Node => {
                if is_new {
                    wt.nodes_new.push(path);
                } else if is_modified {
                    wt.nodes_modified.push(path);
                }
            }
            PathKind::Brief if is_new => wt.briefs_new.push(path),
            PathKind::Finding if is_new => wt.findings_new.push(path),
            PathKind::Idea if is_new => wt.ideas_new.push(path),
            PathKind::Charter if is_modified || is_new => wt.charter_modified.push(path),
            _ if is_new || is_modified => wt.other.push(path),
            _ => {}
        }
    }
    wt
}

impl WorkingTree {
    fn is_empty(&self) -> bool {
        self.nodes_new.is_empty()
            && self.nodes_modified.is_empty()
            && self.briefs_new.is_empty()
            && self.findings_new.is_empty()
            && self.ideas_new.is_empty()
            && self.charter_modified.is_empty()
            && self.other.is_empty()
    }
}

#[derive(Debug)]
struct DiffEntry {
    status: char,
    old_path: Option<String>,
    new_path: String,
}

fn git_diff_name_status(repo_root: &Path, since: &str, scope_path: &str) -> Vec<DiffEntry> {
    let range = format!("{since}..HEAD");
    let out = match run_git(
        repo_root,
        &["diff", "--name-status", "-M80", &range, "--", scope_path],
    ) {
        Some(s) => s,
        None => return vec![],
    };

    let mut entries = Vec::new();
    for line in out.lines() {
        let mut parts = line.split('\t');
        let status = parts.next().unwrap_or("");
        let first_char = status.chars().next().unwrap_or('?');
        let p1 = parts.next();
        let p2 = parts.next();
        match (first_char, p1, p2) {
            ('R', Some(old), Some(new)) => entries.push(DiffEntry {
                status: 'R',
                old_path: Some(old.to_string()),
                new_path: new.to_string(),
            }),
            (ch, Some(path), _) => entries.push(DiffEntry {
                status: ch,
                old_path: None,
                new_path: path.to_string(),
            }),
            _ => continue,
        }
    }
    entries
}

// ── Classification ───────────────────────────────────────────

#[allow(clippy::type_complexity)]
fn classify_changes(
    graph_root: &Path,
    repo_root: &Path,
    diff: &[DiffEntry],
) -> (
    Vec<NodeChange>,
    Vec<NodeMove>,
    Vec<NodeChange>,
    Vec<ArtifactRef>,
    Vec<ArtifactRef>,
    Vec<ArtifactRef>,
    Vec<String>,
) {
    let mut added = Vec::new();
    let mut moved = Vec::new();
    let mut deleted = Vec::new();
    let mut briefs_added = Vec::new();
    let mut findings_added = Vec::new();
    let mut ideas_added = Vec::new();
    let mut charter_edits = Vec::new();

    for entry in diff {
        let p = &entry.new_path;
        let kind = classify_path(p);

        match (entry.status, kind) {
            ('R', PathKind::Node) => {
                // Rename within nodes/ — usually a confidence move.
                let Some(old_path) = entry.old_path.as_deref() else {
                    continue;
                };
                let old_conf = confidence_from_path(old_path);
                let new_conf = confidence_from_path(p);
                let move_kind = classify_move(old_conf.as_deref(), new_conf.as_deref());
                let node_opt = load_node_at(&repo_root.join(p));
                let (id, title) = node_opt
                    .as_ref()
                    .map(|n| (n.id.clone(), n.title.clone()))
                    .unwrap_or_else(|| (stem(p).to_string(), stem(p).to_string()));
                moved.push(NodeMove {
                    id,
                    title,
                    from: old_conf.unwrap_or_else(|| "?".into()),
                    to: new_conf.unwrap_or_else(|| "?".into()),
                    kind: move_kind.into(),
                });
            }
            ('A', PathKind::Node) | ('M', PathKind::Node) if entry.status == 'A' => {
                push_node_change(&mut added, repo_root, p, graph_root);
            }
            ('A', PathKind::Node) => {
                push_node_change(&mut added, repo_root, p, graph_root);
            }
            ('D', PathKind::Node) => {
                let id = stem(p).to_string();
                let confidence = confidence_from_path(p).unwrap_or_else(|| "?".into());
                deleted.push(NodeChange {
                    id,
                    confidence,
                    title: String::new(),
                    path: p.clone(),
                });
            }
            ('A', PathKind::Finding) => {
                findings_added.push(load_finding_ref(repo_root, p));
            }
            ('A', PathKind::Brief) => {
                if let Some(refer) = load_artifact_ref(repo_root, p) {
                    briefs_added.push(refer);
                }
            }
            ('A', PathKind::Idea) => {
                let title = idea_title(&repo_root.join(p));
                ideas_added.push(ArtifactRef {
                    id: stem(p).to_string(),
                    title,
                    path: p.clone(),
                });
            }
            ('M' | 'A', PathKind::Charter) => {
                charter_edits.push(p.clone());
            }
            _ => {}
        }
    }

    (
        added,
        moved,
        deleted,
        briefs_added,
        findings_added,
        ideas_added,
        charter_edits,
    )
}

#[derive(Debug, PartialEq, Eq)]
enum PathKind {
    Node,
    Finding,
    Brief,
    Idea,
    Charter,
    Other,
}

fn classify_path(path: &str) -> PathKind {
    if path.contains("/_kos/nodes/") || path.contains("_kos/nodes/") {
        PathKind::Node
    } else if path.contains("/_kos/findings/") || path.contains("_kos/findings/") {
        PathKind::Finding
    } else if path.contains("/_kos/probes/") || path.contains("_kos/probes/") {
        PathKind::Brief
    } else if path.contains("/_kos/ideas/") || path.contains("_kos/ideas/") {
        PathKind::Idea
    } else if path.ends_with("charter.md") || path.ends_with("KOS-charter.md") {
        PathKind::Charter
    } else {
        PathKind::Other
    }
}

fn confidence_from_path(path: &str) -> Option<String> {
    // _kos/nodes/<confidence>/<slug>.yaml
    let tokens: Vec<&str> = path.split('/').collect();
    for (i, tok) in tokens.iter().enumerate() {
        if *tok == "nodes"
            && let Some(conf) = tokens.get(i + 1)
        {
            return Some((*conf).to_string());
        }
    }
    None
}

fn classify_move(from: Option<&str>, to: Option<&str>) -> &'static str {
    let order = |c: &str| match c {
        "graveyard" => 0,
        "placeholder" => 1,
        "frontier" => 2,
        "bedrock" => 3,
        _ => -1,
    };
    let (Some(f), Some(t)) = (from, to) else {
        return "other";
    };
    if t == "graveyard" {
        return "graveyard";
    }
    let fo = order(f);
    let to = order(t);
    if fo < 0 || to < 0 {
        return "other";
    }
    if to > fo {
        "promote"
    } else if to < fo {
        "demote"
    } else {
        "other"
    }
}

fn push_node_change(
    out: &mut Vec<NodeChange>,
    repo_root: &Path,
    rel_path: &str,
    _graph_root: &Path,
) {
    let node = load_node_at(&repo_root.join(rel_path));
    let (id, confidence, title) = match node {
        Some(n) => (n.id.clone(), n.confidence.to_string(), n.title.clone()),
        None => (
            stem(rel_path).to_string(),
            confidence_from_path(rel_path).unwrap_or_else(|| "?".into()),
            String::new(),
        ),
    };
    out.push(NodeChange {
        id,
        confidence,
        title,
        path: rel_path.to_string(),
    });
}

fn stem(path: &str) -> &str {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .strip_suffix(".yaml")
        .or_else(|| path.rsplit('/').next().and_then(|s| s.strip_suffix(".md")))
        .unwrap_or(path)
}

// ── Node loading ─────────────────────────────────────────────

fn load_node_at(path: &Path) -> Option<Node> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut node: Node = crate::yaml::from_str(&content).ok()?;
    node.source_path = path.to_path_buf();
    Some(node)
}

fn load_all_nodes(graph_root: &Path) -> Vec<Node> {
    let mut all = Vec::new();
    for sub in ["nodes", "findings", "probes"] {
        let dir = graph_root.join(sub);
        if !dir.exists() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&dir)
            .into_iter()
            .filter_map(std::result::Result::ok)
        {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("yaml") {
                continue;
            }
            if let Some(node) = load_node_at(p) {
                all.push(node);
            }
        }
    }
    all
}

fn load_artifact_ref(repo_root: &Path, rel_path: &str) -> Option<ArtifactRef> {
    let node = load_node_at(&repo_root.join(rel_path))?;
    Some(ArtifactRef {
        id: node.id,
        title: node.title,
        path: rel_path.to_string(),
    })
}

/// Build an `ArtifactRef` for an added finding across all three on-disk shapes
/// (pure yaml, md+frontmatter, bare md), never dropping one. Pure-yaml findings
/// carry id + title on the node; markdown findings derive title from the H1 and
/// id from the filename stem, exactly as ideas already do. kos#91: the previous
/// path required a node parse and silently dropped every markdown finding —
/// 114 of 133 on disk — so the session-close audit reported "(none)".
fn load_finding_ref(repo_root: &Path, rel_path: &str) -> ArtifactRef {
    if let Some(node) = findings::load_finding_file(&repo_root.join(rel_path)) {
        return ArtifactRef {
            id: node.id,
            title: node.title,
            path: rel_path.to_string(),
        };
    }
    // Truly unloadable (e.g. malformed yaml): still surface it by its filename
    // stem rather than dropping it — "could not read" must not read as "none".
    ArtifactRef {
        id: stem(rel_path).to_string(),
        title: String::new(),
        path: rel_path.to_string(),
    }
}

fn idea_title(path: &Path) -> String {
    let content = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(_) => return String::new(),
    };
    for line in content.lines().take(10) {
        if let Some(rest) = line.strip_prefix("# ") {
            return rest.trim().to_string();
        }
    }
    String::new()
}

// ── Calibration (per-finding) ────────────────────────────────

fn findings_with_calibration(
    findings_added: &[ArtifactRef],
    graph_root: &Path,
    nodes_by_id: &HashMap<String, &Node>,
) -> Vec<FindingChange> {
    let mut out = Vec::new();
    let findings_dir = graph_root.join("findings");
    for f in findings_added {
        // The artifact path is relative to repo root; re-derive absolute.
        let abs = findings_dir.join(
            Path::new(&f.path)
                .file_name()
                .unwrap_or_else(|| f.path.as_ref()),
        );
        // Decode across all three finding shapes so markdown findings load
        // too (kos#91). Markdown findings carry no `finding:` calibration
        // block, so they surface as id + title with no calibration line.
        let node = match findings::load_finding_file(&abs) {
            Some(n) => n,
            None => {
                // Fallback: try loading via id match among loaded nodes.
                match nodes_by_id.get(&f.id) {
                    Some(n) => Node {
                        id: n.id.clone(),
                        node_type: n.node_type.clone(),
                        confidence: n.confidence.clone(),
                        title: n.title.clone(),
                        content: n.content.clone(),
                        edges: n.edges.clone(),
                        depends_on: n.depends_on.clone(),
                        graveyard: n.graveyard.clone(),
                        brief: n.brief.clone(),
                        finding: n.finding.clone(),
                        compaction: n.compaction.clone(),
                        provenance: n.provenance.clone(),
                        examination: n.examination.clone(),
                        commitment: n.commitment.clone(),
                        source_grade: n.source_grade.clone(),
                        conditional_on: n.conditional_on.clone(),
                        out_of_scope: n.out_of_scope.clone(),
                        checked_on: n.checked_on.clone(),
                        replaces: n.replaces.clone(),
                        tags: n.tags.clone(),
                        notes: n.notes.clone(),
                        source_path: n.source_path.clone(),
                    },
                    None => {
                        // Neither the file nor a loaded node was readable. Emit
                        // the finding from its artifact ref rather than dropping
                        // it — "could not read" must not read as "none".
                        out.push(FindingChange {
                            id: f.id.clone(),
                            title: f.title.clone(),
                            probe: None,
                            result: None,
                            surprise: None,
                            predicted_confidence: None,
                            actual_confidence: String::new(),
                            delta: None,
                        });
                        continue;
                    }
                }
            }
        };

        let finding_section = node.finding.as_ref();
        let probe_id = finding_section.and_then(|s| s.probe.clone());
        let result = finding_section.and_then(|s| s.result.clone());
        let surprise = finding_section.and_then(|s| s.surprise_magnitude.clone());

        let predicted = probe_id
            .as_ref()
            .and_then(|pid| nodes_by_id.get(pid))
            .and_then(|brief_node| brief_node.brief.as_ref())
            .and_then(|b| b.predicted_confidence);

        let actual_score = confidence_score(&node.confidence);
        let delta = predicted.map(|p| actual_score - p);

        out.push(FindingChange {
            id: node.id.clone(),
            title: node.title.clone(),
            probe: probe_id,
            result,
            surprise,
            predicted_confidence: predicted,
            actual_confidence: node.confidence.to_string(),
            delta,
        });
    }
    out
}

fn confidence_score(c: &Confidence) -> f64 {
    match c {
        Confidence::Bedrock => 1.0,
        Confidence::Frontier => 0.5,
        Confidence::Placeholder => 0.25,
        Confidence::Graveyard => 0.0,
    }
}

// ── In-flight probes ─────────────────────────────────────────

fn detect_in_flight(graph_root: &Path, all_nodes: &[Node]) -> Vec<ArtifactRef> {
    // Collect all brief IDs.
    let briefs: Vec<&Node> = all_nodes
        .iter()
        .filter(|n| matches!(n.node_type, crate::model::NodeType::Brief))
        .collect();

    // Collect probe references from findings.
    let referenced: HashSet<String> = all_nodes
        .iter()
        .filter_map(|n| n.finding.as_ref().and_then(|f| f.probe.clone()))
        .collect();

    briefs
        .into_iter()
        .filter(|b| !referenced.contains(&b.id))
        .map(|b| ArtifactRef {
            id: b.id.clone(),
            title: b.title.clone(),
            path: b
                .source_path
                .strip_prefix(graph_root)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| b.source_path.display().to_string()),
        })
        .collect()
}

// ── Un-updated dependents ────────────────────────────────────

fn detect_un_updated(all_nodes: &[Node], changed_ids: &HashSet<String>) -> Vec<UnUpdated> {
    let mut flagged: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for node in all_nodes {
        if changed_ids.contains(&node.id) {
            continue;
        }
        for edge in node.all_edges() {
            if changed_ids.contains(&edge.target) {
                flagged
                    .entry(node.id.clone())
                    .or_insert_with(|| (node.title.clone(), Vec::new()))
                    .1
                    .push(edge.target);
            }
        }
    }
    flagged
        .into_iter()
        .map(|(id, (title, mut upstream))| {
            upstream.sort();
            upstream.dedup();
            UnUpdated {
                dependent_id: id,
                dependent_title: title,
                changed_upstream: upstream,
            }
        })
        .collect()
}

// ── Charter deltas ───────────────────────────────────────────

fn charter_line_deltas(repo_root: &Path, since: &str) -> Vec<CharterDelta> {
    let candidates = ["charter.md", "KOS-charter.md"];
    let mut out = Vec::new();
    for name in candidates {
        let path = repo_root.join(name);
        if !path.exists() {
            continue;
        }
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        let lines_after = current.lines().count();
        let before = run_git(repo_root, &["show", &format!("{since}:{name}")]);
        let (lines_before, delta) = match before {
            Some(s) => {
                let lb = s.lines().count();
                (Some(lb), Some(lines_after as i64 - lb as i64))
            }
            None => (None, None),
        };
        out.push(CharterDelta {
            path: name.to_string(),
            lines_before,
            lines_after,
            delta,
        });
    }
    out
}

// ── Running calibration (historic) ───────────────────────────

fn running_calibration(_graph_root: &Path, all_nodes: &[Node]) -> CalibrationStats {
    let briefs_by_id: HashMap<&str, &Node> = all_nodes
        .iter()
        .filter(|n| matches!(n.node_type, crate::model::NodeType::Brief))
        .map(|n| (n.id.as_str(), n))
        .collect();

    let mut entries = Vec::new();
    for finding in all_nodes
        .iter()
        .filter(|n| matches!(n.node_type, crate::model::NodeType::Finding))
    {
        let fs = match finding.finding.as_ref() {
            Some(fs) => fs,
            None => continue,
        };
        let probe_id = match fs.probe.as_deref() {
            Some(p) => p,
            None => continue,
        };
        let brief = match briefs_by_id.get(probe_id) {
            Some(b) => b,
            None => continue,
        };
        let predicted = match brief.brief.as_ref().and_then(|b| b.predicted_confidence) {
            Some(p) => p,
            None => continue,
        };
        let actual = confidence_score(&finding.confidence);
        entries.push(CalibrationEntry {
            brief: brief.id.clone(),
            finding: finding.id.clone(),
            predicted,
            actual,
            delta: actual - predicted,
            surprise: fs.surprise_magnitude.clone(),
        });
    }

    let pairs = entries.len();
    let mean_delta = if pairs == 0 {
        None
    } else {
        Some(entries.iter().map(|e| e.delta).sum::<f64>() / pairs as f64)
    };
    let surprise_scores: Vec<f64> = entries
        .iter()
        .filter_map(|e| e.surprise.as_deref().map(surprise_score))
        .collect();
    let mean_surprise_score = if surprise_scores.is_empty() {
        None
    } else {
        Some(surprise_scores.iter().sum::<f64>() / surprise_scores.len() as f64)
    };

    CalibrationStats {
        pairs,
        mean_delta,
        mean_surprise_score,
        entries,
    }
}

fn surprise_score(s: &str) -> f64 {
    match s.to_ascii_lowercase().as_str() {
        "none" => 0.0,
        "low" => 0.25,
        "moderate" => 0.5,
        "high" => 1.0,
        _ => 0.0,
    }
}

// ── Rendering ────────────────────────────────────────────────

fn render_markdown(r: &Reflection) {
    println!("=== kos reflect ===\n");
    println!("Range: {}..{}", short(&r.since), short(&r.head));
    println!(
        "Commits: {} ({} shown)",
        r.commits.len(),
        r.commits.len().min(20)
    );
    for c in r.commits.iter().take(20) {
        println!("  {} {}", c.sha, c.subject);
    }
    if r.commits.len() > 20 {
        println!("  ... {} more", r.commits.len() - 20);
    }
    println!();

    section("Confidence changes", || {
        let mut any = false;
        if !r.added.is_empty() {
            any = true;
            for n in &r.added {
                println!("  + [{}] {} — {}", n.confidence, n.id, n.title);
            }
        }
        if !r.moved.is_empty() {
            any = true;
            for m in &r.moved {
                let glyph = match m.kind.as_str() {
                    "promote" => "↑",
                    "demote" => "↓",
                    "graveyard" => "✕",
                    _ => "·",
                };
                println!(
                    "  {glyph} {} ({} → {}) [{}] — {}",
                    m.id, m.from, m.to, m.kind, m.title
                );
            }
        }
        if !r.deleted.is_empty() {
            any = true;
            for d in &r.deleted {
                println!("  - [{}] {} (deleted)", d.confidence, d.id);
            }
        }
        if !any {
            println!("  (none)");
        }
    });

    section("Findings produced", || {
        if r.findings.is_empty() {
            println!("  (none)");
            return;
        }
        for f in &r.findings {
            println!("  • {} — {}", f.id, f.title);
            if let Some(p) = &f.probe {
                println!("      probe:   {p}");
            }
            if let Some(res) = &f.result {
                println!("      result:  {res}");
            }
            // Calibration is only meaningful for a finding that links a probe.
            // Markdown findings (and yaml findings with no `finding:` block)
            // link none, so they show no calibration line rather than a
            // spurious "(no predicted_confidence on brief)" (kos#91).
            match (&f.probe, f.predicted_confidence, &f.delta) {
                (Some(_), Some(p), Some(d)) => println!(
                    "      calibration: predicted {:.2} → actual {} (delta {:+.2})",
                    p, f.actual_confidence, d
                ),
                (Some(_), Some(p), None) => println!(
                    "      calibration: predicted {p:.2}, actual {}",
                    f.actual_confidence
                ),
                (Some(_), None, _) => {
                    println!("      calibration: (no predicted_confidence on brief)");
                }
                (None, _, _) => {}
            }
            if let Some(s) = &f.surprise {
                println!("      surprise: {s}");
            }
        }
    });

    section("Probes / briefs created this session", || {
        if r.briefs_added.is_empty() {
            println!("  (none)");
            return;
        }
        for b in &r.briefs_added {
            println!("  • {} — {}", b.id, b.title);
        }
    });

    section("Ideas created this session", || {
        if r.ideas_added.is_empty() {
            println!("  (none)");
            return;
        }
        for i in &r.ideas_added {
            let t = if i.title.is_empty() { &i.id } else { &i.title };
            println!("  • {} — {}", i.id, t);
        }
    });

    section("In-flight probes (harvest debt, graph-wide)", || {
        if r.briefs_in_flight.is_empty() {
            println!("  (none — every brief has a finding)");
            return;
        }
        for b in &r.briefs_in_flight {
            println!("  ⧗ {} — {}", b.id, b.title);
        }
    });

    section("Charter delta", || {
        if r.charter_deltas.is_empty() {
            println!("  (no charter files found)");
            return;
        }
        for c in &r.charter_deltas {
            match (c.lines_before, c.delta) {
                (Some(lb), Some(d)) => {
                    let flag = if d > 0 && r.added.is_empty() && r.moved.is_empty() {
                        "  ⚠ grew without new bedrock/move"
                    } else {
                        ""
                    };
                    println!("  {}: {} → {} ({:+}){flag}", c.path, lb, c.lines_after, d);
                }
                _ => println!("  {}: {} (no baseline)", c.path, c.lines_after),
            }
        }
    });

    section(
        "Un-updated dependents (self-healing at session scope)",
        || {
            if r.un_updated.is_empty() {
                println!("  (none)");
                return;
            }
            for u in &r.un_updated {
                println!(
                    "  ? {} — depends on: {}",
                    u.dependent_id,
                    u.changed_upstream.join(", ")
                );
            }
        },
    );

    section("Running calibration (historic, all sessions)", || {
        if r.calibration.pairs == 0 {
            println!("  (no brief↔finding pairs yet)");
            return;
        }
        println!("  Pairs:         {}", r.calibration.pairs);
        if let Some(md) = r.calibration.mean_delta {
            println!("  Mean delta:    {md:+.2}  (actual - predicted, -1..+1)");
        }
        if let Some(ms) = r.calibration.mean_surprise_score {
            println!("  Mean surprise: {ms:.2}  (0=none, 1=high)");
        }
        if r.calibration.pairs < 3 {
            println!("  (need >=3 pairs before trend claims are meaningful)");
        }
    });

    if !r.working_tree.is_empty() {
        section("Working tree (uncommitted)", || {
            let wt = &r.working_tree;
            if !wt.ideas_new.is_empty() {
                println!("  new ideas:");
                for p in &wt.ideas_new {
                    println!("    + {p}");
                }
            }
            if !wt.briefs_new.is_empty() {
                println!("  new briefs:");
                for p in &wt.briefs_new {
                    println!("    + {p}");
                }
            }
            if !wt.findings_new.is_empty() {
                println!("  new findings:");
                for p in &wt.findings_new {
                    println!("    + {p}");
                }
            }
            if !wt.nodes_new.is_empty() {
                println!("  new nodes:");
                for p in &wt.nodes_new {
                    println!("    + {p}");
                }
            }
            if !wt.nodes_modified.is_empty() {
                println!("  modified nodes:");
                for p in &wt.nodes_modified {
                    println!("    ~ {p}");
                }
            }
            if !wt.charter_modified.is_empty() {
                println!("  charter edits:");
                for p in &wt.charter_modified {
                    println!("    ~ {p}");
                }
            }
            if !wt.other.is_empty() {
                println!("  other:");
                for p in &wt.other {
                    println!("    · {p}");
                }
            }
            println!("  (commit to promote into the session diff)");
        });
    }
}

fn section(title: &str, body: impl FnOnce()) {
    println!("## {title}\n");
    body();
    println!();
}

fn short(s: &str) -> &str {
    // `HEAD^`, refs, or short SHAs — leave as-is; truncate long SHAs.
    if s.len() > 12 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        &s[..12]
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    // ── uijm / kos#92: session-boundary detection ────────────────

    #[test]
    fn boundary_subject_accepts_scoped_harvest_and_charter() {
        assert!(is_boundary_subject("harvest(orc): question-x — done"));
        assert!(is_boundary_subject("charter(kos): re-render"));
    }

    #[test]
    fn boundary_subject_accepts_unscoped_harvest_and_charter() {
        // The documented kos action-commit form is unscoped
        // (`.claude/rules/kos-commits.md`): `[action]: [ids] — [desc]`.
        assert!(is_boundary_subject("harvest: question-x — probe complete"));
        assert!(is_boundary_subject("charter: re-render from graph"));
    }

    #[test]
    fn boundary_subject_rejects_non_boundary_actions() {
        assert!(!is_boundary_subject("feat(reflect): add thing"));
        assert!(!is_boundary_subject("probe: explore substrate"));
        assert!(!is_boundary_subject("finding: something learned"));
        assert!(!is_boundary_subject("promote: elem-x"));
        // A word that merely starts with "harvest" is not the harvest action.
        assert!(!is_boundary_subject("harvest-debt: not an action token"));
        assert!(!is_boundary_subject("charterhouse: not charter"));
    }

    // ── shared git fixture ───────────────────────────────────────

    /// A fixture repo at `<tmp>/repo`, with a throwaway signing key beside it
    /// at `<tmp>/signing-key`, outside the work tree so `add -A` never takes
    /// it. The key dies with the temp dir.
    fn fixture_repo(tmp: &tempfile::TempDir) -> std::path::PathBuf {
        let key = tmp.path().join("signing-key");
        let status = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "kos-test", "-f"])
            .arg(&key)
            .status()
            .expect("ssh-keygen runnable");
        assert!(status.success(), "ssh-keygen failed");
        let root = tmp.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
        root
    }

    /// Run git in a fixture repo made by `fixture_repo`, with an isolated
    /// identity and every commit signed by the fixture's throwaway key, so
    /// fixtures never make an unsigned commit and never read the developer's
    /// gitconfig or key, and with the repository-local variables dropped, so
    /// a GIT_DIR inherited from a hook cannot turn `git init` and
    /// `git commit` here into commits on the repository being pushed. A
    /// caller cannot pass its own config or directory, and after every call
    /// each commit any ref reaches must carry a signature.
    fn git(dir: &Path, args: &[&str]) {
        for a in args {
            assert!(
                !refused_arg(a),
                "the git helper refuses caller config, directory or signing: {a}"
            );
        }
        let key = dir.parent().unwrap().join("signing-key");
        assert!(key.is_file(), "no fixture signing key beside {dir:?}");
        let fixture_git = || {
            let mut cmd = crate::gitenv::git_in(dir);
            cmd.env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1");
            cmd
        };
        let status = fixture_git()
            .args([
                "-c",
                "user.name=kos-test",
                "-c",
                "user.email=kos-test@example.com",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "gpg.format=ssh",
                "-c",
                "gpg.ssh.program=ssh-keygen",
                "-c",
                "commit.gpgsign=true",
                "-c",
            ])
            .arg(format!("user.signingkey={}", key.display()))
            .args(args)
            .status()
            .expect("git runnable");
        assert!(status.success(), "git {args:?} failed");
        let commits = fixture_git()
            .args(["rev-list", "--all"])
            .output()
            .expect("git runnable");
        assert!(commits.status.success(), "git rev-list --all failed");
        for sha in String::from_utf8_lossy(&commits.stdout).lines() {
            let object = fixture_git()
                .args(["cat-file", "commit", sha])
                .output()
                .expect("git runnable");
            let object = String::from_utf8_lossy(&object.stdout);
            assert!(
                has_signature(&object),
                "fixture commit is not signed:\n{object}"
            );
        }
    }

    /// Caller args the helper will not pass on: its own config, a directory
    /// or a signing switch.
    fn refused_arg(a: &str) -> bool {
        a == "-c" || a == "-C" || a.starts_with("--config-env") || a.starts_with("--no-gpg")
    }

    /// Whether a commit object's text carries a signature header: a
    /// `gpgsig` line before the blank line that ends the headers.
    fn has_signature(object: &str) -> bool {
        object
            .lines()
            .take_while(|l| !l.is_empty())
            .any(|l| l.starts_with("gpgsig "))
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn head(dir: &Path) -> String {
        run_git(dir, &["rev-parse", "--short", "HEAD"])
            .unwrap()
            .trim()
            .to_string()
    }

    // ── uijm / kos#92: default --since picks the unscoped boundary ─

    #[test]
    fn resolve_since_finds_unscoped_harvest_commit() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &fixture_repo(&tmp);

        write(&root.join("a.txt"), "one\n");
        git(root, &["add", "-A"]);
        git(
            root,
            &["commit", "-q", "-m", "harvest: node-a — first boundary"],
        );

        write(&root.join("b.txt"), "two\n");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "feat: some later work"]);

        // Default (no explicit ref) must resolve back to the unscoped harvest
        // commit — not skip past it as the parenthesised-only matcher did.
        let since = resolve_since(root, None).unwrap();
        let harvest_sha = run_git(root, &["log", "--pretty=%H", "--grep=first boundary", "-1"])
            .unwrap()
            .trim()
            .to_string();
        assert_eq!(
            since, harvest_sha,
            "default since must be the harvest commit"
        );
    }

    // ── oe55 / kos#91: markdown findings are visible ──────────────

    #[test]
    fn build_reflection_lists_markdown_and_yaml_findings() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &fixture_repo(&tmp);
        let graph_root = root.join("_kos");

        // Baseline commit so `since` has a parent to diff from.
        write(&root.join("README.md"), "seed\n");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "chore: seed"]);
        let base = head(root);

        // A markdown finding (the common shape — 114 of 133 on disk) and a
        // pure-yaml finding, both added in the range under audit.
        write(
            &graph_root.join("findings/finding-901-md-shape.md"),
            "# finding-901: markdown findings must be visible\n\n**Date:** 2026-08-09\n\nbody\n",
        );
        write(
            &graph_root.join("findings/finding-902-yaml-shape.yaml"),
            "id: finding-902-yaml-shape\ntype: finding\nconfidence: frontier\ntitle: yaml finding\ncontent: body\n",
        );
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "finding: add two findings"]);

        let head_ref = head(root);
        let ws = make_workspace(root);
        let r = build_reflection(&graph_root, root, &base, &head_ref, &ws).unwrap();

        let ids: Vec<&str> = r.findings.iter().map(|f| f.id.as_str()).collect();
        assert!(
            ids.contains(&"finding-901-md-shape"),
            "markdown finding must appear in Findings produced, got {ids:?}"
        );
        assert!(
            ids.contains(&"finding-902-yaml-shape"),
            "yaml finding must appear, got {ids:?}"
        );
        // Markdown finding derives its title from the H1 heading.
        let md = r
            .findings
            .iter()
            .find(|f| f.id == "finding-901-md-shape")
            .unwrap();
        assert_eq!(md.title, "finding-901: markdown findings must be visible");
    }

    #[test]
    fn build_reflection_preserves_yaml_finding_calibration() {
        // Guard against the loader swap (kos#91) dropping calibration for real
        // yaml findings: a finding that links a probe whose brief predicted a
        // confidence must still show predicted + delta.
        let tmp = tempfile::tempdir().unwrap();
        let root = &fixture_repo(&tmp);
        let graph_root = root.join("_kos");

        // Brief with a predicted confidence lives on disk in probes/.
        write(
            &graph_root.join("probes/brief-cal.yaml"),
            "id: brief-cal\ntype: brief\nconfidence: frontier\ntitle: cal brief\ncontent: plan\nbrief:\n  predicted_confidence: 0.5\n",
        );
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "chore: seed brief"]);
        let base = head(root);

        // A yaml finding that links the brief and lands at bedrock (score 1.0).
        write(
            &graph_root.join("findings/finding-905-calibrated.yaml"),
            "id: finding-905-calibrated\ntype: finding\nconfidence: bedrock\ntitle: calibrated\ncontent: body\nfinding:\n  probe: brief-cal\n  result: confirmed\n  surprise_magnitude: low\n",
        );
        git(root, &["add", "-A"]);
        git(
            root,
            &["commit", "-q", "-m", "finding: add calibrated finding"],
        );

        let head_ref = head(root);
        let ws = make_workspace(root);
        let r = build_reflection(&graph_root, root, &base, &head_ref, &ws).unwrap();

        let f = r
            .findings
            .iter()
            .find(|f| f.id == "finding-905-calibrated")
            .expect("calibrated finding must appear");
        assert_eq!(f.probe.as_deref(), Some("brief-cal"));
        assert_eq!(f.result.as_deref(), Some("confirmed"));
        assert_eq!(f.predicted_confidence, Some(0.5));
        assert_eq!(f.delta, Some(0.5)); // bedrock (1.0) − predicted (0.5)
    }

    /// A standalone workspace rooted at `root` (needs `_kos/kos.yaml`).
    fn make_workspace(root: &Path) -> Workspace {
        write(
            &root.join("_kos/kos.yaml"),
            "graph_id: fixture\nscope: repo\nschema_version: '0.3'\n",
        );
        Workspace::from_explicit(root).unwrap()
    }

    // ── fixture commits are signed, never with the developer's key ─

    /// The guard's rules over a tests-module source: the one git helper
    /// signs with the fixture's throwaway key and reads no host config, and
    /// no other site makes git objects or writes a ref. Returns what breaks
    /// them. The patterns are bracketed so that they cannot match the lines
    /// that hold them.
    fn guard_violations(tests: &str) -> Vec<String> {
        let mut out = Vec::new();
        let helper_start = tests.find("    fn git(").expect("the git helper exists");
        let helper_len = tests[helper_start..].find("\n    }\n").unwrap();
        let helper = &tests[helper_start..helper_start + helper_len];
        for want in [
            r"commit\.gpg[s]ign=[t]rue",
            r"gpg\.format=[s]sh",
            r"user\.signingkey=",
            r"gpg\.ssh\.program=[s]sh-keygen",
            r#""GIT_CONFIG_[G]LOBAL""#,
            r#""GIT_CONFIG_[N]OSYSTEM""#,
        ] {
            if !regex::Regex::new(want).unwrap().is_match(helper) {
                out.push(format!("the git helper lacks {want}"));
            }
        }
        for banned in [
            r"--no-gpg-[s]ign",
            r"commit-[t]ree",
            r"fast-[i]mport",
            r"\bmk[t]ag\b",
            r"update-[r]ef",
        ] {
            if regex::Regex::new(banned).unwrap().is_match(tests) {
                out.push(format!("the test module holds {banned}"));
            }
        }
        // Signing is set in the helper only: any other mention, in any case
        // and with any value, is a way to turn it off.
        let rest = format!(
            "{}{}",
            &tests[..helper_start],
            &tests[helper_start + helper_len..]
        );
        if regex::Regex::new(r"(?i)gpg[s]ign").unwrap().is_match(&rest) {
            out.push("a signing setting outside the helper".to_string());
        }
        // The one program spawned directly is ssh-keygen, for the key; git
        // only runs through the helper, by name or through a variable.
        let spawn = regex::Regex::new(r"Command::ne[w]\(").unwrap();
        for m in spawn.find_iter(tests) {
            if !tests[m.end()..].starts_with("\"ssh-keygen\")") {
                out.push("a program spawned outside the helper".to_string());
            }
        }
        let spawns = regex::Regex::new(r"gitenv::git_[i]n\(").unwrap();
        let outside = spawns.find_iter(tests).filter(|m| {
            let at = m.start();
            at < helper_start || at > helper_start + helper_len
        });
        if outside.count() > 0 {
            out.push("a git spawn outside the helper".to_string());
        }
        out
    }

    fn tests_source() -> &'static str {
        let src = include_str!("reflect.rs");
        &src[src.find("#[cfg(test)]\nmod tests").unwrap()..]
    }

    #[test]
    fn fixture_commits_go_through_the_signing_helper() {
        assert_eq!(guard_violations(tests_source()), Vec::<String>::new());
    }

    /// kos#158 review: a signing override in any case or value is caught.
    /// The mutant is built at run time so this file never holds it.
    #[test]
    fn guard_catches_a_signing_override_in_any_case() {
        let mutant = format!(
            "{}\n        let x = \"commit.gpg{}=no\";\n",
            tests_source(),
            "Sign"
        );
        assert!(!guard_violations(&mutant).is_empty());
    }

    /// kos#158 review: git run through a variable is caught.
    #[test]
    fn guard_catches_git_through_a_variable() {
        let mutant = format!(
            "{}\n        let prog = \"git\";\n        std::process::Command::{}(prog);\n",
            tests_source(),
            "new"
        );
        assert!(!guard_violations(&mutant).is_empty());
    }

    /// kos#158 review: a caller cannot hand the helper its own config.
    #[test]
    #[should_panic(expected = "refuses caller")]
    fn helper_refuses_caller_config() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &fixture_repo(&tmp);
        git(
            root,
            &[
                "-C",
                ".",
                "-c",
                concat!("commit.gpg", "Sign=no"),
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ],
        );
    }

    /// kos#158 review: a signing switch in the caller's args is refused
    /// before git runs, so no unsigned commit is made to prove it.
    #[test]
    #[should_panic(expected = "refuses caller")]
    fn helper_refuses_a_signing_switch() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &fixture_repo(&tmp);
        git(
            root,
            &[
                "--no-pager",
                "commit",
                concat!("--no-gpg", "-sign"),
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ],
        );
    }

    /// The check the helper runs on every commit any ref reaches, after
    /// every call, read on crafted commit text rather than on a real
    /// unsigned commit.
    #[test]
    fn signature_check_reads_the_commit_object() {
        let unsigned = "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\n\
                        author t <t@example.com> 0 +0000\n\
                        committer t <t@example.com> 0 +0000\n\nx\n";
        let signed = "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\n\
                      author t <t@example.com> 0 +0000\n\
                      committer t <t@example.com> 0 +0000\n\
                      gpgsig -----BEGIN SSH SIGNATURE-----\n \n -----END-----\n\nx\n";
        let in_message = "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\n\
                          committer t <t@example.com> 0 +0000\n\n\
                          message\ngpgsig in the body is not a header\n";
        assert!(!has_signature(unsigned));
        assert!(has_signature(signed));
        assert!(!has_signature(in_message));
    }
}
