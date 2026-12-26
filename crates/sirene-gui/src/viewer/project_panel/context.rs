//! Right-click commands for project rows and the active diagram outline.
use super::*;
use gpui::component::menu::{PopupMenu, PopupMenuItem};

type Command = fn(&mut Viewer, &mut Window, &mut Context<Viewer>);

/// Bind a menu to its row, not to whatever happens to be selected on dismissal.
pub(in crate::viewer) fn explorer_menu(
    viewer: gpui::WeakEntity<Viewer>,
    target: Option<usize>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
    move |menu, w, cx| {
        let Some(entity) = viewer.upgrade() else {
            return menu;
        };
        let v = entity.read(cx);
        let Some(project) = &v.doc.project else {
            return menu;
        };
        let path = v.doc.path.clone();
        let row = target.and_then(|i| project.graphs.get(i).cloned().map(|g| (i, Rc::new(g))));
        if target.is_some() && row.is_none() {
            return menu;
        }
        let item = |label: &'static str, run: Command| {
            let weak = viewer.clone();
            let path = path.clone();
            let row = row.clone();
            PopupMenuItem::new(label).on_click(move |_, w, cx| {
                let _ = weak.update(cx, |v, cx| {
                    let Some(p) = &v.doc.project else { return };
                    if v.doc.path != path {
                        return;
                    }
                    if let Some((i, g)) = &row {
                        if p.graphs.get(*i) != Some(g.as_ref()) {
                            return;
                        }
                        v.dismiss_alignment(cx);
                        v.show_block(*i, w, cx);
                    }
                    run(v, w, cx);
                    cx.notify();
                });
            })
        };
        if let Some((i, g)) = &row {
            let menu = menu
                .item(
                    item("Focus Diagram", |v, w, cx| {
                        v.focus_diagram(v.board.active, w, cx)
                    })
                    .icon(Glyph::Maximize),
                )
                .item(
                    item("Rename Diagram...", Viewer::rename_diagram)
                        .icon(Icon::default().data(RENAME)),
                )
                .item(item("Duplicate Diagram", Viewer::duplicate_diagram).icon(Glyph::Copy));
            let mut menu = creation_menu(
                menu,
                viewer.clone(),
                Destination::Row(*i, g.clone()),
                path.clone(),
                w,
                cx,
            );
            let v = entity.read(cx);
            let Some(project) = &v.doc.project else {
                return menu;
            };
            if !g.card()
                && sirene_core::diagram::Kind::of_lang(&g.source, Some(g.lang()))
                    == sirene_core::diagram::Kind::Flowchart
            {
                if v.fragment.is_some() {
                    menu = menu.item(item("Paste Module", |v, w, cx| {
                        v.paste_fragment(&crate::menu::PasteFragment, w, cx)
                    }));
                }
                menu = menu.separator();
                if v.inspection.baseline == Some(*i) {
                    menu = menu.item(item("Clear Comparison", |v, _, _| {
                        v.inspection = Default::default()
                    }));
                } else {
                    if v.inspection.baseline.is_some() {
                        menu = menu.item(item("Compare with Baseline", |v, w, cx| {
                            v.compare_with_baseline(w, cx)
                        }));
                    }
                    menu = menu.item(item("Set as Baseline", |v, _, cx| v.pin_baseline(cx)));
                }
                menu = menu
                    .item(item("Layout Subgraphs", Viewer::arrange_groups))
                    .item(item("Fold All", |v, w, cx| v.fold_all(true, w, cx)))
                    .item(item("Expand All", |v, w, cx| v.fold_all(false, w, cx)));
            }
            menu = menu
                .separator()
                .item(item("Add linked instance", Viewer::reference));
            if g.card() {
                menu = menu
                    .item(item("Edit card", Viewer::edit_card))
                    .item(item(
                        if g.collapsed {
                            "Expand card"
                        } else {
                            "Collapse card"
                        },
                        |v, w, cx| v.resize_card(0, w, cx),
                    ))
                    .item(item("Wider", |v, w, cx| v.resize_card(80, w, cx)))
                    .item(item("Narrower", |v, w, cx| v.resize_card(-80, w, cx)));
            }
            if *i != project.active {
                let from = project.active;
                let to = *i;
                let key = v
                    .selected_nodes()
                    .first()
                    .cloned()
                    .or_else(|| v.selected_subgraph.clone());
                let exists = project.graphs[from]
                    .links
                    .iter()
                    .any(|l| Some(l.target) == g.id && l.node == key && l.target_node.is_none());
                let weak = viewer.clone();
                let path = path.clone();
                let before = project.graphs[from].name.clone();
                let after = g.name.clone();
                menu = menu.item(
                    PopupMenuItem::new(if exists {
                        "Remove link from selection"
                    } else {
                        "Link from selection"
                    })
                    .on_click(move |_, w, cx| {
                        let _ = weak.update(cx, |v, cx| {
                            if v.doc.path == path
                                && v.doc.project.as_ref().is_some_and(|p| {
                                    p.graphs.get(from).is_some_and(|g| g.name == before)
                                        && p.graphs.get(to).is_some_and(|g| g.name == after)
                                })
                            {
                                v.toggle_relation(from, to, key.clone(), w, cx);
                            }
                        });
                    }),
                );
            }
            menu.separator().item(
                item("Delete Diagram...", Viewer::remove_diagram)
                    .icon(Icon::default().data(DELETE))
                    .disabled(project.graphs.len() < 2),
            )
        } else {
            let menu = creation_menu(menu, viewer.clone(), Destination::Root, path.clone(), w, cx);
            let v = entity.read(cx);
            let Some(project) = &v.doc.project else {
                return menu;
            };
            menu.separator()
                .item(
                    item("Open...", |_, w, cx| w.dispatch_action(Box::new(Open), cx))
                        .icon(Glyph::FolderOpen),
                )
                .item(
                    item("Move active file to root", |v, w, cx| {
                        v.move_active_to("", w, cx)
                    })
                    .disabled(project.graphs[project.active].directory().is_empty()),
                )
                .separator()
                .item(item("New Workspace...", |v, w, cx| {
                    v.create_project_in_place(true, w, cx)
                }))
                .item(item("New Project...", |v, w, cx| {
                    v.create_project_in_place(false, w, cx)
                }))
                .separator()
                .item(item("Import Files...", Viewer::import_objects))
                .item(item("Save", |v, w, cx| v.save(w, cx).detach()))
                .item(item("Save As...", |v, w, cx| v.save_as(w, cx).detach()))
                .item(item("Save Project As...", |v, w, cx| {
                    v.save_dialog(true, w, cx).detach()
                }))
                .item(item("Save as Folder Project...", Viewer::folder_copy))
                .separator()
                .item(
                    item(
                        if v.explorer.filter.is_some() {
                            "Clear Filter"
                        } else {
                            "Filter Diagrams"
                        },
                        Viewer::toggle_filter,
                    )
                    .icon(Glyph::Search),
                )
                .item(
                    item("Arrange All Diagrams", Viewer::arrange_board)
                        .icon(Glyph::LayoutDashboard)
                        .disabled(project.graphs.len() < 2),
                )
                .item(
                    item("Fit Window", |v, w, cx| v.fit_window(&FitWindow, w, cx))
                        .icon(Glyph::Maximize),
                )
                .item(item(
                    if v.explorer.collapsed {
                        "Expand Project"
                    } else {
                        "Collapse Project"
                    },
                    |v, _, _| v.explorer.collapsed = !v.explorer.collapsed,
                ))
        }
    }
}

