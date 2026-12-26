//! A shared camera for the independent diagram blocks in a Markdown document.
use crate::paint::{self, Metrics, Placement};
use crate::viewer::Viewer;
use gpui::{App, Bounds, Context, Pixels, Point, Window, point, px, size};
use sirene_core::diagram::{self, Lang};
use sirene_core::scene::{Pt, Scene, Theme};
use std::rc::Rc;

pub(crate) const HEADER: f32 = 30.;
pub(crate) const GAP: f32 = 40.;

#[derive(Clone)]
pub(crate) struct Tile {
    source: Rc<str>,
    folds: std::collections::BTreeMap<String, bool>,
    title: String,
    title_width: f32,
    lang: Lang,
    pub scene: Rc<Scene>,
    pub origin: Pt,
}

impl Tile {
    pub(crate) fn width(&self) -> f32 {
        self.scene.width.max(self.title_width).max(132.)
    }
    fn bounds(&self, camera: &Placement) -> Bounds<Pixels> {
        Bounds::new(
            camera.map(Pt::new(self.origin.x, self.origin.y - HEADER)),
            size(
                px(self.width() * camera.zoom),
                px((self.scene.height + HEADER) * camera.zoom),
            ),
        )
    }
}

#[derive(Clone, Default)]
pub(crate) struct Board {
    pub tiles: Rc<Vec<Tile>>,
    pub active: usize,
    pub dirty: bool,
    pub restyle: bool,
}

impl Board {
    pub fn enabled(&self) -> bool {
        !self.tiles.is_empty()
    }

    pub fn camera(view: Bounds<Pixels>, zoom: f32, pan: Point<Pixels>) -> Placement {
        Placement {
            origin: view.center() + pan,
            zoom,
        }
    }

    // Paint the selected diagram last and hit-test in the opposite order.
    fn order(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        (0..self.tiles.len())
            .filter(|&i| i != self.active)
            .chain(std::iter::once(self.active))
    }

    pub fn hit(&self, p: Point<Pixels>, camera: &Placement) -> Option<(usize, bool)> {
        if !self.enabled() {
            return None;
        }
        self.order().rev().find_map(|i| {
            let tile = &self.tiles[i];
            tile.bounds(camera)
                .contains(&p)
                .then(|| (i, p.y < camera.map(tile.origin).y))
        })
    }

    pub fn extent(&self) -> (Pt, Pt) {
        let mut lo = Pt::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Pt::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for t in self.tiles.iter() {
            lo.x = lo.x.min(t.origin.x);
            lo.y = lo.y.min(t.origin.y - HEADER);
            hi.x = hi.x.max(t.origin.x + t.width());
            hi.y = hi.y.max(t.origin.y + t.scene.height);
        }
        (lo, hi)
    }

    /// Export the diagram bodies in world coordinates without the editor chrome.
    pub fn composite(&self, theme: &Theme) -> Scene {
        let (lo, hi) = self.extent();
        let margin = 16.;
        let mut scene = Scene {
            width: hi.x - lo.x + 2. * margin,
            height: hi.y - lo.y - HEADER + 2. * margin,
            background: theme.background,
            elements: Vec::new(),
        };
        for i in self.order() {
            let tile = &self.tiles[i];
            scene.append_at(
                &tile.scene,
                Pt::new(
                    tile.origin.x - lo.x + margin,
                    tile.origin.y - lo.y - HEADER + margin,
                ),
            );
        }
        scene
    }

    pub fn paint(
        &self,
        camera: &Placement,
        clip: &Bounds<Pixels>,
        theme: &Theme,
        metrics: &mut BoardPainter<'_>,
    ) {
        let BoardPainter { window, cx, font } = metrics;
        for i in self.order() {
            let tile = &self.tiles[i];
            let bounds = tile.bounds(camera);
            if !bounds.intersects(clip) {
                continue;
            }
            let active = i == self.active;
            let border = paint::color(if active {
                theme.accent
            } else {
                theme.cluster_stroke
            });
            let at = Placement {
                origin: camera.map(tile.origin),
                zoom: camera.zoom,
            };
            window.paint_quad(gpui::fill(bounds, paint::color(tile.scene.background)));
            let header = Bounds::new(
                bounds.origin,
                size(bounds.size.width, px(HEADER * camera.zoom)),
            );
            window.paint_quad(gpui::fill(header, paint::color(theme.cluster_fill)));
            let title = tile.title.clone();
            let text_size = px(13. * camera.zoom);
            let line = window.text_system().shape_line(
                title.clone().into(),
                text_size,
                &[paint::run(&title, font, paint::color(theme.text))],
                None,
            );
            let _ = line.paint(
                header.origin + point(px(10. * camera.zoom), px(0.)),
                header.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
            paint::paint(&tile.scene, &at, Some(clip), font, window, cx);
            window.paint_quad(gpui::quad(
                bounds,
                0.,
                gpui::transparent_black(),
                if active { 2. } else { 1. },
                border,
                gpui::BorderStyle::Solid,
            ));
        }
    }
}

pub(crate) struct BoardPainter<'a> {
    pub window: &'a mut Window,
    pub cx: &'a mut App,
    pub font: &'a gpui::Font,
}

