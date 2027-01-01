//! `kos facts callers | callees | impact`: a bounded walk over the positions
//! of each repo's latest load (aae-orc-h0s3l).
//!
//! Every test runs the kos binary: it builds a SCIP index in a temp dir with
//! the `scip` crate, loads it with `kos facts ingest-scip` so the positions
//! table is filled the way a real load fills it, and reads the answer back.
//! A missing verb fails on an assertion about the output.
//!
//! The answers these tests are built to:
//!
//! ```text
//! symbol <name> at version <n>, commit <sha>: <k> callers within depth <d>; references from functions and methods; SCIP marks no calls[; ...][, showing <s>]
//! <repo>:<path>:<line>\t<kind>\t<symbol>\tdepth <d>[\tvia <interface method>][\t<source line>]
//! <repo>:<path>\tref\twithout positions
//! <complete | cut: <limits>>; examined <e> occurrences (definitions included); <u> references outside any definition[; <j> implementers not expanded]
//! note: <what the answer does not hold>
//! ```
//!
//! `impact` prints the count of every group first, then the groups `users:`,
//! `through the interface:`, `implementers:` and `test files:`, each cut group
//! ending `+<n> more`.
//!
//! `--json` writes one object per row (`group`, `symbol`, `kind`, `distance`,
//! `document`, `line`, `col`, `role`, `enclosing`, `via`, `dispatch`,
//! `source`) and a trailer last.
//!
//! Fixture W, one Go-shaped repo with typed ranges only: `a` calls `b` and `c`,
//! `b` calls `d`, `c` calls `d`, `d` calls `b`; `e` in `w_test.go` calls `a`;
//! `T#M` implements the interface method `I#M`; `g` calls `I#M`, `h` calls
//! `T#M`, `T#M` calls `z`; a field and a type name `b`, and so does one
//! reference outside any definition.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kos::facts::{Fact, FactStore, Version};
use scip::types::symbol_information::Kind;
use scip::types::{
    Document, Index, Metadata, MultiLineRange, Occurrence, Relationship, SingleLineRange,
    SymbolInformation, ToolInfo,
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

const DEFINITION: i32 = 0x1;
const READ_ACCESS: i32 = 0x8;
const MODULE: &str = "github.com/x/demo";

/// A symbol of the indexed module, as an index names it.
fn sym(descriptor: &str) -> String {
    format!("scip-go gomod {MODULE} v1.0.0 `{MODULE}`/{descriptor}")
}

/// The same symbol as the store holds it: the own version replaced by `.`.
fn stored(descriptor: &str) -> String {
    format!("scip-go gomod {MODULE} . `{MODULE}`/{descriptor}")
}

/// A definition on line `first` whose enclosing range runs to line `last`,
/// both ranges in the typed form, as scip-go writes them.
fn def(descriptor: &str, first: i32, last: i32) -> Occurrence {
    def_of(&sym(descriptor), first, last)
}

fn def_of(symbol: &str, first: i32, last: i32) -> Occurrence {
    let mut o = occurrence(symbol, DEFINITION, first);
    let mut range = MultiLineRange::new();
    range.start_line = first;
    range.start_character = 0;
    range.end_line = last;
    range.end_character = 80;
    o.set_multi_line_enclosing_range(range);
    o
}

fn reference(descriptor: &str, line: i32) -> Occurrence {
    occurrence(&sym(descriptor), READ_ACCESS, line)
}

fn occurrence(symbol: &str, roles: i32, line: i32) -> Occurrence {
    let mut o = Occurrence::new();
    o.symbol = symbol.to_string();
    o.symbol_roles = roles;
    let mut range = SingleLineRange::new();
    range.line = line;
    range.start_character = 1;
    range.end_character = 4;
    o.set_single_line_range(range);
    o
}

fn doc(path: &str, occurrences: Vec<Occurrence>) -> Document {
    let mut out = Document::new();
    out.relative_path = path.to_string();
    out.occurrences = occurrences;
    out
}

/// A symbol's kind and the symbols it implements.
fn info(descriptor: &str, kind: Kind, implements: &[&str]) -> SymbolInformation {
    let mut out = SymbolInformation::new();
    out.symbol = sym(descriptor);
    out.kind = kind.into();
    for target in implements {
        let mut relationship = Relationship::new();
        relationship.symbol = sym(target);
        relationship.is_implementation = true;
        out.relationships.push(relationship);
    }
    out
}

fn index_by(tool: &str, version: &str, documents: Vec<Document>) -> Index {
    let mut info = ToolInfo::new();
    info.name = tool.to_string();
    info.version = version.to_string();
    let mut meta = Metadata::new();
    meta.tool_info = Some(info).into();
    let mut idx = Index::new();
    idx.metadata = Some(meta).into();
    idx.documents = documents;
    idx
}

fn index(documents: Vec<Document>) -> Index {
    index_by("scip-go", "0.2.10", documents)
}

const W_FILES: [&str; 4] = ["w.go", "i.go", "s.go", "w_test.go"];

fn w_documents() -> Vec<Document> {
    let w = doc(
        "w.go",
        vec![
            def("a().", 0, 9),
            reference("b().", 2),
            reference("c().", 3),
            def("b().", 10, 19),
            reference("d().", 12),
            def("c().", 20, 29),
            reference("d().", 22),
            def("d().", 30, 39),
            reference("b().", 32),
        ],
    );
    let mut i = doc(
        "i.go",
        vec![
            def("I#", 0, 4),
            def("I#M.", 1, 1),
            def("T#", 6, 8),
            def("T#M().", 10, 14),
            reference("z().", 12),
            def("g().", 20, 24),
            reference("I#M.", 22),
            def("h().", 30, 34),
            reference("T#M().", 32),
            def("z().", 40, 44),
        ],
    );
    i.symbols = vec![
        info("I#M.", Kind::MethodSpecification, &[]),
        info("T#", Kind::Struct, &["I#"]),
        info("T#M().", Kind::Method, &["I#M."]),
        info("g().", Kind::Function, &[]),
    ];
    let s = doc(
        "s.go",
        vec![
            def("S#", 0, 5),
            def("S#f.", 1, 3),
            reference("b().", 2),
            def("U#", 10, 14),
            reference("b().", 12),
            reference("b().", 40),
        ],
    );
    let test = doc("w_test.go", vec![def("e().", 0, 9), reference("a().", 2)]);
    vec![w, i, s, test]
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
        .args(["-c", "init.defaultBranch=main"]);
    if let Some(key) = key {
        cmd.args([
            "-c",
            "user.name=kos-test",
            "-c",
            "user.email=kos-test@example.com",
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
    /// The git repository.
    root: PathBuf,
    /// What `--checkout` names: the root, or a directory below it.
    checkout: PathBuf,
    commit: String,
}

impl World {
    /// A checkout `below` the git root holding `files`, each of 50 lines that
    /// name their file and 1-based line, committed and signed.
    fn new_below(below: &str, files: &[&str]) -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("repo");
        let checkout = if below.is_empty() {
            root.clone()
        } else {
            root.join(below)
        };
        for path in files {
            let full = checkout.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            let text: String = (1..=50).map(|n| format!("// {path} line {n}\n")).collect();
            fs::write(full, text).unwrap();
        }
        git(&root, None, &["init", "-q"]);
        git(&root, None, &["add", "."]);
        let key = dir.path().join("signing-key");
        let keygen = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "kos-test", "-f"])
            .arg(&key)
            .status()
            .expect("ssh-keygen runnable");
        assert!(keygen.success(), "ssh-keygen failed");
        git(&root, Some(&key), &["commit", "-q", "-m", "chore: seed"]);
        let commit = git(&root, None, &["rev-parse", "HEAD"]);
        Self {
            dir,
            root,
            checkout,
            commit,
        }
    }

    fn new(files: &[&str]) -> Self {
        Self::new_below("", files)
    }

    /// Fixture W loaded at version 1.
    fn w() -> Self {
        let world = Self::new(&W_FILES);
        world.load(1, &index(w_documents()));
        world
    }

    fn db(&self) -> PathBuf {
        self.dir.path().join("facts.db")
    }

    fn load(&self, at: i64, idx: &Index) {
        let idx_path = self.dir.path().join(format!("{at}.scip"));
        scip::write_message_to_file(&idx_path, idx.clone()).unwrap();
        let log_path = self.dir.path().join(format!("{at}.log"));
        let log = if idx.metadata.tool_info.name == "scip-go" {
            "scip-go 0.2.10\nexit: 0\n"
        } else {
            "rust-analyzer 1.97.1\n"
        };
        fs::write(&log_path, log).unwrap();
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
            &self.commit,
            "--index",
            &s(&idx_path),
            "--log",
            &s(&log_path),
            "--checkout",
            &s(&self.checkout),
        ]);
        assert_eq!(out.code, 0, "ingest-scip failed: {}", out.stderr);
    }

    fn run(&self, verb: &str, extra: &[&str], query: &str) -> Answer {
        run(&self.db(), verb, extra, query)
    }

    fn json(&self, verb: &str, extra: &[&str], query: &str) -> (Vec<Value>, Value) {
        json(&self.db(), verb, extra, query)
    }

    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.db()).unwrap()
    }
}

