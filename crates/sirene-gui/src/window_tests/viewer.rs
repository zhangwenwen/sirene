//! The window's drawing in gpui's headless test platform (GUISHE-*).

use super::common;

use crate::document::Document;
use crate::viewer::{MAX_ZOOM, MIN_ZOOM, POLL};
use crate::{ActualSize, CloseWindow, FitWindow, Reload, ToggleSource};
use common::{SECONDARY, open, texts, write};
use gpui::{
    Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, VisualTestContext, point, px,
};
use sirene_core::scene::{Primitive, Segment, Theme};

#[gpui::test]
fn shows_a_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "a.mmd", "flowchart LR\nA[Alpha] --> B[Beta]\n");
    let (viewer, cx) = open(cx, Document::open(&path));
    assert_eq!(cx.window_title().as_deref(), Some("a.mmd"));
    assert_eq!(texts(&viewer, cx), ["Alpha", "Beta"]);
    viewer.read_with(cx, |v, _| {
        assert_eq!(v.status(), "a.mmd");
        assert_eq!(v.theme(), Theme::LIGHT);
    });
}

#[gpui::test]
fn new_documents_start_with_a_flowchart(cx: &mut TestAppContext) {
    let (viewer, cx) = open(cx, Document::untitled());
    assert_eq!(cx.window_title().as_deref(), Some("Untitled"));
    assert_eq!(texts(&viewer, cx), ["A", "B"]);
}

#[gpui::test]
fn reloads_when_the_file_changes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "a.mmd", "flowchart LR\nA --> B\n");
    let (viewer, cx) = open(cx, Document::open(&path));
    write(dir.path(), "a.mmd", "flowchart LR\nA --> B --> C\n");
    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
    assert_eq!(texts(&viewer, cx), ["A", "B", "C"]);

    write(dir.path(), "a.mmd", "flowchart LR\nlinkStyle 4 color:red\n");
    cx.dispatch_action(Reload);
    cx.run_until_parked();
    let status = viewer.read_with(cx, |v, _| v.status());
    assert!(status.starts_with("2:11: error: "), "{status}");
}

/// A click on a problem in the status bar puts the source pane's cursor there, showing the
/// pane (GUISHE-7).
#[gpui::test]
fn the_status_bar_shows_its_problem(cx: &mut TestAppContext) {
    let src = "flowchart TD\n    A --> B\n    B --> C{Ok?\n";
    let (viewer, cx) = open(cx, Document::from_source(None, src.into()));
    cx.dispatch_action(ToggleSource);
    let start = viewer.read_with(cx, |v, _| {
        assert!(!v.show_source);
        let p = v.doc.status_problem().expect("an error");
        assert_eq!(p.severity, sirene_core::Severity::Error);
        p.range.start
    });
    let status = cx.debug_bounds("status").expect("the status is drawn");
    cx.simulate_click(
        status.origin + point(px(20.0), px(10.0)),
        Default::default(),
    );
    cx.run_until_parked();
    cx.update(|window, cx| {
        let v = viewer.read(cx);
        assert!(v.show_source);
        let editor = v.source.read(cx);
        assert_eq!(editor.cursor(), start);
        assert!(gpui::Focusable::focus_handle(editor, cx).is_focused(window));
    });

    // A status without a problem has nothing to show.
    viewer.update_in(cx, |v, window, cx| {
        v.set_document(
            Document::from_source(None, "flowchart TD\n    A --> B\n".into()),
            window,
            cx,
        );
        assert!(v.doc.status_problem().is_none());
    });
}

#[gpui::test]
fn zoom_keys(cx: &mut TestAppContext) {
    let (viewer, cx) = open(cx, Document::from_source(None, "flowchart\nA\n".into()));
    let zoom = |cx: &mut VisualTestContext| viewer.read_with(cx, |v, _| v.zoom);
    cx.simulate_keystrokes(&format!("{SECONDARY}-="));
    assert_eq!(zoom(cx), 1.25);
    cx.simulate_keystrokes(&format!("{SECONDARY}--"));
    cx.simulate_keystrokes(&format!("{SECONDARY}--"));
    assert_eq!(zoom(cx), 0.8);
    cx.simulate_keystrokes(&format!("{SECONDARY}-0"));
    assert_eq!(zoom(cx), 1.0);
    viewer.update(cx, |v, cx| v.set_zoom(100.0, cx));
    assert_eq!(zoom(cx), MAX_ZOOM);
    viewer.update(cx, |v, cx| v.set_zoom(0.0, cx));
    assert_eq!(zoom(cx), MIN_ZOOM);
}

