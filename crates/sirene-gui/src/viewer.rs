//! A window's document: the source pane beside the drawing (GUISHE-2, WYSIWY-1..6).

mod arrange;
pub(crate) mod batch;
mod cards;
mod folds;
pub(crate) mod guides;
mod inspection;
mod project_panel;
mod tools;
mod welcome;
pub(crate) mod wires;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::base::input::{Diagnostic, DiagnosticSeverity};
use gpui::component::input::{
    self as text, Editor, EditorState, Escape, Input, InputEvent, InputState, Position, RopeExt,
};
use gpui::component::menu::{AppMenuBar, ContextMenuExt};
use gpui::component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui::component::{ActiveTheme, Theme as KitTheme, ThemeMode};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, MouseButton, PinchEvent, Pixels, Point, PromptLevel,
    Render, ScrollEvent, Subscription, Task, Window, WindowAppearance, canvas, div, prelude::*, px,
};
use sirene_core::Severity;
use sirene_core::scene::{Scene, Theme};

use crate::board::{Board, BoardPainter};
use crate::document::{Disk, Document};
use crate::drawing::{Drag, Item, LabelEdit};
use crate::fonts::FontPanel;
use crate::paint::{self, Metrics, Placement};
use crate::settings::{self, Config, Settings};
use crate::styles::StylePanel;
use crate::{
    About, ActualSize, CloseWindow, FitWindow, NextDiagram, Open, PreviousDiagram, Redo, Reload,
    Save, SaveAs, SelectAll, ToggleFonts, ToggleSource, ToggleStyles, Undo, ZoomIn, ZoomOut,
};
use gpui::base::Disableable;
use gpui::component::button::{Button, ButtonVariants};

/// How often the file is checked for changes.
pub const POLL: Duration = Duration::from_millis(500);
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;
const ZOOM_STEP: f32 = 1.25;
/// The width of the styles panel (WYSIWY-17).
const STYLES_WIDTH: f32 = 240.0;
/// The status bar's height, the same with or without the diagram switcher (GUISHE-7).
const STATUS_HEIGHT: f32 = 32.0;

struct CanvasSession {
    camera: crate::project::View,
    hide_map: bool,
    entered_native: bool,
    seen_native: bool,
}

pub struct Viewer {
    pub(crate) welcome: bool,
    canvas_session: Option<CanvasSession>,
    tools: tools::Tools,
    pub(crate) wire: Option<(usize, usize)>,
    canvas_menu: Option<wires::CanvasMenu>,
    pub doc: Document,
    /// The source pane's editor.
    pub source: Entity<EditorState>,
    pub show_source: bool,
    show_project: bool,
    explorer: project_panel::Explorer,
    inspection: inspection::Inspection,
    folds: folds::CanvasFolds,
    /// The source pane's width, in pixels, as last dragged (GUISHE-11).
    pub source_width: f32,
    panes: Entity<ResizableState>,
    pub zoom: f32,
    /// Offset of the drawing from its resting place.
    pub pan: Point<Pixels>,
    pub dark: bool,
    /// Selected nodes and edges, in selection order (WYSIWY-9).
    pub selection: Vec<Item>,
    pub(crate) tiles_selected: std::collections::BTreeSet<usize>,
    pub(crate) selection_options: batch::Options,
    pub(crate) selected_subgraph: Option<String>,
    /// The open label field (WYSIWY-10).
    pub label: Option<LabelEdit>,
    pub(crate) drag: Option<Drag>,
    pub(crate) hide_map: bool,
    /// The subgraph the right-click menu was opened on (WYSIWY-16).
    pub menu_subgraph: Option<String>,
    /// The styles panel beside the drawing, and whether it is shown (WYSIWY-17).
    pub styles: Entity<StylePanel>,
    pub show_styles: bool,
    /// The fonts panel, built when first shown (GUISHE-14).
    pub fonts: Option<Entity<FontPanel>>,
    pub show_fonts: bool,
    /// The drawing's font, as the settings last had it.
    pub(crate) config: Config,
    autosave_elapsed: Duration,
    /// Source and board layout changes in drawing undo order.
    pub(crate) history: Vec<crate::drawing::Change>,
    pub(crate) future: Vec<crate::drawing::Change>,
    /// Fit the drawing once the drawing area is known (GUISHE-8).
    pub(crate) fit_pending: bool,
    /// The outcome of the last export or copy, shown in the status bar until the document
    /// changes (GUISHE-9).
    pub notice: Option<String>,
    /// The menus drawn in the window, where the platform has no menu bar (GUISHE-12).
    pub menu_bar: Option<Entity<AppMenuBar>>,
    /// The recent files the menu bar was last built with.
    menu_recent: Vec<PathBuf>,
    pub(crate) board: Board,
    name_field: Option<(Entity<InputState>, Subscription)>,
    scene: Option<Rc<Scene>>,
    /// The shape bar's icons, in the current theme (WYSIWY-15).
    icons: Option<Rc<Vec<Scene>>>,
    /// The drawing area from the last paint.
    pub(crate) viewport: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
    pub(crate) drawing_focus: FocusHandle,
    _watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

/// Room kept between the drawing and the edges of the drawing area, in screen pixels (GUISHE-2).
pub const PAD: f32 = 16.0;

/// The part of drawing area `area` a drawing is placed in: `PAD` in from each edge, and below
/// the shape bar when it is shown (GUISHE-2).
pub(crate) fn frame(area: Bounds<Pixels>, shape_bar: bool) -> Bounds<Pixels> {
    let top = if shape_bar {
        crate::shape_bar::CLEARANCE
    } else {
        PAD
    };
    let width = (area.size.width - px(2.0 * PAD)).max(px(1.0));
    let height = (area.size.height - px(top + PAD)).max(px(1.0));
    Bounds::new(
        area.origin + Point::new(px(PAD), px(top)),
        gpui::size(width, height),
    )
}

/// Where a drawing lands in `bounds`: centered when it fits, else at the top left, then moved
/// by `pan`.
pub(crate) fn place(
    scene: &Scene,
    zoom: f32,
    pan: Point<Pixels>,
    bounds: Bounds<Pixels>,
) -> Placement {
    let free_x = (bounds.size.width - px(scene.width * zoom)).max(px(0.0));
    let free_y = (bounds.size.height - px(scene.height * zoom)).max(px(0.0));
    Placement {
        origin: bounds.origin + Point::new(free_x / 2.0, free_y / 2.0) + pan,
        zoom,
    }
}

fn is_dark(a: WindowAppearance) -> bool {
    matches!(a, WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

/// Whether `window` draws dark: the Appearance setting, or the system's appearance.
fn effective_dark(window: &Window, cx: &App) -> bool {
    settings::config(cx)
        .appearance
        .is_dark(is_dark(window.appearance()))
}

fn configure(
    source: &mut EditorState,
    config: &Config,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    source.set_line_number(config.line_numbers, window, cx);
    source.set_soft_wrap(config.wrap, window, cx);
    let tab_size = config.tab_size;
    source.set_tab_size(
        text::TabSize {
            tab_size,
            hard_tabs: false,
        },
        cx,
    );
}

impl Viewer {
    pub fn new(doc: Option<Document>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let welcome = doc.is_none();
        let doc = doc.unwrap_or_else(|| Document::from_source(None, String::new()));
        let text = doc.editor_text().to_owned();
        let highlighter = crate::highlight::factory(doc.lang());
        let lang = doc.lang();
        let source = cx.new(|cx| {
            let mut state = EditorState::new(window, cx).default_value(text);
            configure(&mut state, &settings::config(cx).clone(), window, cx);
            state.set_highlighter_factory(highlighter, cx);
            crate::assist::install(&mut state, lang);
            state
        });
        let edits = cx.subscribe_in(&source, window, |v, _, e: &InputEvent, window, cx| {
            if let InputEvent::Change = e {
                v.edited(window, cx);
            }
        });
        let appearance = cx.observe_window_appearance(window, |v, window, cx| {
            v.set_dark(effective_dark(window, cx), cx);
        });
        // The Appearance setting, and the pane, follow the app's settings (GUISHE-10).
        let chosen = cx.observe_global_in::<Settings>(window, |v, window, cx| {
            v.set_dark(effective_dark(window, cx), cx);
            let config = settings::config(cx).clone();
            if v.config != config {
                if v.config.diagram_font != config.diagram_font
                    || v.config.note_font != config.note_font
                    || v.config.note_width != config.note_width
                    || v.config.note_math != config.note_math
                {
                    v.invalidate_drawing();
                    v.board.restyle = true;
                }
                if (v.config.tab_size, v.config.line_numbers, v.config.wrap)
                    != (config.tab_size, config.line_numbers, config.wrap)
                {
                    v.source
                        .update(cx, |s, cx| configure(s, &config, window, cx));
                }
                v.config = config;
            }
            cx.notify();
            // Open Recent changed: rebuild the window's menus.
            let recent = &settings::state(cx).recent;
            if let Some(bar) = &v.menu_bar
                && v.menu_recent != *recent
            {
                v.menu_recent = recent.clone();
                bar.update(cx, |bar, cx| bar.reload(cx));
            }
        });
        let resized = cx.observe_window_bounds(window, |_, window, cx| {
            let size = window.window_bounds().get_bounds().size;
            let size = (f32::from(size.width), f32::from(size.height));
            settings::remember(cx, |s| s.window = Some(size));
        });
        let watch = cx.spawn_in(window, async move |this, cx| {
            while this
                .update_in(cx, |v, window, cx| v.poll(window, cx))
                .is_ok()
            {
                cx.background_executor().timer(POLL).await;
            }
        });
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |v, cx| v.should_close(window, cx))
                .unwrap_or(true)
        });
        if !welcome {
            source.update(cx, |s, cx| s.focus(window, cx));
        }
        let dark = effective_dark(window, cx);
        KitTheme::change(theme_mode(dark), Some(window), cx);
        let remembered = settings::state(cx);
        let show_source = remembered.show_source;
        // A pane remembered from a wider window still leaves room for the drawing.
        let source_width = settings::source_width_in(
            remembered.source_width,
            f32::from(window.viewport_size().width),
        );
        let panes = cx.new(|_| ResizableState::default());
        let menu_bar = crate::IN_WINDOW_MENUS.then(|| AppMenuBar::new(cx));
        let menu_recent = settings::state(cx).recent.clone();
        let me = cx.entity().downgrade();
        let styles = cx.new(|cx| StylePanel::new(me, window, cx));
        let mut viewer = Self {
            welcome,
            canvas_session: None,
            tools: Default::default(),
            wire: None,
            canvas_menu: None,
            show_project: doc.project.is_some(),
            explorer: Default::default(),
            inspection: Default::default(),
            folds: Default::default(),
            doc,
            source,
            show_source,
            source_width,
            panes,
            zoom: 1.0,
            pan: Point::default(),
            dark,
            selection: Vec::new(),
            tiles_selected: Default::default(),
            selection_options: Default::default(),
            selected_subgraph: None,
            label: None,
            drag: None,
            hide_map: false,
            menu_subgraph: None,
            styles,
            show_styles: false,
            fonts: None,
            show_fonts: false,
            config: settings::config(cx).clone(),
            autosave_elapsed: Duration::ZERO,
            history: Vec::new(),
            future: Vec::new(),
            fit_pending: true,
            notice: None,
            menu_bar,
            menu_recent,
            board: Board::default(),
            name_field: None,
            scene: None,
            icons: None,
            viewport: Rc::default(),
            focus: cx.focus_handle(),
            drawing_focus: cx.focus_handle(),
            _watch: watch,
            _subscriptions: vec![edits, appearance, chosen, resized],
        };
        if welcome {
            window.set_window_title("Sirene");
            window.focus(&viewer.focus, cx);
        } else {
            viewer.refresh(window, cx);
        }
        viewer
    }