// ---------------------------------------------------------------- the answers

/// A text answer, split into its parts.
struct Answer {
    stdout: String,
    head: String,
    rows: Vec<String>,
    trailer: String,
    notes: Vec<String>,
}

fn invoke(db: &Path, verb: &str, extra: &[&str], query: &str) -> Out {
    let db = s(db);
    let mut args = vec!["facts", verb, "--db", db.as_str()];
    args.extend_from_slice(extra);
    args.push(query);
    kos(&args)
}

fn run(db: &Path, verb: &str, extra: &[&str], query: &str) -> Answer {
    let out = invoke(db, verb, extra, query);
    assert_eq!(out.code, 0, "{verb} {query} failed: {}", out.stderr);
    let stdout = out.stdout;
    let mut lines = stdout.lines();
    let head = lines.next().unwrap_or_default().to_string();
    let mut rows = Vec::new();
    let mut trailer = String::new();
    let mut notes = Vec::new();
    for line in lines {
        if line.starts_with("built: ") {
            continue;
        }
        if let Some(note) = line.strip_prefix("note: ") {
            notes.push(note.to_string());
        } else if line.starts_with("complete; ") || line.starts_with("cut: ") {
            trailer = line.to_string();
        } else {
            rows.push(line.to_string());
        }
    }
    Answer {
        stdout,
        head,
        rows,
        trailer,
        notes,
    }
}

fn json(db: &Path, verb: &str, extra: &[&str], query: &str) -> (Vec<Value>, Value) {
    let mut with_json = vec!["--json"];
    with_json.extend_from_slice(extra);
    let out = invoke(db, verb, &with_json, query);
    assert_eq!(out.code, 0, "{verb} {query} failed: {}", out.stderr);
    let mut lines: Vec<Value> = out
        .stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON: {l:?}: {e}")))
        .collect();
    let trailer = lines.pop().expect("a trailer line");
    (lines, trailer)
}

/// A walk row, as the text answer prints it.
fn row(place: &str, kind: &str, descriptor: &str, depth: u32) -> String {
    format!("{place}\t{kind}\t{}\tdepth {depth}", stored(descriptor))
}

