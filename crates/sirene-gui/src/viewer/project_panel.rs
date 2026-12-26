//! Project navigation and actions on the selected diagram.
use super::*;
use crate::ToggleProject;
mod context;
mod creation;
pub(super) use creation::{Destination, creation_menu};
mod directories;
pub(super) use context::explorer_menu;
use context::outline_menu;
use gpui::component::{Icon, IconName as Glyph, Sizable};
use gpui::{FontWeight, Hsla, ScrollHandle};

#[derive(Default, Clone, Copy, PartialEq)]
enum Listing {
    #[default]
    Canvas,
    Files,
    Relations,
}
#[derive(Default)]
pub(super) struct Explorer {
    pub(super) collapsed: bool,
    listing: Listing,
    outline_closed: bool,
    closed_dirs: std::collections::BTreeSet<String>,
    directory_input: Option<(Entity<InputState>, Subscription)>,
    pub(super) scroll: ScrollHandle,
    pub(super) filter: Option<(Entity<InputState>, Subscription)>,
}

fn symbol(icon: Glyph, color: Hsla) -> Icon {
    Icon::new(icon).size(px(15.)).text_color(color)
}

fn chevron(closed: bool, color: Hsla) -> Icon {
    symbol(
        if closed {
            Glyph::ChevronRight
        } else {
            Glyph::ChevronDown
        },
        color,
    )
}

fn tool(
    id: &'static str,
    tip: &'static str,
    icon: impl Into<Icon>,
    disabled: bool,
    cx: &Context<Viewer>,
    run: impl Fn(&mut Viewer, &mut Window, &mut Context<Viewer>) + 'static,
) -> gpui::Div {
    div().debug_selector(move || id.to_owned()).child(
        Button::new(id)
            .ghost()
            .compact()
            .xsmall()
            .size(px(24.))
            .icon(icon.into())
            .accessibility_label(tip)
            .tooltip(tip)
            .disabled(disabled)
            .on_click(cx.listener(move |v, _, window, cx| run(v, window, cx))),
    )
}

fn caption(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(text.into())
}

const RENAME:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linejoin="round"><path d="M4 16L16 4Q18 2 20 4T20 8L8 20L3 21Z M14 6L18 10 M13 21H22"/></svg>"#;
const DELETE:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linejoin="round"><path d="M3 6H21 M9 6V3H15V6 M5 6L6 21H18L19 6 M10 10V17 M14 10V17"/></svg>"#;

impl Viewer {
    pub(super) fn toggle_project(
        &mut self,
        _: &ToggleProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.leave_canvas(window, cx) && self.show_project {
            return;
        }
        self.show_project = !self.show_project;
        if !self.show_project && self.name_field.take().is_some() {
            window.focus(&self.drawing_focus, cx);
        }
        cx.notify();
    }

