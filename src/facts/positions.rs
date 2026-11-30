//! Where each symbol occurs: a side table beside the facts, kept for each
//! repo's latest load only (aae-orc-l00v9).

use super::{Applied, Fact, FactStore, Version};
use crate::error::Result;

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

/// How many position rows a load wrote and removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Written {
    pub written: usize,
    pub removed: usize,
}

impl FactStore {
    /// Apply one load: its facts, and its repo's positions.
    ///
    /// # Errors
    /// Fails when `version` is behind the latest version written, or on a
    /// SQLite error.
    pub fn apply_load(
        &mut self,
        version: Version,
        retract: &[Fact],
        assert: &[Fact],
        _positions: &RepoPositions<'_>,
    ) -> Result<(Applied, Written)> {
        // Stub: the facts only.
        let done = self.apply(version, retract, assert)?;
        Ok((done, Written::default()))
    }
}
