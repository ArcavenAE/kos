//! Shared finding loader.
//!
//! A kos "finding" is a node type (schema/node.schema.yaml). On disk, findings
//! in `_kos/findings/` take one of three shapes, and every reader (ask, orient,
//! validate) must accept all three so no finding is invisible:
//!
//! 1. Pure YAML: a `.yaml` node file with id/type/confidence/title/content/
//!    edges/provenance. kos's own findings are this shape.
//! 2. Markdown with YAML frontmatter: a `.md` file opening with a `---` fenced
//!    yaml block (id, type, confidence, date/created_at, edges), then markdown
//!    prose. The first-class prose-finding shape.
//! 3. Legacy bare markdown: a `.md` file with no frontmatter, just an H1 title,
//!    a `**Date:** YYYY-MM-DD` line, and body. Hundreds of these exist across
//!    the fleet graphs; they degrade gracefully rather than being dropped.
//!
//! No file is renamed; `.md` findings keep their `.md` names. This module is
//! the one place the three shapes are decoded. Read paths call
//! [`load_finding_nodes`]; validate calls [`load_findings`] for the per-file
//! bookkeeping it needs to flag duplicate ids and unloadable files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{KosError, Result};
use crate::model::{Confidence, Edge, EdgeType, GraphManifest, Node, NodeType, Provenance};

/// Best-effort edge extraction from bare markdown stops after this many
/// distinct targets. A finding that names hundreds of references is not more
/// connected for the purpose of proximity ranking.
const EDGE_CAP: usize = 64;

/// A finding file that loaded into a searchable node, plus the filename stem so
/// validate can flag id/stem drift.
pub struct LoadedFinding {
    pub node: Node,
    /// The filename without its extension (e.g. `finding-136-chat-as-probe`).
    pub stem: String,
}

/// The outcome of reading one file in a findings/ directory.
pub enum FindingLoad {
    Loaded(Box<LoadedFinding>),
    /// A `.yaml`/`.yml` file that parsed as neither a Node nor the legacy
    /// finding-block shape. Kept, not discarded, so validate can warn instead
    /// of the file vanishing silently.
    Unloadable {
        path: PathBuf,
        error: String,
    },
}

/// Load every finding file in `dir`, across all three on-disk shapes. Returns
/// one entry per file (loaded or unloadable). Files without a `.yaml`/`.yml`/
/// `.md` extension are skipped. Directory absence is not an error.
pub fn load_findings(dir: &Path) -> Result<Vec<FindingLoad>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(dir)
        .max_depth(1)
        .into_iter()
        .filter_map(std::result::Result::ok)
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str());
        let Some(ext) = ext else { continue };
        let stem = match path.file_stem().and_then(|s| s.to_str()) {
            Some(s) => s.to_string(),
            None => continue,
        };
        let text = std::fs::read_to_string(path).map_err(KosError::Io)?;
        let load = match ext {
            "yaml" | "yml" => yaml_finding(path, &stem, &text),
            "md" => FindingLoad::Loaded(Box::new(md_finding(path, &stem, &text))),
            _ => continue,
        };
        out.push(load);
    }
    Ok(out)
}

/// Load one finding file across the three on-disk shapes. Returns the finding
/// as a searchable `Node`, or `None` for a `.yaml`/`.yml` file that parses as
/// neither a node nor the legacy finding-block shape, for an extension other
/// than yaml/yml/md, or for an unreadable file. Markdown always loads.
///
/// The single-file counterpart to [`load_findings`], for callers that already
/// hold a path (e.g. reflect resolving a git-diff entry). Reusing this decoder
/// is what lets reflect see markdown findings; a plain node parse
/// silently dropped them (kos#91).
pub fn load_finding_file(path: &Path) -> Option<Node> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    let stem = path.file_stem().and_then(|s| s.to_str())?.to_string();
    let text = std::fs::read_to_string(path).ok()?;
    match ext {
        "yaml" | "yml" => match yaml_finding(path, &stem, &text) {
            FindingLoad::Loaded(l) => Some(l.node),
            FindingLoad::Unloadable { .. } => None,
        },
        "md" => Some(md_finding(path, &stem, &text).node),
        _ => None,
    }
}

/// Convenience for the read paths (ask, orient): the finding nodes only,
/// unloadable files dropped. A malformed finding is not the read path's error
/// to report; validate is where that surfaces.
pub fn load_finding_nodes(dir: &Path) -> Result<Vec<Node>> {
    Ok(load_findings(dir)?
        .into_iter()
        .filter_map(|f| match f {
            FindingLoad::Loaded(l) => Some(l.node),
            FindingLoad::Unloadable { .. } => None,
        })
        .collect())
}

