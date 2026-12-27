//! Project-only overlays. Keep rendered tiles separate from export and hit testing.
use super::*;
use gpui::component::Sizable;
use sirene_core::diagram::{self, Diagram, Kind};
use sirene_core::flowchart::analysis::{self, Change, Diff, Direction};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trace {
    Up,
    Down,
    Path,
}

use sirene_core::scene::{Color, Owner, Primitive};

#[derive(Default)]
pub(super) struct Inspection {
    pub(super) baseline: Option<usize>,
    direction: Option<Trace>,
    diff: Option<Diff>,
    left: Option<String>,
    right: Option<(usize, String)>,
    pub(super) aligned: Option<Board>,
    cache: Option<Overlay>,
}

struct Overlay {
    source: std::rc::Weak<Vec<crate::board::Tile>>,
    selection: Vec<Item>,
    direction: Option<Trace>,
    board: Board,
}

fn color(change: Change) -> Color {
    Color::rgb(match change {
        Change::Added => 0x10ad78,
        Change::Removed => 0xe35058,
        Change::Modified => 0xe4931b,
        Change::Ambiguous => 0xa46be5,
    })
}

fn tint(scene: &mut Scene, mark: impl Fn(Owner) -> Option<Color>) {
    for element in &mut scene.elements {
        let Some(c) = mark(element.owner) else {
            continue;
        };
        if let Primitive::Path { fill, stroke, .. } = &mut element.primitive {
            if let Some(line) = stroke {
                line.color = c;
                line.width = line.width.max(2.6);
            }
            if let Some(f) = fill {
                *f = if matches!(element.owner, Owner::Edge(_)) {
                    c
                } else {
                    c.with_alpha(45).over(*f)
                };
            }
        }
    }
}

impl Viewer {
    pub(super) fn can_inspect(&self) -> bool {
        self.doc.project.is_some()
            && self.doc.card().is_none()
            && self.doc.other.is_none()
            && Kind::of_lang(&self.doc.source, self.doc.lang()) == Kind::Flowchart
    }

    pub(crate) fn update_diff(&mut self) {
        self.inspection.aligned = None;
        self.inspection.cache = None;
        self.inspection.diff = self.comparison();
    }

    fn comparison(&self) -> Option<Diff> {
        let p = self.doc.project.as_ref()?;
        let base = self.inspection.baseline?;
        if base == p.active
            || !self.can_inspect()
            || self
                .doc
                .problems
                .iter()
                .any(|p| p.severity == Severity::Error)
        {
            return None;
        }
        let g = p.graphs.get(base)?;
        let lowered = diagram::lower_as(&g.source, Some(g.lang()));
        if lowered.kind != Kind::Flowchart || lowered.has_errors() {
            return None;
        }
        let Diagram::Graph(chart) = lowered.diagram else {
            return None;
        };
        if let Some(left) = &self.inspection.left {
            let (index, right) = self.inspection.right.as_ref()?;
            if *index != p.active {
                return None;
            }
            analysis::compare_groups(&chart, left, &self.doc.chart, right)
        } else {
            Some(analysis::compare(&chart, &self.doc.chart))
        }
    }

    // Panning and zooming should not clone scene paths or walk the graph again.
    pub(crate) fn display_board(&mut self) -> Board {
        if let Some(b) = &self.inspection.aligned {
            return b.clone();
        }
        if !self.tools.linked
            && self.inspection.diff.is_none()
            && self.inspection.direction.is_none()
        {
            self.inspection.cache = None;
            return self.board.clone();
        }
        let source = Rc::downgrade(&self.board.tiles);
        if let Some(cache) = &self.inspection.cache
            && cache.source.ptr_eq(&source)
            && cache.board.active == self.board.active
            && cache.board.style == self.board.style
            && cache.direction == self.inspection.direction
            && cache.selection == self.selection
        {
            return cache.board.clone();
        }
        let board = self.inspected_board();
        self.inspection.cache = Some(Overlay {
            source,
            selection: self.selection.clone(),
            direction: self.inspection.direction,
            board: board.clone(),
        });
        board
    }

