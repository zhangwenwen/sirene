//! Arrange a board or restore the active flowchart's automatic layout.
use super::*;
use crate::board::{GAP, HEADER, Snapshot};
use crate::drawing::Change;
use sirene_core::flowchart::{Flowchart, edit};
use sirene_core::scene::{Owner, Pt};
use std::collections::{BTreeMap, HashMap};

/// Test row lengths against the actual viewport, including uneven tile sizes.
/// Sample large boards to bound work while still considering a single row and column.
fn pack(sizes: &[Pt], view: gpui::Size<Pixels>) -> Vec<Pt> {
    if sizes.is_empty() {
        return Vec::new();
    }
    let measure = |row: &[Pt]| {
        Pt::new(
            row.iter().map(|s| s.x).sum::<f32>() + GAP * (row.len() - 1) as f32,
            row.iter().map(|s| s.y).fold(0., f32::max),
        )
    };
    let mut best = (0., 1, 0.);
    let n = sizes.len();
    let candidates = (1..=n.min(96)).flat_map(|k| [k, n.div_ceil(k)]);
    for columns in candidates {
        let mut width = 0f32;
        let mut height = -GAP;
        for row in sizes.chunks(columns) {
            let dim = measure(row);
            width = width.max(dim.x);
            height += dim.y + GAP;
        }
        let scale =
            (f32::from(view.width) / width.max(1.)).min(f32::from(view.height) / height.max(1.));
        if scale > best.0 {
            best = (scale, columns, width);
        }
    }
    let mut result = Vec::with_capacity(n);
    let mut y = 0.;
    for row in sizes.chunks(best.1) {
        let dim = measure(row);
        let mut x = ((best.2 - dim.x) / 2.).round();
        for s in row {
            result.push(Pt::new(x, y));
            x += s.x + GAP;
        }
        y += dim.y + GAP;
    }
    result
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
        let mut positions = pack(&sizes, view);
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
            let packed = pack(&sizes, self.frame().size);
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
