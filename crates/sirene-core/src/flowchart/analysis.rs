//! Structural comparisons and reachability on the semantic graph, before layout.
use super::{Edge, Flowchart, Stroke};
use crate::scene::Owner;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Upstream,
    Downstream,
}

/// Each node is expanded at most once, including in recurrent networks.
pub fn trace(chart: &Flowchart, seeds: &[String], direction: Direction) -> HashSet<Owner> {
    let mut links = HashMap::<&str, Vec<(usize, &str)>>::new();
    for (i, e) in chart.edges.iter().enumerate() {
        if e.stroke == Stroke::Invisible {
            continue;
        }
        let mut link = |reverse: bool| {
            let (mut a, mut b) = (e.from.as_str(), e.to.as_str());
            if reverse != (direction == Direction::Upstream) {
                (a, b) = (b, a);
            }
            links.entry(a).or_default().push((i, b));
        };
        if e.end.is_some() || e.start.is_none() {
            link(false)
        }
        if e.start.is_some() {
            link(true)
        }
    }
    let mut stack: Vec<_> = seeds.iter().map(String::as_str).collect();
    let mut visited = HashSet::new();
    let mut result = HashSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if let Some(next) = links.get(id) {
            for &(i, target) in next {
                result.insert(Owner::Edge(i));
                stack.push(target);
            }
        }
    }
    // Highlight the visible group proxy when a traced node is folded away.
    let mut parents = HashMap::new();
    for (i, group) in chart.subgraphs.iter().enumerate() {
        for member in &group.members {
            parents.insert(member.as_str(), i);
        }
    }
    let mut seen = HashSet::new();
    for &id in &visited {
        let mut current = id;
        while let Some(&i) = parents.get(current) {
            if !seen.insert(i) {
                break;
            }
            let group = &chart.subgraphs[i];
            if group.is_collapsed() {
                result.insert(Owner::Cluster(i));
            }
            current = &group.id;
        }
    }
    for (id, owner, _) in items(chart) {
        if visited.contains(id) {
            result.insert(owner);
        }
    }
    result
}

fn items(chart: &Flowchart) -> impl Iterator<Item = (&str, Owner, &str)> {
    chart
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), Owner::Node(i), n.label.text.as_str()))
        .chain(
            chart
                .subgraphs
                .iter()
                .enumerate()
                .map(|(i, s)| (s.id.as_str(), Owner::Cluster(i), s.title.text.as_str())),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Removed,
    Modified,
    Ambiguous,
}

#[derive(Default, Debug)]
pub struct Diff {
    pub pairs: Vec<(Owner, Owner)>,
    pub before: HashMap<Owner, Change>,
    pub after: HashMap<Owner, Change>,
}

#[derive(Default)]
struct Index<'a> {
    groups: HashMap<(bool, String), Vec<&'a str>>,
    owners: HashMap<&'a str, Owner>,
    neighbors: HashMap<&'a str, Vec<(bool, String)>>,
}

fn index(chart: &Flowchart) -> Index<'_> {
    let mut result = Index::default();
    let mut names = HashMap::new();
    for (id, owner, label) in items(chart) {
        let label = if label.is_empty() { id } else { label };
        let key: String = label
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
            .collect();
        let key = if key.is_empty() {
            label.to_owned()
        } else {
            key
        };
        names.insert(id, key.clone());
        result
            .groups
            .entry((matches!(owner, Owner::Cluster(_)), key))
            .or_default()
            .push(id);
        result.owners.insert(id, owner);
    }
    for e in &chart.edges {
        for (a, b, out) in [(&e.from, &e.to, true), (&e.to, &e.from, false)] {
            if let Some(name) = names.get(b.as_str()) {
                result
                    .neighbors
                    .entry(a)
                    .or_default()
                    .push((out, name.clone()));
            }
        }
    }
    for list in result.neighbors.values_mut() {
        list.sort();
    }
    result
}

fn same_link(a: &Edge, b: &Edge) -> bool {
    (a.start, a.end, a.stroke, &a.label) == (b.start, b.end, b.stroke, &b.label)
}