    pub(super) fn diff_node_color(&self, i: usize) -> Option<gpui::Hsla> {
        self.inspection
            .diff
            .as_ref()?
            .after
            .get(&Owner::Node(i))
            .map(|&c| paint::color(color(c)))
    }

    pub(crate) fn inspected_board(&self) -> Board {
        let mut board = self.board.clone();
        if self.tools.linked
            && board.enabled()
            && self.doc.takes_shapes()
            && !self.selection.is_empty()
        {
            let owners = self.owners(&self.selection);
            for (i, (code, lang)) in self.doc.canvas_blocks().into_iter().enumerate() {
                if i == board.active
                    || self
                        .doc
                        .project
                        .as_ref()
                        .is_some_and(|p| p.graphs[i].card())
                {
                    continue;
                }
                let lowered = diagram::lower_as(code, Some(lang));
                if lowered.kind == Kind::Flowchart
                    && let Diagram::Graph(chart) = lowered.diagram
                    && let Some(tile) = Rc::make_mut(&mut board.tiles).get_mut(i)
                {
                    let matches: std::collections::HashSet<_> =
                        analysis::compare(&self.doc.chart, &chart)
                            .pairs
                            .into_iter()
                            .filter_map(|(a, b)| owners.contains(&a).then_some(b))
                            .collect();
                    tint(Rc::make_mut(&mut tile.scene), |o| {
                        matches.contains(&o).then_some(Color::rgb(0x159def))
                    });
                }
            }
        }
        if !board.enabled() || !self.can_inspect() {
            return board;
        }
        if let (Some(base), Some(diff)) = (self.inspection.baseline, &self.inspection.diff) {
            for (index, marks) in [(base, &diff.before), (board.active, &diff.after)] {
                if !marks.is_empty()
                    && let Some(tile) = Rc::make_mut(&mut board.tiles).get_mut(index)
                {
                    tint(Rc::make_mut(&mut tile.scene), |o| {
                        marks.get(&o).copied().map(color)
                    });
                }
            }
        } else if let Some(direction) = self.inspection.direction {
            let seeds: Vec<_> = self
                .selection
                .iter()
                .filter_map(|item| match item {
                    Item::Node(id) => Some(id.clone()),
                    _ => None,
                })
                .collect();
            if !seeds.is_empty() {
                let path = match direction {
                    Trace::Up => analysis::trace(&self.doc.chart, &seeds, Direction::Upstream),
                    Trace::Down => analysis::trace(&self.doc.chart, &seeds, Direction::Downstream),
                    Trace::Path if seeds.len() == 2 => {
                        analysis::between(&self.doc.chart, &seeds[0], &seeds[1])
                    }
                    Trace::Path => return board,
                };
                let tile = &mut Rc::make_mut(&mut board.tiles)[board.active];
                let scene = Rc::make_mut(&mut tile.scene);
                for e in &mut scene.elements {
                    if path.contains(&e.owner)
                        || matches!(e.owner, Owner::Diagram | Owner::Cluster(_))
                    {
                        continue;
                    }
                    let fade = |c: &mut Color| *c = c.with_alpha(c.a / 5);
                    match &mut e.primitive {
                        Primitive::Text { color, .. } => fade(color),
                        Primitive::Path { fill, stroke, .. } => {
                            if let Some(c) = fill {
                                fade(c)
                            }
                            if let Some(s) = stroke {
                                fade(&mut s.color)
                            }
                        }
                        _ => {}
                    }
                }
                tint(scene, |o| path.contains(&o).then_some(Color::rgb(0x159def)));
            }
        }
        board
    }

