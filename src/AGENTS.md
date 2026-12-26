# src/
> L2 | 父级 [项目约定](../AGENTS.md)

- main.rs 地图测量、模型来源与草稿余量查询、历史恢复和更新命令、原图与候选出图、proof 多视角验收、JSON 输出与可复制的 Agent 提示词。
- [world/](world/AGENTS.md) 原件、局部网格写回、地图空间索引、MOD 配置与地点。
- [analysis/](analysis/AGENTS.md) 共享边通行、路线与修改影响，依赖 world。
- [draft/](draft/AGENTS.md) 单草稿预览、局部约束布线和备份写入，依赖 world、analysis。
- [launcher/](launcher/AGENTS.md) 桌面导航、启动页、最近记录与窗口查询，依赖 viewer。
- [viewer/](viewer/AGENTS.md) 地图、路线、原图对比与人工确认，调用 draft。
- [update/](update/AGENTS.md) 官网签名清单、桌面通知和用户同意后的平台安装。
- [tests/](tests/AGENTS.md) 临时 MOD 与回归验收。

2026-12-26 0.3 支持重布地形和立体验收。候选试绘与写入草稿复用同一内存预演逻辑。
2026-12-26 双击进入启动页，显式命令行参数继续直达地图。
2026-12-26 0.2 将解析、通行检查、编辑和只读界面分层，单草稿只允许在窗口确认后应用。
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