/// `(symbol, distance)` of each JSON row.
fn reached(rows: &[Value]) -> BTreeMap<String, u64> {
    rows.iter()
        .map(|r| {
            (
                r["symbol"].as_str().unwrap_or("?").to_string(),
                r["distance"].as_u64().unwrap_or(0),
            )
        })
        .collect()
}

fn at_distance(wanted: &[(&str, u64)]) -> BTreeMap<String, u64> {
    wanted
        .iter()
        .map(|(descriptor, d)| (stored(descriptor), *d))
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("not an array: {value}"))
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

/// The rows under one heading of an `impact` text answer.
fn group<'a>(answer: &'a Answer, heading: &str) -> Vec<&'a str> {
    const HEADINGS: [&str; 4] = [
        "users:",
        "through the interface:",
        "implementers:",
        "test files:",
    ];
    answer
        .rows
        .iter()
        .map(String::as_str)
        .skip_while(|l| *l != heading)
        .skip(1)
        .take_while(|l| !HEADINGS.contains(l))
        .collect()
}

// ------------------------------------------------------- callers and the filter

// 1
#[test]
fn callers_one_hop_lists_enclosing_methods_with_kind_and_line() {
    let w = World::w();
    let got = w.run("callers", &[], "b().");
    assert_eq!(
        got.rows,
        vec![
            row("demo:w.go:3", "method", "a().", 1),
            row("demo:w.go:33", "method", "d().", 1),
        ],
        "{}",
        got.stdout
    );
}

// 2
#[test]
fn callers_header_text_is_pinned() {
    let w = World::w();
    let got = w.run("callers", &[], "b().");
    assert_eq!(
        got.head,
        format!(
            "symbol {} at version 1, commit {}: 2 callers within depth 1; references from functions and methods; SCIP marks no calls; 2 users filtered out by kind (--all lists them)",
            stored("b()."),
            w.commit
        ),
        "{}",
        got.stdout
    );
}

// 3
#[test]
fn callers_all_flag_includes_the_field_user_and_type_users() {
    let w = World::w();
    let got = w.run("callers", &["--all"], "b().");
    assert_eq!(
        got.rows,
        vec![
            row("demo:s.go:3", "term", "S#f.", 1),
            row("demo:s.go:13", "type", "U#", 1),
            row("demo:w.go:3", "method", "a().", 1),
            row("demo:w.go:33", "method", "d().", 1),
        ],
        "{}",
        got.stdout
    );
    assert!(
        !got.head.contains("filtered out"),
        "nothing is filtered with --all: {}",
        got.head
    );
}

// 4
#[test]
fn defined_and_never_called_has_zero_callers() {
    let w = World::w();
    let got = w.run("callers", &[], "g().");
    assert!(got.rows.is_empty(), "{}", got.stdout);
    assert!(
        got.head.contains(": 0 callers within depth 1;"),
        "{}",
        got.head
    );
    assert!(got.trailer.starts_with("complete; "), "{}", got.stdout);
}

// 5
#[test]
fn definition_row_is_never_a_caller() {
    let w = World::w();
    // `S#f` is defined inside `S` and named nowhere else.
    let got = w.run("callers", &["--all"], "S#f.");
    assert!(got.rows.is_empty(), "{}", got.stdout);
    assert!(
        got.head.contains(": 0 callers within depth 1;"),
        "{}",
        got.head
    );
}

// 6
#[test]
fn callers_reads_a_go_shaped_index_with_only_typed_ranges() {
    let documents = w_documents();
    assert!(
        documents
            .iter()
            .flat_map(|d| &d.occurrences)
            .all(|o| { o.range.is_empty() && o.enclosing_range.is_empty() }),
        "the fixture writes no int32 range"
    );
    let w = World::w();
    let (rows, _) = w.json("callers", &[], "d().");
    assert_eq!(reached(&rows), at_distance(&[("b().", 1), ("c().", 1)]));
}

// 7
#[test]
fn suffix_and_kind_agree_for_function_method_and_method_specification() {
    let w = World::w();
    // `z` is called by a method, `b` by functions: both read as `method`.
    let method = w.run("callers", &[], "z().");
    assert_eq!(
        method.rows,
        vec![row("demo:i.go:13", "method", "T#M().", 1)],
        "{}",
        method.stdout
    );
    let function = w.run("callers", &[], "I#M.");
    assert_eq!(
        function.rows,
        vec![row("demo:i.go:23", "method", "g().", 1)],
        "{}",
        function.stdout
    );
    // The interface method has no body, so it is nobody's caller.
    for query in ["b().", "d().", "z().", "I#M.", "T#M()."] {
        let (rows, _) = w.json("callers", &["--all", "--depth", "5"], query);
        assert!(
            rows.iter().all(|r| r["symbol"] != stored("I#M.")),
            "{query}: {rows:?}"
        );
    }
}

// ------------------------------------------------------------------- the walk

// 8
#[test]
fn walk_terminates_on_cycle_and_lists_each_symbol_once() {
    let w = World::w();
    let (rows, trailer) = w.json("callers", &["--depth", "5"], "b().");
    assert_eq!(
        reached(&rows),
        at_distance(&[("a().", 1), ("d().", 1), ("c().", 2), ("e().", 2)])
    );
    assert_eq!(rows.len(), 4, "each symbol once: {rows:?}");
    assert_eq!(trailer["complete"], true, "{trailer}");
}

// 9
#[test]
fn shortest_distance_is_printed() {
    let w = World::w();
    let got = w.run("callees", &["--depth", "5"], "a().");
    assert_eq!(
        got.rows,
        vec![
            row("demo:w.go:3", "method", "b().", 1),
            row("demo:w.go:4", "method", "c().", 1),
            row("demo:w.go:13", "method", "d().", 2),
        ],
        "{}",
        got.stdout
    );
}

