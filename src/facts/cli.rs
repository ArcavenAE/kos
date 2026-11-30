//! The `kos facts` commands (aae-orc-xxe3n, PR 3).
//!
//! Text output is for people and escapes a backslash, a tab and a newline in
//! every field as `\\`, `\t` and `\n`. `--json` output is the exact form, one
//! JSON object per line. A command that reads a store never creates one.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::Path;

use serde_json::json;

use super::{Fact, FactStore, Harvest, Version};
use crate::error::{KosError, Result};

/// A refusal of the command itself. The hint is a required argument, so no
/// refusal built here can leave it out.
pub(super) fn refuse(message: impl AsRef<str>, hint: impl AsRef<str>) -> KosError {
    KosError::FactCommand {
        message: format!("{}\n  hint: {}", message.as_ref(), hint.as_ref()),
    }
}

/// A SQLite or I/O error has no hint of its own (both are shared with the rest
/// of kos), so each command's result passes through here and gains one.
pub(super) fn with_hint<T>(result: Result<T>) -> Result<T> {
    result.map_err(|e| match e {
        KosError::Sqlite(_) | KosError::Io(_) => refuse(
            e.to_string(),
            "check that --db names a fact store this kos can read and write, and that the paths are readable and writable",
        ),
        other => other,
    })
}

fn has_extension(path: &Path, wanted: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| wanted.iter().any(|w| e.eq_ignore_ascii_case(w)))
}

/// Backslash, tab and newline, written as `\\`, `\t` and `\n`.
pub(super) fn escape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    for c in field.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
    out
}

pub(super) fn open_existing(db: &Path) -> Result<FactStore> {
    if !db.exists() {
        return Err(refuse(
            format!("no fact store at {}", db.display()),
            "`kos facts load` or `kos facts import` creates one",
        ));
    }
    FactStore::open(db)
}

/// Assert the facts of a harvested-facts YAML file at `at`.
///
/// # Errors
/// Fails on a refused file or a store error.
pub fn load(db: &Path, at: i64, file: &Path) -> Result<()> {
    with_hint(load_inner(db, at, file))
}

fn load_inner(db: &Path, at: i64, file: &Path) -> Result<()> {
    if has_extension(file, &["jsonl"]) {
        return Err(refuse(
            format!(
                "{} is a JSONL export, not a harvested-facts file",
                file.display()
            ),
            "use `kos facts import`",
        ));
    }
    let text = fs::read_to_string(file).map_err(|e| {
        refuse(
            format!("cannot read {}: {e}", file.display()),
            "check the path and that the file is readable",
        )
    })?;
    // Parse before opening, so a refused file creates no store.
    let harvest = Harvest::parse(&text)?;
    super::store_path::ensure_default_parent(db)?;
    let mut store = FactStore::open(db)?;
    let added = store.assert_facts(Version::new(at), &harvest.facts)?;
    println!("loaded {added} facts at version {at}");
    Ok(())
}

/// What `kos facts ingest-scip` was given. The indexer log and the checkout
/// are inputs of the degraded-index check.
pub struct IngestScip<'a> {
    pub db: &'a Path,
    pub at: Option<i64>,
    pub repo: &'a str,
    pub commit: &'a str,
    pub index: &'a Path,
    pub log: &'a Path,
    pub checkout: &'a Path,
    pub go_list: Option<&'a Path>,
}

/// Load the facts of a SCIP index for one repo at version `at`.
///
/// # Errors
/// Fails on an unreadable index or a store error.
pub fn ingest_scip(args: &IngestScip<'_>) -> Result<()> {
    let report = with_hint(super::scip_ingest::ingest(&super::scip_ingest::Request {
        db: args.db,
        at: args.at,
        repo: args.repo,
        commit: args.commit,
        index: args.index,
        log: args.log,
        checkout: args.checkout,
        go_list: args.go_list,
    }))?;
    println!(
        "loaded {} facts and ended {} for {}@{} at version {}",
        report.added, report.ended, args.repo, args.commit, report.version
    );
    println!(
        "filtered: out_of_root_documents={} out_of_root_facts={} local_symbols={} local_facts={}",
        report.out_of_root_documents,
        report.out_of_root_facts,
        report.local_symbols,
        report.local_facts
    );
    println!(
        "positions: written={} removed={}",
        report.positions_written, report.positions_removed
    );
    println!(
        "implements: derived={} unresolved={}",
        report.derived_implements, report.unresolved_impls
    );
    Ok(())
}

