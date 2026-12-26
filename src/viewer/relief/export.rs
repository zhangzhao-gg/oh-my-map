//! [INPUT]: Agent 给出的镜头或当前窗口、原图、历史版本、草稿或独立请求及采样像素
//! [OUTPUT]: 自动覆盖原图和候选高度的机位、离屏 PNG、模型来源和可见地表坐标
//! [POS]: 复用桌面立体视图，拒绝覆盖任何已有文件
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{
    gpu::{Renderer, Scene, Target},
    render::{Buffer, View, draw},
};
use crate::world::assets::{Library, Request};
use crate::{draft::Plan, world::World};
use anyhow::{Context, Result, ensure};
use eframe::egui::ColorImage;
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
    #[command(flatten)]
    options: Options,
    #[arg(long)]
    wire: bool,
    /// 新 PNG 文件，不覆盖已有内容
    #[arg(long)]
    out: PathBuf,
}

#[derive(clap::Args)]
pub(super) struct Options {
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
    /// 隐藏地点模型和树木，跳过 BRF 目录读取
    #[arg(long)]
    pub terrain_only: bool,
    /// 自动使用显卡，显卡不可用时回退到软件地形
    #[arg(long, value_enum, default_value_t=Backend::Auto)]
    pub backend: Backend,
}

#[derive(Clone, Copy, clap::ValueEnum, PartialEq)]
pub(super) enum Backend {
    Auto,
    Gpu,
    Cpu,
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
        let plan = proposal.as_ref().or(saved.as_ref());
        let mut view = self.options.view(base, plan)?;
        view.wire = self.wire;
        self.write(
            dir,
            base,
            plan,
            view,
            crate::game_dir(),
            self.options.backend,
        )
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
        let history = state["view"] == "history";
        ensure!(draft || !require_draft, "窗口未显示当前草稿");
        let plan = if history {
            let id = state["history_revision"]
                .as_str()
                .context("窗口未提供历史版本")?;
            Some(crate::draft::historical(dir, base, id)?)
        } else if draft {
            let plan = crate::draft::current(dir, base)?;
            ensure!(
                state["draft_revision"] == plan.revision,
                "窗口尚未刷新到最新草稿"
            );
            Some(plan)
        } else {
            None
        };
        let mut view: View = serde_json::from_value(state["camera"].clone())?;
        view.wire |= self.wire;
        view.terrain_only |= self.options.terrain_only;
        let game = crate::GAME
            .get()
            .cloned()
            .or_else(|| state["rendering"]["game"].as_str().map(PathBuf::from))
            .or_else(crate::game_dir);
        let backend = match self.options.backend {
            Backend::Auto
                if state["rendering"]["backend"] == "cpu" && state["camera"]["mode"] == "3d" =>
            {
                Backend::Cpu
            }
            other => other,
        };
        let mut result = self.write(dir, base, proposal.or(plan.as_ref()), view, game, backend)?;
        if history && proposal.is_none() {
            result["source"] = json!("history");
        }
        Ok(result)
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
            let surface = at.and_then(|p| w.surface(p));
            let id = surface.map(|(i, _)| i);
            out.push(
                json!({"pixel":[x,y],"xy":at, "height":surface.map(|(_,z)|z),
                "face":id,"terrain":id.map(|i| w.faces[i].terrain),"name":id.map(|i|w.label(i))}),
            );
        }
        Ok(out)
    }
    fn write(
        &self,
        dir: &Path,
        base: &World,
        plan: Option<&Plan>,
        view: View,
        game: Option<PathBuf>,
        backend: Backend,
    ) -> Result<Value> {
        ensure!(
            self.out
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("png")),
            "--out 请使用新 .png 路径"
        );
        ensure!(!self.out.try_exists()?, "目标文件已存在");
        validate(view)?;
        let w = plan.map_or(base, |p| &p.world);
        let mut session = Session::new(dir, game, base, view, backend)?;
        let mut capture = session.prepare(w);
        let (image, depth) = capture.draw(view)?;
        let samples = self.samples(w, &depth)?;
        save_png(&self.out, &image)?;
        let source = match (self.request.is_some(), plan) {
            (true, _) => "proposal",
            (_, Some(_)) => "draft",
            (_, None) => "original",
        };
        Ok(
            json!({"out":self.out,"source":source,"view":view,"samples":samples,"rendering":capture.info,"pick_surface":"terrain",
            "blocked":plan.is_some_and(|p| p.risk.blocked()),
            "revision":plan.map(|p|&p.revision),"base":base.fingerprint()}),
        )
    }
}

