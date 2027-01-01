//! The answer of `kos facts refs`: one row per occurrence of a symbol, its
//! definitions first (aae-orc-l00v9).
//!
//! A row names the file and line, whether it defines or references the symbol,
//! and the definition it sits in. With `--checkout`, it also carries the source
//! line, read from the git object at the commit the row's repo was indexed at,
//! never from the working tree, and never stored.
//!
//! Positions are kept for each repo's latest load. Where a repo's positions do
//! not answer the version read, and for documents that never had any, the
//! `code/` facts answer: the document is a row `without positions`, counted in
//! the first line, so a zero is never read alone. What else the answer cannot
//! say is written as a note.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use serde_json::{Map, Value, json};

use super::cli::{ReadArgs, escape, refuse};
use super::read::{REFS, resolve};
use super::{FactStore, Version};
use crate::error::Result;

/// One row: an occurrence, with its line and column as the answer prints them
/// (1-based), or a document that names the symbol and has no position here.
struct Row {
    document: String,
    at: Option<(u64, u64)>,
    is_definition: bool,
    enclosing: Option<String>,
}

impl Row {
    fn role(&self) -> &'static str {
        if self.is_definition { "def" } else { "ref" }
    }

    /// The repo and the path of `<repo>:<path>`.
    fn repo_and_path(&self) -> (&str, &str) {
        self.document
            .split_once(':')
            .unwrap_or((&self.document, ""))
    }
}

pub(super) fn repo_of(document: &str) -> &str {
    document.split_once(':').map_or(document, |(repo, _)| repo)
}

/// The version of the latest load of `repo` at or before `version`.
///
/// A load that derived Rust implementers also asserts `load/<repo>@<at>/implements`
/// with a `prov/repo` value. That entity is left out here only because
/// `<at>/implements` does not parse as a version. Nothing else guards it, so a
/// change to this parse must skip that entity on purpose.
fn load_version(store: &FactStore, repo: &str, version: Version) -> Result<Option<i64>> {
    Ok(store
        .entities_with("prov/repo", repo, version)?
        .iter()
        .filter_map(|e| e.rsplit_once('@')?.1.parse().ok())
        .max())
}

/// Whether a repo's positions answer the version read.
pub(super) enum Positions {
    /// They do, and are of this commit.
    Of(String),
    /// The repo has none.
    None,
    /// It has some, which do not, and why: the start of a note.
    Not(String),
}

pub(super) fn positions_at(store: &FactStore, repo: &str, version: Version) -> Result<Positions> {
    let Some(load) = store.position_load(repo)? else {
        return Ok(Positions::None);
    };
    let why = if load.version > version.get() {
        Some(format!("later than version {}", version.get()))
    } else {
        load_version(store, repo, version)?
            .filter(|&latest| latest > load.version)
            .map(|latest| format!("older than its load at version {latest}"))
    };
    Ok(match why {
        None => Positions::Of(load.commit),
        Some(why) => Positions::Not(format!(
            "positions of {repo} are from version {}, {why}",
            load.version
        )),
    })
}

/// The note on a repo whose positions do not answer, whose documents are listed.
pub(super) fn not_placed(why: &str) -> String {
    format!("{why}: its documents are listed without positions")
}

/// The note on `n` documents that never had positions.
pub(super) fn never_placed(n: usize) -> String {
    let have = if n == 1 { "has" } else { "have" };
    format!(
        "{} {have} no recorded positions: `kos facts ingest-scip` records them when it loads the repo again",
        counted(n, "document")
    )
}

/// The note a text answer ends with when it names no checkout.
pub(super) const NO_CHECKOUT: &str =
    "no source lines: --checkout <path> reads them from the indexed commit";

/// Source lines read from the git objects of one checkout.
pub(super) struct Checkout<'a> {
    root: &'a Path,
    /// `./` in a work tree, where an index's paths are relative to the
    /// directory named, which may be below the git root. A bare clone has no
    /// work tree to be below, and takes none.
    here: &'static str,
    /// Whether each commit asked for is in the checkout.
    commits: BTreeMap<String, bool>,
    /// The lines of each `<commit>:<path>` asked for.
    files: BTreeMap<String, Option<Vec<String>>>,
}

impl<'a> Checkout<'a> {
    pub(super) fn open(root: &'a Path) -> Result<Self> {
        let is_checkout = crate::gitenv::git_in(root)
            .args(["rev-parse", "--git-dir"])
            .output()
            .is_ok_and(|out| out.status.success());
        if !is_checkout {
            return Err(refuse(
                format!("{} is not a git checkout", root.display()),
                "pass --checkout the clone that was indexed, or leave it out",
            ));
        }
        let in_work_tree = crate::gitenv::git_in(root)
            .args(["rev-parse", "--is-inside-work-tree"])
            .output()
            .is_ok_and(|out| out.stdout.starts_with(b"true"));
        Ok(Self {
            root,
            here: if in_work_tree { "./" } else { "" },
            commits: BTreeMap::new(),
            files: BTreeMap::new(),
        })
    }

