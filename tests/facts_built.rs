//! Every read verb states the commit its graph was built at and whether the
//! checkout has moved past it (aae-orc-hypo3; design
//! `docs/design/code-graph-store-and-staleness.md` section 4). Each test builds
//! a store with the library in a temp dir and a git checkout beside it, then
//! runs the binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kos::facts::{Fact, FactStore, Position, RepoPositions, Version};
use serde_json::{Value, json};

const F: &str = "rust-analyzer cargo kos . m/F().";
const G: &str = "rust-analyzer cargo kos . m/G().";
const T: &str = "rust-analyzer cargo kos . m/T#";
const IMPL: &str = "rust-analyzer cargo kos . m/Impl#";

/// Each read verb and the query it is run with.
const VERBS: [(&str, &str); 6] = [
    ("refs", "m/F()."),
    ("callers", "m/F()."),
    ("callees", "m/G()."),
    ("impact", "m/F()."),
    ("impls", "m/T#"),
    ("dependents", "serde 1.0"),
];

struct Out {
    stdout: String,
    stderr: String,
}

/// Run kos in `cwd` and require success.
fn kos(cwd: &Path, args: &[&str]) -> Out {
    let out = Command::new(env!("CARGO_BIN_EXE_kos"))
        .current_dir(cwd)
        .args(args)
        .env_remove("KOS_WORKSPACE")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    let out_ = Out {
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    };
    assert!(out.status.success(), "{args:?}: {}", out_.stderr);
    out_
}

/// Run git in a fixture with no user or system configuration, so the fixture
/// commits are never signed and never read the real identity.
fn git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(cwd)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn commit(root: &Path) -> String {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "fixture"]);
    git(root, &["rev-parse", "HEAD"])
}

/// A checkout with `src/a.rs` and `src/b.rs`, and its `HEAD`.
fn checkout(dir: &Path) -> (PathBuf, String) {
    let root = dir.join("checkout");
    write(&root.join("src/a.rs"), "fn f() {}\n");
    write(&root.join("src/b.rs"), "fn g() { f() }\n");
    git(&root, &["init", "-q"]);
    let head = commit(&root);
    (root, head)
}

fn occ(path: &str, symbol: &str, n: u32, definition: bool, enclosing: Option<&str>) -> Position {
    Position {
        path: path.to_string(),
        symbol: symbol.to_string(),
        n,
        line: 0,
        col: 0,
        definition,
        enclosing: enclosing.map(str::to_string),
    }
}

/// Load the graph of `kos` at `at` as built from `commit` at the checkout's
/// root: `F` defined in `src/a.rs`, `G` in `src/b.rs` calling it, one
/// implementer and one package.
fn load(db: &Path, at: i64, commit: &str) {
    load_below(db, at, commit, Some("."));
}

/// [`load`] of an index made in `dir` of the checkout (`.` for its root, a
/// path ending `/` below it, `None` for a store that does not say).
fn load_below(db: &Path, at: i64, commit: &str, dir: Option<&str>) {
    let mut store = FactStore::open(db).unwrap();
    let load = format!("load/kos@{at}");
    let facts = [
        Fact::new("kos:src/a.rs", "code/defines", F),
        Fact::new("kos:src/b.rs", "code/defines", G),
        Fact::new("kos:src/b.rs", "code/references", F),
        Fact::new(IMPL, "code/implements", T),
        Fact::new("kos", "code/depends_on", "cargo serde 1.0"),
        Fact::new(&load, "prov/repo", "kos"),
        Fact::new(&load, "prov/commit", commit),
    ];
    let mut facts = facts.to_vec();
    if let Some(dir) = dir {
        facts.push(Fact::new(format!("{load}/dir"), "prov/dir", dir));
    }
    store
        .apply_load(
            Version::new(at),
            &[],
            &facts,
            &RepoPositions {
                repo: "kos",
                commit,
                occurrences: &[
                    occ("src/a.rs", F, 0, true, None),
                    occ("src/b.rs", G, 0, true, None),
                    occ("src/b.rs", F, 1, false, Some(G)),
                ],
            },
        )
        .unwrap();
}

