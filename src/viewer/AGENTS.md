# viewer/
> L2 | 父级 [代码地图](../AGENTS.md)
- mod.rs 原生窗口、单草稿刷新、对比、搜索、警告与应用确认。
- canvas.rs 地点、选区、差异与路线绘制，管理视角控制。
- atlas.rs 将地形和高程分层渲染成随视角更新的底图。
- relief.rs 栅格化原始三角面，按高度、材质和距岸距离计算地貌着色。
- controls.rs 窗口主题、矢量图标和统一的浮动控件。
- toolbar.rs 顶部搜索、地图菜单、提示词入口、视角和原图切换。
- panels.rs 草稿与风险详情、图层、地点信息和应用确认。

2026-12-26 只提供验收操作，用户不直接编辑。交互回归见 [desktop.rs](../tests/desktop.rs)。
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