/// How a finding id keys for duplicate detection (opaque-finding-ids design,
/// 2.4). The lead word decides: after `finding-`, an all-digit segment is a
/// numbered finding; the longest known prefix followed by `-` is a minted
/// opaque id; anything else is unrecognised.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FindingClass {
    /// `finding-<digits>-<slug>`: unique only within its graph. The number is
    /// `None` only when the digit run does not fit a u64.
    Numbered(Option<u64>),
    /// `finding-<prefix>-<suffix>-<slug>`, where the prefix is a known
    /// graph_id. Unique across graphs, because the prefix names the minter.
    Opaque { prefix: String },
    /// Starts with `finding-` but is neither numbered nor known-prefixed.
    Unrecognised,
    /// Not a finding id at all (no `finding-` lead word).
    NotAFinding,
}

/// A classified finding id: the key two files must not share, the class, and
/// the slug after the key when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingKey {
    pub key: String,
    pub class: FindingClass,
    pub slug: Option<String>,
}

/// Classify a finding id against the prefixes the graph knows (see
/// [`known_prefixes`]). Numbered keys compare as integers, so `finding-019`
/// and `finding-19` are one key, written zero-padded to three digits. An
/// unrecognised or non-finding id keys on its full id, lowercased, and so is
/// never a duplicate of another file.
pub fn classify_finding_id(id: &str, known_prefixes: &[String]) -> FindingKey {
    let lower = id.to_lowercase();
    let Some(rest) = lower.strip_prefix("finding-") else {
        return FindingKey {
            key: lower,
            class: FindingClass::NotAFinding,
            slug: None,
        };
    };

    let (segment, after) = split_segment(rest);
    if !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit()) {
        let trimmed = segment.trim_start_matches('0');
        let digits = if trimmed.is_empty() { "0" } else { trimmed };
        return FindingKey {
            key: format!("finding-{digits:0>3}"),
            class: FindingClass::Numbered(digits.parse().ok()),
            slug: after.map(str::to_string),
        };
    }

    let mut by_length: Vec<&String> = known_prefixes.iter().collect();
    by_length.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for prefix in by_length {
        let Some(tail) = rest
            .strip_prefix(prefix.as_str())
            .and_then(|t| t.strip_prefix('-'))
        else {
            continue;
        };
        let (suffix, slug) = split_segment(tail);
        if suffix.is_empty() {
            continue;
        }
        return FindingKey {
            key: format!("finding-{prefix}-{suffix}"),
            class: FindingClass::Opaque {
                prefix: prefix.clone(),
            },
            slug: slug.map(str::to_string),
        };
    }

    FindingKey {
        key: lower.clone(),
        class: FindingClass::Unrecognised,
        slug: None,
    }
}

/// The key two finding files must not share. See [`classify_finding_id`].
pub fn finding_key(id: &str, known_prefixes: &[String]) -> String {
    classify_finding_id(id, known_prefixes).key
}

/// A finding id as the citation resolver sees it: the stem as written on disk,
/// lowercased, with its classified key and slug.
#[derive(Debug, Clone)]
struct IndexedFinding {
    stem: String,
    key: String,
    slug: Option<String>,
}

/// The findings of one graph, ready to resolve citations against. See
/// [`FindingIndex::resolve`].
#[derive(Debug, Clone, Default)]
pub struct FindingIndex {
    entries: Vec<IndexedFinding>,
    prefixes: Vec<String>,
    owner: Option<String>,
}

/// What a citation resolves to in one graph.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Citation {
    /// One finding, by its stem.
    Resolved(String),
    /// Two or more findings answer to the citation; the stems are listed.
    Ambiguous(Vec<String>),
    /// A `graph::` citation naming a graph other than this one. This index
    /// does not read sibling graphs, so it does not guess.
    OtherGraph { graph: String, rest: String },
    /// Nothing in this graph answers to it.
    Unresolved,
}

impl FindingIndex {
    /// Index the given finding stems. `prefixes` are the graph's known id
    /// prefixes (see [`known_prefixes`]); `owner` is its own graph_id, which
    /// a `graph::` citation may name.
    pub fn from_stems<I, S>(stems: I, prefixes: Vec<String>, owner: Option<String>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let entries = stems
            .into_iter()
            .map(|s| {
                let stem = s.as_ref().to_lowercase();
                let k = classify_finding_id(&stem, &prefixes);
                IndexedFinding {
                    key: k.key,
                    slug: k.slug,
                    stem,
                }
            })
            .collect();
        Self {
            entries,
            prefixes,
            owner: owner.map(|o| o.to_lowercase()),
        }
    }