    pub(super) fn inspection_tools(&self, cx: &Context<Self>) -> gpui::Div {
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .px_2()
            .py_1()
            .text_size(px(11.));
        let Some(p) = &self.doc.project else {
            return panel;
        };
        let tools = div().flex().items_center().gap_1();
        if let Some(i) = self.inspection.baseline
            && let Some(base) = p.graphs.get(i)
        {
            panel = panel.child(
                tools
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(format!("Diff · {}", base.name)),
                    )
                    .child(Button::new("clear-diff").xsmall().label("Clear").on_click(
                        cx.listener(|v, _, _, cx| {
                            v.inspection = Default::default();
                            cx.notify();
                        }),
                    )),
            );
            if let Some(left) = &self.inspection.left {
                panel = panel.child(div().truncate().child(format!(
                        "Group · {} → {}",
                        left,
                        self.inspection
                            .right
                            .as_ref()
                            .filter(|(index, _)| *index == p.active)
                            .map_or("…", |(_, id)| id)
                    )));
            }
            if let Some(diff) = &self.inspection.diff {
                let mut stats = div().flex().gap_2();
                for (kind, label) in [
                    (Change::Added, "+"),
                    (Change::Removed, "−"),
                    (Change::Modified, "~"),
                    (Change::Ambiguous, "?"),
                ] {
                    let marks = if kind == Change::Removed {
                        &diff.before
                    } else {
                        &diff.after
                    };
                    let mut n = marks.values().filter(|&&c| c == kind).count();
                    if kind == Change::Ambiguous {
                        n += diff.before.values().filter(|&&c| c == kind).count();
                    }
                    stats = stats.child(
                        div()
                            .text_color(paint::color(color(kind)))
                            .child(format!("{label} {n}")),
                    );
                }
                panel = panel.child(stats).child(
                    div().debug_selector(|| "align-diff".into()).child(
                        Button::new("align-diff")
                            .xsmall()
                            .label(if self.inspection.aligned.is_some() {
                                "Back to canvas"
                            } else {
                                "Align modules"
                            })
                            .on_click(cx.listener(|v, _, w, cx| v.align_modules(w, cx))),
                    ),
                );
            } else {
                panel = panel.child(if self.inspection.left.is_some() {
                    "Right-click another group to compare"
                } else if i == p.active {
                    "Select another flowchart"
                } else {
                    "Needs two valid flowcharts"
                });
            }
        } else if self.can_inspect() {
            let mut row = tools;
            for (id, label, dir) in [
                ("trace-up", "Up", Trace::Up),
                ("trace-down", "Down", Trace::Down),
                ("trace-path", "Path", Trace::Path),
            ] {
                let on = self.inspection.direction == Some(dir);
                row = row.child(
                    div().debug_selector(move || id.into()).child(
                        Button::new(id)
                            .xsmall()
                            .when(on, |b| b.primary())
                            .label(label)
                            .tooltip(if dir == Trace::Path {
                                "Select source then Shift-click target"
                            } else if dir == Trace::Up {
                                "Trace upstream from selection"
                            } else {
                                "Trace downstream from selection"
                            })
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.inspection.direction = (!on).then_some(dir);
                                cx.notify();
                            })),
                    ),
                );
            }
            panel = panel.child(
                row.child(
                    div().debug_selector(|| "pin-diff".into()).child(
                        Button::new("pin-diff")
                            .xsmall()
                            .label("Diff")
                            .tooltip("Use this flowchart as baseline")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.pin_baseline(cx);
                            })),
                    ),
                ),
            );
            if self.inspection.direction == Some(Trace::Path) {
                let seeds = self.selected_nodes();
                panel = panel.child(if let [start, end] = seeds.as_slice() {
                    if analysis::between(&self.doc.chart, start, end).is_empty() {
                        "No directed path".to_owned()
                    } else {
                        format!("{start} → {end}")
                    }
                } else {
                    "Select start, then Shift-click end".to_owned()
                });
            } else if self.inspection.direction.is_some()
                && !self.selection.iter().any(|i| matches!(i, Item::Node(_)))
            {
                panel = panel.child("Select a node to trace");
            }
        }
        panel
    }
}

impl Viewer {
    pub(super) fn trace_node(&mut self, upstream: bool) {
        self.inspection = Inspection {
            direction: Some(if upstream { Trace::Up } else { Trace::Down }),
            ..Default::default()
        };
    }

    pub(super) fn pin_baseline(&mut self, cx: &mut Context<Self>) {
        self.inspection = Inspection {
            baseline: self.doc.project.as_ref().map(|p| p.active),
            ..Default::default()
        };
        cx.notify();
    }