    /// Takes the editor's text after an edit (WYSIWY-2).
    pub(crate) fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_editor_text(true, window, cx);
    }

    pub(crate) fn take_editor_text(
        &mut self,
        follow_cursor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.source.read(cx).value().to_string();
        let old = self.doc.flows.as_ref().map(|f| f.active);
        if self.doc.set_source(text) {
            if follow_cursor && let Some(f) = &self.doc.flows {
                let line = self.source.read(cx).cursor_position().line as usize + 1;
                self.doc.show_block(f.at_line(line));
            }
            if old != self.doc.flows.as_ref().map(|f| f.active) {
                self.clear_block_state();
            }
            self.refresh(window, cx);
        }
    }

    pub(crate) fn invalidate_drawing(&mut self) {
        self.scene = None;
        self.board.dirty = true;
    }

    /// Redraws after the document changed: drawing, diagnostics, and title.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.invalidate_drawing();
        self.notice = None;
        self.prune();
        if self
            .tools
            .stack
            .iter()
            .any(|(id, _)| self.doc.chart.subgraph(id).is_none())
        {
            self.clear_focus();
        }
        let base = self.doc.source_offset();
        let (problems, source) = (&self.doc.problems, &self.doc.source);
        self.source.update(cx, |s, cx| {
            let text = s.text().clone();
            if let Some(set) = s.diagnostics_mut() {
                set.reset(&text);
                for p in problems {
                    let range = underline(source, p.range.clone());
                    let start = text.offset_to_position(base + range.start);
                    let mut end = text.offset_to_position(base + range.end);
                    if end == start {
                        end.character += 1;
                    }
                    let severity = match p.severity {
                        Severity::Error => DiagnosticSeverity::Error,
                        _ => DiagnosticSeverity::Warning,
                    };
                    set.push(
                        Diagnostic::new(start..end, p.message.clone()).with_severity(severity),
                    );
                }
            }
            cx.notify();
        });
        window.set_window_title(&self.doc.title());
        cx.notify();
    }

    /// Puts the document's text in the editor, keeping the cursor line where it still exists.
    fn load_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.doc.editor_text().to_owned();
        let highlighter = crate::highlight::factory(self.doc.lang());
        let lang = self.doc.lang();
        self.source.update(cx, |s, cx| {
            // A new document or block may be in another language.
            s.set_highlighter_factory(highlighter, cx);
            crate::assist::install(s, lang);
            if s.value().as_ref() == text {
                return;
            }
            let line = s.cursor_position().line;
            s.set_value(text, window, cx);
            let last = s.text().lines_len().saturating_sub(1) as u32;
            s.set_cursor_position(Position::new(line.min(last), 0), window, cx);
        });
        self.refresh(window, cx);
    }

    /// Checks the file for changes (WYSIWY-5).
    pub fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let conflicted = self.doc.disk_changed;
        match self.doc.poll() {
            // A conflict that went away changes the status bar.
            Disk::Unchanged if conflicted != self.doc.disk_changed => cx.notify(),
            Disk::Unchanged => {}
            Disk::Reloaded => self.after_reload(window, cx),
            Disk::Conflict => cx.notify(),
        }
        self.autosave(window, cx);
    }

    fn autosave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.config.autosave
            || self.doc.project.is_none()
            || self.doc.path.is_none()
            || self.doc.disk_changed
            || self.doc.read_error.is_some()
            || self.doc.write_error.is_some()
        {
            self.autosave_elapsed = Duration::ZERO;
            return;
        }
        self.autosave_elapsed += POLL;
        if self.autosave_elapsed < Duration::from_secs(30)
            || self.drag.is_some()
            || self.label.is_some()
            || self.name_field.is_some()
        {
            return;
        }
        self.autosave_elapsed = Duration::ZERO;
        if self.doc.is_edited() {
            // Apply the same on-disk conflict checks as Save, without authorizing an overwrite.
            self.write_file(window, cx, None);
        }
    }

    /// Shows `doc` in place of the current document.
    pub fn set_document(&mut self, doc: Document, window: &mut Window, cx: &mut Context<Self>) {
        let was_welcome = std::mem::take(&mut self.welcome);
        self.board = Board::default();
        self.doc = doc;
        self.autosave_elapsed = Duration::ZERO;
        self.show_fresh(window, cx);
        if was_welcome {
            if self.show_source && self.doc.project.is_none() {
                self.source.update(cx, |s, cx| s.focus(window, cx));
            } else {
                window.focus(&self.drawing_focus, cx);
            }
        }
    }

    /// Starts over on the diagram the document shows: no selection or drawing history, fitted.
    fn show_fresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_canvas(window, cx);
        self.show_project = self.doc.project.is_some();
        self.explorer = Default::default();
        self.inspection = Default::default();
        self.folds = Default::default();
        self.tools = Default::default();
        self.zoom = 1.0;
        self.pan = Point::default();
        self.fit_pending = true;
        self.reset_block(window, cx);
    }

    fn reset_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_block_state();
        self.load_source(window, cx);
        if let Some(f) = &self.doc.flows {
            let at = Position::new((f.start().1 - 1) as u32, 0);
            self.source
                .update(cx, |s, cx| s.set_cursor_position(at, window, cx));
        }
    }

    fn clear_block_state(&mut self) {
        self.wire = None;
        self.canvas_menu = None;
        self.clear_focus();
        self.tools.note = None;
        self.name_field = None;
        self.drag = None;
        self.menu_subgraph = None;
        self.selection.clear();
        self.tiles_selected.clear();
        self.selected_subgraph = None;
        self.label = None;
        self.history.clear();
        self.future.clear();
    }

    pub(crate) fn rename_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_canvas(window, cx);
        let Some(p) = &self.doc.project else {
            return;
        };
        self.show_project = true;
        self.explorer.filter = None;
        self.explorer.collapsed = false;
        self.explorer.expand_path(p.graphs[p.active].directory());
        self.explorer.scroll.scroll_to_item(p.active);
        let name = p.graphs[p.active].name.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let sub = cx.subscribe_in(&input, window, |v, field, e: &InputEvent, window, cx| {
            if matches!(
                e,
                InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur
            ) {
                let name = field.read(cx).value().trim().to_owned();
                if !name.is_empty()
                    && let Some(p) = &mut v.doc.project
                {
                    p.graphs[p.active].name = name;
                }
                if !matches!(e, InputEvent::Change) {
                    v.name_field = None;
                }
                v.board.dirty = true;
                window.set_window_title(&v.doc.title());
                if matches!(e, InputEvent::PressEnter { .. }) {
                    window.focus(&v.drawing_focus, cx);
                }
                cx.notify();
            }
        });
        self.name_field = Some((input.clone(), sub));
        cx.defer_in(window, move |_, window, cx| {
            input.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            })
        });
        cx.notify();
    }

    fn new_flowchart(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.new_diagram(crate::document::STARTER, None, w, cx);
    }

    fn new_diagram(
        &mut self,
        source: &str,
        directory: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &self.doc.project else { return };
        let graph = crate::project::Graph::new(
            p.graphs.len(),
            source,
            sirene_core::diagram::Kind::of(source).lang(),
            p.graphs[p.active].position,
        );
        self.append_diagram(graph, directory, w, cx);
    }

    fn duplicate_diagram(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.doc.project else { return };
        let mut graph = p.graphs[p.active].clone();
        graph.name.push_str(" copy");
        graph.file = None;
        graph.id = None;
        graph.links.clear();
        self.append_diagram(graph, None, w, cx);
    }

    fn append_diagram(
        &mut self,
        mut copy: crate::project::Graph,
        directory: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        copy.position[0] = self.board.extent().1.x + 40.;
        let fullscreen = self.canvas_session.is_some();
        self.place_object(copy, fullscreen, directory, window, cx);
        if fullscreen {
            // The explorer's inline title field is hidden in canvas mode.
            window.focus(&self.drawing_focus, cx);
        } else {
            self.fit_board(self.frame().size, 1., cx);
            self.rename_diagram(window, cx);
        }
    }

    /// Shows diagram block `i` of a Markdown file (WYSIWY-20).
    pub fn show_block(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_label(window, cx);
        if self.doc.show_block(i) {
            log::debug!("showing diagram {} of {}", i + 1, self.doc.name());
            if self.board.enabled() {
                self.board.active = i;
                if self.doc.project.is_some() && self.explorer.filter.is_none() {
                    self.explorer.scroll.scroll_to_item(i);
                }
                self.reset_block(window, cx);
            } else {
                self.show_fresh(window, cx);
            }
        }
    }

    /// Shows the next (or with `back`, the previous) block of a Markdown file, wrapping around.
    fn step_block(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((n, count, _)) = self.doc.block_info() else {
            return;
        };
        let i = if back {
            (n + count - 2) % count
        } else {
            n % count
        };
        self.focus_diagram(i, window, cx);
    }

    fn focus_diagram(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.show_block(i, window, cx);
        if self.board.enabled() {
            let scene = self.scene(window);
            let origin = self.board.tiles[i].origin;
            self.pan = Point::new(
                px(-(origin.x + scene.width / 2.) * self.zoom),
                px(-(origin.y + scene.height / 2.) * self.zoom),
            );
        }
    }

    /// For a Markdown file with a block: previous and next buttons (disabled for one block)
    /// around `Diagram N of M (line L)`.
    fn block_switcher(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (n, count, line) = self.doc.block_info()?;
        let step = |id: &'static str, label: &'static str, back: bool| {
            div().debug_selector(move || id.to_owned()).child(
                Button::new(id)
                    .ghost()
                    .compact()
                    .label(label)
                    .disabled(count < 2)
                    .on_click(cx.listener(move |v, _, window, cx| v.step_block(back, window, cx))),
            )
        };
        Some(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(step("previous-diagram", "<", true))
                .child(if self.doc.project.is_some() {
                    format!("{n} of {count}")
                } else if line == 0 {
                    // A Visio drawing's pages have no line.
                    format!("Page {n} of {count}")
                } else {
                    format!("Diagram {n} of {count} (line {line})")
                })
                .child(step("next-diagram", ">", false)),
        )
    }

    fn next_diagram(&mut self, _: &NextDiagram, window: &mut Window, cx: &mut Context<Self>) {
        self.step_block(false, window, cx);
    }

    fn previous_diagram(
        &mut self,
        _: &PreviousDiagram,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_block(true, window, cx);
    }

    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        if dark != self.dark {
            self.dark = dark;
            self.scene = None;
            self.icons = None;
            self.board.restyle = true;
            KitTheme::change(theme_mode(dark), None, cx);
            cx.notify();
        }
    }

    /// The colors drawn with, at the default text size.
    fn colors(&self) -> Theme {
        if self.dark { Theme::DARK } else { Theme::LIGHT }
    }

    /// The theme of the drawing and its exports, at the chosen text size.
    pub fn theme(&self) -> Theme {
        match self.config.diagram_font.size {
            Some(size) => self.colors().with_font_size(size),
            None => self.colors(),
        }
    }

    /// The font the drawing's text is measured and painted in.
    pub(crate) fn drawing_font(&self, window: &Window) -> gpui::Font {
        let mut font = window.text_style().font();
        if let Some(family) = &self.config.diagram_font.family {
            font.family = family.clone().into();
        }
        font
    }

    pub(crate) fn card_scene(
        &self,
        card: &crate::project::Graph,
        window: &Window,
        theme: &Theme,
    ) -> Scene {
        let mut font = self.drawing_font(window);
        if let Some(family) = &self.config.note_font.family {
            font.family = family.clone().into();
        }
        card.preview(&Metrics { window, font }, theme, &self.config)
    }

    /// The drawing, built on first use after a change.
    pub fn scene(&mut self, window: &Window) -> Rc<Scene> {
        let theme = self.theme();
        if let Some(scene) = &self.scene {
            return scene.clone();
        }
        let metrics = Metrics {
            window,
            font: self.drawing_font(window),
        };
        let block = self.doc.block_info().map_or(0, |(n, _, _)| n - 1);
        let overrides = self
            .folds
            .temporary
            .get(&block)
            .filter(|m| self.doc.project.is_none() && !m.is_empty() && self.doc.takes_shapes());
        let result = if let Some(card) = self.doc.card() {
            Ok(self.card_scene(card, window, &theme))
        } else if (self.tools.simplified && self.doc.takes_shapes())
            || overrides.is_some()
            || matches!(self.drag, Some(Drag::Move { .. }))
        {
            // Preview the layout without changing the editor buffer or undo history.
            let mut chart = self.doc.chart.clone();
            if let Some(folds) = overrides {
                crate::project::apply_folds(folds, &mut chart);
            }
            if self.tools.simplified {
                crate::project::simplify(&mut chart);
            }
            if let Some(Drag::Move {
                id,
                nodes,
                delta: (dx, dy),
                ..
            }) = &self.drag
            {
                for key in if nodes.is_empty() {
                    std::slice::from_ref(id)
                } else {
                    nodes.as_slice()
                } {
                    let offset = chart.subgraph_offsets.entry(key.clone()).or_default();
                    offset.0 += dx;
                    offset.1 += dy;
                }
            }
            sirene_core::scene::flowchart(&chart, &metrics, &self.doc.theme.apply(&theme))
        } else {
            self.doc.scene(&metrics, &theme)
        };
        let mut scene = match result {
            Ok(scene) => scene,
            Err(error) => {
                let error = error.context("cannot draw the document");
                log::error!("{}", error.report());
                self.notice = Some(error.report());
                crate::document::error_scene(&error, &theme)
            }
        };
        self.tools.whole = self.focused_group().then(|| Rc::new(scene.clone()));
        self.filter_focus(&mut scene);
        let scene = Rc::new(scene);
        self.update_fold_controls(&scene, &metrics);
        self.scene = Some(scene.clone());
        scene
    }

    /// The shape bar's icons, built on first use after the theme changes.
    fn icons(&mut self, window: &Window) -> Rc<Vec<Scene>> {
        let theme = self.colors();
        self.icons
            .get_or_insert_with(|| {
                let metrics = Metrics {
                    window,
                    font: window.text_style().font(),
                };
                Rc::new(crate::shape_bar::icons(&theme, &metrics))
            })
            .clone()
    }

    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        // A NaN zoom would stick, as every later zoom scales it.
        if !zoom.is_finite() {
            return;
        }
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if self.board.enabled() {
            self.pan *= zoom / self.zoom;
        }
        self.zoom = zoom;
        cx.notify();
    }

    fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom * ZOOM_STEP, cx);
    }

    fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom / ZOOM_STEP, cx);
    }

    fn actual_size(&mut self, _: &ActualSize, _: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(1.0, cx);
        self.pan = Point::default();
        if let Some(t) = self.board.tiles.get(self.board.active) {
            self.pan = Point::new(
                px(-t.origin.x - t.scene.width / 2.),
                px(-t.origin.y - t.scene.height / 2.),
            );
        }
    }

    /// Whether the shape bar is shown: for the diagrams whose nodes take shapes, Mermaid
    /// flowcharts (WYSIWY-15).
    pub fn shows_shape_bar(&self) -> bool {
        self.canvas_session.is_none() && self.doc.takes_shapes()
    }

    /// The part of the last painted drawing area the drawing is placed in (GUISHE-2).
    pub fn frame(&self) -> Bounds<Pixels> {
        frame(
            self.viewport.get(),
            self.canvas_session.is_none() && (self.shows_shape_bar() || self.board.enabled()),
        )
    }

    /// Zooms so the whole drawing fits the last painted drawing area.
    fn fit_window(&mut self, _: &FitWindow, window: &mut Window, cx: &mut Context<Self>) {
        let scene = self.scene(window);
        let view = self.frame().size;
        if self.focused_group() {
            self.fit_focus(window, cx);
            return;
        }
        if self.board.enabled() {
            self.fit_board(view, MAX_ZOOM, cx);
            return;
        }
        if scene.width > 0.0 && scene.height > 0.0 && view.width > px(0.0) {
            let fit =
                (f32::from(view.width) / scene.width).min(f32::from(view.height) / scene.height);
            self.pan = Point::default();
            self.set_zoom(fit, cx);
        }
    }

    /// Re-reads the file, asking first when that would drop unsaved edits.
    pub(crate) fn reload(&mut self, _: &Reload, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_label(window, cx);
        // An Untitled document has no file to re-read, so nothing to ask about.
        if self.doc.path.is_none() {
            return;
        }
        if !self.doc.is_edited() {
            self.reload_now(window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Discard your changes to {}?", self.doc.name()),
            Some("Reload replaces them with the file's text."),
            &["Reload", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(0) => {
                log::debug!("reload: discarding unsaved edits");
                let _ = this.update_in(cx, |v, window, cx| v.reload_now(window, cx));
            }
            Ok(_) => log::debug!("reload cancelled"),
            Err(error) => {
                let error = sirene_core::Error::with_source("reload confirmation failed", error);
                let _ = this.update(cx, |v, cx| v.report_error(error, cx));
            }
        })
        .detach();
    }

    fn reload_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.doc.reload();
        self.after_reload(window, cx);
    }

    fn after_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .doc
            .path
            .as_deref()
            .is_some_and(crate::project::is_project)
        {
            self.board = Board::default();
            self.show_fresh(window, cx);
        } else {
            self.load_source(window, cx);
        }
    }

    fn toggle_canvas(
        &mut self,
        _: &crate::ToggleCanvasFullscreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.leave_canvas(window, cx) {
            return;
        }
        let native = window.is_fullscreen();
        self.canvas_session = Some(CanvasSession {
            camera: self.current_view(),
            hide_map: self.hide_map,
            entered_native: !native,
            seen_native: native,
        });
        self.hide_map = true;
        window.focus(&self.drawing_focus, cx);
        if !native {
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    pub(crate) fn leave_canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(session) = self.canvas_session.take() else {
            return false;
        };
        if session.entered_native && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.zoom = session.camera.zoom;
        self.pan = gpui::point(px(session.camera.pan[0]), px(session.camera.pan[1]));
        self.hide_map = session.hide_map;
        window.focus(&self.drawing_focus, cx);
        cx.notify();
        true
    }

    fn toggle_source(&mut self, _: &ToggleSource, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_canvas(window, cx) && self.show_source {
            return;
        }
        self.show_source = !self.show_source;
        let shown = self.show_source;
        settings::remember(cx, |s| s.show_source = shown);
        settings::save(cx);
        if self.show_source {
            self.source.update(cx, |s, cx| s.focus(window, cx));
        } else {
            window.focus(&self.drawing_focus, cx);
        }
        cx.notify();
    }

    fn toggle_styles(&mut self, _: &ToggleStyles, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_canvas(window, cx) && self.show_styles {
            return;
        }
        self.show_styles = !self.show_styles;
        // Opening the panel edits the first class of the selection, if any (WYSIWY-17).
        if self.show_styles {
            let first = self
                .selected_nodes()
                .iter()
                .find_map(|id| self.doc.chart.node(id)?.classes.first().cloned());
            if first.is_some() {
                let chart = &self.doc.chart;
                self.styles
                    .update(cx, |p, cx| p.edit_in(first, chart, window, cx));
            }
        }
        cx.notify();
    }

    /// Shows the version, license, and home page in a dialog (GUISHE-15).
    fn about(&mut self, _: &About, window: &mut Window, cx: &mut Context<Self>) {
        crate::show_about(window, cx);
    }

    fn toggle_fonts(&mut self, _: &ToggleFonts, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_canvas(window, cx) && self.show_fonts {
            return;
        }
        self.show_fonts = !self.show_fonts;
        if self.show_fonts && self.fonts.is_none() {
            self.fonts = Some(cx.new(|cx| FontPanel::new(window, cx)));
        }
        cx.notify();
    }

    /// Saves to the file, asking for one first when there is none, and asking before replacing
    /// changes made on disk (WYSIWY-4). Resolves to whether the document was written.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        self.finish_label(window, cx);
        if self.doc.path.is_none() {
            return self.save_as(window, cx);
        }
        let Some(conflict) = self
            .doc
            .path
            .as_deref()
            .and_then(|path| self.doc.save_conflict(path))
        else {
            return Task::ready(self.write_file(window, cx, None));
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "{} changed on disk or could not be read. Overwrite it?",
                self.doc.name()
            ),
            Some("Saving replaces the existing file contents."),
            &["Overwrite", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(0) => {
                log::debug!("save: overwriting the changes made on disk");
                this.update_in(cx, |v, window, cx| {
                    v.write_file(window, cx, Some(&conflict))
                })
                .unwrap_or(false)
            }
            Ok(_) => {
                log::debug!("save cancelled");
                false
            }
            Err(error) => {
                let error = sirene_core::Error::with_source("overwrite confirmation failed", error);
                let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                false
            }
        })
    }

    /// Writes the document to its file. Returns whether it was written.
    fn write_file(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        approved: Option<&crate::document::SaveConflict>,
    ) -> bool {
        let view = self.camera_snapshot();
        if let Some(p) = &mut self.doc.project {
            p.view = Some(view);
        }
        let saved = self.doc.save_confirmed(approved).is_ok();
        self.refresh(window, cx);
        saved
    }

    /// Asks for a path and saves there.
    pub fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        self.save_dialog(false, window, cx)
    }

    fn project_snapshot(&self) -> crate::project::Project {
        let mut p = self.doc.to_project();
        if self.doc.project.is_none() {
            for (&index, extras) in &self.tools.temporary {
                if let Some(g) = p.graphs.get_mut(index) {
                    g.extras = extras.clone();
                }
            }
        }
        if self.board.enabled() {
            for (g, t) in p.graphs.iter_mut().zip(self.board.tiles.iter()) {
                g.position = [t.origin.x, t.origin.y];
            }
            p.view = Some(self.camera_snapshot());
        }
        p
    }

    fn camera_snapshot(&self) -> crate::project::View {
        if let Some(session) = &self.canvas_session {
            return session.camera;
        }
        self.tools
            .stack
            .first()
            .map_or_else(|| self.current_view(), |(_, v)| *v)
    }

    fn save_dialog(
        &mut self,
        project: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        self.finish_label(window, cx);
        let dir = crate::dialog_dir(self.doc.path.as_deref());
        let name = if project {
            let stem = self
                .doc
                .path
                .as_deref()
                .and_then(std::path::Path::file_stem)
                .and_then(|s| s.to_str())
                .unwrap_or("architecture");
            format!("{stem}.sirene")
        } else {
            match &self.doc.path {
                Some(_) => self.doc.name(),
                None => self.doc.suggested_name().to_owned(),
            }
        };
        let chosen = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let path = match crate::dialog_result(chosen.await, "save as dialog failed") {
                Ok(Some(path)) => path,
                Ok(None) => {
                    log::debug!("save as cancelled");
                    return false;
                }
                Err(error) => {
                    let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                    return false;
                }
            };
            if project && this.update(cx,|v,_|v.doc.project.as_ref().is_some_and(|p|p.folder())&&v.doc.path.as_ref()==Some(&path)).unwrap_or(false){
                let _=this.update(cx,|v,cx|v.report_error(sirene_core::Error::new("Choose a different file for the packed copy"),cx));return false;
            }
            if project && !crate::project::is_project(&path) {
                let error = sirene_core::Error::new("choose a .sirene filename to save a project");
                let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                return false;
            }
            log::debug!("save as {}", path.display());
            // A Markdown file's block saved alone leaves the file's other edits unsaved.
            let answer = match this.update_in(cx, |v, window, cx| {
                v.doc.save_as_drops_edits(&path).then(|| {
                    let message = if crate::project::is_project(&path) {
                        "The project includes all diagrams. Unsaved surrounding Markdown will be lost."
                    } else if sirene_core::markdown::is_markdown(&path) {
                        "Markdown keeps the diagrams but discards project names and layout."
                    } else {
                        "Only the active diagram will be saved. Other unsaved edits will be lost."
                    };
                    window.prompt(
                        PromptLevel::Warning,
                        &format!("Save in another format and leave {}?", v.doc.name()),
                        Some(message),
                        &["Save Diagram", "Cancel"],
                        cx,
                    )
                })
            }) {
                Ok(answer) => answer,
                Err(error) => {
                    log::error!("save as window no longer available: {error:#}");
                    return false;
                }
            };
            if let Some(answer) = answer {
                match answer.await {
                    Ok(0) => {}
                    Ok(_) => {
                        log::debug!("save as cancelled");
                        return false;
                    }
                    Err(error) => {
                        let error =
                            sirene_core::Error::with_source("save as confirmation failed", error);
                        let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                        return false;
                    }
                }
            }
            let conflict = this
                .update(cx, |v, _| v.doc.save_conflict(&path))
                .ok()
                .flatten();
            if conflict.is_some() {
                let answer = match this.update_in(cx, |v, window, cx| {
                    window.prompt(
                        PromptLevel::Warning,
                        &format!(
                            "{} changed on disk or could not be read. Overwrite it?",
                            v.doc.name()
                        ),
                        Some("Saving replaces the existing file contents."),
                        &["Overwrite", "Cancel"],
                        cx,
                    )
                }) {
                    Ok(answer) => answer,
                    Err(_) => return false,
                };
                match answer.await {
                    Ok(0) => {}
                    Ok(_) => return false,
                    Err(error) => {
                        let error =
                            sirene_core::Error::with_source("overwrite confirmation failed", error);
                        let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                        return false;
                    }
                }
            }
            this.update_in(cx, |v, window, cx| {
                let was_project = v.doc.project.is_some();
                let to_project = crate::project::is_project(&path);
                let snapshot = to_project.then(|| v.project_snapshot());
                let saved = v.doc.save_as_with_canvas(path.clone(), conflict.as_ref(), snapshot).is_ok();
                if saved {
                    crate::note_recent(&path, cx);
                    if was_project != to_project {
                        v.board = Board::default();
                        v.show_fresh(window, cx);
                    } else {
                        v.load_source(window, cx);
                    }
                } else {
                    v.refresh(window, cx);
                }
                saved
            })
            .unwrap_or(false)
        })
    }

    fn save_action(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(window, cx).detach();
    }

    fn save_as_action(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as(window, cx).detach();
    }

    fn create_project_in_place(
        &mut self,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.doc.path.clone();
        let chosen = crate::choose_project_location(folder, cx);
        cx.spawn_in(window, async move |this, cx| {
            let path = match crate::dialog_result(chosen.await, "choose project location") {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(e) => {
                    let _ = this.update(cx, |v, cx| v.report_error(e, cx));
                    return;
                }
            };
            let Ok(Some(confirmed)) = this.update_in(cx, |v, w, cx| {
                (v.doc.path == current && v.doc.project.is_some()).then(|| v.confirm_close(w, cx))
            }) else {
                return;
            };
            if !confirmed.await {
                return;
            }
            let _ = this.update_in(cx, |v, w, cx| {
                if v.doc.path != current {
                    return;
                }
                match crate::workspace::create_with(path, folder, v.config.project_start) {
                    Ok(path) => {
                        crate::note_recent(&path, cx);
                        v.set_document(Document::open(&path), w, cx);
                        w.focus(&v.drawing_focus, cx);
                    }
                    Err(e) => v.report_error(e, cx),
                }
            });
        })
        .detach();
    }

    /// Asks whether to save unsaved edits (WYSIWY-6). Resolves to whether the window may
    /// close.
    pub fn confirm_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        self.finish_label(window, cx);
        if !self.doc.is_edited() {
            return Task::ready(true);
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Save changes to {}?", self.doc.name()),
            Some("Your changes will be lost if you don't save them."),
            &["Save", "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(0) => {
                log::debug!("close: saving first");
                match this.update_in(cx, |v, window, cx| v.save(window, cx)) {
                    Ok(saved) => saved.await,
                    Err(_) => false,
                }
            }
            Ok(1) => {
                log::debug!("close: discarding unsaved edits");
                true
            }
            Ok(_) => {
                log::debug!("close cancelled");
                false
            }
            Err(error) => {
                let error = sirene_core::Error::with_source("close confirmation failed", error);
                let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                false
            }
        })
    }

    /// Closes the window once unsaved edits are dealt with.
    fn close_when_confirmed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirmed = self.confirm_close(window, cx);
        cx.spawn_in(window, async move |_, cx| {
            if confirmed.await {
                log::debug!("closing the window");
                let _ = cx.update(|window, cx| {
                    if settings::save_on_exit(cx) {
                        window.remove_window()
                    }
                });
            }
        })
        .detach();
    }

    fn close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.close_when_confirmed(window, cx);
    }

    /// The platform asks before closing the window, e.g. from its title bar.
    pub fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.finish_label(window, cx);
        if !self.doc.is_edited() {
            return settings::save_on_exit(cx);
        }
        self.close_when_confirmed(window, cx);
        false
    }

    /// An unedited Untitled window shows the first chosen file itself; otherwise the app opens
    /// new windows.
    fn open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_label(window, cx);
        if !self.is_blank() {
            cx.propagate();
            return;
        }
        let chosen = cx.prompt_for_paths(crate::open_options());
        cx.spawn_in(window, async move |this, cx| {
            match crate::dialog_result(chosen.await, "open dialog failed") {
                Ok(Some(paths)) => {
                    let _ = this.update_in(cx, |v, window, cx| v.show_paths(&paths, window, cx));
                }
                Ok(None) => log::debug!("open cancelled"),
                Err(error) => {
                    let _ = this.update(cx, |v, cx| v.report_error(error, cx));
                }
            }
        })
        .detach();
    }

    /// Whether this window shows an unedited Untitled document.
    pub fn is_blank(&self) -> bool {
        self.doc.path.is_none() && !self.doc.is_edited()
    }

    /// Shows the first path here when this window is blank and no other window shows it, and
    /// opens the rest as `open_paths` does.
    pub fn show_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let rest = match paths.split_first() {
            Some((first, rest)) if self.is_blank() && !crate::focus_existing(first, cx) => {
                crate::note_recent(first, cx);
                self.set_document(Document::open(first), window, cx);
                rest
            }
            _ => paths,
        };
        crate::open_paths(rest, cx).detach();
    }

    /// Keep the point under the gesture fixed even when the drawing stops fitting
    /// the frame, or the zoom reaches a limit.
    fn zoom_at(
        &mut self,
        position: Point<Pixels>,
        factor: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let old = self.zoom;
        if self.board.enabled() {
            self.set_zoom(old * factor, cx);
            self.pan += (position - self.frame().center()) * (1. - self.zoom / old);
        } else {
            let offset = position - self.placement(window).origin;
            self.set_zoom(old * factor, cx);
            let new_offset = position - self.placement(window).origin;
            self.pan += new_offset - offset * (self.zoom / old);
        }
    }

    fn pinch(&mut self, e: &PinchEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.inspection.aligned.is_some() {
            return;
        }
        if e.delta.is_finite() && e.delta != 0. {
            self.zoom_at(
                e.position,
                1. + e.delta * self.config.zoom_speed as f32 / 100.,
                window,
                cx,
            );
        }
    }

    fn scroll(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.inspection.aligned.is_some() {
            return;
        }
        let delta = e.delta.pixel_delta(px(20.0));
        if e.modifiers.secondary(cx) != (self.config.scroll == settings::Scroll::Zoom) {
            let factor = (-f32::from(delta.y) * self.config.zoom_speed as f32 / 20000.0).exp();
            if self.board.enabled() {
                self.zoom_at(e.position, factor, window, cx);
            } else {
                self.set_zoom(self.zoom * factor, cx);
            }
        } else {
            self.pan += delta;
            cx.notify();
        }
    }

    /// The drawing area, in window coordinates, from the last paint.
    #[cfg(test)]
    pub fn drawing_area(&self) -> Bounds<Pixels> {
        self.viewport.get()
    }

    /// Retains a failure in the status bar until the document next changes.
    pub(crate) fn report_error(&mut self, error: sirene_core::Error, cx: &mut Context<Self>) {
        log::error!("{}", error.report());
        self.notice = Some(error.report());
        cx.notify();
    }

    pub fn status(&self) -> String {
        self.notice.clone().unwrap_or_else(|| self.doc.status())
    }

    /// The status bar's message: an error in the kit theme's danger color and a warning in its
    /// warning color, which a click shows in the source pane (GUISHE-7).
    fn status_text(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = status_with_errors(
            self.status(),
            settings::last_error(cx),
            crate::last_app_error(cx),
        );
        let problem = self
            .notice
            .is_none()
            .then(|| self.doc.status_problem())
            .flatten()
            .map(|p| p.severity);
        let theme = cx.theme();
        let color = match problem {
            Some(Severity::Error) => Some(theme.danger),
            Some(_) => Some(theme.warning),
            None => None,
        };
        div()
            .id("status")
            .debug_selector(|| "status".to_owned())
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .when_some(color, |d, c| d.text_color(c))
            .when(problem.is_some(), |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(|v, _, window, cx| v.show_status_problem(window, cx)))
            })
            .child(text)
    }

    /// Puts the source pane's cursor at the problem the status bar shows, showing the pane
    /// first when it is hidden (GUISHE-7).
    pub fn show_status_problem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(start) = self.doc.status_problem().map(|p| p.range.start) else {
            return;
        };
        if !self.show_source {
            self.toggle_source(&ToggleSource, window, cx);
        }
        self.source.update(cx, |s, cx| {
            let at = s
                .text()
                .offset_to_position(self.doc.source_offset() + start);
            s.set_cursor_position(at, window, cx);
            s.focus(window, cx);
        });
    }

    /// Whether the drawing has the keyboard; it then shows a focus ring (GUISHE-12).
    pub fn drawing_focused(&self, window: &Window) -> bool {
        self.drawing_focus.is_focused(window)
    }

    // Edit > Undo, Redo, and Select All reach here when the drawing did not take them: the
    // source pane or the label field has the keyboard, so they act on its text (GUISHE-12).

    fn text_undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        window.dispatch_action(Box::new(text::Undo), cx);
    }

    fn text_redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        window.dispatch_action(Box::new(text::Redo), cx);
    }

    fn text_select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        window.dispatch_action(Box::new(text::SelectAll), cx);
    }
}

