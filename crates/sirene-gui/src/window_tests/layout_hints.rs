//! Direction, grouping, keeping together, and moving statements from the drawing (WYSIWY-16).

use super::common;

use crate::document::Document;
use crate::drawing::Item;
use crate::viewer::Viewer;
use crate::{Group, KeepTogether, MoveEarlier, MoveLater, MoveTo, SetDirection, Ungroup};
use common::{open, source};
use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use sirene_core::flowchart::Direction;

fn open_src(
    cx: &mut TestAppContext,
    src: &str,
) -> (Entity<Viewer>, &'static mut VisualTestContext) {
    let (viewer, cx) = open(cx, Document::from_source(None, src.to_owned()));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (viewer, cx)
}

fn node(id: &str) -> Item {
    Item::Node(id.to_owned())
}

fn select(viewer: &Entity<Viewer>, cx: &mut VisualTestContext, items: Vec<Item>) {
    viewer.update(cx, |v, cx| v.select(items, cx));
}

fn selection(viewer: &Entity<Viewer>, cx: &mut VisualTestContext) -> Vec<Item> {
    viewer.read_with(cx, |v, _| v.selection.clone())
}

fn center(viewer: &Entity<Viewer>, cx: &mut VisualTestContext, item: &Item) -> Point<Pixels> {
    cx.update(|window, cx| viewer.update(cx, |v, _| v.item_center(item, window)))
        .expect("item is drawn")
}

/// A point inside subgraph `id`, just in from its top left corner.
fn corner(viewer: &Entity<Viewer>, cx: &mut VisualTestContext, id: &str) -> Point<Pixels> {
    let (lo, _) = cx
        .update(|window, cx| viewer.update(cx, |v, _| v.subgraph_bounds(id, window)))
        .expect("subgraph is drawn");
    lo + point(px(4.0), px(4.0))
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn double_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    for count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
        });
    }
    cx.run_until_parked();
}

/// Right-clicks at `at` and types `keys` into the menu.
fn pick(cx: &mut VisualTestContext, at: Point<Pixels>, keys: &str) {
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn close_label(viewer: &Entity<Viewer>, cx: &mut VisualTestContext) {
    viewer.update_in(cx, |v, window, cx| v.cancel_label(window, cx));
}

const SUB: &str = "flowchart TD\n    A --> B\n    subgraph s [S]\n        C\n    end\n";

#[gpui::test]
fn directions(cx: &mut TestAppContext) {
    let (viewer, cx) = open_src(cx, SUB);
    cx.dispatch_action(SetDirection {
        direction: Direction::LeftRight,
        subgraph: None,
    });
    cx.dispatch_action(SetDirection {
        direction: Direction::RightLeft,
        subgraph: Some("s".into()),
    });
    // Already so: nothing changes.
    cx.dispatch_action(SetDirection {
        direction: Direction::RightLeft,
        subgraph: Some("s".into()),
    });
    assert_eq!(
        source(&viewer, cx),
        "flowchart LR\n    A --> B\n    subgraph s [S]\n        direction RL\n        C\n    end\n"
    );

    // From the menus: empty space, then the subgraph.
    let area = viewer.read_with(cx, |v, _| v.drawing_area());
    let empty = area.origin + point(px(5.0), area.size.height - px(5.0));
    // Add Node, Direction > Top to Bottom.
    pick(cx, empty, "down down enter enter");
    assert!(source(&viewer, cx).starts_with("flowchart TD\n"));
    let s = corner(&viewer, cx, "s");
    // Add Node, Direction > Top to Bottom, Left to Right.
    pick(cx, s, "down down enter down enter");
    assert!(source(&viewer, cx).contains("        direction LR\n"));
    assert_eq!(
        viewer.read_with(cx, |v, _| v.menu_subgraph.clone()),
        Some("s".into())
    );
}

#[gpui::test]
fn grouping_and_ungrouping(cx: &mut TestAppContext) {
    let (viewer, cx) = open_src(cx, "flowchart TD\n    A --> B\n    B --> C\n");
    select(&viewer, cx, vec![node("A"), node("B")]);
    cx.dispatch_action(Group);
    let grouped = "flowchart TD\n    A --> B\n    B --> C\n    subgraph group1 [Group]\n        A\n        B\n    end\n";
    assert_eq!(source(&viewer, cx), grouped);
    // An edge cannot be grouped, and selecting none groups nothing.
    select(&viewer, cx, vec![Item::Edge(0)]);
    cx.dispatch_action(Group);
    assert_eq!(source(&viewer, cx), grouped);

    cx.dispatch_action(Ungroup {
        id: "group1".into(),
    });
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    A --> B\n    B --> C\n    A\n    B\n"
    );

    // From the subgraph's menu: Add Node, Direction, Ungroup.
    let (viewer, cx) = open_src(cx, grouped);
    let g = corner(&viewer, cx, "group1");
    pick(cx, g, "down down down enter");
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    A --> B\n    B --> C\n    A\n    B\n"
    );
}