/// Replay a JSONL export into an empty store.
///
/// # Errors
/// Fails on a refused file or a store error.
pub fn import(db: &Path, file: &Path) -> Result<()> {
    with_hint(import_inner(db, file))
}

fn import_inner(db: &Path, file: &Path) -> Result<()> {
    if has_extension(file, &["yaml", "yml"]) {
        return Err(refuse(
            format!(
                "{} is a harvested-facts file, not a JSONL export",
                file.display()
            ),
            "use `kos facts load`",
        ));
    }
    let read = || {
        File::open(file).map(BufReader::new).map_err(|e| {
            refuse(
                format!("cannot read {}: {e}", file.display()),
                "check the path and that the file is readable",
            )
        })
    };
    // Check the whole file against a private in-memory store first, so a
    // refused file creates no store at --db, as `load` does.
    FactStore::open_in_memory()?.import_jsonl(read()?)?;
    super::store_path::ensure_default_parent(db)?;
    let mut store = FactStore::open(db)?;
    let rows = store.import_jsonl(read()?)?;
    println!("imported {rows} rows");
    Ok(())
}

/// Write the whole history as JSONL to stdout or to a new file.
///
/// # Errors
/// Fails when `out` exists, or on a store or write error.
pub fn export(db: &Path, out: Option<&Path>) -> Result<()> {
    with_hint(export_inner(db, out))
}

fn export_inner(db: &Path, out: Option<&Path>) -> Result<()> {
    let store = open_existing(db)?;
    match out {
        None => {
            let mut w = BufWriter::new(io::stdout().lock());
            store.export_jsonl(&mut w)?;
            w.flush()?;
        }
        Some(path) => {
            // create_new never overwrites: the check and the create are one call.
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|e| {
                    if e.kind() == io::ErrorKind::AlreadyExists {
                        refuse(
                            format!("{} already exists", path.display()),
                            "choose a new file name; export never overwrites",
                        )
                    } else {
                        refuse(
                            format!("cannot create {}: {e}", path.display()),
                            "check that the directory exists and is writable",
                        )
                    }
                })?;
            let mut w = BufWriter::new(file);
            store.export_jsonl(&mut w)?;
            w.flush()?;
        }
    }
    if store.has_positions()? {
        eprintln!("note: positions are not exported");
    }
    Ok(())
}

fn text_row(sign: Option<char>, fact: &Fact) -> String {
    let fields = format!(
        "{}\t{}\t{}",
        escape(&fact.e),
        escape(&fact.a),
        escape(&fact.v)
    );
    match sign {
        Some(s) => format!("{s}\t{fields}"),
        None => fields,
    }
}

/// Print the facts that hold at `at`.
///
/// # Errors
/// Fails on a store error.
pub fn as_of(
    db: &Path,
    at: i64,
    entity: Option<&str>,
    attribute: Option<&str>,
    json: bool,
) -> Result<()> {
    with_hint(as_of_inner(db, at, entity, attribute, json))
}

fn as_of_inner(
    db: &Path,
    at: i64,
    entity: Option<&str>,
    attribute: Option<&str>,
    json: bool,
) -> Result<()> {
    let store = open_existing(db)?;
    let mut w = BufWriter::new(io::stdout().lock());
    for fact in store.facts_as_of(Version::new(at))? {
        if entity.is_some_and(|e| e != fact.e) || attribute.is_some_and(|a| a != fact.a) {
            continue;
        }
        if json {
            writeln!(w, "{}", json!({"e": fact.e, "a": fact.a, "v": fact.v}))?;
        } else {
            writeln!(w, "{}", text_row(None, &fact))?;
        }
    }
    w.flush()?;
    Ok(())
}

