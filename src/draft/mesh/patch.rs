//! [INPUT]: 简单多边形、原图的共享边和保护信息
//! [OUTPUT]: 实际选区、边界、地形分界、不可移动的顶点与 Agent 测量数据
//! [POS]: remesh 的作用域，保留孔洞，禁止截断原始三角面
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Patch {
    pub faces: BTreeSet<usize>,
    pub vertices: BTreeSet<usize>,
    pub fixed: BTreeSet<usize>,
    pub boundary: BTreeSet<Edge>,
    pub seams: BTreeSet<Edge>,
    pub protected: usize,
    pub sign: f64,
}

fn segments(poly: &[XY]) -> impl Iterator<Item = (XY, XY)> + '_ {
    poly.iter()
        .copied()
        .zip(poly.iter().copied().cycle().skip(1))
}
fn check_region(w: &World, poly: &[XY]) -> Result<()> {
    ensure!(
        (3..=128).contains(&poly.len()) && poly.iter().all(|&p| w.locate(p).is_some()),
        "polygon 须含 3–128 个地图内坐标，首尾无需重复"
    );
    for (i, (a, b)) in segments(poly).enumerate() {
        ensure!(dist(a, b) > 1e-7, "多边形相邻点重合，闭合时不用重复首点");
        for (j, (c, d)) in segments(poly).enumerate().skip(i + 2) {
            ensure!(
                i == 0 && j + 1 == poly.len() || !geo::intersect(a, b, c, d),
                "多边形的边 #{} 与 #{} 相交",
                i + 1,
                j + 1
            );
        }
    }
    Ok(())
}
fn inside(p: XY, poly: &[XY]) -> bool {
    geo::inside(p, poly) || segments(poly).any(|(a, b)| geo::point_distance(p, a, b) < 1e-9)
}

