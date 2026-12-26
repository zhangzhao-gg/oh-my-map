//! [INPUT]: Agent 给出的镜头或当前窗口、原图、草稿或独立请求及采样像素
//! [OUTPUT]: 无界面的地形 PNG、机位、渲染版本和可见表面坐标
//! [POS]: 复用桌面立体视图，拒绝覆盖任何已有文件
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::render::{Buffer, View, draw};
use crate::{draft::Plan, world::World};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Render {
    /// 从唯一匹配的窗口复现地图版本和机位，不包含浮层
    #[arg(long,conflicts_with_all=["span","focus","yaw","tilt","width","height"])]
    window: bool,
    /// 用完整请求试绘，不写入、不叠加当前草稿
    #[arg(long, conflicts_with = "draft")]
    request: Option<String>,
    /// 查询输出图中像素对应的世界坐标，传入 [[列,行],...]，左上角从 0 开始
    #[arg(long)]
    pixels: Option<String>,
    /// 地点、ID 或 x,y，草稿默认取改动中心
    #[arg(long, allow_hyphen_values = true)]
    focus: Option<String>,
    /// 画面宽度对应的世界距离
    #[arg(long)]
    span: Option<f64>,
    #[arg(long, default_value_t = 16., allow_negative_numbers = true)]
    yaw: f64,
    /// 从正上方转向地平线的角度，0–78
    #[arg(long, default_value_t = 56.)]
    tilt: f64,
    #[arg(long, default_value_t = 1440)]
    width: usize,
    #[arg(long, default_value_t = 860)]
    height: usize,
    #[arg(long)]
    wire: bool,
    /// 新 PNG 文件，不覆盖已有内容
    #[arg(long)]
    out: PathBuf,
}

impl Render {
    pub fn render(&self, dir: &Path, base: &World, use_draft: bool) -> Result<Value> {
        ensure!(
            !use_draft || self.request.is_none(),
            "--draft 查看已保存的草稿，--request 试绘独立候选，请二选一"
        );
        let proposal = self
            .request
            .as_deref()
            .map(|r| crate::draft::preview(base, &crate::request_text(r)?))
            .transpose()?;
        if self.window {
            return self.window_view(dir, base, use_draft, proposal.as_ref());
        }
        let saved = use_draft
            .then(|| crate::draft::current(dir, base))
            .transpose()?;
        self.save(base, proposal.as_ref().or(saved.as_ref()))
    }
    fn window_view(
        &self,
        dir: &Path,
        base: &World,
        require_draft: bool,
        proposal: Option<&Plan>,
    ) -> Result<Value> {
        let state = crate::launcher::current(Some(dir))?;
        ensure!(
            state["status"] == "open",
            "需要且只能有一个打开此 MOD 的窗口"
        );
        ensure!(
            state["needs_review"] == false && state["base"] == base.fingerprint(),
            "窗口与磁盘版本不同或需要刷新，请核对地图"
        );
        let draft = state["view"] == "draft";
        ensure!(draft || !require_draft, "窗口正在查看原图");
        let plan = draft
            .then(|| crate::draft::current(dir, base))
            .transpose()?;
        if let Some(p) = &plan {
            ensure!(
                state["draft_revision"] == p.revision,
                "窗口尚未刷新到最新草稿"
            );
        }
        let mut view: View = serde_json::from_value(state["camera"].clone())?;
        view.wire |= self.wire;
        self.write(base, proposal.or(plan.as_ref()), view)
    }
    fn save(&self, base: &World, plan: Option<&Plan>) -> Result<Value> {
        let w = plan.map_or(base, |p| &p.world);
        let bounds = plan.map_or(w.bounds, |p| p.bounds);
        let center = match &self.focus {
            Some(target) => w.point(target)?,
            None => super::super::canvas::midpoint(bounds),
        };
        let span = self.span.unwrap_or_else(|| {
            if self.focus.is_some() {
                return 80.;
            }
            let [x, y] = [0, 1].map(|i| bounds[1][i] - bounds[0][i]);
            x.max(y * self.width as f64 / self.height as f64).max(10.) * 1.22
        });
        let view = View {
            center,
            z: base.height(center).unwrap_or(0.),
            span,
            yaw: self.yaw,
            tilt: self.tilt,
            size: [self.width, self.height],
            wire: self.wire,
        };
        self.write(base, plan, view)
    }
    fn samples(&self, w: &World, depth: &Buffer) -> Result<Vec<Value>> {
        let pixels: Vec<[usize; 2]> = serde_json::from_str(self.pixels.as_deref().unwrap_or("[]"))
            .context("--pixels 需要二维像素坐标数组")?;
        ensure!(pixels.len() <= 512, "每张图最多查询 512 个像素");
        let [width, height] = depth.lens.view.size;
        let mut out = Vec::with_capacity(pixels.len());
        for [x, y] in pixels {
            ensure!(x < width && y < height, "像素 [{x},{y}] 超出画面");
            let at = depth.pick(x as f32, y as f32);
            let id = at.and_then(|p| w.locate(p));
            out.push(
                json!({"pixel":[x,y],"xy":at, "height":at.and_then(|p| w.height(p)),
                "face":id,"terrain":id.map(|i| w.faces[i].terrain),"name":id.map(|i|w.label(i))}),
            );
        }
        Ok(out)
    }
    fn write(&self, base: &World, plan: Option<&Plan>, view: View) -> Result<Value> {
        let [width, height] = view.size;
        ensure!(
            self.out
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("png")),
            "--out 请使用新 .png 路径"
        );
        ensure!(
            (128..=4096).contains(&width)
                && (128..=4096).contains(&height)
                && width * height <= 9_000_000,
            "出图宽高需在 128–4096，最多 900 万像素"
        );
        ensure!(
            (0.0..=78.).contains(&view.tilt) && view.yaw.is_finite(),
            "tilt 范围为 0–78 度，yaw 须为有限角度"
        );
        ensure!(
            (0.001..=1e8).contains(&view.span)
                && view.center.iter().all(|x| x.abs() <= 1e9)
                && view.z.abs() <= 1e7,
            "镜头范围无效"
        );
        let w = plan.map_or(base, |p| &p.world);
        let (image, depth) = draw(w, view);
        let samples = self.samples(w, &depth)?;
        let data: Vec<_> = image
            .pixels
            .iter()
            .flat_map(|c| [c.r(), c.g(), c.b()])
            .collect();
        let parent = self
            .out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        {
            let mut encoder = png::Encoder::new(file.as_file_mut(), width as u32, height as u32);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut png = encoder.write_header()?;
            png.write_image_data(&data)?;
            png.finish()?;
        }
        file.persist_noclobber(&self.out)
            .context("无法保存 PNG，请选择可写且不存在的文件路径")?;
        let source = match (self.request.is_some(), plan) {
            (true, _) => "proposal",
            (_, Some(_)) => "draft",
            (_, None) => "original",
        };
        Ok(
            json!({"out":self.out,"source":source,"view":view,"samples":samples,
            "blocked":plan.is_some_and(|p| p.risk.blocked()),
            "revision":plan.map(|p|&p.revision),"base":base.fingerprint()}),
        )
    }
}
