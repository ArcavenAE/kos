//! The `checked_on` and `replaces` node fields and the three warnings
//! `kos validate` gives from them (aae-orc-eym4j). All of them are warnings:
//! none changes the exit status.
//!
//! - A node whose `checked_on` date is older than the graph's maximum age.
//! - A node that rests on a ruled-out or replaced source.
//! - A replaced node that is still live, and a cycle of replacements.

use std::fs;
use std::path::Path;
use std::process::Command;

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A standalone graph; `extra` is appended to its manifest.
fn graph(root: &Path, extra: &str) {
    write(
        &root.join("_kos/kos.yaml"),
        &format!("graph_id: fixture\nscope: repo\nschema_version: '0.4'\n{extra}"),
    );
}

fn node(root: &Path, id: &str, confidence: &str, extra: &str) {
    write(
        &root.join(format!("_kos/nodes/{confidence}/{id}.yaml")),
        &format!(
            "id: {id}\ntype: element\nconfidence: {confidence}\ntitle: t\ncontent: c\n{extra}"
        ),
    );
}

/// `kos validate`, which must pass, as text.
fn validate(root: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kos"))
        .current_dir(root)
        .arg("validate")
        .env_remove("KOS_WORKSPACE")
        .output()
        .expect("run kos");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "a warning never fails: {text}");
    text
}

/// The warnings printed under `id`.
fn warnings(text: &str, id: &str) -> Vec<String> {
    let mut lines = text.lines();
    let head = format!("  WARN  {id}");
    if !lines.any(|l| l == head) {
        return Vec::new();
    }
    lines
        .map_while(|l| l.trim_start().strip_prefix("⚠ "))
        .map(str::to_string)
        .collect()
}

fn today() -> String {
    jiff::tz::Offset::UTC
        .to_datetime(jiff::Timestamp::now())
        .date()
        .to_string()
}

#[test]
fn a_checked_on_date_past_the_maximum_age_warns() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(
        tmp.path(),
        "elem-old",
        "bedrock",
        "checked_on: 2000-01-01\n",
    );
    node(
        tmp.path(),
        "elem-new",
        "bedrock",
        &format!("checked_on: {}\n", today()),
    );
    node(tmp.path(), "elem-none", "bedrock", "");
    let out = validate(tmp.path());
    let old = warnings(&out, "elem-old");
    assert_eq!(old.len(), 1, "{out}");
    assert!(
        old[0].starts_with("checked_on 2000-01-01 is ")
            && old[0].ends_with(" days old (the maximum is 180): check it again"),
        "{old:?}"
    );
    assert!(warnings(&out, "elem-new").is_empty(), "{out}");
    assert!(warnings(&out, "elem-none").is_empty(), "{out}");
}

#[test]
fn the_manifest_sets_the_maximum_age() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "checked_on_max_age_days: 100000\n");
    node(
        tmp.path(),
        "elem-old",
        "bedrock",
        "checked_on: 2000-01-01\n",
    );
    node(tmp.path(), "elem-bad", "bedrock", "checked_on: last week\n");
    let out = validate(tmp.path());
    assert!(warnings(&out, "elem-old").is_empty(), "{out}");
    assert_eq!(
        warnings(&out, "elem-bad"),
        ["checked_on 'last week' is not a date (YYYY-MM-DD)"],
        "{out}"
    );
}

#[test]
fn a_node_that_rests_on_a_ruled_out_source_warns() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(tmp.path(), "grv-gone", "graveyard", "");
    node(
        tmp.path(),
        "elem-a",
        "frontier",
        "edges:\n  - target: grv-gone\n    type: derives\n",
    );
    node(
        tmp.path(),
        "elem-note",
        "frontier",
        "edges:\n  - target: grv-gone\n    type: contradicts\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-a"),
        ["rests on 'grv-gone', which is ruled out"],
        "{out}"
    );
    assert!(warnings(&out, "elem-note").is_empty(), "{out}");
}

#[test]
fn a_node_that_rests_on_a_replaced_source_warns() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(tmp.path(), "elem-old", "frontier", "");
    // The replacement derives from what it replaces, which is no fault.
    node(
        tmp.path(),
        "elem-new",
        "frontier",
        "replaces:\n  - target: elem-old\nedges:\n  - target: elem-old\n    type: derives\n",
    );
    node(
        tmp.path(),
        "elem-user",
        "frontier",
        "conditional_on:\n  - target: elem-old\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-user"),
        ["rests on 'elem-old', which is replaced by 'elem-new'"],
        "{out}"
    );
    assert!(warnings(&out, "elem-new").is_empty(), "{out}");
}

