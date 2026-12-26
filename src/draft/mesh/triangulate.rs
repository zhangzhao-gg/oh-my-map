//! [INPUT]: 采样点、边界、地形分界、三维控制线与闭合河岸
//! [OUTPUT]: 缝回原面槽位的局部三角网，增量只追加到表尾
//! [POS]: Spade 处理平面约束，世界坐标负责高度、朝向和地形归属
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{sample::Layout, *};
use crate::world::Face;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::BTreeMap;

type Cdt = ConstrainedDelaunayTriangulation<Point2<f64>>;
type Triangle = ([usize; 3], usize);

pub(super) fn build(w: &World, p: &Patch, m: &mut Layout) -> Result<Vec<Triangle>> {
    let mut cdt = Cdt::new();
    let mut handles = BTreeMap::new();
    let mut ids = Vec::new();
    for &i in &m.nodes {
        let [x, y, _] = m.points[i];
        let h = cdt.insert(Point2::new(x, y))?;
        ensure!(h.index() == ids.len(), "顶点 #{i} 的 XY 与其他顶点重合");
        ids.push(i);
        handles.insert(i, h);
    }
    for &[a, b] in &p.boundary {
        let chain = cdt.try_add_constraint(handles[&a], handles[&b]);
        ensure!(chain.len() == 1, "边界 [{a}, {b}] 发生相交或插入新点");
    }
    for &side in &p.seams {
        let [a, b] = side;
        let mut path = vec![a, b];
        if let Some(splits) = m.splits.get(&side) {
            path.extend(splits);
            let distance = |i| dist(xy(w.points[a]), xy(m.points[i]));
            path.sort_by(|&i, &j| distance(i).total_cmp(&distance(j)));
        }
        for pair in path.windows(2) {
            let chain = cdt.try_add_constraint(handles[&pair[0]], handles[&pair[1]]);
            ensure!(!chain.is_empty(), "原始地形分界相交，边 {side:?}");
        }
    }
    // ---- 经过已有顶点时拆成边链，同一点只能拥有一个高度 ----
    for [a, b] in std::mem::take(&mut m.guides) {
        let chain = cdt.try_add_constraint(handles[&a], handles[&b]);
        let (u, v) = (xy(m.points[a]), xy(m.points[b]));
        ensure!(
            !chain.is_empty(),
            "线段 {u:?} → {v:?} 穿越边界、地形分界或其他特征线。请移动线段，交汇处使用同一 XYZ 控制点"
        );
        for e in chain {
            let [i, j] = cdt.directed_edge(e).vertices().map(|v| ids[v.index()]);
            for k in [i, j] {
                let t = dist(u, xy(m.points[k])) / dist(u, v);
                m.pin(k, m.pins[&a] + t * (m.pins[&b] - m.pins[&a]))?;
            }
            m.guides.push(edge(i, j));
        }
    }
    let mut local = Vec::new();
    for face in cdt.inner_faces() {
        let mut tri = face.vertices().map(|v| ids[v.index()]);
        let [a, b, c] = tri.map(|i| xy(m.points[i]));
        let center = [0, 1].map(|i| (a[i] + b[i] + c[i]) / 3.);
        let Some(parent) = w.locate(center).filter(|i| p.faces.contains(i)) else {
            continue;
        };
        let twice_area = cross(a, b, c);
        ensure!(
            twice_area.abs() > 1e-12,
            "顶点 {tri:?} 几乎共线，请移动附近的控制点或调整 spacing"
        );
        if twice_area * p.sign < 0. {
            tri.swap(1, 2)
        }
        let first = tri
            .iter()
            .position(|x| Some(x) == tri.iter().min())
            .unwrap();
        tri.rotate_left(first);
        local.push((tri, parent));
    }
    local.sort_unstable();
    Ok(local)
}

fn key(mut t: [usize; 3]) -> [usize; 3] {
    t.sort_unstable();
    t
}

// ---- 同一组三个顶点优先沿用原面与原始次序，避免无意义的整片差异 ----
pub(super) fn assign(
    w: &World,
    s: &Spec,
    p: &Patch,
    points: &[Point],
    tris: Vec<Triangle>,
    channels: &[Channel],
) -> Result<Vec<Face>> {
    let old: BTreeMap<_, _> = p
        .faces
        .iter()
        .enumerate()
        .map(|(k, &i)| (key(w.faces[i].ids), (k, i)))
        .collect();
    let mut rows = vec![None; p.faces.len()];
    let mut extra = Vec::new();
    for (ids, parent) in tris {
        let z = ids.iter().map(|&i| points[i][2]).sum::<f64>() / 3.;
        let center = [0, 1].map(|k| ids.iter().map(|&i| points[i][k]).sum::<f64>() / 3.);
        let terrain = if channels.iter().any(|c| c.contains(center)) {
            8
        } else {
            shape::cover(s, w.faces[parent].terrain, z)
        };
        let mut f = Face {
            terrain,
            flags: 0,
            ids,
        };
        if let Some(&(k, i)) = old.get(&key(ids)) {
            f.ids = w.faces[i].ids;
            rows[k] = Some(f);
        } else {
            extra.push(f);
        }
    }
    let mut pending = extra.into_iter();
    let mut faces = Vec::new();
    for row in rows {
        let face = row
            .or_else(|| pending.next())
            .ok_or_else(|| anyhow::anyhow!("重建后缺面，检查孔洞与选区边界"))?;
        faces.push(face);
    }
    faces.extend(pending);
    Ok(faces)
}
