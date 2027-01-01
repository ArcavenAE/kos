//! `kos facts refs | impls | dependents` and the symbol matcher under them
//! (aae-orc I-853). Each CLI test builds a store with the library in a temp dir,
//! runs the binary against it, and reads the exit status and both streams.

use std::path::{Path, PathBuf};
use std::process::Command;

use kos::facts::{Fact, FactStore, Position, RepoPositions, Version};
use serde_json::Value;

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

fn kos(args: &[&str]) -> Out {
    let out = Command::new(env!("CARGO_BIN_EXE_kos"))
        .args(args)
        .env_remove("KOS_WORKSPACE")
        .output()
        .unwrap();
    Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

fn v(n: i64) -> Version {
    Version::new(n)
}

fn f(e: &str, a: &str, val: &str) -> Fact {
    Fact::new(e, a, val)
}

fn s(path: &Path) -> String {
    path.to_str().unwrap().to_string()
}

const TRAV: &str = "rust-analyzer cargo kos . facts/FactStore#traverse().";
const STORE: &str = "rust-analyzer cargo kos . facts/FactStore#";
const MARVEL_STORE: &str = "rust-analyzer cargo marvel . store/FactStore#";
const TRAIT: &str = "rust-analyzer cargo kos . facts/Reader#";
const MEM: &str = "rust-analyzer cargo kos . facts/MemReader#";
const DISK: &str = "rust-analyzer cargo kos . facts/DiskReader#";
const UNREFERENCED: &str = "rust-analyzer cargo kos . facts/Unused#";
/// A document path with a tab and a newline in it.
const AWKWARD_DOC: &str = "kos:src/we\tird\nname.rs";

/// One occurrence: the `n`th of `symbol` in `path`, at a 0-based line and
/// column.
fn occ(path: &str, symbol: &str, n: u32, line: u32, col: u32, definition: bool) -> Position {
    Position {
        path: path.to_string(),
        symbol: symbol.to_string(),
        n,
        line,
        col,
        definition,
        enclosing: None,
    }
}

/// One load of `repo` at `at`: its facts and its positions.
#[allow(clippy::too_many_arguments)]
fn load(
    store: &mut FactStore,
    at: i64,
    repo: &str,
    commit: &str,
    retract: &[Fact],
    assert: &[Fact],
    occurrences: &[Position],
) {
    let mut assert = assert.to_vec();
    assert.extend(load_of(repo, at, commit));
    store
        .apply_load(
            v(at),
            retract,
            &assert,
            &RepoPositions {
                repo,
                commit,
                occurrences,
            },
        )
        .unwrap();
}

/// The two provenance facts a read uses, of one load of `repo` at `at`.
fn load_of(repo: &str, at: i64, commit: &str) -> Vec<Fact> {
    let e = format!("load/{repo}@{at}");
    vec![f(&e, "prov/repo", repo), f(&e, "prov/commit", commit)]
}

/// A code graph in two versions. At version 1, three kos documents reference
/// `TRAV`; at version 2 one of them stops and another starts, and `DISK` stops
/// implementing `TRAIT`. A marvel document at the same path `src/a.rs` refers
/// to marvel's own `FactStore`. Each document fact has its occurrence. kos is
/// loaded at 1 (commit `c1`) and again at 2 (`c2`), marvel at 1 (`m1`).
fn code_store(dir: &Path) -> PathBuf {
    let db = dir.join("code.db");
    let mut store = FactStore::open(&db).unwrap();
    let mut enclosed = occ("src/a.rs", TRAV, 1, 9, 4, false);
    enclosed.enclosing = Some(STORE.to_string());
    let tab = AWKWARD_DOC.strip_prefix("kos:").unwrap();
    let stays = vec![
        occ("src/a.rs", TRAV, 0, 1, 3, true),
        enclosed,
        occ(tab, TRAV, 0, 0, 0, false),
        occ("src/a.rs", STORE, 0, 0, 0, true),
        occ("src/a.rs", STORE, 1, 20, 0, false),
        occ("src/z.rs", UNREFERENCED, 0, 0, 0, true),
    ];
    let mut first = stays.clone();
    first.push(occ("src/b.rs", TRAV, 0, 3, 0, false));
    load(
        &mut store,
        1,
        "kos",
        "c1",
        &[],
        &[
            f("kos:src/a.rs", "code/defines", STORE),
            f("kos:src/a.rs", "code/defines", TRAV),
            f("kos:src/a.rs", "code/references", TRAV),
            f("kos:src/a.rs", "code/references", STORE),
            f("kos:src/b.rs", "code/references", TRAV),
            f(AWKWARD_DOC, "code/references", TRAV),
            f("kos:src/r.rs", "code/defines", TRAIT),
            f("kos:src/r.rs", "code/defines", MEM),
            f("kos:src/r.rs", "code/defines", DISK),
            f("kos:src/z.rs", "code/defines", UNREFERENCED),
            f(MEM, "code/implements", TRAIT),
            f(DISK, "code/implements", TRAIT),
            f("kos", "code/depends_on", "cargo serde 1.0"),
            f("kos", "code/depends_on", "cargo thiserror 2.0"),
        ],
        &first,
    );
    load(
        &mut store,
        1,
        "marvel",
        "m1",
        &[],
        &[
            f("marvel:src/a.rs", "code/defines", MARVEL_STORE),
            f("marvel:src/a.rs", "code/references", MARVEL_STORE),
            f("marvel", "code/depends_on", "cargo serde 1.0"),
        ],
        &[
            occ("src/a.rs", MARVEL_STORE, 0, 0, 0, true),
            occ("src/a.rs", MARVEL_STORE, 1, 5, 0, false),
        ],
    );
    let mut second = stays;
    second.push(occ("src/c.rs", TRAV, 0, 6, 0, false));
    load(
        &mut store,
        2,
        "kos",
        "c2",
        &[
            f("kos:src/b.rs", "code/references", TRAV),
            f(DISK, "code/implements", TRAIT),
        ],
        &[f("kos:src/c.rs", "code/references", TRAV)],
        &second,
    );
    db
}

/// The lines of a text answer that are rows: not the count line, not a note.
fn rows(stdout: &str) -> Vec<&str> {
    stdout
        .lines()
        .skip(1)
        .filter(|l| !l.starts_with("note: ") && !l.starts_with("built: "))
        .collect()
}

fn json_lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON: {l:?}: {e}")))
        .collect()
}

