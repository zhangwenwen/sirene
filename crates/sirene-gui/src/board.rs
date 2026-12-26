//! A shared camera for the independent diagram blocks in a Markdown document.
mod curve;
use crate::paint::{self, Metrics, Placement};
use crate::viewer::Viewer;
use gpui::{App, Bounds, Context, Pixels, Point, Window, point, px, size};
use sirene_core::diagram::{self, Lang};
use sirene_core::scene::{Pt, Scene, Theme};
use std::rc::Rc;

pub(crate) const HEADER: f32 = 30.;
pub(crate) const GAP: f32 = 40.;

#[derive(Clone, Copy)]
struct BoardLink {
    target: usize,
    index: usize,
    annotation: bool,
}

#[derive(Clone)]
pub(crate) struct Tile {
    source: Rc<str>,
    photo: Option<std::sync::Arc<gpui::RenderImage>>,
    links: Vec<BoardLink>,
    anchors: std::collections::BTreeMap<String, (Pt, Pt)>,
    object: Option<u64>,
    relations: Vec<crate::project::Link>,
    card: bool,
    folds: std::collections::BTreeMap<String, bool>,
    title: String,
    title_width: f32,
    lang: Lang,
    pub scene: Rc<Scene>,
    pub origin: Pt,
}

impl Tile {
    pub(crate) fn connections(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.links.iter().map(|l| (l.target, l.annotation))
    }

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
    pub(crate) style: curve::Style,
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
        let mut scene = Scene::new(
            hi.x - lo.x + 2. * margin,
            hi.y - lo.y - HEADER + 2. * margin,
            theme.background,
            Vec::new(),
        );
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
        let BoardPainter {
            window,
            cx,
            font,
            selected_tile,
        } = metrics;
        let config = crate::settings::config(cx);
        paint_canvas(config, camera, clip, theme, window);
        let mut note_font = (*font).clone();
        if let Some(family) = &config.note_font.family {
            note_font.family = family.clone().into();
        }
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
            if let Some(data) = &tile.photo {
                let dim = data.size(0);
                let k = (tile.scene.width / (dim.width.0 as f32))
                    .min(tile.scene.width * 0.72 / (dim.height.0 as f32));
                let w = (dim.width.0 as f32) * k;
                let h = (dim.height.0 as f32) * k;
                let area = Bounds::new(
                    at.map(Pt::new((tile.scene.width - w) / 2., 8.)),
                    size(px(w * at.zoom), px(h * at.zoom)),
                );
                let _ = window.paint_image(area, area, Default::default(), data.clone(), 0, false);
            }
            if !tile.card || camera.zoom >= 0.25 {
                paint::paint(
                    &tile.scene,
                    &at,
                    Some(clip),
                    if tile.card { &note_font } else { font },
                    window,
                    cx,
                );
            }
            window.paint_quad(gpui::quad(
                bounds,
                0.,
                gpui::transparent_black(),
                if *selected_tile == Some(i) {
                    4.
                } else if active {
                    2.
                } else {
                    1.
                },
                border,
                gpui::BorderStyle::Solid,
            ));
        }
        for (i, tile) in self.tiles.iter().enumerate() {
            for link in &tile.links {
                if let Some((a, b)) = self.ends(i, link, camera) {
                    curve::draw(
                        a,
                        b,
                        link.annotation,
                        self.style,
                        clip,
                        self.style.color(paint::color(theme.accent)),
                        window,
                    );
                }
            }
        }
    }
}