    pub(super) fn compare_with_baseline(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.inspection.left = None;
        self.inspection.right = None;
        self.update_diff();
        self.fit_window(&FitWindow, w, cx);
    }

    pub(super) fn compare_group(
        &mut self,
        _: &crate::menu::CompareGroup,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.menu_subgraph.clone() else {
            return;
        };
        let Some(p) = &self.doc.project else { return };
        if self.inspection.left.is_some() && self.inspection.baseline != Some(p.active) {
            self.inspection.right = Some((p.active, id));
        } else {
            self.inspection = Inspection {
                baseline: Some(p.active),
                left: Some(id),
                ..Default::default()
            };
        }
        self.update_diff();
        cx.notify();
    }

    pub(super) fn menu_fold(
        &mut self,
        _: &crate::menu::FoldGroup,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.menu_subgraph.clone() {
            self.toggle_fold(&id, true, w, cx);
        }
    }

    pub(super) fn copy_fragment(
        &mut self,
        _: &crate::menu::CopyFragment,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_nodes(true, cx);
    }

    pub(super) fn copy_nodes(&mut self, from_menu: bool, cx: &mut Context<Self>) {
        if !self.doc.takes_shapes() {
            return;
        }
        let mut ids = self.selected_nodes();
        let group = if from_menu {
            self.menu_subgraph.as_ref()
        } else {
            None
        };
        if ids.is_empty()
            && let Some(id) = group.or(self.selected_subgraph.as_ref())
        {
            ids.push(id.clone());
        }
        if ids.is_empty() {
            return;
        }
        let part = analysis::fragment(&self.doc.chart, &ids);
        let header = "flowchart TD\n";
        let Some(edit) = sirene_core::flowchart::edit::paste_fragment(header, &part) else {
            self.notice = Some("Cannot copy this selection as Mermaid".into());
            cx.notify();
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(edit.apply(header)));
        self.notice = Some(format!(
            "Copied {} nodes and {} links",
            part.nodes.len(),
            part.edges.len()
        ));
        cx.notify();
    }

    pub(super) fn paste_fragment(
        &mut self,
        _: &crate::menu::PasteFragment,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.doc.takes_shapes() {
            return;
        }
        let Some(part) = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .and_then(|text| clipboard_flowchart(&text))
        else {
            self.notice = Some("Copy flowchart nodes or Mermaid flowchart text first".into());
            cx.notify();
            return;
        };
        let Some(edit) = sirene_core::flowchart::edit::paste_fragment(&self.doc.source, &part)
        else {
            self.notice = Some("Cannot paste this module into the current flowchart".into());
            cx.notify();
            return;
        };
        let n = self.doc.chart.nodes.len();
        self.apply(edit, w, cx);
        let added = self
            .doc
            .chart
            .nodes
            .iter()
            .skip(n)
            .map(|n| Item::Node(n.id.clone()))
            .collect();
        self.select(added, cx);
        if let Some(first) = self.selection.first().cloned() {
            self.reveal(&first, w, cx);
        }
        self.notice = Some(format!(
            "Pasted {} nodes and {} links",
            part.nodes.len(),
            part.edges.len()
        ));
        w.focus(&self.drawing_focus, cx);
    }
}

