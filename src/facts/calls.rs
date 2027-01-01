//! The answers of `kos facts callers | callees | impact` (aae-orc-h0s3l).
//!
//! Each walks the positions table breadth first (the `traverse` module):
//! `callers` from a symbol to the definitions its occurrences sit in, `callees`
//! from a definition to the symbols inside it. SCIP marks no calls, so a user
//! is a reference from a function or method, which `--all` widens to every
//! kind. `impact` adds the implementers and the test files of the walk.
//!
//! Positions answer a version by the rule `refs` applies. Where a repo's do
//! not, `callers` lists its `code/references` documents without positions and
//! `callees`, which no fact can answer, names the repo in a note. No verb
//! refuses for want of positions, and every limit that cut an answer is named.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufWriter, Write};

use serde_json::{Map, Value, json};

use super::built::Built;
use super::cli::{WalkArgs, escape};
use super::read::{REFS, resolve};
use super::refs::{
    Checkout, NO_CHECKOUT, Positions, counted, never_placed, not_placed, positions_at, repo_of,
};
use super::traverse::{Candidate, Expand, Expansion, Occurrence, breadth_first};
use super::{FactStore, Version};
use crate::error::Result;

/// How many rows `impact` shows of its users, its users through an interface
/// and its implementers. What a group leaves unspent passes to the next.
const QUOTAS: [usize; 3] = [20, 10, 5];

const RUST_TESTS: &str = "Rust tests inside source files are not recognised as test files";

const NO_ENCLOSING_INDEX: &str = "this store has no enclosing index yet, so callees reads the whole positions table; the next load adds it";

/// The kind a symbol's last descriptor names.
fn kind_of(symbol: &str) -> &'static str {
    const SUFFIXES: [(&str, &str); 8] = [
        (").", "method"),
        ("#", "type"),
        (".", "term"),
        ("/", "namespace"),
        ("]", "type parameter"),
        (")", "parameter"),
        (":", "meta"),
        ("!", "macro"),
    ];
    SUFFIXES
        .iter()
        .find(|(end, _)| symbol.ends_with(end))
        .map_or("other", |(_, kind)| kind)
}

/// Whether a symbol names a function or method.
fn is_method(symbol: &str) -> bool {
    kind_of(symbol) == "method"
}

/// Where an occurrence is, in the order sites are chosen by.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Site {
    /// The interface method it was found through. A direct find sorts first.
    via: Option<String>,
    /// `<repo>:<path>`.
    document: String,
    line: u32,
    col: u32,
    /// The definition the occurrence sits in.
    enclosing: Option<String>,
}

impl Site {
    fn of(o: &Occurrence, via: Option<&str>) -> Self {
        Self {
            via: via.map(str::to_string),
            document: format!("{}:{}", o.repo, o.path),
            line: o.line,
            col: o.col,
            enclosing: o.enclosing.clone(),
        }
    }
}

/// What a walk has read and what it could not answer.
struct Reader<'a> {
    store: &'a FactStore,
    version: Version,
    /// Whether the store has a positions table to expand.
    has_table: bool,
    /// Whether each repo met has positions that answer the version.
    repos: BTreeMap<String, Positions>,
    /// The occurrences read, definitions included.
    examined: u64,
    /// The most to read; 0 means no cap.
    work: u64,
    /// The cap was reached.
    spent: bool,
    /// The symbols whose occurrences were read.
    read: BTreeSet<String>,
    /// References that sit in no definition.
    unattributed: usize,
    /// Users left out for their kind.
    dropped: BTreeSet<String>,
    /// Documents listed without positions: the nearest `(distance, via)`.
    documents: BTreeMap<String, (u32, Option<String>)>,
    notes: BTreeSet<String>,
    /// A repo's positions did not answer, so something was not walked.
    unanswered: bool,
}

