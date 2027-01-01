//! What a read was built at, and whether the checkout has moved past it
//! (aae-orc-hypo3; design `docs/design/code-graph-store-and-staleness.md`
//! section 4).
//!
//! A read uses the newest load whose `prov/commit` is the checkout's `HEAD`, so
//! two clones that share a store each read their own commit. With no such load,
//! or with `--at`, it reads the version asked for and states the commit of the
//! newest load at or below it. The words for the tree are a closed set:
//! `current`, `moved`, `dirty`, and `unchecked`, which always gives its reason.
//!
//! The whole repository is compared, whatever directory was indexed or named,
//! and a row is matched by the directory the load records. A store of several
//! repositories gets one statement for each, the checkout's first. A changed
//! submodule is listed once, by its path: its checked-out commit or its files
//! differ, and every row inside it is stale.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::cli::{escape, open_existing};
use super::read::read_version;
use super::{FactStore, Version};
use crate::error::Result;

/// How many changed files an answer names; `changed_count` is the total.
const CHANGED_SHOWN: usize = 20;

const NO_COMMIT: &str = "the store records no commit";
const TWO_COMMITS: &str = "the load holds two commits";
const NO_CHECKOUT: &str = "no checkout";
const NOT_IN_CLONE: &str = "the commit is not in this clone";
const NO_DIR: &str = "the store does not record the indexed directory";

/// One load recorded in the store.
struct Load {
    repo: String,
    version: i64,
    commits: Vec<String>,
    /// Where below the git root the index was made, when recorded.
    dirs: Vec<String>,
}

/// What one answer says it was built at: a statement for each repo in the
/// store, the checkout's first, and one with no repo for a store that records
/// no load.
pub(super) struct Built(Vec<Statement>);

/// What one repo's load was built at.
struct Statement {
    repo: Option<String>,
    commit: Option<String>,
    head: Option<String>,
    tree: &'static str,
    reason: Option<&'static str>,
    /// Every tracked file that differs from the commit, from the git root.
    changed: BTreeSet<String>,
    untracked: usize,
    /// What document paths are relative to, from the git root.
    dir: String,
}

/// A git checkout a statement is checked against.
struct Tree {
    root: PathBuf,
    head: String,
}

impl Tree {
    /// The checkout `explicit` names, or the one the working directory is in.
    /// An explicit directory is used as given, since an index's paths are
    /// relative to it; the working directory is taken to its top level.
    fn open(explicit: Option<&Path>) -> Option<Self> {
        let root = match explicit {
            Some(dir) => dir.to_path_buf(),
            None => {
                let cwd = std::env::current_dir().ok()?;
                match git(&cwd, &["rev-parse", "--show-toplevel"]) {
                    Some(top) => PathBuf::from(top.trim_end_matches('\n')),
                    None => cwd,
                }
            }
        };
        let head = resolve_commit(&root, "HEAD")?;
        Some(Self { root, head })
    }

    /// The full name of `commit` here, or `None` when this clone lacks it. The
    /// name comes from the store, so only a hex object name is looked up.
    fn resolve(&self, commit: &str) -> Option<String> {
        if commit.is_empty() || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        resolve_commit(&self.root, commit)
    }

    /// Whether the stored name, full or short, is the commit at `HEAD`.
    fn at_head(&self, commit: &str) -> bool {
        self.head.starts_with(&commit.to_ascii_lowercase())
            && self.resolve(commit).is_some_and(|sha| sha == self.head)
    }

    /// The tracked files that differ from `commit`, and the number of untracked
    /// files that are not ignored. A bare clone has only `HEAD` to compare.
    fn changes(&self, commit: &str) -> Option<(BTreeSet<String>, usize)> {
        let bare = git(&self.root, &["rev-parse", "--is-inside-work-tree"])?.trim() != "true";
        let top = if bare {
            self.root.clone()
        } else {
            let top = git(&self.root, &["rev-parse", "--show-toplevel"])?;
            PathBuf::from(top.trim_end_matches('\n'))
        };
        let mut diff = vec![
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--no-relative",
            "--ignore-submodules=none",
            commit,
        ];
        if bare {
            diff.push("HEAD");
        }
        diff.push("--");
        let changed = names(&git(&top, &diff)?);
        let untracked = if bare {
            0
        } else {
            names(&git(
                &top,
                &["ls-files", "-z", "--others", "--exclude-standard"],
            )?)
            .len()
        };
        Some((changed, untracked))
    }
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = crate::gitenv::git_in(root).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn resolve_commit(root: &Path, name: &str) -> Option<String> {
    let spec = format!("{name}^{{commit}}");
    git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ],
    )
    .map(|out| out.trim().to_string())
}

