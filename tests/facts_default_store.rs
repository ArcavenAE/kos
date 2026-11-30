//! `kos facts` without `--db`: one default store per remote, outside the
//! working tree (aae-orc-mwws7, the T-store ticket of aae-orc-hypo3; design
//! `docs/design/code-graph-store-and-staleness.md` section 2, rulings R1, R1a,
//! R2 and R2a).
//!
//! Every test drives the real binary in a tempdir. Each run gets a scratch
//! HOME and cache directory, no global or system git config (an `insteadOf`
//! rule would rewrite the remote), and none of GIT_DIR, GIT_WORK_TREE or
//! GIT_INDEX_FILE, so a read cannot see the clone that holds these tests.
//!
//! The command shapes these tests are built to:
//!
//! ```text
//! kos facts where [--checkout DIR] [--json]   # prints the path and the key
//! kos facts refs|impls|dependents|as-of|... [no --db]   # reads the default store
//! kos facts ingest-scip [no --db] ...          # writes the default store
//! ```
//!
//! `where` prints two lines, `path: <store file>` and `key: <host/owner/repo>`.
//! A refusal exits nonzero and prints a `hint:` line that names `--db`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kos::facts::{Fact, FactStore, Version};
use scip::types::{Document, Index, Metadata, Occurrence, SymbolInformation, ToolInfo};
use tempfile::TempDir;

const DEFINITION: i32 = 1;

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

fn s(path: &Path) -> String {
    path.to_str().unwrap().to_string()
}

fn has_hint_naming_db(stderr: &str) -> bool {
    stderr
        .lines()
        .any(|l| l.trim_start().starts_with("hint:") && l.contains("--db"))
}

struct World {
    dir: TempDir,
}

