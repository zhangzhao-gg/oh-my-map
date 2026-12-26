//! [INPUT]: 按上游到下游排序的三维河心线与各断面的全宽
//! [OUTPUT]: 双岸折线、断面、河面轮廓、理论面积与任意内部点的水面高程
//! [POS]: 草稿的河道几何，不持有地图、不接触文件或改变通行规则
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::geometry as geo;
use crate::world::{Point, XY, dist, grid::cross, xy};
use anyhow::{Result, ensure};

pub(super) struct Channel {
    pub outline: Vec<XY>,
    pub sections: Vec<[Point; 3]>,
    pub area: f64,
    radii: Vec<f64>,
}

fn normal(a: XY, b: XY) -> XY {
    let len = dist(a, b);
    [(a[1] - b[1]) / len, (b[0] - a[0]) / len]
}

// ---- 两相邻线段各自按法线平移半宽，取两侧直线的交点 ----
fn section(path: &[Point], i: usize, r: f64) -> Result<[Point; 3]> {
    let center = path[i];
    let next = |j| normal(xy(path[j]), xy(path[j + 1]));
    let a = next(i.saturating_sub(1));
    let b = next(i.min(path.len() - 2));
    let denominator = 1. + a[0] * b[0] + a[1] * b[1];
    ensure!(denominator > 1e-7, "河心线在第 {} 个控制点折返", i + 1);
    let [dx, dy] = [0, 1].map(|k| r * (a[k] + b[k]) / denominator);
    let [x, y, z] = center;
    Ok([[x + dx, y + dy, z], center, [x - dx, y - dy, z]])
}
fn sides(p: &[XY]) -> impl Iterator<Item = (XY, XY)> + '_ {
    p.iter().copied().zip(p.iter().copied().cycle().skip(1))
}

impl Channel {
    pub fn new(path: &[Point], widths: &[f64]) -> Result<Self> {
        ensure!(
            widths.len() == path.len() && path.len() >= 2,
            "河心线与宽度数量不符"
        );
        ensure!(
            path.windows(2).all(|s| s[1][2] <= s[0][2]),
            "river 按上游到下游填写，水面高度不能上升"
        );
        let radii: Vec<_> = widths.iter().map(|w| w / 2.).collect();
        let sections = (0..path.len())
            .map(|i| section(path, i, radii[i]))
            .collect::<Result<Vec<_>>>()?;
        let outline = sections
            .iter()
            .map(|s| xy(s[0]))
            .chain(sections.iter().rev().map(|s| xy(s[2])))
            .collect();
        let area = path
            .windows(2)
            .zip(radii.windows(2))
            .map(|(p, r)| dist(xy(p[0]), xy(p[1])) * (r[0] + r[1]))
            .sum();
        let river = Self {
            outline,
            sections,
            area,
            radii,
        };
        river.verify()?;
        Ok(river)
    }
    fn verify(&self) -> Result<()> {
        for (i, pair) in self.sections.windows(2).enumerate() {
            let [a, b] = [pair[0], pair[1]];
            let n = normal(xy(a[1]), xy(b[1]));
            for i in [0, 2] {
                let along = (b[i][0] - a[i][0]) * n[1] - (b[i][1] - a[i][1]) * n[0];
                ensure!(along > 1e-7, "弯道内侧河岸折返，请减小河宽或拉开拐点");
            }
            if self.radii[i] != self.radii[i + 1] {
                let corners = [xy(a[0]), xy(a[2]), xy(b[2]), xy(b[0])];
                ensure!(
                    (0..4).all(
                        |j| cross(corners[j], corners[(j + 1) % 4], corners[(j + 2) % 4]) > 1e-12
                    ),
                    "河道宽度变化过快，请在弯道前后增加过渡断面"
                );
            }
        }
        let poly = &self.outline;
        for (i, (a, b)) in sides(poly).enumerate() {
            for (j, (c, d)) in sides(poly).enumerate().skip(i + 2) {
                ensure!(
                    i == 0 && j + 1 == poly.len() || !geo::intersect(a, b, c, d),
                    "河岸自相交，请减小河宽或移动弯道"
                );
            }
        }
        Ok(())
    }
    pub fn intersects(&self, a: XY, b: XY) -> bool {
        sides(&self.outline).any(|(p, q)| geo::intersect(a, b, p, q))
    }
    pub fn overlaps(&self, other: &Self) -> bool {
        self.contains(other.outline[0])
            || other.contains(self.outline[0])
            || sides(&other.outline).any(|(a, b)| self.intersects(a, b))
    }
    pub fn contains(&self, p: XY) -> bool {
        geo::inside(p, &self.outline)
    }

    // ---- 按所在断面插值，弯道内外岸的长度可以不同，水面横向保持同高 ----
    pub fn level(&self, p: XY) -> Option<f64> {
        if !self.contains(p) {
            return None;
        }
        self.sections.windows(2).enumerate().find_map(|(i, pair)| {
            let [a, b] = [pair[0], pair[1]];
            if cross(xy(a[0]), xy(a[2]), p) < -1e-8 || cross(xy(b[0]), xy(b[2]), p) > 1e-8 {
                return None;
            }
            let t = if self.radii[i] == self.radii[i + 1] {
                uniform_distance(a, b, p, self.radii[i])?
            } else {
                taper_distance(a, b, p)?
            };
            Some(a[1][2] + (b[1][2] - a[1][2]) * t)
        })
    }
}

fn uniform_distance(a: [Point; 3], b: [Point; 3], p: XY, radius: f64) -> Option<f64> {
    let d = dist(xy(a[1]), xy(b[1]));
    let u = cross(xy(a[1]), xy(b[1]), p) / d / radius;
    if u.abs() > 1. + 1e-8 {
        return None;
    }
    let bank = if u > 0. { 0 } else { 2 };
    let at = |s: [Point; 3]| [0, 1].map(|i| s[1][i] + u.abs() * (s[bank][i] - s[1][i]));
    Some((dist(at(a), p) / dist(at(a), at(b))).clamp(0., 1.))
}

// ---- 变宽弯道内，从两岸同步推进断面。凸四边形内只有一条这样的断面经过目标点 ----
fn taper_distance(a: [Point; 3], b: [Point; 3], p: XY) -> Option<f64> {
    if cross(xy(a[0]), xy(b[0]), p) > 1e-8 || cross(xy(a[2]), xy(b[2]), p) < -1e-8 {
        return None;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..48 {
        let t = (lo + hi) * 0.5;
        let at = |k: usize| [0, 1].map(|j| a[k][j] + t * (b[k][j] - a[k][j]));
        if cross(at(0), at(2), p) > 0. {
            lo = t;
        } else {
            hi = t;
        }
    }
    Some((lo + hi) * 0.5)
}
