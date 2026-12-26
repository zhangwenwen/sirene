//! Project-first launch surface. Only explicit New creates a scratch diagram.
use super::*;
use gpui::FontWeight;
use gpui::component::{Icon, IconName as Glyph};

impl Viewer {
    pub(super) fn welcome_screen(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.theme();
        let (bg, fg, muted, hover, rule) = (
            t.background,
            t.foreground,
            t.muted_foreground,
            t.list_hover,
            t.border,
        );
        let projects = settings::state(cx)
            .recent
            .iter()
            .filter(|p| crate::project::is_project(p))
            .cloned()
            .collect::<Vec<_>>();
        let error = self
            .notice
            .clone()
            .or_else(|| crate::last_app_error(cx).map(|e| e.report()));
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                div().debug_selector(|| "welcome-workspace".into()).child(
                    Button::new("welcome-workspace")
                        .primary()
                        .icon(Glyph::Folder)
                        .label("New Workspace")
                        .tooltip("Folder with separate diagrams, notes and images")
                        .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::NewWorkspace), cx)),
                ),
            )
            .child(
                div().debug_selector(|| "welcome-project".into()).child(
                    Button::new("welcome-project")
                        .icon(Glyph::Plus)
                        .label("New Project")
                        .tooltip("Single .sirene file")
                        .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::NewProject), cx)),
                ),
            )
            .child(
                div().debug_selector(|| "welcome-open".into()).child(
                    Button::new("welcome-open")
                        .icon(Glyph::FolderOpen)
                        .label("Open…")
                        .tooltip("Open a project.sirene, diagram or Markdown file")
                        .on_click(|_, w, cx| w.dispatch_action(Box::new(Open), cx)),
                ),
            );
        let recent = div()
            .flex()
            .flex_col()
            .gap_1()
            .when(projects.is_empty(), |d| {
                d.child(
                    div()
                        .debug_selector(|| "welcome-empty".into())
                        .py_3()
                        .text_sm()
                        .text_color(muted)
                        .child("Open or create a project to see it here."),
                )
            })
            .children(projects.into_iter().enumerate().map(|(i, path)| {
                let workspace = path.file_name().is_some_and(|n| n == "project.sirene");
                let name = if workspace {
                    path.parent().and_then(|dir| dir.file_name())
                } else {
                    path.file_stem()
                }
                .or_else(|| path.file_name())
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
                div()
                    .id(("welcome-recent", i))
                    .debug_selector(move || format!("welcome-recent-{i}"))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .child(
                        Icon::new(if workspace {
                            Glyph::Folder
                        } else {
                            Glyph::FileText
                        })
                        .size(px(20.))
                        .text_color(muted),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(path.display().to_string()),
                            ),
                    )
                    .on_click(cx.listener(move |v, _, window, cx| {
                        if !path.is_file() {
                            v.notice = Some(format!(
                                "Cannot find {}. Use Open to locate the project.",
                                path.display()
                            ));
                            cx.notify();
                            return;
                        }
                        v.show_paths(std::slice::from_ref(&path), window, cx);
                    }))
            }));
        div()
            .debug_selector(|| "welcome".into())
            .track_focus(&self.focus)
            .on_action(cx.listener(|v, a: &crate::NewDiagram, w, cx| {
                v.set_document(Document::starting(a.source), w, cx)
            }))
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::about))
            .on_action(
                cx.listener(|v, _: &crate::New, w, cx| v.set_document(Document::untitled(), w, cx)),
            )
            .flex()
            .flex_col()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .children(self.menu_bar.clone().map(|bar| {
                div()
                    .h(px(30.))
                    .flex_none()
                    .border_b_1()
                    .border_color(rule)
                    .child(bar)
            }))
            .child(
                div()
                    .id("welcome-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_6()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(620.))
                            .mx_auto()
                            .py_10()
                            .flex()
                            .flex_col()
                            .gap_6()
                            .child(
                                div()
                                    .text_size(px(32.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Sirene"),
                            )
                            .child(actions)
                            .when_some(error, |d, e| {
                                d.child(div().text_sm().text_color(t.danger).child(e))
                            })
                            .child(
                                div()
                                    .border_b_1()
                                    .border_color(rule)
                                    .pb_2()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Recent Projects"),
                            )
                            .child(recent),
                    ),
            )
    }
}
