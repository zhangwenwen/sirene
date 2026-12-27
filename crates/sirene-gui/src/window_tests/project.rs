//! Saving and reopening a comparison workspace.
use super::common::{open, open_another, source, write};
use crate::{Save, SaveProjectAs, board::Board, document::Document, project::Project};
use gpui::{Modifiers, MouseButton, TestAppContext, point, px};

#[gpui::test]
fn project_round_trip_preserves_edits_positions_and_camera(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let raw = "flowchart LR\nA --> B\n\nflowchart TD\nA --> C\n";
    let original = write(dir.path(), "models.mmd", raw);
    let path = dir.path().join("models.sirene");
    let (v, vcx) = open(cx, Document::open(&original));
    vcx.dispatch_action(SaveProjectAs);
    vcx.run_until_parked();
    let dest = path.clone();
    cx.simulate_new_path_selection(move |_| Some(dest));
    vcx.run_until_parked();
    assert_eq!(source(&v, vcx), "flowchart LR\nA --> B\n\n");
    let header = v.read_with(vcx, |v, _| {
        assert!(!v.doc.is_edited());
        let at = Board::camera(v.frame(), v.zoom, v.pan);
        at.map(v.board.tiles[1].origin) + point(px(40.), px(-15.)) * v.zoom
    });
    let moved = header + point(px(-20.), px(50.));
    vcx.simulate_mouse_down(header, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    vcx.run_until_parked();
    assert!(v.read_with(vcx, |v, _| v.doc.is_edited()));
    assert_eq!(source(&v, vcx), "flowchart TD\nA --> C\n");
    let expected = v.update(vcx, |v, cx| {
        v.set_zoom(0.72, cx);
        v.pan = point(px(83.), px(-120.));
        v.board.tiles[1].origin
    });
    vcx.dispatch_action(Save);
    vcx.run_until_parked();
    let (reopened, other) = open_another(cx, Document::open(&path));
    reopened.read_with(other, |v, _| {
        assert_eq!(v.board.active, 1);
        assert_eq!(v.board.tiles[1].origin, expected);
        assert_eq!(v.zoom, 0.72);
        assert_eq!(v.pan, point(px(83.), px(-120.)));
        assert!(!v.doc.is_edited());
    });
    let duplicate = other.debug_bounds("duplicate-diagram").unwrap().center();
    other.simulate_click(duplicate, Modifiers::none());
    other.run_until_parked();
    other.simulate_input("Ablation");
    other.simulate_keystrokes("enter");
    other.run_until_parked();
    other.dispatch_action(Save);
    other.run_until_parked();
    let saved = Project::decode(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.graphs.len(), 3);
    assert_eq!(saved.graphs[2].name, "Ablation");
    assert_eq!(saved.graphs[2].source, saved.graphs[1].source);
    assert_eq!(std::fs::read_to_string(original).unwrap(), raw);
}

#[test]
fn mixed_project_round_trips_and_rejects_invalid_files() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(
        dir.path(),
        "test.md",
        "# Hello\n\n```mermaid\ngraph TD\nA\n```\n\n```dot\ndigraph {x -> y}\n```\n",
    );
    let path = dir.path().join("test.sirene");
    let mut d = Document::open(&md);
    d.save_as(path.clone()).unwrap();
    assert!(d.show_block(1));
    d.set_source("digraph {a -> b}\n".into());
    d.save().unwrap();
    let mut next = Document::open(&path);
    assert_eq!(next.source, "digraph {a -> b}\n");
    assert_eq!(next.lang(), Some(sirene_core::diagram::Lang::Dot));
    next.save_as(dir.path().join("export.md")).unwrap();
    assert_eq!(next.canvas_blocks(), d.canvas_blocks());
    let text = std::fs::read_to_string(&path).unwrap();
    for bad in [
        text.replace("\"version\": 1", "\"version\": 99"),
        text.replace("\"active\": 1", "\"active\": 5"),
        text.replace("\"dot\"", "\"unknown\""),
        "oops".into(),
    ] {
        std::fs::write(&path, &bad).unwrap();
        let mut failed = Document::open(&path);
        assert!(failed.read_error.is_some());
        assert!(failed.save().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
    }
}

#[gpui::test]
fn single_project_saves_through_the_editor(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.sirene");
    let mut doc = Document::from_source(None, "flowchart TD\nA --> B\n".into());
    doc.save_as(path.clone()).unwrap();
    let (v, cx) = open(cx, doc);
    v.read_with(cx, |v, _| assert_eq!(v.board.tiles.len(), 1));
    cx.update(|window, cx| {
        v.read(cx).source.clone().update(cx, |s, cx| {
            s.focus(window, cx);
            s.set_cursor_position(gpui::component::input::Position::new(1, 7), window, cx);
        });
    });
    cx.simulate_input(" --> C");
    cx.run_until_parked();
    cx.dispatch_action(Save);
    cx.run_until_parked();
    let mut next = Document::open(&path);
    assert_eq!(next.source, "flowchart TD\nA --> B --> C\n");
    next.save_as(dir.path().join("single.mmd")).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("single.mmd")).unwrap(),
        next.source
    );
}

#[gpui::test]
fn project_panel_manages_diagrams(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sirene");
    let mut doc = Document::from_source(
        None,
        "flowchart LR\nA --> B\n\nflowchart LR\nA --> C\n".into(),
    );
    doc.save_as(path.clone()).unwrap();
    let (viewer, vcx) = open(cx, doc);
    let click = |vcx: &mut gpui::VisualTestContext, id: &'static str| {
        let at = vcx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        vcx.simulate_click(at, Modifiers::none());
        vcx.run_until_parked();
    };
    assert!(vcx.debug_bounds("project-panel").is_some());
    click(vcx, "project-toggle");
    assert!(vcx.debug_bounds("project-panel").is_none());
    vcx.dispatch_action(crate::ToggleProject);
    vcx.run_until_parked();
    click(vcx, "project-row-1");
    assert_eq!(source(&viewer, vcx), "flowchart LR\nA --> C\n");
    click(vcx, "rename-diagram");
    vcx.simulate_input("Variant");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    click(vcx, "new-diagram");
    vcx.simulate_input("Trial");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(source(&viewer, vcx), crate::document::STARTER);
    click(vcx, "project-row-0");
    click(vcx, "delete-diagram");
    vcx.simulate_prompt_answer("Cancel");
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("project-row-2").is_some());
    click(vcx, "delete-diagram");
    vcx.simulate_prompt_answer("Delete");
    vcx.run_until_parked();
    assert_eq!(source(&viewer, vcx), "flowchart LR\nA --> C\n");
    assert!(vcx.debug_bounds("project-row-2").is_none());
    vcx.dispatch_action(Save);
    vcx.run_until_parked();
    let saved = Document::open(&path).project.unwrap();
    assert_eq!(saved.graphs.len(), 2);
    assert_eq!(saved.graphs[0].name, "Variant");
    assert_eq!(saved.graphs[1].name, "Trial");
    click(vcx, "project-row-1");
    click(vcx, "delete-diagram");
    vcx.simulate_prompt_answer("Delete");
    vcx.run_until_parked();
    click(vcx, "delete-diagram");
    assert!(!vcx.has_pending_prompt());
    assert_eq!(source(&viewer, vcx), "flowchart LR\nA --> C\n");
}

#[gpui::test]
fn explorer_filter_and_outline_keep_the_correct_selection(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("experiments.sirene");
    let mut doc = Document::from_source(
        None,
        "flowchart LR\nA --> B\n\nflowchart LR\nQ[Query] --> K[Key]\n".into(),
    );
    doc.save_as(path).unwrap();
    let (v, vcx) = open(cx, doc);
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        let at = cx.debug_bounds(id).unwrap().center();
        assert!(
            cx.debug_bounds("project-panel").unwrap().contains(&at),
            "{id} outside panel"
        );
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    };
    click(vcx, "filter-project");
    vcx.simulate_input("Diagram 2");
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("project-row-0").is_none());
    click(vcx, "project-row-1");
    assert!(source(&v, vcx).contains("Query"));
    click(vcx, "outline-node-0");
    assert_eq!(v.read_with(vcx, |v, _| v.selected_nodes()), vec!["Q"]);
    click(vcx, "outline-toggle");
    assert!(vcx.debug_bounds("outline-node-0").is_none());
    click(vcx, "filter-project");
    click(vcx, "project-root");
    assert!(vcx.debug_bounds("project-row-0").is_none());
    click(vcx, "project-root");
    click(vcx, "project-row-0");
    assert!(source(&v, vcx).contains("A --> B"));
    assert!(!v.read_with(vcx, |v, _| v.doc.is_edited()));
}