    /// Index the finding files under `<kos_root>/findings/`, by file stem.
    /// A graph with no findings directory gives an empty index.
    pub fn load(kos_root: &Path) -> Self {
        let mut stems: Vec<String> = Vec::new();
        if let Ok(read) = std::fs::read_dir(kos_root.join("findings")) {
            for entry in read.flatten() {
                let path = entry.path();
                let ext = path.extension().and_then(|e| e.to_str());
                if matches!(ext, Some("md" | "yaml" | "yml"))
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    stems.push(stem.to_string());
                }
            }
        }
        let owner = load_manifest(kos_root).map(|m| m.graph_id);
        Self::from_stems(stems, known_prefixes(kos_root), owner)
    }

    /// Resolve a citation in this graph. One function for every reader, so
    /// the forms cannot drift apart. In order:
    ///
    /// 1. A `graph::` part naming this graph is dropped; one naming another
    ///    graph is [`Citation::OtherGraph`].
    /// 2. The full stem (`finding-173-some-slug`).
    /// 3. The key (`finding-173`, `finding-19` for `finding-019`, or
    ///    `finding-aae-orc-k3m9`), so a short citation reaches its file.
    /// 4. A bare slug.
    ///
    /// Each step that matches two or more files is [`Citation::Ambiguous`],
    /// listing every candidate. A bare number that is absent here stays
    /// [`Citation::Unresolved`]; it never falls back to another graph.
    pub fn resolve(&self, citation: &str) -> Citation {
        let lower = citation.trim().to_lowercase();
        let local = match lower.split_once("::") {
            Some((graph, rest)) if graph.is_empty() || rest.is_empty() => {
                return Citation::Unresolved;
            }
            Some((graph, rest)) if self.owner.as_deref() == Some(graph) => rest.to_string(),
            Some((graph, rest)) => {
                return Citation::OtherGraph {
                    graph: graph.to_string(),
                    rest: rest.to_string(),
                };
            }
            None => lower,
        };
        if local.is_empty() {
            return Citation::Unresolved;
        }
        let pick = |hits: Vec<&IndexedFinding>| match hits.as_slice() {
            [] => None,
            [one] => Some(Citation::Resolved(one.stem.clone())),
            many => Some(Citation::Ambiguous(
                many.iter().map(|f| f.stem.clone()).collect(),
            )),
        };
        let by_stem: Vec<&IndexedFinding> =
            self.entries.iter().filter(|f| f.stem == local).collect();
        if let Some(found) = pick(by_stem) {
            return found;
        }
        let cited = classify_finding_id(&local, &self.prefixes);
        if !matches!(
            cited.class,
            FindingClass::NotAFinding | FindingClass::Unrecognised
        ) {
            let by_key: Vec<&IndexedFinding> =
                self.entries.iter().filter(|f| f.key == cited.key).collect();
            if let Some(found) = pick(by_key) {
                return found;
            }
            return Citation::Unresolved;
        }
        let by_slug: Vec<&IndexedFinding> = self
            .entries
            .iter()
            .filter(|f| f.slug.as_deref() == Some(local.as_str()))
            .collect();
        pick(by_slug).unwrap_or(Citation::Unresolved)
    }
}

/// Split `a-b-c` into `a` and `Some("b-c")`; a lone segment has no rest.
fn split_segment(s: &str) -> (&str, Option<&str>) {
    match s.split_once('-') {
        Some((head, tail)) if !tail.is_empty() => (head, Some(tail)),
        Some((head, _)) => (head, None),
        None => (s, None),
    }
}

/// Read a graph's kos.yaml, telling an absent manifest from a damaged one.
/// `Ok(None)` when there is no `kos.yaml`; an error naming the path when the
/// file exists but cannot be read or does not parse (kos#164).
pub fn read_manifest(kos_root: &Path) -> crate::error::Result<Option<GraphManifest>> {
    let path = kos_root.join("kos.yaml");
    let problem = |message: String| crate::error::KosError::Manifest {
        path: path.display().to_string(),
        message,
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(problem(format!("cannot be read: {e}"))),
    };
    crate::yaml::from_str(&text)
        .map(Some)
        .map_err(|e| problem(format!("does not parse: {e}")))
}

/// Read a graph's kos.yaml. `None` when it is absent or does not parse. For
/// the callers that treat a damaged manifest as no manifest; validation uses
/// [`read_manifest`], which does not.
pub fn load_manifest(kos_root: &Path) -> Option<GraphManifest> {
    read_manifest(kos_root).ok().flatten()
}

/// The graph_ids a graph declares, as written: its own first, then (at an
/// orchestrator root) each included graph's. Includes are resolved against the
/// orchestrator root, the parent of `kos_root`. Unreadable manifests are
/// skipped.
pub fn declared_graph_ids(kos_root: &Path) -> Vec<String> {
    let Some(manifest) = load_manifest(kos_root) else {
        return Vec::new();
    };
    let mut ids = vec![manifest.graph_id.clone()];
    if let Some(base) = kos_root.parent() {
        for include in &manifest.includes {
            if let Some(m) = load_manifest(&base.join(&include.path)) {
                ids.push(m.graph_id);
            }
        }
    }
    ids
}

/// The id prefixes a graph knows: its own graph_id and, at an orchestrator
/// root, those of its included graphs, lowercased and deduplicated.
pub fn known_prefixes(kos_root: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in declared_graph_ids(kos_root) {
        let lower = id.to_lowercase();
        if !out.contains(&lower) {
            out.push(lower);
        }
    }
    out
}