impl Viewer {
    pub(crate) fn dismiss_alignment(&mut self, cx: &mut Context<Self>) -> bool {
        if self.inspection.aligned.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Stretch gaps before matching rows on copies, keeping the original diagram editable.
    fn align_modules(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.dismiss_alignment(cx) {
            return;
        }
        let (Some(p), Some(base), Some(diff)) = (
            &self.doc.project,
            self.inspection.baseline,
            &self.inspection.diff,
        ) else {
            return;
        };
        let g = &p.graphs[base];
        let lowered = diagram::lower_as(&g.source, Some(g.lang()));
        let Diagram::Graph(mut left) = lowered.diagram else {
            return;
        };
        crate::project::apply_folds(&g.folds, &mut left);
        let mut charts = [left, self.doc.chart.clone()];
        let mut tiles = vec![
            self.board.tiles[base].clone(),
            self.board.tiles[p.active].clone(),
        ];
        let horizontal = charts.iter().all(|c| {
            matches!(
                c.direction,
                sirene_core::flowchart::Direction::LeftRight
                    | sirene_core::flowchart::Direction::RightLeft
            )
        });
        let axis = |scene: &Scene, o| {
            scene.bounds(o).map(|(a, b)| {
                if horizontal {
                    (a.x + b.x) * 0.5
                } else {
                    (a.y + b.y) * 0.5
                }
            })
        };
        let mut pairs: Vec<_> = diff
            .pairs
            .iter()
            .filter_map(|&(a, b)| {
                if !matches!(a, Owner::Node(_)) {
                    return None;
                }
                Some([axis(&tiles[0].scene, a)?, axis(&tiles[1].scene, b)?])
            })
            .collect();
        pairs.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        let mut prev = [f32::NEG_INFINITY; 2];
        let mut shifts = [0f32; 2];
        let mut anchors = vec![];
        for pair in pairs {
            if pair[0] <= prev[0] + 1. || pair[1] <= prev[1] + 1. {
                continue;
            }
            let target = (pair[0] + shifts[0]).max(pair[1] + shifts[1]);
            shifts = [target - pair[0], target - pair[1]];
            anchors.push((pair, shifts));
            prev = pair;
        }
        let metrics = Metrics {
            window: w,
            font: self.drawing_font(w),
        };
        for k in 0..2 {
            let chart = &mut charts[k];
            for (i, n) in chart.nodes.iter().enumerate() {
                let Some(pos) = axis(&tiles[k].scene, Owner::Node(i)) else {
                    continue;
                };
                let Some((_, shift)) = anchors.iter().rev().find(|(pair, _)| pos >= pair[k] - 0.5)
                else {
                    continue;
                };
                let d = shift[k].round() as i32;
                if d == 0 {
                    continue;
                }
                let offset = chart.subgraph_offsets.entry(n.id.clone()).or_default();
                if horizontal {
                    offset.0 += d
                } else {
                    offset.1 += d
                }
            }
            let config = if k == 0 {
                &lowered.theme
            } else {
                &self.doc.theme
            };
            let Ok(mut scene) =
                sirene_core::scene::flowchart(chart, &metrics, &config.apply(&self.theme()))
            else {
                return;
            };
            let marks = if k == 0 { &diff.before } else { &diff.after };
            tint(&mut scene, |o| marks.get(&o).copied().map(color));
            tiles[k].scene = Rc::new(scene);
        }
        tiles[0].origin = Default::default();
        tiles[1].origin = if horizontal {
            sirene_core::scene::Pt::new(0., tiles[0].scene.height + 70.)
        } else {
            sirene_core::scene::Pt::new(tiles[0].width() + 40., 0.)
        };
        self.inspection.aligned = Some(Board {
            tiles: Rc::new(tiles),
            active: 1,
            ..Default::default()
        });
        cx.notify();
    }
}

/// Only interpret explicit flowcharts or recognizable node/edge snippets.
/// Plain prose must not silently become a new node.
fn clipboard_flowchart(text: &str) -> Option<sirene_core::flowchart::Flowchart> {
    let text = text.trim();
    let text = if let Some(fenced) = text.strip_prefix("```mermaid") {
        fenced.strip_suffix("```")?.trim()
    } else {
        text
    };
    let src;
    let text = if matches!(text.split_whitespace().next(), Some("flowchart" | "graph")) {
        text
    } else {
        if !text.contains(['[', '(', '{'])
            && !text.contains("--")
            && !text.contains("-.")
            && !text.contains("==")
        {
            return None;
        }
        src = format!("flowchart TD\n{text}\n");
        &src
    };
    let parsed = sirene_core::flowchart::parse(text).lower();
    if parsed
        .diagnostics
        .iter()
        .any(|d| d.severity == sirene_core::Severity::Error)
        || parsed.flowchart.nodes.is_empty()
    {
        return None;
    }
    Some(parsed.flowchart)
}