// l00v9 15
#[test]
fn text_count_line_is_first_on_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), TRAV]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(
        out.stdout.lines().next(),
        Some(
            format!(
                "symbol {TRAV} at version 2, commit c2: 4 occurrences on 4 lines in 3 files, 1 def"
            )
            .as_str()
        )
    );
    assert_eq!(out.stderr, "", "the count is not repeated on stderr");
}

// 1, and l00v9 17: what the pinned text cases print now
#[test]
fn pinned_refs_cases_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), "FactStore#traverse()."]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(
        rows(&out.stdout),
        vec![
            "kos:src/a.rs:2\tdef\t-".to_string(),
            format!("kos:src/a.rs:10\tref\t{STORE}"),
            "kos:src/c.rs:7\tref\t-".to_string(),
            "kos:src/we\\tird\\nname.rs:1\tref\t-".to_string(),
        ]
    );
}

// 2
#[test]
fn json_keeps_document_key_adds_fields_and_trailer_gains_commit_defs_lines() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&[
        "facts",
        "refs",
        "--db",
        &s(&db),
        "--json",
        "FactStore#traverse().",
    ]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let lines = json_lines(&out.stdout);
    assert_eq!(lines.len(), 5, "four occurrences and a trailer: {lines:?}");
    assert_eq!(
        lines[1],
        serde_json::json!({
            "document": "kos:src/a.rs",
            "line": 10,
            "col": 5,
            "role": "ref",
            "enclosing": STORE,
            "source": null,
        })
    );
    assert_eq!(lines[0]["document"], "kos:src/a.rs");
    assert_eq!(lines[0]["role"], "def");
    assert_eq!(lines[3]["document"], AWKWARD_DOC);
    assert_eq!(lines[4]["query"], "FactStore#traverse().");
    assert_eq!(lines[4]["symbol"], TRAV);
    assert_eq!(lines[4]["at"], 2);
    assert_eq!(lines[4]["count"], 4);
    assert_eq!(lines[4]["truncated"], false);
    assert_eq!(lines[4]["commit"], "c2");
    assert_eq!(lines[4]["defs"], 1);
    assert_eq!(lines[4]["lines"], 4);
}