// 10
#[test]
fn depth_n_is_subset_of_depth_n_plus_1() {
    let w = World::w();
    for (verb, seed) in [("callers", "b()."), ("callees", "a().")] {
        let mut before: BTreeMap<String, u64> = BTreeMap::new();
        let mut grew = false;
        for depth in ["1", "2", "3", "4", "5"] {
            let (rows, _) = w.json(verb, &["--depth", depth], seed);
            let now = reached(&rows);
            assert!(
                before.iter().all(|(k, v)| now.get(k) == Some(v)),
                "{verb} {depth}: {before:?} is not within {now:?}"
            );
            grew |= !before.is_empty() && now.len() > before.len();
            before = now;
        }
        assert!(grew, "{verb} never grew past one hop: {before:?}");
    }
}

// 11
#[test]
fn cut_names_the_limit_that_fired_in_order_depth_rows_work() {
    let w = World::w();
    let cut = |extra: &[&str]| w.run("callers", extra, "b().").trailer;
    let starts = |extra: &[&str], wanted: &str| {
        let got = cut(extra);
        assert!(got.starts_with(wanted), "{extra:?}: {got:?}");
    };
    starts(&[], "cut: depth; ");
    starts(&["--depth", "5"], "complete; ");
    starts(&["--depth", "5", "--limit", "1"], "cut: rows; ");
    starts(&["--limit", "1"], "cut: depth, rows; ");
    starts(&["--depth", "5", "--work", "3"], "cut: work; ");
    starts(
        &["--depth", "5", "--work", "8", "--limit", "1"],
        "cut: rows, work; ",
    );
    let (_, trailer) = w.json("callers", &["--limit", "1"], "b().");
    assert_eq!(strings(&trailer["cut"]), vec!["depth", "rows"]);
    assert_eq!(trailer["complete"], false, "{trailer}");
    let shown = w.run("callers", &["--depth", "5", "--limit", "1"], "b().");
    assert_eq!(shown.rows.len(), 1, "{}", shown.stdout);
    assert!(
        shown.head.contains(": 4 callers within depth 5;") && shown.head.ends_with(", showing 1"),
        "{}",
        shown.head
    );
}

/// `hot` defined in `m.go`, with `first` calls from `a.go` and `last` calls
/// from `z.go`, and the documents listed out of path order.
fn hot_world(first: i32, last: i32) -> World {
    let w = World::new(&["a.go", "m.go", "z.go"]);
    let calls = |caller: &str, n: i32| {
        let mut out = vec![def(caller, 0, n + 1)];
        out.extend((1..=n).map(|line| reference("hot().", line)));
        out
    };
    w.load(
        1,
        &index(vec![
            doc("z.go", calls("last().", last)),
            doc("m.go", vec![def("hot().", 0, 1)]),
            doc("a.go", calls("first().", first)),
        ]),
    );
    w
}

// 12
#[test]
fn work_cap_is_exact_and_counts_definitions() {
    let w = hot_world(250, 249);
    let (_, all) = w.json("callers", &[], "hot().");
    // 499 references and the definition.
    assert_eq!(all["examined"], 500, "{all}");
    let got = w.run("callers", &["--work", "100"], "hot().");
    assert!(
        got.trailer
            .starts_with("cut: depth, work; examined 100 occurrences (definitions included); "),
        "{}",
        got.stdout
    );
    let (_, trailer) = w.json("callers", &["--work", "100"], "hot().");
    assert_eq!(trailer["examined"], 100, "{trailer}");
    // The definition sorts between the two files, so it is examined at 251.
    let (_, at_definition) = w.json("callers", &["--work", "251"], "hot().");
    assert_eq!(at_definition["examined"], 251, "{at_definition}");
    assert_eq!(at_definition["unattributed"], 0, "{at_definition}");
}

// 13
#[test]
fn cut_answer_is_a_stable_prefix() {
    let w = hot_world(1, 1);
    // In key order: `a.go`'s reference, `m.go`'s definition, `z.go`'s reference.
    let once = w.run("callers", &["--work", "2"], "hot().");
    assert_eq!(
        once.rows,
        vec![row("demo:a.go:2", "method", "first().", 1)],
        "{}",
        once.stdout
    );
    let twice = w.run("callers", &["--work", "2"], "hot().");
    assert_eq!(once.stdout, twice.stdout);
}

// 14
#[test]
fn depth_defaults_and_max() {
    let w = World::w();
    let (rows, trailer) = w.json("callers", &[], "d().");
    assert_eq!(reached(&rows), at_distance(&[("b().", 1), ("c().", 1)]));
    assert_eq!(trailer["depth"], 1, "{trailer}");
    let (_, trailer) = w.json("callees", &[], "a().");
    assert_eq!(trailer["depth"], 1, "{trailer}");
    let (rows, trailer) = w.json("impact", &[], "d().");
    assert_eq!(trailer["depth"], 2, "{trailer}");
    assert_eq!(reached(&rows).get(&stored("a().")), Some(&2), "{rows:?}");
    // The maximum is accepted.
    w.run("callers", &["--depth", "5"], "d().");
    for depth in ["0", "6"] {
        let out = invoke(&w.db(), "callers", &["--depth", depth], "d().");
        assert!(
            out.code != 0 && out.stderr.contains("1..=5"),
            "--depth {depth}: code {} {}",
            out.code,
            out.stderr
        );
    }
}

// ------------------------------------------------------------ the version rule

fn load_of(at: i64, commit: &str) -> Vec<Fact> {
    let entity = format!("load/demo@{at}");
    vec![
        Fact::new(&entity, "prov/repo", "demo"),
        Fact::new(&entity, "prov/commit", commit),
    ]
}

