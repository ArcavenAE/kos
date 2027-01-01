//! `kos facts refs` prints one row per occurrence, with the line, the
//! enclosing symbol and the source line (aae-orc-l00v9).
//!
//! Every test runs the kos binary: it builds a SCIP index in a temp dir with
//! the `scip` crate, loads it with `kos facts ingest-scip`, and reads the
//! answer back, so no toolchain, network or live indexer is needed and a
//! missing feature fails on an assertion about the output.
//!
//! The answer these tests are built to:
//!
//! ```text
//! symbol <name> at version <n>, commit <sha>: <o> occurrences on <l> lines in <f> files, <d> defs
//! <repo>:<path>:<line>\t<def|ref>\t<enclosing symbol or ->[\t<source line>]
//! note: <what the answer does not hold>
//! ```
//!
//! `--json` writes one object per row (`document`, `line`, `col`, `role`,
//! `enclosing`, `source`) and a trailer last (`count`, `commit`, `defs`,
//! `lines`, `notes`). Lines and columns are 0-based in an index and in the
//! store, and 1-based in the answer.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use scip::types::{
    Document, Index, Metadata, MultiLineRange, Occurrence, SingleLineRange, ToolInfo,
};
use serde_json::Value;
use tempfile::TempDir;

// ---------------------------------------------------------------- running kos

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

fn s(path: &Path) -> String {
    path.to_str().unwrap().to_string()
}

// ------------------------------------------------------------ building indexes

const DEFINITION: i32 = 1;
const MODULE: &str = "github.com/x/demo";

/// A symbol of the indexed module, as an index names it.
fn sym(descriptor: &str) -> String {
    format!("scip-go gomod {MODULE} v1.0.0 `{MODULE}`/{descriptor}")
}

/// The same symbol as the store holds it: the own version replaced by `.`.
fn stored(descriptor: &str) -> String {
    format!("scip-go gomod {MODULE} . `{MODULE}`/{descriptor}")
}

/// A symbol of a package the index never defines.
const EXTERNAL: &str = "scip-go gomod github.com/golang/go go1.26 fmt/Println().";

/// An occurrence in the `repeated int32` form, three columns wide.
fn at(symbol: &str, roles: i32, line: i32, col: i32) -> Occurrence {
    let mut o = Occurrence::new();
    o.symbol = symbol.to_string();
    o.symbol_roles = roles;
    o.range = vec![line, col, col + 3];
    o
}

fn def(descriptor: &str, line: i32) -> Occurrence {
    at(&sym(descriptor), DEFINITION, line, 5)
}

fn reference(descriptor: &str, line: i32, col: i32) -> Occurrence {
    at(&sym(descriptor), 0, line, col)
}

/// `o` with an enclosing range of whole lines, in the `repeated int32` form.
fn spanning(mut o: Occurrence, first: i32, last: i32) -> Occurrence {
    o.enclosing_range = vec![first, 0, last, 80];
    o
}

/// `o` with an enclosing range of whole lines, in the typed form.
fn spanning_typed(mut o: Occurrence, first: i32, last: i32) -> Occurrence {
    let mut range = MultiLineRange::new();
    range.start_line = first;
    range.start_character = 0;
    range.end_line = last;
    range.end_character = 80;
    o.set_multi_line_enclosing_range(range);
    o
}

fn doc(path: &str, occurrences: Vec<Occurrence>) -> Document {
    let mut out = Document::new();
    out.relative_path = path.to_string();
    out.occurrences = occurrences;
    out
}

fn index(documents: Vec<Document>) -> Index {
    let mut info = ToolInfo::new();
    info.name = "scip-go".to_string();
    info.version = "0.2.10".to_string();
    let mut meta = Metadata::new();
    meta.tool_info = Some(info).into();
    let mut idx = Index::new();
    idx.metadata = Some(meta).into();
    idx.documents = documents;
    idx
}

// ------------------------------------------------------------------ the world