#[gpui::test]
fn project_folds_traces_and_compares_without_changing_mermaid(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "trace.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (viewer, vcx) = open(cx, Document::open(&path));
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        let at = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    };
    let before = source(&viewer, vcx);
    let button = vcx
        .update(|window, cx| viewer.update(cx, |v, _| v.fold_center("decoder", window).unwrap()));
    vcx.simulate_click(button, Modifiers::none());
    vcx.run_until_parked();
    vcx.dispatch_action(Save);
    vcx.run_until_parked();
    let doc = Document::open(&path);
    assert!(doc.chart.subgraphs[0].is_collapsed());
    assert_eq!(doc.source, before);
    click(vcx, "fold-0");
    click(vcx, "outline-node-0");
    click(vcx, "trace-down");
    viewer.read_with(vcx, |v, _| {
        assert!(!v.doc.chart.subgraphs[0].is_collapsed());
        assert_ne!(v.inspected_board().tiles[0].scene, v.board.tiles[0].scene);
    });
    click(vcx, "pin-diff");
    click(vcx, "project-row-1");
    viewer.read_with(vcx, |v, _| {
        let overlay = v.inspected_board();
        for i in 0..2 {
            assert_ne!(overlay.tiles[i].scene, v.board.tiles[i].scene);
        }
        assert_eq!(v.doc.project.as_ref().unwrap().graphs[0].source, before);
    });
}

#[gpui::test]
fn outline_paths_clipboard_local_comparison_and_map(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "inspect.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (v, cx) = open(cx, Document::open(&path));
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        let at = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    };
    click(cx, "fold-all");
    assert!(cx.debug_bounds("outline-node-1").is_none());
    click(cx, "expand-all");
    let group = cx.debug_bounds("fold-0").unwrap();
    assert!(cx.debug_bounds("outline-node-1").unwrap().origin.x >= group.origin.x);
    click(cx, "outline-node-1");
    let end = cx.debug_bounds("outline-node-2").unwrap().center();
    cx.simulate_click(
        end,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    cx.run_until_parked();
    assert_eq!(v.read_with(cx, |v, _| v.selected_nodes()), vec!["S", "C"]);
    click(cx, "trace-path");
    v.read_with(cx, |v, _| {
        assert_ne!(v.inspected_board().tiles[0].scene, v.board.tiles[0].scene)
    });
    v.update(cx, |v, _| v.menu_subgraph = Some("decoder".into()));
    cx.dispatch_action(crate::menu::CompareGroup);
    cx.run_until_parked();
    v.update(cx, |v, cx| v.select(vec![], cx));
    cx.dispatch_action(crate::menu::CopyFragment);
    cx.run_until_parked();
    click(cx, "project-row-1");
    v.update(cx, |v, _| v.menu_subgraph = Some("decoder".into()));
    cx.dispatch_action(crate::menu::CompareGroup);
    cx.run_until_parked();
    click(cx, "align-diff");
    v.update(cx, |v, cx| {
        let preview = v.display_board();
        let center = |tile: usize, node: usize| {
            let (lo, hi) = preview.tiles[tile]
                .scene
                .bounds(sirene_core::scene::Owner::Node(node))
                .unwrap();
            (lo.y + hi.y) * 0.5
        };
        assert!((center(0, 2) - center(1, 3)).abs() <= 1.);
        assert!(v.dismiss_alignment(cx));
    });
    let raw = source(&v, cx);
    cx.dispatch_action(crate::menu::PasteFragment);
    cx.run_until_parked();
    assert!(source(&v, cx).contains("subgraph copy"));
    v.read_with(cx, |v, _| {
        assert_eq!(v.doc.chart.subgraphs.len(), 2);
        assert_eq!(v.selected_nodes().len(), 3);
    });
    cx.dispatch_action(crate::Undo);
    cx.run_until_parked();
    assert_eq!(source(&v, cx), raw);
    let (at, pan) = v.read_with(cx, |v, _| {
        (v.board.minimap(v.frame()).unwrap().0.center(), v.pan)
    });
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_ne!(v.read_with(cx, |v, _| v.pan), pan);
}

#[gpui::test]
fn explorer_context_commands_target_the_clicked_row(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "menu.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (v, cx) = open(cx, Document::open(&path));
    let pick = |cx: &mut gpui::VisualTestContext, id: &'static str, keys: &str| {
        let at = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    };
    pick(cx, "project-row-1", "escape");
    assert_eq!(v.read_with(cx, |v, _| v.board.active), 0);
    pick(cx, "project-row-1", "down enter");
    assert_eq!(v.read_with(cx, |v, _| v.board.active), 1);
    pick(cx, "fold-0", "down enter");
    assert!(v.read_with(cx, |v, _| v.doc.chart.subgraphs[0].is_collapsed()));
    pick(cx, "fold-0", "down enter");
    pick(cx, "outline-node-1", "down enter");
    assert_eq!(v.read_with(cx, |v, _| v.selected_nodes()), vec!["B"]);
    pick(cx, "outline-node-1", "up enter");
    v.read_with(cx, |v, _| {
        assert_ne!(v.inspected_board().tiles[1].scene, v.board.tiles[1].scene)
    });
    pick(
        cx,
        "project-row-0",
        "down down down down down down down down enter",
    );
    pick(
        cx,
        "project-row-1",
        "down down down down down down down down enter",
    );
    assert!(cx.debug_bounds("align-diff").is_some());
    pick(cx, "project-row-0", "up enter");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(v.read_with(cx, |v, _| v.board.tiles.len()), 2);
    let filter = cx.debug_bounds("filter-project").unwrap().center();
    cx.simulate_click(filter, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("depth");
    cx.run_until_parked();
    assert!(cx.debug_bounds("project-row-0").is_none());
    pick(cx, "project-row-1", "down down enter");
    cx.simulate_input("Variant");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        v.read_with(cx, |v, _| v.doc.project.as_ref().unwrap().graphs[1]
            .name
            .clone()),
        "Variant"
    );
    pick(cx, "project-row-0", "down down down enter");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    v.read_with(cx, |v, _| {
        let g = &v.doc.project.as_ref().unwrap().graphs;
        assert_eq!(g.len(), 3);
        assert_eq!(g[2].source, g[0].source);
    });
    pick(cx, "project-root", "down enter");
    assert_eq!(v.read_with(cx, |v, _| v.board.tiles.len()), 4);
}

#[gpui::test]
fn arrange_board_packs_all_tiles_and_restores_camera_on_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut project = Project::decode(include_str!(
        "../../../../examples/architecture-diff.sirene"
    ))
    .unwrap();
    project.graphs[1].position = project.graphs[0].position;
    project.graphs[0].folds.insert("decoder".into(), true);
    project.graphs.push(project.graphs[0].clone());
    project.active = 1;
    let path = write(dir.path(), "arrange.sirene", &project.encode().unwrap());
    let (v, cx) = open(cx, Document::open(&path));
    let state = |cx: &mut gpui::VisualTestContext| {
        v.read_with(cx, |v, _| {
            (
                v.board.tiles.iter().map(|t| t.origin).collect::<Vec<_>>(),
                v.zoom,
                v.pan,
            )
        })
    };
    let before = state(cx);
    let click = |cx: &mut gpui::VisualTestContext| {
        let at = cx.debug_bounds("arrange-diagrams").unwrap().center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    };
    click(cx);
    let arranged = state(cx);
    assert_ne!(before.0, arranged.0);
    v.read_with(cx, |v, _| {
        assert_eq!(v.board.active, 1);
        for (i, t) in v.board.tiles.iter().enumerate() {
            for other in v.board.tiles.iter().skip(i + 1) {
                assert!(
                    other.origin.x >= t.origin.x + t.width() + 39.
                        || other.origin.y >= t.origin.y + t.scene.height + 69.
                );
            }
        }
    });
    click(cx);
    assert_eq!(state(cx), arranged);
    cx.dispatch_action(crate::Undo);
    cx.run_until_parked();
    assert_eq!(state(cx), before);
    assert!(!v.read_with(cx, |v, _| v.doc.is_edited()));
    cx.dispatch_action(crate::Redo);
    cx.run_until_parked();
    assert_eq!(state(cx), arranged);
    cx.dispatch_action(Save);
    cx.run_until_parked();
    let saved = Document::open(&path).project.unwrap();
    for (i, g) in saved.graphs.iter().enumerate() {
        assert_eq!(g.source, project.graphs[i].source);
        assert_eq!(g.folds, project.graphs[i].folds);
        assert_eq!(g.position, [arranged.0[i].x, arranged.0[i].y]);
    }
}

