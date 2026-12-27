//! Editing on the drawing: selection, labels, adding, connecting, deleting, and undo
//! (WYSIWY-9..13).

use gpui::component::input::{InputEvent, InputState};
use gpui::{
    AppContext, Context, Entity, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Subscription, Window, point, px,
};
use sirene_core::diagram::Lang;
use sirene_core::flowchart::edit::{self, Line, TextEdit};
use sirene_core::flowchart::{self, Flowchart, Shape};
use sirene_core::scene::{Owner, Pt};

use crate::document::Graph;
use crate::paint::Placement;
use crate::refusal;
use crate::viewer::{Viewer, place};
use crate::{
    AddNode, AddNodeBefore, AddShape, ConnectFrom, ConnectTo, Delete, Deselect, Group,
    KeepTogether, LongerEdge, MoveEarlier, MoveLater, MoveTo, Redo, Rename, ReverseEdge, SetArrows,
    SetDirection, SetShape, SetStroke, ShorterEdge, Undo, Ungroup,
};

/// A selectable diagram item: a node by id, or an edge by index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Node(String),
    Edge(usize),
}

pub(crate) enum Change {
    Batch(Box<crate::viewer::batch::Edit>),
    Title(usize, String, String),
    Removed(
        usize,
        Box<crate::project::Graph>,
        crate::viewer::wires::Wiring,
    ),
    Links(crate::viewer::wires::Wiring, crate::viewer::wires::Wiring),
    Source(String, String),
    Layout(crate::board::Snapshot, crate::board::Snapshot),
}

/// A pointer drag on the drawing.
pub(crate) enum Drag {
    Reconnect {
        start: bool,
        origin: Point<Pixels>,
        at: Point<Pixels>,
    },
    Wire {
        node: Option<String>,
        start: Point<Pixels>,
        at: Point<Pixels>,
    },
    /// From node `from` toward the pointer at `at`, adding an edge where it ends.
    Connect {
        from: String,
        start: Point<Pixels>,
        at: Point<Pixels>,
    },
    BatchMove {
        start: Point<Pixels>,
        anchor: usize,
        before: crate::board::Snapshot,
    },
    BoxSelect {
        tiles: bool,
        start: Point<Pixels>,
        at: Point<Pixels>,
    },
    Move {
        guides: crate::viewer::guides::Guides,
        nodes: Vec<String>,
        id: String,
        start: Point<Pixels>,
        corner: Point<Pixels>,
        pan: Point<Pixels>,
        delta: (i32, i32),
    },
    /// Moving the drawing with the pointer.
    Tile {
        moved: bool,
        last: Point<Pixels>,
    },
    Map {
        at: Placement,
    },
    Pan {
        last: Point<Pixels>,
    },
}

/// How a new node is linked to an existing one.
pub(crate) enum Link {
    None,
    From(String),
    To(String),
}

#[derive(Clone)]
enum FieldTarget {
    Item(Item),
    Tile(usize),
    Group(String, Pt),
}

/// The text field over an item whose label is being edited.
pub struct LabelEdit {
    target: FieldTarget,
    pub input: Entity<InputState>,
    /// The field adds a member to class `item` instead of renaming it (WYSIWY-23).
    pub member: bool,
    /// The text the field opened with: committing it unchanged makes no edit (WYSIWY-8), so a
    /// literal `<br>` in a label is not turned into a line break.
    initial: String,
    _subscription: Subscription,
}

/// The flowchart `src` describes, read as `lang` when given.
fn chart(src: &str, lang: Option<Lang>) -> Flowchart {
    sirene_core::diagram::lower_as(src, lang)
        .diagram
        .into_graph()
}

/// How far, in screen pixels, a click may miss a stroke.
const SLOP: f32 = 4.0;
/// How far the pointer moves before a press on a node becomes a drag.
const DRAG: f32 = 4.0;

fn group_delta(moved: Point<Pixels>, zoom: f32) -> (i32, i32) {
    let (x, y) = (f32::from(moved.x), f32::from(moved.y));
    if x.hypot(y) <= DRAG {
        (0, 0)
    } else {
        ((x / zoom).round() as i32, (y / zoom).round() as i32)
    }
}
/// Label of nodes made by AddNode.
pub const NEW_NODE: &str = "New node";
/// Title of subgraphs made by Group.
pub const GROUP: &str = "Group";

impl Viewer {
    /// Where the drawing lands in the drawing area from the last paint.
    pub fn placement(&mut self, window: &Window) -> Placement {
        let scene = self.scene(window);
        if let Some(t) = self.board.tiles.get(self.board.active) {
            let camera = crate::board::Board::camera(self.frame(), self.zoom, self.pan);
            return Placement {
                origin: camera.map(t.origin),
                zoom: self.zoom,
            };
        }
        place(&scene, self.zoom, self.pan, self.frame())
    }

    /// The item drawn at window position `p`.
    pub fn item_at(&mut self, p: Point<Pixels>, window: &Window) -> Option<Item> {
        let sequence = self.doc.scene_edits();
        if self.doc.other.is_some() && !sequence {
            return None;
        }
        let at = self.placement(window);
        let q = Pt::new(
            f32::from(p.x - at.origin.x) / at.zoom,
            f32::from(p.y - at.origin.y) / at.zoom,
        );
        let owner = self.scene(window).hit(q, SLOP / at.zoom)?;
        if sequence {
            return self.sequence_item(owner);
        }
        match owner {
            Owner::Node(i) => self
                .doc
                .chart
                .nodes
                .get(i)
                .map(|n| Item::Node(n.id.clone())),
            Owner::Edge(i) => (i < self.doc.chart.edges.len()).then_some(Item::Edge(i)),
            _ => None,
        }
    }

    /// The scene owner of `item`, while it exists.
    pub fn owner(&self, item: &Item) -> Option<Owner> {
        if self.doc.scene_edits() {
            return self.sequence_owner(item);
        }
        let chart = &self.doc.chart;
        match item {
            Item::Node(id) => chart
                .nodes
                .iter()
                .position(|n| n.id == *id)
                .map(Owner::Node),
            Item::Edge(i) => (*i < chart.edges.len()).then_some(Owner::Edge(*i)),
        }
    }