#[gpui::test]
fn scrolling_pans_and_zooms(cx: &mut TestAppContext) {
    let (viewer, cx) = open(cx, Document::from_source(None, "flowchart\nA\n".into()));
    // Over the drawing, which is right of the source pane.
    let scroll = |modifiers| ScrollEvent {
        position: point(px(900.0), px(300.0)),
        delta: ScrollDelta::Pixels(point(px(3.0), px(-40.0))),
        modifiers,
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    };
    cx.simulate_event(scroll(Modifiers::default()));
    viewer.read_with(cx, |v, _| {
        assert_eq!(v.pan, point(px(3.0), px(-40.0)));
        assert_eq!(v.zoom, 1.0);
    });
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_event(scroll(secondary));
    viewer.read_with(cx, |v, _| {
        assert_eq!(v.pan, point(px(3.0), px(-40.0)));
        assert!((v.zoom - 0.2f32.exp()).abs() < 1e-4, "{}", v.zoom);
    });
    cx.dispatch_action(ActualSize);
    viewer.read_with(cx, |v, _| {
        assert_eq!((v.zoom, v.pan), (1.0, Default::default()))
    });
}

#[gpui::test]
fn fit_window(cx: &mut TestAppContext) {
    let chain: Vec<String> = (0..40)
        .map(|i| format!("N{i}[A long node label]"))
        .collect();
    let wide = format!("flowchart LR\n{}\n", chain.join(" --> "));
    let (viewer, cx) = open(cx, Document::from_source(None, wide));
    cx.dispatch_action(FitWindow);
    let (zoom, width) = cx.update(|window, cx| {
        let pane = window.viewport_size().width * 0.6;
        viewer.update(cx, |v, _| (v.zoom, v.scene(window).width / f32::from(pane)))
    });
    assert!(zoom < 1.0, "{zoom}");
    assert!((zoom * width - 1.0).abs() < 0.2, "{zoom} {width}");
}

#[gpui::test]
fn follows_the_appearance(cx: &mut TestAppContext) {
    let (viewer, cx) = open(cx, Document::from_source(None, "flowchart\nA\n".into()));
    viewer.update(cx, |v, cx| v.set_dark(true, cx));
    let background = cx.update(|window, cx| viewer.update(cx, |v, _| v.scene(window).background));
    assert_eq!(background, Theme::DARK.background);
    viewer.update(cx, |v, cx| v.set_dark(true, cx));
    viewer.read_with(cx, |v, _| assert_eq!(v.theme(), Theme::DARK));
    let kit_dark = cx.update(|_, cx| gpui::component::Theme::global(cx).is_dark());
    assert!(kit_dark);
}

/// Arcs, cubic jogs, and dashed strokes all reach the painter.
#[gpui::test]
fn paints_every_segment_kind(cx: &mut TestAppContext) {
    let src = "flowchart LR\nA((round)) -.-> B([pill]) --> C\nA --> D --> C\nA --> E --> F --> C\n";
    let (viewer, cx) = open(cx, Document::from_source(None, src.into()));
    let scene = cx.update(|window, cx| viewer.update(cx, |v, _| v.scene(window)));
    let segments = || {
        scene.elements.iter().flat_map(|e| match &e.primitive {
            Primitive::Path { segments, .. } => segments.as_slice(),
            _ => &[],
        })
    };
    assert!(segments().any(|s| matches!(s, Segment::Arc { .. })));
    assert!(segments().any(|s| matches!(s, Segment::Cubic { .. })));
    assert!(scene.elements.iter().any(|e| matches!(
        &e.primitive,
        Primitive::Path { stroke: Some(s), .. } if s.dash.is_some()
    )));
    cx.dispatch_action(FitWindow);
    cx.run_until_parked();
}

#[gpui::test]
fn close_window(cx: &mut TestAppContext) {
    let (_viewer, vcx) = open(cx, Document::untitled());
    vcx.dispatch_action(CloseWindow);
    vcx.run_until_parked();
    assert!(cx.windows().is_empty());
}

