# oh-my-map · 战团战略地图验收工具
Rust + eframe + egui。Agent 提交 JSON 草稿，人只看地图、比较、验收。禁止提交 MOD 文件和本机路径。

```
src/          解析、草稿、桌面与命令行，见 src/AGENTS.md
Cargo.toml    依赖与构建配置
Cargo.lock    锁定版本
package-macos.sh  本机 Apple 应用打包与签名检查
README.md     用户指南、Agent 示例与边界
.gitignore    排除构建、草稿和游戏数据
```

开发用 cargo fmt、cargo test --locked、cargo clippy --locked --all-targets -- -D warnings。用临时副本测试写回。
2026-12-26 建立独立项目。只操作战团大地图，场景交给 oh-my-scene。
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
