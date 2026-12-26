//! [INPUT]: 战团基础类型、MOD 的海战场景与地点、可选 oh-my-map.json
//! [OUTPUT]: 通行角色、地形显示名、局部桥面与镜头边界
//! [POS]: 编辑、分析和画面统一使用同一份解释，不改动原始地形码
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{CONFIG, INI, Inputs, Kind, PARTIES, SCENES, World, XY, dist, terrain};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    #[default]
    Auto,
    Native,
    Gekokujo,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub profile: Profile,
    pub names: BTreeMap<u32, String>,
    pub kinds: BTreeMap<String, Kind>,
    pub blocked: Option<BTreeSet<u32>>,
    pub sea: Option<BTreeSet<u32>>,
    pub bridges: Option<BTreeSet<u32>>,
    pub protected: BTreeSet<u32>,
    pub bridge_radius: Option<f64>,
}
#[derive(Clone, Serialize)]
pub struct Rules {
    pub profile: Profile,
    pub evidence: &'static str,
    pub names: BTreeMap<u32, String>,
    pub blocked: BTreeSet<u32>,
    pub sea: BTreeSet<u32>,
    pub bridges: BTreeSet<u32>,
    pub protected: BTreeSet<u32>,
    pub bridge_radius: f64,
    pub camera: Option<[XY; 2]>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Ground,
    Bridge,
    Sea,
    Blocked,
    Unknown,
}
fn detect(inputs: &Inputs, profile: Profile) -> (Profile, &'static str) {
    if profile != Profile::Auto {
        return (profile, "oh-my-map.json");
    }
    if String::from_utf8_lossy(inputs.bytes(SCENES))
        .lines()
        .any(|l| l.trim_start().starts_with("scn_gekokujo_sea_"))
    {
        return (Profile::Gekokujo, "scenes.txt · scn_gekokujo_sea_*");
    }
    let text = String::from_utf8_lossy(inputs.bytes(PARTIES));
    if [" p_seto_pirate_spawn_point ", " p_kinai_osaka_spawn_point "]
        .iter()
        .all(|id| text.contains(id))
    {
        return (Profile::Gekokujo, "parties.txt · seto_pirate + kinai_osaka");
    }
    (Profile::Native, "默认战团规则")
}
fn camera(raw: &[u8]) -> Option<[XY; 2]> {
    let data = String::from_utf8_lossy(raw);
    let get = |name: &str| {
        data.lines().find_map(|l| {
            let (key, value) = l.split('#').next()?.split_once('=')?;
            if key.trim() != name {
                return None;
            }
            value.trim().parse::<f64>().ok().filter(|n| n.is_finite())
        })
    };
    let range = [
        [get("map_min_x")?, get("map_min_y")?],
        [get("map_max_x")?, get("map_max_y")?],
    ];
    (0..2).all(|i| range[0][i] < range[1][i]).then_some(range)
}
impl Config {
    pub fn load(inputs: &Inputs) -> Result<Self> {
        match inputs.get(CONFIG) {
            Some(data) => serde_json::from_slice(data).context("oh-my-map.json 配置错误"),
            None => Ok(Self::default()),
        }
    }
}
impl Rules {
    pub fn parse(inputs: &Inputs, c: Config) -> Result<Self> {
        let (profile, evidence) = detect(inputs, c.profile);
        let gekokujo = profile == Profile::Gekokujo;
        let blocked = c.blocked.unwrap_or_else(|| [0, 1, 8].into());
        let sea = c.sea.unwrap_or_else(|| {
            if gekokujo {
                [7].into()
            } else {
                BTreeSet::new()
            }
        });
        let bridges = c.bridges.unwrap_or_else(|| {
            if sea.contains(&7) || blocked.contains(&7) {
                BTreeSet::new()
            } else {
                [7].into()
            }
        });
        ensure!(
            sea.is_disjoint(&blocked) && bridges.is_disjoint(&blocked) && sea.is_disjoint(&bridges),
            "blocked、sea、bridges 不能重叠"
        );
        ensure!(
            blocked
                .iter()
                .chain(&sea)
                .chain(&bridges)
                .chain(&c.protected)
                .chain(c.names.keys())
                .all(|t| *t < 256),
            "规则只接受 0–255 的基础编号"
        );
        let bridge_radius = c.bridge_radius.unwrap_or(1.25);
        ensure!(
            bridge_radius.is_finite() && bridge_radius > 0.,
            "桥面半径必须为正数"
        );
        Ok(Self {
            profile,
            evidence,
            names: c.names,
            blocked,
            sea,
            bridges,
            protected: c.protected,
            bridge_radius,
            camera: camera(inputs.bytes(INI)),
        })
    }
    pub fn role(&self, t: u32) -> Role {
        let base = t % 256;
        if self.blocked.contains(&base) {
            Role::Blocked
        } else if self.sea.contains(&base) {
            Role::Sea
        } else if self.bridges.contains(&base) {
            Role::Bridge
        } else if terrain(base) == "未知" && !self.names.contains_key(&base) {
            Role::Unknown
        } else {
            Role::Ground
        }
    }
    pub fn name(&self, t: u32) -> &str {
        if let Some(s) = self.names.get(&(t % 256)) {
            return s;
        }
        match self.role(t) {
            Role::Sea => "航线",
            Role::Bridge => "桥面",
            _ => terrain(t),
        }
    }
    pub fn in_camera(&self, p: XY) -> bool {
        self.camera
            .is_none_or(|bounds| (0..2).all(|j| (bounds[0][j]..=bounds[1][j]).contains(&p[j])))
    }
}
impl World {
    /// 只沿相同原始地形且与桥标相邻的面扩展，不能把整块雪地都视为桥。
    pub fn index_bridges(&mut self) {
        self.bridge.fill(None);
        for (site, p) in self
            .places
            .iter()
            .enumerate()
            .filter(|(_, p)| p.kind == Kind::Bridge)
        {
            let Some(seed) = self.locate(p.at) else {
                continue;
            };
            if !matches!(
                self.rules.role(self.faces[seed].terrain),
                Role::Ground | Role::Bridge
            ) {
                continue;
            }
            let mut todo = vec![seed];
            while let Some(i) = todo.pop() {
                if self.bridge[i].is_some() || self.faces[i].terrain != self.faces[seed].terrain {
                    continue;
                }
                if i != seed && dist(self.grid.centers[i], p.at) > self.rules.bridge_radius {
                    continue;
                }
                self.bridge[i] = Some(site);
                todo.extend(&self.grid.neighbors[i]);
            }
        }
    }
    pub fn role(&self, id: usize) -> Role {
        if self.bridge[id].is_some() {
            Role::Bridge
        } else {
            self.rules.role(self.faces[id].terrain)
        }
    }
    pub fn label(&self, id: usize) -> &str {
        if self.bridge[id].is_some() {
            "桥面"
        } else {
            self.rules.name(self.faces[id].terrain)
        }
    }
    pub fn passable(&self, id: usize, land_only: bool) -> bool {
        if self.grid.areas[id] <= 5e-13 {
            return false;
        }
        match self.role(id) {
            Role::Sea => !land_only,
            Role::Ground | Role::Bridge => true,
            _ => false,
        }
    }
}