    /// The output of a git command here, or `None` when it fails.
    fn git(&self, args: &[&str]) -> Result<Option<Vec<u8>>> {
        let out = crate::gitenv::git_in(self.root).args(args).output()?;
        Ok(out.status.success().then_some(out.stdout))
    }

    /// Line `line` (1-based) of `path` at `commit`, or why there is none.
    pub(super) fn line(
        &mut self,
        commit: &str,
        path: &str,
        line: u64,
    ) -> Result<std::result::Result<String, String>> {
        if !self.commits.contains_key(commit) {
            let spec = format!("{commit}^{{commit}}");
            let found = self
                .git(&[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    &spec,
                ])?
                .is_some();
            self.commits.insert(commit.to_string(), found);
        }
        if !self.commits[commit] {
            return Ok(Err(format!(
                "commit {commit} is not in the checkout, so its rows have no source line"
            )));
        }
        let spec = format!("{commit}:{}{path}", self.here);
        if !self.files.contains_key(&spec) {
            let lines = self
                .git(&["show", "--end-of-options", &spec])?
                .map(|bytes| {
                    String::from_utf8_lossy(&bytes)
                        .lines()
                        .map(str::to_string)
                        .collect()
                });
            self.files.insert(spec.clone(), lines);
        }
        let text = usize::try_from(line.saturating_sub(1))
            .ok()
            .and_then(|i| self.files[&spec].as_ref()?.get(i));
        Ok(text
            .cloned()
            .ok_or_else(|| format!("no line {line} of {path} at commit {commit}")))
    }
}

/// `n` and the noun, plural unless `n` is 1.
pub(super) fn counted(n: usize, noun: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {noun}{s}")
}

/// Everything one answer says.
struct Answer {
    rows: Vec<Row>,
    /// The commit of each repo that has a positioned row.
    commits: BTreeMap<String, String>,
    /// The documents listed without positions.
    unplaced: usize,
    has_definition_fact: bool,
    notes: BTreeSet<String>,
}

fn gather(store: &FactStore, symbol: &str, version: Version) -> Result<Answer> {
    let defining = store.entities_with("code/defines", symbol, version)?;
    let referencing = store.entities_with("code/references", symbol, version)?;
    let positions = store.positions_of(symbol)?;
    let mut repos: BTreeMap<String, Positions> = BTreeMap::new();
    let named = defining.iter().chain(&referencing).map(|d| repo_of(d));
    for repo in named.chain(positions.iter().map(|(repo, _)| repo.as_str())) {
        if !repos.contains_key(repo) {
            repos.insert(repo.to_string(), positions_at(store, repo, version)?);
        }
    }

    let mut rows = Vec::new();
    let mut commits = BTreeMap::new();
    for (repo, p) in positions {
        let Some(Positions::Of(commit)) = repos.get(&repo) else {
            continue;
        };
        commits.insert(repo.clone(), commit.clone());
        rows.push(Row {
            document: format!("{repo}:{}", p.path),
            at: Some((u64::from(p.line) + 1, u64::from(p.col) + 1)),
            is_definition: p.definition,
            enclosing: p.enclosing,
        });
    }

    let placed: BTreeSet<String> = rows.iter().map(|r| r.document.clone()).collect();
    let mut notes = BTreeSet::new();
    let mut unplaced = BTreeSet::new();
    let mut never = BTreeSet::new();
    for (documents, is_definition) in [(&defining, true), (&referencing, false)] {
        for document in documents.iter().filter(|d| !placed.contains(*d)) {
            match repos.get(repo_of(document)) {
                Some(Positions::Not(why)) => {
                    notes.insert(not_placed(why));
                }
                _ => {
                    never.insert(document);
                }
            }
            unplaced.insert(document);
            rows.push(Row {
                document: document.clone(),
                at: None,
                is_definition,
                enclosing: None,
            });
        }
    }
    if !never.is_empty() {
        notes.insert(never_placed(never.len()));
    }
    rows.sort_by(|a, b| {
        (!a.is_definition, &a.document, a.at).cmp(&(!b.is_definition, &b.document, b.at))
    });
    Ok(Answer {
        rows,
        commits,
        unplaced: unplaced.len(),
        has_definition_fact: !defining.is_empty(),
        notes,
    })
}