#[gpui::test]
fn keeping_together_and_moving_in(cx: &mut TestAppContext) {
    let (viewer, cx) = open_src(cx, SUB);
    select(&viewer, cx, vec![node("A"), node("C")]);
    cx.dispatch_action(KeepTogether);
    assert!(source(&viewer, cx).ends_with("    end\n    A ~~~ C\n"));
    // Two nodes only.
    select(&viewer, cx, vec![node("A")]);
    cx.dispatch_action(KeepTogether);
    assert!(source(&viewer, cx).ends_with("    end\n    A ~~~ C\n"));

    let (viewer, cx) = open_src(cx, SUB);
    // A node's menu lists the subgraphs under Move To; dismissing it changes nothing.
    let c = center(&viewer, cx, &node("C"));
    pick(cx, c, "escape");
    assert_eq!(source(&viewer, cx), SUB);
    select(&viewer, cx, vec![node("A"), node("B")]);
    cx.dispatch_action(MoveTo {
        subgraph: Some("s".into()),
    });
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    A --> B\n    subgraph s [S]\n        C\n        A\n        B\n    end\n"
    );
    select(&viewer, cx, vec![node("A")]);
    cx.dispatch_action(MoveTo { subgraph: None });
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    A --> B\n    subgraph s [S]\n        C\n        B\n    end\n    A\n"
    );
}

#[gpui::test]
fn dragging_onto_subgraphs(cx: &mut TestAppContext) {
    let (viewer, cx) = open_src(cx, SUB);
    // Dropping A on the subgraph moves it in.
    let a = center(&viewer, cx, &node("A"));
    let s = corner(&viewer, cx, "s");
    drag(cx, a, s);
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    A --> B\n    subgraph s [S]\n        C\n        A\n    end\n"
    );
    // Dropping C on its own subgraph adds a linked node inside it.
    let c = center(&viewer, cx, &node("C"));
    let s = corner(&viewer, cx, "s");
    drag(cx, c, s);
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    A --> B\n    subgraph s [S]\n        C\n        A\n        D\n    end\n    D[New node]\n    C --> D\n"
    );
    assert_eq!(selection(&viewer, cx), [node("D")]);
    close_label(&viewer, cx);
    // Double-clicking in the subgraph adds a node there.
    let s = corner(&viewer, cx, "s");
    double_click(cx, s);
    assert!(source(&viewer, cx).contains("        D\n        E\n    end\n"));
    let parent = viewer.read_with(cx, |v, _| v.parent_of("E"));
    assert_eq!(parent.as_deref(), Some("s"));
}

#[gpui::test]
fn moving_statements(cx: &mut TestAppContext) {
    let src = "flowchart TD\n    A --> B\n    C --> D\n";
    let (viewer, cx) = open_src(cx, src);
    select(&viewer, cx, vec![node("C")]);
    cx.dispatch_action(MoveEarlier);
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    C --> D\n    A --> B\n"
    );
    // An edge stays selected as its index changes.
    select(&viewer, cx, vec![Item::Edge(0)]);
    cx.dispatch_action(MoveLater);
    assert_eq!(source(&viewer, cx), src);
    assert_eq!(selection(&viewer, cx), [Item::Edge(1)]);
    // At the end, nothing moves; nor with two items.
    cx.dispatch_action(MoveLater);
    select(&viewer, cx, vec![node("A"), node("C")]);
    cx.dispatch_action(MoveEarlier);
    assert_eq!(source(&viewer, cx), src);

    // From the menus, up from Delete: one node's menu ends with Move Earlier and Move Later
    // (disabled for the last statement).
    select(&viewer, cx, vec![node("C")]);
    let c = center(&viewer, cx, &node("C"));
    pick(cx, c, "up up enter");
    assert_eq!(
        source(&viewer, cx),
        "flowchart TD\n    C --> D\n    A --> B\n"
    );
    // An edge's menu ends with Move Earlier, Move Later, Delete.
    let e = center(&viewer, cx, &Item::Edge(0));
    pick(cx, e, "up up enter");
    assert_eq!(source(&viewer, cx), src);
}