fn canvas_click(cx: &mut gpui::VisualTestContext, id: &'static str) {
    let at = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn canvas_bookmarks_links_notes_and_selection_export(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "tools.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (v, c) = open(cx, Document::open(&path));
    let original = source(&v, c);
    canvas_click(c, "outline-node-0");
    canvas_click(c, "canvas-tools");
    canvas_click(c, "linked");
    v.read_with(c, |v, _| {
        assert_ne!(v.inspected_board().tiles[1].scene, v.board.tiles[1].scene)
    });
    let initial = v.read_with(c, |v, _| (v.zoom, v.pan));
    canvas_click(c, "save-1");
    v.update(c, |v, cx| v.set_zoom(1.7, cx));
    c.run_until_parked();
    canvas_click(c, "go-1");
    assert_eq!(initial, v.read_with(c, |v, _| (v.zoom, v.pan)));
    canvas_click(c, "canvas-tools");
    canvas_click(c, "note");
    c.simulate_input("Check projection");
    c.simulate_keystrokes("enter");
    c.run_until_parked();
    c.dispatch_action(Save);
    c.run_until_parked();
    let p = Document::open(&path).project.unwrap();
    assert_eq!(p.graphs[0].source, original);
    assert_eq!(p.graphs[0].extras.slots[0].unwrap().zoom, initial.0);
    assert_eq!(p.graphs[0].extras.notes["Q"], "Check projection");
    canvas_click(c, "canvas-tools");
    for ext in ["svg", "png"] {
        canvas_click(c, if ext == "svg" { "part-svg" } else { "part-png" });
        let out = dir.path().join(format!("part.{ext}"));
        let dest = out.clone();
        cx.simulate_new_path_selection(move |_| Some(dest));
        c.run_until_parked();
        let bytes = std::fs::read(out).unwrap();
        if ext == "svg" {
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.contains("Check projection") && text.contains("Object Query"));
            assert!(!text.contains("Cross Attention"));
        } else {
            assert!(bytes.starts_with(b"\x89PNG"))
        }
    }
}

#[gpui::test]
fn semantic_zoom_and_focus_restore_the_full_graph(cx: &mut TestAppContext) {
    use sirene_core::scene::{Owner, Primitive};
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "focus.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (v, c) = open(cx, Document::open(&path));
    canvas_click(c, "canvas-tools");
    canvas_click(c, "semantic");
    canvas_click(c, "canvas-tools");
    for zoom in [0.32, 0.65] {
        v.update(c, |v, cx| v.set_zoom(zoom, cx));
        c.run_until_parked();
        v.read_with(c, |v, _| {
            for t in v.board.tiles.iter() {
                assert_eq!(t.scene.bounds(Owner::Node(1)).is_some(), zoom >= 0.5);
            }
            assert!(!v.doc.is_edited());
        });
    }
    let before = v.read_with(c, |v, _| (v.zoom, v.pan));
    let title = c.update(|w, cx| {
        v.update(cx, |v, _| {
            let scene = v.scene(w);
            let center = scene
                .elements
                .iter()
                .find_map(|e| match &e.primitive {
                    Primitive::Text { center, text, .. } if text == "Decoder" => Some(*center),
                    _ => None,
                })
                .unwrap();
            v.placement(w).map(center)
        })
    });
    super::drawing::double_click_with(
        c,
        title,
        Modifiers {
            platform: true,
            ..Modifiers::none()
        },
    );
    v.read_with(c, |v, _| {
        assert!(v.focused_group());
        assert!(v.board.tiles[0].scene.bounds(Owner::Node(0)).is_some());
        assert!(v.board.tiles[0].scene.bounds(Owner::Node(1)).is_some());
    });
    c.update(|w, cx| {
        v.update(cx, |v, _| {
            let scene = v.scene(w);
            assert!(scene.bounds(Owner::Node(0)).is_none());
            assert!(scene.bounds(Owner::Node(1)).is_some());
        })
    });
    c.dispatch_action(crate::SelectAll);
    c.run_until_parked();
    assert_eq!(v.read_with(c, |v, _| v.selected_nodes()), ["S", "C", "F"]);
    canvas_click(c, "focus-home");
    v.read_with(c, |v, _| {
        assert_eq!((v.zoom, v.pan), before);
        assert!(v.board.tiles[0].scene.bounds(Owner::Node(0)).is_some());
    });
}

#[gpui::test]
fn align_and_space_update_existing_hints_as_single_edits(cx: &mut TestAppContext) {
    let raw = "flowchart LR\nA --> B --> C\n%% sirene-node B 26 19\n";
    let (v, c) = open(cx, Document::from_source(None, raw.into()));
    v.update(c, |v, cx| {
        v.select(
            ["A", "B", "C"]
                .iter()
                .map(|k| crate::drawing::Item::Node(k.to_string()))
                .collect(),
            cx,
        )
    });
    c.run_until_parked();
    canvas_click(c, "canvas-tools");
    canvas_click(c, "align-y");
    canvas_click(c, "spread-x");
    c.update(|w, cx| {
        v.update(cx, |v, _| {
            let bounds = |id: &str| crate::drawing::Item::Node(id.into());
            let [(a, b), (d, e), (f, _)] =
                ["A", "B", "C"].map(|k| v.item_bounds(&bounds(k), w).unwrap());
            assert!((a.y - d.y).abs() <= px(1.) && (a.y - f.y).abs() <= px(1.));
            assert!(((d.x - b.x) - (f.x - e.x)).abs() <= px(2.));
        })
    });
    for _ in 0..2 {
        c.dispatch_action(crate::Undo);
        c.run_until_parked();
    }
    assert_eq!(source(&v, c), raw);
}

#[test]
fn folder_round_trip_shared_cards_links_images_and_conflicts() {
    use crate::{
        document::Disk,
        project::{Graph, Link},
    };
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Project::decode(include_str!(
        "../../../../examples/architecture-diff.sirene"
    ))
    .unwrap();
    let note = write(tmp.path(), "overview.md", "# Overview\n- evidence");
    let pic = tmp.path().join("test.png");
    image::RgbaImage::new(4, 4).save(&pic).unwrap();
    p.graphs.push(Graph::import(&note).unwrap());
    p.graphs.push(Graph::import(&pic).unwrap());
    p.assign_files(None);
    let mut second = p.graphs[2].clone();
    second.id = None;
    second.position = [15., 68.];
    second.width = Some(420);
    p.graphs.push(second);
    let target = p.graphs[2].id.unwrap();
    p.graphs[0].links.push(Link {
        target_node: None,
        target,
        node: Some("Q".into()),
        kind: "annotation".into(),
    });
    let root = tmp.path().join("new");
    let path = p.create_folder(&root).unwrap();
    let manifest = std::fs::read_to_string(&path).unwrap();
    assert!(!manifest.contains("Object Query") && !manifest.contains("evidence"));
    let md = root.join(p.graphs[2].file.as_ref().unwrap());
    assert_eq!(std::fs::read_dir(root.join("notes")).unwrap().count(), 1);
    let mut doc = Document::open(&path);
    assert!(doc.show_block(2));
    assert!(doc.set_source("shared edit".into()));
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&md).unwrap(), "shared edit");
    assert!(doc.show_block(4));
    assert_eq!(doc.source, "shared edit");
    std::fs::write(&md, "external change").unwrap();
    assert!(matches!(doc.poll(), Disk::Reloaded));
    assert_eq!(doc.source, "external change");
    doc.set_source("local".into());
    std::fs::write(&md, "new external version").unwrap();
    assert!(matches!(doc.poll(), Disk::Conflict));
    assert!(doc.save().is_err());
    assert_eq!(
        std::fs::read_to_string(&md).unwrap(),
        "new external version"
    );
    let packed = tmp.path().join("packed.sirene");
    doc.save_as(packed.clone()).unwrap();
    std::fs::rename(root, tmp.path().join("moved")).unwrap();
    let packed = Document::open(&packed).project.unwrap();
    assert!(!packed.folder());
    assert_eq!(packed.graphs[2].source, "local");
    assert_eq!(packed.graphs[4].width, Some(420));
    assert_eq!(packed.graphs[0].links, p.graphs[0].links);
    assert!(packed.graphs[3].thumbnail().is_some());
}

