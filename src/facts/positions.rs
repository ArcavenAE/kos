//! Where each symbol occurs: a side table beside the facts, kept for each
//! repo's latest load only (aae-orc-l00v9).
//!
//! Occurrences stored as facts made a store about nineteen times larger and a
//! load about ten times slower than the bound set for them, so they are rows
//! of their own, with no history. `occurrences` holds one row per occurrence,
//! keyed `(repo, path, symbol, n)`; `position_loads` holds the version and the
//! commit of each repo's rows. Both are created by the first load that has
//! positions, so a store without them is a store without positions.

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};

use super::cli::refuse;
use super::{
    Applied, Fact, FactStore, Version, apply_facts, check_version, facts_in, latest_in, set_latest,
};
use crate::error::Result;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS occurrences (
    repo      TEXT NOT NULL,
    path      TEXT NOT NULL,
    symbol    TEXT NOT NULL,
    n         INTEGER NOT NULL,
    line      INTEGER NOT NULL,
    col       INTEGER NOT NULL,
    def       INTEGER NOT NULL,
    enclosing TEXT,
    PRIMARY KEY (repo, path, symbol, n)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS occurrences_symbol ON occurrences (symbol);
CREATE INDEX IF NOT EXISTS occurrences_enclosing ON occurrences (enclosing);
CREATE TABLE IF NOT EXISTS position_loads (
    repo      TEXT PRIMARY KEY,
    version   INTEGER NOT NULL,
    commit_id TEXT NOT NULL
) WITHOUT ROWID;
";

/// One occurrence of a symbol, as an index holds it: lines and columns 0-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub path: String,
    pub symbol: String,
    /// The 0-based rank of this symbol's occurrences in the file, in source order.
    pub n: u32,
    pub line: u32,
    pub col: u32,
    pub definition: bool,
    /// The innermost definition that holds the occurrence.
    pub enclosing: Option<String>,
}

/// The positions of one repo as one load found them.
#[derive(Debug, Clone, Copy)]
pub struct RepoPositions<'a> {
    pub repo: &'a str,
    pub commit: &'a str,
    pub occurrences: &'a [Position],
}

/// What a load changed in its repo's positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Written {
    /// Rows inserted or updated.
    pub written: usize,
    /// Rows deleted.
    pub removed: usize,
}

/// The version and commit of a repo's positions.
pub(super) struct PositionLoad {
    pub(super) version: i64,
    pub(super) commit: String,
}

/// The values of a row beside its key: line, column, `def`, enclosing.
type Values = (u32, u32, bool, Option<String>);