#[gpui::test]
fn drag_subgraph_as_one_edit(cx: &mut TestAppContext) {
    let src = "flowchart LR\nsubgraph outer [Encoder]\n  subgraph inner [Block]\n    A --> B\n  end\nend\nB --> C\n";
    let (viewer, cx) = open_src(cx, src);
    let start = corner(&viewer, cx, "outer");
    let delta = point(px(36.), px(50.));
    let a = center(&viewer, cx, &node("A"));
    let b = center(&viewer, cx, &node("B"));
    let c = center(&viewer, cx, &node("C"));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(start + delta, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(source(&viewer, cx), src);
    assert_eq!(center(&viewer, cx, &node("A")), a + delta);
    cx.simulate_mouse_up(start + delta, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(center(&viewer, cx, &node("B")), b + delta);
    assert_eq!(center(&viewer, cx, &node("C")), c);
    let moved = source(&viewer, cx);
    assert!(moved.contains("%% sirene-offset 36 50"), "{moved}");
    drag(cx, start + delta, start + delta + delta);
    assert_eq!(source(&viewer, cx), moved.replace("36 50", "72 100"));
    cx.dispatch_action(crate::Undo);
    assert_eq!(source(&viewer, cx), moved);
    cx.dispatch_action(crate::Undo);
    assert_eq!(source(&viewer, cx), src);
}

#[gpui::test]
fn subgraph_drag_respects_zoom_and_escape(cx: &mut TestAppContext) {
    let (viewer, cx) = open_src(cx, SUB);
    viewer.update(cx, |v, cx| v.set_zoom(1.5, cx));
    cx.run_until_parked();
    let from = corner(&viewer, cx, "s");
    let to = from - point(px(30.), px(45.));
    cx.simulate_click(from, Modifiers::none());
    assert_eq!(
        viewer
            .read_with(cx, |v, _| v.selected_subgraph.clone())
            .as_deref(),
        Some("s")
    );
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(source(&viewer, cx), SUB);
    assert_eq!(corner(&viewer, cx, "s"), from);
    drag(cx, from, to);
    assert!(source(&viewer, cx).contains("%% sirene-offset -20 -30"));
    assert_eq!(corner(&viewer, cx, "s"), to);
}

#[gpui::test]
fn canvas_fold_keeps_nested_state_and_anchor(cx: &mut TestAppContext) {
    let src = "flowchart TD\nsubgraph outer [Encoder]\nsubgraph inner [Block]\nA --> B\nend\nend\nB --> C\n";
    let (viewer, cx) = open_src(cx, src);
    let button = |cx: &mut VisualTestContext, id: &str| {
        cx.update(|window, cx| viewer.update(cx, |v, _| v.fold_center(id, window)))
    };
    let click = |cx: &mut VisualTestContext, id: &str| {
        let at = button(cx, id).unwrap();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        let delta = button(cx, id).unwrap() - at;
        assert!(delta.x.abs() < px(0.1) && delta.y.abs() < px(0.1));
    };
    click(cx, "inner");
    click(cx, "outer");
    assert!(button(cx, "inner").is_none());
    click(cx, "outer");
    assert!(button(cx, "inner").is_some());
    let visible = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| viewer.update(cx, |v, _| v.item_center(&node("A"), w).is_some()))
    };
    assert!(!visible(cx));
    click(cx, "inner");
    assert!(visible(cx));
    assert_eq!(source(&viewer, cx), src);
    assert!(!viewer.read_with(cx, |v, _| v.doc.is_edited()));
}

#[gpui::test]
fn double_click_group_title_and_folded_body(cx: &mut TestAppContext) {
    use sirene_core::scene::{Owner, Primitive};
    let (viewer, cx) = open_src(cx, SUB);
    let title = cx.update(|w, cx| {
        viewer.update(cx, |v, _| {
            let at = v.placement(w);
            v.scene(w)
                .elements
                .iter()
                .find_map(|e| match &e.primitive {
                    Primitive::Text { center, .. } if e.owner == Owner::Cluster(0) => {
                        Some(at.map(*center))
                    }
                    _ => None,
                })
                .unwrap()
        })
    });
    double_click(cx, title);
    assert!(viewer.read_with(cx, |v, _| v.label.is_some()));
    cx.simulate_input("新分组");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(source(&viewer, cx), SUB.replace("[S]", "[新分组]"));
    cx.dispatch_action(crate::Undo);
    cx.run_until_parked();
    assert!(!viewer.read_with(cx, |v, _| v.focused_group()));
    let fold = cx.update(|w, cx| viewer.update(cx, |v, _| v.fold_center("s", w).unwrap()));
    cx.simulate_click(fold, Modifiers::none());
    cx.run_until_parked();
    let at = cx.update(|w, cx| {
        viewer.update(cx, |v, _| {
            assert!(v.item_center(&node("C"), w).is_none());
            let (lo, hi) = v.subgraph_bounds("s", w).unwrap();
            lo + (hi - lo) * 0.5
        })
    });
    double_click(cx, at);
    center(&viewer, cx, &node("C"));
    assert_eq!(source(&viewer, cx), SUB);
}