#[test]
fn folder_rejects_unsafe_or_missing_sources() {
    let tmp = tempfile::tempdir().unwrap();
    for file in [
        "../other.md",
        "notes/../other.md",
        "notes/missing.md",
        "/etc/test.md",
    ] {
        let path = write(
            tmp.path(),
            "bad.sirene",
            &format!(
                r#"{{"version":2,"graphs":[{{"name":"a","file":"{file}","language":"markdown","position":[0,0]}}]}}"#
            ),
        );
        let mut doc = Document::open(&path);
        assert!(doc.read_error.is_some());
        assert!(doc.save().is_err());
    }
}

#[gpui::test]
fn markdown_cards_share_the_canvas_and_live_editor(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "notes.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (v, c) = open(cx, Document::open(&path));
    canvas_click(c, "new-note-card");
    c.simulate_input("# Findings");
    c.run_until_parked();
    assert_eq!(source(&v, c), "# Findings");
    v.read_with(c,|v,_|{
        assert_eq!(v.board.tiles.len(),3);
        assert!(v.board.tiles[2].scene.elements.iter().any(|e|matches!(&e.primitive,sirene_core::scene::Primitive::Text{text,..} if text=="Findings")));
        assert!(v.doc.problems.is_empty());
    });
    c.dispatch_action(Save);
    c.run_until_parked();
    assert_eq!(Document::open(&path).source, "# Findings");
    canvas_click(c, "project-row-0");
    assert!(source(&v, c).contains("Object Query"));
}

#[gpui::test]
fn shortcut_links_a_card_then_saves_folder_and_packs(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "start.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (v, c) = open(cx, Document::open(&path));
    let at = c.update(|w, cx| {
        v.update(cx, |v, _| {
            v.item_center(&crate::drawing::Item::Node("Q".into()), w)
                .unwrap()
        })
    });
    c.simulate_click(at, Modifiers::none());
    c.simulate_keystrokes("n");
    c.run_until_parked();
    c.simulate_input("New note");
    c.run_until_parked();
    assert_eq!(source(&v, c), "New note");
    let root = dir.path().join("paper");
    c.dispatch_action(crate::SaveFolder);
    c.run_until_parked();
    let dest = root.clone();
    cx.simulate_new_path_selection(move |_| Some(dest));
    c.run_until_parked();
    let manifest = root.join("project.sirene");
    let project = Document::open(&manifest).project.unwrap();
    assert_eq!(project.graphs[0].links[0].node.as_deref(), Some("Q"));
    assert_eq!(
        project.graphs[0].links[0].target,
        project.graphs[2].id.unwrap()
    );
    assert_eq!(project.graphs[2].source, "New note");
    c.dispatch_action(SaveProjectAs);
    c.run_until_parked();
    let dest = dir.path().join("packed.sirene");
    cx.simulate_new_path_selection(move |_| Some(dest));
    c.run_until_parked();
    assert!(!v.read_with(c, |v, _| v.doc.project.as_ref().unwrap().folder()));
    assert_eq!(source(&v, c), "New note");
}

#[gpui::test]
fn research_board_opens_on_one_canvas(cx: &mut TestAppContext) {
    // The example workspace is editable. Use isolated managed files here.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("diagrams")).unwrap();
    std::fs::create_dir(root.join("notes")).unwrap();
    write(root, "diagrams/overview.mmd", "flowchart LR\nA --> B\n");
    write(root, "diagrams/detail.mmd", "flowchart TD\nC --> D\n");
    write(root, "notes/queries.md", "# Query 更新\n");
    let path = write(
        root,
        "project.sirene",
        r#"{
        "version":2,
        "graphs":[
            {"id":1,"name":"Overview","language":"mermaid","file":"diagrams/overview.mmd","position":[0,0],
             "links":[{"target":3,"node":"A","kind":"annotation"}]},
            {"id":2,"name":"Detail","language":"mermaid","file":"diagrams/detail.mmd","position":[0,300]},
            {"id":3,"name":"Queries","language":"markdown","file":"notes/queries.md","position":[500,0]}
        ]
    }"#,
    );
    let (v, c) = open(cx, Document::open(&path));
    v.read_with(c, |v, _| {
        assert!(v.doc.read_error.is_none());
        assert_eq!(v.board.tiles.len(), 3);
        assert!(v.board.tiles.iter().all(|t| !t.scene.elements.is_empty()));
    });
    canvas_click(c, "project-row-2");
    assert!(source(&v, c).contains("Query 更新"));
}

fn drag_link(
    c: &mut gpui::VisualTestContext,
    from: gpui::Point<gpui::Pixels>,
    to: gpui::Point<gpui::Pixels>,
) {
    c.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    c.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    c.run_until_parked();
    c.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    c.run_until_parked();
}

#[gpui::test]
fn drag_ports_select_reverse_delete_and_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "cards.sirene",
        r#"{"version":1,"graphs":[
        {"name":"First","language":"markdown","source":"Hello","position":[0,0]},
        {"name":"Second","language":"markdown","source":"World","position":[490,0]}
    ]}"#,
    );
    let (v, c) = open(cx, Document::open(&path));
    let (a, b, mid) = v.read_with(c, |v, _| {
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        let a = v.board.tiles[0].port(&camera).center();
        let b = v.board.tiles[1].port(&camera).center();
        let center = camera.map(sirene_core::scene::Pt::new(
            405.,
            (v.board.tiles[0].scene.height - 30.) / 2. - 170. * 0.14 * 0.75,
        ));
        (a, b, center)
    });
    c.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
    c.simulate_mouse_move(b, MouseButton::Left, Modifiers::none());
    c.simulate_keystrokes("escape");
    c.simulate_mouse_up(b, MouseButton::Left, Modifiers::none());
    c.run_until_parked();
    assert!(!v.read_with(c, |v, _| v.doc.is_edited()));
    for _ in 0..2 {
        drag_link(c, a, b);
        v.read_with(c, |v, _| {
            let p = v.doc.project.as_ref().unwrap();
            assert_eq!(p.graphs[0].links.len(), 1);
            assert_eq!(p.graphs[0].links[0].kind, "annotation");
            assert_eq!(p.graphs[0].links[0].target, p.graphs[1].id.unwrap());
        });
    }
    c.simulate_keystrokes("escape");
    c.simulate_click(mid, Modifiers::none());
    c.run_until_parked();
    assert_eq!(v.read_with(c, |v, _| v.wire), Some((0, 0)));
    c.simulate_mouse_down(mid, MouseButton::Right, Modifiers::none());
    c.simulate_mouse_up(mid, MouseButton::Right, Modifiers::none());
    c.run_until_parked();
    c.simulate_keystrokes("down enter");
    c.run_until_parked();
    assert_eq!(v.read_with(c, |v, _| v.wire), Some((1, 0)));
    c.simulate_keystrokes("backspace");
    c.run_until_parked();
    assert!(v.read_with(c, |v, _| {
        v.doc
            .project
            .as_ref()
            .unwrap()
            .graphs
            .iter()
            .all(|g| g.links.is_empty())
    }));
    for _ in 0..3 {
        c.dispatch_action(crate::Undo);
        c.run_until_parked();
    }
    assert!(!v.read_with(c, |v, _| v.doc.is_edited()));
    c.dispatch_action(crate::Redo);
    c.run_until_parked();
    assert_eq!(
        v.read_with(c, |v, _| v.doc.project.as_ref().unwrap().graphs[0]
            .links
            .len()),
        1
    );
}

