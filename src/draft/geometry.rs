//! [INPUT]: 世界坐标、笔刷半径、线段和三角形
//! [OUTPUT]: 点线距离、线段交点、三角面命中、多边形掩模和光滑权重
//! [POS]: 操作几何层，仅计算覆盖范围，不改动世界
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use crate::world::{
    World, XY, dist,
    grid::{contains, cross},
    xy,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Circle {
    pub at: XY,
    pub radius: f64,
}
pub fn circle(w: &World, at: XY, r: f64) -> Result<()> {
    ensure!(
        r.is_finite() && r > 0. && w.locate(at).is_some(),
        "笔刷中心必须在地图内，半径必须大于零"
    );
    Ok(())
}
pub fn valid_line(w: &World, line: &[XY], width: f64, gaps: &[Circle]) -> Result<()> {
    ensure!(
        (2..=128).contains(&line.len()) && width > 0. && width.is_finite(),
        "折线需要 2–128 个点和正宽度"
    );
    ensure!(
        line.iter().all(|&p| w.locate(p).is_some()),
        "折线控制点在网格外"
    );
    ensure!(
        line.windows(2).all(|s| dist(s[0], s[1]) > 1e-8),
        "相邻控制点不能重合"
    );
    ensure!(gaps.len() <= 64, "保留区域最多 64 个");
    for c in gaps {
        circle(w, c.at, c.radius)?
    }
    Ok(())
}
pub(super) fn point_distance(p: XY, a: XY, b: XY) -> f64 {
    let [x, y] = [b[0] - a[0], b[1] - a[1]];
    let t = (((p[0] - a[0]) * x + (p[1] - a[1]) * y) / (x * x + y * y)).clamp(0., 1.);
    dist(p, [a[0] + x * t, a[1] + y * t])
}
pub fn distance(p: XY, line: &[XY]) -> f64 {
    line.windows(2)
        .map(|s| point_distance(p, s[0], s[1]))
        .fold(f64::INFINITY, f64::min)
}
pub(super) fn intersect(a: XY, b: XY, c: XY, d: XY) -> bool {
    if (0..2).any(|i| a[i].min(b[i]) > c[i].max(d[i]) || c[i].min(d[i]) > a[i].max(b[i])) {
        return false;
    }
    cross(a, b, c) * cross(a, b, d) <= 0. && cross(c, d, a) * cross(c, d, b) <= 0.
}
pub fn crossed(w: &World, i: usize, line: &[XY]) -> bool {
    let [a, b, c] = w.faces[i].ids.map(|j| xy(w.points[j]));
    line.windows(2).any(|s| {
        contains([a, b, c], s[0])
            || [(a, b), (b, c), (c, a)]
                .iter()
                .any(|&(p, q)| intersect(s[0], s[1], p, q))
    })
}
pub fn inside(p: XY, polygon: &[XY]) -> bool {
    let [x, y] = p;
    let mut inside = false;
    for i in 0..polygon.len() {
        let [a, b] = polygon[i];
        let [c, d] = polygon[(i + 1) % polygon.len()];
        if (b > y) != (d > y) && x < (c - a) * (y - b) / (d - b) + a {
            inside = !inside
        }
    }
    inside
}
pub fn weight(d: f64, r: f64) -> f64 {
    let t = (1. - d / r).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn sample(i: usize, seed: u32) -> f64 {
    let mut n = (i as u32)
        .wrapping_add(seed.wrapping_mul(31))
        .wrapping_add(1);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846ca68b);
    (n ^ (n >> 16)) as f64 / (u32::MAX as f64 + 1.)
}