/// Whether a graph_id can serve as a finding-id prefix: it starts with a
/// letter and uses only `[a-z0-9-]` once lowercased.
pub fn graph_id_is_prefix_shaped(id: &str) -> bool {
    let lower = id.to_lowercase();
    let mut chars = lower.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

// ── YAML shape ───────────────────────────────────────────────

fn yaml_finding(path: &Path, _stem: &str, text: &str) -> FindingLoad {
    match crate::yaml::from_str::<Node>(text) {
        Ok(mut node) => {
            node.source_path = path.to_path_buf();
            loaded(node, path)
        }
        Err(e) => {
            if let Some(mut node) = finding_node_fallback(text) {
                node.source_path = path.to_path_buf();
                loaded(node, path)
            } else {
                FindingLoad::Unloadable {
                    path: path.to_path_buf(),
                    error: e.to_string(),
                }
            }
        }
    }
}

/// Build a searchable node from a finding whose prose lives under a `finding:`
/// block instead of a top-level `content` field. Pulls id, title, and
/// confidence from the top level and flattens the `finding` block into content
/// so the text is still matchable. Preserved from ask's original loader.
fn finding_node_fallback(text: &str) -> Option<Node> {
    // id and title are read as typed strings, so `title: on` or `title: 017`
    // stays the text it was written as; only the prose block is untyped.
    #[derive(Deserialize)]
    struct Head {
        id: String,
        #[serde(default, deserialize_with = "crate::model::null_as_empty")]
        title: String,
        #[serde(default)]
        finding: Option<serde_json::Value>,
    }
    let Head { id, title, finding } = crate::yaml::from_str(text).ok()?;
    let content = finding
        .and_then(|f| serde_saphyr::to_string(&f).ok())
        .unwrap_or_default();

    Some(finding_node(
        id,
        NodeType::Finding,
        Confidence::Frontier,
        title,
        content,
        Vec::new(),
        None,
    ))
}

// ── Markdown shapes ──────────────────────────────────────────

/// Frontmatter fields we read. Everything is optional; a `.md` finding may
/// carry all, some, or none of these.
#[derive(Debug, Default, Deserialize)]
struct Frontmatter {
    id: Option<String>,
    #[serde(rename = "type")]
    node_type: Option<NodeType>,
    confidence: Option<Confidence>,
    title: Option<String>,
    created_at: Option<String>,
    date: Option<String>,
    #[serde(default)]
    edges: Vec<Edge>,
}

/// Decode a `.md` finding. If it opens with a parseable `---` frontmatter
/// block, use that; otherwise (no fence, or a fence whose yaml will not parse)
/// degrade to the bare-markdown derivation so the finding stays visible.
fn md_finding(path: &Path, stem: &str, text: &str) -> LoadedFinding {
    if let Some((fm_text, body)) = split_frontmatter(text) {
        match crate::yaml::from_str::<Frontmatter>(fm_text) {
            Ok(fm) => return frontmatter_node(path, stem, fm, body),
            // Fence present but malformed: fall through to bare-md over the body
            // so the prose is still searchable and the file is not dropped.
            Err(_) => return bare_md_node(path, stem, body),
        }
    }
    bare_md_node(path, stem, text)
}

fn frontmatter_node(path: &Path, stem: &str, fm: Frontmatter, body: &str) -> LoadedFinding {
    let id = fm.id.unwrap_or_else(|| stem.to_string());
    let node_type = fm.node_type.unwrap_or(NodeType::Finding);
    let confidence = fm.confidence.unwrap_or(Confidence::Frontier);
    let title = fm
        .title
        .or_else(|| first_h1(body))
        .unwrap_or_else(|| stem.to_string());
    let created_at = fm.created_at.or(fm.date);

    let mut node = finding_node(
        id,
        node_type,
        confidence,
        title,
        body.to_string(),
        fm.edges,
        created_at,
    );
    node.source_path = path.to_path_buf();
    LoadedFinding {
        node,
        stem: stem.to_string(),
    }
}

fn bare_md_node(path: &Path, stem: &str, content: &str) -> LoadedFinding {
    let title = first_h1(content).unwrap_or_else(|| stem.to_string());
    let created_at = date_line(content);
    let edges = parse_md_edges(content, stem);

    let mut node = finding_node(
        stem.to_string(),
        NodeType::Finding,
        Confidence::Frontier,
        title,
        content.to_string(),
        edges,
        created_at,
    );
    node.source_path = path.to_path_buf();
    LoadedFinding {
        node,
        stem: stem.to_string(),
    }
}

/// Split a leading `---` fenced yaml block from the markdown body. Returns
/// `(frontmatter_text, body)` when the file opens with a `---` line and a later
/// `---` or `...` closing line is found; otherwise `None`.
fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
    let mut lines = text.lines();
    let first = lines.next()?;
    if first.trim_end() != "---" {
        return None;
    }
    // Byte offset where the frontmatter content begins (after the first line).
    let fm_start = first.len() + 1;
    let mut offset = fm_start;
    for line in lines {
        let line_start = offset;
        // +1 for the '\n' that `lines()` stripped. The final line of a file
        // without a trailing newline over-counts by one, but it can never be a
        // closing fence followed by a body, so the body slice is unaffected.
        offset += line.len() + 1;
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            let fm_text = &text[fm_start..line_start];
            let body = if offset <= text.len() {
                &text[offset..]
            } else {
                ""
            };
            return Some((fm_text, body));
        }
    }
    None
}