// 15
#[test]
fn callers_at_a_version_its_positions_do_not_answer_lists_documents_without_positions_and_the_note()
{
    let w = World::w();
    w.load(2, &index(w_documents()));
    let got = w.run("callers", &["--at", "1"], "b().");
    assert_eq!(
        got.rows,
        vec![
            "demo:s.go\tref\twithout positions",
            "demo:w.go\tref\twithout positions",
        ],
        "{}",
        got.stdout
    );
    assert!(
        got.head.ends_with("; 2 documents without positions"),
        "a zero is never read alone: {}",
        got.head
    );
    assert!(
        got.trailer.starts_with("cut: positions; "),
        "{}",
        got.stdout
    );
    assert_eq!(
        got.notes,
        vec![
            "positions of demo are from version 2, later than version 1: its documents are listed without positions"
        ],
        "{}",
        got.stdout
    );
}

// 16a
#[test]
fn positions_later_than_the_version_read_give_the_note() {
    let w = World::w();
    w.load(2, &index(w_documents()));
    for verb in ["callers", "impact"] {
        let got = w.run(verb, &["--at", "1"], "b().");
        assert!(
            got.notes.iter().any(
                |n| n.starts_with("positions of demo are from version 2, later than version 1")
            ),
            "{verb}: {}",
            got.stdout
        );
        assert!(!got.stdout.contains("w.go:3\t"), "{verb}: {}", got.stdout);
    }
}

// 16b
#[test]
fn positions_older_than_the_repos_load_at_the_version_give_the_note() {
    let w = World::w();
    // A load that records no positions, as an earlier kos makes it.
    let mut store = FactStore::open(&w.db()).unwrap();
    store
        .apply(Version::new(2), &[], &load_of(2, "c2"))
        .unwrap();
    drop(store);
    for verb in ["callers", "impact"] {
        let got = w.run(verb, &[], "b().");
        assert!(
            got.notes.iter().any(|n| n.starts_with(
                "positions of demo are from version 1, older than its load at version 2"
            )),
            "{verb}: {}",
            got.stdout
        );
        assert!(!got.stdout.contains("w.go:3\t"), "{verb}: {}", got.stdout);
    }
}

// 17
#[test]
fn file_scope_reference_is_counted() {
    let w = World::w();
    let got = w.run("callers", &[], "b().");
    assert!(
        got.trailer
            .ends_with("; 1 reference outside any definition"),
        "{}",
        got.stdout
    );
    let (_, trailer) = w.json("callers", &[], "b().");
    assert_eq!(trailer["unattributed"], 1, "{trailer}");
}

// 18
#[test]
fn no_positions_at_all_prints_documents_without_positions_and_never_refuses() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("facts.db");
    let b = stored("b().");
    let mut facts = load_of(1, "c1");
    facts.extend([
        Fact::new("demo:w.go", "code/defines", &b),
        Fact::new("demo:w.go", "code/references", &b),
        Fact::new("demo:s.go", "code/references", &b),
    ]);
    let mut store = FactStore::open(&db).unwrap();
    store.apply(Version::new(1), &[], &facts).unwrap();
    drop(store);
    let got = run(&db, "callers", &[], "b().");
    assert_eq!(
        got.rows,
        vec![
            "demo:s.go\tref\twithout positions",
            "demo:w.go\tref\twithout positions",
        ],
        "{}",
        got.stdout
    );
    assert!(
        got.head.ends_with("; 2 documents without positions"),
        "{}",
        got.head
    );
    assert!(
        got.notes
            .iter()
            .any(|n| n.starts_with("2 documents have no recorded positions")),
        "{}",
        got.stdout
    );
    let impact = run(&db, "impact", &[], "b().");
    assert!(impact.trailer.contains("positions"), "{}", impact.stdout);
    let callees = run(&db, "callees", &[], "b().");
    assert!(callees.rows.is_empty(), "{}", callees.stdout);
}

// 19
#[test]
fn partial_attribution_prints_rows_and_unattributed_count() {
    let w = World::w();
    let (rows, trailer) = w.json("callers", &["--all"], "b().");
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(trailer["unattributed"], 1, "{trailer}");
    assert_eq!(trailer["dropped"], 0, "{trailer}");
    let (rows, trailer) = w.json("callers", &[], "b().");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(trailer["dropped"], 2, "{trailer}");
}

// ------------------------------------------------------------------- dispatch

// 20
#[test]
fn go_callers_of_concrete_method_include_interface_callers_marked_via() {
    let w = World::w();
    let got = w.run("callers", &[], "T#M().");
    assert_eq!(
        got.rows,
        vec![
            row("demo:i.go:33", "method", "h().", 1),
            format!(
                "{}\tvia {}",
                row("demo:i.go:23", "method", "g().", 1),
                stored("I#M.")
            ),
        ],
        "{}",
        got.stdout
    );
}

// 21
#[test]
fn direct_flag_turns_via_rows_off() {
    let w = World::w();
    let got = w.run("callers", &["--direct"], "T#M().");
    assert_eq!(
        got.rows,
        vec![row("demo:i.go:33", "method", "h().", 1)],
        "{}",
        got.stdout
    );
}

// 22
#[test]
fn callers_of_interface_method_do_not_fan_out_and_trailer_counts_implementers() {
    let w = World::w();
    let got = w.run("callers", &["--depth", "5"], "I#M.");
    assert_eq!(
        got.rows,
        vec![row("demo:i.go:23", "method", "g().", 1)],
        "{}",
        got.stdout
    );
    assert!(
        got.trailer.ends_with("; 1 implementer not expanded"),
        "{}",
        got.stdout
    );
}