/// Run git in `dir` and in no other repository: the environment is cleared,
/// so a `GIT_DIR` a hook exports cannot reach it, and a commit is signed by a
/// throwaway ssh key.
fn git(dir: &Path, key: Option<&Path>, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "user.name=kos-test",
            "-c",
            "user.email=kos-test@example.com",
        ]);
    if let Some(key) = key {
        cmd.args([
            "-c",
            "gpg.format=ssh",
            "-c",
            "gpg.ssh.program=ssh-keygen",
            "-c",
            "commit.gpgsign=true",
            "-c",
        ])
        .arg(format!("user.signingkey={}", key.display()));
    }
    let out = cmd.args(args).output().expect("git runnable");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

struct World {
    dir: TempDir,
    checkout: PathBuf,
}

impl World {
    /// A tracked Go checkout holding `files`.
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = TempDir::new().unwrap();
        let checkout = dir.path().join("checkout");
        for (path, text) in files {
            let full = checkout.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }
        git(&checkout, None, &["init", "-q"]);
        git(&checkout, None, &["add", "."]);
        Self { dir, checkout }
    }

    /// Three empty source files, for a test that reads no source.
    fn plain() -> Self {
        Self::new(&[
            ("a.go", "package demo\n"),
            ("b.go", "package demo\n"),
            ("c.go", "package demo\n"),
        ])
    }

    /// Commit what is tracked, signed, and return the commit.
    fn commit(&self) -> String {
        let key = self.dir.path().join("signing-key");
        let keygen = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "kos-test", "-f"])
            .arg(&key)
            .status()
            .expect("ssh-keygen runnable");
        assert!(keygen.success(), "ssh-keygen failed");
        git(
            &self.checkout,
            Some(&key),
            &["commit", "-q", "-m", "chore: seed"],
        );
        git(&self.checkout, None, &["rev-parse", "HEAD"])
    }

    fn db(&self) -> PathBuf {
        self.dir.path().join("facts.db")
    }

    /// Commit the staged files in the throwaway checkout, unsigned (it has no
    /// remote and is never pushed), and load `idx` at that commit: the ingest
    /// refuses a commit that is not the checkout's `HEAD`.
    fn load_head(&self, at: i64, idx: &Index) {
        let head = self.fixture_commit(&self.checkout, "fixture");
        self.load(at, &head, idx);
    }

    fn fixture_commit(&self, checkout: &Path, message: &str) -> String {
        git(
            checkout,
            None,
            &["commit", "-q", "--allow-empty", "-m", message],
        );
        git(checkout, None, &["rev-parse", "HEAD"])
    }

    fn load(&self, at: i64, commit: &str, idx: &Index) {
        self.load_from(&self.checkout, at, commit, idx);
    }

    fn load_from(&self, checkout: &Path, at: i64, commit: &str, idx: &Index) {
        let idx_path = self.dir.path().join(format!("{at}.scip"));
        scip::write_message_to_file(&idx_path, idx.clone()).unwrap();
        let log_path = self.dir.path().join(format!("{at}.log"));
        fs::write(&log_path, "scip-go 0.2.10\nexit: 0\n").unwrap();
        let out = kos(&[
            "facts",
            "ingest-scip",
            "--db",
            &s(&self.db()),
            "--at",
            &at.to_string(),
            "--repo",
            "demo",
            "--commit",
            commit,
            "--index",
            &s(&idx_path),
            "--log",
            &s(&log_path),
            "--checkout",
            &s(checkout),
        ]);
        assert_eq!(out.code, 0, "ingest-scip failed: {}", out.stderr);
    }

    fn refs(&self, extra: &[&str], query: &str) -> Out {
        let db = s(&self.db());
        let mut args = vec!["facts", "refs", "--db", db.as_str()];
        args.extend_from_slice(extra);
        args.push(query);
        let out = kos(&args);
        assert_eq!(out.code, 0, "refs failed: {}", out.stderr);
        out
    }

    /// The text answer's rows, each split into its tab-separated fields.
    fn text_rows(&self, extra: &[&str], query: &str) -> Vec<Vec<String>> {
        self.refs(extra, query)
            .stdout
            .lines()
            .skip(1)
            .filter(|l| !l.starts_with("note: ") && !l.starts_with("built: "))
            .map(|l| l.split('\t').map(str::to_string).collect())
            .collect()
    }

    /// The JSON rows and the trailer.
    fn json(&self, extra: &[&str], query: &str) -> (Vec<Value>, Value) {
        let mut with_json = vec!["--json"];
        with_json.extend_from_slice(extra);
        let out = self.refs(&with_json, query);
        let mut lines: Vec<Value> = out
            .stdout
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON: {l:?}: {e}")))
            .collect();
        let trailer = lines.pop().expect("a trailer line");
        (lines, trailer)
    }

    /// The `enclosing` column of every row of the positions table; no rows
    /// when the store has no such table.
    fn stored_enclosing(&self) -> Vec<Option<String>> {
        let conn = rusqlite::Connection::open(self.db()).unwrap();
        let Ok(mut stmt) = conn.prepare("SELECT enclosing FROM occurrences") else {
            return Vec::new();
        };
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    /// The `(entity, attribute, value)` facts live at `at`.
    fn facts_at(&self, at: i64) -> BTreeSet<(String, String, String)> {
        let out = kos(&[
            "facts",
            "as-of",
            "--db",
            &s(&self.db()),
            "--at",
            &at.to_string(),
            "--json",
        ]);
        assert_eq!(out.code, 0, "as-of failed: {}", out.stderr);
        out.stdout
            .lines()
            .map(|l| {
                let v: Value = serde_json::from_str(l).unwrap();
                let get = |k: &str| v[k].as_str().unwrap().to_string();
                (get("e"), get("a"), get("v"))
            })
            .collect()
    }
}

