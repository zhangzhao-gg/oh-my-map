//! [INPUT]: 重建前后的局部三角面、河岸和约束边
//! [OUTPUT]: 原编号、面积、朝向、河面连续性和缝合验证，以及可供 Agent 复查的统计
//! [POS]: 替换内存世界之前的最后一道检查
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{sample::Layout, *};
use crate::world::Face;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Debug)]
pub struct Report {
    pub faces_before: usize,
    pub faces_after: usize,
    pub added_vertices: usize,
    pub moved_xy: usize,
    pub boundary_edges: usize,
    pub locked_vertices: usize,
    pub guide_edges: usize,
    pub seam_crossings: usize,
    pub removed_edges: usize,
    pub added_edges: usize,
    pub protected_faces: usize,
    pub area_error: f64,
    pub min_angle_before: f64,
    pub min_angle_after: f64,
    pub below_5_degrees: usize,
    pub min_angle_at: XY,
    pub heights: [f64; 2],
    pub river_channels: usize,
    pub river_faces: usize,
    pub river_area: f64,
}

fn geometry(pts: [XY; 3]) -> (f64, f64) {
    let [a, b, c] = pts;
    let area = cross(a, b, c);
    let angle = |[p, q]: XY, [r, s]: XY, [u, v]: XY| {
        area.abs()
            .atan2((r - p) * (u - p) + (s - q) * (v - q))
            .to_degrees()
    };
    (area, angle(a, b, c).min(angle(b, a, c)).min(angle(c, a, b)))
}
fn boundary(faces: &[Face]) -> Result<BTreeSet<Edge>> {
    let mut sides = BTreeMap::<Edge, (usize, i32)>::new();
    for f in faces {
        let [a, b, c] = f.ids;
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let side = sides.entry(edge(u, v)).or_default();
            side.0 += 1;
            side.1 += if u < v { 1 } else { -1 };
        }
    }
    let mut border = BTreeSet::new();
    for (edge, pair) in sides {
        match pair {
            (1, _) => {
                border.insert(edge);
            }
            (2, 0) => {}
            _ => anyhow::bail!("网格边 {edge:?} 非流形或两侧方向冲突"),
        }
    }
    Ok(border)
}

// ---- 只把共享整条边的水面视为连续，按逐段平均宽度乘长度验证投影面积 ----
fn verify_rivers(faces: &[Face], points: &[Point], channels: &[Channel]) -> Result<(usize, f64)> {
    let mut rivers = vec![vec![]; channels.len()];
    for f in faces.iter().filter(|f| f.terrain == 8) {
        let center = [0, 1].map(|k| f.ids.iter().map(|&i| points[i][k]).sum::<f64>() / 3.);
        let id = channels
            .iter()
            .position(|c| c.contains(center))
            .ok_or_else(|| anyhow::anyhow!("河面超出两岸"))?;
        rivers[id].push(f.ids);
    }
    let (mut n, mut sum) = (0, 0.);
    for (tris, river) in rivers.iter().zip(channels) {
        ensure!(
            !tris.is_empty() && continuous(tris),
            "河面断开，请检查河宽和控制点"
        );
        let area = tris
            .iter()
            .map(|tri| {
                let [a, b, c] = tri.map(|i| xy(points[i]));
                cross(a, b, c).abs() * 0.5
            })
            .sum::<f64>();
        ensure!(
            (area - river.area).abs() <= 1e-8 * river.area.max(1.),
            "河面未覆盖完整岸线"
        );
        sum += area;
        n += tris.len();
    }
    Ok((n, sum))
}

fn continuous(tris: &[[usize; 3]]) -> bool {
    let mut sides = BTreeMap::<Edge, Vec<usize>>::new();
    for (i, &tri) in tris.iter().enumerate() {
        for side in edges(tri) {
            sides.entry(side).or_default().push(i);
        }
    }
    let mut visited = BTreeSet::new();
    let mut todo = vec![0];
    while let Some(i) = todo.pop() {
        if !visited.insert(i) {
            continue;
        }
        for side in edges(tris[i]) {
            todo.extend(sides.remove(&side).unwrap_or_default());
        }
    }
    visited.len() == tris.len()
}