// 3
#[test]
fn impls_returns_the_implementers_of_the_symbol() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "impls", "--db", &s(&db), "--at", "1", "Reader#"]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(out.stdout, format!("{DISK}\n{MEM}\n"));
}

// 4
#[test]
fn dependents_returns_the_repos_that_depend_on_the_package() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "dependents", "--db", &s(&db), "cargo serde 1.0"]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(out.stdout, "kos\nmarvel\n");
    let json = kos(&[
        "facts",
        "dependents",
        "--db",
        &s(&db),
        "--json",
        "cargo serde 1.0",
    ]);
    let lines = json_lines(&json.stdout);
    assert_eq!(lines[0]["repo"], "kos");
    assert_eq!(lines[1]["repo"], "marvel");
}

// 5
#[test]
fn as_of_reads_the_facts_of_that_version() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let at1 = kos(&["facts", "refs", "--db", &s(&db), "--at", "1", TRAV]);
    let at2 = kos(&["facts", "refs", "--db", &s(&db), "--at", "2", TRAV]);
    assert_eq!(at1.code, 0, "stderr: {}", at1.stderr);
    assert_eq!(at2.code, 0, "stderr: {}", at2.stderr);
    assert!(at1.stdout.contains("kos:src/b.rs") && !at1.stdout.contains("kos:src/c.rs"));
    assert!(at2.stdout.contains("kos:src/c.rs") && !at2.stdout.contains("kos:src/b.rs"));
    let impls2 = kos(&["facts", "impls", "--db", &s(&db), "--at", "2", TRAIT]);
    assert_eq!(impls2.stdout, format!("{MEM}\n"));
}

// 6
#[test]
fn without_at_the_verb_reads_the_latest_version() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), "--json", TRAV]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let lines = json_lines(&out.stdout);
    assert_eq!(lines.last().unwrap()["at"], 2);
    assert_eq!(lines.len(), 5, "four occurrences and a trailer: {lines:?}");
    assert_eq!(lines[2]["document"], "kos:src/c.rs");
    assert_eq!(lines.last().unwrap()["commit"], "c2");
}

// 7: the '/' boundary
#[test]
fn a_descriptor_suffix_resolves_to_the_one_symbol_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let store = FactStore::open(&db).unwrap();
    let got = store
        .symbols_matching(
            v(2),
            &["code/defines", "code/references", "code/implements"],
            "FactStore#traverse().",
        )
        .unwrap();
    assert_eq!(got, vec![TRAV.to_string()]);
}

// 8
#[test]
fn the_full_symbol_resolves_to_itself() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let store = FactStore::open(&db).unwrap();
    let got = store
        .symbols_matching(v(2), &["code/defines", "code/references"], STORE)
        .unwrap();
    assert_eq!(got, vec![STORE.to_string()]);
}

// 9: the space boundary, and no match in mid-word
#[test]
fn a_suffix_that_does_not_start_at_a_boundary_matches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let store = FactStore::open(&db).unwrap();
    let attrs = ["code/defines", "code/references", "code/implements"];
    let got = store
        .symbols_matching(v(2), &attrs, "actStore#traverse().")
        .unwrap();
    assert_eq!(got, Vec::<String>::new(), "mid-word text is not a match");
    let at_space = store
        .symbols_matching(v(2), &attrs, "kos . facts/FactStore#traverse().")
        .unwrap();
    assert_eq!(at_space, vec![TRAV.to_string()], "a space is a boundary");
}

// 10
#[test]
fn an_ambiguous_query_lists_the_candidates_and_prints_nothing_on_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), "FactStore#"]);
    assert_eq!(out.code, 1);
    assert_eq!(out.stdout, "");
    assert!(out.stderr.contains("matches 2 symbols"), "{:?}", out.stderr);
    assert!(out.stderr.contains(STORE) && out.stderr.contains(MARVEL_STORE));
    assert!(out.stderr.contains("hint:"), "{:?}", out.stderr);
}