/// The first `# ` H1 heading text, trimmed. `## ` and deeper are not H1s.
fn first_h1(content: &str) -> Option<String> {
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("# ") {
            let title = rest.trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
}

/// The date from the first `**Date:** YYYY-MM-DD` line, if present. Lenient:
/// takes the first whitespace-delimited token after the marker.
fn date_line(content: &str) -> Option<String> {
    let idx = content.find("**Date:**")?;
    let rest = &content[idx + "**Date:**".len()..];
    let line = rest.lines().next().unwrap_or("");
    line.split_whitespace().next().map(str::to_string)
}

/// Best-effort citation edges from bare markdown: `[[wikilinks]]` and bare
/// `finding-…` / `aae-orc-…` slugs. All typed `derives`; the point is to keep
/// a bare-md finding's references in the graph the ranker walks, not to
/// reconstruct authored edge semantics. Self-references and duplicates dropped.
fn parse_md_edges(content: &str, self_id: &str) -> Vec<Edge> {
    let mut targets: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let self_lower = self_id.to_lowercase();

    // Wikilinks: [[target]] or [[target|alias]].
    let mut rest = content;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else { break };
        let inner = &after[..end];
        let target = inner.split('|').next().unwrap_or(inner).trim();
        push_target(target, &self_lower, &mut seen, &mut targets);
        rest = &after[end + 2..];
    }

    // Bare slug references.
    for tok in content.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        let t = tok.trim_matches('-');
        let tl = t.to_lowercase();
        if tl.starts_with("finding-") || tl.starts_with("aae-orc-") {
            push_target(t, &self_lower, &mut seen, &mut targets);
        }
    }

    targets
        .into_iter()
        .take(EDGE_CAP)
        .map(|target| Edge {
            target,
            edge_type: EdgeType::Derives,
            signal: None,
            note: None,
        })
        .collect()
}

fn push_target(target: &str, self_lower: &str, seen: &mut HashSet<String>, out: &mut Vec<String>) {
    let target = target.trim();
    if target.len() < 3 || target.contains(char::is_whitespace) {
        return;
    }
    let lower = target.to_lowercase();
    if lower == self_lower {
        return;
    }
    if seen.insert(lower) {
        out.push(target.to_string());
    }
}

// ── Node construction ────────────────────────────────────────

/// Assemble a finding `Node` with the fields a finding carries and defaults for
/// the rest. `created_at`, when present, rides in `provenance` so the read
/// paths can display a finding's date.
#[allow(clippy::too_many_arguments)]
fn finding_node(
    id: String,
    node_type: NodeType,
    confidence: Confidence,
    title: String,
    content: String,
    edges: Vec<Edge>,
    created_at: Option<String>,
) -> Node {
    let provenance = created_at.map(|c| Provenance {
        created_by: None,
        session: None,
        created_at: Some(c),
        derived_from: Vec::new(),
        reviewed_by: None,
        kind: None,
        promoted_from: Vec::new(),
        falsifier: None,
    });
    Node {
        id,
        node_type,
        confidence,
        title,
        content,
        edges,
        depends_on: Vec::new(),
        graveyard: None,
        brief: None,
        finding: None,
        compaction: None,
        provenance,
        examination: None,
        commitment: None,
        source_grade: None,
        conditional_on: Vec::new(),
        out_of_scope: Vec::new(),
        checked_on: None,
        replaces: Vec::new(),
        tags: Vec::new(),
        notes: None,
        source_path: PathBuf::new(),
    }
}

fn loaded(node: Node, path: &Path) -> FindingLoad {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    FindingLoad::Loaded(Box::new(LoadedFinding { node, stem }))
}

#[cfg(test)]
mod tests {

    fn orc_index() -> FindingIndex {
        FindingIndex::from_stems(
            [
                "finding-024-compaction-corpus",
                "finding-173-bd-ids",
                "finding-019-padded",
                "finding-aae-orc-k3m9-minted-one",
                "finding-aae-orc-p4q7-shared-slug",
                "finding-aae-orc-r2s8-shared-slug",
                "finding-300-twin-a",
                "finding-300-twin-b",
            ],
            vec!["aae-orc".to_string(), "kos".to_string()],
            Some("aae-orc".to_string()),
        )
    }

    fn resolved(stem: &str) -> Citation {
        Citation::Resolved(stem.to_string())
    }

    #[test]
    fn a_citation_resolves_by_stem_key_or_unique_slug() {
        let ix = orc_index();
        for (cite, want) in [
            ("finding-173-bd-ids", "finding-173-bd-ids"),
            ("finding-173", "finding-173-bd-ids"),
            // a full stem whose number is shared still names its own file
            ("finding-300-twin-a", "finding-300-twin-a"),
            ("Finding-173", "finding-173-bd-ids"),
            ("finding-19", "finding-019-padded"),
            ("finding-019", "finding-019-padded"),
            ("finding-aae-orc-k3m9", "finding-aae-orc-k3m9-minted-one"),
            ("minted-one", "finding-aae-orc-k3m9-minted-one"),
            ("bd-ids", "finding-173-bd-ids"),
        ] {
            assert_eq!(ix.resolve(cite), resolved(want), "citation '{cite}'");
        }
    }

