//! Project objects are selected independently of nodes in the active diagram.
use super::*;
use crate::board::Snapshot;
use crate::drawing::Change;
use crate::export::Format;
use crate::project::Graph;
use gpui::MouseDownEvent;
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use std::collections::{BTreeSet, HashMap};

#[derive(Default, Clone, Copy)]
pub(crate) struct Options {
    pub omit_notes: bool,
    pub omit_links: bool,
    pub transparent: Option<bool>,
}

// Keep only inserted/removed objects and the link tables, never an entire
// workspace snapshot with old save stamps or unrelated source buffers.
pub(crate) struct Edit {
    added: bool,
    objects: Vec<(usize, Graph)>,
    full: wires::Wiring,
    reduced: wires::Wiring,
    active_full: usize,
    active_reduced: usize,
}

impl Viewer {
    pub(crate) fn batch_press(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if self.doc.project.is_none() || !self.board.enabled() || self.focused_group() {
            return false;
        }
        let hit = self.board_hit(e.position);
        if e.modifiers.shift {
            if let Some((i, header)) = hit {
                if !header && !self.board.tiles[i].card {
                    return false;
                }
                let mut ids = std::mem::take(&mut self.tiles_selected);
                self.select(vec![], cx);
                if !ids.insert(i) {
                    ids.remove(&i);
                }
                self.tiles_selected = ids;
                self.drag = None;
            } else {
                self.drag = Some(Drag::BoxSelect {
                    tiles: true,
                    start: e.position,
                    at: e.position,
                });
            }
            cx.notify();
            return true;
        }
        if let Some((i, header)) = hit
            && self.tiles_selected.len() > 1
            && self.tiles_selected.contains(&i)
            && (header || self.board.tiles[i].card)
            && e.click_count == 1
        {
            self.drag = Some(Drag::BatchMove {
                start: e.position,
                anchor: i,
                before: Snapshot::capture(self),
            });
            return true;
        }
        false
    }

    pub(crate) fn select_tiles_in(
        &mut self,
        a: Point<Pixels>,
        b: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let camera = Board::camera(self.frame(), self.zoom, self.pan);
        let area = Bounds::from_corners(
            gpui::point(a.x.min(b.x), a.y.min(b.y)),
            gpui::point(a.x.max(b.x), a.y.max(b.y)),
        );
        let mut ids = std::mem::take(&mut self.tiles_selected);
        self.select(vec![], cx);
        for (i, t) in self.board.tiles.iter().enumerate() {
            if t.bounds(&camera).intersects(&area) {
                ids.insert(i);
            }
        }
        self.tiles_selected = ids;
        cx.notify();
    }

    pub(crate) fn finish_batch_move(
        &mut self,
        before: Snapshot,
        anchor: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !before.matches(&self.board) && self.config.snap_grid {
            let step = self.config.grid_spacing as f32;
            let mut positions = Snapshot::capture(self).positions;
            let a = positions[anchor];
            let snap = |x: f32| (x / step).round() * step - x;
            for &i in &self.tiles_selected {
                positions[i].x += snap(a.x);
                positions[i].y += snap(a.y - crate::board::HEADER);
            }
            self.place_tiles(&positions);
        }
        self.commit_positions(before, w, cx);
    }

    pub(super) fn commit_positions(
        &mut self,
        before: Snapshot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !before.matches(&self.board) {
            self.history
                .push(Change::Layout(before, Snapshot::capture(self)));
            self.future.clear();
            w.set_window_title(&self.doc.title());
        }
        cx.notify();
    }

