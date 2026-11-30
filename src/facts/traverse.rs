//! Multi-hop traversal over the fact store (aae-orc-xxe3n, PR 3).
//!
//! A traversal starts from seed strings and applies steps. A forward step maps
//! an entity to the values of one attribute; a backward step maps a value to
//! the entities that carry it. Each step is one indexed point lookup per
//! element of the frontier, so no hop reads the whole log.
//!
//! Beside it, `breadth_first` walks the positions table for `callers`,
//! `callees` and `impact` (aae-orc-h0s3l): a visited set, a depth in hops and
//! one statement per frontier element.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use rusqlite::params;

use super::{FactStore, Version};
use crate::error::Result;

/// Which way a step follows an attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Entity to value.
    Forward,
    /// Value to entity.
    Backward,
}

/// One hop: an attribute and the way to follow it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub attribute: String,
    pub direction: Direction,
}

impl Step {
    #[must_use]
    pub fn forward(attribute: impl Into<String>) -> Self {
        Self {
            attribute: attribute.into(),
            direction: Direction::Forward,
        }
    }

    #[must_use]
    pub fn backward(attribute: impl Into<String>) -> Self {
        Self {
            attribute: attribute.into(),
            direction: Direction::Backward,
        }
    }
}

fn first_column(row: &rusqlite::Row<'_>) -> rusqlite::Result<String> {
    row.get(0)
}

/// The columns both expansions read.
macro_rules! expansion {
    ($column:literal) => {
        concat!(
            "SELECT repo, path, symbol, line, col, def, enclosing FROM occurrences WHERE ",
            $column,
            " = ?1 ORDER BY repo, path, symbol, n LIMIT ?2"
        )
    };
}

/// Where `?1` is named, in key order, at most `?2` rows (all when negative).
const NAMING: &str = expansion!("symbol");
/// What is named inside the definition `?1`, in the same order and limit.
const ENCLOSED: &str = expansion!("enclosing");

/// Which column of the positions table an expansion matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Expand {
    /// The occurrences of a symbol: where its users are.
    Naming,
    /// The occurrences inside a definition: what it uses.
    Enclosed,
}

/// One row of the positions table. Lines and columns are 0-based.
pub(super) struct Occurrence {
    pub(super) repo: String,
    pub(super) path: String,
    pub(super) symbol: String,
    pub(super) line: u32,
    pub(super) col: u32,
    pub(super) definition: bool,
    pub(super) enclosing: Option<String>,
}

/// A symbol one expansion found.
pub(super) struct Candidate<T> {
    pub(super) symbol: String,
    /// What is kept about it; among several finds the least is kept.
    pub(super) found: T,
    /// Whether the walk goes on from it.
    pub(super) expandable: bool,
}

/// What one expansion returned.
pub(super) struct Expansion<T> {
    pub(super) candidates: Vec<Candidate<T>>,
    /// The budget is spent: the walk stops after these.
    pub(super) stop: bool,
}

/// What a walk reached.
pub(super) struct Walked<T> {
    /// Each symbol once, at its shortest distance in hops.
    pub(super) reached: Vec<(String, u32, T)>,
    /// The depth bound left symbols unexpanded.
    pub(super) deeper: bool,
}

/// Walk breadth-first from `seed` for at most `depth` hops. `expand` is asked
/// for each frontier element once per pass, every element in one pass before
/// any in the next, with the distance its finds are at. A symbol is reached
/// once, and the seed never.
pub(super) fn breadth_first<T: Ord>(
    seed: &str,
    depth: u32,
    passes: u32,
    mut expand: impl FnMut(&str, u32, u32) -> Result<Expansion<T>>,
) -> Result<Walked<T>> {
    let mut visited = BTreeSet::from([seed.to_string()]);
    let mut frontier = BTreeSet::from([seed.to_string()]);
    let mut reached = Vec::new();
    for distance in 1..=depth {
        let mut found: BTreeMap<String, (T, bool)> = BTreeMap::new();
        let mut stop = false;
        'hop: for pass in 0..passes {
            for element in &frontier {
                let step = expand(element, pass, distance)?;
                for c in step.candidates {
                    if visited.contains(&c.symbol) {
                        continue;
                    }
                    match found.entry(c.symbol) {
                        Entry::Vacant(slot) => {
                            slot.insert((c.found, c.expandable));
                        }
                        Entry::Occupied(mut slot) => {
                            if c.found < slot.get().0 {
                                slot.insert((c.found, c.expandable));
                            }
                        }
                    }
                }
                if step.stop {
                    stop = true;
                    break 'hop;
                }
            }
        }
        frontier = BTreeSet::new();
        for (symbol, (kept, expandable)) in found {
            visited.insert(symbol.clone());
            if expandable {
                frontier.insert(symbol.clone());
            }
            reached.push((symbol, distance, kept));
        }
        // The depth bound is named whenever it left something unexpanded, a
        // spent budget or not.
        if distance == depth && !frontier.is_empty() {
            return Ok(Walked {
                reached,
                deeper: true,
            });
        }
        if stop || frontier.is_empty() {
            break;
        }
    }
    Ok(Walked {
        reached,
        deeper: false,
    })
}

impl FactStore {
    /// At most `limit` rows of the positions table (all when `None`) that
    /// match `symbol` on the column `way` names, by one statement. The caller
    /// has seen that the store has the table.
    pub(super) fn expand(
        &self,
        way: Expand,
        symbol: &str,
        limit: Option<u64>,
    ) -> Result<Vec<Occurrence>> {
        let mut read = self.conn.prepare_cached(match way {
            Expand::Naming => NAMING,
            Expand::Enclosed => ENCLOSED,
        })?;
        let limit = limit.map_or(-1, |n| i64::try_from(n).unwrap_or(i64::MAX));
        let rows = read.query_map(params![symbol, limit], |r| {
            Ok(Occurrence {
                repo: r.get(0)?,
                path: r.get(1)?,
                symbol: r.get(2)?,
                line: r.get(3)?,
                col: r.get(4)?,
                definition: r.get(5)?,
                enclosing: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Apply `steps` to `seeds` as the facts hold at `version`. Returns one set
    /// per step, in order: the elements reached by that hop. Repeated seeds
    /// count once. An attribute no fact carries gives an empty hop.
    ///
    /// # Errors
    /// Fails on a SQLite error.
    pub fn traverse(
        &self,
        version: Version,
        seeds: &[String],
        steps: &[Step],
    ) -> Result<Vec<BTreeSet<String>>> {
        let mut forward = self.conn.prepare_cached(concat!(
            "SELECT v FROM facts WHERE e = ?1 AND a = ?2 AND ",
            live_at!("3")
        ))?;
        let mut backward = self.conn.prepare_cached(concat!(
            "SELECT e FROM facts WHERE a = ?1 AND v = ?2 AND ",
            live_at!("3")
        ))?;
        let mut frontier: BTreeSet<String> = seeds.iter().cloned().collect();
        let mut hops = Vec::with_capacity(steps.len());
        for step in steps {
            let mut reached = BTreeSet::new();
            for element in &frontier {
                let rows = match step.direction {
                    Direction::Forward => forward
                        .query_map(params![element, step.attribute, version.0], first_column)?,
                    Direction::Backward => backward
                        .query_map(params![step.attribute, element, version.0], first_column)?,
                };
                for row in rows {
                    reached.insert(row?);
                }
            }
            hops.push(reached.clone());
            frontier = reached;
        }
        Ok(hops)
    }
}
