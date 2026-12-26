//! Canvas-only view state. Project annotations and cameras live outside the source buffer.
use super::*;
use crate::project::{Extras, View};
use sirene_core::scene::{Color, Element, Owner, Primitive, Pt, TextMetrics};
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
pub(super) struct Tools {
    open: bool,
    pub(super) linked: bool,
    pub(super) semantic: bool,
    pub(super) simplified: bool,
    pub(super) stack: Vec<(String, View)>,
    pub(super) whole: Option<Rc<Scene>>,
    pub(super) temporary: BTreeMap<usize, Extras>,
    pub(super) note: Option<(Entity<InputState>, Subscription)>,
}

impl Viewer {
    fn block_index(&self) -> usize {
        self.doc.block_info().map_or(0, |(n, _, _)| n - 1)
    }
    fn extras(&self) -> Option<&Extras> {
        match &self.doc.project {
            Some(p) => Some(&p.graphs[p.active].extras),
            None => self.tools.temporary.get(&self.block_index()),
        }
    }
    fn extras_mut(&mut self) -> &mut Extras {
        let index = self.block_index();
        match &mut self.doc.project {
            Some(p) => &mut p.graphs[p.active].extras,
            None => self.tools.temporary.entry(index).or_default(),
        }
    }
    pub(super) fn current_view(&self) -> View {
        View {
            zoom: self.zoom,
            pan: [self.pan.x.into(), self.pan.y.into()],
        }
    }
    fn restore_view(&mut self, v: View) {
        self.zoom = v.zoom;
        self.pan = Point::new(px(v.pan[0]), px(v.pan[1]));
        self.fit_pending = false;
    }
    pub(crate) fn focused_group(&self) -> bool {
        !self.tools.stack.is_empty()
    }
    pub(crate) fn simple_view(&self) -> bool {
        self.tools.simplified
    }
    pub(super) fn sync_detail(&mut self) {
        let simplified = self.tools.semantic && self.zoom < 0.5 && !self.focused_group();
        if simplified != self.tools.simplified {
            if simplified {
                self.selection.clear();
                self.selected_subgraph = None;
            }
            self.tools.simplified = simplified;
            self.board.restyle = true;
            self.invalidate_drawing();
        }
    }
    pub(super) fn focus_group(&mut self, id: String, w: &Window, cx: &mut Context<Self>) {
        if self.tools.stack.iter().any(|(key, _)| key == &id) {
            return;
        }
        let camera = self.current_view();
        self.tools.stack.push((id, camera));
        self.tools.open = false;
        self.select(Vec::new(), cx);
        self.invalidate_drawing();
        self.sync_detail();
        self.fit_focus(w, cx);
    }
    pub(super) fn fit_focus(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some((id, _)) = self.tools.stack.last() else {
            return;
        };
        let Some(i) = self.doc.chart.subgraphs.iter().position(|s| s.id == *id) else {
            return;
        };
        let Some((a, b)) = self.scene(w).bounds(Owner::Cluster(i)) else {
            return;
        };
        let frame = self.frame();
        let z = ((f32::from(frame.size.width) - 36.) / (b.x - a.x).max(1.))
            .min((f32::from(frame.size.height) - 72.) / (b.y - a.y).max(1.))
            .min(2.);
        self.set_zoom(z, cx);
        self.pan = self.pan_to(
            Pt::new((a.x + b.x) / 2., (a.y + b.y) / 2.),
            self.zoom,
            frame,
            w,
        );
    }
    pub(super) fn clear_focus(&mut self) {
        if let Some((_, v)) = self.tools.stack.first().cloned() {
            self.restore_view(v);
            self.tools.stack.clear();
            self.board.restyle = true;
            self.invalidate_drawing();
        }
    }
    pub(crate) fn pop_focus(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((_, v)) = self.tools.stack.pop() else {
            return false;
        };
        self.restore_view(v);
        self.invalidate_drawing();
        self.select(Vec::new(), cx);
        cx.notify();
        true
    }