#[test]
fn a_replaced_node_that_is_still_live_warns() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(tmp.path(), "elem-live", "bedrock", "");
    node(tmp.path(), "elem-retired", "graveyard", "");
    node(
        tmp.path(),
        "elem-by-field",
        "bedrock",
        "replaces:\n  - target: elem-live\n  - target: elem-retired\n",
    );
    node(
        tmp.path(),
        "elem-by-edge",
        "bedrock",
        "edges:\n  - target: elem-live\n    type: supersedes\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-live"),
        ["replaced by 'elem-by-edge', 'elem-by-field' but still bedrock"],
        "{out}"
    );
    assert!(warnings(&out, "elem-retired").is_empty(), "{out}");
}

#[test]
fn a_cycle_of_replacements_warns_once_on_its_first_node() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    for (id, target) in [
        ("elem-a", "elem-b"),
        ("elem-b", "elem-c"),
        ("elem-c", "elem-a"),
    ] {
        node(
            tmp.path(),
            id,
            "graveyard",
            &format!("replaces:\n  - target: {target}\n"),
        );
    }
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-a"),
        ["replacement cycle: elem-a replaces elem-b replaces elem-c replaces elem-a"],
        "{out}"
    );
    assert!(warnings(&out, "elem-b").is_empty(), "{out}");
    assert!(warnings(&out, "elem-c").is_empty(), "{out}");
}

#[test]
fn a_replaces_target_that_does_not_resolve_only_warns() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(
        tmp.path(),
        "elem-a",
        "frontier",
        "replaces:\n  - target: fixture::elem-gone\n",
    );
    let out = validate(tmp.path());
    let got = warnings(&out, "elem-a");
    assert!(
        got.len() == 1
            && got[0].starts_with("replaces target 'fixture::elem-gone' does not resolve"),
        "{out}"
    );
}

#[test]
fn a_node_is_not_warned_for_resting_on_what_it_replaced_and_retired() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(tmp.path(), "elem-old", "graveyard", "");
    node(
        tmp.path(),
        "elem-new",
        "frontier",
        "replaces:\n  - target: elem-old\nedges:\n  - target: elem-old\n    type: derives\n",
    );
    let out = validate(tmp.path());
    assert!(warnings(&out, "elem-new").is_empty(), "{out}");
}

#[test]
fn an_own_graph_qualified_target_is_checked_for_a_replaced_node() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(tmp.path(), "elem-live", "bedrock", "");
    node(
        tmp.path(),
        "elem-new",
        "bedrock",
        "replaces:\n  - target: fixture::elem-live\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-live"),
        ["replaced by 'elem-new' but still bedrock"],
        "{out}"
    );
}

#[test]
fn an_own_graph_qualified_target_is_checked_for_a_ruled_out_source() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(tmp.path(), "grv-gone", "graveyard", "");
    node(
        tmp.path(),
        "elem-a",
        "frontier",
        "edges:\n  - target: fixture::grv-gone\n    type: derives\n",
    );
    node(
        tmp.path(),
        "elem-b",
        "frontier",
        "conditional_on:\n  - target: fixture::grv-gone\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-a"),
        ["rests on 'grv-gone', which is ruled out"],
        "{out}"
    );
    assert_eq!(warnings(&out, "elem-b"), [undermined("grv-gone")], "{out}");
}

#[test]
fn an_own_graph_qualified_target_is_checked_for_a_cycle() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    for (id, target) in [("elem-a", "fixture::elem-b"), ("elem-b", "fixture::elem-a")] {
        node(
            tmp.path(),
            id,
            "graveyard",
            &format!("replaces:\n  - target: {target}\n"),
        );
    }
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-a"),
        ["replacement cycle: elem-a replaces elem-b replaces elem-a"],
        "{out}"
    );
}

#[test]
fn a_replaces_target_in_a_sibling_graph_is_said_to_be_unchecked() {
    let tmp = tempfile::tempdir().unwrap();
    write(
        &tmp.path().join("_kos/kos.yaml"),
        "graph_id: fixture\nscope: orchestrator\nschema_version: '0.4'\n\
         includes:\n  - path: other/_kos\n",
    );
    let other = tmp.path().join("other");
    write(
        &other.join("_kos/kos.yaml"),
        "graph_id: other\nscope: repo\nschema_version: '0.4'\n",
    );
    node(&other, "elem-there", "bedrock", "");
    node(
        tmp.path(),
        "elem-here",
        "frontier",
        "replaces:\n  - target: other::elem-there\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-here"),
        [
            "replaces target 'other::elem-there' was not checked for its state: these checks look within one graph"
        ],
        "{out}"
    );
}