#[gpui::test]
fn drag_between_flowchart_nodes_persists_both_anchors(cx: &mut TestAppContext) {
    use sirene_core::scene::{Owner, Pt};
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "two.sirene",
        r#"{"version":1,"graphs":[
        {"name":"First","language":"mermaid","source":"flowchart TD\nA --> B\n","position":[0,0]},
        {"name":"Second","language":"mermaid","source":"flowchart TD\nC --> D\n","position":[300,0]}
    ]}"#,
    );
    let (v, c) = open(cx, Document::open(&path));
    let [a, b] = v.read_with(c, |v, _| {
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        [0, 1].map(|i| {
            let t = &v.board.tiles[i];
            let (a, b) = t.scene.bounds(Owner::Node(i)).unwrap();
            camera.map(Pt::new(
                t.origin.x + (a.x + b.x) / 2.,
                t.origin.y + (a.y + b.y) / 2.,
            ))
        })
    });
    drag_link(c, a, b);
    c.dispatch_action(Save);
    c.run_until_parked();
    let p = Document::open(&path).project.unwrap();
    assert_eq!(p.graphs[0].source, "flowchart TD\nA --> B\n");
    assert_eq!(p.graphs[1].source, "flowchart TD\nC --> D\n");
    let l = &p.graphs[0].links[0];
    assert_eq!(l.node.as_deref(), Some("A"));
    assert_eq!(l.target_node.as_deref(), Some("D"));
}

#[gpui::test]
fn empty_canvas_menu_places_note_at_pointer(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "space.sirene",
        r#"{"version":1,"graphs":[
        {"name":"First","language":"markdown","source":"Hello","position":[0,0]}
    ]}"#,
    );
    let (v, c) = open(cx, Document::open(&path));
    let at = v.read_with(c, |v, _| v.frame().center() + point(px(20.), px(110.)));
    c.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    c.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    c.run_until_parked();
    c.simulate_keystrokes("down down down enter");
    c.run_until_parked();
    v.read_with(c, |v, _| {
        assert_eq!(v.board.tiles.len(), 2);
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        let mut pt = v.board.tiles[1].origin;
        pt.y -= crate::board::HEADER;
        let d = camera.map(pt) - at;
        assert!(d.x.abs() < px(1.) && d.y.abs() < px(1.));
    });
    c.simulate_input("New text");
    c.run_until_parked();
    assert_eq!(source(&v, c), "New text");
}

#[gpui::test]
fn backspace_requires_header_selection_and_restores_links(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "delete.sirene",
        r#"{"version":1,"graphs":[
        {"id":1,"name":"Model","language":"mermaid","source":"flowchart LR\nA --> B\n","position":[0,0]},
        {"id":2,"name":"Note","language":"markdown","source":"Hello","position":[490,0],
        "links":[{"target":1,"kind":"annotation"}]}
    ]}"#,
    );
    let (v, c) = open(cx, Document::open(&path));
    let graphs = |c: &mut gpui::VisualTestContext| {
        v.read_with(c, |v, _| v.doc.project.as_ref().unwrap().graphs.clone())
    };
    let header = |c: &mut gpui::VisualTestContext| {
        v.read_with(c, |v, _| {
            let camera = Board::camera(v.frame(), v.zoom, v.pan);
            camera.map(v.board.tiles[0].origin) + point(px(32.), px(-15.)) * v.zoom
        })
    };
    let original = graphs(c);
    let at = header(c);
    c.simulate_click(at, Modifiers::none());
    c.simulate_keystrokes("escape backspace");
    assert_eq!(graphs(c), original);
    c.simulate_click(at, Modifiers::none());
    c.simulate_keystrokes("backspace");
    c.run_until_parked();
    let remaining = graphs(c);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].name, "Note");
    assert!(remaining[0].links.is_empty());
    let at = header(c);
    c.simulate_click(at, Modifiers::none());
    c.simulate_keystrokes("backspace");
    assert_eq!(graphs(c), remaining);
    c.dispatch_action(crate::Undo);
    c.run_until_parked();
    assert_eq!(graphs(c), original);
    assert_eq!(
        v.read_with(c, |v, _| (
            v.future.len(),
            v.doc.project.as_ref().unwrap().active
        )),
        (1, 0)
    );
    c.dispatch_action(crate::Redo);
    c.run_until_parked();
    assert_eq!(graphs(c), remaining);
}

#[gpui::test]
fn double_click_tile_edits_only_its_title(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "titles.sirene",
        r#"{"version":1,"graphs":[
        {"name":"Model","language":"mermaid","source":"flowchart LR\nA --> B\n","position":[0,0]},
        {"name":"Note","language":"markdown","source":"Hello","position":[490,0]}
    ]}"#,
    );
    let (v, c) = open(cx, Document::open(&path));
    for (index, original) in [(0, "Model"), (1, "Note")] {
        let title = v.read_with(c, |v, _| {
            let camera = Board::camera(v.frame(), v.zoom, v.pan);
            camera.map(v.board.tiles[index].origin) + point(px(32.), px(-15.)) * v.zoom
        });
        let name = |c: &mut gpui::VisualTestContext| {
            v.read_with(c, |v, _| {
                v.doc.project.as_ref().unwrap().graphs[index].name.clone()
            })
        };
        super::drawing::double_click(c, title);
        assert!(v.read_with(c, |v, _| v.label.is_some()));
        let before = source(&v, c);
        c.simulate_input("取消");
        c.simulate_keystrokes("escape");
        c.run_until_parked();
        assert_eq!(name(c), original);
        super::drawing::double_click(c, title);
        c.simulate_input("新标题");
        c.simulate_keystrokes("enter");
        c.run_until_parked();
        assert_eq!(name(c), "新标题");
        assert_eq!(source(&v, c), before);
        c.dispatch_action(crate::Undo);
        c.run_until_parked();
        assert_eq!(name(c), original);
    }
    let [a, b] = v.read_with(c, |v, _| {
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        [0, 1].map(|i| camera.map(v.board.tiles[i].origin) + point(px(32.), px(-15.)) * v.zoom)
    });
    super::drawing::double_click(c, a);
    c.simulate_input("修改标题");
    c.simulate_click(b, Modifiers::none());
    c.run_until_parked();
    v.read_with(c, |v, _| {
        let p = v.doc.project.as_ref().unwrap();
        assert_eq!(p.active, 1);
        assert_eq!(p.graphs[0].name, "修改标题");
        assert_eq!(p.graphs[1].name, "Note");
    });
    super::drawing::double_click(c, b);
    c.simulate_input("笔记标题");
    c.dispatch_action(Save);
    c.run_until_parked();
    let saved = Document::open(&path).project.unwrap();
    assert_eq!(saved.graphs[1].name, "笔记标题");
    assert_eq!(saved.graphs[1].source, "Hello");
}

#[gpui::test]
fn create_workspace_opens_fresh_folder_and_keeps_existing_files(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("My Workspace");
    let (v, c) = open(cx, Document::untitled());
    c.update(|w, _| w.activate_window());
    c.dispatch_action(crate::NewWorkspace);
    c.run_until_parked();
    let dest = root.clone();
    cx.simulate_new_path_selection(move |_| Some(dest));
    c.run_until_parked();
    let manifest = root.join("project.sirene");
    assert!(root.join("notes").is_dir() && root.join("assets").is_dir());
    v.read_with(c, |v, _| {
        assert_eq!(v.doc.path.as_ref(), Some(&manifest));
        let project = v.doc.project.as_ref().unwrap();
        assert!(project.folder());
        assert_eq!(project.graphs.len(), 1);
        let file = root.join(project.graphs[0].file.as_ref().unwrap());
        assert!(file.starts_with(root.join("diagrams")));
        assert_eq!(
            std::fs::read_to_string(file).unwrap(),
            crate::document::STARTER
        );
        assert!(!v.doc.is_edited());
    });
    let before = std::fs::read(&manifest).unwrap();
    assert!(crate::workspace::create(root, true).is_err());
    assert_eq!(std::fs::read(manifest).unwrap(), before);
}

