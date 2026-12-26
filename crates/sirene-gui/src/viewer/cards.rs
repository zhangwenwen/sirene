//! Create, import and navigate project objects without changing Mermaid syntax.
use super::*;
use crate::project::{Graph, Link};
use sirene_core::{Error, diagram::Lang};

impl Viewer {
    pub(super) fn resize_card(&mut self, delta: i32, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let g = &mut p.graphs[p.active];
        if delta == 0 {
            g.collapsed = !g.collapsed;
        } else {
            g.width = Some((g.display_width(&self.config) as i32 + delta).clamp(160, 1200) as u16);
        }
        self.invalidate_drawing();
        w.set_window_title(&self.doc.title());
        cx.notify();
    }
    pub(crate) fn edit_card(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.doc.card().is_none() {
            return;
        }
        self.leave_canvas(w, cx);
        self.show_source = true;
        self.source.update(cx, |s, cx| s.focus(w, cx));
        cx.notify();
    }
    pub(super) fn new_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.new_note_in(None, w, cx);
    }
    pub(super) fn new_note_in(
        &mut self,
        directory: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.doc.project.as_ref() else {
            self.notice = Some("Save as a project to add Markdown cards".into());
            cx.notify();
            return;
        };
        let from = p.active;
        let anchor = self
            .selected_nodes()
            .first()
            .cloned()
            .or_else(|| self.selected_subgraph.clone());
        let mut g = Graph::new(0, "", Lang::Mermaid, [0., 0.]);
        g.language = "markdown".into();
        g.name = format!("Note {}", self.board.tiles.len() + 1);
        self.insert_object(g, directory, w, cx);
        if anchor.is_some() {
            self.toggle_relation(from, self.board.active, anchor, w, cx);
        }
        self.edit_card(w, cx);
    }
    pub(super) fn insert_object(
        &mut self,
        mut g: Graph,
        directory: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let active = &self.board.tiles[p.active];
        let mut x = active.origin.x + active.width() + 48.;
        let y = active.origin.y;
        // Keep a new note next to its context even on a wide board.
        if g.card() {
            let mut obstacles: Vec<_> = self
                .board
                .tiles
                .iter()
                .filter(|t| t.origin.y < y + 240. && t.origin.y + t.scene.height + 40. > y)
                .collect();
            obstacles.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
            for t in obstacles {
                if t.origin.x < x + g.display_width(&self.config) as f32 + 40. {
                    x = x.max(t.origin.x + t.width() + 48.);
                }
            }
        } else {
            x = self.board.extent().1.x + 40.;
        }
        g.position = [x, y];
        self.place_object(g, true, directory, w, cx);
    }
    pub(super) fn place_object(
        &mut self,
        mut g: Graph,
        focus: bool,
        directory: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let dir = directory
            .unwrap_or_else(|| p.graphs[p.active].directory())
            .to_owned();
        g.id = None;
        let i = p.graphs.len();
        p.graphs.push(g);
        if dir.is_empty() {
            p.assign_ids();
        } else {
            p.assign_in(
                self.doc.path.as_deref().and_then(std::path::Path::parent),
                Some((i, &dir)),
            );
            self.explorer.expand_path(&dir);
        }
        self.show_block(i, w, cx);
        let scene = self.scene(w);
        self.sync_board(w, scene);
        if focus {
            self.focus_diagram(i, w, cx);
        }
        w.set_window_title(&self.doc.title());
        cx.notify();
    }
    pub(super) fn reference(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let root = self.doc.path.as_deref().and_then(std::path::Path::parent);
        p.assign_files(root);
        let mut g = p.graphs[p.active].clone();
        g.links.clear();
        g.name.push_str(" ↗");
        self.insert_object(g, None, w, cx);
    }
    pub(super) fn import_objects(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut options = crate::open_options();
        options.multiple = true;
        let chosen = cx.prompt_for_paths(options);
        let path = self.doc.path.clone();
        cx.spawn_in(w, async move |this, cx| {
            let paths = match crate::dialog_result(chosen.await, "import failed") {
                Ok(Some(paths)) => paths,
                Ok(None) => return,
                Err(e) => {
                    let _ = this.update(cx, |v, cx| v.report_error(e, cx));
                    return;
                }
            };
            let results = cx
                .background_executor()
                .spawn(async move { paths.iter().map(|p| Graph::import(p)).collect::<Vec<_>>() })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                if path != v.doc.path {
                    return;
                }
                for result in results {
                    match result {
                        Ok(g) => v.insert_object(g, None, w, cx),
                        Err(e) => v.report_error(e, cx),
                    }
                }
            });
        })
        .detach();
    }
    pub(super) fn folder_copy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .doc
            .save_as_drops_edits(std::path::Path::new("project.sirene"))
            || self.doc.read_error.is_some()
        {
            self.report_error(
                Error::new("Save the original document before converting to a folder"),
                cx,
            );
            return;
        }
        let dir = crate::dialog_dir(self.doc.path.as_deref());
        let chosen = cx.prompt_for_new_path(&dir, Some("Workspace"));
        cx.spawn_in(w, async move |this, cx| {
            let folder = match crate::dialog_result(chosen.await, "choose new folder") {
                Ok(Some(p)) => p,
                Ok(None) => return,
                Err(e) => {
                    let _ = this.update(cx, |v, cx| v.report_error(e, cx));
                    return;
                }
            };
            let _ = this.update_in(cx, |v, w, cx| {
                if folder.exists() {
                    v.report_error(Error::new("Choose a new folder name"), cx);
                    return;
                }
                match v.project_snapshot().create_folder(&folder) {
                    Ok(path) => {
                        let next = Document::open(&path);
                        if let Some(e) = next.read_error.clone() {
                            v.report_error(e, cx);
                            return;
                        }
                        crate::note_recent(&path, cx);
                        v.set_document(next, w, cx);
                    }
                    Err(e) => v.report_error(e, cx),
                }
            });
        })
        .detach();
    }
    pub(super) fn toggle_relation(
        &mut self,
        from: usize,
        to: usize,
        node: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        if from == to || from >= p.graphs.len() || to >= p.graphs.len() {
            return;
        }
        let before = super::wires::Wiring::capture(p);
        p.assign_ids();
        let Some(target) = p.graphs[to].id else {
            return;
        };
        let kind = if p.graphs[to].card() {
            "annotation"
        } else {
            "reference"
        };
        let links = &mut p.graphs[from].links;
        if let Some(i) = links
            .iter()
            .position(|l| l.target == target && l.node == node && l.target_node.is_none())
        {
            links.remove(i);
        } else {
            links.push(Link {
                target_node: None,
                target,
                node,
                kind: kind.to_owned(),
            });
        }
        self.wire = None;
        self.commit_links(before, w, cx);
    }
}
