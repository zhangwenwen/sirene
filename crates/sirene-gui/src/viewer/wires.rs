//! Project links never edit the diagram buffers.
use super::*;
use crate::project::{Link, Project};
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use sirene_core::scene::{Owner, Pt};

type Screen = Point<Pixels>;

#[derive(Clone, Copy)]
pub(crate) enum CanvasMenu {
    Empty(Pt),
    Object(usize),
    Selection,
    Wire,
}

#[derive(PartialEq)]
pub(crate) struct Wiring(Vec<(Option<u64>, Vec<Link>)>);
impl Wiring {
    pub(crate) fn capture(p: &Project) -> Self {
        Self(p.graphs.iter().map(|g| (g.id, g.links.clone())).collect())
    }
    pub(crate) fn restore(&self, p: &mut Project) {
        for (g, (id, links)) in p.graphs.iter_mut().zip(&self.0) {
            g.id = *id;
            g.links.clone_from(links);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Edit {
    Delete,
    Reverse,
    Style,
}

impl Viewer {
    pub(crate) fn commit_links(&mut self, before: Wiring, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.doc.project else { return };
        let after = Wiring::capture(p);
        if before != after {
            self.history
                .push(crate::drawing::Change::Links(before, after));
            self.future.clear();
            self.board.dirty = true;
            w.set_window_title(&self.doc.title());
        }
        cx.notify();
    }

    pub(crate) fn edit_wire(&mut self, edit: Edit, w: &mut Window, cx: &mut Context<Self>) {
        let Some((i, k)) = self.wire.take() else {
            return;
        };
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let Some(mut link) = p.graphs.get(i).and_then(|g| g.links.get(k)).cloned() else {
            return;
        };
        let before = Wiring::capture(p);
        match edit {
            Edit::Delete => {
                p.graphs[i].links.remove(k);
            }
            Edit::Style => {
                link.kind = if link.kind == "annotation" {
                    "reference"
                } else {
                    "annotation"
                }
                .into();
                p.graphs[i].links[k] = link;
                self.wire = Some((i, k));
            }
            Edit::Reverse => {
                let Some(j) = p.graphs.iter().position(|g| g.id == Some(link.target)) else {
                    return;
                };
                p.assign_ids();
                let Some(target) = p.graphs[i].id else { return };
                link.target = target;
                std::mem::swap(&mut link.node, &mut link.target_node);
                if p.graphs[j].links.iter().any(|l| same_ends(l, &link)) {
                    self.wire = Some((i, k));
                    self.notice = Some("Reverse link already exists".into());
                    cx.notify();
                    return;
                }
                p.graphs[i].links.remove(k);
                self.wire = Some((j, p.graphs[j].links.len()));
                p.graphs[j].links.push(link);
            }
        }
        self.commit_links(before, w, cx);
    }

    pub(crate) fn finish_wire(
        &mut self,
        node: Option<String>,
        at: Screen,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        if !self.viewport.get().contains(&at) {
            return;
        }
        let Some((j, header)) = self.board_hit(at) else {
            return;
        };
        let target_node = self.target_at(j, header, at);
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let i = p.active;
        if i == j || j >= p.graphs.len() {
            return;
        }
        let g = &p.graphs[j];
        let kind = if g.card() { "annotation" } else { "reference" };
        let before = Wiring::capture(p);
        p.assign_ids();
        let Some(target) = p.graphs[j].id else { return };
        let link = Link {
            target,
            node,
            target_node,
            kind: kind.into(),
        };
        let links = &mut p.graphs[i].links;
        let k = links
            .iter()
            .position(|l| same_ends(l, &link))
            .unwrap_or_else(|| {
                links.push(link);
                links.len() - 1
            });
        self.select(Vec::new(), cx);
        self.wire = Some((i, k));
        self.commit_links(before, w, cx);
    }

    fn target_at(&self, j: usize, header: bool, at: Screen) -> Option<String> {
        let camera = Board::camera(self.frame(), self.zoom, self.pan);
        let g = self.doc.project.as_ref()?.graphs.get(j)?;
        let tile = &self.board.tiles[j];
        let origin = camera.map(tile.origin);
        let pos = Pt::new(
            f32::from(at.x - origin.x) / self.zoom,
            f32::from(at.y - origin.y) / self.zoom,
        );
        if !header
            && !g.card()
            && sirene_core::diagram::Kind::of_lang(&g.source, Some(g.lang()))
                == sirene_core::diagram::Kind::Flowchart
        {
            let chart = sirene_core::flowchart::parse(&g.source).lower().flowchart;
            match tile.scene.hit(pos, 2. / self.zoom) {
                Some(Owner::Node(n)) => chart.nodes.get(n).map(|n| n.id.clone()),
                Some(Owner::Cluster(k)) => chart.subgraphs.get(k).map(|g| g.id.clone()),
                _ => None,
            }
        } else {
            None
        }
    }

    /// Highlight only the candidate under the pointer. Hit-test cached scenes
    /// during the drag and resolve source IDs once on release.
    pub(super) fn reconnect_highlight(
        &mut self,
        start: bool,
        at: Screen,
        w: &Window,
    ) -> Option<Bounds<Pixels>> {
        if !self.viewport.get().contains(&at) {
            return None;
        }
        let (scene, placement, slop) = if let Some((i, k)) = self.wire {
            let (j, header) = self.board_hit(at)?;
            let p = self.doc.project.as_ref()?;
            let target = p.graphs.get(i)?.links.get(k)?.target;
            let g = p.graphs.get(j)?;
            if (start && g.id == Some(target)) || (!start && i == j) {
                return None;
            }
            let tile = &self.board.tiles[j];
            let camera = Board::camera(self.frame(), self.zoom, self.pan);
            let bounds = tile.bounds(&camera);
            if header
                || g.card()
                || sirene_core::diagram::Kind::of_lang(&g.source, Some(g.lang()))
                    != sirene_core::diagram::Kind::Flowchart
            {
                return Some(bounds);
            }
            (
                tile.scene.clone(),
                Placement {
                    origin: camera.map(tile.origin),
                    zoom: self.zoom,
                },
                2.,
            )
        } else {
            if self.board.enabled()
                && !self.focused_group()
                && self.board_hit(at) != Some((self.board.active, false))
            {
                return None;
            }
            (self.scene(w), self.placement(w), 4.)
        };
        let delta = at - placement.origin;
        let pos = Pt::new(
            f32::from(delta.x) / placement.zoom,
            f32::from(delta.y) / placement.zoom,
        );
        if let Some(owner @ (Owner::Node(_) | Owner::Cluster(_))) =
            scene.hit(pos, slop / placement.zoom)
        {
            let (a, b) = scene.bounds(owner)?;
            return Some(Bounds::from_corners(placement.map(a), placement.map(b)));
        }
        self.wire?;
        let (j, _) = self.board_hit(at)?;
        Some(self.board.tiles[j].bounds(&Board::camera(self.frame(), self.zoom, self.pan)))
    }

    pub(crate) fn reconnect_wire(
        &mut self,
        (i, k): (usize, usize),
        start: bool,
        at: Screen,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((j, header)) = self.board_hit(at) else {
            return;
        };
        let anchor = self.target_at(j, header, at);
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let Some(mut link) = p.graphs.get(i).and_then(|g| g.links.get(k)).cloned() else {
            return;
        };
        let Some(old_target) = p.graphs.iter().position(|g| g.id == Some(link.target)) else {
            return;
        };
        let (from, to) = if start { (j, old_target) } else { (i, j) };
        if from == to {
            return;
        }
        if start {
            link.node = anchor;
        } else {
            link.target_node = anchor;
        }
        if let Some(id) = p.graphs[to].id {
            link.target = id;
            if p.graphs[from]
                .links
                .iter()
                .enumerate()
                .any(|(n, l)| (from, n) != (i, k) && same_ends(l, &link))
            {
                self.notice = Some("This connection already exists".into());
                return;
            }
            if from == i && link == p.graphs[i].links[k] {
                return;
            }
        }
        let before = Wiring::capture(p);
        p.assign_ids();
        let Some(id) = p.graphs[to].id else { return };
        link.target = id;
        if from == i {
            p.graphs[i].links[k] = link;
        } else {
            p.graphs[i].links.remove(k);
            self.wire = Some((from, p.graphs[from].links.len()));
            p.graphs[from].links.push(link);
        }
        self.commit_links(before, w, cx);
    }

    pub(crate) fn project_press(
        &mut self,
        at: Screen,
        right: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.canvas_menu = None;
        if self.wire.take().is_some() {
            cx.notify();
        }
        if self.doc.project.is_none() || self.focused_group() || !self.board.enabled() {
            return false;
        }
        let camera = Board::camera(self.frame(), self.zoom, self.pan);
        if right
            && !self.tiles_selected.is_empty()
            && self
                .board
                .hit(at, &camera)
                .is_some_and(|(i, _)| self.tiles_selected.contains(&i))
        {
            self.canvas_menu = Some(CanvasMenu::Selection);
            return true;
        }
        if !right && let Some(i) = self.board.port_hit(at, &camera) {
            self.show_block(i, w, cx);
            self.select(Vec::new(), cx);
            self.drag = Some(Drag::Wire {
                node: None,
                start: self.board.tiles[i].port(&camera).center(),
                at,
            });
            cx.notify();
            return true;
        }
        if let Some(key) = self.board.link_hit(at, &camera) {
            self.select(Vec::new(), cx);
            self.wire = Some(key);
            self.canvas_menu = Some(CanvasMenu::Wire);
            cx.notify();
            return true;
        }
        if !right {
            return false;
        }
        match self.board.hit(at, &camera) {
            Some((i, header)) => {
                self.show_block(i, w, cx);
                if !header && self.doc.card().is_none() {
                    return false;
                }
                self.canvas_menu = Some(CanvasMenu::Object(i));
            }
            None => {
                let d = at - camera.origin;
                self.canvas_menu = Some(CanvasMenu::Empty(Pt::new(
                    f32::from(d.x) / self.zoom,
                    f32::from(d.y) / self.zoom + crate::board::HEADER,
                )));
            }
        }
        self.select(Vec::new(), cx);
        true
    }
}

fn same_ends(a: &Link, b: &Link) -> bool {
    a.target == b.target && a.node == b.node && a.target_node == b.target_node
}

pub(super) fn menu(
    viewer: &gpui::WeakEntity<Viewer>,
    target: CanvasMenu,
    menu: PopupMenu,
    w: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let item = |label: &'static str, cmd: fn(&mut Viewer, &mut Window, &mut Context<Viewer>)| {
        let weak = viewer.clone();
        PopupMenuItem::new(label).on_click(move |_, w, cx| {
            let _ = weak.update(cx, |v, cx| cmd(v, w, cx));
        })
    };
    match target {
        CanvasMenu::Selection => super::batch::menu(viewer, menu, w, cx),
        CanvasMenu::Wire => menu
            .item(item("Reverse link", |v, w, cx| {
                v.edit_wire(Edit::Reverse, w, cx)
            }))
            .item(item("Toggle annotation / reference", |v, w, cx| {
                v.edit_wire(Edit::Style, w, cx)
            }))
            .separator()
            .item(item("Delete link", |v, w, cx| {
                v.edit_wire(Edit::Delete, w, cx)
            })),
        CanvasMenu::Object(i) => {
            super::project_panel::explorer_menu(viewer.clone(), Some(i))(menu, w, cx)
        }
        CanvasMenu::Empty(pos) => {
            let Some(entity) = viewer.upgrade() else {
                return menu;
            };
            let path = entity.read(cx).doc.path.clone();
            super::project_panel::creation_menu(
                menu,
                viewer.clone(),
                super::project_panel::Destination::Canvas(pos),
                path,
                w,
                cx,
            )
            .item(item("Import Files...", Viewer::import_objects))
            .separator()
            .item(item("Arrange All Diagrams", Viewer::arrange_board))
            .item(item("Fit Window", |v, w, cx| {
                v.fit_window(&FitWindow, w, cx)
            }))
        }
    }
}