/// `(document, line, role)` of each JSON row, in the order printed.
fn places(rows: &[Value]) -> Vec<(String, u64, String)> {
    rows.iter()
        .map(|r| {
            (
                r["document"].as_str().unwrap_or("?").to_string(),
                r["line"].as_u64().unwrap_or(0),
                r["role"].as_str().unwrap_or("?").to_string(),
            )
        })
        .collect()
}

fn place(document: &str, line: u64, role: &str) -> (String, u64, String) {
    (document.to_string(), line, role.to_string())
}

/// The `enclosing` of the JSON row at `line` of `document`.
fn enclosing_at(rows: &[Value], document: &str, line: u64) -> Value {
    rows.iter()
        .find(|r| r["document"] == document && r["line"] == line)
        .unwrap_or_else(|| panic!("no row at {document}:{line} in {rows:?}"))["enclosing"]
        .clone()
}

fn notes(trailer: &Value) -> Vec<String> {
    trailer["notes"]
        .as_array()
        .unwrap_or_else(|| panic!("the trailer has no notes array: {trailer}"))
        .iter()
        .map(|n| n.as_str().unwrap().to_string())
        .collect()
}

// ------------------------------------------------- done-when 1: one row each

// 1
#[test]
fn refs_prints_one_row_per_occurrence() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2), reference("Foo().", 9, 1)]),
            doc(
                "b.go",
                vec![reference("Foo().", 3, 1), reference("Foo().", 7, 1)],
            ),
            doc("c.go", vec![]),
        ]),
    );
    let rows: Vec<String> = w
        .text_rows(&[], "Foo().")
        .iter()
        .map(|r| r[0].clone())
        .collect();
    assert_eq!(
        rows,
        vec!["demo:a.go:3", "demo:a.go:10", "demo:b.go:4", "demo:b.go:8"],
        "one row per occurrence, as path:line, definitions first"
    );
}

// 2
#[test]
fn row_carries_line_enclosing_and_source_from_the_indexed_commit() {
    let w = World::new(&[
        ("a.go", "package demo\n\nfunc Foo() {}\n"),
        (
            "b.go",
            "package demo\n\nfunc Bar() {\n\t// call\n\tFoo()\n}\n",
        ),
    ]);
    let commit = w.commit();
    w.load(
        1,
        &commit,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2)]),
            doc(
                "b.go",
                vec![spanning(def("Bar().", 2), 2, 5), reference("Foo().", 4, 1)],
            ),
        ]),
    );
    // The working tree moves on; the answer is about the indexed commit.
    fs::write(
        w.checkout.join("b.go"),
        "package demo\n\n// 1\n// 2\n// changed after the commit\n",
    )
    .unwrap();

    let checkout = s(&w.checkout);
    let rows = w.text_rows(&["--checkout", &checkout], "Foo().");
    assert_eq!(
        rows.last().expect("a reference row"),
        &vec![
            "demo:b.go:5".to_string(),
            "ref".to_string(),
            stored("Bar()."),
            "Foo()".to_string(),
            "stale".to_string()
        ]
    );
    let (json, trailer) = w.json(&["--checkout", &checkout], "Foo().");
    assert_eq!(json[0]["source"], "func Foo() {}");
    assert_eq!(json[1]["source"], "\tFoo()", "--json keeps the line exact");
    assert_eq!(trailer["commit"], commit.as_str());
}

