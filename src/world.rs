//! [INPUT]: map.txt 原文、可选的 parties.txt 与 languages/cns/parties.csv
//! [OUTPUT]: 以游戏 XY 为平面、Z 为高度的索引与局部查询
//! [POS]: 唯一文件解析入口，保留可替换数字的原始字节区间
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    ops::Range,
    path::Path,
};

pub type XY = [f64; 2];
pub type Point = [f64; 3];
#[derive(Clone, Debug)]
pub struct Face {
    pub terrain: u32,
    pub ids: [usize; 3],
}
#[derive(Clone, Serialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub at: XY,
}
#[derive(Clone)]
pub struct World {
    pub points: Vec<Point>,
    pub faces: Vec<Face>,
    pub places: Vec<Place>,
    pub bounds: [XY; 2],
    pub raw: String,
    pub heights: Vec<Range<usize>>,
    pub types: Vec<Range<usize>>,
}
pub const TYPES: [&str; 14] = [
    "水域",
    "山地",
    "草原",
    "平原",
    "雪地",
    "沙漠",
    "未知",
    "桥梁",
    "河流",
    "山林",
    "草原林",
    "森林",
    "雪林",
    "沙漠林",
];
pub fn terrain(t: u32) -> &'static str {
    TYPES.get((t % 256) as usize).copied().unwrap_or("未知")
}
pub fn dist(a: XY, b: XY) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
pub fn xy([x, y, _]: Point) -> XY {
    [x, y]
}
fn places(dir: &Path) -> Vec<Place> {
    let cn = fs::read_to_string(dir.join("languages/cns/parties.csv")).unwrap_or_default();
    let names: HashMap<_, _> = cn
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.split_once('|'))
        .collect();
    let raw = fs::read(dir.join("parties.txt")).unwrap_or_default();
    String::from_utf8_lossy(&raw)
        .lines()
        .filter_map(|line| {
            let r: Vec<_> = line.split_whitespace().collect();
            let id = *r.get(3)?;
            if r.len() < 20
                || !["p_town_", "p_castle_", "p_village_", "p_bridge_"]
                    .iter()
                    .any(|p| id.starts_with(p))
            {
                return None;
            }
            let at: XY = [r[14].parse().ok()?, r[15].parse().ok()?];
            if !at.iter().all(|v| v.is_finite()) {
                return None;
            }
            let mut name = names
                .get(id)
                .map(|n| n.replace(' ', ""))
                .unwrap_or_else(|| r[4].replace('_', " "));
            if let Some(n) = name.strip_prefix("{!}") {
                name = if id.starts_with("p_bridge_") {
                    format!("桥 {n}")
                } else {
                    n.to_string()
                };
            }
            Some(Place {
                id: id.into(),
                name,
                at,
            })
        })
        .collect()
}
fn fields<'a, const N: usize>(lines: &mut impl Iterator<Item = &'a str>) -> Result<[&'a str; N]> {
    let mut words = lines
        .next()
        .context("地图意外结束")?
        .split_ascii_whitespace();
    let row = std::array::from_fn(|_| words.next().unwrap_or(""));
    ensure!(
        !row[N - 1].is_empty() && words.next().is_none(),
        "地图行应含 {N} 列"
    );
    Ok(row)
}
fn count<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<usize> {
    let [n] = fields(lines)?;
    let n = n.parse()?;
    ensure!((1..=2_000_000).contains(&n), "地图记录数超出范围");
    Ok(n)
}
impl World {
    pub fn load(dir: &Path) -> Result<Self> {
        let mut w =
            Self::parse(fs::read_to_string(dir.join("map.txt")).context("无法读取 map.txt")?)?;
        w.places = places(dir);
        Ok(w)
    }
    pub fn parse(raw: String) -> Result<Self> {
        let mut lines = raw
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|s| !s.trim().is_empty());
        let span = |s: &str| {
            let start = s.as_ptr() as usize - raw.as_ptr() as usize;
            start..start + s.len()
        };
        let mut points = vec![];
        let mut heights = vec![];
        let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        let n = count(&mut lines)?;
        for i in 0..n {
            let [x, y, z] = fields(&mut lines).with_context(|| format!("顶点 #{i}"))?;
            let p: Point = [x.parse()?, y.parse()?, z.parse()?];
            ensure!(
                p.iter().all(|v| v.is_finite() && v.abs() <= 1e7),
                "顶点 #{i} 坐标无效"
            );
            for (j, &v) in p[..2].iter().enumerate() {
                bounds[0][j] = bounds[0][j].min(v);
                bounds[1][j] = bounds[1][j].max(v)
            }
            heights.push(span(z));
            points.push(p);
        }
        ensure!(
            (0..2).all(|j| bounds[1][j] - bounds[0][j] > 1e-6),
            "地图缺少有效范围"
        );
        let m = count(&mut lines)?;
        let mut faces = vec![];
        let mut types = vec![];
        for i in 0..m {
            let [t, flags, k, a, b, c] = fields(&mut lines).with_context(|| format!("面 #{i}"))?;
            flags.parse::<i32>()?;
            ensure!(k == "3", "面 #{i} 不是三角形");
            let ids = [a.parse()?, b.parse()?, c.parse()?];
            ensure!(ids.iter().all(|&j| j < n), "面 #{i} 顶点索引越界");
            types.push(span(t));
            faces.push(Face {
                terrain: t.parse()?,
                ids,
            });
        }
        ensure!(lines.next().is_none(), "地图尾部存在额外记录");
        Ok(Self {
            points,
            faces,
            places: vec![],
            bounds,
            raw,
            heights,
            types,
        })
    }
    pub fn center(&self, f: &Face) -> XY {
        let [a, b, c] = f.ids.map(|i| self.points[i]);
        [0, 1].map(|j| (a[j] + b[j] + c[j]) / 3.)
    }
    pub fn locate(&self, [x, y]: XY) -> Option<usize> {
        self.faces.iter().position(|f| {
            let [a, b, c] = f.ids.map(|i| self.points[i]);
            let cross =
                |a: Point, b: Point| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
            let s = [cross(a, b), cross(b, c), cross(c, a)];
            s.iter().sum::<f64>().abs() > 1e-12
                && (s.iter().all(|&v| v >= 0.) || s.iter().all(|&v| v <= 0.))
        })
    }
    pub fn inspect(&self) -> Value {
        let mut counts = BTreeMap::<_, usize>::new();
        for f in &self.faces {
            *counts.entry(f.terrain).or_default() += 1
        }
        let kinds: Vec<_> = counts
            .iter()
            .map(|(t, n)| json!({"terrain":t,"name":terrain(*t),"faces":n}))
            .collect();
        json!({"vertices":self.points.len(),"faces":self.faces.len(),"bounds":self.bounds,"places":self.places.len(),"types":kinds})
    }
    pub fn near(&self, at: XY, radius: f64) -> Result<Value> {
        ensure!(
            at.iter().all(|v| v.is_finite()) && radius.is_finite() && radius > 0.,
            "无效坐标或半径"
        );
        let hit = self.locate(at);
        let mut found: Vec<_> = self
            .faces
            .iter()
            .enumerate()
            .filter_map(|(id, f)| {
                let d = dist(self.center(f), at);
                (Some(id) == hit || d <= radius).then_some((id, d))
            })
            .collect();
        found.sort_by(|a, b| {
            (Some(a.0) != hit)
                .cmp(&(Some(b.0) != hit))
                .then_with(|| a.1.total_cmp(&b.1))
        });
        let faces: Vec<_> = found
            .iter()
            .take(100)
            .map(|&(id, _)| {
                let f = &self.faces[id];
                json!({
                    "id": id, "terrain": f.terrain, "name": terrain(f.terrain),
                    "center": self.center(f), "vertices": f.ids,
                    "xyz": f.ids.map(|i| self.points[i])
                })
            })
            .collect();
        let places: Vec<_> = self
            .places
            .iter()
            .filter(|p| dist(p.at, at) <= radius)
            .collect();
        Ok(
            json!({"at":at,"hit":hit,"places":places,"faces":faces,"total":found.len(),"truncated":found.len()>faces.len()}),
        )
    }
}
