//! [INPUT]: Agent 请求、原始及重建后的拓扑、MOD 角色和地点
//! [OUTPUT]: 只在内存中改动的拓扑、顶点、地形、地点和检查结果
//! [POS]: 单份草稿的编辑操作，正式写入由 storage 负责
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::geometry::{self as geo, Circle};
use super::mesh;
use crate::analysis::{route::Query, slope};
use crate::world::{Role, World, XY, dist, terrain, xy};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Remesh(mesh::Spec),
    Paint {
        at: XY,
        radius: f64,
        from: u32,
        to: u32,
    },
    Raise {
        at: XY,
        radius: f64,
        delta: f64,
    },
    Face {
        id: usize,
        to: u32,
    },
    Height {
        id: usize,
        z: f64,
    },
    #[serde(alias = "mountain")]
    Ridge {
        path: Vec<XY>,
        width: f64,
        height: f64,
        #[serde(default)]
        gaps: Vec<Circle>,
        snow_above: Option<f64>,
    },
    River {
        path: Vec<XY>,
        width: f64,
        #[serde(default)]
        depth: f64,
        #[serde(default)]
        gaps: Vec<Circle>,
    },
    Forest {
        at: Option<XY>,
        radius: Option<f64>,
        polygon: Option<Vec<XY>>,
        min_height: Option<f64>,
        max_height: Option<f64>,
        max_slope: Option<f64>,
        density: Option<f64>,
        #[serde(default)]
        seed: u32,
    },
    Smooth {
        at: XY,
        radius: f64,
        strength: Option<f64>,
    },
    Flatten {
        at: XY,
        radius: f64,
        z: f64,
    },
    Move {
        id: String,
        at: Option<XY>,
        yaw: Option<f64>,
    },
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub ops: Vec<Op>,
    #[serde(default)]
    pub routes: Vec<Query>,
    #[serde(default)]
    pub allow_protected: bool,
    #[serde(default)]
    pub clearance: f64,
}
impl Op {
    pub fn label(&self, w: &World) -> String {
        match self {
            Self::Remesh(spec) => spec.label(),
            Self::Paint { from, to, .. } => {
                format!("涂刷 {} → {}", w.rules.name(*from), w.rules.name(*to))
            }
            Self::Raise { delta, .. } => format!("调整高度 {delta:+}"),
            Self::Face { id, .. } => format!("修改地形 · 面 {id}"),
            Self::Height { id, .. } => format!("修改高度 · 顶点 {id}"),
            Self::Ridge { height, .. } => format!("沿线造山 · 抬高 {height}"),
            Self::River { width, .. } => format!("开挖河道 · 宽 {width}"),
            Self::Forest { .. } => "按地势造林".into(),
            Self::Smooth { .. } => "平滑地形".into(),
            Self::Flatten { z, .. } => format!("平整地面 · 高度 {z}"),
            Self::Move { id, at, yaw } => {
                let verb = match (at, yaw) {
                    (Some(_), Some(_)) => "移动并旋转",
                    (Some(_), None) => "移动",
                    _ => "旋转",
                };
                format!("{verb}{}", w.display(id))
            }
        }
    }
}