    // Preserve owner indices so source edits and hit testing still use the original chart.
    fn isolate(&self, scene: &mut Scene, ids: &[String]) {
        let chart = &self.doc.chart;
        let mut keep = HashSet::new();
        let mut stack: Vec<_> = ids.iter().map(String::as_str).collect();
        while let Some(key) = stack.pop() {
            if keep.insert(key)
                && let Some(g) = chart.subgraph(key)
            {
                stack.extend(g.members.iter().map(String::as_str));
            }
        }
        scene.elements.retain(|e| match e.owner {
            Owner::Node(i) => chart
                .nodes
                .get(i)
                .is_some_and(|n| keep.contains(n.id.as_str())),
            Owner::Cluster(i) => chart
                .subgraphs
                .get(i)
                .is_some_and(|n| keep.contains(n.id.as_str())),
            Owner::Edge(i) => chart
                .edges
                .get(i)
                .is_some_and(|e| keep.contains(e.from.as_str()) && keep.contains(e.to.as_str())),
            _ => false,
        });
    }
    pub(super) fn filter_focus(&self, scene: &mut Scene) {
        if let Some((id, _)) = self.tools.stack.last() {
            self.isolate(scene, std::slice::from_ref(id));
        }
    }
    pub(crate) fn selection_scene(&mut self, w: &Window) -> Option<Scene> {
        if !self.tiles_selected.is_empty() {
            return self.tile_selection_scene(w);
        }
        if !self.doc.takes_shapes() {
            return None;
        }
        let mut ids = self.selected_nodes();
        if let Some(id) = &self.selected_subgraph {
            ids.push(id.clone());
        }
        if ids.is_empty()
            && let Some((id, _)) = self.tools.stack.last()
        {
            ids.push(id.clone());
        }
        if ids.is_empty() {
            return None;
        }
        let metrics = Metrics {
            window: w,
            font: self.drawing_font(w),
        };
        let theme = self.export_theme();
        let mut part = if theme.background == self.theme().background {
            (*self.scene(w)).clone()
        } else {
            self.doc.scene(&metrics, &theme).ok()?
        };
        if self.config.export_background == settings::ExportBackground::Transparent {
            part.background = part.background.with_alpha(0);
        }
        self.isolate(&mut part, &ids);
        if let Some(notes) = self.note_overlay(&part) {
            part.elements.extend(notes.elements);
        }
        let mut lo = Pt::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Pt::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for e in &part.elements {
            let (a, b) = match &e.primitive {
                Primitive::Text {
                    text,
                    center,
                    size,
                    style,
                    ..
                } => {
                    let r = metrics.styled_width(text, *size, *style) / 2.;
                    (
                        Pt::new(center.x - r, center.y - size),
                        Pt::new(center.x + r, center.y + size),
                    )
                }
                p => paint::extent(p)?,
            };
            lo.x = lo.x.min(a.x);
            lo.y = lo.y.min(a.y);
            hi.x = hi.x.max(b.x);
            hi.y = hi.y.max(b.y);
        }
        if !lo.x.is_finite() {
            return None;
        }
        let mut result = Scene::new(
            hi.x - lo.x + 32.,
            hi.y - lo.y + 32.,
            part.background,
            vec![],
        );
        result.append_at(&part, Pt::new(16. - lo.x, 16. - lo.y));
        Some(result)
    }

