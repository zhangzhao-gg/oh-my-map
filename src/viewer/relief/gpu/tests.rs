//! [INPUT]: 合成交叠面、软件渲染结果与可选本地 MOD
//! [OUTPUT]: 像素遮挡、深度、奇数宽度 GPU 读回及热帧耗时断言
//! [POS]: 默认在无显示器的环境也可执行，显卡和本地性能用例按需运行
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{
    super::render::{Buffer, View, draw},
    Library, Renderer, Scene, Target,
};
use crate::world::{World, assets::Request};
use std::{path::PathBuf, time::Instant};

fn folded() -> World {
    World::parse(
        "6\n0 0 0\n8 0 0\n4 7 0\n0 0 1\n8 0 1\n4 7 1\n2\n3 0 3 0 1 2\n1 0 3 3 4 5\n".into(),
    )
    .unwrap()
}
fn camera() -> View {
    View {
        center: [4., 3.],
        z: 0.,
        span: 12.,
        yaw: 0.,
        tilt: 0.,
        size: [237, 155],
        wire: false,
        terrain_only: true,
    }
}

#[test]
fn binned_picker_matches_frontmost_software_triangle() {
    let w = folded();
    for (yaw, tilt, span) in [(0., 0., 12.), (37., 42., 8.), (-41., 78., 13.)] {
        let v = View {
            yaw,
            tilt,
            span,
            ..camera()
        };
        let (_, cpu) = draw(&w, v);
        let bins = Buffer::projected(&w, v);
        for y in (0..v.size[1]).step_by(3) {
            for x in (0..v.size[0]).step_by(3) {
                let spot = |b: &Buffer| b.pick(x as f32, y as f32);
                assert_eq!(spot(&bins), spot(&cpu), "at [{x},{y}] in {v:?}");
            }
        }
        assert!(bins.pick(-1., 0.).is_none());
        assert!(bins.pick(0., v.size[1] as f32).is_none());
    }
    let b = Buffer::projected(&w, camera());
    assert_eq!(b.pick(118., 77.), Some([4., 3.]));
    assert!(b.visible([4., 3., 0.]).is_none());
    assert!(b.visible([4., 3., 1.]).is_some());
}

#[test]
#[ignore = "需要真实图形适配器"]
fn offscreen_odd_width_and_shadow_reuse() {
    let w = folded();
    let lib = Library::default();
    let mut r = Renderer::offscreen(&lib).unwrap();
    let scene = Scene::new(&r, &w, &lib);
    let v = camera();
    let target = Target::new(&r, v.size).unwrap();
    r.paint(&scene, v, &target);
    let img = target.read(&r).unwrap();
    assert_eq!(img.size, v.size);
    assert_eq!(img[(0, 0)].to_array(), [29, 42, 51, 255]);
    assert_ne!(img[(118, 77)], img[(0, 0)]);
    let sun = r.sun.last.clone();
    let next = View {
        tilt: 35.,
        yaw: 40.,
        ..v
    };
    r.paint(&scene, next, &target);
    assert_eq!(r.sun.last, sun);
    assert_ne!(img, target.read(&r).unwrap());
    r.paint(&scene, View { span: 18., ..next }, &target);
    assert_ne!(r.sun.last, sun);
}

#[test]
#[ignore = "需要 OH_MY_MAP_BENCH 指向本地地图"]
fn benchmark_orbit() {
    let dir = PathBuf::from(std::env::var_os("OH_MY_MAP_BENCH").unwrap());
    let w = World::load(&dir).unwrap();
    let lib = Library::load(Request::new(dir, None, &w));
    let mut r = Renderer::offscreen(&lib).unwrap();
    let scene = Scene::new(&r, &w, &lib);
    let center = crate::viewer::canvas::midpoint(w.bounds);
    let v = View {
        center,
        z: w.height(center).unwrap_or_default(),
        span: (w.bounds[1][0] - w.bounds[0][0]) * 0.35,
        size: [1320, 820],
        tilt: 56.,
        terrain_only: false,
        ..camera()
    };
    let target = Target::new(&r, v.size).unwrap();
    let mut gpu = |terrain_only| {
        let v = View { terrain_only, ..v };
        r.paint(&scene, v, &target);
        r.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let start = Instant::now();
        for i in 0..36 {
            let rotated = View {
                yaw: i as f64 * 10.,
                ..v
            };
            r.paint(&scene, rotated, &target);
            std::hint::black_box(Buffer::projected(&w, rotated));
            r.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        }
        start.elapsed() / 36
    };
    let land = gpu(true);
    let full = gpu(false);
    std::hint::black_box(draw(&w, v));
    let start = Instant::now();
    for i in 0..36 {
        std::hint::black_box(draw(
            &w,
            View {
                yaw: i as f64 * 10.,
                ..v
            },
        ));
    }
    eprintln!(
        "{} · {:?} · GPU 地形 {:?} · GPU 含模型 {:?} · CPU 地形 {:?} · {}",
        r.backend,
        v.size,
        land,
        full,
        start.elapsed() / 36,
        scene.summary
    );
}