fn paint_canvas(
    config: &crate::settings::Config,
    camera: &Placement,
    clip: &Bounds<Pixels>,
    theme: &Theme,
    window: &mut Window,
) {
    use crate::settings::CanvasBackground;
    let background = match config.canvas_background {
        CanvasBackground::Theme => theme.background,
        CanvasBackground::Paper => sirene_core::scene::Color::rgb(0xf6f3eb),
        CanvasBackground::Slate => sirene_core::scene::Color::rgb(0x202838),
    };
    window.paint_quad(gpui::fill(*clip, paint::color(background)));
    if !config.canvas_grid {
        return;
    }
    let mut step = config.grid_spacing as f32 * camera.zoom;
    if !step.is_finite() || step <= 0. {
        return;
    }
    // Keep the number of lines bounded at the farthest zoom.
    while step < 12. {
        step *= 2.;
    }
    let ink = if background.r > 128 {
        gpui::rgba(0x25405a1a)
    } else {
        gpui::rgba(0xe0ebff22)
    };
    let offset = |delta: Pixels| f32::from(delta).rem_euclid(step);
    let mut x = offset(camera.origin.x - clip.origin.x);
    while x < f32::from(clip.size.width) {
        window.paint_quad(gpui::fill(
            Bounds::new(
                clip.origin + point(px(x), px(0.)),
                size(px(1.), clip.size.height),
            ),
            ink,
        ));
        x += step;
    }
    let mut y = offset(camera.origin.y - clip.origin.y);
    while y < f32::from(clip.size.height) {
        window.paint_quad(gpui::fill(
            Bounds::new(
                clip.origin + point(px(0.), px(y)),
                size(clip.size.width, px(1.)),
            ),
            ink,
        ));
        y += step;
    }
}

pub(crate) struct BoardPainter<'a> {
    pub selected_tile: Option<usize>,
    pub window: &'a mut Window,
    pub cx: &'a mut App,
    pub font: &'a gpui::Font,
}

impl Viewer {
    fn board_diagram(
        &self,
        i: usize,
        code: &str,
        lang: Lang,
        folds: &std::collections::BTreeMap<String, bool>,
        metrics: &impl sirene_core::scene::TextMetrics,
        theme: &Theme,
    ) -> Scene {
        let mut lowered = diagram::lower_as(code, Some(lang));
        if lowered.kind == diagram::Kind::Flowchart
            && let diagram::Diagram::Graph(chart) = &mut lowered.diagram
        {
            crate::project::apply_folds(folds, chart);
            if self.simple_view() {
                crate::project::simplify(chart);
            }
        }
        let mut scene = lowered
            .scene(metrics, theme)
            .unwrap_or_else(|e| crate::document::error_scene(&e, theme));
        if let diagram::Diagram::Graph(chart) = &lowered.diagram
            && let Some(notes) = self.notes_for(i, chart, &scene)
        {
            scene.elements.extend(notes.elements);
        }
        scene
    }

