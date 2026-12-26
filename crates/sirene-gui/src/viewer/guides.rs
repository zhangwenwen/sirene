//! Frozen node geometry keeps snap targets stable during a live layout preview.
use super::*;
use gpui::point;
use sirene_core::{flowchart::edit, scene::Owner};

type P = Point<Pixels>;
#[derive(Default)]
pub(crate) struct Guides {
    targets: Vec<(P, P)>,
    lines: Vec<(P, P)>,
    size: P,
}

impl Guides {
    pub(crate) fn snap(&mut self, corner: P, mut delta: (i32, i32), zoom: f32) -> (i32, i32) {
        self.lines.clear();
        if delta == (0, 0) {
            return delta;
        }
        for vertical in [false, true] {
            let axis = |p: P| if vertical { p.y } else { p.x };
            let cross = |p: P| if vertical { p.x } else { p.y };
            let shift = if vertical { delta.0 } else { delta.1 };
            let edge = cross(corner) + px(shift as f32 * zoom);
            let end = edge + cross(self.size);
            let d = if vertical { &mut delta.1 } else { &mut delta.0 };
            let start = axis(corner) + px(*d as f32 * zoom);
            let mut best = px(5.);
            let mut guide = None;
            let mut left = None;
            let mut right = None;
            let at = |x, y| if vertical { point(y, x) } else { point(x, y) };
            for &(a, b) in &self.targets {
                if cross(a) < end && cross(b) > edge {
                    if axis(b) <= start {
                        left = Some(axis(b).max(left.unwrap_or(axis(b))));
                    }
                    if axis(a) >= start + axis(self.size) {
                        right = Some(axis(a).min(right.unwrap_or(axis(a))));
                    }
                }
                for k in [0., 0.5, 1.] {
                    let target = axis(a) + (axis(b) - axis(a)) * k;
                    let diff = target - start - axis(self.size) * k;
                    if diff.abs() < best {
                        best = diff.abs();
                        let lo = cross(a).min(edge) - px(12.);
                        let hi = cross(b).max(end) + px(12.);
                        guide = Some((diff, (at(target, lo), at(target, hi))));
                    }
                }
            }
            if let (Some(lo), Some(hi)) = (left, right) {
                let target = (lo + hi - axis(self.size)) / 2.;
                let diff = target - start;
                if diff.abs() < best {
                    let mid = (edge + end) / 2.;
                    self.lines.push((at(lo, mid), at(target, mid)));
                    guide = Some((diff, (at(target + axis(self.size), mid), at(hi, mid))));
                }
            }
            if let Some((diff, line)) = guide {
                *d += (f32::from(diff) / zoom).round() as i32;
                self.lines.push(line);
            }
        }
        delta
    }
}

impl Viewer {
    fn node_boxes(&mut self, w: &Window) -> Vec<(String, P, P)> {
        let scene = self.scene(w);
        let at = self.placement(w);
        self.doc
            .chart
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let (a, b) = scene.bounds(Owner::Node(i))?;
                Some((n.id.clone(), at.map(a), at.map(b)))
            })
            .collect()
    }

    pub(crate) fn start_guides(&mut self, id: &str, w: &Window) -> Guides {
        let mut guides = Guides::default();
        let selected = self.selected_nodes();
        for (key, a, b) in self.node_boxes(w) {
            if key == id {
                guides.size = b - a;
            } else if !selected.contains(&key) {
                guides.targets.push((a, b));
            }
        }
        guides
    }

    pub(crate) fn box_select(&mut self, start: P, end: P, w: &Window, cx: &mut Context<Self>) {
        let inside = |p: P| {
            p.x >= start.x.min(end.x)
                && p.x <= start.x.max(end.x)
                && p.y >= start.y.min(end.y)
                && p.y <= start.y.max(end.y)
        };
        let mut items = self.selection.clone();
        for (id, a, b) in self.node_boxes(w) {
            let item = Item::Node(id);
            if inside(a) && inside(b) && !items.contains(&item) {
                items.push(item);
            }
        }
        self.select(items, cx);
    }

    pub(super) fn guide_lines(&self) -> Vec<(P, P)> {
        match &self.drag {
            Some(Drag::BoxSelect {
                start: a, at: b, ..
            }) => {
                let c = point(a.x, b.y);
                let d = point(b.x, a.y);
                vec![(*a, c), (c, *b), (*b, d), (d, *a)]
            }
            Some(Drag::Move { guides, .. }) => guides.lines.clone(),
            _ => Vec::new(),
        }
    }

    pub(super) fn align_nodes(
        &mut self,
        vertical: bool,
        spread: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selected_nodes();
        let zoom = self.zoom;
        let axis = |p: P| f32::from(if vertical { p.y } else { p.x }) / zoom;
        let mut boxes: Vec<_> = self
            .node_boxes(w)
            .into_iter()
            .filter(|(id, _, _)| ids.contains(id))
            .map(|(id, a, b)| (id, axis(a), axis(b)))
            .collect();
        if boxes.len() < if spread { 3 } else { 2 } {
            return;
        }
        boxes.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut pos = boxes[0].1;
        let span = boxes.iter().map(|(_, _, b)| *b).fold(pos, f32::max) - pos;
        let gap =
            (span - boxes.iter().map(|(_, a, b)| b - a).sum::<f32>()) / (boxes.len() - 1) as f32;
        let gap = if gap < 0. { 16. } else { gap };
        let center = pos + span / 2.;
        let mut moves = Vec::new();
        for (id, a, b) in boxes {
            let d = if spread {
                pos - a
            } else {
                center - (a + b) / 2.
            }
            .round() as i32;
            pos += b - a + gap;
            if d != 0 {
                moves.push((id, if vertical { (0, d) } else { (d, 0) }));
            }
        }
        if let Some(e) = edit::offset_nodes(&self.doc.source, &moves) {
            self.apply(e, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snaps_to_center_and_equal_gaps_at_screen_tolerance() {
        let p = |x, y| point(px(x), px(y));
        let mut g = Guides {
            targets: vec![(p(0., 0.), p(20., 20.)), (p(100., 0.), p(120., 20.))],
            size: p(20., 20.),
            lines: Vec::new(),
        };
        assert_eq!(g.snap(p(0., 0.), (24, 1), 2.), (25, 0));
        assert_eq!(g.lines.len(), 3);
        assert_eq!(g.snap(p(0., 0.), (20, 5), 2.), (20, 5));
        assert!(g.lines.is_empty());
    }
}