impl<'a> Reader<'a> {
    fn new(store: &'a FactStore, version: Version, work: u64) -> Result<Self> {
        Ok(Self {
            store,
            version,
            has_table: store.has_position_tables()?,
            repos: BTreeMap::new(),
            examined: 0,
            work,
            spent: false,
            read: BTreeSet::new(),
            unattributed: 0,
            dropped: BTreeSet::new(),
            documents: BTreeMap::new(),
            notes: BTreeSet::new(),
            unanswered: false,
        })
    }

    fn positions(&mut self, repo: &str) -> Result<&Positions> {
        if !self.repos.contains_key(repo) {
            let found = positions_at(self.store, repo, self.version)?;
            self.repos.insert(repo.to_string(), found);
        }
        Ok(&self.repos[repo])
    }

    fn answers(&mut self, repo: &str) -> Result<bool> {
        Ok(matches!(self.positions(repo)?, Positions::Of(_)))
    }

    /// The commit of each repo met whose positions answer.
    fn commits(&self) -> BTreeMap<&str, &str> {
        self.repos
            .iter()
            .filter_map(|(repo, p)| match p {
                Positions::Of(commit) => Some((repo.as_str(), commit.as_str())),
                _ => None,
            })
            .collect()
    }

    /// The next rows of one expansion, within what is left of the cap. A
    /// symbol is read once.
    fn rows(&mut self, way: Expand, symbol: &str) -> Result<Vec<Occurrence>> {
        if !self.has_table || !self.read.insert(symbol.to_string()) {
            return Ok(Vec::new());
        }
        let left = (self.work > 0).then(|| self.work - self.examined);
        if left == Some(0) {
            self.spent = true;
            return Ok(Vec::new());
        }
        let rows = self.store.expand(way, symbol, left)?;
        let read = rows.len() as u64;
        self.examined += read;
        self.spent |= left == Some(read);
        Ok(rows)
    }

    /// The users of `symbol`, `distance` hops from the seed.
    fn users(
        &mut self,
        symbol: &str,
        via: Option<&str>,
        distance: u32,
        all: bool,
    ) -> Result<Vec<Candidate<Site>>> {
        let referencing = self
            .store
            .entities_with("code/references", symbol, self.version)?;
        for document in referencing {
            if !self.answers(repo_of(&document))? {
                let near = (distance, via.map(str::to_string));
                let kept = self
                    .documents
                    .entry(document)
                    .or_insert_with(|| near.clone());
                if near < *kept {
                    *kept = near;
                }
            }
        }
        let mut found = Vec::new();
        for o in self.rows(Expand::Naming, symbol)? {
            if o.definition || !self.answers(&o.repo)? {
                continue;
            }
            let Some(user) = o.enclosing.clone() else {
                self.unattributed += 1;
                continue;
            };
            if !all && !is_method(&user) {
                self.dropped.insert(user);
                continue;
            }
            found.push(Candidate {
                found: Site::of(&o, via),
                symbol: user,
                expandable: true,
            });
        }
        Ok(found)
    }

    /// What is named inside `symbol`.
    fn uses(&mut self, symbol: &str, all: bool) -> Result<Vec<Candidate<Site>>> {
        for document in self
            .store
            .entities_with("code/defines", symbol, self.version)?
        {
            self.skipped(repo_of(&document))?;
        }
        let mut found = Vec::new();
        for o in self.rows(Expand::Enclosed, symbol)? {
            if !self.skipped(&o.repo)? && !o.definition {
                found.push(Candidate {
                    found: Site::of(&o, None),
                    expandable: all || is_method(&o.symbol),
                    symbol: o.symbol,
                });
            }
        }
        Ok(found)
    }

    /// Whether `repo`'s positions do not answer, noting that its callees are
    /// not read.
    fn skipped(&mut self, repo: &str) -> Result<bool> {
        let why = match self.positions(repo)? {
            Positions::Of(_) => return Ok(false),
            Positions::Not(why) => why.clone(),
            Positions::None => format!("{repo} has no recorded positions"),
        };
        self.notes
            .insert(format!("{why}: its callees are not read"));
        self.unanswered = true;
        Ok(true)
    }

