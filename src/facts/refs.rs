//! The answer of `kos facts refs`: one row per occurrence of a symbol, its
//! definitions first (aae-orc-l00v9).
//!
//! A row names the file and line, whether it defines or references the symbol,
//! and the definition it sits in. With `--checkout`, it also carries the source
//! line, read from the git object at the commit the row's repo was indexed at,
//! never from the working tree, and never stored. What the answer cannot say is
//! written as a note.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use serde_json::{Map, Value, json};

use super::cli::{ReadArgs, escape, open_existing, refuse};
use super::read::{REFS, read_version, resolve};
use super::{FactStore, Version};
use crate::error::Result;

/// One occurrence, with lines and columns as the answer prints them, 1-based.
struct Row {
    document: String,
    line: u64,
    col: u64,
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

/// The one value of `a` on `e`.
fn value(store: &FactStore, e: &str, a: &str, version: Version) -> Result<Option<String>> {
    Ok(store.values_of(e, a, version)?.into_iter().next())
}

/// The row of the occurrence `entity` of `symbol`, or `None` for facts that do
/// not make one.
fn row_of(store: &FactStore, entity: &str, symbol: &str, version: Version) -> Result<Option<Row>> {
    // `occ/<repo>:<path>:<symbol>:<n>`: the symbol is known, so what stands
    // before it is the document.
    let document = entity
        .strip_prefix("occ/")
        .and_then(|rest| rest.rsplit_once(':'))
        .and_then(|(rest, _rank)| rest.strip_suffix(symbol))
        .and_then(|rest| rest.strip_suffix(':'));
    let one_based = |a: &str| -> Result<Option<u64>> {
        Ok(value(store, entity, a, version)?
            .and_then(|v| v.parse::<u64>().ok())
            .map(|n| n.saturating_add(1)))
    };
    let (Some(document), Some(line), Some(col), Some(role)) = (
        document,
        one_based("occ/line")?,
        one_based("occ/col")?,
        value(store, entity, "occ/role", version)?,
    ) else {
        return Ok(None);
    };
    Ok(Some(Row {
        document: document.to_string(),
        line,
        col,
        is_definition: role == "def",
        enclosing: value(store, entity, "occ/in", version)?,
    }))
}

/// The commit of the latest load of `repo` at or before `version`.
fn commit_of(store: &FactStore, repo: &str, version: Version) -> Result<Option<String>> {
    let latest = store
        .entities_with("prov/repo", repo, version)?
        .into_iter()
        .filter_map(|e| {
            let at: i64 = e.rsplit_once('@')?.1.parse().ok()?;
            Some((at, e))
        })
        .max();
    match latest {
        Some((_, load)) => value(store, &load, "prov/commit", version),
        None => Ok(None),
    }
}

/// Source lines read from the git objects of one checkout.
struct Checkout<'a> {
    root: &'a Path,
    /// Whether each commit asked for is in the checkout.
    commits: BTreeMap<String, bool>,
    /// The lines of each `<commit>:<path>` asked for.
    files: BTreeMap<String, Option<Vec<String>>>,
}