    #[test]
    fn the_graph_form_resolves_here_when_it_names_this_graph() {
        let ix = orc_index();
        assert_eq!(
            ix.resolve("aae-orc::finding-173"),
            resolved("finding-173-bd-ids")
        );
        assert_eq!(
            ix.resolve("AAE-ORC::finding-aae-orc-k3m9"),
            resolved("finding-aae-orc-k3m9-minted-one")
        );
    }

    #[test]
    fn the_graph_form_for_another_graph_is_not_guessed() {
        let ix = orc_index();
        // finding-024 exists here, and the citation means the other graph's.
        assert_eq!(
            ix.resolve("marvel::finding-024"),
            Citation::OtherGraph {
                graph: "marvel".to_string(),
                rest: "finding-024".to_string()
            }
        );
    }

    #[test]
    fn a_shared_number_or_slug_is_ambiguous_and_lists_every_file() {
        let ix = orc_index();
        assert_eq!(
            ix.resolve("finding-300"),
            Citation::Ambiguous(vec![
                "finding-300-twin-a".to_string(),
                "finding-300-twin-b".to_string()
            ])
        );
        assert_eq!(
            ix.resolve("shared-slug"),
            Citation::Ambiguous(vec![
                "finding-aae-orc-p4q7-shared-slug".to_string(),
                "finding-aae-orc-r2s8-shared-slug".to_string()
            ])
        );
    }

    #[test]
    fn a_bare_number_absent_here_stays_unresolved() {
        let ix = orc_index();
        for cite in [
            "finding-999",
            "finding-aae-orc-zzzz",
            "no-such-slug",
            "",
            "::",
        ] {
            assert_eq!(ix.resolve(cite), Citation::Unresolved, "citation '{cite}'");
        }
    }
    use std::fs;

    use super::*;

    fn write(dir: &Path, name: &str, text: &str) {
        fs::write(dir.join(name), text).unwrap();
    }

    fn only_node(dir: &Path, name: &str) -> Node {
        let path = dir.join(name);
        let text = fs::read_to_string(&path).unwrap();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap();
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap();
        match ext {
            "yaml" | "yml" => match yaml_finding(&path, stem, &text) {
                FindingLoad::Loaded(l) => l.node,
                FindingLoad::Unloadable { error, .. } => panic!("unloadable: {error}"),
            },
            _ => md_finding(&path, stem, &text).node,
        }
    }

    #[test]
    fn finding_key_extracts_number_and_ignores_slug() {
        assert_eq!(
            finding_key("finding-123-harness-invocation", &[]),
            "finding-123"
        );
        assert_eq!(
            finding_key("finding-123-org-owned-fork", &[]),
            "finding-123"
        );
        assert_eq!(finding_key("finding-009-terminal", &[]), "finding-009");
        // Non-finding ids fall back to the whole id, lowercased.
        assert_eq!(finding_key("Elem-Foo", &[]), "elem-foo");
    }

    // The table from the opaque-finding-ids design, plan item 1.
    #[test]
    fn finding_key_classifies_numbered_and_prefixed_opaque_ids() {
        let known = vec!["aae-orc".to_string(), "kos".to_string()];
        let k = |id: &str| finding_key(id, &known);
        // One minted id under two slugs is one finding: a collision.
        assert_eq!(k("finding-aae-orc-k3m9-x"), k("finding-aae-orc-k3m9-y"));
        assert_eq!(k("finding-aae-orc-k3m9-x"), "finding-aae-orc-k3m9");
        // The same suffix under two prefixes is two findings.
        assert_ne!(k("finding-aae-orc-k3m9-x"), k("finding-kos-k3m9-x"));
        // Numbered keys compare as integers: 019 and 19 are one key.
        assert_eq!(k("finding-019-a"), k("finding-19-b"));
        // An all-digit suffix behind a prefix is opaque, never number 173.
        assert_eq!(k("finding-kos-0173-x"), "finding-kos-0173");
        assert_ne!(k("finding-kos-0173-x"), k("finding-173-y"));
    }

    #[test]
    fn finding_key_takes_the_longest_known_prefix() {
        let known = vec!["aae".to_string(), "aae-orc".to_string()];
        assert_eq!(
            finding_key("finding-aae-orc-k3m9-x", &known),
            "finding-aae-orc-k3m9"
        );
        assert_eq!(
            finding_key("finding-aae-p2ab-x", &known),
            "finding-aae-p2ab"
        );
    }

    #[test]
    fn finding_key_without_a_known_prefix_keys_on_the_full_stem() {
        // Unrecognised: never a duplicate of another file.
        let known = vec!["kos".to_string()];
        assert_eq!(
            finding_key("finding-aae-orc-5lbu-x", &known),
            "finding-aae-orc-5lbu-x"
        );
        assert_ne!(
            finding_key("finding-aae-orc-5lbu-x", &known),
            finding_key("finding-aae-orc-5lbu-y", &known)
        );
    }