    /// The notes on the documents listed without positions.
    fn note_documents(&mut self) {
        let mut never = 0;
        for document in self.documents.keys() {
            match self.repos.get(repo_of(document)) {
                Some(Positions::Not(why)) => {
                    self.notes.insert(not_placed(why));
                }
                _ => never += 1,
            }
        }
        if never > 0 {
            self.notes.insert(never_placed(never));
        }
        self.unanswered |= !self.documents.is_empty();
    }

    /// The symbols with a method-level implements fact that implement `symbol`.
    fn method_implementers(&self, symbol: &str) -> Result<usize> {
        Ok(self
            .store
            .entities_with("code/implements", symbol, self.version)?
            .iter()
            .filter(|s| is_method(s))
            .count())
    }

    /// Whether any repo of `repos` defines a method that implements another.
    fn dispatch_edges(&self, repos: &BTreeSet<String>) -> Result<bool> {
        let mut read = self.store.conn.prepare(concat!(
            "SELECT EXISTS (SELECT 1 FROM facts WHERE a = 'code/implements' AND e GLOB '*).' AND ",
            live_at!("3"),
            " AND e IN (SELECT v FROM facts WHERE a = 'code/defines' AND e >= ?1 AND e < ?2 AND ",
            live_at!("3"),
            "))"
        ))?;
        for repo in repos {
            // `;` is the character after `:`, so the range is `<repo>:`'s.
            let found: bool = read.query_row(
                rusqlite::params![format!("{repo}:"), format!("{repo};"), self.version.0],
                |r| r.get(0),
            )?;
            if found {
                return Ok(true);
            }
        }
        Ok(repos.is_empty())
    }
}

/// Which section of an answer a row is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Callers,
    Callees,
    Users,
    Interface,
    Implementers,
    TestFiles,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Self::Callers => "callers",
            Self::Callees => "callees",
            Self::Users => "users",
            Self::Interface => "interface",
            Self::Implementers => "implementers",
            Self::TestFiles => "test_files",
        }
    }
}

/// One row of an answer.
struct Row {
    group: Group,
    /// The symbol the row is about; none for a document or a test file.
    symbol: Option<String>,
    distance: Option<u32>,
    document: Option<String>,
    /// Where in the document, when positions say so.
    site: Option<Site>,
    via: Option<String>,
    /// How many methods implement a callee that is dispatched.
    dispatch: Option<usize>,
}

impl Row {
    fn symbol_row(group: Group, symbol: String, distance: u32, site: Site) -> Self {
        Self {
            group,
            distance: Some(distance),
            document: Some(site.document.clone()),
            via: site.via.clone(),
            symbol: Some(symbol),
            site: Some(site),
            dispatch: None,
        }
    }

    fn document_row(group: Group, document: String, distance: u32, via: Option<String>) -> Self {
        Self {
            group,
            symbol: None,
            distance: Some(distance),
            document: Some(document),
            site: None,
            via,
            dispatch: None,
        }
    }

    /// `<repo>:<path>:<line>`, or the document alone.
    fn place(&self) -> String {
        let document = self.document.as_deref().map_or("-".to_string(), escape);
        match &self.site {
            Some(site) => format!("{document}:{}", u64::from(site.line) + 1),
            None => document,
        }
    }