    /// Keep the editor cache intact when exporting with different colors.
    pub(crate) fn export_board(&self, metrics: &impl sirene_core::scene::TextMetrics) -> Scene {
        let theme = self.export_theme();
        let clear = self.config.export_background == crate::settings::ExportBackground::Transparent;
        let recolor = theme.background != self.theme().background;
        if !clear && !recolor {
            return self.board.composite(&theme);
        }
        let mut board = self.board.clone();
        for (i, tile) in Rc::make_mut(&mut board.tiles).iter_mut().enumerate() {
            if recolor {
                let scene = if let Some(card) = self
                    .doc
                    .project
                    .as_ref()
                    .and_then(|p| p.graphs.get(i))
                    .filter(|g| g.card())
                {
                    card.preview(metrics, &theme, &self.config)
                } else {
                    self.board_diagram(i, &tile.source, tile.lang, &tile.folds, metrics, &theme)
                };
                tile.scene = Rc::new(scene);
            }
            if clear && !tile.card {
                let scene = Rc::make_mut(&mut tile.scene);
                scene.background = scene.background.with_alpha(0);
            }
        }
        let mut out = board.composite(&theme);
        if clear {
            out.background = out.background.with_alpha(0);
        }
        out
    }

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
        self.board.style = curve::Style::from_config(&self.config);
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
        let mut needed = vec![std::collections::BTreeSet::new(); count];
        if let Some(p) = &self.doc.project {
            let ids: std::collections::HashMap<_, _> = p
                .graphs
                .iter()
                .enumerate()
                .filter_map(|(i, g)| Some((g.id?, i)))
                .collect();
            for (i, g) in p.graphs.iter().enumerate() {
                for l in &g.links {
                    if let Some(key) = &l.node {
                        needed[i].insert(key.as_str());
                    }
                    if let Some(key) = &l.target_node
                        && let Some(&j) = ids.get(&l.target)
                    {
                        needed[j].insert(key.as_str());
                    }
                }
            }
        }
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
            } else if let Some(card) = graph.filter(|g| g.card()) {
                if let Some(t) =
                    old.filter(|t| !self.board.restyle && t.object == card.id && &*t.source == code)
                {
                    t.scene.clone()
                } else {
                    Rc::new(self.card_scene(card, window, &theme))
                }
            } else if let Some(t) = old.filter(|t| {
                !self.board.restyle && t.folds == folds && t.lang == lang && &*t.source == code
            }) {
                t.scene.clone()
            } else {
                let scene = self.board_diagram(i, code, lang, &folds, &metrics, &theme);
                Rc::new(scene)
            };
            let name = graph.map_or_else(|| format!("Diagram {}", i + 1), |g| g.name.clone());
            let title = format!("⠿  {}", name.chars().take(80).collect::<String>());
            let title_width = sirene_core::scene::TextMetrics::width(&metrics, &title, 13.)
                + if graph.is_some() { 40. } else { 24. };
            let photo = graph.filter(|g| g.photo() && !g.collapsed).and_then(|g| {
                old.filter(|t| g.id.is_some() && t.object == g.id)
                    .and_then(|t| t.photo.clone())
                    .or_else(|| g.thumbnail())
            });
            let mut links = Vec::new();
            if let (Some(t), Some(g)) = (old, graph)
                && !fresh
                && !self.board.restyle
                && Rc::ptr_eq(&t.scene, &scene)
                && t.relations == g.links
            {
                links.clone_from(&t.links);
            } else if let (Some(g), Some(p)) = (graph, &self.doc.project)
                && !g.links.is_empty()
            {
                for (index, link) in g.links.iter().enumerate() {
                    let Some(j) = p.graphs.iter().position(|t| t.id == Some(link.target)) else {
                        continue;
                    };
                    links.push(BoardLink {
                        target: j,
                        index,
                        annotation: link.kind == "annotation",
                    });
                }
            }
            let mut anchors = std::collections::BTreeMap::new();
            if !needed[i].is_empty() && graph.is_some_and(|g| !g.card()) {
                if let Some(t) = old.filter(|t| {
                    Rc::ptr_eq(&scene, &t.scene)
                        && needed[i].iter().all(|k| t.anchors.contains_key(*k))
                }) {
                    anchors.clone_from(&t.anchors);
                } else {
                    let chart = sirene_core::flowchart::parse(code).lower().flowchart;
                    for &key in &needed[i] {
                        let owner = chart
                            .nodes
                            .iter()
                            .position(|n| n.id == key)
                            .map(sirene_core::scene::Owner::Node)
                            .or_else(|| {
                                chart
                                    .subgraphs
                                    .iter()
                                    .position(|g| g.id == key)
                                    .map(sirene_core::scene::Owner::Cluster)
                            });
                        if let Some(pair) = owner.and_then(|o| scene.bounds(o)) {
                            anchors.insert(key.to_owned(), pair);
                        }
                    }
                }
            }
            tiles.push(Tile {
                anchors,
                photo,
                links,
                relations: graph.map(|g| g.links.clone()).unwrap_or_default(),
                card: graph.is_some_and(|g| g.card()),
                object: graph.and_then(|g| g.id),
                folds,
                title,
                title_width,
                source: old
                    .filter(|t| &*t.source == code)
                    .map_or_else(|| Rc::from(code), |t| t.source.clone()),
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
            style: self.board.style,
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
            photo: None,
            links: vec![],
            anchors: Default::default(),
            object: None,
            relations: vec![],
            card: false,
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

type Area = Bounds<Pixels>;
type Screen = Point<Pixels>;

impl Tile {
    fn endpoint(&self, key: Option<&str>, camera: &Placement) -> Area {
        let Some(&(a, b)) = key.and_then(|k| self.anchors.get(k)) else {
            return self.bounds(camera);
        };
        Bounds::new(
            camera.map(Pt::new(self.origin.x + a.x, self.origin.y + a.y)),
            size(px((b.x - a.x) * camera.zoom), px((b.y - a.y) * camera.zoom)),
        )
    }
    pub(crate) fn port(&self, camera: &Placement) -> Area {
        let b = self.bounds(camera);
        let side = px((HEADER * camera.zoom * 0.65).clamp(12., 20.));
        let center = b.origin + point(b.size.width - side * 0.75, px(HEADER * camera.zoom * 0.5));
        Bounds::new(center - point(side, side) * 0.5, size(side, side))
    }
}

impl Board {
    fn ends(&self, i: usize, link: &BoardLink, camera: &Placement) -> Option<(Area, Area)> {
        let tile = self.tiles.get(i)?;
        let l = tile.relations.get(link.index)?;
        Some((
            tile.endpoint(l.node.as_deref(), camera),
            self.tiles
                .get(link.target)?
                .endpoint(l.target_node.as_deref(), camera),
        ))
    }
    pub(crate) fn port_hit(&self, p: Screen, camera: &Placement) -> Option<usize> {
        self.order()
            .rev()
            .find(|&i| self.tiles[i].port(camera).contains(&p))
    }
    pub(crate) fn link_hit(&self, p: Screen, camera: &Placement) -> Option<(usize, usize)> {
        for (i, t) in self.tiles.iter().enumerate().rev() {
            for l in t.links.iter().rev() {
                if let Some((a, b)) = self.ends(i, l, camera)
                    && curve::hit(a, b, p, self.style)
                {
                    return Some((i, l.index));
                }
            }
        }
        None
    }
    pub(crate) fn controls(
        &self,
        camera: &Placement,
        clip: &Area,
        theme: &Theme,
        selected: Option<(usize, usize)>,
        preview: Option<(Screen, Screen)>,
        w: &mut Window,
    ) {
        let accent = paint::color(theme.accent);
        if let Some((i, k)) = selected
            && let Some(l) = self
                .tiles
                .get(i)
                .and_then(|t| t.links.iter().find(|l| l.index == k))
            && let Some((a, b)) = self.ends(i, l, camera)
        {
            curve::draw(
                a,
                b,
                l.annotation,
                self.style,
                clip,
                gpui::rgb(0xf28c28).into(),
                w,
            );
        }
        if let Some((start, p)) = preview {
            let dst = self
                .hit(p, camera)
                .filter(|(i, _)| *i != self.active)
                .map(|(i, _)| self.tiles[i].bounds(camera));
            if let Some(area) = dst {
                w.paint_quad(gpui::quad(
                    area,
                    3.,
                    gpui::transparent_black(),
                    3.,
                    accent,
                    gpui::BorderStyle::Solid,
                ));
            }
            curve::draw(
                Area::new(start, Default::default()),
                Area::new(p, Default::default()),
                false,
                self.style,
                clip,
                self.style.color(accent),
                w,
            );
        }
        for i in self.order() {
            let area = self.tiles[i].port(camera);
            if !area.intersects(clip) {
                continue;
            }
            let r = area.size.width * 0.5;
            w.paint_quad(gpui::quad(
                area,
                r,
                paint::color(theme.background),
                1.5,
                accent,
                gpui::BorderStyle::Solid,
            ));
            let c = area.center();
            for v in [point(r * 0.48, px(0.)), point(px(0.), r * 0.48)] {
                paint::line(c - v, c + v, accent, w);
            }
        }
    }
}
