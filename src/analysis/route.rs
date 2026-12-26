//! [INPUT]: 地图和地点 ID、名称或 x,y 坐标
//! [OUTPUT]: 共享边路线、途经航线和桥梁、不可达原因
//! [POS]: 命令行、草稿约束和桌面复用的静态通行估算
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use crate::world::{Role, World, XY, dist, grid::cross, xy};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BinaryHeap};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub land_only: bool,
}
#[derive(Clone, Serialize)]
pub struct Route {
    #[serde(flatten)]
    pub query: Query,
    pub start: XY,
    pub end: XY,
    pub reachable: bool,
    pub reason: Option<&'static str>,
    pub length: f64,
    pub faces: Vec<usize>,
    pub points: Vec<XY>,
    pub sea_faces: usize,
    pub sea_distance: f64,
    pub bridges: Vec<String>,
}
impl Query {
    pub fn compute(&self, w: &World) -> Result<Route> {
        let start = w.point(&self.from)?;
        let end = w.point(&self.to)?;
        let mut route = Route {
            query: self.clone(),
            start,
            end,
            reachable: false,
            reason: None,
            length: 0.,
            faces: vec![],
            points: vec![],
            sea_faces: 0,
            sea_distance: 0.,
            bridges: vec![],
        };
        let (Some(a), Some(b)) = (w.locate(start), w.locate(end)) else {
            route.reason = Some("端点在网格外");
            return Ok(route);
        };
        if !w.passable(a, self.land_only) || !w.passable(b, self.land_only) {
            route.reason = Some("起点或终点在当前通行规则下不可达");
            return Ok(route);
        }
        route.faces = path(w, a, b, self.land_only);
        if route.faces.is_empty() {
            route.reason = Some(if self.land_only {
                "没有连通的陆路"
            } else {
                "没有连通的路线"
            });
            return Ok(route);
        }
        route.reachable = true;
        route.points = crossings(w, &route.faces, start, end)?;
        for (&face, segment) in route.faces.iter().zip(route.points.windows(2)) {
            let length = dist(segment[0], segment[1]);
            route.length += length;
            if w.role(face) == Role::Sea {
                route.sea_faces += 1;
                route.sea_distance += length;
            }
            if let Some(i) = w.bridge[face] {
                let id = &w.places[i].id;
                if !route.bridges.contains(id) {
                    route.bridges.push(id.clone())
                }
            }
        }
        Ok(route)
    }
}
// ---- 以三角面为节点，边权为中心距。只在同一条共享边的两侧切换。 ----
fn path(w: &World, start: usize, end: usize, land_only: bool) -> Vec<usize> {
    let n = w.faces.len();
    let mut cost = vec![f64::INFINITY; n];
    let mut previous = vec![usize::MAX; n];
    cost[start] = 0.;
    // 距离非负且有限，位序与数值序一致。
    let mut queue = BinaryHeap::from([Reverse((0u64, start))]);
    while let Some(Reverse((bits, i))) = queue.pop() {
        if f64::from_bits(bits) > cost[i] {
            continue;
        }
        if i == end {
            return backtrack(start, end, &previous);
        }
        for &j in &w.grid.neighbors[i] {
            if !w.passable(j, land_only) {
                continue;
            }
            let next = cost[i] + w.grid.length(i, j);
            if next >= cost[j] {
                continue;
            }
            cost[j] = next;
            previous[j] = i;
            queue.push(Reverse((next.to_bits(), j)));
        }
    }
    vec![]
}
fn backtrack(start: usize, mut i: usize, prev: &[usize]) -> Vec<usize> {
    let mut result = vec![i];
    while i != start {
        i = prev[i];
        result.push(i)
    }
    result.reverse();
    result
}
// ---- 交点只在原共享边的内部移动，逐段保持在已验证的三角面中 ----
fn crossings(w: &World, faces: &[usize], start: XY, end: XY) -> Result<Vec<XY>> {
    let edges = faces
        .windows(2)
        .map(|pair| portal(w, pair[0], pair[1]))
        .collect::<Result<Vec<_>>>()?;
    let mut points = vec![start];
    points.extend(
        edges
            .iter()
            .map(|[a, b]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]),
    );
    points.push(end);
    for _ in 0..4 {
        for i in (0..edges.len()).chain((0..edges.len()).rev()) {
            let [a, b] = edges[i];
            let (p, q) = (points[i], points[i + 2]);
            let v = cross(p, q, a);
            let d = v - cross(p, q, b);
            if d.abs() < 1e-12 {
                continue;
            }
            let t = (v / d).clamp(0.08, 0.92);
            let next = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            if dist(p, next) + dist(next, q) < dist(p, points[i + 1]) + dist(points[i + 1], q) {
                points[i + 1] = next
            }
        }
    }
    Ok(points)
}
fn portal(w: &World, i: usize, j: usize) -> Result<[XY; 2]> {
    let mut ids = w.faces[i]
        .ids
        .into_iter()
        .filter(|v| w.faces[j].ids.contains(v));
    let a = xy(w.points[ids.next().context("缺少共享边")?]);
    let b = xy(w.points[ids.next().context("缺少共享边")?]);
    ensure!(ids.next().is_none(), "重复三角面");
    Ok([a, b])
}