/// Two windows on one file would write over each other's edits.
#[gpui::test]
fn a_file_asked_for_while_it_opens_has_one_window(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.mmd", "flowchart\nA\n");
    let b = write(dir.path(), "b.mmd", "flowchart\nB\n");
    cx.update(|cx| {
        crate::init(cx);
        crate::open_paths(std::slice::from_ref(&a), cx).detach();
        crate::open_paths(&[a.clone(), b, a.clone()], cx).detach();
    });
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);

    // Closed, it opens again.
    for window in cx.windows() {
        window
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    }
    cx.run_until_parked();
    cx.update(|cx| crate::open_paths(&[a], cx).detach());
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn open_windows_for_paths(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.mmd", "flowchart\nA\n");
    cx.update(|cx| {
        crate::init(cx);
        crate::open_paths(&[a.clone(), dir.path().join("missing.mmd")], cx).detach();
    });
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);

    // A file already open, however it is spelled, brings its window forward.
    let same = dir.path().join(".").join("a.mmd");
    cx.update(|cx| crate::open_paths(&[a.clone(), same, a.clone()], cx).detach());
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);

    // Including when a blank window is asked to show it.
    let (viewer, vcx) = open(cx, Document::untitled());
    viewer.update_in(vcx, |v, window, cx| {
        v.show_paths(std::slice::from_ref(&a), window, cx)
    });
    vcx.run_until_parked();
    assert_eq!(cx.windows().len(), 3);
    viewer.read_with(vcx, |v, _| assert!(v.is_blank()));
}

#[gpui::test]
fn pinch_keeps_the_scene_point_under_the_pointer(cx: &mut TestAppContext) {
    let (viewer, cx) = open(
        cx,
        Document::from_source(None, "flowchart LR\nA --> B --> C --> D\n".into()),
    );
    for multi in [false, true] {
        if multi {
            cx.update(|w, cx| {
                viewer.update(cx, |v, cx| {
                    v.set_document(
                        Document::from_source(
                            None,
                            "flowchart TD\nA --> B\nflowchart LR\nX --> Y\n".into(),
                        ),
                        w,
                        cx,
                    )
                })
            });
            cx.run_until_parked();
        }
        let anchor = viewer.update(cx, |v, cx| {
            v.set_zoom(1., cx);
            v.pan += point(px(-18.), px(31.));
            v.frame().center() + point(px(48.), px(-35.))
        });
        cx.run_until_parked();
        let pinch = |position, delta| gpui::PinchEvent {
            position,
            delta,
            phase: TouchPhase::Moved,
            ..Default::default()
        };
        let scene_point = |cx: &mut VisualTestContext| {
            cx.update(|w, cx| {
                viewer.update(cx, |v, _| {
                    let at = v.placement(w);
                    (anchor - at.origin) * (1. / at.zoom)
                })
            })
        };
        let before = scene_point(cx);
        cx.simulate_event(pinch(point(px(10.), anchor.y), 0.5));
        assert_eq!(viewer.read_with(cx, |v, _| v.zoom), 1.);
        for (delta, expected) in [
            (0.5, 1.5),
            (-0.5, 0.75),
            (20., MAX_ZOOM),
            (-0.999, MIN_ZOOM),
            (0., MIN_ZOOM),
        ] {
            cx.simulate_event(pinch(anchor, delta));
            let after = scene_point(cx);
            viewer.read_with(cx, |v, _| {
                assert_eq!(v.zoom, expected);
                assert!(!v.doc.is_edited());
            });
            assert!(
                f32::from(after.x - before.x).abs() < 0.01
                    && f32::from(after.y - before.y).abs() < 0.01,
                "{before:?} -> {after:?}"
            );
        }
    }
}

#[gpui::test]
fn fullscreen_canvas_restores_panels_and_camera(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "full.sirene",
        include_str!("../../../../examples/architecture-diff.sirene"),
    );
    let (v, cx) = open(cx, Document::open(&path));
    let state =
        |cx: &mut VisualTestContext| v.read_with(cx, |v, _| (v.zoom, v.pan, v.drawing_area()));
    let before = state(cx);
    assert!(cx.debug_bounds("project-panel").is_some());
    let at = cx.debug_bounds("fullscreen-canvas").unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|w, _| w.is_fullscreen()));
    assert!(cx.debug_bounds("exit-canvas").is_some());
    assert!(cx.debug_bounds("project-panel").is_none());
    assert!(cx.debug_bounds("shape-0").is_none());
    let area = state(cx).2;
    assert!(area.size.width > before.2.size.width);
    assert!(area.size.height > before.2.size.height);
    v.update(cx, |v, cx| {
        v.set_zoom(1.9, cx);
        v.pan = point(px(90.), px(50.));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!cx.update(|w, _| w.is_fullscreen()));
    assert!(cx.debug_bounds("project-panel").is_some());
    assert_eq!(state(cx), before);
}