    fn text(&self, source: Option<&str>) -> String {
        let mut out = self.place();
        match (self.group, &self.symbol) {
            (Group::TestFiles, _) => return out,
            (Group::Implementers, Some(symbol)) => {
                out.push_str(&format!("\timplementer\t{}", escape(symbol)));
                if self.site.is_none() {
                    out.push_str("\twithout positions");
                }
            }
            (_, Some(symbol)) => {
                out.push_str(&format!(
                    "\t{}\t{}\tdepth {}",
                    kind_of(symbol),
                    escape(symbol),
                    self.distance.unwrap_or_default()
                ));
            }
            (_, None) => out.push_str("\tref\twithout positions"),
        }
        if let Some(via) = &self.via {
            out.push_str(&format!("\tvia {}", escape(via)));
        }
        if let Some(n) = self.dispatch {
            out.push_str(&format!("\tdispatch: {}", counted(n, "implementer")));
        }
        if let Some(source) = source {
            out.push('\t');
            out.push_str(&escape(source.trim()));
        }
        out
    }

    fn json(&self, source: Option<&str>) -> Value {
        let site = self.site.as_ref();
        let role = match self.group {
            Group::TestFiles => None,
            Group::Implementers => Some("def"),
            _ => Some("ref"),
        };
        json!({
            "group": self.group.name(),
            "symbol": self.symbol,
            "kind": self.symbol.as_deref().map(kind_of),
            "distance": self.distance,
            "document": self.document,
            "line": site.map(|s| u64::from(s.line) + 1),
            "col": site.map(|s| u64::from(s.col) + 1),
            "role": role,
            "enclosing": site.and_then(|s| s.enclosing.as_deref()),
            "via": self.via,
            "dispatch": self.dispatch,
            "source": source,
        })
    }
}

/// What a walk verb found, before it is printed.
struct Answer {
    /// The resolved symbol.
    symbol: String,
    /// What the first line says is counted.
    counts: String,
    /// Further clauses of the first line.
    clauses: Vec<String>,
    /// Every row, in the order printed.
    rows: Vec<Row>,
    /// How many rows of each group are shown, when a group is cut.
    shown: BTreeMap<&'static str, usize>,
    /// The limits that cut the answer, in the order named.
    cut: Vec<&'static str>,
    implementers_not_expanded: usize,
    dispatch_edges: bool,
    /// `impact`'s count of each group.
    groups: Option<Value>,
}

/// The store, the version, the symbol a verb reads and what it was built at.
fn open(args: &WalkArgs<'_>) -> Result<(FactStore, Version, String, Built)> {
    let read = &args.read;
    let (store, version, built) = super::built::open(read.db, read.at, args.checkout)?;
    let symbol = resolve(&REFS, &store, version, read.query)?;
    Ok((store, version, symbol, built))
}

/// The repos that define `symbol`, or those in the answer when none does.
/// Their commits are met on the way.
fn home_repos(reader: &mut Reader<'_>, symbol: &str) -> Result<BTreeSet<String>> {
    let defining = reader
        .store
        .entities_with("code/defines", symbol, reader.version)?;
    let mut home = BTreeSet::new();
    for document in &defining {
        home.insert(repo_of(document).to_string());
    }
    for repo in &home {
        reader.positions(repo)?;
    }
    Ok(home)
}

/// The limits that fired, in the order they are named.
fn limits(deeper: bool, rows: bool, work: bool, positions: bool) -> Vec<&'static str> {
    [
        ("depth", deeper),
        ("rows", rows),
        ("work", work),
        ("positions", positions),
    ]
    .into_iter()
    .filter_map(|(name, fired)| fired.then_some(name))
    .collect()
}

/// The clauses every verb's first line may carry after its pinned sentence.
fn common_clauses(reader: &Reader<'_>, dispatch_edges: bool) -> Vec<String> {
    let mut clauses =
        vec!["references from functions and methods; SCIP marks no calls".to_string()];
    if !reader.dropped.is_empty() {
        clauses.push(format!(
            "{} filtered out by kind (--all lists them)",
            counted(reader.dropped.len(), "user")
        ));
    }
    if !dispatch_edges {
        clauses.push("no dispatch edges in this index".to_string());
    }
    clauses
}