// 3
#[test]
fn two_references_on_one_line_stay_two_rows() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2)]),
            doc(
                "b.go",
                vec![reference("Foo().", 4, 2), reference("Foo().", 4, 10)],
            ),
            doc("c.go", vec![]),
        ]),
    );
    let (rows, trailer) = w.json(&[], "Foo().");
    let cols: Vec<(u64, u64)> = rows
        .iter()
        .filter(|r| r["role"] == "ref")
        .map(|r| (r["line"].as_u64().unwrap(), r["col"].as_u64().unwrap()))
        .collect();
    assert_eq!(cols, vec![(5, 3), (5, 11)], "two rows for one line");
    assert_eq!(trailer["count"], 3);
    assert_eq!(trailer["lines"], 2, "three occurrences on two lines");
}

// ----------------------------------------- done-when 2: the definition is a row

// 4
#[test]
fn definition_row_present_when_declaring_file_never_references() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2)]),
            doc("b.go", vec![reference("Foo().", 3, 1)]),
            doc("c.go", vec![]),
        ]),
    );
    let (rows, trailer) = w.json(&[], "Foo().");
    assert_eq!(
        places(&rows),
        vec![place("demo:a.go", 3, "def"), place("demo:b.go", 4, "ref")]
    );
    assert_eq!(trailer["defs"], 1);
}

// 5
#[test]
fn definition_row_present_once_beside_references_in_same_file() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc(
                "a.go",
                vec![
                    reference("Foo().", 0, 1),
                    def("Foo().", 2),
                    reference("Foo().", 9, 1),
                ],
            ),
            doc("b.go", vec![]),
            doc("c.go", vec![]),
        ]),
    );
    let (rows, _) = w.json(&[], "Foo().");
    assert_eq!(
        places(&rows),
        vec![
            place("demo:a.go", 3, "def"),
            place("demo:a.go", 1, "ref"),
            place("demo:a.go", 10, "ref"),
        ],
        "the definition is one row, first, and the references follow in order"
    );
}

// 6
#[test]
fn every_definition_is_a_row() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2)]),
            doc("b.go", vec![reference("Foo().", 3, 1)]),
            doc("c.go", vec![def("Foo().", 6)]),
        ]),
    );
    let (rows, trailer) = w.json(&[], "Foo().");
    assert_eq!(
        places(&rows),
        vec![
            place("demo:a.go", 3, "def"),
            place("demo:c.go", 7, "def"),
            place("demo:b.go", 4, "ref"),
        ]
    );
    assert_eq!(trailer["defs"], 2);
}

// 7
#[test]
fn no_definition_in_repo_notes_trailer_and_prints_no_def_row() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2)]),
            doc("b.go", vec![at(EXTERNAL, 0, 3, 1)]),
            doc("c.go", vec![]),
        ]),
    );
    let (rows, trailer) = w.json(&[], "Println().");
    assert_eq!(places(&rows), vec![place("demo:b.go", 4, "ref")]);
    assert_eq!(trailer["defs"], 0);
    assert!(
        notes(&trailer)
            .iter()
            .any(|n| n.contains("no definition of this symbol")),
        "{trailer}"
    );
    let text = w.refs(&[], "Println().").stdout;
    assert!(
        text.lines()
            .any(|l| l.starts_with("note: ") && l.contains("no definition of this symbol")),
        "{text:?}"
    );
}

// ------------------------------------------------------------- the source line

// 8
#[test]
fn without_checkout_prints_no_source_column_and_a_trailer_note() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2)]),
            doc("b.go", vec![reference("Foo().", 3, 1)]),
            doc("c.go", vec![]),
        ]),
    );
    let rows = w.text_rows(&[], "Foo().");
    assert_eq!(
        rows,
        vec![
            vec!["demo:a.go:3", "def", "-"],
            vec!["demo:b.go:4", "ref", "-"],
        ],
        "three columns, no source"
    );
    let (json, trailer) = w.json(&[], "Foo().");
    assert_eq!(json[0].get("source"), Some(&Value::Null));
    assert!(
        notes(&trailer).iter().any(|n| n.contains("--checkout")),
        "the answer says how to get source lines: {trailer}"
    );
}