impl Viewer {
    pub(crate) fn sync_board(&mut self, window: &Window, active: Rc<Scene>) {
        let Some((n, count, _)) = self
            .doc
            .block_info()
            .filter(|&(_, count, line)| (count > 1 || self.doc.project.is_some()) && line > 0)
        else {
            if self.board.enabled() {
                self.pan = Point::default();
                self.zoom = 1.;
                self.fit_pending = true;
            }
            self.board = Board::default();
            return;
        };
        if !self.board.restyle && !self.board.dirty && self.board.enabled() {
            return;
        }
        let metrics = Metrics {
            window,
            font: self.drawing_font(window),
        };
        let theme = self.theme();
        let fresh = self.board.tiles.len() != count;
        let mut tiles = Vec::new();
        for (i, (code, lang)) in self.doc.canvas_blocks().into_iter().enumerate() {
            let old = self.board.tiles.get(i);
            let graph = self.doc.project.as_ref().map(|p| &p.graphs[i]);
            let folds = self.folds_for(i).cloned().unwrap_or_default();
            let scene = if i == n - 1 {
                let mut tile = active.clone();
                if let Some(notes) = self.notes_for(i, &self.doc.chart, &tile) {
                    Rc::make_mut(&mut tile).elements.extend(notes.elements);
                }
                tile
            } else if let Some(t) = old.filter(|t| {
                !self.board.restyle && t.folds == folds && t.lang == lang && &*t.source == code
            }) {
                t.scene.clone()
            } else {
                let mut lowered = diagram::lower_as(code, Some(lang));
                if lowered.kind == diagram::Kind::Flowchart
                    && let diagram::Diagram::Graph(chart) = &mut lowered.diagram
                {
                    crate::project::apply_folds(&folds, chart);
                    if self.simple_view() {
                        crate::project::simplify(chart);
                    }
                }
                let mut scene = lowered
                    .scene(&metrics, &theme)
                    .unwrap_or_else(|e| crate::document::error_scene(&e, &theme));
                if let diagram::Diagram::Graph(chart) = &lowered.diagram
                    && let Some(notes) = self.notes_for(i, chart, &scene)
                {
                    scene.elements.extend(notes.elements);
                }
                Rc::new(scene)
            };
            let name = graph.map_or_else(|| format!("Diagram {}", i + 1), |g| g.name.clone());
            let title = format!("⠿  {}", name.chars().take(80).collect::<String>());
            let title_width = sirene_core::scene::TextMetrics::width(&metrics, &title, 13.) + 24.;
            tiles.push(Tile {
                folds,
                title,
                title_width,
                source: Rc::from(code),
                lang,
                scene,
                origin: graph.map_or_else(
                    || old.map_or(Pt::default(), |t| t.origin),
                    |g| Pt::new(g.position[0], g.position[1]),
                ),
            });
        }
        if let Some(p) = &self.doc.project {
            if !self.board.enabled() {
                if let Some(view) = p.view {
                    self.zoom = view.zoom;
                    self.pan = point(px(view.pan[0]), px(view.pan[1]));
                    self.fit_pending = false;
                } else {
                    self.fit_pending = true;
                }
            }
        } else if fresh {
            let columns = (tiles.len() as f32).sqrt().ceil() as usize;
            let mut y = HEADER;
            for row in tiles.chunks_mut(columns) {
                let mut x = 0.;
                let mut height = 0f32;
                for t in row {
                    t.origin = Pt::new(x, y);
                    x += t.width() + GAP;
                    height = height.max(t.scene.height);
                }
                y += height + HEADER + GAP;
            }
            self.fit_pending = true;
        }
        self.update_diff();
        self.board = Board {
            tiles: Rc::new(tiles),
            active: n - 1,
            dirty: false,
            restyle: false,
        };
    }

    pub(crate) fn board_hit(&self, p: Point<Pixels>) -> Option<(usize, bool)> {
        if self.focused_group() {
            return None;
        }
        self.board
            .hit(p, &Board::camera(self.frame(), self.zoom, self.pan))
    }

    pub(crate) fn fit_board(
        &mut self,
        view: gpui::Size<Pixels>,
        limit: f32,
        cx: &mut Context<Self>,
    ) {
        let (lo, hi) = self.board.extent();
        let zoom =
            (f32::from(view.width) / (hi.x - lo.x)).min(f32::from(view.height) / (hi.y - lo.y));
        self.set_zoom(zoom.min(limit), cx);
        self.pan = point(
            px(-(lo.x + hi.x) * self.zoom / 2.),
            px(-(lo.y + hi.y) * self.zoom / 2.),
        );
    }
}

impl Board {
    pub(crate) fn overview_camera(&self, view: Bounds<Pixels>) -> Placement {
        let (lo, hi) = self.extent();
        let zoom = (f32::from(view.size.width) / (hi.x - lo.x).max(1.))
            .min(f32::from(view.size.height) / (hi.y - lo.y).max(1.))
            .min(1.5);
        Placement {
            origin: view.center()
                - point(
                    px((lo.x + hi.x) * 0.5 * zoom),
                    px((lo.y + hi.y) * 0.5 * zoom),
                ),
            zoom,
        }
    }
}