    /// The scene owners of those `items` that exist, in order, looking nodes up by id once
    /// rather than per item.
    pub fn owners(&self, items: &[Item]) -> Vec<Owner> {
        if let Some(scene) = self.scene_items() {
            return items.iter().filter_map(|i| scene.owner(i)).collect();
        }
        let chart = &self.doc.chart;
        let mut ids: Option<std::collections::HashMap<&str, usize>> = None;
        items
            .iter()
            .filter_map(|item| match item {
                Item::Node(id) => {
                    let ids = ids.get_or_insert_with(|| {
                        let mut ids = std::collections::HashMap::new();
                        // The first node with an id, as `owner` finds.
                        for (i, n) in chart.nodes.iter().enumerate() {
                            ids.entry(n.id.as_str()).or_insert(i);
                        }
                        ids
                    });
                    ids.get(id.as_str()).copied().map(Owner::Node)
                }
                Item::Edge(i) => (*i < chart.edges.len()).then_some(Owner::Edge(*i)),
            })
            .collect()
    }

    /// The window bounds of what is drawn for `item` (top left, bottom right).
    pub fn item_bounds(
        &mut self,
        item: &Item,
        window: &Window,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let owner = self.owner(item)?;
        let (lo, hi) = self.scene(window).bounds(owner)?;
        let at = self.placement(window);
        Some((at.map(lo), at.map(hi)))
    }

    /// The window position of the middle of `item`.
    pub fn item_center(&mut self, item: &Item, window: &Window) -> Option<Point<Pixels>> {
        let (lo, hi) = self.item_bounds(item, window)?;
        Some(point((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0))
    }

    /// Selects `items`; one item also selects its source in the pane (WYSIWY-9).
    pub fn select(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        self.tiles_selected.clear();
        self.selected_subgraph = None;
        self.wire = None;
        self.selection = items;
        if let [item] = self.selection.as_slice() {
            let chart = &self.doc.chart;
            let range = if self.doc.scene_edits() {
                self.sequence_range(item)
            } else {
                match item {
                    Item::Node(id) => chart.node(id).and_then(|n| n.mentions.first().copied()),
                    Item::Edge(i) => chart.edges.get(*i).map(|e| e.range),
                }
                .map(|r| usize::from(r.start())..usize::from(r.end()))
            };
            if let Some(range) = range {
                let base = self.doc.source_offset();
                self.source.update(cx, |s, cx| {
                    s.set_selected_range(base + range.start..base + range.end, cx)
                });
            }
        }
        cx.notify();
    }

    /// Drops selected items that no longer exist, and a label field whose item is gone.
    pub(crate) fn prune(&mut self) {
        if self
            .selected_subgraph
            .as_ref()
            .is_some_and(|id| self.doc.chart.subgraph(id).is_none())
        {
            self.selected_subgraph = None;
        }
        // The document's items are read once, not per selected item.
        let mut selection = std::mem::take(&mut self.selection);
        if let Some(scene) = self.scene_items() {
            selection.retain(|i| scene.owner(i).is_some());
        } else {
            let ids: std::collections::HashSet<&str> =
                self.doc.chart.nodes.iter().map(|n| n.id.as_str()).collect();
            let edges = self.doc.chart.edges.len();
            selection.retain(|i| match i {
                Item::Node(id) => ids.contains(id.as_str()),
                Item::Edge(e) => *e < edges,
            });
        }
        self.selection = selection;
        if self.label.as_ref().is_some_and(|l| match &l.target {
            FieldTarget::Item(item) => self.owner(item).is_none(),
            FieldTarget::Group(id, _) => self.doc.chart.subgraph(id).is_none(),
            FieldTarget::Tile(index) => {
                self.doc.project.as_ref().is_none_or(|p| p.active != *index)
            }
        }) {
            self.label = None;
        }
    }

    /// Applies a drawing change to the source pane's text (WYSIWY-13).
    pub fn apply(&mut self, edit: TextEdit, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.doc.read_only() {
            self.refused("edit the drawing", Some(why), cx);
            return;
        }
        self.record(edit, window, cx);
    }

    /// Applies `edit` as one undoable drawing change, whatever the diagram's type.
    pub(crate) fn record(&mut self, edit: TextEdit, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.doc.source.clone();
        let after = edit.apply(&before);
        self.history.push(Change::Source(before, after));
        self.future.clear();
        self.write(edit, window, cx);
    }

    /// Replaces text in the editor as one undoable edit, and takes the result at once.
    fn write(&mut self, edit: TextEdit, window: &mut Window, cx: &mut Context<Self>) {
        let base = self.doc.source_offset();
        self.source.update(cx, |s, cx| {
            s.set_selected_range(base + edit.range.start..base + edit.range.end, cx);
            s.replace(edit.text, window, cx);
        });
        self.take_editor_text(false, window, cx);
    }

    pub(crate) fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        // The label field's own text comes first (GUISHE-12).
        if self.label.is_some() {
            cx.propagate();
            return;
        }
        self.restore_change(false, window, cx);
    }