// 11
#[test]
fn an_unknown_symbol_is_refused_with_a_hint() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), "NoSuchThing#"]);
    assert_eq!(out.code, 1);
    assert_eq!(out.stdout, "");
    assert!(
        out.stderr
            .contains("no symbol matches \"NoSuchThing#\" at version 2"),
        "{:?}",
        out.stderr
    );
    assert!(out.stderr.contains("hint:"), "{:?}", out.stderr);
}

// 12
#[test]
fn a_missing_store_is_refused_and_none_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("absent.db");
    for verb in ["refs", "impls", "dependents"] {
        let out = kos(&["facts", verb, "--db", &s(&db), "anything"]);
        assert_eq!(out.code, 1, "{verb}: stderr {}", out.stderr);
        assert!(
            out.stderr.contains("no fact store at"),
            "{verb}: {:?}",
            out.stderr
        );
        assert_eq!(out.stdout, "", "{verb} printed on stdout");
        assert!(!db.exists(), "{verb} created a store");
    }
}

// 13
#[test]
fn an_as_of_before_the_first_version_says_the_store_holds_no_facts_then() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), "--at", "0", TRAV]);
    assert_eq!(out.code, 1);
    assert_eq!(out.stdout, "");
    assert!(
        out.stderr
            .contains("holds no facts at version 0 (versions 1 to 2)"),
        "{:?}",
        out.stderr
    );
}

// 14
#[test]
fn a_symbol_nobody_references_is_an_empty_answer_and_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), "--json", "Unused#"]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let lines = json_lines(&out.stdout);
    assert_eq!(lines.len(), 2, "the definition and the trailer: {lines:?}");
    assert_eq!(lines[0]["role"], "def");
    assert_eq!(lines[1]["symbol"], UNREFERENCED);
    assert_eq!(lines[1]["count"], 1);
}

// 15
#[test]
fn limit_truncates_and_says_so_in_both_forms() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let text = kos(&["facts", "refs", "--db", &s(&db), "--limit", "2", TRAV]);
    assert_eq!(text.code, 0, "stderr: {}", text.stderr);
    assert_eq!(
        rows(&text.stdout),
        vec![
            "kos:src/a.rs:2\tdef\t-".to_string(),
            format!("kos:src/a.rs:10\tref\t{STORE}"),
        ]
    );
    let head = text.stdout.lines().next().unwrap_or_default();
    assert!(
        head.contains("4 occurrences") && head.ends_with(", showing 2"),
        "{head:?}"
    );
    let json = kos(&[
        "facts",
        "refs",
        "--db",
        &s(&db),
        "--limit",
        "2",
        "--json",
        TRAV,
    ]);
    let lines = json_lines(&json.stdout);
    assert_eq!(lines.len(), 3, "two rows and a trailer: {lines:?}");
    assert_eq!(lines[2]["truncated"], true);
    assert_eq!(lines[2]["count"], 4);
}

// 16
#[test]
fn text_escapes_a_tab_and_a_newline_and_json_keeps_them_exact() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let text = kos(&["facts", "refs", "--db", &s(&db), TRAV]);
    assert!(
        text.stdout
            .contains("kos:src/we\\tird\\nname.rs:1\tref\t-\n"),
        "{:?}",
        text.stdout
    );
    assert!(
        rows(&text.stdout)
            .iter()
            .all(|l| l.matches('\t').count() == 2),
        "a tab in a field does not add a column: {:?}",
        text.stdout
    );
    let json = kos(&["facts", "refs", "--db", &s(&db), "--json", TRAV]);
    assert_eq!(json_lines(&json.stdout)[3]["document"], AWKWARD_DOC);
}

// 17
#[test]
fn one_repos_document_is_not_mixed_with_another_repos_at_the_same_path() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    // kos:src/a.rs and marvel:src/a.rs are one path in two repos, and each
    // references its own repo's FactStore.
    let marvel = kos(&["facts", "refs", "--db", &s(&db), "store/FactStore#"]);
    assert_eq!(marvel.code, 0, "stderr: {}", marvel.stderr);
    assert_eq!(
        rows(&marvel.stdout),
        vec!["marvel:src/a.rs:1\tdef\t-", "marvel:src/a.rs:6\tref\t-"]
    );
    let own = kos(&["facts", "refs", "--db", &s(&db), "facts/FactStore#"]);
    assert_eq!(own.code, 0, "stderr: {}", own.stderr);
    assert_eq!(
        rows(&own.stdout),
        vec!["kos:src/a.rs:1\tdef\t-", "kos:src/a.rs:21\tref\t-"]
    );
}