#[gpui::test]
fn canvas_mode_respects_native_fullscreen(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "a.mmd", "flowchart LR\nA --> B\n");
    let (viewer, cx) = open(cx, Document::open(&path));
    cx.update(|w, _| w.toggle_fullscreen());
    let shortcut = format!("{SECONDARY}-shift-f");
    cx.simulate_keystrokes(&shortcut);
    cx.run_until_parked();
    let at = cx.debug_bounds("exit-canvas").unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|w, _| w.is_fullscreen()));
    assert!(cx.debug_bounds("fullscreen-canvas").is_some());
    cx.simulate_keystrokes(&shortcut);
    cx.run_until_parked();
    cx.update(|w, _| w.toggle_fullscreen());
    viewer.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("fullscreen-canvas").is_some());
    assert!(!cx.update(|w, _| w.is_fullscreen()));
}

fn welcome(
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<crate::viewer::Viewer>,
    &'static mut VisualTestContext,
) {
    let opening = cx.update(|cx| {
        crate::init(cx);
        crate::open_window(None, cx)
    });
    let (win, viewer) = cx.foreground_executor().block_test(opening).unwrap();
    let c = VisualTestContext::from_window(win, cx).into_mut();
    c.update(|w, _| w.activate_window());
    c.run_until_parked();
    (viewer, c)
}

fn click_welcome(c: &mut VisualTestContext, id: &'static str) {
    let at = c
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .center();
    c.simulate_click(at, Modifiers::none());
    c.run_until_parked();
}

#[gpui::test]
fn welcome_lists_projects_only_and_opens_in_place(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let path = crate::workspace::create(tmp.path().join("Research"), true).unwrap();
    let other = write(tmp.path(), "one.mmd", "flowchart LR\nA --> B");
    let (v, c) = welcome(cx);
    assert_eq!(c.window_title().as_deref(), Some("Sirene"));
    assert!(c.debug_bounds("welcome-empty").is_some());
    cx.update(|cx| {
        crate::note_recent(&path, cx);
        crate::note_recent(&other, cx);
    });
    c.run_until_parked();
    assert!(c.debug_bounds("welcome-recent-1").is_none());
    click_welcome(c, "welcome-recent-0");
    assert!(c.debug_bounds("welcome").is_none());
    assert!(c.debug_bounds("project-panel").is_some());
    assert!(v.read_with(c, |v, _| v.doc.project.as_ref().unwrap().folder()));
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn welcome_cancel_and_create_project(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let (v, c) = welcome(cx);
    click_welcome(c, "welcome-workspace");
    cx.simulate_new_path_selection(|_| None);
    c.run_until_parked();
    assert!(v.read_with(c, |v, _| v.welcome));
    click_welcome(c, "welcome-project");
    let target = tmp.path().join("new.sirene");
    cx.simulate_new_path_selection(move |_| Some(target));
    c.run_until_parked();
    assert_eq!(c.window_title().as_deref(), Some("new.sirene"));
    assert!(v.read_with(c, |v, _| !v.welcome && v.doc.project.is_some()));
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn platform_open_replaces_welcome_and_new_still_opens_scratch(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let path = write(tmp.path(), "a.mmd", "flowchart LR\nA --> B");
    let (v, c) = welcome(cx);
    cx.update(|cx| crate::open_paths(&[path], cx).detach());
    c.run_until_parked();
    assert_eq!(c.window_title().as_deref(), Some("a.mmd"));
    assert_eq!(cx.windows().len(), 1);
    assert!(!v.read_with(c, |v, _| v.welcome));
    c.dispatch_action(crate::New);
    c.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
}

#[gpui::test]
fn missing_recent_keeps_welcome_and_explicit_new_opens_scratch(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let (v, c) = welcome(cx);
    cx.update(|cx| crate::note_recent(&tmp.path().join("missing.sirene"), cx));
    c.run_until_parked();
    click_welcome(c, "welcome-recent-0");
    assert!(v.read_with(c, |v, _| v.welcome && v.status().contains("missing.sirene")));
    c.dispatch_action(crate::New);
    c.run_until_parked();
    assert_eq!(c.window_title().as_deref(), Some("Untitled"));
    assert_eq!(common::source(&v, c), crate::document::STARTER);
    assert_eq!(cx.windows().len(), 1);
}