/// A checkout and a store loaded once at its `HEAD`.
fn world() -> (tempfile::TempDir, PathBuf, PathBuf, String) {
    let dir = tempfile::tempdir().unwrap();
    let (root, head) = checkout(dir.path());
    let db = dir.path().join("code.db");
    load(&db, 1, &head);
    (dir, db, root, head)
}

fn args<'a>(verb: &'a str, query: &'a str, db: &'a Path, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["facts", verb, query, "--db", db.to_str().unwrap()];
    args.extend_from_slice(extra);
    args
}

/// The JSON rows and the trailer of one answer.
fn ask(cwd: &Path, db: &Path, verb: &str, query: &str, extra: &[&str]) -> (Vec<Value>, Value) {
    let mut all = args(verb, query, db, extra);
    all.push("--json");
    let out = kos(cwd, &all);
    let mut rows: Vec<Value> = out
        .stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let trailer = rows.pop().expect("a trailer");
    (rows, trailer)
}

/// The `built` object of a `refs` answer, its words checked.
fn built(cwd: &Path, db: &Path, extra: &[&str]) -> Value {
    let (_, trailer) = ask(cwd, db, "refs", "m/F().", extra);
    let built = trailer["built"].clone();
    let tree = built["tree"].as_str().unwrap_or("absent");
    assert!(
        ["current", "moved", "dirty", "unchecked"].contains(&tree),
        "a word from the closed set: {trailer}"
    );
    built
}

/// The text line that states what the answer was built at.
fn built_line(cwd: &Path, db: &Path, verb: &str, query: &str) -> String {
    let out = kos(cwd, &args(verb, query, db, &[]));
    let stream = if matches!(verb, "impls" | "dependents") {
        &out.stderr
    } else {
        &out.stdout
    };
    stream
        .lines()
        .nth(1)
        .unwrap_or_else(|| panic!("{verb}: no second line: {stream}"))
        .to_string()
}

#[test]
fn every_answer_states_the_commit_its_store_was_built_at() {
    let (_dir, db, root, head) = world();
    for (verb, query) in VERBS {
        let (_, trailer) = ask(&root, &db, verb, query, &[]);
        assert_eq!(
            trailer["built"],
            json!({
                "repo": "kos", "commit": head, "head": head, "tree": "current",
                "changed": [], "changed_count": 0, "untracked_count": 0
            }),
            "{verb}"
        );
        assert_eq!(
            built_line(&root, &db, verb, query),
            format!("built: commit {head}; tree current"),
            "{verb}"
        );
    }
}

#[test]
fn an_at_between_two_loads_states_the_earlier_loads_commit() {
    let (_dir, db, root, first) = world();
    let second = commit(&root);
    load(&db, 3, &second);
    let built = built(&root, &db, &["--at", "2"]);
    assert_eq!(built["commit"], first.as_str());
    assert_eq!(built["tree"], "moved");
}

#[test]
fn an_answer_says_the_tree_moved_past_its_store() {
    let (_dir, db, root, head) = world();
    write(&root.join("src/a.rs"), "fn f() { }\n");
    write(&root.join("src/new.rs"), "\n");
    let dirty = built(&root, &db, &[]);
    assert_eq!(dirty["tree"], "dirty");
    assert_eq!(dirty["changed"], json!(["src/a.rs"]));
    assert_eq!(dirty["untracked_count"], 1);

    let next = commit(&root);
    let moved = built(&root, &db, &[]);
    assert_eq!(moved["tree"], "moved");
    assert_eq!(moved["commit"], head.as_str());
    assert_eq!(moved["head"], next.as_str());
    assert_eq!(moved["changed"], json!(["src/a.rs", "src/new.rs"]));
    assert_eq!(
        built_line(&root, &db, "refs", "m/F()."),
        format!(
            "built: commit {head}; tree moved, HEAD {next}; 2 files changed: src/a.rs, src/new.rs"
        )
    );
}

