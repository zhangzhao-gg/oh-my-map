//! [INPUT]: 原图的接缝、远近点距、锚点、三维控制折线与河道断面
//! [OUTPUT]: 按稳定次序布置的局部顶点、硬高度、地表交点和待约束的边
//! [POS]: 先布特征点，再填充坡面，可重新利用原有内部编号
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Layout {
    pub points: Vec<Point>,
    pub nodes: BTreeSet<usize>,
    pub pins: BTreeMap<usize, f64>,
    pub guides: Vec<Edge>,
    pub splits: BTreeMap<Edge, BTreeSet<usize>>,
}

impl Layout {
    pub fn pin(&mut self, id: usize, z: f64) -> Result<()> {
        let first = *self.pins.entry(id).or_insert(z);
        ensure!(
            (first - z).abs() < 1e-7,
            "坐标 {:?} 的高度与边界或另一条特征线冲突",
            xy(self.points[id])
        );
        Ok(())
    }
}

struct Sampler<'a> {
    w: &'a World,
    patch: &'a Patch,
    step: f64,
    layout: Layout,
    free: Vec<usize>,
    cells: BTreeMap<[i64; 2], Vec<usize>>,
}
impl<'a> Sampler<'a> {
    fn new(w: &'a World, patch: &'a Patch, s: &Spec) -> Self {
        let mut nodes = if s.resample {
            patch.fixed.clone()
        } else {
            patch.vertices.clone()
        };
        nodes.extend(patch.seams.iter().flatten().copied());
        let free = patch
            .vertices
            .iter()
            .rev()
            .filter(|i| !nodes.contains(i))
            .copied()
            .collect();
        let pins = patch.fixed.iter().map(|&i| (i, w.points[i][2])).collect();
        let layout = Layout {
            points: w.points.clone(),
            nodes,
            pins,
            guides: vec![],
            splits: BTreeMap::new(),
        };
        let mut sampler = Self {
            w,
            patch,
            step: s.spacing,
            layout,
            free,
            cells: BTreeMap::new(),
        };
        for &i in &sampler.layout.nodes {
            let cell = sampler.cell(xy(w.points[i]));
            sampler.cells.entry(cell).or_default().push(i);
        }
        sampler
    }
    fn cell(&self, p: XY) -> [i64; 2] {
        p.map(|v| (v / self.step).floor() as i64)
    }
    fn close(&self, p: XY, threshold: f64) -> Option<usize> {
        let [x, y] = self.cell(p);
        let range = (threshold / self.step).ceil() as i64;
        for r in y - range..=y + range {
            for c in x - range..=x + range {
                let Some(group) = self.cells.get(&[c, r]) else {
                    continue;
                };
                if let Some(&id) = group
                    .iter()
                    .find(|&&i| dist(p, xy(self.layout.points[i])) < threshold)
                {
                    return Some(id);
                }
            }
        }
        None
    }
    fn insert(&mut self, [x, y]: XY) -> Result<usize> {
        let points = &mut self.layout.points;
        let id = self.free.pop().unwrap_or(points.len());
        ensure!(
            self.layout.nodes.len() < LIMIT && id < 2_000_000,
            "布点超过上限，请提高 spacing 或缩小区域"
        );
        let z = self
            .w
            .height([x, y])
            .ok_or_else(|| anyhow::anyhow!("新顶点在地图外"))?;
        if id == points.len() {
            points.push([x, y, z])
        } else {
            points[id] = [x, y, z]
        }
        self.layout.nodes.insert(id);
        let cell = self.cell([x, y]);
        self.cells.entry(cell).or_default().push(id);
        Ok(id)
    }
    fn control(&mut self, pt: Point) -> Result<usize> {
        let p = xy(pt);
        let id = match self.close(p, 1e-8) {
            Some(i) => i,
            None => {
                ensure!(
                    self.patch.contains(self.w, p) && self.patch.distance(self.w, p) > 1e-7,
                    "控制点 {p:?} 在实际网格边界上或越界，检查完整三角面与保护区"
                );
                self.insert(p)?
            }
        };
        self.layout.pin(id, pt[2])?;
        Ok(id)
    }
    fn anchor(&mut self, pt: Point) -> Result<()> {
        let id = self.control(pt)?;
        for &side in &self.patch.seams {
            let [a, b] = side.map(|i| xy(self.w.points[i]));
            if !side.contains(&id) && geo::point_distance(xy(pt), a, b) < 1e-9 {
                self.layout.splits.entry(side).or_default().insert(id);
            }
        }
        Ok(())
    }
    // ---- 先在地表分界与特征线的交点布置公共顶点，再分段加密 ----
    fn intersections(&self, a: XY, b: XY) -> Vec<(f64, Edge)> {
        let mut cuts = vec![];
        for &side in &self.patch.seams {
            let [u, v] = side.map(|i| xy(self.w.points[i]));
            let (x, y) = (cross(u, v, a), cross(u, v, b));
            if geo::point_distance(a, u, v) < 1e-9 {
                cuts.push((0., side))
            }
            if geo::point_distance(b, u, v) < 1e-9 {
                cuts.push((1., side))
            }
            if x * y < 0. && cross(a, b, u) * cross(a, b, v) <= 0. {
                cuts.push((x / (x - y), side));
            }
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        cuts
    }
    fn guide(&mut self, line: &Line) -> Result<()> {
        let mut last = self.control(line.path[0])?;
        for seg in line.path.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let mut prev = a;
            for (t, side) in self.intersections(xy(a), xy(b)) {
                let point = [0, 1, 2].map(|i| a[i] + t * (b[i] - a[i]));
                if dist(xy(prev), xy(point)) > 1e-8 {
                    last = self.segment(line.kind, prev, point, last)?;
                    prev = point;
                }
                if !side.contains(&last) {
                    self.layout.splits.entry(side).or_default().insert(last);
                }
            }
            if dist(xy(prev), xy(b)) > 1e-8 {
                last = self.segment(line.kind, prev, b, last)?;
            }
        }
        Ok(())
    }
    fn segment(&mut self, kind: Kind, a: Point, b: Point, mut last: usize) -> Result<usize> {
        let n = match kind {
            Kind::Edge => 1,
            _ => (dist(xy(a), xy(b)) / (self.step * 0.85)).ceil() as usize,
        };
        ensure!(
            n <= LIMIT - self.layout.guides.len(),
            "特征线过密，请提高 spacing"
        );
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let pt = if i == n {
                b
            } else {
                [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * t)
            };
            let id = self.control(pt)?;
            ensure!(last != id, "相邻特征点过近");
            self.layout.guides.push([last, id]);
            last = id;
        }
        Ok(last)
    }
    // ---- 离开脊谷和锚点一个点距后，逐步放宽间距，避免密度骤变 ----
    fn spacing(&self, p: XY, s: &Spec) -> f64 {
        let Some(outer) = s.outer_spacing else {
            return self.step;
        };
        let anchors = s.anchors.iter().map(|&a| dist(p, xy(a)));
        let lines = s
            .lines
            .iter()
            .flat_map(|l| l.path.windows(2))
            .map(|v| geo::point_distance(p, xy(v[0]), xy(v[1])));
        let d = anchors.chain(lines).fold(f64::INFINITY, f64::min);
        (self.step + (d - self.step).max(0.) * 0.32).min(outer)
    }
    fn room(&self, p: XY, s: &Spec) -> bool {
        if !self.patch.contains(self.w, p) {
            return false;
        }
        let spacing = self.spacing(p, s);
        if self.close(p, spacing * 0.65).is_some() {
            return false;
        }
        let margin = spacing * 0.34;
        let near = |a, b| geo::point_distance(p, a, b) < margin.max(dist(a, b) * 0.18);
        !self
            .patch
            .boundary
            .iter()
            .chain(&self.patch.seams)
            .any(|&[a, b]| near(xy(self.w.points[a]), xy(self.w.points[b])))
            // ---- 山脊和谷线已经按 0.85 倍点距拆分，近邻检查足以避开它们 ----
            && !s.lines
                .iter()
                .filter(|l| l.kind == Kind::Edge)
                .any(|l| l.path.windows(2).any(|s| near(xy(s[0]), xy(s[1]))))
    }
    fn scatter(&mut self, s: &Spec) -> Result<()> {
        let bounds =
            super::super::bounds(self.patch.vertices.iter().map(|&i| xy(self.w.points[i])));
        let [[left, bottom], [right, top]] = bounds;
        let step = self.step;
        let dy = step * 0.8660254037844386;
        let cols = ((right - left) / step).ceil() as usize;
        let rows = ((top - bottom) / dy).ceil() as usize;
        ensure!(
            cols.saturating_mul(rows) <= LIMIT * 6,
            "选区相对 spacing 过大，请增大点距或分区"
        );
        for j in 0..rows {
            for i in 0..cols {
                let noise = |seed| 0.28 * (geo::sample(j * cols + i, seed) - 0.5);
                let x = left + step * (i as f64 + 0.25 + 0.5 * (j % 2) as f64 + noise(53));
                let y = bottom + dy * (j as f64 + 0.5 + noise(79));
                if self.room([x, y], s) {
                    self.insert([x, y])?;
                }
            }
        }
        ensure!(
            self.free.is_empty(),
            "点距过大，有 {} 个原顶点无法复用。请减小 spacing 或关闭 resample",
            self.free.len()
        );
        Ok(())
    }
}

pub(super) fn distribute(w: &World, s: &Spec, p: &Patch, channels: &[Channel]) -> Result<Layout> {
    let mut sampler = Sampler::new(w, p, s);
    for &anchor in &s.anchors {
        sampler.anchor(anchor)?;
    }
    for line in &s.lines {
        sampler.guide(line)?
    }
    // ---- 河心、两岸与断面分别布线，断面经过同一个河心控制点 ----
    for channel in channels {
        let mut guide = |path| {
            sampler.guide(&Line {
                kind: Kind::River,
                path,
                width: None,
            })
        };
        for bank in [0, 2] {
            guide(channel.sections.iter().map(|s| s[bank]).collect())?;
        }
        for section in &channel.sections {
            guide(section.to_vec())?;
        }
    }
    sampler.scatter(s)?;
    Ok(sampler.layout)
}
