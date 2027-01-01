//! The warnings `kos validate` gives from `checked_on`, `replaces` and the
//! `supersedes` edge (aae-orc-eym4j): a node checked too long ago, a node that
//! rests on a ruled-out or replaced source, a replaced node that is still live,
//! and a cycle of replacements. Each is a warning and none moves a node (SOUL
//! section 8, ADR-007).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use crate::model::{Confidence, EdgeType, Examination, Node};

/// The age at which a `checked_on` date warns when kos.yaml names none.
pub(crate) const DEFAULT_MAX_AGE_DAYS: u64 = 180;

/// `target` without the `graph::` prefix that names this graph, `owner`.
pub(crate) fn plain<'t>(target: &'t str, owner: Option<&str>) -> &'t str {
    match target.split_once("::") {
        Some((graph, rest)) if owner.is_some_and(|o| o.eq_ignore_ascii_case(graph)) => rest,
        _ => target,
    }
}

/// For each replaced node, the nodes that replace it, by either spelling.
fn replacements<'a>(
    nodes: &[&'a Node],
    owner: Option<&str>,
) -> BTreeMap<String, BTreeSet<&'a str>> {
    let mut replaced_by: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for node in nodes {
        let by_field = node.replaces.iter().map(|r| r.target.clone());
        let by_edge = node
            .all_edges()
            .into_iter()
            .filter(|e| e.edge_type == EdgeType::Supersedes)
            .map(|e| e.target);
        for target in by_field.chain(by_edge) {
            let target = plain(&target, owner).to_string();
            replaced_by.entry(target).or_default().insert(&node.id);
        }
    }
    replaced_by
}

fn ruled_out(node: &Node) -> bool {
    node.confidence == Confidence::Graveyard || node.examination == Some(Examination::RuledOut)
}