#[test]
fn a_row_whose_file_changed_since_the_store_commit_is_marked_stale() {
    let (_dir, db, root, _) = world();
    write(&root.join("src/b.rs"), "fn g() {}\n");
    let (rows, _) = ask(&root, &db, "refs", "m/F().", &[]);
    let stale: Vec<_> = rows
        .iter()
        .map(|r| (r["document"].as_str().unwrap(), r["stale"] == true))
        .collect();
    assert_eq!(stale, [("kos:src/a.rs", false), ("kos:src/b.rs", true)]);

    let (rows, _) = ask(&root, &db, "callers", "m/F().", &[]);
    assert_eq!(rows[0]["stale"], true, "{rows:?}");

    let text = kos(&root, &args("refs", "m/F().", &db, &[])).stdout;
    let marked: Vec<_> = text.lines().filter(|l| l.ends_with("\tstale")).collect();
    assert_eq!(marked.len(), 1, "{text}");
    assert!(marked[0].starts_with("kos:src/b.rs:1\t"), "{text}");
}

#[test]
fn two_clones_share_a_store_and_each_reads_its_own_commit() {
    let (dir, db, root, first) = world();
    git(dir.path(), &["clone", "-q", "checkout", "other"]);
    let other = dir.path().join("other");
    let second = commit(&other);
    load(&db, 2, &second);

    let (_, mine) = ask(&root, &db, "refs", "m/F().", &[]);
    assert_eq!(mine["at"], 1);
    assert_eq!(mine["built"]["commit"], first.as_str());
    assert_eq!(mine["built"]["tree"], "current");

    let (_, theirs) = ask(&other, &db, "refs", "m/F().", &[]);
    assert_eq!(theirs["at"], 2);
    assert_eq!(theirs["built"]["commit"], second.as_str());
    assert_eq!(theirs["built"]["tree"], "current");
}

#[test]
fn refs_names_the_changed_files_capped_with_the_total() {
    let (_dir, db, root, _) = world();
    for n in 10..35 {
        write(&root.join(format!("src/n{n}.rs")), "\n");
    }
    commit(&root);
    let built = built(&root, &db, &[]);
    assert_eq!(built["changed"].as_array().map(Vec::len), Some(20));
    assert_eq!(built["changed_count"], 25);
    let line = built_line(&root, &db, "refs", "m/F().");
    assert!(
        line.contains("25 files changed: ") && line.ends_with(" (and 5 more)"),
        "{line}"
    );
}

#[test]
fn a_store_commit_absent_from_this_clone_says_unchecked() {
    let dir = tempfile::tempdir().unwrap();
    let (root, head) = checkout(dir.path());
    let db = dir.path().join("code.db");
    let absent = "1".repeat(40);
    load(&db, 1, &absent);
    let built = built(&root, &db, &[]);
    assert_eq!(built["commit"], absent.as_str());
    assert_eq!(built["head"], head.as_str());
    assert_eq!(built["tree"], "unchecked");
    assert_eq!(built["reason"], "the commit is not in this clone");
}

#[test]
fn outside_a_checkout_the_answer_says_unchecked_no_checkout() {
    let (dir, db, _, head) = world();
    let built = built(dir.path(), &db, &[]);
    assert_eq!(built["commit"], head.as_str());
    assert_eq!(built["reason"], "no checkout");
    assert_eq!(
        built_line(dir.path(), &db, "impls", "m/T#"),
        format!("built: commit {head}; tree unchecked: no checkout")
    );
}

