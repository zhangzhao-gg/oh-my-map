//! [INPUT]: 同机位正交投影、地图三角面与像素位置
//! [OUTPUT]: 屏幕分区索引和该像素最靠近相机的地表深度
//! [POS]: 桌面拾取、地点遮挡和 Agent 像素查询共享，不依赖 GPU 深度回读
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::super::render::Lens;
use crate::world::World;

const CELL: usize = 48;
type Tri = [u32; 3];
type Vector = [f32; 3];

pub struct Picker {
    columns: usize,
    vertices: Vec<Vector>,
    bins: Vec<Vec<Tri>>,
    wide: Vec<Tri>,
}

impl Picker {
    pub fn new(w: &World, lens: Lens) -> Self {
        let [width, height] = lens.view.size;
        let columns = width.div_ceil(CELL);
        let mut map = Self {
            columns,
            vertices: w.points.iter().map(|&p| lens.project(p)).collect(),
            bins: vec![vec![]; columns * height.div_ceil(CELL)],
            wide: vec![],
        };
        for (i, face) in w.faces.iter().enumerate() {
            if w.grid.areas[i] <= 5e-13 {
                continue;
            }
            let [a, b, c] = face.ids.map(|j| map.vertices[j]);
            let [x, y] = [0, 1].map(|k| {
                let start = a[k].min(b[k]).min(c[k]) as usize;
                let end = (a[k].max(b[k]).max(c[k]).ceil() as usize).min(lens.view.size[k]);
                start / CELL..end.div_ceil(CELL)
            });
            if x.is_empty() || y.is_empty() {
                continue;
            }
            let tri = face.ids.map(|j| j as u32);
            if x.len() * y.len() > 128 {
                map.wide.push(tri);
                continue;
            }
            for row in y {
                for col in x.clone() {
                    map.bins[row * columns + col].push(tri);
                }
            }
        }
        map
    }

    pub fn depth(&self, x: usize, y: usize) -> Option<f32> {
        let bin = self.bins.get(y / CELL * self.columns + x / CELL)?;
        bin.iter()
            .chain(&self.wide)
            .filter_map(|ids| {
                sample(
                    ids.map(|i| self.vertices[i as usize]),
                    x as f32 + 0.5,
                    y as f32 + 0.5,
                )
            })
            .max_by(f32::total_cmp)
    }
}

// ---- 像素中心和边界容差与软件渲染完全相同 ----
fn sample([[ax, ay, az], [bx, by, bz], [cx, cy, cz]]: [Vector; 3], x: f32, y: f32) -> Option<f32> {
    let d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
    if d.abs() < 1e-10 {
        return None;
    }
    let inv = 1. / d;
    let u = ((by - cy) * (x - cx) + (cx - bx) * (y - cy)) * inv;
    let v = ((cy - ay) * (x - cx) + (ax - cx) * (y - cy)) * inv;
    let k = 1. - u - v;
    (u.min(v).min(k) >= -0.00001).then_some(az * u + bz * v + cz * k)
}
