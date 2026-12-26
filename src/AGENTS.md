# src/
> L2 | 父级 [项目约定](../AGENTS.md)
- main.rs 解析命令，输出 JSON 或启动只读审阅窗口。
- world.rs 读取 map.txt、parties.txt、中文地名，管理坐标、地形和原文位置。
- draft.rs 将 Agent 操作投影到地图副本，核对原件和草稿再备份写回。
- viewer.rs 桌面地图、草稿切换、缩放和验收。
- tests.rs 合成小地图，覆盖解析、并发与写入保护。

2026-12-26 桌面和 CLI 复用同一套解析和计划逻辑。
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
