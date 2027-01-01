use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A kos graph node, deserialized from nodes/**/*.yaml.
/// Handles both v0.1 (depends_on) and v0.2+ (edges) formats.
#[derive(Debug, Deserialize)]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: NodeType,
    pub confidence: Confidence,
    #[serde(deserialize_with = "null_as_empty")]
    pub title: String,
    #[serde(deserialize_with = "null_as_empty")]
    pub content: String,
    /// v0.2+ typed edges
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// v0.1 compatibility — flat list of node IDs (treated as derives edges)
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// Type-specific graveyard section
    #[serde(default)]
    pub graveyard: Option<GraveyardSection>,
    /// Type-specific brief section (probes)
    #[serde(default)]
    pub brief: Option<BriefSection>,
    /// Type-specific finding section
    #[serde(default)]
    pub finding: Option<FindingSection>,
    /// Compaction metadata (R3: tiered compaction)
    #[serde(default)]
    pub compaction: Option<CompactionMeta>,
    #[serde(default)]
    pub provenance: Option<Provenance>,
    /// v0.4: how far the claim has been examined.
    #[serde(default)]
    pub examination: Option<Examination>,
    /// v0.4: how much rests on the claim.
    #[serde(default)]
    pub commitment: Option<Commitment>,
    /// v0.4: how a fact was produced. Absent means authored; kos writes no
    /// default. No value sets or implies `confidence`, `examination` or
    /// `commitment`.
    #[serde(default)]
    pub source_grade: Option<SourceGrade>,
    /// v0.4: premises this node's argument depends on. A node field and not a
    /// ninth edge type (design section 4, aae-orc-gq1c).
    #[serde(default)]
    pub conditional_on: Vec<NodeRef>,
    /// What this node deliberately leaves out, and why (aae-orc-gq1c). Each
    /// target is kept as an id a tool can look up. A node field and not a ninth
    /// edge type.
    #[serde(default)]
    pub out_of_scope: Vec<NodeRef>,
    /// The day someone last checked the node against its sources, as
    /// `YYYY-MM-DD` (aae-orc-eym4j).
    #[serde(default)]
    pub checked_on: Option<String>,
    /// The nodes this one takes the place of (aae-orc-eym4j).
    #[serde(default)]
    pub replaces: Vec<NodeRef>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Source file path (populated after loading, not in YAML)
    #[serde(skip)]
    pub source_path: PathBuf,
}

