//! [INPUT]: 地图、草稿、路线、图层开关、鼠标和屏幕坐标
//! [OUTPUT]: 可平移缩放的地图、避让立体模型的标注、位置标记和差异轮廓
//! [POS]: 桌面视口与验收叠层，共用世界坐标，立体模式按深度筛选标记
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{
    controls::{AQUA, GOLD, INK, RED, TEXT, strong},
    eg,
};
use crate::{
    analysis::route::Route,
    draft::Plan,
    world::{Kind, Place, Role, World, XY, xy},
};
use eg::{Align2, Color32 as C, FontId, Painter, Pos2, Rect, Shape, Stroke, vec2};
use std::collections::BTreeSet;

pub const SITE_SPAN: f64 = 12.;

pub struct Camera {
    pub center: XY,
    pub scale: f64,
    pub screen: Rect,
    extent: [XY; 2],
    destination: Option<(XY, f64)>,
}
pub fn extent(points: impl Iterator<Item = XY>) -> [XY; 2] {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for pt in points {
        for a in 0..2 {
            lo[a] = lo[a].min(pt[a]);
            hi[a] = hi[a].max(pt[a]);
        }
    }
    [lo, hi]
}
pub fn midpoint([a, b]: [XY; 2]) -> XY {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}
impl Camera {
    pub fn new(w: &World, screen: Rect) -> Self {
        let land = w
            .faces
            .iter()
            .enumerate()
            .filter(|(i, f)| {
                w.grid.areas[*i] > 0. && f.terrain % 256 != 0 && w.role(*i) != Role::Sea
            })
            .flat_map(|(_, f)| f.ids.map(|id| xy(w.points[id])));
        let sites = w
            .places
            .iter()
            .filter(|p| w.locate(p.at).is_some())
            .map(|p| p.at);
        let points = extent(land.chain(sites));
        let extent = if (0..2).all(|i| points[1][i] > points[0][i]) {
            points
        } else {
            w.bounds
        };
        let mut c = Self {
            center: midpoint(extent),
            scale: 1.,
            screen,
            extent,
            destination: None,
        };
        c.scale = c.home_scale();
        c
    }
    pub fn pos(&self, [x, y]: XY) -> Pos2 {
        self.screen.center()
            + vec2(
                ((x - self.center[0]) * self.scale) as f32,
                ((self.center[1] - y) * self.scale) as f32,
            )
    }
    pub fn at(&self, p: Pos2) -> XY {
        let v = p - self.screen.center();
        [
            self.center[0] + v.x as f64 / self.scale,
            self.center[1] - v.y as f64 / self.scale,
        ]
    }
    fn fit(&self, [lo, hi]: [XY; 2]) -> f64 {
        let width = (self.screen.width() - 138.).max(260.) as f64;
        let height = (self.screen.height() - 164.).max(180.) as f64;
        (width / (hi[0] - lo[0]).max(1e-6)).min(height / (hi[1] - lo[1]).max(1e-6))
    }
    fn home_scale(&self) -> f64 {
        self.fit(self.extent)
    }
    pub fn factor(&self) -> f64 {
        self.scale / self.home_scale()
    }
    pub fn full(&mut self) {
        self.frame(self.extent)
    }
    pub fn frame(&mut self, b: [XY; 2]) {
        let scale = self
            .fit(b)
            .clamp(self.home_scale() * 0.42, self.home_scale() * 7.5);
        self.destination = Some((midpoint(b), scale));
    }
    pub fn detail(&mut self, b: [XY; 2], tilted: bool) {
        let [[x, y], [u, v]] = b;
        let (dx, dy) = ((u - x).max(0.01), (v - y).max(0.01));
        let fit = if tilted {
            let span = (dx + dy * 0.28).max(dy * 0.83) * 1.13;
            self.screen.width() as f64 / span
        } else {
            self.fit(b)
        };
        self.destination = Some((
            midpoint(b),
            fit.clamp(self.home_scale() * 0.42, self.home_scale() * 85.),
        ));
    }
    pub fn focus(&mut self, at: XY, side: bool) {
        let scale = self.scale.max(self.home_scale() * 5.);
        let offset = if side { 170. / scale } else { 0. };
        self.destination = Some(([at[0] + offset, at[1]], scale));
    }
    pub fn close_up(&mut self, at: XY) {
        let scale = (self.screen.width() as f64 / SITE_SPAN).min(self.home_scale() * 90.);
        self.destination = Some((at, self.scale.max(scale)));
    }
    pub fn jump(&mut self) {
        if let Some((center, scale)) = self.destination.take() {
            self.center = center;
            self.scale = scale
        }
    }
    pub fn moving(&self) -> bool {
        self.destination.is_some()
    }
    pub fn step(&mut self, ctx: &eg::Context) {
        let Some((center, scale)) = self.destination else {
            return;
        };
        let dt = ctx.input(|s| s.stable_dt).min(0.05) as f64;
        let f = 1. - (-dt * 16.).exp();
        self.scale += (scale - self.scale) * f;
        for (coord, target) in self.center.iter_mut().zip(center) {
            *coord += (target - *coord) * f;
        }
        if self.pos(center).distance(self.screen.center()) < 0.25
            && (scale / self.scale - 1.).abs() < 0.001
        {
            self.jump()
        }
        ctx.request_repaint();
    }
    pub fn zoom(&mut self, times: f64, pos: Pos2) {
        let old = self.at(pos);
        self.destination = None;
        let home = self.home_scale();
        self.scale = (self.scale * times).clamp(home * 0.42, home * 90.);
        let new = self.at(pos);
        for i in 0..2 {
            self.center[i] += old[i] - new[i]
        }
    }
    pub fn input(&mut self, r: &eg::Response) {
        if r.double_clicked() {
            self.full();
            return;
        }
        if r.dragged() {
            let d = r.drag_delta();
            self.destination = None;
            self.center[0] -= d.x as f64 / self.scale;
            self.center[1] += d.y as f64 / self.scale;
        }
        let Some(pos) = r.hover_pos() else { return };
        let k = r
            .ctx
            .input(|i| (i.smooth_scroll_delta.y * 0.005).exp() * i.zoom_delta());
        if k != 1. {
            self.zoom(k as f64, pos)
        }
    }
}
pub struct Layers {
    pub places: bool,
    pub lanes: bool,
    pub mesh: bool,
    pub changes: bool,
    pub route: bool,
}
impl Default for Layers {
    fn default() -> Self {
        Self {
            places: true,
            lanes: true,
            mesh: false,
            changes: true,
            route: true,
        }
    }
}
#[derive(Clone, Copy)]
pub struct Pin {
    pub point: XY,
    pub site: Option<usize>,
}
impl Pin {
    pub fn at(self, w: &World) -> XY {
        self.site
            .and_then(|i| w.places.get(i))
            .map_or(self.point, |p| p.at)
    }
}
pub struct Outline {
    edges: Vec<[usize; 2]>,
    pub faces: Vec<usize>,
}
impl Outline {
    pub fn new(plan: &Plan) -> Self {
        let w = &plan.world;
        let mut active = vec![false; w.points.len()];
        let mut selected = vec![false; w.faces.len()];
        for &id in &plan.vertices {
            active[id] = true
        }
        for &id in &plan.faces {
            selected[id] = true
        }
        let mut edges = BTreeSet::new();
        let mut faces = vec![];
        for (id, f) in w.faces.iter().enumerate() {
            if !selected[id] && !f.ids.iter().any(|&v| active[v]) {
                continue;
            }
            faces.push(id);
            let [a, b, c] = f.ids;
            for (x, y) in [(a, b), (b, c), (c, a)] {
                let edge = [x.min(y), x.max(y)];
                if !edges.remove(&edge) {
                    edges.insert(edge);
                }
            }
        }
        Self {
            edges: edges.into_iter().collect(),
            faces,
        }
    }
    pub fn paint(&self, w: &World, c: &Camera, p: &Painter) {
        let screen = c.screen.expand(2.);
        let point = |id: usize| c.pos(xy(w.points[id]));
        let mut mesh = eg::Mesh::default();
        for &i in &self.faces {
            let pts = w.faces[i].ids.map(point);
            if !screen.intersects(Rect::from_points(&pts)) {
                continue;
            }
            let n = mesh.vertices.len() as u32;
            for pt in pts {
                mesh.colored_vertex(pt, C::from_rgba_unmultiplied(255, 190, 87, 18))
            }
            mesh.add_triangle(n, n + 1, n + 2);
        }
        p.add(mesh);
        for edge in &self.edges {
            let path = edge.map(point);
            if screen.intersects(Rect::from_points(&path)) {
                p.line_segment(path, Stroke::new(3.4, C::from_black_alpha(100)));
                p.line_segment(path, Stroke::new(1.65, GOLD));
            }
        }
    }
}
pub fn mesh(w: &World, c: &Camera, p: &Painter) {
    for face in &w.faces {
        let pts = face.ids.map(|i| c.pos(xy(w.points[i])));
        if !c.screen.intersects(Rect::from_points(&pts)) {
            continue;
        }
        p.add(Shape::closed_line(
            pts.to_vec(),
            Stroke::new(0.8, C::from_white_alpha(66)),
        ));
    }
}
fn step_size(scale: f64) -> f64 {
    let ideal = 118. / scale;
    let unit = 10_f64.powf(ideal.log10().floor());
    if ideal < 2. * unit {
        unit
    } else if ideal < 5. * unit {
        2. * unit
    } else {
        5. * unit
    }
}
pub fn guides(c: &Camera, p: &Painter) {
    let mut shade = eg::Mesh::default();
    let rect = c.screen;
    for q in [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ] {
        shade.colored_vertex(q, C::from_black_alpha(45))
    }
    shade.colored_vertex(rect.center(), C::TRANSPARENT);
    for i in 0..4 {
        shade.add_triangle(i, (i + 1) % 4, 4)
    }
    p.add(shade);
    let [x0, y1] = c.at(c.screen.left_top());
    let [x1, y0] = c.at(c.screen.right_bottom());
    let n = step_size(c.scale) * 2.;
    let stroke = Stroke::new(0.75, C::from_white_alpha(12));
    for i in 0..32 {
        let x = ((x0 / n).ceil() + i as f64) * n;
        if x > x1 {
            break;
        }
        p.vline(c.pos([x, 0.]).x, c.screen.y_range(), stroke);
    }
    for i in 0..32 {
        let y = ((y0 / n).ceil() + i as f64) * n;
        if y > y1 {
            break;
        }
        p.hline(c.screen.x_range(), c.pos([0., y]).y, stroke);
        if c.factor() <= 2.5 {
            for j in 0..32 {
                let x = ((x0 / n).ceil() + j as f64) * n;
                if x > x1 {
                    break;
                }
                let q = c.pos([x, y]);
                let marker = Stroke::new(1., C::from_white_alpha(37));
                p.line_segment([q - vec2(3., 0.), q + vec2(3., 0.)], marker);
                p.line_segment([q - vec2(0., 3.), q + vec2(0., 3.)], marker);
            }
        }
    }
}
pub fn scale_bar(c: &Camera, p: &Painter) {
    let n = step_size(c.scale);
    let width = (n * c.scale) as f32;
    let start = c.screen.left_bottom() + vec2(23., -26.);
    let end = start + vec2(width, 0.);
    let line = vec![start - vec2(0., 5.), start, end, end - vec2(0., 5.)];
    p.add(Shape::line(
        line.clone(),
        Stroke::new(3., C::from_black_alpha(110)),
    ));
    p.add(Shape::line(line, Stroke::new(1.4, TEXT)));
    halo(
        p,
        start + vec2(width * 0.5, -13.),
        &n.to_string(),
        FontId::proportional(12.),
        TEXT,
    );
}
pub fn lanes(w: &World, c: &Camera, p: &Painter) {
    for (i, f) in w.faces.iter().enumerate() {
        if w.role(i) != Role::Sea {
            continue;
        }
        let mut gates = vec![];
        for &j in &w.grid.neighbors[i] {
            if !w.passable(j, false) {
                continue;
            }
            let mut ids = f.ids.into_iter().filter(|a| w.faces[j].ids.contains(a));
            if let (Some(a), Some(b)) = (ids.next(), ids.next()) {
                gates.push(c.pos(midpoint([xy(w.points[a]), xy(w.points[b])])));
            }
        }
        let center = c.pos(w.grid.centers[i]);
        let paths = if gates.len() == 2 {
            vec![[gates[0], gates[1]]]
        } else {
            gates.into_iter().map(|q| [q, center]).collect()
        };
        for path in paths {
            if !c.screen.intersects(Rect::from_points(&path)) {
                continue;
            }
            p.extend(Shape::dashed_line(
                &path,
                Stroke::new(1.25, C::from_rgba_unmultiplied(122, 208, 216, 155)),
                4.,
                5.,
            ));
        }
    }
}
pub fn route(r: &Route, c: &Camera, p: &Painter) {
    let color = if r.reachable { AQUA } else { RED };
    if r.reachable {
        let pts: Vec<_> = r.points.iter().map(|&point| c.pos(point)).collect();
        p.add(Shape::line(
            pts.clone(),
            Stroke::new(6., C::from_black_alpha(140)),
        ));
        p.add(Shape::line(pts, Stroke::new(3.2, color)));
    }
    for point in [r.start, r.end] {
        let q = c.pos(point);
        p.circle_filled(q, 9., INK);
        p.circle_stroke(q, 10., Stroke::new(2.2, color));
    }
}
pub fn moves(old: &World, plan: &Plan, c: &Camera, p: &Painter) {
    for &i in &plan.sites {
        let a = c.pos(old.places[i].at);
        let b = c.pos(plan.world.places[i].at);
        if a.distance(b) > 16. {
            p.circle_stroke(a, 6., Stroke::new(2., GOLD));
            let dir = (b - a).normalized();
            p.extend(Shape::dashed_line(
                &[a + dir * 6., b - dir * 10.],
                Stroke::new(2., GOLD),
                4.,
                3.,
            ));
        }
        let angle = plan.world.places[i].yaw.to_radians() as f32;
        let d = vec2(angle.cos(), -angle.sin());
        p.circle_stroke(b, 11., Stroke::new(1.7, GOLD));
        p.arrow(b + d * 11., d * 20., Stroke::new(2., GOLD));
    }
}
pub fn halo(p: &Painter, center: Pos2, s: &str, font: FontId, color: C) {
    let galley = p.layout_no_wrap(s.into(), font, color);
    let at = Align2::CENTER_CENTER.anchor_size(center, galley.size()).min;
    let shadow = C::from_rgba_unmultiplied(13, 26, 29, 208);
    for v in [
        vec2(-1., 0.),
        vec2(1., 0.),
        vec2(0., -1.),
        vec2(0., 1.4),
        vec2(0., 2.),
    ] {
        p.galley_with_override_text_color(at + v, galley.clone(), shadow);
    }
    p.galley(at, galley, color);
}
fn rank(kind: Kind) -> u8 {
    match kind {
        Kind::Town => 0,
        Kind::Fort => 1,
        Kind::Castle => 2,
        Kind::Bridge => 3,
        Kind::Village => 4,
        Kind::Other => 5,
    }
}
fn visible(site: &Place, zoom: f64) -> bool {
    zoom >= [0., 1.4, 1.75, 3., 3.4, 3.4][rank(site.kind) as usize]
}
pub struct Overlay<'a> {
    pub camera: &'a Camera,
    pub terrain: Option<&'a super::relief::orbit::Frame>,
}
impl Overlay<'_> {
    fn site_radius(&self, site: &Place) -> f32 {
        self.terrain
            .and_then(|f| f.site_radius(&site.id))
            .unwrap_or(0.)
            * self.camera.scale as f32
    }
    fn pos(&self, w: &World, p: XY) -> Option<Pos2> {
        match self.terrain {
            Some(f) => f.pos(self.camera.screen, w, p),
            None => Some(self.camera.pos(p)),
        }
    }
    pub fn at(&self, p: Pos2) -> Option<XY> {
        match self.terrain {
            Some(f) => f.pick(self.camera.screen, p),
            None => Some(self.camera.at(p)),
        }
    }
}
pub fn pick(w: &World, view: &Overlay<'_>, at: Pos2, places: bool) -> Option<Pin> {
    let c = view.camera;
    let site = places
        .then(|| {
            w.places
                .iter()
                .enumerate()
                .filter(|(_, p)| visible(p, c.factor()))
                .filter_map(|(i, p)| Some((i, view.pos(w, p.at)?.distance(at))))
                .filter(|(i, d)| *d <= view.site_radius(&w.places[*i]).clamp(12., 32.))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        })
        .flatten();
    Some(Pin {
        point: view.at(at)?,
        site,
    })
}
fn marker(p: &Painter, at: Pos2, t: Kind, emphasis: bool) {
    let (r, color) = match t {
        Kind::Town => (5., GOLD),
        Kind::Fort => (4., AQUA),
        Kind::Castle => (3.6, C::from_rgb(255, 236, 195)),
        Kind::Bridge => (3., C::from_rgb(154, 232, 240)),
        _ => (2.5, TEXT),
    };
    if emphasis {
        p.circle_filled(at, r + 6., C::from_rgba_unmultiplied(255, 205, 95, 65));
        p.circle_stroke(at, r + 7., Stroke::new(1.7, GOLD));
    }
    if matches!(t, Kind::Castle | Kind::Fort) {
        p.rect_filled(Rect::from_center_size(at, vec2(2., 2.) * (r + 1.5)), 2, INK);
        p.rect_filled(Rect::from_center_size(at, vec2(2., 2.) * r), 1, color);
    } else {
        p.circle_filled(at, r + 1.8, INK);
        p.circle_filled(at, r, color);
        if t == Kind::Town {
            p.circle_filled(at, 2.1, INK);
        }
    }
}
pub fn places(
    w: &World,
    view: &Overlay<'_>,
    p: &Painter,
    pin: Option<Pin>,
    active: Option<usize>,
    enabled: bool,
    route: Option<&Route>,
) {
    let c = view.camera;
    let end = |p: &Place| route.is_some_and(|r| r.start == p.at || r.end == p.at);
    let target = pin.and_then(|m| m.site);
    let zoom = c.factor();
    let mut items: Vec<_> = w
        .places
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            (enabled && (visible(s, zoom) || end(s)) || Some(*i) == target)
                && view
                    .pos(w, s.at)
                    .is_some_and(|q| c.screen.expand(8.).contains(q))
        })
        .collect();
    items.sort_by_key(|&(i, s)| (Some(i) != target, !end(s), Some(i) != active, rank(s.kind)));
    // ---- 先为浮层与比例尺留白，再按地点等级分配标注 ----
    let mut avoid: Vec<Rect> = p.ctx().memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| matches!(l.order, eg::Order::Middle | eg::Order::Foreground))
            .filter_map(|l| m.area_rect(l.id).map(|r| r.expand(6.)))
            .collect()
    });
    avoid.push(Rect::from_min_size(
        c.screen.left_bottom() - vec2(0., 76.),
        vec2(285., 74.),
    ));
    let mut labels = vec![];
    for (i, s) in items {
        let Some(q) = view.pos(w, s.at) else { continue };
        let selected = Some(i) == target || Some(i) == active;
        let major = s.kind == Kind::Town || end(s);
        let dot = Rect::from_center_size(q, vec2(13., 13.));
        if !c.screen.shrink(1.).contains_rect(dot)
            || !selected && avoid.iter().any(|r| r.intersects(dot))
        {
            continue;
        }
        let radius = view.site_radius(s);
        if radius < 7. {
            marker(p, q, s.kind, selected);
            avoid.push(dot);
        } else {
            avoid.push(dot.expand(radius - 6.5));
        }
        if !selected && !end(s) && zoom < [0., 1.9, 2.9, 7.7, 6.7, 6.7][rank(s.kind) as usize] {
            continue;
        }
        let size = if major || selected {
            16.
        } else if s.kind == Kind::Castle {
            14.
        } else {
            13.
        };
        let font = if major || selected {
            strong(size)
        } else {
            FontId::proportional(size)
        };
        let text = super::controls::compact(&s.name, 16);
        let dims = p.layout_no_wrap(text.clone(), font.clone(), TEXT).size();
        let margin = if selected || end(s) { 17_f32 } else { 12. };
        let dx = dims.x * 0.5 + margin.max(radius + 6.);
        let dy = dims.y * 0.5 + (margin - 2.).max(radius + 5.);
        for shift in [vec2(0., dy), vec2(dx, 0.), vec2(-dx, 0.), vec2(0., -dy)] {
            let bounds = Rect::from_center_size(q + shift, dims + vec2(7., 3.));
            if !c.screen.shrink(5.).contains_rect(bounds)
                || avoid.iter().any(|r| r.intersects(bounds))
            {
                continue;
            }
            let color = if selected {
                GOLD
            } else if end(s) {
                C::from_rgb(162, 255, 231)
            } else if major {
                C::from_rgb(255, 249, 219)
            } else {
                TEXT
            };
            labels.push((bounds.center(), text, font, color));
            avoid.push(bounds);
            break;
        }
    }
    for (at, label, font, color) in labels {
        halo(p, at, &label, font, color)
    }
    if let Some(m) = pin
        && m.site.is_none()
        && let Some(q) = view.pos(w, m.point)
    {
        p.circle_stroke(q, 11., Stroke::new(2., GOLD));
        p.circle_filled(q, 3., GOLD);
    }
}
