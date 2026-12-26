# launcher/
> L2 | 父级 [代码地图](../AGENTS.md)

- mod.rs 持有更新锁并后台检查版本，管理原生窗口设置、启动页、后台加载、验收与返回，保留命令行直达地图与 --3d 立体视图。
- home.rs 绘制打开 MOD、通用提示词、最近打开和继续草稿，处理错误与忙碌反馈。
- contours.rs 原生绘制深色地形等高线背景，复用同一尺寸的几何图形。
- local.rs 管理用户目录中的本体路径、最近记录和窗口状态，按 MOD 过滤 current 并限频发布镜头，切换草稿或历史预览即时发布。

验收见 [launcher.rs](../tests/launcher.rs)。

2026-12-26 macOS 的 Wgpu 和 Glow 共用窗口设置，启动后保留应用包中的 map.icns。
2026-12-26 启动页沿用 oh-my-scene 的入口和等高线。地图未打开时不推断当前 MOD，不在 MOD 中写入使用记录。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