/// The text to underline for a problem at `range` of `src`: the range, or for an empty one the
/// character after it, or before it at the end of a line, where there is none after it on the
/// line (GUISHE-7).
pub fn underline(src: &str, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let at = range.start;
    if !range.is_empty() || !src.is_char_boundary(at) {
        return range;
    }
    match src[at..].chars().next() {
        Some(c) if c != '\n' && c != '\r' => at..at + c.len_utf8(),
        _ => match src[..at].chars().next_back() {
            Some(c) if c != '\n' && c != '\r' => at - c.len_utf8()..at,
            _ => range,
        },
    }
}

fn theme_mode(dark: bool) -> ThemeMode {
    if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

/// Keep the current document status visible alongside retained app-wide failures.
fn status_with_errors(
    mut status: String,
    settings_error: Option<&sirene_core::Error>,
    app_error: Option<&sirene_core::Error>,
) -> String {
    for error in [settings_error, app_error].into_iter().flatten() {
        status.push_str(" | ");
        status.push_str(&error.report());
    }
    status
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.welcome {
            return self.welcome_screen(cx).into_any_element();
        }
        // On macOS entering a native space is asynchronous. Only treat a return
        // to windowed mode as an exit after observing fullscreen at least once.
        if let Some(session) = &mut self.canvas_session {
            if window.is_fullscreen() {
                session.seen_native = true;
            } else if session.seen_native {
                self.leave_canvas(window, cx);
            }
        }
        self.sync_detail();
        let focused = self.focused_group();
        let full = self.canvas_session.is_some();
        let theme = self.theme();
        let scene = self.scene(window);
        self.sync_board(
            window,
            self.tools.whole.clone().unwrap_or_else(|| scene.clone()),
        );
        let hide_map = self.hide_map || focused;
        let notes = if focused || !self.board.enabled() {
            self.note_overlay(&scene)
        } else {
            None
        };
        let aligned = self.inspection.aligned.is_some();
        let tiles_selected = self.tiles_selected.clone();
        let board = self.display_board();
        let ports = self.doc.project.is_some() && !aligned;
        let wire = self.wire;
        let preview = match &self.drag {
            Some(Drag::Wire { start, at, .. }) => Some((*start, *at)),
            Some(Drag::Connect { start, at, .. })
                if self
                    .board_hit(*at)
                    .is_some_and(|(i, _)| i != self.board.active) =>
            {
                Some((*start, *at))
            }
            _ => None,
        };
        let handles = self.connection_handles(window);
        let reconnect = match self.drag {
            Some(Drag::Reconnect { start, at, .. }) => Some((start, at)),
            _ => None,
        };
        let drop_highlight =
            reconnect.and_then(|(start, at)| self.reconnect_highlight(start, at, window));
        let controls = self.folds.controls.clone();
        let (zoom, pan, fit) = (self.zoom, self.pan, self.fit_pending);
        let viewport = self.viewport.clone();
        let this = cx.entity().downgrade();
        let menu_viewer = this.clone();
        let font = window.text_style().font();
        let drawing_font = self.drawing_font(window);
        let editor_font = settings::config(cx).editor_font.clone();
        // The window's own lines are the kit theme's, not the diagram's.
        let rule = cx.theme().border;
        let accent = paint::color(theme.accent);
        let mut selected = self.owners(&self.selection);
        if let Some(id) = &self.selected_subgraph
            && let Some(i) = self.doc.chart.subgraphs.iter().position(|s| s.id == *id)
        {
            selected.push(sirene_core::scene::Owner::Cluster(i));
        }
        let guides = self.guide_lines();
        let band = if ports && preview.is_some() {
            None
        } else {
            self.rubber_band(window)
        };
        let ring = !full && self.drawing_focused(window);
        let field = self.label_field(window, px(160.0));
        // The field covers the label it edits: opaque, with its text centered like a label.
        let field_bg = paint::color(theme.background);
        let shapes = self.shows_shape_bar();
        // Keep the camera fixed when switching between diagrams with different toolbars.
        let reserve_bar = !full && (shapes || board.enabled());
        let shape_bar = shapes.then(|| {
            crate::shape_bar::bar(
                self.icons(window),
                font.clone(),
                paint::color(theme.background),
                rule,
                cx,
            )
        });
        let drawing = div()
            .id("drawing")
            .track_focus(&self.drawing_focus)
            .key_context("Drawing")
            .on_action(cx.listener(|v, _: &text::Copy, w, cx| {
                if v.drawing_focus.is_focused(w) && v.doc.takes_shapes() {
                    v.copy_nodes(false, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|v, _: &text::Paste, w, cx| {
                if v.drawing_focus.is_focused(w) && v.doc.takes_shapes() {
                    v.paste_fragment(&crate::menu::PasteFragment, w, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::rename))
            .on_action(cx.listener(Self::deselect))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::pan_action))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(Self::pinch))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .child(
                canvas(
                    {
                        let scene = scene.clone();
                        move |bounds, _, cx| {
                            viewport.set(bounds);
                            // The first paint after a document is shown fits it (GUISHE-8).
                            let size = frame(bounds, reserve_bar).size;
                            fit.then(|| {
                                this.update(cx, |v, cx| v.fit_on_open(&scene, size, cx))
                                    .ok()
                            })
                            .flatten()
                            .unwrap_or((zoom, pan))
                        }
                    },
                    move |bounds, (zoom, pan), window, cx| {
                        let view = frame(bounds, reserve_bar);
                        let at = if board.enabled() {
                            let camera = if aligned {
                                board.overview_camera(view)
                            } else {
                                Board::camera(view, zoom, pan)
                            };
                            if focused {
                                let at = Placement {
                                    origin: camera.map(board.tiles[board.active].origin),
                                    zoom,
                                };
                                paint::paint(&scene, &at, Some(&bounds), &drawing_font, window, cx);
                            } else {
                                board.paint(
                                    &camera,
                                    &bounds,
                                    &theme,
                                    &mut BoardPainter {
                                        tiles_selected: &tiles_selected,
                                        window,
                                        cx,
                                        font: &drawing_font,
                                    },
                                );
                                if ports {
                                    board.controls(&camera, &bounds, &theme, wire, preview, window);
                                }
                            }
                            if aligned {
                                return;
                            }
                            Placement {
                                origin: camera.map(board.tiles[board.active].origin),
                                zoom,
                            }
                        } else {
                            let at = place(&scene, zoom, pan, view);
                            paint::paint(&scene, &at, Some(&bounds), &drawing_font, window, cx);
                            at
                        };
                        if let Some(notes) = notes {
                            paint::paint(&notes, &at, Some(&bounds), &drawing_font, window, cx);
                        }
                        paint::outline(&scene, &selected, &at, accent, window);
                        for control in controls.iter() {
                            control.paint(&at, &bounds, &theme, window);
                        }
                        for (a, b) in guides {
                            paint::line(a, b, accent, window);
                        }
                        if let Some((from, to)) = band {
                            paint::line(from, to, accent, window);
                        }
                        if let Some(mut ends) = handles {
                            let ink = if wire.is_some() {
                                gpui::rgb(0xf28c28).into()
                            } else {
                                accent
                            };
                            if let Some((start, cursor)) = reconnect {
                                if let Some(area) = drop_highlight {
                                    window.paint_quad(gpui::quad(
                                        area,
                                        3.,
                                        gpui::transparent_black(),
                                        2.5,
                                        ink,
                                        gpui::BorderStyle::Solid,
                                    ));
                                }
                                ends[usize::from(!start)] = cursor;
                                paint::line(ends[0], ends[1], ink, window);
                            }
                            for (i, p) in ends.into_iter().enumerate() {
                                let r = px(6.);
                                let area =
                                    Bounds::new(p - gpui::point(r, r), gpui::size(r * 2., r * 2.));
                                window.paint_quad(gpui::quad(
                                    area,
                                    r,
                                    if i == 0 {
                                        paint::color(theme.background)
                                    } else {
                                        ink
                                    },
                                    2.,
                                    ink,
                                    gpui::BorderStyle::Solid,
                                ));
                            }
                        }
                        if !hide_map && let Some(map) = board.map_content(&scene, view, zoom) {
                            let camera = if board.enabled() {
                                Board::camera(view, zoom, pan)
                            } else {
                                at
                            };
                            map.paint_map(view, &camera, &theme, window);
                        }
                        if ring {
                            paint::focus_ring(bounds, accent, window);
                        }
                    },
                )
                .size_full(),
            )
            .children(shape_bar)
            .when(!aligned && (!full || focused), |d| {
                d.child(self.canvas_tools(cx))
            })
            .children(field.map(|(input, at, width)| {
                div()
                    .absolute()
                    .left(at.x)
                    .top(at.y)
                    .w(width)
                    .on_action(cx.listener(|v, _: &Escape, window, cx| v.cancel_label(window, cx)))
                    .child(Input::new(&input).bg(field_bg).text_center())
            }))
            .context_menu(move |menu, window, cx| {
                if aligned {
                    menu
                } else if let Some(target) =
                    menu_viewer.upgrade().and_then(|v| v.read(cx).canvas_menu)
                {
                    wires::menu(&menu_viewer, target, menu, window, cx)
                } else {
                    crate::menu::build(&menu_viewer, menu, window, cx)
                }
            });
        // The source pane is as wide as last dragged, in any window (GUISHE-11).
        let panes = h_resizable("panes")
            .with_state(&self.panes)
            .on_resize(|state, _, cx| {
                if let Some(width) = state.read(cx).sizes().first().copied() {
                    let width = f32::from(width);
                    log::debug!("source pane resized to {width:.0}px");
                    settings::remember(cx, |s| s.source_width = width);
                }
            })
            .child(
                resizable_panel()
                    .size(px(self.source_width))
                    .size_range(px(settings::SOURCE_MIN)..px(4000.0))
                    // Window resizes go to the drawing.
                    .fixed()
                    .visible(!full && self.show_source)
                    .child(
                        div()
                            .id("source")
                            .size_full()
                            .border_r_1()
                            .border_color(rule)
                            .child(
                                Editor::new(&self.source)
                                    .bordered(false)
                                    // A Visio drawing has no text to edit (VISIO-12).
                                    .readonly(self.doc.is_package())
                                    .size_full()
                                    .when_some(editor_font.family, |e, family| {
                                        e.font_family(family)
                                    })
                                    .when_some(editor_font.size, |e, size| e.text_size(px(size))),
                            ),
                    ),
            )
            .child(
                resizable_panel().child(
                    div()
                        .flex()
                        .flex_row()
                        .size_full()
                        .child(drawing)
                        .when(!full && self.show_styles, |d| {
                            d.child(
                                div()
                                    .id("styles-pane")
                                    .w(px(STYLES_WIDTH))
                                    .h_full()
                                    .flex_none()
                                    .border_l_1()
                                    .border_color(rule)
                                    .child(self.styles.clone()),
                            )
                        })
                        .children(self.fonts.clone().filter(|_| !full && self.show_fonts).map(
                            |fonts| {
                                div()
                                    .id("fonts-pane")
                                    .w(px(STYLES_WIDTH))
                                    .h_full()
                                    .flex_none()
                                    .border_l_1()
                                    .border_color(rule)
                                    .child(fonts)
                            },
                        )),
                ),
            );
        let body = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(!full && self.show_project, |d| {
                d.child(self.project_panel(cx))
            });
        div()
            .track_focus(&self.focus)
            .key_context("Viewer")
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::actual_size))
            .on_action(cx.listener(Self::fit_window))
            .on_action(cx.listener(Self::zoom_to_selection))
            .on_action(cx.listener(Self::export_png))
            .on_action(cx.listener(Self::export_svg))
            .on_action(cx.listener(Self::copy_image))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(Self::toggle_canvas))
            .on_action(cx.listener(Self::toggle_source))
            .on_action(cx.listener(Self::toggle_project))
            .on_action(cx.listener(Self::toggle_styles))
            .on_action(cx.listener(Self::toggle_fonts))
            .on_action(cx.listener(Self::about))
            .on_action(cx.listener(Self::next_diagram))
            .on_action(cx.listener(Self::previous_diagram))
            .on_action(cx.listener(Self::save_action))
            .on_action(cx.listener(Self::save_as_action))
            .when(self.doc.project.is_some(), |d| {
                d.on_action(cx.listener(|v, _: &crate::ImportFiles, w, cx| v.import_objects(w, cx)))
                    .on_action(
                        cx.listener(|v, _: &crate::RenameDiagram, w, cx| v.rename_diagram(w, cx)),
                    )
                    .on_action(cx.listener(|v, _: &crate::DuplicateDiagram, w, cx| {
                        v.duplicate_diagram(w, cx)
                    }))
                    .when(self.board.tiles.len() > 1, |d| {
                        d.on_action(
                            cx.listener(|v, _: &crate::DeleteDiagram, w, cx| {
                                v.remove_diagram(w, cx)
                            }),
                        )
                    })
                    .when(!self.doc.chart.subgraphs.is_empty(), |d| {
                        d.on_action(
                            cx.listener(|v, _: &crate::FoldAll, w, cx| v.fold_all(true, w, cx)),
                        )
                        .on_action(
                            cx.listener(|v, _: &crate::ExpandAll, w, cx| v.fold_all(false, w, cx)),
                        )
                    })
                    .on_action(cx.listener(|v, _: &crate::New, w, cx| v.new_flowchart(w, cx)))
                    .on_action(cx.listener(|v, a: &crate::NewDiagram, w, cx| {
                        v.new_diagram(a.source, None, w, cx)
                    }))
                    .on_action(cx.listener(|v, _: &crate::NewProject, w, cx| {
                        v.create_project_in_place(false, w, cx)
                    }))
                    .on_action(cx.listener(|v, _: &crate::NewWorkspace, w, cx| {
                        v.create_project_in_place(true, w, cx)
                    }))
            })
            .on_action(cx.listener(|v, _: &crate::NewDirectory, w, cx| v.new_directory(w, cx)))
            .on_action(cx.listener(|v, _: &crate::SaveFolder, w, cx| v.folder_copy(w, cx)))
            .on_action(cx.listener(|v, _: &crate::NewCard, w, cx| {
                if v.label.is_some() || v.tools.note.is_some() {
                    cx.propagate();
                    return;
                }
                v.new_note(w, cx)
            }))
            .on_action(cx.listener(|v, _: &crate::SaveProjectAs, window, cx| {
                v.save_dialog(true, window, cx).detach()
            }))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::add_node))
            .on_action(cx.listener(Self::add_node_before))
            .on_action(cx.listener(Self::add_shape))
            .on_action(cx.listener(Self::set_direction))
            .on_action(cx.listener(Self::copy_fragment))
            .on_action(cx.listener(Self::paste_fragment))
            .on_action(cx.listener(Self::compare_group))
            .on_action(cx.listener(Self::menu_fold))
            .on_action(
                cx.listener(|v, _: &crate::menu::LayoutGroups, w, cx| v.arrange_groups(w, cx)),
            )
            .on_action(
                cx.listener(|v, _: &crate::menu::ArrangeDiagrams, w, cx| v.arrange_board(w, cx)),
            )
            .on_action(cx.listener(|v, _: &crate::board::ToggleMap, _, cx| {
                v.hide_map = !v.hide_map;
                cx.notify();
            }))
            .on_action(cx.listener(Self::group))
            .on_action(cx.listener(Self::ungroup))
            .on_action(cx.listener(Self::keep_together))
            .on_action(cx.listener(Self::move_to))
            .on_action(cx.listener(Self::move_earlier))
            .on_action(cx.listener(Self::move_later))
            .on_action(cx.listener(Self::set_shape))
            .on_action(cx.listener(Self::set_stroke))
            .on_action(cx.listener(Self::set_arrows))
            .on_action(cx.listener(Self::set_cardinality))
            .on_action(cx.listener(Self::set_identifying))
            .on_action(cx.listener(Self::set_relationship_type))
            .on_action(cx.listener(Self::set_relation_kind))
            .on_action(cx.listener(Self::add_member))
            .on_action(cx.listener(Self::set_message_arrow))
            .on_action(cx.listener(Self::remove_member))
            .on_action(cx.listener(Self::longer_edge))
            .on_action(cx.listener(Self::shorter_edge))
            .on_action(cx.listener(Self::reverse_edge))
            .on_action(cx.listener(Self::connect_to))
            .on_action(cx.listener(Self::connect_from))
            .on_action(cx.listener(Self::text_undo))
            .on_action(cx.listener(Self::text_redo))
            .on_action(cx.listener(Self::text_select_all))
            .size_full()
            .flex()
            .flex_col()
            .bg(paint::color(theme.background))
            .text_color(paint::color(theme.text))
            .relative()
            .children(self.menu_bar.clone().filter(|_| !full).map(|bar| {
                div()
                    .id("menu-bar")
                    .h(px(30.0))
                    .px_1()
                    .flex_none()
                    .border_b_1()
                    .border_color(rule)
                    .child(bar)
            }))
            .child(body.child(div().flex_1().min_w_0().h_full().child(panes)))
            .when(full, |root| {
                root.child(
                    div()
                        .absolute()
                        .top(px(8.))
                        .right(px(10.))
                        .debug_selector(|| "exit-canvas".into())
                        .child(
                            Button::new("exit-canvas")
                                .compact()
                                .ghost()
                                .label("Esc")
                                .tooltip("Exit full screen canvas (Esc)")
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.leave_canvas(w, cx);
                                })),
                        ),
                )
            })
            .when(!full, |root| {
                root.child(
                    div()
                        .id("status-bar")
                        .flex()
                        .flex_none()
                        .justify_between()
                        .gap_4()
                        .h(px(STATUS_HEIGHT))
                        .px_2()
                        .text_sm()
                        .border_t_1()
                        .border_color(rule)
                        .items_center()
                        .child(
                            div().debug_selector(|| "project-toggle".into()).child(
                                Button::new("project-toggle")
                                    .icon(gpui::component::IconName::PanelLeft)
                                    .tooltip("Show or hide project sidebar")
                                    .ghost()
                                    .compact()
                                    .label("Project")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.toggle_project(&crate::ToggleProject, window, cx)
                                    })),
                            ),
                        )
                        .child(self.status_text(cx))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .when(
                                    self.board.tiles.len() > 1
                                        || (self.doc.takes_shapes()
                                            && !self.doc.chart.subgraphs.is_empty()),
                                    |d| {
                                        let board = self.board.tiles.len() > 1;
                                        d.child(
                                            div().debug_selector(|| "auto-layout".into()).child(
                                                Button::new("auto-layout")
                                                    .ghost()
                                                    .compact()
                                                    .label("Layout")
                                                    .tooltip(if board {
                                                        "Arrange all diagrams"
                                                    } else {
                                                        "Layout subgraphs and reset manual offsets"
                                                    })
                                                    .on_click(cx.listener(move |v, _, w, cx| {
                                                        if board {
                                                            v.arrange_board(w, cx)
                                                        } else {
                                                            v.arrange_groups(w, cx)
                                                        }
                                                    })),
                                            ),
                                        )
                                    },
                                )
                                .when(self.board.enabled(), |d| {
                                    let button = |id: &'static str, label: &'static str, format| {
                                        Button::new(id).ghost().compact().label(label).on_click(
                                            cx.listener(move |v, _, window, cx| {
                                                v.export_dialog(format, true, window, cx).detach()
                                            }),
                                        )
                                    };
                                    d.child("Canvas")
                                        .child(button(
                                            "canvas-svg",
                                            "SVG",
                                            crate::export::Format::Svg,
                                        ))
                                        .child(button(
                                            "canvas-png",
                                            "PNG",
                                            crate::export::Format::Png,
                                        ))
                                })
                                .children(self.block_switcher(cx))
                                .child(format!("{:.0}%", self.zoom * 100.0))
                                .child(
                                    div().debug_selector(|| "fullscreen-canvas".into()).child(
                                        Button::new("fullscreen-canvas")
                                            .ghost()
                                            .compact()
                                            .icon(gpui::component::IconName::Maximize)
                                            .tooltip("Full screen canvas")
                                            .on_click(cx.listener(|v, _, w, cx| {
                                                v.toggle_canvas(
                                                    &crate::ToggleCanvasFullscreen,
                                                    w,
                                                    cx,
                                                )
                                            })),
                                    ),
                                ),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod status_tests {
    use super::{status_with_errors, underline};
    use sirene_core::Error;

    /// A problem at the end of a line underlines the character before it.
    #[test]
    fn empty_ranges_underline_a_character() {
        let src = "ab\ncd\n\né";
        assert_eq!(underline(src, 0..2), 0..2);
        assert_eq!(underline(src, 1..1), 1..2);
        assert_eq!(underline(src, 2..2), 1..2);
        assert_eq!(underline(src, 6..6), 6..6);
        assert_eq!(underline(src, 7..7), 7..9);
        assert_eq!(underline(src, 9..9), 7..9);
        assert_eq!(underline("a\r\n", 1..1), 0..1);
        assert_eq!(underline(src, 8..8), 8..8);
        assert_eq!(underline(src, 40..40), 40..40);
    }

    #[test]
    fn current_status_remains_visible_with_retained_errors() {
        let settings = Error::new("settings failed");
        let app = Error::new("open failed");
        for current in ["save failed", "exported drawing"] {
            let status = status_with_errors(current.into(), Some(&settings), Some(&app));
            assert!(status.contains(current));
            assert!(status.contains("settings failed"));
            assert!(status.contains("open failed"));
        }
    }
}
