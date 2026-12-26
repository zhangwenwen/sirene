//! Arrange a board or restore the active flowchart's automatic layout.
use super::*;
use crate::board::{GAP, HEADER, Snapshot};
use crate::drawing::Change;
use sirene_core::flowchart::{Flowchart, edit};
use sirene_core::scene::{Owner, Pt};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy)]
struct Connection {
    from: usize,
    to: usize,
    annotation: bool,
}

// Visit a component starting at its entry point. The second pass handles
// cycles without requiring the project links to form a DAG.
fn linked_order(n: usize, links: &[Connection]) -> Vec<usize> {
    let mut adjacent = vec![Vec::new(); n];
    let mut incoming = vec![false; n];
    for &Connection {
        from,
        to,
        annotation,
    } in links
    {
        adjacent[from].push((!annotation, to));
        adjacent[to].push((true, from));
        incoming[to] = true;
    }
    for group in &mut adjacent {
        group.sort_unstable();
    }
    let mut order = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    for root in (0..n)
        .filter(|&i| !incoming[i] && !adjacent[i].is_empty())
        .chain(0..n)
    {
        if seen[root] {
            continue;
        }
        let mut cursor = order.len();
        order.push(root);
        seen[root] = true;
        while cursor < order.len() {
            for &(_, next) in &adjacent[order[cursor]] {
                if !seen[next] {
                    seen[next] = true;
                    order.push(next);
                }
            }
            cursor += 1;
        }
    }
    order
}

fn transpose(p: Pt, columns: bool) -> Pt {
    if columns { Pt::new(p.y, p.x) } else { p }
}

// Lay out in local track coordinates, then transpose for vertical tracks.
// Positions are indexed by original object, independent of the reading order.
fn tracks(
    sizes: &[Pt],
    order: &[usize],
    count: usize,
    columns: bool,
    snake: bool,
    positions: &mut [Pt],
) -> Pt {
    let size = |i: usize| transpose(sizes[i], columns);
    let width = |row: &[usize]| row.iter().map(|&i| size(i).x + GAP).sum::<f32>() - GAP;
    let total = order.chunks(count).map(width).fold(0., f32::max);
    let mut y = 0.;
    for (r, row) in order.chunks(count).enumerate() {
        let h = row.iter().map(|&i| size(i).y).fold(0., f32::max);
        let mut x = (total - width(row)) * 0.5;
        for &i in row {
            let s = size(i);
            let left = if snake && r % 2 == 1 {
                total - x - s.x
            } else {
                x
            };
            positions[i] = transpose(Pt::new(left, y + (h - s.y) * 0.5), columns);
            x += s.x + GAP;
        }
        y += h + GAP;
    }
    transpose(Pt::new(total, y - GAP), columns)
}

// Normalize center distances by the space needed for the two objects.
// Adjacent pairs have distance ~1 regardless of their dimensions.
fn link_cost(sizes: &[Pt], positions: &[Pt], links: &[Connection]) -> f32 {
    let mut cost = 0.;
    for &Connection {
        from,
        to,
        annotation,
    } in links
    {
        let (a, b) = (sizes[from], sizes[to]);
        let (p, q) = (positions[from], positions[to]);
        let dx = (q.x - p.x + (b.x - a.x) * 0.5) / ((a.x + b.x) * 0.5 + GAP);
        let dy = (q.y - p.y + (b.y - a.y) * 0.5) / ((a.y + b.y) * 0.5 + GAP);
        let distance = (dx.abs() + dy.abs() - 1.).max(0.);
        cost += if annotation {
            distance * 0.85
        } else {
            let backwards = if dx.abs() > dy.abs() {
                dx < 0.
            } else {
                dy < 0.
            };
            distance * 0.45 + if backwards { 0.25 } else { 0. }
        };
    }
    cost / links.len().max(1) as f32
}

fn pack(sizes: &[Pt], view: gpui::Size<Pixels>, links: &[Connection]) -> Vec<Pt> {
    let n = sizes.len();
    if n <= 1 {
        return vec![Pt::default(); n];
    }
    let mut orders = vec![(0..n).collect::<Vec<_>>()];
    if !links.is_empty() {
        let grouped = linked_order(n, links);
        if grouped != orders[0] {
            orders.push(grouped);
        }
    }
    let mut counts: Vec<_> = (1..=n.min(64)).flat_map(|k| [k, n.div_ceil(k)]).collect();
    counts.sort_unstable();
    counts.dedup();
    let mut positions = vec![Pt::default(); n];
    let mut best = positions.clone();
    let mut high = -1.;
    let w = f32::from(view.width).max(1.);
    let h = f32::from(view.height).max(1.);
    for order in orders {
        for &count in &counts {
            for columns in [false, true] {
                for snake in [false, true] {
                    if snake && (links.is_empty() || count == 1 || count == n) {
                        continue;
                    }
                    let extent = tracks(sizes, &order, count, columns, snake, &mut positions);
                    let fit = (w / extent.x.max(1.)).min(h / extent.y.max(1.));
                    // Break near ties in favor of the viewport's reading axis.
                    let bias = if (extent.x >= extent.y) == (w >= h) {
                        1.04
                    } else {
                        1.
                    };
                    let score = fit * bias / (1. + link_cost(sizes, &positions, links));
                    if score > high {
                        high = score;
                        best.copy_from_slice(&positions);
                    }
                }
            }
        }
    }
    best
}

