//! Directory operations affect the explorer, never the canvas coordinates.
use super::*;
use gpui::component::menu::{PopupMenu, PopupMenuItem};

impl Viewer {
    pub(crate) fn new_directory(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.directory_prompt("", w, cx);
    }

    fn directory_prompt(&mut self, parent: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.doc.project.is_none() {
            self.notice = Some("Open a workspace or project to add a directory".into());
            cx.notify();
            return;
        }
        self.leave_canvas(w, cx);
        self.show_project = true;
        self.explorer.collapsed = false;
        self.explorer.filter = None;
        self.explorer.listing = Listing::Canvas;
        let parent = parent.to_owned();
        let placeholder = if parent.is_empty() {
            "Directory name".to_owned()
        } else {
            format!("{parent}/…")
        };
        let input = cx.new(|cx| InputState::new(w, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(&input, w, move |v, field, event: &InputEvent, w, cx| {
            match event {
                InputEvent::PressEnter { .. } => {
                    let name = field.read(cx).value().trim().to_owned();
                    let dir = if parent.is_empty() {
                        name.clone()
                    } else {
                        format!("{parent}/{name}")
                    };
                    let Some(p) = v.doc.project.as_mut() else {
                        return;
                    };
                    if name.contains('/') || !crate::workspace::valid_directory(&dir) {
                        v.notice = Some(
                            "Enter one directory name without path separators or a leading dot"
                                .into(),
                        );
                    } else if !p.directories.insert(dir.clone()) {
                        v.notice = Some("Directory already exists".into());
                    } else {
                        v.notice = None;
                        v.explorer.directory_input = None;
                        v.explorer.expand_path(&dir);
                        w.set_window_title(&v.doc.title());
                        w.focus(&v.drawing_focus, cx);
                    }
                }
                InputEvent::Blur => v.explorer.directory_input = None,
                _ => return,
            }
            cx.notify();
        });
        self.explorer.directory_input = Some((input.clone(), sub));
        cx.defer_in(w, move |_, w, cx| input.update(cx, |s, cx| s.focus(w, cx)));
        cx.notify();
    }

    fn file_in_directory(&mut self, dir: &str, note: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.explorer.expand_path(dir);
        self.explorer.filter = None;
        if note {
            self.new_note(w, cx)
        } else {
            self.add_diagram(false, w, cx)
        }
        if let Some(p) = &mut self.doc.project {
            p.assign_in(
                self.doc.path.as_deref().and_then(std::path::Path::parent),
                Some((p.active, dir)),
            );
        }
        cx.notify();
    }

    fn remove_empty_directory(&mut self, dir: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let prefix = format!("{dir}/");
        if p.directories.iter().any(|d| d.starts_with(&prefix))
            || p.graphs.iter().any(|g| g.directory() == dir)
        {
            self.notice =
                Some("Move files and subdirectories out before removing a directory".into());
        } else {
            p.directories.remove(dir);
            self.explorer.closed_dirs.remove(dir);
            self.notice = None;
            w.set_window_title(&self.doc.title());
        }
        cx.notify();
    }

    pub(super) fn move_active_to(&mut self, dir: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.doc.project else {
            return;
        };
        let index = p.active;
        if p.graphs[index].directory() == dir {
            return;
        }
        let old = p.graphs[index].file.take();
        p.assign_in(
            self.doc.path.as_deref().and_then(std::path::Path::parent),
            Some((index, dir)),
        );
        // Linked instances continue sharing one source. Never unlink the old disk file.
        if old.is_some() {
            let next = p.graphs[index].file.clone();
            for g in &mut p.graphs {
                if g.file == old {
                    g.file.clone_from(&next);
                }
            }
        }
        self.explorer.expand_path(dir);
        self.explorer.filter = None;
        self.history.clear();
        self.future.clear();
        w.set_window_title(&self.doc.title());
        cx.notify();
    }
}

impl Explorer {
    pub(in crate::viewer) fn expand_path(&mut self, dir: &str) {
        self.closed_dirs.retain(|d| {
            dir != d
                && !dir
                    .strip_prefix(d.as_str())
                    .is_some_and(|s| s.starts_with('/'))
        });
    }

    pub(super) fn hidden(&self, dir: &str) -> bool {
        let mut current = dir;
        while !current.is_empty() {
            if self.closed_dirs.contains(current) {
                return true;
            }
            current = current.rsplit_once('/').map_or("", |(p, _)| p);
        }
        false
    }
}

pub(super) fn directory_menu(
    viewer: gpui::WeakEntity<Viewer>,
    dir: String,
    path: Option<std::path::PathBuf>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
    move |menu, _, _| {
        let item =
            |label: &'static str, run: fn(&mut Viewer, &str, &mut Window, &mut Context<Viewer>)| {
                let viewer = viewer.clone();
                let dir = dir.clone();
                let path = path.clone();
                PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    let _ = viewer.update(cx, |v, cx| {
                        if v.doc.path == path
                            && v.doc
                                .project
                                .as_ref()
                                .is_some_and(|p| p.directories.contains(&dir))
                        {
                            run(v, &dir, w, cx);
                        }
                    });
                })
            };
        menu.item(item("New Directory…", Viewer::directory_prompt))
            .item(item("New Flowchart", |v, d, w, cx| {
                v.file_in_directory(d, false, w, cx)
            }))
            .item(item("New Markdown card", |v, d, w, cx| {
                v.file_in_directory(d, true, w, cx)
            }))
            .separator()
            .item(item("Move active file here", Viewer::move_active_to))
            .item(item(
                "Remove empty directory",
                Viewer::remove_empty_directory,
            ))
    }
}