/// Make the repo's rows those of `positions`, touching only what differs.
fn replace(tx: &Transaction<'_>, positions: &RepoPositions<'_>) -> Result<Written> {
    let mut old: BTreeMap<(String, String, u32), Values> = {
        let mut read = tx.prepare(
            "SELECT path, symbol, n, line, col, def, enclosing FROM occurrences WHERE repo = ?1",
        )?;
        let rows = read.query_map([positions.repo], |r| {
            Ok((
                (r.get(0)?, r.get(1)?, r.get(2)?),
                (r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?),
            ))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut done = Written::default();
    let mut write = tx.prepare(
        "INSERT INTO occurrences (repo, path, symbol, n, line, col, def, enclosing)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (repo, path, symbol, n) DO UPDATE SET
             line = excluded.line, col = excluded.col, def = excluded.def,
             enclosing = excluded.enclosing",
    )?;
    for p in positions.occurrences {
        let before = old.remove(&(p.path.clone(), p.symbol.clone(), p.n));
        let same = before.is_some_and(|(line, col, definition, enclosing)| {
            (line, col, definition) == (p.line, p.col, p.definition) && enclosing == p.enclosing
        });
        if !same {
            done.written += write.execute(params![
                positions.repo,
                p.path,
                p.symbol,
                p.n,
                p.line,
                p.col,
                p.definition,
                p.enclosing
            ])?;
        }
    }
    let mut delete = tx.prepare(
        "DELETE FROM occurrences WHERE repo = ?1 AND path = ?2 AND symbol = ?3 AND n = ?4",
    )?;
    for (path, symbol, n) in old.into_keys() {
        done.removed += delete.execute(params![positions.repo, path, symbol, n])?;
    }
    Ok(done)
}

/// The writes of one load, inside `tx`, after the version is checked.
fn write_load(
    tx: &Transaction<'_>,
    version: Version,
    retract: &[Fact],
    assert: &[Fact],
    positions: &RepoPositions<'_>,
) -> Result<(Applied, Written)> {
    let load = format!("load/{}@{}", positions.repo, version.get());
    let commits: Vec<&str> = assert
        .iter()
        .filter(|f| f.e == load && f.a == "prov/commit")
        .map(|f| f.v.as_str())
        .collect();
    if commits != [positions.commit] {
        return Err(refuse(
            format!(
                "the positions of {load} are of commit {:?}, and its facts say {commits:?}",
                positions.commit
            ),
            "assert one prov/commit for the load, the commit of its positions",
        ));
    }
    let facts = apply_facts(tx, version, retract, assert)?;
    tx.execute_batch(SCHEMA)?;
    let written = replace(tx, positions)?;
    tx.execute(
        "INSERT INTO position_loads (repo, version, commit_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (repo) DO UPDATE SET
             version = excluded.version, commit_id = excluded.commit_id",
        params![positions.repo, version.get(), positions.commit],
    )?;
    set_latest(tx, version)?;
    Ok((facts, written))
}

impl FactStore {
    /// Apply one load in one transaction: retract and assert its facts, and
    /// make its repo's positions the ones given, down to none.
    ///
    /// # Errors
    /// Fails when `assert` does not give `positions.commit` as the load's one
    /// `prov/commit`, when `version` is behind the latest version written, or
    /// on a SQLite error. A failure keeps neither facts nor positions.
    pub fn apply_load(
        &mut self,
        version: Version,
        retract: &[Fact],
        assert: &[Fact],
        positions: &RepoPositions<'_>,
    ) -> Result<(Applied, Written)> {
        let tx = self.conn.transaction()?;
        check_version(&tx, version)?;
        let out = write_load(&tx, version, retract, assert, positions)?;
        tx.commit()?;
        Ok(out)
    }

    /// As [`FactStore::apply_load`], with the version chosen inside the write
    /// transaction. `at` is the version asked for, or `None` for the latest
    /// version plus one (1 for an empty store). `decide` is given the version
    /// and the facts live at the latest version, read in the same transaction,
    /// and returns the facts to retract and to assert. The write lock is taken
    /// before anything is read, so two loads cannot choose one version, or both
    /// read the same earlier facts.
    ///
    /// # Errors
    /// Fails when `at` is behind the latest version written or already holds a
    /// load for this repo, when `decide` does not assert `positions.commit` as
    /// the load's one `prov/commit`, or on a SQLite error. A failure keeps
    /// neither facts nor positions.
    pub fn apply_load_choosing(
        &mut self,
        at: Option<Version>,
        positions: &RepoPositions<'_>,
        decide: impl FnOnce(Version, Vec<Fact>) -> (Vec<Fact>, Vec<Fact>),
    ) -> Result<(Version, Applied, Written)> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let latest = latest_in(&tx)?;
        let version = at.unwrap_or_else(|| Version::new(latest.map_or(1, |v| v.get() + 1)));
        check_version(&tx, version)?;
        let load = format!("load/{}@{}", positions.repo, version.get());
        let held: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM facts WHERE e = ?1 AND a = 'prov/commit')",
            [&load],
            |row| row.get(0),
        )?;
        if held && at.is_some() {
            return Err(refuse(
                format!(
                    "version {} already holds a load for {}",
                    version.get(),
                    positions.repo
                ),
                "omit --at to load at the next version, or pass a version after the latest",
            ));
        }
        let earlier = match latest {
            Some(latest) => facts_in(&tx, latest)?,
            None => Vec::new(),
        };
        let (retract, assert) = decide(version, earlier);
        let (facts, written) = write_load(&tx, version, &retract, &assert, positions)?;
        tx.commit()?;
        Ok((version, facts, written))
    }

    pub(super) fn has_position_tables(&self) -> Result<bool> {
        let found: i64 = self.conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'occurrences'",
            [],
            |row| row.get(0),
        )?;
        Ok(found > 0)
    }

    /// Whether the store has the index `callees` reads the table by. One
    /// gains it at its next load.
    pub(super) fn has_enclosing_index(&self) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'occurrences_enclosing')",
            [],
            |row| row.get(0),
        )?)
    }

    /// Whether the store holds any position.
    pub(super) fn has_positions(&self) -> Result<bool> {
        if !self.has_position_tables()? {
            return Ok(false);
        }
        let any: bool =
            self.conn
                .query_row("SELECT EXISTS (SELECT 1 FROM occurrences)", [], |row| {
                    row.get(0)
                })?;
        Ok(any)
    }

    /// The version and commit of `repo`'s positions, when it has them.
    pub(super) fn position_load(&self, repo: &str) -> Result<Option<PositionLoad>> {
        if !self.has_position_tables()? {
            return Ok(None);
        }
        Ok(self
            .conn
            .query_row(
                "SELECT version, commit_id FROM position_loads WHERE repo = ?1",
                [repo],
                |row| {
                    Ok(PositionLoad {
                        version: row.get(0)?,
                        commit: row.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    /// Every `(repo, position)` of `symbol`.
    pub(super) fn positions_of(&self, symbol: &str) -> Result<Vec<(String, Position)>> {
        if !self.has_position_tables()? {
            return Ok(Vec::new());
        }
        let mut read = self.conn.prepare_cached(
            "SELECT repo, path, n, line, col, def, enclosing FROM occurrences WHERE symbol = ?1",
        )?;
        let rows = read.query_map([symbol], |r| {
            Ok((
                r.get(0)?,
                Position {
                    path: r.get(1)?,
                    symbol: symbol.to_string(),
                    n: r.get(2)?,
                    line: r.get(3)?,
                    col: r.get(4)?,
                    definition: r.get(5)?,
                    enclosing: r.get(6)?,
                },
            ))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}