// Never break apart connected groups or detach an ungrouped node from its graph.
fn independent(chart: &Flowchart) -> Vec<usize> {
    let mut parents = HashMap::new();
    for (i, g) in chart.subgraphs.iter().enumerate() {
        for member in &g.members {
            parents.insert(member.as_str(), i);
        }
    }
    let mut roots = Vec::new();
    let mut scope = HashMap::new();
    for (i, g) in chart.subgraphs.iter().enumerate() {
        if parents.contains_key(g.id.as_str()) {
            continue;
        }
        roots.push(i);
        let mut stack = vec![g];
        while let Some(group) = stack.pop() {
            if scope.insert(group.id.as_str(), i).is_some() {
                return Vec::new();
            }
            for member in &group.members {
                if let Some(child) = chart.subgraph(member) {
                    stack.push(child);
                } else if scope.insert(member.as_str(), i).is_some() {
                    return Vec::new();
                }
            }
        }
    }
    if chart
        .nodes
        .iter()
        .any(|n| !scope.contains_key(n.id.as_str()))
        || chart
            .edges
            .iter()
            .any(|e| scope.get(e.from.as_str()) != scope.get(e.to.as_str()))
    {
        return Vec::new();
    }
    roots
}

impl Viewer {
    pub(super) fn arrange_board(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.clear_focus();
        self.dismiss_alignment(cx);
        w.focus(&self.drawing_focus, cx);
        let scene = self.scene(w);
        self.sync_board(w, scene);
        if self.board.tiles.len() < 2 {
            return;
        }
        let before = Snapshot::capture(self);
        let sizes: Vec<_> = self
            .board
            .tiles
            .iter()
            .map(|t| Pt::new(t.width(), t.scene.height + HEADER))
            .collect();
        let view = self.frame().size;
        let links: Vec<_> = self
            .board
            .tiles
            .iter()
            .enumerate()
            .flat_map(|(from, t)| {
                t.connections().map(move |(to, annotation)| Connection {
                    from,
                    to,
                    annotation,
                })
            })
            .collect();
        let mut positions = pack(&sizes, view, &links);
        for point in &mut positions {
            point.y += HEADER;
        }
        self.place_tiles(&positions);
        self.fit_pending = false;
        self.fit_board(view, 1.5, cx);
        if !before.matches(&self.board) {
            let after = Snapshot::capture(self);
            self.history.push(Change::Layout(before, after));
            self.future.clear();
        }
        w.set_window_title(&self.doc.title());
        cx.notify();
    }

    pub(super) fn arrange_groups(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.doc.takes_shapes()
            || self.doc.chart.subgraphs.is_empty()
            || self.doc.read_only().is_some()
        {
            return;
        }
        self.clear_focus();
        self.dismiss_alignment(cx);
        w.focus(&self.drawing_focus, cx);
        if self
            .doc
            .problems
            .iter()
            .any(|p| p.severity == Severity::Error)
        {
            self.notice = Some("Fix flowchart errors before arranging subgraphs".into());
            cx.notify();
            return;
        }
        let mut chart = self.doc.chart.clone();
        chart.subgraph_offsets.clear();
        let roots = independent(&chart);
        let mut offsets = BTreeMap::new();
        if roots.len() > 1 {
            let block = self.doc.block_info().map_or(0, |(n, _, _)| n - 1);
            if self.doc.project.is_none()
                && let Some(folds) = self.folds_for(block)
            {
                crate::project::apply_folds(folds, &mut chart);
            }
            let metrics = Metrics {
                window: w,
                font: self.drawing_font(w),
            };
            let Ok(scene) = sirene_core::scene::flowchart(
                &chart,
                &metrics,
                &self.doc.theme.apply(&self.theme()),
            ) else {
                return;
            };
            let mut sizes = Vec::new();
            let mut origins = Vec::new();
            for &i in &roots {
                let Some((a, b)) = scene.bounds(Owner::Cluster(i)) else {
                    return;
                };
                sizes.push(Pt::new((b.x - a.x).ceil(), (b.y - a.y).ceil()));
                origins.push(a);
            }
            let packed = pack(&sizes, self.frame().size, &[]);
            let left = origins.iter().map(|o| o.x).fold(f32::INFINITY, f32::min);
            let top = origins.iter().map(|o| o.y).fold(f32::INFINITY, f32::min);
            for ((i, origin), target) in roots.into_iter().zip(&origins).zip(packed) {
                let dx = (target.x + left - origin.x).round() as i32;
                let dy = (target.y + top - origin.y).round() as i32;
                offsets.insert(chart.subgraphs[i].id.clone(), (dx, dy));
            }
        }
        if let Some(change) = edit::arrange_groups(&self.doc.source, &offsets) {
            self.apply(change, w, cx);
        }
        let scene = self.scene(w);
        self.sync_board(w, scene.clone());
        let view = self.frame().size;
        let scale = (f32::from(view.width) / scene.width.max(1.))
            .min(f32::from(view.height) / (scene.height + HEADER));
        self.set_zoom(scale.min(1.5), cx);
        if self.board.enabled() {
            self.focus_diagram(self.board.active, w, cx);
        } else {
            self.pan = Point::default();
        }
        cx.notify();
    }
}

