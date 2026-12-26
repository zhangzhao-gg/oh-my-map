//! [INPUT]: 官网更新检查、运行锁、窗口图形设备、各平台折页图标、可选的命令行地图与立体视图、文件选择、拖放与地图视口的导航请求
//! [OUTPUT]: 单个原生窗口中的启动页、最近打开、本体路径、异步载入与直接验收
//! [POS]: 桌面入口，管理地图会话与本机记录，地图写入仍需用户在 viewer 确认
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod contours;
mod home;
mod local;
#[cfg(test)]
#[path = "../tests/launcher.rs"]
mod tests;
pub use local::{current, remember_game, saved_game};

use crate::{
    analysis::route::Query,
    viewer::{App, Navigation, controls::setup},
    world::World,
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::{self as eg, Context, Key, Modifiers};
use home::{Action, Home};
use local::{Local, Session};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Clone)]
pub struct Target {
    pub dir: PathBuf,
    pub draft: bool,
    pub terrain: bool,
    pub focus: Option<String>,
    pub query: Option<Query>,
}
impl Target {
    fn load(self, ctx: &Context) -> Result<App> {
        let w = World::load(&self.dir).context("无法读取地图，请检查 MOD 目录中的文件")?;
        let mut app = App::load(ctx, self.dir, w, self.draft, self.focus, self.query)?;
        if self.terrain {
            app.open_terrain()
        }
        Ok(app)
    }
}
pub fn choose() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("选择含 map.txt 的 MOD 目录")
        .pick_folder()
}
fn resolve(input: &Path) -> Result<PathBuf> {
    let path = input
        .canonicalize()
        .context("找不到该目录，请重新选择 MOD")?;
    let dir = if path.is_file() {
        ensure!(
            path.file_name()
                .is_some_and(|v| v.eq_ignore_ascii_case("map.txt")),
            "请拖入 MOD 文件夹或 map.txt"
        );
        path.parent().context("无法确定 MOD 文件夹")?
    } else {
        &path
    };
    ensure!(
        dir.join("map.txt").is_file(),
        "这个文件夹没有 map.txt，请选择 MOD 根目录"
    );
    Ok(dir.to_owned())
}
struct Loading {
    title: String,
    ready: Receiver<Result<App>>,
}
impl Loading {
    fn start(ctx: &Context, input: PathBuf) -> Result<Self> {
        let title = home::title(&input);
        let ctx = ctx.clone();
        let (send, ready) = mpsc::channel();
        std::thread::Builder::new()
            .name("map-loader".into())
            .spawn(move || {
                let result = resolve(&input).and_then(|dir| {
                    Target {
                        dir,
                        draft: false,
                        terrain: false,
                        focus: None,
                        query: None,
                    }
                    .load(&ctx)
                });
                let _ = send.send(result);
                ctx.request_repaint();
            })?;
        Ok(Self { title, ready })
    }
    fn poll(&self) -> Option<Result<App>> {
        match self.ready.try_recv() {
            Ok(map) => Some(map),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(anyhow::anyhow!("载入中断，请重新打开地图")))
            }
        }
    }
}

