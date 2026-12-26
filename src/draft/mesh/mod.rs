//! [INPUT]: 选区多边形、特征线、定宽或逐点变宽的河道、锚点、近远点距、原图与保护掩模
//! [OUTPUT]: 网格测量和已通过缝合与三角形检查的局部地形，附质量报告
//! [POS]: 草稿内存操作，所有文件变更仍经过 world 与 storage
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod patch;
mod quality;
mod sample;
mod shape;
mod triangulate;
use super::{channel::Channel, geometry as geo};
use crate::world::{Point, Role, World, XY, dist, grid::cross, terrain, xy};
use anyhow::{Result, ensure};
use patch::Patch;
pub use quality::Report;
use serde::{Deserialize, Serialize};

type Edge = [usize; 2];
fn edge(a: usize, b: usize) -> Edge {
    [a.min(b), a.max(b)]
}
fn edges([a, b, c]: [usize; 3]) -> [Edge; 3] {
    [edge(a, b), edge(b, c), edge(c, a)]
}
const LIMIT: usize = 16384;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    polygon: Vec<XY>,
    spacing: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    outer_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    anchors: Vec<Point>,
    #[serde(default)]
    lines: Vec<Line>,
    #[serde(default)]
    resample: bool,
    base: Option<f64>,
    blend: Option<f64>,
    cover: Option<Cover>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Line {
    kind: Kind,
    path: Vec<Point>,
    width: Option<Width>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(untagged)]
enum Width {
    Fixed(f64),
    Along(Vec<f64>),
}

impl Width {
    fn at(&self, index: usize) -> f64 {
        match self {
            Self::Fixed(w) => *w,
            Self::Along(widths) => widths[index],
        }
    }
}