/// IDs are local to each source. Only resolve repeated labels with unique context.
pub fn compare(a: &Flowchart, b: &Flowchart) -> Diff {
    use Change::*;
    let left = index(a);
    let right = index(b);
    let mut d = Diff::default();
    let mut pairs = HashMap::new();
    for (key, ids) in &right.groups {
        for id in ids {
            d.after.insert(
                right.owners[id],
                if left.groups.contains_key(key) {
                    Ambiguous
                } else {
                    Added
                },
            );
        }
    }
    for (key, ids) in &left.groups {
        let candidates = right.groups.get(key);
        for &id in ids {
            let old = left.owners[id];
            let Some(targets) = candidates else {
                d.before.insert(old, Removed);
                continue;
            };
            let dest = if ids.len() == 1 && targets.len() == 1 {
                Some(targets[0])
            } else {
                let context = left.neighbors.get(id);
                let mut matches = targets
                    .iter()
                    .copied()
                    .filter(|t| right.neighbors.get(t) == context);
                let first = matches.next();
                first.filter(|_| {
                    matches.next().is_none()
                        && ids
                            .iter()
                            .filter(|t| left.neighbors.get(*t) == context)
                            .count()
                            == 1
                })
            };
            let Some(dest) = dest else {
                d.before.insert(old, Ambiguous);
                continue;
            };
            pairs.insert(id, dest);
            let new = right.owners[dest];
            d.pairs.push((old, new));
            d.after.remove(&new);
            if let (Owner::Node(i), Owner::Node(j)) = (old, new)
                && a.nodes[i].shape != b.nodes[j].shape
            {
                d.before.insert(old, Modified);
                d.after.insert(new, Modified);
            }
        }
    }
    let mut remaining = HashMap::<_, Vec<usize>>::new();
    for (j, e) in b.edges.iter().enumerate() {
        remaining
            .entry((e.from.as_str(), e.to.as_str()))
            .or_default()
            .push(j);
    }
    // Consume exact parallel links first, then pair changed labels and arrow styles.
    let mut pending = Vec::new();
    for (i, e) in a.edges.iter().enumerate() {
        let key = pairs
            .get(e.from.as_str())
            .zip(pairs.get(e.to.as_str()))
            .map(|(&x, &y)| (x, y));
        if let Some(key) = key
            && let Some(list) = remaining.get_mut(&key)
        {
            if let Some(k) = list.iter().position(|&j| same_link(e, &b.edges[j])) {
                list.swap_remove(k);
            } else {
                pending.push((i, key));
            }
        } else {
            d.before.insert(Owner::Edge(i), Removed);
        }
    }
    for (i, key) in pending {
        if let Some(j) = remaining.get_mut(&key).and_then(Vec::pop) {
            d.before.insert(Owner::Edge(i), Modified);
            d.after.insert(Owner::Edge(j), Modified);
        } else {
            d.before.insert(Owner::Edge(i), Removed);
        }
    }
    for j in remaining.into_values().flatten() {
        d.after.insert(Owner::Edge(j), Added);
    }
    for (chart, idx, marks) in [(a, left, &mut d.before), (b, right, &mut d.after)] {
        for (i, e) in chart.edges.iter().enumerate() {
            if [&e.from, &e.to].iter().any(|id| {
                idx.owners.get(id.as_str()).and_then(|o| marks.get(o)) == Some(&Ambiguous)
            }) {
                marks.insert(Owner::Edge(i), Ambiguous);
            }
        }
    }
    d
}

/// Nodes on directed walks from start to end (cycles are visited once).
pub fn between(chart: &Flowchart, start: &str, end: &str) -> HashSet<Owner> {
    let forward = trace(chart, &[start.to_owned()], Direction::Downstream);
    if !items(chart).any(|(id, owner, _)| id == end && forward.contains(&owner)) {
        return HashSet::new();
    }
    let backward = trace(chart, &[end.to_owned()], Direction::Upstream);
    forward.intersection(&backward).copied().collect()
}

/// A group and its descendants, or an explicit set of nodes, with internal links.
pub fn fragment(chart: &Flowchart, ids: &[String]) -> Flowchart {
    let mut keep = HashSet::new();
    let mut stack: Vec<_> = ids.iter().map(String::as_str).collect();
    while let Some(id) = stack.pop() {
        if keep.insert(id)
            && let Some(s) = chart.subgraph(id)
        {
            stack.extend(s.members.iter().map(String::as_str));
        }
    }
    let mut result = Flowchart::default();
    result.nodes.extend(
        chart
            .nodes
            .iter()
            .filter(|n| keep.contains(n.id.as_str()))
            .cloned(),
    );
    result.subgraphs.extend(
        chart
            .subgraphs
            .iter()
            .filter(|n| keep.contains(n.id.as_str()))
            .cloned(),
    );
    result.edges.extend(
        chart
            .edges
            .iter()
            .filter(|e| keep.contains(e.from.as_str()) && keep.contains(e.to.as_str()))
            .cloned(),
    );
    result
}

