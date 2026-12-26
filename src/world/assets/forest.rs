//! [INPUT]: module.ini 树种数、森林三角面、固定地点和已解析的树木网格
//! [OUTPUT]: 世界坐标锚定的树木预览实例与未解析树种提示
//! [POS]: 只在地图或资源变化时采样，镜头运动不改变树的位置，不参与地形写回
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{Instance, Layout, library::Part};
use crate::world::{World, XY, grid, xy};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Types([Vec<String>; 4]);

fn species(terrain: u32) -> Option<usize> {
    match terrain % 256 {
        9 | 11 => Some(0),
        10 => Some(1),
        12 => Some(2),
        13 => Some(3),
        _ => None,
    }
}
impl Types {
    pub fn parse(ini: &[u8]) -> Self {
        let text = String::from_utf8_lossy(ini);
        let counts: BTreeMap<_, _> = text
            .lines()
            .filter_map(|l| {
                let (key, value) = l.split('#').next()?.split_once('=')?;
                Some((
                    key.trim().to_ascii_lowercase(),
                    value.trim().parse::<usize>().ok()?,
                ))
            })
            .collect();
        Self(
            [
                ("map_tree", "map_tree", 17),
                ("map_steppe_tree", "steppe_tree", 5),
                ("map_snow_tree", "snow_tree", 3),
                ("map_desert_tree", "desert_tree", 4),
            ]
            .map(|(key, mesh, n)| {
                let count = counts
                    .get(&format!("{key}_types"))
                    .copied()
                    .unwrap_or(n)
                    .min(26);
                (0..count)
                    .map(|i| format!("{mesh}_{}", (b'a' + i as u8) as char))
                    .collect()
            }),
        )
    }
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.0.iter().flatten()
    }

    pub fn scatter(&self, w: &World, models: &BTreeMap<String, Vec<Part>>, out: &mut Layout) {
        let choices = self.0.each_ref().map(|list| {
            list.iter()
                .filter(|n| models.contains_key(*n))
                .collect::<Vec<_>>()
        });
        let mut missing = BTreeSet::new();
        let mut field = Field::new(w, out);
        for (id, face) in w.faces.iter().enumerate() {
            let Some(k) = species(face.terrain) else {
                continue;
            };
            if choices[k].is_empty() {
                if !self.0[k].is_empty() {
                    missing.insert(k);
                }
                continue;
            }
            if grid::slope(w, id) > 55. || w.bridge[id].is_some() {
                continue;
            }
            if !field.populate(w, id, &choices[k], out) {
                out.warnings.push("树木预览已达到采样上限".into());
                break;
            }
        }
        for k in missing {
            out.warnings
                .push(format!("未找到 {} 等树木网格", self.0[k][0]));
        }
    }
}

// ---- 采样锚定到固定格子。每个候选点只查一次所属面和高度 ----
struct Field {
    step: f64,
    blocked: BTreeSet<(i32, i32)>,
    budget: usize,
}

impl Field {
    fn new(w: &World, layout: &Layout) -> Self {
        let step = spacing(w.bounds);
        Self {
            step,
            blocked: reserve(layout, step),
            budget: 5_000_000,
        }
    }
    fn populate(&mut self, w: &World, id: usize, choices: &[&String], out: &mut Layout) -> bool {
        let tri = w.faces[id].ids.map(|i| xy(w.points[i]));
        let [xs, ys] = [0, 1].map(|axis| {
            let v = tri.map(|p| (p[axis] / self.step).floor() as i32);
            *v.iter().min().unwrap()..=*v.iter().max().unwrap()
        });
        let cells = xs.clone().count().saturating_mul(ys.clone().count());
        if cells > self.budget {
            return false;
        }
        self.budget -= cells;
        for (x, y) in ys.flat_map(|y| xs.clone().map(move |x| (x, y))) {
            if out.trees >= 80_000 {
                return false;
            }
            if self.blocked.contains(&(x, y)) {
                continue;
            }
            let (p, seed) = sample(x, y, self.step);
            if !grid::contains(tri, p) {
                continue;
            }
            let Some((_, z)) = w.surface(p).filter(|(i, _)| *i == id) else {
                continue;
            };
            let tree = choices[seed as usize % choices.len()];
            out.groups
                .entry(tree.clone())
                .or_default()
                .push(tree_at(p, z, seed));
            out.trees += 1;
        }
        true
    }
}

fn tree_at(p: XY, z: f64, seed: u32) -> Instance {
    Instance {
        position: [p[0] as f32, p[1] as f32, z as f32],
        yaw: ((seed >> 8) % 360) as f32,
        scale: 0.74 + ((seed >> 18) % 38) as f32 / 100.,
    }
}

fn spacing([lo, hi]: [XY; 2]) -> f64 {
    ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 2200.).max(1.05)
}
fn reserve(out: &Layout, step: f64) -> BTreeSet<(i32, i32)> {
    let mut cells = BTreeSet::new();
    for site in &out.sites {
        let [x, y, _] = site.transform.position;
        let cell = |s: f32| (s as f64 / step).floor() as i32;
        for i in -1..=1 {
            for j in -1..=1 {
                cells.insert((cell(x) + i, cell(y) + j));
            }
        }
    }
    cells
}

fn sample(x: i32, y: i32, step: f64) -> (XY, u32) {
    let mut n = (x as u32).wrapping_mul(0x9e3779b9) ^ (y as u32).wrapping_mul(0x85ebca6b);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846ca68b);
    let shift = |v: u32| 0.12 + 0.76 * f64::from(v & 255) / 255.;
    (
        [
            (f64::from(x) + shift(n)) * step,
            (f64::from(y) + shift(n >> 8)) * step,
        ],
        n ^ (n >> 16),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_limit_types_and_zero_disables_a_biome() {
        let t = Types::parse(b"map_tree_types=0 # no trees\nmap_snow_tree_types=2\n");
        assert!(t.0[0].is_empty());
        assert_eq!(t.0[2], ["snow_tree_a", "snow_tree_b"]);
        assert_ne!(sample(1, 2, 1.), sample(2, 1, 1.));
    }
}