    pub(crate) fn delete_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.change_objects(false, w, cx);
    }

    pub(crate) fn change_objects(&mut self, added: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let ids = &self.tiles_selected;
        if ids.is_empty() || ids.last().is_some_and(|&i| i >= p.graphs.len()) {
            return;
        }
        if !added && ids.len() == p.graphs.len() {
            self.refused(
                "delete",
                Some("Keep at least one object in the project"),
                cx,
            );
            return;
        }
        if !added && ids.len() == 1 && ids.contains(&p.active) {
            self.remove_tile(w, cx);
            return;
        }
        let old = p.active;
        let before = wires::Wiring::capture(p);
        let objects: Vec<_>;
        if added {
            let start = p.graphs.len();
            let dx = self.board.extent().1.x + crate::board::GAP
                - ids
                    .iter()
                    .map(|&i| p.graphs[i].position[0])
                    .fold(f32::INFINITY, f32::min);
            for &i in ids {
                let mut g = p.graphs[i].clone();
                g.id = None;
                g.file = None;
                g.name.push_str(" copy");
                g.position[0] += dx;
                p.graphs.push(g);
            }
            p.assign_ids();
            let mapping: HashMap<_, _> = ids
                .iter()
                .zip(start..)
                .filter_map(|(&i, j)| Some((p.graphs[i].id?, p.graphs[j].id?)))
                .collect();
            for g in &mut p.graphs[start..] {
                g.links.retain_mut(|l| {
                    if let Some(&id) = mapping.get(&l.target) {
                        l.target = id;
                        true
                    } else {
                        false
                    }
                });
            }
            if p.folder() {
                let root = self.doc.path.as_deref().and_then(std::path::Path::parent);
                for (&i, j) in ids.iter().zip(start..) {
                    let dir = p.graphs[i].directory().to_owned();
                    p.assign_in(root, Some((j, &dir)));
                }
            }
            p.active = start;
            objects = (start..p.graphs.len())
                .map(|i| (i, p.graphs[i].clone()))
                .collect();
        } else {
            objects = ids.iter().map(|&i| (i, p.graphs[i].clone())).collect();
            let removed: BTreeSet<_> = objects.iter().filter_map(|(_, g)| g.id).collect();
            for &i in ids.iter().rev() {
                p.graphs.remove(i);
            }
            for g in &mut p.graphs {
                g.links.retain(|l| !removed.contains(&l.target));
            }
            p.active = (old - ids.range(..old).count()).min(p.graphs.len() - 1);
        }
        let after = wires::Wiring::capture(p);
        let (full, reduced, active_full, active_reduced) = if added {
            (after, before, p.active, old)
        } else {
            (before, after, old, p.active)
        };
        let selected = objects.iter().map(|(i, _)| *i).collect();
        self.history.push(Change::Batch(Box::new(Edit {
            added,
            objects,
            full,
            reduced,
            active_full,
            active_reduced,
        })));
        self.future.clear();
        self.refresh_tiles(w, cx);
        if added {
            self.tiles_selected = selected;
        }
    }

    pub(crate) fn restore_batch(
        &mut self,
        edit: &Edit,
        redo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(p) = &mut self.doc.project else {
            return false;
        };
        let insert = edit.added == redo;
        let current = wires::Wiring::capture(p);
        if insert {
            if current != edit.reduced {
                return false;
            }
            for (i, g) in &edit.objects {
                p.graphs.insert(*i, g.clone());
            }
            edit.full.restore(p);
            p.active = edit.active_full;
        } else {
            if current != edit.full
                || edit
                    .objects
                    .iter()
                    .any(|(i, g)| p.graphs.get(*i) != Some(g))
            {
                return false;
            }
            for (i, _) in edit.objects.iter().rev() {
                p.graphs.remove(*i);
            }
            edit.reduced.restore(p);
            p.active = edit.active_reduced;
        }
        self.refresh_tiles(w, cx);
        if insert {
            self.tiles_selected = edit.objects.iter().map(|(i, _)| *i).collect();
        }
        true
    }
}

pub(super) fn menu(
    viewer: &gpui::WeakEntity<Viewer>,
    menu: PopupMenu,
    w: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(entity) = viewer.upgrade() else {
        return menu;
    };
    let v = entity.read(cx);
    let n = v.tiles_selected.len();
    let single = v.tiles_selected.first().copied().filter(|_| n == 1);
    let selection = Rc::new(v.tiles_selected.clone());
    let path = v.doc.path.clone();
    let options = v.selection_options;
    let clear = v.selection_transparent();
    let weak = viewer.clone();
    let item = move |label: &'static str,
                     cmd: fn(&mut Viewer, &mut Window, &mut Context<Viewer>)| {
        let weak = weak.clone();
        let selection = selection.clone();
        let path = path.clone();
        PopupMenuItem::new(label).on_click(move |_, w, cx| {
            let _ = weak.update(cx, |v, cx| {
                if v.doc.path != path || v.tiles_selected != *selection {
                    return;
                }
                cmd(v, w, cx);
                cx.notify();
            });
        })
    };
    let export = item.clone();
    let mut menu = menu.submenu(format!("Export Selection ({n})"), w, cx, move |m, w, cx| {
        let separate = export.clone();
        m.item(export("PNG", |v, w, cx| {
            v.export_selection(Format::Png, w, cx)
        }))
        .item(export("SVG", |v, w, cx| {
            v.export_selection(Format::Svg, w, cx)
        }))
        .item(export("Copy as Image", |v, w, cx| v.copy_tiles(w, cx)))
        .submenu("Export Individually", w, cx, move |m, _, _| {
            m.item(separate("PNG", |v, w, cx| {
                v.export_tiles_separately(Format::Png, w, cx)
            }))
            .item(separate("SVG", |v, w, cx| {
                v.export_tiles_separately(Format::Svg, w, cx)
            }))
        })
        .separator()
        .item(
            export("Include Notes", |v, _, _| {
                v.selection_options.omit_notes ^= true
            })
            .checked(!options.omit_notes),
        )
        .item(
            export("Include Connections", |v, _, _| {
                v.selection_options.omit_links ^= true
            })
            .checked(!options.omit_links),
        )
        .item(
            export("Transparent Background", |v, _, _| {
                v.selection_options.transparent = Some(!v.selection_transparent())
            })
            .checked(clear),
        )
    });
    if let Some(i) = single {
        return super::project_panel::explorer_menu(viewer.clone(), Some(i))(
            menu.separator(),
            w,
            cx,
        );
    }
    if n > 1 {
        menu = menu
            .item(item("Auto Layout Selection", |v, w, cx| {
                v.arrange_selection(None, w, cx)
            }))
            .item(item("Align Left", |v, w, cx| {
                v.arrange_selection(Some(true), w, cx)
            }))
            .item(item("Align Top", |v, w, cx| {
                v.arrange_selection(Some(false), w, cx)
            }));
    }
    menu.separator()
        .item(item("Duplicate Selection", |v, w, cx| {
            v.change_objects(true, w, cx)
        }))
        .item(item("Delete Selection", Viewer::delete_selection))
}