    #[test]
    fn known_prefixes_reads_the_graph_and_its_includes() {
        let dir = tempfile::tempdir().unwrap();
        let orc = dir.path().join("_kos");
        let sub = dir.path().join("sub").join("_kos");
        fs::create_dir_all(&orc).unwrap();
        fs::create_dir_all(&sub).unwrap();
        fs::write(
            orc.join("kos.yaml"),
            "graph_id: AAE-orc\nscope: orchestrator\nschema_version: '0.3'\nincludes:\n- path: sub/_kos\n",
        )
        .unwrap();
        fs::write(
            sub.join("kos.yaml"),
            "graph_id: BetterDials\nscope: repo\nschema_version: '0.3'\n",
        )
        .unwrap();
        let mut got = known_prefixes(&orc);
        got.sort();
        assert_eq!(got, vec!["aae-orc".to_string(), "betterdials".to_string()]);
    }

    #[test]
    fn read_manifest_tells_absent_from_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let kos = dir.path().join("_kos");
        fs::create_dir_all(&kos).unwrap();

        assert!(
            read_manifest(&kos).unwrap().is_none(),
            "absent is not an error"
        );

        fs::write(
            kos.join("kos.yaml"),
            "graph_id: x\nscope: repo\nincludes: [\n",
        )
        .unwrap();
        let err = read_manifest(&kos).unwrap_err().to_string();
        assert!(
            err.contains("kos.yaml") && err.contains("does not parse"),
            "{err}"
        );
        assert!(
            load_manifest(&kos).is_none(),
            "load_manifest keeps its lenient reading"
        );