/// The walk of `callers`: its symbol rows, then its document rows.
fn walk_users(
    reader: &mut Reader<'_>,
    symbol: &str,
    depth: u32,
    all: bool,
    direct: bool,
) -> Result<(Vec<Row>, Vec<Row>, bool)> {
    let passes = if direct { 1 } else { 2 };
    let walked = breadth_first(symbol, depth, passes, |element, pass, distance| {
        let mut candidates = Vec::new();
        if pass == 0 {
            candidates = reader.users(element, None, distance, all)?;
        } else if is_method(element) {
            for through in reader
                .store
                .values_of(element, "code/implements", reader.version)?
            {
                candidates.extend(reader.users(&through, Some(&through), distance, all)?);
                if reader.spent {
                    break;
                }
            }
        }
        Ok(Expansion {
            candidates,
            stop: reader.spent,
        })
    })?;
    reader.note_documents();
    let mut symbols: Vec<Row> = walked
        .reached
        .into_iter()
        .map(|(user, distance, site)| Row::symbol_row(Group::Callers, user, distance, site))
        .collect();
    symbols.sort_by(|a, b| (a.distance, &a.site, &a.symbol).cmp(&(b.distance, &b.site, &b.symbol)));
    let mut documents: Vec<Row> = reader
        .documents
        .iter()
        .map(|(document, (distance, via))| {
            Row::document_row(Group::Callers, document.clone(), *distance, via.clone())
        })
        .collect();
    documents
        .sort_by(|a, b| (a.distance, &a.via, &a.document).cmp(&(b.distance, &b.via, &b.document)));
    Ok((symbols, documents, walked.deeper))
}

pub(super) fn callers(args: &WalkArgs<'_>) -> Result<()> {
    let (store, version, symbol, built) = open(args)?;
    let mut reader = Reader::new(&store, version, args.work)?;
    let home = home_repos(&mut reader, &symbol)?;
    let (mut rows, documents, deeper) =
        walk_users(&mut reader, &symbol, args.depth, args.all, args.direct)?;
    let found = rows.len();
    let unplaced = documents.len();
    rows.extend(documents);
    let repos = if home.is_empty() {
        reader.repos.keys().cloned().collect()
    } else {
        home
    };
    let dispatch_edges = reader.dispatch_edges(&repos)?;
    let mut clauses = common_clauses(&reader, dispatch_edges);
    if unplaced > 0 {
        clauses.push(format!(
            "{} without positions",
            counted(unplaced, "document")
        ));
    }
    let limit = args.read.limit;
    let cut_rows = limit > 0 && rows.len() > limit;
    let mut shown = BTreeMap::new();
    if cut_rows {
        shown.insert(Group::Callers.name(), limit);
    }
    let answer = Answer {
        implementers_not_expanded: reader.method_implementers(&symbol)?,
        symbol,
        counts: format!("{} within depth {}", counted(found, "caller"), args.depth),
        clauses,
        cut: limits(deeper, cut_rows, reader.spent, reader.unanswered),
        rows,
        shown,
        dispatch_edges,
        groups: None,
    };
    print(args, &reader, answer, &built)
}