// 23
#[test]
fn callees_marks_dispatch_with_implementer_count_and_does_not_expand() {
    let w = World::w();
    let got = w.run("callees", &["--depth", "5"], "g().");
    assert_eq!(
        got.rows,
        vec![format!(
            "{}\tdispatch: 1 implementer",
            row("demo:i.go:23", "term", "I#M.", 1)
        )],
        "{}",
        got.stdout
    );
}

const STD: &str = "rust-analyzer cargo std 1.97.1 option/Option#";

fn rust_world() -> World {
    let w = World::new(&["src/lib.rs"]);
    let own = |d: &str| format!("rust-analyzer cargo demo 0.1.0 {d}");
    w.load(
        1,
        &index_by(
            "rust-analyzer",
            "1.97.1",
            vec![doc(
                "src/lib.rs",
                vec![
                    def_of(&own("a()."), 0, 9),
                    occurrence(&own("b()."), 0, 2),
                    occurrence(STD, 0, 3),
                    def_of(&own("b()."), 10, 19),
                ],
            )],
        ),
    );
    w
}

// 24
#[test]
fn index_with_no_relationships_prints_direct_answer_and_the_no_dispatch_line() {
    let w = rust_world();
    let got = w.run("callers", &[], "b().");
    assert_eq!(
        got.rows,
        vec!["demo:src/lib.rs:3\tmethod\trust-analyzer cargo demo . a().\tdepth 1"],
        "{}",
        got.stdout
    );
    assert!(
        got.head.contains("; no dispatch edges in this index"),
        "{}",
        got.head
    );
    let go = World::w().run("callers", &[], "T#M().");
    assert!(!go.head.contains("no dispatch edges"), "{}", go.head);
}

// --------------------------------------------------------------------- impact

/// `n` functions named `<prefix>00` onward in `path`, each referencing
/// `target`.
fn callers_of(path: &str, prefix: &str, n: i32, target: &str) -> Document {
    let mut out = Vec::new();
    for i in 0..n {
        out.push(def(&format!("{prefix}{i:02}()."), i * 10, i * 10 + 9));
        out.push(reference(target, i * 10 + 2));
    }
    doc(path, out)
}

/// `n` methods in `path` that implement `target`.
fn implementers_of(path: &str, prefix: &str, n: i32, target: &str) -> Document {
    let mut out = Vec::new();
    let mut symbols = Vec::new();
    for i in 0..n {
        let name = format!("{prefix}{i}#M().");
        out.push(def(&name, i * 10, i * 10 + 9));
        symbols.push(info(&name, Kind::Method, &[target]));
    }
    let mut document = doc(path, out);
    document.symbols = symbols;
    document
}

/// `X#M` with 30 users, 12 through `I#M` and 7 implementers; `Y#M` with 8,
/// 25 through `J#M` and 9.
fn quota_world() -> World {
    let files = ["x.go", "xu.go", "xv.go", "xi.go", "yu.go", "yv.go", "yi.go"];
    let w = World::new(&files);
    let mut x = doc(
        "x.go",
        vec![
            def("X#M().", 0, 4),
            def("I#M.", 10, 10),
            def("Y#M().", 20, 24),
            def("J#M.", 30, 30),
        ],
    );
    x.symbols = vec![
        info("X#M().", Kind::Method, &["I#M."]),
        info("Y#M().", Kind::Method, &["J#M."]),
    ];
    w.load(
        1,
        &index(vec![
            x,
            callers_of("xu.go", "xu", 30, "X#M()."),
            callers_of("xv.go", "xv", 12, "I#M."),
            implementers_of("xi.go", "Xi", 7, "X#M()."),
            callers_of("yu.go", "yu", 8, "Y#M()."),
            callers_of("yv.go", "yv", 25, "J#M."),
            implementers_of("yi.go", "Yi", 9, "Y#M()."),
        ]),
    );
    w
}

// 25
#[test]
fn impact_counts_for_every_group_come_first() {
    let w = quota_world();
    let got = w.run("impact", &[], "X#M().");
    assert_eq!(
        got.head,
        format!(
            "symbol {} at version 1, commit {}: 30 users, 12 through the interface, 7 implementers, 0 test files within depth 2; references from functions and methods; SCIP marks no calls",
            stored("X#M()."),
            w.commit
        ),
        "{}",
        got.stdout
    );
}

// 26
#[test]
fn impact_quota_20_10_5_and_unspent_rolls_down() {
    let w = quota_world();
    let shown = |query: &str| {
        let got = w.run("impact", &[], query);
        ["users:", "through the interface:", "implementers:"].map(|heading| {
            let rows = group(&got, heading);
            let more = rows
                .iter()
                .find(|l| l.starts_with('+'))
                .map(ToString::to_string);
            (rows.iter().filter(|l| !l.starts_with('+')).count(), more)
        })
    };
    let more = |n: u32| Some(format!("+{n} more"));
    assert_eq!(
        shown("X#M()."),
        [(20, more(10)), (10, more(2)), (5, more(2))]
    );
    assert_eq!(shown("Y#M()."), [(8, None), (22, more(3)), (5, more(4))]);
    let (rows, trailer) = w.json("impact", &[], "Y#M().");
    assert_eq!(rows.len(), 35, "{trailer}");
    assert_eq!(trailer["groups"]["interface"], 25, "{trailer}");
    assert!(
        strings(&trailer["cut"]).contains(&"rows".to_string()),
        "{trailer}"
    );
}

// 27
#[test]
fn impact_groups_in_order_with_plus_n_more() {
    let w = quota_world();
    let got = w.run("impact", &[], "X#M().");
    let place = |wanted: &str| {
        got.rows
            .iter()
            .position(|l| l == wanted)
            .unwrap_or_else(|| panic!("no line {wanted:?}: {}", got.stdout))
    };
    let order = [
        place("users:"),
        place("+10 more"),
        place("through the interface:"),
        place("implementers:"),
    ];
    assert!(order.is_sorted(), "{order:?}: {}", got.stdout);
    let first = group(&got, "implementers:")[0];
    assert_eq!(
        first,
        format!("demo:xi.go:1\timplementer\t{}", stored("Xi0#M().")),
        "{}",
        got.stdout
    );
}