    pub(crate) fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if self.label.is_some() {
            cx.propagate();
            return;
        }
        self.restore_change(true, window, cx);
    }

    fn restore_change(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(change) = (if redo {
            self.future.pop()
        } else {
            self.history.pop()
        }) else {
            return;
        };
        match &change {
            Change::Batch(edit) => {
                if !self.restore_batch(edit, redo, window, cx) {
                    self.future.clear();
                    return;
                }
            }
            Change::Title(index, before, after) => {
                let Some(p) = &mut self.doc.project else {
                    return;
                };
                let (from, to) = if redo {
                    (before, after)
                } else {
                    (after, before)
                };
                if p.active != *index || p.graphs[p.active].name != *from {
                    self.future.clear();
                    return;
                }
                p.graphs[p.active].name.clone_from(to);
                self.board.dirty = true;
                window.set_window_title(&self.doc.title());
                cx.notify();
            }
            Change::Removed(index, graph, wiring) => {
                let Some(p) = &mut self.doc.project else {
                    return;
                };
                if redo {
                    if p.active != *index
                        || p.graphs.get(*index) != Some(graph.as_ref())
                        || p.graphs.len() < 2
                    {
                        self.future.clear();
                        return;
                    }
                    self.detach_tile(window, cx);
                } else {
                    if *index > p.graphs.len() {
                        return;
                    }
                    p.graphs.insert(*index, graph.as_ref().clone());
                    p.active = *index;
                    wiring.restore(p);
                    self.refresh_tiles(window, cx);
                }
            }
            Change::Source(before, after) => {
                let (from, to) = if redo {
                    (before, after)
                } else {
                    (after, before)
                };
                if self.doc.source != *from {
                    self.history.clear();
                    self.future.clear();
                    return;
                }
                if let Some(e) = TextEdit::between(from, to) {
                    self.write(e, window, cx);
                }
            }
            Change::Links(before, after) => {
                let Some(p) = &mut self.doc.project else {
                    return;
                };
                let (from, to) = if redo {
                    (before, after)
                } else {
                    (after, before)
                };
                if &crate::viewer::wires::Wiring::capture(p) != from {
                    self.future.clear();
                    return;
                }
                to.restore(p);
                self.wire = None;
                self.board.dirty = true;
                window.set_window_title(&self.doc.title());
                cx.notify();
            }
            Change::Layout(before, after) => {
                let (from, to) = if redo {
                    (before, after)
                } else {
                    (after, before)
                };
                if !from.matches(&self.board) {
                    self.future.clear();
                    return;
                }
                self.dismiss_alignment(cx);
                self.place_tiles(&to.positions);
                self.zoom = to.zoom;
                self.pan = to.pan;
                window.set_window_title(&self.doc.title());
                cx.notify();
            }
        }
        if redo {
            self.history.push(change)
        } else {
            self.future.push(change)
        }
    }

    pub(crate) fn mouse_down(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.drawing_focus, cx);
        if self.dismiss_alignment(cx) {
            return;
        }
        let view = self.frame();
        let scene = self.scene(window);
        if !self.hide_map
            && !self.focused_group()
            && let Some(map) = self.board.map_content(&scene, view, self.zoom)
            && let Some((bounds, mut at)) = map.minimap(view)
            && bounds.contains(&e.position)
        {
            if !self.board.enabled() {
                let zero = place(&scene, self.zoom, Point::default(), view);
                at.origin += (view.center() - zero.origin) * (at.zoom / self.zoom);
            }
            self.pan = (at.origin - e.position) * (self.zoom / at.zoom);
            self.drag = Some(Drag::Map { at });
            cx.notify();
            return;
        }
        if let Some(ends) = self.connection_handles(window)
            && let Some(index) = ends.iter().position(|p| {
                let d = *p - e.position;
                f32::from(d.x).hypot(f32::from(d.y)) <= 9.
            })
        {
            self.drag = Some(Drag::Reconnect {
                start: index == 0,
                origin: e.position,
                at: e.position,
            });
            cx.notify();
            return;
        }
        if self.batch_press(e, cx) {
            return;
        }
        if !self.tiles_selected.is_empty() {
            self.tiles_selected.clear();
            cx.notify();
        }
        if self.project_press(e.position, false, window, cx) {
            return;
        }
        if e.modifiers.shift
            && self.doc.takes_shapes()
            && self.item_at(e.position, window).is_none()
        {
            self.drag = Some(Drag::BoxSelect {
                tiles: false,
                start: e.position,
                at: e.position,
            });
            return;
        }
        if self.board.enabled() && !self.focused_group() {
            let Some((i, header)) = self.board_hit(e.position) else {
                self.select(Vec::new(), cx);
                self.drag = Some(Drag::Pan { last: e.position });
                return;
            };
            self.show_block(i, window, cx);
            if header
                && e.click_count >= 2
                && let Some(project) = &self.doc.project
            {
                let name = project.graphs[i].name.clone();
                self.drag = None;
                self.select(Vec::new(), cx);
                self.start_field(FieldTarget::Tile(i), &name, false, window, cx);
                return;
            }
            if header {
                self.select(Vec::new(), cx);
                if self.doc.project.is_some() {
                    self.tiles_selected.insert(i);
                    cx.notify();
                }
                self.drag = Some(Drag::Tile {
                    last: e.position,
                    moved: false,
                });
                return;
            }
        }
        if self.doc.card().is_some() {
            if e.click_count >= 2 {
                self.edit_card(window, cx);
            } else {
                self.drag = Some(Drag::Tile {
                    last: e.position,
                    moved: false,
                });
            }
            return;
        }
        if self.canvas_fold_click(e, window, cx) {
            return;
        }
        let hit = self.item_at(e.position, window);
        if hit.is_none()
            && e.modifiers.alt
            && self.doc.project.is_some()
            && !self.focused_group()
            && self.doc.takes_shapes()
            && let Some(id) = self.subgraph_at(e.position, window)
        {
            self.select(Vec::new(), cx);
            self.drag = Some(Drag::Wire {
                node: Some(id),
                start: e.position,
                at: e.position,
            });
            cx.notify();
            return;
        }
        if e.click_count >= 2 {
            self.drag = None;
            match hit {
                Some(item) => {
                    self.select(vec![item.clone()], cx);
                    self.edit_label(item, window, cx);
                }
                // Double-clicking empty space adds a node there, in the subgraph under the
                // pointer if any (WYSIWY-15).
                None if self.doc.scene_edits() => self.add_participant(None, window, cx),
                None if let Some(g) = self.doc.graph() => {
                    self.graph_add(g, Link::None, window, cx);
                }
                None => {
                    let scope = self.subgraph_at(e.position, window);
                    self.add_linked(Shape::Rect, Link::None, scope, window, cx);
                }
            }
            return;
        }
        if e.modifiers.alt
            && self.doc.takes_shapes()
            && self.doc.read_only().is_none()
            && let Some(Item::Node(id)) = &hit
            && let Some((corner, _)) = self.item_bounds(&Item::Node(id.clone()), window)
        {
            if !self.selection.contains(&Item::Node(id.clone())) {
                self.select(vec![Item::Node(id.clone())], cx);
            }
            self.drag = Some(Drag::Move {
                guides: self.start_guides(id, window),
                nodes: self.selected_nodes(),
                id: id.clone(),
                start: e.position,
                corner,
                pan: self.pan,
                delta: (0, 0),
            });
            return;
        }
        if hit.is_none()
            && !e.modifiers.shift
            && self.doc.takes_shapes()
            && self.doc.read_only().is_none()
            && let Some(id) = self.subgraph_at(e.position, window)
            && let Some((corner, _)) = self.subgraph_bounds(&id, window)
        {
            self.select(Vec::new(), cx);
            self.selected_subgraph = Some(id.clone());
            if let Some(s) = self.doc.chart.subgraph(&id) {
                let base = self.doc.source_offset();
                let range = base + usize::from(s.range.start())..base + usize::from(s.range.end());
                self.source
                    .update(cx, |s, cx| s.set_selected_range(range, cx));
            }
            self.drag = Some(Drag::Move {
                guides: Default::default(),
                nodes: Vec::new(),
                id,
                start: e.position,
                corner,
                pan: self.pan,
                delta: (0, 0),
            });
            return;
        }
        match hit {
            Some(item) => {
                if e.modifiers.shift {
                    let mut items = self.selection.clone();
                    match items.iter().position(|i| *i == item) {
                        Some(k) => {
                            items.remove(k);
                        }
                        None => items.push(item.clone()),
                    }
                    self.select(items, cx);
                } else if !self.selection.contains(&item) {
                    self.select(vec![item.clone()], cx);
                }
                self.drag = match item {
                    // A read-only drawing pans from anywhere.
                    _ if self.doc.read_only().is_some() && !self.doc.own_edits() => {
                        Some(Drag::Pan { last: e.position })
                    }
                    Item::Node(from) => Some(Drag::Connect {
                        from,
                        start: e.position,
                        at: e.position,
                    }),
                    Item::Edge(_) => None,
                };
            }
            None => {
                if !e.modifiers.shift {
                    self.select(Vec::new(), cx);
                }
                self.drag = if self.board.enabled() && !self.focused_group() && !e.modifiers.shift {
                    Some(Drag::Tile {
                        last: e.position,
                        moved: false,
                    })
                } else {
                    Some(Drag::Pan { last: e.position })
                };
            }
        }
    }

    fn cancel_drag(&mut self) {
        let drag = self.drag.take();
        if let Some(Drag::BatchMove { before, .. }) = &drag {
            self.place_tiles(&before.positions);
        }
        if let Some(Drag::Move { pan, .. }) = drag {
            self.pan = pan;
            self.invalidate_drawing();
        }
    }

    // Compensate for the scene growing or being re-centered during a drag.
    fn anchor_group(
        &mut self,
        id: &str,
        corner: Point<Pixels>,
        (x, y): (i32, i32),
        window: &Window,
    ) {
        let bounds = if self.doc.chart.node(id).is_some() {
            self.item_bounds(&Item::Node(id.to_owned()), window)
        } else {
            self.subgraph_bounds(id, window)
        };
        if let Some((actual, _)) = bounds {
            self.pan += corner + point(px(x as f32 * self.zoom), px(y as f32 * self.zoom)) - actual;
        }
    }

    pub(crate) fn mouse_move(
        &mut self,
        e: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !e.dragging() {
            self.cancel_drag();
            return;
        }
        match &mut self.drag {
            Some(Drag::BatchMove { start, before, .. }) => {
                let d = e.position - *start;
                let mut positions = before.positions.clone();
                for &i in &self.tiles_selected {
                    positions[i].x += f32::from(d.x) / self.zoom;
                    positions[i].y += f32::from(d.y) / self.zoom;
                }
                self.place_tiles(&positions);
            }
            Some(Drag::BoxSelect { at, .. }) => *at = e.position,
            Some(Drag::Move {
                guides,
                id,
                start,
                corner,
                delta,
                ..
            }) => {
                let next = guides.snap(
                    *corner,
                    group_delta(e.position - *start, self.zoom),
                    self.zoom,
                );
                if next == *delta {
                    return;
                }
                *delta = next;
                let (id, corner) = (id.clone(), *corner);
                self.invalidate_drawing();
                self.anchor_group(&id, corner, next, window);
            }
            Some(Drag::Reconnect { at, .. } | Drag::Wire { at, .. } | Drag::Connect { at, .. }) => {
                *at = e.position
            }
            Some(Drag::Tile { last, moved }) => {
                *moved |= e.position != *last;
                let delta = e.position - *last;
                if let Some(tile) =
                    std::rc::Rc::make_mut(&mut self.board.tiles).get_mut(self.board.active)
                {
                    tile.origin.x += f32::from(delta.x) / self.zoom;
                    tile.origin.y += f32::from(delta.y) / self.zoom;
                    if let Some(p) = &mut self.doc.project {
                        p.graphs[self.board.active].position = [tile.origin.x, tile.origin.y];
                        window.set_window_title(&self.doc.title());
                    }
                }
                *last = e.position;
            }
            Some(Drag::Map { at }) => self.pan = (at.origin - e.position) * (self.zoom / at.zoom),
            Some(Drag::Pan { last }) => {
                self.pan += e.position - *last;
                *last = e.position;
            }
            None => return,
        }
        cx.notify();
    }

    pub(crate) fn mouse_up(
        &mut self,
        e: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drag = self.drag.take();
        if matches!(drag, Some(Drag::Tile { moved: true, .. })) && self.config.snap_grid {
            let step = self.config.grid_spacing as f32;
            let active = self.board.active;
            if let Some(tile) = std::rc::Rc::make_mut(&mut self.board.tiles).get_mut(active) {
                let x = (tile.origin.x / step).round() * step;
                let y = ((tile.origin.y - crate::board::HEADER) / step).round() * step
                    + crate::board::HEADER;
                tile.origin = sirene_core::scene::Pt::new(x, y);
                if let Some(p) = &mut self.doc.project {
                    p.graphs[active].position = [x, y];
                }
                window.set_window_title(&self.doc.title());
                cx.notify();
            }
        }
        if let Some(Drag::Reconnect { start, origin, .. }) = drag {
            cx.notify();
            let delta = e.position - origin;
            if self.viewport.get().contains(&e.position)
                && f32::from(delta.x).hypot(f32::from(delta.y)) > DRAG
            {
                self.finish_reconnect(start, e.position, window, cx);
            }
            return;
        }
        if let Some(Drag::Wire { node, .. }) = drag {
            self.finish_wire(node, e.position, window, cx);
            return;
        }
        if let Some(Drag::BatchMove { before, anchor, .. }) = drag {
            self.finish_batch_move(before, anchor, window, cx);
            return;
        }
        if let Some(Drag::BoxSelect { start, tiles, .. }) = drag {
            if tiles {
                self.select_tiles_in(start, e.position, cx);
                return;
            }
            self.box_select(start, e.position, window, cx);
            cx.notify();
            return;
        }
        if let Some(Drag::Move {
            nodes,
            mut guides,
            id,
            start,
            corner,
            pan,
            ..
        }) = drag
        {
            self.pan = pan;
            self.invalidate_drawing();
            let (dx, dy) = guides.snap(
                corner,
                group_delta(e.position - start, self.zoom),
                self.zoom,
            );
            if (dx, dy) != (0, 0)
                && self.viewport.get().contains(&e.position)
                && let Some(edit) = (if self.doc.chart.node(&id).is_some() {
                    edit::offset_nodes(
                        &self.doc.source,
                        &nodes.into_iter().map(|n| (n, (dx, dy))).collect::<Vec<_>>(),
                    )
                } else {
                    edit::move_subgraph(&self.doc.source, &id, dx, dy)
                })
            {
                self.apply(edit, window, cx);
                self.anchor_group(&id, corner, (dx, dy), window);
            }
            cx.notify();
            return;
        }
        let Some(Drag::Connect { from, start, .. }) = drag else {
            cx.notify();
            return;
        };
        if let Some((i, header)) = self.board_hit(e.position)
            && (header || i != self.board.active)
        {
            if i != self.board.active && self.doc.project.is_some() && self.doc.takes_shapes() {
                self.finish_wire(Some(from), e.position, window, cx);
            }
            cx.notify();
            return;
        }
        let moved = e.position - start;
        let far = f32::from(moved.x).hypot(f32::from(moved.y)) > DRAG;
        // On a sequence diagram: a message to the participant released on, or to a new one.
        if far && self.doc.scene_edits() {
            match self.item_at(e.position, window) {
                Some(Item::Node(to)) => self.add_message(&from, &to, window, cx),
                None if self.viewport.get().contains(&e.position) => {
                    self.add_participant(Some(from), window, cx);
                }
                _ => {}
            }
        } else if far && let Some(g) = self.doc.graph() {
            // An edge to the node released on, or to a new node. A state released on another
            // composite state moves into it (WYSIWY-22).
            match self.item_at(e.position, window) {
                Some(Item::Node(to)) => self.graph_connect(g, &from, &to, window, cx),
                None if self.viewport.get().contains(&e.position) => {
                    let scope = (g == Graph::State)
                        .then(|| self.subgraph_at(e.position, window))
                        .flatten()
                        .filter(|s| Some(s) != self.parent_of(&from).as_ref());
                    match scope {
                        Some(target) => {
                            let src = &self.doc.source;
                            match sirene_core::state::edit::move_into(src, &from, &target) {
                                Some(edit) => self.record(edit, window, cx),
                                None => self.refused(
                                    "move",
                                    Some(sirene_core::state::edit::MOVE_REFUSED),
                                    cx,
                                ),
                            }
                        }
                        None => self.graph_add(g, Link::From(from), window, cx),
                    }
                }
                _ => {}
            }
        } else if far {
            match self.item_at(e.position, window) {
                Some(Item::Node(to)) => {
                    let edit = edit::add_edge(&self.doc.source, &from, &to);
                    self.apply(edit, window, cx);
                }
                // Released on another subgraph: the node moves into it (WYSIWY-16). Elsewhere
                // in the drawing: a new node, linked, where it was released (WYSIWY-15).
                None if self.viewport.get().contains(&e.position) => {
                    let scope = self.subgraph_at(e.position, window);
                    if scope.is_some() && scope != self.parent_of(&from) {
                        let src = &self.doc.source;
                        match edit::move_to_subgraph(src, &from, scope.as_deref()) {
                            Some(edit) => self.apply(edit, window, cx),
                            None => self.refused("move", Some(refusal::MOVE_TO), cx),
                        }
                    } else {
                        self.add_linked(Shape::Rect, Link::From(from), scope, window, cx);
                    }
                }
                _ => {}
            }
        }
        cx.notify();
    }

    /// Use the actual painted line, not its bounding rectangle or label.
    pub(crate) fn connection_handles(&mut self, w: &Window) -> Option<[Point<Pixels>; 2]> {
        if let Some(key) = self.wire {
            let camera = crate::board::Board::camera(self.frame(), self.zoom, self.pan);
            return self.board.link_handles(key, &camera);
        }
        let [Item::Edge(i)] = self.selection.as_slice() else {
            return None;
        };
        let i = *i;
        if !self.doc.takes_shapes() || self.doc.read_only().is_some() {
            return None;
        }
        let at = self.placement(w);
        use sirene_core::scene::{Primitive, Segment};
        self.scene(w)
            .elements
            .iter()
            .rev()
            .filter(|e| e.owner == Owner::Edge(i))
            .find_map(|e| {
                let Primitive::Path {
                    segments,
                    stroke: Some(_),
                    fill: None,
                    ..
                } = &e.primitive
                else {
                    return None;
                };
                let Segment::Move(a) = segments.first()? else {
                    return None;
                };
                let b = match segments.last()? {
                    Segment::Line(p)
                    | Segment::Arc { to: p, .. }
                    | Segment::Cubic { to: p, .. } => p,
                    _ => return None,
                };
                Some([at.map(*a), at.map(*b)])
            })
    }

    fn finish_reconnect(
        &mut self,
        start: bool,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = self.wire {
            self.reconnect_wire(key, start, at, w, cx);
            return;
        }
        let [Item::Edge(index)] = self.selection.as_slice() else {
            return;
        };
        let index = *index;
        if !self.doc.takes_shapes()
            || (self.board.enabled()
                && !self.focused_group()
                && self.board_hit(at) != Some((self.board.active, false)))
        {
            return;
        }
        let id = match self.item_at(at, w) {
            Some(Item::Node(id)) => id,
            None => match self.subgraph_at(at, w) {
                Some(id) => id,
                None => return,
            },
            _ => return,
        };
        let Some(e) = self.doc.chart.edges.get(index) else {
            return;
        };
        if &id == if start { &e.from } else { &e.to } {
            return;
        }
        if let Some(change) = edit::reconnect_edge(&self.doc.source, index, start, &id) {
            self.apply(change, w, cx);
            self.select(vec![Item::Edge(index)], cx);
        } else {
            self.notice =
                Some("Cannot reconnect this edge without changing other declarations".into());
        }
    }

    /// The line drawn while connecting: from the middle of the source node to the pointer.
    pub(crate) fn rubber_band(
        &mut self,
        window: &Window,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let Some(Drag::Connect { from, start, at }) = &self.drag else {
            return None;
        };
        let moved = *at - *start;
        if f32::from(moved.x).hypot(f32::from(moved.y)) <= DRAG {
            return None;
        }
        let (from, at) = (Item::Node(from.clone()), *at);
        Some((self.item_center(&from, window)?, at))
    }

    pub(crate) fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.wire.is_some() && self.label.is_none() {
            self.edit_wire(crate::viewer::wires::Edit::Delete, window, cx);
            return;
        }
        if self.label.is_some() {
            return;
        }
        if !self.tiles_selected.is_empty() {
            self.delete_selection(window, cx);
            return;
        }
        if self.doc.scene_edits() {
            self.sequence_delete(window, cx);
            return;
        }
        if let Some(g) = self.doc.graph() {
            self.graph_delete(g, window, cx);
            return;
        }
        if let Some(why) = self.doc.read_only() {
            self.refused("delete", Some(why), cx);
            return;
        }
        let nodes: Vec<&str> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                Item::Node(id) => Some(id.as_str()),
                Item::Edge(_) => None,
            })
            .collect();
        let edges: Vec<usize> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                Item::Edge(e) => Some(*e),
                Item::Node(_) => None,
            })
            .collect();
        let edit = if let Some(id) = &self.selected_subgraph {
            edit::delete_subgraph(&self.doc.source, id)
        } else {
            edit::delete(&self.doc.source, &nodes, &edges)
        };
        self.select(Vec::new(), cx);
        if let Some(edit) = edit {
            self.apply(edit, window, cx);
        }
    }

    pub(crate) fn rename(&mut self, _: &Rename, window: &mut Window, cx: &mut Context<Self>) {
        // Enter in the label field reaches here too.
        if self.label.is_some() {
            return;
        }
        if let [item] = self.selection.as_slice() {
            let item = item.clone();
            self.edit_label(item, window, cx);
        }
    }

    pub(crate) fn deselect(&mut self, _: &Deselect, window: &mut Window, cx: &mut Context<Self>) {
        if self.label.is_none()
            && self.drag.is_none()
            && self.wire.is_none()
            && self.tiles_selected.is_empty()
            && self.selected_subgraph.is_none()
            && (self.pop_focus(cx) || self.leave_canvas(window, cx))
        {
            return;
        }
        if self.label.is_none() {
            self.cancel_drag();
            self.select(Vec::new(), cx);
        }
    }

    /// Adds a node labeled [`NEW_NODE`] in `shape`, linked as `link` says, in subgraph `scope`
    /// (or at the top level), as one change; then selects it and opens its label (WYSIWY-11,
    /// WYSIWY-15).
    fn add_linked(
        &mut self,
        shape: Shape,
        link: Link,
        scope: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Shapes, links into a new node, and subgraphs do not apply: a participant, with a
        // message from the linked one.
        if self.doc.scene_edits() {
            let from = match link {
                Link::From(from) => Some(from),
                Link::None | Link::To(_) => None,
            };
            self.add_participant(from, window, cx);
            return;
        }
        // Shapes and subgraphs do not apply: a node of the diagram's own kind, with an edge to
        // or from the linked one.
        if let Some(g) = self.doc.graph() {
            self.graph_add(g, link, window, cx);
            return;
        }
        if let Some(why) = self.doc.read_only() {
            self.refused("add a node", Some(why), cx);
            return;
        }
        let src = self.doc.source.clone();
        let (id, add) = edit::add_node(&src, NEW_NODE);
        let mut out = add.apply(&src);
        if shape != Shape::Rect
            && let Some(e) = edit::set_node_shape(&out, &id, shape)
        {
            out = e.apply(&out);
        }
        match link {
            Link::None => {}
            Link::From(from) => out = edit::add_edge(&out, &from, &id).apply(&out),
            Link::To(to) => out = edit::add_edge(&out, &id, &to).apply(&out),
        }
        if scope.is_some()
            && let Some(e) = edit::move_to_subgraph(&out, &id, scope.as_deref())
        {
            out = e.apply(&out);
        }
        if let Some(edit) = TextEdit::between(&src, &out) {
            self.apply(edit, window, cx);
        }
        let item = Item::Node(id);
        self.select(vec![item.clone()], cx);
        self.edit_label(item, window, cx);
    }

    /// Links a new node from the one selected node, if there is one.
    fn link_from_selection(&self) -> Link {
        match self.selection.as_slice() {
            [Item::Node(from)] => Link::From(from.clone()),
            _ => Link::None,
        }
    }

    pub(crate) fn add_node(&mut self, _: &AddNode, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link_from_selection();
        self.add_linked(Shape::Rect, link, None, window, cx);
    }

    pub(crate) fn add_shape(&mut self, a: &AddShape, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link_from_selection();
        self.add_linked(a.shape, link, None, window, cx);
    }

    /// The subgraph drawn at window position `p`, when no node or edge is.
    pub fn subgraph_at(&mut self, p: Point<Pixels>, window: &Window) -> Option<String> {
        let at = self.placement(window);
        let q = Pt::new(
            f32::from(p.x - at.origin.x) / at.zoom,
            f32::from(p.y - at.origin.y) / at.zoom,
        );
        match self.scene(window).hit(q, SLOP / at.zoom)? {
            Owner::Cluster(i) => self.doc.chart.subgraphs.get(i).map(|s| s.id.clone()),
            _ => None,
        }
    }

    /// The window bounds of subgraph `id` (top left, bottom right).
    pub fn subgraph_bounds(
        &mut self,
        id: &str,
        window: &Window,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let i = self.doc.chart.subgraphs.iter().position(|s| s.id == id)?;
        let (lo, hi) = self.scene(window).bounds(Owner::Cluster(i))?;
        let at = self.placement(window);
        Some((at.map(lo), at.map(hi)))
    }

    /// The subgraph node `id` is a member of.
    pub fn parent_of(&self, id: &str) -> Option<String> {
        self.doc
            .chart
            .subgraphs
            .iter()
            .find(|s| s.members.iter().any(|m| m == id))
            .map(|s| s.id.clone())
    }

    pub(crate) fn set_direction(
        &mut self,
        a: &SetDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = edit::set_direction(&self.doc.source, a.subgraph.as_deref(), a.direction);
        if let Some(edit) = edit {
            self.apply(edit, window, cx);
        }
    }

    /// Says in the status bar why `action` changed nothing (WYSIWY-19).
    pub(crate) fn refused(&mut self, action: &str, reason: Option<&str>, cx: &mut Context<Self>) {
        if let Some(reason) = reason {
            self.notice = Some(refusal::notice(action, reason));
            cx.notify();
        }
    }

    pub(crate) fn group(&mut self, _: &Group, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = self.selected_nodes();
        let ids: Vec<&str> = nodes.iter().map(String::as_str).collect();
        match edit::group(&self.doc.source, &ids, GROUP) {
            Some((_, edit)) => self.apply(edit, window, cx),
            None => {
                let why = refusal::group(&self.doc.source, &ids);
                self.refused("group", why, cx);
            }
        }
    }

    pub(crate) fn ungroup(&mut self, a: &Ungroup, window: &mut Window, cx: &mut Context<Self>) {
        match edit::ungroup(&self.doc.source, &a.id) {
            Some(edit) => self.apply(edit, window, cx),
            None => {
                let why = refusal::ungroup(&self.doc.source, &self.doc.chart, &a.id);
                self.refused("ungroup", why, cx);
            }
        }
    }

    pub(crate) fn keep_together(
        &mut self,
        _: &KeepTogether,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let [a, b] = self.selected_nodes().as_slice() {
            let edit = edit::keep_together(&self.doc.source, a, b);
            self.apply(edit, window, cx);
        }
    }

    pub(crate) fn move_to(&mut self, a: &MoveTo, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = self.selected_nodes();
        let target = a.subgraph.clone();
        let lang = self.doc.lang();
        let mut stuck = false;
        self.change(window, cx, |src| {
            for id in &nodes {
                match edit::move_to_subgraph(src, id, target.as_deref()) {
                    Some(e) => *src = e.apply(src),
                    // Already there is not a refusal.
                    None => {
                        let now = chart(src, lang)
                            .subgraphs
                            .iter()
                            .find(|s| s.members.iter().any(|m| m == id))
                            .map(|s| s.id.clone());
                        stuck |= now != target;
                    }
                }
            }
        });
        if stuck {
            self.refused("move", Some(refusal::MOVE_TO), cx);
        }
    }

    pub(crate) fn move_earlier(
        &mut self,
        _: &MoveEarlier,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_item(false, window, cx);
    }

    pub(crate) fn move_later(
        &mut self,
        _: &MoveLater,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_item(true, window, cx);
    }

    /// Moves the one selected item's statement (WYSIWY-16); a moved edge stays selected.
    fn move_item(&mut self, later: bool, window: &mut Window, cx: &mut Context<Self>) {
        let src = &self.doc.source;
        let action = if later { "move later" } else { "move earlier" };
        if self.doc.mindmap().is_some() || self.doc.timeline().is_some() {
            self.refused(action, self.doc.read_only(), cx);
            return;
        }
        // A sequence diagram's participant swaps with its neighbor (WYSIWY-21).
        if self.doc.sequence().is_some() {
            if let [Item::Node(id)] = self.selection.as_slice() {
                match sirene_core::sequence::edit::move_participant(src, id, later) {
                    Some(edit) => self.record(edit, window, cx),
                    None => self.refused(action, Some(refusal::MOVE_PARTICIPANT), cx),
                }
            }
            return;
        }
        let (edit, edge) = match self.selection.as_slice() {
            [Item::Node(id)] => (edit::move_node(src, id, later), None),
            [Item::Edge(i)] => (
                edit::move_edge(src, *i, later),
                self.doc.chart.edges.get(*i).cloned(),
            ),
            _ => return,
        };
        let Some(edit) = edit else {
            let why = refusal::move_item(&self.doc.source, &self.selection, later);
            self.refused(if later { "move later" } else { "move earlier" }, why, cx);
            return;
        };
        self.apply(edit, window, cx);
        if let Some(old) = edge {
            let same = |e: &flowchart::Edge| {
                e.from == old.from && e.to == old.to && e.label == old.label && e.id == old.id
            };
            if let Some(i) = self.doc.chart.edges.iter().position(same) {
                self.select(vec![Item::Edge(i)], cx);
            }
        }
    }

    pub(crate) fn add_node_before(
        &mut self,
        _: &AddNodeBefore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [Item::Node(to)] = self.selection.as_slice() else {
            return;
        };
        let link = Link::To(to.clone());
        self.add_linked(Shape::Rect, link, None, window, cx);
    }

    /// The selected node ids.
    pub fn selected_nodes(&self) -> Vec<String> {
        self.selection
            .iter()
            .filter_map(|i| match i {
                Item::Node(id) => Some(id.clone()),
                Item::Edge(_) => None,
            })
            .collect()
    }

    /// The selected edge indexes.
    pub fn selected_edges(&self) -> Vec<usize> {
        self.selection
            .iter()
            .filter_map(|i| match i {
                Item::Edge(e) => Some(*e),
                Item::Node(_) => None,
            })
            .collect()
    }

    /// Applies the edits `f` makes, one after another, as one drawing change.
    fn change(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut String)) {
        let src = self.doc.source.clone();
        let mut out = src.clone();
        f(&mut out);
        if let Some(edit) = TextEdit::between(&src, &out) {
            self.apply(edit, window, cx);
        }
    }

    /// Sets the line of each selected edge to what `f` makes of it.
    fn change_lines(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl Fn(Line) -> Line,
    ) {
        let edges = self.selected_edges();
        let lang = self.doc.lang();
        self.change(window, cx, |out| {
            for i in edges {
                let Some(e) = chart(out, lang).edges.get(i).map(Line::of) else {
                    continue;
                };
                if let Some(edit) = edit::set_edge_line(out, i, f(e)) {
                    *out = edit.apply(out);
                }
            }
        });
    }

    pub(crate) fn set_shape(&mut self, a: &SetShape, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = self.selected_nodes();
        self.change(window, cx, |out| {
            for id in nodes {
                if let Some(edit) = edit::set_node_shape(out, &id, a.shape) {
                    *out = edit.apply(out);
                }
            }
        });
    }

    pub(crate) fn set_stroke(
        &mut self,
        a: &SetStroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = a.stroke;
        self.change_lines(window, cx, |l| Line { stroke, ..l });
    }

    pub(crate) fn set_arrows(
        &mut self,
        a: &SetArrows,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (start, end) = (a.start, a.end);
        self.change_lines(window, cx, |l| Line { start, end, ..l });
    }

    pub(crate) fn longer_edge(
        &mut self,
        _: &LongerEdge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_length(true, window, cx);
    }

    pub(crate) fn shorter_edge(
        &mut self,
        _: &ShorterEdge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_length(false, window, cx);
    }

    /// Makes the selected edges one step longer, or shorter, or says why not.
    fn change_length(&mut self, longer: bool, window: &mut Window, cx: &mut Context<Self>) {
        let lines: Vec<Line> = self
            .selected_edges()
            .iter()
            .filter_map(|&i| self.doc.chart.edges.get(i).map(Line::of))
            .collect();
        if let Some(why) = refusal::length(&lines, longer) {
            self.refused(if longer { "lengthen" } else { "shorten" }, Some(why), cx);
            return;
        }
        self.change_lines(window, cx, |l| Line {
            length: if longer {
                l.length.saturating_add(1)
            } else {
                l.length.saturating_sub(1)
            },
            ..l
        });
    }

    pub(crate) fn reverse_edge(
        &mut self,
        _: &ReverseEdge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An edge in a chain moves to the end, so later indexes go first.
        let mut edges = self.selected_edges();
        edges.sort_unstable_by(|a, b| b.cmp(a));
        self.change(window, cx, |out| {
            for i in edges {
                if let Some(edit) = edit::reverse_edge(out, i) {
                    *out = edit.apply(out);
                }
            }
        });
        self.prune();
    }

    pub(crate) fn connect_to(
        &mut self,
        a: &ConnectTo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let nodes = self.selected_nodes();
        self.change(window, cx, |out| {
            for from in nodes {
                *out = edit::add_edge(out, &from, &a.id).apply(out);
            }
        });
    }

    pub(crate) fn connect_from(
        &mut self,
        a: &ConnectFrom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let nodes = self.selected_nodes();
        self.change(window, cx, |out| {
            for to in nodes {
                *out = edit::add_edge(out, &a.id, &to).apply(out);
            }
        });
    }

    /// A right press selects what is under it (unless it is already selected) before the
    /// drawing's menu opens (WYSIWY-14).
    pub(crate) fn right_down(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.drawing_focus, cx);
        if self.dismiss_alignment(cx) {
            return;
        }
        self.cancel_drag();
        self.menu_subgraph = None;
        if self.project_press(e.position, true, window, cx) {
            return;
        }
        if let Some((i, _)) = self.board_hit(e.position) {
            self.show_block(i, window, cx);
        }
        match self.item_at(e.position, window) {
            Some(item) if !self.selection.contains(&item) => self.select(vec![item], cx),
            Some(_) => {}
            None => {
                self.select(Vec::new(), cx);
                // A press on a subgraph opens its menu (WYSIWY-16).
                self.menu_subgraph = self.subgraph_at(e.position, window);
            }
        }
    }

    /// Opens the label field over `item` (WYSIWY-10).
    pub fn edit_label(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        let text = if self.doc.scene_edits() {
            self.sequence_label(&item)
        } else if let Some(g) = self.doc.graph() {
            self.graph_label(g, &item)
        } else {
            if let Some(why) = self.doc.read_only() {
                self.refused("rename", Some(why), cx);
                return;
            }
            let chart = &self.doc.chart;
            match &item {
                Item::Node(id) => chart.node(id).map(|n| n.label.text.clone()),
                Item::Edge(i) => chart
                    .edges
                    .get(*i)
                    .map(|e| e.label.as_ref().map(|l| l.text.clone()).unwrap_or_default()),
            }
        };
        let Some(text) = text else {
            return;
        };
        self.open_field(item, &text, false, window, cx);
    }

    /// Opens the label field over `item` with `text` selected; when `member`, it adds a member
    /// to class `item` instead of renaming it (WYSIWY-23).
    pub(crate) fn open_field(
        &mut self,
        item: Item,
        text: &str,
        member: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_field(FieldTarget::Item(item), text, member, window, cx);
    }

    pub(crate) fn edit_group_title(
        &mut self,
        id: String,
        center: Pt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.doc.chart.subgraph(&id) else {
            return;
        };
        let title = group.title.text.clone();
        self.drag = None;
        self.select(Vec::new(), cx);
        self.start_field(FieldTarget::Group(id, center), &title, false, window, cx);
    }

    fn start_field(
        &mut self,
        target: FieldTarget,
        text: &str,
        member: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.replace('\n', "<br>");
        let initial = text.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
        // The field takes focus after the event that opened it, which may focus the drawing.
        let field = input.clone();
        cx.defer_in(window, move |_, window, cx| {
            field.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        });
        let subscription =
            cx.subscribe_in(&input, window, |v, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => v.commit_label(window, cx),
                InputEvent::Blur => v.finish_label(window, cx),
                InputEvent::Change | InputEvent::Focus => {}
            });
        self.label = Some(LabelEdit {
            target,
            input,
            member,
            initial,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Applies the label field's text and closes it.
    pub fn commit_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_label(true, window, cx);
        window.focus(&self.drawing_focus, cx);
    }

    /// Commit without stealing focus from the next editor or canvas object.
    pub(crate) fn finish_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_label(false, window, cx);
    }

    fn apply_label(&mut self, explicit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self.label.take() else {
            return;
        };
        let value = label.input.read(cx).value();
        // A class member field starts with a proposed declaration. Only Enter
        // should insert that placeholder when the user has not edited it.
        if !(explicit && label.member) && *value == *label.initial {
            cx.notify();
            return;
        }
        match label.target {
            FieldTarget::Tile(index) => {
                let title = value.trim();
                if let Some(p) = &mut self.doc.project
                    && p.active == index
                    && !title.is_empty()
                    && p.graphs[index].name != title
                {
                    let old = std::mem::replace(&mut p.graphs[index].name, title.to_owned());
                    self.history
                        .push(Change::Title(index, old, title.to_owned()));
                    self.future.clear();
                    self.board.dirty = true;
                    window.set_window_title(&self.doc.title());
                }
            }
            FieldTarget::Group(id, _) => {
                if let Some(edit) = edit::set_subgraph_title(
                    &self.doc.source,
                    &id,
                    &value.trim().replace("<br>", "\n"),
                ) {
                    self.apply(edit, window, cx);
                }
            }
            FieldTarget::Item(item) => {
                let text = value.replace("<br>", "\n");
                let src = &self.doc.source;
                if label.member {
                    if let Item::Node(id) = &item
                        && let Some(edit) = sirene_core::class::edit::add_member(src, id, &text)
                    {
                        self.record(edit, window, cx);
                    }
                } else if self.doc.scene_edits() {
                    if let Some(edit) = self.sequence_rename(&item, &text) {
                        self.record(edit, window, cx);
                    }
                } else if let Some(g) = self.doc.graph() {
                    if let Some(edit) = self.graph_rename(g, &item, &text) {
                        self.record(edit, window, cx);
                    }
                } else {
                    let edit = match &item {
                        Item::Node(id) => edit::set_node_label(src, id, &text),
                        Item::Edge(i) => edit::set_edge_label(src, *i, &text),
                    };
                    if let Some(edit) = edit {
                        self.apply(edit, window, cx);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Closes the label field without applying it, returning focus to the drawing.
    pub fn cancel_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.label.take().is_some() {
            window.focus(&self.drawing_focus, cx);
            cx.notify();
        }
    }

    /// Where the label field goes: over the item, at least `min` wide.
    pub(crate) fn label_field(
        &mut self,
        window: &Window,
        min: Pixels,
    ) -> Option<(Entity<InputState>, Point<Pixels>, Pixels)> {
        let label = self.label.as_ref()?;
        let input = label.input.clone();
        let origin = self.viewport.get().origin;
        let (left, cy, width) = match label.target.clone() {
            FieldTarget::Item(item) => {
                let (lo, hi) = self.item_bounds(&item, window)?;
                let width = (hi.x - lo.x).max(min);
                let mid = point((lo.x + hi.x) / 2., (lo.y + hi.y) / 2.);
                return Some((
                    input,
                    point(mid.x - width / 2., mid.y - px(16.)) - origin,
                    width,
                ));
            }
            FieldTarget::Tile(i) => {
                let at = self.placement(window);
                let tile = self.board.tiles.get(i)?;
                (
                    at.origin.x,
                    at.origin.y - px(crate::board::HEADER * at.zoom / 2.),
                    px(tile.width() * at.zoom),
                )
            }
            FieldTarget::Group(_, center) => {
                let mid = self.placement(window).map(center);
                (mid.x - min / 2., mid.y, min)
            }
        };
        let view = self.frame();
        let width = width.max(min).min(px(420.)).min(view.size.width);
        let x = left
            .min(view.origin.x + view.size.width - width)
            .max(view.origin.x);
        let y = (cy - px(16.))
            .min(view.origin.y + view.size.height - px(32.))
            .max(view.origin.y);
        Some((input, point(x, y) - origin, width))
    }
}