#[derive(Default, Serialize, Debug)]
pub struct Skipped {
    pub faces: usize,
    pub vertices: usize,
    pub reasons: BTreeSet<String>,
    pub unchanged_ops: Vec<usize>,
}
#[derive(Clone, Copy)]
enum Guard {
    Unknown,
    Site(usize),
    Surface(&'static str),
}
impl Guard {
    fn reason(self, w: &World) -> String {
        match self {
            Self::Unknown => "未知地形或 WSE2 材质变体".into(),
            Self::Site(i) => format!("{} ({})", w.places[i].name, w.places[i].id),
            Self::Surface(s) => s.to_string(),
        }
    }
}
struct Brush {
    faces: Vec<Option<Guard>>,
    vertices: Vec<Option<Guard>>,
    skipped: Skipped,
    edits: usize,
}
impl Brush {
    fn new(before: &World, after: &World, q: &Request) -> Self {
        let mut faces = vec![None; before.faces.len()];
        let mut vertices = vec![None; before.points.len()];
        // ---- 原址与新址共用同一套 XY，地点未移动时只计算一次距离 ----
        let moved = before
            .places
            .iter()
            .zip(&after.places)
            .any(|(a, b)| a.at != b.at);
        for (w, check_sites) in [(before, true), (after, moved)] {
            if !q.allow_protected && check_sites {
                for (i, p) in w.places.iter().enumerate() {
                    if let Some(id) = w.locate(p.at) {
                        faces[id] = Some(Guard::Site(i))
                    }
                    if q.clearance > 0. {
                        let close = |at: XY| {
                            (at[0] - p.at[0]).abs() <= q.clearance && dist(at, p.at) <= q.clearance
                        };
                        for (id, &center) in w.grid.centers.iter().enumerate() {
                            if close(center) {
                                faces[id] = Some(Guard::Site(i))
                            }
                        }
                        for (id, &point) in w.points.iter().enumerate() {
                            if close(xy(point)) {
                                vertices[id] = Some(Guard::Site(i))
                            }
                        }
                    }
                }
            }
            for (id, f) in w.faces.iter().enumerate() {
                if !q.allow_protected {
                    let guard = match (w.bridge[id], w.role(id)) {
                        (Some(site), _) => Some(Guard::Site(site)),
                        (_, Role::Bridge) => Some(Guard::Surface("桥面")),
                        (_, Role::Sea) => Some(Guard::Surface("航线")),
                        _ if matches!(f.terrain, 0 | 8)
                            || w.rules.protected.contains(&f.terrain) =>
                        {
                            Some(Guard::Surface("水域、河流或自定义保护区"))
                        }
                        _ => None,
                    };
                    faces[id] = faces[id].or(guard);
                }
                if f.terrain >= 256 || terrain(f.terrain) == "未知" || w.grid.areas[id] <= 5e-13 {
                    faces[id] = Some(Guard::Unknown)
                }
                for j in f.ids {
                    vertices[j] = vertices[j].or(faces[id])
                }
            }
        }
        Self {
            faces,
            vertices,
            skipped: Skipped::default(),
            edits: 0,
        }
    }
    fn paint(&mut self, w: &mut World, i: usize, to: u32) {
        if w.faces[i].terrain == to {
            return;
        }
        if let Some(g) = self.faces[i] {
            self.skipped.faces += 1;
            self.skipped.reasons.insert(g.reason(w));
            return;
        }
        w.faces[i].terrain = to;
        self.edits += 1
    }
    fn height(&mut self, w: &mut World, i: usize, z: f64) {
        if w.points[i][2] == z {
            return;
        }
        if let Some(g) = self.vertices[i] {
            self.skipped.vertices += 1;
            self.skipped.reasons.insert(g.reason(w));
            return;
        }
        w.points[i][2] = z;
        self.edits += 1
    }
}
fn valid(to: u32) -> Result<()> {
    ensure!(to < 256 && terrain(to) != "未知", "无效基础地形 {to}");
    Ok(())
}
fn move_sites(w: &mut World, ops: &[Op]) -> Result<()> {
    for op in ops {
        let Op::Move { id, at, yaw } = op else {
            continue;
        };
        let i = w.resolve(id)?;
        let p = &mut w.places[i];
        ensure!(p.fixed, "只能移动静态地点");
        ensure!(at.is_some() || yaw.is_some(), "move 要提供 at 或 yaw");
        if let Some(a) = at {
            ensure!(
                a.iter().all(|v| v.is_finite() && v.abs() <= 1e7),
                "无效坐标"
            );
            p.at = a.map(|v| (v * 1e6).round() / 1e6);
        }
        if let Some(a) = yaw {
            ensure!((-360.0..=360.).contains(a), "方向必须在 -360 到 360 度之间");
            p.set_yaw(*a)
        }
    }
    w.index_bridges();
    Ok(())
}
// ---- 重布时保留完整的地点占用面，包括恰好落在共享边上的地点 ----
fn remesh_masks(base: &World, w: &World, brush: &Brush, r: f64) -> (Vec<bool>, Vec<bool>) {
    let mut protected: Vec<bool> = brush.faces.iter().map(Option::is_some).collect();
    let locked = brush.vertices.iter().map(Option::is_some).collect();
    let mut sites: Vec<_> = base
        .places
        .iter()
        .zip(&w.places)
        .flat_map(|(a, b)| std::iter::once(a.at).chain((a.at != b.at).then_some(b.at)))
        .collect();
    sites.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
    for (i, f) in w.faces.iter().enumerate() {
        if protected[i] {
            continue;
        }
        let tri = f.ids.map(|v| xy(w.points[v]));
        let [a, b, c] = tri;
        let radius = tri
            .into_iter()
            .map(|p| dist(p, w.grid.centers[i]))
            .fold(0., f64::max)
            + r
            + 1e-8;
        let center = w.grid.centers[i];
        let first = sites.partition_point(|p| p[0] - center[0] < -radius);
        protected[i] = sites[first..]
            .iter()
            .take_while(|p| p[0] - center[0] <= radius)
            .any(|&p| {
                (p[1] - center[1]).abs() <= radius
                    && (crate::world::grid::contains(tri, p)
                        || [(a, b), (b, c), (c, a)]
                            .iter()
                            .any(|&(u, v)| geo::point_distance(p, u, v) <= r))
            });
    }
    (protected, locked)
}
pub fn survey(
    base: &World,
    w: &World,
    poly: &[XY],
    clearance: f64,
    edges: bool,
) -> Result<serde_json::Value> {
    ensure!(
        clearance.is_finite() && clearance >= 0.,
        "地点保护距离不能为负数"
    );
    let q = Request {
        clearance,
        ..Request::default()
    };
    let mut old = w.clone();
    old.places.clone_from(&base.places);
    old.index_bridges();
    let brush = Brush::new(&old, w, &q);
    let (protected, locked) = remesh_masks(base, w, &brush, clearance);
    mesh::survey(w, poly, &protected, &locked, edges)
}
fn remesh(
    base: &World,
    w: &mut World,
    q: &Request,
    s: &mesh::Spec,
    brush: &mut Brush,
) -> Result<mesh::Report> {
    ensure!(!q.allow_protected, "remesh 必须保留水域、桥梁和地点保护");
    let (protected, locked) = remesh_masks(base, w, brush, q.clearance);
    let report = mesh::rebuild(w, s, &protected, &locked)?;
    let mut previous = w.clone();
    previous.places.clone_from(&base.places);
    previous.index_bridges();
    let mut next = Brush::new(&previous, w, q);
    next.skipped = std::mem::take(&mut brush.skipped);
    *brush = next;
    Ok(report)
}
pub fn execute(base: &World, w: &mut World, q: &Request) -> Result<(Skipped, Vec<mesh::Report>)> {
    ensure!(
        q.clearance.is_finite() && q.clearance >= 0.,
        "地点保护距离不能为负数"
    );
    move_sites(w, &q.ops)?;
    let mut brush = Brush::new(base, w, q);
    let mut meshes = vec![];
    for (i, op) in q.ops.iter().enumerate() {
        if matches!(op, Op::Move { .. }) {
            continue;
        }
        if let Op::Remesh(spec) = op {
            let report = remesh(base, w, q, spec, &mut brush)
                .with_context(|| format!("操作 #{} · {}", i + 1, op.label(base)))?;
            meshes.push(report);
            continue;
        }
        let prior = brush.edits;
        run(&mut brush, w, op).with_context(|| format!("操作 #{} · {}", i + 1, op.label(base)))?;
        if prior == brush.edits {
            brush.skipped.unchanged_ops.push(i + 1)
        }
    }
    ensure!(
        w.points
            .iter()
            .all(|p| p[2].is_finite() && p[2].abs() <= 1e7),
        "顶点高度超出地图范围"
    );
    w.index_bridges();
    Ok((brush.skipped, meshes))
}
fn run(b: &mut Brush, w: &mut World, op: &Op) -> Result<()> {
    match *op {
        Op::Paint {
            at,
            radius,
            from,
            to,
        } => {
            geo::circle(w, at, radius)?;
            valid(from)?;
            valid(to)?;
            for i in 0..w.faces.len() {
                if w.faces[i].terrain == from && dist(at, w.grid.centers[i]) <= radius {
                    b.paint(w, i, to)
                }
            }
        }
        Op::Face { id, to } => {
            valid(to)?;
            ensure!(id < w.faces.len(), "面编号越界");
            b.paint(w, id, to)
        }
        Op::Height { id, z } => {
            ensure!(id < w.points.len(), "顶点编号越界");
            b.height(w, id, z)
        }
        Op::Raise { at, radius, .. }
        | Op::Smooth { at, radius, .. }
        | Op::Flatten { at, radius, .. } => radial(b, w, op, at, radius)?,
        Op::Ridge { .. } | Op::River { .. } => corridor(b, w, op)?,
        Op::Forest { .. } => forest(b, w, op)?,
        Op::Move { .. } | Op::Remesh(_) => unreachable!(),
    }
    Ok(())
}
fn radial(b: &mut Brush, w: &mut World, op: &Op, at: XY, radius: f64) -> Result<()> {
    geo::circle(w, at, radius)?;
    let mut mean = vec![(0., 0usize); w.points.len()];
    if let Op::Smooth { strength, .. } = op {
        ensure!(
            (0.0..=1.).contains(&strength.unwrap_or(0.65)),
            "平滑强度范围 0–1"
        );
        for f in &w.faces {
            for i in f.ids {
                for j in f.ids {
                    if i != j {
                        mean[i].0 += w.points[j][2];
                        mean[i].1 += 1
                    }
                }
            }
        }
    }
    for (i, (sum, count)) in mean.into_iter().enumerate() {
        let p = w.points[i];
        let d = dist(at, xy(p));
        if d >= radius {
            continue;
        }
        let z = p[2];
        let value = match op {
            Op::Raise { delta, .. } => z + delta * (1. - d / radius),
            Op::Flatten { z: target, .. } => {
                z + (target - z) * geo::weight((d - radius * 0.7).max(0.), radius * 0.3)
            }
            Op::Smooth { strength, .. } if count > 0 => {
                z + (sum / count as f64 - z) * strength.unwrap_or(0.65) * geo::weight(d, radius)
            }
            _ => continue,
        };
        b.height(w, i, value);
    }
    Ok(())
}
fn corridor(b: &mut Brush, w: &mut World, op: &Op) -> Result<()> {
    let (line, width, delta, gaps, to) = match op {
        Op::Ridge {
            path,
            width,
            height,
            gaps,
            ..
        } => {
            ensure!(*height > 0., "山脉高度必须为正数");
            (path, *width, *height, gaps, 1)
        }
        Op::River {
            path,
            width,
            depth,
            gaps,
        } => {
            ensure!(*depth >= 0., "河床深度不能为负数");
            (path, *width, -depth, gaps, 8)
        }
        _ => unreachable!(),
    };
    geo::valid_line(w, line, width, gaps)?;
    let radius = width / 2.;
    let gap = |p| gaps.iter().any(|g| dist(g.at, p) <= g.radius);
    for i in 0..w.points.len() {
        let p = xy(w.points[i]);
        if gap(p) {
            continue;
        }
        let d = geo::distance(p, line);
        if d < radius {
            b.height(w, i, w.points[i][2] + delta * geo::weight(d, radius))
        }
    }
    for i in 0..w.faces.len() {
        let p = w.grid.centers[i];
        if gap(p) {
            continue;
        }
        if geo::distance(p, line) <= radius || geo::crossed(w, i, line) {
            let mut value = to;
            if let Op::Ridge {
                snow_above: Some(z),
                ..
            } = op
            {
                let height = w.faces[i].ids.iter().map(|&j| w.points[j][2]).sum::<f64>() / 3.;
                if height >= *z {
                    value = 4
                }
            }
            b.paint(w, i, value);
        }
    }
    Ok(())
}
fn forest(b: &mut Brush, w: &mut World, op: &Op) -> Result<()> {
    let Op::Forest {
        at,
        radius,
        polygon,
        min_height,
        max_height,
        max_slope,
        density,
        seed,
    } = op
    else {
        unreachable!()
    };
    let low = min_height.unwrap_or(f64::NEG_INFINITY);
    let high = max_height.unwrap_or(f64::INFINITY);
    let grade = max_slope.unwrap_or(35.);
    let density = density.unwrap_or(1.);
    ensure!(
        low <= high && (0.0..=90.).contains(&grade) && (0.0..=1.).contains(&density),
        "造林高度、坡度或密度不正确"
    );
    match (at, radius, polygon) {
        (Some(c), Some(r), None) => geo::circle(w, *c, *r)?,
        (None, None, Some(pts)) => {
            ensure!(
                (3..=128).contains(&pts.len()) && pts.iter().all(|&p| w.locate(p).is_some()),
                "多边形需要 3–128 个地图内的点"
            )
        }
        _ => anyhow::bail!("造林请选择 at 和 radius 或 polygon"),
    }
    for i in 0..w.faces.len() {
        let c = w.grid.centers[i];
        let inside = match polygon {
            Some(pts) => geo::inside(c, pts),
            None => dist(c, at.unwrap()) <= radius.unwrap(),
        };
        if !inside || geo::sample(i, *seed) >= density {
            continue;
        }
        let f = &w.faces[i];
        let z = f.ids.iter().map(|&j| w.points[j][2]).sum::<f64>() / 3.;
        if z < low || z > high || slope(w, i) > grade {
            continue;
        }
        let to = match f.terrain {
            2 => 10,
            3 => 11,
            4 => 12,
            5 => 13,
            _ => continue,
        };
        b.paint(w, i, to)
    }
    Ok(())
}