impl Viewer {
    pub(crate) fn arrange_selection(
        &mut self,
        align_left: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = &self.tiles_selected;
        if ids.len() < 2 {
            return;
        }
        let before = Snapshot::capture(self);
        let mut positions = before.positions.clone();
        let mut origin = Pt::new(f32::INFINITY, f32::INFINITY);
        let mut sizes = vec![];
        let mut links = vec![];
        let local: HashMap<_, _> = ids.iter().copied().zip(0..).collect();
        for (from, &i) in ids.iter().enumerate() {
            let t = &self.board.tiles[i];
            origin.x = origin.x.min(t.origin.x);
            origin.y = origin.y.min(t.origin.y);
            sizes.push(Pt::new(t.width(), t.scene.height + HEADER));
            for (j, annotation) in t.connections() {
                if let Some(&to) = local.get(&j) {
                    links.push(Connection {
                        from,
                        to,
                        annotation,
                    });
                }
            }
        }
        if let Some(left) = align_left {
            for &i in ids {
                if left {
                    positions[i].x = origin.x;
                } else {
                    positions[i].y = origin.y;
                }
            }
        } else {
            for (&i, at) in ids.iter().zip(pack(&sizes, self.frame().size, &links)) {
                positions[i] = Pt::new(origin.x + at.x, origin.y + at.y);
            }
        }
        self.place_tiles(&positions);
        self.commit_positions(before, w, cx);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;
    #[test]
    fn adapts_to_viewport_and_diagram_shape() {
        let pair = [Pt::new(200., 180.); 2];
        let wide = size(px(1200.), px(600.));
        let tall = size(px(440.), px(900.));
        let p = pack(&pair, wide, &[]);
        assert_eq!(p[0].y, p[1].y);
        let p = pack(&pair, tall, &[]);
        assert_eq!(p[0].x, p[1].x);
        let p = pack(&[Pt::new(900., 110.); 2], wide, &[]);
        assert_eq!(p[0].x, p[1].x);
    }

    #[test]
    fn associates_notes_with_their_diagrams_even_for_cycles() {
        let sizes = [Pt::new(220., 170.); 4];
        let links = [(0, 3), (1, 2), (3, 0)].map(|(from, to)| Connection {
            from,
            to,
            annotation: true,
        });
        let view = size(px(1600.), px(300.));
        let p = pack(&sizes, view, &links);
        for l in links {
            assert_eq!((p[l.from].x - p[l.to].x).abs(), 260.);
        }
        assert_eq!(pack(&sizes, view, &links), p);
    }

    #[test]
    fn mixed_tiles_keep_clearance() {
        let sizes = [
            Pt::new(530., 210.),
            Pt::new(160., 470.),
            Pt::new(300., 110.),
            Pt::new(400., 245.),
            Pt::new(280., 150.),
        ];
        let links = [Connection {
            from: 4,
            to: 1,
            annotation: true,
        }];
        for w in [300., 640., 1200., 2000.] {
            let p = pack(&sizes, size(px(w), px(640.)), &links);
            for i in 0..p.len() {
                for j in 0..i {
                    assert!(
                        p[i].x + sizes[i].x + GAP <= p[j].x
                            || p[j].x + sizes[j].x + GAP <= p[i].x
                            || p[i].y + sizes[i].y + GAP <= p[j].y
                            || p[j].y + sizes[j].y + GAP <= p[i].y
                    );
                }
            }
        }
    }
}