        fs::write(
            kos.join("kos.yaml"),
            "graph_id: x\nscope: repo\nschema_version: '0.3'\n",
        )
        .unwrap();
        assert_eq!(read_manifest(&kos).unwrap().unwrap().graph_id, "x");
    }

    #[test]
    fn pure_yaml_finding_loads_as_node() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-001-tmux.yaml",
            "id: finding-001-tmux\ntype: finding\nconfidence: bedrock\ntitle: tmux works\ncontent: the body\n",
        );
        let node = only_node(dir.path(), "finding-001-tmux.yaml");
        assert_eq!(node.id, "finding-001-tmux");
        assert_eq!(node.node_type, NodeType::Finding);
        assert_eq!(node.confidence, Confidence::Bedrock);
        assert_eq!(node.title, "tmux works");
        assert_eq!(node.content, "the body");
    }

    #[test]
    fn md_frontmatter_splits_meta_from_content() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-140-prose.md",
            "---\nid: finding-140-prose\ntype: finding\nconfidence: bedrock\ncreated_at: 2026-08-16\n---\n# The prose title\n\nBody paragraph here.\n",
        );
        let node = only_node(dir.path(), "finding-140-prose.md");
        assert_eq!(node.id, "finding-140-prose");
        assert_eq!(node.confidence, Confidence::Bedrock);
        assert_eq!(node.node_type, NodeType::Finding);
        assert_eq!(
            node.provenance.and_then(|p| p.created_at),
            Some("2026-08-16".to_string())
        );
        assert!(node.content.starts_with("# The prose title"));
        assert!(!node.content.contains("confidence: bedrock"));
    }

    #[test]
    fn md_frontmatter_accepts_date_alias_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        // No type, no confidence, `date:` rather than `created_at:`, no title.
        write(
            dir.path(),
            "finding-141-defaults.md",
            "---\nid: finding-141-defaults\ndate: 2026-01-02\n---\n# H1 becomes the title\n\nbody\n",
        );
        let node = only_node(dir.path(), "finding-141-defaults.md");
        assert_eq!(node.node_type, NodeType::Finding);
        assert_eq!(node.confidence, Confidence::Frontier);
        assert_eq!(node.title, "H1 becomes the title");
        assert_eq!(
            node.provenance.and_then(|p| p.created_at),
            Some("2026-01-02".to_string())
        );
    }

    #[test]
    fn bare_md_derives_id_title_and_date() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-136-chat-as-probe-surface.md",
            "# finding-136: operator chat is a probe surface\n\n**Date:** 2026-08-16\n**Status:** OBSERVED\n\nThe finding body.\n",
        );
        let node = only_node(dir.path(), "finding-136-chat-as-probe-surface.md");
        // The stem is the id, even though the H1 carries a different phrasing.
        assert_eq!(node.id, "finding-136-chat-as-probe-surface");
        assert_eq!(node.title, "finding-136: operator chat is a probe surface");
        assert_eq!(node.confidence, Confidence::Frontier);
        assert_eq!(node.node_type, NodeType::Finding);
        assert_eq!(
            node.provenance.and_then(|p| p.created_at),
            Some("2026-08-16".to_string())
        );
        assert!(node.content.contains("The finding body."));
    }

    #[test]
    fn bare_md_without_h1_or_date_falls_back_to_stem() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-200-no-header.md",
            "just some prose with no heading and no date line at all\n",
        );
        let node = only_node(dir.path(), "finding-200-no-header.md");
        assert_eq!(node.id, "finding-200-no-header");
        assert_eq!(node.title, "finding-200-no-header");
        assert!(node.provenance.is_none());
    }

    #[test]
    fn bare_md_extracts_wikilink_and_slug_edges() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-201-refs.md",
            "# refs\n\nSee [[question-charter-management]] and finding-018-charter-inflation, tracked as aae-orc-3bxt.\n",
        );
        let node = only_node(dir.path(), "finding-201-refs.md");
        let targets: Vec<&str> = node.edges.iter().map(|e| e.target.as_str()).collect();
        assert!(targets.contains(&"question-charter-management"));
        assert!(targets.contains(&"finding-018-charter-inflation"));
        assert!(targets.contains(&"aae-orc-3bxt"));
        assert!(node.edges.iter().all(|e| e.edge_type == EdgeType::Derives));
    }

    #[test]
    fn malformed_frontmatter_degrades_to_bare_md() {
        let dir = tempfile::tempdir().unwrap();
        // The frontmatter block is not valid yaml (unclosed bracket), but the
        // file must not disappear.
        write(
            dir.path(),
            "finding-202-broken-fm.md",
            "---\nid: [unterminated\n---\n# Still visible\n\nbody text\n",
        );
        let node = only_node(dir.path(), "finding-202-broken-fm.md");
        assert_eq!(node.id, "finding-202-broken-fm");
        assert_eq!(node.title, "Still visible");
    }

    #[test]
    fn unparseable_yaml_finding_is_reported_unloadable() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "finding-203-bad.yaml", "id: [unterminated\n");
        let loads = load_findings(dir.path()).unwrap();
        assert_eq!(loads.len(), 1);
        assert!(matches!(loads[0], FindingLoad::Unloadable { .. }));
    }

    #[test]
    fn legacy_finding_block_yaml_loads_via_fallback() {
        let dir = tempfile::tempdir().unwrap();
        // No top-level `content`; prose lives under a `finding:` block. The Node
        // parse fails on the missing content field; the fallback rescues it.
        write(
            dir.path(),
            "finding-204-block.yaml",
            "id: finding-204-block\ntitle: block finding\nfinding:\n  summary: a summary\n  detail: the detail\n",
        );
        let node = only_node(dir.path(), "finding-204-block.yaml");
        assert_eq!(node.id, "finding-204-block");
        assert!(node.content.contains("summary"));
    }

    #[test]
    fn load_finding_nodes_reads_all_three_shapes() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-001-yaml.yaml",
            "id: finding-001-yaml\ntype: finding\nconfidence: frontier\ntitle: y\ncontent: c\n",
        );
        write(
            dir.path(),
            "finding-002-fm.md",
            "---\nid: finding-002-fm\n---\n# fm title\nbody\n",
        );
        write(
            dir.path(),
            "finding-003-bare.md",
            "# bare title\n\n**Date:** 2026-08-16\n\nbody\n",
        );
        let mut ids: Vec<String> = load_finding_nodes(dir.path())
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect();
        ids.sort();
        assert_eq!(
            ids,
            vec!["finding-001-yaml", "finding-002-fm", "finding-003-bare"]
        );
    }

    #[test]
    fn missing_directory_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("does-not-exist");
        assert!(load_findings(&missing).unwrap().is_empty());
        assert!(load_finding_nodes(&missing).unwrap().is_empty());
    }

    #[test]
    fn load_finding_file_reads_bare_markdown() {
        // kos#91: the markdown shape a node parse would drop. It must load, with
        // id from the filename stem and title from the H1 heading.
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-901-md-shape.md",
            "# finding-901: markdown findings must be visible\n\n**Date:** 2026-08-09\n\nbody\n",
        );
        let node = load_finding_file(&dir.path().join("finding-901-md-shape.md")).unwrap();
        assert_eq!(node.id, "finding-901-md-shape");
        assert_eq!(node.title, "finding-901: markdown findings must be visible");
        assert_eq!(node.node_type, NodeType::Finding);
    }

    #[test]
    fn load_finding_file_reads_pure_yaml() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "finding-902-yaml.yaml",
            "id: finding-902-yaml\ntype: finding\nconfidence: bedrock\ntitle: y\ncontent: c\n",
        );
        let node = load_finding_file(&dir.path().join("finding-902-yaml.yaml")).unwrap();
        assert_eq!(node.id, "finding-902-yaml");
        assert_eq!(node.confidence, Confidence::Bedrock);
    }

    #[test]
    fn load_finding_file_none_for_unloadable_yaml() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "finding-903-bad.yaml", "id: [unterminated\n");
        assert!(load_finding_file(&dir.path().join("finding-903-bad.yaml")).is_none());
    }

    #[test]
    fn load_finding_file_none_for_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_finding_file(&dir.path().join("nope.md")).is_none());
    }
}
