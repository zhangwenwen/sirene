//! Screen-space project links. Only the local anchor bounds are cached.
use crate::paint;
use crate::settings::{Config, LinkColor, LinkRoute};

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Style {
    route: LinkRoute,
    color: LinkColor,
    hide_arrows: bool,
    solid_notes: bool,
}

impl Style {
    pub(super) fn from_config(config: &Config) -> Self {
        Self {
            route: config.link_route,
            color: config.link_color,
            hide_arrows: !config.link_arrows,
            solid_notes: !config.link_dashes,
        }
    }

    pub(super) fn color(self, accent: Hsla) -> Hsla {
        self.custom_color().map(paint::color).unwrap_or(accent)
    }

    fn custom_color(self) -> Option<sirene_core::scene::Color> {
        Some(sirene_core::scene::Color::rgb(match self.color {
            LinkColor::Accent => return None,
            LinkColor::Blue => 0x4088f5,
            LinkColor::Teal => 0x10a58b,
            LinkColor::Orange => 0xe78122,
            LinkColor::Purple => 0x9564df,
        }))
    }
}
use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, point, px};

type P = Point<Pixels>;

fn route(from: Bounds<Pixels>, to: Bounds<Pixels>) -> [P; 4] {
    let a = from.center();
    let b = to.center();
    let delta = b - a;
    let gap_x = delta.x.abs() - (from.size.width + to.size.width) * 0.5;
    let gap_y = delta.y.abs() - (from.size.height + to.size.height) * 0.5;
    let horizontal = gap_x >= gap_y;
    let (u, v, ra, rb, gap) = if horizontal {
        let sign = if delta.x < px(0.) { -1. } else { 1. };
        (
            point(px(sign), px(0.)),
            point(px(0.), px(sign)),
            from.size.width * 0.5,
            to.size.width * 0.5,
            gap_x,
        )
    } else {
        let sign = if delta.y < px(0.) { -1. } else { 1. };
        (
            point(px(0.), px(sign)),
            point(px(-sign), px(0.)),
            from.size.height * 0.5,
            to.size.height * 0.5,
            gap_y,
        )
    };
    let start = a + u * f32::from(ra);
    if gap <= px(0.) {
        // Overlapping tiles: exit and return on the same side.
        let end = b + u * f32::from(rb);
        let reach = (f32::from(gap.abs()) * 0.5 + 36.).min(120.);
        return [start, start + u * reach, end + u * reach, end];
    }
    let end = b - u * f32::from(rb);
    let run = f32::from(gap);
    let cross = f32::from(if horizontal { delta.y } else { delta.x }).abs();
    // Aligned objects get a shallow arc. Fade it out continuously as
    // the perpendicular offset grows into a natural S curve.
    let bow = (run * 0.14).min(42.);
    let lift = v * (bow - cross * 0.35).max(0.);
    let reach = run * 0.44;
    [start, start + u * reach - lift, end - u * reach - lift, end]
}

// A cubic uses two controls, a polyline uses two bends. Both painting and
// pointer selection consume the same four points.
fn points(from: Bounds<Pixels>, to: Bounds<Pixels>, style: LinkRoute) -> [P; 4] {
    let curve = route(from, to);
    let [a, _, _, b] = curve;
    match style {
        LinkRoute::Curve => curve,
        LinkRoute::Straight => [a, a, b, b],
        LinkRoute::Elbow => {
            let gap_x =
                (to.center().x - from.center().x).abs() - (from.size.width + to.size.width) * 0.5;
            let gap_y =
                (to.center().y - from.center().y).abs() - (from.size.height + to.size.height) * 0.5;
            if gap_x.max(gap_y) <= px(0.) {
                return curve;
            }
            if gap_x >= gap_y {
                let mid = (a.x + b.x) * 0.5;
                [a, point(mid, a.y), point(mid, b.y), b]
            } else {
                let mid = (a.y + b.y) * 0.5;
                [a, point(a.x, mid), point(b.x, mid), b]
            }
        }
    }
}

pub(super) fn handles(a: Bounds<Pixels>, b: Bounds<Pixels>, style: Style) -> [P; 2] {
    let [start, _, _, end] = points(a, b, style.route);
    [start, end]
}

pub(super) fn draw(
    from: Bounds<Pixels>,
    to: Bounds<Pixels>,
    note: bool,
    style: Style,
    clip: &Bounds<Pixels>,
    color: Hsla,
    window: &mut Window,
) {
    let points = points(from, to, style.route);
    let [a, c1, c2, b] = points;
    // A Bézier is contained in its control hull, including the curved
    // portion that may still be visible with both endpoints offscreen.
    if points.iter().all(|p| p.x < clip.origin.x - px(10.))
        || points.iter().all(|p| p.y < clip.origin.y - px(10.))
        || points
            .iter()
            .all(|p| p.x > clip.origin.x + clip.size.width + px(10.))
        || points
            .iter()
            .all(|p| p.y > clip.origin.y + clip.size.height + px(10.))
    {
        return;
    }
    let length = |d: P| f32::from(d.x).hypot(f32::from(d.y));
    let span = length(b - a);
    let tangent = if b == c2 { b - a } else { b - c2 };
    let norm = length(tangent);
    if !span.is_finite() || span < 1. || !norm.is_finite() || norm < 0.01 {
        return;
    }
    let mut path = PathBuilder::stroke(px(if note { 1.7 } else { 2. }));
    if note && !style.solid_notes {
        let step = (span / 400.).max(10.);
        path = path.dash_array(&[px(step * 0.56), px(step * 0.44)]);
    }
    path.move_to(a);
    match style.route {
        LinkRoute::Curve => path.cubic_bezier_to(b, c1, c2),
        LinkRoute::Straight => path.line_to(b),
        LinkRoute::Elbow => {
            path.line_to(c1);
            path.line_to(c2);
            path.line_to(b)
        }
    };
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
    if !note && !style.hide_arrows {
        let u = tangent * ((span * 0.35).min(8.) / norm);
        let v = point(-u.y, u.x) * 0.5;
        paint::line(b, b - u + v, color, window);
        paint::line(b, b - u - v, color, window);
    }
}

