//! Apply manual displacements after automatic layout, before painting or export.
use crate::flowchart::Flowchart;
use crate::layout::{Graph, Item, Layout, Point, Rect};

pub(super) fn apply(chart: &Flowchart, g: &Graph, l: &mut Layout) {
    let own = |id: &str| chart.subgraph_offsets.get(id).copied().unwrap_or_default();
    let mut groups = Vec::new();
    let mut depths = Vec::new();
    for i in 0..g.clusters.len() {
        let mut parent = Some(i);
        let (mut x, mut y, mut depth) = (0, 0, 0);
        while let Some(j) = parent {
            let (dx, dy) = own(&chart.subgraphs[j].id);
            x += dx;
            y += dy;
            depth += 1;
            parent = g.clusters[j].parent;
        }
        groups.push((x, y));
        depths.push((depth, i));
        shift(&mut l.clusters[i], (x, y));
        if let Some(t) = &mut l.titles[i] {
            shift(t, (x, y));
        }
    }
    // Grow enclosing frames from the inside out, leaving room for their titles.
    let mut grown = vec![false; groups.len()];
    for (i, node) in g.nodes.iter().enumerate() {
        let (dx, dy) = own(&chart.nodes[i].id);
        if let Some(j) = node.parent
            && (dx, dy) != (0, 0)
        {
            let mut rect = l.nodes[i];
            shift(&mut rect, (groups[j].0 + dx, groups[j].1 + dy));
            expand(l, j, rect, &mut grown);
        }
    }
    depths.sort_unstable();
    for (_, i) in depths.into_iter().rev() {
        let Some(j) = g.clusters[i].parent else {
            continue;
        };
        if groups[i] == groups[j] && !grown[i] {
            continue;
        }
        expand(l, j, l.clusters[i], &mut grown);
    }
    let delta = |item: Item| match item {
        Item::Cluster(i) => groups[i],
        Item::Node(i) => {
            let (x, y) = g.nodes[i].parent.map(|j| groups[j]).unwrap_or_default();
            // Folded groups appear as nodes in the displayed chart.
            let (dx, dy) = own(&chart.nodes[i].id);
            (x + dx, y + dy)
        }
    };
    for (i, r) in l.nodes.iter_mut().enumerate() {
        shift(r, delta(Item::Node(i)));
    }
    for (n, r) in g.notes.iter().zip(&mut l.notes) {
        shift(r, delta(n.target));
    }
    let bounds = |item| match item {
        Item::Node(i) => l.nodes[i],
        Item::Cluster(i) => l.clusters[i],
    };
    for (e, route) in g.edges.iter().zip(&mut l.edges) {
        let Some(route) = route else { continue };
        let d = delta(e.from);
        let resized = |item| matches!(item,Item::Cluster(i) if grown[i]);
        if d == delta(e.to) && !resized(e.from) && !resized(e.to) {
            for p in &mut route.points {
                p.x += d.0;
                p.y += d.1;
            }
            if let Some(r) = &mut route.label {
                shift(r, d);
            }
        } else {
            // Reconnect the facing sides. Painting clips the ends to the actual shapes.
            let a = bounds(e.from);
            let b = bounds(e.to);
            let mut start = Point::new(a.x + a.w / 2, a.y + a.h / 2);
            let mut end = Point::new(b.x + b.w / 2, b.y + b.h / 2);
            let horizontal = (start.x - end.x).abs() - (a.w + b.w) / 2
                >= (start.y - end.y).abs() - (a.h + b.h) / 2;
            let (p, q) = if horizontal {
                (start.x, end.x) = if start.x < end.x {
                    (a.right(), b.x)
                } else {
                    (a.x, b.right())
                };
                let x = (start.x + end.x) / 2;
                (Point::new(x, start.y), Point::new(x, end.y))
            } else {
                (start.y, end.y) = if start.y < end.y {
                    (a.bottom(), b.y)
                } else {
                    (a.y, b.bottom())
                };
                let y = (start.y + end.y) / 2;
                (Point::new(start.x, y), Point::new(end.x, y))
            };
            route.points = vec![start, p, q, end];
            if let Some(r) = &mut route.label {
                r.x = (p.x + q.x - r.w) / 2;
                r.y = (p.y + q.y - r.h) / 2;
            }
        }
    }
    // A wide row of groups can become several compact rows. Do not keep the
    // unused trailing area of the old layout in the fitted scene or export.
    if l.clusters.len() > 1 {
        let mut right = 0;
        let mut bottom = 0;
        for rect in l
            .clusters
            .iter()
            .chain(&l.nodes)
            .chain(&l.notes)
            .chain(l.titles.iter().flatten())
            .chain(l.edges.iter().flatten().filter_map(|e| e.label.as_ref()))
        {
            right = right.max(rect.right());
            bottom = bottom.max(rect.bottom());
        }
        for p in l.edges.iter().flatten().flat_map(|e| &e.points) {
            right = right.max(p.x);
            bottom = bottom.max(p.y);
        }
        l.size.w = l.size.w.min(right + 1);
        l.size.h = l.size.h.min(bottom + 1);
    }
}

fn shift(r: &mut Rect, (dx, dy): (i32, i32)) {
    r.x += dx;
    r.y += dy;
}

fn expand(l: &mut Layout, j: usize, child: Rect, grown: &mut [bool]) {
    let parent = &mut l.clusters[j];
    let before = *parent;
    let top = l.titles[j].map_or(8, |t| t.h + 12);
    let right = parent.right().max(child.right() + 8);
    let bottom = parent.bottom().max(child.bottom() + 8);
    let y = parent.y.min(child.y - top);
    if let Some(t) = &mut l.titles[j] {
        t.y += y - parent.y;
    }
    parent.x = parent.x.min(child.x - 8);
    parent.y = y;
    parent.w = right - parent.x + 1;
    parent.h = bottom - y + 1;
    grown[j] |= *parent != before;
}