// 18: a literal backslash-t is not a tab
#[test]
fn text_escapes_a_backslash_so_a_literal_backslash_t_differs_from_a_tab() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("esc.db");
    let mut store = FactStore::open(&db).unwrap();
    load(
        &mut store,
        1,
        "kos",
        "c1",
        &[],
        &[
            f("kos:src/tab\there.rs", "code/references", TRAV),
            f("kos:src/lit\\there.rs", "code/references", TRAV),
        ],
        &[
            occ("src/tab\there.rs", TRAV, 0, 0, 0, false),
            occ("src/lit\\there.rs", TRAV, 0, 0, 0, false),
        ],
    );
    drop(store);
    let text = kos(&["facts", "refs", "--db", &s(&db), TRAV]);
    assert_eq!(text.code, 0, "stderr: {}", text.stderr);
    assert_eq!(
        rows(&text.stdout),
        vec![
            "kos:src/lit\\\\there.rs:1\tref\t-",
            "kos:src/tab\\there.rs:1\tref\t-"
        ],
        "a backslash is written \\\\ and a tab \\t, so the two are told apart"
    );
    let json = kos(&["facts", "refs", "--db", &s(&db), "--json", TRAV]);
    let lines = json_lines(&json.stdout);
    assert_eq!(lines[0]["document"], "kos:src/lit\\there.rs");
    assert_eq!(lines[1]["document"], "kos:src/tab\there.rs");
}

// 19: an unknown package, as an unknown symbol
#[test]
fn dependents_of_an_unknown_package_is_refused_with_a_hint() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "dependents", "--db", &s(&db), "cargo nosuch 9.9"]);
    assert_eq!(out.code, 1);
    assert_eq!(out.stdout, "");
    assert!(
        out.stderr
            .contains("no package matches \"cargo nosuch 9.9\" at version 2"),
        "{:?}",
        out.stderr
    );
    assert!(out.stderr.contains("hint:"), "{:?}", out.stderr);
}

/// A store of `n` symbols that each end `Dup#` after a different directory,
/// every one defined by one document.
fn dup_store(dir: &Path, n: usize) -> PathBuf {
    let db = dir.join("dup.db");
    let mut store = FactStore::open(&db).unwrap();
    let facts: Vec<Fact> = (0..n)
        .map(|i| {
            f(
                "kos:src/d.rs",
                "code/defines",
                &format!("rust-analyzer cargo kos . m{i:02}/Dup#"),
            )
        })
        .collect();
    store.assert_facts(v(1), &facts).unwrap();
    db
}

// 20: the candidate list is capped at ten
#[test]
fn an_ambiguous_query_lists_at_most_ten_candidates_and_counts_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let db = dup_store(dir.path(), 11);
    let out = kos(&["facts", "refs", "--db", &s(&db), "Dup#"]);
    assert_eq!(out.code, 1);
    assert_eq!(out.stdout, "");
    assert!(
        out.stderr.contains("matches 11 symbols"),
        "{:?}",
        out.stderr
    );
    let listed = out
        .stderr
        .lines()
        .filter(|l| l.contains("rust-analyzer cargo kos . m"))
        .count();
    assert_eq!(listed, 10, "{:?}", out.stderr);
    assert!(out.stderr.contains("and 1 more"), "{:?}", out.stderr);
}

// 21: the default --limit is 200
#[test]
fn without_limit_the_verb_shows_200_results_and_says_how_many_there_are() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("many.db");
    let mut store = FactStore::open(&db).unwrap();
    let paths: Vec<String> = (0..201).map(|i| format!("src/f{i:03}.rs")).collect();
    let facts: Vec<Fact> = paths
        .iter()
        .map(|p| f(&format!("kos:{p}"), "code/references", TRAV))
        .collect();
    let occurrences: Vec<Position> = paths.iter().map(|p| occ(p, TRAV, 0, 0, 0, false)).collect();
    load(&mut store, 1, "kos", "c1", &[], &facts, &occurrences);
    drop(store);
    let out = kos(&["facts", "refs", "--db", &s(&db), TRAV]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(rows(&out.stdout).len(), 200);
    let head = out.stdout.lines().next().unwrap_or_default();
    assert!(
        head.contains("201 occurrences") && head.ends_with(", showing 200"),
        "{head:?}"
    );
    let all = kos(&["facts", "refs", "--db", &s(&db), "--limit", "0", TRAV]);
    assert_eq!(all.code, 0, "stderr: {}", all.stderr);
    assert_eq!(rows(&all.stdout).len(), 201, "--limit 0 is no cap");
}