    pub(crate) fn notes_for(
        &self,
        index: usize,
        chart: &sirene_core::flowchart::Flowchart,
        scene: &Scene,
    ) -> Option<Scene> {
        let extras = match &self.doc.project {
            Some(p) => &p.graphs.get(index)?.extras,
            None => self.tools.temporary.get(&index)?,
        };
        if extras.notes.is_empty() {
            return None;
        }
        let mut overlay = Scene::new(scene.width, scene.height, scene.background, Vec::new());
        for (key, text) in &extras.notes {
            let Some(i) = chart.nodes.iter().position(|n| n.id == *key) else {
                continue;
            };
            let owner = Owner::Node(i);
            let Some((a, b)) = scene.bounds(owner) else {
                continue;
            };
            overlay.elements.push(Element::new(
                owner,
                Primitive::text(
                    format!("✎ {text}"),
                    Pt::new((a.x + b.x) / 2., b.y + 11.),
                    13.,
                    if self.dark {
                        Color::rgb(0xffce73)
                    } else {
                        Color::rgb(0x984400)
                    },
                ),
            ));
        }
        Some(overlay)
    }
    pub(super) fn note_overlay(&self, scene: &Scene) -> Option<Scene> {
        self.notes_for(self.block_index(), &self.doc.chart, scene)
    }
    fn edit_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.selected_nodes().first().cloned() else {
            return;
        };
        let value = self
            .extras()
            .and_then(|e| e.notes.get(&key))
            .cloned()
            .unwrap_or_default();
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("Note · Enter to save")
                .default_value(value)
        });
        let sub = cx.subscribe_in(&field, w, move |v, input, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let text: String = input.read(cx).value().trim().chars().take(120).collect();
                let notes = &mut v.extras_mut().notes;
                if text.is_empty() {
                    notes.remove(&key);
                } else {
                    notes.insert(key.clone(), text);
                }
                v.board.dirty = true;
                w.set_window_title(&v.doc.title());
                v.tools.note = None;
                w.focus(&v.drawing_focus, cx);
                cx.notify();
            } else if matches!(event, InputEvent::Blur) {
                v.tools.note = None;
                cx.notify();
            }
        });
        self.tools.note = Some((field.clone(), sub));
        self.tools.open = false;
        cx.defer_in(w, move |_, w, cx| field.update(cx, |s, cx| s.focus(w, cx)));
        cx.notify();
    }
}

fn tool(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    enabled: bool,
    cx: &Context<Viewer>,
    run: impl Fn(&mut Viewer, &mut Window, &mut Context<Viewer>) + 'static,
) -> gpui::Div {
    div().debug_selector(move || id.to_owned()).child(
        Button::new(id)
            .ghost()
            .compact()
            .label(label)
            .disabled(!enabled)
            .on_click(cx.listener(move |v, _, w, cx| run(v, w, cx))),
    )
}