pub(super) fn outline_menu(
    viewer: gpui::WeakEntity<Viewer>,
    owner: sirene_core::scene::Owner,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
    use sirene_core::scene::Owner;
    move |menu, _, cx| {
        let Some(entity) = viewer.upgrade() else {
            return menu;
        };
        let v = entity.read(cx);
        let Some(p) = &v.doc.project else { return menu };
        let active = p.active;
        let path = v.doc.path.clone();
        let chart = &v.doc.chart;
        let (id, group) = match owner {
            Owner::Cluster(i) if i < chart.subgraphs.len() => (chart.subgraphs[i].id.clone(), true),
            Owner::Node(i) if i < chart.nodes.len() => (chart.nodes[i].id.clone(), false),
            _ => return menu,
        };
        let item = |label: &'static str, run: Command| {
            let weak = viewer.clone();
            let path = path.clone();
            let id = id.clone();
            PopupMenuItem::new(label).on_click(move |_, w, cx| {
                let _ = weak.update(cx, |v, cx| {
                    if v.doc.path != path
                        || v.doc.project.as_ref().map(|p| p.active) != Some(active)
                    {
                        return;
                    }
                    v.dismiss_alignment(cx);
                    if group {
                        if v.doc.chart.subgraph(&id).is_none() {
                            return;
                        }
                        v.select(vec![], cx);
                        v.menu_subgraph = Some(id.clone());
                    } else {
                        if v.doc.chart.node(&id).is_none() {
                            return;
                        }
                        v.menu_subgraph = None;
                        let node = Item::Node(id.clone());
                        v.select(vec![node.clone()], cx);
                        v.reveal(&node, w, cx);
                    }
                    run(v, w, cx);
                    v.menu_subgraph = None;
                    cx.notify();
                });
            })
        };
        if group {
            let closed = chart.subgraph(&id).is_some_and(|s| s.is_collapsed());
            menu.item(item(
                if closed {
                    "Expand Subgraph"
                } else {
                    "Fold Subgraph"
                },
                |v, w, cx| v.menu_fold(&crate::menu::FoldGroup, w, cx),
            ))
            .item(
                item("Copy Subgraph", |v, w, cx| {
                    v.copy_fragment(&crate::menu::CopyFragment, w, cx)
                })
                .icon(Glyph::Copy),
            )
            .item(item("Compare Subgraph", |v, w, cx| {
                v.compare_group(&crate::menu::CompareGroup, w, cx)
            }))
            .separator()
            .item(item("Layout Subgraphs", Viewer::arrange_groups))
            .item(item("Fold All", |v, w, cx| v.fold_all(true, w, cx)))
            .item(item("Expand All", |v, w, cx| v.fold_all(false, w, cx)))
        } else {
            let menu = menu.item(
                item("Show on Canvas", |v, w, cx| w.focus(&v.drawing_focus, cx))
                    .icon(Glyph::Maximize),
            );
            if !v.can_inspect() {
                return menu;
            }
            menu.item(
                item("Rename…", |v, w, cx| v.rename(&crate::Rename, w, cx))
                    .icon(Icon::default().data(RENAME)),
            )
            .item(
                item("Copy Module", |v, w, cx| {
                    v.copy_fragment(&crate::menu::CopyFragment, w, cx)
                })
                .icon(Glyph::Copy),
            )
            .separator()
            .item(item("Trace Upstream", |v, _, _| v.trace_node(true)))
            .item(item("Trace Downstream", |v, _, _| v.trace_node(false)))
        }
    }
}