impl Line {
    fn check_width(&self, index: usize) -> Result<()> {
        if self.kind == Kind::River {
            ensure!(
                self.width.is_some(),
                "河流特征线 #{index} 需要指定全宽 width"
            );
        }
        let valid = match &self.width {
            None => true,
            Some(Width::Fixed(w)) => self.kind != Kind::Edge && positive(*w),
            Some(Width::Along(widths)) => {
                ensure!(
                    self.kind == Kind::River && widths.len() == self.path.len(),
                    "特征线 #{index} 只有 river 支持宽度数组，数量须与河心控制点相同"
                );
                widths.iter().copied().all(positive)
            }
        };
        ensure!(valid, "特征线 #{index} 的 width 无效，edge 不使用宽度");
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Ridge,
    Valley,
    River,
    Edge,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Cover {
    ground: u32,
    #[serde(default)]
    bands: Vec<Band>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Band {
    above: f64,
    terrain: u32,
}

fn positive(n: f64) -> bool {
    n.is_finite() && (0.0001..=1e7).contains(&n)
}
fn known_land(w: &World, t: u32) -> bool {
    t < 256
        && !matches!(t, 0 | 7 | 8)
        && terrain(t) != "未知"
        && matches!(w.rules.role(t), Role::Ground | Role::Blocked)
        && !w.rules.protected.contains(&t)
}
impl Spec {
    pub fn label(&self) -> String {
        format!(
            "重布网格 · {} 条特征线 · 点距 {}",
            self.lines.len(),
            self.spacing
        )
    }
    fn check(&self, w: &World) -> Result<()> {
        ensure!(
            positive(self.spacing) && self.blend.is_none_or(positive),
            "spacing 与 blend 范围为 0.0001–10000000"
        );
        ensure!(self.base.is_none_or(|z| z.abs() <= 1e7), "基准高度超出范围");
        if let Some(outer) = self.outer_spacing {
            ensure!(
                positive(outer)
                    && (self.spacing..=4. * self.spacing).contains(&outer)
                    && !(self.lines.is_empty() && self.anchors.is_empty()),
                "outer_spacing 需要特征线或锚点，大小应为 spacing 的 1–4 倍"
            );
        }
        ensure!(
            self.lines.len() <= 64
                && self.anchors.len() + self.lines.iter().map(|l| l.path.len()).sum::<usize>()
                    <= 512,
            "最多 64 条特征线、512 个控制点（含锚点）"
        );
        ensure!(
            self.anchors
                .iter()
                .all(|&p| p[2].abs() <= 1e7 && w.locate(xy(p)).is_some()),
            "锚点超出地图或高度范围"
        );
        for (index, l) in self.lines.iter().enumerate() {
            l.check_width(index + 1)?;
            if l.kind == Kind::River {
                ensure!(
                    matches!(w.rules.role(8), Role::Blocked | Role::Ground)
                        && !w.rules.protected.contains(&8),
                    "请核对当前 MOD 的河流地形 8 与保护规则"
                );
            }
            ensure!(
                l.path.iter().all(|p| p[2].abs() <= 1e7),
                "控制点高度超出范围"
            );
            let path: Vec<_> = l.path.iter().copied().map(xy).collect();
            geo::valid_line(w, &path, self.spacing, &[])?;
        }
        if let Some(c) = &self.cover {
            ensure!(
                c.bands.len() <= 32 && c.bands.windows(2).all(|p| p[0].above < p[1].above),
                "cover.bands 最多 32 项，above 须严格递增"
            );
            for t in std::iter::once(c.ground).chain(c.bands.iter().map(|b| b.terrain)) {
                ensure!(known_land(w, t), "cover 只能指定普通陆地地形，禁止 {t}");
            }
        }
        Ok(())
    }

    fn channels(&self, w: &World, p: &Patch) -> Result<Vec<Channel>> {
        let mut out = Vec::new();
        for line in self.lines.iter().filter(|l| l.kind == Kind::River) {
            let width = line.width.as_ref().unwrap();
            let widths: Vec<_> = (0..line.path.len()).map(|i| width.at(i)).collect();
            let c = Channel::new(&line.path, &widths)?;
            ensure!(
                c.outline.iter().all(|&pt| p.contains(w, pt))
                    && !p
                        .boundary
                        .iter()
                        .any(|&[a, b]| c.intersects(xy(w.points[a]), xy(w.points[b])))
                    && !p.fixed.iter().any(|&i| c.contains(xy(w.points[i]))),
                "河道接触选区边界或保护区，请向内移动、缩窄河道或调整范围"
            );
            ensure!(
                !out.iter().any(|other| c.overlaps(other)),
                "河道之间有交叠，请先分开两岸"
            );
            out.push(c);
        }
        Ok(out)
    }
}

pub fn survey(
    w: &World,
    poly: &[XY],
    protected: &[bool],
    locked: &[bool],
    edges: bool,
) -> Result<serde_json::Value> {
    Ok(Patch::select(w, poly, true, protected, locked)?.survey(w, poly, edges))
}

// ---- 原网格只读到候选验证完成，失败时不留下半张新地图 ----
pub fn rebuild(w: &mut World, s: &Spec, protected: &[bool], locked: &[bool]) -> Result<Report> {
    s.check(w)?;
    let patch = Patch::select(w, &s.polygon, s.cover.is_none(), protected, locked)?;
    let channels = s.channels(w, &patch)?;
    let mut layout = sample::distribute(w, s, &patch, &channels)?;
    let triangles = triangulate::build(w, &patch, &mut layout)?;
    shape::sculpt(w, s, &patch, &mut layout, &channels)?;
    let faces = triangulate::assign(w, s, &patch, &layout.points, triangles, &channels)?;
    let report = quality::verify(w, &patch, &layout, &faces, &channels)?;
    w.points = layout.points;
    for (k, f) in patch.faces.iter().copied().zip(faces.iter()) {
        w.faces[k] = f.clone();
    }
    w.faces.extend(faces.into_iter().skip(patch.faces.len()));
    let previous = w.grid.clone();
    w.rebuild();
    ensure!(
        previous.degenerate == w.grid.degenerate
            && previous.non_manifold == w.grid.non_manifold
            && previous.boundary == w.grid.boundary,
        "网格的退化面、非流形边或边界数量发生了变化"
    );
    Ok(report)
}