// 28
#[test]
fn impact_lists_go_test_files_by_suffix_once_per_file() {
    let w = World::new(&["m.go", "m_test.go", "mtest.go"]);
    w.load(
        1,
        &index(vec![
            doc("m.go", vec![def("m().", 0, 4)]),
            callers_of("m_test.go", "t", 3, "m()."),
            callers_of("mtest.go", "p", 1, "m()."),
        ]),
    );
    let got = w.run("impact", &[], "m().");
    assert_eq!(
        group(&got, "test files:"),
        vec!["demo:m_test.go"],
        "{}",
        got.stdout
    );
    assert!(got.head.contains(", 1 test file within"), "{}", got.head);
    assert_eq!(group(&got, "users:").len(), 4, "{}", got.stdout);
}

// 29
#[test]
fn rust_in_file_test_module_reported_as_a_gap() {
    let w = rust_world();
    let got = w.run("impact", &[], "b().");
    assert!(
        got.notes
            .iter()
            .any(|n| n == "Rust tests inside source files are not recognised as test files"),
        "{}",
        got.stdout
    );
    let go = World::w().run("impact", &[], "b().");
    assert!(
        !go.notes.iter().any(|n| n.starts_with("Rust tests")),
        "{}",
        go.stdout
    );
}

// 37: scip-go writes an interface method as implementing itself (16 such facts
// on marvel).
#[test]
fn impact_never_lists_the_symbol_as_its_own_implementer() {
    let w = World::new(&["x.go"]);
    let mut x = doc("x.go", vec![def("I#M.", 1, 1), def("T#M().", 10, 14)]);
    x.symbols = vec![
        info("I#M.", Kind::MethodSpecification, &["I#M."]),
        info("T#M().", Kind::Method, &["I#M."]),
    ];
    w.load(1, &index(vec![x]));
    let got = w.run("impact", &[], "I#M.");
    assert_eq!(
        group(&got, "implementers:"),
        vec![format!("demo:x.go:11\timplementer\t{}", stored("T#M()."))],
        "{}",
        got.stdout
    );
    assert!(got.head.contains(", 1 implementer, "), "{}", got.head);
}

// ---------------------------------------------------------------------- index

fn has_enclosing_index(w: &World) -> bool {
    w.sql()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'occurrences_enclosing')",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

// 30
#[test]
fn a_load_creates_the_enclosing_index() {
    let w = World::w();
    assert!(has_enclosing_index(&w));
}

const NO_INDEX: &str = "this store has no enclosing index yet, so callees reads the whole positions table; the next load adds it";

// 30b
#[test]
fn a_store_without_the_index_answers_callees_and_a_reload_adds_it() {
    let w = World::w();
    w.sql()
        .execute_batch("DROP INDEX IF EXISTS occurrences_enclosing")
        .unwrap();
    let (rows, _) = w.json("callees", &[], "a().");
    assert_eq!(reached(&rows), at_distance(&[("b().", 1), ("c().", 1)]));
    // The scan is said at any depth.
    for depth in ["1", "3"] {
        let got = w.run("callees", &["--depth", depth], "a().");
        assert!(
            got.notes.iter().any(|n| n == NO_INDEX),
            "depth {depth}: {}",
            got.stdout
        );
    }
    assert!(!has_enclosing_index(&w), "a read creates nothing");
    w.load(2, &index(w_documents()));
    assert!(has_enclosing_index(&w));
    let got = w.run("callees", &[], "a().");
    assert!(!got.notes.iter().any(|n| n == NO_INDEX), "{}", got.stdout);
}

// --------------------------------------------------------------------- output

// 31
#[test]
fn count_line_first_on_stdout() {
    let w = World::w();
    for (verb, noun) in [
        ("callers", " within depth 1"),
        ("callees", " within depth 1"),
        ("impact", " within depth 2"),
    ] {
        let got = w.run(verb, &[], "b().");
        assert!(
            got.head.starts_with(&format!(
                "symbol {} at version 1, commit {}: ",
                stored("b()."),
                w.commit
            )) && got.head.contains(noun),
            "{verb}: {}",
            got.stdout
        );
    }
}

// 32
#[test]
fn json_rows_carry_group_and_trailer_last() {
    let w = World::w();
    for (verb, wanted) in [("callers", "callers"), ("callees", "callees")] {
        let (rows, trailer) = w.json(verb, &[], "d().");
        assert!(
            !rows.is_empty() && rows.iter().all(|r| r["group"] == wanted),
            "{rows:?}"
        );
        assert_eq!(trailer["symbol"], stored("d()."), "{trailer}");
        assert_eq!(trailer["count"], rows.len(), "{trailer}");
        assert_eq!(trailer["commit"], w.commit.as_str(), "{trailer}");
    }
    let (rows, _) = w.json("callers", &[], "d().");
    let first = &rows[0];
    assert_eq!(first["document"], "demo:w.go", "{first}");
    assert_eq!(first["line"], 13, "{first}");
    assert_eq!(first["col"], 2, "{first}");
    assert_eq!(first["role"], "ref", "{first}");
    assert_eq!(first["enclosing"], stored("b()."), "{first}");
    assert_eq!(first["kind"], "method", "{first}");
    assert_eq!(first["source"], Value::Null, "{first}");
    let (rows, trailer) = w.json("impact", &[], "b().");
    let groups: BTreeSet<&str> = rows.iter().filter_map(|r| r["group"].as_str()).collect();
    assert_eq!(groups, BTreeSet::from(["test_files", "users"]), "{rows:?}");
    assert_eq!(trailer["groups"]["users"], 4, "{trailer}");
    assert_eq!(trailer["groups"]["test_files"], 1, "{trailer}");
}