/// Print what changed from `from` to `to`: removed facts first, then added,
/// each group sorted.
///
/// # Errors
/// Fails on a store error.
pub fn diff(db: &Path, from: i64, to: i64, json: bool) -> Result<()> {
    with_hint(diff_inner(db, from, to, json))
}

fn diff_inner(db: &Path, from: i64, to: i64, json: bool) -> Result<()> {
    let store = open_existing(db)?;
    let changes = store.diff(Version::new(from), Version::new(to))?;
    let mut w = BufWriter::new(io::stdout().lock());
    for (op, sign, facts) in [
        ("removed", '-', &changes.removed),
        ("added", '+', &changes.added),
    ] {
        for fact in facts {
            if json {
                writeln!(
                    w,
                    "{}",
                    json!({"op": op, "e": fact.e, "a": fact.a, "v": fact.v})
                )?;
            } else {
                writeln!(w, "{}", text_row(Some(sign), fact))?;
            }
        }
    }
    w.flush()?;
    if store.has_positions()? {
        eprintln!("note: positions are not compared by diff");
    }
    Ok(())
}

/// What a read verb was given besides the store and the query.
pub struct ReadArgs<'a> {
    pub db: &'a Path,
    pub query: &'a str,
    pub at: Option<i64>,
    pub json: bool,
    pub limit: usize,
}

/// Print one row per occurrence of the symbol `args.query` names, its
/// definitions first. `checkout` is the clone to read source lines from.
///
/// # Errors
/// Fails on a missing store, an unresolved query, a `checkout` that is not a git
/// checkout, or a store error.
pub fn refs(args: &ReadArgs<'_>, checkout: Option<&Path>) -> Result<()> {
    with_hint(super::refs::run(args, checkout))
}

/// The occurrences a walk reads before it stops, unless `--work` says
/// otherwise. Set from a measured load by the rule in section 3 of
/// `docs/design/code-graph-read-surface.md` (aae-orc-h0s3l).
pub const WORK_CAP: u64 = 40_000;

/// What a walk verb was given besides what every read takes.
pub struct WalkArgs<'a> {
    pub read: ReadArgs<'a>,
    /// Hops, at least 1.
    pub depth: u32,
    /// The most occurrences to read; 0 means no cap.
    pub work: u64,
    /// List users of every kind, not only functions and methods.
    pub all: bool,
    /// Do not follow the interface methods a method implements.
    pub direct: bool,
    /// The clone to read source lines from.
    pub checkout: Option<&'a Path>,
}

/// Print the functions and methods that use the symbol `args` names, walking
/// `args.depth` hops.
///
/// # Errors
/// Fails on a missing store, an unresolved query, a `checkout` that is not a git
/// checkout, or a store error.
pub fn callers(args: &WalkArgs<'_>) -> Result<()> {
    with_hint(super::calls::callers(args))
}

/// Print what the function or method `args` names uses, walking `args.depth`
/// hops.
///
/// # Errors
/// As [`callers`].
pub fn callees(args: &WalkArgs<'_>) -> Result<()> {
    with_hint(super::calls::callees(args))
}

/// Print what a change to the symbol `args` names touches: its users, the users
/// of the interface methods it implements, its implementers and the test files
/// among them.
///
/// # Errors
/// As [`callers`].
pub fn impact(args: &WalkArgs<'_>) -> Result<()> {
    with_hint(super::calls::impact(args))
}

/// Print the symbols that implement the symbol `args.query` names.
///
/// # Errors
/// Fails on a missing store, an unresolved query, or a store error.
pub fn impls(args: &ReadArgs<'_>) -> Result<()> {
    with_hint(super::read::run(&super::read::IMPLS, args))
}

/// Print the repos that depend on the package `args.query` names.
///
/// # Errors
/// Fails on a missing store, an unresolved query, or a store error.
pub fn dependents(args: &ReadArgs<'_>) -> Result<()> {
    with_hint(super::read::run(&super::read::DEPENDENTS, args))
}