#[gpui::test]
fn create_project_is_independent_of_unsaved_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Research.v2");
    let mut doc = Document::untitled();
    let draft = "flowchart LR\nOriginal --> Unsaved\n";
    doc.set_source(draft.to_owned());
    let (v, c) = open(cx, doc);
    c.update(|w, _| w.activate_window());
    c.dispatch_action(crate::NewProject);
    c.run_until_parked();
    cx.simulate_new_path_selection(|_| None);
    c.run_until_parked();
    assert_eq!(source(&v, c), draft);
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    c.dispatch_action(crate::NewProject);
    c.run_until_parked();
    cx.simulate_new_path_selection(move |_| Some(path));
    c.run_until_parked();
    assert_eq!(source(&v, c), draft);
    assert!(v.read_with(c, |v, _| v.doc.is_edited()));
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    let path = dir.path().join("Research.v2.sirene");
    let doc = Document::open(&path);
    assert!(!doc.project.as_ref().unwrap().folder());
    assert_eq!(doc.source, crate::document::STARTER);
    let old = write(dir.path(), "existing.sirene", "keep");
    assert!(crate::workspace::create(old.clone(), false).is_err());
    assert_eq!(std::fs::read_to_string(old).unwrap(), "keep");
}

#[gpui::test]
fn new_directory_organizes_workspace_and_packed_project(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("workspace");
    let path = crate::workspace::create(root.clone(), true).unwrap();
    let (v, c) = open(cx, Document::open(&path));
    let pick = |c: &mut gpui::VisualTestContext, id: &'static str, keys: &str| {
        let at = c
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        c.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        c.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        c.run_until_parked();
        c.simulate_keystrokes(keys);
        c.run_until_parked();
    };
    c.dispatch_action(crate::NewDirectory);
    c.run_until_parked();
    c.simulate_input("../outside");
    c.simulate_keystrokes("enter escape");
    c.run_until_parked();
    assert!(!v.read_with(c, |v, _| v.doc.is_edited()));
    canvas_click(c, "new-directory");
    c.simulate_input("论文");
    c.simulate_keystrokes("enter");
    c.run_until_parked();
    assert!(v.read_with(c, |v, _| v.doc.is_edited()));
    pick(c, "directory-论文", "down down down down enter");
    c.simulate_input("方法");
    c.simulate_keystrokes("enter");
    c.run_until_parked();
    pick(c, "directory-论文/方法", "down down down enter");
    c.simulate_input("hello");
    c.run_until_parked();
    assert_eq!(source(&v, c), "hello");
    canvas_click(c, "directory-论文");
    assert!(c.debug_bounds("directory-论文/方法").is_none());
    canvas_click(c, "directory-论文");
    canvas_click(c, "project-row-0");
    pick(c, "directory-论文", "down down down down down enter");
    c.dispatch_action(Save);
    c.run_until_parked();
    assert!(!v.read_with(c, |v, _| v.doc.is_edited()));
    let mut doc = Document::open(&path);
    let p = doc.project.as_ref().unwrap();
    assert_eq!(p.graphs[0].directory(), "论文");
    assert_eq!(p.graphs[1].directory(), "论文/方法");
    for g in &p.graphs {
        assert!(root.join(g.file.as_ref().unwrap()).is_file());
    }
    let packed = tmp.path().join("packed.sirene");
    doc.save_as(packed.clone()).unwrap();
    let (other, c) = open_another(cx, Document::open(&packed));
    c.dispatch_action(crate::NewDirectory);
    c.run_until_parked();
    c.simulate_input("empty");
    c.simulate_keystrokes("enter");
    c.run_until_parked();
    c.dispatch_action(Save);
    c.run_until_parked();
    assert!(!other.read_with(c, |v, _| v.doc.is_edited()));
    let p = Document::open(&packed).project.unwrap();
    assert!(p.directories.contains("empty"));
    assert_eq!(p.graphs[1].source, "hello");
    assert_eq!(p.graphs[1].directory(), "论文/方法");
}

#[cfg(unix)]
#[test]
fn nested_directory_rejects_symlink_on_save() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let path = crate::workspace::create(root.clone(), true).unwrap();
    let mut doc = Document::open(&path);
    let p = doc.project.as_mut().unwrap();
    p.directories.insert("group".into());
    p.directories.insert("group/inner".into());
    p.graphs[0].file = Some("diagrams/group/inner/model.mmd".into());
    std::os::unix::fs::symlink(tmp.path(), root.join("diagrams/group")).unwrap();
    assert!(doc.save().is_err());
    assert!(!tmp.path().join("inner").exists());
}

#[gpui::test]
fn new_and_templates_join_the_current_canvas(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    for folder in [false, true] {
        let root = tmp
            .path()
            .join(if folder { "board" } else { "board.sirene" });
        let path = crate::workspace::create(root.clone(), folder).unwrap();
        let mut doc = Document::open(&path);
        let p = doc.project.as_mut().unwrap();
        p.directories.insert("论文".into());
        p.graphs[0].file = None;
        p.assign_in(None, Some((0, "论文")));
        doc.set_source("flowchart LR\nOriginal --> Unsaved\n".into());
        let (v, c) = if folder {
            open_another(cx, doc)
        } else {
            open(cx, doc)
        };
        let count = cx.windows().len();
        if folder {
            c.dispatch_action(crate::ToggleCanvasFullscreen);
            c.run_until_parked();
        }
        c.simulate_keystrokes(secondary!("n"));
        c.run_until_parked();
        assert_eq!(v.read_with(c, |v, _| v.board.tiles.len()), 2);
        if folder {
            assert!(c.debug_bounds("exit-canvas").is_some());
            c.simulate_keystrokes("escape");
        } else {
            c.simulate_keystrokes("enter");
        }
        c.run_until_parked();
        for (_, source) in [
            crate::starters::MERMAID[1],
            crate::starters::PLANTUML[0],
            crate::starters::DOT,
        ] {
            c.dispatch_action(crate::NewDiagram { source });
            c.run_until_parked();
            c.simulate_keystrokes("enter");
            c.run_until_parked();
            assert_eq!(v.read_with(c, |v, _| v.doc.source.clone()), source);
        }
        c.dispatch_action(crate::NewCard);
        c.run_until_parked();
        assert_eq!(cx.windows().len(), count);
        v.read_with(c, |v, _| {
            assert_eq!(v.doc.path.as_ref(), Some(&path));
            assert_eq!(v.board.tiles.len(), 6);
            assert!(v.doc.is_edited());
        });
        c.dispatch_action(Save);
        c.run_until_parked();
        let p = Document::open(&path).project.unwrap();
        assert!(p.graphs[0].source.contains("Unsaved"));
        assert_eq!(p.graphs[1].source, crate::document::STARTER);
        assert_eq!(p.graphs.len(), 6);
        for (g, ext) in p
            .graphs
            .iter()
            .zip(["mmd", "mmd", "mmd", "puml", "dot", "md"])
        {
            assert_eq!(g.directory(), "论文");
            let file = g.file.as_ref().unwrap();
            assert!(file.ends_with(&format!(".{ext}")));
            if folder {
                assert!(root.join(file).is_file());
            }
        }
    }
}