gpui::actions!(sirene, [ToggleMap]);

impl Board {
    /// A single overflowing drawing uses its own scene coordinates for navigation.
    pub(crate) fn map_content(
        &self,
        scene: &Rc<Scene>,
        view: Bounds<Pixels>,
        zoom: f32,
    ) -> Option<Board> {
        if self.enabled() {
            return Some(self.clone());
        }
        if px(scene.width * zoom) <= view.size.width && px(scene.height * zoom) <= view.size.height
        {
            return None;
        }
        let tile = Tile {
            source: Rc::from(""),
            folds: Default::default(),
            title: String::new(),
            title_width: 0.,
            lang: Lang::Mermaid,
            scene: scene.clone(),
            origin: Pt::default(),
        };
        Some(Board {
            tiles: Rc::new(vec![tile]),
            ..Default::default()
        })
    }

    /// Keep the world-to-map transform fixed during a drag, even off the board.
    pub(crate) fn minimap(&self, view: Bounds<Pixels>) -> Option<(Bounds<Pixels>, Placement)> {
        if !self.enabled() || view.size.width < px(360.) || view.size.height < px(250.) {
            return None;
        }
        let width = (view.size.width * 0.22).clamp(px(100.), px(190.));
        let dimensions = size(width, width * 0.62);
        let origin = view.origin
            + point(
                view.size.width - dimensions.width,
                view.size.height - dimensions.height,
            );
        let inset = Bounds::new(
            origin + point(px(6.), px(6.)),
            size(dimensions.width - px(12.), dimensions.height - px(12.)),
        );
        Some((Bounds::new(origin, dimensions), self.overview_camera(inset)))
    }

    pub(crate) fn paint_map(
        &self,
        view: Bounds<Pixels>,
        camera: &Placement,
        theme: &Theme,
        w: &mut Window,
    ) {
        let Some((bounds, map)) = self.minimap(view) else {
            return;
        };
        let border = paint::color(theme.cluster_stroke);
        let accent = paint::color(theme.accent);
        w.paint_quad(gpui::quad(
            bounds,
            6.,
            paint::color(theme.background),
            1.,
            border,
            gpui::BorderStyle::Solid,
        ));
        for i in self.order() {
            let t = &self.tiles[i];
            let b = t.bounds(&map);
            let ink = if i == self.active {
                theme.accent
            } else {
                theme.text
            };
            w.paint_quad(gpui::quad(
                b,
                1.,
                paint::color(ink.with_alpha(22)),
                1.,
                paint::color(ink.with_alpha(145)),
                gpui::BorderStyle::Solid,
            ));
            for el in &t.scene.elements {
                if matches!(el.owner, sirene_core::scene::Owner::Node(_))
                    && let sirene_core::scene::Primitive::Path { fill: Some(_), .. } = &el.primitive
                    && let Some((lo, hi)) = paint::extent(&el.primitive)
                {
                    let loc = map.map(Pt::new(t.origin.x + lo.x, t.origin.y + lo.y));
                    let r = Bounds::new(
                        loc,
                        size(
                            px(((hi.x - lo.x) * map.zoom).max(1.)),
                            px(((hi.y - lo.y) * map.zoom).max(1.)),
                        ),
                    );
                    if r.intersects(&b) {
                        w.paint_quad(gpui::fill(
                            r.intersect(&b),
                            paint::color(ink.with_alpha(170)),
                        ));
                    }
                }
            }
        }
        let ratio = map.zoom / camera.zoom;
        let visible = Bounds::new(
            map.origin + (view.origin - camera.origin) * ratio,
            size(view.size.width * ratio, view.size.height * ratio),
        );
        if visible.intersects(&bounds) {
            w.paint_quad(gpui::quad(
                visible.intersect(&bounds),
                2.,
                paint::color(theme.accent.with_alpha(32)),
                1.5,
                accent,
                gpui::BorderStyle::Solid,
            ));
        }
    }
}

pub(crate) struct Snapshot {
    pub positions: Vec<Pt>,
    pub zoom: f32,
    pub pan: Point<Pixels>,
}

impl Snapshot {
    pub fn capture(v: &Viewer) -> Self {
        Self {
            positions: v.board.tiles.iter().map(|t| t.origin).collect(),
            zoom: v.zoom,
            pan: v.pan,
        }
    }

    pub fn matches(&self, board: &Board) -> bool {
        board
            .tiles
            .iter()
            .map(|t| t.origin)
            .eq(self.positions.iter().copied())
    }
}

impl Viewer {
    pub(crate) fn place_tiles(&mut self, positions: &[Pt]) {
        for (i, (tile, &origin)) in Rc::make_mut(&mut self.board.tiles)
            .iter_mut()
            .zip(positions)
            .enumerate()
        {
            tile.origin = origin;
            if let Some(p) = &mut self.doc.project {
                p.graphs[i].position = [origin.x, origin.y];
            }
        }
    }
}
