//! Project creation commands shared by the explorer and the canvas.
use super::*;
use crate::project::Graph;
use crate::starters::{self, Creation, Entry};
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use sirene_core::{diagram::Kind, scene::Pt};

pub(in crate::viewer) enum Destination {
    Root,
    Directory(String),
    Row(usize, Rc<Graph>),
    Canvas(Pt),
}

#[derive(Clone, Copy)]
enum Create {
    Diagram(&'static str),
    Card,
    Directory,
}

impl Destination {
    fn create(&self, command: Create, v: &mut Viewer, w: &mut Window, cx: &mut Context<Viewer>) {
        let Some(p) = &v.doc.project else { return };
        let directory = match self {
            Self::Root => "",
            Self::Directory(dir) => {
                if !p.directories.contains(dir) {
                    return;
                }
                dir.as_str()
            }
            Self::Row(i, graph) => {
                if p.graphs.get(*i) != Some(graph.as_ref()) {
                    return;
                }
                v.dismiss_alignment(cx);
                v.show_block(*i, w, cx);
                graph.directory()
            }
            Self::Canvas(pos) => {
                let source = match command {
                    Create::Directory => return v.new_directory(w, cx),
                    Create::Card => "",
                    Create::Diagram(source) => source,
                };
                let mut g = Graph::new(
                    p.graphs.len(),
                    source,
                    Kind::of(source).lang(),
                    [pos.x, pos.y],
                );
                let card = matches!(command, Create::Card);
                if card {
                    g.language = "markdown".into();
                    g.name = format!("Note {}", p.graphs.len() + 1);
                }
                v.place_object(g, false, None, w, cx);
                if card {
                    v.edit_card(w, cx);
                }
                return;
            }
        };
        v.explorer.filter = None;
        match command {
            Create::Diagram(source) => v.new_diagram(source, Some(directory), w, cx),
            Create::Card => v.new_note_in(Some(directory), w, cx),
            Create::Directory => v.directory_prompt(directory, w, cx),
        }
    }
}

pub(in crate::viewer) fn creation_menu(
    menu: PopupMenu,
    viewer: gpui::WeakEntity<Viewer>,
    target: Destination,
    path: Option<PathBuf>,
    w: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let target = Rc::new((viewer, target, path));
    let item = move |name: &'static str, command| {
        let target = target.clone();
        PopupMenuItem::new(name).on_click(move |_, w, cx| {
            let (viewer, destination, path) = target.as_ref();
            let _ = viewer.update(cx, |v, cx| {
                if v.doc.path == *path {
                    destination.create(command, v, w, cx);
                }
            });
        })
    };
    starters::CREATION
        .into_iter()
        .fold(menu, |menu, (name, command)| match command {
            Creation::Flowchart => {
                menu.item(item(name, Create::Diagram(crate::document::STARTER)).icon(Glyph::Plus))
            }
            Creation::Card => menu.item(item(name, Create::Card)),
            Creation::Directory => menu.item(item(name, Create::Directory)),
            Creation::Templates => {
                let example = item.clone();
                menu.submenu(name, w, cx, move |m, w, cx| {
                    crate::starters::entries().fold(m, |m, entry| match entry {
                        Entry::Example((name, source)) => {
                            m.item(example(name, Create::Diagram(source)))
                        }
                        Entry::Separator => m.separator(),
                        Entry::Group(title, group) => {
                            let example = example.clone();
                            m.submenu(title, w, cx, move |m, _, _| {
                                group.iter().fold(m, |m, &(name, source)| {
                                    m.item(example(name, Create::Diagram(source)))
                                })
                            })
                        }
                    })
                })
            }
        })
}
