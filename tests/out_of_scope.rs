//! The ratified `out_of_scope` node field (aae-orc-gq1c): a list of
//! `{target, note}` naming what a node deliberately leaves out. It is a field
//! and not a ninth edge type.
//!
//! - `kos validate` warns on a target that does not resolve and never fails.
//! - `kos orient` shows the exclusions, in text and in JSON.
//! - `kos doctor` lists the exclusions and warns on a target it cannot find.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn kos(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kos"))
        .current_dir(dir)
        .args(args)
        .env_remove("KOS_WORKSPACE")
        .output()
        .expect("run kos")
}

fn all(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A standalone graph with one question and one element that leaves it out.
fn graph(root: &Path, excluded: &str) {
    write(
        &root.join("_kos/kos.yaml"),
        "graph_id: fixture\nscope: repo\nschema_version: '0.4'\n",
    );
    node(root, "question-next", "question", "frontier", "");
    node(
        root,
        "elem-mvp",
        "element",
        "bedrock",
        &format!("out_of_scope:\n  - target: {excluded}\n    note: The next scope is open.\n"),
    );
}

fn node(root: &Path, id: &str, node_type: &str, confidence: &str, extra: &str) {
    write(
        &root.join(format!("_kos/nodes/{confidence}/{id}.yaml")),
        &format!(
            "id: {id}\ntype: {node_type}\nconfidence: {confidence}\ntitle: t\ncontent: c\n{extra}"
        ),
    );
}

#[test]
fn validate_warns_on_an_unresolved_target_and_passes() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "question-gone");
    let out = kos(tmp.path(), &["validate"]);
    assert!(out.status.success(), "a warning never fails: {}", all(&out));
    assert!(
        all(&out).contains("out_of_scope target 'question-gone' not found"),
        "validate names the unresolved target: {}",
        all(&out)
    );

    // The same graph with a target that resolves says nothing about it.
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "question-next");
    let out = kos(tmp.path(), &["validate"]);
    assert!(out.status.success(), "{}", all(&out));
    assert!(
        !all(&out).contains("out_of_scope"),
        "nothing to report: {}",
        all(&out)
    );
}

#[test]
fn validate_only_warns_on_an_unresolved_graph_qualified_target() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "fixture::question-gone");
    let out = kos(tmp.path(), &["validate"]);
    assert!(out.status.success(), "never a failure: {}", all(&out));
    assert!(
        all(&out).contains("out_of_scope target 'fixture::question-gone' does not resolve"),
        "validate says why: {}",
        all(&out)
    );
}

#[test]
fn orient_shows_the_exclusion_in_text() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "question-next");
    let out = kos(tmp.path(), &["orient", "fixture"]);
    assert!(
        all(&out).contains("out of scope: question-next (The next scope is open.)"),
        "orient prints the exclusion under its node: {}",
        all(&out)
    );
}

#[test]
fn orient_carries_the_exclusion_in_json_only_where_declared() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "question-next");
    let out = kos(tmp.path(), &["orient", "fixture", "--json"]);
    let lines: Vec<serde_json::Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("json line"))
        .collect();
    let find = |id: &str| {
        lines
            .iter()
            .find(|v| v["id"] == id)
            .unwrap_or_else(|| panic!("no record for {id}: {lines:?}"))
    };
    assert_eq!(
        find("elem-mvp")["out_of_scope"],
        serde_json::json!([{"target": "question-next", "note": "The next scope is open."}]),
        "the record carries the exclusion"
    );
    assert!(
        find("question-next").get("out_of_scope").is_none(),
        "a node without the field keeps its old record"
    );
}

#[test]
fn doctor_lists_the_exclusion_and_warns_on_a_missing_target() {
    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "question-next");
    let out = all(&kos(tmp.path(), &["doctor"]));
    assert!(
        out.contains("node elem-mvp: out of scope: question-next"),
        "doctor lists the exclusion: {out}"
    );

    let tmp = tempfile::tempdir().unwrap();
    graph(tmp.path(), "question-gone");
    let out = all(&kos(tmp.path(), &["doctor"]));
    assert!(
        out.contains("node elem-mvp: out_of_scope target 'question-gone' not found in graph"),
        "doctor warns on the missing target: {out}"
    );
}