fn quoted(ids: &BTreeSet<&str>) -> String {
    ids.iter()
        .map(|id| format!("'{id}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn age_warning(checked_on: &str, today: Date, max_age_days: u64) -> Option<String> {
    let Ok(date) = checked_on.parse::<Date>() else {
        return Some(format!(
            "checked_on '{checked_on}' is not a date (YYYY-MM-DD)"
        ));
    };
    let days = date.until(today).ok()?.get_days();
    let past = u64::try_from(days).is_ok_and(|days| days > max_age_days);
    past.then(|| {
        format!(
            "checked_on {checked_on} is {days} days old (the maximum is {max_age_days}): check it again"
        )
    })
}

/// The sources `node` rests on that are ruled out or replaced. A node rests on
/// the targets of its blocking edges and of `conditional_on`. A ruled-out
/// `conditional_on` parent already has its own warning, and a node that
/// replaces a source is not faulted for resting on it.
fn source_warnings(
    node: &Node,
    by_id: &BTreeMap<&str, &Node>,
    replaced_by: &BTreeMap<String, BTreeSet<&str>>,
    owner: Option<&str>,
) -> Vec<String> {
    if node.confidence == Confidence::Graveyard {
        return Vec::new();
    }
    let conditional: BTreeSet<&str> = node
        .conditional_on
        .iter()
        .map(|r| plain(&r.target, owner))
        .collect();
    let mut sources: BTreeSet<String> = node
        .all_edges()
        .into_iter()
        .filter(|e| e.edge_type.is_blocking())
        .map(|e| plain(&e.target, owner).to_string())
        .collect();
    sources.extend(conditional.iter().map(ToString::to_string));

    let mut warnings = Vec::new();
    for source in &sources {
        // Resting on what it replaced is what a replacement does.
        let by = replaced_by.get(source);
        if by.is_some_and(|by| by.contains(node.id.as_str())) {
            continue;
        }
        if !conditional.contains(source.as_str())
            && by_id.get(source.as_str()).is_some_and(|n| ruled_out(n))
        {
            warnings.push(format!("rests on '{source}', which is ruled out"));
        }
        if let Some(by) = by {
            warnings.push(format!(
                "rests on '{source}', which is replaced by {}",
                quoted(by)
            ));
        }
    }
    warnings
}

/// How many ids a cycle warning names before it counts the rest.
const CYCLE_SHOWN: usize = 20;

/// For a stack of ids, where the least of any top part is, in constant time
/// after a logarithmic push: `rows[i][j]` is the position of the least id of the
/// `2^j` entries ending at `i`.
#[derive(Default)]
struct Stack<'a> {
    ids: Vec<&'a str>,
    rows: Vec<Vec<usize>>,
}

impl<'a> Stack<'a> {
    fn least(&self, a: usize, b: usize) -> usize {
        if self.ids[b] < self.ids[a] { b } else { a }
    }

    fn push(&mut self, id: &'a str) {
        let at = self.ids.len();
        self.ids.push(id);
        let mut row = vec![at];
        let mut half = 1;
        while half * 2 <= at + 1 {
            let level = row.len() - 1;
            row.push(self.least(self.rows[at - half][level], row[level]));
            half *= 2;
        }
        self.rows.push(row);
    }

    fn pop(&mut self) {
        self.ids.pop();
        self.rows.pop();
    }

    /// The position of the least id from `from` to the top.
    fn least_from(&self, from: usize) -> usize {
        let top = self.ids.len() - 1;
        let level = (top - from + 1).ilog2() as usize;
        self.least(
            self.rows[from + (1 << level) - 1][level],
            self.rows[top][level],
        )
    }

    /// The warning for the cycle the ids from `from` to the top make, and the
    /// id it is reported on, the first of them.
    fn cycle(&self, from: usize) -> (&'a str, String) {
        let first = self.least_from(from);
        let length = self.ids.len() - from;
        let shown: Vec<&str> = self.ids[first..]
            .iter()
            .chain(&self.ids[from..first])
            .take(CYCLE_SHOWN)
            .copied()
            .collect();
        let path = shown.join(" replaces ");
        let rest = if length > CYCLE_SHOWN {
            format!(" (and {} more)", length - CYCLE_SHOWN)
        } else {
            format!(" replaces {}", self.ids[first])
        };
        (self.ids[first], format!("replacement cycle: {path}{rest}"))
    }
}

/// One warning for each cycle a depth-first pass over the replacements closes,
/// with the id it is reported on: a cycle is reported once, and where cycles
/// share nodes at least one of them is. The pass visits each replacement once and
/// keeps its own stack, so a long chain costs no more than its length.
fn cycles<'a>(replaces: &BTreeMap<&'a str, BTreeSet<&'a str>>) -> Vec<(&'a str, String)> {
    let next = |id| replaces.get(id).into_iter().flatten().copied();
    // Where an id sits on the stack, or `None` once it is done with.
    let mut seen: BTreeMap<&str, Option<usize>> = BTreeMap::new();
    let mut stack = Stack::default();
    let mut found = Vec::new();
    for &root in replaces.keys() {
        if seen.contains_key(root) {
            continue;
        }
        seen.insert(root, Some(0));
        stack.push(root);
        let mut pending = vec![next(root)];
        while let Some(targets) = pending.last_mut() {
            match targets.next() {
                Some(target) => match seen.get(target) {
                    Some(Some(from)) => found.push(stack.cycle(*from)),
                    Some(None) => {}
                    None => {
                        seen.insert(target, Some(stack.ids.len()));
                        stack.push(target);
                        pending.push(next(target));
                    }
                },
                None => {
                    if let Some(&done) = stack.ids.last() {
                        seen.insert(done, None);
                    }
                    stack.pop();
                    pending.pop();
                }
            }
        }
    }
    found
}

/// Every warning of this module, by node id.
pub(crate) fn warnings(
    nodes: &[&Node],
    today: Date,
    max_age_days: u64,
    owner: Option<&str>,
) -> BTreeMap<String, Vec<String>> {
    let by_id: BTreeMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), *n)).collect();
    let replaced_by = replacements(nodes, owner);
    let mut replaces: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (target, by) in &replaced_by {
        if let Some((&target, _)) = by_id.get_key_value(target.as_str()) {
            for &replacer in by {
                replaces.entry(replacer).or_default().insert(target);
            }
        }
    }

    let mut found = BTreeMap::new();
    for node in nodes {
        let mut warnings = Vec::new();
        if let Some(checked_on) = &node.checked_on {
            warnings.extend(age_warning(checked_on, today, max_age_days));
        }
        warnings.extend(source_warnings(node, &by_id, &replaced_by, owner));
        if node.confidence != Confidence::Graveyard
            && let Some(by) = replaced_by.get(&node.id)
        {
            warnings.push(format!(
                "replaced by {} but still {}",
                quoted(by),
                node.confidence
            ));
        }
        found.insert(node.id.clone(), warnings);
    }
    for (id, warning) in cycles(&replaces) {
        found.entry(id.to_string()).or_default().push(warning);
    }
    found
}