// ----------------------------------------------------------- across the verbs

/// The method symbols of fixture W.
const METHODS: [&str; 8] = [
    "a().", "b().", "c().", "d().", "e().", "g().", "h().", "T#M().",
];

// 33: both verbs read the one `enclosing` column, so this guards the filter
// they share and is not independent evidence.
#[test]
fn callees_is_the_inverse_of_callers() {
    let w = World::w();
    let symbols: BTreeSet<String> = w_documents()
        .iter()
        .flat_map(|d| &d.occurrences)
        .map(|o| o.symbol.replace(" v1.0.0 ", " . "))
        .collect();
    let mut calls = BTreeSet::new();
    for method in METHODS {
        let (rows, _) = w.json("callees", &[], method);
        for callee in reached(&rows).into_keys() {
            calls.insert((stored(method), callee));
        }
    }
    let mut called = BTreeSet::new();
    for symbol in &symbols {
        let (rows, _) = w.json("callers", &["--direct"], symbol);
        for caller in reached(&rows).into_keys() {
            called.insert((caller, symbol.clone()));
        }
    }
    assert!(calls.len() >= 8, "{calls:?}");
    assert_eq!(calls, called);
}

/// The walk of `callers --direct --depth 5`, redone with one point lookup per
/// frontier element over the positions table: what it reaches and how many
/// rows it reads.
fn by_lookups(conn: &rusqlite::Connection, seed: &str) -> (BTreeMap<String, u64>, u64) {
    let mut lookup = conn
        .prepare("SELECT enclosing, def FROM occurrences WHERE symbol = ?1")
        .unwrap();
    let mut seen = BTreeSet::from([seed.to_string()]);
    let mut frontier = vec![seed.to_string()];
    let mut reached = BTreeMap::new();
    let mut read = 0;
    for distance in 1..=5 {
        let mut next = Vec::new();
        for symbol in &frontier {
            let rows = lookup
                .query_map([symbol], |r| {
                    Ok((r.get::<_, Option<String>>(0)?, r.get::<_, bool>(1)?))
                })
                .unwrap();
            for found in rows {
                read += 1;
                if let (Some(user), false) = found.unwrap()
                    && user.ends_with(").")
                    && seen.insert(user.clone())
                {
                    reached.insert(user.clone(), distance);
                    next.push(user);
                }
            }
        }
        frontier = next;
    }
    (reached, read)
}

// 34
#[test]
fn sql_expand_agrees_with_a_point_lookup_reference() {
    let w = World::w();
    for method in METHODS {
        let (rows, trailer) = w.json("callers", &["--direct", "--depth", "5"], method);
        let (wanted, read) = by_lookups(&w.sql(), &stored(method));
        assert_eq!(reached(&rows), wanted, "{method}");
        assert_eq!(trailer["examined"], read, "{method}: {trailer}");
        if read > 1 {
            let cap = (read - 1).to_string();
            let (_, capped) = w.json(
                "callers",
                &["--direct", "--depth", "5", "--work", &cap],
                method,
            );
            assert_eq!(capped["examined"], read - 1, "{method}: {capped}");
        }
    }
}

// 35: the index's paths are relative to the checkout, one directory below the
// git root.
#[test]
fn source_lines_survive_a_checkout_below_the_git_root() {
    let w = World::new_below("mod", &W_FILES);
    w.load(1, &index(w_documents()));
    let checkout = s(&w.checkout);
    // `refs` first: it stands on main, so it fails for the path alone.
    let refs = invoke(&w.db(), "refs", &["--checkout", &checkout], "z().");
    assert_eq!(refs.code, 0, "{}", refs.stderr);
    assert!(
        refs.stdout.contains("\t// i.go line 13\n"),
        "{}",
        refs.stdout
    );
    let got = w.run("callers", &["--checkout", &checkout], "d().");
    assert_eq!(
        got.rows,
        vec![
            format!(
                "{}\t// w.go line 13",
                row("demo:w.go:13", "method", "b().", 1)
            ),
            format!(
                "{}\t// w.go line 23",
                row("demo:w.go:23", "method", "c().", 1)
            ),
        ],
        "{}",
        got.stdout
    );
}

// A guard, not a red test: a bare clone has no working tree to resolve a
// relative path in, and keeps its source lines.
#[test]
fn source_lines_survive_a_bare_clone() {
    let w = World::w();
    let bare = w.dir.path().join("bare.git");
    git(
        w.dir.path(),
        None,
        &["clone", "-q", "--bare", &s(&w.root), &s(&bare)],
    );
    let refs = invoke(&w.db(), "refs", &["--checkout", &s(&bare)], "z().");
    assert_eq!(refs.code, 0, "{}", refs.stderr);
    assert!(
        refs.stdout.contains("\t// i.go line 13\n"),
        "{}",
        refs.stdout
    );
}

// 36
#[test]
fn callees_of_a_repo_without_answering_positions_prints_no_rows_and_the_note() {
    let w = World::w();
    w.load(2, &index(w_documents()));
    let got = w.run("callees", &["--at", "1"], "a().");
    assert!(got.rows.is_empty(), "{}", got.stdout);
    assert_eq!(
        got.notes,
        vec![
            "positions of demo are from version 2, later than version 1: its callees are not read"
        ],
        "{}",
        got.stdout
    );
    assert!(
        got.trailer.starts_with("cut: positions; "),
        "{}",
        got.stdout
    );
}