// 9
#[test]
fn missing_commit_in_checkout_prints_position_and_note() {
    // The store is built from one clone and read from another that lacks the
    // commit: the ingest refuses a commit its own checkout does not have.
    let w = World::plain();
    w.commit();
    let built = w.dir.path().join("built-elsewhere");
    for name in ["a.go", "b.go", "c.go"] {
        fs::create_dir_all(&built).unwrap();
        fs::write(built.join(name), "package demo\n").unwrap();
    }
    git(&built, None, &["init", "-q"]);
    git(&built, None, &["add", "."]);
    let absent = w.fixture_commit(&built, "built elsewhere");
    w.load_from(
        &built,
        1,
        &absent,
        &index(vec![
            doc("a.go", vec![def("Foo().", 2)]),
            doc("b.go", vec![reference("Foo().", 3, 1)]),
            doc("c.go", vec![]),
        ]),
    );
    let checkout = s(&w.checkout);
    let rows = w.text_rows(&["--checkout", &checkout], "Foo().");
    assert_eq!(
        rows,
        vec![
            vec!["demo:a.go:3", "def", "-"],
            vec!["demo:b.go:4", "ref", "-"],
        ],
        "the positions are printed without a source column"
    );
    let (_, trailer) = w.json(&["--checkout", &checkout], "Foo().");
    assert!(
        notes(&trailer)
            .iter()
            .any(|n| n.contains(&absent) && n.contains("not in the checkout")),
        "{trailer}"
    );
}

// -------------------------------------------------------- the enclosing symbol

// 10
#[test]
fn enclosing_is_innermost_definition_by_enclosing_range() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc(
                "a.go",
                vec![
                    spanning(def("Outer().", 0), 0, 20),
                    spanning(def("Inner().", 5), 5, 10),
                    reference("Foo().", 7, 1),
                    reference("Foo().", 15, 1),
                    reference("Foo().", 30, 1),
                ],
            ),
            doc("b.go", vec![def("Foo().", 2)]),
            doc("c.go", vec![]),
        ]),
    );
    let (rows, _) = w.json(&[], "Foo().");
    assert_eq!(enclosing_at(&rows, "demo:a.go", 8), stored("Inner()."));
    assert_eq!(enclosing_at(&rows, "demo:a.go", 16), stored("Outer()."));
    assert_eq!(enclosing_at(&rows, "demo:a.go", 31), Value::Null);
}

// 11
#[test]
fn enclosing_reads_typed_range_before_int32_and_ignores_bad_lengths() {
    let w = World::plain();
    // `Typed` says lines 0-10 in the typed form and 20-30 in the int32 form.
    let typed = spanning_typed(spanning(def("Typed().", 0), 20, 30), 0, 10);
    // `Bad` carries an int32 range of five elements.
    let mut bad = def("Bad().", 40);
    bad.enclosing_range = vec![40, 0, 50, 80, 7];
    // `OneLine` carries the three-element form: one line.
    let mut one_line = def("OneLine().", 60);
    one_line.enclosing_range = vec![60, 0, 80];
    // A reference whose typed range says line 70 and int32 range line 99.
    let mut moved = reference("Foo().", 99, 1);
    let mut here = SingleLineRange::new();
    here.line = 70;
    here.start_character = 4;
    here.end_character = 7;
    moved.set_single_line_range(here);
    w.load_head(
        1,
        &index(vec![
            doc(
                "a.go",
                vec![
                    typed,
                    reference("Foo().", 5, 1),
                    reference("Foo().", 25, 1),
                    bad,
                    reference("Foo().", 45, 1),
                    one_line,
                    reference("Foo().", 60, 20),
                    moved,
                ],
            ),
            doc("b.go", vec![def("Foo().", 2)]),
            doc("c.go", vec![]),
        ]),
    );
    let (rows, _) = w.json(&[], "Foo().");
    assert_eq!(enclosing_at(&rows, "demo:a.go", 6), stored("Typed()."));
    assert_eq!(enclosing_at(&rows, "demo:a.go", 26), Value::Null);
    assert_eq!(enclosing_at(&rows, "demo:a.go", 46), Value::Null);
    assert_eq!(enclosing_at(&rows, "demo:a.go", 61), stored("OneLine()."));
    assert_eq!(enclosing_at(&rows, "demo:a.go", 71), Value::Null);
}