#[test]
fn a_load_with_two_commits_is_stated_unchecked() {
    let (_dir, db, root, head) = world();
    let other = "2".repeat(40);
    let mut store = FactStore::open(&db).unwrap();
    store
        .assert_facts(
            Version::new(1),
            &[Fact::new("load/kos@1", "prov/commit", &other)],
        )
        .unwrap();
    drop(store);
    let built = built(&root, &db, &[]);
    assert_eq!(built["tree"], "unchecked");
    assert_eq!(built["reason"], "the load holds two commits");
    let commit = built["commit"].as_str().unwrap_or_default();
    assert!(commit.contains(&head) && commit.contains(&other), "{built}");
}

/// Load `repo`, which depends on serde, at `at`, indexed at the root, with no
/// positions.
fn load_other(db: &Path, at: i64, repo: &str, commit: &str) {
    let mut store = FactStore::open(db).unwrap();
    let load = format!("load/{repo}@{at}");
    store
        .assert_facts(
            Version::new(at),
            &[
                Fact::new(repo, "code/depends_on", "cargo serde 1.0"),
                Fact::new(&load, "prov/repo", repo),
                Fact::new(&load, "prov/commit", commit),
                Fact::new(format!("{load}/dir"), "prov/dir", "."),
            ],
        )
        .unwrap();
}

#[test]
fn two_repos_each_get_a_statement() {
    let (_dir, db, root, first) = world();
    // marvel was built from a later commit of this clone, usher from none of it.
    let second = commit(&root);
    load_other(&db, 2, "marvel", &second);
    let absent = "3".repeat(40);
    load_other(&db, 3, "usher", &absent);
    let (_, trailer) = ask(&root, &db, "dependents", "serde 1.0", &[]);
    let mut all = vec![trailer["built"].clone()];
    all.extend(
        trailer["built"]["others"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    );
    let mut said: Vec<_> = all
        .iter()
        .map(|b| {
            (
                b["repo"].as_str().unwrap_or("?").to_string(),
                b["commit"].as_str().unwrap_or("?").to_string(),
                b["tree"].as_str().unwrap_or("?").to_string(),
            )
        })
        .collect();
    said.sort();
    let want = |repo: &str, commit: &str, tree: &str| {
        (repo.to_string(), commit.to_string(), tree.to_string())
    };
    assert_eq!(
        said,
        [
            want("kos", &first, "moved"),
            want("marvel", &second, "current"),
            want("usher", &absent, "unchecked"),
        ],
        "{trailer}"
    );
    let out = kos(&root, &args("refs", "m/F().", &db, &[]));
    let lines: Vec<_> = out
        .stdout
        .lines()
        .filter(|l| l.starts_with("built: "))
        .collect();
    assert_eq!(lines.len(), 3, "{}", out.stdout);
    assert!(
        lines.contains(
            &format!(
                "built: repo usher, commit {absent}; tree unchecked: the commit is not in this clone"
            )
            .as_str()
        ),
        "{lines:?}"
    );
}

#[test]
fn a_short_commit_name_in_the_store_is_the_commit_it_names() {
    let (dir, db) = {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("code.db");
        (dir, db)
    };
    let (root, head) = checkout(dir.path());
    load(&db, 1, &head[..8]);
    load(&db, 2, &"4".repeat(40));
    let (_, trailer) = ask(&root, &db, "refs", "m/F().", &[]);
    assert_eq!(trailer["at"], 1, "{trailer}");
    assert_eq!(trailer["built"]["tree"], "current", "{trailer}");
}

#[test]
fn an_index_made_at_the_root_marks_its_row_when_read_from_a_subdirectory() {
    let (_dir, db, root, _) = world();
    write(&root.join("src/b.rs"), "fn g() {}\n");
    let src = root.join("src");
    let (rows, _) = ask(
        &root,
        &db,
        "refs",
        "m/F().",
        &["--checkout", src.to_str().unwrap()],
    );
    assert_eq!(stale_documents(&rows), ["kos:src/b.rs"]);
}

#[test]
fn reading_for_this_clone_does_not_roll_another_repo_back() {
    let (_dir, db, root, _) = world();
    let next = "4".repeat(40);
    load(&db, 2, &next);
    load_other(&db, 3, "marvel", &"3".repeat(40));
    let (rows, trailer) = ask(&root, &db, "dependents", "serde 1.0", &[]);
    assert_eq!(trailer["at"], 3, "marvel's load at 3 is read: {trailer}");
    assert!(rows.iter().any(|r| r["repo"] == "marvel"), "{rows:?}");
    assert_eq!(trailer["built"]["commit"], next.as_str(), "{trailer}");
    assert_ne!(trailer["built"]["tree"], "current", "{trailer}");
}

/// A checkout whose indexed directory is `sub/`, and a store loaded from it.
fn world_below() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("checkout");
    write(&root.join("sub/src/a.rs"), "fn f() {}\n");
    write(&root.join("sub/src/b.rs"), "fn g() { f() }\n");
    write(&root.join("outside.rs"), "\n");
    git(&root, &["init", "-q"]);
    let head = commit(&root);
    let db = dir.path().join("code.db");
    load_below(&db, 1, &head, Some("sub/"));
    (dir, db, root)
}

