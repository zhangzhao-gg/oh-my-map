# oh-my-map · 战团战略地图验收工具

Rust + eframe + egui + wgpu + Spade + OpenBRF Studio 资源库。Agent 用 JSON 维护一份当前草稿，人只看图、比较和确认。禁止提交 MOD 文件和本机路径。

```
.github/             Windows 和 Linux 的测试构建，见 .github/AGENTS.md
tools/               平台打包、图标与归档验收，见 tools/AGENTS.md
src/                 原生启动页、地图和 CLI 共用通行与草稿逻辑，见 src/AGENTS.md
docs/                英文首页、使用手册、徽章和飞驒山地实图，见 docs/AGENTS.md
Cargo.toml           构建配置与应用版本
Cargo.lock           锁定依赖
package-macos.sh     本机 Apple 应用按版本打包与签名检查
app-icon.svg         沿用窗口 Icon::Logo 的三片折页，生成各平台图标
README.md            中文首页、山地改造实测、草稿验收和源码运行入口
.gitignore           排除构建、草稿和游戏数据
```

2026-12-26 0.4.1 应用图标改用地图窗口的纯色折页。改动 app-icon.svg 时同步 tools 内的 PNG 和 ICO。
2026-12-26 0.4 增加单草稿版本历史与恢复，桌面自动检查签名更新，安装由用户逐次授权。

开发用 cargo fmt、cargo test --locked、cargo clippy --locked --all-targets -- -D warnings。写回只在临时副本验收。地图原始地形号与 MOD 用途分开，通行按共享边估算。
2026-12-26 0.3.1 扩大单草稿容量，统一由 src/draft/capacity.rs 检查。Agent 用 inspect 查余量，追加时合并操作后只预演一次。
2026-12-26 中英文首页共用改造前后图。命令、JSON 示例和恢复步骤见 [使用手册](docs/guide.md)，示例与应用内提示词一起试算。
2026-12-26 河心线、双岸和断面参与局部重布。proof 输出独立候选的三组同机位对比图、离线页面和通行报告，不替换草稿。
2026-12-26 桌面和离屏渲染共用 wgpu 管线。仅链接固定版本的 Studio 资源库，战团本体、BRF 和 DDS 始终只读。无 GPU 时保留软件地形出图。
2026-12-26 0.3 以约束三角网重塑选区，新增立体验收、候选出图和坐标反查。算法和参考资料见 [设计说明](src/draft/mesh/DESIGN.md)。写回保持选区外编号与原文字节。
2026-12-26 建立独立项目。0.2 改为单草稿，增加规则、通行与地形和地点编辑。
2026-12-26 0.2.1 增加启动页、最近打开和 current。用户目录隔离在 OH_MY_MAP_HOME，测试不触碰真实历史。
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