#[gpui::test]
fn new_project_and_workspace_reuse_the_project_window(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let original = crate::workspace::create(tmp.path().join("original"), false).unwrap();
    let mut doc = Document::open(&original);
    doc.set_source("flowchart LR\nA --> Edited\n".into());
    let (v, c) = open(cx, doc);
    let dest = tmp.path().join("other.sirene");
    for answer in ["Cancel", "Save"] {
        c.dispatch_action(crate::NewProject);
        c.run_until_parked();
        let chosen = dest.clone();
        cx.simulate_new_path_selection(move |_| Some(chosen));
        c.run_until_parked();
        cx.simulate_prompt_answer(answer);
        c.run_until_parked();
        if answer == "Cancel" {
            assert!(!dest.exists());
            assert!(source(&v, c).contains("Edited"));
        }
    }
    assert!(Document::open(&original).source.contains("Edited"));
    assert_eq!(v.read_with(c, |v, _| v.doc.path.clone()), Some(dest));
    c.dispatch_action(crate::NewWorkspace);
    c.run_until_parked();
    let folder = tmp.path().join("folder");
    let chosen = folder.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    c.run_until_parked();
    assert_eq!(
        v.read_with(c, |v, _| v.doc.path.clone()),
        Some(folder.join("project.sirene"))
    );
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn template_popups_use_the_clicked_destination(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let path = crate::workspace::create(tmp.path().join("test"), true).unwrap();
    let mut doc = Document::open(&path);
    doc.project
        .as_mut()
        .unwrap()
        .directories
        .insert("Research".into());
    let (v, c) = open(cx, doc);
    let pick = |c: &mut gpui::VisualTestContext, id: &'static str, keys: &str| {
        let at = c.debug_bounds(id).unwrap().center();
        c.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        c.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        c.run_until_parked();
        c.simulate_keystrokes(keys);
        c.run_until_parked();
        c.simulate_keystrokes("enter");
        c.run_until_parked();
    };
    // New Diagram > Sequence
    pick(c, "directory-Research", "down down enter down enter");
    assert_eq!(source(&v, c), crate::starters::MERMAID[1].1);
    // New Diagram > Graphviz DOT, even with a nested diagram active.
    pick(c, "project-root", "down down enter up enter");
    assert_eq!(source(&v, c), crate::starters::DOT.1);
    // New Diagram > PlantUML > first example on a non-active row.
    pick(
        c,
        "project-row-1",
        "down down down down down enter up up enter enter",
    );
    assert_eq!(source(&v, c), crate::starters::PLANTUML[0].1);
    c.dispatch_action(Save);
    c.run_until_parked();
    let p = Document::open(&path).project.unwrap();
    assert_eq!(p.graphs.len(), 4);
    assert_eq!(p.graphs[1].directory(), "Research");
    assert_eq!(p.graphs[2].directory(), "");
    assert_eq!(p.graphs[3].directory(), "Research");
    assert!(p.graphs[3].file.as_ref().unwrap().ends_with(".puml"));
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn canvas_template_and_project_actions_stay_in_the_window(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let path = crate::workspace::create(tmp.path().join("canvas"), false).unwrap();
    let (v, c) = open(cx, Document::open(&path));
    let at = v.read_with(c, |v, _| v.frame().center() + point(px(180.), px(140.)));
    c.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    c.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    c.run_until_parked();
    c.simulate_keystrokes("down down enter up enter");
    c.run_until_parked();
    assert_eq!(source(&v, c), crate::starters::DOT.1);
    v.read_with(c, |v, _| {
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        let mut pt = v.board.tiles[1].origin;
        pt.y -= crate::board::HEADER;
        let d = camera.map(pt) - at;
        assert!(d.x.abs() < px(1.) && d.y.abs() < px(1.));
    });
    c.dispatch_action(crate::DuplicateDiagram);
    c.run_until_parked();
    c.simulate_keystrokes("enter");
    c.run_until_parked();
    c.dispatch_action(crate::RenameDiagram);
    c.run_until_parked();
    c.simulate_input("Branch");
    c.simulate_keystrokes("enter");
    c.run_until_parked();
    v.read_with(c, |v, _| {
        let p = v.doc.project.as_ref().unwrap();
        assert_eq!(p.graphs[2].name, "Branch");
        assert_eq!(p.graphs[2].source, p.graphs[1].source);
    });
    c.dispatch_action(crate::DeleteDiagram);
    c.run_until_parked();
    c.simulate_prompt_answer("Delete");
    c.run_until_parked();
    assert_eq!(v.read_with(c, |v, _| v.board.tiles.len()), 2);
    assert_eq!(cx.windows().len(), 1);
}

fn batch_fixture(dir: &std::path::Path) -> Document {
    Document::open(&write(
        dir,
        "batch.sirene",
        r#"{"version":1,"graphs":[
      {"id":1,"name":"A","language":"mermaid","source":"flowchart LR\nQ[SelectedModel] --> B\n","position":[0,0],"links":[{"target":3,"kind":"reference"}]},
      {"id":2,"name":"A","language":"markdown","source":"IncludedNote","width":200,"position":[400,40],"links":[{"target":1,"kind":"annotation"}]},
      {"id":3,"name":"Outside","language":"mermaid","source":"flowchart LR\nZ[ExcludedModel]\n","position":[0,310],"links":[{"target":2,"kind":"reference"}]}
    ]}"#,
    ))
}

#[gpui::test]
fn batch_selection_exports_only_internal_links_and_writes_unique_files(cx: &mut TestAppContext) {
    use crate::export::Format;
    let dir = tempfile::tempdir().unwrap();
    let (v, c) = open(cx, batch_fixture(dir.path()));
    let [a, b] = v.read_with(c, |v, _| {
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        [0, 1].map(|i| camera.map(v.board.tiles[i].origin) + point(px(25.), px(-15.)) * v.zoom)
    });
    let shift = Modifiers {
        shift: true,
        ..Modifiers::none()
    };
    c.simulate_click(a, Modifiers::none());
    c.simulate_click(b, shift);
    assert_eq!(v.read_with(c, |v, _| v.tiles_selected.len()), 2);
    c.simulate_click(b, shift);
    assert_eq!(v.read_with(c, |v, _| v.tiles_selected.len()), 1);
    c.simulate_click(b, shift);
    v.update_in(c, |v, w, cx| {
        assert!(v.project_press(a, true, w, cx));
        assert_eq!(v.tiles_selected.len(), 2);
        let all = v.selection_scene(w).unwrap();
        assert!(all.height < 310.);
        let titles=|scene:&sirene_core::scene::Scene|scene.elements.iter().filter(|e|matches!(&e.primitive,sirene_core::scene::Primitive::Text{text,..} if text=="A")).count();
        assert_eq!(titles(&all),2);
        assert!(!sirene_core::scene::svg::write(&all).contains("⠿"));
        v.selection_options.omit_links = true;
        let plain = v.selection_scene(w).unwrap();
        assert_eq!(plain.elements.len() + 1, all.elements.len());
        v.selection_options.omit_notes = true;
        v.selection_options.transparent = Some(true);
        let just = v.selection_scene(w).unwrap();
        assert_eq!(just.background.a, 0);
        assert!(just.width < plain.width);
        assert_eq!(titles(&just),0);
        assert_eq!(just.height,v.board.tiles[0].scene.height+32.);
        v.tiles_selected.remove(&1);
        assert_eq!(v.selection_scene(w).unwrap(),just);
        v.tiles_selected.insert(1);
        v.selection_options = Default::default();
        assert!(!v.doc.is_edited());
    });
    c.dispatch_action(crate::ExportSvg);
    c.run_until_parked();
    let out = dir.path().join("group.svg");
    let dest = out.clone();
    cx.simulate_new_path_selection(move |_| Some(dest));
    c.run_until_parked();
    let svg = std::fs::read_to_string(out).unwrap();
    assert!(
        svg.contains("SelectedModel")
            && svg.contains("IncludedNote")
            && !svg.contains("ExcludedModel")
    );
    assert!(svg.contains("stroke-dasharray"));
    c.dispatch_action(crate::CopyImage);
    c.run_until_parked();
    assert!(matches!(
        c.read_from_clipboard().unwrap().entries(),
        [gpui::ClipboardEntry::Image(_)]
    ));
    let old = write(dir.path(), "A.svg", "keep");
    for format in [Format::Svg, Format::Png] {
        v.update_in(c, |v, w, cx| v.export_tiles_separately(format, w, cx));
        c.run_until_parked();
        let dest = dir.path().to_owned();
        cx.simulate_path_prompt_response(move |_| Some(vec![dest]));
        c.run_until_parked();
    }
    assert_eq!(std::fs::read_to_string(old).unwrap(), "keep");
    for (name, label) in [("A-2.svg", "SelectedModel"), ("A-3.svg", "IncludedNote")] {
        let file = std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert!(file.contains(label));
        assert!(!file.contains(">A</text>"));
    }
    for name in ["A.png", "A-2.png"] {
        assert!(
            std::fs::read(dir.path().join(name))
                .unwrap()
                .starts_with(b"\x89PNG")
        );
    }
}