// 12
#[test]
fn enclosing_skips_local_symbols() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc(
                "a.go",
                vec![
                    spanning(def("Outer().", 0), 0, 20),
                    spanning(at("local 1", DEFINITION, 5, 1), 5, 10),
                    reference("Foo().", 7, 1),
                ],
            ),
            doc("b.go", vec![def("Foo().", 2)]),
            doc("c.go", vec![]),
        ]),
    );
    let (rows, _) = w.json(&[], "Foo().");
    assert_eq!(enclosing_at(&rows, "demo:a.go", 8), stored("Outer()."));
}

// 13
#[test]
fn a_definition_never_encloses_itself_and_ties_pick_the_smaller_symbol() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc(
                "a.go",
                vec![
                    spanning(def("Outer().", 0), 0, 20),
                    spanning(def("Inner().", 5), 5, 10),
                    // The larger symbol comes first in the index.
                    spanning(def("TieB().", 30), 30, 40),
                    spanning(def("TieA().", 30), 30, 40),
                    reference("Foo().", 35, 1),
                    // A recursive call is inside the definition it names.
                    reference("Inner().", 8, 1),
                ],
            ),
            doc("b.go", vec![def("Foo().", 2)]),
            doc("c.go", vec![]),
        ]),
    );
    let (inner, _) = w.json(&[], "Inner().");
    assert_eq!(
        inner[0]["enclosing"],
        stored("Outer()."),
        "a definition's enclosing symbol is its parent"
    );
    assert_eq!(
        enclosing_at(&inner, "demo:a.go", 9),
        stored("Inner()."),
        "a reference to itself is enclosed by it"
    );
    let (outer, _) = w.json(&[], "Outer().");
    assert_eq!(outer[0]["enclosing"], Value::Null);
    let (foo, _) = w.json(&[], "Foo().");
    assert_eq!(enclosing_at(&foo, "demo:a.go", 36), stored("TieA()."));
}

// 14
#[test]
fn enclosing_is_dash_and_no_occ_in_fact_when_no_definition_carries_a_range() {
    let w = World::plain();
    w.load_head(
        1,
        &index(vec![
            doc("a.go", vec![def("Bar().", 0), reference("Foo().", 3, 1)]),
            doc("b.go", vec![def("Foo().", 2)]),
            doc("c.go", vec![]),
        ]),
    );
    let enclosing: Vec<String> = w
        .text_rows(&[], "Foo().")
        .iter()
        .map(|r| r.get(2).cloned().unwrap_or_default())
        .collect();
    assert_eq!(enclosing, vec!["-", "-"]);
    assert_eq!(
        w.stored_enclosing(),
        vec![None, None, None],
        "each occurrence is stored, with no enclosing symbol"
    );
    let facts = w.facts_at(1);
    assert!(
        !facts.iter().any(|(e, _, _)| e.starts_with("occ/")),
        "positions are not facts: {facts:?}"
    );
}

// ------------------------------------------------- one position, one occurrence

// Not in the l00v9 list: the scip-go recipe concatenates passes, so one file
// is listed more than once
#[test]
fn a_document_listed_twice_yields_one_row_per_position() {
    let w = World::plain();
    let a = || doc("a.go", vec![def("Foo().", 2), reference("Foo().", 9, 1)]);
    let mut second = a();
    second.occurrences[1] = spanning(second.occurrences[1].clone(), 0, 0);
    w.load_head(
        1,
        &index(vec![a(), second, doc("b.go", vec![]), doc("c.go", vec![])]),
    );
    let (rows, trailer) = w.json(&[], "Foo().");
    assert_eq!(
        places(&rows),
        vec![place("demo:a.go", 3, "def"), place("demo:a.go", 10, "ref")]
    );
    assert_eq!(trailer["count"], 2);
}