pub(super) fn callees(args: &WalkArgs<'_>) -> Result<()> {
    let (store, version, symbol, built) = open(args)?;
    let mut reader = Reader::new(&store, version, args.work)?;
    let home = home_repos(&mut reader, &symbol)?;
    let applies = args.all || is_method(&symbol);
    if reader.has_table && !store.has_enclosing_index()? {
        reader.notes.insert(NO_ENCLOSING_INDEX.to_string());
    }
    let walked = breadth_first(&symbol, args.depth, 1, |element, _, _| {
        let candidates = if applies {
            reader.uses(element, args.all)?
        } else {
            Vec::new()
        };
        Ok(Expansion {
            candidates,
            stop: reader.spent,
        })
    })?;
    let mut rows = Vec::new();
    for (used, distance, site) in walked.reached {
        let implementers = reader.method_implementers(&used)?;
        let mut row = Row::symbol_row(Group::Callees, used, distance, site);
        row.dispatch = (implementers > 0).then_some(implementers);
        rows.push(row);
    }
    rows.sort_by(|a, b| (a.distance, &a.site, &a.symbol).cmp(&(b.distance, &b.site, &b.symbol)));
    let repos = if home.is_empty() {
        reader.repos.keys().cloned().collect()
    } else {
        home
    };
    let dispatch_edges = reader.dispatch_edges(&repos)?;
    let mut clauses = common_clauses(&reader, dispatch_edges);
    if !applies {
        clauses.push(
            "the symbol is not a function or method (--all lists what it encloses)".to_string(),
        );
    }
    let limit = args.read.limit;
    let cut_rows = limit > 0 && rows.len() > limit;
    let mut shown = BTreeMap::new();
    if cut_rows {
        shown.insert(Group::Callees.name(), limit);
    }
    let answer = Answer {
        symbol,
        counts: format!(
            "{} within depth {}",
            counted(rows.len(), "callee"),
            args.depth
        ),
        clauses,
        cut: limits(walked.deeper, cut_rows, reader.spent, reader.unanswered),
        rows,
        shown,
        implementers_not_expanded: 0,
        dispatch_edges,
        groups: None,
    };
    print(args, &reader, answer, &built)
}

/// Where `implementer` is defined: its definition's site, else the document
/// that defines it.
fn implementer_row(reader: &mut Reader<'_>, implementer: String) -> Result<Row> {
    let mut sites = Vec::new();
    for (repo, p) in reader.store.positions_of(&implementer)? {
        if p.definition && reader.answers(&repo)? {
            sites.push(Site {
                via: None,
                document: format!("{repo}:{}", p.path),
                line: p.line,
                col: p.col,
                enclosing: p.enclosing,
            });
        }
    }
    let site = sites.into_iter().min();
    let document = match &site {
        Some(site) => Some(site.document.clone()),
        None => reader
            .store
            .entities_with("code/defines", &implementer, reader.version)?
            .into_iter()
            .min(),
    };
    Ok(Row {
        group: Group::Implementers,
        symbol: Some(implementer),
        distance: Some(1),
        document,
        site,
        via: None,
        dispatch: None,
    })
}

