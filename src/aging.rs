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
fn plain<'t>(target: &'t str, owner: Option<&str>) -> &'t str {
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
        .map(|r| r.target.as_str())
        .collect();
    let mut sources: BTreeSet<String> = node
        .all_edges()
        .into_iter()
        .filter(|e| e.edge_type.is_blocking())
        .map(|e| plain(&e.target, owner).to_string())
        .collect();
    sources.extend(conditional.iter().map(|t| plain(t, owner).to_string()));

    let mut warnings = Vec::new();
    for source in &sources {
        // Resting on what it replaced is what a replacement does.
        let by = replaced_by.get(source);
        if by.is_some_and(|by| by.contains(node.id.as_str())) {
            continue;
        }
        // The other warning reads `conditional_on` targets as they are written.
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

/// The shortest chain of replacements from `start` back to itself, as the ids
/// passed, each replacing the next.
fn cycle<'a>(
    start: &'a str,
    replaces: &BTreeMap<&'a str, BTreeSet<&'a str>>,
) -> Option<Vec<&'a str>> {
    let mut seen = BTreeSet::new();
    let mut paths = std::collections::VecDeque::from([vec![start]]);
    while let Some(path) = paths.pop_front() {
        let last = path.last()?;
        for &next in replaces.get(last).into_iter().flatten() {
            let mut longer = path.clone();
            longer.push(next);
            if next == start {
                return Some(longer);
            }
            if seen.insert(next) {
                paths.push_back(longer);
            }
        }
    }
    None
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
        if let Some(path) = cycle(&node.id, &replaces) {
            warnings.push(format!("replacement cycle: {}", path.join(" replaces ")));
        }
        found.insert(node.id.clone(), warnings);
    }
    found
}