fn names(nul_separated: &str) -> BTreeSet<String> {
    nul_separated
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

/// Every load at or below `version`.
fn loads(store: &FactStore, version: Version) -> Result<Vec<Load>> {
    let mut found = Vec::new();
    for entity in store.entities_having("prov/repo", version)? {
        let Some(at) = entity.rsplit_once('@').and_then(|(_, n)| n.parse().ok()) else {
            continue;
        };
        let commits = store.values_of(&entity, "prov/commit", version)?;
        let dirs = store.values_of(&format!("{entity}/dir"), "prov/dir", version)?;
        for repo in store.values_of(&entity, "prov/repo", version)? {
            found.push(Load {
                repo,
                version: at,
                commits: commits.clone(),
                dirs: dirs.clone(),
            });
        }
    }
    Ok(found)
}

/// Open the store, choose the version to read and say what it was built at.
pub(super) fn open(
    db: &Path,
    at: Option<i64>,
    checkout: Option<&Path>,
) -> Result<(FactStore, Version, Built)> {
    let store = open_existing(db)?;
    let latest = read_version(&store, db, at)?;
    let all = loads(&store, latest)?;
    let tree = Tree::open(checkout);

    // Without `--at`: the newest load of the commit the checkout is at, read at
    // the last version before that repo was loaded again.
    let at_head = match (&tree, at) {
        (Some(tree), None) => all
            .iter()
            .filter(|l| l.commits.iter().any(|c| tree.at_head(c)))
            .max_by_key(|l| l.version),
        _ => None,
    };
    // Only when that reads no other repo at an older load.
    let at_head = at_head.filter(|head| {
        all.iter()
            .all(|l| l.repo == head.repo || l.version <= head.version)
    });
    let version = at_head.map_or(latest, |load| {
        all.iter()
            .filter(|l| l.repo == load.repo && l.version > load.version)
            .map(|l| l.version)
            .min()
            .map_or(latest, |next| Version::new(next - 1))
    });
    let at_head = at_head.map(|l| l.repo.clone());

    // Newest first, so git is asked about as few commits as it takes.
    let mut visible: Vec<&Load> = all.iter().filter(|l| l.version <= version.get()).collect();
    visible.sort_by_key(|l| std::cmp::Reverse(l.version));
    let mut newest: BTreeMap<&str, &Load> = BTreeMap::new();
    for load in &visible {
        newest.entry(&load.repo).or_insert(load);
    }
    // The checkout's repo, stated first, is the one whose loads name commits
    // this clone has.
    let home = at_head.as_deref().or_else(|| {
        let tree = tree.as_ref()?;
        visible
            .iter()
            .find(|l| l.commits.iter().any(|c| tree.resolve(c).is_some()))
            .map(|l| l.repo.as_str())
    });

    let mut statements: Vec<Statement> = newest
        .iter()
        .map(|(repo, load)| {
            state(
                Some(repo),
                load.commits.as_slice(),
                &load.dirs,
                tree.as_ref(),
            )
        })
        .collect();
    statements.sort_by_key(|s| s.repo.as_deref() != home);
    if statements.is_empty() {
        statements.push(state(None, &[], &[], tree.as_ref()));
    }
    Ok((store, version, Built(statements)))
}

fn state(
    repo: Option<&str>,
    commits: &[String],
    dirs: &[String],
    tree: Option<&Tree>,
) -> Statement {
    let mut statement = Statement {
        repo: repo.map(str::to_string),
        commit: (!commits.is_empty()).then(|| commits.join(", ")),
        head: tree.map(|t| t.head.clone()),
        tree: "unchecked",
        reason: None,
        changed: BTreeSet::new(),
        untracked: 0,
        dir: String::new(),
    };
    statement.reason = match (commits, tree) {
        ([], _) => Some(NO_COMMIT),
        ([commit], Some(tree)) => match tree
            .resolve(commit)
            .and_then(|sha| Some((tree.changes(&sha)?, sha)))
        {
            Some(((changed, untracked), sha)) => {
                let dir = match dirs {
                    [dir] => dir,
                    _ => {
                        statement.reason = Some(NO_DIR);
                        return statement;
                    }
                };
                if dir != "." {
                    statement.dir.clone_from(dir);
                }
                statement.tree = if sha != tree.head {
                    "moved"
                } else if changed.is_empty() {
                    "current"
                } else {
                    "dirty"
                };
                statement.changed = changed;
                statement.untracked = untracked;
                None
            }
            None => Some(NOT_IN_CLONE),
        },
        ([_], None) => Some(NO_CHECKOUT),
        _ => Some(TWO_COMMITS),
    };
    statement
}

impl Built {
    /// Whether the file `document` (`<repo>:<path>`) is stale by its repo's
    /// statement.
    pub(super) fn stale(&self, document: &str) -> bool {
        document.split_once(':').is_some_and(|(repo, path)| {
            self.0
                .iter()
                .any(|s| s.repo.as_deref() == Some(repo) && s.stale(path))
        })
    }

    /// The `built` object of a JSON answer: the first statement, with the
    /// statements of other repos under `others`.
    pub(super) fn json(&self) -> Value {
        let mut objects = self.0.iter().map(Statement::json);
        let mut object = objects.next().unwrap_or_default();
        let others: Vec<Value> = objects.collect();
        if !others.is_empty() {
            object["others"] = Value::Array(others);
        }
        object
    }

    /// The `built` lines of a text answer, one for each statement.
    pub(super) fn line(&self) -> String {
        let named = self.0.len() > 1;
        self.0
            .iter()
            .map(|s| s.line(named))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Statement {
    /// Whether `path`, as the index names it, differs from the commit or sits
    /// in a submodule that does.
    fn stale(&self, path: &str) -> bool {
        let path = format!("{}{path}", self.dir);
        self.changed.contains(&path)
            || path
                .match_indices('/')
                .any(|(end, _)| self.changed.contains(&path[..end]))
    }

    fn json(&self) -> Value {
        let shown: Vec<&String> = self.changed.iter().take(CHANGED_SHOWN).collect();
        let mut object = json!({
            "repo": self.repo,
            "commit": self.commit,
            "head": self.head,
            "tree": self.tree,
            "changed": shown,
            "changed_count": self.changed.len(),
            "untracked_count": self.untracked,
        });
        if let Some(reason) = self.reason {
            object["reason"] = Value::from(reason);
        }
        object
    }

    /// One `built` line, naming its repo when the answer states several.
    fn line(&self, named: bool) -> String {
        let mut line = "built: ".to_string();
        if let Some(repo) = &self.repo
            && named
        {
            line.push_str(&format!("repo {}, ", escape(repo)));
        }
        if let Some(commit) = &self.commit {
            line.push_str(&format!("commit {}; ", escape(commit)));
        }
        line.push_str(&format!("tree {}", self.tree));
        if let Some(reason) = self.reason {
            line.push_str(&format!(": {reason}"));
        }
        if self.tree == "moved"
            && let Some(head) = &self.head
        {
            line.push_str(&format!(", HEAD {head}"));
        }
        let total = self.changed.len();
        if total > 0 {
            let files: Vec<_> = self
                .changed
                .iter()
                .take(CHANGED_SHOWN)
                .map(|f| escape(f))
                .collect();
            let s = if total == 1 { "" } else { "s" };
            line.push_str(&format!("; {total} file{s} changed: {}", files.join(", ")));
            if total > CHANGED_SHOWN {
                line.push_str(&format!(" (and {} more)", total - CHANGED_SHOWN));
            }
        }
        if self.untracked > 0 {
            line.push_str(&format!("; untracked: {}", self.untracked));
        }
        line
    }
}