    pub(super) fn remove_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.doc.project else {
            return;
        };
        if p.graphs.len() < 2 {
            return;
        }
        let index = p.active;
        let graph = p.graphs[index].clone();
        let path = self.doc.path.clone();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Delete “{}” from this project?", graph.name),
            Some(if p.folder() {
                "Removes this instance and its links. Files remain on disk."
            } else {
                "This removes the object and its links from this project."
            }),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let _ = this.update_in(cx, |v, window, cx| {
                // A file reload while the prompt is up may change the selected diagram.
                let Some(p) = &mut v.doc.project else {
                    return;
                };
                if v.doc.path != path
                    || p.graphs.len() < 2
                    || p.active != index
                    || p.graphs.get(index) != Some(&graph)
                {
                    return;
                }
                v.remove_tile(window, cx);
            });
        })
        .detach();
    }

    pub(crate) fn remove_tile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.doc.project else { return };
        if p.graphs.len() < 2 {
            self.refused(
                "delete",
                Some("Keep at least one object in the project"),
                cx,
            );
            return;
        }
        let change = crate::drawing::Change::Removed(
            p.active,
            Box::new(p.graphs[p.active].clone()),
            wires::Wiring::capture(p),
        );
        self.detach_tile(window, cx);
        self.history.push(change);
        self.future.clear();
    }

    pub(crate) fn detach_tile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let removed = p.graphs.remove(p.active);
        if let Some(id) = removed.id {
            for g in &mut p.graphs {
                g.links.retain(|l| l.target != id);
            }
        }
        p.active = p.active.min(p.graphs.len() - 1);
        self.refresh_tiles(window, cx);
    }

    pub(crate) fn refresh_tiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.doc.project else { return };
        self.doc.source = p.graphs[p.active].source.clone();
        self.doc.reparse();
        self.board.restyle = true;
        self.inspection = Default::default();
        // Undoing the removal returns to the same diagram and its prior edits.
        let history = std::mem::take(&mut self.history);
        let future = std::mem::take(&mut self.future);
        self.reset_block(window, cx);
        self.history = history;
        self.future = future;
        let scene = self.scene(window);
        self.sync_board(window, scene);
        self.focus_diagram(self.board.active, window, cx);
        window.focus(&self.drawing_focus, cx);
        window.set_window_title(&self.doc.title());
        cx.notify();
    }

    fn toggle_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.filter.take().is_none() {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder("Filter diagrams"));
            let sub = cx.subscribe_in(&field, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            self.explorer.collapsed = false;
            self.explorer.filter = Some((field.clone(), sub));
            cx.defer_in(window, move |_, w, cx| {
                field.update(cx, |s, cx| s.focus(w, cx))
            });
        } else {
            window.focus(&self.drawing_focus, cx);
        }
        cx.notify();
    }

    pub(super) fn project_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        let (bg, fg, rule, muted, hover) = (
            t.sidebar,
            t.sidebar_foreground,
            t.sidebar_border,
            t.muted_foreground,
            t.list_hover,
        );
        let mut panel = div()
            .id("project-panel")
            .debug_selector(|| "project-panel".into())
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(px(232.))
            .bg(bg)
            .text_color(fg)
            .border_r_1()
            .border_color(rule)
            .text_size(px(13.))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(37.))
                    .flex_none()
                    .pl_3()
                    .pr_1()
                    .border_b_1()
                    .border_color(rule)
                    .child(
                        caption("EXPLORER")
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted),
                    )
                    .child(tool(
                        "open-project",
                        "Open file…",
                        Glyph::FolderOpen,
                        false,
                        cx,
                        |_, w, cx| w.dispatch_action(Box::new(Open), cx),
                    ))
                    .when(self.doc.project.is_some(), |d| {
                        d.child(tool(
                            "filter-project",
                            "Filter diagrams",
                            Glyph::Search,
                            false,
                            cx,
                            Self::toggle_filter,
                        ))
                        .child(tool(
                            "arrange-diagrams",
                            "Arrange all diagrams",
                            Glyph::LayoutDashboard,
                            self.board.tiles.len() < 2,
                            cx,
                            Self::arrange_board,
                        ))
                        .child(tool(
                            "fit-diagrams",
                            "Fit all diagrams",
                            Glyph::Maximize,
                            false,
                            cx,
                            |v, w, cx| v.fit_window(&FitWindow, w, cx),
                        ))
                    })
                    .child(tool(
                        "hide-project",
                        "Hide sidebar",
                        Glyph::PanelLeftClose,
                        false,
                        cx,
                        |v, w, cx| v.toggle_project(&ToggleProject, w, cx),
                    )),
            );
        if let Some(p) = &self.doc.project {
            let query = self
                .explorer
                .filter
                .as_ref()
                .map(|(f, _)| f.read(cx).value().trim().to_lowercase())
                .unwrap_or_default();
            panel = panel.child(
                div()
                    .id("project-root")
                    .debug_selector(|| "project-root".into())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .h(px(32.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .child(chevron(self.explorer.collapsed, muted))
                    .child(symbol(
                        if self.explorer.collapsed {
                            Glyph::FolderClosed
                        } else {
                            Glyph::FolderOpen
                        },
                        if self.dark {
                            gpui::rgb(0xe5b96e).into()
                        } else {
                            gpui::rgb(0xab701d).into()
                        },
                    ))
                    .child(caption(self.doc.name()).font_weight(FontWeight::SEMIBOLD))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.explorer.collapsed = !v.explorer.collapsed;
                        cx.notify();
                    }))
                    .context_menu(explorer_menu(cx.entity().downgrade(), None)),
            );
            if !self.explorer.collapsed {
                let mut modes = div().flex().items_center().px_1();
                for (label, mode) in [
                    ("Canvas", Listing::Canvas),
                    ("Files", Listing::Files),
                    ("Links", Listing::Relations),
                ] {
                    modes = modes.child(
                        Button::new(label)
                            .ghost()
                            .compact()
                            .small()
                            .label(label)
                            .disabled(mode == self.explorer.listing)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.explorer.listing = mode;
                                cx.notify();
                            })),
                    );
                }
                panel = panel
                    .child(modes.child(tool(
                        "new-directory",
                        "New Directory…",
                        Glyph::Folder,
                        false,
                        cx,
                        Self::new_directory,
                    )))
                    .when_some(self.explorer.directory_input.as_ref(), |d, (input, _)| {
                        d.child(
                            div()
                                .px_2()
                                .py_1()
                                .on_action(cx.listener(|v, _: &Escape, w, cx| {
                                    v.explorer.directory_input = None;
                                    w.focus(&v.drawing_focus, cx);
                                    cx.notify();
                                }))
                                .child(Input::new(input).small()),
                        )
                    })
                    .child(self.diagram_tree(p, &query, cx));
            } else {
                panel = panel.child(
                    div()
                        .id("collapsed-project-space")
                        .flex_1()
                        .context_menu(explorer_menu(cx.entity().downgrade(), None)),
                );
            }
            if self.can_inspect() || self.inspection.baseline.is_some() {
                panel = panel.child(self.inspection_tools(cx));
            }
            if !self.doc.chart.nodes.is_empty() || !self.doc.chart.subgraphs.is_empty() {
                panel = panel.child(self.outline(cx));
            }
        } else {
            let recent = settings::state(cx)
                .recent
                .iter()
                .filter(|p| crate::project::is_project(p))
                .cloned()
                .collect::<Vec<_>>();
            panel = panel
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .child(symbol(Glyph::FileText, muted))
                        .child(caption(self.doc.name())),
                )
                .child(
                    div().px_2().pb_3().child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                Button::new("new-workspace")
                                    .small()
                                    .w_full()
                                    .icon(Glyph::Folder)
                                    .label("New Workspace…")
                                    .tooltip("New folder with separate diagrams, notes and assets")
                                    .on_click(|_, w, cx| {
                                        w.dispatch_action(Box::new(crate::NewWorkspace), cx)
                                    }),
                            )
                            .child(
                                Button::new("new-project")
                                    .small()
                                    .w_full()
                                    .icon(Glyph::Plus)
                                    .label("New Project…")
                                    .tooltip("New self-contained .sirene file")
                                    .on_click(|_, w, cx| {
                                        w.dispatch_action(Box::new(crate::NewProject), cx)
                                    }),
                            )
                            .child(
                                Button::new("save-project-as")
                                    .small()
                                    .w_full()
                                    .icon(Glyph::Plus)
                                    .label("Save Project As…")
                                    .on_click(cx.listener(|v, _, w, cx| {
                                        v.save_dialog(true, w, cx).detach()
                                    })),
                            ),
                    ),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(rule)
                        .px_3()
                        .py_2()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("RECENT PROJECTS"),
                )
                .when(recent.is_empty(), |d| {
                    d.child(div().px_3().text_color(muted).child("No recent projects"))
                })
                .child(div().id("recent-projects").overflow_y_scroll().children(
                    recent.into_iter().enumerate().map(|(i, path)| {
                        let name = path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        div()
                            .id(("recent-project", i))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .gap_2()
                            .px_3()
                            .h(px(28.))
                            .hover(move |d| d.bg(hover))
                            .child(symbol(Glyph::Folder, muted))
                            .child(caption(name))
                            .on_click(cx.listener(move |v, _, window, cx| {
                                v.show_paths(std::slice::from_ref(&path), window, cx)
                            }))
                    }),
                ));
        }
        panel
    }

    fn diagram_tree(
        &self,
        p: &crate::project::Project,
        query: &str,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let t = cx.theme();
        let (muted, hover, rule) = (t.muted_foreground, t.list_hover, t.sidebar_border);
        let blue: Hsla = gpui::rgb(if self.dark { 0x76b5ff } else { 0x236bc1 }).into();
        let highlight = blue.opacity(if self.dark { 0.21 } else { 0.13 });
        let listing = self.explorer.listing;
        let current = &p.graphs[p.active];
        let mut visible = p
            .graphs
            .iter()
            .enumerate()
            .filter(|(i, g)| {
                listing != Listing::Relations
                    || *i == p.active
                    || current.links.iter().any(|l| Some(l.target) == g.id)
                    || g.links.iter().any(|l| Some(l.target) == current.id)
            })
            .filter(|(_, g)| {
                query.is_empty()
                    || g.file
                        .as_ref()
                        .is_some_and(|s| s.to_lowercase().contains(query))
                    || (g.language == "markdown" && g.source.to_lowercase().contains(query))
                    || g.name.to_lowercase().contains(query)
                    || g.language.contains(query)
            })
            .collect::<Vec<_>>();
        if listing == Listing::Files {
            visible.sort_by_key(|(i, g)| (g.file.as_deref(), *i != p.active));
            visible.dedup_by(|a, b| a.1.file.is_some() && a.1.file == b.1.file);
        }
        let count = visible.len();
        let tree = listing != Listing::Relations && !p.directories.is_empty();
        let mut groups = std::collections::BTreeMap::new();
        groups.insert("", Vec::new());
        if tree {
            for dir in &p.directories {
                groups.insert(dir.as_str(), Vec::new());
            }
        }
        for (i, g) in visible {
            let dir = if tree { g.directory() } else { "" };
            groups.entry(dir).or_default().push((i, g));
        }
        // Compare components so a sibling such as "A-2" never separates "A" from "A/B".
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by(|(a, _), (b, _)| a.split('/').cmp(b.split('/')));
        let mut rows = Vec::new();
        for (dir, items) in groups {
            let depth = dir.split('/').filter(|s| !s.is_empty()).count();
            let indent = px(17. + depth.min(8) as f32 * 12.);
            if !dir.is_empty() && query.is_empty() {
                let (parent, name) = dir.rsplit_once('/').unwrap_or(("", dir));
                if self.explorer.hidden(parent) {
                    continue;
                }
                let closed = self.explorer.closed_dirs.contains(dir);
                let key = dir.to_owned();
                let selector = format!("directory-{dir}");
                rows.push(
                    div()
                        .id(gpui::SharedString::from(selector.clone()))
                        .debug_selector(move || selector.clone())
                        .flex()
                        .items_center()
                        .flex_none()
                        .h(px(28.))
                        .pl(indent - px(16.))
                        .gap_1()
                        .cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .child(chevron(closed, muted))
                        .child(symbol(
                            if closed {
                                Glyph::FolderClosed
                            } else {
                                Glyph::FolderOpen
                            },
                            muted,
                        ))
                        .child(caption(name.to_owned()))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if !v.explorer.closed_dirs.remove(&key) {
                                v.explorer.closed_dirs.insert(key.clone());
                            }
                            cx.notify();
                        }))
                        .context_menu(directories::directory_menu(
                            cx.entity().downgrade(),
                            dir.to_owned(),
                            self.doc.path.clone(),
                        ))
                        .into_any_element(),
                );
                if closed {
                    continue;
                }
            }
            rows.extend(items.into_iter().map(|(i, g)| {
                let active = i == p.active;
                let (glyph, color) = match g.language.as_str() {
                    "dot" => (Glyph::Network, 0x239985),
                    "plantuml" => (Glyph::LayoutDashboard, 0x9872e0),
                    "markdown" | "png" | "jpeg" | "latex" => (Glyph::FileText, 0xd68734),
                    _ => (Glyph::Network, if self.dark { 0x76b5ff } else { 0x327ace }),
                };
                let row = div()
                    .id(("project-row", i))
                    .debug_selector(move || format!("project-row-{i}"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(29.))
                    .pl(if query.is_empty() { indent } else { px(17.) })
                    .pr_2()
                    .when_else(
                        active,
                        |d| d.bg(highlight),
                        |d| d.hover(move |d| d.bg(hover)),
                    )
                    .child(
                        div()
                            .h_full()
                            .w(px(15.))
                            .border_l_1()
                            .border_color(rule)
                            .flex_none(),
                    )
                    .child(symbol(glyph, gpui::rgb(color).into()));
                if active && let Some((field, _)) = &self.name_field {
                    return row
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .ml_1()
                                .child(Input::new(field).small()),
                        )
                        .into_any_element();
                }
                row.cursor_pointer()
                    .child(
                        caption(match listing {
                            Listing::Files => g.file.clone().unwrap_or_else(|| g.name.clone()),
                            Listing::Relations if !active => format!(
                                "{} {}",
                                if current.links.iter().any(|l| Some(l.target) == g.id) {
                                    "→"
                                } else {
                                    "←"
                                },
                                g.name
                            ),
                            _ => g.name.clone(),
                        })
                        .ml_2()
                        .when(active, |d| d.font_weight(FontWeight::MEDIUM)),
                    )
                    .when(p.saved_graphs.get(i) != Some(g), |d| {
                        d.child(div().size(px(6.)).rounded_full().bg(blue))
                    })
                    .on_click(cx.listener(move |v, e: &gpui::ClickEvent, window, cx| {
                        window.focus(&v.drawing_focus, cx);
                        v.focus_diagram(i, window, cx);
                        if e.click_count() >= 2 {
                            v.rename_diagram(window, cx);
                        }
                        cx.notify();
                    }))
                    .context_menu(explorer_menu(cx.entity().downgrade(), Some(i)))
                    .into_any_element()
            }));
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .id("diagram-actions")
                    .debug_selector(|| "diagram-actions".into())
                    .h(px(30.))
                    .pl_3()
                    .pr_1()
                    .child(
                        caption(format!("Items  {count}"))
                            .text_size(px(12.))
                            .text_color(muted),
                    )
                    .child(tool(
                        "new-note-card",
                        "New Markdown card",
                        Glyph::FileText,
                        false,
                        cx,
                        Self::new_note,
                    ))
                    .child(tool(
                        "import-object",
                        "Import diagrams, notes or photos",
                        Glyph::FolderOpen,
                        false,
                        cx,
                        Self::import_objects,
                    ))
                    .child(tool(
                        "new-diagram",
                        "New flowchart",
                        Glyph::Plus,
                        false,
                        cx,
                        Viewer::new_flowchart,
                    ))
                    .child(tool(
                        "duplicate-diagram",
                        "Duplicate diagram",
                        Glyph::Copy,
                        false,
                        cx,
                        Viewer::duplicate_diagram,
                    ))
                    .child(tool(
                        "rename-diagram",
                        "Rename diagram",
                        Icon::default().data(RENAME),
                        false,
                        cx,
                        Self::rename_diagram,
                    ))
                    .child(tool(
                        "delete-diagram",
                        "Delete diagram",
                        Icon::default().data(DELETE),
                        p.graphs.len() < 2,
                        cx,
                        Self::remove_diagram,
                    ))
                    .context_menu(explorer_menu(cx.entity().downgrade(), None)),
            )
            .when_some(self.explorer.filter.as_ref(), |d, (f, _)| {
                d.child(
                    div().px_2().py_1().child(
                        Input::new(f)
                            .small()
                            .cleanable(true)
                            .prefix(symbol(Glyph::Search, muted)),
                    ),
                )
            })
            .child(
                div()
                    .id("project-list")
                    .debug_selector(|| "project-list".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.explorer.scroll)
                    .when(count == 0, |d| {
                        d.child(
                            div()
                                .px_3()
                                .py_2()
                                .text_color(muted)
                                .child("No matching diagrams"),
                        )
                    })
                    .children(rows)
                    .context_menu(explorer_menu(cx.entity().downgrade(), None)),
            )
    }

    fn outline(&self, cx: &Context<Self>) -> gpui::Div {
        let t = cx.theme();
        let (rule, muted, hover, selected) = (
            t.sidebar_border,
            t.muted_foreground,
            t.list_hover,
            t.list_active,
        );
        let nodes = &self.doc.chart.nodes;
        let closed = self.explorer.outline_closed;
        div()
            .border_t_1()
            .border_color(rule)
            .flex()
            .flex_col()
            .max_h(gpui::relative(0.45))
            .child(
                div()
                    .id("outline-toggle")
                    .debug_selector(|| "outline-toggle".into())
                    .cursor_pointer()
                    .h(px(31.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .hover(move |d| d.bg(hover))
                    .child(chevron(closed, muted))
                    .child(
                        caption("OUTLINE")
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(11.)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(nodes.len().to_string()),
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.explorer.outline_closed = !v.explorer.outline_closed;
                        cx.notify();
                    })),
            )
            .when(
                !closed && self.can_inspect() && !self.doc.chart.subgraphs.is_empty(),
                |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_none()
                            .px_2()
                            .gap_1()
                            .child(
                                div().debug_selector(|| "layout-groups".into()).child(
                                    Button::new("layout-groups")
                                        .xsmall()
                                        .label("Layout")
                                        .tooltip("Layout subgraphs and reset manual offsets")
                                        .on_click(
                                            cx.listener(|v, _, w, cx| v.arrange_groups(w, cx)),
                                        ),
                                ),
                            )
                            .children(
                                [
                                    ("fold-all", "Fold all", true),
                                    ("expand-all", "Expand all", false),
                                ]
                                .map(|(id, label, closed)| {
                                    div().debug_selector(move || id.into()).child(
                                        Button::new(id).xsmall().label(label).on_click(
                                            cx.listener(move |v, _, w, cx| {
                                                v.fold_all(closed, w, cx)
                                            }),
                                        ),
                                    )
                                }),
                            ),
                    )
                },
            )
            .when(!closed, |d| {
                d.child(
                    div()
                        .id("outline-items")
                        .min_h_0()
                        .overflow_y_scroll()
                        .pb_2()
                        .children(self.outline_rows().into_iter().map(|(depth, owner)| {
                            let row = div()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap_1()
                                .pl(px(9. + depth.min(9) as f32 * 14.))
                                .pr_2()
                                .h(px(25.))
                                .text_size(px(12.));
                            let entry = if let sirene_core::scene::Owner::Cluster(i) = owner {
                                let s = &self.doc.chart.subgraphs[i];
                                let id = s.id.clone();
                                let title = if s.title.text.is_empty() {
                                    id.clone()
                                } else {
                                    s.title.text.clone()
                                };
                                row.id(("fold", i))
                                    .debug_selector(move || format!("fold-{i}"))
                                    .hover(move |d| d.bg(hover))
                                    .child(chevron(s.is_collapsed(), muted))
                                    .child(caption(title).font_weight(FontWeight::SEMIBOLD))
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.toggle_fold(&id, false, w, cx)
                                    }))
                            } else {
                                let i = match owner {
                                    sirene_core::scene::Owner::Node(i) => i,
                                    _ => 0,
                                };
                                let n = &nodes[i];
                                let item = Item::Node(n.id.clone());
                                let active = self.selection.contains(&item);
                                let label = if n.label.text.is_empty() {
                                    n.id.clone()
                                } else {
                                    n.label.text.replace('\n', " ")
                                };
                                row.id(("outline-node", i))
                                    .debug_selector(move || format!("outline-node-{i}"))
                                    .when_else(
                                        active,
                                        |d| d.bg(selected),
                                        |d| d.hover(move |d| d.bg(hover)),
                                    )
                                    .child(
                                        Icon::new(Glyph::Square)
                                            .size(px(11.))
                                            .text_color(self.diff_node_color(i).unwrap_or(muted)),
                                    )
                                    .child(caption(label))
                                    .on_click(cx.listener(move |v, e: &gpui::ClickEvent, w, cx| {
                                        w.focus(&v.drawing_focus, cx);
                                        let mut items = if e.modifiers().shift {
                                            v.selection.clone()
                                        } else {
                                            Vec::new()
                                        };
                                        if !items.contains(&item) {
                                            items.push(item.clone());
                                        } else {
                                            items.retain(|x| x != &item);
                                        }
                                        v.select(items, cx);
                                        v.reveal(&item, w, cx);
                                    }))
                            };
                            entry.context_menu(outline_menu(cx.entity().downgrade(), owner))
                        })),
                )
            })
    }

    fn outline_rows(&self) -> Vec<(usize, sirene_core::scene::Owner)> {
        use sirene_core::scene::Owner;
        use std::collections::{HashMap, HashSet};
        let chart = &self.doc.chart;
        if !self.can_inspect() {
            return (0..chart.nodes.len())
                .map(|i| (0, Owner::Node(i)))
                .collect();
        }
        let mut owners = HashMap::new();
        let mut members = HashSet::new();
        for (i, g) in chart.subgraphs.iter().enumerate() {
            owners.insert(&g.id, Owner::Cluster(i));
            members.extend(&g.members);
        }
        for (i, n) in chart.nodes.iter().enumerate() {
            owners.insert(&n.id, Owner::Node(i));
        }
        let mut stack: Vec<_> = chart
            .subgraphs
            .iter()
            .map(|g| &g.id)
            .chain(chart.nodes.iter().map(|n| &n.id))
            .filter(|id| !members.contains(*id))
            .map(|id| (0, id))
            .collect();
        stack.reverse();
        let mut seen = HashSet::new();
        let mut rows = vec![];
        while let Some((depth, id)) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(&owner) = owners.get(id) else {
                continue;
            };
            rows.push((depth, owner));
            if let Owner::Cluster(i) = owner
                && !chart.subgraphs[i].is_collapsed()
            {
                stack.extend(
                    chart.subgraphs[i]
                        .members
                        .iter()
                        .rev()
                        .map(|m| (depth + 1, m)),
                );
            }
        }
        rows
    }

    pub(super) fn fold_all(&mut self, closed: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let folds = &mut p.graphs[p.active].folds;
        for group in &self.doc.chart.subgraphs {
            if group.is_collapsed() != closed && folds.remove(&group.id).is_none() {
                folds.insert(group.id.clone(), closed);
            }
        }
        self.doc.reparse();
        self.select(vec![], cx);
        self.invalidate_drawing();
        w.set_window_title(&self.doc.title());
        cx.notify();
    }
}