struct Desktop {
    home: Home,
    local: Local,
    map: Option<App>,
    loading: Option<Loading>,
    session: Option<Session>,
}
impl Desktop {
    fn new(ctx: &Context, local: Local, initial: Option<Target>) -> Result<Self> {
        setup(ctx);
        let mut desktop = Self {
            home: Home::default(),
            local,
            map: None,
            loading: None,
            session: None,
        };
        if let Some(target) = initial {
            desktop.enter(target.load(ctx)?);
        }
        Ok(desktop)
    }
    fn finish(&mut self, result: Result<App>) {
        self.loading = None;
        match result {
            Ok(app) => self.enter(app),
            Err(e) => {
                self.bind();
                self.error(e)
            }
        }
    }
    fn enter(&mut self, mut app: App) {
        if let Err(e) = self.local.remember(&app.dir) {
            app.message(format!("无法保存最近记录 · {e}"));
        }
        self.map = Some(app);
        self.home = Home::default();
        self.bind();
    }
    fn bind(&mut self) {
        let Some(app) = &mut self.map else { return };
        self.session = self.local.session().ok();
        if self.session.is_none() {
            app.message("无法同步窗口，复制地图内的提示词可传递 MOD 路径");
        }
        self.publish();
    }
    fn publish(&mut self) {
        let Some(app) = &mut self.map else { return };
        if let Some(session) = &mut self.session
            && session.publish(app.current()).is_err()
        {
            self.session = None;
            app.message("无法同步窗口，复制地图内的提示词可传递 MOD 路径");
        }
    }
    fn leave(&mut self, ctx: &Context) {
        self.session = None;
        self.map = None;
        self.home = Home::default();
        ctx.memory_mut(|m| m.surrender_focus("map-search".into()));
        ctx.request_repaint();
    }
    fn error(&mut self, e: anyhow::Error) {
        if let Some(map) = &mut self.map {
            map.message(e.to_string())
        } else {
            self.home.error = Some(e)
        }
    }
    fn handle(&mut self, ctx: &Context, action: Action) -> Result<()> {
        let input = match action {
            Action::Open(dir) => dir,
            Action::Choose => {
                let Some(dir) = choose() else {
                    return Ok(());
                };
                dir
            }
            Action::Forget(dir) => {
                self.local.forget(&dir)?;
                self.home.refresh(&self.local);
                self.home.error = None;
                return Ok(());
            }
        };
        self.loading = Some(Loading::start(ctx, input)?);
        // ---- 切换期间撤下旧地图，失败后再恢复它的窗口记录 ----
        self.session = None;
        Ok(())
    }
    fn page(&mut self, ctx: &Context) -> Option<Action> {
        if let Some(map) = &mut self.map {
            let nav = map.show(ctx);
            self.publish();
            match nav {
                Some(Navigation::Home) => {
                    self.leave(ctx);
                    None
                }
                Some(Navigation::Choose) => Some(Action::Choose),
                None => None,
            }
        } else {
            self.home.show(ctx, &mut self.local, None)
        }
    }
    fn navigate(&mut self, ctx: &Context, action: Option<Action>) -> Result<()> {
        if self.map.as_ref().is_some_and(|app| !app.can_switch()) {
            return Ok(());
        }
        let paths = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        ensure!(paths.len() <= 1, "每次只能打开一个 MOD");
        let action = if let Some(path) = paths.into_iter().next() {
            Some(Action::Open(path))
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            Some(Action::Choose)
        } else {
            action
        };
        if let Some(next) = action {
            ctx.request_repaint();
            self.handle(ctx, next)?;
        }
        Ok(())
    }
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if let Some(done) = self.loading.as_ref().and_then(Loading::poll) {
            self.finish(done);
        }
        if let Some(task) = &self.loading {
            self.home.show(ctx, &mut self.local, Some(&task.title));
            return;
        }
        if let Some(app) = &mut self.map {
            app.attach_device(frame.wgpu_render_state());
        }
        let action = self.page(ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty())
            && self.map.as_ref().is_none_or(App::can_switch)
        {
            let layer = ctx.layer_painter(eg::LayerId::new(eg::Order::Tooltip, "mod-drop".into()));
            layer.rect_stroke(
                ctx.content_rect().shrink(10.),
                14,
                eg::Stroke::new(2., crate::viewer::controls::GOLD),
                eg::StrokeKind::Inside,
            );
        }
        if let Err(e) = self.navigate(ctx, action) {
            self.error(e);
            ctx.request_repaint();
        }
    }
}
pub fn open(initial: Option<Target>) -> Result<()> {
    let _guard = crate::update::desktop()?;
    if std::env::var_os("OH_MY_MAP_SOFTWARE").is_none_or(|v| v != "1") {
        match window(initial.clone(), eframe::Renderer::Wgpu) {
            Ok(()) => return Ok(()),
            Err(eframe::Error::Wgpu(_)) => {}
            Err(e) => anyhow::bail!("{e}"),
        }
    }
    window(initial, eframe::Renderer::Glow).map_err(|e| anyhow::anyhow!("{e}"))
}
fn window_options(renderer: eframe::Renderer) -> eframe::NativeOptions {
    let viewport = eg::ViewportBuilder::default()
        .with_inner_size([1320., 820.])
        .with_min_inner_size([820., 540.])
        .with_drag_and_drop(true);
    // ---- 显式传空图标，让 macOS 保留应用包图标。省略时 eframe 会用白色 e 覆盖它。----
    #[cfg(target_os = "macos")]
    let viewport = viewport.with_icon(eg::IconData::default());
    #[cfg(not(target_os = "macos"))]
    let viewport = viewport.with_icon(
        eframe::icon_data::from_png_bytes(include_bytes!("../../tools/map.png"))
            .expect("内置地图图标"),
    );

    eframe::NativeOptions {
        renderer,
        viewport,
        ..Default::default()
    }
}
fn window(initial: Option<Target>, renderer: eframe::Renderer) -> eframe::Result {
    eframe::run_native(
        "oh-my-map",
        window_options(renderer),
        Box::new(move |cc| {
            Ok(Box::new(Desktop::new(
                &cc.egui_ctx,
                Local::load(),
                initial,
            )?))
        }),
    )
}