#[gpui::test]
fn option_drag_node_updates_one_hint_and_undo(cx: &mut TestAppContext) {
    let src = "flowchart TD\nsubgraph g [Block]\nA --> B\nend\nB --> C\n";
    let (v, cx) = open_src(cx, src);
    let start = center(&v, cx, &node("A"));
    let destination = start + point(px(36.), px(20.));
    let mods = Modifiers {
        alt: true,
        ..Default::default()
    };
    cx.simulate_mouse_down(start, MouseButton::Left, mods);
    cx.simulate_mouse_move(destination, MouseButton::Left, mods);
    cx.run_until_parked();
    assert_eq!(center(&v, cx, &node("A")), destination);
    assert_eq!(source(&v, cx), src);
    cx.simulate_mouse_up(destination, MouseButton::Left, mods);
    cx.run_until_parked();
    assert!(source(&v, cx).contains("%% sirene-node A 36 20"));
    assert_eq!(center(&v, cx, &node("A")), destination);
    cx.dispatch_action(crate::Undo);
    cx.run_until_parked();
    assert_eq!(source(&v, cx), src);
}

#[gpui::test]
fn layout_subgraphs_is_idempotent_and_undoable(cx: &mut TestAppContext) {
    let src = "flowchart TD\n%% keep me\nsubgraph first [First]\n  %% sirene-offset 30 15\n  subgraph inner [Block]\n    A --> B\n  end\nend\nsubgraph second [Second]\n  C --> D\nend\n%% sirene-node A 20 50\n";
    let (v, cx) = open_src(cx, src);
    let click = |cx: &mut VisualTestContext| {
        let at = cx.debug_bounds("auto-layout").unwrap().center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    };
    click(cx);
    let after = source(&v, cx);
    assert_ne!(after, src);
    assert!(after.contains("%% keep me"));
    assert!(!after.contains("sirene-node"));
    cx.update(|w, cx| {
        v.update(cx, |v, _| {
            let (a, b) = v.subgraph_bounds("first", w).unwrap();
            let (c, d) = v.subgraph_bounds("second", w).unwrap();
            assert!(b.x < c.x || d.x < a.x || b.y < c.y || d.y < a.y);
            assert_eq!(v.doc.chart.edges.len(), 2);
            assert_eq!(v.doc.chart.parent("inner").unwrap().id, "first");
        })
    });
    click(cx);
    assert_eq!(source(&v, cx), after);
    cx.dispatch_action(crate::Undo);
    cx.run_until_parked();
    assert_eq!(source(&v, cx), src);
}

#[gpui::test]
fn connected_layout_restores_mermaid_routing_without_removing_comments(cx: &mut TestAppContext) {
    let src = "flowchart LR\nsubgraph a [First]\n  %% sirene-offset 12 34\n  %% keep my note\n  X --> Y\nend\nsubgraph b [Second]\n  Z --> T\nend\nY -->|data| Z\n%% sirene-node Y 15 22\n";
    let (v, cx) = open_src(cx, src);
    cx.dispatch_action(crate::menu::LayoutGroups);
    cx.run_until_parked();
    let expected = src
        .replace("  %% sirene-offset 12 34\n", "")
        .replace("%% sirene-node Y 15 22\n", "");
    assert_eq!(source(&v, cx), expected);
    v.read_with(cx, |v, _| {
        assert_eq!(v.doc.chart.edges.len(), 3);
        assert!(v.doc.chart.subgraph_offsets.is_empty());
    });
    cx.dispatch_action(crate::Undo);
    cx.run_until_parked();
    assert_eq!(source(&v, cx), src);
}

#[gpui::test]
fn backspace_removes_nested_subgraph_as_one_edit(cx: &mut TestAppContext) {
    let src = "flowchart LR\nsubgraph outer [Encoder]\n  subgraph inner [Block]\n    A --> B\n  end\nend\nB --> C\nC --> D\nlinkStyle 2 stroke:red\n";
    let (viewer, cx) = open_src(cx, src);
    let at = corner(&viewer, cx, "outer");
    cx.simulate_click(at, Modifiers::none());
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    let result = source(&viewer, cx);
    assert!(
        !result.contains("subgraph") && !result.contains("B"),
        "{result}"
    );
    assert!(
        result.contains("C --> D\nlinkStyle 0 stroke:red"),
        "{result}"
    );
    cx.dispatch_action(crate::Undo);
    assert_eq!(source(&viewer, cx), src);
}