// 22: no references, text form
#[test]
fn a_symbol_nobody_references_prints_its_definition_row_in_text() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let out = kos(&["facts", "refs", "--db", &s(&db), "Unused#"]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(rows(&out.stdout), vec!["kos:src/z.rs:1\tdef\t-"]);
    assert_eq!(
        out.stdout.lines().next(),
        Some(
            format!(
                "symbol {UNREFERENCED} at version 2, commit c2: 1 occurrence on 1 line in 1 file, 1 def"
            )
            .as_str()
        )
    );
}

// 23: a whole name wins over the longer names it ends
#[test]
fn a_query_that_is_a_whole_name_resolves_to_it_though_a_longer_name_ends_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("exact.db");
    let short = "cargo kos . facts/Twin#";
    let long = "rust-analyzer cargo kos . facts/Twin#";
    let mut store = FactStore::open(&db).unwrap();
    load(
        &mut store,
        1,
        "kos",
        "c1",
        &[],
        &[
            f("kos:src/short.rs", "code/references", short),
            f("kos:src/long.rs", "code/references", long),
        ],
        &[
            occ("src/short.rs", short, 0, 0, 0, false),
            occ("src/long.rs", long, 0, 0, 0, false),
        ],
    );
    drop(store);
    // `short` is a suffix of `long` at a space, so both end the query.
    let out = kos(&["facts", "refs", "--db", &s(&db), "--json", short]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let lines = json_lines(&out.stdout);
    assert_eq!(lines.len(), 2, "one row and a trailer: {lines:?}");
    assert_eq!(lines[0]["document"], "kos:src/short.rs");
    assert_eq!(lines[1]["symbol"], short);
    // A tail that is no stored name stays ambiguous.
    let tail = kos(&["facts", "refs", "--db", &s(&db), "facts/Twin#"]);
    assert_eq!(tail.code, 1);
    assert_eq!(tail.stdout, "");
    assert!(
        tail.stderr.contains("matches 2 symbols"),
        "{:?}",
        tail.stderr
    );
}

// 24 (not in the l00v9 list): a store loaded before positions says so instead
// of answering nothing
#[test]
fn documents_without_positions_are_counted_in_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("old.db");
    let mut store = FactStore::open(&db).unwrap();
    store
        .assert_facts(
            v(1),
            &[
                f("kos:src/a.rs", "code/defines", TRAV),
                f("kos:src/b.rs", "code/references", TRAV),
            ],
        )
        .unwrap();
    drop(store);
    let out = kos(&["facts", "refs", "--db", &s(&db), "--json", TRAV]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let lines = json_lines(&out.stdout);
    assert_eq!(lines.len(), 3, "two documents and a trailer: {lines:?}");
    assert_eq!(lines[0]["document"], "kos:src/a.rs");
    assert_eq!(lines[0]["line"], Value::Null);
    assert_eq!(lines[2]["without_positions"], 2);
    let notes = lines[2]["notes"].to_string();
    assert!(
        notes.contains("2 documents have no recorded positions"),
        "{notes}"
    );
    let text = kos(&["facts", "refs", "--db", &s(&db), TRAV]);
    assert_eq!(
        rows(&text.stdout),
        vec![
            "kos:src/a.rs\tdef\twithout positions",
            "kos:src/b.rs\tref\twithout positions",
        ]
    );
    let head = text.stdout.lines().next().unwrap_or_default();
    assert!(
        head.ends_with(", 2 documents without positions"),
        "a zero is never read alone: {head:?}"
    );
}

