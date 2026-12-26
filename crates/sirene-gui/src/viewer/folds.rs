//! Canvas fold controls use the same placement for painting and pointer input.
use super::*;
use gpui::{MouseDownEvent, point, size};
use sirene_core::scene::{Owner, Primitive, Pt, TextMetrics};
use std::collections::BTreeMap;

type Folds = BTreeMap<String, bool>;

#[derive(Default)]
pub(super) struct CanvasFolds {
    pub(super) temporary: BTreeMap<usize, Folds>,
    pub(super) controls: Rc<Vec<Control>>,
}

pub(super) struct Control {
    id: String,
    closed: bool,
    corner: Pt,
    titles: Vec<(Pt, f32, f32)>,
}

impl Control {
    fn bounds(&self, at: &Placement) -> Bounds<Pixels> {
        let side = px((18. * at.zoom).clamp(12., 19.));
        Bounds::new(at.map(self.corner) + point(-side, px(0.)), size(side, side))
    }

    pub(super) fn paint(
        &self,
        at: &Placement,
        clip: &Bounds<Pixels>,
        theme: &Theme,
        window: &mut Window,
    ) {
        let bounds = self.bounds(at);
        if !bounds.intersects(clip) {
            return;
        }
        let ink = paint::color(theme.accent);
        window.paint_quad(gpui::quad(
            bounds,
            3.,
            paint::color(theme.background),
            1.,
            ink,
            gpui::BorderStyle::Solid,
        ));
        let center = bounds.center();
        let radius = bounds.size.width * 0.25;
        let x = point(radius, px(0.));
        paint::line(center - x, center + x, ink, window);
        if self.closed {
            let y = point(px(0.), radius);
            paint::line(center - y, center + y, ink, window);
        }
    }
}

impl Viewer {
    pub(crate) fn folds_for(&self, index: usize) -> Option<&Folds> {
        match &self.doc.project {
            Some(p) => p.graphs.get(index).map(|g| &g.folds),
            None => self.folds.temporary.get(&index),
        }
    }

    pub(super) fn update_fold_controls(&mut self, scene: &Scene, metrics: &impl TextMetrics) {
        let mut controls = Vec::new();
        if !self.doc.chart.subgraphs.is_empty() && self.doc.takes_shapes() {
            let block = self.doc.block_info().map_or(0, |(n, _, _)| n - 1);
            let folds = self.folds_for(block);
            for (i, s) in self.doc.chart.subgraphs.iter().enumerate() {
                let owner = Owner::Cluster(i);
                let Some((lo, hi)) = scene.bounds(owner) else {
                    continue;
                };
                let titles = scene
                    .elements
                    .iter()
                    .filter_map(|e| {
                        if e.owner == owner
                            && let Primitive::Text {
                                center,
                                size,
                                text,
                                style,
                                ..
                            } = &e.primitive
                        {
                            Some((*center, metrics.styled_width(text, *size, *style), *size))
                        } else {
                            None
                        }
                    })
                    .collect();
                controls.push(Control {
                    id: s.id.clone(),
                    closed: self.tools.simplified
                        || folds
                            .and_then(|m| m.get(&s.id))
                            .copied()
                            .unwrap_or_else(|| s.is_collapsed()),
                    corner: Pt::new(hi.x, lo.y),
                    titles,
                });
            }
        }
        self.folds.controls = Rc::new(controls);
    }

    pub(crate) fn canvas_fold_click(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if e.modifiers.shift || self.doc.chart.subgraphs.is_empty() {
            return false;
        }
        let at = self.placement(window);
        let controls = self.folds.controls.clone();
        if let Some(control) = controls
            .iter()
            .rev()
            .find(|c| c.bounds(&at).contains(&e.position))
        {
            if e.click_count == 1 {
                self.toggle_fold(&control.id, true, window, cx);
            }
            return true;
        }
        if e.click_count == 2
            && let Some(id) = self.subgraph_at(e.position, window)
            && let Some(control) = controls.iter().find(|c| c.id == id)
            && (control.closed
                || control.titles.iter().any(|&(center, w, h)| {
                    let delta = at.map(center) - e.position;
                    delta.x.abs() <= px((w * 0.5 + 2.) * at.zoom)
                        && delta.y.abs() <= px(h * at.zoom * 0.6)
                }))
        {
            if control.closed {
                self.toggle_fold(&id, true, window, cx);
            } else if e.modifiers.platform || e.modifiers.control || self.doc.read_only().is_some()
            {
                self.focus_group(id, window, cx);
            } else if let Some(&(center, _, _)) = control.titles.first() {
                self.edit_group_title(id, center, window, cx);
            }
            return true;
        }
        false
    }

    pub(super) fn toggle_fold(
        &mut self,
        id: &str,
        anchor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tools.simplified {
            self.tools.semantic = false;
            self.sync_detail();
            cx.notify();
            return;
        }
        let Some(group) = self.doc.chart.subgraph(id) else {
            return;
        };
        let closed = group.is_collapsed();
        let previous = if anchor {
            self.fold_center(id, window)
        } else {
            None
        };
        let block = self.doc.block_info().map_or(0, |(n, _, _)| n - 1);
        let folds = match &mut self.doc.project {
            Some(p) => &mut p.graphs[p.active].folds,
            None => self.folds.temporary.entry(block).or_default(),
        };
        if folds.remove(id).is_none() {
            folds.insert(id.to_owned(), !closed);
        }
        if self.doc.project.is_some() {
            self.doc.reparse();
        }
        self.drag = None;
        self.select(Vec::new(), cx);
        self.invalidate_drawing();
        if let Some(old) = previous
            && let Some(new) = self.fold_center(id, window)
        {
            self.pan += old - new;
        }
        window.set_window_title(&self.doc.title());
        cx.notify();
    }

    pub(crate) fn fold_center(&mut self, id: &str, window: &Window) -> Option<Point<Pixels>> {
        let at = self.placement(window);
        self.folds
            .controls
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.bounds(&at).center())
    }
}