pub(super) fn impact(args: &WalkArgs<'_>) -> Result<()> {
    let (store, version, symbol, built) = open(args)?;
    let mut reader = Reader::new(&store, version, args.work)?;
    let home = home_repos(&mut reader, &symbol)?;
    let (symbols, documents, deeper) = walk_users(&mut reader, &symbol, args.depth, false, false)?;
    let unplaced = documents.len();
    let (mut users, mut interface): (Vec<Row>, Vec<Row>) = symbols
        .into_iter()
        .chain(documents)
        .partition(|row| row.via.is_none());
    for row in &mut interface {
        row.group = Group::Interface;
    }
    for row in &mut users {
        row.group = Group::Users;
    }
    let mut implementers = Vec::new();
    for implementer in store.entities_with("code/implements", &symbol, version)? {
        // scip-go writes some interface methods as implementing themselves.
        if implementer != symbol {
            implementers.push(implementer_row(&mut reader, implementer)?);
        }
    }
    implementers.sort_by(|a, b| (&a.site, &a.symbol).cmp(&(&b.site, &b.symbol)));
    let test_files: BTreeSet<String> = users
        .iter()
        .chain(&interface)
        .filter_map(|row| row.document.clone())
        .filter(|document| document.ends_with("_test.go"))
        .collect();

    let count = |rows: &[Row]| rows.iter().filter(|r| r.symbol.is_some()).count();
    let totals = [count(&users), count(&interface), implementers.len()];
    let mut shown = BTreeMap::new();
    let mut unspent = 0;
    let mut cut_rows = false;
    for (rows, quota) in [&users, &interface, &implementers].into_iter().zip(QUOTAS) {
        let Some(group) = rows.first().map(|r| r.group) else {
            unspent += quota;
            continue;
        };
        let room = quota + unspent;
        let taken = rows.len().min(room);
        unspent = room - taken;
        cut_rows |= taken < rows.len();
        shown.insert(group.name(), taken);
    }

    let groups = json!({
        "users": totals[0],
        "interface": totals[1],
        "implementers": totals[2],
        "test_files": test_files.len(),
    });
    let counts = format!(
        "{}, {} through the interface, {}, {} within depth {}",
        counted(totals[0], "user"),
        totals[1],
        counted(totals[2], "implementer"),
        counted(test_files.len(), "test file"),
        args.depth
    );
    let mut rows = users;
    rows.extend(interface);
    rows.extend(implementers);
    rows.extend(test_files.into_iter().map(|document| Row {
        group: Group::TestFiles,
        symbol: None,
        distance: None,
        document: Some(document),
        site: None,
        via: None,
        dispatch: None,
    }));
    if rows
        .iter()
        .filter_map(|r| r.document.as_deref())
        .any(|d| d.ends_with(".rs"))
    {
        reader.notes.insert(RUST_TESTS.to_string());
    }
    let repos = if home.is_empty() {
        reader.repos.keys().cloned().collect()
    } else {
        home
    };
    let dispatch_edges = reader.dispatch_edges(&repos)?;
    let mut clauses = common_clauses(&reader, dispatch_edges);
    if unplaced > 0 {
        clauses.push(format!(
            "{} without positions",
            counted(unplaced, "document")
        ));
    }
    let answer = Answer {
        symbol,
        counts,
        clauses,
        cut: limits(deeper, cut_rows, reader.spent, reader.unanswered),
        rows,
        shown,
        implementers_not_expanded: 0,
        dispatch_edges,
        groups: Some(groups),
    };
    print(args, &reader, answer, &built)
}

/// The heading `impact` prints above a group.
fn heading(group: Group) -> Option<&'static str> {
    match group {
        Group::Callers | Group::Callees => None,
        Group::Users => Some("users:"),
        Group::Interface => Some("through the interface:"),
        Group::Implementers => Some("implementers:"),
        Group::TestFiles => Some("test files:"),
    }
}