#[test]
fn a_maximum_age_that_cannot_be_used_warns_and_names_the_value_used() {
    for value in ["-1", "99999999999999999999999999", "soon"] {
        let tmp = tempfile::tempdir().unwrap();
        graph(tmp.path(), &format!("checked_on_max_age_days: {value}\n"));
        node(
            tmp.path(),
            "elem-old",
            "bedrock",
            "checked_on: 2000-01-01\n",
        );
        let out = validate(tmp.path());
        assert!(
            out.lines().any(
                |l| l.starts_with("  WARN  kos.yaml: checked_on_max_age_days ")
                    && l.ends_with("cannot be used; using 180")
            ),
            "{value}: {out}"
        );
        assert!(
            out.contains("1 nodes: 0 passed, 2 warnings"),
            "the manifest warning is counted: {value}: {out}"
        );
        let old = warnings(&out, "elem-old");
        assert!(
            old.len() == 1 && old[0].contains("(the maximum is 180)"),
            "{value}: {out}"
        );
    }
}

fn undermined(parent: &str) -> String {
    format!(
        "conditional_on parent '{parent}' is undermined (confidence is graveyard): \
         this node's argument depends on it, so review it"
    )
}

#[test]
fn conditional_on_what_it_replaced_by_own_graph_id_still_warns_once() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    node(tmp.path(), "elem-old", "graveyard", "");
    node(
        tmp.path(),
        "elem-new",
        "frontier",
        "replaces:\n  - target: fixture::elem-old\n\
         conditional_on:\n  - target: fixture::elem-old\n",
    );
    // Both spellings of one parent are still one warning.
    node(
        tmp.path(),
        "elem-both",
        "frontier",
        "conditional_on:\n  - target: fixture::elem-old\n  - target: elem-old\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-new"),
        [undermined("elem-old")],
        "{out}"
    );
    let both: Vec<_> = warnings(&out, "elem-both")
        .into_iter()
        .filter(|w| !w.contains("replaced by"))
        .collect();
    assert_eq!(both, [undermined("elem-old")], "{out}");
}

#[test]
fn a_supersedes_edge_to_a_sibling_graph_is_said_to_be_unchecked() {
    let tmp = tempfile::tempdir().unwrap();
    write(
        &tmp.path().join("_kos/kos.yaml"),
        "graph_id: fixture\nscope: orchestrator\nschema_version: '0.4'\n\
         includes:\n  - path: other/_kos\n",
    );
    let other = tmp.path().join("other");
    write(
        &other.join("_kos/kos.yaml"),
        "graph_id: other\nscope: repo\nschema_version: '0.4'\n",
    );
    node(&other, "elem-there", "bedrock", "");
    node(
        tmp.path(),
        "elem-here",
        "frontier",
        "edges:\n  - target: other::elem-there\n    type: supersedes\n",
    );
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-here"),
        [
            "supersedes target 'other::elem-there' was not checked for its state: these checks look within one graph"
        ],
        "{out}"
    );
}

/// Graveyard nodes `n0000` up, each replacing the next; the last replaces
/// `n0000` when `closed`.
fn replacement_run(root: &Path, length: usize, closed: bool) {
    graph(root, "");
    for i in 0..length {
        let next = (i + 1) % length;
        let extra = if next == 0 && !closed {
            String::new()
        } else {
            format!("replaces:\n  - target: n{next:04}\n")
        };
        node(root, &format!("n{i:04}"), "graveyard", &extra);
    }
}

#[test]
fn a_long_chain_of_replacements_has_no_cycle() {
    let tmp = tempfile::tempdir().unwrap();
    replacement_run(tmp.path(), 2000, false);
    let out = validate(tmp.path());
    assert!(!out.contains("replacement cycle"), "{}", &out[..200]);
}

#[test]
fn a_long_cycle_is_reported_once_and_shortened() {
    let tmp = tempfile::tempdir().unwrap();
    replacement_run(tmp.path(), 2000, true);
    let out = validate(tmp.path());
    assert_eq!(out.matches("replacement cycle").count(), 1, "one warning");
    let named: Vec<String> = (0..20).map(|i| format!("n{i:04}")).collect();
    assert_eq!(
        warnings(&out, "n0000"),
        [format!(
            "replacement cycle: {} (and 1980 more)",
            named.join(" replaces ")
        )]
    );
}

/// Where cycles share nodes the pass need not report each: here it closes
/// a-b-a and is done with `elem-b` before `elem-c` leads back to it.
#[test]
fn cycles_that_share_nodes_are_reported_at_least_once() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "");
    for (id, targets) in [
        ("elem-a", &["elem-b", "elem-c"][..]),
        ("elem-b", &["elem-a"][..]),
        ("elem-c", &["elem-b"][..]),
    ] {
        let list: String = targets
            .iter()
            .map(|t| format!("  - target: {t}\n"))
            .collect();
        node(tmp.path(), id, "graveyard", &format!("replaces:\n{list}"));
    }
    let out = validate(tmp.path());
    assert_eq!(
        warnings(&out, "elem-a"),
        ["replacement cycle: elem-a replaces elem-b replaces elem-a"],
        "{out}"
    );
    assert_eq!(out.matches("replacement cycle").count(), 1, "{out}");
}
