//! [INPUT]: 地图图标、固定地点、地表和游戏资源目录
//! [OUTPUT]: 模型资源库、世界空间的实例和可供 Agent 查询的来源清单
//! [POS]: 地图与预览之间的只读层，修改和写回均不依赖 GPU
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod forest;
mod image;
mod library;
mod materials;

use super::{ICONS, INI, Inputs, World};
pub use image::Image;
pub use library::{Library, Part};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

#[derive(Clone, Debug, Default)]
pub struct Icon {
    pub name: String,
    pub mesh: String,
    pub scale: f32,
}

// ---- 触发器的起始值有时是 -70.000000，不能计作图标编号 ----
pub fn icons(inputs: &Inputs) -> Vec<Icon> {
    let text = String::from_utf8_lossy(inputs.bytes(ICONS));
    let mut rows = text.lines().map(str::trim).filter(|s| !s.is_empty());
    rows.next();
    let limit = rows
        .next()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(256);
    let mut table = Vec::new();
    for row in rows {
        if table.len() >= limit.min(256) {
            break;
        }
        let mut cols = row.split_whitespace();
        let Some(name) = cols.next() else { continue };
        if name.parse::<f64>().is_ok() {
            continue;
        }
        let mesh = cols.nth(1).unwrap_or("").to_ascii_lowercase();
        let scale = cols
            .next()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|s| *s > 0. && s.is_finite())
            .unwrap_or(1.);
        table.push(Icon {
            name: name.to_ascii_lowercase(),
            mesh,
            scale,
        });
    }
    table
}

#[derive(Default)]
pub struct Request {
    pub dir: PathBuf,
    pub game: Option<PathBuf>,
    pub icons: Vec<Icon>,
    pub wanted: BTreeSet<String>,
    pub forest: forest::Types,
}

impl Request {
    pub fn new(dir: PathBuf, game: Option<PathBuf>, w: &World) -> Self {
        let icons = icons(&w.inputs);
        let wanted = w
            .places
            .iter()
            .filter(|p| p.fixed && p.visible)
            .filter_map(|p| icons.get((p.flags & 255) as usize))
            .map(|i| i.mesh.clone())
            .collect();
        let forest = forest::Types::parse(w.inputs.bytes(INI));
        Self {
            dir,
            game,
            icons,
            wanted,
            forest,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Instance {
    pub position: [f32; 3],
    pub scale: f32,
    pub yaw: f32,
}

#[derive(Serialize)]
pub struct Site {
    pub id: String,
    pub name: String,
    pub mesh: String,
    #[serde(flatten)]
    pub transform: Instance,
    pub resolved: bool,
}

#[derive(Default)]
pub struct Layout {
    pub sites: Vec<Site>,
    pub trees: usize,
    pub groups: BTreeMap<String, Vec<Instance>>,
    pub warnings: Vec<String>,
}

impl Library {
    pub fn is_tree(&self, name: &str) -> bool {
        self.request.forest.names().any(|n| n == name)
    }

    pub fn layout(&self, w: &World) -> Layout {
        let mut layout = Layout::default();
        for p in w.places.iter().filter(|p| p.fixed && p.visible) {
            let Some(icon) = self.request.icons.get((p.flags & 255) as usize) else {
                if !self.request.icons.is_empty() {
                    layout
                        .warnings
                        .push(format!("{} 找不到图标 #{}", p.id, p.flags & 255));
                }
                continue;
            };
            let Some(z) = w.height(p.at) else {
                layout.warnings.push(format!("{} 在地形外", p.id));
                continue;
            };
            let transform = Instance {
                position: [p.at[0] as f32, p.at[1] as f32, z as f32],
                yaw: p.yaw as f32,
                scale: icon.scale,
            };
            let resolved = self.models.contains_key(&icon.mesh);
            if resolved {
                layout
                    .groups
                    .entry(icon.mesh.clone())
                    .or_default()
                    .push(transform);
            }
            layout.sites.push(Site {
                id: p.id.clone(),
                name: p.name.clone(),
                mesh: icon.mesh.clone(),
                transform,
                resolved,
            });
        }
        self.request.forest.scatter(w, &self.models, &mut layout);
        layout
    }

    pub fn summary(&self, layout: &Layout) -> Value {
        // ---- 窗口状态受 256 KiB 限制，完整清单由 assets 单独返回 ----
        let warnings: Vec<String> = self
            .warnings
            .iter()
            .chain(&layout.warnings)
            .take(24)
            .map(|s| s.chars().take(400).collect())
            .collect();
        json!({"game":self.game,"models":self.models.len(),"textures":self.images.len(),
            "icons":self.request.icons.len(),"sites":layout.sites.len(),
            "placed":layout.sites.iter().filter(|s|s.resolved).count(),
            "forest":{"instances":layout.trees,"estimated":true},
            "warning_count": self.warnings.len()+layout.warnings.len(), "warnings":warnings})
    }

    pub fn manifest(&self, w: &World) -> Value {
        let layout = self.layout(w);
        let mut data = self.summary(&layout);
        data["warnings"] = json!(
            self.warnings
                .iter()
                .chain(&layout.warnings)
                .collect::<Vec<_>>()
        );
        data["locations"] = json!(layout.sites);
        data["meshes"] = json!(self.models.iter().map(|(name, parts)| {
            json!({"mesh":name, "instances":layout.groups.get(name).map_or(0,Vec::len), "parts":parts})
        }).collect::<Vec<_>>());
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summary_keeps_large_diagnostics_out_of_window_state() {
        let library = Library {
            warnings: (0..80)
                .map(|i| format!("{i}{}", "木".repeat(1800)))
                .collect(),
            ..Library::default()
        };
        let data = library.summary(&Layout::default());
        assert_eq!(data["warning_count"], 80);
        assert_eq!(data["warnings"].as_array().unwrap().len(), 24);
        assert!(data.to_string().len() < 32 * 1024);
    }
    #[test]
    fn trigger_lines_do_not_shift_icon_numbers() {
        let mut inputs = Inputs::default();
        inputs.files.insert(ICONS, b"map_icons_file version 1\n2\nflag 1 flag_mesh 0 0 0 0 0 1\n-70.000000 2 122 1 2 3\nbridge_a 0 arch 0.7 0 0\n".to_vec());
        let table = icons(&inputs);
        assert_eq!(table.len(), 2);
        assert_eq!(table[1].mesh, "arch");
        assert_eq!(table[1].scale, 0.7);
    }
}
