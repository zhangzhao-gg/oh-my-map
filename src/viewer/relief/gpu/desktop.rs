//! [INPUT]: eframe 设备、当前 MOD 路径、图标请求和原图或草稿
//! [OUTPUT]: 异步装配地图资源，向 egui 提供原生纹理与地点模型半径
//! [POS]: 绑定单个窗口的 GPU 生命周期，换图后丢弃旧任务返回值
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{Renderer, Scene, Target, View};
use crate::world::{
    World,
    assets::{Library, Request},
};
use anyhow::Result;
use eframe::{
    egui::{Context, TextureId},
    egui_wgpu::RenderState,
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub struct Desktop {
    state: Option<RenderState>,
    gpu: Option<Box<Renderer>>,
    loading: Option<Receiver<Library>>,
    library: Library,
    loaded: bool,
    pub game: Option<PathBuf>,
    pub error: Option<String>,
}

impl Desktop {
    pub fn attach(&mut self, state: Option<&RenderState>) {
        if self.state.is_none() {
            self.state = state.cloned();
        }
    }
    pub fn reset(&mut self, game: Option<PathBuf>) {
        *self = Self {
            state: self.state.take(),
            game,
            ..Default::default()
        };
    }
    pub fn ready(&self) -> bool {
        self.gpu.is_some()
    }
    pub fn prepare(&mut self, ctx: &Context, path: &Path, w: &World, models: bool) -> bool {
        if self.state.is_none() || self.error.is_some() {
            return false;
        }
        match self.update(ctx, path, w, models) {
            Ok(changed) => changed,
            Err(e) => {
                self.fail(e);
                true
            }
        }
    }
    pub fn fail(&mut self, err: anyhow::Error) {
        self.error = Some(format!("{err:#}"));
        self.gpu = None;
        self.loading = None;
    }
    fn update(&mut self, ctx: &Context, path: &Path, w: &World, models: bool) -> Result<bool> {
        let state = self.state.as_ref().unwrap();
        let mut changed = false;
        let renderer = match &mut self.gpu {
            Some(r) => r,
            slot => {
                changed = true;
                slot.insert(Box::new(Renderer::new(
                    &state.device,
                    &state.queue,
                    &state.adapter,
                    &self.library,
                )?))
            }
        };
        if !self.loaded && models && self.loading.is_none() {
            let req = Request::new(
                path.to_owned(),
                self.game.clone().or_else(crate::game_dir),
                w,
            );
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name("brf-map".into())
                .spawn(move || {
                    if tx.send(Library::load(req)).is_ok() {
                        ctx.request_repaint();
                    }
                })?;
            self.loading = Some(rx);
        }
        if let Some(rx) = &self.loading {
            let library = match rx.try_recv() {
                Ok(lib) => lib,
                Err(TryRecvError::Empty) => return Ok(changed),
                Err(TryRecvError::Disconnected) => anyhow::bail!("地图资源读取中断"),
            };
            renderer.load_models(&library)?;
            self.library = library;
            self.loading = None;
            self.loaded = true;
            changed = true;
        }
        Ok(changed)
    }
    pub fn info(&self, screen: Option<&Screen>) -> Value {
        let mut info = json!({"backend":if self.ready(){"gpu"}else{"cpu"},
            "device":self.gpu.as_ref().map(|r|&r.backend),
            "loading":self.loading.is_some(),"error":self.error,
            "game":self.library.game.as_ref().or(self.game.as_ref())});
        if self.loaded
            && let Some(screen) = screen
        {
            info["assets"] = screen.scene.summary.clone();
        }
        info
    }
    pub fn draw(
        &mut self,
        w: &World,
        view: View,
        previous: Option<Box<Screen>>,
    ) -> Result<Box<Screen>> {
        let state = self.state.as_ref().unwrap();
        let r = self.gpu.as_mut().unwrap();
        let mut screen = match previous {
            Some(screen) => screen,
            None => Box::new(Screen::new(state, r, view, w, &self.library)?),
        };
        if view.size != screen.target.size {
            let target = Target::new(r, view.size)?;
            state
                .renderer
                .write()
                .update_egui_texture_from_wgpu_texture(
                    &state.device,
                    &target.view,
                    wgpu::FilterMode::Linear,
                    screen.id,
                );
            screen.target = target;
        }
        r.paint(&screen.scene, view, &screen.target);
        Ok(screen)
    }
}

pub struct Screen {
    state: RenderState,
    scene: Scene,
    target: Target,
    pub id: TextureId,
}
impl Screen {
    pub fn site_radius(&self, id: &str) -> Option<f32> {
        self.scene.footprints.get(id).copied()
    }

    fn new(
        state: &RenderState,
        r: &Renderer,
        view: View,
        w: &World,
        lib: &Library,
    ) -> Result<Self> {
        let target = Target::new(r, view.size)?;
        let scene = Scene::new(r, w, lib);
        let id = state.renderer.write().register_native_texture(
            &state.device,
            &target.view,
            wgpu::FilterMode::Linear,
        );
        Ok(Self {
            state: state.clone(),
            scene,
            target,
            id,
        })
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.state.renderer.write().free_texture(&self.id);
    }
}