// ---- 凹多边形的凹口可能完全藏在一个三角面内 ----
fn contained(tri: [XY; 3], poly: &[XY]) -> bool {
    let [a, b, c] = tri;
    for (p, q) in segments(poly) {
        let s = [cross(a, b, p), cross(b, c, p), cross(c, a, p)];
        if s.iter().all(|&n| n > 1e-10) || s.iter().all(|&n| n < -1e-10) {
            return false;
        }
        if segments(&tri).any(|(i, j)| {
            cross(p, q, i) * cross(p, q, j) < 0. && cross(i, j, p) * cross(i, j, q) < 0.
        }) {
            return false;
        }
    }
    segments(&tri).all(|(p, q)| inside([(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5], poly))
}

fn selected(w: &World, poly: &[XY], protected: &[bool]) -> Result<(BTreeSet<usize>, usize)> {
    check_region(w, poly)?;
    let inside: Vec<_> = w.points.iter().map(|&p| inside(xy(p), poly)).collect();
    let mut out = BTreeSet::new();
    let mut guards = 0;
    for (i, f) in w.faces.iter().enumerate() {
        if !f.ids.iter().all(|&j| inside[j]) || !contained(f.ids.map(|j| xy(w.points[j])), poly) {
            continue;
        }
        if protected[i] || f.flags != 0 || !known_land(w, f.terrain) {
            guards += 1;
            continue;
        }
        out.insert(i);
        ensure!(out.len() <= LIMIT, "单次选区超过 {LIMIT} 个面，请缩小范围");
    }
    ensure!(
        !out.is_empty(),
        "选区没有完整且可重布的陆地三角面，{guards} 个受保护，请扩大范围或避开保护区"
    );
    Ok((out, guards))
}

impl Patch {
    pub fn select(
        w: &World,
        poly: &[XY],
        keep_seams: bool,
        protected: &[bool],
        locked: &[bool],
    ) -> Result<Self> {
        let (faces, protected) = selected(w, poly, protected)?;
        let vertices: BTreeSet<_> = faces.iter().flat_map(|&i| w.faces[i].ids).collect();
        ensure!(
            vertices.len() <= LIMIT,
            "选区内有超过 {LIMIT} 个顶点，请分区重建"
        );
        let mut fixed: BTreeSet<_> = vertices.iter().copied().filter(|&i| locked[i]).collect();
        let mut sides = BTreeMap::<Edge, Vec<usize>>::new();
        let mut sign = 0.;
        for (id, f) in w.faces.iter().enumerate() {
            if !faces.contains(&id) {
                fixed.extend(f.ids.into_iter().filter(|i| vertices.contains(i)));
                continue;
            }
            let [a, b, c] = f.ids.map(|j| xy(w.points[j]));
            let area = cross(a, b, c);
            ensure!(
                area.abs() > 1e-12 && (sign == 0. || sign * area > 0.),
                "面 #{id} 退化或方向不一致"
            );
            sign = area.signum();
            for side in edges(f.ids) {
                sides.entry(side).or_default().push(id);
            }
        }
        let mut boundary = BTreeSet::new();
        let mut seams = BTreeSet::new();
        for (e, ids) in sides {
            match ids.as_slice() {
                [_] => {
                    boundary.insert(e);
                    fixed.extend(e);
                }
                [i, j] if keep_seams && w.faces[*i].terrain != w.faces[*j].terrain => {
                    seams.insert(e);
                }
                [_, _] => {}
                _ => anyhow::bail!("边 {e:?} 在选区内连接超过两个面"),
            }
        }
        ensure!(!boundary.is_empty(), "找不到选区外边界");
        Ok(Self {
            faces,
            vertices,
            fixed,
            boundary,
            seams,
            protected,
            sign,
        })
    }
    pub fn survey(&self, w: &World, poly: &[XY], show_edges: bool) -> serde_json::Value {
        use serde_json::json;
        let mut heights: Vec<_> = self.vertices.iter().map(|&i| w.points[i][2]).collect();
        let sides: BTreeSet<_> = self
            .faces
            .iter()
            .flat_map(|&i| edges(w.faces[i].ids))
            .collect();
        let mut lengths: Vec<_> = sides
            .iter()
            .map(|&[a, b]| dist(xy(w.points[a]), xy(w.points[b])))
            .collect();
        let mut kinds = BTreeMap::new();
        let mut area = 0.;
        for &i in &self.faces {
            *kinds.entry(w.faces[i].terrain).or_insert(0usize) += 1;
            area += w.grid.areas[i];
        }
        let quantiles = |numbers: &mut [f64]| {
            numbers.sort_unstable_by(f64::total_cmp);
            [0, 25, 50, 75, 100].map(|q| numbers[(numbers.len() - 1) * q / 100])
        };
        let lengths = quantiles(&mut lengths);
        let heights = quantiles(&mut heights);
        let bounds = super::super::bounds(self.vertices.iter().map(|&i| xy(w.points[i])));
        let sites: Vec<_> = w
            .places
            .iter()
            .filter(|p| inside(p.at, poly))
            .map(|p| json!({"id":p.id,"name":p.name,"at":p.at}))
            .collect();
        let mut data = json!({"faces":self.faces.len(),"vertices":self.vertices.len(),"terrain_faces":kinds,
            "bounds":bounds,"area":area,"sites":sites,"fixed_vertices":self.fixed.len(),
            "protected_faces":self.protected,"boundary_edges":self.boundary.len(),"terrain_seams":self.seams.len(),
            "percentiles":[0,25,50,75,100],"edge_lengths":lengths,"heights":heights,
            "suggested_spacing":(lengths[2]*0.5).max((area/(LIMIT as f64*0.65)).sqrt()).max(0.0001)});
        if show_edges {
            let ids: BTreeSet<_> = self
                .boundary
                .iter()
                .chain(&self.seams)
                .flatten()
                .copied()
                .collect();
            data["edge_vertices"] = json!(
                ids.into_iter()
                    .map(|i| (i, w.points[i]))
                    .collect::<BTreeMap<_, _>>()
            );
            data["boundary"] = json!(self.boundary);
            data["seams"] = json!(self.seams);
        }
        data
    }

    pub fn contains(&self, w: &World, p: XY) -> bool {
        w.locate(p).is_some_and(|i| self.faces.contains(&i))
    }
    pub fn distance(&self, w: &World, p: XY) -> f64 {
        self.boundary
            .iter()
            .map(|&[i, j]| geo::point_distance(p, xy(w.points[i]), xy(w.points[j])))
            .fold(f64::INFINITY, f64::min)
    }
}
