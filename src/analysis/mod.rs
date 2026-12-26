//! [INPUT]: 三角面共享边图与 MOD 规则
//! [OUTPUT]: 区域、孤立地点、航线和选址建议
//! [POS]: Agent 与桌面验收共用的地图分析
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
pub mod risk;
pub mod route;
use crate::world::{Kind, Role, World, XY, dist};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub const MODEL: &str = "按共享边和地形估算，未模拟引擎寻路、队伍速度或脚本限制";

pub struct Regions {
    pub labels: Vec<Option<usize>>,
    pub sizes: Vec<usize>,
}
impl Regions {
    pub fn build(w: &World, allow: impl Fn(usize) -> bool) -> Self {
        let mut labels = vec![None; w.faces.len()];
        let mut sizes = vec![];
        for seed in 0..w.faces.len() {
            if labels[seed].is_some() || !allow(seed) {
                continue;
            }
            let group = sizes.len();
            labels[seed] = Some(group);
            let mut stack = vec![seed];
            let mut count = 0;
            while let Some(i) = stack.pop() {
                count += 1;
                for &j in &w.grid.neighbors[i] {
                    if labels[j].is_some() || !allow(j) {
                        continue;
                    }
                    labels[j] = Some(group);
                    stack.push(j)
                }
            }
            sizes.push(count);
        }
        Self { labels, sizes }
    }
    pub fn navigation(w: &World, land_only: bool) -> Self {
        Self::build(w, |i| w.passable(i, land_only))
    }
    pub fn at(&self, w: &World, pos: XY) -> Option<usize> {
        self.labels[w.locate(pos)?]
    }
    pub fn describe(&self, w: &World) -> Value {
        let mut members = BTreeMap::<usize, Vec<&str>>::new();
        let mut blocked = vec![];
        for p in &w.places {
            if let Some(g) = self.at(w, p.at) {
                members.entry(g).or_default().push(&p.id)
            } else {
                blocked.push(&p.id)
            }
        }
        let groups:Vec<_>=members.into_iter().map(|(id,places)|{
            json!({"id":id,"faces":self.sizes[id],"count":places.len(),"places":places})
        }).collect();
        json!({"groups":groups,"inhabited":groups.len(),"components":self.sizes.len(),"blocked":blocked})
    }
}
pub fn connectivity(w: &World) -> Value {
    json!({"model":MODEL,
        "combined":Regions::navigation(w,false).describe(w),
        "land_only":Regions::navigation(w,true).describe(w)})
}
pub fn analyze(w: &World) -> Value {
    let mut result = w.inspect();
    let sea = Regions::build(w, |i| w.role(i) == Role::Sea);
    let mut counts = BTreeMap::new();
    let mut area = BTreeMap::new();
    let mut bridge_faces = vec![0usize; w.places.len()];
    let mut lanes = vec![Vec::new(); sea.sizes.len()];
    let mut joins = vec![Vec::new(); sea.sizes.len()];
    for i in 0..w.faces.len() {
        *counts.entry(w.label(i)).or_insert(0) += 1;
        *area.entry(w.label(i)).or_insert(0.) += w.grid.areas[i];
        if let Some(id) = w.bridge[i] {
            bridge_faces[id] += 1
        }
        if let Some(g) = sea.labels[i] {
            lanes[g].push(i);
            for &j in &w.grid.neighbors[i] {
                if w.passable(j, true) && !joins[g].contains(&j) {
                    joins[g].push(j)
                }
            }
        }
    }
    let lanes: Vec<_> = lanes
        .into_iter()
        .enumerate()
        .map(|(id, faces)| {
            json!({
                "id":id,"faces":faces,"access_faces":joins[id],"at":w.grid.centers[faces[0]]
            })
        })
        .collect();
    let bridges: Vec<_> = w
        .places
        .iter()
        .enumerate()
        .filter(|(_, p)| p.kind == Kind::Bridge)
        .map(|(i, p)| {
            let mut v = w.describe(p);
            v["local_bridge_faces"] = json!(bridge_faces[i]);
            v
        })
        .collect();
    let heights = w
        .points
        .iter()
        .map(|p| p[2])
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], z| {
            [lo.min(z), hi.max(z)]
        });
    result["surface_counts"] = json!(counts);
    result["surface_area"] = json!(area);
    result["height_range"] = json!(heights);
    result["bridges"] = json!(bridges);
    result["sea_lanes"] = json!(lanes);
    result["topology"] = json!({"degenerate":w.grid.degenerate,"non_manifold_edges":w.grid.non_manifold,"boundary_edges":w.grid.boundary});
    result["connectivity"] = connectivity(w);
    result
}

pub use crate::world::grid::slope;
/// 按平坦程度、距离和地点间隔推荐候选，只返回有通行依据的三角面中心。
pub fn suggest(w: &World, at: XY, radius: f64, spacing: f64, count: usize) -> Result<Value> {
    ensure!(
        radius > 0.
            && radius.is_finite()
            && spacing >= 0.
            && spacing.is_finite()
            && (1..=50).contains(&count),
        "半径、间隔或数量无效"
    );
    let regions = Regions::navigation(w, false);
    let allowed: std::collections::HashSet<_> = w
        .places
        .iter()
        .filter_map(|p| regions.at(w, p.at))
        .collect();
    let mut sites = vec![];
    for (id, &center) in w.grid.centers.iter().enumerate() {
        let d = dist(center, at);
        if d > radius
            || w.role(id) != Role::Ground
            || !w.rules.in_camera(center)
            || w.faces[id].terrain >= 256
            || w.rules.protected.contains(&w.faces[id].terrain)
        {
            continue;
        }
        let Some(group) = regions.labels[id] else {
            continue;
        };
        if !allowed.is_empty() && !allowed.contains(&group) {
            continue;
        }
        if w.places.iter().any(|p| dist(p.at, center) < spacing) {
            continue;
        }
        let grade = slope(w, id);
        if grade > 30. {
            continue;
        }
        sites.push((grade / 30. + d / radius, id, center, grade, group));
    }
    sites.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut picked = vec![];
    let mut result = vec![];
    for (_, id, center, grade, group) in sites {
        if picked.iter().any(|&other| dist(other, center) < spacing) {
            continue;
        }
        picked.push(center);
        result.push(json!({"at":center,"face":id,"surface":w.label(id),"slope_degrees":grade,"component":group}));
        if result.len() == count {
            break;
        }
    }
    Ok(json!({"candidates":result,"model":MODEL}))
}