// 26, fallback 01M8NDS3XA: a guard on the rule below, not a red test
#[test]
fn positions_of_a_repo_not_loaded_since_answer_at_that_version() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    // marvel was last loaded at 1; kos, loaded again at 2, does not name this.
    let out = kos(&[
        "facts",
        "refs",
        "--db",
        &s(&db),
        "--at",
        "1",
        "store/FactStore#",
    ]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(
        rows(&out.stdout),
        vec!["marvel:src/a.rs:1\tdef\t-", "marvel:src/a.rs:6\tref\t-"]
    );
    assert!(
        out.stdout.lines().next().unwrap().contains("commit m1"),
        "{:?}",
        out.stdout
    );
}

// 28, fallback 01M8NDS3XA
#[test]
fn positions_older_than_the_latest_load_are_not_printed() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("mixed.db");
    let mut store = FactStore::open(&db).unwrap();
    load(
        &mut store,
        1,
        "kos",
        "c1",
        &[],
        &[f("kos:src/a.rs", "code/references", TRAV)],
        &[occ("src/a.rs", TRAV, 0, 3, 0, false)],
    );
    let before = kos(&["facts", "refs", "--db", &s(&db), TRAV]);
    assert_eq!(rows(&before.stdout), vec!["kos:src/a.rs:4\tref\t-"]);
    // A load that records no positions, as an earlier kos makes it.
    store.apply(v(2), &[], &load_of("kos", 2, "c2")).unwrap();
    drop(store);
    let out = kos(&["facts", "refs", "--db", &s(&db), TRAV]);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(
        rows(&out.stdout),
        vec!["kos:src/a.rs\tref\twithout positions"],
        "{:?}",
        out.stdout
    );
    let head = out.stdout.lines().next().unwrap_or_default();
    assert!(head.ends_with(", 1 document without positions"), "{head:?}");
    assert!(
        out.stdout
            .lines()
            .any(|l| l.starts_with("note: ") && l.contains("kos") && l.contains("version 1")),
        "{:?}",
        out.stdout
    );
}

// 29, fallback 01M8NDS3XA
#[test]
fn export_and_diff_say_that_positions_are_not_carried() {
    let dir = tempfile::tempdir().unwrap();
    let db = code_store(dir.path());
    let export = kos(&["facts", "export", "--db", &s(&db)]);
    assert_eq!(export.code, 0, "stderr: {}", export.stderr);
    assert!(
        export.stderr.contains("positions are not exported"),
        "{:?}",
        export.stderr
    );
    assert!(
        !export.stdout.contains("positions are not"),
        "the export itself is unchanged"
    );
    let diff = kos(&["facts", "diff", "--db", &s(&db), "--from", "1", "--to", "2"]);
    assert_eq!(diff.code, 0, "stderr: {}", diff.stderr);
    assert!(
        diff.stderr.contains("positions are not compared"),
        "{:?}",
        diff.stderr
    );
    // A store with no positions says nothing.
    let other = tempfile::tempdir().unwrap();
    let plain = dup_store(other.path(), 1);
    let quiet = kos(&["facts", "export", "--db", &s(&plain)]);
    assert_eq!(quiet.stderr, "");
}

// 30, fallback 01M8NDS3XA
#[test]
fn a_load_whose_commit_differs_from_its_provenance_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = FactStore::open(&dir.path().join("two.db")).unwrap();
    let got = store.apply_load(
        v(1),
        &[],
        &load_of("kos", 1, "c1"),
        &RepoPositions {
            repo: "kos",
            commit: "other",
            occurrences: &[occ("src/a.rs", TRAV, 0, 0, 0, false)],
        },
    );
    assert!(got.is_err(), "two commits for one load: {got:?}");
    assert_eq!(store.latest_version().unwrap(), None, "nothing was written");
}

// 31, fallback 01M8NDS3XA
#[test]
fn a_load_with_no_occurrences_removes_the_repos_positions() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = FactStore::open(&dir.path().join("none.db")).unwrap();
    load(
        &mut store,
        1,
        "kos",
        "c1",
        &[],
        &[],
        &[occ("src/a.rs", TRAV, 0, 0, 0, false)],
    );
    let (_, positions) = store
        .apply_load(
            v(2),
            &[],
            &load_of("kos", 2, "c2"),
            &RepoPositions {
                repo: "kos",
                commit: "c2",
                occurrences: &[],
            },
        )
        .unwrap();
    assert_eq!((positions.written, positions.removed), (0, 1));
}