impl Node {
    /// Return all edges, unifying depends_on (v0.1) and edges (v0.2+).
    pub fn all_edges(&self) -> Vec<Edge> {
        let mut result = self.edges.clone();
        for dep in &self.depends_on {
            result.push(Edge {
                target: dep.clone(),
                edge_type: EdgeType::Derives,
                signal: None,
                note: None,
            });
        }
        result
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum NodeType {
    Value,
    NonGoal,
    Question,
    Brief,
    Finding,
    Element,
    Graveyard,
    Correspondence,
}

impl std::fmt::Display for NodeType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NodeType::Value => write!(f, "value"),
            NodeType::NonGoal => write!(f, "non-goal"),
            NodeType::Question => write!(f, "question"),
            NodeType::Brief => write!(f, "brief"),
            NodeType::Finding => write!(f, "finding"),
            NodeType::Element => write!(f, "element"),
            NodeType::Graveyard => write!(f, "graveyard"),
            NodeType::Correspondence => write!(f, "correspondence"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Confidence {
    Bedrock,
    Frontier,
    Placeholder,
    Graveyard,
}

impl Confidence {
    /// The directory name this confidence maps to.
    pub fn directory(&self) -> &str {
        match self {
            Confidence::Bedrock => "bedrock",
            Confidence::Frontier => "frontier",
            Confidence::Placeholder => "placeholder",
            Confidence::Graveyard => "graveyard",
        }
    }
}

impl std::fmt::Display for Confidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.directory())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Edge {
    pub target: String,
    #[serde(rename = "type")]
    pub edge_type: EdgeType,
    #[serde(default)]
    pub signal: Option<SignalType>,
    #[serde(default)]
    pub note: Option<String>,
}

/// The legal edge vocabulary, in the order the schema documents it.
/// Used to render actionable errors when an unknown type is rejected.
pub const LEGAL_EDGE_TYPES: [&str; 8] = [
    "derives",
    "implements",
    "contradicts",
    "supersedes",
    "supports",
    "instantiates",
    "partially_resolves",
    "discovered_from",
];

/// Deserialization is INFALLIBLE by design: an unrecognized type becomes
/// `Unknown(raw)` rather than failing the parse.
///
/// The strict enum used to fail the whole-document parse, and every read
/// path (orient, drift, graph, charter, compact, doctor) then skipped the
/// entire NODE over one bad edge, warning only on stderr. marvel ran two
/// months with 14 of 25 nodes invisible; switchboard lost all 7 of its
/// bedrock elements. Dropping a node's content to punish one pointer is
/// the failure `elem-ai-improvisation-past-broken-refs` describes: the
/// reader does not error, it confabulates over the hole.
///
/// Leniency here is paired with strictness at authorship: `kos validate`
/// FAILS on `Unknown`, naming the value and the legal vocabulary. Tolerant
/// reader, strict writer.
///
/// The raw string is preserved verbatim so a later vocabulary migration
/// reads what the author actually wrote instead of a lossy normalization.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
#[non_exhaustive]
pub enum EdgeType {
    Derives,
    Implements,
    Contradicts,
    Supersedes,
    /// Enables or contributes to the target (weaker than implements).
    Supports,
    /// A concrete example of the target principle or pattern.
    Instantiates,
    /// Addresses some aspects of the target question without fully resolving it.
    PartiallyResolves,
    /// Found during work on the target. Provenance link for probe→question lineage.
    DiscoveredFrom,
    /// An edge type outside the schema vocabulary, preserved verbatim.
    /// Never blocking, never propagating. `kos validate` fails on it.
    Unknown(String),
}

impl From<String> for EdgeType {
    fn from(raw: String) -> Self {
        match raw.as_str() {
            "derives" => EdgeType::Derives,
            "implements" => EdgeType::Implements,
            "contradicts" => EdgeType::Contradicts,
            "supersedes" => EdgeType::Supersedes,
            "supports" => EdgeType::Supports,
            "instantiates" => EdgeType::Instantiates,
            "partially_resolves" => EdgeType::PartiallyResolves,
            "discovered_from" => EdgeType::DiscoveredFrom,
            _ => EdgeType::Unknown(raw),
        }
    }
}

impl EdgeType {
    /// Whether this edge type represents a blocking dependency for ready-work
    /// computation. Blocking means: if the target is unresolved, the source
    /// cannot be probed/acted on.
    ///
    /// `Unknown` is never blocking: an edge we cannot interpret must not
    /// silently evict its source node from the ready queue.
    pub fn is_blocking(&self) -> bool {
        matches!(self, EdgeType::Derives | EdgeType::Implements)
    }

    /// The raw string if this edge type is outside the schema vocabulary.
    pub fn unknown_value(&self) -> Option<&str> {
        match self {
            EdgeType::Unknown(raw) => Some(raw.as_str()),
            _ => None,
        }
    }
}

impl std::fmt::Display for EdgeType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EdgeType::Derives => write!(f, "derives"),
            EdgeType::Implements => write!(f, "implements"),
            EdgeType::Contradicts => write!(f, "contradicts"),
            EdgeType::Supersedes => write!(f, "supersedes"),
            EdgeType::Supports => write!(f, "supports"),
            EdgeType::Instantiates => write!(f, "instantiates"),
            EdgeType::PartiallyResolves => write!(f, "partially_resolves"),
            EdgeType::DiscoveredFrom => write!(f, "discovered_from"),
            EdgeType::Unknown(raw) => write!(f, "{raw}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum SignalType {
    Error,
    Evolution,
    Drift,
}

impl std::fmt::Display for SignalType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SignalType::Error => write!(f, "error"),
            SignalType::Evolution => write!(f, "evolution"),
            SignalType::Drift => write!(f, "drift"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct GraveyardSection {
    #[serde(default)]
    pub approach: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub finding: Option<String>,
    #[serde(default)]
    pub ruling: Option<String>,
    #[serde(default)]
    pub reopener: Option<String>,
}

/// Type-specific section for brief (probe) nodes.
#[derive(Debug, Clone, Deserialize)]
pub struct BriefSection {
    #[serde(default)]
    pub hypothesis: Option<String>,
    #[serde(default)]
    pub excluded_scope: Option<String>,
    #[serde(default)]
    pub success_signal: Option<String>,
    #[serde(default)]
    pub timebox: Option<String>,
    #[serde(default)]
    pub predicted_confidence: Option<f64>,
    /// Gate primitives — conditions that must be met before/during the probe.
    #[serde(default)]
    pub gates: Vec<Gate>,
}

/// A gate/await primitive on a probe brief.
#[derive(Debug, Clone, Deserialize)]
pub struct Gate {
    /// Gate type: timer, human, finding, gh_run, gh_pr
    #[serde(rename = "type")]
    pub gate_type: String,
    #[serde(default)]
    pub description: Option<String>,
    /// For timer gates: duration string (e.g., "48h", "7d")
    #[serde(default)]
    pub duration: Option<String>,
    /// For finding gates: the finding or probe ID that must complete
    #[serde(default)]
    pub target: Option<String>,
    /// Whether this gate has been resolved
    #[serde(default)]
    pub resolved: bool,
}

/// Type-specific section for finding nodes.
#[derive(Debug, Clone, Deserialize)]
pub struct FindingSection {
    #[serde(default)]
    pub probe: Option<String>,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub surprise_magnitude: Option<String>,
}

/// Compaction metadata (R3: tiered compaction for aging nodes).
#[derive(Debug, Clone, Deserialize)]
pub struct CompactionMeta {
    /// 0 = uncompacted, 1 = tier-1 (30d summary), 2 = tier-2 (90d ultra)
    #[serde(default)]
    pub level: u8,
    /// When compaction was last applied
    #[serde(default)]
    pub compacted_at: Option<String>,
    /// Original content size before compaction (bytes)
    #[serde(default)]
    pub original_size: Option<u64>,
    /// Path to snapshot of original content
    #[serde(default)]
    pub snapshot: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Provenance {
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub derived_from: Vec<String>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
    /// v0.4: how the claim came to be held.
    #[serde(default)]
    pub kind: Option<ProvenanceKind>,
    /// v0.4: the ADR, finding, convention or question the claim was promoted from.
    #[serde(default)]
    pub promoted_from: Vec<NodeRef>,
    /// v0.4: a condition someone can check that would unmake the claim.
    #[serde(default)]
    pub falsifier: Option<String>,
}

/// A pointer to another node with an optional note: the shape of
/// `promoted_from` and `conditional_on` entries in v0.4.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct NodeRef {
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Declares a v0.4 vocabulary enum. Reading never fails: a value outside the
/// vocabulary becomes `Unknown(raw)` and keeps its text, the way `EdgeType`
/// does (tolerant reader, strict validate; the legality check is aae-orc-blj1w).
/// Writing gives the vocabulary word, or the raw text for `Unknown`.
macro_rules! vocab_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $word:literal),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
        #[serde(from = "String")]
        #[non_exhaustive]
        pub enum $name {
            $($variant,)*
            /// A value outside the vocabulary, kept verbatim.
            Unknown(String),
        }

        impl $name {
            /// The legal vocabulary, in schema order.
            pub const LEGAL: &'static [&'static str] = &[$($word),*];

            /// The word as written in a node file.
            #[must_use]
            pub fn as_str(&self) -> &str {
                match self {
                    $($name::$variant => $word,)*
                    $name::Unknown(raw) => raw,
                }
            }

            /// The raw string if the value is outside the vocabulary.
            #[must_use]
            pub fn unknown_value(&self) -> Option<&str> {
                match self {
                    $name::Unknown(raw) => Some(raw),
                    _ => None,
                }
            }
        }

        impl From<String> for $name {
            fn from(raw: String) -> Self {
                match raw.as_str() {
                    $($word => $name::$variant,)*
                    _ => $name::Unknown(raw),
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

vocab_enum! {
    /// How far a claim has been examined (v0.4 matrix, first axis).
    Examination {
        UnExamined => "un-examined",
        Questioned => "questioned",
        Answered => "answered",
        RuledOut => "ruled-out",
    }
}

vocab_enum! {
    /// How much rests on a claim (v0.4 matrix, second axis).
    Commitment {
        Floating => "floating",
        LoadBearing => "load-bearing",
        Essential => "essential",
        Abandoned => "abandoned",
    }
}

vocab_enum! {
    /// How a claim came to be held (`provenance.kind`).
    ProvenanceKind {
        Deliberated => "deliberated",
        EmergentRatified => "emergent-ratified",
        Inherited => "inherited",
        PreQuestion => "pre-question",
    }
}

vocab_enum! {
    /// How a fact was produced (`source_grade`).
    SourceGrade {
        Authored => "authored",
        Compiler => "compiler",
        Heuristic => "heuristic",
        Inferred => "inferred",
    }
}

// ── Types used by orient (lighter, for findings/charter) ─────

/// A kos finding, deserialized from findings/finding-NNN-*.yaml.
/// Uses String types for fields that orient only displays, not validates.
#[derive(Debug, Deserialize)]
pub struct Finding {
    pub id: String,
    /// Optional — some findings (e.g., in aae-orc) omit this field.
    #[serde(default = "Finding::default_confidence")]
    pub confidence: Confidence,
    #[serde(deserialize_with = "null_as_empty")]
    pub title: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub content: String,
    #[serde(skip)]
    pub source_path: PathBuf,
}

impl Finding {
    fn default_confidence() -> Confidence {
        Confidence::Frontier
    }
}

/// A charter section extracted from markdown.
#[derive(Debug)]
pub struct CharterItem {
    pub id: String,
    pub section: CharterSection,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CharterSection {
    Bedrock,
    Frontier,
    Graveyard,
}

impl std::fmt::Display for CharterSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CharterSection::Bedrock => write!(f, "bedrock"),
            CharterSection::Frontier => write!(f, "frontier"),
            CharterSection::Graveyard => write!(f, "graveyard"),
        }
    }
}

/// An RD brief header, extracted from sprint/rd/*.md.
#[derive(Debug)]
pub struct RdBrief {
    pub slug: String,
    pub question: String,
    pub frontier: Option<String>,
    pub status: Option<String>,
    pub path: PathBuf,
}

// ── Graph manifest and discovery types ──────────────────────

/// The kos.yaml manifest that identifies a knowledge graph.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GraphManifest {
    pub graph_id: String,
    pub scope: GraphScope,
    #[serde(default)]
    pub description: Option<String>,
    pub schema_version: String,
    #[serde(default)]
    pub includes: Vec<GraphInclude>,
    /// Finding-id policy for this graph (opaque-finding-ids design, 2.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub findings: Option<FindingsPolicy>,
    /// The age in days at which validate warns on a node's `checked_on`. Read
    /// as written, so that a value that cannot be used warns and does not make
    /// the whole manifest unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_on_max_age_days: Option<serde_json::Value>,
}

/// The `findings:` block of kos.yaml.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct FindingsPolicy {
    /// The last numbered finding this graph issued before it adopted minted
    /// ids. validate WARNs on a numbered finding above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbered_through: Option<u64>,
}

/// A graph scope — orchestrator (composes subrepo graphs) or repo (standalone).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum GraphScope {
    Orchestrator,
    Repo,
}

impl std::fmt::Display for GraphScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphScope::Orchestrator => write!(f, "orchestrator"),
            GraphScope::Repo => write!(f, "repo"),
        }
    }
}

/// A reference to an included subrepo graph in an orchestrator manifest.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GraphInclude {
    pub path: String,
}

/// A discovered graph source on the filesystem.
#[derive(Debug, Clone)]
pub struct GraphSource {
    /// The graph_id from kos.yaml.
    pub graph_id: String,
    /// Absolute path to the _kos/ directory.
    pub path: PathBuf,
    /// The graph scope.
    pub scope: GraphScope,
    /// The full parsed manifest.
    pub manifest: GraphManifest,
}

/// A string field that may be written as `~`, `null` or left empty. serde_yaml
/// read those as text; serde-saphyr refuses null into `String`, which would
/// drop the whole node, so null reads as empty.
pub(crate) fn null_as_empty<'de, D>(d: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}
