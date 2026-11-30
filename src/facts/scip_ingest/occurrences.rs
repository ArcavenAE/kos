//! The occurrence facts of an index (aae-orc-l00v9): where each symbol is
//! named, and inside which definition.
//!
//! One occurrence is the entity `occ/<repo>:<path>:<symbol>:<n>`, where `n` is
//! the 0-based rank of that symbol's occurrences in that file in source order
//! (line, then column), never in index order. `occ/symbol`, `occ/line`,
//! `occ/col` and `occ/role` (`def` or `ref`) are its values, with lines and
//! columns 0-based as the index holds them, so a line moved by an edit above it
//! changes `occ/line` alone.
//!
//! A position is one occurrence. An index may list one file more than once
//! (the scip-go recipe concatenates its passes), so the documents of a path
//! are read together.
//!
//! `occ/in` is the innermost non-local definition whose own enclosing range
//! holds the occurrence. A definition never encloses itself, equal ranges pick
//! the smaller symbol, and when nothing encloses, no `occ/in` fact is written.
//! A reference's own `enclosing_range` is its nearest syntax node, not its
//! function (scip.proto v0.10.0), so it is not read.

use std::collections::{BTreeMap, BTreeSet};

use scip::symbol::is_local_symbol;
use scip::types::occurrence::{Typed_enclosing_range, Typed_range};
use scip::types::{Index, MultiLineRange, Occurrence, SingleLineRange};

use super::{DEFINITION_ROLE, Fact, leaves_root, normalise};

/// A line and a column, 0-based.
type Position = (i32, i32);

/// A source range, its end excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Span {
    start: Position,
    end: Position,
}

impl Span {
    fn holds(&self, at: Position) -> bool {
        self.start <= at && at < self.end
    }

    /// The span, unless it starts below zero or ends before it starts.
    fn well_formed(self) -> Option<Self> {
        (self.start >= (0, 0) && self.start.1 >= 0 && self.start <= self.end).then_some(self)
    }
}

fn one_line(r: &SingleLineRange) -> Span {
    Span {
        start: (r.line, r.start_character),
        end: (r.line, r.end_character),
    }
}

fn many_lines(r: &MultiLineRange) -> Span {
    Span {
        start: (r.start_line, r.start_character),
        end: (r.end_line, r.end_character),
    }
}

/// The `repeated int32` form of a range: three elements for one line, four
/// otherwise. Any other length is absent.
fn from_ints(ints: &[i32]) -> Option<Span> {
    match *ints {
        [line, from, to] => Some(Span {
            start: (line, from),
            end: (line, to),
        }),
        [first, from, last, to] => Some(Span {
            start: (first, from),
            end: (last, to),
        }),
        _ => None,
    }
}

/// Where the occurrence is: the typed form first, then the `int32` form.
fn range_of(o: &Occurrence) -> Option<Span> {
    let typed = match &o.typed_range {
        Some(Typed_range::SingleLineRange(r)) => Some(one_line(r)),
        Some(Typed_range::MultiLineRange(r)) => Some(many_lines(r)),
        // None, or a form this build does not know.
        _ => None,
    };
    typed
        .and_then(Span::well_formed)
        .or_else(|| from_ints(&o.range).and_then(Span::well_formed))
}

/// What the occurrence encloses, read the same way.
fn enclosing_range_of(o: &Occurrence) -> Option<Span> {
    let typed = match &o.typed_enclosing_range {
        Some(Typed_enclosing_range::SingleLineEnclosingRange(r)) => Some(one_line(r)),
        Some(Typed_enclosing_range::MultiLineEnclosingRange(r)) => Some(many_lines(r)),
        _ => None,
    };
    typed
        .and_then(Span::well_formed)
        .or_else(|| from_ints(&o.enclosing_range).and_then(Span::well_formed))
}

/// The occurrences of one file, one per position and symbol, and the ranges its
/// definitions enclose.
#[derive(Default)]
struct File {
    /// `(position, symbol)` to whether any listing there is a definition.
    sites: BTreeMap<(Position, String), bool>,
    definitions: BTreeSet<(Span, String)>,
}

impl File {
    /// The facts of this file's occurrences, under `<repo>:<path>`.
    fn facts(&self, document: &str, facts: &mut BTreeSet<Fact>) {
        // By start, then the wider range first, then the larger symbol first,
        // so that the last one opened is the innermost, and of equal ranges
        // the smaller symbol.
        let mut waiting: Vec<&(Span, String)> = self.definitions.iter().collect();
        waiting.sort_by(|(a, left), (b, right)| {
            a.start
                .cmp(&b.start)
                .then(b.end.cmp(&a.end))
                .then(right.cmp(left))
        });
        let mut waiting = waiting.into_iter().peekable();
        let mut open: Vec<&(Span, String)> = Vec::new();
        let mut ranks: BTreeMap<&str, usize> = BTreeMap::new();
        // `sites` iterates in source order.
        for ((position, symbol), &is_definition) in &self.sites {
            while let Some(next) = waiting.next_if(|(span, _)| span.start <= *position) {
                open.push(next);
            }
            open.retain(|(span, _)| span.holds(*position));
            let enclosing = open
                .iter()
                .rev()
                .find(|(_, outer)| !(is_definition && outer == symbol));
            let rank = ranks.entry(symbol).or_insert(0);
            let entity = format!("occ/{document}:{symbol}:{rank}");
            *rank += 1;
            let role = if is_definition { "def" } else { "ref" };
            facts.insert(Fact::new(&entity, "occ/symbol", symbol));
            facts.insert(Fact::new(&entity, "occ/line", position.0.to_string()));
            facts.insert(Fact::new(&entity, "occ/col", position.1.to_string()));
            facts.insert(Fact::new(&entity, "occ/role", role));
            if let Some((_, outer)) = enclosing {
                facts.insert(Fact::new(&entity, "occ/in", outer));
            }
        }
    }
}

/// The occurrence facts of every global symbol in a document under the repo
/// root. An occurrence with no readable range has no position, so none.
pub(super) fn facts_of(
    repo: &str,
    index: &Index,
    own: &BTreeSet<(String, String)>,
) -> BTreeSet<Fact> {
    let mut files: BTreeMap<&str, File> = BTreeMap::new();
    for document in &index.documents {
        if leaves_root(&document.relative_path) {
            continue;
        }
        let file = files.entry(&document.relative_path).or_default();
        for occurrence in &document.occurrences {
            if occurrence.symbol.is_empty() || is_local_symbol(&occurrence.symbol) {
                continue;
            }
            let Some(range) = range_of(occurrence) else {
                continue;
            };
            let symbol = normalise(&occurrence.symbol, own);
            let is_definition = occurrence.symbol_roles & DEFINITION_ROLE != 0;
            if is_definition && let Some(span) = enclosing_range_of(occurrence) {
                file.definitions.insert((span, symbol.clone()));
            }
            *file.sites.entry((range.start, symbol)).or_insert(false) |= is_definition;
        }
    }
    let mut facts = BTreeSet::new();
    for (path, file) in &files {
        file.facts(&format!("{repo}:{path}"), &mut facts);
    }
    facts
}