impl Viewer {
    pub(super) fn canvas_tools(&self, cx: &Context<Self>) -> gpui::Div {
        let count = self.selected_nodes().len();
        let edit = self.doc.takes_shapes() && self.doc.read_only().is_none();
        let export = !self.tiles_selected.is_empty()
            || self.doc.takes_shapes()
                && (count > 0 || self.selected_subgraph.is_some() || self.focused_group());
        let panel = div()
            .absolute()
            .bottom(px(10.))
            .left(px(10.))
            .flex()
            .flex_col()
            .rounded_md()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if let Some((input, _)) = &self.tools.note {
            return panel
                .w(px(240.))
                .on_action(cx.listener(|v, _: &Escape, w, cx| {
                    v.tools.note = None;
                    w.focus(&v.drawing_focus, cx);
                    cx.notify();
                }))
                .child(Input::new(input));
        }
        let row = || div().flex().flex_row().items_center().gap_1();
        let mut footer = row().child(tool(
            "canvas-tools",
            if self.tools.open { "Close" } else { "Canvas" },
            true,
            cx,
            |v, _, cx| {
                v.tools.open = !v.tools.open;
                cx.notify();
            },
        ));
        if !self.tiles_selected.is_empty() {
            footer = footer.child(tool(
                "clear-tile-selection",
                format!("{} selected ×", self.tiles_selected.len()),
                true,
                cx,
                |v, w, cx| {
                    v.select(Vec::new(), cx);
                    w.focus(&v.drawing_focus, cx);
                },
            ));
            if !self.tools.open {
                footer = footer
                    .child(tool("selection-svg", "SVG", true, cx, |v, w, cx| {
                        v.export_selection(crate::export::Format::Svg, w, cx)
                    }))
                    .child(tool("selection-png", "PNG", true, cx, |v, w, cx| {
                        v.export_selection(crate::export::Format::Png, w, cx)
                    }));
            }
        }
        if self.focused_group() {
            footer = footer.child(tool("focus-home", "All", true, cx, |v, _, cx| {
                v.clear_focus();
                v.select(Vec::new(), cx);
                cx.notify();
            }));
            for (i, (id, _)) in self.tools.stack.iter().enumerate() {
                footer = footer.child(
                    Button::new(("crumb", i))
                        .ghost()
                        .compact()
                        .label(format!("› {id}"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            while v.tools.stack.len() > i + 1 {
                                v.pop_focus(cx);
                            }
                        })),
                );
            }
        }
        if !self.tools.open {
            return panel.child(footer);
        }
        let mut panel = panel
            .p_1()
            .gap_1()
            .child(
                row()
                    .child(tool(
                        "semantic",
                        "Auto fold".to_owned() + if self.tools.semantic { " ✓" } else { "" },
                        true,
                        cx,
                        |v, _, cx| {
                            v.tools.semantic = !v.tools.semantic;
                            cx.notify();
                        },
                    ))
                    .child(tool(
                        "linked",
                        if self.tools.linked {
                            "Link nodes ✓"
                        } else {
                            "Link nodes"
                        },
                        self.board.tiles.len() > 1,
                        cx,
                        |v, _, cx| {
                            v.tools.linked = !v.tools.linked;
                            v.board.dirty = true;
                            cx.notify();
                        },
                    )),
            )
            .child(
                row()
                    .child(tool(
                        "align-x",
                        "Align X",
                        edit && count >= 2,
                        cx,
                        |v, w, cx| v.align_nodes(false, false, w, cx),
                    ))
                    .child(tool(
                        "align-y",
                        "Align Y",
                        edit && count >= 2,
                        cx,
                        |v, w, cx| v.align_nodes(true, false, w, cx),
                    )),
            )
            .child(
                row()
                    .child(tool(
                        "spread-x",
                        "Space X",
                        edit && count >= 3,
                        cx,
                        |v, w, cx| v.align_nodes(false, true, w, cx),
                    ))
                    .child(tool(
                        "spread-y",
                        "Space Y",
                        edit && count >= 3,
                        cx,
                        |v, w, cx| v.align_nodes(true, true, w, cx),
                    )),
            )
            .child(
                row()
                    .child(tool(
                        "note",
                        "Note",
                        self.doc.takes_shapes() && count == 1,
                        cx,
                        Self::edit_note,
                    ))
                    .child(tool("part-svg", "SVG", export, cx, |v, w, cx| {
                        v.export_selection(crate::export::Format::Svg, w, cx)
                    }))
                    .child(tool("part-png", "PNG", export, cx, |v, w, cx| {
                        v.export_selection(crate::export::Format::Png, w, cx)
                    })),
            );
        for (i, (save, go)) in [("save-1", "go-1"), ("save-2", "go-2"), ("save-3", "go-3")]
            .into_iter()
            .enumerate()
        {
            let slot = self.extras().and_then(|e| e.slots[i]);
            panel = panel.child(
                row()
                    .child(tool(
                        save,
                        format!("Save view {}", i + 1),
                        true,
                        cx,
                        move |v, w, cx| {
                            let camera = v.current_view();
                            v.extras_mut().slots[i] = Some(camera);
                            w.set_window_title(&v.doc.title());
                            cx.notify();
                        },
                    ))
                    .child(tool(
                        go,
                        slot.map_or("Go".to_owned(), |s| format!("Go · {:.0}%", s.zoom * 100.)),
                        slot.is_some(),
                        cx,
                        move |v, _, cx| {
                            if let Some(view) = slot {
                                v.clear_focus();
                                v.restore_view(view);
                                v.tools.open = false;
                                cx.notify();
                            }
                        },
                    )),
            );
        }
        panel.child(footer)
    }
}