pub(super) fn run(args: &ReadArgs<'_>, checkout: Option<&Path>) -> Result<()> {
    let (store, version, built) = super::built::open(args.db, args.at, checkout)?;
    let symbol = resolve(&REFS, &store, version, args.query)?;
    let mut checkout = checkout.map(Checkout::open).transpose()?;
    let Answer {
        rows,
        commits,
        unplaced,
        has_definition_fact,
        mut notes,
    } = gather(&store, &symbol, version)?;

    let count = rows.len();
    let positioned = || rows.iter().filter(|r| r.at.is_some());
    let occurrences = positioned().count();
    let defs = positioned().filter(|r| r.is_definition).count();
    let lines = positioned()
        .map(|r| (&r.document, r.at.map(|(line, _)| line)))
        .collect::<BTreeSet<_>>()
        .len();
    let files = positioned()
        .map(|r| &r.document)
        .collect::<BTreeSet<_>>()
        .len();
    // --limit 0 means no cap.
    let shown = if args.limit == 0 {
        count
    } else {
        count.min(args.limit)
    };
    let truncated = shown < count;

    // One repo: its commit. Several: each as `<repo>@<commit>`.
    let commit = match commits.len() {
        0 => None,
        1 => commits.values().next().cloned(),
        _ => Some(
            commits
                .iter()
                .map(|(repo, c)| format!("{repo}@{c}"))
                .collect::<Vec<_>>()
                .join(", "),
        ),
    };

    let mut sources: Vec<Option<String>> = Vec::with_capacity(shown);
    for row in &rows[..shown] {
        let (repo, path) = row.repo_and_path();
        let source = match (checkout.as_mut(), row.at, commits.get(repo)) {
            (Some(checkout), Some((line, _)), Some(commit)) => {
                match checkout.line(commit, path, line)? {
                    Ok(text) => Some(text),
                    Err(why) => {
                        notes.insert(why);
                        None
                    }
                }
            }
            _ => None,
        };
        sources.push(source);
    }
    if checkout.is_none() && occurrences > 0 {
        notes.insert(NO_CHECKOUT.to_string());
    }
    if defs == 0 && !has_definition_fact {
        notes.insert("no definition of this symbol in the store".to_string());
    }

    let mut w = BufWriter::new(io::stdout().lock());
    if args.json {
        for (row, source) in rows.iter().zip(&sources) {
            let mut record = json!({
                REFS.item: row.document,
                "line": row.at.map(|(line, _)| line),
                "col": row.at.map(|(_, col)| col),
                "role": row.role(),
                "enclosing": row.enclosing,
                "source": source,
            });
            if built.stale(&row.document) {
                record["stale"] = Value::Bool(true);
            }
            writeln!(w, "{record}")?;
        }
        let mut trailer = Map::new();
        trailer.insert("query".into(), Value::from(args.query));
        trailer.insert(REFS.noun.into(), Value::from(symbol));
        trailer.insert("at".into(), Value::from(version.get()));
        trailer.insert("count".into(), Value::from(count));
        trailer.insert("truncated".into(), Value::from(truncated));
        trailer.insert("commit".into(), Value::from(commit));
        trailer.insert("defs".into(), Value::from(defs));
        trailer.insert("lines".into(), Value::from(lines));
        trailer.insert("without_positions".into(), Value::from(unplaced));
        trailer.insert("notes".into(), json!(notes));
        trailer.insert("built".into(), built.json());
        writeln!(w, "{}", Value::Object(trailer))?;
        w.flush()?;
        return Ok(());
    }
    let commit = commit.map_or_else(String::new, |c| format!(", commit {}", escape(&c)));
    let without = if unplaced > 0 {
        format!(", {} without positions", counted(unplaced, "document"))
    } else {
        String::new()
    };
    let showing = if truncated {
        format!(", showing {shown}")
    } else {
        String::new()
    };
    writeln!(
        w,
        "{} {} at version {}{commit}: {} on {} in {}, {}{without}{showing}",
        REFS.noun,
        escape(&symbol),
        version.get(),
        counted(occurrences, "occurrence"),
        counted(lines, "line"),
        counted(files, "file"),
        counted(defs, "def"),
    )?;
    writeln!(w, "{}", built.line())?;
    for (row, source) in rows.iter().zip(&sources) {
        let document = escape(&row.document);
        let role = row.role();
        let stale = if built.stale(&row.document) {
            "\tstale"
        } else {
            ""
        };
        match row.at {
            Some((line, _)) => {
                let enclosing = row.enclosing.as_deref().map_or("-".to_string(), escape);
                write!(w, "{document}:{line}\t{role}\t{enclosing}")?;
                if let Some(source) = source {
                    write!(w, "\t{}", escape(source.trim()))?;
                }
                writeln!(w, "{stale}")?;
            }
            None => writeln!(w, "{document}\t{role}\twithout positions{stale}")?,
        }
    }
    for note in &notes {
        writeln!(w, "note: {}", escape(note))?;
    }
    w.flush()?;
    Ok(())
}