fn print(args: &WalkArgs<'_>, reader: &Reader<'_>, answer: Answer, built: &Built) -> Result<()> {
    let mut checkout = args.checkout.map(Checkout::open).transpose()?;
    let commits = reader.commits();
    // One repo: its commit. Several: each as `<repo>@<commit>`.
    let commit = match commits.len() {
        0 => None,
        1 => commits.values().next().map(ToString::to_string),
        _ => Some(
            commits
                .iter()
                .map(|(repo, c)| format!("{repo}@{c}"))
                .collect::<Vec<_>>()
                .join(", "),
        ),
    };
    let mut notes = reader.notes.clone();

    // The rows within each group's cut, and how many each group leaves out.
    let mut printed: Vec<(&Row, Option<String>)> = Vec::new();
    let mut taken: BTreeMap<&str, usize> = BTreeMap::new();
    let mut left: BTreeMap<&str, usize> = BTreeMap::new();
    for row in &answer.rows {
        let group = row.group.name();
        let used = taken.entry(group).or_default();
        if answer.shown.get(group).is_some_and(|room| *used >= *room) {
            *left.entry(group).or_default() += 1;
            continue;
        }
        *used += 1;
        let source = match (checkout.as_mut(), &row.site) {
            (Some(checkout), Some(site)) => {
                let (repo, path) = site
                    .document
                    .split_once(':')
                    .unwrap_or((&site.document, ""));
                match commits.get(repo) {
                    Some(commit) => match checkout.line(commit, path, u64::from(site.line) + 1)? {
                        Ok(text) => Some(text),
                        Err(why) => {
                            notes.insert(why);
                            None
                        }
                    },
                    None => None,
                }
            }
            _ => None,
        };
        printed.push((row, source));
    }
    if checkout.is_none() && printed.iter().any(|(row, _)| row.site.is_some()) {
        notes.insert(NO_CHECKOUT.to_string());
    }
    let truncated = !left.is_empty();

    let mut w = BufWriter::new(io::stdout().lock());
    if args.read.json {
        for (row, source) in &printed {
            let mut record = row.json(source.as_deref());
            if row.document.as_deref().is_some_and(|d| built.stale(d)) {
                record["stale"] = Value::Bool(true);
            }
            writeln!(w, "{record}")?;
        }
        let mut trailer = Map::new();
        let mut put = |key: &str, value: Value| {
            trailer.insert(key.into(), value);
        };
        put("query", Value::from(args.read.query));
        put(REFS.noun, Value::from(answer.symbol));
        put("at", Value::from(reader.version.0));
        put("commit", Value::from(commit));
        put("depth", Value::from(args.depth));
        put("count", Value::from(answer.rows.len()));
        put("truncated", Value::from(truncated));
        put("examined", Value::from(reader.examined));
        put("unattributed", Value::from(reader.unattributed));
        put("dropped", Value::from(reader.dropped.len()));
        put("without_positions", Value::from(reader.documents.len()));
        put(
            "implementers_not_expanded",
            Value::from(answer.implementers_not_expanded),
        );
        put("dispatch_edges", Value::from(answer.dispatch_edges));
        if let Some(groups) = answer.groups {
            put("groups", groups);
        }
        put("complete", Value::from(answer.cut.is_empty()));
        put("cut", json!(answer.cut));
        put("notes", json!(notes));
        put("built", built.json());
        writeln!(w, "{}", Value::Object(trailer))?;
        w.flush()?;
        return Ok(());
    }

    let commit = commit.map_or_else(String::new, |c| format!(", commit {}", escape(&c)));
    let showing = if truncated && answer.groups.is_none() {
        format!(", showing {}", printed.len())
    } else {
        String::new()
    };
    writeln!(
        w,
        "{} {} at version {}{commit}: {}; {}{showing}",
        REFS.noun,
        escape(&answer.symbol),
        reader.version.get(),
        answer.counts,
        answer.clauses.join("; "),
    )?;
    writeln!(w, "{}", built.line())?;
    for (i, (row, source)) in printed.iter().enumerate() {
        if (i == 0 || printed[i - 1].0.group != row.group)
            && let Some(heading) = heading(row.group)
        {
            writeln!(w, "{heading}")?;
        }
        let stale = if row.document.as_deref().is_some_and(|d| built.stale(d)) {
            "\tstale"
        } else {
            ""
        };
        writeln!(w, "{}{stale}", row.text(source.as_deref()))?;
        let last = printed
            .get(i + 1)
            .is_none_or(|(next, _)| next.group != row.group);
        if last
            && answer.groups.is_some()
            && let Some(n) = left.get(row.group.name())
        {
            writeln!(w, "+{n} more")?;
        }
    }
    let limits = if answer.cut.is_empty() {
        "complete".to_string()
    } else {
        format!("cut: {}", answer.cut.join(", "))
    };
    let expanded = if answer.implementers_not_expanded > 0 {
        format!(
            "; {} not expanded",
            counted(answer.implementers_not_expanded, "implementer")
        )
    } else {
        String::new()
    };
    writeln!(
        w,
        "{limits}; examined {} (definitions included); {} outside any definition{expanded}",
        counted(
            usize::try_from(reader.examined).unwrap_or(usize::MAX),
            "occurrence"
        ),
        counted(reader.unattributed, "reference"),
    )?;
    for note in &notes {
        writeln!(w, "note: {}", escape(note))?;
    }
    w.flush()?;
    Ok(())
}
