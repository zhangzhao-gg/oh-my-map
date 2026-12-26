//! [INPUT]: 有固定 XY 的顶点和三角面
//! [OUTPUT]: 点选、同时返回面号与插值高度的取样、坡度、共享边邻接和无效面统计
//! [POS]: world 的只读平面索引，仅在顶点 XY 和三角面连接不变时共享
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{Face, Point, World, XY, dist, xy};
use std::collections::HashMap;

pub fn cross([a, b]: XY, [c, d]: XY, [x, y]: XY) -> f64 {
    (c - a) * (y - b) - (d - b) * (x - a)
}
pub fn contains([a, b, c]: [XY; 3], p: XY) -> bool {
    let signs = [cross(a, b, p), cross(b, c, p), cross(c, a, p)];
    cross(a, b, c).abs() > 1e-12
        && (signs.iter().all(|v| *v >= -1e-10) || signs.iter().all(|v| *v <= 1e-10))
}

pub fn slope(w: &World, id: usize) -> f64 {
    let [a, b, c] = w.faces[id].ids.map(|j| w.points[j]);
    let u = [0, 1, 2].map(|i| b[i] - a[i]);
    let v = [0, 1, 2].map(|i| c[i] - a[i]);
    let x = u[1] * v[2] - v[1] * u[2];
    let y = u[2] * v[0] - u[0] * v[2];
    x.hypot(y).atan2(w.grid.areas[id] * 2.).to_degrees()
}
// ---- 高度随草稿变化，按命中面的重心坐标取当前值 ----
impl World {
    pub fn height(&self, p: XY) -> Option<f64> {
        self.surface(p).map(|(_, z)| z)
    }
    pub(crate) fn surface(&self, p: XY) -> Option<(usize, f64)> {
        let face = self.locate(p)?;
        let [a, b, c] = self.faces[face].ids.map(|v| self.points[v]);
        let [x, y, z] = [a, b, c].map(xy);
        let den = cross(x, y, z);
        let h = (a[2] * cross(y, z, p) + b[2] * cross(z, x, p) + c[2] * cross(x, y, p)) / den;
        Some((face, h))
    }
}
pub struct Grid {
    pub centers: Vec<XY>,
    pub neighbors: Vec<Vec<usize>>,
    pub areas: Vec<f64>,
    pub degenerate: Vec<usize>,
    pub non_manifold: usize,
    pub boundary: usize,
    cells: Vec<Vec<usize>>,
    wide: Vec<usize>,
    bounds: [XY; 2],
    side: usize,
}
impl Grid {
    pub fn new(v: &[Point], faces: &[Face], bounds: [XY; 2]) -> Self {
        let n = faces.len();
        let side = ((n as f64 / 6.).sqrt().ceil() as usize).clamp(1, 512);
        let mut grid = Self {
            centers: Vec::with_capacity(n),
            neighbors: vec![vec![]; n],
            areas: Vec::with_capacity(n),
            degenerate: vec![],
            boundary: 0,
            non_manifold: 0,
            cells: vec![vec![]; side * side],
            wide: vec![],
            bounds,
            side,
        };
        let mut edges = HashMap::with_capacity(n * 2);
        for (i, f) in faces.iter().enumerate() {
            let pts = f.ids.map(|j| xy(v[j]));
            let [a, b, c] = pts;
            let area = cross(a, b, c).abs() * 0.5;
            grid.areas.push(area);
            grid.centers.push([0, 1].map(|j| (a[j] + b[j] + c[j]) / 3.));
            if area <= 5e-13 {
                grid.degenerate.push(i);
                continue;
            }
            grid.index(i, pts);
            let [a, b, c] = f.ids;
            for (x, y) in [(a, b), (b, c), (c, a)] {
                let entry = edges.entry((x.min(y), x.max(y))).or_insert((i, None, 0));
                if entry.2 == 1 {
                    entry.1 = Some(i)
                }
                entry.2 += 1;
            }
        }
        for (left, right, count) in edges.into_values() {
            match (count, right) {
                (2, Some(r)) => {
                    grid.neighbors[left].push(r);
                    grid.neighbors[r].push(left);
                }
                (1, _) => grid.boundary += 1,
                _ => grid.non_manifold += 1,
            }
        }
        for row in &mut grid.neighbors {
            row.sort_unstable();
            row.dedup()
        }
        grid
    }
    fn cell(&self, p: XY) -> [usize; 2] {
        [0, 1].map(|i| {
            let a = self.bounds[0][i];
            let r = (p[i] - a) / (self.bounds[1][i] - a);
            ((r * self.side as f64) as usize).min(self.side - 1)
        })
    }
    fn index(&mut self, id: usize, pts: [XY; 3]) {
        let [[x, y], [u, v], [a, b]] = pts.map(|p| self.cell(p));
        let (left, right, top, bottom) = (
            x.min(u).min(a),
            x.max(u).max(a),
            y.min(v).min(b),
            y.max(v).max(b),
        );
        if (right - left + 1) * (bottom - top + 1) > 256 {
            self.wide.push(id);
            return;
        }
        for j in top..=bottom {
            for i in left..=right {
                self.cells[j * self.side + i].push(id)
            }
        }
    }
    pub fn locate(&self, p: XY, v: &[Point], faces: &[Face]) -> Option<usize> {
        if !p.iter().all(|q| q.is_finite()) {
            return None;
        }
        let [i, j] = self.cell(p);
        self.cells[j * self.side + i]
            .iter()
            .chain(&self.wide)
            .copied()
            .filter(|&k| contains(faces[k].ids.map(|m| xy(v[m])), p))
            .min()
    }
    pub fn length(&self, i: usize, j: usize) -> f64 {
        dist(self.centers[i], self.centers[j])
    }
}