/// Follow the rendered curve, including the gaps of dashed annotations.
pub(super) fn hit(from: Bounds<Pixels>, to: Bounds<Pixels>, p: P, style: Style) -> bool {
    let [a, c, d, b] = points(from, to, style.route);
    let controls = [a, c, d, b];
    let r = px(6.);
    if controls.iter().all(|q| q.x < p.x - r)
        || controls.iter().all(|q| q.x > p.x + r)
        || controls.iter().all(|q| q.y < p.y - r)
        || controls.iter().all(|q| q.y > p.y + r)
    {
        return false;
    }
    let dot = |x: P, y: P| f32::from(x.x) * f32::from(y.x) + f32::from(x.y) * f32::from(y.y);
    let near = |prev: P, q: P| {
        let v = q - prev;
        let diff = p - prev - v * (dot(p - prev, v) / dot(v, v).max(0.001)).clamp(0., 1.);
        dot(diff, diff) <= 36.
    };
    if style.route != LinkRoute::Curve {
        return controls.windows(2).any(|pair| near(pair[0], pair[1]));
    }
    let mut prev = a;
    let n = (dot(b - a, b - a).sqrt() / 12.).clamp(24., 256.) as usize;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let s = 1. - t;
        let q = a * (s * s * s) + c * (3. * s * s * t) + d * (3. * s * t * t) + b * (t * t * t);
        if near(prev, q) {
            return true;
        }
        prev = q;
    }
    false
}
pub(super) struct ExportLink {
    points: [P; 4],
    note: bool,
    style: Style,
}

impl ExportLink {
    pub(super) fn new(from: Bounds<Pixels>, to: Bounds<Pixels>, note: bool, style: Style) -> Self {
        Self {
            points: points(from, to, style.route),
            note,
            style,
        }
    }

    pub(super) fn bounds(&self) -> [P; 4] {
        self.points
    }

    pub(super) fn append(
        &self,
        scene: &mut sirene_core::scene::Scene,
        offset: sirene_core::scene::Pt,
        accent: sirene_core::scene::Color,
    ) {
        use sirene_core::scene::{Element, Owner, Primitive, Pt, Segment, Stroke};
        let map = |p: P| Pt::new(f32::from(p.x) + offset.x, f32::from(p.y) + offset.y);
        let [a, c, d, b] = self.points;
        let len = |p: P| f32::from(p.x).hypot(f32::from(p.y));
        let span = len(b - a);
        if span < 1. {
            return;
        }
        let mut segments = vec![Segment::Move(map(a))];
        match self.style.route {
            LinkRoute::Curve => segments.push(Segment::Cubic {
                c1: map(c),
                c2: map(d),
                to: map(b),
            }),
            LinkRoute::Straight => segments.push(Segment::Line(map(b))),
            LinkRoute::Elbow => segments.extend([c, d, b].map(|p| Segment::Line(map(p)))),
        }
        let mut stroke = Stroke::new(
            if self.note { 1.7 } else { 2. },
            self.style.custom_color().unwrap_or(accent),
        );
        if self.note && !self.style.solid_notes {
            let step = (span / 400.).max(10.);
            stroke.dash = Some((step * 0.56, step * 0.44));
        }
        let t = if b == d { b - a } else { b - d };
        if !self.note && !self.style.hide_arrows && len(t) > 0.01 {
            let u = t * ((span * 0.35).min(8.) / len(t));
            let v = point(-u.y, u.x) * 0.5;
            segments.extend([
                Segment::Move(map(b - u + v)),
                Segment::Line(map(b)),
                Segment::Line(map(b - u - v)),
            ]);
        }
        scene.elements.push(Element::new(
            Owner::Diagram,
            Primitive::path(segments, None, Some(stroke)),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: f32, y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), gpui::size(px(100.), px(60.)))
    }
    #[test]
    fn routes_on_facing_edges_and_bends_even_when_aligned() {
        let left = rect(0., 0.);
        let right = rect(200., 0.);
        let [a, c, d, b] = route(left, right);
        assert_eq!(a, point(px(100.), px(30.)));
        assert_eq!(b, point(px(200.), px(30.)));
        assert!(c.y < a.y && d.y < b.y);
        let [back, _, _, end] = route(right, left);
        assert_eq!((back, end), (b, a));
        let [a, c, d, b] = route(rect(0., 220.), rect(70., 0.));
        assert_eq!((a.y, b.y), (px(220.), px(60.)));
        assert!(c.y < a.y && d.y > b.y);
        assert_eq!((a.x, b.x), (c.x, d.x));
    }
    #[test]
    fn overlapping_objects_use_external_handles() {
        let [a, c, d, b] = route(rect(0., 0.), rect(90., 10.));
        assert!(c.x > a.x && d.x > b.x);
    }

    #[test]
    fn links_follow_the_displayed_route() {
        let a = rect(0., 0.);
        let b = rect(300., 130.);
        let straight = Style {
            route: LinkRoute::Straight,
            ..Default::default()
        };
        let elbow = Style {
            route: LinkRoute::Elbow,
            ..Default::default()
        };
        let bend = point(px(200.), px(30.));
        let diagonal = point(px(150.), px(62.5));
        assert!(hit(a, b, bend, elbow));
        assert!(!hit(a, b, bend, straight));
        assert!(hit(a, b, diagonal, straight));
        assert!(!hit(a, b, diagonal, elbow));
    }
}