impl Options {
    pub fn view(&self, base: &World, plan: Option<&Plan>) -> Result<View> {
        let w = plan.map_or(base, |p| &p.world);
        let bounds = plan.map_or(w.bounds, |p| p.bounds);
        let center = match &self.focus {
            Some(target) => w.point(target)?,
            None => super::super::canvas::midpoint(bounds),
        };
        let mut view = View {
            center,
            z: base.height(center).unwrap_or(0.),
            span: self.span.unwrap_or_else(|| {
                if self.focus.as_ref().is_some_and(|s| w.resolve(s).is_ok()) {
                    super::super::canvas::SITE_SPAN
                } else {
                    80.
                }
            }),
            yaw: self.yaw,
            tilt: self.tilt,
            size: [self.width, self.height],
            wire: false,
            terrain_only: self.terrain_only,
        };
        validate(view)?;
        if self.span.is_none() && self.focus.is_none() {
            view.span = fit_span(view, base, plan, bounds);
            validate(view)?;
        }
        Ok(view)
    }
}

// ---- 俯视与斜视共用取景。旋转后最远的角和原图上方的新山峰都留在画内 ----
fn fit_span(view: View, base: &World, plan: Option<&Plan>, [lo, hi]: [crate::world::XY; 2]) -> f64 {
    let aspect = view.size[0] as f64 / view.size[1] as f64;
    let [x, y] = [0, 1].map(|i| hi[i] - lo[i]);
    let mut span = x.max(y * aspect).max(10.);
    let lens = View {
        size: [2, 2],
        span: 2.,
        ..view
    }
    .lens();
    let mut include = |p| {
        let [u, v, _] = lens.project(p);
        span = span.max(2. * ((u as f64 - 1.).abs().max((v as f64 - 1.).abs() * aspect)));
    };
    if let Some(plan) = plan {
        for w in [base, &plan.world] {
            let corners = plan
                .faces
                .iter()
                .filter_map(|&i| w.faces.get(i))
                .flat_map(|f| f.ids);
            for i in corners.chain(plan.vertices.iter().copied()) {
                if let Some(&p) = w.points.get(i) {
                    include(p);
                }
            }
            for &i in &plan.sites {
                let [x, y] = w.places[i].at;
                include([x, y, w.height([x, y]).unwrap_or(0.)]);
            }
        }
    } else {
        base.points.iter().copied().for_each(include);
    }
    span * 1.16
}

pub(super) fn validate(view: View) -> Result<()> {
    let [width, height] = view.size;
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
    Ok(())
}

fn save_png(out: &Path, image: &ColorImage) -> Result<()> {
    stage_png(parent(out), image)?
        .persist_noclobber(out)
        .context("无法保存 PNG，请选择可写且不存在的文件路径")?;
    Ok(())
}

pub(super) fn parent(out: &Path) -> &Path {
    out.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub(super) fn stage_png(parent: &Path, image: &ColorImage) -> Result<tempfile::NamedTempFile> {
    let [width, height] = image.size;
    let data: Vec<_> = image
        .pixels
        .iter()
        .flat_map(|c| [c.r(), c.g(), c.b()])
        .collect();
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut encoder = png::Encoder::new(file.as_file_mut(), width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png = encoder.write_header()?;
        png.write_image_data(&data)?;
        png.finish()?;
    }
    Ok(file)
}

pub(super) struct Session {
    gpu: Option<Renderer>,
    library: Library,
    failure: Option<String>,
}
pub(super) struct Capture<'a> {
    gpu: Option<(&'a mut Renderer, Scene)>,
    w: &'a World,
    pub info: Value,
}
impl Session {
    pub fn new(
        dir: &Path,
        game: Option<PathBuf>,
        base: &World,
        view: View,
        backend: Backend,
    ) -> Result<Self> {
        let library = if view.terrain_only || view.wire || backend == Backend::Cpu {
            Library::default()
        } else {
            Library::load(Request::new(dir.to_owned(), game, base))
        };
        let (gpu, failure) = match backend {
            Backend::Cpu => (None, None),
            _ => match Renderer::offscreen(&library) {
                Ok(device) => (Some(device), None),
                Err(e) if backend == Backend::Auto => (None, Some(format!("{e:#}"))),
                Err(e) => return Err(e),
            },
        };
        Ok(Self {
            gpu,
            library,
            failure,
        })
    }

    pub fn prepare<'a>(&'a mut self, w: &'a World) -> Capture<'a> {
        let gpu = self.gpu.as_mut().map(|r| {
            let scene = Scene::new(r, w, &self.library);
            (r, scene)
        });
        let info = match &gpu {
            Some((r, scene)) => json!({"backend":"gpu","device":r.backend,"assets":scene.summary}),
            None => json!({"backend":"cpu","terrain_only":true,"fallback":self.failure}),
        };
        Capture { gpu, w, info }
    }
}
impl Capture<'_> {
    pub fn draw(&mut self, view: View) -> Result<(ColorImage, Buffer)> {
        let Some((r, scene)) = &mut self.gpu else {
            return Ok(draw(self.w, view));
        };
        let target = Target::new(r, view.size)?;
        r.paint(scene, view, &target);
        let depth = Buffer::projected(self.w, view);
        Ok((target.read(r)?, depth))
    }
}