/// Compare internal links and members independently of the enclosing group's name.
/// Return owners in the two original scenes, including parallel edge indices.
pub fn compare_groups(a: &Flowchart, left: &str, b: &Flowchart, right: &str) -> Option<Diff> {
    fn scope(chart: &Flowchart, id: &str) -> Option<(Flowchart, HashMap<Owner, Owner>)> {
        chart.subgraph(id)?;
        let mut part = fragment(chart, &[id.to_owned()]);
        part.subgraphs.retain(|g| g.id != id);
        part.edges.retain(|e| e.from != id && e.to != id);
        let original: HashMap<_, _> = items(chart).map(|(id, o, _)| (id, o)).collect();
        let mut map: HashMap<_, _> = items(&part).map(|(id, o, _)| (o, original[id])).collect();
        let mut j = 0;
        for (i, e) in chart.edges.iter().enumerate() {
            if part.edges.get(j) == Some(e) {
                map.insert(Owner::Edge(j), Owner::Edge(i));
                j += 1;
            }
        }
        Some((part, map))
    }
    let (a, ma) = scope(a, left)?;
    let (b, mb) = scope(b, right)?;
    let diff = compare(&a, &b);
    Some(Diff {
        before: diff.before.into_iter().map(|(i, c)| (ma[&i], c)).collect(),
        after: diff.after.into_iter().map(|(i, c)| (mb[&i], c)).collect(),
        pairs: diff
            .pairs
            .into_iter()
            .map(|(i, j)| (ma[&i], mb[&j]))
            .collect(),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use Change::*;
    use Owner::{Edge, Node};
    fn graph(s: &str) -> Flowchart {
        let lowered = crate::flowchart::parse(&format!("flowchart TD\n{s}\n")).lower();
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        lowered.flowchart
    }
    #[test]
    fn direction_and_cycles() {
        let chart = graph("A --> B --> C --> B\nD --> C\nC --> E");
        let path = trace(&chart, &["B".into()], Direction::Downstream);
        assert_eq!(
            path,
            HashSet::from([Node(1), Node(2), Node(4), Edge(1), Edge(2), Edge(4)])
        );
        let path = trace(&chart, &["B".into()], Direction::Upstream);
        assert!(!path.contains(&Node(4)));
        assert!(path.contains(&Node(0)) && path.contains(&Node(3)));
    }
    #[test]
    fn diff_ignores_local_ids_and_handles_insertion() {
        let a = graph("A[Self Attention] --> B[FFN]");
        let b = graph("B[Self-Attention] --> A[Depth] --> C[FFN]");
        let d = compare(&a, &b);
        assert_eq!(d.before, HashMap::from([(Edge(0), Removed)]));
        assert_eq!(
            d.after,
            HashMap::from([(Node(1), Added), (Edge(0), Added), (Edge(1), Added)])
        );
    }
    #[test]
    fn matches_repeats_by_context_and_preserves_parallel_links() {
        let a = graph("A --> X[Norm] --> B --> Y[Norm]\nA -->|skip| X");
        let b = graph("A -->|residual| P[Norm]\nA --> P --> B --> Q[Norm]");
        let d = compare(&a, &b);
        assert_eq!(d.before, HashMap::from([(Edge(3), Modified)]));
        assert_eq!(d.after, HashMap::from([(Edge(0), Modified)]));
        let a = graph("A --> X[Norm]\nA --> Y[Norm]");
        assert_eq!(compare(&a, &a).after[&Node(1)], Ambiguous);
    }

    #[test]
    fn paths_ignore_side_branches_and_direction_matters() {
        let c = graph("A --> B --> C\nA --> D\nE --> C");
        assert_eq!(
            between(&c, "A", "C"),
            HashSet::from([Node(0), Node(1), Node(2), Edge(0), Edge(1)])
        );
        assert!(between(&c, "C", "A").is_empty());
    }

    #[test]
    fn local_diff_maps_links_back_to_the_original_scene() {
        let a = graph("D --> A\nsubgraph first [Decoder]\nA --> B\nend");
        let b = graph("Z --> X[A]\nsubgraph second [Variant]\nX --> Y[Attention] --> B\nend");
        let d = compare_groups(&a, "first", &b, "second").unwrap();
        assert_eq!(d.before, HashMap::from([(Edge(1), Removed)]));
        assert_eq!(
            d.after,
            HashMap::from([(Node(2), Added), (Edge(1), Added), (Edge(2), Added)])
        );
        assert_eq!(d.pairs.len(), 2);
    }

    #[test]
    fn paste_nested_group_avoids_existing_ids_and_external_links() {
        let c = graph(
            "subgraph outer [Group]\nsubgraph inner [Block]\nA(Query) -->|key| B[Attention]\nend\nend\nB --> C",
        );
        let part = fragment(&c, &["outer".into()]);
        let target = "flowchart TD\ncopy1 --> A\n";
        let pasted = crate::flowchart::edit::paste_fragment(target, &part)
            .unwrap()
            .apply(target);
        let chart = crate::flowchart::parse(&pasted).lower().flowchart;
        assert_eq!(chart.nodes.len(), 4);
        assert_eq!(chart.edges.len(), 2);
        assert_eq!(chart.subgraphs.len(), 2);
        assert_eq!(chart.edges[1].label.as_ref().unwrap().text, "key");
        assert_ne!(chart.edges[1].from, "copy1");
        assert_eq!(chart.nodes[2].shape, c.nodes[0].shape);
    }
}