#[gpui::test]
fn batch_box_drag_layout_duplicate_delete_and_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (v, c) = open(cx, batch_fixture(dir.path()));
    let graphs = |c: &mut gpui::VisualTestContext| {
        v.read_with(c, |v, _| v.doc.project.as_ref().unwrap().graphs.clone())
    };
    let original = graphs(c);
    let [a, b, h] = v.read_with(c, |v, _| {
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        [(-7., -37.), (500., 80.), (25., -15.)]
            .map(|(x, y)| camera.map(sirene_core::scene::Pt::new(x, y)))
    });
    let shift = Modifiers {
        shift: true,
        ..Modifiers::none()
    };
    c.simulate_mouse_down(a, MouseButton::Left, shift);
    c.simulate_mouse_move(b, MouseButton::Left, shift);
    c.simulate_mouse_up(b, MouseButton::Left, shift);
    c.run_until_parked();
    assert_eq!(v.read_with(c, |v, _| v.tiles_selected.len()), 2);
    let dest = h + point(px(12.), px(15.));
    c.simulate_mouse_down(h, MouseButton::Left, Modifiers::none());
    c.simulate_mouse_move(dest, MouseButton::Left, Modifiers::none());
    c.simulate_mouse_up(dest, MouseButton::Left, Modifiers::none());
    c.run_until_parked();
    let moved = graphs(c);
    assert_ne!(moved[0].position, original[0].position);
    assert_eq!(moved[2], original[2]);
    assert!((moved[1].position[0] - moved[0].position[0] - 400.).abs() < 0.01);
    c.dispatch_action(crate::Undo);
    assert_eq!(graphs(c), original);
    for align in [None, Some(true), Some(false)] {
        v.update_in(c, |v, w, cx| v.arrange_selection(align, w, cx));
        let arranged = graphs(c);
        assert_eq!(arranged[2], original[2]);
        assert_ne!(arranged, original);
        c.dispatch_action(crate::Undo);
        assert_eq!(graphs(c), original);
    }
    v.update_in(c, |v, w, cx| v.change_objects(true, w, cx));
    let copies = graphs(c);
    assert_eq!(copies.len(), 5);
    assert_eq!(copies[4].links[0].target, copies[3].id.unwrap());
    assert!(copies[3].links.is_empty());
    c.dispatch_action(crate::Undo);
    assert_eq!(graphs(c), original);
    c.dispatch_action(crate::Redo);
    assert_eq!(graphs(c), copies);
    c.simulate_keystrokes("backspace");
    c.run_until_parked();
    assert_eq!(graphs(c), original);
    c.dispatch_action(crate::Undo);
    assert_eq!(graphs(c), copies);
    v.update_in(c, |v, w, cx| {
        v.tiles_selected = (0..5).collect();
        v.delete_selection(w, cx);
        assert_eq!(v.board.tiles.len(), 5);
        v.tiles_selected = [0, 1].into_iter().collect();
        v.delete_selection(w, cx);
    });
    assert!(graphs(c)[0].links.is_empty());
    c.dispatch_action(crate::Undo);
    assert_eq!(graphs(c), copies);
}

#[gpui::test]
fn batch_popup_exports_png_and_escape_clears_selection(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (v, c) = open(cx, batch_fixture(dir.path()));
    let [a, b] = v.read_with(c, |v, _| {
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        [0, 1].map(|i| camera.map(v.board.tiles[i].origin) + point(px(25.), px(-15.)) * v.zoom)
    });
    let shift = Modifiers {
        shift: true,
        ..Modifiers::none()
    };
    c.simulate_click(a, shift);
    c.simulate_click(b, shift);
    c.run_until_parked();
    assert!(c.debug_bounds("selection-png").is_some());
    c.simulate_mouse_down(b, MouseButton::Right, Modifiers::none());
    c.simulate_mouse_up(b, MouseButton::Right, Modifiers::none());
    c.run_until_parked();
    c.simulate_keystrokes("down enter enter");
    c.run_until_parked();
    assert!(cx.did_prompt_for_new_path());
    let path = dir.path().join("batch.png");
    let dest = path.clone();
    cx.simulate_new_path_selection(move |_| Some(dest));
    c.run_until_parked();
    assert!(std::fs::read(path).unwrap().starts_with(b"\x89PNG"));
    c.simulate_keystrokes("escape");
    c.run_until_parked();
    assert!(v.read_with(c, |v, _| v.tiles_selected.is_empty()));
}

#[gpui::test]
fn reconnect_selected_project_link_at_either_end(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (v, c) = open(cx, batch_fixture(dir.path()));
    let graphs = |c: &mut gpui::VisualTestContext| {
        v.read_with(c, |v, _| v.doc.project.as_ref().unwrap().graphs.clone())
    };
    let original = graphs(c);
    let (node, header) = v.update(c, |v, cx| {
        v.wire = Some((1, 0));
        cx.notify();
        let camera = Board::camera(v.frame(), v.zoom, v.pan);
        let tile = &v.board.tiles[2];
        let (a, b) = tile
            .scene
            .bounds(sirene_core::scene::Owner::Node(0))
            .unwrap();
        let node =
            camera.map(tile.origin) + point(px((a.x + b.x) * 0.5), px((a.y + b.y) * 0.5)) * v.zoom;
        let header = camera.map(v.board.tiles[0].origin) + point(px(25.), px(-15.)) * v.zoom;
        (node, header)
    });
    c.run_until_parked();
    let handles = |c: &mut gpui::VisualTestContext| {
        v.update_in(c, |v, w, _| v.connection_handles(w).unwrap())
    };
    let [a, b] = handles(c);
    drag_link(c, b, header);
    assert_eq!(graphs(c), original);
    drag_link(c, a, node);
    let first = graphs(c);
    assert!(first[1].links.is_empty());
    assert_eq!(first[2].links[1].node.as_deref(), Some("Z"));
    assert_eq!(first[2].links[1].target, 1);
    assert_eq!(first[2].links[1].kind, "annotation");
    let end = handles(c)[1];
    let note = v.read_with(c, |v, _| {
        Board::camera(v.frame(), v.zoom, v.pan).map(v.board.tiles[1].origin)
            + point(px(30.), px(10.)) * v.zoom
    });
    drag_link(c, end, note);
    let second = graphs(c);
    assert_eq!(second[2].links[1].target, 2);
    assert_eq!(second[2].links[1].node.as_deref(), Some("Z"));
    c.dispatch_action(crate::Undo);
    assert_eq!(graphs(c), first);
    c.dispatch_action(crate::Undo);
    assert_eq!(graphs(c), original);
    c.dispatch_action(crate::Redo);
    assert_eq!(graphs(c), first);
}

#[gpui::test]
fn reconnect_flowchart_by_dragging_handles(cx: &mut TestAppContext) {
    use crate::drawing::Item;
    let src = "flowchart LR\nA[Alpha] --> B[Beta]\nC[Gamma]\nD[Delta]\n";
    let (v, c) = open(cx, Document::from_source(None, src.to_owned()));
    let center = |c: &mut gpui::VisualTestContext, item: Item| {
        v.update_in(c, |v, w, _| v.item_center(&item, w).unwrap())
    };
    let edge = center(c, Item::Edge(0));
    c.simulate_click(edge, Modifiers::none());
    c.run_until_parked();
    let handles = |c: &mut gpui::VisualTestContext| {
        v.update_in(c, |v, w, _| v.connection_handles(w).unwrap())
    };
    let [a, b] = handles(c);
    let target = center(c, Item::Node("C".into()));
    c.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
    c.simulate_mouse_move(target, MouseButton::Left, Modifiers::none());
    c.simulate_keystrokes("escape");
    c.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    assert_eq!(source(&v, c), src);
    c.simulate_click(edge, Modifiers::none());
    drag_link(c, b, target);
    let first = source(&v, c);
    assert!(first.contains("A[Alpha] --> C"), "{first}");
    assert!(first.contains("B[Beta]"));
    let start = handles(c)[0];
    let next = center(c, Item::Node("D".into()));
    drag_link(c, start, next);
    let second = source(&v, c);
    assert!(second.contains("D --> C"), "{second}");
    c.dispatch_action(crate::Undo);
    assert_eq!(source(&v, c), first);
    c.dispatch_action(crate::Undo);
    assert_eq!(source(&v, c), src);
    c.dispatch_action(crate::Redo);
    assert_eq!(source(&v, c), first);
}