impl<'a> Checkout<'a> {
    fn open(root: &'a Path) -> Result<Self> {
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
        Ok(Self {
            root,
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
    fn line(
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
        let spec = format!("{commit}:{path}");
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
fn counted(n: usize, noun: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {noun}{s}")
}

/// Everything one answer says.
struct Answer {
    rows: Vec<Row>,
    /// The documents that name the symbol and hold no occurrence of it.
    unplaced: usize,
    has_definition_fact: bool,
}

fn gather(store: &FactStore, symbol: &str, version: Version) -> Result<Answer> {
    let mut rows = Vec::new();
    for entity in store.entities_with("occ/symbol", symbol, version)? {
        rows.extend(row_of(store, &entity, symbol, version)?);
    }
    rows.sort_by(|a, b| {
        (!a.is_definition, &a.document, a.line, a.col).cmp(&(
            !b.is_definition,
            &b.document,
            b.line,
            b.col,
        ))
    });
    let defining = store.entities_with("code/defines", symbol, version)?;
    let has_definition_fact = !defining.is_empty();
    let mut unplaced: BTreeSet<String> = defining.into_iter().collect();
    unplaced.extend(store.entities_with("code/references", symbol, version)?);
    for row in &rows {
        unplaced.remove(&row.document);
    }
    Ok(Answer {
        rows,
        unplaced: unplaced.len(),
        has_definition_fact,
    })
}

pub(super) fn run(args: &ReadArgs<'_>, checkout: Option<&Path>) -> Result<()> {
    let store = open_existing(args.db)?;
    let version = read_version(&store, args.db, args.at)?;
    let symbol = resolve(&REFS, &store, version, args.query)?;
    let mut checkout = checkout.map(Checkout::open).transpose()?;
    let Answer {
        rows,
        unplaced,
        has_definition_fact,
    } = gather(&store, &symbol, version)?;

    let count = rows.len();
    let defs = rows.iter().filter(|r| r.is_definition).count();
    let lines = rows
        .iter()
        .map(|r| (&r.document, r.line))
        .collect::<BTreeSet<_>>()
        .len();
    let files = rows
        .iter()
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

    let mut commits: BTreeMap<&str, Option<String>> = BTreeMap::new();
    for row in &rows {
        let repo = row.repo_and_path().0;
        if !commits.contains_key(repo) {
            commits.insert(repo, commit_of(&store, repo, version)?);
        }
    }
    // One repo: its commit. Several: each as `<repo>@<commit>`.
    let commit = match commits.len() {
        1 => commits.values().next().cloned().flatten(),
        _ => {
            let each: Vec<String> = commits
                .iter()
                .filter_map(|(repo, c)| c.as_ref().map(|c| format!("{repo}@{c}")))
                .collect();
            (!each.is_empty()).then(|| each.join(", "))
        }
    };

    let mut notes: BTreeSet<String> = BTreeSet::new();
    let mut sources: Vec<Option<String>> = Vec::with_capacity(shown);
    for row in &rows[..shown] {
        let (repo, path) = row.repo_and_path();
        let source = match (checkout.as_mut(), commits.get(repo).cloned().flatten()) {
            (None, _) => None,
            (Some(_), None) => {
                notes.insert(format!(
                    "no commit is recorded for {repo}, so its rows have no source line"
                ));
                None
            }
            (Some(checkout), Some(commit)) => match checkout.line(&commit, path, row.line)? {
                Ok(text) => Some(text),
                Err(why) => {
                    notes.insert(why);
                    None
                }
            },
        };
        sources.push(source);
    }
    if checkout.is_none() && count > 0 {
        notes.insert(
            "no source lines: --checkout <path> reads them from the indexed commit".to_string(),
        );
    }
    if defs == 0 && !has_definition_fact {
        notes.insert("no definition of this symbol in the store".to_string());
    }
    if unplaced > 0 {
        let have = if unplaced == 1 { "has" } else { "have" };
        notes.insert(format!(
            "{} {have} no recorded positions: `kos facts ingest-scip` records them when it loads the repo again",
            counted(unplaced, "document")
        ));
    }

    let mut w = BufWriter::new(io::stdout().lock());
    if args.json {
        for (row, source) in rows.iter().zip(&sources) {
            writeln!(
                w,
                "{}",
                json!({
                    REFS.item: row.document,
                    "line": row.line,
                    "col": row.col,
                    "role": row.role(),
                    "enclosing": row.enclosing,
                    "source": source,
                })
            )?;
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
        trailer.insert("notes".into(), json!(notes));
        writeln!(w, "{}", Value::Object(trailer))?;
        w.flush()?;
        return Ok(());
    }
    let commit = commit.map_or_else(String::new, |c| format!(", commit {}", escape(&c)));
    let showing = if truncated {
        format!(", showing {shown}")
    } else {
        String::new()
    };
    writeln!(
        w,
        "{} {} at version {}{commit}: {} on {} in {}, {}{showing}",
        REFS.noun,
        escape(&symbol),
        version.get(),
        counted(count, "occurrence"),
        counted(lines, "line"),
        counted(files, "file"),
        counted(defs, "def"),
    )?;
    for (row, source) in rows.iter().zip(&sources) {
        write!(
            w,
            "{}:{}\t{}\t{}",
            escape(&row.document),
            row.line,
            row.role(),
            row.enclosing.as_deref().map_or("-".to_string(), escape),
        )?;
        if let Some(source) = source {
            write!(w, "\t{}", escape(source.trim()))?;
        }
        writeln!(w)?;
    }
    for note in &notes {
        writeln!(w, "note: {}", escape(note))?;
    }
    w.flush()?;
    Ok(())
}