impl World {
    fn new() -> Self {
        let w = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(w.home()).unwrap();
        w
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    /// Run kos in `cwd` with the scratch HOME and cache directory.
    fn kos_with_home(&self, home: &Path, cwd: &Path, args: &[&str]) -> Out {
        let out = Command::new(env!("CARGO_BIN_EXE_kos"))
            .args(args)
            .current_dir(cwd)
            .env_remove("KOS_WORKSPACE")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("HOME", home)
            .env("XDG_CACHE_HOME", home.join(".cache"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        Out {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8(out.stderr).unwrap(),
        }
    }

    fn kos(&self, cwd: &Path, args: &[&str]) -> Out {
        self.kos_with_home(&self.home(), cwd, args)
    }

    fn git(&self, cwd: &Path, args: &[&str]) -> String {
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
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8(out.stdout).unwrap()
    }

    /// Commit what the checkout has staged and return the new `HEAD`: the
    /// ingest refuses a `--commit` that is not the checkout's `HEAD`.
    fn commit(&self, checkout: &Path) -> String {
        self.git(
            checkout,
            &["commit", "-q", "--allow-empty", "-m", "fixture"],
        );
        self.git(checkout, &["rev-parse", "HEAD"])
            .trim()
            .to_string()
    }

    /// A git checkout named `name` with a Go module's two files tracked, and
    /// `origin` set to `remote` when one is given.
    /// A checkout that will be committed in (every one that reaches `ingest_args`)
    /// takes a remote on a host that cannot be GitHub, so its unsigned fixture
    /// commits stay inside the throwaway-scratch exception: a repository with a
    /// GitHub remote counts as one that could be pushed, and its commits are signed.
    fn checkout(&self, name: &str, remote: Option<&str>) -> PathBuf {
        let root = self.dir.path().join(name);
        for (path, text) in [("main.go", "package main\n"), ("pkg/a.go", "package pkg\n")] {
            let full = root.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }
        self.git(&root, &["init", "-q"]);
        self.git(&root, &["add", "."]);
        if let Some(url) = remote {
            self.git(&root, &["remote", "add", "origin", url]);
        }
        root
    }

    /// `kos facts where` in `cwd`, parsed into (path, key).
    fn where_in(&self, cwd: &Path) -> (PathBuf, String) {
        let out = self.kos(cwd, &["facts", "where"]);
        assert_eq!(out.code, 0, "where failed: {}", out.stderr);
        parse_where(&out.stdout)
    }

    fn ingest_args(&self, repo: &str, checkout: &Path) -> Vec<String> {
        let idx_path = self.dir.path().join(format!("{repo}.scip"));
        scip::write_message_to_file(&idx_path, go_index()).unwrap();
        let log_path = self.dir.path().join(format!("{repo}.log"));
        fs::write(&log_path, "scip-go 0.2.7\nexit: 0\n").unwrap();
        let head = self.commit(checkout);
        [
            "facts",
            "ingest-scip",
            "--at",
            "1",
            "--repo",
            repo,
            "--commit",
            &head,
            "--index",
            &s(&idx_path),
            "--log",
            &s(&log_path),
            "--checkout",
            &s(checkout),
        ]
        .iter()
        .map(|a| (*a).to_string())
        .collect()
    }
}

fn parse_where(stdout: &str) -> (PathBuf, String) {
    let field = |name: &str| {
        stdout
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .unwrap_or_else(|| panic!("no `{name}` line in {stdout:?}"))
            .trim()
            .to_string()
    };
    (PathBuf::from(field("path: ")), field("key: "))
}

/// Every path under `root`, relative, sorted.
fn listing(root: &Path) -> BTreeSet<PathBuf> {
    walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .map(|e| e.unwrap().path().strip_prefix(root).unwrap().to_path_buf())
        .collect()
}

fn occurrence(symbol: &str, roles: i32, line: i32) -> Occurrence {
    let mut o = Occurrence::new();
    o.symbol = symbol.to_string();
    o.symbol_roles = roles;
    o.range = vec![line, 0, 3];
    o
}

/// A healthy two-file scip-go index: `main.go` references `Run()`, which
/// `pkg/a.go` defines.
fn go_index() -> Index {
    let module = "github.com/x/demo";
    let main_sym = format!("scip-go gomod {module} v1.2.3 `{module}`/main().");
    let run_sym = format!("scip-go gomod {module} v1.2.3 `{module}/pkg`/Run().");
    let mut info = ToolInfo::new();
    info.name = "scip-go".to_string();
    info.version = "0.2.7".to_string();
    let mut meta = Metadata::new();
    meta.tool_info = Some(info).into();
    let mut idx = Index::new();
    idx.metadata = Some(meta).into();
    let mut main_doc = Document::new();
    main_doc.relative_path = "main.go".to_string();
    main_doc
        .occurrences
        .push(occurrence(&main_sym, DEFINITION, 0));
    main_doc.occurrences.push(occurrence(&run_sym, 0, 100));
    let mut pkg_doc = Document::new();
    pkg_doc.relative_path = "pkg/a.go".to_string();
    pkg_doc
        .occurrences
        .push(occurrence(&run_sym, DEFINITION, 0));
    let mut sym = SymbolInformation::new();
    sym.symbol = run_sym;
    pkg_doc.symbols.push(sym);
    idx.documents.push(main_doc);
    idx.documents.push(pkg_doc);
    idx
}

// ------------------------------------------------------------------ the tests

#[test]
fn without_db_reads_and_ingests_use_the_default_store_for_the_remote() {
    // Inverts the --db-is-required case in tests/facts_cli.rs on purpose: a read
    // with no --db used to exit 2 ("there is no default location"); now it reads the store that
    // belongs to the checkout's remote.
    let w = World::new();
    let repo = w.checkout(
        "demo",
        Some("https://git.example.invalid/ArcavenAE/demo.git"),
    );
    let args = w.ingest_args("demo", &repo);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();

    let ingest = w.kos(&repo, &refs);
    assert_eq!(ingest.code, 0, "ingest with no --db: {}", ingest.stderr);

    let (path, _key) = w.where_in(&repo);
    assert!(
        path.is_file(),
        "the ingest wrote the default store {path:?}"
    );
    assert!(
        path.starts_with(w.home()),
        "the default store is under the user's cache directory, got {path:?}"
    );

    let read = w.kos(&repo, &["facts", "refs", "Run()."]);
    assert_eq!(read.code, 0, "refs with no --db: {}", read.stderr);
    assert!(
        read.stdout.contains("main.go"),
        "refs reads the default store; stdout: {:?}",
        read.stdout
    );
}

#[test]
fn the_default_store_is_never_inside_the_working_tree() {
    let w = World::new();
    let repo = w.checkout(
        "demo",
        Some("https://git.example.invalid/ArcavenAE/demo.git"),
    );
    let (path, _) = w.where_in(&repo);
    let repo_real = repo.canonicalize().unwrap();
    assert!(
        !path.starts_with(&repo) && !path.starts_with(&repo_real),
        "the default store {path:?} is inside the working tree {repo:?}"
    );

    // A HOME that sits inside the checkout would put the cache there. That
    // is refused, naming --db, and nothing is written.
    let inside = repo.join("home-inside");
    fs::create_dir_all(&inside).unwrap();
    let before = listing(&inside);
    let out = w.kos_with_home(&inside, &repo, &["facts", "where"]);
    assert_ne!(
        out.code, 0,
        "a cache inside the working tree must be refused"
    );
    assert!(has_hint_naming_db(&out.stderr), "stderr: {:?}", out.stderr);
    let args = w.ingest_args("demo", &repo);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let ingest = w.kos_with_home(&inside, &repo, &refs);
    assert_ne!(ingest.code, 0, "the ingest must be refused too");
    assert_eq!(
        listing(&inside),
        before,
        "nothing was written inside the tree"
    );
}

#[test]
fn a_checkout_with_no_remote_is_refused_with_a_hint_naming_db() {
    let w = World::new();
    let repo = w.checkout("noremote", None);
    for args in [
        vec!["facts", "where"],
        vec!["facts", "refs", "Run()."],
        vec!["facts", "as-of", "--at", "1"],
    ] {
        let out = w.kos(&repo, &args);
        assert_ne!(out.code, 0, "{args:?} must be refused");
        assert!(
            has_hint_naming_db(&out.stderr),
            "{args:?}: a hint line must name --db; stderr: {:?}",
            out.stderr
        );
    }
    assert!(
        listing(&w.home()).is_empty(),
        "a refusal writes nothing under HOME"
    );
}

#[test]
fn store_key_scp_and_https_agree() {
    let w = World::new();
    let https = w.checkout("a", Some("https://github.com/ArcavenAE/kos.git"));
    let scp = w.checkout("b", Some("git@github.com:ArcavenAE/kos.git"));
    let (path_a, key_a) = w.where_in(&https);
    let (path_b, key_b) = w.where_in(&scp);
    assert_eq!(key_a, "github.com/ArcavenAE/kos");
    assert_eq!(key_a, key_b);
    assert_eq!(path_a, path_b, "one remote, one store");
}

#[test]
fn store_key_normalization_table() {
    let w = World::new();
    let cases = [
        (
            "https://github.com/ArcavenAE/kos",
            "github.com/ArcavenAE/kos",
        ),
        (
            "https://github.com/ArcavenAE/kos.git",
            "github.com/ArcavenAE/kos",
        ),
        (
            "https://github.com/ArcavenAE/kos/",
            "github.com/ArcavenAE/kos",
        ),
        (
            "https://github.com/ArcavenAE/kos.git/",
            "github.com/ArcavenAE/kos",
        ),
        (
            "https://user@github.com/ArcavenAE/kos",
            "github.com/ArcavenAE/kos",
        ),
        (
            "https://user:token@github.com/ArcavenAE/kos",
            "github.com/ArcavenAE/kos",
        ),
        (
            "ssh://git@github.com/ArcavenAE/kos.git",
            "github.com/ArcavenAE/kos",
        ),
        (
            "ssh://git@github.com:22/ArcavenAE/kos.git",
            "github.com/ArcavenAE/kos",
        ),
        (
            "https://github.com:443/ArcavenAE/kos",
            "github.com/ArcavenAE/kos",
        ),
        ("git@github.com:ArcavenAE/kos", "github.com/ArcavenAE/kos"),
        (
            "git@github.com:ArcavenAE/kos.git",
            "github.com/ArcavenAE/kos",
        ),
        (
            "https://GitHub.COM/ArcavenAE/kos",
            "github.com/ArcavenAE/kos",
        ),
        // only the host is lowercased
        (
            "https://github.com/arcavenae/kos",
            "github.com/arcavenae/kos",
        ),
        // a port that is not the scheme's default stays part of the host
        (
            "https://git.example.com:8443/o/r.git",
            "git.example.com:8443/o/r",
        ),
        // a nested group keeps every part
        (
            "https://gitlab.example.com/g/sub/r.git",
            "gitlab.example.com/g/sub/r",
        ),
    ];
    for (n, (url, want)) in cases.iter().enumerate() {
        let repo = w.checkout(&format!("c{n}"), Some(url));
        let (_, key) = w.where_in(&repo);
        assert_eq!(&key, want, "remote {url}");
    }
    // the hash keeps two keys whose slugs match apart
    let a = w.checkout("slug-a", Some("https://example.com/a_b/c"));
    let b = w.checkout("slug-b", Some("https://example.com/a/b_c"));
    assert_ne!(w.where_in(&a).0, w.where_in(&b).0);
}

#[test]
fn store_key_refuses_dotdot_and_empty_parts() {
    let w = World::new();
    for (n, url) in [
        "https://github.com/../kos",
        "https://github.com/ArcavenAE/..",
        "https://github.com//kos",
        "git@github.com:ArcavenAE//kos.git",
        "https://github.com/ArcavenAE/./kos",
    ]
    .iter()
    .enumerate()
    {
        let repo = w.checkout(&format!("bad{n}"), Some(url));
        let out = w.kos(&repo, &["facts", "where"]);
        assert_ne!(out.code, 0, "remote {url} must be refused");
        assert!(
            has_hint_naming_db(&out.stderr),
            "remote {url}: stderr {:?}",
            out.stderr
        );
    }
}

#[test]
fn where_prints_the_path_and_key_and_creates_nothing() {
    let w = World::new();
    let repo = w.checkout("demo", Some("https://github.com/ArcavenAE/demo.git"));
    let home_before = listing(&w.home());
    let repo_before = listing(&repo);
    let out = w.kos(&repo, &["facts", "where"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    let (path, key) = parse_where(&out.stdout);
    assert_eq!(key, "github.com/ArcavenAE/demo");
    assert!(path.ends_with("facts.db"), "{path:?}");
    assert!(path.starts_with(w.home()), "{path:?}");
    assert!(!path.exists(), "where must not create the store");
    assert_eq!(
        listing(&w.home()),
        home_before,
        "where creates no directory"
    );
    assert_eq!(
        listing(&repo),
        repo_before,
        "where writes nothing in the tree"
    );

    let json = w.kos(&repo, &["facts", "where", "--json"]);
    assert_eq!(json.code, 0, "{}", json.stderr);
    let v: serde_json::Value = serde_json::from_str(json.stdout.trim()).unwrap();
    assert_eq!(v["key"], key);
    assert_eq!(v["path"], s(&path));

    // --checkout names the checkout when the working directory is elsewhere
    let elsewhere = w.dir.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let named = w.kos(&elsewhere, &["facts", "where", "--checkout", &s(&repo)]);
    assert_eq!(named.code, 0, "{}", named.stderr);
    assert_eq!(parse_where(&named.stdout).0, path);
}

#[test]
fn a_fork_and_its_upstream_get_different_stores() {
    let w = World::new();
    let fork = w.checkout("fork", Some("https://github.com/someone/kos.git"));
    w.git(
        &fork,
        &[
            "remote",
            "add",
            "upstream",
            "https://github.com/ArcavenAE/kos.git",
        ],
    );
    let upstream = w.checkout("up", Some("https://github.com/ArcavenAE/kos.git"));
    let (fork_path, fork_key) = w.where_in(&fork);
    let (up_path, up_key) = w.where_in(&upstream);
    assert_eq!(
        fork_key, "github.com/someone/kos",
        "the key comes from origin"
    );
    assert_eq!(up_key, "github.com/ArcavenAE/kos");
    assert_ne!(
        fork_path, up_path,
        "a fork never shares its upstream's store"
    );
}

#[test]
fn db_still_overrides_the_default() {
    // A guard: green today, and it must stay green.
    let w = World::new();
    let repo = w.checkout("demo", Some("https://github.com/ArcavenAE/demo.git"));
    let db = w.dir.path().join("explicit.db");
    FactStore::open(&db)
        .unwrap()
        .assert_facts(Version::new(1), &[Fact::new("a.go", "REFERENCES", "sym")])
        .unwrap();
    let home_before = listing(&w.home());
    let out = w.kos(&repo, &["facts", "as-of", "--db", &s(&db), "--at", "1"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("a.go"), "{:?}", out.stdout);
    assert_eq!(
        listing(&w.home()),
        home_before,
        "--db reads touch no default store"
    );
}

// ---- review round 1 on kos#246: no credential in a message, no store
// directory left by a refused write, and a private cache directory ----

#[test]
fn a_refused_remote_never_echoes_its_userinfo() {
    let w = World::new();
    for (n, url) in [
        "https://user:hunter2token@github.com//kos",
        "https://hunter2token@github.com/ArcavenAE/..",
        "hunter2token@github.com:ArcavenAE//kos.git",
        "user:hunter2token@github.com:ArcavenAE//kos.git",
        "https://user:hunter2token@github.com/onlyone",
    ]
    .iter()
    .enumerate()
    {
        let repo = w.checkout(&format!("secret{n}"), Some(url));
        let out = w.kos(&repo, &["facts", "where"]);
        assert_ne!(out.code, 0, "remote {url} must be refused");
        assert!(
            !out.stderr.contains("hunter2token") && !out.stdout.contains("hunter2token"),
            "remote {url} leaked its userinfo: {:?}",
            out.stderr
        );
        assert!(
            out.stderr.contains("github.com"),
            "the refusal still names the host, so a reader can find the remote: {:?}",
            out.stderr
        );
    }
}

#[test]
fn a_refused_write_leaves_no_store_directory() {
    let w = World::new();
    let repo = w.checkout("demo", Some("https://github.com/ArcavenAE/demo.git"));
    let missing = s(&w.dir.path().join("does-not-exist"));
    let missing_yaml = format!("{missing}.yaml");
    let missing_jsonl = format!("{missing}.jsonl");
    let ingest_missing_index = vec![
        "facts",
        "ingest-scip",
        "--at",
        "1",
        "--repo",
        "demo",
        "--commit",
        "c1",
        "--index",
        &missing,
        "--log",
        &missing,
        "--checkout",
        &repo.to_str().unwrap(),
    ];
    for args in [
        vec!["facts", "load", "--at", "1", missing_yaml.as_str()],
        vec!["facts", "import", missing_jsonl.as_str()],
        ingest_missing_index,
    ] {
        let out = w.kos(&repo, &args);
        assert_ne!(out.code, 0, "{args:?} must be refused");
        assert!(
            listing(&w.home()).is_empty(),
            "{args:?} left {:?} under HOME",
            listing(&w.home())
        );
    }
}

#[cfg(unix)]
#[test]
fn the_default_store_directories_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let w = World::new();
    let repo = w.checkout(
        "demo",
        Some("https://git.example.invalid/ArcavenAE/demo.git"),
    );
    let args = w.ingest_args("demo", &repo);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let ingest = w.kos(&repo, &refs);
    assert_eq!(ingest.code, 0, "{}", ingest.stderr);
    let (path, _) = w.where_in(&repo);
    let slug_dir = path.parent().unwrap();
    let facts_dir = slug_dir.parent().unwrap();
    assert!(facts_dir.ends_with("kos/facts"), "{facts_dir:?}");
    for dir in [facts_dir, slug_dir] {
        let mode = fs::metadata(dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o700,
            "{dir:?} holds symbols from private repositories"
        );
    }
}

// ---- the fold with main (kos#249 added refs --checkout): a verb that takes
// --checkout resolves its default store from that checkout ----

#[test]
fn refs_with_checkout_reads_the_store_of_that_checkout() {
    let w = World::new();
    let a = w.checkout("a", Some("https://git.example.invalid/ArcavenAE/a.git"));
    let b = w.checkout("b", Some("https://git.example.invalid/ArcavenAE/b.git"));
    let args = w.ingest_args("a", &a);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let ingest = w.kos(&a, &refs);
    assert_eq!(ingest.code, 0, "ingest into a's store: {}", ingest.stderr);

    // From b, with --checkout a: a's store.
    let read = w.kos(&b, &["facts", "refs", "--checkout", &s(&a), "Run()."]);
    assert_eq!(read.code, 0, "refs --checkout a, run in b: {}", read.stderr);
    assert!(
        read.stdout.contains("main.go"),
        "it reads a's store; stdout: {:?}",
        read.stdout
    );

    // From b with no --checkout: b's store, which holds nothing.
    let own = w.kos(&b, &["facts", "refs", "Run()."]);
    assert_ne!(own.code, 0, "b has no store of its own");
    assert!(
        has_hint_naming_db(&own.stderr) || own.stderr.contains("no fact store"),
        "{:?}",
        own.stderr
    );
}

#[test]
fn walk_verbs_with_checkout_read_the_store_of_that_checkout() {
    let w = World::new();
    let a = w.checkout("a", Some("https://git.example.invalid/ArcavenAE/a.git"));
    let b = w.checkout("b", Some("https://git.example.invalid/ArcavenAE/b.git"));
    let args = w.ingest_args("a", &a);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let ingest = w.kos(&a, &refs);
    assert_eq!(ingest.code, 0, "ingest into a's store: {}", ingest.stderr);

    let mut wrong = Vec::new();
    for verb in ["callers", "callees", "impact"] {
        // From b, with --checkout a: a's store.
        let read = w.kos(&b, &["facts", verb, "--checkout", &s(&a), "Run()."]);
        if read.code != 0 || !read.stdout.contains("/pkg`/Run().") {
            wrong.push(format!(
                "{verb} --checkout a, run in b, reads a's store: exit {}, {:?}",
                read.code, read.stderr
            ));
        }
        // With no --checkout: the working directory's store.
        let here = w.kos(&a, &["facts", verb, "Run()."]);
        if here.code != 0 || !here.stdout.contains("/pkg`/Run().") {
            wrong.push(format!(
                "{verb} in a reads a's store: exit {}, {:?}",
                here.code, here.stderr
            ));
        }
        // From b with no --checkout: b's store, which holds nothing.
        let own = w.kos(&b, &["facts", verb, "Run()."]);
        if own.code == 0
            || !(has_hint_naming_db(&own.stderr) || own.stderr.contains("no fact store"))
        {
            wrong.push(format!(
                "{verb} in b finds no store: exit {}, {:?}",
                own.code, own.stderr
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
