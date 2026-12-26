//! [INPUT]: 原始地图、草稿和路线约束
//! [OUTPUT]: 基于实际落点的地点、通行、重布区域封闭地块与地形风险
//! [POS]: analysis 内的差异验证
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{
    Regions,
    route::{Query, Route},
    slope,
};
use crate::world::{Kind, Place, Role, World, XY};
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Serialize, Clone)]
pub struct Finding {
    pub code: &'static str,
    pub blocking: bool,
    pub message: String,
    pub at: Option<XY>,
    pub places: Vec<String>,
}
#[derive(Default, Serialize)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub routes: Vec<Route>,
}
impl Report {
    pub fn blocked(&self) -> bool {
        self.findings.iter().any(|f| f.blocking)
    }
    pub fn note(
        &mut self,
        code: &'static str,
        blocking: bool,
        message: String,
        at: Option<XY>,
        places: Vec<String>,
    ) {
        self.findings.push(Finding {
            code,
            blocking,
            message,
            at,
            places,
        })
    }
    fn site(&mut self, code: &'static str, blocking: bool, p: &Place, message: &str) {
        self.note(
            code,
            blocking,
            format!("{} · {message}", p.name),
            Some(p.at),
            vec![p.id.clone()],
        )
    }
}
pub fn validate(w: &World) -> Report {
    let mut r = Report::default();
    let grid = &w.grid;
    if !grid.degenerate.is_empty() {
        r.note(
            "degenerate",
            false,
            format!("{} 个零面积三角面已从通行分析中排除", grid.degenerate.len()),
            Some(grid.centers[grid.degenerate[0]]),
            vec![],
        );
    }
    if grid.non_manifold != 0 {
        r.note(
            "ambiguous_edge",
            false,
            format!("{} 条边连接多于两个面，未用于寻路", grid.non_manifold),
            None,
            vec![],
        )
    }
    let unknown = w
        .faces
        .iter()
        .enumerate()
        .filter(|(i, _)| w.role(*i) == Role::Unknown)
        .count();
    if unknown > 0 {
        r.note(
            "unknown",
            false,
            format!("{unknown} 个面地形未知，按不可通行处理"),
            None,
            vec![],
        )
    }
    let groups = Regions::navigation(w, false);
    let mut ids = BTreeSet::new();
    for p in &w.places {
        if let Some(g) = groups.at(w, p.at) {
            ids.insert(g);
        } else {
            r.site("blocked_site", false, p, "位于地图外或不可通行地形")
        }
        if !w.rules.in_camera(p.at) {
            r.site("outside_camera", false, p, "在镜头边界之外")
        }
    }
    if ids.len() > 1 {
        r.note(
            "isolated",
            false,
            format!(
                "地点分布在 {} 个互不连通的区域，请核对岛屿和航线",
                ids.len()
            ),
            None,
            vec![],
        )
    }
    if w.places.is_empty() {
        r.note(
            "missing_sites",
            false,
            "没有常显地点，无法检查据点与桥标".into(),
            None,
            vec![],
        )
    }
    r
}
fn splits(before: &World, after: &World, land: bool, r: &mut Report) {
    let old = Regions::navigation(before, land);
    let new = Regions::navigation(after, land);
    let mut groups = BTreeMap::<usize, BTreeMap<usize, Vec<&Place>>>::new();
    for (p, q) in before.places.iter().zip(&after.places) {
        let a = old.at(before, p.at);
        let b = new.at(after, q.at);
        if let (Some(i), Some(j)) = (a, b) {
            groups.entry(i).or_default().entry(j).or_default().push(q);
        }
    }
    let mode = if land {
        "陆路中断"
    } else {
        "已无可用通路"
    };
    for sets in groups.values().filter(|s| s.len() > 1) {
        let mut clusters: Vec<_> = sets.values().collect();
        clusters.sort_by_key(|g| std::cmp::Reverse(g.len()));
        let largest = clusters[0];
        for cluster in clusters.into_iter().skip(1) {
            let p = cluster[0];
            let group = if cluster.len() == 1 {
                p.name.clone()
            } else {
                format!("{}等 {} 处", p.name, cluster.len())
            };
            let message = format!("{group}与{}之间{mode}", largest[0].name);
            let mut names: Vec<_> = cluster.iter().map(|s| s.id.clone()).collect();
            names.push(largest[0].id.clone());
            if land
                && r.findings
                    .iter()
                    .any(|f| f.code == "disconnected" && f.places == names)
            {
                continue;
            }
            r.note(
                if land { "land_split" } else { "disconnected" },
                false,
                message,
                Some(p.at),
                names,
            )
        }
    }
}
fn site_risks(w: &World, new: &World, affected: &[bool], r: &mut Report) {
    let mut occupied = HashMap::new();
    for (p, q) in w.places.iter().zip(&new.places) {
        let moved = p.at != q.at;
        let key = q.at.map(|v| (v * 1e6).round() as i64);
        if let Some((id, changed)) = occupied.insert(key, (q.id.as_str(), moved))
            && (moved || changed)
        {
            r.site("overlap", true, q, &format!("与 {id} 坐标重叠"));
        }
        let Some(j) = new.locate(q.at) else {
            if moved {
                r.site("outside", true, q, "目标超出地图")
            }
            continue;
        };
        if !moved && !affected[j] {
            continue;
        }
        if !new.passable(j, false) {
            r.site("blocked_site", true, q, "目标在不可通行面上");
        } else if new.role(j) == Role::Sea {
            r.site("on_lane", true, q, "固定地点不能位于航线上");
        } else if moved && q.kind != Kind::Bridge && new.role(j) == Role::Bridge {
            r.site("on_bridge", true, q, "目标占用桥面");
        }
        if !new.rules.in_camera(q.at) {
            r.site("outside_camera", false, q, "位于镜头边界之外")
        }
        if affected[j] {
            let to = new.faces[j].terrain;
            let label = match w.locate(q.at) {
                Some(i) if w.faces[i].terrain != to => format!(
                    "下方地形 {} ({}) → {} ({to})",
                    w.label(i),
                    w.faces[i].terrain,
                    new.label(j)
                ),
                _ => "下方网格或高度变化".into(),
            };
            r.site("site_terrain", false, q, &label)
        }
        if moved && q.kind == Kind::Bridge {
            r.site(
                "bridge_move",
                false,
                q,
                "只移动地图图标，请核对桥面与两岸是否对齐",
            )
        }
    }
}
// ---- 城镇之间仍能通行时，新山脊也可能把无人谷地围住。保留人工判断。 ----
fn enclosed(w: &World, edited: &[bool], r: &mut Report) {
    let regions = Regions::navigation(w, false);
    let mut interior = vec![true; regions.sizes.len()];
    let mut sample = vec![0; regions.sizes.len()];
    for (i, label) in regions.labels.iter().enumerate() {
        let Some(k) = *label else { continue };
        interior[k] &= edited[i] && w.grid.neighbors[i].len() == 3;
        sample[k] = i;
    }
    for p in &w.places {
        if let Some(k) = regions.at(w, p.at) {
            interior[k] = false;
        }
    }
    let mut found: Vec<_> = (0..interior.len()).filter(|&i| interior[i]).collect();
    found.sort_by_key(|&i| std::cmp::Reverse(regions.sizes[i]));
    for &i in found.iter().take(16) {
        r.note(
            "enclosed",
            false,
            format!(
                "有 {} 个可通行面围在改动区域内，无法通往外部。请检查山口或保留这块封闭地形",
                regions.sizes[i]
            ),
            Some(w.grid.centers[sample[i]]),
            vec![],
        );
    }
    if found.len() > 16 {
        r.note(
            "enclosed",
            false,
            format!("另有 {} 处封闭地形，请核对地表分带", found.len() - 16),
            None,
            vec![],
        );
    }
}
pub fn compare(before: &World, after: &World, checks: &[Query]) -> Result<Report> {
    let mut r = Report::default();
    let mut affected = vec![false; after.faces.len()];
    let mut special = BTreeMap::<&str, (usize, usize)>::new();
    let mut steep = vec![];
    let mut rewired = false;
    for (i, f) in after.faces.iter().enumerate() {
        let topology = before.faces.get(i).is_none_or(|old| old.ids != f.ids);
        rewired |= topology;
        let geometry = topology
            || f.ids
                .iter()
                .any(|&v| before.points.get(v) != Some(&after.points[v]));
        if !geometry && before.faces[i].terrain == f.terrain {
            continue;
        }
        affected[i] = true;
        // ---- 重布后编号仍是文件槽位，比较必须回到相同的地图位置 ----
        let old = if geometry {
            before.locate(after.grid.centers[i])
        } else {
            Some(i)
        };
        let grade = slope(after, i);
        if geometry && grade > 45. && old.is_none_or(|j| grade > slope(before, j) + 5.) {
            steep.push(i)
        }
        for (w, k) in old.map(|j| (before, j)).into_iter().chain([(after, i)]) {
            if w.role(k) == Role::Ground && !w.rules.protected.contains(&(w.faces[k].terrain % 256))
            {
                continue;
            }
            let label = w.label(k);
            let entry = special.entry(label).or_insert((0, usize::MAX));
            if entry.1 != i {
                entry.0 += 1;
                entry.1 = i
            }
        }
    }
    site_risks(before, after, &affected, &mut r);
    for (label, (n, id)) in special {
        r.note(
            "terrain",
            false,
            format!("改动涉及{label} · {n} 个面"),
            Some(after.grid.centers[id]),
            vec![],
        )
    }
    if let Some(&i) = steep.first() {
        r.note(
            "steep",
            false,
            format!("{} 个面新增或加剧陡坡，坡度超过 45°", steep.len()),
            Some(after.grid.centers[i]),
            vec![],
        )
    }
    if rewired {
        enclosed(after, &affected, &mut r);
    }
    splits(before, after, false, &mut r);
    if !before.rules.sea.is_empty() {
        splits(before, after, true, &mut r)
    }
    for q in checks {
        let route = q.compute(after)?;
        if !route.reachable {
            r.note(
                "required_route",
                true,
                format!("指定路线不通 · {} → {}", q.from, q.to),
                Some(route.start),
                vec![],
            )
        }
        r.routes.push(route);
    }
    Ok(r)
}