pub(super) fn verify(
    w: &World,
    p: &Patch,
    m: &Layout,
    faces: &[Face],
    channels: &[Channel],
) -> Result<Report> {
    let n = m.points.len() - w.points.len();
    ensure!(
        faces.len() == p.faces.len() + 2 * n,
        "面数不守恒，可能遗漏孔洞或接缝"
    );
    ensure!(w.faces.len() + 2 * n <= 2_000_000, "面数超出解析范围");
    ensure!(
        boundary(faces)? == p.boundary,
        "新旧网格边界不一致，停止重建"
    );
    ensure!(
        p.fixed.iter().all(|&i| w.points[i] == m.points[i]),
        "外部共享顶点被改动"
    );
    let used: BTreeSet<_> = faces.iter().flat_map(|f| f.ids).collect();
    ensure!(used == m.nodes, "存在未被连接的采样点");
    let old: BTreeSet<_> = p
        .faces
        .iter()
        .flat_map(|&i| edges(w.faces[i].ids))
        .collect();
    let new: BTreeSet<_> = faces.iter().flat_map(|f| edges(f.ids)).collect();
    ensure!(
        m.guides.iter().all(|e| new.contains(e)),
        "特征线离开重建选区或穿过保护区"
    );
    let mut min_before = 180f64;
    let mut area = 0.;
    for &i in &p.faces {
        let (a, angle) = geometry(w.faces[i].ids.map(|j| xy(w.points[j])));
        min_before = min_before.min(angle);
        area += a.abs() * 0.5;
    }
    let mut min_after = 180f64;
    let mut rebuilt = 0.;
    let mut thin = 0;
    let mut min_angle_at = [0.; 2];
    for f in faces {
        let pts = f.ids.map(|j| xy(m.points[j]));
        let (a, angle) = geometry(pts);
        let [x, y, z] = pts.map(|p| p.map(|v| v as f32 as f64));
        ensure!(
            p.sign * a > 1e-12 && p.sign * cross(x, y, z) > 0.,
            "面 {:?} 在浮点坐标下退化或翻转，请移动控制点或启用 resample",
            f.ids
        );
        if angle < min_after {
            min_after = angle;
            min_angle_at = [0, 1].map(|i| (pts[0][i] + pts[1][i] + pts[2][i]) / 3.);
        }
        thin += usize::from(angle < 5.);
        rebuilt += a.abs() * 0.5;
    }
    let error = (area - rebuilt).abs();
    ensure!(
        error <= 1e-9 * area.max(1.),
        "新旧区域面积误差 {error}，检查原图重叠"
    );
    let heights = used
        .iter()
        .map(|&i| m.points[i][2])
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], z| {
            [lo.min(z), hi.max(z)]
        });
    let (river_faces, river_area) = verify_rivers(faces, &m.points, channels)?;
    Ok(Report {
        river_channels: channels.len(),
        river_faces,
        river_area,
        faces_before: p.faces.len(),
        faces_after: faces.len(),
        added_vertices: n,
        moved_xy: p
            .vertices
            .iter()
            .filter(|&&i| xy(w.points[i]) != xy(m.points[i]))
            .count(),
        boundary_edges: p.boundary.len(),
        locked_vertices: p.fixed.len(),
        guide_edges: m.guides.len(),
        seam_crossings: m.splits.values().map(BTreeSet::len).sum(),
        removed_edges: old.difference(&new).count(),
        added_edges: new.difference(&old).count(),
        protected_faces: p.protected,
        area_error: error,
        min_angle_before: min_before,
        min_angle_after: min_after,
        below_5_degrees: thin,
        min_angle_at,
        heights,
    })
}