fn stale_documents(rows: &[Value]) -> Vec<&str> {
    rows.iter()
        .filter(|r| r["stale"] == true)
        .filter_map(|r| r["document"].as_str())
        .collect()
}

#[test]
fn an_index_below_the_root_marks_its_changed_row_without_checkout() {
    let (_dir, db, root) = world_below();
    write(&root.join("sub/src/b.rs"), "fn g() {}\n");
    let (rows, _) = ask(&root, &db, "refs", "m/F().", &[]);
    assert_eq!(stale_documents(&rows), ["kos:src/b.rs"]);
}

#[test]
fn an_edit_outside_a_subdirectory_checkout_is_not_current() {
    let (_dir, db, root) = world_below();
    write(&root.join("outside.rs"), "// changed\n");
    let sub = root.join("sub");
    let built = built(&root, &db, &["--checkout", sub.to_str().unwrap()]);
    assert_eq!(built["tree"], "dirty", "{built}");
    assert_eq!(built["changed"], json!(["outside.rs"]));
}

#[test]
fn a_load_with_no_recorded_directory_is_unchecked() {
    let dir = tempfile::tempdir().unwrap();
    let (root, head) = checkout(dir.path());
    let db = dir.path().join("code.db");
    load_below(&db, 1, &head, None);
    let built = built(&root, &db, &[]);
    assert_eq!(built["tree"], "unchecked", "{built}");
    assert_eq!(
        built["reason"],
        "the store does not record the indexed directory"
    );
}

#[test]
fn a_row_inside_a_changed_submodule_is_marked_stale() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = checkout(dir.path());
    // A gitlink at `src/a.rs`'s sibling path `vendor`, holding its own repo.
    let vendor = root.join("vendor");
    write(&vendor.join("lib.rs"), "\n");
    git(&vendor, &["init", "-q"]);
    let pinned = commit(&vendor);
    let entry = format!("160000,{pinned},vendor");
    git(&root, &["update-index", "--add", "--cacheinfo", &entry]);
    git(&root, &["commit", "-q", "-m", "fixture"]);
    let head = git(&root, &["rev-parse", "HEAD"]);
    let db = dir.path().join("code.db");
    load(&db, 1, &head);
    let mut store = FactStore::open(&db).unwrap();
    store
        .assert_facts(
            Version::new(1),
            &[Fact::new("kos:vendor/lib.rs", "code/references", F)],
        )
        .unwrap();
    drop(store);
    write(&vendor.join("lib.rs"), "// moved\n");
    commit(&vendor);
    let (rows, trailer) = ask(&root, &db, "refs", "m/F().", &[]);
    assert_eq!(stale_documents(&rows), ["kos:vendor/lib.rs"]);
    assert_eq!(
        trailer["built"]["changed"],
        json!(["vendor"]),
        "a changed submodule is listed once, by its path"
    );
}
